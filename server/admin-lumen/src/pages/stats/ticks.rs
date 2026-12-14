//! Achsen-Beschriftungen der Diagramme (app.js 4999-5055):
//! `niceTicks` (Y) und `timeTicks` (X, Ortszeit mit Kalenderarithmetik).
//! Reine Logik ohne DOM — von `chart_draw` benutzt.

/// Ein X-Achsen-Strich (`{ t, label, major }` bei `timeTicks`).
#[derive(Clone, Debug)]
pub struct TimeTick {
    /// Zeit des Strichs (Sekunden wie in der Zeitreihe).
    pub t: f64,
    pub label: String,
    /// Tages-/Monatsgrenze (fett Klasse `major`).
    pub major: bool,
}

/// `niceTicks(max, binary)` (app.js 5000-5017): 0 … Max in 3–4 Schritten;
/// `binary` für Bytes (1, 2, 4 … KiB statt 1.000 B). Bei `max <= 0`: `[0, 1]`.
pub fn nice_ticks(max: f64, binary: bool) -> Vec<f64> {
    todo!()
}

/// `timeTicks(x0, x1)` (app.js 5020-5055): Zeitstriche im Fenster, Schritt
/// je nach Spanne (Minute bis 30 Tage); stimmt auch über Zeitumstellungen.
pub fn time_ticks(x0: f64, x1: f64) -> Vec<TimeTick> {
    todo!()
}
