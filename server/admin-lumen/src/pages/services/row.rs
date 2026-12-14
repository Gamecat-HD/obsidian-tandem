//! Eintrag einer Schnittstelle in der Liste: Kopfzeile mit Status und
//! Aktions-Menü, darunter die aufklappbaren Details (JS `serviceEl`,
//! app.js 2120-2190).

use super::ctx::ServicesCtx;
use lumen::View;
use serde_json::Value;

/// JS `serviceEl(s, spaces, reload)` (app.js 2120). Die Vault-Liste und der
/// Neulade-Haken kommen aus `ctx` (`spaces_snapshot()`, `reload(..)`).
/// Der Eintrag ist aufgeklappt, wenn `ctx::is_open(id)` gilt; die Details
/// baut erst der erste Klick (JS `build()`-Faulheit, app.js 2144).
pub fn service_el(ctx: &ServicesCtx, service: &Value) -> View {
    todo!()
}
