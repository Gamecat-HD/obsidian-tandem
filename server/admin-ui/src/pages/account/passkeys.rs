//! Karte "Passkeys" (app.js 2646-2677, `renderPasskeysCard`) inkl.
//! Zeilen und Entfernen-Dialog (app.js 2657-2673).
use crate::auth::webauthn::has_webauthn;
use crate::core::fmt::fmt_num;
use crate::core::dom;
use crate::core::http::{delete, enc, put};
use crate::core::json::J;
use crate::core::task::spawn;
use crate::pages::account::ctx::{AccountCtx, PasskeysResult, Reload};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::dialog::confirm_view;
use crate::ui::page::{empty_el, error_el};
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{card, time_el, TimeOpts};
use lumivy::{el, signal, text, view, View};
use serde_json::Value;
use std::rc::Rc;

/// `<section class="card">` "Passkeys (n)" bzw. "Passkeys" mit
/// Hinzufügen-Knopf aus `ctx.add_key_btn` (nur sichtbar bei WebAuthn,
/// Klick ruft `add_passkey` in `add_passkey.rs` auf) und Körper je nach
/// `passkeys`: Fehlerkarte mit "Erneut versuchen", Hinweis ohne
/// WebAuthn, Leerzustand oder Liste.
pub fn passkeys_card(ctx: &AccountCtx, passkeys: &PasskeysResult, passkey_only: bool) -> View {
    let supported = has_webauthn();
    let keys: &[Value] = match passkeys {
        PasskeysResult::Loaded(v) => v,
        PasskeysResult::Failed(_) => &[],
    };
    let title = if keys.is_empty() {
        "Passkeys".to_string()
    } else {
        format!("Passkeys ({})", fmt_num(keys.len() as f64))
    };

    // JS: `addBtn.hidden = !supported` – die Sichtbarkeit kommt hier aus dem
    // Signal des Kontexts und wird nur beim Bau gelesen.
    let add_btn = if ctx.add_key_visible.get_untracked() {
        let click_btn = ctx.add_key_btn.clone();
        let reload = ctx.reload.clone();
        Some(ctx.add_key_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                let b = click_btn.clone();
                let r = reload.clone();
                spawn(async move {
                    crate::pages::account::add_passkey::add_passkey(b, r).await;
                });
            },
        ))
    } else {
        None
    };

    let intro = if passkey_only {
        view! {
            <p class="card-body quiet small">"Ein Passkey ersetzt nach dem Passwort den Code aus der Authenticator-App – bestätigt per Fingerabdruck, Gesicht, Geräte-PIN oder Sicherheitsschlüssel. Der Code ist abgeschaltet („Anmeldung nur mit Passkey“)."</p>
        }
    } else {
        view! {
            <p class="card-body quiet small">"Ein Passkey ersetzt nach dem Passwort den Code aus der Authenticator-App – bestätigt per Fingerabdruck, Gesicht, Geräte-PIN oder Sicherheitsschlüssel. Der Code funktioniert weiterhin als Rückfall."</p>
        }
    };

    let body = match passkeys {
        PasskeysResult::Failed(err) => {
            let reload = ctx.reload.clone();
            let retry: Rc<dyn Fn()> = Rc::new(move || {
                let r = reload.clone();
                spawn(async move {
                    r().await;
                });
            });
            error_el(
                "Passkeys konnten nicht geladen werden",
                Some(err),
                Some(retry),
            )
        }
        PasskeysResult::Loaded(_) if !supported => view! {
            <p class="card-body quiet">"Dieser Browser unterstützt keine Passkeys. In einem aktuellen Browser lässt sich hier ein Passkey hinzufügen."</p>
        },
        PasskeysResult::Loaded(v) if v.is_empty() => empty_el("Noch kein Passkey eingerichtet.", None),
        PasskeysResult::Loaded(v) => {
            let rows: Vec<View> = v
                .iter()
                .map(|k| passkey_row(k, ctx.reload.clone()))
                .collect();
            view! { <ul class="rows passkeys">{rows}</ul> }
        }
    };

    let mut parts = vec![intro];
    if let PasskeysResult::Loaded(v) = passkeys {
        parts.push(passkey_only_toggle(passkey_only, !v.is_empty(), ctx.reload.clone()));
    }
    parts.push(body);
    card(&title, add_btn, parts)
}

