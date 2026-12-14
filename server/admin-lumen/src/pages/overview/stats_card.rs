//! Kompakte 24-h-Zusammenfassung (app.js 1357-1358 Aufruf,
//! 1390-1432 `overviewStatsCard` inkl. Stundenbalken).
use super::ctx::{now_secs, OverviewCtx};
use crate::core::fmt::{fmt_bytes, fmt_num, fmt_time};
use crate::core::json::J;
use crate::pages::stats::chart::chart;
use crate::pages::stats::ctx::{ChartKind, ChartSeries, ChartSpec, FmtKind};
use crate::pages::stats::kpis::stats_kpis;
use crate::state::user_by_id;
use crate::ui::page::empty_el;
use crate::ui::widgets::{card, stat};
use lumen::{el, View};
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

/// JS `Math.round` (halbe Werte aufwaerts, wie in `stats::ticks`).
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `end.setMinutes(0, 0, 0)` in Ortszeit (app.js 1402): Sekunden am
/// Anfang der lokalen Stunde, zu der `secs` gehoert.
fn hour_floor_local(secs: f64) -> f64 {
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(secs * 1000.0));
    let _ = d.set_minutes(0);
    let _ = d.set_seconds(0);
    let _ = d.set_milliseconds(0);
    d.get_time() / 1000.0
}

/// Reine Rechnung aus der Statistik-Antwort (series-Elemente mit
/// ts/dur/updates, `s.step`, `s.now`); keine Ansicht.
pub fn hour_buckets(s: &Value) -> HourBuckets {
    // JS: `Number(s.now) || Date.now() / 1000` (fehlend/0/NaN = jetzt).
    let raw_now = s.f("now");
    let now = if raw_now.is_finite() && raw_now != 0.0 {
        raw_now
    } else {
        now_secs()
    };
    // JS: `Number(s.step) || 60`.
    let raw_step = s.f("step");
    let step = if raw_step.is_nan() || raw_step == 0.0 {
        60.0
    } else {
        raw_step
    };

    let end_h = hour_floor_local(now);
    let start_h = end_h - 23.0 * 3600.0;

    let mut buckets = [0.0f64; 24];
    for p in s.a("series") {
        // JS: `dur = Number(p.dur) > 0 ? Number(p.dur) : step||60`,
        // `v = Number(p.updates) || 0`; ohne v nichts zu verteilen.
        let raw_dur = p.f("dur");
        let dur = if raw_dur > 0.0 { raw_dur } else { step };
        let raw_v = p.f("updates");
        let v = if raw_v.is_finite() { raw_v } else { 0.0 };
        if v == 0.0 {
            continue;
        }
        let a = p.f("ts");
        // JS: Math.min/Math.max mit NaN -> ov NaN -> kein Beitrag.
        if !a.is_finite() {
            continue;
        }
        let b = a + dur;
        // Auf die Stunden verteilen, die der Punkt abdeckt (app.js 1410-1414).
        for (i, bucket) in buckets.iter_mut().enumerate() {
            let ha = start_h + i as f64 * 3600.0;
            let hb = ha + 3600.0;
            let ov = b.min(hb) - a.max(ha);
            if ov > 0.0 {
                *bucket += v * (ov / dur);
            }
        }
    }

    // JS `reduce((m, v, i) => (v > buckets[m] ? i : m), 0)`: erste Spitze.
    let mut peak = 0usize;
    for i in 1..24 {
        if buckets[i] > buckets[peak] {
            peak = i;
        }
    }

    HourBuckets {
        buckets,
        start_h,
        peak,
    }
}

/// Link "Statistik" in der Karten-Kopfzeile (`head`, app.js 1397).
fn stats_link() -> View {
    el("a").attr("href", "#/stats").child("Statistik").build()
}

