//! Dialog "Neuer Vault" (app.js 1523-1556, `newVaultDialog`).
//! Auftrag: P-vaults-new_vault.
use crate::core::dom;
use crate::core::events::{target_checked, Ev, On};
use crate::core::http::{api, Method, Opts};
use crate::core::json::J;
use crate::core::task::BoxFut;
use crate::core::util::slugify;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use lumen::{el, fragment, signal};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

const ID_HINT: &str = "a–z, 0–9, _ und -; wird in Obsidian als „Space“ eingetragen und lässt sich später nicht ändern.";
const E2EE_HINT: &str = "Die Inhalte werden auf den Geräten verschlüsselt. Der Server und diese Oberfläche können Dateien dann weder lesen, durchsuchen, exportieren noch bearbeiten; die Lese-API (Lernplattform) steht für diesen Vault nicht zur Verfügung. Die Passphrase legt der Besitzer beim ersten Verbinden in Obsidian fest. Lässt sich nur beim Anlegen wählen.";
const ERR_NAME: &str = "Name fehlt.";
const ERR_ID: &str = "Kennung: nur a–z, 0–9, _ und -.";

/// Gibt die Kennung des angelegten Vaults zurück (`Some(id)`), Abbruch `None`.
pub async fn new_vault_dialog(existing: Vec<Value>) -> Option<String> {
    let name = signal(String::new());
    let id = signal(String::new());
    let err = signal(String::new());
    let e2ee = signal(false);
    // JS `idTouched`: Kennung vom Nutzer berührt?
    let id_touched = Rc::new(Cell::new(false));

    // Name: solange die Kennung unberührt ist, den Slug nachziehen.
    let name_input = el("input")
        .class("input")
        .attr("id", "nv-name")
        .attr("autocomplete", "off")
        .attr("placeholder", "z. B. Projekt Y")
        .bound_attr("value", name.clone())
        .oninput({
            let name = name.clone();
            let id = id.clone();
            let err = err.clone();
            let id_touched = id_touched.clone();
            move |v: String| {
                if !id_touched.get() {
                    id.set(slugify(&v));
                }
                name.set(v);
                err.set(String::new());
            }
        })
        .build();

    // Kennung: Berührung merken (leer = wieder unberührt), Fehler leeren.
    let id_input = el("input")
        .class("input")
        .class("mono")
        .attr("id", "nv-id")
        .attr("autocomplete", "off")
        .attr("spellcheck", "false")
        .attr("placeholder", "z. B. projekt-y")
        .attr("aria-describedby", "nv-id-hint nv-err")
        .bound_attr("value", id.clone())
        .oninput({
            let id = id.clone();
            let err = err.clone();
            let id_touched = id_touched.clone();
            move |v: String| {
                id_touched.set(!v.is_empty());
                id.set(v);
                err.set(String::new());
            }
        })
        .build();

    let e2ee_input = el("input")
        .attr("type", "checkbox")
        .attr("id", "nv-e2ee")
        .attr("aria-describedby", "nv-e2ee-hint")
        .bound_bool_attr("checked", e2ee.clone())
        .on(Ev::Change, {
            let e2ee = e2ee.clone();
            move |e| e2ee.set(target_checked(e))
        })
        .build();

    let anlegen = DialogButton::new("Anlegen", None, Kind::Filled).on_click({
        let name = name.clone();
        let id = id.clone();
        let err = err.clone();
        let e2ee = e2ee.clone();
        move |ctl: DialogCtl| {
            let name = name.clone();
            let id = id.clone();
            let err = err.clone();
            let e2ee = e2ee.clone();
            let existing = existing.clone();
            let fut: BoxFut<()> = Box::pin(async move {
                let i = id.get_untracked().trim().to_string();
                let n = name.get_untracked().trim().to_string();
                if n.is_empty() {
                    err.set(ERR_NAME.to_string());
                    dom::focus("nv-name");
                    return;
                }
                if !valid_id(&i) {
                    err.set(ERR_ID.to_string());
                    dom::focus("nv-id");
                    return;
                }
                if let Some(dup) = existing.iter().find(|s| s.s("id") == i) {
                    let label = {
                        let dup_name = dup.s("name");
                        if dup_name.is_empty() {
                            dup.s("id")
                        } else {
                            dup_name
                        }
                    };
                    err.set(format!(
                        "Die Kennung „{i}“ ist schon vergeben (Vault „{label}“)."
                    ));
                    dom::focus("nv-id");
                    return;
                }
                let mut body = json!({ "id": i.clone(), "name": n });
                if e2ee.get_untracked() {
                    if let Some(map) = body.as_object_mut() {
                        map.insert("e2ee".to_string(), Value::Bool(true));
                    }
                }
                let opts = Opts {
                    method: Method::Post,
                    body: Some(body),
                    quiet: true,
                    ..Opts::default()
                };
                match api("spaces", opts).await {
                    Ok(_) => ctl.close(Some(i)),
                    Err(ex) => {
                        if ex.status == 409 {
                            err.set(format!("Die Kennung „{i}“ ist schon vergeben."));
                        } else {
                            err.set(ex.message);
                        }
                    }
                }
            });
            fut
        }
    });

    let body = fragment(vec![
        el("div")
            .class("field")
            .child(el("label").attr("for", "nv-name").child("Name").build())
            .child(name_input)
            .build(),
        el("div")
            .class("field")
            .child(el("label").attr("for", "nv-id").child("Kennung").build())
            .child(id_input)
            .child(
                el("span")
                    .class("hint")
                    .attr("id", "nv-id-hint")
                    .child(ID_HINT)
                    .build(),
            )
            .build(),
        el("div")
            .class("field")
            .class("check")
            .child(
                el("div")
                    .class("field")
                    .class("row")
                    .child(e2ee_input)
                    .child(
                        el("label")
                            .attr("for", "nv-e2ee")
                            .child("Ende-zu-Ende-verschlüsselt")
                            .build(),
                    )
                    .build(),
            )
            .child(
                el("span")
                    .class("hint")
                    .attr("id", "nv-e2ee-hint")
                    .child(E2EE_HINT)
                    .build(),
            )
            .build(),
        el("div")
            .class("form-error")
            .attr("id", "nv-err")
            .attr("role", "alert")
            .child(err.clone())
            .build(),
    ]);

    let spec = DialogSpec {
        title: "Neuer Vault".to_string(),
        body,
        buttons: vec![
            DialogButton::new("Abbrechen", None, Kind::Tonal),
            anlegen,
        ],
        wide: false,
        cancel_value: None,
        lock: None,
        described_by: None,
        on_open: Some(Box::new(|_ctl: DialogCtl| {
            dom::focus("nv-name");
        })),
    };
    open_dialog(spec).await
}

/// `^[a-z0-9_-]{1,64}$` von Hand geprüft (kein Regex-Crate).
fn valid_id(s: &str) -> bool {
    let mut len = 0usize;
    for c in s.chars() {
        let ok = c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-';
        if !ok {
            return false;
        }
        len += 1;
    }
    (1..=64).contains(&len)
}
