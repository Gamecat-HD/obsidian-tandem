//! Protokoll (app.js 2341-2575). `query` = Teil nach `?` im Hash.
//! Hauptfunktion `viewAudit` (2442-2573) hier; Tabellen-/Detail-/
//! Lade-/Filterteile in den Geschwisterdateien, Typen in `ctx`.
pub mod ctx;
pub mod detail;
pub mod fetch;
pub mod filters;
pub mod table;

use lumen::View;

/// JS-`viewAudit(params)`: Seite „Protokoll“ mit Filterleiste,
/// `Loader` („Das Protokoll“), Tabelle und Fußzeile („Ältere laden“).
pub fn view(query: String) -> View {
    todo!()
}
