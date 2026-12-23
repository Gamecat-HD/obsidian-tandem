//! Port der Formatierung (app.js 59-165), de-DE. Zeiten: Sekunden oder
//! Millisekunden (Heuristik `to_ms` wie im JS). Ungültig = "–".
//! Umsetzung mit `js_sys::Intl` für identische Ausgabe.

use js_sys::{Array, Date, Function, Object, Reflect};
use wasm_bindgen::JsValue;

fn jstr(s: &str) -> JsValue {
    JsValue::from_str(s)
}

fn jnum(n: f64) -> JsValue {
    JsValue::from_f64(n)
}

/// Options-Objekt für Intl-Konstruktoren über `Reflect.set`.
fn opts(entries: &[(&str, JsValue)]) -> Object {
    let o = Object::new();
    for (k, v) in entries.iter() {
        let _ = Reflect::set(&o, &jstr(k), v);
    }
    o
}

fn de_locales() -> Array {
    Array::of1(&jstr("de-DE"))
}

fn number_formatter(max_frac: f64) -> Function {
    let o = opts(&[("maximumFractionDigits", jnum(max_frac))]);
    js_sys::Intl::NumberFormat::new(&de_locales(), &o).format()
}

fn date_formatter(entries: &[(&str, JsValue)]) -> Function {
    let o = opts(entries);
    js_sys::Intl::DateTimeFormat::new(&de_locales(), &o).format()
}

/// Alle Formatter aus dem JS-Modul (thread_local zwischengespeichert).
struct Fmts {
    nf: Function,
    nf1: Function,
    nf2: Function,
    dtf: Function,
    dtf_sec: Function,
    df_short: Function,
    tf_hm: Function,
    tf_hms: Function,
    df_day_long: Function,
    df_utc: Function,
    df_utc_short: Function,
}

impl Fmts {
    fn new() -> Self {
        Fmts {
            nf: number_formatter(0.0),
            nf1: number_formatter(1.0),
            nf2: number_formatter(2.0),
            dtf: date_formatter(&[
                ("dateStyle", jstr("medium")),
                ("timeStyle", jstr("short")),
            ]),
            dtf_sec: date_formatter(&[
                ("dateStyle", jstr("medium")),
                ("timeStyle", jstr("medium")),
            ]),
            df_short: date_formatter(&[
                ("day", jstr("2-digit")),
                ("month", jstr("2-digit")),
                ("year", jstr("numeric")),
            ]),
            tf_hm: date_formatter(&[("hour", jstr("2-digit")), ("minute", jstr("2-digit"))]),
            tf_hms: date_formatter(&[
                ("hour", jstr("2-digit")),
                ("minute", jstr("2-digit")),
                ("second", jstr("2-digit")),
            ]),
            df_day_long: date_formatter(&[
                ("weekday", jstr("short")),
                ("day", jstr("2-digit")),
                ("month", jstr("2-digit")),
                ("year", jstr("numeric")),
            ]),
            df_utc: date_formatter(&[
                ("weekday", jstr("short")),
                ("day", jstr("numeric")),
                ("month", jstr("short")),
                ("year", jstr("numeric")),
                ("timeZone", jstr("UTC")),
            ]),
            df_utc_short: date_formatter(&[
                ("day", jstr("numeric")),
                ("month", jstr("short")),
                ("timeZone", jstr("UTC")),
            ]),
        }
    }
}

thread_local! {
    static FMTS: std::cell::RefCell<Option<Fmts>> = const { std::cell::RefCell::new(None) };
}

fn with_fmts<R>(f: impl FnOnce(&Fmts) -> R) -> R {
    FMTS.with(|cell| {
        let mut slot = cell.borrow_mut();
        let fmts = slot.get_or_insert_with(Fmts::new);
        f(fmts)
    })
}

fn call_fmt(f: &Function, v: &JsValue) -> String {
    match f.call1(&JsValue::NULL, v) {
        Ok(res) => res.as_string().unwrap_or_default(),
        Err(_) => "–".to_string(),
    }
}

fn num_with(select: impl FnOnce(&Fmts) -> &Function, n: f64) -> String {
    with_fmts(|fmts| call_fmt(select(fmts), &jnum(n)))
}

