//! Kennzahlen der Statistik als fertige Texte (app.js 4467-4502):
//! `weightedRtt` und `statsKpis`. Wird auch von der Übersicht
//! (app.js 1391) benutzt — daher öffentliche Signaturen hier fixiert.
use crate::core::fmt::{fmt_bytes, fmt_duration, fmt_ms, fmt_num, plural};
use crate::core::json::J;
use crate::pages::stats::ctx::num_or;
use serde_json::Value;
use std::collections::HashSet;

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
    let t = s.o("total");
    let total_rtt = t.f("rttMs");
    // JS: `Number(t.rttMs) > 0` (NaN schlägt den Vergleich nicht).
    if total_rtt > 0.0 {
        return Some((total_rtt, num_or(&t, "rttN")));
    }
    let mut sum = 0.0f64;
    let mut n = 0.0f64;
    for p in s.a("series") {
        let v = p.f("rttMs");
        let w = num_or(&p, "rttN");
        if v > 0.0 && w > 0.0 {
            sum += v * w;
            n += w;
        }
    }
    if n > 0.0 {
        Some((sum / n, n))
    } else {
        None
    }
}

/// Kennzahlen-Block fuer Statistik und Übersicht (app.js 4478-4502).
/// Liest `s.total`, `s.devices`, `s.now`, `s.startedAt`, `s.rssKib`
/// und `s.series` (nur fuer `weightedRtt`) ueber `core::json::J`.
pub fn stats_kpis(s: &Value) -> StatsKpis {
    let t = s.o("total");
    let devices = s.a("devices");
    let bytes_in = num_or(&t, "bytesIn");
    let bytes_out = num_or(&t, "bytesOut");

    // Laufzeit seit Start: fehlende Werte bleiben NaN und fallen auf "–".
    let up = s.f("now") - s.f("startedAt");
    let uptime = if up.is_finite() && up >= 0.0 {
        fmt_duration(up)
    } else {
        "–".to_string()
    };

    let rtt = weighted_rtt(s);

    // Aktuelle Ping-Werte der Geräte: nur vorhandene, endliche Werte >= 0.
    // Fehlendes/null Feld (`rttMs`) zählt nicht mit (Auftragshinweis zu JS `!== null`).
    let mut now: Vec<f64> = Vec::new();
    let mut persons_set: HashSet<String> = HashSet::new();
    for d in &devices {
        persons_set.insert(d.s("user"));
        if d.has("rttMs") {
            let v = d.f("rttMs");
            if v.is_finite() && v >= 0.0 {
                now.push(v);
            }
        }
    }
    let rtt_now = if now.is_empty() {
        None
    } else {
        let min = now.iter().copied().fold(f64::INFINITY, f64::min);
        let max = now.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if min == max {
            Some(fmt_ms(now[0]))
        } else {
            Some(format!("{}–{}", fmt_ms(min), fmt_ms(max)))
        }
    };
    let persons = persons_set.len();

    let (rtt_text, rtt_sub) = match &rtt {
        Some(r) => (
            fmt_ms(r.0),
            format!(
                "gemittelt über {}",
                plural(r.1, "Messminute", "Messminuten")
            ),
        ),
        None => ("–".to_string(), "noch keine Messung".to_string()),
    };

    let p50_us = num_or(&t, "procP50Us");
    let p95_us = num_or(&t, "procP95Us");

    let ram = if s.has("rssKib") {
        fmt_bytes(num_or(s, "rssKib") * 1024.0)
    } else {
        "–".to_string()
    };

    let online_count = devices.len();

    StatsKpis {
        updates: fmt_num(num_or(&t, "updates")),
        traffic: fmt_bytes(bytes_in + bytes_out),
        traffic_sub: format!("{} rein · {} raus", fmt_bytes(bytes_in), fmt_bytes(bytes_out)),
        blob_up: fmt_num(num_or(&t, "blobUp")),
        blob_up_sub: fmt_bytes(num_or(&t, "blobUpBytes")),
        blob_down: fmt_num(num_or(&t, "blobDown")),
        blob_down_sub: fmt_bytes(num_or(&t, "blobDownBytes")),
        conns: fmt_num(num_or(&t, "conns")),
        rtt: rtt_text,
        rtt_now,
        rtt_sub,
        p50: if p50_us > 0.0 {
            fmt_ms(p50_us / 1000.0)
        } else {
            "–".to_string()
        },
        p95: if p95_us > 0.0 {
            fmt_ms(p95_us / 1000.0)
        } else {
            "–".to_string()
        },
        ram,
        uptime,
        online: fmt_num(online_count as f64),
        online_label: if online_count == 1 {
            "Gerät online".to_string()
        } else {
            "Geräte online".to_string()
        },
        online_sub: if online_count > 0 {
            plural(persons as f64, "Person", "Personen")
        } else {
            String::new()
        },
    }
}
