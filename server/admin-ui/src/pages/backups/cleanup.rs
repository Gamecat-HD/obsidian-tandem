//! Sicherheitskopien aufräumen (app.js 5262-5302, `cleanupSafety`).
use super::ctx::ListState;
use crate::core::dom;
use crate::core::fmt::{fmt_bytes, fmt_num, plural};
use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::shared::backup_state::DAY;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::toast::{toast, ToastKind};
use lumivy::{current_event, fragment, signal, view};
use serde_json::Value;
use std::rc::Rc;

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

/// Beschriftung des roten Löschknopfs.
fn delete_label(p: &[Value]) -> String {
    if p.is_empty() {
        "Löschen".to_string()
    } else {
        format!("{} löschen", fmt_num(p.len() as f64))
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
    let delete_label_sig = signal(delete_label(&initial));
    let safeties_rc = Rc::new(safeties);

    // JS-`update()` (app.js 5270).
    let update: Rc<dyn Fn()> = {
        let safeties_u = safeties_rc.clone();
        Rc::new(move || {
            let p = pick(&safeties_u, all_sel.get_untracked(), &days.get_untracked());
            preview_sig.set(preview_text(&p));
            ok_disabled.set(p.is_empty());
            delete_label_sig.set(delete_label(&p));
        })
    };

    // `rAll` (app.js 5264).
    let r_all = {
        let upd = update.clone();
        view! {
            <input
                type="radio"
                name="sc"
                id="sc-all"
                checked={all_sel}
                on:change={move |_| {
                    if current_event().and_then(|ev| ev.checked()) == Some(true) {
                        all_sel.set(true);
                        old_sel.set(false);
                    }
                    upd();
                }}
            />
        }
    };

    // `rOld` (app.js 5265).
    let r_old = {
        let upd = update.clone();
        view! {
            <input
                type="radio"
                name="sc"
                id="sc-old"
                checked={old_sel}
                on:change={move |_| {
                    if current_event().and_then(|ev| ev.checked()) == Some(true) {
                        old_sel.set(true);
                        all_sel.set(false);
                    }
                    upd();
                }}
            />
        }
    };

    // `daysIn` (app.js 5263): Tippen schaltet auf `rOld` um (app.js 5276).
    let days_in = {
        let upd = update.clone();
        view! {
            <input
                class="input num-in"
                id="sc-days"
                type="number"
                min="1"
                max="3650"
                aria-label="Tage"
                bind:value={days}
                on:input={move |_| {
                    all_sel.set(false);
                    old_sel.set(true);
                    upd();
                }}
            />
        }
    };

    let preview = view! {
        <p class="preview" aria-live="polite">{preview_sig}</p>
    };
    let progress = view! {
        <p class="dim small" aria-live="polite">{progress_sig}</p>
    };

    let body = fragment(vec![
        view! {
            <p>"Vor jedem Wiederherstellen legt der Server eine Sicherheitskopie an. Sie werden nie automatisch gelöscht."</p>
        },
        view! {
            <div class="field row">
                {r_all}
                <label for="sc-all">{format!(
                    "Alle bis auf die neueste löschen ({})",
                    fmt_num((safeties_rc.len() as i64 - 1).max(0) as f64)
                )}</label>
            </div>
        },
        view! {
            <div class="field row wrap">
                {r_old}
                <label for="sc-old">"Alle älter als"</label>
                {days_in}
                <span>"Tage löschen"</span>
            </div>
        },
        preview,
        progress,
    ]);

    let delete_btn = DialogButton::new("Löschen", None, Kind::DangerFilled)
        .disabled(ok_disabled)
        .label_sig(delete_label_sig)
        .on_click({
            let safeties_c = safeties_rc.clone();
            let state_c = state.clone();
            move |ctl: DialogCtl| {
                let safeties_c = safeties_c.clone();
                let state_c = state_c.clone();
                Box::pin(async move {
                    let p = pick(&safeties_c, all_sel.get_untracked(), &days.get_untracked());
                    let total = p.len();
                    let mut done = 0usize;
                    let mut err: Option<String> = None;
                    for b in &p {
                        progress_sig.set_always(format!("Lösche {} von {} …", done + 1, total));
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
        let update_o = update.clone();
        move |_ctl: DialogCtl| {
            update_o();
            let _ = dom::focus("sc-all");
        }
    }));

    let _ = open_dialog(spec).await;
}
