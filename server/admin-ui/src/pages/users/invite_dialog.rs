//! Dialog „Gerät einladen“ samt Einladungscode-Anzeige und Anleitung:
//! JS `inviteDialog` (app.js 1941-2010). Wird auch von der Vault-Ansicht
//! (app.js 3946, mit `opts.space`) genutzt. Auftrag: P-users-invite_dialog.
use crate::core::clipboard::copy_text_in;
use crate::core::dom;
use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::core::task::BoxFut;
use crate::pages::users::ctx::{memberships_of, who_of, Reload};
use crate::shared::members::set_member;
use crate::state::space_name;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::form::{role_label, role_select, select};
use lumivy::{fragment, signal, view, Signal, View};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Optionen von `inviteDialog(u, spaces, reload, opts)`: `space` = fester
/// Vault (aus der Vault-Ansicht), sonst `None`.
#[derive(Clone, Default)]
pub struct InviteOpts {
    pub space: Option<String>,
}

/// JS `inviteDialog(u, spaces, reload, opts)` (app.js 1942): Einladungscode
/// für genau einen Vault erzeugen (ggf. vorher Vault-Zugriff zuweisen),
/// Code/Anleitung anzeigen, danach ggf. neu laden.
pub async fn invite_dialog(u: &Value, spaces: &[Value], reload: Reload, opts: InviteOpts) {
    let who = who_of(u);
    let uid = u.s("id");
    let memberships_init = memberships_of(u);
    let memberships = Rc::new(RefCell::new(memberships_init.clone()));
    let changed = Rc::new(Cell::new(false));

    let needs_vault = memberships_init.is_empty() && !spaces.is_empty();
    let fixed: Option<Value> = opts
        .space
        .as_ref()
        .and_then(|sp| memberships_init.iter().find(|m| &m.s("id") == sp).cloned())
        .or_else(|| {
            if memberships_init.len() == 1 {
                memberships_init.first().cloned()
            } else {
                None
            }
        });
    let has_vault_sel = !needs_vault && fixed.is_none() && !memberships_init.is_empty();
    let target = Rc::new(RefCell::new(fixed.as_ref().map(|m| m.s("id"))));

    let hours_sig = signal("72".to_string());
    let hours_sel = select(
        "inv-hours",
        vec![
            ("24".to_string(), "1 Tag".to_string()),
            ("72".to_string(), "3 Tage".to_string()),
            ("168".to_string(), "7 Tage".to_string()),
        ],
        hours_sig,
        |_| {},
    );

    let space_sig = signal(spaces.first().map(|s| s.s("id")).unwrap_or_default());
    let space_sel = if needs_vault {
        Some(select(
            "inv-space",
            spaces
                .iter()
                .map(|s| (s.s("id"), display_name(s)))
                .collect(),
            space_sig,
            |_| {},
        ))
    } else {
        None
    };
    let role_sig = signal("write".to_string());
    let role_sel = if needs_vault {
        Some(role_select("inv-role", role_sig, "Rolle", |_| {}))
    } else {
        None
    };

    let vault_sig = signal(
        memberships_init
            .first()
            .map(|m| m.s("id"))
            .unwrap_or_default(),
    );
    let vault_sel = if has_vault_sel {
        Some(select(
            "inv-vault",
            memberships_init
                .iter()
                .map(|m| (m.s("id"), display_name(m)))
                .collect(),
            vault_sig,
            |_| {},
        ))
    } else {
        None
    };

    let mut body_items: Vec<View> = Vec::new();
    if needs_vault {
        body_items.push(view! {
            <p class="warn-note">
                <strong>{who.clone()}</strong>
                " hat noch keinen Vault-Zugriff. Ein Gerät könnte sich verbinden, sähe aber keine Dateien."
            </p>
        });
        if let Some(sel) = space_sel {
            body_items.push(field_view("inv-space", "Vault", sel));
        }
        if let Some(sel) = role_sel {
            body_items.push(field_view("inv-role", "Rolle", sel));
        }
    }
    if let Some(sel) = vault_sel {
        body_items.push(field_view("inv-vault", "Vault", sel));
    }
    if let Some(f) = &fixed {
        body_items.push(view! {
            <p>"Der Code gilt für den Vault "<strong>{display_name(f)}</strong>"."</p>
        });
    }
    if !memberships_init.is_empty() || needs_vault {
        body_items.push(view! {
            <p class="dim small">
                "Ein Gerät gehört zu einem Vault. Sollen auf einem Rechner zwei Vaults laufen, braucht jeder einen eigenen Code."
            </p>
        });
    }
    body_items.push(field_view("inv-hours", "Gültigkeit des Codes", hours_sel));

    let primary_label = if needs_vault {
        "Zuweisen und Code erzeugen"
    } else {
        "Code erzeugen"
    };
    let spaces_owned: Vec<Value> = spaces.to_vec();
    let primary = {
        let memberships = memberships.clone();
        let target = target.clone();
        let changed = changed.clone();
        let uid = uid.clone();
        let spaces_owned = spaces_owned.clone();
        move |ctl: DialogCtl| -> BoxFut<()> {
            let memberships = memberships.clone();
            let target = target.clone();
            let changed = changed.clone();
            let uid = uid.clone();
            let spaces_owned = spaces_owned.clone();
            Box::pin(async move {
                if needs_vault {
                    let space_id = space_sig.get_untracked();
                    let role_val = role_sig.get_untracked();
                    if set_member(&space_id, &uid, &role_val, false).await.is_err() {
                        return;
                    }
                    let name = space_name(&space_id, Some(&spaces_owned));
                    *memberships.borrow_mut() = vec![json!({
                        "id": space_id,
                        "name": name,
                        "role": role_val,
                    })];
                    *target.borrow_mut() = Some(space_id);
                    changed.set(true);
                } else if has_vault_sel {
                    *target.borrow_mut() = Some(vault_sig.get_untracked());
                }
                ctl.close(Some("go".to_string()));
            })
        }
    };

    let mut buttons = vec![DialogButton::new("Abbrechen", None, Kind::Tonal)];
    if needs_vault {
        buttons.push(DialogButton::new("Ohne Vault erzeugen", Some("none"), Kind::Tonal).left());
    }
    buttons.push(DialogButton::new(primary_label, None, Kind::Filled).on_click(primary));

    let focus_id = if needs_vault {
        "inv-space"
    } else if has_vault_sel {
        "inv-vault"
    } else {
        "inv-hours"
    };
    let mut spec = DialogSpec::new(
        &format!("Gerät für {who} einladen"),
        fragment(body_items),
        buttons,
    );
    spec.cancel_value = None;
    spec.on_open = Some(Box::new(move |_ctl| {
        let _ = dom::focus(focus_id);
    }));
    let choice = open_dialog(spec).await;
    if choice.is_none() {
        if changed.get() {
            reload(None).await;
        }
        return;
    }

    let hours_num = hours_sig
        .get_untracked()
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0);
    let target_val: Option<String> = target.borrow().clone();
    // Wie im JS (`JSON.stringify(Number(v))`): ganzzahlige Stunden als ganze
    // Zahl senden, sonst lehnt der Server (`InviteReq.hours: Option<i64>`) ab.
    let hours_json = if hours_num.is_finite()
        && hours_num.fract() == 0.0
        && hours_num.abs() < 9_007_199_254_740_992.0
    {
        json!(hours_num as i64)
    } else {
        json!(hours_num)
    };
    let resp = api(
        &format!("users/{}/invite", enc(&uid)),
        Opts {
            method: Method::Post,
            body: Some(json!({ "hours": hours_json, "space": target_val })),
            ..Default::default()
        },
    )
    .await;
    let r = match resp {
        Ok(v) => v,
        Err(_) => {
            if changed.get() {
                reload(None).await;
            }
            return;
        }
    };

    let code_raw = r.s("code");
    let code_display = if code_raw.is_empty() {
        "–".to_string()
    } else {
        code_raw.clone()
    };
    let server_hours = r.f("hours");
    let hours = if server_hours.is_finite() && server_hours != 0.0 {
        server_hours
    } else {
        hours_num
    };
    let server = dom::window().location().origin().unwrap_or_default();
    let vault: Option<Value> = memberships
        .borrow()
        .iter()
        .find(|m| match &target_val {
            Some(t) => &m.s("id") == t,
            None => false,
        })
        .cloned();

    let dauer = if hours >= 48.0 {
        format!("{} Tage", (hours / 24.0).round() as i64)
    } else {
        format!("{} Stunden", hours as i64)
    };
    let has_target = target_val.as_ref().map(|t| !t.is_empty()).unwrap_or(false);
    let target_display = if has_target {
        target_val.clone().unwrap_or_default()
    } else {
        "(noch kein Vault)".to_string()
    };
    let target_suffix = if has_target {
        " (wird beim Einlösen eingetragen, wenn das Feld leer ist)"
    } else {
        ""
    };
    let guide = format!(
        "Tandem einrichten:\n1. Den Vault in Obsidian öffnen → Einstellungen → Tandem\n2. Server: {server}\n3. Einladungscode: {code_raw} → „Einlösen“\n4. Space: {target_display}{target_suffix}\nDer Code gilt {dauer} und nur einmal."
    );

    let space_dd = match &vault {
        Some(v) => {
            let vid = v.s("id");
            let vname = v.s("name");
            let fallback = if vname.is_empty() {
                vid.clone()
            } else {
                vname.clone()
            };
            let name_part = if fallback.to_lowercase() == vid {
                String::new()
            } else {
                format!("{vname} · ")
            };
            let span_text = format!(" ({}{})", name_part, role_label(&v.s("role")));
            view! {
                <dd>
                    <code>{vid}</code>
                    <span class="dim">{span_text}</span>
                </dd>
            }
        }
        None => view! {
            <dd><span class="warn-text">"kein Vault – das Gerät sieht keine Dateien"</span></dd>
        },
    };
    let hint_text = if vault.is_some() {
        "Den Vault in Obsidian öffnen, unter Einstellungen → Tandem den Server eintragen und den Code einlösen. Ist das Feld „Space“ leer, wird es dabei ausgefüllt."
    } else {
        "In Obsidian unter Einstellungen → Tandem: Server eintragen und Code einlösen."
    };
    let body2 = fragment(vec![
        view! { <div class="code-big">{code_display}</div> },
        view! {
            <dl class="kv compact invite">
                <dt>"Server"</dt>
                <dd><code>{server.clone()}</code></dd>
                <dt>"Space"</dt>
                {space_dd}
                <dt>"Gültig"</dt>
                <dd>{format!("{dauer}, einmal einlösbar")}</dd>
            </dl>
        },
        view! { <p class="dim small">{hint_text}</p> },
    ]);

    let guide_label = signal("Anleitung kopieren".to_string());
    let guide_btn_text = guide.clone();
    let guide_button = DialogButton::new("Anleitung kopieren", None, Kind::Tonal)
        .left()
        .label_sig(guide_label)
        .on_click(move |ctl: DialogCtl| -> BoxFut<()> {
            let text = guide_btn_text.clone();
            Box::pin(async move {
                copy_with_feedback(&ctl, "Anleitung kopieren", guide_label, &text).await;
            })
        });
    let code_label = signal("Code kopieren".to_string());
    let code_btn_text = code_raw.clone();
    let code_button = DialogButton::new("Code kopieren", None, Kind::Tonal)
        .label_sig(code_label)
        .on_click(move |ctl: DialogCtl| -> BoxFut<()> {
            let text = code_btn_text.clone();
            Box::pin(async move {
                copy_with_feedback(&ctl, "Code kopieren", code_label, &text).await;
            })
        });
    let mut spec2 = DialogSpec::new(
        &format!("Einladungscode für {who}"),
        body2,
        vec![
            guide_button,
            code_button,
            DialogButton::new("Fertig", Some("done"), Kind::Filled),
        ],
    );
    spec2.cancel_value = None;
    let _ = open_dialog(spec2).await;

    if changed.get() {
        reload(None).await;
    }
}

