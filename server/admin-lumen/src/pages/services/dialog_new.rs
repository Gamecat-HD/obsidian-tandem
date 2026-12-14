//! Dialog „Neue Schnittstelle“: Name, Kennung (Slug-Vorschlag aus dem
//! Namen) und Vault-Auswahl mit „Lesen“ — JS `serviceDialog`
//! (app.js 2264-2305).

use super::ctx::{NewService, E2EE_NO_API};
use crate::core::dom;
use crate::core::events::{target_checked, Ev, On};
use crate::core::http::{api, Method, Opts};
use crate::core::json::J;
use crate::core::task::BoxFut;
use crate::core::util::slugify;
use crate::state;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use lumen::{el, fragment, signal, Signal, View};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Ein Vault in „Darf lesen“ (`picks` im JS).
#[derive(Clone)]
struct Pick {
    /// Vault-Kennung (`s.id`).
    id: String,
    /// Anzeige: Name, sonst Kennung (`s.name || s.id`).
    label: String,
    /// id der Checkbox (`nextId('sv-v')`).
    dom_id: String,
    /// E2EE-Vault: Checkbox gesperrt.
    locked: bool,
    /// Angehakt?
    on: Signal<bool>,
}

/// `div.pick` mit Checkbox, Label und ggf. „verschlüsselt“.
fn pick_view(p: &Pick) -> View {
    let mut cb = el("input")
        .attr("type", "checkbox")
        .attr("id", p.dom_id.as_str());
    if p.locked {
        cb = cb.attr("disabled", "");
    }
    let on = p.on.clone();
    let cb = cb
        .on(Ev::Change, move |e| on.set(target_checked(e)))
        .build();
    let mut row = el("div").class("pick");
    if p.locked {
        row = row.attr("title", E2EE_NO_API);
    }
    row.child(cb)
        .child(
            el("label")
                .attr("for", p.dom_id.as_str())
                .child(p.label.clone())
                .build(),
        )
        .child_opt(p.locked.then(|| {
            el("span")
                .class("dim")
                .class("small")
                .child("verschlüsselt")
                .build()
        }))
        .build()
}

