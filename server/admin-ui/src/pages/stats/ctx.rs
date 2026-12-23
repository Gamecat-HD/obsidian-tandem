//! Gemeinsame Typen und reine Hilfen der Statistik (app.js 4434-5057).
//! Diese Datei ist vollständig implementiert (Architekt); die übrigen
//! Dateien des Bereichs sind Stubs und bauen gegen die Typen hier.
//!
//! Datenmodell: Die API liefert `series` als Objekte (server/src/metrics.rs,
//! `Point`). Statt `serde_json::Value` durch alle Dateien zu reichen, parst
//! `parse_point` jeden Punkt einmal in `Point`; `devices`, `users`,
//! `spaces` und `recent` bleiben `Value` und werden über `core::json::J`
//! gelesen (wie `s.users`, `s.devices`, `s.recent` im JS).
use crate::core::fmt::fmt_abs;
use crate::core::json::J;
use crate::core::region::Region;
use crate::state::space_name;
use serde_json::Value;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Zeiträume der Statistik (`RANGES`, app.js 4437): Kennung, Kurz- und Sekundenwert.
pub const RANGES: [(&str, &str, f64); 7] = [
    ("1h", "1 h", 3600.0),
    ("6h", "6 h", 21600.0),
    ("24h", "24 h", 86400.0),
    ("48h", "48 h", 172800.0),
    ("7d", "7 T", 604800.0),
    ("30d", "30 T", 2592000.0),
    ("90d", "90 T", 7776000.0),
];
/// Lange Zeitraumnamen als Tooltip (`RANGE_LONG`, app.js 4438).
pub const RANGE_LONG: &[(&str, &str)] = &[("7d", "7 Tage"), ("30d", "30 Tage"), ("90d", "90 Tage")];

/// Gibt es diesen Zeitraum? (`RANGES.some((r) => r[0] === range)`, app.js 4442).
pub fn is_range(range: &str) -> bool {
    RANGES.iter().any(|(r, _, _)| *r == range)
}
/// Sekunden des Zeitraums; unbekannt = 24 h (`RANGES[2]` wie im JS-Fallback).
pub fn range_secs(range: &str) -> f64 {
    for (r, _, secs) in RANGES {
        if r == range {
            return secs;
        }
    }
    86400.0
}
/// Tooltip-Text des Zeitraums, wenn es einen gibt.
pub fn range_long(range: &str) -> Option<&'static str> {
    for (r, label) in RANGE_LONG {
        if *r == range {
            return Some(label);
        }
    }
    None
}

/// Zahl aus einem Feld wie `Number(v[k]) || 0` (fehlend/NaN = 0, `f64::NAN` aus `J::f`).
pub fn num_or(v: &Value, k: &str) -> f64 {
    let n = v.f(k);
    if n.is_finite() {
        n
    } else {
        0.0
    }
}

/// Zahl eines Werts selbst wie `Number(v) || 0` (nur für JSON-Zahlen, kein String-Parsing).
fn val_num(v: &Value) -> f64 {
    v.as_f64().filter(|n| n.is_finite()).unwrap_or(0.0)
}

/// Kartenfeld (`users`/`spaces` je Punkt) als geordnete Abbildung Kennung -> Summe.
pub fn map_nums(v: &Value) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            out.insert(k.clone(), val_num(val));
        }
    }
    out
}

/// Ein Messpunkt der Zeitreihe (`Point` in server/src/metrics.rs; Felder in
/// JS-Schreibweise über `value(key)` erreichbar). `dur` ist der Rohwert aus
/// der API (0 = fehlend, dann greift `dur_or(step)` wie im JS).
#[derive(Clone, Debug, Default)]
pub struct Point {
    pub ts: f64,
    pub dur: f64,
    pub updates: f64,
    pub awareness: f64,
    pub bytes_in: f64,
    pub bytes_out: f64,
    pub blob_up: f64,
    pub blob_up_bytes: f64,
    pub blob_down: f64,
    pub blob_down_bytes: f64,
    /// Hoechste Zahl gleichzeitiger Verbindungen im Abschnitt.
    pub conns: f64,
    /// Hoechster RAM-Bedarf in KiB.
    pub rss_kib: f64,
    pub proc_p50_us: f64,
    pub proc_p95_us: f64,
    pub proc_max_us: f64,
    /// Mittlere Ping-Laufzeit in ms (0 = keine Messung).
    pub rtt_ms: f64,
    /// Gewicht der Latenzmessung (Anzahl Messminuten).
    pub rtt_n: f64,
    /// Aenderungen je Person (nur Stundenpunkte, sonst leer).
    pub users: BTreeMap<String, f64>,
    /// Aenderungen je Vault (nur Stundenpunkte, sonst leer).
    pub spaces: BTreeMap<String, f64>,
}

