//! Filterleiste über der Tabelle: Personen-, Bereichs- und
//! Zeitraum-Auswahl, Suche und „Filter zurücksetzen“
//! (app.js 2452-2473 und 2565-2569; Füllen der Personen-Auswahl
//! 2545-2551 geschieht in `mod.rs` über `ctx.user_options`).
use super::ctx::AuditCtx;
use lumen::View;

/// `<div class="toolbar filters audit-tools" role="search">…`.
/// `on_filter` wird nach jeder Änderung aufgerufen (in `mod.rs`:
/// `sync_hash` + Loader neu laden); die Werte stehen vorher in
/// `ctx.filter`.
pub fn toolbar_view(ctx: &AuditCtx, on_filter: impl Fn() + 'static) -> View {
    todo!()
}
