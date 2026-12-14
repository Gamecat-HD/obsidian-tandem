//! Zeitreihen-Aufbereitung (app.js 4504-4541) plus der Anfang von
//! `renderStats` (app.js 4543-4559): kurze Dauer, Abschnitts-Text,
//! Stunden-Bündelung und `prepare_series` als Vorbereitung des
//! `Prepared`-Kontexts (`ctx.rs`).
use super::ctx::{parse_point, range_secs, Point, Prepared};
use crate::core::dom;
use crate::core::fmt::{fmt_num1, fmt_time, same_local_day};
use crate::core::json::J;
use serde_json::Value;
use std::collections::BTreeMap;
use wasm_bindgen::JsValue;

/// JS `Math.round` (halbe Werte aufwärts gegen +Inf).
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `shortDur(d)` (app.js 4504): "12 min" / "1,5 h" / "2 Tage" (`nf1`).
pub fn short_dur(d: f64) -> String {
    if d < 3600.0 {
        let mut m = js_round(d / 60.0);
        if m == 0.0 {
            m = 0.0; // kein "-0" wie JS String(Math.round(-0.5))
        }
        format!("{m} min")
    } else if d < 86400.0 {
        format!("{} h", fmt_num1(d / 3600.0))
    } else {
        format!("{} Tage", fmt_num1(d / 86400.0))
    }
}

thread_local! {
    /// `tfWDM`: de-DE, Wochentag kurz + Tag.Monat zweistellig (app.js 4506).
    static TF_WDM: std::cell::RefCell<Option<js_sys::Function>> =
        const { std::cell::RefCell::new(None) };
}

/// `tfWDM.format(date)` für einen Zeitpunkt in Sekunden (intern ms).
fn fmt_wdm(ts_sec: f64) -> String {
    let date = js_sys::Date::new(&JsValue::from_f64(ts_sec * 1000.0));
    TF_WDM.with(|cell| {
        let mut slot = cell.borrow_mut();
        let f = slot.get_or_insert_with(|| {
            let opts = js_sys::Object::new();
            let _ = js_sys::Reflect::set(
                &opts,
                &JsValue::from_str("weekday"),
                &JsValue::from_str("short"),
            );
            let _ = js_sys::Reflect::set(
                &opts,
                &JsValue::from_str("day"),
                &JsValue::from_str("2-digit"),
            );
            let _ = js_sys::Reflect::set(
                &opts,
                &JsValue::from_str("month"),
                &JsValue::from_str("2-digit"),
            );
            let locales = js_sys::Array::of1(&JsValue::from_str("de-DE"));
            js_sys::Intl::DateTimeFormat::new(&locales, &opts).format()
        });
        match f.call1(&JsValue::NULL, &JsValue::from(date.clone())) {
            Ok(res) => res.as_string().unwrap_or_default(),
            Err(_) => "–".to_string(),
        }
    })
}

/// `intervalLabel(ts, dur)` (app.js 4507-4513): Tooltip-Beschriftung eines
/// Abschnitts in Ortszeit (heute ohne Datum, ab einem Tag mit Wochentag).
/// `ts`/`dur` in Sekunden wie in der API.
pub fn interval_label(ts: f64, dur: f64) -> String {
    let date_part = if same_local_day(ts * 1000.0, dom::now_ms()) {
        String::new()
    } else {
        format!("{}, ", fmt_wdm(ts))
    };
    if dur <= 60.0 {
        format!("{}{} (1 min)", date_part, fmt_time(ts))
    } else if dur >= 86400.0 {
        format!(
            "{} {} – {} {}",
            fmt_wdm(ts),
            fmt_time(ts),
            fmt_wdm(ts + dur),
            fmt_time(ts + dur)
        )
    } else {
        format!(
            "{}{}–{} ({})",
            date_part,
            fmt_time(ts),
            fmt_time(ts + dur),
            short_dur(dur)
        )
    }
}

/// Zwischensummen eines Stunden-Bündels (JS `_end`/`_rw`/`_rs`/`_pw`/`_ps`).
struct Bucket {
    point: Point,
    end: f64,
    rw: f64,
    rs: f64,
    pw: f64,
    ps: f64,
}

/// Ausgabe-Eintrag: unveränderter Punkt oder Index ins Bündel-Array
/// (Reihenfolge wie im JS-`out`, vor der finalen Sortierung nach `ts`).
enum Out {
    Pass(Point),
    Buck(usize),
}

fn add_map(dst: &mut BTreeMap<String, f64>, src: &BTreeMap<String, f64>) {
    for (id, v) in src {
        *dst.entry(id.clone()).or_insert(0.0) += *v;
    }
}

