//! Port der Einrichtung über `#setup=<code>` (app.js 751-855).
use crate::auth::overlay::{hide_overlay, show_overlay};
use crate::core::dom;
use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::core::prefs::write_pref;
use crate::core::task::spawn;
use crate::ui::btn::{copy_button, link_button, Btn, BtnOpts, Kind};
use crate::ui::form::totp_input;
use crate::ui::page::{error_el, loading_el};
use crate::ui::toast::{toast, ToastKind};
use lumivy::{signal, view, Signal, View};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    /// Zähler gegen veraltete Antworten: Jeder neue Schritt/Abbruch erhöht
    /// ihn; asynchrone Antworten prüfen ihn nach dem await. (Ein
    /// `region::alive`-Token hieße hier am falschen Rahmen, weil die
    /// Overlay-Inhalte außerhalb des aufrufenden Bereichs ersetzt werden.)
    static SETUP_GEN: Cell<u64> = const { Cell::new(0) };
}

fn next_gen() -> u64 {
    SETUP_GEN.with(|g| {
        let v = g.get().wrapping_add(1);
        g.set(v);
        v
    })
}

fn current_gen() -> u64 {
    SETUP_GEN.with(|g| g.get())
}

fn setup_cmd(u: Option<&str>) -> String {
    format!(
        "docker exec tandem /tandem-server admin setup {}",
        u.unwrap_or("<kennung>")
    )
}

fn auth_title() -> View {
    view! { <h1 id="auth-title">"Admin-Zugang einrichten"</h1> }
}

/// „Zur Anmeldung“/„Abbrechen“: Overlay schließen (JS: `hideOverlay()`).
/// Zusätzlich wird die Generation erhöht, damit eine laufende Anfrage
/// das Overlay nach dem Abbruch nicht erneut öffnet.
fn back_link(label: &'static str) -> View {
    view! {
        <p class="back">
            <a href="#/" on:click={|| {
                next_gen();
                hide_overlay();
            }}>{label}</a>
        </p>
    }
}

/// Port von `markInvalid` (app.js 573-577) für die IDs dieser Datei:
/// `aria-invalid` aus allen Feldern entfernen, beim fehlerhaften Feld
/// setzen und fokussieren, Fehlertext schreiben.
fn mark_invalid(fields: &[&str], bad: Option<&str>, err: &Signal<String>, text: &str) {
    for f in fields {
        if let Some(el) = dom::by_id(f) {
            let _ = el.remove_attribute("aria-invalid");
        }
    }
    if let Some(b) = bad {
        if let Some(el) = dom::by_id(b) {
            let _ = el.set_attribute("aria-invalid", "true");
        }
        let _ = dom::focus(b);
    }
    err.set(text.to_string());
}

/// Port von `setupInvalid`.
fn setup_invalid(message: Option<String>) {
    let cmd = setup_cmd(None);
    let message_view = match message {
        Some(m) if !m.is_empty() => Some(view! { <p class="sub">{m}</p> }),
        _ => None,
    };
    let view = view! {
        <div class="auth">
            <h1 id="auth-title">"Link ungültig oder abgelaufen"</h1>
            {message_view}
            <p>"Einen neuen Link auf dem Server erzeugen:"</p>
            <div class="cmd">
                <code>{cmd.clone()}</code>
                {copy_button(
                    "Kopieren",
                    cmd,
                    Kind::Tonal,
                    BtnOpts {
                        small: true,
                        ..Default::default()
                    },
                )}
            </div>
            {back_link("Zur Anmeldung")}
        </div>
    };
    show_overlay(view, "Einrichten");
}

/// Passwortfeld wie im JS (eigene `el`-Eingabe, weil `InputOpts` kein
/// `minlength` und keinen Eingabe-Haken zum Löschen von `aria-invalid`
/// hat). Beim Tippen schreibt sie den Wert in das Signal und entfernt
/// `aria-invalid` (JS: `addEventListener('input', …)`).
fn password_input(id: &str, value: Signal<String>) -> View {
    let on_input_id = id.to_string();
    view! {
        <input
            class="input"
            id={id}
            type="password"
            autocomplete="new-password"
            minlength="12"
            required
            aria-describedby="auth-error"
            bind:value={value}
            on:input={move |_: String| {
                if let Some(el) = dom::by_id(&on_input_id) {
                    let _ = el.remove_attribute("aria-invalid");
                }
            }}
        />
    }
}

