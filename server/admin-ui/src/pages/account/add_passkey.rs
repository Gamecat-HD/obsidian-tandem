//! Passkey hinzufügen (app.js 2679-2712, `addPasskey`): Eingabedialog
//! für den Namen, dann WebAuthn-Anlage über
//! `auth::webauthn::passkey_create` und `POST passkeys`.
use crate::auth::webauthn::passkey_create;
use crate::core::http::{api, Method, Opts};
use crate::core::json::J;
use crate::pages::account::ctx::Reload;
use crate::ui::btn::Btn;
use crate::ui::dialog::{prompt, PromptOpts};
use crate::ui::toast::{toast, ToastKind};
use serde_json::json;
use std::rc::Rc;

/// Ablauf von `addPasskey(btn, reload)`: `prompt` ("Passkey hinzufügen"),
/// dann `busy` mit Label "Warte auf Passkey …" — Optionen laden
/// (`POST passkeys/options`, `quiet`), `passkey_create`, Anlage
/// (`POST passkeys`), Toast und neu laden.
pub async fn add_passkey(btn: Btn, reload: Reload) {
    let name = prompt(
        "Passkey hinzufügen",
        PromptOpts {
            label: "Name".to_string(),
            value: "Passkey".to_string(),
            placeholder: "z. B. Handy, YubiKey".to_string(),
            ok_label: Some("Weiter".to_string()),
            intro: Some(
                "Nach „Weiter“ fragt der Browser nach dem Passkey – z. B. Fingerabdruck, Gesicht, Geräte-PIN oder Sicherheitsschlüssel."
                    .to_string(),
            ),
            validate: Some(Rc::new(|v: &str| {
                // JS `v.length`: UTF-16-Einheiten zählen.
                if v.encode_utf16().count() > 60 {
                    Some("Höchstens 60 Zeichen.".to_string())
                } else {
                    None
                }
            })),
            ..Default::default()
        },
    )
    .await;
    let name = match name {
        Some(n) => n,
        None => return,
    };

    btn.busy(Some("Warte auf Passkey …"), async move {
        // Optionen für die Anlage laden (quiet, Fehler als Toast).
        let options = match api(
            "passkeys/options",
            Opts {
                method: Method::Post,
                body: Some(json!({})),
                quiet: true,
                ..Default::default()
            },
        )
        .await
        {
            Ok(o) => o,
            Err(err) => {
                // Bestätigung abgebrochen: Toast kam schon aus `api`.
                if !err.is_reauth_cancelled() {
                    toast(&err.message, ToastKind::Error);
                }
                return;
            }
        };

        // Browser-Dialog; Fehlerkontrakt: Sondernamen oder Meldung.
        let cred = match passkey_create(&options).await {
            Ok(c) => c,
            Err(e) => {
                if e == "NotAllowedError" {
                    return; // vom Nutzer abgebrochen
                }
                if e == "InvalidStateError" {
                    toast("Dieser Passkey ist hier schon eingetragen.", ToastKind::Error);
                } else {
                    toast(&format!("Passkey nicht möglich: {e}"), ToastKind::Error);
                }
                return;
            }
        };

        // Passkey speichern; Name wie im JS, leer = "Passkey".
        let send_name = if name.is_empty() {
            "Passkey".to_string()
        } else {
            name.clone()
        };
        let res = api(
            "passkeys",
            Opts {
                method: Method::Post,
                body: Some(json!({
                    "name": send_name,
                    "credential": cred,
                })),
                quiet: true,
                ..Default::default()
            },
        )
        .await;
        match res {
            Ok(r) => {
                let shown = r.so("name").unwrap_or_else(|| name.clone());
                toast(
                    &format!("Passkey „{shown}“ hinzugefügt"),
                    ToastKind::Ok,
                );
            }
            Err(err) => {
                if !err.is_reauth_cancelled() {
                    toast(&err.message, ToastKind::Error);
                }
                return;
            }
        }
        (reload)().await;
    })
    .await;
}
