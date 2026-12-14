//! Dialog „Neue Person“ / „Person bearbeiten“ mit Farbwahl, Vault-Zugriffen
//! und Erfolgsansicht: JS `COLORS` und `userDialog` (app.js 1851-1939).
//! Auftrag: P-users-user_dialog.
use crate::core::dom;
use crate::core::events::{target_checked, target_value, Ev, On};
use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::core::task::BoxFut;
use crate::core::util::slugify;
use crate::shared::members::set_member;
use crate::state;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::form::{role_label, ROLE_HINT, ROLES};
use lumen::{el, fragment, signal, Signal, View};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Farbvorschläge (app.js 1851).
const COLORS: [&str; 10] = [
    "#e5534b", "#e66100", "#c88a00", "#2ec27e", "#1a9fb2", "#3584e4", "#6457c8", "#9141ac",
    "#c64600", "#5e5c64",
];

const ERR_NAME: &str = "Name fehlt.";
const ERR_ID: &str = "Kennung: nur a–z, 0–9, _ und -.";
const ID_HINT: &str = "a–z, 0–9, _ und -; lässt sich später nicht ändern.";

/// Ergebnis von `userDialog`: `{ id, invite }`. `invite` nur beim Anlegen:
/// in der Erfolgsansicht wurde „Einladungscode erzeugen“ gewählt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserDialogResult {
    pub id: String,
    pub invite: bool,
}

/// Ein Vault in „Zugriff auf Vaults“ (JS-`picks`).
#[derive(Clone)]
struct Pick {
    /// Vault-Kennung (`s.id`).
    id: String,
    /// Anzeige: Name, sonst Kennung (`s.name || s.id`).
    label: String,
    /// id der Checkbox (`nextId('u-v')`).
    cb_id: String,
    checked: Signal<bool>,
    /// Rollenauswahl gesperrt, solange die Checkbox aus ist.
    disabled: Signal<bool>,
    /// Rolle (Start `write`), in der Auswahl gepflegt.
    role: Signal<String>,
}

/// Zwischenstand für die Erfolgsansicht (JS `created`).
struct Created {
    id: String,
    name: String,
    /// „{sname} · {Rolle}“ je angehaktem Vault.
    vaults: Vec<String>,
    /// Vaults, deren Zuweisung fehlschlug (`sname`).
    failed: Vec<String>,
}

/// `div.pick`: Checkbox, Label, Rollenauswahl.
fn pick_row(p: &Pick) -> View {
    let checked = p.checked.clone();
    let disabled = p.disabled.clone();
    let cb = el("input")
        .attr("type", "checkbox")
        .attr("id", p.cb_id.as_str())
        .bound_bool_attr("checked", p.checked.clone())
        .on(Ev::Change, move |e| {
            let on = target_checked(e);
            disabled.set(!on);
            checked.set(on);
        })
        .build();
    let role = p.role.clone();
    let mut sel = el("select")
        .class("select")
        .attr("aria-label", format!("Rolle in {}", p.label))
        .attr("title", ROLE_HINT)
        .bound_bool_attr("disabled", p.disabled.clone())
        .on(Ev::Change, move |e| role.set(target_value(e)));
    // Reihenfolge wie `ROLES`; Startwert `write` (JS `roleSelect('write', ..)`).
    for r in ROLES {
        let mut o = el("option").attr("value", r).child(role_label(r));
        if r == "write" {
            o = o.attr("selected", "");
        }
        sel = sel.child(o.build());
    }
    el("div")
        .class("pick")
        .child(cb)
        .child(
            el("label")
                .attr("for", p.cb_id.as_str())
                .child(p.label.clone())
                .build(),
        )
        .child(sel.build())
        .build()
}

