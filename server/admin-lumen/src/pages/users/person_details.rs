//! Details einer Person: JS `personDetails` (app.js 1712-1781) – Vaults
//! (Rolle ändern, entfernen, hinzufügen) und Geräte je Vault bzw. ohne Vault.
//! Auftrag: P-users-person_details.
use crate::core::dom;
use crate::core::events::{target_value, Ev, On};
use crate::core::fmt::fmt_num;
use crate::core::http::{enc, ApiError};
use crate::core::json::J;
use crate::core::task::{spawn, BoxFut};
use crate::pages::users::ctx::{self, PersonInfo, UsersCtx, VaultTarget};
use crate::pages::users::devices::{device_list, loose_devices};
use crate::shared::members::{remove_member, set_member};
use crate::state::space_name;
use crate::ui::btn::{busy_click, Btn, BtnOpts, Kind};
use crate::ui::dialog::confirm_view;
use crate::ui::form::{commit_select, role_label, role_select, ROLES, ROLE_HINT};
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{name_with_id, table, th, TableOpts, Th};
use lumen::{el, fragment, signal, text, View};
use serde_json::Value;
use std::collections::HashSet;

/// JS-Truthiness (`s && ...`) für rohe Werte.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// JS `s.name || s.id` als reiner Text.
fn space_display(s: &Value) -> String {
    let name = s.s("name");
    if name.is_empty() {
        s.s("id")
    } else {
        name
    }
}

