//! Pilha de 8 MiB no `reemu-core-host` do Windows (MSVC).
//!
//! As threads que o core cria com tamanho de pilha 0 herdam o padrão do
//! executável: "If this parameter is zero, the new thread uses the default
//! size for the executable" (Microsoft Learn, `CreateThread`), que é o
//! `/STACK` do linker, 1 MB se nada for dito ("For ARM64, x86, and x64
//! machines, the default stack size is 1 MB", Microsoft Learn, `/STACK`).
//! O RPCS3 em Vulkan estoura 1 MB numa thread dele no boot ("thread
//! '<unknown>' has overflowed its stack", 2026-12-13); com o cabeçalho de
//! uma cópia trocado para 8 MiB o jogo rodou pelo anel. É só reserva de
//! endereço: o commit continua em 4 KB e cresce sob demanda.
//!
//! Alvo lido por `CARGO_CFG_*`, não por `cfg!`, que no build script olha a
//! máquina que compila (Cargo Book, "Build Scripts").

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os == "windows" && env == "msvc" {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}
