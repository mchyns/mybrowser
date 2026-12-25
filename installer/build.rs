fn main() {
    println!("cargo:rerun-if-changed=../assets/mybrowser.rc");
    println!("cargo:rerun-if-changed=../assets/mybrowser.ico");
    println!("cargo:rerun-if-changed=../assets/icon-64.rgba");
    println!("cargo:rerun-if-changed=../target/release/mybrowser.exe");
    println!("cargo:rerun-if-changed=../target/release/WebView2Loader.dll");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR missing");
        let res_obj = std::path::PathBuf::from(&out_dir).join("mybrowser_setup_icon.o");
        let status = std::process::Command::new("windres")
            .args([
                "../assets/mybrowser.rc",
                "-O",
                "coff",
                "-o",
                res_obj.to_str().expect("utf8 path"),
            ])
            .status();

        match status {
            Ok(s) if s.success() => {
                println!("cargo:rustc-link-arg-bins={}", res_obj.display());
            }
            Ok(s) => {
                println!("cargo:warning=windres exited with {s}; setup icon not embedded");
            }
            Err(e) => {
                println!("cargo:warning=windres not available ({e}); setup icon not embedded");
            }
        }
    }
}
