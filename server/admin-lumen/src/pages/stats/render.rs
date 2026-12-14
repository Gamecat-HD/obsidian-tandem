//! Haupt-Zusammenbau der Statistik (app.js 4543-4661, `renderStats`):
//! Hinweis zur verspäteten Aufzeichnung, Kennzahlen-Gruppen, Diagramme
//! und Karten. Verlauf und Normierung liefert `timeseries::prepare_series`,
//! Kennzahlen `kpis::stats_kpis`, Einzelkarten die Geschwister-Dateien.
use lumen::View;
use serde_json::Value;

/// `renderStats(s, users, spaces, range)` (app.js 4543-4661): baut den
/// gesamten Inhalt unter der Kopfzeile (ohne die Lade-Logik in `mod.rs`).
/// `users`/`spaces` sind die (ggf. gecachten) Listen aus `state`.
pub fn render_stats(s: &Value, users: &[Value], spaces: &[Value], range: &str) -> View {
    todo!()
}
