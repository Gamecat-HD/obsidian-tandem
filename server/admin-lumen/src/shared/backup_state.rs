//! Port app.js 1245-1290 (Sicherungs-Zustand für Übersicht und Sicherungen).
use crate::core::fmt::{fmt_abs, fmt_date_utc, fmt_rel, plural};
use crate::core::http::{enc, post, ApiError};
use crate::core::json::{text, J};
use crate::core::task::BoxFut;
use crate::ui::btn::Btn;
use crate::ui::toast::{toast_opts, ToastKind, ToastOpts};
use serde_json::Value;

pub const DAY: f64 = 86400.0;

/// JS-Truthiness eines JSON-Werts (`!b`, `b.label`, `b.last || null`) auf
/// rohem Wert: null/false/0/leerer String sind falsch, Arrays/Objekte wahr.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n
            .as_f64()
            .map(|f| f != 0.0 && !f.is_nan())
            .unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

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
    if !js_truthy(b) {
        return "–".to_string();
    }
    if is_safety(b) {
        return "Sicherheitskopie".to_string();
    }
    // JS `if (b.label)`: nur Skalare werten (API liefert String/null-Label);
    // 0/false fallen durch statt als "0"/"false" im Titel zu landen.
    if let Some(label) = b.get("label") {
        if js_truthy(label) {
            match label {
                Value::String(s) => return s.clone(),
                Value::Number(_) | Value::Bool(_) => return text(label),
                _ => {}
            }
        }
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
    // JS `Number(b.created)`: explizit null/leer = 0, fehlend bleibt NaN (`J::f`).
    let created = match b.get("created") {
        Some(Value::Null) => 0.0,
        Some(Value::String(s)) if s.trim().is_empty() => 0.0,
        _ => b.f("created"),
    };
    js_sys::Date::now() / 1000.0 - created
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
    if !js_truthy(b) {
        return None;
    }
    let last = b.o("last");
    let last_auto = b.o("lastAuto");
    // JS `b.last || null`: Wahrheit über den Rohwert, nicht nur über
    // Objekte (`o()`); truthy Nicht-Objekte laufen mit leerem `last`
    // weiter (kind/created fehlen wie in JS).
    let has_last = b.get("last").map(js_truthy).unwrap_or(false);
    let has_last_auto = b.get("lastAuto").map(js_truthy).unwrap_or(false);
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

/// "Jetzt sichern" mit asynchronem Folge-Schritt (JS app.js:1284-1289):
/// POST backups, Toast mit Link, dann `await on_done(backup)` innerhalb
/// von `busy`, sodass Knopf/Fokus bis zum Ende des Folge-Schritts (z. B.
/// Neuladen) gesperrt bleiben. POST-Fehler wird durch `busy` an den
/// Aufrufer propagiert (Fehler-Toast entsteht zusätzlich in `http`).
pub async fn backup_now_async(
    btn: &Btn,
    on_done: Option<Box<dyn FnOnce(Value) -> BoxFut<()>>>,
) -> Result<(), ApiError> {
    btn.busy(
        Some("Sichere …"),
        async move {
            let b = post("backups", serde_json::json!({})).await?;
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
                f(b).await;
            }
            Ok(())
        },
    )
    .await
}

/// Bestehende Signatur (Vertrag): synchroner Callback, der sofort läuft
/// und nichts abwarten kann; Fehlerstill wie bisher (Toast in `http`).
/// Für JS-`await onDone(b)` und Fehler-Propagation `backup_now_async`
/// verwenden (Verdrahtung beim Aufrufer siehe Bericht, NEEDS).
pub async fn backup_now(btn: &Btn, on_done: Option<Box<dyn FnOnce(Value)>>) {
    let on_done: Option<Box<dyn FnOnce(Value) -> BoxFut<()>>> = on_done.map(|f| {
        Box::new(move |b: Value| -> BoxFut<()> {
            f(b);
            Box::pin(async {})
        }) as Box<dyn FnOnce(Value) -> BoxFut<()>>
    });
    let _ = backup_now_async(btn, on_done).await;
}
