fn main() {
    println!("cargo::rerun-if-changed=build.rs");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_os == "windows" {
        // Match macOS/Linux 8 MiB main thread stack size. Windows defaults to 1 MiB,
        // which GPUI debug builds overflow during UI rendering.
        const STACK_SIZE: usize = 8 * 1024 * 1024;
        match target_env.as_str() {
            "msvc" => {
                println!("cargo::rustc-link-arg-bins=/STACK:{STACK_SIZE}");
                println!("cargo::rustc-link-arg-tests=/STACK:{STACK_SIZE}");
            }
            "gnu" => {
                println!("cargo::rustc-link-arg-bins=-Wl,--stack,{STACK_SIZE}");
                println!("cargo::rustc-link-arg-tests=-Wl,--stack,{STACK_SIZE}");
            }
            _ => {}
        }
    }
}