impl Point {
    /// Dauer des Abschnitts; fehlende/ungueltige Dauer durch `step` ersetzen.
    pub fn dur_or(&self, step: f64) -> f64 {
        if self.dur > 0.0 {
            self.dur
        } else {
            step
        }
    }
    /// Feld nach JS-Schluessel (`sums('bytesIn')` in renderStats): unbekannt = 0.
    pub fn value(&self, key: &str) -> f64 {
        match key {
            "ts" => self.ts,
            "dur" => self.dur,
            "updates" => self.updates,
            "awareness" => self.awareness,
            "bytesIn" => self.bytes_in,
            "bytesOut" => self.bytes_out,
            "blobUp" => self.blob_up,
            "blobUpBytes" => self.blob_up_bytes,
            "blobDown" => self.blob_down,
            "blobDownBytes" => self.blob_down_bytes,
            "conns" => self.conns,
            "rssKib" => self.rss_kib,
            "procP50Us" => self.proc_p50_us,
            "procP95Us" => self.proc_p95_us,
            "procMaxUs" => self.proc_max_us,
            "rttMs" => self.rtt_ms,
            "rttN" => self.rtt_n,
            _ => 0.0,
        }
    }
}

/// Einen API-Punkt in `Point` lesen (fehlende Felder = 0 wie `Number(..) || 0`).
pub fn parse_point(v: &Value) -> Point {
    Point {
        ts: num_or(v, "ts"),
        dur: num_or(v, "dur"),
        updates: num_or(v, "updates"),
        awareness: num_or(v, "awareness"),
        bytes_in: num_or(v, "bytesIn"),
        bytes_out: num_or(v, "bytesOut"),
        blob_up: num_or(v, "blobUp"),
        blob_up_bytes: num_or(v, "blobUpBytes"),
        blob_down: num_or(v, "blobDown"),
        blob_down_bytes: num_or(v, "blobDownBytes"),
        conns: num_or(v, "conns"),
        rss_kib: num_or(v, "rssKib"),
        proc_p50_us: num_or(v, "procP50Us"),
        proc_p95_us: num_or(v, "procP95Us"),
        proc_max_us: num_or(v, "procMaxUs"),
        rtt_ms: num_or(v, "rttMs"),
        rtt_n: num_or(v, "rttN"),
        users: map_nums(&v.o("users")),
        spaces: map_nums(&v.o("spaces")),
    }
}

/// Aufbereiteter Verlauf fuer alle Diagramme eines Zeitraums: das Ergebnis
/// von `prepare_series` (timeseries.rs) und Ersatz fuer das JS-Objekt
/// `common = { ts, dur, from, to, unitShort }` plus `series`/`rate`/`sums`.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub series: Vec<Point>,
    /// `series[i].ts` (finit, sortiert wie im JS).
    pub ts: Vec<f64>,
    /// Effektive Dauer je Punkt (`dur_or(step)`).
    pub dur: Vec<f64>,
    /// Beginn des Zeitraums (`now - rangeSecs`).
    pub from: f64,
    /// Ende des Zeitraums (`s.now` bzw. Browser-Zeit).
    pub to: f64,
    /// Schritt der API (60 oder 3600 Sekunden).
    pub step: f64,
    pub range_secs: f64,
    /// Normierungseinheit: 60 (bis 6 h) oder 3600 (darueber).
    pub unit: f64,
    /// "Minute" oder "Stunde".
    pub unit_name: &'static str,
    /// "min" oder "h" (Tooltip-Kuerzel).
    pub unit_short: &'static str,
}

