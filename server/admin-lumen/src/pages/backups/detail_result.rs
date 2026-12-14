//! Ergebnis nach dem Wiederherstellen (app.js 5688-5751):
//! afterRestore, renderResult, recreateVault.
use super::ctx::BackupCtx;
use crate::ui::btn::Btn;
use serde_json::Value;
use std::rc::Rc;

/// Nach dem Wiederherstellen: Ergebnis merken, Liste neu laden, Hinweis und
/// Toast zeigen (JS 5688-5705).
pub async fn after_restore(ctx: Rc<BackupCtx>, res: Value, entries: Vec<Value>) {
    todo!()
}

/// Ergebnis-Hinweis im `ctx.result_box` zeichnen (JS 5707-5735).
pub fn render_result(ctx: &Rc<BackupCtx>) {
    todo!()
}

/// Gelöschten Vault neu anlegen und wiederherstellen (JS 5737-5751).
pub async fn recreate_vault(ctx: Rc<BackupCtx>, btn: Btn, sp: Value) {
    todo!()
}
