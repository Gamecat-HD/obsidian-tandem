//! Port des Overlays (app.js 518-562): `<dialog class="overlay" closedby="none">`
//! für Anmeldung und Einrichtung, lässt die Seite unangetastet; Esc schließt nicht.
use lumen::View;

/// Host-Element; einmal in der Shell.
pub fn host() -> View {
    todo!()
}
pub fn show_overlay(content: View, title: &str) {
    todo!()
}
pub fn hide_overlay() {
    todo!()
}
/// Anmeldung erzwingen (`reason`: "expired" | "logout" | "again" | "start");
/// löst auf, sobald wieder angemeldet. Gleichzeitige Aufrufe teilen sich eine Anmeldung.
pub async fn require_login(reason: &str) {
    todo!()
}
