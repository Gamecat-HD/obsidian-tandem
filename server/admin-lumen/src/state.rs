//! Globaler Zustand (app.js 366-449): angemeldete Person, Listen-Caches,
//! Editor-Dirty-Check.
use crate::core::task::BoxFut;
use lumen::Signal;
use serde_json::Value;
use std::rc::Rc;

/// Antwort von `GET me` (oder `None`); Kopfzeile bindet daran.
pub fn me() -> Signal<Option<Value>> {
    todo!()
}
pub fn set_me(v: Option<Value>) {
    todo!()
}
/// `GET users`; mit `cached` vorhandene Antwort wiederverwenden.
pub async fn load_users(cached: bool) -> Vec<Value> {
    todo!()
}
/// `GET spaces`; mit `cached` vorhandene Antwort wiederverwenden.
pub async fn load_spaces(cached: bool) -> Vec<Value> {
    todo!()
}
/// Letzter Stand (ohne Laden).
pub fn users() -> Vec<Value> {
    todo!()
}
pub fn spaces() -> Vec<Value> {
    todo!()
}
pub fn set_users(v: Vec<Value>) {
    todo!()
}
pub fn set_spaces(v: Vec<Value>) {
    todo!()
}
pub fn user_by_id(id: &str) -> Option<Value> {
    todo!()
}
/// Name des Vaults (sonst die Kennung); `spaces` optional statt Cache.
pub fn space_name(id: &str, spaces: Option<&[Value]>) -> String {
    todo!()
}
/// "off" | "pending" | "on".
pub fn e2ee_of(space: &Value) -> &'static str {
    todo!()
}
pub fn space_e2ee(id: &str) -> &'static str {
    todo!()
}
/// Editor meldet ungespeicherte Änderungen (`dirtyCheck`) und Speichern (`saveDirty`).
pub fn set_dirty(check: Option<Rc<dyn Fn() -> bool>>, save: Option<Rc<dyn Fn() -> BoxFut<bool>>>) {
    todo!()
}
pub fn is_dirty() -> bool {
    todo!()
}
/// Speichert über `saveDirty`; `false` ohne Speicherfunktion oder bei Fehler.
pub async fn save_dirty() -> bool {
    todo!()
}
/// Zuletzt gerenderter Hash (`state.hash`).
pub fn current_hash() -> String {
    todo!()
}
pub fn set_current_hash(h: &str) {
    todo!()
}
