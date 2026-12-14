//! Karte "Admins" (app.js 2613-2618, Teil von `viewAccount`):
//! Tabelle `Kennung | Eingerichtet | Letzte Anmeldung`.
//! Nur anzeigen, wenn `admins` nicht leer ist.
use lumen::View;
use serde_json::Value;

/// `<section class="card">` "Admins (n)" oder `None` bei leerer Liste.
pub fn admins_card(admins: &[Value]) -> Option<View> {
    todo!()
}
