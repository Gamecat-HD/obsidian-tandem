//! Karten-Rahmen und die Tabellen der Statistik (app.js 4736-4740
//! `chartCard`; app.js 4607-4658 in `renderStats`): Nutzung nach
//! Person/Vault, Geräte jetzt, zuletzt geändert.
use crate::core::fmt::{fmt_bytes, fmt_ms, fmt_num};
use crate::core::http::enc;
use crate::core::json::J;
use crate::core::region::{on_cleanup, Region};
use crate::core::util::{dirname, display_name};
use crate::pages::stats::ctx::{num_or, user_info};
use crate::state::space_name;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::page::empty_el;
use crate::ui::widgets::{
    card, color_dot, name_with_id, table, th, time_el, Th, TableOpts, TimeOpts,
};
use lumen::{el, fragment, text, View};
use serde_json::Value;

/// `chartCard(title, chartEl, note)` (app.js 4736-4740): Kartenrahmen
/// `card chart-card` mit Kopf, Körper und optionaler Fußnotiz (`cap`).
pub fn chart_card(title: &str, chart: View, note: Option<&str>) -> View {
    let mut body: Vec<View> = vec![chart];
    // JS: `note ? h('p', …) : null` (leerer String = keine Notiz).
    if let Some(note) = note.filter(|n| !n.is_empty()) {
        body.push(
            el("p")
                .class("dim")
                .class("small")
                .class("cap")
                .child(note.to_string())
                .build(),
        );
    }
    el("section")
        .class("card")
        .class("chart-card")
        .child(
            el("div")
                .class("card-head")
                .child(el("h2").child(title.to_string()).build())
                .build(),
        )
        .child(el("div").class("card-body").children(body).build())
        .build()
}

/// Tabellenkopf der Nutzungs-Ranglisten (app.js 4624/4628).
fn usage_headers(first: &str) -> Vec<Th> {
    vec![
        th(first),
        Th {
            text: "Änderungen".to_string(),
            class: Some("num".to_string()),
            sr: None,
        },
        Th {
            text: String::new(),
            class: Some("usage hide-sm".to_string()),
            sr: Some("Anteil".to_string()),
        },
    ]
}

/// Zeilen einer Nutzungs-Rangliste (app.js 4613-4622): Label, Anzahl und
/// Balken (`track`/`bar s1`, Breite aus dem Maximum der Liste).
fn usage_rows(list: &[Value], label: impl Fn(&Value) -> View) -> Vec<View> {
    let max = list.iter().map(|r| num_or(r, "updates")).fold(0.0, f64::max);
    list.iter()
        .map(|r| {
            let n = num_or(r, "updates");
            let pct = if max > 0.0 {
                (n / max * 100.0).max(2.0)
            } else {
                0.0
            };
            let bar = el("span")
                .class("bar")
                .class("s1")
                .attr("style", format!("width:{}%", pct))
                .build();
            el("tr")
                .child(el("td").child(label(r)).build())
                .child(el("td").class("num").child(fmt_num(n)).build())
                .child(
                    el("td")
                        .class("usage")
                        .class("hide-sm")
                        .child(
                            el("span")
                                .class("track")
                                .attr("aria-hidden", "true")
                                .child(bar)
                                .build(),
                        )
                        .build(),
                )
                .build()
        })
        .collect()
}

/// Nutzung nach Person und Vault (app.js 4607-4630): zwei Karten
/// nebeneinander, Balkenbreite aus dem Maximum der Liste, Person mit
/// Link/Farbpunkt (`user_info` aus `ctx.rs`), Vault-Link auf `#/vault/…`.
pub fn usage_cards(s: &Value, users: &[Value], spaces: &[Value]) -> View {
    let user_list = s.a("users");
    let person_rows = usage_rows(&user_list, |r| {
        let id = r.s("id");
        let info = user_info(users, &id);
        if info.admin {
            el("span").class("dim").child(info.name).build()
        } else if info.known {
            el("a")
                .class("plain-link")
                .attr("href", format!("#/users/{}", enc(&id)))
                .child(color_dot(info.color.as_deref(), None))
                .child(name_with_id(&info.name, &id))
                .build()
        } else {
            name_with_id(&info.name, &id)
        }
    });
    let person_card = card(
        "Nutzung nach Person",
        None,
        vec![table(
            usage_headers("Person"),
            person_rows,
            TableOpts {
                empty: Some("Keine Änderungen im Zeitraum".to_string()),
                caption: Some("Nutzung nach Person".to_string()),
                ..Default::default()
            },
        )],
    );

    let space_list = s.a("spaces");
    let vault_rows = usage_rows(&space_list, |r| {
        let id = r.s("id");
        let name = space_name(&id, Some(spaces));
        el("a")
            .class("row-link")
            .attr("href", format!("#/vault/{}", enc(&id)))
            .child(name_with_id(&name, &id))
            .build()
    });
    let vault_card = card(
        "Nutzung nach Vault",
        None,
        vec![table(
            usage_headers("Vault"),
            vault_rows,
            TableOpts {
                empty: Some("Keine Änderungen im Zeitraum".to_string()),
                caption: Some("Nutzung nach Vault".to_string()),
                ..Default::default()
            },
        )],
    );

    el("div")
        .class("grid-2")
        .children(vec![person_card, vault_card])
        .build()
}

