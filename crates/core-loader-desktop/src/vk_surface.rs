//! Superfície Vulkan sobre uma janela oculta, para o core que não roda sem uma
//! (processo filho, Windows).
//!
//! O Dolphin libretro só cria a cadeia de troca dele se o `create_device`
//! receber uma superfície (`if (surface != VK_NULL_HANDLE)` em
//! `DolphinLibretro/Video.cpp`; o `Vk::Init` dele faz `assert(surface)`). Sem
//! cadeia de troca ele nunca chega ao `vkQueuePresentKHR` que embrulha, e é
//! ali que chama o `set_image` e o `video_cb`: zero quadros. Ele usa a
//! superfície só em consultas (`vkGetPhysicalDeviceSurfaceCapabilitiesKHR`,
//! formatos, suporte da fila); a cadeia é dele e a apresentação volta pro
//! frontend, então nada é desenhado nesta janela.
//!
//! Contrato (`libretro_vulkan.h`, `create_device`): "If surface is not
//! VK_NULL_HANDLE, the instance from frontend will have been created with
//! support for VK_KHR_surface extension" e "the core must consider
//! presentation when creating the queues". A superfície vem de
//! `vkCreateWin32SurfaceKHR` (`VK_KHR_win32_surface`; "hwnd must be a valid
//! Win32 HWND", `VkWin32SurfaceCreateInfoKHR`).
//!
//! Fim da vida: `vkDestroySurfaceKHR` antes da instância ("All VkSwapchainKHR
//! objects created for surface must have been destroyed" — o Dolphin não cria
//! nenhuma de verdade, ele embrulha o `vkCreateSwapchainKHR`), e o
//! `DestroyWindow` na mesma thread que criou a janela ("A thread cannot use
//! DestroyWindow to destroy a window created by a different thread",
//! Microsoft Learn).

use ash::vk;

#[cfg(windows)]
pub(crate) use win::HiddenSurface;

/// Fora do Windows não há superfície oculta (o tipo não tem valores).
#[cfg(not(windows))]
pub(crate) enum HiddenSurface {}

#[cfg(not(windows))]
impl HiddenSurface {
    /// Fora do Windows não há superfície oculta: `instance_extensions` devolve
    /// `None`, então quem chama nunca chega aqui.
    ///
    /// # Safety
    /// Nenhuma exigência: só existe para o código comum compilar.
    pub(crate) unsafe fn create(
        _entry: &ash::Entry,
        _instance: &ash::Instance,
        _size: (u32, u32),
    ) -> Result<Self, String> {
        Err("superfície oculta para o core só existe no Windows".into())
    }
    pub(crate) fn surface(&self) -> vk::SurfaceKHR {
        match *self {}
    }
    pub(crate) unsafe fn destroy(self) {
        match self {}
    }
}

/// Extensões de instância que a superfície pede, se o loader tiver as duas.
pub(crate) fn instance_extensions(
    available: &[vk::ExtensionProperties],
) -> Option<[&'static std::ffi::CStr; 2]> {
    #[cfg(windows)]
    {
        let has = |n: &std::ffi::CStr| {
            available
                .iter()
                .any(|e| e.extension_name_as_c_str() == Ok(n))
        };
        (has(ash::khr::surface::NAME) && has(ash::khr::win32_surface::NAME))
            .then_some([ash::khr::surface::NAME, ash::khr::win32_surface::NAME])
    }
    #[cfg(not(windows))]
    {
        let _ = available;
        None
    }
}

#[cfg(windows)]
mod win {
    use ash::vk;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WNDCLASSW, WS_POPUP,
    };

    pub(crate) struct HiddenSurface {
        loader: ash::khr::surface::Instance,
        surface: vk::SurfaceKHR,
        hwnd: HWND,
        thread: std::thread::ThreadId,
    }

    /// "ReEmuVkHidden\0" em UTF-16.
    fn class_name() -> &'static [u16] {
        static NAME: OnceLock<Vec<u16>> = OnceLock::new();
        NAME.get_or_init(|| "ReEmuVkHidden\0".encode_utf16().collect())
    }

    unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        DefWindowProcW(h, m, w, l)
    }

    fn register_class() -> Result<(), String> {
        static DONE: OnceLock<Result<(), String>> = OnceLock::new();
        DONE.get_or_init(|| unsafe {
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name().as_ptr(),
            };
            if RegisterClassW(&wc) == 0 {
                Err("RegisterClassW da janela Vulkan oculta falhou".into())
            } else {
                Ok(())
            }
        })
        .clone()
    }

    impl HiddenSurface {
        /// `size` vira o tamanho do quadro: a cadeia de troca do Dolphin sai
        /// do `currentExtent` real da superfície (= área cliente da janela;
        /// medido: janela 1×1 → `video_cb` 1×1, 800×600 → 800×600), como no
        /// RetroArch, onde a superfície é a janela dele.
        ///
        /// # Safety
        /// `instance` viva e criada com `VK_KHR_surface` e `VK_KHR_win32_surface`.
        pub(crate) unsafe fn create(
            entry: &ash::Entry,
            instance: &ash::Instance,
            size: (u32, u32),
        ) -> Result<Self, String> {
            register_class()?;
            let hinstance = GetModuleHandleW(std::ptr::null());
            // Nunca mostrada (sem `WS_VISIBLE` nem `ShowWindow`).
            let hwnd = CreateWindowExW(
                0,
                class_name().as_ptr(),
                class_name().as_ptr(),
                WS_POPUP,
                0,
                0,
                size.0.clamp(1, i32::MAX as u32) as i32,
                size.1.clamp(1, i32::MAX as u32) as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return Err("CreateWindowExW da janela Vulkan oculta falhou".into());
            }
            let win32 = ash::khr::win32_surface::Instance::new(entry, instance);
            let info = vk::Win32SurfaceCreateInfoKHR::default()
                .hinstance(hinstance as vk::HINSTANCE)
                .hwnd(hwnd as vk::HWND);
            match win32.create_win32_surface(&info, None) {
                Ok(surface) => Ok(Self {
                    loader: ash::khr::surface::Instance::new(entry, instance),
                    surface,
                    hwnd,
                    thread: std::thread::current().id(),
                }),
                Err(e) => {
                    DestroyWindow(hwnd);
                    Err(format!("vkCreateWin32SurfaceKHR: {e}"))
                }
            }
        }

        pub(crate) fn surface(&self) -> vk::SurfaceKHR {
            self.surface
        }

        /// Antes de `vkDestroyInstance`.
        ///
        /// # Safety
        /// A instância da criação ainda viva; nenhuma cadeia de troca real
        /// sobre a superfície.
        pub(crate) unsafe fn destroy(self) {
            self.loader.destroy_surface(self.surface, None);
            if std::thread::current().id() == self.thread {
                DestroyWindow(self.hwnd);
            } else {
                // Outra thread não pode destruí-la (Microsoft Learn); ela some
                // com o processo filho.
                log::warn!("janela Vulkan oculta fica até o fim do processo (outra thread)");
            }
        }
    }
}
