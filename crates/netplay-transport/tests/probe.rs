//! Candidatos e sonda: o parse dos candidatos do outro jogador, os candidatos locais, o
//! levantamento contra os servidores STUN e TURN falsos de `common` e a sonda entre dois sockets
//! no loopback: com o caminho direto vivo e com ele morto, com o host escolhendo e o convidado
//! seguindo a escolha, e com um dos lados chegando atrasado.

pub mod common;

use std::cell::Cell;
use std::net::{Ipv6Addr, SocketAddr};
use std::pin::pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::fake_stun::{
    answer_bindings_with_the_origin, answer_with_the_origin, with_fake_server,
};
use common::fake_turn::{
    spawn_socket_owner, with_fake_turn, GRANTED_LIFETIME, HONEST, PASSWORD, USERNAME,
};
use core_ipc::RelayCredentials;
use netplay::Role;
use netplay_transport::candidates::{
    gather, local_addresses, parse_candidates, Candidate, CandidateKind, Gathered, Relay,
    MAX_CANDIDATES,
};
use netplay_transport::probe::{
    probe, ProbeSpec, Selected, BETTER_CLASS_WAIT, PROBE_BYTES, PROBE_GRACE, PROBE_WINDOW,
};
use netplay_transport::turn::TurnClient;
use tokio::net::UdpSocket;

/// O nonce da sessão nos testes; na partida é o SHA-256 do `session_id` truncado.
const NONCE: [u8; PROBE_BYTES] = *b"nonce-da-sessao!";
/// A resposta a uma sonda: o nonce com o primeiro byte XOR `0xff`.
const REPLY: [u8; PROBE_BYTES] = flipped(0);
/// A escolha do host: o nonce com o segundo byte XOR `0xff`.
const CHOICE: [u8; PROBE_BYTES] = flipped(1);
const BUDGET: Duration = Duration::from_secs(2);
const DEADLINE: Duration = Duration::from_secs(2);
/// A paciência dos testes de dois lados: folgada, nenhum deles a esgota.
const PATIENCE: Duration = Duration::from_secs(5);

const fn flipped(byte: usize) -> [u8; PROBE_BYTES] {
    let mut dados = NONCE;
    dados[byte] ^= 0xff;
    dados
}

fn spec(role: Role, patience: Duration) -> ProbeSpec {
    ProbeSpec {
        nonce: NONCE,
        role,
        patience,
    }
}

fn candidate(kind: CandidateKind, addr: &str) -> Candidate {
    Candidate {
        kind,
        addr: addr.parse().unwrap(),
    }
}

fn credentials(urls: Vec<String>) -> RelayCredentials {
    RelayCredentials {
        urls,
        username: USERNAME.to_owned(),
        credential: PASSWORD.to_owned(),
    }
}

