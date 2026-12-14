//! Geräte-Tab des Vaults, nach Person gruppiert (app.js 3915-3962:
//! `renderDevices`). Auftrag: P-vault-devices.

use super::load;
use crate::core::dom;
use crate::core::fmt::fmt_num;
use crate::core::http::{enc, get_quiet};
use crate::core::json::{list, J};
use crate::core::task::{spawn, BoxFut};
use crate::core::util::collate;
use crate::pages::users::ctx::{Reload, VaultTarget};
use crate::pages::users::devices::{device_list, loose_devices};
use crate::pages::users::invite_dialog::{invite_dialog, InviteOpts};
use crate::pages::vault::ctx::VaultCtx;
use crate::state;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::page::{error_el_async, loading_el, refocus_in};
use crate::ui::widgets::color_dot;
use lumen::{el, fragment, View};
use serde_json::Value;
use std::collections::HashSet;
use std::rc::Rc;

/// Retry für `error_el_async`: `load::reload` asynchron ausführen,
/// Knopf bleibt bis zum Abschluss gesperrt (JS `busy(btn, retry)`).
fn reload_retry(ctx: &VaultCtx) -> Rc<dyn Fn() -> BoxFut<()>> {
    let c = ctx.clone();
    Rc::new(move || {
        let c = c.clone();
        Box::pin(async move {
            load::reload(&c).await;
        })
    })
}

/// Geräte einer Person (`Array.isArray(u.devices) ? u.devices : []`).
fn devices_of(u: &Value) -> Vec<Value> {
    u.a("devices")
}

/// Anzeigename (`u.name || u.id`), esc ist Identität (Textknoten).
fn display_name(u: &Value) -> String {
    let name = u.s("name");
    if name.is_empty() {
        u.s("id")
    } else {
        name
    }
}

/// Kennung der angemeldeten Person (`state.me.user.id`), sonst `None`.
fn me_id() -> Option<String> {
    state::me().get_untracked().and_then(|m| {
        let user = m.o("user");
        if user.is_null() {
            None
        } else {
            Some(user.s("id"))
        }
    })
}

