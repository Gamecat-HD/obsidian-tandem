//! Schnittstellen: Dienste der Lese-API (app.js 2074-2340).
//!
//! Diese Datei portiert `viewServices` (app.js 2080-2118): Seitenrahmen mit
//! Kopf („Neue Schnittstelle“), Lade-Kasten (`loader`) für die Dienstliste
//! plus die Vault-Liste, und der Fokus nach dem ersten Laden.
//! Zeilen, Details und Dialoge stehen in den Geschwister-Modulen
//! (`row`, `details`, `dialog_new`, `dialog_token`, `adopt`); der
//! gemeinsame Zustand in `ctx`.

pub mod adopt;
pub mod ctx;
pub mod details;
pub mod dialog_new;
pub mod dialog_token;
pub mod row;

pub use adopt::adopt_service;

use crate::core::dom;
use crate::core::http::{get_quiet, ApiError};
use crate::core::json::list;
use crate::core::region::alive;
use crate::core::task::spawn;
use crate::ui::btn::{button, Kind};
use crate::ui::page::{empty_el, page, refresh_button, Loader};
use ctx::ServicesCtx;
use lumen::{el, fragment, View};
use serde_json::Value;
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};
use wasm_bindgen::JsCast;
use web_sys::{Element, ScrollIntoViewOptions, ScrollLogicalPosition};

/// JS `viewServices(focusId)` (app.js 2080): Liste der Schnittstellen laden
/// und anzeigen; `focus` = Kennung eines Dienstes aus der Route
/// (`#/services/<id>`), dessen Eintrag nach dem Laden fokussiert wird.
pub fn view(focus: Option<String>) -> View {
    // JS `if (focusId) servicesUi.open.add(focusId)` (leerer String ist falsch).
    let focus_id = focus.filter(|f| !f.is_empty());
    if let Some(id) = focus_id.as_deref() {
        ctx::set_open(id, true);
    }

    // Listen vor dem Loader anlegen: dessen Closure füllt sie beim Laden,
    // der Kontext entsteht erst hinterher über dieselbe `SharedLists`.
    let lists = ctx::new_lists();
    let lists2 = lists.clone();
    // Slot für den erst nach `Loader::new` erzeugten Kontext (Muster wie
    // in `account`/`vaults`): die Loader-Closure baut die Zeilen mit genau
    // dieser Instanz, der Kopf-Knopf nutzt dieselbe.
    let ctx_slot: Rc<RefCell<Option<ServicesCtx>>> = Rc::new(RefCell::new(None));

    let loader = {
        let ctx_slot = ctx_slot.clone();
        Loader::new("Die Liste der Schnittstellen", move || {
            let lists = lists2.clone();
            let ctx_slot = ctx_slot.clone();
            Box::pin(async move {
                let (resp, spaces) = ParallelLoad::new().await;
                // JS `loadSpaces()` ohne catch: Fehler an den Loader reichen.
                let spaces = spaces?;
                let mut services = list(&resp?);
                ctx::sort_services(&mut services);
                // Listen ablegen, bevor die Zeilen den Kontext lesen.
                *lists.borrow_mut() = (services.clone(), spaces);
                let people: Vec<View> = if services.is_empty() {
                    vec![empty_el("Noch keine Schnittstellen.", None)]
                } else if let Some(row_ctx) = ctx_slot.borrow().clone() {
                    services
                        .iter()
                        .map(|s| row::service_el(&row_ctx, s))
                        .collect()
                } else {
                    // Slot ist vor dem ersten Laden gefüllt; ohne Kontext
                    // leere Liste statt Absturz.
                    Vec::new()
                };
                Ok::<View, ApiError>(
                    el("div")
                        .class("card")
                        .child(el("div").class("people").children(people).build())
                        .build(),
                )
            })
        })
    };

    let sctx = ServicesCtx::new_with_lists(loader.clone(), lists);
    *ctx_slot.borrow_mut() = Some(sctx.clone());

    let alive_tok = alive();
    let alive_load = alive_tok.clone();
    let sctx_click = sctx.clone();
    let create_btn = button("Neue Schnittstelle", Kind::Filled, move || {
        let sctx = sctx_click.clone();
        let alive_tok = alive_tok.clone();
        spawn(async move {
            let spaces = sctx.spaces_snapshot();
            let services = sctx.services_snapshot();
            let Some(r) =
                dialog_new::service_dialog(&spaces, &services).await
            else {
                return;
            };
            if !alive_tok.get() {
                return;
            }
            ctx::set_open(&r.id, true);
            sctx.reload(Some(&ctx::person_key(&r.id))).await;
            if !alive_tok.get() {
                return;
            }
            mark_fresh(&r.id);
            dialog_token::token_dialog(
                &r.name,
                &r.token,
                r.spaces.first().map(|s| s.as_str()),
            )
            .await;
        });
    });

    let head = fragment(vec![refresh_button(&loader), create_btn]);
    let hint = el("p")
        .class("dim")
        .class("small")
        .child("Dienste, die Vaults über die Lese-API abrufen: nur Lesen, Zugang per Token.")
        .build();
    let body = fragment(vec![hint, loader.view()]);
    let view = page("Schnittstellen", Some(head), body);

    // JS `page(...); await load();` danach Fokus: per Microtask laden,
    // wenn die Loader-Ansicht montiert ist (Muster wie in `vaults::view`).
    let l = loader.clone();
    dom::defer(move || {
        let focus_id = focus_id.clone();
        spawn(async move {
            l.reload_async().await;
            if !alive_load.get() {
                return;
            }
            if let Some(id) = focus_id.as_deref() {
                focus_entry(id);
            }
        });
    });
    view
}

