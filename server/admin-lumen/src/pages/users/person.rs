//! Personenzeile und Löschen: JS `personEl` (app.js 1647-1697) und
//! `deletePerson` (app.js 1699-1710). Auftrag: P-users-person.
use crate::pages::users::ctx::UsersCtx;
use lumen::View;
use serde_json::Value;

/// JS `personEl(u, spaces, reload)` (app.js 1647): `<section class="person">`
/// mit Kopf (Aufklapp-Knopf, Marken, Zusammenfassung, Aktionen) und
/// einklappbaren Details (`personDetails`).
pub fn person_el(ctx: &UsersCtx, u: &Value) -> View {
    todo!()
}
