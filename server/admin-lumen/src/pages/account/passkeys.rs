//! Karte "Passkeys" (app.js 2646-2677, `renderPasskeysCard`) inkl.
//! Zeilen und Entfernen-Dialog (app.js 2657-2673).
use crate::auth::webauthn::has_webauthn;
use crate::core::fmt::fmt_num;
use crate::core::http::{delete, enc};
use crate::core::json::J;
use crate::core::task::spawn;
use crate::pages::account::ctx::{AccountCtx, PasskeysResult, Reload};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::dialog::confirm_view;
use crate::ui::page::{empty_el, error_el};
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{card, time_el, TimeOpts};
use lumen::{el, fragment, text, View};
use serde_json::Value;
use std::rc::Rc;

/// `<section class="card">` "Passkeys (n)" bzw. "Passkeys" mit
/// Hinzufügen-Knopf aus `ctx.add_key_btn` (nur sichtbar bei WebAuthn,
/// Klick ruft `add_passkey` in `add_passkey.rs` auf) und Körper je nach
/// `passkeys`: Fehlerkarte mit "Erneut versuchen", Hinweis ohne
/// WebAuthn, Leerzustand oder Liste.
pub fn passkeys_card(ctx: &AccountCtx, passkeys: &PasskeysResult) -> View {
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
        let btn = ctx.add_key_btn.clone();
        let click_btn = btn.clone();
        let reload = ctx.reload.clone();
        Some(btn.view_opts(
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

    let intro = el("p")
        .class("card-body")
        .class("quiet")
        .class("small")
        .child("Ein Passkey ersetzt nach dem Passwort den Code aus der Authenticator-App – bestätigt per Fingerabdruck, Gesicht, Geräte-PIN oder Sicherheitsschlüssel. Der Code funktioniert weiterhin als Rückfall.")
        .build();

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
        PasskeysResult::Loaded(_) if !supported => el("p")
            .class("card-body")
            .class("quiet")
            .child("Dieser Browser unterstützt keine Passkeys. In einem aktuellen Browser lässt sich hier ein Passkey hinzufügen.")
            .build(),
        PasskeysResult::Loaded(v) if v.is_empty() => empty_el("Noch kein Passkey eingerichtet.", None),
        PasskeysResult::Loaded(v) => {
            let rows: Vec<View> = v
                .iter()
                .map(|k| passkey_row(k, ctx.reload.clone()))
                .collect();
            el("ul").class("rows").class("passkeys").children(rows).build()
        }
    };

    card(&title, add_btn, vec![intro, body])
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

    let main = el("div")
        .class("main")
        .child(el("span").child(shown).build())
        .child(el("span").class("dim").class("small").child(fragment(when)).build())
        .build();

    el("li")
        .class("row2")
        .attr("data-key", format!("pk:{id}"))
        .child(main)
        .child(el("div").class("side").child(rm_view).build())
        .build()
}

/// Bestätigungsdialog, dann `busy`: `DELETE passkeys/{id}`, Toast
/// "Passkey entfernt", neu laden (app.js 2659-2667).
pub async fn remove_passkey(btn: Btn, key: Value, reload: Reload) {
    let name = key.s("name");
    let body = el("p")
        .child(el("strong").child(name).build())
        .child(" wird entfernt. Danach gilt beim Anmelden wieder der Code aus der Authenticator-App.")
        .build();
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