impl Prepared {
    pub fn len(&self) -> usize {
        self.series.len()
    }
    pub fn is_empty(&self) -> bool {
        self.series.is_empty()
    }
    /// `sums(key)` aus renderStats: Feld je Punkt (Rohwerte des Abschnitts).
    pub fn sums(&self, key: &str) -> Vec<f64> {
        self.series.iter().map(|p| p.value(key)).collect()
    }
    /// `sums(key, scale)`: Feld je Punkt mit Faktor (z. B. KiB -> Byte).
    pub fn sums_scaled(&self, key: &str, scale: f64) -> Vec<f64> {
        self.series.iter().map(|p| p.value(key) * scale).collect()
    }
    /// `rate(arr)`: Mengen auf die Normierungseinheit umrechnen (`v * unit / dur[i]`).
    pub fn rate(&self, arr: &[f64]) -> Vec<f64> {
        arr.iter()
            .enumerate()
            .map(|(i, v)| {
                let d = self.dur.get(i).copied().unwrap_or(self.step);
                if d > 0.0 {
                    v * self.unit / d
                } else {
                    0.0
                }
            })
            .collect()
    }
}

/// Name/Farbe einer Person fuer die Nutzungs-Tabellen (`userName`, app.js 4608-4612).
#[derive(Clone, Debug)]
pub struct UserInfo {
    pub name: String,
    pub color: Option<String>,
    pub known: bool,
    pub admin: bool,
}

/// `userName(id)`: Admin-Oberflaeche gesondert, sonst Name/Farbe aus `users`.
pub fn user_info(users: &[Value], id: &str) -> UserInfo {
    if id == "admin-web" {
        return UserInfo {
            name: "Admin-Oberfläche".to_string(),
            color: None,
            known: false,
            admin: true,
        };
    }
    for u in users {
        if u.is_object() && u.s("id") == id {
            let name = u.s("name");
            let color = u.so("color");
            return UserInfo {
                name: if name.is_empty() { id.to_string() } else { name },
                color,
                known: true,
                admin: false,
            };
        }
    }
    UserInfo {
        name: id.to_string(),
        color: None,
        known: false,
        admin: false,
    }
}

/// `nameOf(kind, id)` aus updatesCard (app.js 4670): Anzeige-Name einer
/// Reihe in der Aufteilung nach Person (`users`) oder Vault (`spaces`).
pub fn split_name(kind: &str, id: &str, users: &[Value], spaces: &[Value]) -> String {
    if kind == "users" {
        if id == "admin-web" {
            return "Admin-Oberfläche".to_string();
        }
        for u in users {
            if u.is_object() && u.s("id") == id {
                let name = u.s("name");
                return if name.is_empty() { id.to_string() } else { name };
            }
        }
        id.to_string()
    } else {
        space_name(id, Some(spaces))
    }
}

/// Diagrammart (`kind` in `chart`, app.js 4746): Linie, Balken, Stufe, Stapel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChartKind {
    #[default]
    Line,
    Bar,
    Step,
    Stack,
}

/// Zahlenformat eines Diagramms bzw. seiner Achse. Ersetzt die JS-Funktions-
/// zeiger `format`/`axisFormat` (`fmtMs`, `fmtBytes`, `fmtNum`, `fmtCompact`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FmtKind {
    #[default]
    Num,
    Bytes,
    Ms,
    Compact,
}

impl FmtKind {
    /// Wert formatieren (de-DE ueber `core::fmt`).
    pub fn apply(&self, n: f64) -> String {
        match self {
            FmtKind::Num => crate::core::fmt::fmt_num(n),
            FmtKind::Bytes => crate::core::fmt::fmt_bytes(n),
            FmtKind::Ms => crate::core::fmt::fmt_ms(n),
            FmtKind::Compact => crate::core::fmt::fmt_compact(n),
        }
    }
    /// Binaere Skala (KiB-Schritte) fuer die Y-Ticks (`fmt === fmtBytes` im JS).
    pub fn is_bytes(&self) -> bool {
        matches!(self, FmtKind::Bytes)
    }
}

