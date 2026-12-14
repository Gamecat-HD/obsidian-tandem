//! Geräte aufräumen: JS `cleanupCandidates` (app.js 2013-2022) und
//! `cleanupDialog` (app.js 2024-2072). Auftrag: P-users-cleanup_dialog.
use super::ctx;
use crate::core::dom;
use crate::core::events::{target_checked, target_value, Ev, On};
use crate::core::fmt::{fmt_date_short, fmt_num, plural, to_ms};
use crate::core::http::{api, Method, Opts};
use crate::core::json::J;
use crate::core::region::Region;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::toast::{toast, ToastKind};
use lumen::{el, fragment, signal, View};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// Ein Kandidat aus `cleanupCandidates`: `{ d, u }` (Gerät und Person).
#[derive(Clone)]
pub struct CleanupCandidate {
    pub device: Value,
    pub user: Value,
}

/// JS `days || 0` (endlich und != 0, sonst 0) bzw. `Number(x) || 0`.
fn or_zero(x: f64) -> f64 {
    if x.is_finite() && x != 0.0 {
        x
    } else {
        0.0
    }
}

/// Tage-Eingabe wie JS `Number(days.value)`: leer/ungültig = NaN.
fn parse_days(s: &str) -> f64 {
    s.trim().parse::<f64>().unwrap_or(f64::NAN)
}

/// JS `cleanupCandidates(users, revoked, days)` (app.js 2013): Kandidaten
/// fürs Aufräumen (verbundene, nicht gesperrte Geräte bleiben immer).
pub fn cleanup_candidates(users: &[Value], revoked: bool, days: f64) -> Vec<CleanupCandidate> {
    let jours = or_zero(days);
    let cutoff = js_sys::Date::now() / 1000.0 - jours.max(1.0) * ctx::DAY;
    let mut out = Vec::new();
    for u in users {
        for d in ctx::devices_of(u) {
            if d.is_null() {
                continue;
            }
            if d.b("online") && !d.b("revoked") {
                continue;
            }
            if (revoked && d.b("revoked")) || (days >= 1.0 && ctx::device_time(&d) < cutoff) {
                out.push(CleanupCandidate {
                    device: d.clone(),
                    user: u.clone(),
                });
            }
        }
    }
    out
}

/// Dynamischen Text des roten Knopfs per DOM setzen (`DialogButton.label`
/// ist statisch; der Knopf ist der `btn-danger` im Dialogfuß).
fn set_remove_label(ctl: &DialogCtl, label: &str) {
    let Some(dlg) = ctl.element() else {
        return;
    };
    let btn = dlg
        .query_selector("button.btn-danger")
        .ok()
        .flatten()
        .or_else(|| {
            dlg.query_selector(".dlg-foot button:last-child")
                .ok()
                .flatten()
        });
    if let Some(btn) = btn {
        btn.set_text_content(Some(label));
    }
}

