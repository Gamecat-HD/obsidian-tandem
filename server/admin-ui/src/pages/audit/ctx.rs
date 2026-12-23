//! Gemeinsame Typen und reine Logik des Protokolls (app.js 2344-2385 plus
//! die in `viewAudit` geschlossenen Zustände `f`, `rows`, `lastId`, `ended`).
//! Diese Datei ist die Schnittstelle aller anderen Audit-Dateien und daher
//! vollständig umgesetzt (kein Stub).
use crate::core::http::{dec, enc};
use crate::core::json::J;
use crate::shared::backup_state::DAY;
use lumivy::{signal, Signal};
use serde_json::Value;

/// Eintrag aus `GET audit` (`server/src/db.rs`: `audit_log`):
/// `{ id, ts, user, ip, action, detail }`. `detail` bleibt als JSON-Wert
/// erhalten, weil es im JS außer als Text auch verglichen/stringifiziert
/// wird (`auditDetail`, Zusammenfassung in der Tabelle).
#[derive(Clone, Debug, PartialEq)]
pub struct AuditRow {
    pub id: i64,
    /// Unix-Sekunden (Kommazahl möglich); Anzeige über `core::fmt`.
    pub ts: f64,
    pub user: String,
    pub ip: String,
    pub action: String,
    pub detail: Value,
}

impl AuditRow {
    /// Aus einem API-Eintrag (`Value` aus `GET audit`).
    pub fn from_value(v: &Value) -> Self {
        Self {
            id: v.i("id"),
            ts: v.f("ts"),
            user: v.s("user"),
            ip: v.s("ip"),
            action: v.s("action"),
            detail: v.get("detail").cloned().unwrap_or(Value::Null),
        }
    }

    /// Der Detailtext wie in `auditDetail` am Anfang gebildet: String wie
    /// er ist, `null`/fehlend = "", sonst `JSON.stringify`.
    pub fn detail_text(&self) -> String {
        match &self.detail {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => serde_json::to_string(other).unwrap_or_default(),
        }
    }

    /// Fehlgeschlagene Anmeldungen werden gesondert markiert (`sec`).
    pub fn is_login_failed(&self) -> bool {
        self.action == "login.failed"
    }
}

/// Aktionsbeschriftung und Kategorie: `ACTION_LABELS[action]` als
/// `(label, kategorie)`; unbekannte Aktionen zeigen ihren Namen und die
/// Kategorie "" (Klasser `c-other`).
pub fn action_label_cat(action: &str) -> (String, &'static str) {
    for (key, label, cat) in ACTION_LABELS {
        if *key == action {
            return (label.to_string(), cat);
        }
    }
    (action.to_string(), "")
}

/// Filterleiste des Protokolls (`f` in `viewAudit`): Werte aus den
/// URL-Parametern `user`, `cat`, `period`, `q`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub user: String,
    pub cat: String,
    pub period: String,
    pub q: String,
}

/// URL-Teil nach `?` auslesen, ungültige `cat`/`period` verwerfen —
/// exakt wie der Anfang von `viewAudit`.
fn dec_plus(s: &str) -> String {
    dec(&s.replace('+', " "))
}

impl Filter {
    /// `query` = Teil nach `?` im Hash (z. B. "cat=security&q=foo").
    pub fn parse_query(query: &str) -> Self {
        let mut f = Filter::default();
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            match dec_plus(k).as_str() {
                "user" => f.user = dec_plus(v),
                "cat" => f.cat = dec_plus(v),
                "period" => f.period = dec_plus(v),
                "q" => f.q = dec_plus(v),
                _ => {}
            }
        }
        if cat_by_key(&f.cat).is_none() {
            f.cat = String::new();
        }
        if period_by_key(&f.period).is_none() {
            f.period = String::new();
        }
        f
    }

    /// Alle Felder leer? (Für „Filter zurücksetzen“ und den Leertext.)
    pub fn is_active(&self) -> bool {
        !self.user.is_empty() || !self.cat.is_empty() || !self.period.is_empty() || !self.q.is_empty()
    }

    /// Alle Felder leeren (Knopf „Filter zurücksetzen“).
    pub fn reset(&mut self) {
        *self = Filter::default();
    }

    /// Hash wie `syncHash` in JS: `#/audit` plus gesetzte Parameter in der
    /// Reihenfolge `user`, `cat`, `period`, `q` (URL-codiert).
    pub fn hash(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (k, v) in [("user", &self.user), ("cat", &self.cat), ("period", &self.period), ("q", &self.q)] {
            if !v.is_empty() {
                parts.push(format!("{k}={}", enc(v)));
            }
        }
        if parts.is_empty() {
            "#/audit".to_string()
        } else {
            format!("#/audit?{}", parts.join("&"))
        }
    }

    /// Pfad für `GET audit` wie JS-`query(before)`: Parameter `before`,
    /// `user`, `q`, `since` (aus dem Zeitraum, `now_s` = ganze Sekunden
    /// jetzt) und — nur bei genau einer Kategorie-Aktion — `action`.
    /// Die `audit?`-Form bleibt auch ohne Parameter erhalten.
    pub fn api_path(&self, before: Option<i64>, now_s: i64) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(b) = before {
            parts.push(format!("before={b}"));
        }
        if !self.user.is_empty() {
            parts.push(format!("user={}", enc(&self.user)));
        }
        if !self.q.is_empty() {
            parts.push(format!("q={}", enc(&self.q)));
        }
        if let Some(p) = period_by_key(&self.period) {
            if p.secs > 0.0 {
                parts.push(format!("since={}", now_s - p.secs as i64));
            }
        }
        if let Some(c) = cat_by_key(&self.cat) {
            if let Some(prefixes) = c.prefixes {
                if prefixes.len() == 1 {
                    parts.push(format!("action={}", enc(prefixes[0])));
                }
            }
        }
        format!("audit?{}", parts.join("&"))
    }

    /// Gehört eine Zeile zur gewählten Kategorie (`inCat` in JS)?
    /// Kategorien mit mehreren Präfixen werden clientseitig nachgefiltert.
    pub fn in_cat(&self, row: &AuditRow) -> bool {
        match cat_by_key(&self.cat) {
            None => true,
            Some(c) => match c.prefixes {
                None => true,
                Some(prefixes) => prefixes.iter().any(|pre| row.action.starts_with(pre)),
            },
        }
    }
}