/// Schalter „Anmeldung nur mit Passkey“ (L4): `PUT passkey-only`. Einschalten erst mit Passkey;
/// beim Einschalten vorher ein Hinweis. Fehler/Abbruch setzen den Haken zurück.
fn passkey_only_toggle(on: bool, has_keys: bool, reload: Reload) -> View {
    let id = dom::uid("pk-only");
    let hint_id = format!("{id}-hint");
    let checked = signal(on);
    let disabled = signal(!on && !has_keys);
    let input = el("input")
        .attr("type", "checkbox")
        .attr("id", id.as_str())
        .attr("aria-describedby", hint_id.as_str())
        .bind_checked(checked)
        .bound_bool_attr("disabled", disabled)
        .on("change", move |ev: &lumivy::Event| {
            let want = ev.checked().unwrap_or(false);
            let reload = reload.clone();
            spawn(async move {
                disabled.set(true);
                if want {
                    let body = view! {
                        <p>"Danach gilt der Code aus der Authenticator-App nicht mehr – weder beim Anmelden noch zum Bestätigen. Das schützt vor Phishing-Seiten, die Passwort und Code abfangen. Den letzten Passkey kann man erst nach dem Ausschalten entfernen."</p>
                    };
                    if !confirm_view("Anmeldung nur mit Passkey", body, "Einschalten", false).await {
                        checked.set(false);
                        disabled.set(false);
                        return;
                    }
                }
                // Fehler und Abbruch der Bestätigung zeigt `api` als Toast.
                if put("passkey-only", serde_json::json!({ "on": want })).await.is_err() {
                    checked.set(!want);
                    disabled.set(false);
                    return;
                }
                toast(
                    if want {
                        "Anmeldung nur noch mit Passkey"
                    } else {
                        "Code aus der Authenticator-App wieder erlaubt"
                    },
                    ToastKind::Ok,
                );
                reload().await;
            });
        })
        .build();
    let hint = if on {
        let user = crate::state::me()
            .get_untracked()
            .map(|m| m.o("user").s("id"))
            .unwrap_or_default();
        format!(
            "Der Code aus der Authenticator-App wird nicht angenommen. Notfall (alle Passkeys verloren): Zugang auf dem Server neu einrichten mit „{}“.",
            crate::pages::account::ctx::setup_cmd(&user)
        )
    } else if has_keys {
        "Dann gilt nur noch der Passkey als zweiter Schritt, der Code aus der Authenticator-App nicht mehr.".to_string()
    } else {
        "Erst möglich, wenn ein Passkey eingerichtet ist.".to_string()
    };
    view! {
        <div class="card-body">
            <label class="check" for={id.as_str()}>{input}"Anmeldung nur mit Passkey"</label>
            <p class="quiet small dim" id={hint_id.as_str()}>{hint}</p>
        </div>
    }
}

/// Eine Passkey-Zeile (`<li class="row2">`, `data-key="pk:{id}"`) mit
/// Name, Zeitangaben und Entfernen-Knopf (`remove_passkey`).
pub fn passkey_row(key: &Value, reload: Reload) -> View {
    let id = key.s("id");
    let name = key.s("name");
    let created = key.f("created");

    // Name, leer -> "Passkey" (JS: `esc(k.name) || 'Passkey'`).
    let shown = if name.is_empty() {
        "Passkey".to_string()
    } else {
        name.clone()
    };

    // JS: `'hinzugefügt ' + timeEl(k.created, {abs:true}) + ' · ' + (k.lastUsed ? … : 'noch nie benutzt')`.
    let mut when: Vec<View> = vec![
        text("hinzugefügt "),
        time_el(
            created,
            TimeOpts {
                with_sec: false,
                rel: false,
            },
        ),
        text(" · "),
    ];
    if key.b("lastUsed") {
        when.push(text("zuletzt benutzt "));
        when.push(time_el(
            key.f("lastUsed"),
            TimeOpts {
                with_sec: false,
                rel: true,
            },
        ));
    } else {
        when.push(text("noch nie benutzt"));
    }

    // Eigener Knopf je Zeile (JS baut ihn frisch), daher eigenes `busy`-Handle.
    let rm = Btn::new("Entfernen");
    let click_btn = rm.clone();
    let click_key = key.clone();
    let click_reload = reload;
    let rm_view = rm.view_opts(
        Kind::Tonal,
        BtnOpts {
            small: true,
            aria_label: Some(format!("Passkey „{name}“ entfernen")),
            ..Default::default()
        },
        move || {
            let b = click_btn.clone();
            let k = click_key.clone();
            let r = click_reload.clone();
            spawn(async move {
                remove_passkey(b, k, r).await;
            });
        },
    );

    let main = view! {
        <div class="main">
            <span>{shown}</span>
            <span class="dim small">{when}</span>
        </div>
    };

    view! {
        <li class="row2" data-key={format!("pk:{id}")}>
            {main}
            <div class="side">{rm_view}</div>
        </li>
    }
}

/// Bestätigungsdialog, dann `busy`: `DELETE passkeys/{id}`, Toast
/// "Passkey entfernt", neu laden (app.js 2659-2667).
pub async fn remove_passkey(btn: Btn, key: Value, reload: Reload) {
    let name = key.s("name");
    let body = view! {
        <p>
            <strong>{name}</strong>
            " wird entfernt. Danach gilt beim Anmelden wieder der Code aus der Authenticator-App."
        </p>
    };
    let ok = confirm_view("Passkey entfernen", body, "Entfernen", true).await;
    if !ok {
        return;
    }
    let path = format!("passkeys/{}", enc(&key.s("id")));
    btn.busy(None, async move {
        // Fehler zeigt `api` selbst als Toast; dann kein Toast und kein Neuladen.
        if delete(&path).await.is_err() {
            return;
        }
        toast("Passkey entfernt", ToastKind::Ok);
        reload().await;
    })
    .await;
}
