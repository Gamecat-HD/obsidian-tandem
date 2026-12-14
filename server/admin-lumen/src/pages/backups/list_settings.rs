//! Einstellungen der Aufbewahrung (app.js 5177-5245):
//! settingsForm, saveSettings (repaint macht `ListState::repaint_focus`).
use super::ctx::ListState;
use super::retention;
use crate::core::dom;
use crate::core::events::{target_checked, Ev, On};
use crate::core::fmt::{fmt_date_utc, fmt_date_utc_short, fmt_num, fmt_time, plural};
use crate::core::http::{api, Method, Opts};
use crate::core::json::{text, J};
use crate::core::task::spawn;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::dialog::confirm_view;
use crate::ui::toast::{toast, ToastKind};
use lumen::{el, fragment, View};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::HtmlInputElement;

/// Cursor im Zahlenfeld ans Ende setzen: Lumen setzt nur das value-Attribut,
/// daher die value-Property nach dem Repaint neu zuweisen (wie app.js `h()`).
fn caret_to_end(id: &str) {
    if let Some(el) = dom::by_id(id) {
        if let Ok(input) = el.dyn_into::<HtmlInputElement>() {
            let v = input.value();
            input.set_value("");
            input.set_value(&v);
        }
    }
}

/// Startwert eines Zahlenfelds: `String(draft[key] ?? 0)`.
fn draft_num_text(draft: &Value, key: &str) -> String {
    match draft.get(key) {
        Some(Value::Null) | None => "0".to_string(),
        Some(v) => text(v),
    }
}

/// `draft[key] = v` ohne Panik, falls `draft` kein Objekt ist.
fn draft_set(state: &ListState, key: &str, v: Value) {
    let mut d = state.draft.borrow_mut();
    if !d.is_object() {
        *d = json!({});
    }
    if let Value::Object(map) = &mut *d {
        map.insert(key.to_string(), v);
    }
}