/// Eine Datenreihe eines Diagramms (`series[i]` in `chart`): `values` darf
/// `None` enthalten (Luecke, JS `null`); `sums` ist die optionale Summe des
/// Abschnitts fuer Tooltip und Datentabelle.
#[derive(Clone, Debug, Default)]
pub struct ChartSeries {
    pub name: String,
    /// Farbklasse `s{slot}` (0 = "Andere"/Tooltip-Summe, sonst 1..3).
    pub slot: i64,
    pub values: Vec<Option<f64>>,
    pub sums: Option<Vec<f64>>,
}

impl ChartSeries {
    /// Reihe ohne Luecken (jeder Wert vorhanden).
    pub fn new(name: &str, slot: i64, values: Vec<f64>) -> Self {
        ChartSeries {
            name: name.to_string(),
            slot,
            values: values.into_iter().map(Some).collect(),
            sums: None,
        }
    }
    /// Reihe mit expliziten Luecken (`Option::None` = keine Messung).
    pub fn opt(name: &str, slot: i64, values: Vec<Option<f64>>) -> Self {
        ChartSeries {
            name: name.to_string(),
            slot,
            values,
            sums: None,
        }
    }
}

/// Optionen eines Diagramms (`o` in `chart`, app.js 4742-4745).
/// `id` vergibt `chart()` selbst (JS: `chartSeq`); alle Angaben leer/0
/// werden dort wie im JS ersetzt (Hoehe 180, Format `fmtNum`).
#[derive(Clone, Debug)]
pub struct ChartSpec {
    pub id: String,
    pub ts: Vec<f64>,
    pub dur: Vec<f64>,
    pub from: f64,
    pub to: f64,
    pub kind: ChartKind,
    pub series: Vec<ChartSeries>,
    pub format: FmtKind,
    /// Achsenformat; `None` = wie `format`.
    pub axis_format: Option<FmtKind>,
    /// Hoehe in px (JS-Standard 180, Mini 52 in der Uebersicht).
    pub height: f64,
    /// Sparkline ohne Achsen/Tooltip (`mini`).
    pub mini: bool,
    /// Ersatz fuer die automatisch gebaute Screenreader-Zusammenfassung.
    pub label: Option<String>,
    /// Reihenname fuer die Zusammenfassung (`o.name || main0.name`).
    pub name: String,
    /// "je Minute"/"je Stunde" in Zusammenfassung/Tooltip (`perUnit`).
    pub per_unit: Option<String>,
    /// Ganzzahlige Y-Ticks bis 4 (`integer`, Verbindungs-Diagramm).
    pub integer: bool,
    /// Tooltip-Kuerzel der Normierungseinheit (`unitShort`, z. B. "min").
    pub unit_short: Option<String>,
}

impl Default for ChartSpec {
    fn default() -> Self {
        ChartSpec {
            id: String::new(),
            ts: Vec::new(),
            dur: Vec::new(),
            from: 0.0,
            to: 0.0,
            kind: ChartKind::Line,
            series: Vec::new(),
            format: FmtKind::Num,
            axis_format: None,
            height: 180.0,
            mini: false,
            label: None,
            name: String::new(),
            per_unit: None,
            integer: false,
            unit_short: None,
        }
    }
}

impl ChartSpec {
    /// Neu mit Zeitachse; leerer `dur` = 60 s je Punkt (JS-Vorgabe in `chart`).
    pub fn new(ts: Vec<f64>, dur: Vec<f64>, from: f64, to: f64, kind: ChartKind) -> Self {
        ChartSpec {
            dur,
            ts,
            from,
            to,
            kind,
            ..ChartSpec::default()
        }
    }
    /// Aus einem aufbereiteten Verlauf (JS: `{ ...common, kind, ... }`).
    pub fn from_prepared(prep: &Prepared, kind: ChartKind) -> Self {
        ChartSpec {
            ts: prep.ts.clone(),
            dur: prep.dur.clone(),
            from: prep.from,
            to: prep.to,
            unit_short: Some(prep.unit_short.to_string()),
            kind,
            ..ChartSpec::default()
        }
    }
    /// Effektives Achsenformat (`axisFormat || format` im JS).
    pub fn axis_fmt(&self) -> FmtKind {
        self.axis_format.unwrap_or(self.format)
    }
    /// Effektive Hoehe (`o.height || 180`).
    pub fn height_eff(&self) -> f64 {
        if self.height > 0.0 {
            self.height
        } else {
            180.0
        }
    }
}

