//! FFmpeg do alimentador: confere os codecs, monta a linha de comando e cuida do processo.
//!
//! O FFmpeg lê a imagem pelo `stdin`, o som por uma porta TCP local e devolve RTP em
//! portas locais. A linha de comando só tem portas locais, sem segredo nenhum.

use crate::{FeedError, FeedParams};
use log::{debug, warn};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// Flag do Windows que impede o FFmpeg de abrir uma janela de console.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Quais dos dois codecs necessários o FFmpeg tem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodecCheck {
    /// O FFmpeg tem o `libx264`.
    pub libx264: bool,
    /// O FFmpeg tem o `libopus`.
    pub libopus: bool,
}

impl CodecCheck {
    /// Os dois codecs estão presentes.
    pub fn ok(self) -> bool {
        self.libx264 && self.libopus
    }
}

/// Lê a saída de `ffmpeg -encoders`: conta só a linha cujo segundo campo é exatamente o nome do codec.
pub fn parse_encoders(listing: &str) -> CodecCheck {
    let mut check = CodecCheck {
        libx264: false,
        libopus: false,
    };
    for line in listing.lines() {
        match line.split_whitespace().nth(1) {
            Some("libx264") => check.libx264 = true,
            Some("libopus") => check.libopus = true,
            _ => {}
        }
    }
    check
}

fn spawn_error(e: &std::io::Error) -> FeedError {
    if e.kind() == ErrorKind::NotFound {
        FeedError::NoEncoder
    } else {
        FeedError::Spawn(e.kind())
    }
}

/// Quanto a conferência dos codecs espera pelo FFmpeg antes de matá-lo.
pub const CODEC_CHECK_DEADLINE: Duration = Duration::from_secs(5);

/// Quanto se espera, depois que o processo saiu, pelo que ele escreveu no cano.
const OUTPUT_GRACE: Duration = Duration::from_secs(1);

/// Intervalo entre duas olhadas no processo enquanto se espera pelo fim dele.
const POLL: Duration = Duration::from_millis(10);

/// Roda `ffmpeg -hide_banner -encoders`, sem janela, e confere os codecs. Um FFmpeg que não
/// responde em `CODEC_CHECK_DEADLINE` é morto e a conferência falha com `EncoderDidNotStart`.
/// O resultado certo fica guardado por caminho (mais a data de modificação do arquivo): as
/// conferências seguintes não rodam o FFmpeg de novo.
pub fn check_codecs(ffmpeg: &Path) -> Result<CodecCheck, FeedError> {
    check_codecs_cached(ffmpeg, |path| {
        let mut cmd = Command::new(path);
        cmd.args(["-hide_banner", "-encoders"])
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = run_with_deadline(cmd, CODEC_CHECK_DEADLINE)?;
        Ok(parse_encoders(&String::from_utf8_lossy(&out)))
    })
}

/// Chave do cache: o caminho e, quando o arquivo existe, a data em que foi modificado (um
/// FFmpeg trocado no mesmo caminho é conferido de novo).
type CodecKey = (PathBuf, Option<SystemTime>);

/// O cache do processo. Só guarda conferências que deram certo.
static CODEC_CACHE: Mutex<Option<HashMap<CodecKey, CodecCheck>>> = Mutex::new(None);

/// Devolve o resultado guardado para o caminho ou roda `run` e guarda o que ele devolver, se
/// for `Ok`. Um `Err` nunca fica no cache: a próxima chamada tenta de novo. A trava não fica
/// segura enquanto `run` roda, então duas conferências do mesmo caminho ao mesmo tempo podem
/// rodar as duas.
fn check_codecs_cached(
    ffmpeg: &Path,
    run: impl FnOnce(&Path) -> Result<CodecCheck, FeedError>,
) -> Result<CodecCheck, FeedError> {
    let modified = std::fs::metadata(ffmpeg)
        .and_then(|meta| meta.modified())
        .ok();
    let key: CodecKey = (ffmpeg.to_path_buf(), modified);
    let cached = {
        let guard = CODEC_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().and_then(|map| map.get(&key).copied())
    };
    if let Some(check) = cached {
        return Ok(check);
    }
    let check = run(ffmpeg)?;
    let mut guard = CODEC_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(HashMap::new).insert(key, check);
    Ok(check)
}

