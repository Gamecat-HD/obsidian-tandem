//! Diagramm-Gerüst `chart(o)` (app.js 4742-4797 und 4966-4978): baut die
//! `figure` mit Legende, SVG-Platzhalter, Tooltip-Region, Tastatur-Hinweis
//! und Datentabelle, also die Hülle, in die `chart_draw` das SVG malt und
//! `chart_hover` die Zeiger-/Tastatur-Logik hängt. Geometrie und
//! Zusammenfassung liefert `ctx::ChartGeom`.
use super::chart_draw;
use super::chart_hover;
use super::chart_table;
use super::ctx::{ChartGeom, ChartSession, ChartSpec};
use crate::core::dom::{self, Listener};
use crate::core::region::on_cleanup;
use crate::core::svg;
use lumen::{el, View};
use std::cell::RefCell;
use std::rc::Rc;

/// Diagramm aus Spezifikation (`ChartSpec` in `ctx.rs`): gibt die
/// `figure.chart` zurück; Zeichnen und Interaktion werden nach dem
/// Einhängen über `dom::defer`/`next_frame` gestartet (SVG-Host füllen,
/// Listener an SVG/`figure`, Breitenänderung neu zeichnen).
pub fn chart(mut spec: ChartSpec) -> View {
    // Kennung vor der Geometrie vergeben: Clip-Id im SVG baut darauf.
    if spec.id.is_empty() {
        spec.id = dom::uid("c");
    }
    let geom = Rc::new(ChartGeom::new(spec));
    let session = ChartSession::new(&geom.spec.id);
    let mini = geom.spec.mini;

    let legend = if geom.spec.series.len() > 1 && !mini {
        Some(chart_table::legend(&geom.spec.series))
    } else {
        None
    };
    let tip = el("div")
        .class("tip")
        .attr("id", session.tip_id.as_str())
        .attr("hidden", "")
        .child(session.tip.view())
        .build();
    let hint = if mini {
        None
    } else {
        Some(
            el("span")
                .class("kbd-hint")
                .attr("id", session.hint_id.as_str())
                .child("Pfeiltasten, Pos1/Ende: Werte durchgehen")
                .build(),
        )
    };
    let table = if mini {
        None
    } else {
        Some(chart_table::table_view(&geom.spec))
    };

    let mut fig = el("figure")
        .class("chart")
        .attr("id", session.fig_id.as_str());
    if mini {
        fig = fig.class("mini");
    } else {
        fig = fig
            .attr("tabindex", "0")
            .attr("role", "group")
            .attr("aria-label", geom.summary.as_str())
            .attr("aria-describedby", session.hint_id.as_str());
    }
    let view = fig
        .child_opt(legend)
        .child(svg::host(&session.host_id, ""))
        .child(tip)
        .child_opt(hint)
        .child_opt(table)
        .build();

    // Breitenänderung: Ersatz für ResizeObserver (Crate hat kein Feature dafür).
    let resize_slot: Rc<RefCell<Option<Listener>>> = Rc::new(RefCell::new(None));
    {
        let slot = resize_slot.clone();
        on_cleanup(move || {
            slot.borrow_mut().take();
        });
    }

    let g0 = geom.clone();
    let s0 = session.clone();
    dom::defer(move || {
        chart_draw::draw(&g0, &s0);
        if !g0.spec.mini {
            chart_hover::attach(g0.clone(), &s0);
        }
        let fig_id = s0.fig_id.clone();
        let g = g0.clone();
        let s = s0.clone();
        let listener = dom::listen(&dom::window(), "resize", false, move |_| {
            let Some(fig) = dom::by_id(&fig_id) else { return };
            let w = fig.client_width() as f64;
            if w > 0.0 && w != s.width.get() {
                chart_draw::draw(&g, &s);
            }
        });
        *resize_slot.borrow_mut() = Some(listener);
    });

    view
}
