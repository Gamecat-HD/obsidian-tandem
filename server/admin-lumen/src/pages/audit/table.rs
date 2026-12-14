//! Protokolltabelle: JS-`render()` in `viewAudit` (app.js 2504-2537).
//! Fasst gleiche, direkt aufeinanderfolgende Einträge zusammen, setzt
//! Tages-Zwischenzeilen und blendet die IP-Spalte aus, wenn alle
//! Einträge direkt (ohne Proxy) verbunden waren.
use super::ctx::{action_label_cat, AuditRow};
use super::detail::detail_view;
use crate::core::fmt::{fmt_abs, fmt_day_label, fmt_hms, to_ms};
use crate::state::user_by_id;
use crate::ui::page::empty_el;
use crate::ui::widgets::{badge, person_label};
use lumen::{el, View};

/// `<div class="card">…<table class="table audit">…` zu den Zeilen.
/// `filtered`: ob irgendein Filter aktiv ist (für den Leertext
/// „Keine Einträge zu diesem Filter.“ statt „Noch keine Einträge.“).
pub fn table_view(rows: &[AuditRow], filtered: bool) -> View {
    // JS 2505: IP-Spalte nur, wenn irgendeine Zeile eine echte IP hat.
    let all_direct = !rows.is_empty() && rows.iter().all(|r| r.ip.is_empty() || r.ip == "direkt");

    // Detailtexte einmal vorab für den Gleichheitsvergleich (JS 2512
    // vergleicht `detail` direkt; hier der Text, den der Server liefert).
    let details: Vec<String> = rows.iter().map(|r| r.detail_text()).collect();

    let mut body_rows: Vec<View> = Vec::new();
    let mut day: Option<String> = None;
    let mut i = 0usize;
    while i < rows.len() {
        let row = &rows[i];

        // JS 2510-2512: direkt aufeinanderfolgende gleiche Einträge
        // (gleiche Aktion, Person, Detailtext, Abstand < 60 s) zusammenfassen.
        let mut n = 1usize;
        while i + n < rows.len()
            && rows[i + n].action == row.action
            && rows[i + n].user == row.user
            && details[i + n] == details[i]
            && (rows[i + n - 1].ts - rows[i + n].ts).abs() < 60.0
        {
            n += 1;
        }

        // JS 2513-2514: Tages-Zwischenzeile beim Tageswechsel.
        let dl = fmt_day_label(row.ts);
        if day.as_deref() != Some(dl.as_str()) {
            day = Some(dl.clone());
            let colspan = if all_direct { "4" } else { "5" };
            body_rows.push(
                el("tr")
                    .class("day")
                    .child(
                        el("th")
                            .attr("colspan", colspan)
                            .attr("scope", "rowgroup")
                            .child(dl)
                            .build(),
                    )
                    .build(),
            );
        }

        let (label, cat) = action_label_cat(&row.action);
        let sec = row.is_login_failed();

        // Zeit (JS 2519): Uhrzeit mit Sekunden, Titel absolut.
        let time_cell = el("td")
            .class("c-time")
            .child(
                el("time")
                    .attr("datetime", iso_utc(to_ms(row.ts)))
                    .attr("title", fmt_abs(row.ts, true))
                    .child(fmt_hms(row.ts))
                    .build(),
            )
            .build();

        // Person (JS 2520-2522).
        let user_content: View = if sec {
            let shown = if row.user.is_empty() {
                "–".to_string()
            } else {
                row.user.clone()
            };
            el("span")
                .class("dim")
                .attr(
                    "title",
                    "Eingegebene Kennung – nicht unbedingt eine echte Person",
                )
                .child("Versuch: ")
                .child(el("code").child(shown).build())
                .build()
        } else if row.user.is_empty() {
            el("span").class("dim").child("–").build()
        } else if user_by_id(&row.user).is_some() {
            person_label(&row.user, true, false)
        } else {
            el("code").child(row.user.clone()).build()
        };
        let user_cell = el("td").class("c-user").child(user_content).build();

        // Aktion (JS 2523): bei Fehlversuchen ein Warn-Badge, plus „(n×)“.
        let mut action = el("td").class("c-action").attr("title", row.action.clone());
        if sec {
            action = action.child(badge(&label, Some("warn")));
        } else {
            action = action.child(label.clone());
        }
        if n > 1 {
            action = action.child(el("span").class("dim").child(format!(" ({n}×)")).build());
        }
        let action_cell = action.build();

        // Details (JS 2524).
        let detail_cell = el("td").class("c-detail").child(detail_view(row)).build();

        // Datenzeile (JS 2518): Klasse `c-{cat}` (bzw. `c-other`),
        // bei `login.failed` davor `warn `.
        let cat_class = if cat.is_empty() { "other" } else { cat };
        let mut tr = el("tr");
        if sec {
            tr = tr.class("warn");
        }
        let row_class = format!("c-{cat_class}");
        tr = tr
            .class(&row_class)
            .attr("data-id", row.id.to_string())
            .child(time_cell)
            .child(user_cell)
            .child(action_cell)
            .child(detail_cell);

        // IP-Spalte nur, wenn nicht alle Zeilen direkt verbunden (JS 2525-2527).
        if !all_direct {
            let ip_content: View = if row.ip.is_empty() || row.ip == "direkt" {
                el("span")
                    .class("dim")
                    .attr(
                        "title",
                        "Direkte Verbindung ohne Proxy (keine Client-IP übermittelt)",
                    )
                    .child("–")
                    .build()
            } else {
                el("code")
                    .attr("title", row.ip.clone())
                    .child(short_ip(&row.ip))
                    .build()
            };
            tr = tr.child(el("td").class("c-ip").child(ip_content).build());
        }
        body_rows.push(tr.build());

        // JS schließt die Schleife mit `i += n - 1` plus Schleifen-`i++`.
        i += n;
    }

    // Leerfall (JS 2531): immer `colspan="5"`, auch ohne IP-Spalte.
    if rows.is_empty() {
        let text = if filtered {
            "Keine Einträge zu diesem Filter."
        } else {
            "Noch keine Einträge."
        };
        body_rows.push(
            el("tr")
                .child(
                    el("td")
                        .attr("colspan", "5")
                        .child(empty_el(text, None))
                        .build(),
                )
                .build(),
        );
    }

    // Kopf und Struktur (JS 2532-2536).
    let mut cols: Vec<View> = vec![
        el("col").class("c-time").build(),
        el("col").class("c-user").build(),
        el("col").class("c-action").build(),
        el("col").class("c-detail").build(),
    ];
    if !all_direct {
        cols.push(el("col").class("c-ip").build());
    }

    let mut head_row = el("tr")
        .child(el("th").attr("scope", "col").child("Zeit").build())
        .child(el("th").attr("scope", "col").child("Person").build())
        .child(el("th").attr("scope", "col").child("Aktion").build())
        .child(el("th").attr("scope", "col").child("Details").build());
    if !all_direct {
        head_row = head_row.child(el("th").attr("scope", "col").child("IP").build());
    }

    let mut table = el("table").class("table").class("audit");
    if all_direct {
        table = table.class("no-ip");
    }
    table = table
        .child(
            el("caption")
                .class("sr")
                .child("Protokoll, neueste zuerst")
                .build(),
        )
        .child(el("colgroup").children(cols).build())
        .child(el("thead").child(head_row.build()).build())
        .child(el("tbody").children(body_rows).build());

    el("div")
        .class("card")
        .child(el("div").class("table-wrap").child(table.build()).build())
        .build()
}