/// Kennung nach `/^[a-z0-9_-]{1,64}$/` prüfen (ohne Regex).
fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 64
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// JS `serviceDialog(spaces, services)` (app.js 2264): Öffnet den Dialog
/// und liefert `{id, name, token, spaces}` oder `None` beim Abbrechen.
/// `services` dient der Vorab-Prüfung auf vergebene Kennungen;
/// E2EE-Vaults sind nicht auswählbar (gesperrte Checkbox).
pub async fn service_dialog(spaces: &[Value], services: &[Value]) -> Option<NewService> {
    let name = signal(String::new());
    let ident = signal(String::new());
    let err = signal(String::new());
    // `idTouched`: Kennung wurde von Hand getippt.
    let touched = Rc::new(Cell::new(false));

    // Feld „Name“: schlägt die Kennung vor, solange sie unangetastet ist.
    let name_input = {
        let ident = ident.clone();
        let name_sig = name.clone();
        let err = err.clone();
        let touched = touched.clone();
        el("input")
            .class("input")
            .attr("id", "sv-name")
            .attr("type", "text")
            .attr("autocomplete", "off")
            .attr("placeholder", "z. B. Lernplattform")
            .attr("aria-describedby", "sv-err")
            .bound_attr("value", name.clone())
            .oninput(move |v: String| {
                if !touched.get() {
                    ident.set(slugify(&v));
                }
                name_sig.set(v);
                err.set(String::new());
            })
            .build()
    };

    // Feld „Kennung“: Tippen merkt sich, dass sie von Hand gesetzt wurde.
    let id_input = {
        let ident_sig = ident.clone();
        let err = err.clone();
        let touched = touched.clone();
        el("input")
            .class("input")
            .class("mono")
            .attr("id", "sv-id")
            .attr("type", "text")
            .attr("autocomplete", "off")
            .attr("spellcheck", "false")
            .attr("placeholder", "z. B. lernplattform")
            .attr("aria-describedby", "sv-id-hint sv-err")
            .bound_attr("value", ident.clone())
            .oninput(move |v: String| {
                touched.set(!v.is_empty());
                ident_sig.set(v);
                err.set(String::new());
            })
            .build()
    };

    let picks: Vec<Pick> = spaces
        .iter()
        .map(|s| {
            let label = {
                let n = s.s("name");
                if n.is_empty() {
                    s.s("id")
                } else {
                    n
                }
            };
            Pick {
                id: s.s("id"),
                label,
                dom_id: dom::uid("sv-v"),
                locked: state::e2ee_of(s) != "off",
                on: signal(false),
            }
        })
        .collect();

    let mut picks_box = el("fieldset")
        .class("field")
        .class("picks")
        .child(el("legend").child("Darf lesen").build());
    if picks.is_empty() {
        picks_box = picks_box.child(
            el("span")
                .class("hint")
                .child("Noch kein Vault vorhanden – der Zugriff lässt sich später zuweisen.")
                .build(),
        );
    } else {
        for p in &picks {
            picks_box = picks_box.child(pick_view(p));
        }
    }
    if picks.iter().any(|p| p.locked) {
        picks_box = picks_box.child(
            el("span")
                .class("hint")
                .child("Verschlüsselte Vaults kann die Lese-API nicht liefern.")
                .build(),
        );
    }

    let err_line = el("div")
        .class("form-error")
        .attr("id", "sv-err")
        .attr("role", "alert")
        .child(err.clone())
        .build();

    let body = fragment(vec![
        el("div")
            .class("field")
            .child(el("label").attr("for", "sv-name").child("Name").build())
            .child(name_input)
            .build(),
        el("div")
            .class("field")
            .child(el("label").attr("for", "sv-id").child("Kennung").build())
            .child(id_input)
            .child(
                el("span")
                    .class("hint")
                    .attr("id", "sv-id-hint")
                    .child("a–z, 0–9, _ und -; lässt sich später nicht ändern.")
                    .build(),
            )
            .build(),
        picks_box.build(),
        err_line,
    ]);

    // Ergebnis von `close({id, name, token, spaces})`; `open_dialog` liefert
    // nur `Option<String>`, daher der Umweg über die Zelle.
    let result: Rc<RefCell<Option<NewService>>> = Rc::new(RefCell::new(None));

    let create = {
        let result = result.clone();
        let name = name.clone();
        let ident = ident.clone();
        let err = err.clone();
        let picks = picks.clone();
        let services: Vec<Value> = services.to_vec();
        move |ctl: DialogCtl| -> BoxFut<()> {
            let result = result.clone();
            let name = name.clone();
            let ident = ident.clone();
            let err = err.clone();
            let picks = picks.clone();
            let services = services.clone();
            Box::pin(async move {
                let i = ident.get_untracked().trim().to_string();
                let n = name.get_untracked().trim().to_string();
                let taken = format!("Die Kennung „{i}“ ist schon vergeben.");
                if n.is_empty() {
                    err.set("Name fehlt.".to_string());
                    dom::focus("sv-name");
                    return;
                }
                if !valid_id(&i) {
                    err.set("Kennung: nur a–z, 0–9, _ und -.".to_string());
                    dom::focus("sv-id");
                    return;
                }
                if services.iter().any(|x| x.s("id") == i) {
                    err.set(taken.clone());
                    dom::focus("sv-id");
                    return;
                }
                // Angehakte, nicht gesperrte Vaults in Listen-Reihenfolge.
                let chosen: Vec<String> = picks
                    .iter()
                    .filter(|p| !p.locked && p.on.get_untracked())
                    .map(|p| p.id.clone())
                    .collect();
                let body = json!({ "id": &i, "name": &n, "spaces": &chosen });
                let opts = Opts {
                    method: Method::Post,
                    body: Some(body),
                    quiet: true,
                    ..Opts::default()
                };
                match api("services", opts).await {
                    Ok(r) => {
                        *result.borrow_mut() = Some(NewService {
                            id: r.s("id"),
                            name: n,
                            token: r.s("token"),
                            spaces: chosen,
                        });
                        ctl.close(Some("ok".to_string()));
                    }
                    // 409 = Kennung vergeben; sonst die Servermeldung.
                    Err(e) => {
                        err.set(if e.status == 409 { taken } else { e.message });
                    }
                }
            })
        }
    };

    let mut spec = DialogSpec::new(
        "Neue Schnittstelle",
        body,
        vec![
            DialogButton::new("Abbrechen", None, Kind::Tonal),
            DialogButton::new("Anlegen", None, Kind::Filled)
                .default_btn()
                .on_click(create),
        ],
    );
    spec.cancel_value = None;
    spec.on_open = Some(Box::new(|_ctl| {
        // JS `name.focus()`.
        dom::focus("sv-name");
    }));

    let outcome = open_dialog(spec).await;
    if outcome.as_deref() == Some("ok") {
        result.borrow_mut().take()
    } else {
        None
    }
}
