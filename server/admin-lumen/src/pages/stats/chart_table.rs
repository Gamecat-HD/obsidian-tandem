//! Legende und Datentabelle eines Diagramms (app.js 4980-4997):
//! `legend` und `tableView`. Die Tabelle wird erst beim Aufklappen
//! der `details`-Hüllen gebaut (JS: `toggle`-Ereignis, einmalig).
use super::ctx::{ChartSeries, ChartSpec};
use lumen::View;

/// `legend(series)` (app.js 4980-4982): Farbpunkt je Reihe (`s{slot}`).
pub fn legend(series: &[ChartSeries]) -> View {
    todo!()
}

/// `tableView(o, series, fmt)` (app.js 4985-4997): `details.chart-table`
/// mit Zeile je Messpunkt, neueste zuerst; `None`-Werte als "–", bei
/// `sums` die Abschnittssumme (Kopf mit " (Summe)").
pub fn table_view(spec: &ChartSpec) -> View {
    todo!()
}
