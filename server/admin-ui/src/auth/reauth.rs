//! Erneute Bestätigung für kritische Aktionen (Server: 403 mit `code: "reauth_required"`).
//! `core::http::api` ruft `confirm()` auf und wiederholt die Anfrage danach einmal.
//! Dialog im Stil von `ui::dialog`: Passwort + Code oder Passkey (bei „Nur Passkey“ nur Passkey).
use crate::auth::webauthn::{has_webauthn, passkey_assert};
use crate::core::dom;
use crate::core::http::{api, Method, Opts};
use crate::core::json::J;
use crate::core::task::{sleep, BoxFut};
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::form::{text_input, InputOpts};
use lumivy::{signal, view, Signal, View};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;

/// Fehlercode des Servers.
pub const REAUTH_REQUIRED: &str = "reauth_required";
/// Code im `ApiError`, wenn der Dialog abgebrochen wurde.
pub const REAUTH_CANCELLED: &str = "reauth_cancelled";
/// Text für Toast und Fehler bei Abbruch.
pub const CANCELLED_MSG: &str = "Abgebrochen – die Aktion wurde nicht bestätigt.";

thread_local! {
    /// Ein Dialog gleichzeitig; weitere Anfragen warten auf dessen Ergebnis.
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    static LAST: Cell<bool> = const { Cell::new(false) };
}

/// Bestätigungsdialog zeigen; `true` = bestätigt. Geboxt, weil `api` und `confirm`
/// sich gegenseitig aufrufen.
pub fn confirm() -> BoxFut<bool> {
    Box::pin(async move {
        if RUNNING.with(|r| r.get()) {
            while RUNNING.with(|r| r.get()) {
                sleep(150).await;
            }
            return LAST.with(|l| l.get());
        }
        RUNNING.with(|r| r.set(true));
        let ok = run().await;
        LAST.with(|l| l.set(ok));
        RUNNING.with(|r| r.set(false));
        ok
    })
}

fn post_opts(body: Value) -> Opts {
    Opts {
        method: Method::Post,
        body: Some(body),
        quiet: true,
        ..Default::default()
    }
}

async fn run() -> bool {
    let options = match api("reauth/options", post_opts(json!({}))).await {
        Ok(v) => v,
        Err(e) => {
            crate::ui::toast::toast(&e.message, crate::ui::toast::ToastKind::Error);
            return false;
        }
    };
    let methods: Vec<String> = options.a("methods").iter().map(crate::core::json::text).collect();
    let totp = methods.iter().any(|m| m == "totp");
    let pk_offered = methods.iter().any(|m| m == "passkey") && options.o("passkey").is_object();
    let can_passkey = pk_offered && has_webauthn();

    let pw_id = dom::uid("ra-pw");
    let code_id = dom::uid("ra-code");
    let err_id = dom::uid("ra-err");
    let err = signal(String::new());
    let pw = signal(String::new());
    let code = signal(String::new());
    let pw_bad = signal(false);
    // Challenge aus den ersten Optionen; danach für jeden Versuch neu holen (einmal verwendbar).
    let first_pk: Rc<RefCell<Option<Value>>> = Rc::new(RefCell::new(Some(options.o("passkey"))));

    let mut body: Vec<View> = Vec::new();
    if totp {
        body.push(view! { <p>"Zur Sicherheit diese Aktion bitte noch einmal bestätigen – mit Passwort und Code aus der Authenticator-App."</p> });
        let pw_input = text_input(
            &pw_id,
            pw,
            InputOpts {
                kind: Some("password".to_string()),
                autocomplete: Some("current-password".to_string()),
                aria_describedby: Some(err_id.clone()),
                invalid: Some(pw_bad),
                ..Default::default()
            },
        );
        body.push(view! { <div class="field"><label for={pw_id.as_str()}>"Passwort"</label>{pw_input}</div> });
        let code_input = code_input(&code_id, &err_id, code);
        body.push(view! { <div class="field"><label for={code_id.as_str()}>"Code aus der Authenticator-App"</label>{code_input}</div> });
    } else if can_passkey {
        body.push(view! { <p>"Zur Sicherheit diese Aktion bitte mit deinem Passkey bestätigen – z. B. per Fingerabdruck, Gesicht oder Sicherheitsschlüssel."</p> });
    } else {
        body.push(view! { <p>"Für diesen Zugang ist nur die Bestätigung mit Passkey möglich, aber dieser Browser unterstützt keine Passkeys. Bitte einen aktuellen Browser verwenden."</p> });
    }
    body.push(view! { <div class="form-error" id={err_id.as_str()} role="alert">{err}</div> });

    let mut buttons = vec![DialogButton::new("Abbrechen", None, Kind::Tonal)];
    if can_passkey {
        let first_pk = first_pk.clone();
        let kind = if totp { Kind::Tonal } else { Kind::Filled };
        let label = if totp { "Mit Passkey" } else { "Mit Passkey bestätigen" };
        buttons.push(
            DialogButton::new(label, None, kind)
                .busy_label("Warte auf Passkey …")
                .on_click(move |ctl: DialogCtl| {
                    let first = first_pk.borrow_mut().take();
                    Box::pin(passkey_step(ctl, first, err)) as BoxFut<()>
                }),
        );
    }
    if totp {
        let (pw_id, code_id) = (pw_id.clone(), code_id.clone());
        buttons.push(
            DialogButton::new("Bestätigen", None, Kind::Filled)
                .default_btn()
                .busy_label("Prüfe …")
                .on_click(move |ctl: DialogCtl| {
                    Box::pin(code_step(ctl, pw, code, pw_bad, err, pw_id.clone(), code_id.clone())) as BoxFut<()>
                }),
        );
    }

    let mut spec = DialogSpec::new("Aktion bestätigen", lumivy::fragment(body), buttons);
    spec.described_by = Some(err_id.clone());
    let focus_pw = pw_id.clone();
    spec.on_open = Some(Box::new(move |ctl: DialogCtl| {
        if totp {
            let _ = dom::focus(&focus_pw);
        } else if let Some(btn) = ctl
            .element()
            .and_then(|d| d.query_selector(".dlg-foot .md-btn-filled").ok().flatten())
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = btn.focus();
        }
    }));
    matches!(open_dialog(spec).await.as_deref(), Some("ok"))
}