fn date_with(select: impl FnOnce(&Fmts) -> &Function, d: &Date) -> String {
    let v: JsValue = JsValue::from(d.clone());
    with_fmts(|fmts| call_fmt(select(fmts), &v))
}

/// JS `Math.round` (halbe Werte aufwärts).
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Zahl wie JS `String(n)` für bereits ganzzahlige Werte.
fn js_num(x: f64) -> String {
    if x == 0.0 {
        "0".to_string()
    } else {
        format!("{}", x)
    }
}

pub fn fmt_num(n: f64) -> String {
    if !n.is_finite() {
        return "–".to_string();
    }
    num_with(|f| &f.nf, n)
}
/// Eine Nachkommastelle (nf1).
pub fn fmt_num1(n: f64) -> String {
    if !n.is_finite() {
        return "–".to_string();
    }
    num_with(|f| &f.nf1, n)
}
/// Zwei Nachkommastellen (nf2).
pub fn fmt_num2(n: f64) -> String {
    if !n.is_finite() {
        return "–".to_string();
    }
    num_with(|f| &f.nf2, n)
}
/// "1 Datei" / "3 Dateien".
pub fn plural(n: f64, one: &str, many: &str) -> String {
    let n = if n.is_nan() || n == 0.0 { 0.0 } else { n };
    format!("{} {}", fmt_num(n), if n == 1.0 { one } else { many })
}
pub fn fmt_bytes(n: f64) -> String {
    if !n.is_finite() || n < 0.0 {
        return "–".to_string();
    }
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut n = n;
    let mut i = 0usize;
    while n >= 1024.0 && i < units.len() - 1 {
        n /= 1024.0;
        i += 1;
    }
    let s = if i == 0 {
        num_with(|f| &f.nf, n)
    } else if n < 10.0 {
        num_with(|f| &f.nf1, n)
    } else {
        num_with(|f| &f.nf, n)
    };
    format!("{} {}", s, units[i])
}
pub fn to_ms(t: f64) -> f64 {
    if !t.is_finite() || t <= 0.0 {
        return f64::NAN;
    }
    if t > 1e11 {
        t
    } else {
        t * 1000.0
    }
}
pub fn fmt_abs(t: f64, with_sec: bool) -> String {
    let ms = to_ms(t);
    if ms.is_nan() {
        return "–".to_string();
    }
    let d = Date::new(&jnum(ms));
    if with_sec {
        date_with(|f| &f.dtf_sec, &d)
    } else {
        date_with(|f| &f.dtf, &d)
    }
}
pub fn fmt_time(t: f64) -> String {
    let ms = to_ms(t);
    if ms.is_nan() {
        return "–".to_string();
    }
    date_with(|f| &f.tf_hm, &Date::new(&jnum(ms)))
}
pub fn fmt_date_utc(t: f64) -> String {
    let ms = to_ms(t);
    if ms.is_nan() {
        return "–".to_string();
    }
    date_with(|f| &f.df_utc, &Date::new(&jnum(ms)))
}

fn same_day_dates(a: &Date, b: &Date) -> bool {
    a.get_full_year() == b.get_full_year()
        && a.get_month() == b.get_month()
        && a.get_date() == b.get_date()
}

