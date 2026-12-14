//! Toque na tela (`RETRO_DEVICE_POINTER`) pelo mouse sobre a imagem do jogo.
//!
//! O `libretro.h` define as coordenadas: X e Y em `[-0x7fff, 0x7fff]`, de
//! `-0x7fff` no canto esquerdo/de cima a `0x7fff` no direito/de baixo da
//! imagem do jogo como ela aparece na tela, seja qual for a escala; fora dela
//! (as faixas pretas), vale a borda, e `PRESSED` só é 1 dentro da imagem.
//!
//! No Windows, com o vídeo nativo, o jogo fica numa janela filha com
//! `WS_DISABLED` (ver `video.rs`), que passa o mouse para a janela pai: o
//! WebView2 segue com o teclado. Em vez de tratar mensagens de janela, o pump
//! de vídeo amostra o cursor e o botão a cada volta (`GetCursorPos`,
//! `ScreenToClient`, `GetAsyncKeyState`) e manda à sessão só o que mudou.
//! O modo `<canvas>` e o Linux ficam para depois (TASKS).

/// Retângulo da imagem do jogo na surface, em frações `[esquerda, topo,
/// direita, base]` (0 a 1, y para baixo). `blit` é a meia extensão em NDC com
/// que a saída da chain é desenhada centrada na surface (`blit_rect`); com
/// moldura, `comp` é onde o jogo ficou dentro da composição, em NDC
/// `[centro_x, centro_y, meia_largura, meia_altura]` com y para cima
/// (`game_rect` do `chain.rs`).
pub fn game_area(blit: [f32; 2], comp: Option<[f32; 4]>) -> [f32; 4] {
    let [cx, cy, hw, hh] = comp.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let [bw, bh] = blit;
    [
        0.5 + 0.5 * (cx - hw) * bw,
        0.5 - 0.5 * (cy + hh) * bh,
        0.5 + 0.5 * (cx + hw) * bw,
        0.5 - 0.5 * (cy - hh) * bh,
    ]
}

/// Ponto `(px, py)` da área cliente `cw` × `ch` (pixels) nas coordenadas do
/// `RETRO_DEVICE_POINTER` sobre `area` ([`game_area`]): `(x, y, dentro)`.
/// Fora da imagem, a borda. Fora do Windows só os testes usam (a amostragem
/// é só do Windows por enquanto).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn to_libretro(px: f64, py: f64, cw: f64, ch: f64, area: [f32; 4]) -> (i16, i16, bool) {
    let [l, t, r, b] = area.map(f64::from);
    if cw <= 0.0 || ch <= 0.0 || r <= l || b <= t {
        return (0, 0, false);
    }
    let nx = (px / cw - l) / (r - l);
    let ny = (py / ch - t) / (b - t);
    let inside = (0.0..1.0).contains(&nx) && (0.0..1.0).contains(&ny);
    let axis = |n: f64| ((n.clamp(0.0, 1.0) * 2.0 - 1.0) * 32767.0).round() as i16;
    (axis(nx), axis(ny), inside)
}

/// O que mandar ao core a cada amostra: só quando muda. Sem amostra (menu
/// aberto, janela fora de foco, jogo escondido), solta um toque que estava
/// pressionado.
#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct PointerPump {
    last: Option<(i16, i16, bool)>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl PointerPump {
    pub fn update(&mut self, sample: Option<(i16, i16, bool)>) -> Option<(i16, i16, bool)> {
        let next = match (sample, self.last) {
            (Some(s), _) => s,
            (None, Some((x, y, true))) => (x, y, false),
            (None, _) => return None,
        };
        if self.last == Some(next) {
            return None;
        }
        self.last = Some(next);
        Some(next)
    }
}

