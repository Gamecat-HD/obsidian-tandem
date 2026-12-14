//! Eintrag einer Schnittstelle in der Liste: Kopfzeile mit Status und
//! Aktions-Menü, darunter die aufklappbaren Details (JS `serviceEl`,
//! app.js 2120-2190).
//! Auftrag: P-services-row.

use super::ctx::{self as svc, ServicesCtx};
use super::details::service_details;
use super::dialog_token::token_dialog;
use crate::core::dom::uid;
use crate::core::fmt::plural;
use crate::core::http::{api, enc, post, Method, Opts};
use crate::core::json::J;
use crate::core::region::{alive, Alive, Region};
use crate::core::task::{spawn, BoxFut};
use crate::pages::vaults::member_chips::member_chips;
use crate::router::navigate;
use crate::ui::dialog::{confirm_view, prompt, PromptOpts};
use crate::ui::menu::{menu_button, MenuBtnOpts, MenuItem};
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{avatar, badge, color_dot, time_el, TimeOpts};
use lumen::{el, signal, View};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

/// JS `serviceEl(s, spaces, reload)` (app.js 2120). Die Vault-Liste und der
/// Neulade-Haken kommen aus `ctx` (`spaces_snapshot()`, `reload(..)`).
/// Der Eintrag ist aufgeklappt, wenn `ctx::is_open(id)` gilt; die Details
/// baut erst der erste Klick (JS `build()`-Faulheit, app.js 2144).
pub fn service_el(ctx: &ServicesCtx, service: &Value) -> View {
    let id = service.s("id");
    let name = service.s("name");
    let who = svc::who_of(service);
    let key = svc::person_key(&id);
    let tokens = svc::tokens_of(service);
    let memberships = svc::memberships_of(service);
    let active = svc::active_tokens(&tokens);
    let feeds = svc::feeds_of(service);
    let last_seen = svc::last_seen_of_active(&tokens);
    let initially_open = svc::is_open(&id);
    let details_id = uid("service");

    // Aktions-Region: Das `alive()`-Token in ihrem Inhalt (unten im
    // `set`) wird erst falsch, wenn die Region entsorgt wird — anders als
    // ein `alive()` hier, das im Loader-Future ohne Rahmen immer wahr
    // bliebe. Der Umschalt-Knopf hält die Region am Leben (wie bei
    // `details_region`), solange die Zeile im Baum steht.
    let menu_region = Region::new();
    let open_sig = signal(initially_open);
    let hidden_sig = signal(!initially_open);
    let expanded_sig = signal(if initially_open {
        "true".to_string()
    } else {
        "false".to_string()
    });

    // Details: einmalig in die Region bauen (JS `build()`), Sichtbarkeit
    // nur über `hidden` — so bleibt der Details-Zustand erhalten.
    let details_region = Region::new();
    let details_built = Rc::new(Cell::new(false));
    if initially_open {
        let dctx = ctx.clone();
        let dservice = service.clone();
        details_region.set(move || service_details(&dctx, &dservice));
        details_built.set(true);
    }

    // Kopf links: Umschalt-Knopf (kein `ui::btn`).
    let mut pw = el("span")
        .class("pw")
        .child(el("span").class("name").child(who.clone()).build());
    // JS: s.name && s.name.toLowerCase() !== s.id (nur Name klein).
    if !name.is_empty() && name.to_lowercase() != id {
        pw = pw.child(
            el("span")
                .class("dim")
                .class("id")
                .child(id.clone())
                .build(),
        );
    }
    let toggle_open = open_sig.clone();
    let toggle_hidden = hidden_sig.clone();
    let toggle_expanded = expanded_sig.clone();
    let toggle_region = details_region.clone();
    let toggle_built = details_built.clone();
    let toggle_ctx = ctx.clone();
    let toggle_service = service.clone();
    let toggle_id = id.clone();
    let toggle_menu_region = menu_region.clone();
    let toggle = el("button")
        .class("person-toggle")
        .attr("type", "button")
        .bound_attr("aria-expanded", expanded_sig)
        .attr("aria-controls", details_id.clone())
        .attr("data-key", key.clone())
        .onclick(move || {
            // Hält `menu_region` am Leben, solange die Zeile besteht.
            let _keep = &toggle_menu_region;
            let now = !toggle_open.get_untracked();
            toggle_open.set(now);
            toggle_expanded.set(if now {
                "true".to_string()
            } else {
                "false".to_string()
            });
            if now {
                if !toggle_built.get() {
                    toggle_built.set(true);
                    let cctx = toggle_ctx.clone();
                    let cservice = toggle_service.clone();
                    toggle_region.set(move || service_details(&cctx, &cservice));
                }
                svc::set_open(&toggle_id, true);
            } else {
                svc::set_open(&toggle_id, false);
            }
            toggle_hidden.set(!now);
        })
        .child(
            el("span")
                .class("chev")
                .attr("aria-hidden", "true")
                .child("▸")
                .build(),
        )
        .child(avatar(service, None))
        .child(pw.build())
        .build();

    // Status (app.js 2134-2138).
    let status: View = if tokens.is_empty() {
        el("span")
            .class("warn-text")
            .class("small")
            .child("kein Token")
            .build()
    } else if active.is_empty() {
        badge("gesperrt", None)
    } else if feeds > 0.0 {
        el("span")
            .class("ok-text")
            .class("small")
            .attr(
                "title",
                plural(feeds, "offener Änderungs-Feed", "offene Änderungs-Feeds"),
            )
            .child(color_dot(None, Some("online")))
            .child("Feed verbunden")
            .build()
    } else if last_seen > 0.0 {
        el("span")
            .class("dim")
            .class("small")
            .child("zuletzt gelesen ")
            .child(time_el(last_seen, TimeOpts::default()))
            .build()
    } else {
        el("span")
            .class("dim")
            .class("small")
            .child("noch nie gelesen")
            .build()
    };

    // Zusammenfassung (app.js 2139-2141): Vault-Chips oder Warnung.
    let summary_first: View = if memberships.is_empty() {
        el("span")
            .class("warn-text")
            .class("small")
            .child("kein Vault")
            .build()
    } else {
        // Wie JS synthetische {id, name}-Objekte (ohne Rolle/Farbe).
        let chip_members: Vec<Value> = memberships
            .iter()
            .map(|m| {
                let mid = m.s("id");
                let mname = m.s("name");
                let display = if mname.is_empty() { mid.clone() } else { mname };
                json!({"id": mid, "name": display})
            })
            .collect();
        member_chips(&chip_members, 3)
    };
    let summary = el("div")
        .class("person-sum")
        .child(summary_first)
        .child(status)
        .build();

    // Aktions-Menü (app.js 2166-2185). Der Inhalt läuft in der
    // `menu_region`: `alive()` dort ist ans Entsorgen der Zeile gebunden.
    let menu_ctx = ctx.clone();
    let menu_id = id.clone();
    let menu_who = who.clone();
    let menu_key = key.clone();
    let menu_name = name.clone();
    let menu_tokens = tokens.clone();
    let menu_active = active.clone();
    let menu_memberships = memberships.clone();
    let actions_label = format!("Aktionen für {who}");
    menu_region.set(move || {
        let row_alive = alive();
        menu_button(
            &actions_label,
            move || {
                let menu_alive = row_alive.clone();
                let mut items: Vec<MenuItem> = Vec::new();

                // Umbenennen …
                {
                    let mctx = menu_ctx.clone();
                    let malive = menu_alive.clone();
                    let mid = menu_id.clone();
                    let mname = menu_name.clone();
                    let mkey = menu_key.clone();
                    items.push(MenuItem::new("Umbenennen …", move || {
                        let cctx = mctx.clone();
                        let calive = malive.clone();
                        let cid = mid.clone();
                        let cname = mname.clone();
                        let ckey = mkey.clone();
                        spawn(async move {
                            let submit_id = cid.clone();
                            let opts = PromptOpts {
                                label: "Name".to_string(),
                                value: cname,
                                ok_label: Some("Speichern".to_string()),
                                submit: Some(Rc::new(
                                    move |v: String| -> BoxFut<Result<(), String>> {
                                        let sid = submit_id.clone();
                                        Box::pin(async move {
                                            match api(
                                                &format!("users/{}", enc(&sid)),
                                                Opts {
                                                    method: Method::Patch,
                                                    body: Some(json!({"name": v})),
                                                    quiet: true,
                                                    ..Default::default()
                                                },
                                            )
                                            .await
                                            {
                                                Ok(_) => Ok(()),
                                                Err(err) => Err(err.message),
                                            }
                                        })
                                    },
                                )),
                                ..Default::default()
                            };
                            if prompt("Schnittstelle umbenennen", opts).await.is_some() {
                                if !calive.get() {
                                    return;
                                }
                                toast("Gespeichert", ToastKind::Ok);
                                cctx.reload(Some(&ckey)).await;
                            }
                        });
                    }));
                }

                // Token neu erzeugen …
                {
                    let mctx = menu_ctx.clone();
                    let malive = menu_alive.clone();
                    let mid = menu_id.clone();
                    let mwho = menu_who.clone();
                    let mkey = menu_key.clone();
                    let mmemberships = menu_memberships.clone();
                    items.push(MenuItem::new("Token neu erzeugen …", move || {
                        let cctx = mctx.clone();
                        let calive = malive.clone();
                        let cid = mid.clone();
                        let cwho = mwho.clone();
                        let ckey = mkey.clone();
                        let cmemberships = mmemberships.clone();
                        spawn(async move {
                            let body = el("p")
                                .child(el("strong").child(cwho.clone()).build())
                                .child(" bekommt einen neuen Token. Alle bisherigen werden gesperrt; offene Feeds enden spätestens nach einer Minute.")
                                .build();
                            if !confirm_view("Token neu erzeugen", body, "Neu erzeugen", true)
                                .await
                            {
                                return;
                            }
                            if !calive.get() {
                                return;
                            }
                            let r = match post(
                                &format!("services/{}/token", enc(&cid)),
                                json!({}),
                            )
                            .await
                            {
                                Ok(r) => r,
                                Err(_) => return,
                            };
                            if !calive.get() {
                                return;
                            }
                            // JS-Reihenfolge: erst laden, dann Token-Dialog.
                            cctx.reload(Some(&ckey)).await;
                            // Kein Alive-Check hier: Reload entsorgt diese
                            // Zeile, der Token-Dialog hängt aber global.
                            let token = r.s("token");
                            let first_space = cmemberships.first().map(|m| m.s("id"));
                            token_dialog(&cwho, &token, first_space.as_deref()).await;
                        });
                    }));
                }

                // Sperren (alle aktiven) / Sperre aufheben (nur jüngstes).
                if !menu_active.is_empty() || !menu_tokens.is_empty() {
                    let (label, verb, msg, list) = if !menu_active.is_empty() {
                        (
                            "Sperren",
                            "revoke",
                            "ist gesperrt",
                            menu_active.clone(),
                        )
                    } else {
                        let last = menu_tokens
                            .last()
                            .cloned()
                            .into_iter()
                            .collect::<Vec<Value>>();
                        (
                            "Sperre aufheben",
                            "unrevoke",
                            "kann wieder lesen",
                            last,
                        )
                    };
                    if !list.is_empty() {
                        let mctx = menu_ctx.clone();
                        let malive = menu_alive.clone();
                        let mwho = menu_who.clone();
                        let mkey = menu_key.clone();
                        items.push(MenuItem::new(label, move || {
                            let clist = list.clone();
                            let cctx = mctx.clone();
                            let calive = malive.clone();
                            let cwho = mwho.clone();
                            let ckey = mkey.clone();
                            spawn(async move {
                                set_revoked(cctx, calive, clist, verb, cwho, msg, ckey).await;
                            });
                        }));
                    }
                }

                // Protokoll
                {
                    let url = format!("#/audit?user={}", enc(&menu_id));
                    items.push(MenuItem::new("Protokoll", move || navigate(&url)));
                }

                items.push(MenuItem::sep());

                // Schnittstelle löschen …
                {
                    let mctx = menu_ctx.clone();
                    let malive = menu_alive.clone();
                    let mid = menu_id.clone();
                    let mwho = menu_who.clone();
                    items.push(
                        MenuItem::new("Schnittstelle löschen …", move || {
                            let cctx = mctx.clone();
                            let calive = malive.clone();
                            let cid = mid.clone();
                            let cwho = mwho.clone();
                            spawn(async move {
                                let body = el("p")
                                    .child(el("strong").child(cwho).build())
                                    .child(" wird gelöscht, der Token ist sofort ungültig.")
                                    .build();
                                if !confirm_view(
                                    "Schnittstelle löschen",
                                    body,
                                    "Löschen",
                                    true,
                                )
                                .await
                                {
                                    return;
                                }
                                if !calive.get() {
                                    return;
                                }
                                if api(
                                    &format!("users/{}", enc(&cid)),
                                    Opts {
                                        method: Method::Delete,
                                        ..Default::default()
                                    },
                                )
                                .await
                                .is_err()
                                {
                                    return;
                                }
                                if !calive.get() {
                                    return;
                                }
                                svc::forget(&cid);
                                toast("Schnittstelle gelöscht", ToastKind::Ok);
                                cctx.reload(None).await;
                            });
                        })
                        .danger(),
                    );
                }

                items
            },
            MenuBtnOpts::default(),
        )
    });
    let actions = el("div")
        .class("person-actions")
        .child(menu_region.view())
        .build();

    let details = el("div")
        .class("person-details")
        .attr("id", details_id)
        .bound_bool_attr("hidden", hidden_sig)
        .child(details_region.view())
        .build();

    el("section")
        .class("person")
        .attr("aria-label", who)
        .child(
            el("div")
                .class("person-head")
                .child(toggle)
                .child(summary)
                .child(actions)
                .build(),
        )
        .child(details)
        .build()
}

/// JS `setRevoked(list, verb, msg)` (app.js 2161-2165): Tokens
/// hintereinander sperren/entsperren, dann Toast und Neuladen.
async fn set_revoked(
    ctx: ServicesCtx,
    alive_tok: Alive,
    list: Vec<Value>,
    verb: &str,
    who: String,
    msg: &str,
    key: String,
) {
    for t in &list {
        if post(&format!("devices/{}/{}", enc(&t.s("id")), verb), json!({}))
            .await
            .is_err()
        {
            return;
        }
        if !alive_tok.get() {
            return;
        }
    }
    toast(&format!("{who} {msg}"), ToastKind::Ok);
    ctx.reload(Some(&key)).await;
}
