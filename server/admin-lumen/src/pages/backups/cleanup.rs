//! Sicherheitskopien aufräumen (app.js 5262-5302, `cleanupSafety`).
use super::ctx::ListState;
use crate::core::dom;
use crate::core::events::{target_checked, target_value, Ev, On};
use crate::core::fmt::{fmt_bytes, fmt_num, plural};
use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::shared::backup_state::DAY;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::toast::{toast, ToastKind};
use lumen::{el, fragment, signal};
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::HtmlInputElement;

/// JS-`pick()` (app.js 5269): neueste (Index 0) bleibt bei "Alle bis auf die
/// neueste" erhalten, sonst alles Ältere als `days` Tage.
fn pick(safeties: &[Value], all_sel: bool, days: &str) -> Vec<Value> {
    if all_sel {
        if safeties.len() <= 1 {
            Vec::new()
        } else {
            safeties[1..].to_vec()
        }
    } else {
        let parsed = days.trim().parse::<f64>().unwrap_or(0.0);
        // JS `Number(days) || 0`: NaN (und 0) fallen auf 0 zurück.
        let parsed = if parsed.is_nan() || parsed == 0.0 { 0.0 } else { parsed };
        let limit = parsed.max(1.0) * DAY;
        let now = dom::now_ms() / 1000.0;
        safeties
            .iter()
            .filter(|b| now - b.f("created") > limit)
            .cloned()
            .collect()
    }
}

/// Vorschautext wie JS-`update()[preview]` (app.js 5272).
fn preview_text(p: &[Value]) -> String {
    if p.is_empty() {
        "Mit dieser Auswahl wird nichts gelöscht.".to_string()
    } else {
        // JS `Number(b.size) || 0`: fehlende Größe zählt als 0, nicht NaN.
        let sum: f64 = p
            .iter()
            .map(|b| {
                let s = b.f("size");
                if s.is_nan() {
                    0.0
                } else {
                    s
                }
            })
            .sum();
        format!(
            "{} gelöscht (zusammen {}).",
            plural(p.len() as f64, "Sicherheitskopie wird", "Sicherheitskopien werden"),
            fmt_bytes(sum)
        )
    }
}

/// Dynamische Beschriftung des roten Knopfs per DOM setzen (`DialogButton.label`
/// ist statisch; der Knopf ist der `btn-danger` im Dialogfuß).
fn set_delete_label(ctl: &DialogCtl, label: &str) {
    let Some(dlg) = ctl.element() else {
        return;
    };
    let btn = dlg
        .query_selector("button.btn-danger")
        .ok()
        .flatten()
        .or_else(|| dlg.query_selector(".dlg-foot button:last-child").ok().flatten());
    if let Some(btn) = btn {
        btn.set_text_content(Some(label));
    }
}

