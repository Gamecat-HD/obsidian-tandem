//! Wochenübersicht "Wann wird synchronisiert" (app.js 4701-4734,
//! `heatmapCard`): Wochentag × Stunde (Ortszeit) als Raster mit
//! Tages-/Stundenbeschriftung, Zell-Tooltips und Datentabelle
//! (erst beim Aufklappen gebaut).
use super::ctx::Prepared;
use crate::core::events::target_el;
use crate::core::fmt::fmt_num;
use crate::core::region::Region;
use crate::ui::widgets::{table, th, TableOpts, Th};
use lumivy::{el, view, View};
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsValue;

/// Kurze Wochentage, Zeile 0 = Montag (`days` im JS).
const DAYS: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
/// Lange Wochentage für die Tooltips (`daysLong` im JS).
const DAYS_LONG: [&str; 7] = [
    "Montag",
    "Dienstag",
    "Mittwoch",
    "Donnerstag",
    "Freitag",
    "Samstag",
    "Sonntag",
];

/// `heatmapCard(series, dur)` (app.js 4702-4734): `prep.series`/`prep.dur`
/// statt der JS-Argumente; die Änderungsmenge eines langen Punktes wird
/// gleichmäßig auf die von ihm abgedeckten Stunden verteilt.
pub fn heatmap_card(prep: &Prepared) -> View {
    let grid = heat_grid(prep);
    // `Math.max(1, ...grid.flat())`: größter Rasterwert, mindestens 1.
    let max = grid
        .iter()
        .flatten()
        .copied()
        .fold(1.0f64, f64::max);

    // Raster: leere Ecke, Stundenköpfe, dann je Tag 24 Zellen.
    let mut heat = el("div")
        .class("heat")
        .attr("role", "img")
        .attr(
            "aria-label",
            "Änderungen nach Wochentag und Uhrzeit; Werte in der Tabelle darunter",
        )
        .child(view! { <span></span> });
    for hh in 0..24usize {
        let mut label = el("span").class("hh");
        if hh % 3 == 0 {
            label = label.child(hh.to_string());
        }
        heat = heat.child(label.build());
    }
    for d in 0..7usize {
        heat = heat.child(view! { <span class="dd">{DAYS[d]}</span> });
        for hh in 0..24usize {
            let v = grid[d][hh];
            // `0.12 + 0.88 * (v / max)` für Werte > 0, sonst 0.
            let a = if v > 0.0 {
                0.12 + 0.88 * (v / max)
            } else {
                0.0
            };
            heat = heat.child(view! {
                <span
                    class="cell"
                    title={format!(
                        "{} {}–{} Uhr: {} Änderungen",
                        DAYS_LONG[d],
                        hh,
                        hh + 1,
                        fmt_num(v.round())
                    )}
                    style={format!("--a:{a}")}
                ></span>
            });
        }
    }

    // Datentabelle: erst beim Aufklappen einmalig in die Region bauen.
    let table_region = Region::new();
    let table_built = Rc::new(Cell::new(false));
    let toggle_region = table_region.clone();
    let toggle_built = table_built.clone();
    let det = view! {
        <details class="chart-table" on:toggle={move |ev: &lumivy::Event| {
            // `det.open` und der einmalige Bau (`children.length > 1`).
            if !details_open(ev) || toggle_built.get() {
                return;
            }
            toggle_built.set(true);
            toggle_region.set(move || {
                view! { <div class="scroll">{heat_table(grid)}</div> }
            });
        }}>
            <summary>"Als Tabelle"</summary>
            {table_region.view()}
        </details>
    };

    view! {
        <section class="card chart-card">
            <div class="card-head">
                <h2>"Wann wird synchronisiert"</h2>
            </div>
            <div class="card-body">
                {heat.build()}
                {det}
            </div>
        </section>
    }
}

/// Raster `[[f64; 24]; 7]` (Zeile 0 = Montag) aus den Punkten füllen:
/// je Punkt mit Änderungen die Menge gleichmäßig auf seine Stunden verteilen
/// (Ortszeit über `js_sys::Date`).
fn heat_grid(prep: &Prepared) -> [[f64; 24]; 7] {
    let mut grid = [[0.0f64; 24]; 7];
    for (i, p) in prep.series.iter().enumerate() {
        let v = p.updates;
        if !v.is_finite() || v == 0.0 {
            continue;
        }
        let Some(&d) = prep.dur.get(i) else {
            continue;
        };
        let parts = (d / 3600.0).round().max(1.0);
        if !parts.is_finite() {
            continue;
        }
        for k in 0..parts as usize {
            let ms = (p.ts + k as f64 * 3600.0) * 1000.0;
            if !ms.is_finite() {
                continue;
            }
            let date = js_sys::Date::new(&JsValue::from_f64(ms));
            // JS: 0 = Sonntag; Zeile 0 = Montag.
            let day = (date.get_day() as usize + 6) % 7;
            let hour = date.get_hours() as usize % 24;
            grid[day][hour] += v / parts;
        }
    }
    grid
}

/// `open`-Eigenschaft des `details`-Ziels lesen. Das web-sys-Feature
/// `HtmlDetailsElement` ist im Workspace nicht aktiviert, daher die
/// Eigenschaft über `Reflect` lesen (wie JS `det.open`).
fn details_open(ev: &lumivy::Event) -> bool {
    let Some(raw) = ev.raw().and_then(|r| r.downcast_ref::<web_sys::Event>()) else {
        return false;
    };
    let Some(target) = target_el(raw) else {
        return false;
    };
    let obj: JsValue = target.into();
    js_sys::Reflect::get(&obj, &JsValue::from_str("open"))
        .map(|v| v.as_bool().unwrap_or(false))
        .unwrap_or(false)
}

/// Datentabelle des Rasters (`table(...)` in app.js 4730-4731).
fn heat_table(grid: [[f64; 24]; 7]) -> View {
    let mut headers: Vec<Th> = Vec::with_capacity(25);
    headers.push(th("Wochentag"));
    for i in 0..24usize {
        headers.push(Th {
            text: i.to_string(),
            class: Some("num".to_string()),
            sr: None,
        });
    }
    let mut rows: Vec<View> = Vec::with_capacity(7);
    for d in 0..7usize {
        // Erste Zelle je Zeile als `<th scope="row">` (wie `widgets::th`).
        let mut tr = el("tr").child(view! { <th scope="row">{DAYS[d]}</th> });
        for hh in 0..24usize {
            let v = grid[d][hh];
            let txt = if v != 0.0 {
                Some(fmt_num(v.round()))
            } else {
                None
            };
            tr = tr.child(view! { <td class="num">{txt.map(View::from)}</td> });
        }
        rows.push(tr.build());
    }
    table(
        headers,
        rows,
        TableOpts {
            caption: Some("Änderungen nach Wochentag und Stunde".to_string()),
            ..Default::default()
        },
    )
}