/// Eine Geräte-Zeile (app.js 4634-4643).
fn device_row(d: &Value) -> View {
    let user = d.s("user");
    let raw_name = d.s("name");
    let name = if raw_name.is_empty() {
        user.clone()
    } else {
        raw_name
    };
    let raw_device = d.s("device");
    let device_text = if raw_device.is_empty() {
        "Gerät ohne Namen".to_string()
    } else {
        raw_device
    };
    // JS: `d.rttMs != null ? fmtMs(d.rttMs) : '–'`.
    let ping = if d.has("rttMs") {
        fmt_ms(d.f("rttMs"))
    } else {
        "–".to_string()
    };

    // Geöffnete Dateien (nur Einträge mit `doc`), Trenner ", " (JS `frag`).
    let files: Vec<Value> = d
        .a("files")
        .into_iter()
        .filter(|f| f.b("doc"))
        .collect();
    let opened: View = if files.is_empty() {
        el("span").class("dim").child("–").build()
    } else {
        let mut parts: Vec<View> = Vec::new();
        for (i, f) in files.iter().enumerate() {
            if i > 0 {
                parts.push(text(", "));
            }
            let space = f.s("space");
            let doc = f.s("doc");
            let path = f.s("path");
            let title = if path.is_empty() {
                doc.clone()
            } else {
                path.clone()
            };
            let label = if path.is_empty() {
                doc.clone()
            } else {
                display_name(&path)
            };
            parts.push(
                el("a")
                    .attr(
                        "href",
                        format!("#/vault/{}/{}", enc(&space), enc(&doc)),
                    )
                    .attr("title", title)
                    .child(label)
                    .build(),
            );
        }
        fragment(parts)
    };

    el("tr")
        .child(
            el("td")
                .child(color_dot(d.so("color").as_deref(), None))
                .child(el("span").attr("title", user).child(name).build())
                .child(
                    el("div")
                        .class("dim")
                        .class("small")
                        .child(device_text)
                        .build(),
                )
                .build(),
        )
        .child(el("td").class("num").child(ping).build())
        .child(
            el("td")
                .class("num")
                .class("hide-sm")
                .child(fmt_bytes(d.f("bytesIn")))
                .build(),
        )
        .child(
            el("td")
                .class("num")
                .class("hide-sm")
                .child(fmt_bytes(d.f("bytesOut")))
                .build(),
        )
        .child(el("td").class("num").child(fmt_num(d.f("updates"))).build())
        .child(
            el("td")
                .class("hide-sm")
                .child(time_el(
                    d.f("since"),
                    TimeOpts {
                        rel: true,
                        ..Default::default()
                    },
                ))
                .build(),
        )
        .child(el("td").child(opened).build())
        .build()
}

/// "Geräte jetzt" (app.js 4632-4644): verbundene Geräte aus `s.devices`
/// (Ping, Verkehr, Änderungen, verbunden seit, geöffnete Dateien).
pub fn devices_card(devices: &[Value]) -> View {
    let title = format!(
        "Geräte jetzt ({})",
        fmt_num(devices.len() as f64)
    );
    let headers = vec![
        th("Person · Gerät"),
        Th {
            text: "Ping".to_string(),
            class: Some("num".to_string()),
            sr: None,
        },
        Th {
            text: "rein".to_string(),
            class: Some("num hide-sm".to_string()),
            sr: None,
        },
        Th {
            text: "raus".to_string(),
            class: Some("num hide-sm".to_string()),
            sr: None,
        },
        Th {
            text: "Änderungen".to_string(),
            class: Some("num".to_string()),
            sr: None,
        },
        Th {
            text: "Verbunden".to_string(),
            class: Some("hide-sm".to_string()),
            sr: None,
        },
        th("Geöffnet"),
    ];
    let rows: Vec<View> = devices.iter().map(device_row).collect();
    card(
        &title,
        None,
        vec![table(
            headers,
            rows,
            TableOpts {
                empty: Some("Gerade ist kein Gerät verbunden".to_string()),
                caption: Some("Verbundene Geräte".to_string()),
                ..Default::default()
            },
        )],
    )
}