/// Um endereço do loopback onde ninguém escuta: o socket que o reservou já foi fechado.
fn dead_port() -> SocketAddr {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

/// Um lado da sonda: socket no loopback, o candidato direto dele e o relay alocado no servidor
/// TURN falso pelo levantamento só de relay.
struct Side {
    socket: Arc<UdpSocket>,
    direct: Candidate,
    relayed: Candidate,
    relay: Relay,
}

async fn side(servidor: SocketAddr) -> Side {
    let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let direct = Candidate {
        kind: CandidateKind::Direct4,
        addr: socket.local_addr().unwrap(),
    };
    let urls = vec![format!("turn:{servidor}?transport=udp")];
    let Gathered { candidates, relay } = gather(
        Arc::clone(&socket),
        &[],
        Some(&credentials(urls)),
        true,
        BUDGET,
    )
    .await;
    let relay = relay.expect("o servidor TURN falso não alocou");
    let relayed = Candidate {
        kind: CandidateKind::Relay,
        addr: relay.relayed,
    };
    assert_eq!(candidates, vec![relayed]);
    Side {
        socket,
        direct,
        relayed,
        relay,
    }
}

#[tokio::test]
async fn peer_candidates_are_capped_and_filtered() {
    let mut raw: Vec<String> = [
        "d4:192.0.2.1:5000",
        "",
        "lixo",
        "d4:",
        "d4:192.0.2.1",
        "192.0.2.1:5000",
        "d5:192.0.2.1:5000",
        "D4:192.0.2.1:5000",
        "d4:224.0.0.1:5000",
        "d6:[ff02::1]:5000",
        "d4:[::ffff:224.0.0.1]:5000",
        "d4:255.255.255.255:5000",
        "d4:0.0.0.0:5000",
        "d6:[::]:5000",
        "relay:[::ffff:0.0.0.0]:5000",
        "d4:192.0.2.2:0",
        "d4:[2001:db8::1]:5000",
        "d6:192.0.2.3:5000",
        "d6:[::ffff:192.0.2.4]:5000",
        // Loopback fica: o teste de dois filhos no mesmo PC (Tarefa 12) se encontra por ele.
        "d4:127.0.0.1:5001",
        "relay:[::ffff:198.51.100.7]:3478",
        "d6:[2001:db8::2]:5002",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // 10.000 candidatos válidos no meio de lixo e de multicast: sobram só os primeiros.
    for i in 0..10_000u32 {
        raw.push(format!("d4:203.0.113.{}:{}", i % 250 + 1, 10_000 + i));
        raw.push(format!("lixo-{i}"));
        raw.push("d4:239.1.2.3:4000".to_owned());
    }

    let lidos = parse_candidates(&raw);
    assert_eq!(lidos.len(), MAX_CANDIDATES);
    let mut esperados = vec![
        candidate(CandidateKind::Direct4, "192.0.2.1:5000"),
        candidate(CandidateKind::Direct4, "127.0.0.1:5001"),
        candidate(CandidateKind::Relay, "198.51.100.7:3478"),
        candidate(CandidateKind::Direct6, "[2001:db8::2]:5002"),
    ];
    for i in 0..(MAX_CANDIDATES - esperados.len()) {
        let addr = format!("203.0.113.{}:{}", i % 250 + 1, 10_000 + i);
        esperados.push(candidate(CandidateKind::Direct4, &addr));
    }
    assert_eq!(lidos, esperados);

    // A sonda nunca manda para multicast, broadcast, endereço não especificado nem porta 0, nem
    // quando os candidatos vêm montados à mão, sem passar pelo parse: sem alvo nenhum, ela desiste
    // na hora em vez de esperar a paciência, nem com a maior paciência que existe.
    let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let local = [Candidate {
        kind: CandidateKind::Direct4,
        addr: socket.local_addr().unwrap(),
    }];
    let hostis = [
        candidate(CandidateKind::Direct4, "224.0.0.1:5000"),
        candidate(CandidateKind::Direct4, "255.255.255.255:5000"),
        candidate(CandidateKind::Direct4, "0.0.0.0:5000"),
        candidate(CandidateKind::Direct4, "192.0.2.9:0"),
    ];
    let inicio = Instant::now();
    let escolhido = probe(
        socket,
        spec(Role::Guest, Duration::MAX),
        &local,
        &hostis,
        None,
    )
    .await;
    assert_eq!(escolhido, None);
    assert!(inicio.elapsed() < Duration::from_secs(1));
}

#[test]
fn candidate_strings_round_trip() {
    let casos = [
        (
            candidate(CandidateKind::Direct6, "[2001:db8::1]:4000"),
            "d6:[2001:db8::1]:4000",
        ),
        (
            candidate(CandidateKind::Direct4, "192.0.2.1:5000"),
            "d4:192.0.2.1:5000",
        ),
        (
            candidate(CandidateKind::Relay, "198.51.100.2:3478"),
            "relay:198.51.100.2:3478",
        ),
        (
            candidate(CandidateKind::Relay, "[2001:db8::2]:3478"),
            "relay:[2001:db8::2]:3478",
        ),
    ];
    for (candidato, texto) in casos {
        assert_eq!(candidato.to_string(), texto);
        assert_eq!(Candidate::parse(texto), Some(candidato));
        assert_eq!(texto.parse::<Candidate>(), Ok(candidato));
        assert_eq!(Candidate::parse(&candidato.to_string()), Some(candidato));
    }

    // Um IPv4 escrito como IPv6 vira o IPv4 que é; o prefixo tem de bater com a família do
    // endereço canônico.
    assert_eq!(
        Candidate::parse("d4:[::ffff:192.0.2.9]:7"),
        Some(candidate(CandidateKind::Direct4, "192.0.2.9:7"))
    );
    assert_eq!(
        Candidate::parse("relay:[::ffff:192.0.2.9]:7"),
        Some(candidate(CandidateKind::Relay, "192.0.2.9:7"))
    );
    for invalido in [
        "d6:[::ffff:192.0.2.9]:7",
        "d6:192.0.2.9:7",
        "d4:[2001:db8::1]:7",
        "relay:192.0.2.9",
        "turn:192.0.2.9:7",
        "relay",
    ] {
        assert_eq!(Candidate::parse(invalido), None, "{invalido}");
        assert!(invalido.parse::<Candidate>().is_err(), "{invalido}");
    }
}

#[test]
fn local_addresses_never_include_loopback_or_unspecified() {
    let locais = local_addresses(4242);
    // Uma máquina sem IPv6, ou sem rota nenhuma, devolve menos: só se afirma sobre o que veio.
    let classes: Vec<CandidateKind> = locais.iter().map(|c| c.kind).collect();
    assert!(
        matches!(
            classes[..],
            [] | [CandidateKind::Direct6]
                | [CandidateKind::Direct4]
                | [CandidateKind::Direct6, CandidateKind::Direct4]
        ),
        "{locais:?}"
    );
    for candidato in &locais {
        let ip = candidato.addr.ip();
        assert_eq!(candidato.addr.port(), 4242);
        assert!(!ip.is_loopback(), "{candidato}");
        assert!(!ip.is_unspecified(), "{candidato}");
        assert!(!ip.is_multicast(), "{candidato}");
        assert_eq!(ip, ip.to_canonical(), "{candidato}");
        match candidato.kind {
            CandidateKind::Direct6 => assert!(ip.is_ipv6(), "{candidato}"),
            CandidateKind::Direct4 => assert!(ip.is_ipv4(), "{candidato}"),
            CandidateKind::Relay => panic!("candidato local de relay: {candidato}"),
        }
    }
    // Porta 0 nunca vira candidato.
    assert_eq!(local_addresses(0), Vec::new());
}

#[tokio::test]
async fn probe_picks_the_best_class_that_answers() {
    // Direto vivo: o host A escolhe o IPv4 direto, mesmo com o relay também respondendo, e o
    // convidado B segue a escolha.
    let (escolhas, _) = with_fake_turn(HONEST, |servidor| async move {
        let mut a = side(servidor).await;
        let mut b = side(servidor).await;
        let local_a = [a.direct, a.relayed];
        let local_b = [b.direct, b.relayed];
        let (por_a, por_b) = tokio::join!(
            probe(
                Arc::clone(&a.socket),
                spec(Role::Host, PATIENCE),
                &local_a,
                &local_b,
                Some(&mut a.relay)
            ),
            probe(
                Arc::clone(&b.socket),
                spec(Role::Guest, PATIENCE),
                &local_b,
                &local_a,
                Some(&mut b.relay)
            ),
        );
        (por_a, por_b, a.direct, b.direct)
    })
    .await;
    let (por_a, por_b, direto_a, direto_b) = escolhas;
    let por_a = por_a.expect("A não escolheu caminho");
    let por_b = por_b.expect("B não escolheu caminho");
    assert_eq!((por_a.local, por_a.remote), (direto_a, direto_b));
    assert_eq!((por_b.local, por_b.remote), (direto_b, direto_a));
    assert!(por_a.rtt < Duration::from_millis(500), "{por_a:?}");
    assert!(por_b.rtt < Duration::from_millis(500), "{por_b:?}");

    // Direto morto (o candidato direto de cada lado aponta para uma porta sem ninguém): o host
    // escolhe o relay e o convidado segue, com a sonda e a escolha dentro de ChannelData.
    let (escolhas, relatorio) = with_fake_turn(HONEST, |servidor| async move {
        let mut a = side(servidor).await;
        let mut b = side(servidor).await;
        let local_a = [a.direct, a.relayed];
        let local_b = [b.direct, b.relayed];
        let remoto_a = [
            Candidate {
                kind: CandidateKind::Direct4,
                addr: dead_port(),
            },
            b.relayed,
        ];
        let remoto_b = [
            Candidate {
                kind: CandidateKind::Direct4,
                addr: dead_port(),
            },
            a.relayed,
        ];
        let (por_a, por_b) = tokio::join!(
            probe(
                Arc::clone(&a.socket),
                spec(Role::Host, PATIENCE),
                &local_a,
                &remoto_a,
                Some(&mut a.relay)
            ),
            probe(
                Arc::clone(&b.socket),
                spec(Role::Guest, PATIENCE),
                &local_b,
                &remoto_b,
                Some(&mut b.relay)
            ),
        );
        (por_a, por_b, a.relayed, b.relayed)
    })
    .await;
    let (por_a, por_b, relay_a, relay_b) = escolhas;
    let por_a: Selected = por_a.expect("A não escolheu caminho");
    let por_b: Selected = por_b.expect("B não escolheu caminho");
    assert_eq!((por_a.local, por_a.remote), (relay_a, relay_b));
    assert_eq!((por_b.local, por_b.remote), (relay_b, relay_a));
    assert!(por_a.rtt < Duration::from_millis(500), "{por_a:?}");
    assert!(por_b.rtt < Duration::from_millis(500), "{por_b:?}");
    // Cada lado ligou o canal ao relay do outro, e as sondas passaram pelos sockets de relay.
    assert_eq!(relatorio.channels.len(), 2, "{relatorio:?}");
    assert!(relatorio.channels.contains(&(0x4000, relay_a.addr)));
    assert!(relatorio.channels.contains(&(0x4000, relay_b.addr)));
    assert!(relatorio.relayed_out >= 2, "{relatorio:?}");
    assert!(relatorio.relayed_in >= 2, "{relatorio:?}");
}

/// O que o outro lado feito à mão viu enquanto a sonda de A rodava.
struct ManualRun {
    escolhido: Option<Selected>,
    decorrido: Duration,
    respondida_na_carencia: bool,
    /// Escolhas do host A que chegaram a B direto e dentro de ChannelData.
    escolhas_diretas: u32,
    escolhas_pelo_relay: u32,
    direto_b: Candidate,
    relay_b: Candidate,
}

/// A sonda do host A contra um convidado B feito à mão no mesmo servidor TURN falso: B responde na
/// hora as sondas que chegam pelo relay e com `atraso` as que chegam direto, manda a A uma sonda
/// direta própria em `sonda_de_b`, contado do início, e conta as escolhas de A por caminho.
async fn against_a_manual_peer(
    servidor: SocketAddr,
    atraso: Duration,
    sonda_de_b: Duration,
) -> ManualRun {
    let mut a = side(servidor).await;
    let socket_b = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let (caixa, mut outros, _) = spawn_socket_owner(Arc::clone(&socket_b), servidor);
    let (mut cliente_b, alocacao_b) = TurnClient::allocate_with_inbox(
        Arc::clone(&socket_b),
        caixa,
        servidor,
        USERNAME,
        PASSWORD,
        DEADLINE,
    )
    .await
    .unwrap();
    cliente_b.channel_bind(a.relayed.addr).await.unwrap();
    let direto_b = Candidate {
        kind: CandidateKind::Direct4,
        addr: socket_b.local_addr().unwrap(),
    };
    let relay_b = Candidate {
        kind: CandidateKind::Relay,
        addr: alocacao_b.relayed,
    };
    let local_a = [a.direct, a.relayed];
    let remoto_a = [direto_b, relay_b];
    let direto_a = a.direct.addr;

    let inicio = Instant::now();
    let enviar = Arc::clone(&socket_b);
    tokio::spawn(async move {
        tokio::time::sleep_until((inicio + sonda_de_b).into()).await;
        enviar.send_to(&NONCE, direto_a).await.unwrap();
    });
    let mut respondida_na_carencia = false;
    let mut escolhas_diretas = 0;
    let mut escolhas_pelo_relay = 0;
    let responder = async {
        let mut quadro = Vec::new();
        while let Some((origem, dados)) = outros.recv().await {
            if origem == servidor {
                let (_, carga) = TurnClient::unframe_channel_data(&dados).unwrap();
                if carga == NONCE {
                    cliente_b.frame_channel_data(&REPLY, &mut quadro);
                    socket_b.send_to(&quadro, servidor).await.unwrap();
                } else if carga == CHOICE {
                    escolhas_pelo_relay += 1;
                }
            } else if origem == direto_a && dados == NONCE {
                let enviar = Arc::clone(&socket_b);
                tokio::spawn(async move {
                    tokio::time::sleep(atraso).await;
                    let _ = enviar.send_to(&REPLY, origem).await;
                });
            } else if origem == direto_a && dados == REPLY {
                respondida_na_carencia = true;
            } else if origem == direto_a && dados == CHOICE {
                escolhas_diretas += 1;
            }
        }
    };
    let escolhido = tokio::select! {
        escolhido = probe(
            Arc::clone(&a.socket),
            spec(Role::Host, PATIENCE),
            &local_a,
            &remoto_a,
            Some(&mut a.relay),
        ) => escolhido,
        () = responder => panic!("o dono do socket de B parou"),
    };
    let decorrido = inicio.elapsed();
    // O que A mandou antes de devolver, se ainda não foi lido, já está na fila do dono do socket.
    while let Ok(Some((origem, dados))) =
        tokio::time::timeout(Duration::from_millis(50), outros.recv()).await
    {
        if origem == servidor {
            let carga = TurnClient::unframe_channel_data(&dados).map(|(_, carga)| carga);
            escolhas_pelo_relay += u32::from(carga.is_some_and(|carga| carga == CHOICE));
        } else if origem == direto_a {
            respondida_na_carencia |= dados == REPLY;
            escolhas_diretas += u32::from(dados == CHOICE);
        }
    }
    ManualRun {
        escolhido,
        decorrido,
        respondida_na_carencia,
        escolhas_diretas,
        escolhas_pelo_relay,
        direto_b,
        relay_b,
    }
}

#[tokio::test]
async fn probe_waits_for_a_better_class_and_answers_through_the_grace() {
    // O relay responde em milissegundos e o direto 100 ms depois: dentro dos 300 ms de espera, o
    // direto ganha; A anuncia a escolha direto a B a cada 100 ms da carência e ainda responde a
    // sonda que B manda 250 ms depois da escolha.
    let (corrida, _) = with_fake_turn(HONEST, |servidor| {
        against_a_manual_peer(
            servidor,
            Duration::from_millis(100),
            Duration::from_millis(350),
        )
    })
    .await;
    let escolhido = corrida.escolhido.expect("A não escolheu caminho");
    assert_eq!(escolhido.remote, corrida.direto_b);
    assert!(
        corrida.respondida_na_carencia,
        "A parou de responder antes do fim da carência"
    );
    // Cinco ou seis escolhas em 500 ms; a folga de baixo cobre uma máquina carregada.
    assert!(
        (3..=6).contains(&corrida.escolhas_diretas),
        "{} escolhas diretas",
        corrida.escolhas_diretas
    );
    assert_eq!(corrida.escolhas_pelo_relay, 0);
    assert!(
        corrida.decorrido >= Duration::from_millis(100) + PROBE_GRACE,
        "{:?}",
        corrida.decorrido
    );
    assert!(
        corrida.decorrido < Duration::from_millis(1500),
        "{:?}",
        corrida.decorrido
    );

    // O direto responde 700 ms depois: a espera de 300 ms fecha com o relay, a escolha vai a B
    // dentro de ChannelData, e a resposta direta que chega na carência não muda a escolha.
    let (corrida, _) = with_fake_turn(HONEST, |servidor| {
        against_a_manual_peer(
            servidor,
            Duration::from_millis(700),
            Duration::from_millis(550),
        )
    })
    .await;
    let escolhido = corrida.escolhido.expect("A não escolheu caminho");
    assert_eq!(escolhido.remote, corrida.relay_b);
    assert!(
        corrida.respondida_na_carencia,
        "A parou de responder antes do fim da carência"
    );
    assert!(
        (3..=6).contains(&corrida.escolhas_pelo_relay),
        "{} escolhas pelo relay",
        corrida.escolhas_pelo_relay
    );
    assert_eq!(corrida.escolhas_diretas, 0);
    assert!(
        corrida.decorrido >= BETTER_CLASS_WAIT + PROBE_GRACE,
        "{:?}",
        corrida.decorrido
    );
    assert!(
        corrida.decorrido < Duration::from_millis(1500),
        "{:?}",
        corrida.decorrido
    );
}

#[tokio::test]
async fn probe_gives_up_after_the_window() {
    let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    // Um socket aberto que nunca responde: nem resposta, nem ICMP de porta fechada.
    let mudo = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let local = [Candidate {
        kind: CandidateKind::Direct4,
        addr: socket.local_addr().unwrap(),
    }];
    let remoto = [Candidate {
        kind: CandidateKind::Direct4,
        addr: mudo.local_addr().unwrap(),
    }];
    // Sem contato nenhum, a paciência (aqui igual à janela) acaba e a sonda desiste.
    let inicio = Instant::now();
    let escolhido = probe(
        socket,
        spec(Role::Host, PROBE_WINDOW),
        &local,
        &remoto,
        None,
    )
    .await;
    let decorrido = inicio.elapsed();
    assert_eq!(escolhido, None);
    assert!(decorrido >= PROBE_WINDOW, "{decorrido:?}");
    assert!(decorrido < Duration::from_secs(4), "{decorrido:?}");

    // As sondas que chegaram são os 16 bytes do nonce, uma rodada a cada 200 ms.
    let mut sondas = 0;
    let mut buf = [0u8; 64];
    while let Ok(Ok((n, _))) =
        tokio::time::timeout(Duration::from_millis(100), mudo.recv_from(&mut buf)).await
    {
        assert_eq!(&buf[..n], &NONCE[..]);
        sondas += 1;
    }
    assert!((10..=16).contains(&sondas), "{sondas} sondas");
}

#[tokio::test]
async fn gather_without_relay_credentials_has_no_relay_candidate() {
    let (levantado, decorrido, proprio) = with_fake_server(
        |servidor| answer_bindings_with_the_origin(servidor, 2),
        |stun| async move {
            let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
            let proprio = socket.local_addr().unwrap();
            // O mesmo servidor duas vezes: as duas respostas chegam da mesma origem e o leitor
            // clona cada uma para as duas caixas; sem o clone, um dos Binding esperaria o
            // orçamento inteiro. Um nome sem porta não resolve e é pulado.
            let servidores = [stun.to_string(), stun.to_string(), "sem-porta".to_owned()];
            let inicio = Instant::now();
            let levantado = gather(socket, &servidores, None, false, BUDGET).await;
            (levantado, inicio.elapsed(), proprio)
        },
    )
    .await;
    assert!(levantado.relay.is_none());
    let candidatos = levantado.candidates;
    assert!(
        candidatos.iter().all(|c| c.kind != CandidateKind::Relay),
        "{candidatos:?}"
    );
    // O socket é IPv4: nenhum candidato IPv6, e todos na porta do socket.
    assert!(
        candidatos.iter().all(|c| c.kind == CandidateKind::Direct4),
        "{candidatos:?}"
    );
    assert!(
        candidatos.iter().all(|c| c.addr.port() == proprio.port()),
        "{candidatos:?}"
    );
    // O refletido (o servidor falso vê o socket no loopback) aparece uma vez só.
    let refletido = Candidate {
        kind: CandidateKind::Direct4,
        addr: proprio,
    };
    assert_eq!(
        candidatos.iter().filter(|c| **c == refletido).count(),
        1,
        "{candidatos:?}"
    );
    assert!(decorrido < Duration::from_secs(1), "{decorrido:?}");
}

#[tokio::test]
async fn gather_relay_only_publishes_only_the_relay() {
    let (resultado, relatorio) = with_fake_turn(HONEST, |servidor| async move {
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let proprio = socket.local_addr().unwrap();
        // Um STUN que não pode ser consultado e um TURN mudo antes do falso: TLS e TCP são
        // pulados, o mudo gasta a fatia dele do orçamento e o falso aloca.
        let stun = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let mudo = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let urls = vec![
            "turns:127.0.0.1:5349?transport=tcp".to_owned(),
            format!("turn:{servidor}?transport=tcp"),
            format!("turn:{}?transport=udp", mudo.local_addr().unwrap()),
            format!("turn:{servidor}?transport=udp"),
        ];
        let servidores = [stun.local_addr().unwrap().to_string()];
        let levantado = gather(
            Arc::clone(&socket),
            &servidores,
            Some(&credentials(urls)),
            true,
            BUDGET,
        )
        .await;

        // O leitor do levantamento já saiu: o datagrama de um terceiro chega ao teste.
        let terceiro = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        terceiro.send_to(b"depois", proprio).await.unwrap();
        let mut buf = [0u8; 64];
        let (n, origem) = tokio::time::timeout(DEADLINE, socket.recv_from(&mut buf))
            .await
            .expect("o datagrama do terceiro não chegou ao socket")
            .unwrap();
        let depois = (origem, buf[..n].to_vec());
        let quieto =
            tokio::time::timeout(Duration::from_millis(200), stun.recv_from(&mut buf)).await;
        (
            levantado,
            servidor,
            depois,
            terceiro.local_addr().unwrap(),
            quieto.is_err(),
        )
    })
    .await;
    let (levantado, servidor, depois, terceiro, stun_quieto) = resultado;
    let relay = levantado.relay.expect("o servidor TURN falso não alocou");
    assert_eq!(
        levantado.candidates,
        vec![Candidate {
            kind: CandidateKind::Relay,
            addr: relay.relayed
        }]
    );
    assert!(relay.relayed.ip().is_loopback());
    assert_ne!(relay.relayed, servidor);
    assert_eq!(relay.server, servidor);
    assert_eq!(
        relay.lifetime,
        Duration::from_secs(u64::from(GRANTED_LIFETIME))
    );
    assert_eq!(relatorio.challenges, 1);
    assert_eq!(relatorio.allocations, 1);
    assert!(stun_quieto, "o STUN foi consultado com relay_only");
    assert_eq!(depois, (terceiro, b"depois".to_vec()));
}

/// Socket dual-stack `[::]:0` com `IPV6_V6ONLY` desligado, como o da partida; `None` numa máquina
/// sem IPv6.
fn dual_stack_socket() -> Option<Arc<UdpSocket>> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    socket.set_only_v6(false).ok()?;
    socket
        .bind(&SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)).into())
        .ok()?;
    socket.set_nonblocking(true).ok()?;
    UdpSocket::from_std(socket.into()).ok().map(Arc::new)
}

