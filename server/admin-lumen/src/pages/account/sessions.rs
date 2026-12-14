//! Karte "Sitzungen" (app.js 2605-2611, Teil von `viewAccount`) und
//! "Andere Sitzungen beenden" (app.js 2622-2627, Handler aus `viewAccount`).
use crate::core::fmt::{fmt_num, plural};
use crate::core::http::post;
use crate::core::json::J;
use crate::core::task::spawn;
use crate::core::util::ua_label;
use crate::pages::account::ctx::{AccountCtx, AccountData, Reload};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{badge, card, time_el, TimeOpts};
use lumen::{el, View};
use serde_json::Value;

/// `<section class="card">` "Sitzungen (n)" mit Liste und dem
/// Beenden-Knopf aus `ctx.end_btn` (Zustand aus `ctx.apply_loaded`,
/// Klick ruft `end_other_sessions` auf).
pub fn sessions_card(ctx: &AccountCtx, data: &AccountData) -> View {
    // Tooltip statisch beim Kartenbau lesen (Karte wird pro Laden neu
    // gebaut); leer bedeutet kein Titel-Attribut.
    let title_raw = ctx.end_btn_title.get_untracked();
    let title = if title_raw.is_empty() {
        None
    } else {
        Some(title_raw)
    };
    let click_btn = ctx.end_btn.clone();
    let click_reload = ctx.reload.clone();
    let end_view = ctx.end_btn.view_opts(
        Kind::Tonal,
        BtnOpts {
            small: true,
            title,
            ..Default::default()
        },
        move || {
            let btn = click_btn.clone();
            let reload = click_reload.clone();
            spawn(async move {
                end_other_sessions(btn, reload).await;
            });
        },
    );

    let rows: Vec<View> = data.sessions.iter().map(session_row).collect();
    let list = el("ul").class("rows sessions").children(rows).build();

    card(
        &format!("Sitzungen ({})", fmt_num(data.sessions.len() as f64)),
        Some(end_view),
        vec![list],
    )
}

/// Eine Sitzungszeile (`<li class="row2">`, app.js 2607-2611).
fn session_row(s: &Value) -> View {
    let agent = s.s("agent");
    let mut head = el("span")
        .attr("title", agent.as_str())
        .child(ua_label(&agent));
    if s.b("current") {
        head = head.child(badge("diese Sitzung", Some("accent")));
    }
    let head = head.build();

    let mut detail = el("span")
        .class("dim small")
        .child("zuletzt aktiv ")
        .child(time_el(
            s.f("lastSeen"),
            TimeOpts {
                rel: true,
                ..Default::default()
            },
        ))
        .child(" · begonnen ")
        .child(time_el(
            s.f("created"),
            TimeOpts {
                with_sec: false,
                rel: false,
            },
        ));
    let ip = s.s("ip");
    if !ip.is_empty() && ip != "direkt" {
        detail = detail
            .child(" · ")
            .child(el("code").child(ip).build());
    }
    let detail = detail.build();

    el("li")
        .class("row2")
        .child(
            el("div")
                .class("main")
                .child(head)
                .child(detail)
                .build(),
        )
        .build()
}

/// `busy`: `POST sessions/end-others`, Toast mit `plural(ended, …)`,
/// dann neu laden (app.js 2622-2627).
pub async fn end_other_sessions(btn: Btn, reload: Reload) {
    btn.busy(None, async move {
        // Fehler-Toast zeigt `post` (`api` ohne `quiet`) schon; wie im JS
        // danach abbrechen (kein OK-Toast, kein Reload).
        let r = match post("sessions/end-others", serde_json::json!({})).await {
            Ok(r) => r,
            Err(_) => return,
        };
        // Fehlendes/`null`-`ended` ist NaN (`J::f`) und zählt wie 0.
        let n = r.f("ended");
        if n.is_finite() && n > 0.0 {
            toast(
                &format!("{} beendet", plural(n, "Sitzung", "Sitzungen")),
                ToastKind::Ok,
            );
        } else {
            toast("Keine anderen Sitzungen aktiv", ToastKind::Ok);
        }
        (reload)().await;
    })
    .await;
}
