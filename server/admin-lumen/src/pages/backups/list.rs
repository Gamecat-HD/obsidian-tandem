//! Sicherungen-Liste (app.js 5092-5175, 5247-5260, 5304-5313):
//! viewBackups, render, backupRow, "Jetzt sichern".
use super::ctx::{AsyncCb, ListState};
use super::{cleanup, dialogs, list_settings, retention};
use crate::core::dom;
use crate::core::events::{target_el, Ev, On};
use crate::core::fmt::{fmt_bytes, fmt_date_utc, fmt_num, fmt_rel, plural};
use crate::core::http::{api, enc, ApiError, Opts};
use crate::core::json::J;
use crate::core::prefs;
use crate::core::region::Region;
use crate::core::task::spawn;
use crate::shared::backup_state::{backup_health, backup_title, is_safety};
use crate::ui::btn::{button_opts, link_button, Btn, BtnOpts, Kind};
use crate::ui::menu::{menu_button, MenuBtnOpts, MenuItem};
use crate::ui::page::{empty_el, page, refocus, refresh_button, Loader};
use crate::ui::widgets::{stat, time_el, TimeOpts};
use lumen::{el, fragment, View};
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use wasm_bindgen::JsCast;

/// Einstiegsansicht `#/backups` (Port von `viewBackups`).
pub fn list_view() -> View {
    let state = ListState::new();

    let state_load = state.clone();
    // Generationszähler: veraltete Ladevorgänge dürfen nach dem await keine
    // Seiteneffekte mehr setzen (data/draft/content/Region).
    let gen_load = Rc::new(Cell::new(0u64));
    let loader = Loader::new("Die Liste der Sicherungen", move || {
        let state = state_load.clone();
        let r#gen = gen_load.clone();
        let my = r#gen.get().wrapping_add(1);
        r#gen.set(my);
        Box::pin(async move {
            let r = api(
                "backups",
                Opts {
                    quiet: true,
                    ..Default::default()
                },
            )
            .await?;
            if r#gen.get() != my {
                // Der Loader verwirft diese Antwort anhand seiner Seq.
                return Ok::<View, ApiError>(fragment(Vec::<View>::new()));
            }
            let data = if r.is_null() { json!({}) } else { r };
            *state.data.borrow_mut() = data.clone();
            *state.draft.borrow_mut() = super::ctx::draft_from_settings(&data.o("settings"));

            // Pro Ladevorgang eine frische Region: der Loader ersetzt beim
            // Neuladen den gesamten Inhalt.
            let region = Region::new();
            *state.content.borrow_mut() = Some(region.clone());
            let state_render = state.clone();
            region.set(move || render(state_render));
            Ok::<View, ApiError>(region.view())
        })
    });
    *state.loader.borrow_mut() = Some(loader.clone());

    // "Jetzt sichern" (JS createBtn).
    let create_btn = Btn::new("Jetzt sichern");
    let state_click = state.clone();
    let create_view = create_btn.view(Kind::Filled, move || {
        let state = state_click.clone();
        spawn(async move {
            if let Some(b) = dialogs::create_backup_dialog().await {
                *state.fresh_name.borrow_mut() = b.so("name");
                state.reload().await;
                refocus(&format!("bk:{}", b.s("name")));
            }
        });
    });

    let head = fragment(vec![refresh_button(&loader), create_view]);
    let view = page("Sicherungen", Some(head), loader.view());
    // JS: Seite einsetzen, dann `await load()`. Per Microtask, wenn die
    // Loader-Ansicht montiert ist.
    let l = loader.clone();
    dom::defer(move || l.reload());
    view
}