#[tokio::test]
async fn dual_stack_socket_reaches_ipv4_servers_and_peers() {
    let Some(socket) = dual_stack_socket() else {
        eprintln!("sem IPv6 nesta máquina: o socket dual-stack não é testado");
        return;
    };
    let porta = socket.local_addr().unwrap().port();
    let proprio = Candidate {
        kind: CandidateKind::Direct4,
        addr: SocketAddr::from(([127, 0, 0, 1], porta)),
    };

    // O pedido ao STUN IPv4 sai pelo endereço mapeado; a resposta chega de `::ffff:127.0.0.1` e
    // o leitor a entrega pela origem canônica. O refletido sai como o IPv4 que é.
    let levantado = with_fake_server(answer_with_the_origin, |stun| {
        let socket = Arc::clone(&socket);
        async move { gather(socket, &[stun.to_string()], None, false, BUDGET).await }
    })
    .await;
    assert!(
        levantado.candidates.contains(&proprio),
        "{:?}",
        levantado.candidates
    );

    // A sonda entre o convidado no socket dual-stack e um host num socket IPv4: cada lado
    // reconhece o outro pela origem canônica (a escolha do host chega de `::ffff:127.0.0.1`) e
    // responde pelo endereço que o socket dele alcança.
    let outro = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let do_outro = Candidate {
        kind: CandidateKind::Direct4,
        addr: outro.local_addr().unwrap(),
    };
    let (aqui, la) = ([proprio], [do_outro]);
    let (daqui, de_la) = tokio::join!(
        probe(
            Arc::clone(&socket),
            spec(Role::Guest, PATIENCE),
            &aqui,
            &la,
            None
        ),
        probe(
            Arc::clone(&outro),
            spec(Role::Host, PATIENCE),
            &la,
            &aqui,
            None
        ),
    );
    let daqui = daqui.expect("o socket dual-stack não escolheu caminho");
    let de_la = de_la.expect("o socket IPv4 não escolheu caminho");
    assert_eq!((daqui.local, daqui.remote), (proprio, do_outro));
    assert_eq!((de_la.local, de_la.remote), (do_outro, proprio));
}

