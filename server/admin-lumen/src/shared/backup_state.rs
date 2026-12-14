//! Port app.js 1245-1290 (Sicherungs-Zustand für Übersicht und Sicherungen).
use crate::ui::btn::Btn;
use serde_json::Value;

pub const DAY: f64 = 86400.0;
pub fn is_safety(b: &Value) -> bool {
    todo!()
}
pub fn backup_title(b: &Value) -> String {
    todo!()
}
pub fn backup_when(b: &Value) -> String {
    todo!()
}
/// Alter in Sekunden.
pub fn backup_age(b: &Value) -> f64 {
    todo!()
}
#[derive(Clone, Debug)]
pub struct BackupHealth {
    pub text: String,
    pub sub: String,
    /// "ok" | "warn" | "danger"
    pub tone: &'static str,
    pub warn: Option<String>,
}
pub fn backup_health(b: &Value) -> Option<BackupHealth> {
    todo!()
}
/// "Jetzt sichern": POST backups, Toast mit Link, dann `on_done(backup)`.
pub async fn backup_now(btn: &Btn, on_done: Option<Box<dyn FnOnce(Value)>>) {
    todo!()
}
