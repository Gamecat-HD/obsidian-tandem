//! Port der Formatierung (app.js 59-165), de-DE. Zeiten: Sekunden oder
//! Millisekunden (Heuristik `to_ms` wie im JS). Ungültig = "–".
//! Umsetzung mit `js_sys::Intl` für identische Ausgabe.

pub fn fmt_num(n: f64) -> String {
    todo!()
}
/// Eine Nachkommastelle (nf1).
pub fn fmt_num1(n: f64) -> String {
    todo!()
}
/// Zwei Nachkommastellen (nf2).
pub fn fmt_num2(n: f64) -> String {
    todo!()
}
/// "1 Datei" / "3 Dateien".
pub fn plural(n: f64, one: &str, many: &str) -> String {
    todo!()
}
pub fn fmt_bytes(n: f64) -> String {
    todo!()
}
pub fn to_ms(t: f64) -> f64 {
    todo!()
}
pub fn fmt_abs(t: f64, with_sec: bool) -> String {
    todo!()
}
pub fn fmt_time(t: f64) -> String {
    todo!()
}
pub fn fmt_date_utc(t: f64) -> String {
    todo!()
}
/// "Heute", "Gestern", "Sa., 31.10.2026".
pub fn fmt_day_label(t: f64) -> String {
    todo!()
}
/// "heute 01:00", "morgen 01:00", sonst Datum + Zeit.
pub fn fmt_when(t: f64) -> String {
    todo!()
}
pub fn fmt_rel(t: f64) -> String {
    todo!()
}
pub fn fmt_span(s: f64) -> String {
    todo!()
}
/// "3 Tage 4 h" / "2 h 15 min" / "40 min".
pub fn fmt_duration(s: f64) -> String {
    todo!()
}
/// "0,42 ms" / "23 ms" / "1,2 s".
pub fn fmt_ms(ms: f64) -> String {
    todo!()
}
/// 12000 -> "12k".
pub fn fmt_compact(n: f64) -> String {
    todo!()
}
/// dfShort: "31.10.2026".
pub fn fmt_date_short(t: f64) -> String {
    todo!()
}
/// tfHMS: "13:05:09".
pub fn fmt_hms(t: f64) -> String {
    todo!()
}
/// dfUTCShort: "31. Okt.".
pub fn fmt_date_utc_short(t: f64) -> String {
    todo!()
}
/// Gleicher lokaler Kalendertag?
pub fn same_local_day(a_ms: f64, b_ms: f64) -> bool {
    todo!()
}