/// Eine Zeile aus `s.recent` (app.js 4649-4652).
fn recent_row(r: &Value, spaces: &[Value]) -> View {
    let path = r.s("path");
    let doc = r.s("doc");
    let space = r.s("space");
    let label_src = if path.is_empty() {
        doc.clone()
    } else {
        path.clone()
    };
    let mut file_cell: Vec<View> = vec![el("a")
        .attr("href", format!("#/vault/{}/{}", enc(&space), enc(&doc)))
        .attr("title", path.clone())
        .child(display_name(&label_src))
        .build()];
    let dir = dirname(&path);
    if !dir.is_empty() {
        file_cell.push(
            el("div")
                .class("dim")
                .class("small")
                .child(dir)
                .build(),
        );
    }
    el("tr")
        .child(el("td").children(file_cell).build())
        .child(
            el("td")
                .child(
                    el("a")
                        .attr("href", format!("#/vault/{}", enc(&space)))
                        .child(space_name(&space, Some(spaces)))
                        .build(),
                )
                .build(),
        )
        .child(
            el("td")
                .child(time_el(
                    r.f("updated"),
                    TimeOpts {
                        rel: true,
                        ..Default::default()
                    },
                ))
                .build(),
        )
        .build()
}

/// Die ersten `n` Zeilen aus `recent` (JS `showN(n)`).
fn recent_rows_n(recent: &[Value], spaces: &[Value], n: usize) -> Vec<View> {
    recent
        .iter()
        .take(n)
        .map(|r| recent_row(r, spaces))
        .collect()
}

/// "Zuletzt geändert" (app.js 4646-4658): zunächst 10 Zeilen aus
/// `s.recent`, Knopf "Alle N anzeigen" ersetzt die Zeilen durch alle
/// und entfernt sich selbst. `spaces` für Vault-Namen (`state::space_name`).
pub fn recent_card(recent: &[Value], spaces: &[Value]) -> View {
    let recent_owned: Vec<Value> = recent.to_vec();
    let spaces_owned: Vec<Value> = spaces.to_vec();
    let body_region = Region::new();
    let extra_region = Region::new();

    // JS `showN(10)` vor der Rückgabe.
    let first = recent_rows_n(&recent_owned, &spaces_owned, 10);
    body_region.set(move || fragment(first));

    if recent_owned.len() > 10 {
        let click_body = body_region.clone();
        let click_extra = extra_region.clone();
        let click_recent = recent_owned.clone();
        let click_spaces = spaces_owned.clone();
        let btn = Btn::new(&format!(
            "Alle {} anzeigen",
            fmt_num(recent_owned.len() as f64)
        ));
        let btn_view = btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                let rows =
                    recent_rows_n(&click_recent, &click_spaces, click_recent.len());
                click_body.set(move || fragment(rows));
                // JS entfernt den Knopf selbst (`e.currentTarget.remove()`).
                // Erst im nächsten Microtask, damit der laufende Klick-Handler
                // nicht samt seinem Listener beim Entfernen gedroppt wird.
                let extra = click_extra.clone();
                crate::core::dom::defer(move || extra.set(|| fragment(vec![])));
            },
        );
        extra_region.set(move || btn_view);
    }

    // Regionen gehören dem Seiteninhalt; ohne diesen Halter würde das
    // Droppen des letzten Region-Handles die Zeilen-Signale leeren.
    let body_keep = body_region.clone();
    let extra_keep = extra_region.clone();
    on_cleanup(move || {
        drop(body_keep);
        drop(extra_keep);
    });

    let head = el("div")
        .class("card-head")
        .child(el("h2").child("Zuletzt geändert").build())
        .child(extra_region.view())
        .build();

    let body: Vec<View> = if recent_owned.is_empty() {
        vec![empty_el("Noch nichts geändert", None)]
    } else {
        let thead = el("thead")
            .child(
                el("tr")
                    .child(el("th").child("Datei").build())
                    .child(el("th").child("Vault").build())
                    .child(el("th").child("Wann").build())
                    .build(),
            )
            .build();
        let tbody = el("tbody").child(body_region.view()).build();
        let table_el = el("table")
            .class("table")
            .child(
                el("caption")
                    .class("sr")
                    .child("Zuletzt geänderte Dateien")
                    .build(),
            )
            .child(thead)
            .child(tbody)
            .build();
        vec![el("div").class("table-wrap").child(table_el).build()]
    };

    el("section")
        .class("card")
        .class("md-card")
        .child(head)
        .children(body)
        .build()
}