/// JS `cleanupDialog(users)` (app.js 2024): Dialog mit Auswahl und
/// Vorschau; `true`, wenn Geräte entfernt wurden (dann neu laden).
pub async fn cleanup_dialog(users: &[Value]) -> bool {
    let users_owned: Vec<Value> = users.to_vec();
    let mut all: Vec<Value> = Vec::new();
    for u in &users_owned {
        for d in ctx::devices_of(u) {
            if !d.is_null() {
                all.push(d);
            }
        }
    }
    let revoked_n = all.iter().filter(|d| d.b("revoked")).count();

    let revoked_sig = signal(revoked_n > 0);
    let inactive_sig = signal(true);
    let days_sig = signal("90".to_string());
    let ok_disabled = signal(true);
    // Hilfssignal für `days.disabled = !cbInactive.checked` (JS-update).
    let days_disabled = signal(false);

    let preview = Region::new();
    let ctl_slot: Rc<RefCell<Option<DialogCtl>>> = Rc::new(RefCell::new(None));

    // JS-`update()` (app.js 2034).
    let update: Rc<dyn Fn()> = {
        let users_u = Rc::new(users_owned.clone());
        let all_u = Rc::new(all.clone());
        let preview_u = preview.clone();
        let ctl_slot_u = ctl_slot.clone();
        let revoked_u = revoked_sig.clone();
        let inactive_u = inactive_sig.clone();
        let days_u = days_sig.clone();
        let ok_u = ok_disabled.clone();
        let days_dis_u = days_disabled.clone();
        Rc::new(move || {
            let revoked = revoked_u.get_untracked();
            let inactive = inactive_u.get_untracked();
            let days_num = parse_days(&days_u.get_untracked());

            days_dis_u.set(!inactive);

            let match_days = if inactive { days_num.floor() } else { 0.0 };
            let m = cleanup_candidates(&users_u, revoked, match_days);
            let n = m.len();

            let kept_cutoff = js_sys::Date::now() / 1000.0 - or_zero(days_num).max(1.0) * ctx::DAY;
            let kept = all_u
                .iter()
                .filter(|d| {
                    d.b("online")
                        && !d.b("revoked")
                        && inactive
                        && ctx::device_time(d) < kept_cutoff
                })
                .count();

            let mut parts: Vec<View> = Vec::new();
            if n > 0 {
                parts.push(
                    el("p")
                        .child(format!(
                            "{} entfernt (von {}):",
                            plural(n as f64, "Gerät wird", "Geräte werden"),
                            fmt_num(all_u.len() as f64)
                        ))
                        .build(),
                );
            } else {
                parts.push(
                    el("p")
                        .child("Mit dieser Auswahl wird nichts entfernt.")
                        .build(),
                );
            }
            if n > 0 {
                let mut items: Vec<View> = Vec::new();
                for cand in m.iter().take(8) {
                    let d = &cand.device;
                    let device_name = {
                        let s = d.s("device");
                        if s.is_empty() {
                            "ohne Namen".to_string()
                        } else {
                            s
                        }
                    };
                    let status = if d.b("revoked") {
                        "gesperrt".to_string()
                    } else if !d.has("lastSeen") {
                        "nie verbunden".to_string()
                    } else {
                        format!("zuletzt {}", fmt_date_short(to_ms(d.f("lastSeen"))))
                    };
                    items.push(
                        el("li")
                            .child(el("strong").child(device_name).build())
                            .child(format!(" · {} · {}", ctx::who_of(&cand.user), status))
                            .build(),
                    );
                }
                if n > 8 {
                    items.push(
                        el("li")
                            .class("dim")
                            .child(format!("und {} weitere", n - 8))
                            .build(),
                    );
                }
                parts.push(
                    el("ul")
                        .class("plain-list")
                        .class("small")
                        .children(items)
                        .build(),
                );
            }
            if kept > 0 {
                parts.push(
                    el("p")
                        .class("dim")
                        .class("small")
                        .child(format!(
                            "Gerade verbundene Geräte werden nie entfernt ({} ausgenommen).",
                            fmt_num(kept as f64)
                        ))
                        .build(),
                );
            }
            preview_u.set(move || fragment(parts));

            ok_u.set(n == 0);
            let btn_label = if n > 0 {
                format!("{} entfernen", plural(n as f64, "Gerät", "Geräte"))
            } else {
                "Entfernen".to_string()
            };
            if let Some(ctl) = ctl_slot_u.borrow().clone() {
                set_remove_label(&ctl, &btn_label);
            }
        })
    };

    // cbRevoked (app.js 2028): checked/disabled aus revokedN.
    let mut cb_revoked_b = el("input")
        .attr("type", "checkbox")
        .attr("id", "cl-revoked")
        .bound_bool_attr("checked", revoked_sig.clone());
    if revoked_n == 0 {
        cb_revoked_b = cb_revoked_b.attr("disabled", "");
    }
    let cb_revoked = cb_revoked_b
        .on(Ev::Change, {
            let sig = revoked_sig.clone();
            let upd = update.clone();
            move |e| {
                sig.set(target_checked(e));
                upd();
            }
        })
        .build();

    // cbInactive (app.js 2029).
    let cb_inactive = el("input")
        .attr("type", "checkbox")
        .attr("id", "cl-inactive")
        .attr("aria-label", "Lange nicht verbundene Geräte")
        .bound_bool_attr("checked", inactive_sig.clone())
        .on(Ev::Change, {
            let sig = inactive_sig.clone();
            let upd = update.clone();
            move |e| {
                sig.set(target_checked(e));
                upd();
            }
        })
        .build();

    // Tage-Eingabe (app.js 2030).
    let days_input = el("input")
        .class("input")
        .class("num-in")
        .attr("id", "cl-days")
        .attr("type", "number")
        .attr("min", "1")
        .attr("max", "3650")
        .attr("step", "1")
        .attr("inputmode", "numeric")
        .attr("aria-label", "Anzahl Tage")
        .bound_attr("value", days_sig.clone())
        .bound_bool_attr("disabled", days_disabled.clone())
        .on(Ev::Input, {
            let sig = days_sig.clone();
            let upd = update.clone();
            move |e| {
                sig.set(target_value(e));
                upd();
            }
        })
        .build();

    let preview_view = el("div")
        .class("preview")
        .attr("aria-live", "polite")
        .child(preview.view())
        .build();

    let body = fragment(vec![
        el("p")
            .child("Entfernte Geräte verschwinden aus der Liste und können sich nicht mehr verbinden. Personen und Vaults bleiben unberührt.")
            .build(),
        el("div")
            .class("field")
            .class("row")
            .child(cb_revoked)
            .child(
                el("label")
                    .attr("for", "cl-revoked")
                    .child(format!("Gesperrte Geräte ({})", fmt_num(revoked_n as f64)))
                    .build(),
            )
            .build(),
        el("div")
            .class("field")
            .class("row")
            .class("wrap")
            .child(cb_inactive)
            .child(
                el("label")
                    .attr("for", "cl-inactive")
                    .child("Geräte, die seit mindestens")
                    .build(),
            )
            .child(days_input)
            .child(el("span").child("Tagen nicht verbunden waren").build())
            .build(),
        preview_view,
    ]);

    let remove_btn = DialogButton::new("Entfernen", None, Kind::DangerFilled)
        .disabled(ok_disabled.clone())
        .on_click({
            let revoked_c = revoked_sig.clone();
            let inactive_c = inactive_sig.clone();
            let days_c = days_sig.clone();
            move |ctl: DialogCtl| {
                let revoked_c = revoked_c.clone();
                let inactive_c = inactive_c.clone();
                let days_c = days_c.clone();
                Box::pin(async move {
                    let mut payload = json!({ "revoked": revoked_c.get_untracked() });
                    if inactive_c.get_untracked() {
                        let days_num = parse_days(&days_c.get_untracked());
                        // Math.max(1, Math.floor(Number(days)) || 0)
                        let inactive_days = (or_zero(days_num).floor() as i64).max(1);
                        if let Some(obj) = payload.as_object_mut() {
                            obj.insert("inactiveDays".to_string(), json!(inactive_days));
                        }
                    }
                    let opts = Opts {
                        method: Method::Post,
                        body: Some(payload),
                        ..Opts::default()
                    };
                    if let Ok(v) = api("devices/cleanup", opts).await {
                        let mut n = if v.has("removed") {
                            v.f("removed")
                        } else {
                            0.0
                        };
                        if !n.is_finite() {
                            n = 0.0;
                        }
                        toast(
                            &format!("{} entfernt", plural(n, "Gerät", "Geräte")),
                            ToastKind::Ok,
                        );
                        ctl.close(Some("true".to_string()));
                    }
                    // Err: Toast kam von `api`, Dialog bleibt offen.
                })
            }
        });

    let buttons = vec![
        DialogButton::new("Abbrechen", None, Kind::Tonal),
        remove_btn,
    ];
    let mut spec = DialogSpec::new("Geräte aufräumen", body, buttons);
    spec.cancel_value = None;
    spec.on_open = Some(Box::new({
        let ctl_slot_o = ctl_slot.clone();
        let update_o = update.clone();
        move |ctl: DialogCtl| {
            *ctl_slot_o.borrow_mut() = Some(ctl);
            update_o();
            let _ = dom::focus("cl-inactive");
        }
    }));

    let res = open_dialog(spec).await;
    matches!(res.as_deref(), Some("true"))
}
