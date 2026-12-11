//! Prova do canal do assento com um navegador de verdade, por um relay TURN de verdade.
//!
//! Lê `REEMU_NETPLAY_TURN_URLS` (separadas por vírgula), `REEMU_NETPLAY_TURN_USER` e
//! `REEMU_NETPLAY_TURN_PASS`, abre um servidor HTTP em `127.0.0.1` e imprime a URL da página.
//! A página (`seat_proof.html`) abre um `RTCPeerConnection` só por relay, manda o controle por
//! 30 s e relata o par de candidatos escolhido. O exemplo imprime o veredito e as contagens.
//!
//! Rotas: `GET /` a página, `GET /config` os servidores ICE, `POST /offer` (corpo = SDP) devolve
//! a resposta SDP, `POST /report` (corpo `chave=valor` por linha) encerra a prova.
//!
//! Nunca imprime endereço, SDP nem credencial. Saída: 0 passou, 1 falhou, 2 variável faltando.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use live_seat::{CloseReason, RelayConfig, SeatError, SeatEvent, SeatHost, SeatOptions, SeatStats};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

const PAGINA: &str = include_str!("seat_proof.html");
const MAX_CABECALHO: usize = 16 * 1024;
const MAX_CORPO: usize = 64 * 1024;
const PRAZO_RELATORIO: Duration = Duration::from_secs(120);
const PRAZO_OCIOSO: Duration = Duration::from_secs(300);
const PRAZO_REQUISICAO: Duration = Duration::from_secs(15);
const DRENO: Duration = Duration::from_millis(500);

const VAR_URLS: &str = "REEMU_NETPLAY_TURN_URLS";
const VAR_USER: &str = "REEMU_NETPLAY_TURN_USER";
const VAR_PASS: &str = "REEMU_NETPLAY_TURN_PASS";

/// Escapa uma string para dentro de aspas de JSON: `\`, `"` e caracteres de controle.
fn json_string(s: &str) -> String {
    let mut saida = String::with_capacity(s.len() + 2);
    saida.push('"');
    for c in s.chars() {
        match c {
            '\\' => saida.push_str("\\\\"),
            '"' => saida.push_str("\\\""),
            c if (c as u32) < 0x20 => saida.push_str(&format!("\\u{:04x}", c as u32)),
            c => saida.push(c),
        }
    }
    saida.push('"');
    saida
}

/// O JSON de `/config`.
fn config_json(relay: &RelayConfig) -> String {
    let urls: Vec<String> = relay.urls.iter().map(|u| json_string(u)).collect();
    format!(
        "{{\"iceServers\":[{{\"urls\":[{}],\"username\":{},\"credential\":{}}}]}}",
        urls.join(","),
        json_string(&relay.username),
        json_string(&relay.credential)
    )
}

/// O que a página relata em `/report`.
#[derive(Debug, Default, PartialEq)]
struct Relatorio {
    sent: u64,
    local: String,
    remote: String,
    rtt_ms: Option<u64>,
    encoder_ok: bool,
}

fn ler_relatorio(corpo: &str) -> Relatorio {
    let mut r = Relatorio::default();
    for linha in corpo.lines() {
        let Some((chave, valor)) = linha.split_once('=') else {
            continue;
        };
        let valor = valor.trim();
        match chave.trim() {
            "sent" => r.sent = valor.parse().unwrap_or(0),
            "local" => r.local = valor.to_string(),
            "remote" => r.remote = valor.to_string(),
            "rtt_ms" => r.rtt_ms = valor.parse().ok(),
            "encoder_ok" => r.encoder_ok = valor == "1",
            _ => {}
        }
    }
    r
}

/// O veredito: `Ok` quando todos os critérios passam, `Err` com o primeiro que falhou.
fn veredito(r: &Relatorio, stats: &SeatStats, conectou_em_ms: Option<u128>) -> Result<(), String> {
    if conectou_em_ms.is_none() {
        return Err("o canal nunca conectou".into());
    }
    if r.local != "relay" {
        return Err("a ponta local nao usou relay".into());
    }
    if r.remote != "relay" {
        return Err("a ponta remota nao usou relay".into());
    }
    if !r.encoder_ok {
        return Err("o codificador da pagina nao confere com o vetor".into());
    }
    if r.rtt_ms.is_none() {
        return Err("sem rtt no relatorio".into());
    }
    if stats.malformed != 0 {
        return Err("houve mensagens malformadas".into());
    }
    if r.sent == 0 {
        return Err("a pagina nao enviou nada".into());
    }
    // accepted >= 0,95 x sent, sem ponto flutuante.
    if stats.accepted * 100 < r.sent * 95 {
        return Err("menos de 95% das mensagens foram aceitas".into());
    }
    Ok(())
}

