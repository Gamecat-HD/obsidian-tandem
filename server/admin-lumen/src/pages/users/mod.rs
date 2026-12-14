//! Personen, Geräte, Einladungen (app.js 1566-2073).
//!
//! `mod.rs` portiert `viewUsers` (app.js 1573-1645): Seitenrahmen „Personen“,
//! Laden von Personen und Vaults über `core::state::load_users(false)`/
//! `load_spaces(false)`, Sortierung (ich zuerst, dann `collate`), Suchfeld,
//! Filter-Segmente, Zähler, Personenliste und Anlegen-Ablauf.
//! Die Geschwister-Module: `ctx` (gemeinsamer Zustand/Helfer, vollständig
//! implementiert), `person` (Personenzeile + Löschen), `person_details`
//! (Vaults/Geräte einer Person), `devices` (Gerätelisten/-zeilen),
//! `user_dialog` (Person anlegen/bearbeiten), `invite_dialog` (Einladungscode),
//! `cleanup_dialog` (Geräte aufräumen). Auftrag: P-users-mod.
pub mod cleanup_dialog;
pub mod ctx;
pub mod devices;
pub mod invite_dialog;
pub mod person;
pub mod person_details;
pub mod user_dialog;

use lumen::View;

/// JS `viewUsers(focusId)` (app.js 1573): Personenliste mit Filterwerkzeugen;
/// `focus` = Kennung einer Person aus der Route (`#/users/<id>`), die nach
/// dem Laden aufgeklappt und fokussiert wird.
pub fn view(focus: Option<String>) -> View {
    todo!()
}
