//! Papierkorb-Konfliktdialog „Pfad ist belegt“ (app.js 4020-4046:
//! `trashConflict`). Auftrag: P-vault-trash_conflict.

use crate::pages::vault::ctx::VaultCtx;
use serde_json::Value;

/// `trashConflict(f)` (app.js 4020-4046): Dialog mit „Vorhandene öffnen“/
/// „Unter anderem Namen …“, danach `promptDialog` mit `POST spaces/{space}/undelete`
/// als `submit`.
pub async fn trash_conflict(ctx: &VaultCtx, f: Value) {
    todo!()
}
