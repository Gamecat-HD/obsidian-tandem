//! Lesbare Detailzeile eines Protokolleintrags: `auditDetail(r)`
//! (app.js 2388-2440). Rollen übersetzen, Bytes/Dateien formatieren,
//! Verbindungszählungen dimmen, Vault/Person/Sicherung verlinken.
//! Ohne Regex-Crate werden alle Muster von Hand zerlegt
//! (`strip_suffix`/`split_once`/Zeichenläufe in dieser Reihenfolge wie JS).
use super::ctx::AuditRow;
use crate::core::fmt::{fmt_bytes, plural};
use crate::core::http::enc;
use crate::core::json::J;
use crate::core::util::ua_label;
use crate::state::space_name;
use crate::ui::form::role_label;
use crate::ui::widgets::{color_dot, person_label};
use lumen::{el, fragment, text, View};
use serde_json::Value;

/// Detailzelle zu einer Zeile bauen (JS-`auditDetail`).
pub fn detail_view(row: &AuditRow) -> View {
    let d = row.detail_text();
    let action = row.action.as_str();

    // login: „<User-Agent> [Code|Passkey]“ (JS 2391-2395).
    if action == "login" {
        let (ua, faktor) = match login_parts(&d) {
            Some((ua, f)) => (ua, Some(f)),
            None => (d.as_str(), None),
        };
        let faktor_view = faktor.map(|f| {
            el("span")
                .class("dim")
                .child(format!(" · {f}"))
                .build()
        });
        return el("span")
            .attr("title", d.clone())
            .child(ua_label(ua))
            .child_opt(faktor_view)
            .build();
    }

    // user.edit: „<id> {json}“ aufschlüsseln (JS 2396-2406); passt das
    // Muster nicht, geht es unten mit dem allgemeinen Teil weiter.
    if action == "user.edit" {
        if let Some(view) = user_edit_view(&d) {
            return view;
        }
    }

    // Allgemeiner Teil (JS 2407-2439).
    let (mut rest, tail) = split_connection_tail(&d);
    rest = replace_first_paren(&rest, " B)", |n| fmt_bytes(n));
    rest = replace_first_paren(&rest, " Dateien)", |n| plural(n, "Datei", "Dateien"));
    for role in ["owner", "write", "read"] {
        let suffix = format!(": {role}");
        if let Some(prefix) = rest.strip_suffix(&suffix) {
            let replaced = format!("{}: {}", prefix, role_label(role));
            rest = replaced;
            break;
        }
    }

    // Vorab zerlegen (JS-else-if-Kette unten entscheidet die Reihenfolge).
    let file_parsed = if action.starts_with("file.") {
        parse_file(&rest)
    } else {
        None
    };
    let member_parsed = if action == "member.set" || action == "member.remove" {
        parse_member(&rest)
    } else {
        None
    };
    let space_parsed = if matches!(action, "space.add" | "space.rename" | "space.e2ee") {
        parse_leading_id(&rest)
    } else {
        None
    };
    let device_parsed = if action.starts_with("device.") {
        device_prefix(&rest).map(|prefix| {
            let remainder = rest[12..].to_string();
            let found = find_device(&prefix);
            (prefix, remainder, found)
        })
    } else {
        None
    };
    let user_parsed = if action == "user.add" || action == "invite" {
        parse_leading_id(&rest)
    } else {
        None
    };
    let backup_parsed = if action.starts_with("backup.") {
        parse_backup(&rest)
    } else {
        None
    };

    let mut out: Vec<View> = Vec::new();
    if let Some((id, path)) = file_parsed {
        out.push(vault_link(&id, space_name(&id, None)));
        out.push(text(": ".to_string()));
        out.push(el("span").class("path").child(path).build());
    } else if action == "member.set" || action == "member.remove" {
        if let Some((user, word, id, remainder)) = member_parsed {
            out.push(person_label(&user, true, false));
            out.push(text(format!(" {word} ")));
            out.push(vault_link(&id, space_name(&id, None)));
            push_text(&mut out, &remainder);
        } else {
            out.push(text(rest.clone()));
        }
    } else if let Some((id, remainder)) = space_parsed {
        // JS zeigt hier die rohe Kennung, nicht den Vault-Namen.
        out.push(vault_link(&id, id.clone()));
        push_text(&mut out, &remainder);
    } else if let Some((prefix, remainder, found)) = device_parsed {
        if let Some((device, owner_id)) = found {
            let label = if device.is_empty() {
                "Gerät ohne Namen".to_string()
            } else {
                device
            };
            out.push(
                el("span")
                    .attr("title", prefix.clone())
                    .child(label)
                    .build(),
            );
            out.push(text(" von ".to_string()));
            out.push(person_label(&owner_id, true, true));
        } else {
            out.push(
                el("span")
                    .class("mono")
                    .attr("title", "Gerät nicht mehr vorhanden")
                    .child(prefix)
                    .build(),
            );
        }
        push_text(&mut out, &remainder);
    } else if let Some((id, remainder)) = user_parsed {
        out.push(person_label(&id, true, false));
        push_text(&mut out, &remainder);
    } else if let Some((name, remainder)) = backup_parsed {
        if action == "backup.delete" {
            out.push(el("span").class("mono").child(name).build());
        } else {
            out.push(
                el("a")
                    .class("mono")
                    .attr("href", format!("#/backups/{}", enc(&name)))
                    .child(name)
                    .build(),
            );
        }
        push_text(&mut out, &remainder);
    } else {
        out.push(text(rest.clone()));
    }

    if let Some(tail) = tail {
        out.push(el("span").class("dim").child(tail).build());
    }
    fragment(out)
}

