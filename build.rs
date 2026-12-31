fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
        let mut res = tauri_winres::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Quilldown");
        res.set("FileDescription", "Quilldown — 轻巧落笔，安静成文");
        res.set("CompanyName", "Sohoad");
        res.set("LegalCopyright", "© 2026 Sohoad. MIT License.");
        res.set("OriginalFilename", "quilldown.exe");
        res.set("ProductVersion", &version);
        res.set("FileVersion", &version);
        res.set_language(0x0804);
        res.set_manifest_file("assets/quilldown.manifest");
        if let Err(e) = res.compile() {
            println!("cargo:warning=failed to embed Windows resources: {e}");
        }
    }
}
