//! Status-Marken und Wiederherstellen-Dialog (app.js 5354-5423):
//! STATUS/statusBadge, restoreDialog.
use super::ctx::BackupCounts;
use lumen::View;
use serde_json::Value;

/// Argumente von `restoreDialog({ backup, space, entries, all, added, online,
/// spaceTitle, counts })` (app.js 5364).
#[derive(Clone, Debug, Default)]
pub struct RestoreArgs {
    pub backup: Value,
    pub space: String,
    pub entries: Vec<Value>,
    pub all: bool,
    pub added: Vec<Value>,
    pub online: Vec<Value>,
    pub space_title: Option<String>,
    pub counts: BackupCounts,
}

/// Status-Marke (`changed`/`moved`/`missing`/`added`; `same` -> None).
pub fn status_badge(s: &str) -> Option<View> {
    todo!()
}

/// Wiederherstellen-Dialog; `Some(antwort)` oder None bei Abbruch/Fehler.
pub async fn restore_dialog(args: RestoreArgs) -> Option<Value> {
    todo!()
}
