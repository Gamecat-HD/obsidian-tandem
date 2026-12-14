//! Diagramm-Gerüst `chart(o)` (app.js 4742-4797 und 4966-4978): baut die
//! `figure` mit Legende, SVG-Platzhalter, Tooltip-Region, Tastatur-Hinweis
//! und Datentabelle, also die Hülle, in die `chart_draw` das SVG malt und
//! `chart_hover` die Zeiger-/Tastatur-Logik hängt. Geometrie und
//! Zusammenfassung liefert `ctx::ChartGeom`.
use super::ctx::ChartSpec;
use lumen::View;

/// Diagramm aus Spezifikation (`ChartSpec` in `ctx.rs`): gibt die
/// `figure.chart` zurück; Zeichnen und Interaktion werden nach dem
/// Einhängen über `dom::defer`/`next_frame` gestartet (SVG-Host füllen,
/// Listener an SVG/`figure`, Breitenänderung neu zeichnen).
pub fn chart(spec: ChartSpec) -> View {
    todo!()
}