fn texto_do_veredito(
    r: Option<&Relatorio>,
    stats: &SeatStats,
    conectou_em_ms: Option<u128>,
    resultado: &Result<(), String>,
) -> String {
    let primeira = match resultado {
        Ok(()) => "veredito: passou".to_string(),
        Err(motivo) => format!("veredito: falhou ({motivo})"),
    };
    let conectou = conectou_em_ms.map_or("nunca".to_string(), |m| m.to_string());
    let ausente = || "ausente".to_string();
    let sent = r.map_or_else(ausente, |r| r.sent.to_string());
    let rtt = r
        .and_then(|r| r.rtt_ms)
        .map_or_else(ausente, |m| m.to_string());
    let local = r.map_or_else(ausente, |r| r.local.clone());
    let remote = r.map_or_else(ausente, |r| r.remote.clone());
    let encoder = r.map_or_else(ausente, |r| u8::from(r.encoder_ok).to_string());
    format!(
        "{primeira}\nconectou_em_ms: {conectou}\nsent: {sent}\nreceived: {}\naccepted: {}\n\
         stale: {}\nrate_dropped: {}\nmalformed: {}\nlocal: {local}\nremote: {remote}\n\
         rtt_ms: {rtt}\nencoder_ok: {encoder}\n",
        stats.received, stats.accepted, stats.stale, stats.rate_dropped, stats.malformed,
    )
}

struct Requisicao {
    metodo: String,
    caminho: String,
    corpo: Vec<u8>,
}

/// Lê uma requisição HTTP/1.1 mínima. `Err` traz o status a responder.
async fn ler_requisicao(stream: &mut TcpStream) -> Result<Requisicao, u16> {
    let mut buf: Vec<u8> = Vec::new();
    let mut pedaco = [0u8; 4096];
    let fim_cabecalho = loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p;
        }
        if buf.len() > MAX_CABECALHO {
            return Err(431);
        }
        let n = stream.read(&mut pedaco).await.map_err(|_| 400u16)?;
        if n == 0 {
            return Err(400);
        }
        buf.extend_from_slice(&pedaco[..n]);
    };
    let cabecalho = String::from_utf8_lossy(&buf[..fim_cabecalho]).to_string();
    let mut linhas = cabecalho.split("\r\n");
    let mut partes = linhas.next().unwrap_or("").split(' ');
    let metodo = partes.next().unwrap_or("").to_string();
    let caminho = partes.next().unwrap_or("").to_string();
    let mut tamanho = 0usize;
    for linha in linhas {
        if let Some((nome, valor)) = linha.split_once(':') {
            if nome.trim().eq_ignore_ascii_case("content-length") {
                tamanho = valor.trim().parse().map_err(|_| 400u16)?;
            }
        }
    }
    if tamanho > MAX_CORPO {
        return Err(413);
    }
    let inicio = fim_cabecalho + 4;
    while buf.len() < inicio + tamanho {
        let n = stream.read(&mut pedaco).await.map_err(|_| 400u16)?;
        if n == 0 {
            return Err(400);
        }
        buf.extend_from_slice(&pedaco[..n]);
    }
    Ok(Requisicao {
        metodo,
        caminho,
        corpo: buf[inicio..inicio + tamanho].to_vec(),
    })
}