/// Reine Geometrie eines Diagramms (Vorgaben aus `chart`, app.js 4746-4792):
/// Zeitfenster, Sichtbarkeit, Maxima, Y-Ticks und Screenreader-Zusammenfassung.
/// `chart_draw`/`chart_hover` lesen nur noch hiervon; der Zustand je Diagramm
/// (Zeigerindex, Tastaturmodus, Breite) liegt in `ChartSession`.
pub struct ChartGeom {
    pub spec: ChartSpec,
    /// Sichtbares Zeitfenster: `x0 = max(from, erster Punkt)`, `x1` s. JS.
    pub x0: f64,
    pub x1: f64,
    pub y_max: f64,
    pub y_ticks: Vec<f64>,
    pub all_zero: bool,
    /// Plot-Raender (`pad` im JS; Mini: alles 0 bis auf oben 2/unten 1).
    pub pad_l: f64,
    pub pad_r: f64,
    pub pad_t: f64,
    pub pad_b: f64,
    /// `visible[i]` = Punkt endet nach `x0`.
    pub visible: Vec<bool>,
    /// Kleinste Punktdauer (Sekunden; Lueckenerkennung), sonst 60.
    pub min_dur: f64,
    /// Screenreader-Zusammenfassung (`summary` im JS).
    pub summary: String,
    /// Index des hoechsten Wertes der Hauptreihe bzw. des Stapels (-1 = keiner).
    pub peak_i: i64,
    /// Index des letzten sichtbaren Wertes (-1 = keiner).
    pub last_i: i64,
}

