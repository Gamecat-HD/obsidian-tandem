//! Zustand- und Server-Karte (app.js 1312-1341 Hinweise + Zustand,
//! 1360-1370 Server-Karte aus `renderOverview`).
use super::ctx::OverviewCtx;
use crate::core::fmt::{fmt_abs, fmt_bytes, fmt_duration, plural};
use crate::core::http::enc;
use crate::core::json::J;
use crate::core::region::alive;
use crate::core::task::{spawn, BoxFut};
use crate::shared::backup_state::backup_now_async;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::widgets::card;
use lumen::{el, View};

/// Einfacher Link (`a[href]` mit Text).
fn link(href: String, text: String) -> View {
    el("a").attr("href", href).child(text).build()
}

/// Punkt vor einem Wert (`span.tone …`, `aria-hidden`).
fn tone_span(tone: &str) -> View {
    el("span")
        .class("tone")
        .class(tone)
        .attr("aria-hidden", "true")
        .build()
}

/// Leerer Text wird zu "–" (wie `esc(x) || '–'` im JS).
fn dash(s: String) -> String {
    if s.is_empty() {
        "–".to_string()
    } else {
        s
    }
}

/// Knopf "Jetzt sichern" (`btn sm`): startet die Sicherung und laedt danach neu.
fn backup_button(ctx: &OverviewCtx) -> View {
    let btn = Btn::new("Jetzt sichern");
    let btn_click = btn.clone();
    let ctx_click = ctx.clone();
    btn.view_opts(
        Kind::Tonal,
        BtnOpts {
            small: true,
            ..Default::default()
        },
        move || {
            let btn = btn_click.clone();
            let ctx = ctx_click.clone();
            let alive = alive();
            spawn(async move {
                let _ = backup_now_async(
                    &btn,
                    Some(Box::new(move |_| -> BoxFut<()> {
                        Box::pin(async move {
                            if alive.get() {
                                ctx.reload_async().await;
                            }
                        })
                    })),
                )
                .await;
            });
        },
    )
}

/// Hinweis-Zeilen (`notes`): Vaults ohne Mitglieder, alte Geraete,
/// gesperrte Geraete, fehlgeschlagene Anmeldungen; ein Sicherungs-Hinweis
/// (`health.warn`) steht an erster Stelle.
pub fn notes_views(ctx: &OverviewCtx) -> Vec<View> {
    let att = ctx.attention();
    let mut notes: Vec<View> = Vec::new();

    for v in att.a("vaultsWithoutMembers") {
        let id = v.s("id");
        let name = v.s("name");
        let label = if !name.is_empty() { name } else { id.clone() };
        notes.push(
            el("li")
                .child("Vault ")
                .child(link(
                    format!("#/vault/{}/_members", enc(&id)),
                    format!("\u{201e}{label}\u{201c}"),
                ))
                .child(" hat keine Mitglieder")
                .build(),
        );
    }

    let stale = att.a("staleDevices");
    if !stale.is_empty() {
        let detail: Vec<String> = stale
            .iter()
            .take(3)
            .map(|s| {
                let device = s.s("device");
                let device = if device.is_empty() {
                    "ohne Namen".to_string()
                } else {
                    device
                };
                let name = s.s("name");
                let person = if !name.is_empty() {
                    name
                } else {
                    s.s("user")
                };
                format!("{device} \u{b7} {person}")
            })
            .collect();
        let ellipsis = if stale.len() > 3 { ", \u{2026}" } else { "" };
        notes.push(
            el("li")
                .child(link(
                    "#/users".to_string(),
                    plural(stale.len() as f64, "Gerät", "Geräte"),
                ))
                .child(" seit über 30 Tagen nicht verbunden")
                .child(
                    el("span")
                        .class("dim")
                        .child(format!(" ({}{ellipsis})", detail.join(", ")))
                        .build(),
                )
                .build(),
        );
    }

    let revoked = att.f("revokedDevices");
    if revoked > 0.0 {
        notes.push(
            el("li")
                .child(link(
                    "#/users".to_string(),
                    plural(revoked, "gesperrtes Gerät", "gesperrte Geräte"),
                ))
                .child(" \u{2013} lassen sich unter \u{201e}Personen\u{201c} aufräumen")
                .build(),
        );
    }

    let failed = att.f("failedLogins24h");
    if failed > 0.0 {
        notes.push(
            el("li")
                .child(link(
                    "#/audit?cat=failed&period=1".to_string(),
                    plural(failed, "fehlgeschlagene Anmeldung", "fehlgeschlagene Anmeldungen"),
                ))
                .child(" in 24 h")
                .build(),
        );
    }

    // Sicherungs-Warnung an erste Stelle (`unshift` im JS).
    if let Some(health) = ctx.health() {
        if let Some(warn) = health.warn {
            if !warn.is_empty() {
                notes.insert(
                    0,
                    el("li")
                        .child(warn)
                        .child(" ")
                        .child(link("#/backups".to_string(), "Sicherungen".to_string()))
                        .build(),
                );
            }
        }
    }

    notes
}

