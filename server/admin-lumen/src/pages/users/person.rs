//! Personenzeile und Löschen: JS `personEl` (app.js 1647-1697) und
//! `deletePerson` (app.js 1699-1710). Auftrag: P-users-person.
use crate::core::dom;
use crate::core::fmt::{fmt_num, fmt_rel, plural};
use crate::core::http::{delete, enc};
use crate::core::json::J;
use crate::core::region::Region;
use crate::core::task::{spawn, BoxFut};
use crate::pages::users::ctx::{self as uctx, PersonInfo, UsersCtx};
use crate::pages::users::invite_dialog::{invite_dialog, InviteOpts};
use crate::pages::users::person_details::person_details;
use crate::pages::users::user_dialog::user_dialog;
use crate::pages::vaults::member_chips::member_chips;
use crate::router::navigate;
use crate::ui::btn::{busy_click, Btn, BtnOpts, Kind};
use crate::ui::dialog::confirm_view;
use crate::ui::menu::{menu_button, MenuBtnOpts, MenuItem};
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{avatar, badge, color_dot};
use lumen::{el, signal, View};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

/// JS `personEl(u, spaces, reload)` (app.js 1647): `<section class="person">`
/// mit Kopf (Aufklapp-Knopf, Marken, Zusammenfassung, Aktionen) und
/// einklappbaren Details (`personDetails`).
pub fn person_el(ctx: &UsersCtx, u: &Value) -> View {
    let id = u.s("id");
    let name = u.s("name");
    let devices = uctx::devices_of(u);
    let memberships = uctx::memberships_of(u);
    let who = uctx::who_of(u);
    let is_me = uctx::is_me(u);
    let online_n = devices.iter().filter(|d| d.b("online")).count();
    let now_sec = js_sys::Date::now() / 1000.0;
    let last_seen = devices.iter().fold(0.0f64, |m, d| {
        let t = if d.b("online") {
            now_sec
        } else {
            let v = d.f("lastSeen");
            if v.is_nan() {
                0.0
            } else {
                v
            }
        };
        if t > m {
            t
        } else {
            m
        }
    });
    let open = uctx::is_open(&id);
    let details_id = dom::uid("person");
    let expanded_sig = signal(if open {
        "true".to_string()
    } else {
        "false".to_string()
    });
    let hidden_sig = signal(!open);

    // Details erst beim Öffnen bauen (JS `build()`), Sichtbarkeit nur über
    // `hidden` — so bleibt der Details-Zustand erhalten.
    let info = PersonInfo {
        who: who.clone(),
        is_me,
        devices: devices.clone(),
        memberships: memberships.clone(),
    };
    let details_region = Region::new();
    let details_built = Rc::new(Cell::new(false));
    if open {
        let build_ctx = ctx.clone();
        let build_u = u.clone();
        let build_info = info.clone();
        details_region.set(move || person_details(&build_ctx, &build_u, &build_info));
        details_built.set(true);
    }

    // Kopf links: Umschalt-Knopf (kein `ui::btn`, eigene CSS-Klasse).
    let mut pw = el("span")
        .class("pw")
        .child(el("span").class("name").child(who.clone()).build());
    // JS: u.name && u.name.toLowerCase() !== u.id (nur Name klein).
    if !name.is_empty() && name.to_lowercase() != id {
        pw = pw.child(
            el("span")
                .class("dim")
                .class("id")
                .child(id.clone())
                .build(),
        );
    }
    let toggle_expanded = expanded_sig.clone();
    let toggle_hidden = hidden_sig.clone();
    let toggle_region = details_region.clone();
    let toggle_built = details_built.clone();
    let toggle_ctx = ctx.clone();
    let toggle_u = u.clone();
    let toggle_info = info.clone();
    let toggle_id = id.clone();
    let toggle = el("button")
        .class("person-toggle")
        .attr("type", "button")
        .bound_attr("aria-expanded", expanded_sig)
        .attr("aria-controls", details_id.clone())
        .attr("data-key", uctx::person_key(&id))
        .onclick(move || {
            let now = !uctx::is_open(&toggle_id);
            uctx::set_open(&toggle_id, now);
            toggle_expanded.set(if now {
                "true".to_string()
            } else {
                "false".to_string()
            });
            toggle_hidden.set(!now);
            if now && !toggle_built.get() {
                toggle_built.set(true);
                let build_ctx = toggle_ctx.clone();
                let build_u = toggle_u.clone();
                let build_info = toggle_info.clone();
                toggle_region.set(move || person_details(&build_ctx, &build_u, &build_info));
            }
        })
        .child(
            el("span")
                .class("chev")
                .attr("aria-hidden", "true")
                .child("▸")
                .build(),
        )
        .child(avatar(u, None))
        .child(pw.build())
        .build();

    let badges = el("span")
        .class("badges")
        .child_opt(if u.b("admin") {
            Some(badge("Admin", Some("accent")))
        } else {
            None
        })
        .child_opt(if is_me {
            Some(badge("Das bin ich", None))
        } else {
            None
        })
        .build();

    // Zusammenfassung: Vault-Chips oder Warnung, Gerätezahl, Online-Punkt.
    let vault_part: View = if memberships.is_empty() {
        el("span")
            .class("warn-text")
            .class("small")
            .child("kein Vault")
            .build()
    } else {
        let chip_members: Vec<Value> = memberships
            .iter()
            .map(|s| {
                let sid = s.s("id");
                let sname = s.s("name");
                let display = if sname.is_empty() {
                    sid.clone()
                } else {
                    sname
                };
                json!({"id": sid, "name": display, "role": s.s("role")})
            })
            .collect();
        member_chips(&chip_members, 3)
    };
    let mut dim_text = if devices.is_empty() {
        "kein Gerät".to_string()
    } else {
        let mut t = plural(devices.len() as f64, "Gerät", "Geräte");
        if online_n > 0 {
            t.push_str(&format!(" · {} online", fmt_num(online_n as f64)));
        }
        t
    };
    if last_seen > 0.0 && online_n == 0 {
        dim_text.push_str(&format!(" · zuletzt {}", fmt_rel(last_seen)));
    }
    let summary = el("div")
        .class("person-sum")
        .child(vault_part)
        .child(
            el("span")
                .class("dim")
                .class("small")
                .child(dim_text)
                .build(),
        )
        .child_opt(if online_n > 0 {
            Some(color_dot(None, Some("online")))
        } else {
            None
        })
        .build();

    // Aktionen: Gerät einladen und "…"-Menü.
    let invite_btn = Btn::new("Gerät einladen");
    let invite_ctx = ctx.clone();
    let invite_u = u.clone();
    let invite_label = format!("Gerät für {who} einladen");
    let invite_click = busy_click(&invite_btn, None, move || {
        let click_ctx = invite_ctx.clone();
        let click_u = invite_u.clone();
        Box::pin(async move {
            let spaces = click_ctx.spaces_snapshot();
            let reload = click_ctx.reload_fn();
            invite_dialog(&click_u, &spaces, reload, InviteOpts::default()).await;
        }) as BoxFut<()>
    });
    let invite_view = invite_btn.view_opts(
        Kind::Tonal,
        BtnOpts {
            small: true,
            aria_label: Some(invite_label),
            ..BtnOpts::default()
        },
        invite_click,
    );

    let menu_ctx = ctx.clone();
    let menu_u = u.clone();
    let menu_devices = devices.clone();
    let menu_memberships = memberships.clone();
    let menu_is_me = is_me;
    let menu_is_admin = u.b("admin");
    let menu_view = menu_button(
        &format!("Weitere Aktionen für {who}"),
        move || {
            let mut items: Vec<MenuItem> = Vec::new();

            // Bearbeiten …
            {
                let item_ctx = menu_ctx.clone();
                let item_u = menu_u.clone();
                items.push(MenuItem::new("Bearbeiten …", move || {
                    let click_ctx = item_ctx.clone();
                    let click_u = item_u.clone();
                    spawn(async move {
                        let spaces = click_ctx.spaces_snapshot();
                        if user_dialog(Some(&click_u), &spaces).await.is_some() {
                            toast("Gespeichert", ToastKind::Ok);
                            let key = uctx::person_key(&click_u.s("id"));
                            click_ctx.reload(Some(&key)).await;
                        }
                    });
                }));
            }

            // Protokoll dieser Person
            {
                let item_id = menu_u.s("id");
                items.push(MenuItem::new("Protokoll dieser Person", move || {
                    navigate(&format!("#/audit?user={}", enc(&item_id)));
                }));
            }

            // Als Schnittstelle übernehmen …
            if !(menu_is_me || menu_is_admin) {
                let item_u = menu_u.clone();
                items.push(MenuItem::new(
                    "Als Schnittstelle übernehmen …",
                    move || {
                        let click_u = item_u.clone();
                        spawn(async move {
                            crate::pages::services::adopt_service(&click_u).await;
                        });
                    },
                ));
            }

            // Person löschen …
            if !menu_is_me {
                items.push(MenuItem::sep());
                let item_ctx = menu_ctx.clone();
                let item_u = menu_u.clone();
                let item_devices = menu_devices.clone();
                let item_memberships = menu_memberships.clone();
                items.push(
                    MenuItem::new("Person löschen …", move || {
                        let click_ctx = item_ctx.clone();
                        let click_u = item_u.clone();
                        let click_devices = item_devices.clone();
                        let click_memberships = item_memberships.clone();
                        spawn(async move {
                            delete_person(
                                &click_ctx,
                                &click_u,
                                &click_devices,
                                &click_memberships,
                            )
                            .await;
                        });
                    })
                    .danger(),
                );
            }

            items
        },
        MenuBtnOpts::default(),
    );

    let actions = el("div")
        .class("person-actions")
        .child(invite_view)
        .child(menu_view)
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
        .attr("id", format!("person-{id}"))
        .child(
            el("div")
                .class("person-head")
                .child(toggle)
                .child(badges)
                .child(summary)
                .child(actions)
                .build(),
        )
        .child(details)
        .build()
}

