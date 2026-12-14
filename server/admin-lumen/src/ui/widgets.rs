//! Kleine Bausteine (app.js 44-57, 170-175, 394-429, 1184-1205).
use crate::core::fmt;
use crate::core::http::enc;
use crate::core::json::J;
use lumen::{el, fragment, text, View};
use serde_json::Value;

#[derive(Clone, Default)]
pub struct Th {
    pub text: String,
    pub class: Option<String>,
    /// Text nur für Screenreader (leere Kopfzelle, Standard "Aktionen").
    pub sr: Option<String>,
}
pub fn th(text: &str) -> Th {
    Th {
        text: text.to_string(),
        class: None,
        sr: None,
    }
}
#[derive(Clone, Default)]
pub struct TableOpts {
    /// Standard "Keine Einträge".
    pub empty: Option<String>,
    pub caption: Option<String>,
    pub class: Option<String>,
    pub cols: Vec<String>,
}
/// `<div class="table-wrap"><table class="table">…` (rows = `<tr>`-Views).
pub fn table(headers: Vec<Th>, rows: Vec<View>, opts: TableOpts) -> View {
    let mut head_cells: Vec<View> = Vec::with_capacity(headers.len());
    for hd in &headers {
        let mut cell = el("th").attr("scope", "col");
        if let Some(cls) = nonempty(hd.class.as_deref()) {
            cell = cell.class(cls);
        }
        if !hd.text.is_empty() {
            cell = cell.child(hd.text.clone());
        } else {
            let sr = nonempty(hd.sr.as_deref()).unwrap_or("Aktionen");
            cell = cell.child(el("span").class("sr").child(sr).build());
        }
        head_cells.push(cell.build());
    }
    let thead = el("thead")
        .child(el("tr").children(head_cells).build())
        .build();

    let tbody = if rows.is_empty() {
        let empty_text = nonempty(opts.empty.as_deref()).unwrap_or("Keine Einträge");
        let empty_row = el("tr")
            .child(
                el("td")
                    .attr("colspan", headers.len().to_string())
                    .child(crate::ui::page::empty_el(empty_text, None))
                    .build(),
            )
            .build();
        el("tbody").child(empty_row).build()
    } else {
        el("tbody").children(rows).build()
    };

    let mut table_el = el("table").class("table");
    if let Some(cls) = nonempty(opts.class.as_deref()) {
        table_el = table_el.class(cls);
    }
    if let Some(caption) = nonempty(opts.caption.as_deref()) {
        table_el = table_el.child(el("caption").class("sr").child(caption.to_string()).build());
    }
    if !opts.cols.is_empty() {
        let cols: Vec<View> = opts
            .cols
            .iter()
            .map(|c| el("col").class(c).build())
            .collect();
        table_el = table_el.child(el("colgroup").children(cols).build());
    }
    table_el = table_el.child(thead).child(tbody);
    el("div")
        .class("table-wrap")
        .child(table_el.build())
        .build()
}
/// Kennzahl `stat(v, l, sub, {tone, href})`.
pub fn stat(
    value: &str,
    label: &str,
    sub: Option<&str>,
    tone: Option<&str>,
    href: Option<&str>,
) -> View {
    let mut value_el = el("div").class("v");
    if let Some(t) = nonempty(tone) {
        value_el = value_el.class(t);
    }
    let mut inner: Vec<View> = vec![
        value_el.child(value.to_string()).build(),
        el("div").class("l").child(label.to_string()).build(),
    ];
    if let Some(s) = nonempty(sub) {
        inner.push(
            el("div")
                .class("sub")
                .attr("title", s)
                .child(s.to_string())
                .build(),
        );
    }
    if let Some(h) = nonempty(href) {
        el("a")
            .class("stat")
            .class("link")
            .attr("href", h)
            .children(inner)
            .build()
    } else {
        el("div").class("stat").children(inner).build()
    }
}
/// `<section class="card md-card"><div class="card-head"><h2>title</h2>{extra}</div>{body}</section>`.
pub fn card(title: &str, extra: Option<View>, body: Vec<View>) -> View {
    let head = el("div")
        .class("card-head")
        .child(el("h2").child(title.to_string()).build())
        .child_opt(extra)
        .build();
    el("section")
        .class("card")
        .class("md-card")
        .child(head)
        .children(body)
        .build()
}
/// Farbpunkt; nur gültige Hex-Farben (#rgb … #rrggbbaa) werden gesetzt.
pub fn color_dot(color: Option<&str>, extra_class: Option<&str>) -> View {
    let mut dot = el("span").class("dot").attr("aria-hidden", "true");
    if let Some(extra) = nonempty(extra_class) {
        dot = dot.class(extra);
    }
    if let Some(style) = color_style(color) {
        dot = dot.attr("style", style);
    }
    dot.build()
}
/// Personenmarke: Anfangsbuchstabe auf der Personenfarbe.
pub fn avatar(user: &Value, size: Option<u32>) -> View {
    let raw_name = user
        .so("name")
        .or_else(|| user.so("id"))
        .unwrap_or_default();
    let name = raw_name.trim();
    let initial: String = match name.chars().next() {
        Some(c) => c.to_uppercase().collect(),
        None => "?".to_string(),
    };
    let mut style_parts: Vec<String> = Vec::new();
    if let Some(style) = color_style(user.so("color").as_deref()) {
        style_parts.push(style);
    }
    if let Some(n) = size {
        if n > 0 {
            style_parts.push(format!("width:{n}px"));
            style_parts.push(format!("height:{n}px"));
        }
    }
    let mut mark = el("span").class("avatar").attr("aria-hidden", "true");
    if !style_parts.is_empty() {
        mark = mark.attr("style", style_parts.join(";"));
    }
    mark.child(initial).build()
}
/// `<span class="badge {tone}">`.
pub fn badge(text: &str, tone: Option<&str>) -> View {
    let mut b = el("span").class("badge");
    if let Some(t) = nonempty(tone) {
        b = b.class(t);
    }
    b.child(text.to_string()).build()
}
#[derive(Clone)]
pub struct TimeOpts {
    pub with_sec: bool,
    /// Relativ ("vor 3 min") statt absolut.
    pub rel: bool,
}
// Wie JS-`timeEl` ohne `opts.abs`: relativer Text ist der Standard.
impl Default for TimeOpts {
    fn default() -> Self {
        Self {
            with_sec: false,
            rel: true,
        }
    }
}
/// `<time datetime title>` (Port von `timeEl`).
/// Titel ist immer die absolute Zeit mit Sekunden (wie JS-Standard);
/// der Text ist relativ, wenn `rel` gesetzt ist, sonst absolut
/// (mit Sekunden nur bei `with_sec`).
pub fn time_el(t: f64, opts: TimeOpts) -> View {
    let ms = fmt::to_ms(t);
    if ms.is_nan() {
        return el("span").class("dim").child("–").build();
    }
    let body = if opts.rel {
        fmt::fmt_rel(t)
    } else {
        fmt::fmt_abs(t, opts.with_sec)
    };
    el("time")
        .attr("datetime", iso_from_ms(ms))
        .attr("title", fmt::fmt_abs(t, true))
        .child(body)
        .build()
}
/// Badge für E2EE-Vaults (`None` wenn aus).
pub fn e2ee_badge(space: &Value, class: Option<&str>) -> Option<View> {
    let st = crate::state::e2ee_of(space);
    if st == "off" {
        return None;
    }
    let on = st == "on";
    let mut b = el("span").class("badge").class("e2ee");
    if let Some(cls) = nonempty(class) {
        b = b.class(cls);
    }
    let title = if on {
        "Inhalte sind auf den Geräten verschlüsselt und nur in Obsidian lesbar."
    } else {
        "Verschlüsselung angelegt – die Passphrase legt der Besitzer beim ersten Verbinden in Obsidian fest."
    };
    let label = if on {
        "Ende-zu-Ende-verschlüsselt"
    } else {
        "Verschlüsselt – wartet auf Passphrase"
    };
    Some(b.attr("title", title).child(label).build())
}
/// Hinweis statt Baum/Suche/Export bei E2EE.
pub fn e2ee_notice(state: &str, extra: Option<View>) -> View {
    let pending = state == "pending";
    let heading = if pending {
        "Verschlüsselt – wartet auf Passphrase"
    } else {
        "Ende-zu-Ende-verschlüsselt"
    };
    let body = if pending {
        "Dieser Vault ist für Ende-zu-Ende-Verschlüsselung angelegt. Die Passphrase legt der Besitzer beim ersten Verbinden in Obsidian fest."
    } else {
        "Die Inhalte dieses Vaults werden auf den Geräten verschlüsselt. Der Server und diese Oberfläche können sie nicht lesen."
    };
    el("div")
        .class("e2ee-note")
        .child(el("h3").child(heading).build())
        .child(el("p").child(body).build())
        .child(
            el("p")
                .class("dim")
                .class("small")
                .child("Dateien, Suche, Export, Verlauf und Wiederherstellung einzelner Dateien gibt es hier deshalb nicht; die Lese-API steht für diesen Vault nicht zur Verfügung. Mitglieder, Statistik und Sicherungen der ganzen Datenbank funktionieren wie gewohnt.")
                .build(),
        )
        .child_opt(extra)
        .build()
}
/// Name, dahinter die Kennung gedimmt, wenn sie sich unterscheidet.
pub fn name_with_id(name: &str, id: &str) -> View {
    let effective = if name.is_empty() { id } else { name };
    let same = effective.to_lowercase() == id.to_lowercase();
    if same {
        text(effective.to_string())
    } else {
        fragment(vec![
            text(effective.to_string()),
            text(" ".to_string()),
            el("span")
                .class("dim")
                .class("id")
                .child(id.to_string())
                .build(),
        ])
    }
}
/// Person mit Farbpunkt, optional als Link auf `#/users/{id}`.
pub fn person_label(id: &str, link: bool, no_dot: bool) -> View {
    let user = crate::state::user_by_id(id);
    let has_user = user.is_some();
    let name = match &user {
        Some(u) => u.so("name").or_else(|| u.so("id")).unwrap_or_default(),
        None => id.to_string(),
    };
    let color = user.as_ref().and_then(|u| u.so("color"));
    let mut inner: Vec<View> = Vec::new();
    if !no_dot {
        inner.push(color_dot(color.as_deref(), None));
    }
    inner.push(text(name));
    let inner = fragment(inner);
    if link && has_user {
        el("a")
            .class("plain-link")
            .attr("href", format!("#/users/{}", enc(id)))
            .attr("title", id)
            .child(inner)
            .build()
    } else {
        el("span").attr("title", id).child(inner).build()
    }
}