/// Eintrag per `[data-key="person:<id>"]` suchen. Kennungen sind
/// `[a-z0-9_-]`; CSS-Escaping ist damit praktisch unnötig (Auftrag).
fn entry_el(id: &str) -> Option<Element> {
    dom::query(&format!("[data-key=\"person:{id}\"]"))
}

/// `scrollIntoView({ block })` für ein gefundenes Element.
fn scroll_into(el: &Element, block: ScrollLogicalPosition) {
    let opts = ScrollIntoViewOptions::new();
    opts.set_block(block);
    el.scroll_into_view_with_scroll_into_view_options(&opts);
}

/// Neu angelegten Eintrag hervorheben und in die Mitte scrollen
/// (app.js 2107-2108): `fresh` an die umschließende `.person`.
fn mark_fresh(id: &str) {
    let Some(el) = entry_el(id) else { return; };
    if let Ok(Some(person)) = el.closest(".person") {
        let _ = person.class_list().add_1("fresh");
    }
    scroll_into(&el, ScrollLogicalPosition::Center);
}

/// Eingangs-Fokus nach dem ersten Laden (app.js 2114-2116):
/// an den Anfang scrollen und das Element selbst fokussieren.
fn focus_entry(id: &str) {
    let Some(el) = entry_el(id) else { return; };
    scroll_into(&el, ScrollLogicalPosition::Start);
    if let Some(html) = el.dyn_ref::<web_sys::HtmlElement>() {
        dom::focus_el(html, true);
    }
}

/// Beide Lade-Anfragen parallel wie `Promise.all` (app.js 2087):
/// `GET services` leise und die Vaults frisch (`loadSpaces()` ohne Cache,
/// Fehler weiterreichen wie im JS).
struct ParallelLoad {
    services: Option<Pin<Box<dyn Future<Output = Result<Value, ApiError>> + 'static>>>,
    spaces: Option<Pin<Box<dyn Future<Output = Result<Vec<Value>, ApiError>> + 'static>>>,
    services_res: Option<Result<Value, ApiError>>,
    spaces_res: Option<Result<Vec<Value>, ApiError>>,
}

impl ParallelLoad {
    fn new() -> Self {
        Self {
            services: Some(Box::pin(get_quiet("services"))),
            spaces: Some(Box::pin(crate::state::try_load_spaces(false))),
            services_res: None,
            spaces_res: None,
        }
    }
}

impl Future for ParallelLoad {
    type Output = (Result<Value, ApiError>, Result<Vec<Value>, ApiError>);

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let res = match self.services.as_mut() {
            Some(f) => match f.as_mut().poll(cx) {
                Poll::Ready(v) => Some(v),
                Poll::Pending => None,
            },
            None => None,
        };
        if let Some(v) = res {
            self.services = None;
            self.services_res = Some(v);
        }
        let res = match self.spaces.as_mut() {
            Some(f) => match f.as_mut().poll(cx) {
                Poll::Ready(v) => Some(v),
                Poll::Pending => None,
            },
            None => None,
        };
        if let Some(v) = res {
            self.spaces = None;
            self.spaces_res = Some(v);
        }
        match (self.services_res.take(), self.spaces_res.take()) {
            (Some(s), Some(sp)) => Poll::Ready((s, sp)),
            (s, sp) => {
                self.services_res = s;
                self.spaces_res = sp;
                Poll::Pending
            }
        }
    }
}
