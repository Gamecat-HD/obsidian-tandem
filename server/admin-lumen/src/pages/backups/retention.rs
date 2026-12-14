//! Aufbewahrung der automatischen Sicherungen (app.js 5060-5090):
//! retentionKeep, retentionDoomed, nextAutoText.
use crate::core::json::J;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use wasm_bindgen::JsValue;

/// Grund zu einem Namen hinzufügen (JS `add` mit `Set`): Reihenfolge
/// erhalten, ohne Duplikate.
fn add_reason(keep: &mut HashMap<String, Vec<String>>, name: &str, why: &str) {
    let reasons = keep.entry(name.to_string()).or_default();
    if !reasons.iter().any(|r| r == why) {
        reasons.push(why.to_string());
    }
}

/// Wie JS `x | 0` über `J::i`: fehlend/ungültig = 0, Nachkommastellen
/// werden abgeschnitten (zu 0 hin).
fn keep_count(cfg: &Value, key: &str) -> i64 {
    cfg.i(key)
}

/// 1:1-Port von `retentionKeep` (JS 5062-5076): Name -> Gründe in
/// Einfügereihenfolge ("Tag", "Woche", "Monat").
/// `autos`: nur automatische, neueste zuerst, Reihenfolge wie übergeben.
pub fn retention_keep(autos: &[Value], cfg: &Value) -> HashMap<String, Vec<String>> {
    let mut keep: HashMap<String, Vec<String>> = HashMap::new();

    // Tagesregel: erste max(0, keepDaily | 0) Einträge.
    let daily = keep_count(cfg, "keepDaily").clamp(0, autos.len() as i64);
    for b in autos.iter().take(daily as usize) {
        add_reason(&mut keep, &b.s("name"), "Tag");
    }

    let keep_weekly = keep_count(cfg, "keepWeekly");
    let keep_monthly = keep_count(cfg, "keepMonthly");
    let mut weeks: HashSet<i64> = HashSet::new();
    let mut months: HashSet<i64> = HashSet::new();
    for b in autos {
        // Fehlendes/ungültiges created (NaN) wie 0 behandeln (Normalfall:
        // gültige Zahl). JS floor(NaN) = NaN bliebe hier nicht abbildbar.
        let created = b.f("created");
        let created = if created.is_nan() { 0.0 } else { created };
        let day = (created / 86400.0).floor();
        // Woche ab Montag: floor((Tag + 3) / 7).
        let week = ((day + 3.0) / 7.0).floor() as i64;
        // Monat rein aus UTC-Jahr/Monat des Tages (Monat 0-basiert wie JS).
        let d = js_sys::Date::new(&JsValue::from_f64(day * 86400000.0));
        let ym = d.get_utc_full_year() as i64 * 100 + d.get_utc_month() as i64;
        // Beide Prüfungen unabhängig (JS-Vergleich der Größe als ganze Zahl,
        // damit negative Kontingente wie in JS nie auslösen).
        if (weeks.len() as i64) < keep_weekly && !weeks.contains(&week) {
            weeks.insert(week);
            add_reason(&mut keep, &b.s("name"), "Woche");
        }
        if (months.len() as i64) < keep_monthly && !months.contains(&ym) {
            months.insert(ym);
            add_reason(&mut keep, &b.s("name"), "Monat");
        }
    }
    keep
}

/// Was beim Speichern gelöscht würde (JS 5078-5082).
pub fn retention_doomed(autos: &[Value], cfg: &Value) -> Vec<Value> {
    if !cfg.b("auto") {
        return Vec::new();
    }
    let keep = retention_keep(autos, cfg);
    autos
        .iter()
        .filter(|b| !keep.contains_key(&b.s("name")))
        .cloned()
        .collect()
}

/// Text für "Nächste automatische" (JS 5084-5090).
pub fn next_auto_text(next_auto: &Value) -> String {
    // JS: nextAuto == null -> "aus"; hier ausserdem jeder Nicht-Zahl-Wert.
    let Some(t) = next_auto.as_f64() else {
        return "aus".to_string();
    };
    if t <= crate::core::dom::now_ms() / 1000.0 + 120.0 {
        return "innerhalb der nächsten Stunde".to_string();
    }
    format!(
        "{}–{}",
        crate::core::fmt::fmt_when(t),
        crate::core::fmt::fmt_time(t + 3600.0)
    )
}