/// `rebucketHours(series, step)` (app.js 4518-4541): Minutenpunkte zu
/// Stundenpunkten bündeln, damit alle Balken gleich lang sind.
/// Summenfelder werden addiert, Spitzenfelder (`conns`, `rssKib`,
/// `procP95Us`, `procMaxUs`) als Maximum, `rttMs`/`procP50Us` gewichtet;
/// Punkte mit Dauer > 3600 werden unverändert übernommen. Ergebnis
/// nach `ts` sortiert; `dur` der Bündel auf [60, 3600] begrenzt.
pub fn rebucket_hours(series: &[Point], step: f64) -> Vec<Point> {
    let mut buckets: Vec<Bucket> = Vec::new();
    let mut by_key: BTreeMap<u64, usize> = BTreeMap::new();
    let mut out: Vec<Out> = Vec::new();

    for p in series {
        let d = p.dur_or(step);
        if d > 3600.0 {
            out.push(Out::Pass(p.clone()));
            continue;
        }
        let mut key = (p.ts / 3600.0).floor() * 3600.0;
        if key == 0.0 {
            key = 0.0; // -0 und 0 zum selben Bündel
        }
        let idx = match by_key.get(&key.to_bits()) {
            Some(&i) => i,
            None => {
                let i = buckets.len();
                buckets.push(Bucket {
                    point: Point {
                        ts: key,
                        ..Point::default()
                    },
                    end: key,
                    rw: 0.0,
                    rs: 0.0,
                    pw: 0.0,
                    ps: 0.0,
                });
                by_key.insert(key.to_bits(), i);
                out.push(Out::Buck(i));
                i
            }
        };
        let b = &mut buckets[idx];
        // Summenfelder (SUM_KEYS)
        b.point.updates += p.updates;
        b.point.awareness += p.awareness;
        b.point.bytes_in += p.bytes_in;
        b.point.bytes_out += p.bytes_out;
        b.point.blob_up += p.blob_up;
        b.point.blob_up_bytes += p.blob_up_bytes;
        b.point.blob_down += p.blob_down;
        b.point.blob_down_bytes += p.blob_down_bytes;
        // Spitzenfelder (PEAK_KEYS): Maximum
        b.point.conns = b.point.conns.max(p.conns);
        b.point.rss_kib = b.point.rss_kib.max(p.rss_kib);
        b.point.proc_p95_us = b.point.proc_p95_us.max(p.proc_p95_us);
        b.point.proc_max_us = b.point.proc_max_us.max(p.proc_max_us);
        // Latenz, gewichtet mit `w = rttN || (rttMs > 0 ? 1 : 0)`
        let w = if !p.rtt_n.is_nan() && p.rtt_n != 0.0 {
            p.rtt_n
        } else if p.rtt_ms > 0.0 {
            1.0
        } else {
            0.0
        };
        if p.rtt_ms > 0.0 && w != 0.0 {
            b.rs += p.rtt_ms * w;
            b.rw += w;
        }
        // Typische Verarbeitung, gewichtet mit den Änderungen
        let u = p.updates;
        if u != 0.0 && !u.is_nan() && p.proc_p50_us > 0.0 {
            b.ps += p.proc_p50_us * u;
            b.pw += u;
        }
        add_map(&mut b.point.users, &p.users);
        add_map(&mut b.point.spaces, &p.spaces);
        b.end = b.end.max(p.ts + d);
    }

    for b in &mut buckets {
        b.point.dur = (b.end - b.point.ts).clamp(60.0, 3600.0);
        b.point.rtt_ms = if b.rw > 0.0 { b.rs / b.rw } else { 0.0 };
        b.point.rtt_n = b.rw;
        b.point.proc_p50_us = if b.pw > 0.0 { b.ps / b.pw } else { 0.0 };
    }

    let mut result: Vec<Point> = out
        .into_iter()
        .map(|e| match e {
            Out::Pass(p) => p,
            Out::Buck(i) => buckets[i].point.clone(),
        })
        .collect();
    result.sort_by(|a, b| a.ts.partial_cmp(&b.ts).unwrap_or(std::cmp::Ordering::Equal));
    result
}

/// Vorbereitung von `renderStats` (app.js 4544-4559): Punkte aus
/// `s.series` parsen (`ctx::parse_point`), nach `ts` sortieren, bei
/// Zeiträumen über 6 h per `rebucket_hours` bündeln, `ts`/`dur`-Listen
/// und Normierungseinheit (Minute bis 6 h, sonst Stunde) bestimmen.
pub fn prepare_series(s: &Value, range: &str) -> Prepared {
    let mut series: Vec<Point> = s
        .a("series")
        .into_iter()
        .filter(|p| p.f("ts").is_finite())
        .map(|p| parse_point(&p))
        .collect();
    series.sort_by(|a, b| a.ts.partial_cmp(&b.ts).unwrap_or(std::cmp::Ordering::Equal));

    let step = if s.f("step") == 3600.0 { 3600.0 } else { 60.0 };
    let now_s = s.f("now");
    let to = if now_s > 0.0 {
        now_s
    } else {
        (dom::now_ms() / 1000.0).floor()
    };
    let secs = range_secs(range);
    if secs > 6.0 * 3600.0 {
        series = rebucket_hours(&series, step);
    }
    let from = to - secs;
    let ts: Vec<f64> = series.iter().map(|p| p.ts).collect();
    let dur: Vec<f64> = series.iter().map(|p| p.dur_or(step)).collect();
    let (unit, unit_name, unit_short) = if secs <= 6.0 * 3600.0 {
        (60.0, "Minute", "min")
    } else {
        (3600.0, "Stunde", "h")
    };

    Prepared {
        series,
        ts,
        dur,
        from,
        to,
        step,
        range_secs: secs,
        unit,
        unit_name,
        unit_short,
    }
}
