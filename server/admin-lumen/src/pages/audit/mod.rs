//! Protokoll (app.js 2341-2575). `query` = Teil nach `?` im Hash.
//! Hauptfunktion `viewAudit` (2442-2573) hier; Tabellen-/Detail-/
//! Lade-/Filterteile in den Geschwisterdateien, Typen in `ctx`.
pub mod ctx;
pub mod detail;
pub mod fetch;
pub mod filters;
pub mod table;

use crate::core::dom::{defer, focus, focus_el, query_all};
use crate::core::fmt::plural;
use crate::core::json::J;
use crate::core::region::{alive, show, Region};
use crate::core::util::collate;
use crate::pages::audit::ctx::AuditCtx;
use crate::pages::audit::fetch::fetch_page;
use crate::pages::audit::filters::toolbar_view;
use crate::pages::audit::table::table_view;
use crate::state::{load_users, users};
use crate::ui::btn::{busy_click, Btn, Kind};
use crate::ui::page::{page, refresh_button, Loader};
use lumen::{el, fragment, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;

/// JS-`viewAudit(params)`: Seite „Protokoll“ mit Filterleiste,
/// `Loader` („Das Protokoll“), Tabelle und Fußzeile („Ältere laden“).
pub fn view(query: String) -> View {
    let ctx = AuditCtx::new(&query);
    ctx.sync_hash();
    let alive_tok = alive();

    let foot_region = Region::new();
    // Slot, weil der Klick-Handler den Fußzeilen-Neuaufbau braucht und
    // dieser wiederum den Knopf (Zyklus wie `moreBtn`/`updateFoot` im JS).
    let update_slot: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let more_btn = Btn::new("Ältere laden");
    let click_ctx = ctx.clone();
    let click_update = update_slot.clone();
    let click_alive = alive_tok.clone();
    let click_more_id = more_btn.id.clone();
    let click = busy_click(&more_btn, None, move || {
        let ctx = click_ctx.clone();
        let update_slot = click_update.clone();
        let alive_tok = click_alive.clone();
        let more_id = click_more_id.clone();
        Box::pin(async move {
            let first_new = ctx.rows.get_untracked().len();
            let filter = ctx.filter_snapshot();
            let before = ctx.cursor.get_untracked();
            if let Ok(page) = fetch_page(&filter, before).await {
                if !alive_tok.get() {
                    return;
                }
                ctx.append_page(page);
                let update = update_slot.borrow().clone();
                if let Some(update) = update {
                    update();
                }
                // `show` baut die Tabelle verzögert nach; Fokus daher
                // erst im nächsten Microtask setzen.
                let focus_alive = alive_tok.clone();
                defer(move || {
                    if !focus_alive.get() {
                        return;
                    }
                    // Wie JS `box.querySelectorAll`: auf die Loader-Box
                    // begrenzen (Box-Element selbst ist nicht greifbar).
                    if let Some(tr) = query_all(".box tbody tr[data-id]").get(first_new).cloned() {
                        let _ = tr.set_attribute("tabindex", "-1");
                        if let Ok(html) = tr.dyn_into::<web_sys::HtmlElement>() {
                            focus_el(&html, false);
                            return;
                        }
                    }
                    focus(&more_id);
                });
            }
        })
    });
    let click: Rc<dyn Fn()> = Rc::new(click);

    let foot_ctx = ctx.clone();
    let foot_btn = more_btn.clone();
    let foot_click = click.clone();
    let foot_r = foot_region.clone();
    let update_foot: Rc<dyn Fn()> = Rc::new(move || {
        let n = foot_ctx.rows.get_untracked().len();
        let ended = foot_ctx.ended.get_untracked();
        let loaded = format!("{} geladen", plural(n as f64, "Eintrag", "Einträge"));
        let b = foot_btn.clone();
        let c = foot_click.clone();
        foot_r.set(move || {
            let mut parts = vec![
                el("span")
                    .class("dim")
                    .class("small")
                    .child(loaded)
                    .build(),
            ];
            if ended {
                parts.push(
                    el("span")
                        .class("dim")
                        .class("small")
                        .child(" · Ende des Protokolls. Es werden die letzten 5.000 Einträge aufbewahrt.")
                        .build(),
                );
            } else {
                parts.push(b.view(Kind::Tonal, move || c()));
            }
            fragment(parts)
        });
    });
    *update_slot.borrow_mut() = Some(update_foot.clone());

    let loader_ctx = ctx.clone();
    let loader_update = update_foot.clone();
    // Eigene Generation wie `seq` im JS-Loader: Der Loader verwirft ein
    // veraltetes Ergebnis erst nach Rückkehr der Closure, die Seiteneffekte
    // unten (rows/cursor/ended, user_options, Fußzeile) aber müssten dann
    // schon gelaufen sein und würden die an `ctx.rows` gebundene Tabelle
    // auf den alten Filter kippen. Daher nach jedem `.await` abbrechen,
    // wenn ein neuerer Ladevorgang gestartet ist (oder die Seite weg ist).
    let loader_gen: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let loader_alive = alive_tok.clone();
    let loader = Loader::new("Das Protokoll", move || {
        let ctx = loader_ctx.clone();
        let update_foot = loader_update.clone();
        let r#gen = loader_gen.clone();
        let alive_tok = loader_alive.clone();
        let my_gen = r#gen.get().wrapping_add(1);
        r#gen.set(my_gen);
        Box::pin(async move {
            let filter = ctx.filter_snapshot();
            let page = fetch_page(&filter, None).await?;
            if !alive_tok.get() || my_gen != r#gen.get() {
                return Ok(View::Empty);
            }
            load_users(true).await;
            if !alive_tok.get() || my_gen != r#gen.get() {
                return Ok(View::Empty);
            }
            ctx.replace_page(page);
            let cur = filter.user.clone();
            let all = users();
            let mut opts: Vec<(String, String)> = all
                .iter()
                .map(|u| {
                    let id = u.s("id");
                    let name = u.s("name");
                    let label = if name.is_empty() { id.clone() } else { name };
                    (id, label)
                })
                .collect();
            opts.sort_by(|a, b| collate(&a.1, &b.1));
            if !cur.is_empty() && !all.iter().any(|u| u.s("id") == cur) {
                opts.push((cur.clone(), cur.clone()));
            }
            ctx.user_options.set(opts);
            update_foot();
            let filtered = filter.is_active();
            Ok::<View, crate::core::http::ApiError>(
                show(&ctx.rows, move |rows| table_view(&rows, filtered)),
            )
        })
    });

    let filter_ctx = ctx.clone();
    let filter_loader = loader.clone();
    let on_filter = move || {
        filter_ctx.sync_hash();
        filter_loader.reload();
    };
    let toolbar = toolbar_view(&ctx, on_filter);
    let foot = el("div").class("audit-foot").child(foot_region.view()).build();
    let body = fragment(vec![toolbar, loader.view(), foot]);
    let view = page("Protokoll", Some(refresh_button(&loader)), body);

    // `Loader::view()` startet in ui/page.rs nicht selbst; erstes Laden
    // wie im JS am Ende von `viewAudit` (nach `syncHash`).
    loader.reload();
    view
}
