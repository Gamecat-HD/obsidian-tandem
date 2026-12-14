//! Karte "Angemeldet" (app.js 2595-2604, Teil von `viewAccount`) und
//! Abmelden (app.js 2628-2639, Handler aus `viewAccount`).
use crate::core::fmt::fmt_when;
use crate::core::http::{api, Method, Opts};
use crate::core::json::J;
use crate::core::region::alive;
use crate::core::task::spawn;
use crate::pages::account::ctx::{session_latest_expiry, setup_cmd, AccountCtx, AccountData};
use crate::ui::btn::{copy_button, Btn, BtnOpts, Kind};
use crate::ui::widgets::{card, color_dot, name_with_id};
use js_sys::Date;
use lumen::{el, View};
use wasm_bindgen::JsValue;

/// ISO-8601 wie `new Date(t * 1000).toISOString()` (JS: `t` in Sekunden).
/// Ungültige Zeiten (außerhalb des JS-Date-Bereichs) ergeben "" statt zu
/// werfen, wie es `toISOString` auf einem ungültigen Datum täte.
fn iso_string(t: f64) -> String {
    let ms = t * 1000.0;
    if !ms.is_finite() || ms.abs() > 8.64e15 {
        return String::new();
    }
    let ms_value = JsValue::from_f64(ms);
    Date::new(&ms_value)
        .to_iso_string()
        .as_string()
        .unwrap_or_default()
}

/// `<section class="card">` "Angemeldet" mit Person, Sitzungsende und
/// Einrichtungs-Befehl (inkl. Kopier-Knopf). Der Abmelde-Knopf kommt
/// aus `ctx.logout_btn` und ruft `logout` auf.
pub fn profile_card(ctx: &AccountCtx, data: &AccountData) -> View {
    let user_id = data.user.s("id");
    let user_name = data.user.s("name");
    // JS `u.name || u.id`: leerer Name fällt auf die Kennung zurück.
    let display_name = if user_name.is_empty() {
        user_id.clone()
    } else {
        user_name
    };
    let color = data.user.so("color");
    let cmd = setup_cmd(&user_id);

    // Abmelde-Knopf (`btn sm` = Tonal, klein) im Kartenkopf.
    let logout_btn = ctx.logout_btn.clone();
    let alive_tok = alive();
    let logout_view = ctx.logout_btn.view_opts(
        Kind::Tonal,
        BtnOpts {
            small: true,
            ..Default::default()
        },
        move || {
            let btn = logout_btn.clone();
            let alive_tok = alive_tok.clone();
            spawn(async move {
                if !alive_tok.get() {
                    return;
                }
                logout(btn).await;
            });
        },
    );

    // Person: Farbpunkt + Name mit Kennung.
    let person_dd = el("dd")
        .child(color_dot(color.as_deref(), None))
        .child(name_with_id(&display_name, &user_id))
        .build();

    // Sitzung: fester Text, optional spätestes Ende der aktuellen Sitzung.
    let mut session_dd = el("dd").child("endet nach 30 min ohne Aktivität");
    if let Some(t) = session_latest_expiry(&data.sessions) {
        session_dd = session_dd.child(", spätestens ").child(
            el("time")
                .attr("datetime", iso_string(t))
                .child(fmt_when(t))
                .build(),
        );
    }
    let session_dd = session_dd.build();

    // Passwort, Authenticator: Einrichtungs-Befehl mit Kopier-Knopf.
    let password_dd = el("dd")
        .child(el("div").child("Neu einrichten per Einmal-Link:").build())
        .child(
            el("div")
                .class("cmd")
                .child(el("code").child(cmd.clone()).build())
                .child(copy_button(
                    "Kopieren",
                    cmd,
                    Kind::Tonal,
                    BtnOpts {
                        small: true,
                        ..Default::default()
                    },
                ))
                .build(),
        )
        .child(
            el("div")
                .class("dim")
                .class("small")
                .child("Der alte Zugang gilt bis zum Abschluss, danach enden alle Sitzungen.")
                .build(),
        )
        .build();

    let body = el("div")
        .class("card-body")
        .child(
            el("dl")
                .class("kv")
                .children(vec![
                    el("dt").child("Person").build(),
                    person_dd,
                    el("dt").child("Sitzung").build(),
                    session_dd,
                    el("dt").child("Passwort, Authenticator").build(),
                    password_dd,
                ])
                .build(),
        )
        .build();

    card("Angemeldet", Some(logout_view), vec![body])
}

/// Abmelden: erst `confirm_leave`, dann `busy` mit `POST logout`
/// (`noAuth`, `quiet`, Fehler egal), Zustand zurücksetzen, Hauptbereich
/// leeren, Anmeldung erzwingen und neu rendern (app.js 2629-2638).
pub async fn logout(btn: Btn) {
    if !crate::ui::dialog::confirm_leave().await {
        return;
    }
    btn.busy(None, async move {
        let _ = api(
            "logout",
            Opts {
                method: Method::Post,
                no_auth: true,
                quiet: true,
                ..Default::default()
            },
        )
        .await;
        crate::state::set_dirty(None, None);
        crate::state::set_me(None);
        // JS setzt zusätzlich `vaultCtx = null` – kein Gegenstück im
        // Rust-Zustand (siehe Bericht/NEEDS).
        crate::router::main_region().clear();
        crate::auth::overlay::require_login("logout").await;
        crate::router::render();
    })
    .await;
}