/// Passwort + Code an `POST reauth`.
async fn code_step(
    ctl: DialogCtl,
    pw: Signal<String>,
    code: Signal<String>,
    pw_bad: Signal<bool>,
    err: Signal<String>,
    pw_id: String,
    code_id: String,
) {
    let password = pw.get_untracked();
    let c = code.get_untracked().trim().to_string();
    if password.is_empty() {
        pw_bad.set(true);
        err.set("Passwort eingeben.".to_string());
        let _ = dom::focus(&pw_id);
        return;
    }
    if c.len() != 6 || !c.bytes().all(|b| b.is_ascii_digit()) {
        err.set("Sechsstelligen Code aus der Authenticator-App eingeben.".to_string());
        set_invalid(&code_id, true);
        let _ = dom::focus(&code_id);
        return;
    }
    err.set(String::new());
    match api("reauth", post_opts(json!({ "password": password, "code": c }))).await {
        Ok(_) => ctl.close(Some("ok".to_string())),
        Err(e) => {
            code.set(String::new());
            set_value(&code_id, "");
            set_invalid(&code_id, true);
            err.set(e.message);
            let _ = dom::focus(&code_id);
        }
    }
}

/// Passkey abfragen und an `POST reauth` schicken.
async fn passkey_step(ctl: DialogCtl, first: Option<Value>, err: Signal<String>) {
    err.set(String::new());
    let pk = match first.filter(|v| v.is_object()) {
        Some(v) => v,
        None => match api("reauth/options", post_opts(json!({}))).await {
            Ok(o) if o.o("passkey").is_object() => o.o("passkey"),
            Ok(_) => {
                err.set("Kein Passkey eingerichtet.".to_string());
                return;
            }
            Err(e) => {
                err.set(e.message);
                return;
            }
        },
    };
    let credential = match passkey_assert(&pk).await {
        Ok(c) => c,
        Err(msg) => {
            if !(msg.contains("NotAllowedError") || msg.contains("not allowed")) {
                err.set(if msg.contains("SecurityError") {
                    "Der Passkey passt nicht zu dieser Adresse.".to_string()
                } else {
                    format!("Passkey nicht möglich: {msg}")
                });
            }
            return;
        }
    };
    match api("reauth", post_opts(json!({ "credential": credential }))).await {
        Ok(_) => ctl.close(Some("ok".to_string())),
        Err(e) => err.set(e.message),
    }
}

/// Code-Feld wie `ui::form::totp_input`, aber mit eigener Fehler-ID (das Anmelde-Overlay
/// kann gleichzeitig offen sein und benutzt `auth-error`).
fn code_input(id: &str, err_id: &str, value: Signal<String>) -> View {
    let id_owned = id.to_string();
    view! {
        <input
            class="input code"
            id={id}
            name="totp"
            inputmode="numeric"
            autocomplete="one-time-code"
            pattern="[0-9]{6}"
            maxlength="7"
            aria-describedby={err_id}
            bind:value={value}
            on:input={move |raw: String| {
                let clean: String = raw.chars().filter(|c| c.is_ascii_digit()).take(6).collect();
                if clean != raw {
                    set_value(&id_owned, &clean);
                }
                set_invalid(&id_owned, false);
                value.set(clean);
            }}
        />
    }
}

fn input_el(id: &str) -> Option<web_sys::HtmlInputElement> {
    dom::by_id(id).and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
}

fn set_value(id: &str, v: &str) {
    if let Some(i) = input_el(id) {
        i.set_value(v);
    }
}

fn set_invalid(id: &str, bad: bool) {
    if let Some(i) = input_el(id) {
        if bad {
            let _ = i.set_attribute("aria-invalid", "true");
        } else {
            let _ = i.remove_attribute("aria-invalid");
        }
    }
}
