//! Zeiger und Tastatur in Diagrammen (app.js 4898-4964): `indexAt`,
//! `showAt`, `hide` und die Listener an SVG (`pointermove`/`pointerleave`)
//! und `figure` (`keydown`/`blur`). Tooltip-Inhalt kommt in die Region der
//! Sitzung; die Hover-Linie/-Punkte in die Hover-Gruppe des SVG.
use super::ctx::{ChartGeom, ChartSession};
use std::rc::Rc;

/// Listener an SVG und `figure` hängen (app.js 4944-4963) — nur für
/// Nicht-Mini-Diagramme. Listener via `core::dom::listen` am gefüllten
/// SVG-Element bzw. an der `figure`; Lebensdauer an den umgebenden
/// Inhalt binden (`on_cleanup`), damit sie beim Verlassen sterben.
pub(crate) fn attach(geom: Rc<ChartGeom>, session: &ChartSession) {
    todo!()
}

/// Punkt `i` zeigen (`showAt`, app.js 4912-4941): Hover-Gruppe füllen,
/// Tooltip-Region mit Abschnitts-Text und Reihenwerten befüllen
/// (bei Tastatur als `role="status"`, sonst `presentation`) und den
/// Tooltip neben der Linie positionieren. `i < 0` = verbergen.
pub(crate) fn show_at(geom: &ChartGeom, session: &ChartSession, i: i64) {
    todo!()
}
