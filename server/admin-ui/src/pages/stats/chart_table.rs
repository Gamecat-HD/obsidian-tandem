//! Legende und Datentabelle eines Diagramms (app.js 4980-4997):
//! `legend` und `tableView`. Die Tabelle wird erst beim Aufklappen
//! der `details`-Hüllen gebaut (JS: `toggle`-Ereignis, einmalig).
use super::ctx::{ChartSeries, ChartSpec};
use super::timeseries::interval_label;
use crate::core::events::target_el;
use crate::core::region::Region;
use crate::ui::widgets::{table, th, TableOpts};
use lumivy::{view, View};
use std::cell::Cell;
use std::rc::Rc;

/// `legend(series)` (app.js 4980-4982): Farbpunkt je Reihe (`s{slot}`).
pub fn legend(series: &[ChartSeries]) -> View {
    let items: Vec<View> = series
        .iter()
        .map(|s| {
            view! {
                <li>
                    <span class="key" class={format!("s{}", s.slot)} aria-hidden="true"></span>
                    {s.name.clone()}
                </li>
            }
        })
        .collect();
    view! {
        <ul class="legend" aria-label="Reihen">
            {items}
        </ul>
    }
}

/// `tableView(o, series, fmt)` (app.js 4985-4997): `details.chart-table`
/// mit Zeile je Messpunkt, neueste zuerst; `None`-Werte als "–", bei
/// `sums` die Abschnittssumme (Kopf mit " (Summe)").
pub fn table_view(spec: &ChartSpec) -> View {
    let region = Region::new();
    let built = Rc::new(Cell::new(false));
    let owned = Rc::new(spec.clone());
    let handler_region = region.clone();
    let handler_built = built.clone();
    view! {
        <details class="chart-table" on:toggle={move |ev: &lumivy::Event| {
            // JS: nur beim Aufklappen und nur einmal bauen.
            if handler_built.get() || !details_open(ev) {
                return;
            }
            handler_built.set(true);
            let owned = owned.clone();
            handler_region.set(move || build_table_content(&owned));
        }}>
            <summary>"Als Tabelle"</summary>
            {region.view()}
        </details>
    }
}

/// Inhalt der Datentabelle bauen (JS beim ersten Aufklappen): Zeilen
/// neueste zuerst, fehlende `dur`-Werte = 60, `sums` je Reihe bevorzugt.
fn build_table_content(spec: &ChartSpec) -> View {
    let mut headers: Vec<crate::ui::widgets::Th> = vec![th("Zeitraum")];
    for s in &spec.series {
        let suffix = if s.sums.is_some() { " (Summe)" } else { "" };
        let mut header = th(&format!("{}{suffix}", s.name));
        header.class = Some("num".to_string());
        headers.push(header);
    }

    let mut rows: Vec<View> = Vec::with_capacity(spec.ts.len());
    for i in (0..spec.ts.len()).rev() {
        let dur = spec.dur.get(i).copied().unwrap_or(60.0);
        let mut cells: Vec<View> = vec![view! { <td>{interval_label(spec.ts[i], dur)}</td> }];
        for s in &spec.series {
            // Wie JS: `s.sums ? s.sums[i] : s.values[i]` (je Reihe).
            let v: Option<f64> = if let Some(sums) = &s.sums {
                sums.get(i).copied()
            } else {
                s.values.get(i).copied().flatten()
            };
            let text = v
                .map(|x| spec.format.apply(x))
                .unwrap_or_else(|| "–".to_string());
            cells.push(view! { <td class="num">{text}</td> });
        }
        rows.push(view! { <tr>{cells}</tr> });
    }

    let caption = if spec.name.is_empty() {
        "Messwerte".to_string()
    } else {
        spec.name.clone()
    };
    view! {
        <div class="scroll">
            {table(
                headers,
                rows,
                TableOpts {
                    empty: Some("Keine Messpunkte".to_string()),
                    caption: Some(caption),
                    ..Default::default()
                },
            )}
        </div>
    }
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
    let obj: wasm_bindgen::JsValue = target.into();
    js_sys::Reflect::get(&obj, &wasm_bindgen::JsValue::from_str("open"))
        .map(|v| v.as_bool().unwrap_or(false))
        .unwrap_or(false)
}
