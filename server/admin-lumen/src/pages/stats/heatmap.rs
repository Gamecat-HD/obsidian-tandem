//! Wochenübersicht "Wann wird synchronisiert" (app.js 4701-4734,
//! `heatmapCard`): Wochentag × Stunde (Ortszeit) als Raster mit
//! Tages-/Stundenbeschriftung, Zell-Tooltips und Datentabelle
//! (erst beim Aufklappen gebaut).
use super::ctx::Prepared;
use lumen::View;

/// `heatmapCard(series, dur)` (app.js 4702-4734): `prep.series`/`prep.dur`
/// statt der JS-Argumente; die Änderungsmenge eines langen Punktes wird
/// gleichmäßig auf die von ihm abgedeckten Stunden verteilt.
pub fn heatmap_card(prep: &Prepared) -> View {
    todo!()
}
