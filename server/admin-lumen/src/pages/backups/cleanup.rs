//! Sicherheitskopien aufräumen (app.js 5262-5302, cleanupSafety).
use super::ctx::ListState;
use serde_json::Value;
use std::rc::Rc;

/// Dialog "Sicherheitskopien aufräumen" mit Auswahl und Fortschritt.
pub async fn cleanup_safety(state: Rc<ListState>, safeties: Vec<Value>) {
    todo!()
}
