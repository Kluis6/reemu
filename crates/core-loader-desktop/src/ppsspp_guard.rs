//! Outro PPSSPP aberto ao mesmo tempo troca a identidade do PSP emulado.
//!
//! No Windows, o PPSSPP conta as próprias instâncias num mapeamento de
//! memória com nome, `/PPSSPP_ID` (`ID_SHM_NAME` em `Core/Instance.cpp`).
//! Ele é criado no `InitInstanceCounter`, chamado pelo `Config::Load`
//! que o `retro_init` do core executa. O handle só é fechado no destrutor
//! do `Config`, quando a DLL sai da memória. A instância 2 em diante usa o
//! MAC `00:02:02:02:02:02` (`getLocalMac` em `Core/HLE/proAdhoc.cpp`), e o
//! OpenPSID sai diferente. Jogos como o Tekken: Dark Resurrection recusam o
//! save gravado com outro OpenPSID como "corrompido" (2026-12-03).
//!
//! Fora do Windows o core do libretro não usa o contador (`__LIBRETRO__`
//! cai no ramo que não abre o `shm`), então todo PPSSPP é a instância 1.

/// O core é o PPSSPP (pelo nome do arquivo, como `ppsspp_libretro`).
pub fn is_ppsspp(core_id: &str) -> bool {
    let base = core_id.rsplit(['/', '\\']).next().unwrap_or(core_id);
    base.to_ascii_lowercase().starts_with("ppsspp")
}

/// Há outro PPSSPP aberto nesta sessão do Windows: o `/PPSSPP_ID` existe e
/// não é deste processo. Espera até `wait` pelo fim de um PPSSPP que está
/// fechando. Sempre `false` para outros cores e fora do Windows.
pub fn other_ppsspp_running(core_id: &str, wait: std::time::Duration) -> bool {
    if !is_ppsspp(core_id) {
        return false;
    }
    #[cfg(windows)]
    {
        if loaded_here(core_id) {
            // O próprio app tem o core carregado (rota Vulkan dentro do
            // processo): o mapeamento é nosso.
            return false;
        }
        let deadline = std::time::Instant::now() + wait;
        loop {
            if !mapping_exists() {
                return false;
            }
            if std::time::Instant::now() >= deadline {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = wait;
        false
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `OpenFileMappingW` com o mesmo nome sem prefixo que o PPSSPP passa ao
/// `CreateFileMapping`: os dois caem no espaço de nomes da sessão. Sem o
/// objeto, a função devolve `NULL` (Microsoft Learn, `OpenFileMappingW`).
#[cfg(windows)]
fn mapping_exists() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{OpenFileMappingW, FILE_MAP_READ};
    let name = wide("/PPSSPP_ID");
    // SAFETY: nome terminado em zero; o handle devolvido é fechado aqui.
    unsafe {
        let h = OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr());
        if h.is_null() {
            return false;
        }
        CloseHandle(h);
        true
    }
}

/// A DLL do core já está carregada neste processo.
#[cfg(windows)]
fn loaded_here(core_id: &str) -> bool {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    let base = core_id.rsplit(['/', '\\']).next().unwrap_or(core_id);
    let file = if base.to_ascii_lowercase().ends_with(".dll") {
        base.to_string()
    } else {
        format!("{base}.dll")
    };
    let name = wide(&file);
    // SAFETY: nome terminado em zero; não incrementa a contagem de
    // referências do módulo.
    unsafe { !GetModuleHandleW(name.as_ptr()).is_null() }
}

/// Para testes: segura o `/PPSSPP_ID` como um PPSSPP aberto faria, até o
/// `drop`.
#[cfg(all(windows, any(test, feature = "test-fixtures")))]
pub struct FakePpsspp(windows_sys::Win32::Foundation::HANDLE);

#[cfg(all(windows, any(test, feature = "test-fixtures")))]
impl FakePpsspp {
    /// `None` se um PPSSPP de verdade já estiver aberto (o teste não deve
    /// mexer no contador dele).
    pub fn hold() -> Option<Self> {
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::System::Memory::{CreateFileMappingW, PAGE_READWRITE};
        if mapping_exists() {
            return None;
        }
        let name = wide("/PPSSPP_ID");
        // SAFETY: mapeamento anônimo de 4 KiB, com nome terminado em zero.
        let h = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                std::ptr::null(),
                PAGE_READWRITE,
                0,
                4096,
                name.as_ptr(),
            )
        };
        (!h.is_null()).then_some(Self(h))
    }
}

#[cfg(all(windows, any(test, feature = "test-fixtures")))]
impl Drop for FakePpsspp {
    fn drop(&mut self) {
        // SAFETY: handle criado em `hold`.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_the_core_by_file_name() {
        assert!(is_ppsspp("ppsspp_libretro"));
        assert!(is_ppsspp(r"C:\cores\ppsspp_libretro.dll"));
        assert!(!is_ppsspp("mgba_libretro"));
        assert!(!other_ppsspp_running(
            "mgba_libretro",
            std::time::Duration::ZERO
        ));
    }

    /// Um mapeamento com o nome do PPSSPP, criado aqui como o core faria,
    /// é visto como outra instância; fechado, deixa de ser.
    #[cfg(windows)]
    #[test]
    fn sees_the_ppsspp_instance_counter() {
        let Some(held) = FakePpsspp::hold() else {
            eprintln!("já há um PPSSPP aberto nesta sessão; teste pulado");
            return;
        };
        assert!(other_ppsspp_running(
            "ppsspp_libretro",
            std::time::Duration::ZERO
        ));
        drop(held);
        assert!(!other_ppsspp_running(
            "ppsspp_libretro",
            std::time::Duration::from_millis(200)
        ));
    }
}
