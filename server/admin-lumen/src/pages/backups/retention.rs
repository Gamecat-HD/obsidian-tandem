//! Aufbewahrung der automatischen Sicherungen (app.js 5060-5090):
//! retentionKeep, retentionDoomed, nextAutoText.
use serde_json::Value;
use std::collections::HashMap;

/// 1:1-Port von `backup::to_keep`: Name -> Gründe in Reihenfolge
/// ("Tag", "Woche", "Monat").
pub fn retention_keep(autos: &[Value], cfg: &Value) -> HashMap<String, Vec<String>> {
    todo!()
}

/// Was beim Speichern gelöscht würde (JS 5078-5082).
pub fn retention_doomed(autos: &[Value], cfg: &Value) -> Vec<Value> {
    todo!()
}

/// Text für "Nächste automatische" (JS 5084-5090).
pub fn next_auto_text(next_auto: &Value) -> String {
    todo!()
}