async fn responder(stream: &mut TcpStream, status: u16, tipo: &str, corpo: &str) {
    let razao = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    };
    let cabecalho = format!(
        "HTTP/1.1 {status} {razao}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        corpo.len()
    );
    let _ = stream.write_all(cabecalho.as_bytes()).await;
    let _ = stream.write_all(corpo.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// O assento vivo: a task que o possui, o aviso de fim e o instante em que conectou.
struct Assento {
    tarefa: JoinHandle<SeatStats>,
    fim: oneshot::Sender<()>,
    conectou: watch::Receiver<Option<Result<u128, CloseReason>>>,
}

/// Dona do `SeatHost`: espera `Connected` (anotando o tempo), depois o aviso de fim; dá um tempo
/// para o canal drenar, lê os contadores e fecha.
fn tocar_assento(mut host: SeatHost, inicio: Instant) -> Assento {
    let (fim, fim_rx) = oneshot::channel::<()>();
    let (conectou_tx, conectou) = watch::channel(None);
    let tarefa = tokio::spawn(async move {
        match host.next_event().await {
            Some(SeatEvent::Connected) => {
                let _ = conectou_tx.send(Some(Ok(inicio.elapsed().as_millis())));
                let _ = fim_rx.await;
            }
            Some(SeatEvent::Closed(motivo)) => {
                let _ = conectou_tx.send(Some(Err(motivo)));
            }
            None => {}
        }
        sleep(DRENO).await;
        let stats = host.stats();
        host.close();
        stats
    });
    Assento {
        tarefa,
        fim,
        conectou,
    }
}

fn variavel(nome: &str) -> Result<String, String> {
    match std::env::var(nome) {
        Ok(v) if !v.trim().is_empty() => Ok(v),
        _ => Err(nome.to_string()),
    }
}

fn ler_ambiente() -> Result<RelayConfig, String> {
    let urls = variavel(VAR_URLS)?
        .split(',')
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .collect();
    Ok(RelayConfig {
        urls,
        username: variavel(VAR_USER)?,
        credential: variavel(VAR_PASS)?,
    })
}

/// Um rotulo fixo por variante: o texto interno do erro pode citar enderecos.
fn rotulo_do_erro(erro: &SeatError) -> &'static str {
    match erro {
        SeatError::NoTurnUrl => "NoTurnUrl",
        SeatError::Resolve => "Resolve",
        SeatError::Io(_) => "Io",
        SeatError::Turn(_) => "Turn",
        SeatError::NoRelayCandidate => "NoRelayCandidate",
        SeatError::Sdp => "Sdp",
        SeatError::Rtc => "Rtc",
    }
}

/// Fecha o assento e monta o texto final. Sem relatorio, os campos do navegador ficam ausentes e
/// o veredito falha.
async fn encerrar(vivo: Assento, relatorio: Option<&Relatorio>) -> (String, Result<(), String>) {
    let conectou = *vivo.conectou.borrow();
    let _ = vivo.fim.send(());
    let stats = vivo.tarefa.await.unwrap_or_default();
    let conectou_em = conectou.and_then(Result::ok);
    let resultado = match relatorio {
        Some(r) => veredito(r, &stats, conectou_em),
        None => Err("nenhum relatorio em 120 s".to_string()),
    };
    let texto = texto_do_veredito(relatorio, &stats, conectou_em, &resultado);
    (texto, resultado)
}

/// A decisao de rota, sem E/S.
#[derive(Debug, PartialEq)]
enum Rota {
    Pagina,
    Config,
    Oferta,
    Relatorio,
    MetodoNaoPermitido,
    NaoExiste,
}

fn rotear(metodo: &str, caminho: &str) -> Rota {
    match (metodo, caminho) {
        ("GET", "/") => Rota::Pagina,
        ("GET", "/config") => Rota::Config,
        ("POST", "/offer") => Rota::Oferta,
        ("POST", "/report") => Rota::Relatorio,
        (_, "/" | "/config" | "/offer" | "/report") => Rota::MetodoNaoPermitido,
        _ => Rota::NaoExiste,
    }
}

