//! Status-Marken und Wiederherstellen-Dialog (app.js 5354-5423):
//! STATUS/statusBadge, restoreDialog.
use super::ctx::BackupCounts;
use crate::core::fmt::{fmt_num, plural};
use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::core::task::BoxFut;
use crate::shared::backup_state::backup_when;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::widgets::badge;
use lumivy::{fragment, signal, view, View};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

const FOOT_BASE: &str = "Vorher wird der aktuelle Stand automatisch gesichert.";
const FOOT_PRUNE: &str =
    " Dateien im Papierkorb lassen sich im Vault wiederherstellen.";

/// Argumente von `restoreDialog({ backup, space, entries, all, added, online,
/// spaceTitle, counts })` (app.js 5364).
#[derive(Clone, Debug, Default)]
pub struct RestoreArgs {
    pub backup: Value,
    pub space: String,
    pub entries: Vec<Value>,
    pub all: bool,
    pub added: Vec<Value>,
    pub online: Vec<Value>,
    pub space_title: Option<String>,
    pub counts: BackupCounts,
}

/// Status-Marke (`changed`/`moved`/`missing`/`added`; `same` -> None).
pub fn status_badge(s: &str) -> Option<View> {
    match s {
        "changed" => Some(badge("Geändert", Some("warn"))),
        "moved" => Some(badge("Verschoben", Some("accent"))),
        "missing" => Some(badge("Fehlt heute", Some("danger"))),
        "added" => Some(badge("Neu seit Sicherung", None)),
        _ => None,
    }
}

fn foot_with_prune(on: bool) -> String {
    if on {
        format!("{FOOT_BASE}{FOOT_PRUNE}")
    } else {
        FOOT_BASE.to_string()
    }
}

/// `o.name || o.user` sowie `o.device || 'Gerät'` als Anzeige.
fn open_device_label(o: &Value) -> String {
    let name = o.s("name");
    let who = if name.is_empty() { o.s("user") } else { name };
    let device = o.s("device");
    let dev = if device.is_empty() {
        "Gerät".to_string()
    } else {
        device
    };
    format!("{} ({})", who, dev)
}