/// O que o host feito à mão viu enquanto a sonda do convidado rodava.
struct FollowRun {
    escolhido: Option<Selected>,
    /// Da escolha mandada até a sonda do convidado devolver.
    depois_da_escolha: Duration,
    /// Sondas que chegaram a H1 mais de 50 ms depois da escolha.
    sondas_h1_depois: u32,
    /// Sondas que chegaram a H2 depois da escolha.
    sondas_h2_depois: u32,
    proprio: Candidate,
    h1: Candidate,
    h2: Candidate,
}

/// Quanto H2 demora para responder uma sonda.
const H2_DELAY: Duration = Duration::from_millis(100);

/// A sonda de um convidado contra um host feito à mão com dois candidatos diretos: H1 responde as
/// sondas na hora; H2 responde com 100 ms de atraso se `h2_responde`, e é de H2 que sai a escolha,
/// 350 ms depois do início.
async fn against_a_manual_host(h2_responde: bool) -> FollowRun {
    let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let h1 = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let h2 = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let direto = |addr| Candidate {
        kind: CandidateKind::Direct4,
        addr,
    };
    let proprio = direto(socket.local_addr().unwrap());
    let (c1, c2) = (
        direto(h1.local_addr().unwrap()),
        direto(h2.local_addr().unwrap()),
    );
    let (local, remoto) = ([proprio], [c1, c2]);

    let inicio = Instant::now();
    let escolha_enviada: Cell<Option<Instant>> = Cell::new(None);
    let mut sondas_h1_depois = 0;
    let mut sondas_h2_depois = 0;
    let host = async {
        let (mut buf1, mut buf2) = ([0u8; 64], [0u8; 64]);
        let mut escolha = pin!(tokio::time::sleep_until(
            (inicio + Duration::from_millis(350)).into()
        ));
        loop {
            tokio::select! {
                Ok((n, origem)) = h1.recv_from(&mut buf1) => {
                    if buf1[..n] == NONCE {
                        h1.send_to(&REPLY, origem).await.unwrap();
                        let tarde = escolha_enviada
                            .get()
                            .is_some_and(|t| t.elapsed() > Duration::from_millis(50));
                        sondas_h1_depois += u32::from(tarde);
                    }
                }
                Ok((n, origem)) = h2.recv_from(&mut buf2) => {
                    if buf2[..n] == NONCE {
                        sondas_h2_depois += u32::from(escolha_enviada.get().is_some());
                        if h2_responde {
                            let h2 = Arc::clone(&h2);
                            tokio::spawn(async move {
                                tokio::time::sleep(H2_DELAY).await;
                                let _ = h2.send_to(&REPLY, origem).await;
                            });
                        }
                    }
                }
                () = &mut escolha, if escolha_enviada.get().is_none() => {
                    h2.send_to(&CHOICE, proprio.addr).await.unwrap();
                    escolha_enviada.set(Some(Instant::now()));
                }
            }
        }
    };
    let escolhido = tokio::select! {
        escolhido = probe(
            Arc::clone(&socket),
            spec(Role::Guest, PATIENCE),
            &local,
            &remoto,
            None,
        ) => escolhido,
        _ = host => unreachable!("o host feito à mão não para"),
    };
    let devolvido = Instant::now();
    let enviada = escolha_enviada
        .get()
        .expect("o host feito à mão não mandou a escolha");
    FollowRun {
        escolhido,
        depois_da_escolha: devolvido - enviada,
        sondas_h1_depois,
        sondas_h2_depois,
        proprio,
        h1: c1,
        h2: c2,
    }
}

