//! A torneira de quadros: o único ponto por onde o app entrega quadros do jogo à transmissão.
//!
//! O app mantém uma torneira a vida inteira e chama `offer` a cada quadro, na thread que
//! apresenta o jogo, haja transmissão ou não. Por isso ela custa quase nada parada (duas
//! leituras atômicas) e, com transmissão, nunca faz essa thread esperar: a cópia vai por um
//! canal de uma posição com `try_send`, e as travas internas só são tomadas com `try_lock`.
//! Quando algo não cabe, o quadro é descartado e contado.
//!
//! A torneira também marca o jogo que desenha pela placa de vídeo: esses jogos não são
//! transmitidos. Um quadro da placa de vídeo liga a marca, e ela vale para a sessão: os caminhos
//! OpenGL e Vulkan do app entregam um quadro de CPU avulso entre duas texturas (a leitura de
//! reserva quando o anel de quadros compartilhados está cheio), e esse quadro não pode
//! apagá-la. No Direct3D 11 o quadro é descartado quando não há vaga, e os quadros de CPU vêm
//! por outro caminho (a cópia pela CPU, enquanto o anel não está em uso). Com a
//! marca ligada, nenhum quadro de CPU é copiado. A marca se desfaz de dois jeitos: `reset_session`
//! (nenhum jogo rodando) ou `GPU_MARK_HEAL_FRAMES` quadros de CPU seguidos, sem nenhum da placa
//! de vídeo no meio.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

use domain::frame_source::{Frame, FrameOrigin};

use crate::{CapturedFrame, FeedError, GPU_MARK_HEAL_FRAMES, LARGE_FRAME_PIXELS};

/// Intervalo mínimo entre cópias de quadros grandes (1/30 s).
const LARGE_FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 30);

/// Estado que só muda quando há transmissão anexada.
struct Slot {
    sender: Option<SyncSender<CapturedFrame>>,
    last_large: Option<Instant>,
}

/// A marca de placa de vídeo e a contagem que a desfaz, num valor só: zero é sem marca; `1 + n`
/// é marca ligada com `n` quadros de CPU vistos desde o último quadro da placa de vídeo. Por
/// serem um valor só, zerar apaga as duas coisas juntas, e nunca sobra contagem sem marca.
const NO_MARK: u32 = 0;
/// A marca acabou de ser ligada: nenhum quadro de CPU desde o último da placa de vídeo.
const FRESH_MARK: u32 = 1;

struct Inner {
    /// Marca de placa de vídeo e contagem (ver `NO_MARK`).
    gpu: AtomicU32,
    attached: AtomicBool,
    dropped: AtomicU64,
    slot: Mutex<Slot>,
}

/// O ponto por onde os quadros do jogo saem para a transmissão. Vive o app inteiro; clonar é barato.
#[derive(Clone)]
pub struct FrameTap {
    inner: Arc<Inner>,
}

