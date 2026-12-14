//! Sicherungs-Detail (app.js 5436-5506, 5508-5522, 5524-5578):
//! createBackupCtx, notFound, ctx.init, renderHead, renderTabs, ctx.go, loadFiles.
use super::ctx::BackupCtx;
use lumen::View;
use std::rc::Rc;

/// Statischer Rahmen des Details (JS 5438-5447): headBox + content mit den
/// Regionen aus `ctx`. Wird von `mod::detail_view` in `ctx.shell` gesetzt.
pub fn shell_view(ctx: &Rc<BackupCtx>) -> View {
    todo!()
}

/// Port von `ctx.init(space, doc)` (JS 5457-5490).
pub async fn init(ctx: Rc<BackupCtx>, space: Option<String>, doc: Option<String>) {
    todo!()
}

/// Port von `notFound(msg)` (JS 5451-5455): ersetzt `ctx.shell`.
pub fn not_found(ctx: &Rc<BackupCtx>, msg: Option<&str>) {
    todo!()
}

/// Kopf mit Titel, Art, Größe und Aktionen (JS 5492-5506).
pub fn render_head(ctx: &Rc<BackupCtx>) {
    todo!()
}

/// Vault-Reiter bzw. -Auswahl (JS 5508-5522).
pub fn render_tabs(ctx: &Rc<BackupCtx>) {
    todo!()
}

/// Port von `ctx.go(space, doc, first)` (JS 5524-5546).
pub async fn go(ctx: Rc<BackupCtx>, space: Option<String>, doc: Option<String>, first: bool) {
    todo!()
}

/// Port von `loadFiles()` (JS 5548-5577).
pub async fn load_files(ctx: Rc<BackupCtx>) {
    todo!()
}
