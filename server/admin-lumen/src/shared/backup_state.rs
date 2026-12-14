//! Port app.js 1245-1290 (Sicherungs-Zustand für Übersicht und Sicherungen).
use crate::core::fmt::{fmt_abs, fmt_date_utc, fmt_rel, plural};
use crate::core::http::{enc, post};
use crate::core::json::J;
use crate::ui::btn::Btn;
use crate::ui::toast::{toast_opts, ToastKind, ToastOpts};
use serde_json::Value;

pub const DAY: f64 = 86400.0;

pub fn is_safety(b: &Value) -> bool {
    if b.is_null() || b.s("kind") != "manual" {
        return false;
    }
    match b.get("label") {
        Some(Value::String(s)) => s.starts_with("vor wiederherstellung"),
        _ => false,
    }
}

pub fn backup_title(b: &Value) -> String {
    if b.is_null() {
        return "–".to_string();
    }
    if is_safety(b) {
        return "Sicherheitskopie".to_string();
    }
    let label = b.s("label");
    if !label.is_empty() {
        return label;
    }
    if b.s("kind") == "auto" {
        format!("Automatisch, {}", fmt_date_utc(b.f("created")))
    } else {
        format!("Von Hand, {}", fmt_abs(b.f("created"), false))
    }
}

/// Datum einer Sicherung: automatische tragen nur ein Datum (Mitternacht UTC), manuelle eine echte Uhrzeit
pub fn backup_when(b: &Value) -> String {
    if b.s("kind") == "auto" {
        fmt_date_utc(b.f("created"))
    } else {
        fmt_abs(b.f("created"), false)
    }
}

/// Alter in Sekunden.
pub fn backup_age(b: &Value) -> f64 {
    // automatische: ab Ende des Tages gerechnet wäre zu optimistisch – Erstellung kurz nach 0 Uhr UTC
    js_sys::Date::now() / 1000.0 - b.f("created")
}

#[derive(Clone, Debug)]
pub struct BackupHealth {
    pub text: String,
    pub sub: String,
    /// "ok" | "warn" | "danger"
    pub tone: &'static str,
    pub warn: Option<String>,
}

pub fn backup_health(b: &Value) -> Option<BackupHealth> {
    if b.is_null() {
        return None;
    }
    let last = b.o("last");
    let last_auto = b.o("lastAuto");
    let has_last = !last.is_null();
    let has_last_auto = !last_auto.is_null();
    let auto = b.b("auto");

    if !has_last {
        return Some(BackupHealth {
            text: "Noch keine Sicherung".to_string(),
            sub: if auto {
                "die erste entsteht innerhalb der nächsten Stunde".to_string()
            } else {
                "automatische Sicherung ist aus".to_string()
            },
            tone: "danger",
            warn: if auto {
                None
            } else {
                Some(
                    "Es gibt noch keine Sicherung, und die automatische Sicherung ist aus."
                        .to_string(),
                )
            },
        });
    }

    let last_text = if last.s("kind") == "auto" {
        format!("{} (automatisch)", fmt_date_utc(last.f("created")))
    } else {
        format!("{} (von Hand)", fmt_rel(last.f("created")))
    };
    let count_text = plural(b.f("count"), "Sicherung", "Sicherungen");

    if auto {
        if !has_last_auto {
            return Some(BackupHealth {
                text: last_text,
                sub: format!("automatisch täglich · {}", count_text),
                tone: "ok",
                warn: None,
            });
        }
        let age = backup_age(&last_auto);
        // created = Mitternacht UTC; die nächste entsteht bis ca. 01:00 UTC des Folgetags
        if age > 26.0 * 3600.0 {
            let days = (age / DAY).floor() as i64;
            return Some(BackupHealth {
                text: last_text,
                sub: format!("automatisch täglich · {}", count_text),
                tone: "warn",
                warn: Some(format!(
                    "Die letzte automatische Sicherung ist {} {} alt. Im Server-Log nach „Sicherung“ suchen.",
                    days,
                    if days == 1 { "Tag" } else { "Tage" }
                )),
            });
        }
        return Some(BackupHealth {
            text: last_text,
            sub: format!("automatisch täglich · {}", count_text),
            tone: "ok",
            warn: None,
        });
    }

    let age = backup_age(&last);
    let days = (age / DAY).floor() as i64;
    Some(BackupHealth {
        text: last_text,
        sub: format!("automatische Sicherung aus · {}", count_text),
        tone: "warn",
        warn: Some(if age > 7.0 * DAY {
            format!(
                "Automatische Sicherungen sind aus, die letzte Sicherung ist {} Tage alt.",
                days
            )
        } else {
            "Automatische Sicherungen sind aus.".to_string()
        }),
    })
}

/// "Jetzt sichern": POST backups, Toast mit Link, dann `on_done(backup)`.
pub async fn backup_now(btn: &Btn, on_done: Option<Box<dyn FnOnce(Value)>>) {
    btn.busy(
        Some("Sichere …"),
        async move {
            if let Ok(b) = post("backups", serde_json::json!({})).await {
                toast_opts(
                    "Sicherung angelegt",
                    ToastKind::Ok,
                    ToastOpts {
                        href: Some(format!("#/backups/{}", enc(&b.s("name")))),
                        link_text: Some("Ansehen".to_string()),
                        ..Default::default()
                    },
                );
                if let Some(f) = on_done {
                    f(b);
                }
            }
        },
    )
    .await;
}
