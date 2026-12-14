//! Gibt das Material-Grund-CSS aus (Palette hell, dunkel per prefers-color-scheme,
//! MATERIAL_CSS, MATERIAL_MOTION_CSS). Aufruf: `cargo run -q --bin gen-css`.

use std::io::Write;

fn main() {
    let mut out = String::new();
    out.push_str(":root{color-scheme:light dark}\n");
    out.push_str(&lumen::material::LIGHT.to_css_vars(":root"));
    out.push_str("@media (prefers-color-scheme: dark){\n");
    out.push_str(&lumen::material::DARK.to_css_vars(":root"));
    out.push_str("}\n");
    out.push_str(lumen::material::MATERIAL_CSS);
    out.push_str(lumen::material::MATERIAL_MOTION_CSS);

    // Broken Pipe (z. B. `| head`) stillschweigend beenden statt zu panicken.
    let mut stdout = std::io::stdout().lock();
    let res = stdout.write_all(out.as_bytes()).and_then(|()| stdout.flush());
    if let Err(e) = res {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            eprintln!("gen-css: Schreiben fehlgeschlagen: {e}");
            std::process::exit(1);
        }
    }
}