#[tokio::test]
async fn guest_follows_the_host_choice() {
    // H1 responde primeiro, mas a escolha sai de H2: o convidado segue H2 com o RTT que ele mesmo já
    // tinha medido para H2 (os 100 ms de atraso, não o RTT de H1), e devolve na hora, sem esperar
    // uma medição nova, que levaria os mesmos 100 ms.
    let corrida = against_a_manual_host(true).await;
    let escolhido = corrida.escolhido.expect("o convidado não seguiu a escolha");
    assert_eq!(escolhido.remote, corrida.h2);
    assert_ne!(escolhido.remote, corrida.h1);
    assert_eq!(escolhido.local, corrida.proprio);
    assert_eq!(escolhido.local.kind, escolhido.remote.kind);
    assert!(escolhido.rtt > Duration::ZERO, "{escolhido:?}");
    assert!(
        escolhido.rtt >= H2_DELAY,
        "o RTT não é o de H2: {escolhido:?}"
    );
    assert!(
        corrida.depois_da_escolha < Duration::from_millis(60),
        "{:?}",
        corrida.depois_da_escolha
    );

    // H2 nunca respondeu: o convidado segue a escolha mesmo assim, sonda só H2 por mais 300 ms
    // atrás de um RTT e, sem resposta, devolve RTT zero, que quer dizer "não medido".
    let corrida = against_a_manual_host(false).await;
    let escolhido = corrida.escolhido.expect("o convidado não seguiu a escolha");
    assert_eq!(escolhido.remote, corrida.h2);
    assert_eq!(escolhido.local, corrida.proprio);
    assert_eq!(escolhido.rtt, Duration::ZERO);
    assert!(
        corrida.depois_da_escolha >= BETTER_CLASS_WAIT,
        "{:?}",
        corrida.depois_da_escolha
    );
    assert!(
        corrida.depois_da_escolha < BETTER_CLASS_WAIT + Duration::from_millis(300),
        "{:?}",
        corrida.depois_da_escolha
    );
    assert!(corrida.sondas_h2_depois >= 1, "H2 não foi mais sondado");
    assert_eq!(corrida.sondas_h1_depois, 0, "H1 seguiu sendo sondado");
}