/// login-Endung ` [Code]` / ` [Passkey]`: UA-Teil (am Ende getrimmt) und Faktor.
/// Entspricht `^([\s\S]*?)\s*\[(Code|Passkey)\]$` (JS 2393).
fn login_parts(d: &str) -> Option<(&str, &'static str)> {
    if let Some(ua) = d.strip_suffix("[Code]") {
        Some((ua.trim_end(), "Code"))
    } else if let Some(ua) = d.strip_suffix("[Passkey]") {
        Some((ua.trim_end(), "Passkey"))
    } else {
        None
    }
}

/// user.edit-Aufschlüsselung (JS 2397-2404); `None`, wenn das Muster
/// `^(\S+) (\{.*\})$` nicht passt.
fn user_edit_view(d: &str) -> Option<View> {
    let (id, json) = d.split_once(' ')?;
    if id.is_empty() || id.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    if json.len() < 2 || !json.starts_with('{') || !json.ends_with('}') {
        return None;
    }
    // JS: JSON.parse im try/catch, bei Fehler leeres Objekt.
    let o: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    let name = o.s("name");
    let color = o.s("color");

    let mut parts: Vec<View> = Vec::new();
    if !name.is_empty() {
        parts.push(text(format!("Name „{name}“")));
    }
    if !color.is_empty() {
        parts.push(fragment(vec![
            text("Farbe ".to_string()),
            color_dot(Some(&color), Some("inline")),
            text(color.clone()),
        ]));
    }

    let mut out = vec![person_label(id, true, false)];
    if !parts.is_empty() {
        out.push(text(": ".to_string()));
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                out.push(text(", ".to_string()));
            }
            out.push(part);
        }
    }
    Some(fragment(out))
}

/// Verbindungsende `\s*\((\d+) Verbindungen? (getrennt|neu)\)\s*$` abtrennen:
/// Rest ohne Muster (führendes `\s*` mit abgeschnitten) plus `tail`
/// (nur wenn die Zahl nicht der String „0“ ist).
/// Hinweis: Die JS-Schreibweise `Verbindungen?` meint streng genommen
/// „Verbindunge“ mit optionalem „n“, der Auftrag beschreibt das Muster
/// als „Verbindung(en)“. Akzeptiert werden daher alle drei Formen;
/// der Server schreibt immer „Verbindungen“.
fn split_connection_tail(rest: &str) -> (String, Option<String>) {
    let t = rest.trim_end();
    for (suffix, verb) in [(" getrennt)", "getrennt"), (" neu)", "neu")] {
        let Some(body) = t.strip_suffix(suffix) else {
            continue;
        };
        for word in ["Verbindungen", "Verbindunge", "Verbindung"] {
            let Some(before_word) = body.strip_suffix(word) else {
                continue;
            };
            let Some(before_space) = before_word.strip_suffix(' ') else {
                continue;
            };
            let digits_len = before_space
                .bytes()
                .rev()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits_len == 0 {
                continue;
            }
            let digits_start = before_space.len() - digits_len;
            if digits_start == 0 || before_space.as_bytes()[digits_start - 1] != b'(' {
                continue;
            }
            let n_str = &before_space[digits_start..];
            let paren_idx = digits_start - 1;
            // Führende Leerzeichen des Musters gehören zum Schnitt.
            let mut match_start = paren_idx;
            while match_start > 0 {
                let prev = match rest[..match_start].chars().next_back() {
                    Some(c) => c,
                    None => break,
                };
                if prev.is_whitespace() {
                    match_start -= prev.len_utf8();
                } else {
                    break;
                }
            }
            let tail = if n_str != "0" {
                let n: f64 = n_str.parse().unwrap_or(0.0);
                Some(format!(
                    " · {} {verb}",
                    plural(n, "Verbindung", "Verbindungen")
                ))
            } else {
                None
            };
            return (rest[..match_start].to_string(), tail);
        }
    }
    (rest.to_string(), None)
}

