//! Karten "Gerade online" und "Zuletzt geaendert" (app.js 1343-1355)
//! samt Zeile fuer eine Online-Person (`onlineRow`, app.js 1374-1387).
use super::ctx::{now_secs, OverviewCtx};
use crate::core::fmt::{fmt_abs, fmt_ms, fmt_num, fmt_span};
use crate::core::http::enc;
use crate::core::json::J;
use crate::core::util::{dirname, display_name};
use crate::state::space_name;
use crate::ui::page::empty_el;
use crate::ui::widgets::{card, color_dot, time_el, TimeOpts};
use lumivy::{fragment, view, View};
use serde_json::Value;

/// Ein Dateilink in der Online-Zeile (app.js 1376).
fn online_file_link(f: &Value) -> View {
    let space = f.s("space");
    let doc = f.s("doc");
    let path = f.s("path");
    let href = format!("#/vault/{}/{}", enc(&space), enc(&doc));
    // `${esc(f.path) || f.doc} · ${spaceName(f.space)}`
    let title_name = if path.is_empty() { doc.clone() } else { path.clone() };
    let title = format!("{} · {}", title_name, space_name(&space, None));
    let label = if f.b("path") {
        display_name(&path)
    } else {
        doc
    };
    view! { <a href={href} title={title}>{label}</a> }
}

/// Eintrag aus `d.online` (user/name/color/device, files[{space,doc,path}],
/// rttMs, since) als `li.row2`.
pub fn online_row(o: &Value) -> View {
    // (Array.isArray(o.files) ? o.files : []).filter((f) => f && f.doc)
    let files: Vec<View> = o
        .a("files")
        .iter()
        .filter(|f| f.b("doc"))
        .map(online_file_link)
        .collect();

    let user = o.s("user");
    let name = if o.b("name") { o.s("name") } else { user.clone() };
    let device = o.s("device");
    let device_text = if device.is_empty() {
        "Gerät ohne Namen".to_string()
    } else {
        device
    };

    let slow = o.f("rttMs") > 300.0;
    let top = view! {
        <span>
            {color_dot(o.so("color").as_deref(), None)}
            <span title={user}>{name}</span>
            <span class="dim">{format!(" · {}", device_text)}</span>
            {slow.then(|| view! {
                <span class="warn-text">{format!(" · {}", fmt_ms(o.f("rttMs")))}</span>
            })}
        </span>
    };

    let count = files.len();
    let files_span = if count == 0 {
        view! { <span class="dim small ell">"Keine Datei geöffnet"</span> }
    } else {
        let mut shown: Vec<View> = vec![lumivy::text("Geöffnet: ")];
        for (i, link) in files.into_iter().take(2).enumerate() {
            if i > 0 {
                shown.push(lumivy::text(", "));
            }
            shown.push(link);
        }
        if count > 2 {
            shown.push(lumivy::text(format!(" und {} weitere", count - 2)));
        }
        view! { <span class="dim small ell">{fragment(shown)}</span> }
    };

    let side = if o.b("since") {
        let since = o.f("since");
        Some(view! {
            <span class="dim" title={fmt_abs(since, true)}>
                {format!("seit {}", fmt_span(now_secs() - since))}
            </span>
        })
    } else {
        None
    };

    view! {
        <li class="row2">
            <div class="main">{top}{files_span}</div>
            <div class="side">{side}</div>
        </li>
    }
}

/// Karte "Gerade online": Liste der Online-Personen oder Leerzustand.
pub fn online_card(ctx: &OverviewCtx) -> View {
    let online = ctx.online();
    let title = if online.is_empty() {
        "Gerade online".to_string()
    } else {
        format!("Gerade online ({})", fmt_num(online.len() as f64))
    };
    let body = if online.is_empty() {
        vec![empty_el("Niemand verbunden", None)]
    } else {
        let rows: Vec<View> = online.iter().map(online_row).collect();
        vec![view! { <ul class="rows">{rows}</ul> }]
    };
    card(&title, None, body)
}

/// Karte "Zuletzt geaendert": bis zu 6 Eintraege aus `stats24.recent`
/// (space/doc/path/updated) oder Leer-/Fehlerzustand.
pub fn recent_card(ctx: &OverviewCtx) -> View {
    let extra = view! { <a href="#/stats">"Alle"</a> };
    let body = match ctx.recent() {
        None => vec![empty_el("Nicht verfügbar", None)],
        Some(recent) if recent.is_empty() => {
            vec![empty_el("In den letzten 24 Stunden nichts geändert", None)]
        }
        Some(recent) => {
            let rows: Vec<View> = recent
                .iter()
                .take(6)
                .map(|r| {
                    let path = r.s("path");
                    let doc = r.s("doc");
                    let space = r.s("space");
                    let path_or_doc = if path.is_empty() {
                        doc.clone()
                    } else {
                        path.clone()
                    };
                    let href = format!("#/vault/{}/{}", enc(&space), enc(&doc));
                    // [dirname(esc(r.path)), spaceName(String(r.space))].filter(Boolean).join(' · ')
                    let parts: Vec<String> = [dirname(&path), space_name(&space, None)]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect();
                    let main = view! {
                        <div class="main">
                            <a class="file-link" href={href} title={path}>{display_name(&path_or_doc)}</a>
                            <span class="dim small ell">{parts.join(" · ")}</span>
                        </div>
                    };
                    let side = view! {
                        <div class="side">
                            {time_el(
                                r.f("updated"),
                                TimeOpts {
                                    with_sec: false,
                                    rel: true,
                                },
                            )}
                        </div>
                    };
                    view! { <li class="row2">{main}{side}</li> }
                })
                .collect();
            vec![view! { <ul class="rows">{rows}</ul> }]
        }
    };
    card("Zuletzt geändert", Some(extra), body)
}
