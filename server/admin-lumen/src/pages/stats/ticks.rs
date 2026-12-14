//! Achsen-Beschriftungen der Diagramme (app.js 4999-5055):
//! `niceTicks` (Y) und `timeTicks` (X, Ortszeit mit Kalenderarithmetik).
//! Reine Logik ohne DOM — von `chart_draw` benutzt.

use js_sys::{Array, Date, Function, Object, Reflect};
use wasm_bindgen::JsValue;

/// Ein X-Achsen-Strich (`{ t, label, major }` bei `timeTicks`).
#[derive(Clone, Debug)]
pub struct TimeTick {
    /// Zeit des Strichs (Sekunden wie in der Zeitreihe).
    pub t: f64,
    pub label: String,
    /// Tages-/Monatsgrenze (fett Klasse `major`).
    pub major: bool,
}

/// JS `Math.round` (halbe Werte aufwärts). Die Werte hier sind nie negativ,
/// deshalb reicht `floor(x + 0.5)`.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `niceTicks(max, binary)` (app.js 5000-5017): 0 … Max in 3–4 Schritten;
/// `binary` für Bytes (1, 2, 4 … KiB statt 1.000 B). Bei `max <= 0`: `[0, 1]`.
pub fn nice_ticks(max: f64, binary: bool) -> Vec<f64> {
    // JS `!(max > 0)` fängt auch NaN ab.
    if !(max > 0.0) {
        return vec![0.0, 1.0];
    }
    let raw = max / 3.0;
    let step = if binary && max >= 1024.0 {
        let unit = 1024f64.powf((raw.ln() / 1024f64.ln()).floor());
        let m = raw / unit;
        const CAND: [f64; 10] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0];
        let k = CAND.iter().copied().find(|k| *k >= m).unwrap_or(1024.0);
        k * unit
    } else {
        let p = 10f64.powf(raw.log10().floor());
        let m = raw / p;
        let s = if m <= 1.0 {
            1.0
        } else if m <= 2.0 {
            2.0
        } else if m <= 2.5 {
            2.5
        } else if m <= 5.0 {
            5.0
        } else {
            10.0
        };
        s * p
    };
    // Schutz gegen Endlosschleife bei entarteten Werten (das JS liefe dort hängen).
    if !step.is_finite() || step <= 0.0 {
        return vec![0.0, 1.0];
    }
    let mut out: Vec<f64> = Vec::new();
    let mut v = 0.0f64;
    let mut guard = 0usize;
    while v < max + step && guard < 10_000 {
        out.push(js_round(v * 1e6) / 1e6);
        v += step;
        guard += 1;
    }
    if let Some(last) = out.last().copied() {
        if last < max {
            out.push(last + step);
        }
    }
    out
}

