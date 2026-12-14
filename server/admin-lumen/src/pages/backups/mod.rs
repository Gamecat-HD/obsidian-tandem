//! Sicherungen (app.js 5058-5838): Liste mit Einstellungen, Detail mit
//! Vaults/Dateien/Vergleich, Wiederherstellen.
pub mod cleanup;
pub mod ctx;
pub mod detail;
pub mod detail_files;
pub mod detail_preview;
pub mod detail_result;
pub mod dialogs;
pub mod list;
pub mod list_settings;
pub mod restore;
pub mod retention;

use lumen::{el, View};

/// Sicherungen-Liste (viewBackups, liegt in `list.rs`).
pub fn list_view() -> View {
    list::list_view()
}

/// Detailansicht einer Sicherung (viewBackup/createBackupCtx, app.js 5425-5449).
pub fn detail_view(name: String, space: Option<String>, doc: Option<String>) -> View {
    let ctx = ctx::BackupCtx::new(&name);
    // Shell vor dem Bau der Wurzel setzen; Region::view() wird genau einmal eingesetzt.
    ctx.shell.set(|| detail::shell_view(&ctx));
    let root = el("div")
        .class("page")
        .class("wide")
        .class("bk-detail")
        .attr("id", ctx::ROOT_ID)
        .child(ctx.shell.view())
        .build();
    ctx::set_current(Some(ctx.clone()));
    crate::core::task::spawn(detail::init(ctx, space, doc));
    root
}

/// Ist die Detailansicht für `name` aktiv?
pub fn is_active(name: &str) -> bool {
    match ctx::current() {
        Some(c) => c.name == name && crate::core::dom::by_id(ctx::ROOT_ID).is_some(),
        None => false,
    }
}

/// Innerhalb der aktiven Detailansicht wechseln.
pub fn update(space: Option<String>, doc: Option<String>) {
    if let Some(ctx) = ctx::current() {
        crate::core::task::spawn(detail::go(ctx, space, doc, false));
    }
}

/// Router verlässt den Bereich Sicherungen (app.js 1160).
pub fn deactivate() {
    ctx::set_current(None);
}
