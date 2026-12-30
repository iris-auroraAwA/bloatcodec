fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    for asset in ["index.html", "style.css", "app.js", "motion.js", "motion-controller.js",
                  "icon.png", "favicon.ico", "manifest.webmanifest"] {
        println!("cargo:rerun-if-changed=web/{asset}");
    }
    println!("cargo:rerun-if-env-changed=WINDRES");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "gnu" {
        // GNU 工具链：自己调用 windres（winresource 会传带空格的 -I 参数，windres 内部预处理会拆错）
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let out_dir = std::env::var("OUT_DIR").unwrap_or_default();
        let icon = format!("{}/assets/icon.ico", manifest_dir.replace('\\', "/"));
        let version = env!("CARGO_PKG_VERSION");
        let (v1, v2, v3) = {
            let mut it = version.split('.').map(|s| s.parse::<u32>().unwrap_or(0));
            (
                it.next().unwrap_or(0),
                it.next().unwrap_or(0),
                it.next().unwrap_or(0),
            )
        };
        let rc_path = format!("{}/main_res.rc", out_dir);
        let obj_path = format!("{}/main_res.o", out_dir);
        let rc = format!(
            "#pragma code_page(65001)\n\
             1 ICON \"{icon}\"\n\
             1 VERSIONINFO\n\
             FILEVERSION {v1},{v2},{v3},0\n\
             PRODUCTVERSION {v1},{v2},{v3},0\n\
             FILEOS 0x40004\n\
             FILETYPE 0x1\n\
             FILESUBTYPE 0x0\n\
             BEGIN\n\
             BLOCK \"StringFileInfo\"\n\
             BEGIN\n\
             BLOCK \"080404b0\"\n\
             BEGIN\n\
             VALUE \"FileDescription\", \"BloatCodec - intentional anti-compression tool\"\n\
             VALUE \"FileVersion\", \"{version}\"\n\
             VALUE \"ProductName\", \"BloatCodec\"\n\
             VALUE \"ProductVersion\", \"{version}\"\n\
             VALUE \"LegalCopyright\", \"MITNC-1.1\"\n\
             END\n\
             END\n\
             BLOCK \"VarFileInfo\"\n\
             BEGIN\n\
             VALUE \"Translation\", 0x0804, 1200\n\
             END\n\
             END\n"
        );
        if std::fs::write(&rc_path, rc).is_err() {
            println!("cargo:warning=无法写入资源文件，跳过图标");
            return;
        }
        let windres = std::env::var("WINDRES").unwrap_or_else(|_| "windres".to_string());
        let status = std::process::Command::new(&windres)
            .arg("--target")
            .arg("pe-x86-64")
            .arg(&rc_path)
            .arg(&obj_path)
            .status();
        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg={}", obj_path);
            }
            Ok(_) => println!("cargo:warning=windres 编译图标资源失败（已跳过）"),
            Err(e) => println!("cargo:warning=未找到 windres（{e}），跳过图标资源"),
        }
        return;
    }

    // MSVC 工具链（GitHub Actions windows-latest）：交给 winresource 调用 rc.exe
    // （winresource 仅在 Windows 宿主上作为构建依赖引入，其他平台必须整体 cfg 掉）
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "BloatCodec");
        res.set("FileDescription", "BloatCodec - intentional anti-compression tool");
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.set("FileVersion", env!("CARGO_PKG_VERSION"));
        res.set("LegalCopyright", "MITNC-1.1");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Windows 图标资源编译失败（已跳过）：{e}");
        }
    }
}