/// "Heute", "Gestern", "Sa., 31.10.2026".
pub fn fmt_day_label(t: f64) -> String {
    let ms = to_ms(t);
    if ms.is_nan() {
        return "–".to_string();
    }
    let d = Date::new(&jnum(ms));
    let now = Date::new_0();
    if same_day_dates(&d, &now) {
        return "Heute".to_string();
    }
    let y = Date::new(&jnum(now.get_time()));
    y.set_date(now.get_date() - 1);
    if same_day_dates(&d, &y) {
        return "Gestern".to_string();
    }
    date_with(|f| &f.df_day_long, &d)
}
/// "heute 01:00", "morgen 01:00", sonst Datum + Zeit.
pub fn fmt_when(t: f64) -> String {
    let ms = to_ms(t);
    if ms.is_nan() {
        return "–".to_string();
    }
    let d = Date::new(&jnum(ms));
    let now = Date::new_0();
    if same_day_dates(&d, &now) {
        return format!("heute {}", date_with(|f| &f.tf_hm, &d));
    }
    let tm = Date::new(&jnum(now.get_time()));
    tm.set_date(now.get_date() + 1);
    if same_day_dates(&d, &tm) {
        return format!("morgen {}", date_with(|f| &f.tf_hm, &d));
    }
    date_with(|f| &f.dtf, &d)
}
pub fn fmt_rel(t: f64) -> String {
    let ms = to_ms(t);
    if ms.is_nan() {
        return "–".to_string();
    }
    let d = (Date::now() - ms) / 1000.0;
    if d < -60.0 {
        return format!("in {}", fmt_span(-d));
    }
    if d < 45.0 {
        return "gerade eben".to_string();
    }
    if d < 86400.0 * 7.0 {
        return format!("vor {}", fmt_span(d));
    }
    date_with(|f| &f.df_short, &Date::new(&jnum(ms)))
}
pub fn fmt_span(s: f64) -> String {
    if s < 90.0 {
        return "1 min".to_string();
    }
    if s < 3600.0 {
        return format!("{} min", js_num(js_round(s / 60.0)));
    }
    if s < 86400.0 {
        return format!("{} h", js_num(js_round(s / 3600.0)));
    }
    let days = js_round(s / 86400.0);
    format!(
        "{}{}",
        js_num(days),
        if days == 1.0 { " Tag" } else { " Tagen" }
    )
}
/// "3 Tage 4 h" / "2 h 15 min" / "40 min".
pub fn fmt_duration(s: f64) -> String {
    if !s.is_finite() || s < 0.0 {
        return "–".to_string();
    }
    if s < 60.0 {
        return "unter 1 min".to_string();
    }
    let d = (s / 86400.0).floor();
    let hh = ((s % 86400.0) / 3600.0).floor();
    let mm = ((s % 3600.0) / 60.0).floor();
    if d > 0.0 {
        let mut out = format!("{} {}", js_num(d), if d == 1.0 { "Tag" } else { "Tage" });
        if hh > 0.0 {
            out.push_str(&format!(" {} h", js_num(hh)));
        }
        return out;
    }
    if hh > 0.0 {
        let mut out = format!("{} h", js_num(hh));
        if mm > 0.0 {
            out.push_str(&format!(" {} min", js_num(mm)));
        }
        return out;
    }
    format!("{} min", js_num(mm))
}
/// "0,42 ms" / "23 ms" / "1,2 s".
pub fn fmt_ms(ms: f64) -> String {
    if !ms.is_finite() || ms < 0.0 {
        return "–".to_string();
    }
    if ms >= 1000.0 {
        return format!("{} s", num_with(|f| &f.nf1, ms / 1000.0));
    }
    if ms >= 10.0 {
        return format!("{} ms", num_with(|f| &f.nf, ms));
    }
    format!("{} ms", num_with(|f| &f.nf2, ms))
}
/// 12000 -> "12k".
pub fn fmt_compact(n: f64) -> String {
    if !n.is_finite() {
        return "–".to_string();
    }
    if n.abs() >= 1e6 {
        return format!("{} Mio.", num_with(|f| &f.nf1, n / 1e6));
    }
    if n.abs() >= 1e4 {
        return format!("{}k", num_with(|f| &f.nf1, n / 1e3));
    }
    num_with(|f| &f.nf1, n)
}
/// dfShort: "31.10.2026".
pub fn fmt_date_short(t: f64) -> String {
    let ms = to_ms(t);
    if ms.is_nan() {
        return "–".to_string();
    }
    date_with(|f| &f.df_short, &Date::new(&jnum(ms)))
}
/// tfHMS: "13:05:09".
pub fn fmt_hms(t: f64) -> String {
    let ms = to_ms(t);
    if ms.is_nan() {
        return "–".to_string();
    }
    date_with(|f| &f.tf_hms, &Date::new(&jnum(ms)))
}
/// dfUTCShort: "31. Okt.".
pub fn fmt_date_utc_short(t: f64) -> String {
    let ms = to_ms(t);
    if ms.is_nan() {
        return "–".to_string();
    }
    date_with(|f| &f.df_utc_short, &Date::new(&jnum(ms)))
}
/// Gleicher lokaler Kalendertag?
pub fn same_local_day(a_ms: f64, b_ms: f64) -> bool {
    if !a_ms.is_finite() || !b_ms.is_finite() {
        return false;
    }
    let a = Date::new(&jnum(a_ms));
    let b = Date::new(&jnum(b_ms));
    same_day_dates(&a, &b)
}
