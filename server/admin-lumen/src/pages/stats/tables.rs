//! Karten-Rahmen und die Tabellen der Statistik (app.js 4736-4740
//! `chartCard`; app.js 4607-4658 in `renderStats`): Nutzung nach
//! Person/Vault, Geräte jetzt, zuletzt geändert.
use lumen::View;
use serde_json::Value;

/// `chartCard(title, chartEl, note)` (app.js 4736-4740): Kartenrahmen
/// `card chart-card` mit Kopf, Körper und optionaler Fußnotiz (`cap`).
pub fn chart_card(title: &str, chart: View, note: Option<&str>) -> View {
    todo!()
}

/// Nutzung nach Person und Vault (app.js 4607-4630): zwei Karten
/// nebeneinander, Balkenbreite aus dem Maximum der Liste, Person mit
/// Link/Farbpunkt (`user_info` aus `ctx.rs`), Vault-Link auf `#/vault/…`.
pub fn usage_cards(s: &Value, users: &[Value], spaces: &[Value]) -> View {
    todo!()
}

/// "Geräte jetzt" (app.js 4632-4644): verbundene Geräte aus `s.devices`
/// (Ping, Verkehr, Änderungen, verbunden seit, geöffnete Dateien).
pub fn devices_card(devices: &[Value]) -> View {
    todo!()
}

/// "Zuletzt geändert" (app.js 4646-4658): zunächst 10 Zeilen aus
/// `s.recent`, Knopf "Alle N anzeigen" ersetzt die Zeilen durch alle
/// und entfernt sich selbst. `spaces` für Vault-Namen (`state::space_name`).
pub fn recent_card(recent: &[Value], spaces: &[Value]) -> View {
    todo!()
}