/// Roda o comando com o `stdout` em cano e devolve o que ele escreveu, esperando no máximo
/// `deadline`. Passado o prazo o processo é morto e recolhido, e o resultado é
/// `EncoderDidNotStart`.
fn run_with_deadline(mut cmd: Command, deadline: Duration) -> Result<Vec<u8>, FeedError> {
    cmd.stdout(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| spawn_error(&e))?;
    collect_with_deadline(&mut child, deadline)
}

/// A espera de `run_with_deadline`, sobre um processo já iniciado com o `stdout` em cano. Uma
/// thread lê o cano até o fim, para que um FFmpeg que escreve muito não trave no cano cheio.
/// Quando esta função volta, o processo já terminou e foi recolhido, de um jeito ou de outro.
fn collect_with_deadline(child: &mut Child, deadline: Duration) -> Result<Vec<u8>, FeedError> {
    let Some(mut stdout) = child.stdout.take() else {
        kill_and_reap(child);
        return Err(FeedError::Spawn(ErrorKind::Other));
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::Builder::new()
        .name("live-feed-codec-check".into())
        .spawn(move || {
            let mut out = Vec::new();
            let _ = std::io::Read::read_to_end(&mut stdout, &mut out);
            let _ = tx.send(out);
        });
    if let Err(e) = reader {
        kill_and_reap(child);
        return Err(FeedError::Spawn(e.kind()));
    }
    let limit = Instant::now() + deadline;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {}
            Err(_) => {
                kill_and_reap(child);
                return Err(FeedError::EncoderDidNotStart);
            }
        }
        if Instant::now() >= limit {
            kill_and_reap(child);
            return Err(FeedError::EncoderDidNotStart);
        }
        std::thread::sleep(POLL);
    }
    // O processo saiu; o que ele escreveu já está no cano. Se um neto herdou o cano e o mantém
    // aberto, a leitura não termina: o resultado é o mesmo de um processo que não respondeu.
    rx.recv_timeout(OUTPUT_GRACE)
        .map_err(|_| FeedError::EncoderDidNotStart)
}

/// Mata o processo e o recolhe. O `wait` volta logo depois de um `kill` aceito.
fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// A linha de comando do FFmpeg: imagem pelo `stdin`, som pela porta TCP local, RTP nas portas dadas.
///
/// Cada trilha tem o seu multiplexador RTP, com a sua saída: um `tee` só para as duas segura
/// cada quadro de imagem até chegar o som do mesmo instante, e a imagem sai em grupos de dois
/// ou três quadros. Com saídas separadas, cada pacote sai assim que o seu codificador o entrega.
/// Todas as saídas são RTP, e por isso o FFmpeg escreve um SDP no `stdout`, que `spawn_encoder`
/// descarta.
pub fn encoder_args(
    p: &FeedParams,
    sound_port: u16,
    video_rtp: u16,
    audio_rtp: u16,
) -> Vec<String> {
    let size = format!("{}x{}", p.width, p.height);
    let fps = p.fps.to_string();
    let kbps = format!("{}k", p.video_kbps);
    let bufsize = format!("{}k", p.video_kbps * 2);
    let video_out = format!("rtp://127.0.0.1:{video_rtp}?pkt_size=1200");
    let audio_out = format!("rtp://127.0.0.1:{audio_rtp}?pkt_size=1200");
    let mut args: Vec<String> = Vec::new();
    let mut add = |items: &[&str]| args.extend(items.iter().map(|s| s.to_string()));
    add(&["-hide_banner", "-loglevel", "warning"]);
    add(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size]);
    add(&["-framerate", &fps, "-i", "pipe:0"]);
    add(&["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"]);
    add(&[&format!("tcp://127.0.0.1:{sound_port}")]);
    add(&[
        "-map",
        "0:v:0",
        "-c:v",
        "libx264",
        "-profile:v",
        "baseline",
        "-pix_fmt",
        "yuv420p",
    ]);
    add(&["-preset", "veryfast", "-tune", "zerolatency"]);
    add(&[
        "-bf",
        "0",
        "-g",
        &fps,
        "-keyint_min",
        &fps,
        "-sc_threshold",
        "0",
    ]);
    add(&["-b:v", &kbps, "-maxrate", &kbps, "-bufsize", &bufsize]);
    add(&["-f", "rtp", "-payload_type", "96", &video_out]);
    add(&[
        "-map", "1:a:0", "-c:a", "libopus", "-ar", "48000", "-ac", "2",
    ]);
    add(&["-b:a", &format!("{}k", p.audio_kbps)]);
    add(&["-f", "rtp", "-payload_type", "111", &audio_out]);
    args
}

