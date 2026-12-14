//! Filterleiste über der Tabelle: Personen-, Bereichs- und
//! Zeitraum-Auswahl, Suche und „Filter zurücksetzen“
//! (app.js 2452-2473 und 2565-2569; Füllen der Personen-Auswahl
//! 2545-2551 geschieht in `mod.rs` über `ctx.user_options`).
use super::ctx::{AuditCtx, AUDIT_CATS, AUDIT_PERIODS};
use crate::core::dom::{set_timeout, Timer};
use crate::core::events::{key, target_value, Ev, On};
use crate::core::region::{show, show_if};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::form::select;
use lumen::{el, signal, View};
use std::cell::RefCell;
use std::rc::Rc;

/// `<div class="toolbar filters audit-tools" role="search">…`.
/// `on_filter` wird nach jeder Änderung aufgerufen (in `mod.rs`:
/// `sync_hash` + Loader neu laden); die Werte stehen vorher in
/// `ctx.filter`.
pub fn toolbar_view(ctx: &AuditCtx, on_filter: impl Fn() + 'static) -> View {
    let on_filter: Rc<dyn Fn()> = Rc::new(on_filter);
    let init = ctx.filter_snapshot();
    let user_val = signal(init.user);
    let cat_val = signal(init.cat);
    let period_val = signal(init.period);
    let q_val = signal(init.q);

    // Personen-Auswahl: Optionen kommen dynamisch über `ctx.user_options`.
    let user_handler: Rc<dyn Fn(String)> = {
        let ctx_u = ctx.clone();
        let on_u = on_filter.clone();
        Rc::new(move |v: String| {
            ctx_u.filter.update(|f| f.user = v);
            on_u();
        })
    };
    let user_view = {
        let user_val_s = user_val.clone();
        show(&ctx.user_options, move |opts: Vec<(String, String)>| {
            let mut alle: Vec<(String, String)> =
                vec![(String::new(), "Alle Personen".to_string())];
            alle.extend(opts);
            let h = user_handler.clone();
            select("au-user", alle, user_val_s.clone(), move |v: String| h(v))
        })
    };

    // Bereichs-Auswahl mit statischen Optionen.
    let cat_view = {
        let ctx_c = ctx.clone();
        let on_c = on_filter.clone();
        let options: Vec<(String, String)> = AUDIT_CATS
            .iter()
            .map(|c| (c.key.to_string(), c.label.to_string()))
            .collect();
        select("au-cat", options, cat_val.clone(), move |v: String| {
            ctx_c.filter.update(|f| f.cat = v);
            on_c();
        })
    };

    // Zeitraum-Auswahl mit statischen Optionen.
    let period_view = {
        let ctx_p = ctx.clone();
        let on_p = on_filter.clone();
        let options: Vec<(String, String)> = AUDIT_PERIODS
            .iter()
            .map(|p| (p.key.to_string(), p.label.to_string()))
            .collect();
        select("au-period", options, period_val.clone(), move |v: String| {
            ctx_p.filter.update(|f| f.period = v);
            on_p();
        })
    };

    // Suche: von Hand gebaut, damit Debounce- und Enter-Handler daneben
    // Platz haben (`text_input` gäbe eine fertige `View` zurück).
    let debounce: Rc<RefCell<Option<Timer>>> = Rc::new(RefCell::new(None));
    let q_view = {
        let q_oninput = q_val.clone();
        let q_timer = debounce.clone();
        let ctx_oninput = ctx.clone();
        let on_oninput = on_filter.clone();
        let ctx_enter = ctx.clone();
        let on_enter = on_filter.clone();
        let timer_enter = debounce.clone();
        el("input")
            .class("input")
            .attr("type", "search")
            .attr("id", "au-q")
            .attr("placeholder", "Text in Details")
            .attr("autocomplete", "off")
            .bound_attr("value", q_val.clone())
            .oninput(move |v: String| {
                q_oninput.set(v);
                // Alten Timer ersetzen: dessen Drop bricht ihn ab (JS `clearTimeout`).
                if let Some(old) = q_timer.borrow_mut().take() {
                    drop(old);
                }
                let ctx_cb = ctx_oninput.clone();
                let on_cb = on_oninput.clone();
                let q_cb = q_oninput.clone();
                let timer = set_timeout(400, move || {
                    // JS liest beim Feuern den aktuellen Feldwert (`qIn.value`).
                    let trimmed = q_cb.get_untracked().trim().to_string();
                    if trimmed != ctx_cb.filter_snapshot().q {
                        ctx_cb.filter.update(|f| f.q = trimmed);
                        on_cb();
                    }
                });
                *q_timer.borrow_mut() = Some(timer);
            })
            .on(Ev::KeyDown, move |ev| {
                if key(ev) == "Enter" {
                    ev.prevent_default();
                    if let Some(old) = timer_enter.borrow_mut().take() {
                        drop(old);
                    }
                    let trimmed = target_value(ev).trim().to_string();
                    ctx_enter.filter.update(|f| f.q = trimmed);
                    on_enter();
                }
            })
            .build()
    };

    // „Filter zurücksetzen“, nur sichtbar bei aktivem Filter.
    let reset_view = {
        let btn = Btn::new("Filter zurücksetzen");
        let ctx_r = ctx.clone();
        let on_r = on_filter.clone();
        let user_r = user_val.clone();
        let cat_r = cat_val.clone();
        let period_r = period_val.clone();
        let q_r = q_val.clone();
        show_if(&ctx.reset_visible, move || {
            let btn = btn.clone();
            let ctx_c = ctx_r.clone();
            let on_c = on_r.clone();
            let user_c = user_r.clone();
            let cat_c = cat_r.clone();
            let period_c = period_r.clone();
            let q_c = q_r.clone();
            btn.view_opts(
                Kind::Text,
                BtnOpts { small: true, ..Default::default() },
                move || {
                    ctx_c.filter.update(|f| f.reset());
                    user_c.set(String::new());
                    cat_c.set(String::new());
                    period_c.set(String::new());
                    q_c.set(String::new());
                    on_c();
                },
            )
        })
    };

    let label = |for_id: &'static str, text: &'static str| {
        el("label").class("sr").attr("for", for_id).child(text).build()
    };
    el("div")
        .class("toolbar")
        .class("filters")
        .class("audit-tools")
        .attr("role", "search")
        .attr("aria-label", "Protokoll filtern")
        .child(label("au-user", "Person"))
        .child(user_view)
        .child(label("au-cat", "Bereich"))
        .child(cat_view)
        .child(label("au-period", "Zeitraum"))
        .child(period_view)
        .child(label("au-q", "Suche"))
        .child(q_view)
        .child(reset_view)
        .build()
}