/// Formular `#bk-settings` (JS `settingsForm`).
pub fn settings_form(
    state: Rc<ListState>,
    autos: Vec<Value>,
    settings: Value,
    changed: bool,
    all_zero: bool,
    doomed: HashSet<String>,
) -> View {
    let draft = state.draft.borrow().clone();
    let auto = draft.b("auto");

    // Checkbox `#bk-auto-cb` (checked = `!!draft.auto`).
    let mut cb = el("input").attr("type", "checkbox").attr("id", "bk-auto-cb");
    if auto {
        cb = cb.attr("checked", "checked");
    }
    let cb = cb
        .on(Ev::Change, {
            let st = state.clone();
            move |ev| {
                draft_set(&st, "auto", json!(target_checked(ev)));
                st.repaint_focus(Some("bk-auto-cb"));
            }
        })
        .build();

    // `num(key, id, label, max)`: Zahlenfeld mit Hülle `span.kf`.
    let num = |key: &'static str, id: &'static str, label: &'static str, max: i64| -> View {
        let st = state.clone();
        let value = draft_num_text(&draft, key);
        let input = el("input")
            .class("input")
            .class("num-in")
            .attr("type", "number")
            .attr("id", id)
            .attr("min", "0")
            .attr("max", max.to_string().as_str())
            .attr("step", "1")
            .attr("inputmode", "numeric")
            .attr("value", value.as_str())
            .oninput(move |v: String| {
                // Math.max(0, Math.min(max, Math.floor(Number(v) || 0)))
                let n = v.trim().parse::<f64>().unwrap_or(0.0);
                let n = if n.is_nan() { 0.0 } else { n };
                let n = n.floor().clamp(0.0, max as f64) as i64;
                draft_set(&st, key, json!(n));
                st.repaint_focus(Some(id));
                caret_to_end(id);
            })
            .build();
        el("span")
            .class("kf")
            .child(
                el("label")
                    .attr("for", id)
                    .class("sr")
                    .child(label)
                    .build(),
            )
            .child(input)
            .build()
    };

    let local_start = fmt_time(1767225600.0); // Date.UTC(2026,0,1,0,0)
    let auto_row = el("div")
        .class("field")
        .class("row")
        .child(cb)
        .child(
            el("label")
                .attr("for", "bk-auto-cb")
                .child("Täglich automatisch sichern")
                .build(),
        )
        .child(
            el("span")
                .class("dim")
                .class("small")
                .child(format!("(kurz nach 0 Uhr UTC, hier {local_start})"))
                .build(),
        )
        .build();

    let mut keep = el("fieldset").class("keep");
    if !auto {
        keep = keep.attr("disabled", "disabled");
    }
    let keep = keep
        .child(el("legend").child("Behalten").build())
        .child(
            el("span")
                .class("kl")
                .child("die neuesten")
                .child(num("keepDaily", "bk-d", "Tage behalten", 365))
                .child("Tage")
                .build(),
        )
        .child(
            el("span")
                .class("sep")
                .attr("aria-hidden", "true")
                .child("·")
                .build(),
        )
        .child(
            el("span")
                .class("kl")
                .child("je Woche die neueste für")
                .child(num("keepWeekly", "bk-w", "Wochen behalten", 260))
                .child("Wochen")
                .build(),
        )
        .child(
            el("span")
                .class("sep")
                .attr("aria-hidden", "true")
                .child("·")
                .build(),
        )
        .child(
            el("span")
                .class("kl")
                .child("je Monat die neueste für")
                .child(num("keepMonthly", "bk-m", "Monate behalten", 120))
                .child("Monate")
                .build(),
        )
        .build();

    // Vorschau (JS 5187-5192).
    let preview = if auto && all_zero {
        el("p")
            .class("form-error")
            .child("Mindestens eine automatische Sicherung aufbewahren.")
            .build()
    } else if !auto {
        let msg = if !autos.is_empty() {
            format!(
                "Automatik aus: Die {} liegen.",
                plural(
                    autos.len() as f64,
                    "vorhandene automatische Sicherung bleibt",
                    "vorhandenen automatischen Sicherungen bleiben"
                )
            )
        } else {
            "Automatik aus.".to_string()
        };
        el("p").class("preview").child(msg).build()
    } else if !doomed.is_empty() {
        let names: Vec<String> = autos
            .iter()
            .filter(|b| doomed.contains(&b.s("name")))
            .map(|b| fmt_date_utc_short(b.f("created")))
            .collect();
        let listed = names.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        let tail = if names.len() > 6 { " …" } else { "" };
        let msg = format!(
            "Bleiben {} von {}. Beim Speichern {}: {}{}",
            fmt_num(autos.len() as f64 - doomed.len() as f64),
            fmt_num(autos.len() as f64),
            if doomed.len() == 1 {
                "wird 1 gelöscht".to_string()
            } else {
                format!("werden {} gelöscht", fmt_num(doomed.len() as f64))
            },
            listed,
            tail
        );
        el("p")
            .class("preview")
            .class("danger-text")
            .child(msg)
            .build()
    } else {
        let msg = if !autos.is_empty() {
            format!(
                "Bleiben {} von {}. Nichts wird gelöscht.",
                fmt_num(autos.len() as f64),
                fmt_num(autos.len() as f64)
            )
        } else {
            "Nichts wird gelöscht.".to_string()
        };
        el("p").class("preview").child(msg).build()
    };

    // Vorausschau auf die nächste automatische Sicherung (JS 5194-5203).
    let ahead: Option<View> = if auto && !all_zero {
        let next = state.data.borrow().f("nextAuto");
        if next.is_nan() {
            None
        } else {
            let day = (next / 86400.0).floor();
            let present = autos
                .iter()
                .any(|b| (b.f("created") / 86400.0).floor() == day);
            if present {
                None
            } else {
                let mut future = Vec::with_capacity(autos.len() + 1);
                future.push(json!({ "name": "__next", "created": (day * 86400.0) as i64 }));
                future.extend(autos.iter().cloned());
                let k = retention::retention_keep(&future, &draft);
                let gone: Vec<String> = autos
                    .iter()
                    .filter(|b| {
                        let name = b.s("name");
                        !doomed.contains(&name) && !k.contains_key(&name)
                    })
                    .map(|b| fmt_date_utc(b.f("created")))
                    .collect();
                if gone.is_empty() {
                    None
                } else {
                    Some(
                        el("p")
                            .class("dim")
                            .class("small")
                            .child(format!(
                                "Nach der nächsten automatischen Sicherung entfällt: {}",
                                gone.join(", ")
                            ))
                            .build(),
                    )
                }
            }
        }
    } else {
        None
    };

    // Knöpfe.
    let save_btn = Btn::new("Speichern");
    save_btn.set_disabled(!changed || (auto && all_zero));
    let save_view = save_btn.view_opts(
        Kind::Filled,
        BtnOpts {
            small: true,
            ..Default::default()
        },
        {
            let st = state.clone();
            let b = save_btn.clone();
            let autos_c = autos.clone();
            let doomed_c = doomed.clone();
            move || {
                spawn(save_settings(
                    st.clone(),
                    b.clone(),
                    autos_c.clone(),
                    doomed_c.clone(),
                ));
            }
        },
    );
    let reset_view = if changed {
        let st = state.clone();
        let settings_c = settings.clone();
        Some(
            Btn::new("Verwerfen").view_opts(
                Kind::Text,
                BtnOpts {
                    small: true,
                    ..Default::default()
                },
                move || {
                    *st.draft.borrow_mut() = settings_c.clone();
                    st.repaint_focus(Some("bk-auto-cb"));
                },
            ),
        )
    } else {
        None
    };

    el("div")
        .class("card-body")
        .class("bk-settings")
        .attr("id", "bk-settings")
        .child(auto_row)
        .child(keep)
        .child(
            el("div")
                .attr("aria-live", "polite")
                .child(preview)
                .child_opt(ahead)
                .build(),
        )
        .child(
            el("div")
                .class("toolbar")
                .child(save_view)
                .child_opt(reset_view)
                .build(),
        )
        .build()
}

