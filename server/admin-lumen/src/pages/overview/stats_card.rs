//! Kompakte 24-h-Zusammenfassung (app.js 1357-1358 Aufruf,
//! 1390-1432 `overviewStatsCard` inkl. Stundenbalken).
use super::ctx::OverviewCtx;
use lumen::View;
use serde_json::Value;

/// Auf 24 Stundenbalken in Ortszeit verteilte Aenderungszahlen
/// (app.js 1401-1417): `buckets[i]` fuer die Stunde ab `start_h + i*3600`.
#[derive(Clone, Debug)]
pub struct HourBuckets {
    pub buckets: [f64; 24],
    /// Beginn des Fensters (Sekunden, auf die volle Stunde gerundet).
    pub start_h: f64,
    /// Index des groessten Buckets (Spitze).
    pub peak: usize,
}

/// Reine Rechnung aus der Statistik-Antwort (series-Elemente mit
/// ts/dur/updates, `s.step`, `s.now`); keine Ansicht.
pub fn hour_buckets(s: &Value) -> HourBuckets {
    todo!()
}

/// Karte "Letzte 24 Stunden" aus der Statistik-Antwort
/// (Kennzahlen + Sparkline); ohne Daten der Hinweis "Keine Aktivitaet …".
pub fn overview_stats_card(s: &Value) -> View {
    todo!()
}

/// Karten-Einstieg der Uebersicht: mit Statistik `overview_stats_card`,
/// sonst die Karte mit "Statistik nicht verfuegbar" (app.js 1358).
pub fn stats_card(ctx: &OverviewCtx) -> View {
    todo!()
}