/// O processo do FFmpeg, visto pelo alimentador.
pub(crate) trait Encoder: Send {
    /// `Some(código)` quando o processo já saiu.
    fn exited(&mut self) -> Option<Option<i32>>;
    /// Mata o processo e o recolhe. Depois de um `kill` aceito espera o fim do processo, que
    /// vem logo; se o sistema recusa matar, olha uma vez, sem esperar. Quem chama pode segurar a
    /// trava do processo.
    fn kill(&mut self);
}

/// As três pontas do FFmpeg: a imagem, a porta do som e o processo.
pub(crate) struct EncoderIo {
    /// Escreve os quadros RGBA no `stdin` do FFmpeg.
    pub picture: Box<dyn Write + Send>,
    /// Porta local onde o FFmpeg vai buscar o som.
    pub sound: TcpListener,
    /// O processo, para vigiar e matar.
    pub process: Box<dyn Encoder>,
}

/// O processo real. Soltar o valor mata e recolhe o FFmpeg.
struct FfmpegProcess {
    child: Child,
}

impl Encoder for FfmpegProcess {
    fn exited(&mut self) -> Option<Option<i32>> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.code()),
            Ok(None) => None,
            Err(_) => Some(None),
        }
    }

    /// Com o processo morto (ou já encerrado, o que não é erro), espera o fim dele, que vem
    /// logo. Se o sistema recusa matar, não espera: um `wait` aí poderia não voltar nunca,
    /// com a trava do processo segura. Só recolhe, com `try_wait`, um processo que já tenha
    /// saído; um que continue vivo fica sem ser recolhido.
    fn kill(&mut self) {
        match self.child.kill() {
            Ok(()) => {
                let _ = self.child.wait();
            }
            Err(_) => {
                let _ = self.child.try_wait();
            }
        }
    }
}

impl Drop for FfmpegProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Sobe o FFmpeg com `stdin` em cano, `stdout` descartado e `stderr` no log.
pub(crate) fn spawn_encoder(
    ffmpeg: &Path,
    p: &FeedParams,
    video_rtp: u16,
    audio_rtp: u16,
) -> Result<EncoderIo, FeedError> {
    let sound = TcpListener::bind("127.0.0.1:0").map_err(|e| FeedError::SoundPort(e.kind()))?;
    let sound_port = sound
        .local_addr()
        .map_err(|e| FeedError::SoundPort(e.kind()))?
        .port();
    let args = encoder_args(p, sound_port, video_rtp, audio_rtp);
    debug!(target: "live_feed::ffmpeg", "linha de comando: {args:?}");

    let mut cmd = Command::new(ffmpeg);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| spawn_error(&e))?;
    let stdin = child.stdin.take();
    let stderr = child.stderr.take();
    // Daqui em diante, qualquer saída antecipada solta o processo e o mata.
    let process = FfmpegProcess { child };
    let Some(stdin) = stdin else {
        return Err(FeedError::Spawn(ErrorKind::Other));
    };
    if let Some(stderr) = stderr {
        let spawned = std::thread::Builder::new()
            .name("live-feed-ffmpeg-log".into())
            .spawn(move || log_stderr(stderr));
        if let Err(e) = spawned {
            return Err(FeedError::Spawn(e.kind()));
        }
    }
    Ok(EncoderIo {
        picture: Box::new(stdin),
        sound,
        process: Box::new(process),
    })
}

