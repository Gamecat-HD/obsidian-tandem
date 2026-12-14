//! Karte "Admins" (app.js 2613-2618, Teil von `viewAccount`):
//! Tabelle `Kennung | Eingerichtet | Letzte Anmeldung`.
//! Nur anzeigen, wenn `admins` nicht leer ist.
use crate::core::fmt::{fmt_num, to_ms};
use crate::core::json::J;
use crate::ui::widgets::{card, person_label, table, th, time_el, TableOpts, TimeOpts};
use lumen::{el, View};
use serde_json::Value;

/// `<section class="card">` "Admins (n)" oder `None` bei leerer Liste.
pub fn admins_card(admins: &[Value]) -> Option<View> {
    if admins.is_empty() {
        return None;
    }

    let headers = vec![th("Kennung"), th("Eingerichtet"), th("Letzte Anmeldung")];

    let rows: Vec<View> = admins
        .iter()
        .map(|a| {
            let created = time_el(
                a.f("created"),
                TimeOpts {
                    with_sec: false,
                    rel: false,
                },
            );

            // JS `timeEl(a.lastLogin, { none: 'noch nie' })`: fehlend/null
            // (`has` = false, `f` = NaN) oder ungültige Zeit (`to_ms` = NaN)
            // zeigen den `none`-Text statt einer Zeit.
            let last_login = a.f("lastLogin");
            let last = if !a.has("lastLogin") || to_ms(last_login).is_nan() {
                el("span").class("dim").child("noch nie").build()
            } else {
                time_el(
                    last_login,
                    TimeOpts {
                        rel: true,
                        ..TimeOpts::default()
                    },
                )
            };

            el("tr")
                .child(
                    el("td")
                        .child(person_label(&a.s("user"), true, false))
                        .build(),
                )
                .child(el("td").child(created).build())
                .child(el("td").child(last).build())
                .build()
        })
        .collect();

    let title = format!("Admins ({})", fmt_num(admins.len() as f64));
    let body = table(
        headers,
        rows,
        TableOpts {
            caption: Some("Admins".to_string()),
            ..TableOpts::default()
        },
    );

    Some(card(&title, None, vec![body]))
}