/// Karte "Zustand" (`section.card.state`): Server, Sicherung (mit
/// Knopf "Jetzt sichern", wenn der Sicherungs-Zustand nicht ok ist), Hinweise.
pub fn state_card(ctx: &OverviewCtx) -> View {
    let health = ctx.health();

    let server_text = match ctx.uptime_secs() {
        Some(up) => format!("Läuft seit {}", fmt_duration(up)),
        None => "Läuft".to_string(),
    };
    let version = dash(ctx.version());
    let ram = ctx
        .rss_bytes()
        .map(fmt_bytes)
        .unwrap_or_else(|| "–".to_string());

    let backup_inner: Vec<View> = match &health {
        Some(h) => {
            let mut sub = el("div").class("sub");
            if h.tone != "ok" {
                sub = sub.class(h.tone);
            }
            let mut inner = vec![
                el("div")
                    .class("v")
                    .child(tone_span(h.tone))
                    .child(h.text.clone())
                    .build(),
                sub.child(h.sub.clone()).build(),
            ];
            if h.tone != "ok" {
                inner.push(backup_button(ctx));
            }
            inner
        }
        None => vec![el("div").class("v").class("dim").child("–").build()],
    };

    let notes = notes_views(ctx);
    let notes_total = notes.len();
    let notes_inner: Vec<View> = if notes_total == 0 {
        vec![el("div")
            .class("v")
            .child(tone_span("ok"))
            .child("Keine")
            .build()]
    } else {
        let count_text = if notes_total == 1 {
            "1 Hinweis".to_string()
        } else {
            format!("{notes_total} Hinweise")
        };
        let mut inner = vec![
            el("div")
                .class("v")
                .child(tone_span("warn"))
                .child(count_text)
                .build(),
            el("ul")
                .class("notes")
                .children(notes.into_iter().take(5).collect::<Vec<View>>())
                .build(),
        ];
        if notes_total > 5 {
            inner.push(
                el("div")
                    .class("sub")
                    .child(format!("und {} weitere", notes_total - 5))
                    .build(),
            );
        }
        inner
    };

    el("section")
        .class("card")
        .class("state")
        .attr("aria-label", "Zustand")
        .child(
            el("div")
                .class("state-grid")
                .child(
                    el("div")
                        .class("cell")
                        .child(el("div").class("l").child("Server").build())
                        .child(
                            el("div")
                                .class("v")
                                .child(tone_span("ok"))
                                .child(server_text)
                                .build(),
                        )
                        .child(
                            el("div")
                                .class("sub")
                                .child(format!("Version {version} \u{b7} {ram} RAM"))
                                .build(),
                        )
                        .build(),
                )
                .child(
                    el("div")
                        .class("cell")
                        .child(
                            el("div")
                                .class("l")
                                .child(link("#/backups".to_string(), "Sicherung".to_string()))
                                .build(),
                        )
                        .children(backup_inner)
                        .build(),
                )
                .child(
                    el("div")
                        .class("cell")
                        .child(el("div").class("l").child("Hinweise").build())
                        .children(notes_inner)
                        .build(),
                )
                .build(),
        )
        .build()
}

/// Karte "Server": Version, Laufzeit, Arbeitsspeicher, Speicher, Inhalt.
pub fn server_card(ctx: &OverviewCtx) -> View {
    let store = ctx.store();
    let version = dash(ctx.version());
    let uptime_text = ctx
        .uptime_secs()
        .map(fmt_duration)
        .unwrap_or_else(|| "–".to_string());
    let started = ctx.started_at();
    let has_started = started.is_finite() && started != 0.0;
    let since = if has_started {
        Some(
            el("span")
                .class("dim")
                .child(format!(" \u{b7} seit {}", fmt_abs(started, false)))
                .build(),
        )
    } else {
        None
    };
    let ram = ctx
        .rss_bytes()
        .map(fmt_bytes)
        .unwrap_or_else(|| "–".to_string());
    let storage = format!(
        "{} Datenbank \u{b7} {} Anhänge",
        fmt_bytes(ctx.db_bytes()),
        fmt_bytes(store.f("blob_bytes"))
    );

    let kv: Vec<View> = vec![
        el("dt").child("Version").build(),
        el("dd")
            .child(el("code").child(version).build())
            .build(),
        el("dt").child("Laufzeit").build(),
        el("dd").child(uptime_text).child_opt(since).build(),
        el("dt").child("Arbeitsspeicher").build(),
        el("dd").child(ram).build(),
        el("dt").child("Speicher").build(),
        el("dd").child(storage).build(),
        el("dt").child("Inhalt").build(),
        el("dd")
            .child(link(
                "#/users".to_string(),
                plural(store.f("users"), "Person", "Personen"),
            ))
            .child(" \u{b7} ")
            .child(link(
                "#/vaults".to_string(),
                plural(store.f("spaces"), "Vault", "Vaults"),
            ))
            .child(" \u{b7} ")
            .child(plural(store.f("docs"), "Dokument", "Dokumente"))
            .child(" \u{b7} ")
            .child(plural(store.f("blobs"), "Anhang", "Anhänge"))
            .build(),
    ];

    card(
        "Server",
        None,
        vec![el("div")
            .class("card-body")
            .child(el("dl").class("kv").children(kv).build())
            .build()],
    )
}
