//! Dialoge rund um Sicherungen (app.js 5315-5352):
//! createBackupDialog, deleteBackup, downloadBackup.
use super::ctx::AsyncCb;
use crate::core::dom;
use crate::core::fmt::{fmt_abs, fmt_bytes};
use crate::core::http::{api, download_url_confirmed, enc, Method, Opts, API};
use crate::core::json::J;
use crate::shared::backup_state::{backup_title, backup_when, is_safety};
use crate::ui::btn::Kind;
use crate::ui::dialog::{confirm, confirm_view, open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::toast::{toast, ToastKind};
use lumivy::{fragment, signal, view};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// "Jetzt sichern"-Dialog; `Some(backup)` oder None bei Abbruch/Fehler.
pub async fn create_backup_dialog() -> Option<Value> {
    // Dialog liefert nur Option<String>: angelegte Sicherung hier merken.
    let created: Rc<RefCell<Option<Value>>> = Rc::new(RefCell::new(None));
    let value = signal(String::new());
    let error = signal(String::new());

    let input = view! {
        <input
            class="input"
            id="bk-label"
            maxlength="80"
            placeholder="z. B. vor dem Umbau"
            autocomplete="off"
            on:input={move |v: String| {
                value.set(v);
            }}
        />
    };
    let err_el = view! {
        <div class="form-error" role="alert">{error}</div>
    };
    let field = view! {
        <div class="field">
            <label for="bk-label">"Bezeichnung (optional)"</label>
            {input}
        </div>
    };
    let body = fragment(vec![field, err_el]);

    let created_c = created.clone();
    let sichern = DialogButton::new("Sichern", None, Kind::Filled)
        .busy_label("Sichere …")
        .on_click(move |ctl: DialogCtl| {
            let created_c = created_c.clone();
            Box::pin(async move {
                let trimmed = value.get_untracked().trim().to_string();
                let body = if trimmed.is_empty() {
                    json!({})
                } else {
                    json!({ "label": trimmed })
                };
                match api(
                    "backups",
                    Opts {
                        method: Method::Post,
                        body: Some(body),
                        quiet: true,
                        ..Default::default()
                    },
                )
                .await
                {
                    Ok(b) => {
                        toast("Sicherung angelegt", ToastKind::Ok);
                        *created_c.borrow_mut() = Some(b);
                        ctl.close(Some("ok".to_string()));
                    }
                    Err(e) => {
                        error.set(e.message);
                    }
                }
            })
        });
    let buttons = vec![DialogButton::new("Abbrechen", None, Kind::Tonal), sichern];
    let mut spec = DialogSpec::new("Jetzt sichern", body, buttons);
    spec.on_open = Some(Box::new(move |_ctl| {
        let _ = dom::focus("bk-label");
    }));
    match open_dialog(spec).await {
        Some(_) => created.borrow_mut().take(),
        None => None,
    }
}

/// Sicherung löschen (mit Bestätigung); `true` bei Erfolg.
pub async fn delete_backup(b: Value, all: Vec<Value>, after: Option<AsyncCb>) -> bool {
    let only = all.len() == 1;
    let first = view! {
        <p>
            <strong>{backup_title(&b)}</strong>
            {format!(
                " ({}, {}) wird vom Server gelöscht. Das lässt sich nicht rückgängig machen.",
                backup_when(&b),
                fmt_bytes(b.f("size"))
            )}
        </p>
    };
    let mut body_items = vec![first];
    if is_safety(&b) {
        body_items.push(view! {
            <p>
                {format!(
                    "Sie hält den Stand vor der Wiederherstellung am {} fest.",
                    fmt_abs(b.f("created"), false)
                )}
            </p>
        });
    }
    if only {
        body_items.push(view! {
            <p class="warn-note">"Danach gibt es keine Sicherung mehr."</p>
        });
    }
    let ok = confirm_view("Sicherung löschen", fragment(body_items), "Löschen", true).await;
    if !ok {
        return false;
    }
    match api(
        &format!("backups/{}", enc(&b.s("name"))),
        Opts {
            method: Method::Delete,
            ..Default::default()
        },
    )
    .await
    {
        Ok(_) => {
            toast("Sicherung gelöscht", ToastKind::Ok);
            if let Some(after) = after {
                after().await;
            }
            true
        }
        Err(e) => {
            if e.status == 404 {
                if let Some(after) = after {
                    after().await;
                }
            }
            false
        }
    }
}

/// Sicherung herunterladen (mit Warnung vorher).
pub async fn download_backup(b: Value) {
    let ok = confirm(
        "Sicherung herunterladen",
        "Die Datei enthält die ganze Datenbank, aber ohne Zugangsdaten: Passwort-Hashes, TOTP-Geheimnisse, Geräte-Zugänge, Sitzungen und offene Setup- und Einladungscodes werden beim Herunterladen geleert. Vaults und Einstellungen bleiben vollständig. Zum Wiederherstellen der Admin-Anmeldung die Sicherung auf dem Server verwenden.",
        "Herunterladen",
        false,
    )
    .await;
    if ok {
        let name = b.s("name");
        let url = format!("{}backups/{}/download", API, enc(&name));
        if download_url_confirmed(&url, &name).await {
            toast("Download gestartet", ToastKind::Info);
        }
    }
}
