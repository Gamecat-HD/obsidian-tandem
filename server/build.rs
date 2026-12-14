//! Bettet die Admin-Oberfläche (admin-ui/) und die Lumen-Oberfläche (admin-lumen/dist/) in den Binary ein.
//! Fehlt eine Datei, wird ein Platzhalter eingebettet.
use std::path::Path;

fn main() {
    let out = std::env::var("OUT_DIR").unwrap();
    let mut code = String::new();
    for (name, file) in [("INDEX_HTML", "index.html"), ("APP_CSS", "app.css"), ("APP_JS", "app.js")] {
        let p = Path::new("admin-ui").join(file);
        println!("cargo:rerun-if-changed={}", p.display());
        let s = std::fs::read_to_string(&p).unwrap_or_else(|_| format!("/* {file} fehlt beim Bauen */"));
        code.push_str(&format!("pub const {name}: &str = {s:?};\n"));
    }
    println!("cargo:rerun-if-changed=admin-ui");

    // Neue Lumen-Oberfläche unter /admin2/.
    let dist = Path::new("admin-lumen").join("dist");
    println!("cargo:rerun-if-changed={}", dist.display());
    for (name, file) in [
        ("LUMEN_INDEX_HTML", "index.html"),
        ("LUMEN_APP_CSS", "app.css"),
        ("LUMEN_BOOT_JS", "boot.js"),
        ("LUMEN_ADMIN_JS", "admin.js"),
    ] {
        let p = dist.join(file);
        println!("cargo:rerun-if-changed={}", p.display());
        let s = std::fs::read_to_string(&p).unwrap_or_else(|_| format!("/* {file} fehlt beim Bauen */"));
        code.push_str(&format!("pub const {name}: &str = {s:?};\n"));
    }
    let wasm = dist.join("admin_bg.wasm");
    println!("cargo:rerun-if-changed={}", wasm.display());
    if wasm.is_file() {
        let abs = std::fs::canonicalize(&wasm)
            .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default().join(&wasm));
        let lit = format!("{:?}", abs.to_string_lossy().into_owned());
        code.push_str(&format!("pub const LUMEN_ADMIN_BG_WASM: &[u8] = include_bytes!({lit});\n"));
    } else {
        code.push_str("pub const LUMEN_ADMIN_BG_WASM: &[u8] = &[];\n");
    }

    std::fs::write(Path::new(&out).join("admin_ui.rs"), code).unwrap();
}
