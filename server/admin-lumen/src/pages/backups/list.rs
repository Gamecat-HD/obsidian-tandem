//! Sicherungen-Liste (app.js 5092-5175, 5247-5260, 5304-5313):
//! viewBackups, render, backupRow, "Jetzt sichern".
use super::ctx::ListState;
use lumen::View;
use std::rc::Rc;

/// Einstiegsansicht `#/backups` (Port von `viewBackups`).
pub fn list_view() -> View {
    todo!()
}

/// Gesamter Listeninhalt (JS `render()`); wird von `ListState::repaint`
/// in `state.content` gesetzt.
pub fn render(state: Rc<ListState>) -> View {
    todo!()
}