impl ChartGeom {
    /// Geometrie aus der Spezifikation berechnen (JS 4756-4786).
    pub fn new(mut spec: ChartSpec) -> Self {
        let n = spec.ts.len();
        if spec.dur.len() != n {
            spec.dur.resize(n, 60.0);
        }
        let mini = spec.mini;
        let stack = spec.kind == ChartKind::Stack;
        let (pad_l, pad_r, pad_t, pad_b) = if mini {
            (0.0, 0.0, 2.0, 1.0)
        } else {
            (52.0, 12.0, 10.0, 24.0)
        };
        let first_start = if n > 0 { spec.ts[0] } else { spec.from };
        let x0 = spec.from.max(first_start);
        let last_end = if n > 0 {
            spec.ts[n - 1] + spec.dur[n - 1]
        } else {
            x0 + 60.0
        };
        let x1 = spec.to.max(last_end).max(x0 + 60.0);
        let visible: Vec<bool> = (0..n).map(|i| spec.ts[i] + spec.dur[i] > x0).collect();
        let min_dur = spec.dur.iter().copied().fold(f64::INFINITY, f64::min);
        let min_dur = if n > 0 && min_dur.is_finite() { min_dur } else { 60.0 };

        let mut max = 0.0f64;
        for i in 0..n {
            if !visible[i] {
                continue;
            }
            if stack {
                let mut sum = 0.0;
                for s in &spec.series {
                    sum += s.values.get(i).copied().flatten().unwrap_or(0.0);
                }
                if sum > max {
                    max = sum;
                }
            } else {
                for s in &spec.series {
                    if let Some(Some(v)) = s.values.get(i).map(|x| *x) {
                        if v > max {
                            max = v;
                        }
                    }
                }
            }
        }
        let all_zero = max <= 0.0;
        let y_ticks = if spec.integer && max <= 4.0 {
            let count = (max.ceil() as i64 + 1).max(2);
            (0..count).map(|v| v as f64).collect()
        } else {
            crate::pages::stats::ticks::nice_ticks(max, spec.format.is_bytes())
        };
        let y_max = y_ticks.last().copied().unwrap_or(1.0);

        // Hoechsten und letzten Wert der Hauptreihe (bzw. des Stapels) suchen.
        let mut peak_i: i64 = -1;
        let mut last_i: i64 = -1;
        let has_main = !spec.series.is_empty();
        for i in 0..n {
            if !visible[i] || !has_main {
                continue;
            }
            let v = if stack {
                let mut sum = 0.0;
                for s in &spec.series {
                    sum += s.values.get(i).copied().flatten().unwrap_or(0.0);
                }
                Some(sum)
            } else {
                spec.series[0].values.get(i).copied().flatten()
            };
            let Some(v) = v else { continue };
            last_i = i as i64;
            let peak_v = if peak_i >= 0 {
                if stack {
                    let pi = peak_i as usize;
                    let mut sum = 0.0;
                    for s in &spec.series {
                        sum += s.values.get(pi).copied().flatten().unwrap_or(0.0);
                    }
                    Some(sum)
                } else {
                    spec.series[0].values.get(peak_i as usize).copied().flatten()
                }
            } else {
                None
            };
            if peak_i < 0 || peak_v.map_or(true, |pv| v > pv) {
                peak_i = i as i64;
            }
        }

        let summary = if let Some(label) = &spec.label {
            label.clone()
        } else if n > 0 && has_main {
            let name = if !spec.name.is_empty() {
                spec.name.clone()
            } else {
                spec.series[0].name.clone()
            };
            let per = match &spec.per_unit {
                Some(p) if !p.is_empty() => format!(" je {p}"),
                _ => String::new(),
            };
            let mut text = format!(
                "{name}{per}, {} bis {}",
                fmt_abs(x0, false),
                fmt_abs(x1.min(spec.to), false)
            );
            if peak_i >= 0 {
                let pi = peak_i as usize;
                let peak_v = if stack {
                    let mut sum = 0.0;
                    for s in &spec.series {
                        sum += s.values.get(pi).copied().flatten().unwrap_or(0.0);
                    }
                    spec.format.apply(sum)
                } else {
                    spec.series
                        .first()
                        .and_then(|s| s.values.get(pi).copied().flatten())
                        .map(|v| spec.format.apply(v))
                        .unwrap_or_default()
                };
                let last_v = if stack {
                    let li = last_i.max(0) as usize;
                    let mut sum = 0.0;
                    for s in &spec.series {
                        sum += s.values.get(li).copied().flatten().unwrap_or(0.0);
                    }
                    spec.format.apply(sum)
                } else {
                    spec.series[0]
                        .values
                        .get(last_i.max(0) as usize)
                        .copied()
                        .flatten()
                        .map(|v| spec.format.apply(v))
                        .unwrap_or_default()
                };
                text.push_str(&format!(
                    "; höchster Wert {peak_v} ({}); zuletzt {last_v}",
                    crate::pages::stats::timeseries::interval_label(spec.ts[pi], spec.dur[pi])
                ));
            } else {
                text.push_str("; keine Werte");
            }
            text
        } else {
            "Keine Daten".to_string()
        };

        ChartGeom {
            spec,
            x0,
            x1,
            y_max,
            y_ticks,
            all_zero,
            pad_l,
            pad_r,
            pad_t,
            pad_b,
            visible,
            min_dur,
            summary,
            peak_i,
            last_i,
        }
    }

