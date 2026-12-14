//! Mitglieder-Tab des Vaults (app.js 3833-3912: `renderMembers`).
//! Auftrag: P-vault-members.

use crate::core::dom;
use crate::core::events::{target_value, Ev, On};
use crate::core::fmt::{fmt_num, plural};
use crate::core::http::{enc, get_quiet, ApiError};
use crate::core::json::{list, J};
use crate::core::task::{spawn, BoxFut};
use crate::core::util::{collate, slugify};
use crate::pages::vault::ctx::VaultCtx;
use crate::pages::vault::load;
use crate::shared::members::{remove_member, set_member};
use crate::state;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::dialog;
use crate::ui::form::{commit_select_opts, role_label, role_select, ROLES, ROLE_HINT};
use crate::ui::page;
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{color_dot, name_with_id, table, th, TableOpts, Th};
use lumen::{el, signal, View};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// `state.me.user.id` wie im JS (`state.me && state.me.user ? .. : null`).
fn current_me_id() -> Option<String> {
    let me = state::me().get_untracked()?;
    let user = me.o("user");
    if user.is_object() {
        Some(user.s("id"))
    } else {
        None
    }
}

/// JS `consequence(m, removing)` (app.js 3847-3852). Gegenüber dem JS wird
/// `m.role`/die Besitzerzahl frisch aus `ctx.info` gelesen, weil die Zeile
/// beim Rollenwechsel nicht neu gezeichnet wird (im JS mutiert `m.role`).
fn consequence(ctx: &VaultCtx, member_id: &str, member_role: &str, removing: bool) -> String {
    let mut out: Vec<String> = Vec::new();
    if current_me_id().as_deref() == Some(member_id) {
        out.push(format!(
            "Deine eigenen Geräte verlieren damit {}",
            if removing {
                "den Zugriff auf diesen Vault."
            } else {
                "Rechte in diesem Vault."
            }
        ));
    }
    let owners = ctx
        .members()
        .iter()
        .filter(|m| m.s("role") == "owner")
        .count();
    if member_role == "owner" && owners == 1 {
        out.push("Danach kann niemand mehr aus Obsidian heraus einladen.".to_string());
    }
    out.join(" ")
}

/// `name || id` als reiner Text (JS entfernt `esc`, Textknoten sind sicher).
fn person_display(v: &Value) -> String {
    let name = v.s("name");
    if name.is_empty() {
        v.s("id")
    } else {
        name
    }
}

/// Refokus wie `refocus(filePane, 'add', filePane.querySelector('h2'))`:
/// Suche und Rückfall nur in der Tab-Region (`#vault-tab-pane`), nicht in
/// `#main`; bei toter Region gar nicht fokussieren (kein Fokus-Diebstahl auf
/// einer neuen Seite).
fn refocus_add(ctx: &VaultCtx) {
    if !ctx.alive.get() {
        return;
    }
    let _ = page::refocus_in("#vault-tab-pane", "add", Some("#vault-tab-pane h2"));
}

