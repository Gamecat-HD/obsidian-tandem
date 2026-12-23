//! Details einer Person: JS `personDetails` (app.js 1712-1781) – Vaults
//! (Rolle ändern, entfernen, hinzufügen) und Geräte je Vault bzw. ohne Vault.
//! Auftrag: P-users-person_details.
use crate::core::dom;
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
use lumivy::{fragment, signal, view, View};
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
                        let body = view! { <p>{msg}</p> };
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

            view! {
                <tr>
                    <td>
                        <a class="row-link" href={format!("#/vault/{}", enc(&sid))}>
                            {name_with_id(&sname, &sid)}
                        </a>
                    </td>
                    <td>{sel}</td>
                    <td class="actions">{rm_view}</td>
                </tr>
            }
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
        let add_options: Vec<View> = candidates
            .iter()
            .map(|s| {
                let id = s.s("id");
                let label = space_display(s);
                view! { <option value={id}>{label}</option> }
            })
            .collect();
        let add_sel = view! {
            <select
                class="select"
                aria-label="Vault"
                data-key={ctx::add_key(&uid)}
                on:change={move |v: String| add_sel_sig.set(v)}
            >{add_options}</select>
        };

        let add_role_sig = signal("write".to_string());
        let add_role_id = dom::uid("add-role");
        let add_role = role_select(&add_role_id, add_role_sig, "Rolle im neuen Vault", |_| {});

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
        view! {
            <div class="add-row">
                <label class="lbl">"Zugriff geben:"</label>
                {add_sel}
                {add_role}
                {add_view}
            </div>
        }
    } else if !spaces.is_empty() {
        view! { <p class="dim small">"Hat Zugriff auf alle Vaults."</p> }
    } else {
        view! {
            <p class="dim small">
                "Es gibt noch keinen Vault – unter "
                <a href="#/vaults">"Vaults"</a>
                " anlegen."
            </p>
        }
    };

    let vaults_body: View = if !memberships.is_empty() {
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
        view! {
            <p class="warn-note">"Noch kein Vault-Zugriff. Ohne Vault sieht die Person nach dem Verbinden keine Dateien."</p>
        }
    };
    let role_hint: Option<View> = if !memberships.is_empty() {
        Some(view! { <p class="dim small">{ROLE_HINT}</p> })
    } else {
        None
    };
    let vaults_section = view! {
        <section class="person-section" aria-label={format!("Vaults von {who}")}>
            <h3>{format!("Vaults ({})", fmt_num(memberships.len() as f64))}</h3>
            {vaults_body}
            {add_row}
            {role_hint}
        </section>
    };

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
        let no_access_note = if no_access {
            Some(view! { <span class="warn-text small">" · kein Zugriff mehr"</span> })
        } else {
            None
        };
        let head = view! {
            <h4>
                <a class="plain-link" href={format!("#/vault/{}/_devices", enc(&id))}>
                    {space_name(&id, Some(&spaces))}
                </a>
                {no_access_note}
            </h4>
        };
        blocks.push(view! {
            <div class="device-group">
                {head}
                {device_list(&list, u, reload.clone(), None)}
            </div>
        });
    }
    if !loose.is_empty() {
        blocks.push(loose_devices(&loose, u, reload.clone(), targets));
    }

    let dev_body: View = if !blocks.is_empty() {
        fragment(blocks)
    } else {
        view! { <p class="dim small">"Noch kein Gerät verbunden – mit „Gerät einladen“ einen Code erzeugen."</p> }
    };
    let dev_section = view! {
        <section class="person-section" aria-label={format!("Geräte von {who}")}>
            <h3>{format!("Geräte ({})", fmt_num(devices.len() as f64))}</h3>
            {dev_body}
        </section>
    };

    view! {
        <div class="person-grid">
            {vaults_section}
            {dev_section}
        </div>
    }
}
