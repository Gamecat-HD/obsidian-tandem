//! Geräte aufräumen: JS `cleanupCandidates` (app.js 2013-2022) und
//! `cleanupDialog` (app.js 2024-2072). Auftrag: P-users-cleanup_dialog.
use serde_json::Value;

/// Ein Kandidat aus `cleanupCandidates`: `{ d, u }` (Gerät und Person).
#[derive(Clone)]
pub struct CleanupCandidate {
    pub device: Value,
    pub user: Value,
}

/// JS `cleanupCandidates(users, revoked, days)` (app.js 2013): Kandidaten
/// fürs Aufräumen (verbundene, nicht gesperrte Geräte bleiben immer).
pub fn cleanup_candidates(users: &[Value], revoked: bool, days: f64) -> Vec<CleanupCandidate> {
    todo!()
}

/// JS `cleanupDialog(users)` (app.js 2024): Dialog mit Auswahl und
/// Vorschau; `true`, wenn Geräte entfernt wurden (dann neu laden).
pub async fn cleanup_dialog(users: &[Value]) -> bool {
    todo!()
}
