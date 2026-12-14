//! „Als Schnittstelle übernehmen …“ aus dem Personen-Aktionsmenü —
//! JS `adoptService` (app.js 2326-2338). Wird auch von der Personen-Seite
//! aufgerufen (`crate::pages::services::adopt_service`, Re-Export in `mod.rs`).

use serde_json::Value;

/// JS `adoptService(u)` (app.js 2326): Bestätigungsdialog, dann
/// `POST users/{id}/service`, Eintrag im Personen-Bereich schließen und
/// zur Schnittstelle navigieren (`#/services/{id}`).
pub async fn adopt_service(user: &Value) {
    todo!()
}
