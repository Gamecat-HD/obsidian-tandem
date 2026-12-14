//! Zeiger und Tastatur in Diagrammen (app.js 4898-4964): `indexAt`,
//! `showAt`, `hide` und die Listener an SVG (`pointermove`/`pointerleave`)
//! und `figure` (`keydown`/`blur`). Tooltip-Inhalt kommt in die Region der
//! Sitzung; die Hover-Linie/-Punkte in die Hover-Gruppe des SVG.
use super::ctx::{ChartGeom, ChartSession};
use super::timeseries::interval_label;
use crate::core::dom::{by_id, listen, query, Listener};
use crate::core::events::{client_xy, key};
use crate::core::region::on_cleanup;
use crate::core::svg::Svg;
use lumen::{el, fragment, View};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{Element, EventTarget};

/// Listener an SVG und `figure` hängen (app.js 4944-4963) — nur für
/// Nicht-Mini-Diagramme. Listener via `core::dom::listen` am gefüllten
/// SVG-Element bzw. an der `figure`; Lebensdauer an den umgebenden
/// Inhalt binden (`on_cleanup`), damit sie beim Verlassen sterben.
pub(crate) fn attach(geom: Rc<ChartGeom>, session: &ChartSession) {
    let listeners: Rc<RefCell<Vec<Listener>>> = Rc::new(RefCell::new(Vec::new()));

    // Zeiger an der eingefüllten SVG (erstes Kindelement des SVG-Platzhalters).
    if let Some(host) = by_id(&session.host_id) {
        if let Some(svg_el) = host.first_element_child() {
            let target: &EventTarget = svg_el.unchecked_ref();
            {
                let g = geom.clone();
                let s = session.clone();
                let svg = svg_el.clone();
                listeners.borrow_mut().push(listen(target, "pointermove", false, move |ev| {
                    s.kbd.set(false);
                    let rect = svg.get_bounding_client_rect();
                    let px = client_xy(&ev).0 - rect.left();
                    let i = g.index_at(px, s.width.get());
                    if i != s.cur.get() {
                        show_at(&g, &s, i);
                    }
                }));
            }
            {
                let g = geom.clone();
                let s = session.clone();
                listeners.borrow_mut().push(listen(target, "pointerleave", false, move |_ev| {
                    s.cur.set(-1);
                    hide(&g, &s);
                }));
            }
        }
    }

    // Tastatur an der figure (app.js 4947-4963).
    if let Some(fig) = by_id(&session.fig_id) {
        let target: &EventTarget = fig.unchecked_ref();
        {
            let g = geom.clone();
            let s = session.clone();
            listeners.borrow_mut().push(listen(target, "keydown", false, move |ev| {
                if g.n() == 0 {
                    return;
                }
                let vis: Vec<i64> = (0..g.n())
                    .filter(|&k| g.visible[k])
                    .map(|k| k as i64)
                    .collect();
                if vis.is_empty() {
                    return;
                }
                let cur = s.cur.get();
                let p = vis.iter().position(|&v| v == cur);
                let last = vis.len() - 1;
                let next = match key(&ev).as_str() {
                    "ArrowRight" => {
                        vis[match p {
                            Some(p) => (p + 1).min(last),
                            None => last,
                        }]
                    }
                    "ArrowLeft" => {
                        vis[match p {
                            Some(p) => p.saturating_sub(1),
                            None => last,
                        }]
                    }
                    "Home" => vis[0],
                    "End" => vis[last],
                    "Escape" => {
                        s.cur.set(-1);
                        hide(&g, &s);
                        return;
                    }
                    _ => return,
                };
                ev.prevent_default();
                s.kbd.set(true);
                show_at(&g, &s, next);
            }));
        }
        {
            let g = geom.clone();
            let s = session.clone();
            listeners.borrow_mut().push(listen(target, "blur", false, move |_ev| {
                s.cur.set(-1);
                hide(&g, &s);
            }));
        }
    }

    // Alle Listener sterben mit dem umgebenden Inhalt (kein forget).
    on_cleanup(move || drop(listeners));
}

