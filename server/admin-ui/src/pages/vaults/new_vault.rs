//! Dialog "Neuer Vault" (app.js 1523-1556, `newVaultDialog`).
//! Auftrag: P-vaults-new_vault.
use crate::core::dom;
use crate::core::http::{api, Method, Opts};
use crate::core::json::J;
use crate::core::task::BoxFut;
use crate::core::util::slugify;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use lumivy::{fragment, signal, view};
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
    let name_input = {
        let id_touched = id_touched.clone();
        view! {
            <input
                class="input"
                id="nv-name"
                autocomplete="off"
                placeholder="z. B. Projekt Y"
                bind:value={name}
                on:input={move |v: String| {
                    if !id_touched.get() {
                        id.set(slugify(&v));
                    }
                    err.set(String::new());
                }}
            />
        }
    };

    // Kennung: Berührung merken (leer = wieder unberührt), Fehler leeren.
    let id_input = {
        let id_touched = id_touched.clone();
        view! {
            <input
                class="input mono"
                id="nv-id"
                autocomplete="off"
                spellcheck="false"
                placeholder="z. B. projekt-y"
                aria-describedby="nv-id-hint nv-err"
                bind:value={id}
                on:input={move |v: String| {
                    id_touched.set(!v.is_empty());
                    err.set(String::new());
                }}
            />
        }
    };

    let e2ee_input = view! {
        <input
            type="checkbox"
            id="nv-e2ee"
            aria-describedby="nv-e2ee-hint"
            bind:checked={e2ee}
        />
    };

    let anlegen = DialogButton::new("Anlegen", None, Kind::Filled).on_click(move |ctl: DialogCtl| {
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
    });

    let body = fragment(vec![
        view! {
            <div class="field">
                <label for="nv-name">"Name"</label>
                {name_input}
            </div>
        },
        view! {
            <div class="field">
                <label for="nv-id">"Kennung"</label>
                {id_input}
                <span class="hint" id="nv-id-hint">{ID_HINT}</span>
            </div>
        },
        view! {
            <div class="field check">
                <div class="field row">
                    {e2ee_input}
                    <label for="nv-e2ee">"Ende-zu-Ende-verschlüsselt"</label>
                </div>
                <span class="hint" id="nv-e2ee-hint">{E2EE_HINT}</span>
            </div>
        },
        view! {
            <div class="form-error" id="nv-err" role="alert">{err}</div>
        },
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
