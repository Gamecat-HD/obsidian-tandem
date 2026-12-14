//! Zeichnen eines Diagramms (app.js 4800-4896, Funktion `draw` in `chart`):
//! baut das SVG per `core::svg::Svg` (Raster, Achsen, Linien/Balken/Stufen,
//! Endpunkte, "Keine Werte") und hängt es in den Platzhalter der Sitzung.
//! Die leere Hover-Gruppe mit Kennung gehört zum Bild; `chart_hover`
//! füllt sie beim Zeigen eines Wertes.
use super::ctx::{ChartGeom, ChartSession};

/// `draw()` nach `chart` (app.js 4800-4896): Breite an `session.width`
/// messen (mind. 120), SVG neu aufbauen und in `session.host_id` hängen;
/// danach einen zuvor gewählten Punkt wieder anzeigen
/// (`chart_hover::show_at`). Wird beim Einhängen und bei Breitenänderung
/// aufgerufen (Verdrahtung in `chart.rs`).
pub(crate) fn draw(geom: &ChartGeom, session: &ChartSession) {
    todo!()
}
