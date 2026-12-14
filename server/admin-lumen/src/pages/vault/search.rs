//! Volltextsuche im Baum (app.js 3141-3182: `runSearch`, `renderSearch`,
//! `markText`). Auftrag: P-vault-search.

use crate::pages::vault::ctx::VaultCtx;
use lumen::View;

/// `runSearch(q)` (app.js 3142-3150): `GET spaces/{space}/search?q=...`
/// (quiet), Treffer in `ctx.search` ablegen, Ergebnisliste malen.
pub async fn run_search(ctx: &VaultCtx, q: &str) {
    todo!()
}

/// `renderSearch()` (app.js 3151-3176): Treffer nach Datei gruppiert in
/// `ctx.tree_scroll`; Klick auf Treffer setzt `pending_line`/`last_hit`.
pub fn render_search(ctx: &VaultCtx) {
    todo!()
}

/// `markText(text, q)` (app.js 3178-3182): erstes Vorkommen (ohne
/// Groß/Klein) als `<mark>` hervorheben.
pub fn mark_text(text: &str, q: &str) -> View {
    todo!()
}
