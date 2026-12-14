//! Details einer Person: JS `personDetails` (app.js 1712-1781) – Vaults
//! (Rolle ändern, entfernen, hinzufügen) und Geräte je Vault bzw. ohne Vault.
//! Auftrag: P-users-person_details.
use crate::pages::users::ctx::{PersonInfo, UsersCtx};
use lumen::View;
use serde_json::Value;

/// JS `personDetails(u, spaces, reload, { who, isMe, devices, memberships })`
/// (app.js 1712): `<div class="person-grid">` mit Vault- und Geräte-Spalte.
pub fn person_details(ctx: &UsersCtx, u: &Value, info: &PersonInfo) -> View {
    todo!()
}
