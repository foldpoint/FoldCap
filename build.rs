fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    if cfg!(feature = "win7") && target_os == "windows" {
        #[cfg(all(target_os = "windows", feature = "win7"))]
        {
            // 通过 YY-Thunks 垫片重定向 Rust std 引入的 ProcessPrng / WaitOnAddress 等 Win8+ API，
            // 使 i686-pc-windows-msvc（32 位）与 x86_64-pc-windows-msvc（64 位）产物可运行于 Win7 SP1。
            thunk::thunk();
            if target_arch == "x86" {
                // 为 32 位产物开启 /LARGEADDRESSAWARE，缓解多屏缓冲与字体内存压力。
                println!("cargo::rustc-link-arg=/LARGEADDRESSAWARE");
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = target_arch;
            panic!(
                "--features win7 必须在 Windows 主机上使用 MSVC 工具链构建（需要 VC-LTL5 与 YY-Thunks），禁止静默跳过垫片"
            );
        }
    }
}
