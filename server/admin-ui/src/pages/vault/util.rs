//! Hilfsfunktionen des Vault-Bereichs (app.js 2719-2730):
//! `rawUrl`, `validatePath`, `coarse`, `narrow`.
//! Auftrag: P-vault-util.

use crate::core::http::{enc, API};

/// `rawUrl(space, id, download)` (app.js 2719).
pub fn raw_url(space: &str, id: &str, download: bool) -> String {
    let mut url = format!("{API}spaces/{}/raw/{}", enc(space), enc(id));
    if download {
        url.push_str("?download=1");
    }
    url
}

/// `validatePath(p)` (app.js 2721-2727): Fehlertext oder `None`.
pub fn validate_path(p: &str) -> Option<String> {
    if p.is_empty() {
        return Some("Pfad fehlt.".to_string());
    }
    if p.starts_with('/') || p.ends_with('/') {
        return Some(
            "Pfad ohne führenden oder abschließenden Schrägstrich.".to_string(),
        );
    }
    if p.split('/')
        .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return Some("Ungültige Pfadbestandteile.".to_string());
    }
    if p.chars().any(|c| ('\u{0000}'..='\u{001f}').contains(&c) || c == '\u{007f}') {
        return Some("Steuerzeichen sind nicht erlaubt.".to_string());
    }
    None
}

/// Gemeinsames Muster für `coarse`/`narrow`: ohne `matchMedia` einfach `false`
/// (wie `window.matchMedia && ...` im JS), niemals Panik.
fn media_matches(query: &str) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    match window.match_media(query) {
        Ok(Some(list)) => list.matches(),
        _ => false,
    }
}

/// `coarse()`: Zeigergerät ohne Hover (`pointer: coarse`).
pub fn coarse() -> bool {
    media_matches("(pointer: coarse)")
}

/// `narrow()`: Fenster schmal (`max-width: 900px`).
pub fn narrow() -> bool {
    media_matches("(max-width: 900px)")
}