/// `renderDevices()` (app.js 3915-3962): Geräte der Mitglieder, Geräte ohne
/// Vault („Noch keinem Vault zugeordnet“), „Gerät einladen“ in `ctx.tab_pane`;
/// nutzt `deviceList`/`looseDevices`/`inviteDialog` aus `pages::users`.
pub async fn render_devices(ctx: &VaultCtx) {
    if dom::query("#vault-tab-pane .devices-page").is_none() {
        ctx.tab_pane.set(|| loading_el(None));
    }
    let needs_info = {
        ctx.info.borrow().is_none() && ctx.info_error.borrow().is_none()
    };
    if needs_info {
        load::load_info(ctx).await;
        if !ctx.alive.get() {
            return;
        }
        if ctx.not_found.get() {
            return;
        }
    }
    let users_missing = ctx.users.borrow().is_none();
    if users_missing {
        let res = get_quiet("users").await;
        if !ctx.alive.get() {
            return;
        }
        match res {
            Ok(v) => {
                let l = list(&v);
                *ctx.users.borrow_mut() = Some(l.clone());
                state::set_users(l);
            }
            Err(e) => {
                let retry = reload_retry(ctx);
                ctx.tab_pane.set(move || {
                    el("div")
                        .class("page")
                        .child(error_el_async(
                            "Geräte konnten nicht geladen werden",
                            Some(&e),
                            Some(retry),
                        ))
                        .build()
                });
                return;
            }
        }
    }
    if ctx.current_tab() != "_devices" {
        return;
    }
    let info_opt = ctx.info.borrow().clone();
    if info_opt.is_none() {
        let info_error = ctx.info_error.borrow().clone();
        let retry = reload_retry(ctx);
        ctx.tab_pane.set(move || {
            el("div")
                .class("page")
                .child(error_el_async(
                    "Geräte konnten nicht geladen werden",
                    info_error.as_ref(),
                    Some(retry),
                ))
                .build()
        });
        return;
    }
    let info = info_opt.unwrap_or(Value::Null);

    let users = ctx.users.borrow().clone().unwrap_or_default();
    let ms = ctx.members();
    let member_ids: HashSet<String> = ms.iter().map(|m| m.s("id")).collect();
    let me_id = me_id();
    let vault_name = {
        let n = info.s("name");
        if n.is_empty() {
            ctx.space.clone()
        } else {
            n
        }
    };

    // JS-`reload(key)`: Personen neu laden, Info neu laden, Tab neu zeichnen,
    // dann Fokus auf `data-key` bzw. fallback auf die Überschrift.
    let reload_ctx = ctx.clone();
    let reload: Reload = Rc::new(move |key: Option<String>| -> BoxFut<()> {
        let c = reload_ctx.clone();
        Box::pin(async move {
            let res = get_quiet("users").await;
            if !c.alive.get() {
                return;
            }
            match res {
                Ok(v) => {
                    let l = list(&v);
                    *c.users.borrow_mut() = Some(l.clone());
                    state::set_users(l);
                }
                // JS: `ctx.users = await loadUsers()` bricht bei Fehler ab.
                Err(_) => return,
            }
            load::load_info(&c).await;
            if !c.alive.get() || c.not_found.get() {
                return;
            }
            render_devices(&c).await;
            if !c.alive.get() || c.not_found.get() {
                return;
            }
            let key = key.unwrap_or_default();
            let _ = refocus_in(
                "#vault-tab-pane",
                &key,
                Some("#vault-tab-pane h2"),
            );
        })
    });

    let space = ctx.space.clone();
    let mut here: Vec<Value> = users
        .into_iter()
        .filter(|u| {
            let id = u.s("id");
            member_ids.contains(&id)
                || devices_of(u)
                    .iter()
                    .any(|d| d.s("space") == space)
        })
        .collect();
    here.sort_by(|a, b| collate(&display_name(a), &display_name(b)));

    ctx.tab_pane.set(move || {
        devices_page(
            space,
            vault_name,
            here,
            member_ids,
            me_id,
            reload,
        )
    });

    load::render_head_state(ctx);
}