/// Leer = wie JS-falsy behandeln (kein Attribut / kein Zusatz).
fn nonempty(s: Option<&str>) -> Option<&str> {
    s.filter(|v| !v.is_empty())
}
/// Wie JS `/^#[0-9a-f]{3,8}$/i`.
fn valid_hex_color(color: &str) -> bool {
    let bytes = color.as_bytes();
    (4..=9).contains(&bytes.len())
        && bytes.first() == Some(&b'#')
        && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

fn color_style(color: Option<&str>) -> Option<String> {
    let c = color?;
    if valid_hex_color(c) {
        Some(format!("--c:{c}"))
    } else {
        None
    }
}

/// ISO-8601 wie `Date#toISOString` (UTC, Millisekunden, `Z`).
/// Rein rechnerisch, damit kein JS-Aufruf nötig ist;
/// `ms` wird wie in JS auf ganze Millisekunden abgeschnitten.
fn iso_from_ms(ms: f64) -> String {
    let total_ms = ms.trunc() as i64;
    let days = total_ms.div_euclid(86_400_000);
    let rem = total_ms.rem_euclid(86_400_000);
    let hour = rem / 3_600_000;
    let minute = (rem % 3_600_000) / 60_000;
    let second = (rem % 60_000) / 1_000;
    let millis = rem % 1_000;
    // Bürgerliches Datum aus Tagen seit 1970-01-01 (civil_from_days).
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
    fn hex_farben_wie_js_regex() {
        assert!(valid_hex_color("#abc"));
        assert!(valid_hex_color("#abcd"));
        assert!(valid_hex_color("#a1B2c3"));
        assert!(valid_hex_color("#11223344"));
        assert!(!valid_hex_color("#ab"));
        assert!(!valid_hex_color("#1122334455"));
        assert!(!valid_hex_color("112233"));
        assert!(!valid_hex_color("#xyz"));
        assert!(!valid_hex_color(""));
    }

    #[test]
    fn time_opts_standard_relativ_wie_js() {
        let opts = TimeOpts::default();
        assert!(opts.rel);
        assert!(!opts.with_sec);
    }

    #[test]
    fn iso_wie_toisotring() {
        assert_eq!(iso_from_ms(0.0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_from_ms(86_400_000.0), "1970-01-02T00:00:00.000Z");
        assert_eq!(iso_from_ms(951_782_400_000.0), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso_from_ms(1_700_000_000_000.0), "2023-11-14T22:13:20.000Z");
        assert_eq!(iso_from_ms(1_700_000_000_123.9), "2023-11-14T22:13:20.123Z");
        assert_eq!(iso_from_ms(4_102_444_800_000.0), "2100-01-01T00:00:00.000Z");
    }
}
