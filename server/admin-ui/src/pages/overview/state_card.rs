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
use lumivy::{el, view, View};

/// Einfacher Link (`a[href]` mit Text).
fn link(href: String, text: String) -> View {
    view! { <a href={href}>{text}</a> }
}

/// Punkt vor einem Wert (`span.tone …`, `aria-hidden`).
fn tone_span(tone: &str) -> View {
    view! { <span class="tone" class={tone} aria-hidden="true"></span> }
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
        notes.push(view! {
            <li>
                "Vault "
                {link(
                    format!("#/vault/{}/_members", enc(&id)),
                    format!("\u{201e}{label}\u{201c}"),
                )}
                " hat keine Mitglieder"
            </li>
        });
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
        notes.push(view! {
            <li>
                {link(
                    "#/users".to_string(),
                    plural(stale.len() as f64, "Gerät", "Geräte"),
                )}
                " seit über 30 Tagen nicht verbunden"
                <span class="dim">{format!(" ({}{ellipsis})", detail.join(", "))}</span>
            </li>
        });
    }

    let revoked = att.f("revokedDevices");
    if revoked > 0.0 {
        notes.push(view! {
            <li>
                {link(
                    "#/users".to_string(),
                    plural(revoked, "gesperrtes Gerät", "gesperrte Geräte"),
                )}
                " \u{2013} lassen sich unter \u{201e}Personen\u{201c} aufräumen"
            </li>
        });
    }

    let failed = att.f("failedLogins24h");
    if failed > 0.0 {
        notes.push(view! {
            <li>
                {link(
                    "#/audit?cat=failed&period=1".to_string(),
                    plural(failed, "fehlgeschlagene Anmeldung", "fehlgeschlagene Anmeldungen"),
                )}
                " in 24 h"
            </li>
        });
    }

    // Sicherungs-Warnung an erste Stelle (`unshift` im JS).
    if let Some(health) = ctx.health() {
        if let Some(warn) = health.warn {
            if !warn.is_empty() {
                notes.insert(
                    0,
                    view! {
                        <li>
                            {warn}
                            " "
                            {link("#/backups".to_string(), "Sicherungen".to_string())}
                        </li>
                    },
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
                view! {
                    <div class="v">
                        {tone_span(h.tone)}
                        {h.text.clone()}
                    </div>
                },
                sub.child(h.sub.clone()).build(),
            ];
            if h.tone != "ok" {
                inner.push(backup_button(ctx));
            }
            inner
        }
        None => vec![view! { <div class="v dim">"–"</div> }],
    };

    let notes = notes_views(ctx);
    let notes_total = notes.len();
    let notes_inner: Vec<View> = if notes_total == 0 {
        vec![view! {
            <div class="v">
                {tone_span("ok")}
                "Keine"
            </div>
        }]
    } else {
        let count_text = if notes_total == 1 {
            "1 Hinweis".to_string()
        } else {
            format!("{notes_total} Hinweise")
        };
        let mut inner = vec![
            view! {
                <div class="v">
                    {tone_span("warn")}
                    {count_text}
                </div>
            },
            view! {
                <ul class="notes">
                    {notes.into_iter().take(5).collect::<Vec<View>>()}
                </ul>
            },
        ];
        if notes_total > 5 {
            inner.push(view! {
                <div class="sub">{format!("und {} weitere", notes_total - 5)}</div>
            });
        }
        inner
    };

    view! {
        <section class="card state" aria-label="Zustand">
            <div class="state-grid">
                <div class="cell">
                    <div class="l">"Server"</div>
                    <div class="v">
                        {tone_span("ok")}
                        {server_text}
                    </div>
                    <div class="sub">{format!("Version {version} \u{b7} {ram} RAM")}</div>
                </div>
                <div class="cell">
                    <div class="l">{link("#/backups".to_string(), "Sicherung".to_string())}</div>
                    {backup_inner}
                </div>
                <div class="cell">
                    <div class="l">"Hinweise"</div>
                    {notes_inner}
                </div>
            </div>
        </section>
    }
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
        Some(view! {
            <span class="dim">{format!(" \u{b7} seit {}", fmt_abs(started, false))}</span>
        })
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
        view! { <dt>"Version"</dt> },
        view! { <dd><code>{version}</code></dd> },
        view! { <dt>"Laufzeit"</dt> },
        view! { <dd>{uptime_text}{since}</dd> },
        view! { <dt>"Arbeitsspeicher"</dt> },
        view! { <dd>{ram}</dd> },
        view! { <dt>"Speicher"</dt> },
        view! { <dd>{storage}</dd> },
        view! { <dt>"Inhalt"</dt> },
        view! {
            <dd>
                {link(
                    "#/users".to_string(),
                    plural(store.f("users"), "Person", "Personen"),
                )}
                " \u{b7} "
                {link(
                    "#/vaults".to_string(),
                    plural(store.f("spaces"), "Vault", "Vaults"),
                )}
                " \u{b7} "
                {plural(store.f("docs"), "Dokument", "Dokumente")}
                " \u{b7} "
                {plural(store.f("blobs"), "Anhang", "Anhänge")}
            </dd>
        },
    ];

    card(
        "Server",
        None,
        vec![view! {
            <div class="card-body">
                <dl class="kv">{kv}</dl>
            </div>
        }],
    )
}