/// Amostra o mouse sobre a janela do jogo `hwnd`: `None` se a janela do app
/// não está em primeiro plano. O botão é o esquerdo lógico: o
/// `GetAsyncKeyState` lê o botão físico, e com os botões trocados
/// (`SM_SWAPBUTTON`) o esquerdo lógico é o `VK_RBUTTON` (Microsoft Learn,
/// GetAsyncKeyState). Não verificado pela documentação: chamar estas funções
/// fora da thread dona da janela (as páginas não tratam disso).
#[cfg(windows)]
pub fn sample(hwnd: isize, area: [f32; 4]) -> Option<(i16, i16, bool)> {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetClientRect, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GA_ROOT,
        SM_SWAPBUTTON,
    };
    let hwnd = hwnd as HWND;
    // SAFETY: funções do user32 com ponteiros para variáveis locais; `hwnd`
    // é a janela do jogo, viva enquanto o `FrameProcessor` tiver a surface.
    unsafe {
        let root = GetAncestor(hwnd, GA_ROOT);
        if root.is_null() || GetForegroundWindow() != root {
            return None;
        }
        let mut pt = POINT { x: 0, y: 0 };
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetCursorPos(&mut pt) == 0
            || ScreenToClient(hwnd, &mut pt) == 0
            || GetClientRect(hwnd, &mut rc) == 0
        {
            return None;
        }
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        let down = GetAsyncKeyState(i32::from(button)) < 0;
        let (x, y, inside) = to_libretro(
            f64::from(pt.x),
            f64::from(pt.y),
            f64::from(rc.right - rc.left),
            f64::from(rc.bottom - rc.top),
            area,
        );
        Some((x, y, inside && down))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_surface_maps_corners_to_the_libretro_range() {
        let area = game_area([1.0, 1.0], None);
        assert_eq!(area, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(
            to_libretro(0.0, 0.0, 1280.0, 720.0, area),
            (-32767, -32767, true)
        );
        assert_eq!(to_libretro(640.0, 360.0, 1280.0, 720.0, area), (0, 0, true));
        assert!(to_libretro(1279.999, 719.999, 1280.0, 720.0, area).2);
        assert_eq!(
            to_libretro(1280.0, 720.0, 1280.0, 720.0, area),
            (32767, 32767, false)
        );
    }

    #[test]
    fn letterbox_bars_report_the_edge_and_no_press() {
        // 4:3 numa tela 16:9: a imagem ocupa 3/4 da largura, centrada.
        let area = game_area([0.75, 1.0], None);
        assert_eq!(area, [0.125, 0.0, 0.875, 1.0]);
        assert_eq!(
            to_libretro(10.0, 540.0, 1920.0, 1080.0, area),
            (-32767, 0, false)
        );
        assert_eq!(
            to_libretro(1900.0, 540.0, 1920.0, 1080.0, area),
            (32767, 0, false)
        );
        let (x, _, inside) = to_libretro(240.0, 540.0, 1920.0, 1080.0, area);
        assert!(inside);
        assert_eq!(x, -32767);
    }

    #[test]
    fn decoration_places_the_game_inside_the_composition() {
        // Jogo na metade direita de cima da moldura, moldura cheia na tela.
        let area = game_area([1.0, 1.0], Some([0.5, 0.5, 0.5, 0.5]));
        assert_eq!(area, [0.5, 0.0, 1.0, 0.5]);
        assert_eq!(
            to_libretro(960.0, 0.0, 1280.0, 720.0, area),
            (0, -32767, true)
        );
        assert!(!to_libretro(100.0, 600.0, 1280.0, 720.0, area).2);
    }

    #[test]
    fn pump_sends_changes_and_releases_when_the_sample_stops() {
        let mut p = PointerPump::default();
        assert_eq!(p.update(None), None);
        assert_eq!(p.update(Some((1, 2, false))), Some((1, 2, false)));
        assert_eq!(p.update(Some((1, 2, false))), None);
        assert_eq!(p.update(Some((1, 2, true))), Some((1, 2, true)));
        assert_eq!(p.update(None), Some((1, 2, false)));
        assert_eq!(p.update(None), None);
    }
}