/// Anzeige-Name (`name || id`).
fn display_name(v: &Value) -> String {
    let name = v.s("name");
    if name.is_empty() {
        v.s("id")
    } else {
        name
    }
}

/// `<div class="field"><label for>…</label>{input}</div>` wie im JS.
fn field_view(for_id: &str, label: &str, input: View) -> View {
    view! {
        <div class="field">
            <label for={for_id}>{label.to_string()}</label>
            {input}
        </div>
    }
}

/// Kopieren mit Rückmeldung am Dialogknopf („Kopiert“/„Nicht möglich“, 1,6 s)
/// wie JS `copyText(text, btn)`: setzt die Knopfbeschriftung über `label_sig`.
async fn copy_with_feedback(ctl: &DialogCtl, label: &str, label_sig: Signal<String>, text: &str) {
    // Rückfall-Textarea in den eigenen Dialog hängen (wie JS `btn.closest('dialog')`).
    let dlg = ctl.element();
    let host: Option<&web_sys::Element> = dlg.as_ref().map(|d| -> &web_sys::Element { &**d });
    let ok = copy_text_in(text, host).await;
    label_sig.set(if ok { "Kopiert" } else { "Nicht möglich" }.to_string());
    let original = label.to_string();
    dom::set_timeout(1600, move || {
        label_sig.set(original.clone());
    })
    .forget();
}