/// JS `deletePerson` (app.js 1699): Bestätigungsdialog, dann
/// `DELETE users/{id}`; Fehler toastet `api` bereits.
async fn delete_person(ctx: &UsersCtx, u: &Value, devices: &[Value], memberships: &[Value]) {
    let who = uctx::who_of(u);
    let mut parts: Vec<String> = Vec::new();
    if !devices.is_empty() {
        parts.push(format!(
            "{} den Zugang",
            plural(devices.len() as f64, "Gerät verliert", "Geräte verlieren")
        ));
    }
    if !memberships.is_empty() {
        parts.push(format!(
            "Zugriff auf {} entfällt",
            plural(memberships.len() as f64, "Vault", "Vaults")
        ));
    }
    let suffix = if parts.is_empty() {
        String::new()
    } else {
        format!(": {}", parts.join(", "))
    };
    let body = el("p")
        .child(el("strong").child(who).build())
        .child(format!(
            " wird gelöscht{suffix}. Notizen und Verlauf in den Vaults bleiben erhalten."
        ))
        .build();
    if !confirm_view("Person löschen", body, "Löschen", true).await {
        return;
    }
    if delete(&format!("users/{}", enc(&u.s("id")))).await.is_err() {
        return;
    }
    uctx::set_open(&u.s("id"), false);
    toast("Person gelöscht", ToastKind::Ok);
    ctx.reload(None).await;
}