/// Gesamter Listeninhalt (JS `render()`); wird von `ListState::repaint`
/// in `state.content` gesetzt.
pub fn render(state: Rc<ListState>) -> View {
    let data = state.data.borrow().clone();
    let list = state.backups();
    let autos: Vec<Value> = list
        .iter()
        .filter(|b| b.s("kind") == "auto")
        .cloned()
        .collect();
    let manual: Vec<Value> = list
        .iter()
        .filter(|b| b.s("kind") != "auto")
        .cloned()
        .collect();
    let settings = state.settings();
    let draft = state.draft.borrow().clone();
    let fresh_name = state.fresh_name.borrow().clone();

    let last = list.first().cloned().unwrap_or(Value::Null);
    let last_auto = autos.first().cloned().unwrap_or(Value::Null);
    let health = backup_health(&json!({
        "auto": settings.b("auto"),
        "count": list.len(),
        "last": last,
        "lastAuto": last_auto,
    }));
    let total: f64 = list
        .iter()
        .map(|b| num_or_zero(b.f("size")))
        .sum();
    let blobs = data.o("blobs");
    let blobs_count = num_or_zero(blobs.f("count"));
    let blobs_bytes = num_or_zero(blobs.f("bytes"));

    let mut out: Vec<View> = Vec::new();

    // --- Kennzahlen
    let last_value = match list.first() {
        Some(b) => {
            if b.s("kind") == "auto" {
                fmt_date_utc(b.f("created"))
            } else {
                fmt_rel(b.f("created"))
            }
        }
        None => "keine".to_string(),
    };
    let last_sub = list.first().map(|b| {
        if b.s("kind") == "auto" {
            "automatisch"
        } else {
            "von Hand"
        }
    });
    let tone = health
        .as_ref()
        .and_then(|h| if h.tone != "ok" { Some(h.tone) } else { None });
    let auto_sub = if settings.b("auto") {
        "täglich kurz nach 0 Uhr UTC"
    } else {
        "automatische Sicherung ist aus"
    };
    let next_auto = data.get("nextAuto").cloned().unwrap_or(Value::Null);
    let next_text = retention::next_auto_text(&next_auto);
    let total_text = format!("{} · {}", fmt_num(list.len() as f64), fmt_bytes(total));
    let db_sub = format!("Datenbank heute {}", fmt_bytes(data.f("dbBytes")));
    let blobs_text = format!("{} · {}", fmt_num(blobs_count), fmt_bytes(blobs_bytes));

    let stats = el("section")
        .class("card")
        .child(
            el("div")
                .class("stat-grid")
                .class("four")
                .attr("role", "group")
                .attr("aria-label", "Zustand der Sicherungen")
                .child(stat(
                    &last_value,
                    "Letzte Sicherung",
                    last_sub,
                    tone,
                    None,
                ))
                .child(stat(
                    &next_text,
                    "Nächste automatische",
                    Some(auto_sub),
                    None,
                    None,
                ))
                .child(stat(
                    &total_text,
                    "Sicherungen gesamt",
                    Some(&db_sub),
                    None,
                    None,
                ))
                .child(stat(
                    &blobs_text,
                    "Anhänge",
                    Some("separat gespeichert, werden nie gelöscht"),
                    None,
                    None,
                ))
                .build(),
        )
        .build();
    out.push(stats);

    // --- Warnung
    if let Some(h) = &health {
        if let Some(w) = h.warn.as_deref().filter(|w| !w.is_empty()) {
            out.push(
                el("p")
                    .class("warn-note")
                    .attr("role", "status")
                    .child(w)
                    .build(),
            );
        }
    }

    // --- Erklärung (aufklappbar, Zustand in localStorage)
    let explain_open = prefs::read_pref("backups.explain").as_deref() == Some("1");
    let p4 = el("p")
        .child("Notfall – ganze Datenbank zurückspielen: Container stoppen, die .db nach ")
        .child(el("code").child("/data/tandem.db").build())
        .child(" kopieren, Container starten.")
        .build();
    let explain_body = el("div")
        .children(vec![
            el("p")
                .child("Eine Sicherung ist eine vollständige Kopie der Datenbank: alle Notizen, Handschrift-Flächen, der Verlauf, Personen und Einstellungen. Anhänge liegen getrennt nach Inhalt und werden nie gelöscht, deshalb passen sie zu jeder Sicherung.")
                .build(),
            el("p")
                .child("Automatische Sicherungen werden nach der Aufbewahrung ausgedünnt. Sicherungen von Hand bleiben, bis du sie löschst. Vor jedem Wiederherstellen sichert der Server den aktuellen Stand selbst („Sicherheitskopie“).")
                .build(),
            el("p")
                .child("Alle Sicherungen liegen auf demselben Server. Für eine Kopie anderswo: Vault exportieren (.tar, lässt sich entpacken und z. B. in ein Git-Repository einchecken) oder die Sicherung herunterladen (.db).")
                .build(),
            p4,
        ])
        .build();
    let mut explain = el("details").class("explain");
    if explain_open {
        explain = explain.attr("open", "");
    }
    let explain = explain
        .child(el("summary").child("So funktionieren Sicherungen").build())
        .child(explain_body)
        .on(Ev::Toggle, move |ev| {
            let open = target_el(ev)
                .map(|target| {
                    let obj: wasm_bindgen::JsValue = target.into();
                    js_sys::Reflect::get(&obj, &wasm_bindgen::JsValue::from_str("open"))
                        .ok()
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                })
                .unwrap_or(false);
            prefs::write_pref("backups.explain", if open { "1" } else { "0" });
        })
        .build();
    out.push(explain);

    // --- Von Hand
    let safeties: Vec<Value> = manual.iter().filter(|b| is_safety(b)).cloned().collect();
    let hidden_safety: HashSet<String> = if !state.show_all_safety.get() && safeties.len() >= 3 {
        safeties.iter().skip(1).map(|b| b.s("name")).collect()
    } else {
        HashSet::new()
    };
    let manual_shown: Vec<&Value> = manual
        .iter()
        .filter(|b| !hidden_safety.contains(&b.s("name")))
        .collect();
    let clean_btn = if safeties.len() >= 2 {
        let st = state.clone();
        let saf = safeties.clone();
        Some(button_opts(
            "Sicherheitskopien aufräumen …",
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                let st = st.clone();
                let saf = saf.clone();
                spawn(async move {
                    cleanup::cleanup_safety(st, saf).await;
                });
            },
        ))
    } else {
        None
    };
    let manual_head = el("div")
        .class("card-head")
        .child(
            el("h2")
                .child("Von Hand ")
                .child(
                    el("span")
                        .class("dim")
                        .child(fmt_num(manual.len() as f64))
                        .build(),
                )
                .build(),
        )
        .child_opt(clean_btn)
        .build();

    let manual_body: View = if manual.is_empty() {
        empty_el(
            "Noch keine Sicherung von Hand. „Jetzt sichern“ legt eine an.",
            None,
        )
    } else {
        let mut rows: Vec<View> = Vec::with_capacity(manual_shown.len() + 2);
        rows.push(
            el("li")
                .class("bk-row")
                .class("head")
                .attr("aria-hidden", "true")
                .child(el("span").child("Angelegt").build())
                .child(el("span").child("Bezeichnung").build())
                .child(el("span").class("num").child("Größe").build())
                .child(el("span").build())
                .build(),
        );
        for b in manual_shown.iter().copied() {
            let name = b.s("name");
            let when = time_el(
                b.f("created"),
                TimeOpts {
                    with_sec: false,
                    rel: false,
                },
            );
            let label: View = if is_safety(b) {
                fragment(vec![
                    el("span").child("vor Wiederherstellung").build(),
                    el("span").class("badge").child("Sicherheitskopie").build(),
                ])
            } else if b.b("label") {
                let l = b.s("label");
                el("span")
                    .class("ell")
                    .attr("title", l.clone())
                    .child(l)
                    .build()
            } else {
                el("span").class("dim").child("ohne Bezeichnung").build()
            };
            let fresh = fresh_name.as_deref() == Some(name.as_str());
            rows.push(backup_row(state.clone(), b, when, label, false, fresh));
        }
        if !hidden_safety.is_empty() {
            let st = state.clone();
            let label = format!(
                "{} anzeigen",
                plural(
                    hidden_safety.len() as f64,
                    "ältere Sicherheitskopie",
                    "ältere Sicherheitskopien"
                )
            );
            rows.push(
                el("li")
                    .class("bk-more")
                    .child(button_opts(
                        &label,
                        Kind::Text,
                        BtnOpts {
                            small: true,
                            ..Default::default()
                        },
                        move || {
                            st.show_all_safety.set(true);
                            st.repaint();
                        },
                    ))
                    .build(),
            );
        }
        el("ul")
            .class("bk-rows")
            .attr("aria-label", "Sicherungen von Hand")
            .children(rows)
            .build()
    };
    out.push(
        el("section")
            .class("card")
            .child(manual_head)
            .child(manual_body)
            .build(),
    );

    // --- Automatisch (mit Vorschau der Aufbewahrung)
    let keep_saved = retention::retention_keep(&autos, &settings);
    let changed = ["auto", "keepDaily", "keepWeekly", "keepMonthly"]
        .iter()
        .any(|k| key_changed(&draft, &settings, k));
    let all_zero = !draft.b("keepDaily") && !draft.b("keepWeekly") && !draft.b("keepMonthly");
    let keep_draft = retention::retention_keep(&autos, &draft);
    let mut doomed: HashSet<String> = HashSet::new();
    if changed && draft.b("auto") {
        for b in &autos {
            let name = b.s("name");
            if !keep_draft.contains_key(&name) {
                doomed.insert(name);
            }
        }
    }
    let autos_shown: &[Value] = if state.show_all_auto.get() || autos.len() <= 20 {
        &autos
    } else {
        &autos[..20]
    };

    let mut auto_rows: Vec<View> = Vec::with_capacity(autos_shown.len() + 2);
    let mut month: Option<String> = None;
    for b in autos_shown {
        let name = b.s("name");
        let created = b.f("created");
        if autos.len() > 20 {
            let ym = utc_month_label(created);
            if month.as_deref() != Some(ym.as_str()) {
                month = Some(ym.clone());
                auto_rows.push(el("li").class("bk-month").child(ym).build());
            }
        }
        let is_doomed = doomed.contains(&name);
        let mut when_el = el("span");
        if is_doomed {
            when_el = when_el.class("strike");
        }
        let when = when_el
            .attr("title", fmt_rel(created))
            .child(fmt_date_utc(created))
            .build();
        let label: View = if is_doomed {
            el("span")
                .class("badge")
                .class("danger")
                .child("wird gelöscht")
                .build()
        } else {
            let reasons = if changed {
                keep_draft.get(&name)
            } else {
                keep_saved.get(&name)
            };
            let text = if let Some(r) = reasons {
                r.join(" · ")
            } else if settings.b("auto") {
                "–".to_string()
            } else {
                "bleibt (Automatik aus)".to_string()
            };
            el("span").class("dim").child(text).build()
        };
        auto_rows.push(backup_row(
            state.clone(),
            b,
            when,
            label,
            is_doomed,
            false,
        ));
    }

    let scroll_btn = if autos.len() > 10 {
        Some(button_opts(
            "Aufbewahrung",
            Kind::Text,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                if let Some(el) = dom::by_id("bk-settings") {
                    let opts = web_sys::ScrollIntoViewOptions::new();
                    opts.set_block(web_sys::ScrollLogicalPosition::Center);
                    let elem: web_sys::Element = el.into();
                    elem.scroll_into_view_with_scroll_into_view_options(&opts);
                }
            },
        ))
    } else {
        None
    };
    let auto_head = el("div")
        .class("card-head")
        .child(
            el("h2")
                .child("Automatisch ")
                .child(
                    el("span")
                        .class("dim")
                        .child(fmt_num(autos.len() as f64))
                        .build(),
                )
                .build(),
        )
        .child_opt(scroll_btn)
        .build();

    let auto_body: View = if autos.is_empty() {
        empty_el(
            if settings.b("auto") {
                "Noch keine automatische Sicherung. Die erste entsteht innerhalb der nächsten Stunde."
            } else {
                "Keine automatischen Sicherungen."
            },
            None,
        )
    } else {
        let mut rows: Vec<View> = Vec::with_capacity(auto_rows.len() + 2);
        rows.push(
            el("li")
                .class("bk-row")
                .class("head")
                .attr("aria-hidden", "true")
                .child(el("span").child("Datum (UTC)").build())
                .child(el("span").child("Behalten als").build())
                .child(el("span").class("num").child("Größe").build())
                .child(el("span").build())
                .build(),
        );
        rows.extend(auto_rows);
        if autos.len() > autos_shown.len() {
            let st = state.clone();
            let label = format!("Alle {} anzeigen", fmt_num(autos.len() as f64));
            rows.push(
                el("li")
                    .class("bk-more")
                    .child(button_opts(
                        &label,
                        Kind::Tonal,
                        BtnOpts {
                            small: true,
                            ..Default::default()
                        },
                        move || {
                            st.show_all_auto.set(true);
                            st.repaint();
                        },
                    ))
                    .build(),
            );
        }
        el("ul")
            .class("bk-rows")
            .attr("aria-label", "Automatische Sicherungen")
            .children(rows)
            .build()
    };

    let settings_view = list_settings::settings_form(
        state.clone(),
        autos.clone(),
        settings.clone(),
        changed,
        all_zero,
        doomed.clone(),
    );
    out.push(
        el("section")
            .class("card")
            .attr("id", "bk-auto")
            .child(auto_head)
            .child(auto_body)
            .child(settings_view)
            .build(),
    );

    fragment(out)
}