#[tokio::test]
async fn guest_without_a_choice_gives_up_after_the_wait() {
    // Um host feito à mão que só responde a partir de 500 ms e nunca manda a escolha: o convidado
    // desiste 3,8 s depois do primeiro contato, não do início.
    let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let host = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let local = [Candidate {
        kind: CandidateKind::Direct4,
        addr: socket.local_addr().unwrap(),
    }];
    let remoto = [Candidate {
        kind: CandidateKind::Direct4,
        addr: host.local_addr().unwrap(),
    }];
    let inicio = Instant::now();
    let primeiro_contato: Cell<Option<Instant>> = Cell::new(None);
    let responder = async {
        let mut buf = [0u8; 64];
        loop {
            let (n, origem) = host.recv_from(&mut buf).await.unwrap();
            if buf[..n] == NONCE && inicio.elapsed() >= Duration::from_millis(500) {
                if primeiro_contato.get().is_none() {
                    primeiro_contato.set(Some(Instant::now()));
                }
                host.send_to(&REPLY, origem).await.unwrap();
            }
        }
    };
    let escolhido = tokio::select! {
        escolhido = probe(socket, spec(Role::Guest, PATIENCE), &local, &remoto, None) => escolhido,
        _ = responder => unreachable!("o host feito à mão não para"),
    };
    let devolvido = Instant::now();
    assert_eq!(escolhido, None);
    let contato = primeiro_contato
        .get()
        .expect("o host feito à mão nunca respondeu");
    let espera = PROBE_WINDOW + BETTER_CLASS_WAIT + PROBE_GRACE;
    let depois = devolvido - contato;
    assert!(depois >= espera, "{depois:?}");
    assert!(depois < espera + Duration::from_millis(500), "{depois:?}");
}