    pub fn is_stack(&self) -> bool {
        self.spec.kind == ChartKind::Stack
    }
    pub fn n(&self) -> usize {
        self.spec.ts.len()
    }
    /// Zeit zu Pixel-X (`sx` im JS) bei Plotbreite `w` (Gesamtbreite des SVG).
    pub fn sx(&self, t: f64, w: f64) -> f64 {
        self.pad_l + (t - self.x0) / (self.x1 - self.x0) * (w - self.pad_l - self.pad_r)
    }
    pub fn plot_w(&self, w: f64) -> f64 {
        w - self.pad_l - self.pad_r
    }
    pub fn plot_h(&self) -> f64 {
        self.spec.height_eff() - self.pad_t - self.pad_b
    }
    /// Wert zu Pixel-Y (`sy` im JS).
    pub fn sy(&self, v: f64) -> f64 {
        self.pad_t + (1.0 - v / self.y_max) * self.plot_h()
    }
    /// Wert der Hauptreihe; beim Stapel die Summe aller Reihen (`valAt` im JS).
    pub fn val_at(&self, i: usize) -> Option<f64> {
        if self.is_stack() {
            let mut sum = 0.0;
            for s in &self.spec.series {
                sum += s.values.get(i).copied().flatten().unwrap_or(0.0);
            }
            Some(sum)
        } else {
            self.spec
                .series
                .first()
                .and_then(|s| s.values.get(i).copied().flatten())
        }
    }
    /// Luecke vor Punkt `i`? (JS: `gap` mit `0.5 * minDur` Toleranz).
    pub fn gap(&self, i: usize) -> bool {
        i > 0
            && self.spec.ts.get(i).copied().unwrap_or(0.0)
                > self.spec.ts[i - 1] + self.spec.dur[i - 1] + 0.5 * self.min_dur
    }
    /// Zeichenreihenfolge der Reihen als Indizes (Stapel: nach `slot` sortiert).
    pub fn draw_order(&self) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..self.spec.series.len()).collect();
        if self.is_stack() {
            idx.sort_by_key(|&i| self.spec.series[i].slot);
        }
        idx
    }
    /// Index des Punktes zu Pixel-X (`indexAt` im JS); -1 = keiner in Reichweite.
    pub fn index_at(&self, px: f64, w: f64) -> i64 {
        let n = self.n();
        if n == 0 {
            return -1;
        }
        let denom = (w - self.pad_l - self.pad_r).max(1.0);
        let t = self.x0 + (px - self.pad_l) / denom * (self.x1 - self.x0);
        let mut best: i64 = -1;
        let mut bd = f64::INFINITY;
        for i in 0..n {
            if !self.visible[i] {
                continue;
            }
            if t >= self.spec.ts[i] && t < self.spec.ts[i] + self.spec.dur[i] {
                return i as i64;
            }
            let d = (self.spec.ts[i] + self.spec.dur[i] / 2.0 - t).abs();
            if d < bd {
                bd = d;
                best = i as i64;
            }
        }
        if best >= 0 && bd <= self.spec.dur[best as usize] * 1.5 {
            best
        } else {
            -1
        }
    }
}

/// Laufzeit-Zustand eines Diagramms ausserhalb der reinen Geometrie:
/// Kennungen der DOM-Knoten, Tooltip-Bereich und Zeiger-/Tastaturstand.
/// Wird von `chart()` erzeugt und an `chart_draw`/`chart_hover` gegeben.
#[derive(Clone)]
pub struct ChartSession {
    /// Kennung des SVG-Platzhalters (`core::svg::host`).
    pub host_id: String,
    /// Kennung der umschliessenden `figure`.
    pub fig_id: String,
    /// Kennung des Tooltip-Kastens.
    pub tip_id: String,
    /// Kennung des Tastatur-Hinweises.
    pub hint_id: String,
    /// Tooltip-Inhalt (wird von `show_at` ersetzt).
    pub tip: Region,
    /// Aktuell gezeigter Punkt (-1 = keiner).
    pub cur: Rc<Cell<i64>>,
    /// Anzeige wurde per Tastatur ausgeloest (Tooltip als Status).
    pub kbd: Rc<Cell<bool>>,
    /// Zuletzt gemessene Breite der `figure` in px (0 = noch nicht gemessen).
    pub width: Rc<Cell<f64>>,
}

impl ChartSession {
    /// Neue Sitzung zur Diagramm-Kennung `id` (von `chart()` vergeben).
    pub fn new(id: &str) -> Self {
        ChartSession {
            host_id: format!("{id}-svg"),
            fig_id: id.to_string(),
            tip_id: format!("{id}-tip"),
            hint_id: format!("{id}-hint"),
            tip: Region::new(),
            cur: Rc::new(Cell::new(-1)),
            kbd: Rc::new(Cell::new(false)),
            width: Rc::new(Cell::new(0.0)),
        }
    }
}