/// `timeTicks(x0, x1)` (app.js 5020-5055): Zeitstriche im Fenster, Schritt
/// je nach Spanne (Minute bis 30 Tage); stimmt auch über Zeitumstellungen.
pub fn time_ticks(x0: f64, x1: f64) -> Vec<TimeTick> {
    const STEPS: [f64; 16] = [
        60.0,
        120.0,
        300.0,
        600.0,
        900.0,
        1800.0,
        3600.0,
        2.0 * 3600.0,
        3.0 * 3600.0,
        6.0 * 3600.0,
        12.0 * 3600.0,
        86400.0,
        2.0 * 86400.0,
        7.0 * 86400.0,
        14.0 * 86400.0,
        30.0 * 86400.0,
    ];
    let span = x1 - x0;
    let want = 6.0;
    let step_s = STEPS
        .iter()
        .copied()
        .find(|s| span / s <= want + 1.0)
        .unwrap_or(STEPS[STEPS.len() - 1]);
    let mut out: Vec<TimeTick> = Vec::new();

    // Minuten-/Sekundenschritte: auf das Raster aufrunden.
    if step_s < 3600.0 {
        let mut t = (x0 / step_s).ceil() * step_s;
        while t <= x1 && out.len() < 14 {
            let d = date_at(t);
            let midnight = d.get_hours() == 0 && d.get_minutes() == 0;
            out.push(TimeTick {
                t,
                label: crate::core::fmt::fmt_time(t),
                major: midnight,
            });
            t += step_s;
        }
        return out;
    }

    // Stundenstriche: auf das `nh`-Stundenraster in Ortszeit ausrichten.
    if step_s < 86400.0 {
        let nh = step_s / 3600.0;
        let d = date_at(x0);
        d.set_minutes(0);
        d.set_seconds(0);
        d.set_milliseconds(0);
        if d.get_time() / 1000.0 < x0 {
            d.set_hours(d.get_hours() + 1);
        }
        while (d.get_hours() as f64) % nh != 0.0 {
            d.set_hours(d.get_hours() + 1);
        }
        let mut k = 0usize;
        while d.get_time() / 1000.0 <= x1 && k < 40 {
            let t = d.get_time() / 1000.0;
            let midnight = d.get_hours() == 0;
            out.push(TimeTick {
                t,
                label: if midnight {
                    tf_wdm(&d)
                } else {
                    crate::core::fmt::fmt_time(t)
                },
                major: midnight,
            });
            d.set_hours(d.get_hours() + nh as u32);
            k += 1;
        }
        return out;
    }

    // Tagesstriche: ab Mitternacht, Schritt in Tagen.
    let nd = js_round(step_s / 86400.0);
    let d = date_at(x0);
    d.set_hours(0);
    d.set_minutes(0);
    d.set_seconds(0);
    d.set_milliseconds(0);
    if d.get_time() / 1000.0 < x0 {
        d.set_date(d.get_date() + 1);
    }
    let mut k = 0usize;
    while d.get_time() / 1000.0 <= x1 && k < 40 {
        out.push(TimeTick {
            t: d.get_time() / 1000.0,
            label: if span <= 8.0 * 86400.0 {
                tf_wdm(&d)
            } else {
                tf_dm(&d)
            },
            major: d.get_date() == 1,
        });
        d.set_date(d.get_date() + nd as u32);
        k += 1;
    }
    out
}

/// `new Date(t * 1000)` für Sekunden seit Epoche.
fn date_at(t: f64) -> Date {
    Date::new(&JsValue::from_f64(t * 1000.0))
}

fn jstr(s: &str) -> JsValue {
    JsValue::from_str(s)
}

/// Formatter wie im JS-Modul (`Intl.DateTimeFormat('de-DE', …)`).
fn date_formatter(entries: &[(&str, JsValue)]) -> Function {
    let o = Object::new();
    for (k, v) in entries.iter() {
        let _ = Reflect::set(&o, &jstr(k), v);
    }
    let locales = Array::of1(&jstr("de-DE"));
    js_sys::Intl::DateTimeFormat::new(&locales, &o).format()
}

/// Private Datumsformate aus app.js: `tfWDM` und `tfDM`.
struct TfFmts {
    /// `tfWDM`: Wochentag kurz, Tag.Monat (app.js 4506).
    wdm: Function,
    /// `tfDM`: Tag.Monat (app.js 4505).
    dm: Function,
}

impl TfFmts {
    fn new() -> Self {
        TfFmts {
            wdm: date_formatter(&[
                ("weekday", jstr("short")),
                ("day", jstr("2-digit")),
                ("month", jstr("2-digit")),
            ]),
            dm: date_formatter(&[("day", jstr("2-digit")), ("month", jstr("2-digit"))]),
        }
    }
}

thread_local! {
    static TF_FMTS: std::cell::RefCell<Option<TfFmts>> = const { std::cell::RefCell::new(None) };
}

fn with_tf<R>(f: impl FnOnce(&TfFmts) -> R) -> R {
    TF_FMTS.with(|cell| {
        let mut slot = cell.borrow_mut();
        f(slot.get_or_insert_with(TfFmts::new))
    })
}

fn fmt_with(f: &Function, d: &Date) -> String {
    match f.call1(&JsValue::NULL, &JsValue::from(d.clone())) {
        Ok(res) => res.as_string().unwrap_or_default(),
        Err(_) => String::new(),
    }
}

/// `tfWDM.format(d)`: "Sa., 31.10.".
fn tf_wdm(d: &Date) -> String {
    with_tf(|f| fmt_with(&f.wdm, d))
}

/// `tfDM.format(d)`: "31.10.".
fn tf_dm(d: &Date) -> String {
    with_tf(|f| fmt_with(&f.dm, d))
}
