//! Statistik (app.js 4434-5057): Einstieg `view()`, dahinter die
//! aufgeteilten Dateien `kpis`, `timeseries`, `ticks`, `chart*`,
//! `updates`, `heatmap`, `tables`, `render` und der gemeinsame
//! Typen-Kontext `ctx` (vollständig implementiert, kein Stub).
use lumen::View;

pub mod chart;
pub mod chart_draw;
pub mod chart_hover;
pub mod chart_table;
pub mod ctx;
pub mod heatmap;
pub mod kpis;
pub mod render;
pub mod tables;
pub mod ticks;
pub mod timeseries;
pub mod updates;

/// Bequemer Zugriff für andere Bereiche (Übersicht nutzt die Kennzahlen
/// und das Mini-Diagramm): `stats_kpis` bleibt hier re-exportiert.
pub use kpis::{stats_kpis, weighted_rtt, StatsKpis};

/// `viewStats()` (app.js 4440-4465): Zeitraum-Segment + Lade-Bereich.
/// Zeitraum aus Pref `stats.range` (ungültig = "24h"), Laden per
/// `ui::page::Loader` mit `GET stats?range=…` (quiet) plus Personen-/
/// Vault-Listen aus dem Cache; Pref erst nach Erfolg schreiben,
/// bei Fehler Segment auf den zuletzt gezeigten Zeitraum zurücksetzen.
pub fn view() -> View {
    todo!()
}
