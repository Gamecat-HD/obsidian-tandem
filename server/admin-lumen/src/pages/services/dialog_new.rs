//! Dialog „Neue Schnittstelle“: Name, Kennung (Slug-Vorschlag aus dem
//! Namen) und Vault-Auswahl mit „Lesen“ — JS `serviceDialog`
//! (app.js 2264-2305).

use super::ctx::NewService;
use serde_json::Value;

/// JS `serviceDialog(spaces, services)` (app.js 2264): Öffnet den Dialog
/// und liefert `{id, name, token, spaces}` oder `None` beim Abbrechen.
/// `services` dient der Vorab-Prüfung auf vergebene Kennungen;
/// E2EE-Vaults sind nicht auswählbar (gesperrte Checkbox).
pub async fn service_dialog(spaces: &[Value], services: &[Value]) -> Option<NewService> {
    todo!()
}