/// Zugehörige Seite zusammenbauen (läuft im `tab_pane`-Bereich, damit
/// Effekte/Timer der Gerätelisten mit dem Inhalt sterben).
fn devices_page(
    space: String,
    vault_name: String,
    here: Vec<Value>,
    member_ids: HashSet<String>,
    me_id: Option<String>,
    reload: Reload,
) -> View {
    let mut total: f64 = 0.0;
    let mut groups: Vec<View> = Vec::new();
    for u in &here {
        let id = u.s("id");
        let list_for_space: Vec<Value> = devices_of(u)
            .into_iter()
            .filter(|d| d.s("space") == space)
            .collect();
        total += list_for_space.len() as f64;
        let member = member_ids.contains(&id);
        let name = display_name(u);

        let color = u.so("color");
        let mut head_children: Vec<View> = Vec::new();
        head_children.push(
            el("a")
                .class("plain-link")
                .attr("href", format!("#/users/{}", enc(&id)))
                .child(color_dot(color.as_deref(), None))
                .child(el("strong").child(name.clone()).build())
                .build(),
        );
        if me_id.as_deref() == Some(id.as_str()) {
            head_children.push(el("span").class("badge").child("du").build());
        }
        if !member {
            head_children.push(
                el("span")
                    .class("warn-text")
                    .class("small")
                    .child("kein Zugriff mehr")
                    .build(),
            );
        }
        if member {
            let btn = Btn::new("Gerät einladen");
            let btn_click = btn.clone();
            let u_clone = u.clone();
            let reload_clone = reload.clone();
            let space_clone = space.clone();
            let invite_view = btn.view_opts(
                Kind::Tonal,
                BtnOpts {
                    small: true,
                    aria_label: Some(format!("Gerät für {name} einladen")),
                    attrs: vec![("data-key".to_string(), format!("inv:{id}"))],
                    ..BtnOpts::default()
                },
                move || {
                    let b = btn_click.clone();
                    let u_inner = u_clone.clone();
                    let r_inner = reload_clone.clone();
                    let sp_inner = space_clone.clone();
                    spawn(async move {
                        b.busy(None, async move {
                            let spaces_empty: Vec<Value> = Vec::new();
                            invite_dialog(
                                &u_inner,
                                &spaces_empty,
                                r_inner,
                                InviteOpts {
                                    space: Some(sp_inner),
                                },
                            )
                            .await;
                        })
                        .await;
                    });
                },
            );
            head_children.push(invite_view);
        }
        let head = el("div")
            .class("device-group-head")
            .children(head_children)
            .build();
        let body: View = if !list_for_space.is_empty() {
            device_list(&list_for_space, u, reload.clone(), None)
        } else {
            el("p")
                .class("dim")
                .class("small")
                .child("Noch kein Gerät in diesem Vault.")
                .build()
        };
        groups.push(
            el("div")
                .class("device-group")
                .child(head)
                .child(body)
                .build(),
        );
    }

    let loose: Vec<Value> = here
        .iter()
        .filter(|u| {
            let id = u.s("id");
            member_ids.contains(&id)
                && devices_of(u)
                    .iter()
                    .any(|d| d.s("space").is_empty())
        })
        .cloned()
        .collect();

    let loose_views: Vec<View> = loose
        .iter()
        .map(|u| {
            let loose_list: Vec<Value> = devices_of(u)
                .into_iter()
                .filter(|d| d.s("space").is_empty())
                .collect();
            let mut parts: Vec<View> = Vec::new();
            if loose.len() > 1 {
                parts.push(
                    el("p")
                        .class("small")
                        .child(
                            el("strong")
                                .child(display_name(u))
                                .build(),
                        )
                        .build(),
                );
            }
            parts.push(loose_devices(
                &loose_list,
                u,
                reload.clone(),
                vec![VaultTarget {
                    id: space.clone(),
                    name: vault_name.clone(),
                }],
            ));
            fragment(parts)
        })
        .collect();

    let body_content: View = if !groups.is_empty() {
        fragment(groups)
    } else {
        el("p")
            .class("warn-note")
            .child("Noch niemand hat Zugriff auf diesen Vault. ")
            .child(
                el("a")
                    .attr(
                        "href",
                        format!("#/vault/{}/_members", enc(&space)),
                    )
                    .child("Mitglieder hinzufügen")
                    .build(),
            )
            .build()
    };

    let first_section = el("section")
        .class("card")
        .child(
            el("div")
                .class("card-head")
                .child(
                    el("h2")
                        .attr("tabindex", "-1")
                        .child(format!("Geräte ({})", fmt_num(total)))
                        .build(),
                )
                .build(),
        )
        .child(
            el("div")
                .class("card-body")
                .child(
                    el("p")
                        .class("dim")
                        .class("small")
                        .child(format!(
                            "Jedes Gerät hier gilt nur für „{vault_name}“. Läuft auf einem Rechner noch ein zweiter Vault, steht er dort als eigenes Gerät."
                        ))
                        .build(),
                )
                .child(body_content)
                .build(),
        )
        .build();

    let second_section: Option<View> = if loose_views.is_empty() {
        None
    } else {
        Some(
            el("section")
                .class("card")
                .child(
                    el("div")
                        .class("card-body")
                        .children(loose_views)
                        .build(),
                )
                .build(),
        )
    };

    let mut page_el = el("div").class("page").class("devices-page");
    page_el = page_el.child(first_section);
    if let Some(s) = second_section {
        page_el = page_el.child(s);
    }
    page_el.build()
}