/// Dialog "Sicherheitskopien aufräumen" mit Auswahl und Fortschritt.
pub async fn cleanup_safety(state: Rc<ListState>, safeties: Vec<Value>) {
    let all_sel = signal(true);
    let old_sel = signal(false);
    let days = signal("30".to_string());
    let progress_sig = signal(String::new());
    // Anfangszustand wie nach dem ersten `update()` in `onOpen` (app.js 5299).
    let initial = pick(&safeties, true, "30");
    let preview_sig = signal(preview_text(&initial));
    let ok_disabled = signal(initial.is_empty());
    let safeties_rc = Rc::new(safeties);
    let ctl_slot: Rc<RefCell<Option<DialogCtl>>> = Rc::new(RefCell::new(None));

    // JS-`update()` (app.js 5270).
    let update: Rc<dyn Fn()> = {
        let safeties_u = safeties_rc.clone();
        let all_u = all_sel.clone();
        let days_u = days.clone();
        let preview_u = preview_sig.clone();
        let ok_u = ok_disabled.clone();
        let ctl_slot_u = ctl_slot.clone();
        Rc::new(move || {
            let p = pick(&safeties_u, all_u.get_untracked(), &days_u.get_untracked());
            preview_u.set(preview_text(&p));
            ok_u.set(p.is_empty());
            let label = if p.is_empty() {
                "Löschen".to_string()
            } else {
                format!("{} löschen", fmt_num(p.len() as f64))
            };
            if let Some(ctl) = ctl_slot_u.borrow().clone() {
                set_delete_label(&ctl, &label);
            }
        })
    };

    // `rAll` (app.js 5264).
    let r_all = el("input")
        .attr("type", "radio")
        .attr("name", "sc")
        .attr("id", "sc-all")
        .bound_bool_attr("checked", all_sel.clone())
        .on(Ev::Change, {
            let all_c = all_sel.clone();
            let old_c = old_sel.clone();
            let upd = update.clone();
            move |e| {
                if target_checked(e) {
                    all_c.set(true);
                    old_c.set(false);
                }
                upd();
            }
        })
        .build();

    // `rOld` (app.js 5265).
    let r_old = el("input")
        .attr("type", "radio")
        .attr("name", "sc")
        .attr("id", "sc-old")
        .bound_bool_attr("checked", old_sel.clone())
        .on(Ev::Change, {
            let all_c = all_sel.clone();
            let old_c = old_sel.clone();
            let upd = update.clone();
            move |e| {
                if target_checked(e) {
                    old_c.set(true);
                    all_c.set(false);
                }
                upd();
            }
        })
        .build();

    // `daysIn` (app.js 5263): Tippen schaltet auf `rOld` um (app.js 5276).
    let days_in = el("input")
        .class("input")
        .class("num-in")
        .attr("id", "sc-days")
        .attr("type", "number")
        .attr("min", "1")
        .attr("max", "3650")
        .attr("aria-label", "Tage")
        .bound_attr("value", days.clone())
        .on(Ev::Input, {
            let days_c = days.clone();
            let all_c = all_sel.clone();
            let old_c = old_sel.clone();
            let upd = update.clone();
            move |e| {
                days_c.set(target_value(e));
                all_c.set(false);
                old_c.set(true);
                upd();
                // Radio-Zustand auch als Property im DOM setzen: das
                // `checked`-Attribut allein kippt nach einer Nutzeraktion
                // die aktuelle Auswahl nicht mehr um.
                if let Some(el) = dom::by_id("sc-old") {
                    if let Ok(input) = el.dyn_into::<HtmlInputElement>() {
                        input.set_checked(true);
                    }
                }
            }
        })
        .build();

    let preview = el("p")
        .class("preview")
        .attr("aria-live", "polite")
        .child(preview_sig.clone())
        .build();
    let progress = el("p")
        .class("dim")
        .class("small")
        .attr("aria-live", "polite")
        .child(progress_sig.clone())
        .build();

    let body = fragment(vec![
        el("p")
            .child("Vor jedem Wiederherstellen legt der Server eine Sicherheitskopie an. Sie werden nie automatisch gelöscht.")
            .build(),
        el("div")
            .class("field")
            .class("row")
            .child(r_all)
            .child(
                el("label")
                    .attr("for", "sc-all")
                    .child(format!(
                        "Alle bis auf die neueste löschen ({})",
                        fmt_num((safeties_rc.len() as i64 - 1).max(0) as f64)
                    ))
                    .build(),
            )
            .build(),
        el("div")
            .class("field")
            .class("row")
            .class("wrap")
            .child(r_old)
            .child(
                el("label")
                    .attr("for", "sc-old")
                    .child("Alle älter als")
                    .build(),
            )
            .child(days_in)
            .child(el("span").child("Tage löschen").build())
            .build(),
        preview,
        progress,
    ]);

    let delete_btn = DialogButton::new("Löschen", None, Kind::DangerFilled)
        .disabled(ok_disabled.clone())
        .on_click({
            let all_c = all_sel.clone();
            let days_c = days.clone();
            let progress_c = progress_sig.clone();
            let safeties_c = safeties_rc.clone();
            let state_c = state.clone();
            move |ctl: DialogCtl| {
                let all_c = all_c.clone();
                let days_c = days_c.clone();
                let progress_c = progress_c.clone();
                let safeties_c = safeties_c.clone();
                let state_c = state_c.clone();
                Box::pin(async move {
                    let p = pick(&safeties_c, all_c.get_untracked(), &days_c.get_untracked());
                    let total = p.len();
                    let mut done = 0usize;
                    let mut err: Option<String> = None;
                    for b in &p {
                        progress_c.set_always(format!("Lösche {} von {} …", done + 1, total));
                        match api(
                            &format!("backups/{}", enc(&b.s("name"))),
                            Opts {
                                method: Method::Delete,
                                quiet: true,
                                ..Opts::default()
                            },
                        )
                        .await
                        {
                            Ok(_) => done += 1,
                            // Fehler bricht die Schleife nicht ab (app.js 5291).
                            Err(e) => err = Some(e.message),
                        }
                    }
                    ctl.close(Some("true".to_string()));
                    if let Some(msg) = err {
                        toast(
                            &format!(
                                "{} von {} gelöscht – {}",
                                fmt_num(done as f64),
                                fmt_num(total as f64),
                                msg
                            ),
                            ToastKind::Error,
                        );
                    } else {
                        toast(
                            &format!(
                                "{} gelöscht",
                                plural(done as f64, "Sicherheitskopie", "Sicherheitskopien")
                            ),
                            ToastKind::Ok,
                        );
                    }
                    state_c.reload().await;
                })
            }
        });

    let buttons = vec![
        DialogButton::new("Abbrechen", Some("false"), Kind::Tonal),
        delete_btn,
    ];
    let mut spec = DialogSpec::new("Sicherheitskopien aufräumen", body, buttons);
    spec.cancel_value = Some("false".to_string());
    spec.on_open = Some(Box::new({
        let ctl_slot_o = ctl_slot.clone();
        let update_o = update.clone();
        move |ctl: DialogCtl| {
            *ctl_slot_o.borrow_mut() = Some(ctl);
            update_o();
            let _ = dom::focus("sc-all");
        }
    }));

    let _ = open_dialog(spec).await;
}