/// `renderMembers()` (app.js 3833-3912): Mitgliederliste mit Rollenwechsel,
/// Entfernen, Online-Zählern, „Person hinzufügen“ in `ctx.tab_pane`; nutzt
/// `loadUsers`, `setMember`/`removeMember`, `commitSelect`, `roleSelect`.
pub async fn render_members(ctx: &VaultCtx) {
    if !ctx.alive.get() {
        return;
    }
    if dom::query("#vault-tab-pane .members-page").is_none() {
        ctx.tab_pane.set(|| page::loading_el(None));
    }
    let info_missing = ctx.info.borrow().is_none();
    let info_error_missing = ctx.info_error.borrow().is_none();
    if info_missing && info_error_missing {
        load::load_info(ctx).await;
        if !ctx.alive.get() {
            return;
        }
    }
    if ctx.not_found.get() {
        return;
    }
    let users_missing = ctx.users.borrow().is_none();
    if users_missing {
        let users_result = get_quiet("users").await;
        if !ctx.alive.get() {
            return;
        }
        match users_result {
            Ok(v) => {
                let l = list(&v);
                *ctx.users.borrow_mut() = Some(l.clone());
                state::set_users(l);
            }
            Err(e) => {
                let retry_ctx = ctx.clone();
                ctx.tab_pane.set(move || {
                    let retry_inner = retry_ctx.clone();
                    let retry: Rc<dyn Fn() -> BoxFut<()>> = Rc::new(move || {
                        let c = retry_inner.clone();
                        Box::pin(async move {
                            load::reload(&c).await;
                        })
                    });
                    el("div")
                        .class("page")
                        .child(page::error_el_async(
                            "Personen konnten nicht geladen werden",
                            Some(&e),
                            Some(retry),
                        ))
                        .build()
                });
                return;
            }
        }
    }
    if ctx.current_tab() != "_members" {
        return;
    }
    let info_present = ctx.info.borrow().is_some();
    if !info_present {
        let info_err = ctx.info_error.borrow().clone();
        let retry_ctx = ctx.clone();
        ctx.tab_pane.set(move || {
            let retry_inner = retry_ctx.clone();
            let retry: Rc<dyn Fn() -> BoxFut<()>> = Rc::new(move || {
                let c = retry_inner.clone();
                Box::pin(async move {
                    load::reload(&c).await;
                })
            });
            el("div")
                .class("page")
                .child(page::error_el_async(
                    "Mitglieder konnten nicht geladen werden",
                    info_err.as_ref(),
                    Some(retry),
                ))
                .build()
        });
        return;
    }

    let ms = ctx.members();
    let users = ctx.users.borrow().clone().unwrap_or_default();
    let member_ids: HashSet<String> = ms.iter().map(|m| m.s("id")).collect();
    let me_id = current_me_id();
    let online_snapshot = ctx.online.borrow().clone();
    let mut online_users: HashMap<String, usize> = HashMap::new();
    for o in &online_snapshot {
        *online_users.entry(o.s("user")).or_insert(0) += 1;
    }
    let ms_empty = ms.is_empty();
    let ctx_view = ctx.clone();
    ctx.tab_pane.set(move || {
        members_page(ctx_view, ms, users, member_ids, me_id, online_users)
    });
    if !ctx.alive.get() {
        return;
    }
    if ms_empty {
        let _ = dom::focus("mem-add");
    }
    load::render_head_state(ctx);
}