/// Schritt 1: Passwort setzen (nach erfolgreichem `setup/check`).
fn show_setup_step1(code: String, info: Value, r#gen: u64) {
    let user_id = info.s("user");
    let staged_hint = if info.b("staged") {
        Some(" · schon begonnen, der Schlüssel bleibt gleich")
    } else {
        None
    };
    let p1 = signal(String::new());
    let p2 = signal(String::new());
    let err = signal(String::new());
    let submit = Btn::new("Weiter");

    let submit_for_form = submit.view_opts(
        Kind::Filled,
        BtnOpts {
            submit: true,
            ..Default::default()
        },
        || {},
    );

    let onsubmit_submit = submit.clone();
    let onsubmit_code = code.clone();
    let form = view! {
        <form class="auth" novalidate on:submit={move || {
            let p1v = p1.get_untracked();
            let p2v = p2.get_untracked();
            // JS-`length` zählt UTF-16-Einheiten.
            if p1v.encode_utf16().count() < 12 {
                mark_invalid(
                    &["s-p1", "s-p2"],
                    Some("s-p1"),
                    &err,
                    "Das Passwort braucht mindestens 12 Zeichen.",
                );
                return;
            }
            if p1v != p2v {
                mark_invalid(
                    &["s-p1", "s-p2"],
                    Some("s-p2"),
                    &err,
                    "Die Passwörter stimmen nicht überein.",
                );
                return;
            }
            mark_invalid(&["s-p1", "s-p2"], None, &err, "");

            let code = onsubmit_code.clone();
            let btn = onsubmit_submit.clone();
            spawn(async move {
                btn.busy(None, async move {
                    let result = api(
                        "setup/start",
                        Opts {
                            method: Method::Post,
                            no_auth: true,
                            quiet: true,
                            body: Some(json!({ "code": code.clone(), "password": p1v })),
                            ..Default::default()
                        },
                    )
                    .await;
                    if r#gen != current_gen() {
                        return;
                    }
                    match result {
                        Ok(r) => {
                            let r = if r.is_null() { json!({}) } else { r };
                            show_setup_step2(code, r);
                        }
                        Err(ex) => {
                            if ex.status == 400 && ex.message.contains("ungültig oder abgelaufen")
                            {
                                setup_invalid(None);
                            } else {
                                err.set(ex.message);
                            }
                        }
                    }
                })
                .await;
            });
        }}>
            {auth_title()}
            <div class="steps">
                <span class="cur">"1 Passwort"</span>
                <span aria-hidden="true">"›"</span>
                <span>"2 Authenticator"</span>
            </div>
            <p class="sub">
                "Konto "
                <strong>{user_id.clone()}</strong>
                {staged_hint.map(|h| View::Text(h.to_string()))}
            </p>
            <input
                class="sr"
                type="text"
                name="username"
                autocomplete="username"
                tabindex="-1"
                aria-hidden="true"
                readonly
                value={user_id.clone()}
            />
            <div class="field">
                <label for="s-p1">"Neues Passwort (mindestens 12 Zeichen)"</label>
                {password_input("s-p1", p1)}
            </div>
            <div class="field">
                <label for="s-p2">"Passwort wiederholen"</label>
                {password_input("s-p2", p2)}
            </div>
            <div class="form-error" id="auth-error" role="alert">{err}</div>
            {submit_for_form}
            {back_link("Abbrechen")}
        </form>
    };

    show_overlay(form, "Einrichten");
    let _ = dom::focus("s-p1");
}

/// Schlüssel in Vierergruppen, wie `secret.replace(/(.{4})/g, '$1 ').trim()`.
fn secret_groups(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            out.push(' ');
        }
        out.push(*c);
    }
    out
}