fn falhar(motivo: &str) -> ExitCode {
    println!("veredito: falhou ({motivo})");
    ExitCode::from(1)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let relay = match ler_ambiente() {
        Ok(r) => r,
        Err(nome) => {
            eprintln!("variavel de ambiente ausente: {nome}");
            return ExitCode::from(2);
        }
    };
    let listener = match TcpListener::bind("127.0.0.1:0").await {
        Ok(l) => l,
        Err(_) => return falhar("nao foi possivel abrir a porta local"),
    };
    let Ok(endereco) = listener.local_addr() else {
        return falhar("nao foi possivel ler a porta local");
    };
    println!("abra http://127.0.0.1:{}/", endereco.port());

    let mut assento: Option<Assento> = None;
    let mut limite = Instant::now() + PRAZO_OCIOSO;
    loop {
        let tempo = limite.saturating_duration_since(Instant::now());
        let Ok(Ok((mut stream, _))) = timeout(tempo, listener.accept()).await else {
            let Some(vivo) = assento.take() else {
                return falhar("a pagina nao abriu a prova a tempo");
            };
            let (texto, _) = encerrar(vivo, None).await;
            print!("{texto}");
            return ExitCode::from(1);
        };
        let requisicao = match timeout(PRAZO_REQUISICAO, ler_requisicao(&mut stream)).await {
            Ok(Ok(r)) => r,
            Ok(Err(status)) => {
                responder(&mut stream, status, "text/plain", "requisicao invalida").await;
                continue;
            }
            Err(_) => continue,
        };
        match rotear(&requisicao.metodo, &requisicao.caminho) {
            Rota::Pagina => responder(&mut stream, 200, "text/html; charset=utf-8", PAGINA).await,
            Rota::Config => {
                responder(&mut stream, 200, "application/json", &config_json(&relay)).await
            }
            Rota::Oferta if assento.is_none() => {
                let oferta = String::from_utf8_lossy(&requisicao.corpo).to_string();
                let inicio = Instant::now();
                match SeatHost::accept(&oferta, &relay, SeatOptions::default()).await {
                    Ok((host, resposta)) => {
                        assento = Some(tocar_assento(host, inicio));
                        limite = Instant::now() + PRAZO_RELATORIO;
                        responder(&mut stream, 200, "application/sdp", &resposta).await;
                    }
                    Err(erro) => {
                        responder(&mut stream, 400, "text/plain", "oferta recusada").await;
                        return falhar(&format!(
                            "o host recusou a oferta: {}",
                            rotulo_do_erro(&erro)
                        ));
                    }
                }
            }
            Rota::Oferta => responder(&mut stream, 400, "text/plain", "ja existe um assento").await,
            Rota::Relatorio => {
                let Some(vivo) = assento.take() else {
                    responder(&mut stream, 400, "text/plain", "sem oferta").await;
                    continue;
                };
                let relatorio = ler_relatorio(&String::from_utf8_lossy(&requisicao.corpo));
                let (texto, resultado) = encerrar(vivo, Some(&relatorio)).await;
                responder(&mut stream, 200, "text/plain; charset=utf-8", &texto).await;
                print!("{texto}");
                return if resultado.is_ok() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                };
            }
            Rota::MetodoNaoPermitido => {
                responder(&mut stream, 405, "text/plain", "metodo nao permitido").await
            }
            Rota::NaoExiste => responder(&mut stream, 404, "text/plain", "nao existe").await,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn escapa_aspas_barras_e_controles() {
        assert_eq!(json_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(json_string("x\ny\u{1}"), "\"x\\u000ay\\u0001\"");
        assert_eq!(json_string("simples"), "\"simples\"");
    }

    #[test]
    fn config_tem_o_formato_esperado() {
        let relay = RelayConfig {
            urls: vec!["turn:a:3478".into(), "turns:b:443".into()],
            username: "u\"1".into(),
            credential: "p\\2".into(),
        };
        assert_eq!(
            config_json(&relay),
            "{\"iceServers\":[{\"urls\":[\"turn:a:3478\",\"turns:b:443\"],\
             \"username\":\"u\\\"1\",\"credential\":\"p\\\\2\"}]}"
        );
    }

    #[test]
    fn veredito_segue_a_regra() {
        let r = Relatorio {
            sent: 1800,
            local: "relay".into(),
            remote: "relay".into(),
            rtt_ms: Some(40),
            encoder_ok: true,
        };
        let bom = SeatStats {
            accepted: 1710,
            ..SeatStats::default()
        };
        assert!(veredito(&r, &bom, Some(900)).is_ok());
        let pouco = SeatStats {
            accepted: 1709,
            ..SeatStats::default()
        };
        assert!(veredito(&r, &pouco, Some(900)).is_err());
        assert!(veredito(&r, &bom, None).is_err());
        let host = Relatorio {
            local: "host".into(),
            ..Relatorio::default()
        };
        assert!(veredito(&host, &bom, Some(1)).is_err());
    }

    #[test]
    fn rotas_e_metodos() {
        assert_eq!(rotear("GET", "/"), Rota::Pagina);
        assert_eq!(rotear("POST", "/"), Rota::MetodoNaoPermitido);
        assert_eq!(rotear("GET", "/offer"), Rota::MetodoNaoPermitido);
        assert_eq!(rotear("POST", "/offer"), Rota::Oferta);
        assert_eq!(rotear("GET", "/report"), Rota::MetodoNaoPermitido);
        assert_eq!(rotear("POST", "/config"), Rota::MetodoNaoPermitido);
        assert_eq!(rotear("GET", "/config"), Rota::Config);
        assert_eq!(rotear("POST", "/report"), Rota::Relatorio);
        assert_eq!(rotear("GET", "/nada"), Rota::NaoExiste);
        assert_eq!(rotear("PUT", "/nada"), Rota::NaoExiste);
        assert_eq!(rotear("HEAD", "/"), Rota::MetodoNaoPermitido);
    }

    #[test]
    fn le_o_relatorio() {
        let r = ler_relatorio("sent=10\nlocal=relay\nremote=relay\nrtt_ms=\nencoder_ok=1");
        assert_eq!(r.sent, 10);
        assert_eq!(r.rtt_ms, None);
        assert!(r.encoder_ok);
    }
}