/// Punkt `i` zeigen (`showAt`, app.js 4912-4941): Hover-Gruppe füllen,
/// Tooltip-Region mit Abschnitts-Text und Reihenwerten befüllen
/// (bei Tastatur als `role="status"`, sonst `presentation`) und den
/// Tooltip neben der Linie positionieren. `i < 0` = verbergen.
pub(crate) fn show_at(geom: &ChartGeom, session: &ChartSession, i: i64) {
    session.cur.set(i);
    if i < 0 {
        hide(geom, session);
        return;
    }
    let idx = i as usize;
    if idx >= geom.n() {
        hide(geom, session);
        return;
    }
    let Some(hover) = hover_group(geom, session) else {
        hide(geom, session);
        return;
    };

    // Hover-Gruppe leeren (JS `clear(hover)`).
    while let Some(first) = hover.first_child() {
        if hover.remove_child(&first).is_err() {
            break;
        }
    }

    let width = session.width.get();
    let ts_i = geom.spec.ts[idx];
    let dur_i = geom.spec.dur[idx];
    let x = geom.sx((ts_i + dur_i / 2.0).max(geom.x0), width);
    let h = geom.spec.height_eff();
    let line = Svg::new("line")
        .attr("x1", &num(x))
        .attr("x2", &num(x))
        .attr("y1", &num(geom.pad_t))
        .attr("y2", &num(h - geom.pad_b));
    let _ = hover.append_child(&line.el);

    let stack = geom.is_stack();
    let mut acc = 0.0;
    for si in geom.draw_order() {
        let Some(series) = geom.spec.series.get(si) else { continue };
        let Some(v) = series.values.get(idx).copied().flatten() else { continue };
        let yv = if stack {
            acc += v;
            acc
        } else {
            v
        };
        let circle = Svg::new("circle")
            .attr("class", &format!("s{}", series.slot))
            .attr("cx", &num(x))
            .attr("cy", &num(geom.sy(yv)))
            .attr("r", "4");
        let _ = hover.append_child(&circle.el);
    }
    let _ = hover.set_attribute("visibility", "visible");

    // Tooltip-Inhalt in die Region der Sitzung (ersetzt synchron).
    let fmt = geom.spec.format;
    let unit_short = geom.spec.unit_short.clone();
    session.tip.set(|| {
        let mut rows: Vec<View> = Vec::new();
        rows.push(
            el("div")
                .class("tip-t")
                .child(interval_label(ts_i, dur_i))
                .build(),
        );
        for series in &geom.spec.series {
            let v = series.values.get(idx).copied().flatten();
            let val = match v {
                None => "keine Messung".to_string(),
                Some(val) => match &series.sums {
                    Some(sums) => fmt.apply(sums.get(idx).copied().unwrap_or(0.0)),
                    None => fmt.apply(val),
                },
            };
            let mut row = el("div").class("tip-r");
            let slot_class = format!("s{}", series.slot);
            row = row.child(
                el("span")
                    .class("key")
                    .class(&slot_class)
                    .attr("aria-hidden", "true")
                    .build(),
            );
            row = row.child(el("strong").child(val).build());
            row = row.child(el("span").class("dim").child(series.name.clone()).build());
            if series.sums.is_some() {
                if let (Some(val), Some(unit)) = (v, unit_short.as_deref()) {
                    row = row.child(
                        el("span")
                            .class("dim")
                            .child(format!(" · Ø {}/{}", fmt.apply(val), unit))
                            .build(),
                    );
                }
            }
            rows.push(row.build());
        }
        if stack {
            let total: f64 = geom
                .spec
                .series
                .iter()
                .map(|series| match &series.sums {
                    Some(sums) => sums.get(idx).copied().unwrap_or(0.0),
                    None => series.values.get(idx).copied().flatten().unwrap_or(0.0),
                })
                .sum();
            rows.push(
                el("div")
                    .class("tip-r")
                    .class("sum")
                    .child(el("span").class("key").attr("aria-hidden", "true").build())
                    .child(el("strong").child(fmt.apply(total)).build())
                    .child(el("span").class("dim").child("zusammen").build())
                    .build(),
            );
        }
        fragment(rows)
    });

    // Tooltip-Kasten zeigen und neben der Linie einhängen (wie JS:
    // Breite nach dem Unhide messen, bei Platzmangel links der Linie).
    let Some(tip) = by_id(&session.tip_id) else { return };
    let _ = tip.remove_attribute("hidden");
    let _ = tip.set_attribute(
        "role",
        if session.kbd.get() { "status" } else { "presentation" },
    );
    let tw = tip.offset_width() as f64;
    let left = if x + 12.0 + tw > width { x - 12.0 - tw } else { x + 12.0 };
    let _ = tip
        .style()
        .set_property("left", &format!("{}px", left.max(0.0)));
    let _ = tip
        .style()
        .set_property("top", &format!("{}px", geom.pad_t));
}

/// Hover-Gruppe im SVG finden: zuerst die Kennung `"{spec.id}-hover"`
/// (von `chart_draw` vergeben), sonst die Klasse `hover` im SVG-Host.
fn hover_group(geom: &ChartGeom, session: &ChartSession) -> Option<Element> {
    query(&format!("#{}-hover", geom.spec.id))
        .or_else(|| query(&format!("#{} .hover", session.host_id)))
}

/// Verbergen (`hide`, app.js 4942): Hover unsichtbar, Tooltip verstecken.
fn hide(geom: &ChartGeom, session: &ChartSession) {
    if let Some(hover) = hover_group(geom, session) {
        let _ = hover.set_attribute("visibility", "hidden");
    }
    if let Some(tip) = by_id(&session.tip_id) {
        let _ = tip.set_attribute("hidden", "");
    }
}

/// Zahl wie JS `String(v)` für ein SVG-Attribut.
fn num(v: f64) -> String {
    format!("{v}")
}
