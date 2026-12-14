//! Vault-Aktionen (app.js 1483-1521): `vaultMenu`, `renameVault`,
//! `deleteVault`. Wird auch von der Vault-Detailansicht genutzt
//! (Menü im Vault-Kopf), daher alles `pub`.
//! Auftrag: P-vaults-actions.
use crate::core::fmt::{fmt_bytes, fmt_num, plural};
use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::core::task::{spawn, BoxFut};
use crate::pages::vaults::ctx::{
    is_plain, space_id, space_label, space_members, AfterCb, ChangeCb, MenuActions,
};
use crate::router::navigate;
use crate::shared::files::export_vault;
use crate::ui::btn::{button, Kind};
use crate::ui::dialog::{prompt, typed_confirm, PromptOpts};
use crate::ui::menu::MenuItem;
use crate::ui::toast::{toast, ToastKind};
use lumen::{el, fragment, View};
use serde_json::{json, Value};
use std::rc::Rc;

/// `vaultMenu(s, { onChange, onDelete })` -> Menüeinträge.
pub fn vault_menu(s: Value, actions: MenuActions) -> Vec<MenuItem> {
    let plain = is_plain(&s);
    let id = space_id(&s);
    let on_change = actions.on_change;
    let on_delete = actions.on_delete;
    let mut items: Vec<MenuItem> = Vec::new();
    // Umbenennen …
    {
        let s_r = s.clone();
        let cb_r = on_change.clone();
        items.push(MenuItem::new("Umbenennen …", move || {
            let s_c = s_r.clone();
            let cb_c = cb_r.clone();
            spawn(async move {
                rename_vault(s_c, cb_c).await;
            });
        }));
    }
    if plain {
        let id_e = id.clone();
        items.push(MenuItem::new("Exportieren (.tar)", move || {
            let id_c = id_e.clone();
            spawn(async move {
                export_vault(&id_c, None).await;
            });
        }));
        let url = format!("#/vault/{}/_backups", enc(&id));
        items.push(MenuItem::new(
            "Aus Sicherung wiederherstellen …",
            move || {
                navigate(&url);
            },
        ));
    }
    items.push(MenuItem::sep());
    // Vault löschen … (Fallback wie JS: onDelete || (() => onChange && onChange(null)))
    {
        let after: Option<AfterCb> = match on_delete {
            Some(cb) => Some(cb),
            None => on_change.clone().map(|cb| {
                Rc::new(move || -> BoxFut<()> {
                    let cb = cb.clone();
                    Box::pin(async move {
                        cb(None).await;
                    })
                }) as AfterCb
            }),
        };
        let s_d = s.clone();
        items.push(
            MenuItem::new("Vault löschen …", move || {
                let s_c = s_d.clone();
                let after_c = after.clone();
                spawn(async move {
                    delete_vault(s_c, after_c).await;
                });
            })
            .danger(),
        );
    }
    items
}

/// `renameVault(s, onChange)`; `on_change` bekommt danach `Some(id)`.
pub async fn rename_vault(s: Value, on_change: Option<ChangeCb>) {
    let id = space_id(&s);
    let old_name = s.s("name");
    let sub_id = id.clone();
    let sub_old = old_name.clone();
    let opts = PromptOpts {
        label: "Name".to_string(),
        value: old_name.clone(),
        ok_label: Some("Speichern".to_string()),
        hint: Some(format!(
            "Die Kennung „{id}“ bleibt, verbundene Geräte merken nichts."
        )),
        submit: Some(Rc::new(move |v: String| -> BoxFut<Result<(), String>> {
            let sub_id = sub_id.clone();
            let sub_old = sub_old.clone();
            Box::pin(async move {
                if v != sub_old {
                    match api(
                        &format!("spaces/{}", enc(&sub_id)),
                        Opts {
                            method: Method::Patch,
                            body: Some(json!({ "name": v })),
                            quiet: true,
                            ..Default::default()
                        },
                    )
                    .await
                    {
                        Ok(_) => Ok(()),
                        Err(err) => Err(err.message),
                    }
                } else {
                    Ok(())
                }
            })
        })),
        ..Default::default()
    };
    let name = prompt("Vault umbenennen", opts).await;
    let Some(name) = name else {
        return;
    };
    if name == old_name {
        return;
    }
    // Lokale s.name-Mutation aus JS ist im Rust-Modell überflüssig:
    // onChange lädt neu (Liste per ctx.reload, Detail per loadInfo).
    toast("Umbenannt", ToastKind::Ok);
    if let Some(cb) = on_change {
        cb(Some(id)).await;
    }
}

/// `deleteVault(s, after)`; `after` läuft nach erfolgreichem Löschen.
pub async fn delete_vault(s: Value, after: Option<AfterCb>) {
    let id = space_id(&s);
    let label = space_label(&s);
    let st = s.o("stats");
    let members = space_members(&s);
    let mut facts: Vec<View> = Vec::new();
    let docs = st.f("docs");
    if docs > 0.0 {
        facts.push(el("dt").child("Dateien").build());
        facts.push(el("dd").child(fmt_num(docs)).build());
    }
    let blobs = st.f("blobs");
    if blobs > 0.0 {
        facts.push(el("dt").child("Anhänge").build());
        facts.push(
            el("dd")
                .child(format!("{} · {}", fmt_num(blobs), fmt_bytes(st.f("blobBytes"))))
                .build(),
        );
    }
    if !members.is_empty() {
        let names: Vec<String> = members
            .iter()
            .map(|m| {
                let name = m.s("name");
                if name.is_empty() {
                    m.s("id")
                } else {
                    name
                }
            })
            .collect();
        facts.push(el("dt").child("Mitglieder").build());
        facts.push(el("dd").child(names.join(", ")).build());
    }
    let online = s.f("online");
    if online > 0.0 {
        facts.push(el("dt").child("Verbunden").build());
        facts.push(
            el("dd")
                .child(plural(
                    online,
                    "Gerät wird getrennt",
                    "Geräte werden getrennt",
                ))
                .build(),
        );
    }
    let export_id = id.clone();
    let export_btn = button("Vorher exportieren (.tar)", Kind::Text, move || {
        let eid = export_id.clone();
        spawn(async move {
            export_vault(&eid, None).await;
        });
    });
    let mut parts: Vec<View> = Vec::new();
    parts.push(
        el("p")
            .child(el("strong").child(label).build())
            .child(" wird mit allen Notizen, dem gesamten Verlauf und den Geräte-Zugängen dieses Vaults vom Server gelöscht. Ältere Sicherungen behalten ihren Stand, die Anhänge bleiben dafür erhalten.")
            .build(),
    );
    if !facts.is_empty() {
        parts.push(el("dl").class("kv compact").children(facts).build());
    }
    parts.push(el("p").child(export_btn).build());
    let body = fragment(parts);
    let ok = typed_confirm("Vault löschen", body, &id, "Endgültig löschen").await;
    if !ok {
        return;
    }
    if api(
        &format!("spaces/{}", enc(&id)),
        Opts {
            method: Method::Delete,
            body: Some(json!({ "confirm": id })),
            ..Default::default()
        },
    )
    .await
    .is_err()
    {
        return;
    }
    toast("Vault gelöscht", ToastKind::Ok);
    if let Some(cb) = after {
        cb().await;
    }
}