/// IP-Anzeige wie JS 2527: über 22 Zeichen → erste 9 + „…“ + letzte 6.
/// In Zeichen geschnitten (JS zählt UTF-16-Einheiten, bei IPs gleich).
fn short_ip(ip: &str) -> String {
    let chars: Vec<char> = ip.chars().collect();
    if chars.len() > 22 {
        let first: String = chars[..9].iter().collect();
        let last: String = chars[chars.len() - 6..].iter().collect();
        format!("{first}…{last}")
    } else {
        ip.to_string()
    }
}

/// ISO-8601-UTC wie `new Date(ms).toISOString()` (`YYYY-MM-DDTHH:MM:SS.mmmZ`).
/// `js_sys::Date` hat ohne `js_sys_unstable_apis` keinen Konstruktor, daher
/// rein rechnerisch: Tage aus `ms` per bürgerlichem-Datum-Algorithmus
/// (Howard Hinnants `civil_from_days`). Nicht-endliche Werte (JS:
/// `to_ms` liefert `NaN`, `toISOString` würde werfen) ergeben "".
fn iso_utc(ms: f64) -> String {
    if !ms.is_finite() {
        return String::new();
    }
    let total_ms = ms.trunc() as i64;
    let days = total_ms.div_euclid(86_400_000);
    let rem = total_ms.rem_euclid(86_400_000);
    let hour = rem / 3_600_000;
    let minute = (rem % 3_600_000) / 60_000;
    let second = (rem % 60_000) / 1_000;
    let millis = rem % 1_000;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    let year_str = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else if year > 0 {
        format!("+{year:06}")
    } else {
        format!("-{:06}", year.unsigned_abs())
    };
    format!("{year_str}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_utc_wie_toisostring() {
        assert_eq!(iso_utc(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_utc(86_400_000.0), "1970-01-02T00:00:00.000Z");
        assert_eq!(iso_utc(951_782_400_000.0), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso_utc(1_700_000_000_000.0), "2023-11-14T22:13:20.000Z");
        assert_eq!(iso_utc(1_700_000_000_123.9), "2023-11-14T22:13:20.123Z");
        assert_eq!(iso_utc(f64::NAN), "");
    }

    #[test]
    fn ip_kuerzen_wie_js() {
        assert_eq!(short_ip("1.2.3.4"), "1.2.3.4");
        assert_eq!(short_ip("1234567890123456789012"), "1234567890123456789012");
        assert_eq!(short_ip("12345678901234567890123"), "123456789…890123");
    }
}