/// Zugehörige Seite zusammenbauen (läuft im `tab_pane`-Bereich, damit
/// Effekte/Timer der Auswahl mit dem Inhalt sterben).
fn members_page(
    ctx: VaultCtx,
    ms: Vec<Value>,
    users: Vec<Value>,
    member_ids: HashSet<String>,
    me_id: Option<String>,
    online_users: HashMap<String, usize>,
) -> View {
    let mut rows: Vec<View> = Vec::new();
    for m in &ms {
        let id = m.s("id");
        let name = person_display(m);
        let initial_role = m.s("role");
        let service = m.b("service");
        let color = m.so("color");
        let n = online_users.get(&id).copied().unwrap_or(0);

        // Rollenzelle: Dienst nur als Text „Lesen“, sonst die Auswahl.
        let role_cell: View = if service {
            el("td").child(role_label("read")).build()
        } else {
            let options: Vec<(String, String)> = ROLES
                .iter()
                .map(|r| ((*r).to_string(), role_label(r)))
                .collect();
            let sel_id = dom::uid("mem-role");
            let sel_label = format!("Rolle von {name}");
            let commit_ctx = ctx.clone();
            let commit_space = ctx.space.clone();
            let commit_id = id.clone();
            let commit_name = name.clone();
            let commit_me = me_id.clone();
            let sel = commit_select_opts(
                &sel_id,
                options,
                &initial_role,
                &sel_label,
                Some(ROLE_HINT),
                move |role: String, prev: String| -> BoxFut<Result<(), ApiError>> {
                    let ctxc = commit_ctx.clone();
                    let spacec = commit_space.clone();
                    let idc = commit_id.clone();
                    let namec = commit_name.clone();
                    let mec = commit_me.clone();
                    let n_saved = n;
                    Box::pin(async move {
                        let extra = if role != "owner" && prev == "owner" {
                            consequence(&ctxc, &idc, &prev, false)
                        } else if mec.as_deref() == Some(idc.as_str()) && role == "read" {
                            consequence(&ctxc, &idc, &prev, false)
                        } else {
                            String::new()
                        };
                        let cancelled = if extra.is_empty() {
                            false
                        } else {
                            !dialog::confirm(
                                "Rolle ändern",
                                &format!(
                                    "{namec}: {} → {}. {}",
                                    role_label(&prev),
                                    role_label(&role),
                                    extra
                                ),
                                "Ändern",
                                false,
                            )
                            .await
                        };
                        // Nach dem Dialog-Await abbrechen, wenn die Region tot ist.
                        if cancelled || !ctxc.alive.get() {
                            Err(ApiError {
                                status: 0,
                                message: "abgebrochen".to_string(),
                                data: Value::Null,
                            })
                        } else {
                            match set_member(&spacec, &idc, &role, false).await {
                                Err(e) => Err(e),
                                Ok(_) => {
                                    let suffix = if n_saved > 0 {
                                        ". Die Geräte verbinden sich neu."
                                    } else {
                                        ""
                                    };
                                    // Toast ist global wie im JS; danach bei
                                    // toter Region nichts mehr nachziehen.
                                    toast(
                                        &format!(
                                            "{namec}: jetzt „{}“{suffix}",
                                            role_label(&role)
                                        ),
                                        ToastKind::Ok,
                                    );
                                    if !ctxc.alive.get() {
                                        return Ok(());
                                    }
                                    // JS `m.role = role`: Stand in `ctx.info`
                                    // nachziehen, damit Neuzeichnungen stimmen.
                                    let mut slot = ctxc.info.borrow_mut();
                                    if let Some(info) = slot.as_mut() {
                                        if let Some(arr) =
                                            info.get_mut("members").and_then(|v| v.as_array_mut())
                                        {
                                            for entry in arr.iter_mut() {
                                                if entry.is_object()
                                                    && entry.s("id") == idc
                                                {
                                                    entry["role"] =
                                                        Value::String(role.clone());
                                                }
                                            }
                                        }
                                    }
                                    drop(slot);
                                    Ok(())
                                }
                            }
                        }
                    })
                },
            );
            el("td").child(sel).build()
        };

        // Entfernen-Knopf.
        let rm_btn = Btn::new("Entfernen");
        let aria_label = format!("{name} entfernen");
        let rm_click = {
            let btn_src = rm_btn.clone();
            let ctx_src = ctx.clone();
            let space_src = ctx.space.clone();
            let id_src = id.clone();
            let name_src = name.clone();
            let m_src = m.clone();
            move || {
                let btn = btn_src.clone();
                let ctxc = ctx_src.clone();
                let spacec = space_src.clone();
                let idc = id_src.clone();
                let namec = name_src.clone();
                let mc = m_src.clone();
                spawn(async move {
                    let fresh = ctxc
                        .members()
                        .into_iter()
                        .find(|x| x.s("id") == idc);
                    let (cur_role, cur_service) = match &fresh {
                        Some(f) => (f.s("role"), f.b("service")),
                        None => (mc.s("role"), mc.b("service")),
                    };
                    let extra = consequence(&ctxc, &idc, &cur_role, true);
                    let msg = if cur_service {
                        format!("{namec} kann diesen Vault nicht mehr lesen.")
                    } else {
                        format!(
                            "{namec} verliert den Zugriff auf diesen Vault, verbundene Geräte werden getrennt. Lokale Kopien bleiben auf den Geräten.{}",
                            if extra.is_empty() {
                                String::new()
                            } else {
                                format!(" {extra}")
                            }
                        )
                    };
                    let body = el("p").child(msg).build();
                    if dialog::confirm_view(
                        "Zugriff entziehen",
                        body,
                        "Zugriff entziehen",
                        true,
                    )
                    .await
                        && ctxc.alive.get()
                    {
                        btn.busy(None, async {
                            if remove_member(&spacec, &idc).await.is_ok() {
                                toast(
                                    &format!("{namec} hat keinen Zugriff mehr"),
                                    ToastKind::Ok,
                                );
                                if !ctxc.alive.get() {
                                    return;
                                }
                                load::load_info(&ctxc).await;
                                if !ctxc.alive.get() {
                                    return;
                                }
                                render_members(&ctxc).await;
                                if !ctxc.alive.get() {
                                    return;
                                }
                                refocus_add(&ctxc);
                            }
                        })
                        .await;
                    }
                });
            }
        };
        let rm_view = rm_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                aria_label: Some(aria_label),
                ..Default::default()
            },
            rm_click,
        );

        // Erste Zelle: Name/Kennung plus Abzeichen.
        let href = format!(
            "#/{}/{}",
            if service { "services" } else { "users" },
            enc(&id)
        );
        let service_badge = if service {
            Some(
                el("span")
                    .class("badge")
                    .attr("title", "Dienst der Lese-API: nur Lesen, Zugang per Token")
                    .child("Schnittstelle")
                    .build(),
            )
        } else {
            None
        };
        let du_badge = if me_id.as_deref() == Some(id.as_str()) {
            Some(el("span").class("badge").child("du").build())
        } else {
            None
        };
        let online_badge = if n > 0 {
            Some(
                el("span")
                    .class("ok-text small")
                    .attr(
                        "title",
                        plural(n as f64, "Gerät verbunden", "Geräte verbunden"),
                    )
                    .child(format!(
                        " ● {}",
                        plural(n as f64, "Gerät", "Geräte")
                    ))
                    .build(),
            )
        } else {
            None
        };
        let first_cell = el("td")
            .child(
                el("a")
                    .class("plain-link")
                    .attr("href", href)
                    .child(color_dot(color.as_deref(), None))
                    .child(name_with_id(&name, &id))
                    .build(),
            )
            .child_opt(service_badge)
            .child_opt(du_badge)
            .child_opt(online_badge)
            .build();
        rows.push(
            el("tr")
                .attr("data-key", format!("m:{id}"))
                .child(first_cell)
                .child(role_cell)
                .child(el("td").class("actions").child(rm_view).build())
                .build(),
        );
    }

    // Personen ohne Zugriff, nach Namen sortiert.
    let mut candidates: Vec<Value> = users
        .iter()
        .filter(|u| u.is_object() && !member_ids.contains(&u.s("id")))
        .cloned()
        .collect();
    candidates
        .sort_by(|a, b| collate(&person_display(a), &person_display(b)));

    let add_row: View = if !candidates.is_empty() {
        let first_id = candidates
            .first()
            .map(|u| u.s("id"))
            .unwrap_or_default();
        let add_sel_sig = signal(first_id);
        // Manuelles `<select>`, weil `ui::form::select` kein `data-key`
        // setzt (Refokus auf „add“); sonst wie `person_details`.
        let add_options: Vec<View> = candidates
            .iter()
            .map(|u| {
                let cid = u.s("id");
                let cname = u.s("name");
                let disp = if cname.is_empty() {
                    cid.clone()
                } else {
                    cname.clone()
                };
                let suffix = if !cname.is_empty() && slugify(&cname) != cid {
                    format!(" ({cid})")
                } else {
                    String::new()
                };
                el("option")
                    .attr("value", cid)
                    .child(format!("{disp}{suffix}"))
                    .build()
            })
            .collect();
        let add_sel_change = add_sel_sig.clone();
        let add_sel = el("select")
            .class("select")
            .attr("id", "mem-add")
            .attr("data-key", "add")
            .on(Ev::Change, move |e| {
                add_sel_change.set(target_value(e));
            })
            .children(add_options)
            .build();
        let add_role_sig = signal("write".to_string());
        let add_role_id = dom::uid("mem-role-add");
        let add_role = role_select(&add_role_id, add_role_sig.clone(), "Rolle", |_| {});
        let add_btn = Btn::new("Hinzufügen");
        let add_click = {
            let btn_src = add_btn.clone();
            let ctx_src = ctx.clone();
            let space_src = ctx.space.clone();
            let users_src = users.clone();
            let sel_src = add_sel_sig.clone();
            let role_src = add_role_sig.clone();
            move || {
                let btn = btn_src.clone();
                let ctxc = ctx_src.clone();
                let spacec = space_src.clone();
                let usersc = users_src.clone();
                let selc = sel_src.clone();
                let rolec = role_src.clone();
                spawn(async move {
                    let selected = selc.get_untracked();
                    let role = rolec.get_untracked();
                    let who_name = usersc
                        .iter()
                        .find(|u| u.s("id") == selected)
                        .map(|w| person_display(w))
                        .unwrap_or_else(|| selected.clone());
                    btn.busy(None, async {
                        if set_member(&spacec, &selected, &role, false).await.is_ok() {
                            toast(
                                &format!(
                                    "{who_name} hat jetzt Zugriff („{}“)",
                                    role_label(&role)
                                ),
                                ToastKind::Ok,
                            );
                            if !ctxc.alive.get() {
                                return;
                            }
                            load::load_info(&ctxc).await;
                            if !ctxc.alive.get() {
                                return;
                            }
                            render_members(&ctxc).await;
                            if !ctxc.alive.get() {
                                return;
                            }
                            refocus_add(&ctxc);
                        }
                    })
                    .await;
                });
            }
        };
        let add_view = add_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            add_click,
        );
        el("div")
            .class("add-row")
            .child(
                el("label")
                    .class("lbl")
                    .attr("for", "mem-add")
                    .child("Person hinzufügen:")
                    .build(),
            )
            .child(add_sel)
            .child(add_role)
            .child(add_view)
            .build()
    } else {
        let intro = if users.is_empty() {
            "Es gibt noch keine Personen. "
        } else {
            "Alle Personen haben schon Zugriff. "
        };
        el("p")
            .class("dim small")
            .child(intro)
            .child(
                el("a")
                    .attr("href", "#/users")
                    .child("Personen verwalten")
                    .build(),
            )
            .build()
    };

    let online_n = ctx.online.borrow().len();
    let body_view: View = if ms.is_empty() {
        el("p")
            .class("card-body warn-note flat")
            .child("Noch niemand hat Zugriff auf diesen Vault.")
            .build()
    } else {
        table(
            vec![
                th("Person"),
                th("Rolle"),
                Th {
                    text: String::new(),
                    class: Some("actions".to_string()),
                    sr: None,
                },
            ],
            rows,
            TableOpts {
                class: Some("controls".to_string()),
                caption: Some("Mitglieder".to_string()),
                ..Default::default()
            },
        )
    };
    let head = el("div")
        .class("card-head")
        .child(
            el("h2")
                .attr("tabindex", "-1")
                .child(format!("Mitglieder ({})", fmt_num(ms.len() as f64)))
                .build(),
        )
        .child_opt(if online_n > 0 {
            Some(
                el("span")
                    .class("dim small")
                    .child(plural(
                        online_n as f64,
                        "Gerät verbunden",
                        "Geräte verbunden",
                    ))
                    .build(),
            )
        } else {
            None
        })
        .build();
    el("div")
        .class("page")
        .class("members-page")
        .child(
            el("section")
                .class("card")
                .child(head)
                .child(body_view)
                .child(
                    el("div")
                        .class("card-body")
                        .child(add_row)
                        .child(
                            el("p")
                                .class("dim small")
                                .child(ROLE_HINT)
                                .build(),
                        )
                        .build(),
                )
                .build(),
        )
        .build()
}