/// Einstellungen speichern (JS `saveSettings`): Rückfrage bei `doomed`,
/// PUT `backups/settings`, Toast, Liste neu laden, Fokus auf `bk-auto-cb`.
pub async fn save_settings(
    state: Rc<ListState>,
    btn: Btn,
    autos: Vec<Value>,
    doomed: HashSet<String>,
) {
    let settings = state.settings();
    let draft = state.draft.borrow().clone();
    let old_auto = settings.b("auto");

    if !doomed.is_empty() {
        let all = doomed.len() == autos.len();
        let dates: Vec<String> = autos
            .iter()
            .filter(|b| doomed.contains(&b.s("name")))
            .map(|b| fmt_date_utc(b.f("created")))
            .collect();
        let head = if all {
            format!(
                "Mit dieser Einstellung werden alle {} automatischen Sicherungen sofort gelöscht:",
                fmt_num(autos.len() as f64)
            )
        } else {
            format!(
                "Mit der neuen Aufbewahrung {} gelöscht:",
                if doomed.len() == 1 {
                    "wird sofort 1 automatische Sicherung".to_string()
                } else {
                    format!(
                        "werden sofort {} automatische Sicherungen",
                        fmt_num(doomed.len() as f64)
                    )
                }
            )
        };
        let mut lis: Vec<View> = dates
            .iter()
            .take(10)
            .map(|d| el("li").child(d.clone()).build())
            .collect();
        if dates.len() > 10 {
            lis.push(
                el("li")
                    .class("dim")
                    .child(format!("und {} weitere", dates.len() - 10))
                    .build(),
            );
        }
        let body = fragment(vec![
            el("p").child(head).build(),
            el("ul")
                .class("plain-list")
                .class("small")
                .children(lis)
                .build(),
        ]);
        let ok_label = if all {
            "Speichern und alle löschen".to_string()
        } else {
            format!("Speichern und {} löschen", fmt_num(doomed.len() as f64))
        };
        if !confirm_view("Aufbewahrung ändern", body, &ok_label, true).await {
            return;
        }
    }

    let auto = draft.b("auto");
    let payload = json!({
        "auto": auto,
        "keepDaily": draft.f("keepDaily") as i64,
        "keepWeekly": draft.f("keepWeekly") as i64,
        "keepMonthly": draft.f("keepMonthly") as i64,
    });

    btn.busy(Some("Speichere …"), async move {
        let res = api(
            "backups/settings",
            Opts {
                method: Method::Put,
                body: Some(payload),
                ..Default::default()
            },
        )
        .await;
        // Fehler hat `api` schon als Toast gemeldet; busy gibt den Knopf frei.
        let Ok(r) = res else { return };
        let pruned = r.a("pruned").len();
        let msg = if old_auto && !auto && pruned == 0 {
            "Automatische Sicherung ausgeschaltet".to_string()
        } else if pruned > 0 {
            format!(
                "Aufbewahrung gespeichert – {} gelöscht",
                plural(pruned as f64, "Sicherung", "Sicherungen")
            )
        } else {
            "Aufbewahrung gespeichert".to_string()
        };
        toast(&msg, ToastKind::Ok);
        state.reload().await;
        dom::focus("bk-auto-cb");
    })
    .await;
}
