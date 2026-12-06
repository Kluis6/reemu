//! Período do monitor pedido ao Windows (tarefa A4: casar o ritmo do core).
//!
//! O `VblankEstimator` mede o monitor pela espera do `get_current_texture`, e
//! essa espera só existe quando o jogo entrega um quadro por refresh. Em jogo
//! de 30 quadros por segundo (Super Mario Sunshine) a fila da tela nunca
//! enche: o acquire volta em ~0,1 ms, o período nunca sai e o ritmo não casa
//! (medido em 2026-12-05, Mailbox e Fifo, RTX 3060). Aqui a taxa vem da
//! configuração de vídeo do Windows, que não depende do jogo.
//!
//! Caminho (Microsoft Learn):
//! - `MonitorFromWindow` + `GetMonitorInfoW` (`MONITORINFOEXW::szDevice`): o
//!   monitor onde a janela do jogo está;
//! - `GetDisplayConfigBufferSizes` + `QueryDisplayConfig`
//!   (`QDC_ONLY_ACTIVE_PATHS`): os caminhos de vídeo ativos;
//! - `DisplayConfigGetDeviceInfo` com
//!   `DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME`: o `viewGdiDeviceName` de cada
//!   origem, comparado ao `szDevice`. A documentação chama os dois de nome de
//!   dispositivo GDI, mas não diz que são iguais — conferido na prática
//!   (`\\.\DISPLAY1` nos dois, 2026-12-05); não verificado na documentação;
//! - a taxa: o `vSyncFreq` do modo do alvo (`DISPLAYCONFIG_VIDEO_SIGNAL_INFO`)
//!   quando o caminho aponta um modo, senão o `refreshRate` do alvo
//!   (`DISPLAYCONFIG_PATH_TARGET_INFO`), os dois em `DISPLAYCONFIG_RATIONAL`
//!   (Numerator/Denominator em Hz).

use std::time::Duration;
use windows_sys::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_MODE_INFO_TYPE_TARGET, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_RATIONAL,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HWND};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};

/// Taxa e de onde ela veio (pro log).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct MonitorRate {
    pub period: Duration,
    pub hz: f64,
    /// `true` = `vSyncFreq` do modo do alvo; `false` = `refreshRate` do alvo.
    pub from_mode: bool,
}

/// Hz de um `DISPLAYCONFIG_RATIONAL`; `None` fora de 20–500 Hz ou com zero.
fn rational_hz(r: DISPLAYCONFIG_RATIONAL) -> Option<f64> {
    if r.Numerator == 0 || r.Denominator == 0 {
        return None;
    }
    let hz = f64::from(r.Numerator) / f64::from(r.Denominator);
    (20.0..=500.0).contains(&hz).then_some(hz)
}

fn wide_eq(a: &[u16], b: &[u16]) -> bool {
    let end = |s: &[u16]| s.iter().position(|&c| c == 0).unwrap_or(s.len());
    a[..end(a)] == b[..end(b)]
}

/// Taxa do monitor onde está `hwnd`. `None` se o Windows não responder (sem
/// driver WDDM, monitor não achado, taxa fora da faixa).
pub(super) fn monitor_rate(hwnd: isize) -> Option<MonitorRate> {
    // SAFETY: chamadas Win32 com estruturas zeradas e tamanhos preenchidos
    // como a documentação pede; nenhum ponteiro sobrevive à função.
    unsafe {
        let mon = MonitorFromWindow(hwnd as HWND, MONITOR_DEFAULTTONEAREST);
        if mon.is_null() {
            return None;
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(
            mon,
            (&mut info as *mut MONITORINFOEXW).cast::<MONITORINFO>(),
        ) == 0
        {
            return None;
        }

        // A configuração pode mudar entre as duas chamadas ("the provided
        // array sizes are no longer sufficient"): tenta de novo algumas vezes.
        let (mut paths, mut modes) = (Vec::new(), Vec::new());
        for _ in 0..3 {
            let (mut np, mut nm) = (0u32, 0u32);
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS
            {
                return None;
            }
            paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
            modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
            let r = QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut np,
                paths.as_mut_ptr(),
                &mut nm,
                modes.as_mut_ptr(),
                std::ptr::null_mut(),
            );
            if r == ERROR_SUCCESS {
                paths.truncate(np as usize);
                modes.truncate(nm as usize);
                break;
            }
            if r != ERROR_INSUFFICIENT_BUFFER {
                return None;
            }
            paths.clear();
        }

        for p in &paths {
            let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            name.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            name.header.adapterId = p.sourceInfo.adapterId;
            name.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut name.header) != ERROR_SUCCESS as i32 {
                continue;
            }
            if !wide_eq(&name.viewGdiDeviceName, &info.szDevice) {
                continue;
            }
            // Sem `QDC_VIRTUAL_MODE_AWARE`, o campo é o índice do modo.
            let idx = p.targetInfo.Anonymous.modeInfoIdx as usize;
            let from_mode = modes
                .get(idx)
                .filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET)
                .and_then(|m| rational_hz(m.Anonymous.targetMode.targetVideoSignalInfo.vSyncFreq));
            let (hz, from_mode) = match from_mode {
                Some(hz) => (hz, true),
                None => (rational_hz(p.targetInfo.refreshRate)?, false),
            };
            return Some(MonitorRate {
                period: Duration::from_secs_f64(1.0 / hz),
                hz,
                from_mode,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_rejects_zero_and_out_of_range() {
        let r = |n, d| DISPLAYCONFIG_RATIONAL {
            Numerator: n,
            Denominator: d,
        };
        assert_eq!(rational_hz(r(0, 1)), None);
        assert_eq!(rational_hz(r(60, 0)), None);
        assert_eq!(rational_hz(r(10, 1)), None);
        let hz = rational_hz(r(60000, 1001)).unwrap();
        assert!((hz - 59.94).abs() < 0.001);
    }

    #[test]
    fn wide_names_compare_up_to_the_terminator() {
        let a: Vec<u16> = "\\\\.\\DISPLAY1\0lixo".encode_utf16().collect();
        let b: Vec<u16> = "\\\\.\\DISPLAY1\0".encode_utf16().collect();
        let c: Vec<u16> = "\\\\.\\DISPLAY2\0".encode_utf16().collect();
        assert!(wide_eq(&a, &b));
        assert!(!wide_eq(&a, &c));
    }
}
