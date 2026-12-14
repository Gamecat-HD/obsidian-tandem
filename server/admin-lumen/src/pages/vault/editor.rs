//! Markdown-Editor, Vorschau-Umschaltung, Speichern und Zeilensprung
//! (app.js 3265-3437: `renderEditor` inkl. `setMode`, `save`, `adoptText`,
//! `resolveLinkTarget`, globaler Tastenkürzel-Handler; `jumpToLine`).
//! Auftrag: P-vault-editor.

use crate::pages::vault::ctx::VaultCtx;
use serde_json::Value;

/// `renderEditor(d, plainText)` (app.js 3266-3421): setzt den Inhalt von
/// `ctx.file_pane` (Kopf: ungespeichert, Bearbeiten/Vorschau, Speichern,
/// Menü; Textarea, Live-Hinweis, Vorschaubereich) und verdrahtet
/// Dirty-Zustand, Strg+S/E, Tab-Einrückung, Linkauflösung und Initialmodus
/// (`vault.mode`, Touch -> Vorschau).
pub fn render_editor(ctx: &VaultCtx, d: Value, plain_text: bool) {
    todo!()
}

/// `jumpToLine()` (app.js 3423-3437): `ctx.pending_line` anspringen,
/// Zeile markieren und scrollen.
pub fn jump_to_line(ctx: &VaultCtx) {
    todo!()
}
