//! Einstellungen der Aufbewahrung (app.js 5177-5245):
//! settingsForm, saveSettings (repaint macht `ListState::repaint_focus`).
use super::ctx::ListState;
use crate::ui::btn::Btn;
use lumen::View;
use serde_json::Value;
use std::collections::HashSet;
use std::rc::Rc;

/// Formular `#bk-settings` (JS `settingsForm`).
pub fn settings_form(
    state: Rc<ListState>,
    autos: Vec<Value>,
    settings: Value,
    changed: bool,
    all_zero: bool,
    doomed: HashSet<String>,
) -> View {
    todo!()
}

/// Einstellungen speichern (JS `saveSettings`): Rückfrage bei `doomed`,
/// PUT `backups/settings`, Toast, Liste neu laden, Fokus auf `bk-auto-cb`.
pub async fn save_settings(
    state: Rc<ListState>,
    btn: Btn,
    autos: Vec<Value>,
    doomed: HashSet<String>,
) {
    todo!()
}
