//! Filterleiste über der Tabelle: Personen-, Bereichs- und
//! Zeitraum-Auswahl, Suche und „Filter zurücksetzen“
//! (app.js 2452-2473 und 2565-2569; Füllen der Personen-Auswahl
//! 2545-2551 geschieht in `mod.rs` über `ctx.user_options`).
use super::ctx::{AuditCtx, AUDIT_CATS, AUDIT_PERIODS};
use crate::core::dom::{set_timeout, Timer};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::form::select;
use lumivy::{dyn_view, show, signal, untrack, view, View};
use std::cell::RefCell;
use std::rc::Rc;

/// `<div class="toolbar filters audit-tools" role="search">…`.
/// `on_filter` wird nach jeder Änderung aufgerufen (in `mod.rs`:
/// `sync_hash` + Loader neu laden); die Werte stehen vorher in
/// `ctx.filter`.
pub fn toolbar_view(ctx: &AuditCtx, on_filter: impl Fn() + 'static) -> View {
    let ctx = *ctx;
    let on_filter: Rc<dyn Fn()> = Rc::new(on_filter);
    let init = ctx.filter_snapshot();
    let user_val = signal(init.user);
    let cat_val = signal(init.cat);
    let period_val = signal(init.period);
    let q_val = signal(init.q);

    // Personen-Auswahl: Optionen kommen dynamisch über `ctx.user_options`.
    let user_handler: Rc<dyn Fn(String)> = {
        let on_u = on_filter.clone();
        Rc::new(move |v: String| {
            ctx.filter.update(|f| f.user = v);
            on_u();
        })
    };
    let user_view = {
        let user_options = ctx.user_options;
        dyn_view(move || {
            let opts = user_options.get();
            let h = user_handler.clone();
            untrack(move || {
                let mut alle: Vec<(String, String)> =
                    vec![(String::new(), "Alle Personen".to_string())];
                alle.extend(opts);
                select("au-user", alle, user_val, move |v: String| h(v))
            })
        })
    };

    // Bereichs-Auswahl mit statischen Optionen.
    let cat_view = {
        let on_c = on_filter.clone();
        let options: Vec<(String, String)> = AUDIT_CATS
            .iter()
            .map(|c| (c.key.to_string(), c.label.to_string()))
            .collect();
        select("au-cat", options, cat_val, move |v: String| {
            ctx.filter.update(|f| f.cat = v);
            on_c();
        })
    };

    // Zeitraum-Auswahl mit statischen Optionen.
    let period_view = {
        let on_p = on_filter.clone();
        let options: Vec<(String, String)> = AUDIT_PERIODS
            .iter()
            .map(|p| (p.key.to_string(), p.label.to_string()))
            .collect();
        select("au-period", options, period_val, move |v: String| {
            ctx.filter.update(|f| f.period = v);
            on_p();
        })
    };

    // Suche: von Hand gebaut, damit Debounce- und Enter-Handler daneben
    // Platz haben (`text_input` gäbe eine fertige `View` zurück).
    let debounce: Rc<RefCell<Option<Timer>>> = Rc::new(RefCell::new(None));
    let q_view = {
        let q_timer = debounce.clone();
        let on_oninput = on_filter.clone();
        let on_enter = on_filter.clone();
        let timer_enter = debounce.clone();
        view! {
            <input
                class="input"
                type="search"
                id="au-q"
                placeholder="Text in Details"
                autocomplete="off"
                bind:value={q_val}
                on:input={move |_v: String| {
                    // Alten Timer ersetzen: dessen Drop bricht ihn ab (JS `clearTimeout`).
                    if let Some(old) = q_timer.borrow_mut().take() {
                        drop(old);
                    }
                    let on_cb = on_oninput.clone();
                    let timer = set_timeout(400, move || {
                        // JS liest beim Feuern den aktuellen Feldwert (`qIn.value`).
                        let trimmed = q_val.get_untracked().trim().to_string();
                        if trimmed != ctx.filter_snapshot().q {
                            ctx.filter.update(|f| f.q = trimmed);
                            on_cb();
                        }
                    });
                    *q_timer.borrow_mut() = Some(timer);
                }}
                on:keydown={move |key: String| {
                    if key == "Enter" {
                        if let Some(ev) = lumivy::current_event() {
                            ev.prevent_default();
                        }
                        if let Some(old) = timer_enter.borrow_mut().take() {
                            drop(old);
                        }
                        let trimmed = lumivy::current_event()
                            .and_then(|ev| ev.value())
                            .unwrap_or_default()
                            .trim()
                            .to_string();
                        ctx.filter.update(|f| f.q = trimmed);
                        on_enter();
                    }
                }}
            />
        }
    };

    // „Filter zurücksetzen“, nur sichtbar bei aktivem Filter.
    let reset_view = {
        let btn = Btn::new("Filter zurücksetzen");
        let on_r = on_filter.clone();
        let reset_visible = ctx.reset_visible;
        show(move || reset_visible.get(), move || {
            let btn = btn.clone();
            let on_c = on_r.clone();
            btn.view_opts(
                Kind::Text,
                BtnOpts { small: true, ..Default::default() },
                move || {
                    ctx.filter.update(|f| f.reset());
                    user_val.set(String::new());
                    cat_val.set(String::new());
                    period_val.set(String::new());
                    q_val.set(String::new());
                    on_c();
                },
            )
        })
    };

    let label = |for_id: &'static str, text: &'static str| {
        view! { <label class="sr" r#for={for_id}>{text}</label> }
    };
    view! {
        <div class="toolbar filters audit-tools" role="search" aria-label="Protokoll filtern">
            {label("au-user", "Person")}
            {user_view}
            {label("au-cat", "Bereich")}
            {cat_view}
            {label("au-period", "Zeitraum")}
            {period_view}
            {label("au-q", "Suche")}
            {q_view}
            {reset_view}
        </div>
    }
}