/// Eine Sicherungszeile (JS `backupRow`, app.js 5247-5259).
fn backup_row(
    state: Rc<ListState>,
    b: &Value,
    when: View,
    label: View,
    doomed: bool,
    fresh: bool,
) -> View {
    let name = b.s("name");
    let title = backup_title(b);
    let b_menu = b.clone();
    let state_menu = state.clone();
    let more = menu_button(
        &format!("Aktionen für {title}"),
        move || {
            let b_dl = b_menu.clone();
            let b_export = b_menu.clone();
            let b_del = b_menu.clone();
            let state_del = state_menu.clone();
            vec![
                MenuItem::new("Herunterladen (.db) …", move || {
                    let b = b_dl.clone();
                    spawn(async move {
                        dialogs::download_backup(b).await;
                    });
                }),
                MenuItem::new("Vault exportieren …", move || {
                    let href = format!("#/backups/{}", enc(&b_export.s("name")));
                    crate::router::navigate(&href);
                }),
                MenuItem::sep(),
                MenuItem::new("Löschen …", move || {
                    let b = b_del.clone();
                    let state_del = state_del.clone();
                    spawn(async move {
                        let backups = state_del.backups();
                        let st_after = state_del.clone();
                        let after: AsyncCb = Rc::new(move || {
                            let st = st_after.clone();
                            Box::pin(async move {
                                st.reload().await;
                                if let Some(h1) = dom::query("main h1") {
                                    if let Some(h) = h1.dyn_ref::<web_sys::HtmlElement>() {
                                        dom::focus_el(h, true);
                                    }
                                }
                            })
                        });
                        dialogs::delete_backup(b, backups, Some(after)).await;
                    });
                })
                .danger(),
            ]
        },
        MenuBtnOpts::default(),
    );

    let href = format!("#/backups/{}", enc(&name));
    let view_link = link_button(
        "Ansehen",
        &href,
        Kind::Tonal,
        BtnOpts {
            small: true,
            aria_label: Some(format!("{title} ansehen")),
            ..Default::default()
        },
    );

    let mut row = el("li").class("bk-row");
    if doomed {
        row = row.class("doomed");
    }
    if fresh {
        row = row.class("fresh");
    }
    row.attr("data-key", format!("bk:{name}"))
        .child(el("span").class("when").child(when).build())
        .child(el("span").class("lbl").child(label).build())
        .child(
            el("span")
                .class("num")
                .class("dim")
                .child(fmt_bytes(b.f("size")))
                .build(),
        )
        .child(
            el("span")
                .class("acts")
                .child(view_link)
                .child(more)
                .build(),
        )
        .build()
}