/// Schritt 2: QR-Code/Schlüssel zeigen und Code bestätigen (`showSetupStep2`).
fn show_setup_step2(code: String, r: Value) {
    let r#gen = next_gen();
    let err = signal(String::new());
    let totp = signal(String::new());
    let submit = Btn::new("Einrichtung abschließen");

    let secret = r.s("secret");
    let qr_raw = match r.get("qr") {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    let qr_view = if qr_raw.trim().contains("<svg") {
        view! {
            <img
                class="qr"
                alt="QR-Code für die Authenticator-App"
                src={format!("data:image/svg+xml;charset=utf-8,{}", enc(&qr_raw))}
            />
        }
    } else {
        view! {
            <p class="sub">"Kein QR-Code erhalten – den Schlüssel von Hand in die App eintragen."</p>
        }
    };
    let uri = match r.get("uri") {
        Some(Value::String(s)) if s.starts_with("otpauth://") => Some(s.clone()),
        _ => None,
    };
    let uri_view = uri.map(|u| {
        view! {
            <p class="center">
                {link_button(
                    "In Authenticator-App öffnen",
                    &u,
                    Kind::Tonal,
                    BtnOpts {
                        small: true,
                        attrs: vec![("rel".to_string(), "noreferrer".to_string())],
                        ..Default::default()
                    },
                )}
            </p>
        }
    });

    let secret_view = view! {
        <div class="field">
            <span class="label">"Schlüssel"</span>
            <div class="secret">
                <code>{if secret.is_empty() {
                    "–".to_string()
                } else {
                    secret_groups(&secret)
                }}</code>
                {if secret.is_empty() {
                    None
                } else {
                    Some(copy_button(
                        "Kopieren",
                        secret.clone(),
                        Kind::Tonal,
                        BtnOpts {
                            small: true,
                            ..Default::default()
                        },
                    ))
                }}
            </div>
        </div>
    };

    let submit_view = submit.view_opts(
        Kind::Filled,
        BtnOpts {
            submit: true,
            ..Default::default()
        },
        || {},
    );

    let onsubmit_submit = submit.clone();
    let onsubmit_code = code.clone();
    let form = view! {
        <form class="auth" novalidate on:submit={move || {
            let code_value = totp.get_untracked();
            let trimmed = code_value.trim().to_string();
            let valid = trimmed.len() == 6
                && trimmed.bytes().all(|b| b.is_ascii_digit());
            if !valid {
                mark_invalid(
                    &["s-totp"],
                    Some("s-totp"),
                    &err,
                    "Sechsstelligen Code aus der App eingeben.",
                );
                return;
            }

            let code = onsubmit_code.clone();
            let btn = onsubmit_submit.clone();
            spawn(async move {
                btn.busy(None, async move {
                    let result = api(
                        "setup/finish",
                        Opts {
                            method: Method::Post,
                            no_auth: true,
                            quiet: true,
                            body: Some(json!({ "code": code, "totp": trimmed })),
                            ..Default::default()
                        },
                    )
                    .await;
                    if r#gen != current_gen() {
                        return;
                    }
                    match result {
                        Ok(me) => {
                            let uid = me.o("user").s("id");
                            if !uid.is_empty() {
                                write_pref("login.user", &uid);
                            }
                            crate::state::set_me(Some(me));
                            hide_overlay();
                            dom::replace_hash("#/");
                            crate::state::set_current_hash("#/");
                            toast("Admin-Zugang eingerichtet", ToastKind::Ok);
                            crate::router::render();
                            let _ = dom::focus("main");
                        }
                        Err(ex) => {
                            if ex.status == 400
                                && (ex.message.contains("ungültig oder abgelaufen")
                                    || ex.message.contains("verbraucht"))
                            {
                                setup_invalid(Some(ex.message));
                                return;
                            }
                            err.set(ex.message);
                            totp.set(String::new());
                            let _ = dom::focus("s-totp");
                        }
                    }
                })
                .await;
            });
        }}>
            {auth_title()}
            <div class="steps">
                <span>"1 Passwort"</span>
                <span aria-hidden="true">"›"</span>
                <span class="cur">"2 Authenticator"</span>
            </div>
            <p class="sub">
                "Konto "
                <strong>{r.s("user")}</strong>
                ": QR-Code scannen oder den Schlüssel eintragen, dann den angezeigten Code bestätigen."
            </p>
            {qr_view}
            {uri_view}
            {secret_view}
            <div class="field">
                <label for="s-totp">"Code aus der App"</label>
                {totp_input("s-totp", totp)}
            </div>
            <div class="form-error" id="auth-error" role="alert">{err}</div>
            {submit_view}
            {back_link("Abbrechen")}
        </form>
    };

    show_overlay(form, "Einrichten");
    let _ = dom::focus("s-totp");
}

/// Einrichtungsablauf für `code` anzeigen.
pub fn show_setup(code: String) {
    let r#gen = next_gen();
    show_overlay(
        view! {
            <div class="auth">
                {auth_title()}
                {loading_el(Some("Link wird geprüft …"))}
            </div>
        },
        "Einrichten",
    );
    let retry_code = code.clone();
    spawn(async move {
        let result = api(
            "setup/check",
            Opts {
                method: Method::Post,
                no_auth: true,
                quiet: true,
                body: Some(json!({ "code": code.clone() })),
                ..Default::default()
            },
        )
        .await;
        if r#gen != current_gen() {
            return;
        }
        match result {
            Ok(info) => show_setup_step1(code, info, r#gen),
            Err(ex) => {
                if ex.status == 400 || ex.status == 404 {
                    setup_invalid(None);
                } else {
                    let retry: Rc<dyn Fn()> = Rc::new(move || show_setup(retry_code.clone()));
                    show_overlay(
                        view! {
                            <div class="auth">
                                {auth_title()}
                                {error_el(
                                    "Link konnte nicht geprüft werden",
                                    Some(&ex),
                                    Some(retry),
                                )}
                            </div>
                        },
                        "Einrichten",
                    );
                }
            }
        }
    });
}
