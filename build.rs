fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    if target_os == "windows" {
        println!("cargo::rerun-if-changed=assets/icons/AppIcon.ico");
        println!("cargo::rerun-if-changed=packaging/windows/FoldCap.manifest");

        if cfg!(target_os = "windows") {
            embed_windows_resources(&target_arch);
        }
    }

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

fn embed_windows_resources(target_arch: &str) {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    let rc = find_rc_exe(target_arch)
        .expect("未找到 Windows SDK 的 rc.exe，无法嵌入图标、版本信息与 Common Controls 清单");
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let icon_path = manifest_dir
        .join("assets")
        .join("icons")
        .join("AppIcon.ico");
    let manifest_path = manifest_dir
        .join("packaging")
        .join("windows")
        .join("FoldCap.manifest");

    assert!(icon_path.is_file(), "缺少图标文件: {}", icon_path.display());
    assert!(
        manifest_path.is_file(),
        "缺少清单文件: {}",
        manifest_path.display()
    );

    let pkg_ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
    let (maj, min, pat) = parse_numeric_version(&pkg_ver);

    for (bin_name, orig_name, desc) in [
        ("foldcap", "FoldCap.exe", "FoldCap Screenshot App & Engine"),
        ("foldcap-cli", "foldcap.exe", "FoldCap Command-Line Proxy"),
    ] {
        let rc_file = out_dir.join(format!("{bin_name}.rc"));
        let res_file = out_dir.join(format!("{bin_name}.res"));
        let content = format!(
            concat!(
                "1 ICON \"{icon}\"\n",
                "1 24 \"{manifest}\"\n",
                "1 VERSIONINFO\n",
                "FILEVERSION {maj},{min},{pat},0\n",
                "PRODUCTVERSION {maj},{min},{pat},0\n",
                "FILEFLAGSMASK 0x3fL\n",
                "FILEFLAGS 0x0L\n",
                "FILEOS 0x40004L\n",
                "FILETYPE 0x1L\n",
                "FILESUBTYPE 0x0L\n",
                "BEGIN\n",
                "  BLOCK \"StringFileInfo\"\n",
                "  BEGIN\n",
                "    BLOCK \"040904B0\"\n",
                "    BEGIN\n",
                "      VALUE \"CompanyName\", \"Foldpoint\"\n",
                "      VALUE \"FileDescription\", \"{desc}\"\n",
                "      VALUE \"FileVersion\", \"{pkg_ver}\"\n",
                "      VALUE \"InternalName\", \"{bin_name}\"\n",
                "      VALUE \"LegalCopyright\", \"Copyright (c) Foldpoint (Apache-2.0)\"\n",
                "      VALUE \"OriginalFilename\", \"{orig_name}\"\n",
                "      VALUE \"ProductName\", \"FoldCap\"\n",
                "      VALUE \"ProductVersion\", \"{pkg_ver}\"\n",
                "    END\n",
                "  END\n",
                "  BLOCK \"VarFileInfo\"\n",
                "  BEGIN\n",
                "    VALUE \"Translation\", 0x0409, 1200\n",
                "  END\n",
                "END\n",
            ),
            icon = escape_rc_path(&icon_path),
            manifest = escape_rc_path(&manifest_path),
            maj = maj,
            min = min,
            pat = pat,
            desc = desc,
            pkg_ver = pkg_ver,
            bin_name = bin_name,
            orig_name = orig_name,
        );
        std::fs::write(&rc_file, content).expect("写入 .rc 资源脚本失败");

        let status = Command::new(&rc)
            .arg("/nologo")
            .arg("/c")
            .arg("65001")
            .arg("/fo")
            .arg(&res_file)
            .arg(&rc_file)
            .status()
            .expect("调用 rc.exe 失败");
        assert!(
            status.success() && res_file.is_file(),
            "rc.exe 编译 {bin_name}.rc 失败"
        );
        println!(
            "cargo::rustc-link-arg-bin={bin_name}={}",
            res_file.display()
        );
    }

    fn escape_rc_path(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "\\\\")
    }

    fn parse_numeric_version(ver: &str) -> (u16, u16, u16) {
        let core = ver.split('-').next().unwrap_or(ver);
        let mut nums = core.split('.').map(|s| s.parse::<u16>().unwrap_or(0));
        (
            nums.next().unwrap_or(0),
            nums.next().unwrap_or(0),
            nums.next().unwrap_or(0),
        )
    }

    fn find_rc_exe(target_arch: &str) -> Option<PathBuf> {
        let preferred_arch = match target_arch {
            "x86" => "x86",
            "aarch64" => "arm64",
            _ => "x64",
        };

        // 1. 优先查 PATH 中已配置的 rc.exe
        if Command::new("rc.exe").arg("/?").output().is_ok() {
            return Some(PathBuf::from("rc.exe"));
        }

        // 2. 扫描 Windows Kits 10 目录（优先匹配最新 SDK 版本）
        let mut roots = Vec::new();
        if let Some(sdk) = std::env::var_os("WindowsSdkDir") {
            roots.push(PathBuf::from(sdk).join("bin"));
        }
        for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Some(pf) = std::env::var_os(env_key) {
                roots.push(
                    PathBuf::from(pf)
                        .join("Windows Kits")
                        .join("10")
                        .join("bin"),
                );
            }
        }

        for bin_root in roots {
            if !bin_root.is_dir() {
                continue;
            }
            let mut versions: Vec<PathBuf> = std::fs::read_dir(&bin_root)
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|e| e.ok().map(|entry| entry.path()))
                .filter(|p| p.is_dir())
                .collect();
            versions.sort();
            versions.reverse();
            for ver_dir in versions {
                for arch in [preferred_arch, "x64", "x86"] {
                    let candidate = ver_dir.join(arch).join("rc.exe");
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
            for arch in [preferred_arch, "x64", "x86"] {
                let candidate = bin_root.join(arch).join("rc.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }
}