/// Dois lados de verdade, só com candidato direto: o lado A, no papel `primeiro`, começa a sondar
/// e o B, no outro papel, entra `atraso` depois. Devolve as duas escolhas, os dois candidatos e
/// quanto A esperou.
async fn late_peer(
    primeiro: Role,
    atraso: Duration,
) -> (
    Option<Selected>,
    Option<Selected>,
    Candidate,
    Candidate,
    Duration,
) {
    let a = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let b = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
    let direto_a = Candidate {
        kind: CandidateKind::Direct4,
        addr: a.local_addr().unwrap(),
    };
    let direto_b = Candidate {
        kind: CandidateKind::Direct4,
        addr: b.local_addr().unwrap(),
    };
    let segundo = match primeiro {
        Role::Host => Role::Guest,
        Role::Guest => Role::Host,
    };
    let (local_a, local_b) = ([direto_a], [direto_b]);
    let inicio = Instant::now();
    let ((por_a, espera_a), por_b) = tokio::join!(
        async {
            let escolhido = probe(
                Arc::clone(&a),
                spec(primeiro, PATIENCE),
                &local_a,
                &local_b,
                None,
            )
            .await;
            (escolhido, inicio.elapsed())
        },
        async {
            tokio::time::sleep(atraso).await;
            probe(
                Arc::clone(&b),
                spec(segundo, PATIENCE),
                &local_b,
                &local_a,
                None,
            )
            .await
        },
    );
    (por_a, por_b, direto_a, direto_b, espera_a)
}

