//! Konto (app.js 2576-2714).
//!
//! `view` ist die Port-Aufgabe für `viewAccount` (app.js 2578-2643):
//! Rahmen mit `Loader`, der `ctx::load_data` lädt und die Karten aus
//! `profile`, `sessions`, `passkeys` und `admins` baut. Die Knopf-
//! Handler liegen in den Karten-Dateien (`profile::logout`,
//! `sessions::end_other_sessions`, `add_passkey::add_passkey`).
pub mod add_passkey;
pub mod admins;
pub mod ctx;
pub mod passkeys;
pub mod profile;
pub mod sessions;

use lumen::View;

pub fn view() -> View {
    todo!()
}