/// JS `personDetails(u, spaces, reload, { who, isMe, devices, memberships })`
/// (app.js 1712): `<div class="person-grid">` mit Vault- und Geräte-Spalte.
pub fn person_details(ctx: &UsersCtx, u: &Value, info: &PersonInfo) -> View {
    let who = info.who.clone();
    let is_me = info.is_me;
    let devices = info.devices.clone();
    let memberships = info.memberships.clone();
    let spaces = ctx.spaces_snapshot();
    let reload = ctx.reload_fn();
    let uid = u.s("id");
    let online = devices.iter().any(|d| d.b("online"));

    // --- Vaults: Rolle ändern, entfernen, hinzufügen
    let member_ids: HashSet<String> = memberships.iter().map(|s| s.s("id")).collect();

    let vault_rows: Vec<View> = memberships
        .iter()
        .map(|s| {
            let sname = space_display(s);
            let sid = s.s("id");
            let initial_role = s.s("role");
            let options: Vec<(String, String)> = ROLES
                .iter()
                .map(|r| ((*r).to_string(), role_label(r)))
                .collect();
            let label = format!("Rolle in {sname}");

            let commit = {
                let sid = sid.clone();
                let uid = uid.clone();
                let sname = sname.clone();
                let who = who.clone();
                move |role: String, _old: String| -> BoxFut<Result<(), ApiError>> {
                    let sid = sid.clone();
                    let uid = uid.clone();
                    let sname = sname.clone();
                    let who = who.clone();
                    Box::pin(async move {
                        match set_member(&sid, &uid, &role, false).await {
                            Ok(_) => {
                                let suffix = if online {
                                    ". Die Geräte verbinden sich neu."
                                } else {
                                    ""
                                };
                                toast(
                                    &format!(
                                        "{who}: jetzt „{}“ in {sname}{suffix}",
                                        role_label(&role)
                                    ),
                                    ToastKind::Ok,
                                );
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    })
                }
            };
            let sel_id = dom::uid("role");
            let sel = commit_select(&sel_id, options, &initial_role, &label, commit);

            let rm = Btn::new("Entfernen");
            let rm_click = {
                let rm_btn = rm.clone();
                let sid = sid.clone();
                let uid = uid.clone();
                let sname = sname.clone();
                let who = who.clone();
                let reload = reload.clone();
                move || {
                    let rm_btn = rm_btn.clone();
                    let sid = sid.clone();
                    let uid = uid.clone();
                    let sname = sname.clone();
                    let who = who.clone();
                    let reload = reload.clone();
                    spawn(async move {
                        let extra = if is_me {
                            " Deine eigenen Geräte verlieren damit den Zugriff."
                        } else {
                            ""
                        };
                        let msg = format!(
                            "{who} verliert den Zugriff auf „{sname}“, verbundene Geräte werden getrennt. Lokale Kopien bleiben auf den Geräten.{extra}"
                        );
                        let body = el("p").child(msg).build();
                        let ok = confirm_view("Zugriff entziehen", body, "Zugriff entziehen", true)
                            .await;
                        if !ok {
                            return;
                        }
                        rm_btn
                            .busy(
                                None,
                                async {
                                    if remove_member(&sid, &uid).await.is_ok() {
                                        toast(
                                            &format!("{who} aus „{sname}“ entfernt"),
                                            ToastKind::Ok,
                                        );
                                        reload(Some(ctx::add_key(&uid))).await;
                                    }
                                },
                            )
                            .await;
                    });
                }
            };
            let rm_view = rm.view_opts(
                Kind::Tonal,
                BtnOpts {
                    small: true,
                    aria_label: Some(format!("{who} aus {sname} entfernen")),
                    ..Default::default()
                },
                rm_click,
            );

            el("tr")
                .child(
                    el("td")
                        .child(
                            el("a")
                                .class("row-link")
                                .attr("href", format!("#/vault/{}", enc(&sid)))
                                .child(name_with_id(&sname, &sid))
                                .build(),
                        )
                        .build(),
                )
                .child(el("td").child(sel).build())
                .child(el("td").class("actions").child(rm_view).build())
                .build()
        })
        .collect();

    let candidates: Vec<Value> = spaces
        .iter()
        .filter(|s| js_truthy(s) && !member_ids.contains(&s.s("id")))
        .cloned()
        .collect();

    let add_row: View = if !candidates.is_empty() {
        let first_id = candidates
            .first()
            .map(|s| s.s("id"))
            .unwrap_or_default();
        let add_sel_sig = signal(first_id);
        let add_sel_change = add_sel_sig.clone();
        let add_options: Vec<View> = candidates
            .iter()
            .map(|s| {
                let id = s.s("id");
                let label = space_display(s);
                el("option").attr("value", id).child(label).build()
            })
            .collect();
        let add_sel = el("select")
            .class("select")
            .attr("aria-label", "Vault")
            .attr("data-key", ctx::add_key(&uid))
            .on(Ev::Change, move |e| {
                add_sel_change.set(target_value(e));
            })
            .children(add_options)
            .build();

        let add_role_sig = signal("write".to_string());
        let add_role_id = dom::uid("add-role");
        let add_role = role_select(&add_role_id, add_role_sig.clone(), "Rolle im neuen Vault", |_| {});

        let add_btn = Btn::new("Hinzufügen");
        let add_click = {
            let uid = uid.clone();
            let who = who.clone();
            let spaces = spaces.clone();
            let reload = reload.clone();
            busy_click(&add_btn, None, move || {
                let uid = uid.clone();
                let who = who.clone();
                let spaces = spaces.clone();
                let reload = reload.clone();
                let add_sel_sig = add_sel_sig.clone();
                let add_role_sig = add_role_sig.clone();
                Box::pin(async move {
                    let space_id = add_sel_sig.get_untracked();
                    let role = add_role_sig.get_untracked();
                    if set_member(&space_id, &uid, &role, false).await.is_err() {
                        return;
                    }
                    let sname = space_name(&space_id, Some(&spaces));
                    toast(
                        &format!("{who} hat jetzt Zugriff auf „{sname}“"),
                        ToastKind::Ok,
                    );
                    reload(Some(ctx::add_key(&uid))).await;
                }) as BoxFut<()>
            })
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
            .child(el("label").class("lbl").child("Zugriff geben:").build())
            .child(add_sel)
            .child(add_role)
            .child(add_view)
            .build()
    } else if !spaces.is_empty() {
        el("p")
            .class("dim")
            .class("small")
            .child("Hat Zugriff auf alle Vaults.")
            .build()
    } else {
        el("p")
            .class("dim")
            .class("small")
            .child(fragment(vec![
                text("Es gibt noch keinen Vault – unter "),
                el("a").attr("href", "#/vaults").child("Vaults").build(),
                text(" anlegen."),
            ]))
            .build()
    };

    let vaults_section = el("section")
        .class("person-section")
        .attr("aria-label", format!("Vaults von {who}"))
        .child(
            el("h3")
                .child(format!("Vaults ({})", fmt_num(memberships.len() as f64)))
                .build(),
        )
        .child(if !memberships.is_empty() {
            table(
                vec![
                    th("Vault"),
                    th("Rolle"),
                    Th {
                        text: String::new(),
                        class: Some("actions".to_string()),
                        sr: None,
                    },
                ],
                vault_rows,
                TableOpts {
                    class: Some("controls".to_string()),
                    cols: vec![
                        "c-name".to_string(),
                        "c-role".to_string(),
                        "c-act".to_string(),
                    ],
                    ..Default::default()
                },
            )
        } else {
            el("p")
                .class("warn-note")
                .child("Noch kein Vault-Zugriff. Ohne Vault sieht die Person nach dem Verbinden keine Dateien.")
                .build()
        })
        .child(add_row)
        .child_opt(if !memberships.is_empty() {
            Some(
                el("p")
                    .class("dim")
                    .class("small")
                    .child(ROLE_HINT)
                    .build(),
            )
        } else {
            None
        })
        .build();

    // --- Geräte je Vault (gestapelte Zeilen, keine Querscroll-Tabelle)
    let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
    for s in &memberships {
        let id = s.s("id");
        if !groups.iter().any(|(gid, _)| gid == &id) {
            groups.push((id, Vec::new()));
        }
    }
    let mut loose: Vec<Value> = Vec::new();
    for d in &devices {
        if !d.b("space") {
            loose.push(d.clone());
            continue;
        }
        let space_id = d.s("space");
        if !groups.iter().any(|(gid, _)| gid == &space_id) {
            groups.push((space_id.clone(), Vec::new()));
        }
        if let Some((_, list)) = groups.iter_mut().find(|(gid, _)| gid == &space_id) {
            list.push(d.clone());
        }
    }
    let targets: Vec<VaultTarget> = memberships
        .iter()
        .map(|s| VaultTarget {
            id: s.s("id"),
            name: space_display(s),
        })
        .collect();

    let mut blocks: Vec<View> = Vec::new();
    for (id, list) in groups {
        if list.is_empty() {
            continue;
        }
        let no_access = !member_ids.contains(&id);
        let head = el("h4")
            .child(
                el("a")
                    .class("plain-link")
                    .attr("href", format!("#/vault/{}/_devices", enc(&id)))
                    .child(space_name(&id, Some(&spaces)))
                    .build(),
            )
            .child_opt(if no_access {
                Some(
                    el("span")
                        .class("warn-text")
                        .class("small")
                        .child(" · kein Zugriff mehr")
                        .build(),
                )
            } else {
                None
            })
            .build();
        blocks.push(
            el("div")
                .class("device-group")
                .child(head)
                .child(device_list(&list, u, reload.clone(), None))
                .build(),
        );
    }
    if !loose.is_empty() {
        blocks.push(loose_devices(&loose, u, reload.clone(), targets));
    }

    let dev_section = el("section")
        .class("person-section")
        .attr("aria-label", format!("Geräte von {who}"))
        .child(
            el("h3")
                .child(format!("Geräte ({})", fmt_num(devices.len() as f64)))
                .build(),
        )
        .child(if !blocks.is_empty() {
            fragment(blocks)
        } else {
            el("p")
                .class("dim")
                .class("small")
                .child("Noch kein Gerät verbunden – mit „Gerät einladen“ einen Code erzeugen.")
                .build()
        })
        .build();

    el("div")
        .class("person-grid")
        .child(vaults_section)
        .child(dev_section)
        .build()
}