#[tokio::test]
async fn probe_waits_patiently_for_a_late_peer() {
    // O convidado entra 1,5 s depois do host: com 5 s de paciência, o host espera e os dois
    // escolhem o mesmo caminho.
    let atraso = Duration::from_millis(1500);
    let (por_a, por_b, direto_a, direto_b, espera_a) = late_peer(Role::Host, atraso).await;
    let por_a = por_a.expect("o host não escolheu caminho");
    let por_b = por_b.expect("o convidado não escolheu caminho");
    assert_eq!(por_a.remote.kind, por_b.remote.kind);
    assert_eq!((por_a.local, por_a.remote), (direto_a, direto_b));
    assert_eq!((por_b.local, por_b.remote), (direto_b, direto_a));
    assert!(espera_a >= atraso, "{espera_a:?}");
}

#[tokio::test]
async fn host_waits_past_the_window_for_a_late_guest() {
    // O host sonda primeiro e o convidado só entra 3,5 s depois, além da janela de 3 s: a janela do
    // host conta do primeiro contato, então ele ainda está esperando quando o convidado chega.
    let atraso = Duration::from_millis(3500);
    let (por_a, por_b, direto_a, direto_b, espera_a) = late_peer(Role::Host, atraso).await;
    let por_a = por_a.expect("o host desistiu antes do convidado chegar");
    let por_b = por_b.expect("o convidado não escolheu caminho");
    assert_eq!((por_a.local, por_a.remote), (direto_a, direto_b));
    assert_eq!((por_b.local, por_b.remote), (direto_b, direto_a));
    assert!(espera_a >= atraso, "{espera_a:?}");
}

#[tokio::test]
async fn guest_waits_past_the_window_for_a_late_host() {
    // A ordem da partida de verdade, com um atraso maior que a janela: o convidado cola o código e
    // sonda na hora, e o host só cola o código do convidado 3,5 s depois. A janela de 3 s conta do
    // primeiro contato, então o convidado ainda está esperando quando o host chega.
    let atraso = Duration::from_millis(3500);
    let (por_a, por_b, direto_a, direto_b, espera_a) = late_peer(Role::Guest, atraso).await;
    let por_a = por_a.expect("o convidado desistiu antes do host chegar");
    let por_b = por_b.expect("o host não escolheu caminho");
    assert_eq!((por_a.local, por_a.remote), (direto_a, direto_b));
    assert_eq!((por_b.local, por_b.remote), (direto_b, direto_a));
    assert!(espera_a >= atraso, "{espera_a:?}");
}