impl FrameTap {
    /// Cria uma torneira ociosa, sem transmissão e sem marca de placa de vídeo.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                gpu: AtomicU32::new(NO_MARK),
                attached: AtomicBool::new(false),
                dropped: AtomicU64::new(0),
                slot: Mutex::new(Slot {
                    sender: None,
                    last_large: None,
                }),
            }),
        }
    }

    /// Chamado nos dois pontos de captura, a cada quadro, na thread que apresenta o jogo.
    pub fn offer(&self, frame: &Frame) {
        if self.marks_or_wants(frame) {
            self.copy_at(frame, Instant::now());
        }
    }

    /// Nenhum jogo está rodando: esquece a marca de placa de vídeo e a contagem que a desfaz.
    pub fn reset_session(&self) {
        self.inner.gpu.store(NO_MARK, Ordering::Relaxed);
    }

    /// Esta sessão desenha pela placa de vídeo: um quadro dela chegou desde o último
    /// `reset_session`, e depois dele não vieram `GPU_MARK_HEAL_FRAMES` quadros de CPU seguidos.
    pub fn gpu_session(&self) -> bool {
        self.inner.gpu.load(Ordering::Relaxed) != NO_MARK
    }

    /// Quadros que não couberam na entrega de uma posição.
    pub fn dropped(&self) -> u64 {
        self.inner.dropped.load(Ordering::Relaxed)
    }

    /// Passos 1 e 2: só atômicos, sem relógio, trava nem alocação. `true` se o quadro deve
    /// seguir para a cópia.
    fn marks_or_wants(&self, frame: &Frame) -> bool {
        match frame.origin {
            FrameOrigin::HardwareTexture(_) | FrameOrigin::HardwareVulkanImage(_) => {
                // Liga a marca e zera a contagem de quadros de CPU. Nunca é copiado.
                self.inner.gpu.store(FRESH_MARK, Ordering::Relaxed);
                false
            }
            FrameOrigin::SoftwareRawBuffer { .. } => {
                // Sem marca (o jogo comum), uma leitura atômica e segue como sempre.
                let mark = self.inner.gpu.load(Ordering::Relaxed);
                if mark == NO_MARK {
                    return self.inner.attached.load(Ordering::Acquire);
                }
                // Com marca, o quadro não é copiado nem contado como descartado, inclusive o
                // que completa a contagem e apaga a marca. `cpu_frames` conta os quadros de CPU
                // desde o último da placa de vídeo, este incluído.
                let cpu_frames = mark - FRESH_MARK + 1;
                let next = if cpu_frames >= GPU_MARK_HEAL_FRAMES {
                    NO_MARK
                } else {
                    mark + 1
                };
                // A troca só vale a partir do valor lido: se um `reset_session` ou um quadro da
                // placa de vídeo mudou o valor no meio, ela falha e não escreve nada, sem tentar
                // de novo (a thread do jogo não espera). Assim um zerar atrasado nunca é
                // desfeito, e uma contagem velha nunca cai sobre uma marca nova.
                let _ = self.inner.gpu.compare_exchange(
                    mark,
                    next,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                );
                false
            }
        }
    }

    /// Como `offer`, com a hora dada: os testes de quadro grande controlam o relógio.
    #[cfg(test)]
    fn offer_at(&self, frame: &Frame, now: Instant) {
        if self.marks_or_wants(frame) {
            self.copy_at(frame, now);
        }
    }

    /// Copia o quadro de CPU e o entrega, sem nunca esperar.
    fn copy_at(&self, frame: &Frame, now: Instant) {
        let FrameOrigin::SoftwareRawBuffer {
            data,
            pitch,
            format,
        } = &frame.origin
        else {
            return;
        };
        let meta = &frame.metadata;

        // Nunca espera: trava ocupada conta como canal cheio.
        let mut slot = match self.inner.slot.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => {
                self.inner.dropped.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        let Some(sender) = slot.sender.as_ref() else {
            return;
        };

        let large =
            u64::from(meta.native_width) * u64::from(meta.native_height) > LARGE_FRAME_PIXELS;
        if large {
            if let Some(last) = slot.last_large {
                if now.saturating_duration_since(last) < LARGE_FRAME_INTERVAL {
                    return;
                }
            }
        }

        let captured = CapturedFrame {
            data: data.clone(),
            width: meta.native_width,
            height: meta.native_height,
            pitch: *pitch,
            format: *format,
            aspect_ratio: meta.aspect_ratio,
            rotation_degrees: meta.rotation_degrees,
            single: large,
        };
        match sender.try_send(captured) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => {}
            Err(TrySendError::Full(_)) => {
                self.inner.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
        if large {
            slot.last_large = Some(now);
        }
    }

    pub(crate) fn attach(&self) -> Result<Receiver<CapturedFrame>, FeedError> {
        let mut slot = self.inner.slot.lock().unwrap_or_else(|p| p.into_inner());
        if slot.sender.is_some() {
            return Err(FeedError::Busy);
        }
        let (tx, rx) = sync_channel(1);
        slot.sender = Some(tx);
        slot.last_large = None;
        self.inner.dropped.store(0, Ordering::Relaxed);
        self.inner.attached.store(true, Ordering::Release);
        Ok(rx)
    }

    pub(crate) fn detach(&self) {
        self.inner.attached.store(false, Ordering::Release);
        let mut slot = self.inner.slot.lock().unwrap_or_else(|p| p.into_inner());
        slot.sender = None;
        slot.last_large = None;
    }
}

impl Default for FrameTap {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use domain::frame_source::{
        DmabufPlaneInfo, FrameMetadata, FrameOrigin, GpuTextureHandle, SoftwarePixelFormat,
    };
    use std::sync::mpsc::TryRecvError;

    struct FakeGpu;

    impl GpuTextureHandle for FakeGpu {
        fn slot(&self) -> u32 {
            0
        }
        fn take_plane(&self) -> Option<DmabufPlaneInfo> {
            None
        }
    }

    /// Quadro de GPU de mentira; os testes do alimentador também usam.
    pub(crate) fn gpu_frame() -> Frame {
        Frame {
            origin: FrameOrigin::HardwareTexture(Box::new(FakeGpu)),
            metadata: FrameMetadata {
                native_width: 640,
                native_height: 480,
                aspect_ratio: 1.0,
                rotation_degrees: 0,
            },
        }
    }

    fn cpu_frame(data: Vec<u8>, w: u32, h: u32, pitch: u32) -> Frame {
        Frame {
            origin: FrameOrigin::SoftwareRawBuffer {
                data,
                pitch,
                format: SoftwarePixelFormat::Rgb565,
            },
            metadata: FrameMetadata {
                native_width: w,
                native_height: h,
                aspect_ratio: 1.25,
                rotation_degrees: 90,
            },
        }
    }

    fn small_frame() -> Frame {
        cpu_frame(vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], 2, 2, 6)
    }

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn tap_is_send_and_sync() {
        assert_send_sync::<FrameTap>();
    }

    #[test]
    fn gpu_frame_marks_the_session_even_when_idle() {
        let tap = FrameTap::new();
        assert!(!tap.gpu_session());
        tap.offer(&gpu_frame());
        assert!(tap.gpu_session());
    }

    #[test]
    fn reset_forgets_the_mark() {
        let tap = FrameTap::new();
        tap.offer(&gpu_frame());
        tap.reset_session();
        assert!(!tap.gpu_session());
    }

    #[test]
    fn idle_tap_copies_nothing() {
        let tap = FrameTap::new();
        tap.offer(&small_frame());
        let rx = tap.attach().unwrap();
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }

    #[test]
    fn attached_tap_hands_over_a_copy() {
        let tap = FrameTap::new();
        let rx = tap.attach().unwrap();
        tap.offer(&small_frame());
        let got = rx.try_recv().unwrap();
        assert_eq!(got.data, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        assert_eq!((got.width, got.height, got.pitch), (2, 2, 6));
        assert_eq!(got.format, SoftwarePixelFormat::Rgb565);
        assert_eq!(got.aspect_ratio, 1.25);
        assert_eq!(got.rotation_degrees, 90);
        assert!(!got.single);
    }

    #[test]
    fn full_slot_drops_and_counts() {
        let tap = FrameTap::new();
        let rx = tap.attach().unwrap();
        tap.offer(&cpu_frame(vec![1; 12], 2, 2, 6));
        tap.offer(&cpu_frame(vec![2; 12], 2, 2, 6));
        assert_eq!(tap.dropped(), 1);
        assert_eq!(rx.try_recv().unwrap().data, vec![1; 12]);
    }

    #[test]
    fn large_frames_come_one_per_slot_time() {
        let tap = FrameTap::new();
        let rx = tap.attach().unwrap();
        let big = cpu_frame(vec![0; 4], 1281, 720, 4);
        let t0 = Instant::now();

        tap.offer_at(&big, t0);
        assert!(rx.try_recv().unwrap().single);

        tap.offer_at(&big, t0 + Duration::from_millis(10));
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
        assert_eq!(tap.dropped(), 0);

        tap.offer_at(&big, t0 + Duration::from_millis(34));
        assert!(rx.try_recv().unwrap().single);
    }

    #[test]
    fn gpu_frame_while_attached_marks_and_copies_nothing() {
        let tap = FrameTap::new();
        let rx = tap.attach().unwrap();
        tap.offer(&gpu_frame());
        assert!(tap.gpu_session());
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }

    /// Oferece `n` quadros de CPU pequenos.
    fn offer_cpu_frames(tap: &FrameTap, n: u32) {
        for _ in 0..n {
            tap.offer(&small_frame());
        }
    }

    #[test]
    fn one_cpu_frame_between_gpu_frames_keeps_the_mark() {
        let tap = FrameTap::new();
        for frame in [gpu_frame(), small_frame(), gpu_frame(), small_frame()] {
            tap.offer(&frame);
            assert!(tap.gpu_session());
        }
    }

    #[test]
    fn a_run_of_cpu_frames_clears_the_mark() {
        let tap = FrameTap::new();
        tap.offer(&gpu_frame());
        offer_cpu_frames(&tap, crate::GPU_MARK_HEAL_FRAMES - 1);
        assert!(tap.gpu_session());
        tap.offer(&small_frame());
        assert!(!tap.gpu_session());
    }

    #[test]
    fn a_gpu_frame_restarts_the_count() {
        let tap = FrameTap::new();
        tap.offer(&gpu_frame());
        offer_cpu_frames(&tap, crate::GPU_MARK_HEAL_FRAMES - 1);
        tap.offer(&gpu_frame());
        offer_cpu_frames(&tap, crate::GPU_MARK_HEAL_FRAMES - 1);
        assert!(tap.gpu_session());
    }

    #[test]
    fn a_cpu_frame_is_not_copied_while_the_mark_is_set() {
        let tap = FrameTap::new();
        let rx = tap.attach().unwrap();
        tap.offer(&gpu_frame());
        tap.offer(&small_frame());
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
        assert_eq!(tap.dropped(), 0);
    }

    #[test]
    fn the_cpu_frame_that_clears_the_mark_is_not_copied() {
        let tap = FrameTap::new();
        let rx = tap.attach().unwrap();
        tap.offer(&gpu_frame());
        offer_cpu_frames(&tap, crate::GPU_MARK_HEAL_FRAMES);
        assert!(!tap.gpu_session());
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
        assert_eq!(tap.dropped(), 0);
    }

    #[test]
    fn cpu_frames_are_copied_again_after_the_mark_heals() {
        let tap = FrameTap::new();
        let rx = tap.attach().unwrap();
        tap.offer(&gpu_frame());
        offer_cpu_frames(&tap, crate::GPU_MARK_HEAL_FRAMES);
        tap.offer(&cpu_frame(vec![7; 12], 2, 2, 6));
        assert_eq!(rx.try_recv().unwrap().data, vec![7; 12]);
    }

    #[test]
    fn reset_forgets_the_mark_and_the_count() {
        let tap = FrameTap::new();
        tap.offer(&gpu_frame());
        offer_cpu_frames(&tap, crate::GPU_MARK_HEAL_FRAMES - 1);
        tap.reset_session();
        tap.offer(&gpu_frame());
        offer_cpu_frames(&tap, crate::GPU_MARK_HEAL_FRAMES - 1);
        assert!(tap.gpu_session());
    }

    #[test]
    fn a_cpu_frame_after_the_reset_does_not_bring_the_mark_back() {
        let tap = FrameTap::new();
        tap.offer(&gpu_frame());
        tap.offer(&small_frame());
        tap.reset_session();
        tap.offer(&small_frame());
        assert!(!tap.gpu_session());
    }

    #[test]
    fn second_attach_is_busy() {
        let tap = FrameTap::new();
        let _rx = tap.attach().unwrap();
        assert!(matches!(tap.attach(), Err(FeedError::Busy)));
        tap.detach();
        assert!(tap.attach().is_ok());
    }
}
