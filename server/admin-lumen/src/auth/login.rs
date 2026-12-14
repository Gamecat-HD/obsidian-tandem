//! Port von `showLogin`, `showSecondFactor`, `applyLock`, `markInvalid`
//! (app.js 563-750).
use serde_json::Value;
use std::rc::Rc;

/// Schritt 1: Kennung + Passwort. `done` nach erfolgreicher Anmeldung.
pub fn show_login(done: Rc<dyn Fn()>, reason: &str, note: Option<String>) {
    todo!()
}
/// Schritt 2: Passkey (sofort abgefragt) oder Code. `r` = Antwort von POST login.
pub fn show_second_factor(done: Rc<dyn Fn()>, r: Value, uid: String) {
    todo!()
}
