//! Bettet die Admin-Oberfläche (admin-ui/dist/) in den Binary ein.
//! Jede Datei zusätzlich brotli-komprimiert (`…_BR`): ausgeliefert wird meist diese, komprimiert nur hier beim Bauen.
//! Fehlt eine Datei, bricht der Build ab – außer `TANDEM_SKIP_ADMIN_UI=1` (dann Platzhalter).
use std::path::Path;

/// Komprimierte Fassung in OUT_DIR ablegen und als Konstante einbetten.
fn brotli_const(code: &mut String, out: &str, name: &str, data: &[u8]) {
    let mut br = Vec::new();
    let params = brotli::enc::BrotliEncoderParams { quality: 11, lgwin: 22, ..Default::default() };
    brotli::BrotliCompress(&mut &data[..], &mut br, &params).expect("brotli");
    let f = Path::new(out).join(format!("{name}.br"));
    std::fs::write(&f, br).unwrap();
    code.push_str(&format!("pub const {name}_BR: &[u8] = include_bytes!({:?});\n", f.to_string_lossy()));
}

fn main() {
    let out = std::env::var("OUT_DIR").unwrap();
    println!("cargo:rerun-if-env-changed=TANDEM_SKIP_ADMIN_UI");
    let skip = std::env::var("TANDEM_SKIP_ADMIN_UI").as_deref() == Ok("1");
    let dist = Path::new("admin-ui").join("dist");
    println!("cargo:rerun-if-changed={}", dist.display());

    let mut code = String::new();
    let mut missing = Vec::new();
    for (name, file) in [
        ("ADMIN_INDEX_HTML", "index.html"),
        ("ADMIN_APP_CSS", "app.css"),
        ("ADMIN_BOOT_JS", "boot.js"),
        ("ADMIN_JS", "admin.js"),
    ] {
        let p = dist.join(file);
        println!("cargo:rerun-if-changed={}", p.display());
        let s = match std::fs::read_to_string(&p) {
            Ok(s) => s,
            Err(_) if skip => format!("/* {file} fehlt beim Bauen */"),
            Err(_) => {
                missing.push(file);
                continue;
            }
        };
        code.push_str(&format!("pub const {name}: &str = {s:?};\n"));
        // index.html bekommt erst zur Laufzeit ihre Versionen (und ist winzig)
        if file != "index.html" {
            brotli_const(&mut code, &out, name, s.as_bytes());
        }
    }
    let wasm = dist.join("admin_bg.wasm");
    println!("cargo:rerun-if-changed={}", wasm.display());
    if wasm.is_file() {
        let abs = std::fs::canonicalize(&wasm)
            .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default().join(&wasm));
        let lit = format!("{:?}", abs.to_string_lossy().into_owned());
        code.push_str(&format!("pub const ADMIN_BG_WASM: &[u8] = include_bytes!({lit});\n"));
        brotli_const(&mut code, &out, "ADMIN_BG_WASM", &std::fs::read(&abs).unwrap());
    } else if skip {
        code.push_str("pub const ADMIN_BG_WASM: &[u8] = &[];\npub const ADMIN_BG_WASM_BR: &[u8] = &[];\n");
    } else {
        missing.push("admin_bg.wasm");
    }
    if !missing.is_empty() {
        eprintln!(
            "Fehler: admin-ui/dist/{} fehlt – zuerst server/admin-ui/build.sh ausführen (oder TANDEM_SKIP_ADMIN_UI=1 setzen)",
            missing.join(", ")
        );
        std::process::exit(1);
    }

    std::fs::write(Path::new(&out).join("admin_ui.rs"), code).unwrap();
}