/// Erstes `(N<suffix>` durch die formatierte Zahl ersetzen (JS-`replace` ohne `g`).
fn replace_first_paren(rest: &str, suffix: &str, repl: impl Fn(f64) -> String) -> String {
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            let ds = i + 1;
            let mut de = ds;
            while de < bytes.len() && bytes[de].is_ascii_digit() {
                de += 1;
            }
            if de > ds && rest[de..].starts_with(suffix) {
                let n: f64 = rest[ds..de].parse().unwrap_or(0.0);
                return format!(
                    "{}({}){}",
                    &rest[..i],
                    repl(n),
                    &rest[de + suffix.len()..]
                );
            }
        }
        i += 1;
    }
    rest.to_string()
}

/// `[a-z0-9_-]` (JS-Zeichenklasse).
fn is_id_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-'
}

/// Länge des führenden `[a-z0-9_-]`-Laufs in Bytes (nur ASCII).
fn leading_id_len(s: &str) -> usize {
    s.bytes().take_while(|b| is_id_char(*b as char)).count()
}

/// Führenden id-Lauf und Rest liefern (`^([a-z0-9_-]+)(.*)$`).
fn parse_leading_id(rest: &str) -> Option<(String, String)> {
    let len = leading_id_len(rest);
    if len == 0 {
        return None;
    }
    Some((rest[..len].to_string(), rest[len..].to_string()))
}

/// file.*: `<id>: <pfad>` (`^([a-z0-9_-]+): ([\s\S]*)$`).
fn parse_file(rest: &str) -> Option<(String, String)> {
    let len = leading_id_len(rest);
    if len == 0 {
        return None;
    }
    let path = rest[len..].strip_prefix(": ")?;
    Some((rest[..len].to_string(), path.to_string()))
}

/// member.*: `<user> <in|aus> <space-id><rest>` (`^(\S+) (in|aus) ([a-z0-9_-]+)(.*)$`).
fn parse_member(rest: &str) -> Option<(String, String, String, String)> {
    let user_end = rest
        .char_indices()
        .find(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .unwrap_or(rest.len());
    if user_end == 0 {
        return None;
    }
    let user = &rest[..user_end];
    let after = &rest[user_end..];
    let (word, after_word) = if let Some(w) = after.strip_prefix(" in ") {
        ("in", w)
    } else if let Some(w) = after.strip_prefix(" aus ") {
        ("aus", w)
    } else {
        return None;
    };
    let id_len = leading_id_len(after_word);
    if id_len == 0 {
        return None;
    }
    Some((
        user.to_string(),
        word.to_string(),
        after_word[..id_len].to_string(),
        after_word[id_len..].to_string(),
    ))
}

/// device.*: erste 12 Zeichen sind `[0-9a-f]`; Kennung als String.
fn device_prefix(rest: &str) -> Option<String> {
    if rest.len() < 12 || !rest.is_char_boundary(12) {
        return None;
    }
    let prefix = &rest[..12];
    if prefix
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Some(prefix.to_string())
    } else {
        None
    }
}

/// Gerät in `state::users()` suchen; wie JS zählt der letzte Treffer
/// (die Schleife bricht nicht ab). `(Gerätename, Besitzer-id)`.
fn find_device(prefix: &str) -> Option<(String, String)> {
    let mut found = None;
    for u in crate::state::users() {
        for x in u.a("devices") {
            if x.s("id") == prefix {
                found = Some((x.s("device"), u.s("id")));
            }
        }
    }
    found
}

/// backup.*: `(tandem|manuell)-[\w-]+\.db` vorne; Name = erstes
/// Nicht-Leerzeichen-Stück bis einschließlich des ersten `.db`.
fn parse_backup(rest: &str) -> Option<(String, String)> {
    let prefix_len = if rest.starts_with("tandem-") {
        "tandem-".len()
    } else if rest.starts_with("manuell-") {
        "manuell-".len()
    } else {
        return None;
    };
    let run_len = rest[prefix_len..]
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
        .count();
    if run_len == 0 {
        return None;
    }
    if !rest[prefix_len + run_len..].starts_with(".db") {
        return None;
    }
    let token_end = rest
        .char_indices()
        .find(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .unwrap_or(rest.len());
    let db_idx = rest[..token_end].find(".db")?;
    let name_end = db_idx + ".db".len();
    Some((
        rest[..name_end].to_string(),
        rest[name_end..].to_string(),
    ))
}

/// Vault-Link `#/vault/<id>` mit Anzeigetext.
fn vault_link(id: &str, label: String) -> View {
    el("a")
        .attr("href", format!("#/vault/{}", enc(id)))
        .child(label)
        .build()
}

/// Text anhängen (leere Reste lassen wie JS-`frag` unsichtbar weg).
fn push_text(out: &mut Vec<View>, s: &str) {
    if !s.is_empty() {
        out.push(text(s.to_string()));
    }
}
