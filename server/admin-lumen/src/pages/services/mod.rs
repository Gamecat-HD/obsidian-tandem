//! Schnittstellen: Dienste der Lese-API (app.js 2074-2340).
//!
//! Diese Datei portiert `viewServices` (app.js 2080-2118): Seitenrahmen mit
//! Kopf („Neue Schnittstelle“), Lade-Kasten (`loader`) für die Dienstliste
//! plus die Vault-Liste, und der Fokus nach dem ersten Laden.
//! Zeilen, Details und Dialoge stehen in den Geschwister-Modulen
//! (`row`, `details`, `dialog_new`, `dialog_token`, `adopt`); der
//! gemeinsame Zustand in `ctx`.

pub mod adopt;
pub mod ctx;
pub mod details;
pub mod dialog_new;
pub mod dialog_token;
pub mod row;

pub use adopt::adopt_service;

use lumen::View;

/// JS `viewServices(focusId)` (app.js 2080): Liste der Schnittstellen laden
/// und anzeigen; `focus` = Kennung eines Dienstes aus der Route
/// (`#/services/<id>`), dessen Eintrag nach dem Laden fokussiert wird.
pub fn view(focus: Option<String>) -> View {
    todo!()
}