/// Kennung nach `/^[a-z0-9_-]{1,64}$/` prüfen (ohne Regex).
fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 64
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// `/^#[0-9a-f]{6}$/i` prüfen (ohne Regex).
fn hex6(s: &str) -> bool {
    s.len() == 7
        && s.starts_with('#')
        && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// JS `userDialog(u, spaces)` (app.js 1854): legt eine Person an (mit
/// Vault-Zuweisungen und Erfolgsansicht) oder bearbeitet sie; `None` bei
/// Abbruch. `u = None` heißt neu anlegen.
pub async fn user_dialog(u: Option<&Value>, spaces: &[Value]) -> Option<UserDialogResult> {
    let edit = u.is_some();
    // Bearbeiten: Kennung aus `u.id`; Anlegen: leer.
    let uid: Option<String> = u.map(|v| v.s("id"));
    let name = signal(u.map(|v| v.s("name")).unwrap_or_default());
    let ident = signal(uid.clone().unwrap_or_default());
    let err = signal(String::new());
    // `idTouched`: Kennung wurde von Hand getippt (beim Bearbeiten immer).
    let touched = Rc::new(Cell::new(edit));

    let name_input = {
        let name_sig = name.clone();
        let ident_sig = ident.clone();
        let err_sig = err.clone();
        let touched = touched.clone();
        el("input")
            .class("input")
            .attr("id", "u-name")
            .attr("type", "text")
            .attr("autocomplete", "off")
            .attr("placeholder", "z. B. Anna Schmidt")
            .attr("aria-describedby", "u-err")
            .bound_attr("value", name.clone())
            .oninput(move |v: String| {
                if !touched.get() {
                    // Erstes Wort des Namens als Kennung vorschlagen.
                    let first = v.split_whitespace().next().unwrap_or("");
                    ident_sig.set(slugify(first));
                }
                name_sig.set(v);
                err_sig.set(String::new());
            })
            .build()
    };

    let id_input = {
        let ident_sig = ident.clone();
        let err_sig = err.clone();
        let touched = touched.clone();
        el("input")
            .class("input")
            .class("mono")
            .attr("id", "u-id")
            .attr("type", "text")
            .attr("autocomplete", "off")
            .attr("spellcheck", "false")
            .attr("placeholder", "z. B. anna")
            .attr("aria-describedby", "u-id-hint u-err")
            .bound_attr("value", ident.clone())
            .bound_bool_attr("disabled", signal(edit))
            .oninput(move |v: String| {
                touched.set(!v.is_empty());
                ident_sig.set(v);
                err_sig.set(String::new());
            })
            .build()
    };

    // Farbe: eigene oder eine noch nicht vergebene vorschlagen.
    let used: Vec<String> = state::users()
        .iter()
        .map(|x| x.s("color").to_lowercase())
        .collect();
    let color_init = match u {
        Some(v) if hex6(&v.s("color")) => v.s("color").to_lowercase(),
        _ => COLORS
            .iter()
            .map(|c| (*c).to_string())
            .find(|c| !used.contains(c))
            .unwrap_or_else(|| COLORS[0].to_string()),
    };
    let color = signal(color_init.clone());

    // `aria-checked` je Swatch; `paint()` hält sie und das eigene Feld aktuell.
    let marks: Vec<(&'static str, Signal<String>)> = COLORS
        .iter()
        .map(|c| {
            (*c, signal(if *c == color_init { "true" } else { "false" }.to_string()))
        })
        .collect();
    let paint: Rc<dyn Fn()> = {
        let marks = marks.clone();
        let color = color.clone();
        Rc::new(move || {
            let cur = color.get_untracked();
            for (c, mark) in &marks {
                mark.set(if *c == cur { "true" } else { "false" }.to_string());
            }
        })
    };

    let mut swatch_list: Vec<View> = Vec::new();
    for (c, mark) in marks.iter() {
        let color_sig = color.clone();
        let paint = paint.clone();
        let c_owned = (*c).to_string();
        let c_label = (*c).to_string();
        swatch_list.push(
            el("button")
                .class("swatch")
                .attr("type", "button")
                .attr("role", "radio")
                .attr("aria-label", c_label.clone())
                .attr("data-c", c_label.clone())
                .attr("style", format!("--c: {c_label}"))
                .bound_attr("aria-checked", mark.clone())
                .onclick(move || {
                    color_sig.set(c_owned.clone());
                    paint();
                })
                .build(),
        );
    }
    let custom = {
        let color_sig = color.clone();
        let paint = paint.clone();
        el("input")
            .class("input")
            .attr("type", "color")
            .attr("id", "u-color")
            .attr("aria-label", "Eigene Farbe")
            .bound_attr("value", color.clone())
            .oninput(move |v: String| {
                color_sig.set(v.to_lowercase());
                paint();
            })
            .build()
    };
    swatch_list.push(custom);
    let swatches = el("div")
        .class("swatches")
        .attr("role", "radiogroup")
        .attr("aria-label", "Farbe")
        .children(swatch_list)
        .build();

    // Vault-Zugriffe: nur beim Anlegen.
    let picks: Vec<Pick> = if edit {
        Vec::new()
    } else {
        spaces
            .iter()
            .map(|s| {
                let sname = s.s("name");
                let label = if sname.is_empty() { s.s("id") } else { sname };
                Pick {
                    id: s.s("id"),
                    label,
                    cb_id: dom::uid("u-v"),
                    checked: signal(false),
                    disabled: signal(true),
                    role: signal("write".to_string()),
                }
            })
            .collect()
    };

    let vault_field = if edit {
        None
    } else {
        let mut fs = el("fieldset")
            .class("field")
            .class("picks")
            .child(el("legend").child("Zugriff auf Vaults").build());
        if picks.is_empty() {
            fs = fs.child(
                el("span")
                    .class("hint")
                    .child("Noch kein Vault vorhanden – der Zugriff lässt sich später zuweisen.")
                    .build(),
            );
        } else {
            for p in &picks {
                fs = fs.child(pick_row(p));
            }
            fs = fs.child(el("span").class("hint").child(ROLE_HINT).build());
        }
        Some(fs.build())
    };

    let mut id_field = el("div")
        .class("field")
        .child(el("label").attr("for", "u-id").child("Kennung").build())
        .child(id_input);
    if !edit {
        id_field = id_field.child(
            el("span")
                .class("hint")
                .attr("id", "u-id-hint")
                .child(ID_HINT)
                .build(),
        );
    }
    let err_line = el("div")
        .class("form-error")
        .attr("id", "u-err")
        .attr("role", "alert")
        .child(err.clone())
        .build();

    let mut body_items: Vec<View> = vec![
        el("div")
            .class("field")
            .child(el("label").attr("for", "u-name").child("Name").build())
            .child(name_input)
            .build(),
        id_field.build(),
        el("div")
            .class("field")
            .child(el("span").class("label").child("Farbe").build())
            .child(swatches)
            .build(),
    ];
    if let Some(vf) = vault_field {
        body_items.push(vf);
    }
    body_items.push(err_line);
    let body = fragment(body_items);

    // Ergebnis von `close(..)` beim Anlegen (JS `created`).
    let created: Rc<RefCell<Option<Created>>> = Rc::new(RefCell::new(None));

    let submit = {
        let name = name.clone();
        let ident = ident.clone();
        let err = err.clone();
        let color = color.clone();
        let picks = picks.clone();
        let created = created.clone();
        let uid = uid.clone();
        move |ctl: DialogCtl| -> BoxFut<()> {
            let name = name.clone();
            let ident = ident.clone();
            let err = err.clone();
            let color = color.clone();
            let picks = picks.clone();
            let created = created.clone();
            let uid = uid.clone();
            Box::pin(async move {
                let i = ident.get_untracked().trim().to_string();
                let n = name.get_untracked().trim().to_string();
                let taken = format!("Die Kennung „{i}“ ist schon vergeben.");
                if n.is_empty() {
                    err.set(ERR_NAME.to_string());
                    dom::focus("u-name");
                    return;
                }
                if uid.is_none() && !valid_id(&i) {
                    err.set(ERR_ID.to_string());
                    dom::focus("u-id");
                    return;
                }
                if uid.is_none() && state::users().iter().any(|x| x.s("id") == i) {
                    err.set(taken.clone());
                    dom::focus("u-id");
                    return;
                }
                let color = color.get_untracked();
                let opts = Opts {
                    method: if uid.is_some() {
                        Method::Patch
                    } else {
                        Method::Post
                    },
                    body: Some(if uid.is_some() {
                        json!({ "name": &n, "color": &color })
                    } else {
                        json!({ "id": &i, "name": &n, "color": &color })
                    }),
                    quiet: true,
                    ..Opts::default()
                };
                let path = match &uid {
                    Some(old) => format!("users/{}", enc(old)),
                    None => "users".to_string(),
                };
                if let Err(e) = api(&path, opts).await {
                    // 409 = Kennung vergeben; sonst die Servermeldung.
                    err.set(if e.status == 409 { taken } else { e.message });
                    return;
                }
                let mut failed: Vec<String> = Vec::new();
                let mut vaults: Vec<String> = Vec::new();
                for p in &picks {
                    if !p.checked.get_untracked() {
                        continue;
                    }
                    let role = p.role.get_untracked();
                    if set_member(&p.id, &i, &role, true).await.is_err() {
                        failed.push(p.label.clone());
                    }
                    vaults.push(format!("{} · {}", p.label, role_label(&role)));
                }
                if let Some(old) = &uid {
                    ctl.close(Some(old.clone()));
                    return;
                }
                *created.borrow_mut() = Some(Created {
                    id: i.clone(),
                    name: n,
                    vaults,
                    failed,
                });
                ctl.close(Some(i));
            })
        }
    };

    let title = if edit {
        "Person bearbeiten"
    } else {
        "Neue Person"
    };
    let mut spec = DialogSpec::new(
        title,
        body,
        vec![
            DialogButton::new("Abbrechen", None, Kind::Tonal),
            DialogButton::new(if edit { "Speichern" } else { "Anlegen" }, None, Kind::Filled)
                .on_click(submit),
        ],
    );
    spec.cancel_value = None;
    spec.on_open = Some(Box::new(|_ctl| {
        // JS `name.focus()`.
        dom::focus("u-name");
    }));

    let res = open_dialog(spec).await;
    let id = res?;
    // Bearbeiten: kein zweiter Schritt.
    if uid.is_some() {
        return Some(UserDialogResult {
            id,
            invite: false,
        });
    }
    let Some(created) = created.borrow_mut().take() else {
        return Some(UserDialogResult {
            id,
            invite: false,
        });
    };

    // Erfolgsansicht mit dem nächsten Schritt.
    let zugriff = if created.vaults.is_empty() {
        "noch kein Vault".to_string()
    } else {
        created.vaults.join(", ")
    };
    let mut body_items = vec![
        el("p")
            .child(el("strong").child(created.name.clone()).build())
            .child(" ist angelegt.")
            .build(),
        el("dl")
            .class("kv")
            .class("compact")
            .child(el("dt").child("Zugriff").build())
            .child(el("dd").child(zugriff).build())
            .build(),
    ];
    if !created.failed.is_empty() {
        body_items.push(
            el("p")
                .class("warn-note")
                .child(format!("Zuweisung fehlgeschlagen: {}", created.failed.join(", ")))
                .build(),
        );
    }
    body_items.push(
        el("p")
            .class("dim")
            .class("small")
            .child("Damit ein Gerät sich verbinden kann, braucht es einen Einladungscode.")
            .build(),
    );
    let mut spec = DialogSpec::new(
        "Person angelegt",
        fragment(body_items),
        vec![
            DialogButton::new("Fertig", Some("done"), Kind::Tonal),
            DialogButton::new("Einladungscode erzeugen", Some("invite"), Kind::Filled),
        ],
    );
    spec.cancel_value = Some("done".to_string());
    let next = open_dialog(spec).await;
    Some(UserDialogResult {
        id: created.id,
        invite: next.as_deref() == Some("invite"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_id_wie_js_regex() {
        assert!(valid_id("anna"));
        assert!(valid_id("anna_schmidt-2"));
        assert!(valid_id(&"a".repeat(64)));
        assert!(!valid_id(""));
        assert!(!valid_id(&"a".repeat(65)));
        assert!(!valid_id("Anna"));
        assert!(!valid_id("anna schmidt"));
        assert!(!valid_id("anna.schmidt"));
    }

    #[test]
    fn hex6_wie_js_regex() {
        assert!(hex6("#e5534b"));
        assert!(hex6("#E5534B"));
        assert!(!hex6("#e5534"));
        assert!(!hex6("#e5534bb"));
        assert!(!hex6("e5534b"));
        assert!(!hex6("#gggggg"));
        assert!(!hex6(""));
    }
}
