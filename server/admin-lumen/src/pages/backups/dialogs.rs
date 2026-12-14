//! Dialoge rund um Sicherungen (app.js 5315-5352):
//! createBackupDialog, deleteBackup, downloadBackup.
use super::ctx::AsyncCb;
use serde_json::Value;

/// "Jetzt sichern"-Dialog; `Some(backup)` oder None bei Abbruch/Fehler.
pub async fn create_backup_dialog() -> Option<Value> {
    todo!()
}

/// Sicherung löschen (mit Bestätigung); `true` bei Erfolg.
pub async fn delete_backup(b: Value, all: Vec<Value>, after: Option<AsyncCb>) -> bool {
    todo!()
}

/// Sicherung herunterladen (mit Warnung vorher).
pub async fn download_backup(b: Value) {
    todo!()
}