/// Ergebnis einer Seite (`fetchPage` in JS): gefilterte Zeilen, Cursor
/// (letzte gelesene `id`, auch aus verworfenen Zeilen) und ob das
/// Protokoll zu Ende ist (letzte Server-Seite kürzer als 100).
#[derive(Clone, Debug, PartialEq)]
pub struct PageResult {
    pub rows: Vec<AuditRow>,
    pub cursor: Option<i64>,
    pub ended: bool,
}

/// Geteilter Zustand der Seite: Filter, geladene Zeilen, Cursor,
/// Ende-Markierung, Optionen der Personen-Auswahl und Sichtbarkeit des
/// Zurücksetzen-Knopfs. `Clone` ist billig (Signale).
#[derive(Clone, Copy)]
pub struct AuditCtx {
    pub filter: Signal<Filter>,
    pub rows: Signal<Vec<AuditRow>>,
    pub cursor: Signal<Option<i64>>,
    pub ended: Signal<bool>,
    /// `(id, Anzeigename)` der Personen-Auswahl, ohne den Platzhalter
    /// „Alle Personen“ (den setzt die Filterleiste selbst davor).
    pub user_options: Signal<Vec<(String, String)>>,
    /// Sichtbarkeit von „Filter zurücksetzen“ (JS: `resetBtn.hidden`).
    pub reset_visible: Signal<bool>,
}

impl AuditCtx {
    /// Neuer Kontext aus dem Hash-Teil nach `?` (`query` von `view`).
    pub fn new(query: &str) -> Self {
        let filter = Filter::parse_query(query);
        let active = filter.is_active();
        Self {
            filter: signal(filter),
            rows: signal(Vec::new()),
            cursor: signal(None),
            ended: signal(false),
            user_options: signal(Vec::new()),
            reset_visible: signal(active),
        }
    }

    /// Aktueller Filter (ungefolgt gelesen, für Async- und Event-Code).
    pub fn filter_snapshot(&self) -> Filter {
        self.filter.get_untracked()
    }

    /// JS-`syncHash`: Hash still auf den Filter setzen (ohne Neurendern)
    /// und den Zurücksetzen-Knopf ein-/ausblenden.
    pub fn sync_hash(&self) {
        let f = self.filter_snapshot();
        crate::router::set_hash_quiet(&f.hash());
        self.reset_visible.set(f.is_active());
    }

    /// Seite ersetzen (erstes Laden / Filterwechsel).
    pub fn replace_page(&self, page: PageResult) {
        self.rows.set(page.rows);
        self.cursor.set(page.cursor);
        self.ended.set(page.ended);
    }

    /// Seite hinten anhängen („Ältere laden“).
    pub fn append_page(&self, page: PageResult) {
        self.rows.update(|r| r.extend(page.rows));
        self.cursor.set(page.cursor);
        self.ended.set(page.ended);
    }
}

/// Kategorie aus `AUDIT_CATS`: Schlüssel, Beschriftung und (außer bei
/// „Alle Bereiche“) die Aktionspräfixe für Client- und Serverfilter.
#[derive(Clone, Copy, Debug)]
pub struct CatDef {
    pub key: &'static str,
    pub label: &'static str,
    pub prefixes: Option<&'static [&'static str]>,
}