/// Lê o `stderr` linha a linha até o cano fechar e registra no log.
fn log_stderr(stderr: std::process::ChildStderr) {
    for raw in BufReader::new(stderr).split(b'\n') {
        let Ok(raw) = raw else { break };
        let line = String::from_utf8_lossy(&raw);
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if line.contains("Guessed Channel Layout") {
            debug!(target: "live_feed::ffmpeg", "{line}");
        } else {
            warn!(target: "live_feed::ffmpeg", "{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FeedError, FeedParams};
    use std::net::UdpSocket;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    const LISTING: &str = " V....D libx264              libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)\n V....D libx264rgb           libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 RGB (codec h264)\n A..X.D opus                 Opus\n A....D libopus              libopus Opus (codec opus)\n";

    fn ffmpeg_bin() -> PathBuf {
        std::env::var_os("FFMPEG_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("ffmpeg"))
    }

    #[test]
    fn finds_both_codecs() {
        assert_eq!(
            parse_encoders(LISTING),
            CodecCheck {
                libx264: true,
                libopus: true
            }
        );
    }

    #[test]
    fn lookalikes_do_not_count() {
        let only: String = LISTING
            .lines()
            .filter(|l| l.contains("libx264rgb") || l.contains(" opus "))
            .map(|l| format!("{l}\n"))
            .collect();
        let none = CodecCheck {
            libx264: false,
            libopus: false,
        };
        assert_eq!(parse_encoders(&only), none);
        assert_eq!(parse_encoders(""), none);
        assert!(!none.ok());
    }

    fn words(s: &str) -> Vec<String> {
        s.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn encoder_args_have_one_rtp_output_per_track() {
        let args = encoder_args(&FeedParams::recommended(), 5004, 6000, 6002);
        let pos = |needle: &str| args.iter().position(|a| a == needle).expect(needle);
        let video = pos("rtp://127.0.0.1:6000?pkt_size=1200");
        let audio = pos("rtp://127.0.0.1:6002?pkt_size=1200");
        assert!(args.iter().all(|a| !a.contains("tee")));
        assert!(pos("0:v:0") < video && video < pos("1:a:0") && pos("1:a:0") < audio);
        assert_eq!(args[video - 1], "96");
        assert_eq!(args[audio - 1], "111");
        assert_eq!(args.iter().filter(|a| *a == "rtp").count(), 2);
    }

    #[test]
    fn args_are_the_measured_command() {
        let mut want = Vec::new();
        for line in [
            "-hide_banner -loglevel warning",
            "-f rawvideo -pix_fmt rgba -s 1280x720 -framerate 30 -i pipe:0",
            "-f s16le -ar 48000 -ac 2 -i tcp://127.0.0.1:5000",
            "-map 0:v:0 -c:v libx264 -profile:v baseline -pix_fmt yuv420p -preset veryfast -tune zerolatency",
            "-bf 0 -g 30 -keyint_min 30 -sc_threshold 0 -b:v 2500k -maxrate 2500k -bufsize 5000k",
            "-f rtp -payload_type 96 rtp://127.0.0.1:6000?pkt_size=1200",
            "-map 1:a:0 -c:a libopus -ar 48000 -ac 2 -b:a 96k",
            "-f rtp -payload_type 111 rtp://127.0.0.1:6002?pkt_size=1200",
        ] {
            want.extend(words(line));
        }
        assert_eq!(
            encoder_args(&FeedParams::recommended(), 5000, 6000, 6002),
            want
        );
    }

    #[test]
    fn other_params_reach_the_command() {
        let p = FeedParams {
            width: 640,
            height: 360,
            fps: 25,
            video_kbps: 1000,
            audio_kbps: 64,
        };
        let args = encoder_args(&p, 5000, 6000, 6002);
        for pair in [
            ["-s", "640x360"],
            ["-framerate", "25"],
            ["-g", "25"],
            ["-keyint_min", "25"],
            ["-b:v", "1000k"],
            ["-maxrate", "1000k"],
            ["-bufsize", "2000k"],
            ["-b:a", "64k"],
        ] {
            assert!(
                args.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1]),
                "faltou {pair:?} em {args:?}"
            );
        }
    }

    #[test]
    fn missing_binary_is_no_encoder() {
        let nope = Path::new("definitely-not-a-real-ffmpeg-binary");
        assert_eq!(check_codecs(nope), Err(FeedError::NoEncoder));
        assert!(matches!(
            spawn_encoder(nope, &FeedParams::recommended(), 6000, 6002),
            Err(FeedError::NoEncoder)
        ));
    }

    #[test]
    fn the_codec_check_is_cached_per_path() {
        let runs = std::cell::Cell::new(0u32);
        let ok = CodecCheck {
            libx264: true,
            libopus: true,
        };
        let count_and_succeed = |_: &Path| {
            runs.set(runs.get() + 1);
            Ok(ok)
        };
        let a = Path::new("cached-per-path-test-a");
        let b = Path::new("cached-per-path-test-b");
        assert_eq!(check_codecs_cached(a, count_and_succeed), Ok(ok));
        assert_eq!(check_codecs_cached(a, count_and_succeed), Ok(ok));
        assert_eq!(runs.get(), 1);
        assert_eq!(check_codecs_cached(b, count_and_succeed), Ok(ok));
        assert_eq!(runs.get(), 2);

        // Um erro não fica guardado: a próxima chamada roda de novo.
        let c = Path::new("cached-per-path-test-c");
        let failures = std::cell::Cell::new(0u32);
        let fail = |_: &Path| {
            failures.set(failures.get() + 1);
            Err(FeedError::EncoderDidNotStart)
        };
        assert_eq!(
            check_codecs_cached(c, fail),
            Err(FeedError::EncoderDidNotStart)
        );
        assert_eq!(
            check_codecs_cached(c, fail),
            Err(FeedError::EncoderDidNotStart)
        );
        assert_eq!(failures.get(), 2);
        assert_eq!(check_codecs_cached(c, count_and_succeed), Ok(ok));
        assert_eq!(runs.get(), 3);
    }

    /// Variável com que o teste do prazo liga o filho que dorme: sem ela, o teste auxiliar
    /// volta na hora e uma rodada com `--ignored` não dorme 30 s.
    const HANG_ENV: &str = "LIVE_FEED_TEST_HANG";

    /// Roda só como filho de `a_command_that_hangs_is_killed_at_the_deadline`.
    #[test]
    #[ignore]
    fn hang_helper_sleeps_when_asked() {
        if std::env::var_os(HANG_ENV).is_some() {
            std::thread::sleep(Duration::from_secs(30));
        }
    }

    fn hanging_command() -> Command {
        let mut cmd = Command::new(std::env::current_exe().expect("executável de teste"));
        cmd.args([
            "--ignored",
            "--exact",
            "encoder::tests::hang_helper_sleeps_when_asked",
        ])
        .env(HANG_ENV, "1");
        cmd
    }

    #[test]
    fn a_command_that_hangs_is_killed_at_the_deadline() {
        let started = Instant::now();
        let result = run_with_deadline(hanging_command(), Duration::from_millis(300));
        assert_eq!(result.err(), Some(FeedError::EncoderDidNotStart));
        assert!(started.elapsed() < Duration::from_secs(2), "passou do teto");

        // O filho que o prazo alcançou já terminou e foi recolhido.
        let mut cmd = hanging_command();
        cmd.stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = cmd.spawn().expect("filho");
        let result = collect_with_deadline(&mut child, Duration::from_millis(300));
        assert_eq!(result.err(), Some(FeedError::EncoderDidNotStart));
        assert!(matches!(child.try_wait(), Ok(Some(_))));
    }

    #[test]
    fn a_command_that_ends_in_time_returns_all_its_output() {
        // O próprio executável de teste, listando os testes: termina logo e escreve bastante.
        let mut cmd = Command::new(std::env::current_exe().expect("executável de teste"));
        cmd.arg("--list");
        let out = run_with_deadline(cmd, Duration::from_secs(30)).expect("o comando termina");
        let text = String::from_utf8(out).expect("saída em UTF-8");
        assert!(
            text.contains("encoder::tests::a_command_that_ends_in_time_returns_all_its_output"),
            "faltou este teste na lista: {text}"
        );
        let last = text.trim_end().lines().last().expect("linha de resumo");
        assert!(
            last.contains(" tests, ") && last.ends_with(" benchmarks"),
            "a saída não termina no resumo: {last:?}"
        );
    }

    #[test]
    #[ignore]
    fn real_ffmpeg_lists_both_codecs() {
        let check = check_codecs(&ffmpeg_bin()).expect("ffmpeg roda");
        assert!(check.ok(), "{check:?}");
    }

    #[test]
    #[ignore]
    fn real_ffmpeg_is_killed_and_reaped() {
        let a = UdpSocket::bind("127.0.0.1:0").expect("porta a");
        let b = UdpSocket::bind("127.0.0.1:0").expect("porta b");
        let pa = a.local_addr().expect("addr a").port();
        let pb = b.local_addr().expect("addr b").port();
        let mut io = spawn_encoder(&ffmpeg_bin(), &FeedParams::recommended(), pa, pb)
            .unwrap_or_else(|e| panic!("spawn falhou: {e}"));
        assert_eq!(io.process.exited(), None);
        io.process.kill();
        let deadline = Instant::now() + Duration::from_secs(5);
        while io.process.exited().is_none() {
            assert!(Instant::now() < deadline, "o processo não saiu a tempo");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