/// Karte "Letzte 24 Stunden" aus der Statistik-Antwort
/// (Kennzahlen + Sparkline); ohne Daten der Hinweis "Keine Aktivitaet …".
pub fn overview_stats_card(s: &Value) -> View {
    let k = stats_kpis(s);
    let t = s.o("total");

    // JS 1398: keine Aenderungen und keine Geraete = nur der Hinweis.
    if !(t.f("updates") > 0.0) && s.a("devices").is_empty() {
        return card(
            "Letzte 24 Stunden",
            Some(stats_link()),
            vec![el("p")
                .class("card-body quiet")
                .child("Keine Aktivität in den letzten 24 Stunden.")
                .build()],
        );
    }

    // Aktive Personen: ohne "admin-web" und mit Aenderungen (app.js 1395-1396).
    let active_names: Vec<String> = s
        .a("users")
        .iter()
        .filter(|u| u.s("id") != "admin-web" && u.f("updates") > 0.0)
        .map(|u| {
            let id = u.s("id");
            match user_by_id(&id) {
                Some(x) => {
                    let name = x.s("name");
                    if name.is_empty() {
                        x.s("id")
                    } else {
                        name
                    }
                }
                None => id,
            }
        })
        .collect();

    // JS `Number(null)` = 0; fehlendes Feld bleibt NaN -> "–".
    let bytes_in = if matches!(t.get("bytesIn"), Some(Value::Null)) {
        0.0
    } else {
        t.f("bytesIn")
    };
    let bytes_out = if matches!(t.get("bytesOut"), Some(Value::Null)) {
        0.0
    } else {
        t.f("bytesOut")
    };
    let traffic_sub = format!(
        "{} rein · {} raus",
        fmt_bytes(bytes_in),
        fmt_bytes(bytes_out)
    );
    let rtt_sub = k.rtt_now.as_ref().map(|n| format!("jetzt {n}"));
    let active_label = if active_names.len() == 1 {
        "Aktive Person"
    } else {
        "Aktive Personen"
    };
    let mut active_sub = active_names
        .iter()
        .take(4)
        .cloned()
        .collect::<Vec<String>>()
        .join(", ");
    if active_names.len() > 4 {
        active_sub.push_str(" …");
    }

    let hb = hour_buckets(s);
    let ts: Vec<f64> = (0..24).map(|i| hb.start_h + i as f64 * 3600.0).collect();
    let peak_ts = hb.start_h + hb.peak as f64 * 3600.0;
    let label = format!(
        "Änderungen je Stunde, letzte 24 Stunden; Spitze {} um {} Uhr",
        fmt_num(hb.buckets[hb.peak]),
        fmt_time(peak_ts)
    );

    let mut spec = ChartSpec::new(
        ts,
        vec![3600.0; 24],
        hb.start_h,
        hb.start_h + 24.0 * 3600.0,
        ChartKind::Bar,
    );
    spec.height = 52.0;
    spec.mini = true;
    spec.format = FmtKind::Num;
    spec.label = Some(label.clone());
    spec.series = vec![ChartSeries::new(
        "Änderungen",
        1,
        hb.buckets.iter().map(|v| js_round(*v)).collect(),
    )];
    let spark = chart(spec);

    card(
        "Letzte 24 Stunden",
        Some(stats_link()),
        vec![
            el("div")
                .class("stat-grid")
                .class("four")
                .attr("role", "group")
                .attr("aria-label", "Letzte 24 Stunden")
                .child(stat(&k.updates, "Änderungen", None, None, None))
                .child(stat(
                    &k.traffic,
                    "Datenverkehr",
                    Some(&traffic_sub),
                    None,
                    None,
                ))
                .child(stat(
                    &k.rtt,
                    "Ping-Laufzeit",
                    rtt_sub.as_deref(),
                    None,
                    None,
                ))
                .child(stat(
                    &fmt_num(active_names.len() as f64),
                    active_label,
                    Some(&active_sub),
                    None,
                    None,
                ))
                .build(),
            el("a")
                .class("spark")
                .attr("href", "#/stats")
                .attr("aria-label", label)
                .child(
                    el("div")
                        .class("spark-l dim small")
                        .attr("aria-hidden", "true")
                        .child(el("span").child("Änderungen je Stunde").build())
                        .build(),
                )
                .child(spark)
                .child(
                    el("div")
                        .class("spark-x dim small")
                        .attr("aria-hidden", "true")
                        .child(el("span").child("vor 24 h").build())
                        .child(el("span").child("jetzt").build())
                        .build(),
                )
                .build(),
        ],
    )
}

/// Karten-Einstieg der Uebersicht: mit Statistik `overview_stats_card`,
/// sonst die Karte mit "Statistik nicht verfuegbar" (app.js 1358).
pub fn stats_card(ctx: &OverviewCtx) -> View {
    match ctx.stats() {
        Some(s) => overview_stats_card(s),
        None => card(
            "Letzte 24 Stunden",
            Some(stats_link()),
            vec![empty_el("Statistik nicht verfügbar", None)],
        ),
    }
}