/// `Number(v) || 0` wie im JS (NaN wird 0).
fn num_or_zero(v: f64) -> f64 {
    if v.is_nan() {
        0.0
    } else {
        v
    }
}

/// `draft[k] !== settings[k]` für JSON-Primitive (fehlend zählt wie
/// `undefined` und ist nur mit fehlend gleich).
fn key_changed(draft: &Value, settings: &Value, key: &str) -> bool {
    match (draft.get(key), settings.get(key)) {
        (None, None) => false,
        (Some(a), Some(b)) => !js_value_eq(a, b),
        _ => true,
    }
}

fn js_value_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::String(x), Value::String(y)) => x == y,
        _ => a == b,
    }
}

/// `new Date(created * 1000).toLocaleDateString('de-DE', { month: 'long',
/// year: 'numeric', timeZone: 'UTC' })`.
fn utc_month_label(created: f64) -> String {
    let opts = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &opts,
        &wasm_bindgen::JsValue::from_str("month"),
        &wasm_bindgen::JsValue::from_str("long"),
    );
    let _ = js_sys::Reflect::set(
        &opts,
        &wasm_bindgen::JsValue::from_str("year"),
        &wasm_bindgen::JsValue::from_str("numeric"),
    );
    let _ = js_sys::Reflect::set(
        &opts,
        &wasm_bindgen::JsValue::from_str("timeZone"),
        &wasm_bindgen::JsValue::from_str("UTC"),
    );
    let opts_val: wasm_bindgen::JsValue = opts.into();
    let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(created * 1000.0));
    String::from(date.to_locale_date_string("de-DE", &opts_val))
}
