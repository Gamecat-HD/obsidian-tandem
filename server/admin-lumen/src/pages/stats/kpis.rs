//! Kennzahlen der Statistik als fertige Texte (app.js 4467-4502):
//! `weightedRtt` und `statsKpis`. Wird auch von der Übersicht
//! (app.js 1391) benutzt — daher öffentliche Signaturen hier fixiert.
use serde_json::Value;

/// `statsKpis(s)`-Ergebnis (app.js 4488-4501): alle Werte als Anzeige-Texte.
#[derive(Clone, Debug, Default)]
pub struct StatsKpis {
    pub updates: String,
    pub traffic: String,
    pub traffic_sub: String,
    pub blob_up: String,
    pub blob_up_sub: String,
    pub blob_down: String,
    pub blob_down_sub: String,
    pub conns: String,
    /// Gemittelte Ping-Laufzeit, "–" ohne Messung.
    pub rtt: String,
    /// Ping der verbundenen Geräte jetzt (Spanne), sonst `None`.
    pub rtt_now: Option<String>,
    pub rtt_sub: String,
    pub p50: String,
    pub p95: String,
    pub ram: String,
    pub uptime: String,
    pub online: String,
    pub online_label: String,
    pub online_sub: String,
}

/// Gewichtete mittlere Ping-Laufzeit (`weightedRtt`, app.js 4467-4476):
/// `(Wert ms, Gewicht)`; Antwortwert `total.rttMs` zuerst, sonst Mittel
/// der Reihe ueber `rttN`; `None` ohne Messung.
pub fn weighted_rtt(s: &Value) -> Option<(f64, f64)> {
    todo!()
}

/// Kennzahlen-Block fuer Statistik und Übersicht (app.js 4478-4502).
/// Liest `s.total`, `s.devices`, `s.now`, `s.startedAt`, `s.rssKib`
/// und `s.series` (nur fuer `weightedRtt`) ueber `core::json::J`.
pub fn stats_kpis(s: &Value) -> StatsKpis {
    todo!()
}
