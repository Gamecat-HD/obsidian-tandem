//! Navigation innerhalb des Vaults: Tab-/Dateiwechsel, Editor schließen,
//! leerer Inhaltsbereich (app.js 2927-2994: `ctx.show`, `closeEditor`,
//! `renderEmptyPane`). Auftrag: P-vault-nav.

use crate::pages::vault::ctx::VaultCtx;

/// `ctx.show(sub)` (app.js 2928-2965): Tab oder Dokument anzeigen; beim
/// Wechsel Dateien -> Tab bleibt der Editor in `file_pane` versteckt
/// (`ctx.stash`), beim Zurückwechseln zum selben Dokument nur einblenden.
pub async fn show(ctx: &VaultCtx, sub: String) {
    todo!()
}

/// `closeEditor()` (app.js 2967-2974): `doc`/`ed`/`edKeys` leeren, Dirty-Hooks
/// lösen, erster Tab-Link ohne Dokument.
pub fn close_editor(ctx: &VaultCtx) {
    todo!()
}

/// `renderEmptyPane()` (app.js 2976-2994): E2EE-Hinweis, Ladefehler,
/// Ladeanzeige oder Leerzustand mit „Zuletzt geändert“ in `ctx.file_pane`.
pub fn render_empty_pane(ctx: &VaultCtx) {
    todo!()
}
