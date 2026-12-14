//! Vorschau von Anhängen und Handschrift (app.js 3476-3536: `renderBlob`,
//! `renderInk`). Auftrag: P-vault-preview.

use crate::pages::vault::ctx::VaultCtx;
use serde_json::Value;

/// `renderBlob(e)` (app.js 3477-3515): Bild/PDF/Audio/Video/Textvorschau,
/// „Ersetzen …“ (Upload an denselben Pfad), Herunterladen, Metadaten,
/// Prüfsumme; Kopf mit `common_menu(false)`.
pub fn render_blob(ctx: &VaultCtx, e: &Value) {
    todo!()
}

/// `renderInk(d)` (app.js 3518-3536): Handschrift-Infoseite (Striche,
/// Zeilen, Geändert, Kopfdaten); Kopf mit Badge „Handschrift“ und
/// `common_menu(true)`.
pub fn render_ink(ctx: &VaultCtx, d: &Value) {
    todo!()
}