/// Wiederherstellen-Dialog; `Some(antwort)` oder None bei Abbruch/Fehler.
pub async fn restore_dialog(args: RestoreArgs) -> Option<Value> {
    let RestoreArgs {
        backup,
        space,
        entries,
        all,
        added,
        online,
        space_title,
        counts,
    } = args;

    let when = backup_when(&backup);
    let backup_name = backup.s("name");
    let ids: HashSet<String> = entries.iter().map(|e| e.s("id")).collect();
    let open_here: Vec<Value> = online
        .iter()
        .filter(|o| {
            o.a("files").iter().any(|f| {
                f.s("space") == space && (all || ids.contains(&f.s("doc")))
            })
        })
        .cloned()
        .collect();
    let conn = online.len();

    let running = Rc::new(Cell::new(false));
    let prune_checked = signal(false);
    let foot_text = signal(FOOT_BASE.to_string());

    let mut parts: Vec<View> = Vec::new();

    if all {
        let title_space = space_title.unwrap_or_else(|| space.clone());
        parts.push(view! {
            <p>
                <strong>{title_space}</strong>
                {format!(" wird auf den Stand vom {} zurückgesetzt.", when)}
            </p>
        });

        let mut facts: Vec<View> = Vec::new();
        if counts.changed > 0 {
            facts.push(view! { <dt>"Inhalt geändert"</dt> });
            facts.push(view! { <dd>{fmt_num(counts.changed as f64)}</dd> });
        }
        if counts.moved > 0 {
            facts.push(view! { <dt>"Verschoben"</dt> });
            facts.push(view! { <dd>{fmt_num(counts.moved as f64)}</dd> });
        }
        if counts.missing > 0 {
            facts.push(view! { <dt>"Wiederhergestellt (heute gelöscht)"</dt> });
            facts.push(view! { <dd>{fmt_num(counts.missing as f64)}</dd> });
        }
        if !facts.is_empty() {
            parts.push(view! { <dl class="kv compact">{facts}</dl> });
        }

        if !added.is_empty() {
            let list_hidden = signal(true);
            let show_label = signal("anzeigen".to_string());
            let aria_expanded = signal("false".to_string());

            let prune_input = view! {
                <input
                    type="checkbox"
                    id="rs-prune"
                    bind:checked={prune_checked}
                    on:change={move |_| {
                        foot_text.set(foot_with_prune(prune_checked.get_untracked()));
                    }}
                />
            };

            let prune_label = view! {
                <label for="rs-prune">{format!(
                    "Seit der Sicherung neu angelegte Dateien in den Papierkorb legen ({})",
                    fmt_num(added.len() as f64)
                )}</label>
            };

            let show_btn = view! {
                <button
                    class="linkish small"
                    type="button"
                    aria-expanded={aria_expanded}
                    on:click={move || {
                        let next_hidden = !list_hidden.get_untracked();
                        list_hidden.set(next_hidden);
                        show_label.set(if next_hidden {
                            "anzeigen".to_string()
                        } else {
                            "ausblenden".to_string()
                        });
                        aria_expanded.set(if next_hidden {
                            "false".to_string()
                        } else {
                            "true".to_string()
                        });
                    }}
                >{show_label}</button>
            };

            let mut list_items: Vec<View> = Vec::new();
            for a in added.iter().take(50) {
                list_items.push(view! { <li>{a.s("path")}</li> });
            }
            if added.len() > 50 {
                list_items.push(view! {
                    <li class="dim">{format!("und {} weitere", added.len() - 50)}</li>
                });
            }

            parts.push(view! {
                <div class="field row wrap">{prune_input}{prune_label}{show_btn}</div>
            });
            parts.push(view! {
                <ul class="plain-list mono small" hidden={list_hidden}>{list_items}</ul>
            });
        }

        if conn > 0 {
            parts.push(view! {
                <p class="dim small">{format!(
                    "{} mit diesem Vault verbunden und {} den Stand sofort.",
                    plural(conn as f64, "Gerät ist", "Geräte sind"),
                    if conn == 1 { "übernimmt" } else { "übernehmen" }
                )}</p>
            });
        }
    } else {
        let n = entries.len();
        parts.push(view! {
            <p>{format!(
                "{} auf den Stand vom {} zurückgesetzt:",
                if n == 1 {
                    "Diese Datei wird".to_string()
                } else {
                    format!("{} werden", plural(n as f64, "Datei", "Dateien"))
                },
                when
            )}</p>
        });

        let mut path_items: Vec<View> = Vec::new();
        for e in entries.iter().take(8) {
            path_items.push(view! { <li>{e.s("path")}</li> });
        }
        if n > 8 {
            path_items.push(view! {
                <li class="dim">{format!("und {} weitere", n - 8)}</li>
            });
        }
        parts.push(view! {
            <ul class="plain-list mono small">{path_items}</ul>
        });

        let miss = entries
            .iter()
            .filter(|e| e.s("status") == "missing")
            .count();
        let moved: Vec<&Value> = entries
            .iter()
            .filter(|e| e.so("livePath").is_some() && e.s("status") != "missing")
            .collect();
        let changed = entries
            .iter()
            .filter(|e| e.s("status") == "changed")
            .count();

        let mut cons: Vec<View> = Vec::new();
        if miss > 0 {
            let text = if miss == 1 {
                "1 gelöschte Datei wird wiederhergestellt.".to_string()
            } else {
                format!(
                    "{} gelöschte Dateien werden wiederhergestellt.",
                    fmt_num(miss as f64)
                )
            };
            cons.push(view! { <li>{text}</li> });
        }
        if moved.len() == 1 {
            let live = moved.first().map(|e| e.s("livePath")).unwrap_or_default();
            cons.push(view! {
                <li>
                    "1 Datei wird an ihren alten Pfad zurückverschoben (heute: "
                    <code>{live}</code>
                    ")."
                </li>
            });
        } else if !moved.is_empty() {
            cons.push(view! {
                <li>{format!(
                    "{} Dateien werden an ihre alten Pfade zurückverschoben.",
                    fmt_num(moved.len() as f64)
                )}</li>
            });
        }
        if changed > 0 {
            let text = if changed == 1 {
                "1 Datei bekommt ihren alten Inhalt.".to_string()
            } else {
                format!(
                    "{} Dateien bekommen ihren alten Inhalt.",
                    fmt_num(changed as f64)
                )
            };
            cons.push(view! { <li>{text}</li> });
        }
        if !cons.is_empty() {
            parts.push(view! { <ul class="plain-list">{cons}</ul> });
        }

        if n > 200 {
            parts.push(view! {
                <p class="dim small">"Für viele Dateien ist „Ganzen Vault zurücksetzen“ einfacher."</p>
            });
        }

        if !open_here.is_empty() {
            let mut seen: HashSet<String> = HashSet::new();
            let mut names: Vec<String> = Vec::new();
            for o in &open_here {
                let label = open_device_label(o);
                if seen.insert(label.clone()) {
                    names.push(label);
                }
            }
            parts.push(view! {
                <p class="warn-note">{format!(
                    "Gerade geöffnet bei {}. Die Änderung kommt dort sofort an; was danach getippt wird, bleibt erhalten.",
                    names.join(", ")
                )}</p>
            });
        } else if conn > 0 {
            parts.push(view! {
                <p class="dim small">{format!(
                    "{} die Änderung sofort.",
                    plural(
                        conn as f64,
                        "verbundenes Gerät übernimmt",
                        "verbundene Geräte übernehmen"
                    )
                )}</p>
            });
        }
    }

    parts.push(view! {
        <p class="dim small">{foot_text}</p>
    });
    let body = fragment(parts);

    let entry_count = entries.len();
    let title = if all {
        "Vault zurücksetzen".to_string()
    } else if entry_count == 1 {
        "Datei wiederherstellen".to_string()
    } else {
        "Dateien wiederherstellen".to_string()
    };
    let main_label = if all {
        "Vault zurücksetzen".to_string()
    } else if entry_count == 1 {
        "Wiederherstellen".to_string()
    } else {
        format!(
            "{} wiederherstellen",
            plural(entry_count as f64, "Datei", "Dateien")
        )
    };
    let main_kind = if all {
        Kind::DangerFilled
    } else {
        Kind::Filled
    };

    let result_slot: Rc<RefCell<Option<Value>>> = Rc::new(RefCell::new(None));

    let main_btn = DialogButton::new(&main_label, None, main_kind)
        .busy_label("Stelle wieder her …")
        .on_click({
            let running = running.clone();
            let result_c = result_slot.clone();
            move |ctl: DialogCtl| {
                let running = running.clone();
                let result_c = result_c.clone();
                let space = space.clone();
                let backup_name = backup_name.clone();
                let entries = entries.clone();
                Box::pin(async move {
                    running.set(true);
                    let req = if all {
                        json!({
                            "space": space,
                            "all": true,
                            "prune": prune_checked.get_untracked()
                        })
                    } else {
                        let docs: Vec<String> =
                            entries.iter().map(|e| e.s("id")).collect();
                        json!({ "space": space, "docs": docs })
                    };
                    let opts = Opts {
                        method: Method::Post,
                        body: Some(req),
                        ..Default::default()
                    };
                    let path = format!("backups/{}/restore", enc(&backup_name));
                    match api(&path, opts).await {
                        Ok(r) => {
                            running.set(false);
                            let stored = if r.is_null() { json!({}) } else { r };
                            *result_c.borrow_mut() = Some(stored);
                            ctl.close(Some("ok".to_string()));
                        }
                        Err(_) => {
                            running.set(false);
                        }
                    }
                })
            }
        });

    let running_lock = running.clone();
    let spec = DialogSpec {
        title,
        body,
        buttons: vec![
            DialogButton::new("Abbrechen", None, Kind::Tonal),
            main_btn,
        ],
        wide: false,
        cancel_value: None,
        lock: Some(Rc::new(move || running_lock.get())),
        described_by: None,
        on_open: None,
    };

    match open_dialog(spec).await {
        Some(_) => {
            let out = result_slot
                .borrow()
                .clone()
                .unwrap_or_else(|| json!({}));
            Some(out)
        }
        None => None,
    }
}
