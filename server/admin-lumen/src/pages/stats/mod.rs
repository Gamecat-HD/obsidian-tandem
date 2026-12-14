//! Statistik (app.js 4434-5057): Einstieg `view()`, dahinter die
//! aufgeteilten Dateien `kpis`, `timeseries`, `ticks`, `chart*`,
//! `updates`, `heatmap`, `tables`, `render` und der gemeinsame
//! Typen-Kontext `ctx` (vollständig implementiert, kein Stub).
use crate::core::dom;
use crate::core::http::{enc, get_quiet, ApiError};
use crate::core::prefs::{read_pref, write_pref};
use crate::core::region::effect;
use crate::core::task::BoxFut;
use crate::pages::stats::ctx::{is_range, range_long, RANGES};
use crate::pages::stats::render::render_stats;
use crate::state::{load_spaces, load_users};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::page::{page, refresh_button, Loader};
use lumen::{el, fragment, signal, View};
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

pub mod chart;
pub mod chart_draw;
pub mod chart_hover;
pub mod chart_table;
pub mod ctx;
pub mod heatmap;
pub mod kpis;
pub mod render;
pub mod tables;
pub mod ticks;
pub mod timeseries;
pub mod updates;

/// Bequemer Zugriff für andere Bereiche (Übersicht nutzt die Kennzahlen
/// und das Mini-Diagramm): `stats_kpis` bleibt hier re-exportiert.
pub use kpis::{stats_kpis, weighted_rtt, StatsKpis};

/// `viewStats()` (app.js 4440-4465): Zeitraum-Segment + Lade-Bereich.
/// Zeitraum aus Pref `stats.range` (ungültig = "24h"), Laden per
/// `ui::page::Loader` mit `GET stats?range=…` (quiet) plus Personen-/
/// Vault-Listen aus dem Cache; Pref erst nach Erfolg schreiben,
/// bei Fehler Segment auf den zuletzt gezeigten Zeitraum zurücksetzen.
pub fn view() -> View {
    // Zeitraum aus Pref; unbekannt = "24h".
    let initial = match read_pref("stats.range") {
        Some(r) if is_range(&r) => r,
        _ => "24h".to_string(),
    };
    let range = signal(initial.clone());
    let shown: Rc<RefCell<String>> = Rc::new(RefCell::new(initial.clone()));

    // Slot fuer den Loader, weil die Klick-Handler ihn beim Bau brauchen.
    let slot: Rc<RefCell<Option<Loader>>> = Rc::new(RefCell::new(None));

    let btns: Rc<Vec<(String, Btn)>> = Rc::new(
        RANGES
            .iter()
            .map(|(r, label, _)| (r.to_string(), Btn::new(label)))
            .collect(),
    );

    let paint: Rc<dyn Fn()> = {
        let range = range.clone();
        let btns = btns.clone();
        Rc::new(move || {
            let cur = range.get_untracked();
            for (r, btn) in btns.iter() {
                if let Some(el) = dom::by_id(&btn.id) {
                    let _ = el.set_attribute(
                        "aria-pressed",
                        if *r == cur { "true" } else { "false" },
                    );
                }
            }
        })
    };

    // Klick-Handler brauchen paint und slot; Ansichten danach bauen.
    let mut seg_children: Vec<View> = Vec::new();
    for ((r, _label, _), (key, btn)) in RANGES.iter().zip(btns.iter()) {
        let start = if *r == initial { "true" } else { "false" };
        let opts = BtnOpts {
            title: range_long(r).map(str::to_string),
            attrs: vec![("aria-pressed".to_string(), start.to_string())],
            ..Default::default()
        };
        let range = range.clone();
        let paint = paint.clone();
        let slot = slot.clone();
        let key = key.clone();
        seg_children.push(btn.view_opts(Kind::Tonal, opts, move || {
            if key != range.get_untracked() {
                range.set(key.clone());
                paint();
                let loaded = slot.borrow().clone();
                if let Some(l) = loaded {
                    l.reload();
                }
            }
        }));
    }
    let seg = el("div")
        .class("seg ranges")
        .attr("role", "group")
        .attr("aria-label", "Zeitraum")
        .children(seg_children)
        .build();

    // Initiales Streichen erst, wenn die Knoepfe im DOM haengen.
    let paint_init = paint.clone();
    dom::defer(move || paint_init());

    let loader = {
        let range = range.clone();
        let shown = shown.clone();
        let paint = paint.clone();
        Loader::new("Die Statistik", move || {
            let range = range.clone();
            let shown = shown.clone();
            let paint = paint.clone();
            Box::pin(async move {
                let want = range.get_untracked();
                let sres = get_quiet(&format!("stats?range={}", enc(&want))).await;
                let users = load_users(true).await;
                let spaces = load_spaces(true).await;
                let s = match sres {
                    Ok(v) => v,
                    Err(e) => {
                        // Knopf zeigt wieder, was zu sehen ist.
                        range.set(shown.borrow().clone());
                        paint();
                        return Err(e);
                    }
                };
                *shown.borrow_mut() = want.clone();
                write_pref("stats.range", &want);
                let s = if s.is_null() {
                    Value::Object(serde_json::Map::new())
                } else {
                    s
                };
                Ok::<View, ApiError>(render_stats(&s, &users, &spaces, &want))
            }) as BoxFut<Result<View, ApiError>>
        })
    };
    *slot.borrow_mut() = Some(loader.clone());

    // Haelt den Loader am Leben, solange die Seite besteht.
    let keep = loader.clone();
    effect(move || {
        let _keep = &keep;
    });

    let head_extra = fragment(vec![seg, refresh_button(&loader)]);
    let view = page("Statistik", Some(head_extra), loader.view());
    loader.reload();
    view
}
