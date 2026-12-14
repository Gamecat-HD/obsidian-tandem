//! Sicherungen (app.js 5058-5838): Liste mit Einstellungen, Detail mit
//! Vaults/Dateien/Vergleich, Wiederherstellen.
use lumen::View;
pub fn list_view() -> View {
    todo!()
}
pub fn detail_view(name: String, space: Option<String>, doc: Option<String>) -> View {
    todo!()
}
/// Ist die Detailansicht für `name` aktiv?
pub fn is_active(name: &str) -> bool {
    todo!()
}
/// Innerhalb der aktiven Detailansicht wechseln.
pub fn update(space: Option<String>, doc: Option<String>) {
    todo!()
}
pub fn deactivate() {
    todo!()
}
