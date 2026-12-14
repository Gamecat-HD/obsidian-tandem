//! Aufgeklappte Details eines Eintrags: Vault-Zugriffe (hinzufügen/
//! entfernen) und Tokens (sperren/aufheben/entfernen) — JS `serviceDetails`
//! (app.js 2192-2261) mit den internen Zeilenbauern `vaultRows` und
//! `tokenRow`.

use super::ctx::ServicesCtx;
use lumen::View;
use serde_json::Value;

/// JS `serviceDetails(s, spaces, reload, {who, tokens, memberships})`
/// (app.js 2192). `who`, Tokens und Zugriffe leitet diese Funktion aus
/// `service` ab (`ctx::who_of`, `ctx::tokens_of`, `ctx::memberships_of`);
/// Vault-Liste und Neuladen kommen über `ctx`.
pub fn service_details(ctx: &ServicesCtx, service: &Value) -> View {
    todo!()
}