/// Zeitraum aus `AUDIT_PERIODS`: Schlüssel, Beschriftung, Sekunden
/// (`0` = gesamter Zeitraum).
#[derive(Clone, Copy, Debug)]
pub struct PeriodDef {
    pub key: &'static str,
    pub label: &'static str,
    pub secs: f64,
}

/// Kategorie zu ihrer Kennung (`AUDIT_CATS.find`).
pub fn cat_by_key(key: &str) -> Option<&'static CatDef> {
    AUDIT_CATS.iter().find(|c| c.key == key)
}

/// Zeitraum zu seiner Kennung (`AUDIT_PERIODS.find`).
pub fn period_by_key(key: &str) -> Option<&'static PeriodDef> {
    AUDIT_PERIODS.iter().find(|p| p.key == key)
}

/// `ACTION_LABELS` aus app.js 2344-2383: `(action, label, kategorie)`.
pub const ACTION_LABELS: &[(&str, &str, &str)] = &[
    ("login", "Angemeldet", "security"),
    ("login.failed", "Anmeldung fehlgeschlagen", "security"),
    ("logout", "Abgemeldet", "security"),
    ("admin.setup", "Admin-Zugang eingerichtet", "security"),
    ("sessions.end", "Sitzungen beendet", "security"),
    ("passkey.add", "Passkey hinzugefügt", "security"),
    ("passkey.remove", "Passkey entfernt", "security"),
    ("user.add", "Person angelegt", "people"),
    ("user.edit", "Person bearbeitet", "people"),
    ("user.delete", "Person gelöscht", "people"),
    ("invite", "Einladungscode erzeugt", "people"),
    ("device.revoke", "Gerät gesperrt", "people"),
    ("device.unrevoke", "Sperre aufgehoben", "people"),
    ("device.assign", "Gerät einem Vault zugeordnet", "people"),
    ("device.delete", "Gerät entfernt", "people"),
    ("device.cleanup", "Geräte aufgeräumt", "people"),
    ("service.add", "Schnittstelle angelegt", "people"),
    ("service.token", "Token neu erzeugt", "people"),
    ("service.adopt", "Als Schnittstelle übernommen", "people"),
    ("space.add", "Vault angelegt", "vaults"),
    ("space.rename", "Vault umbenannt", "vaults"),
    ("space.delete", "Vault gelöscht", "vaults"),
    ("space.e2ee", "Verschlüsselung eingerichtet", "vaults"),
    ("member.set", "Rolle gesetzt", "vaults"),
    ("member.remove", "Zugriff entzogen", "vaults"),
    ("file.create", "Datei angelegt", "files"),
    ("file.edit", "Datei bearbeitet", "files"),
    ("file.upload", "Datei hochgeladen", "files"),
    ("file.move", "Verschoben", "files"),
    ("file.delete", "In den Papierkorb", "files"),
    ("file.undelete", "Aus dem Papierkorb geholt", "files"),
    ("file.restore", "Version wiederhergestellt", "files"),
    ("backup.create", "Sicherung angelegt", "backups"),
    ("backup.delete", "Sicherung gelöscht", "backups"),
    ("backup.settings", "Aufbewahrung geändert", "backups"),
    ("backup.download", "Sicherung heruntergeladen", "backups"),
    ("backup.restore", "Aus Sicherung wiederhergestellt", "backups"),
    ("export", "Vault exportiert", "backups"),
];

/// `AUDIT_CATS` aus app.js 2384.
pub const AUDIT_CATS: &[CatDef] = &[
    CatDef { key: "", label: "Alle Bereiche", prefixes: None },
    CatDef { key: "failed", label: "Fehlgeschlagene Anmeldungen", prefixes: Some(&["login.failed"]) },
    CatDef {
        key: "security",
        label: "Anmeldung & Sitzungen",
        prefixes: Some(&["login", "logout", "admin.", "sessions.", "passkey."]),
    },
    CatDef {
        key: "people",
        label: "Personen, Geräte & Schnittstellen",
        prefixes: Some(&["user.", "invite", "device.", "service."]),
    },
    CatDef { key: "vaults", label: "Vaults & Mitglieder", prefixes: Some(&["space.", "member."]) },
    CatDef { key: "files", label: "Dateien", prefixes: Some(&["file."]) },
    CatDef { key: "backups", label: "Sicherungen", prefixes: Some(&["backup.", "export"]) },
];

/// `AUDIT_PERIODS` aus app.js 2385 (`DAY` = 86400 Sekunden).
pub const AUDIT_PERIODS: &[PeriodDef] = &[
    PeriodDef { key: "", label: "Gesamter Zeitraum", secs: 0.0 },
    PeriodDef { key: "1", label: "Letzte 24 h", secs: DAY },
    PeriodDef { key: "7", label: "Letzte 7 Tage", secs: 7.0 * DAY },
    PeriodDef { key: "30", label: "Letzte 30 Tage", secs: 30.0 * DAY },
];
