//! Gemeinsamer Bereichs-Kontext der Übersicht (Daten aus app.js 1295-1372).
//! Haelt die beiden API-Antworten und die Neu-Lade-Aktion des Loaders;
//! alle Geschwister-Dateien bauen ausschlieszlich hierauf auf.
use crate::core::json::J;
use crate::core::task::{spawn, BoxFut};
use crate::shared::backup_state::{backup_health, BackupHealth};
use serde_json::Value;
use std::rc::Rc;

/// Aktuelle Zeit in Sekunden (Unix-Zeit) wie `Date.now() / 1000` im JS.
pub fn now_secs() -> f64 {
    js_sys::Date::now() / 1000.0
}

/// Daten der Uebersicht: Antwort von `GET overview` plus (optional) die
/// Antwort von `GET stats?range=24h` (`None` = Aufbau fehlgeschlagen,
/// wie `.catch(() => null)` im JS).
#[derive(Clone)]
pub struct OverviewCtx {
    /// Roh-Antwort von `GET overview`; `null` wird zu `{}` normalisiert
    /// (wie `d || {}` in `renderOverview`).
    pub data: Value,
    /// Roh-Antwort von `GET stats?range=24h` oder `None` bei Fehler.
    pub stats24: Option<Value>,
    /// Neu laden (entspricht dem `reload`-Parameter von `renderOverview`):
    /// loest einen erneuten Durchlauf des Loaders aus und ist abwartbar
    /// (fuer `await onDone(b)` in app.js 1288).
    pub reload: Rc<dyn Fn() -> BoxFut<()>>,
    /// Einmal beim Bau berechnete Laufzeit (wie `up` in `renderOverview`,
    /// app.js 1322) — gemeinsame Quelle fuer Zustands- und Server-Karte.
    uptime: Option<f64>,
}

impl OverviewCtx {
    pub fn new(data: Value, stats24: Option<Value>, reload: Rc<dyn Fn() -> BoxFut<()>>) -> Self {
        let data = if data.is_null() {
            serde_json::json!({})
        } else {
            data
        };
        let started = data.f("startedAt");
        let uptime = if !started.is_finite() || started == 0.0 {
            None
        } else {
            Some(now_secs() - started)
        };
        OverviewCtx {
            data,
            stats24,
            reload,
            uptime,
        }
    }

    /// Neu-Lade-Aktion ausloesen (fire and forget, bestehende Aufrufer).
    pub fn reload(&self) {
        spawn((self.reload)());
    }

    /// Neu-Lade-Aktion ausloesen und abwarten.
    pub async fn reload_async(&self) {
        (self.reload)().await;
    }

    /// `d.online` als Liste (sonst leer) — `Array.isArray(d.online) ? .. : []`.
    pub fn online(&self) -> Vec<Value> {
        self.data.a("online")
    }

    /// `d.store` als Objekt (sonst `null`) — Kennzahlen users/spaces/docs/blobs/blob_bytes.
    pub fn store(&self) -> Value {
        self.data.o("store")
    }

    /// `d.attention` als Objekt (sonst `null`) —
    /// vaultsWithoutMembers / staleDevices / revokedDevices / failedLogins24h.
    pub fn attention(&self) -> Value {
        self.data.o("attention")
    }

    /// `d.backup` als Objekt (sonst `null`) — Eingabe fuer `backup_health`.
    pub fn backup(&self) -> Value {
        self.data.o("backup")
    }

    /// Sicherungs-Zustand (`backupHealth(d.backup)`); `None`, wenn keine Sicherung da ist.
    pub fn health(&self) -> Option<BackupHealth> {
        backup_health(&self.backup())
    }

    /// `d.version` als Text ("" wenn fehlend).
    pub fn version(&self) -> String {
        self.data.s("version")
    }

    /// Startzeit des Servers in Sekunden (`d.startedAt`); NaN, wenn fehlend.
    pub fn started_at(&self) -> f64 {
        self.data.f("startedAt")
    }

    /// Laufzeit in Sekunden oder `None` (wie `up` in `renderOverview`:
    /// nur bei gesetztem `startedAt`).
    pub fn uptime_secs(&self) -> Option<f64> {
        self.uptime
    }

    /// Arbeitsspeicher in Bytes aus `d.rssKib * 1024`; `None`, wenn `rssKib` fehlt.
    pub fn rss_bytes(&self) -> Option<f64> {
        if self.data.has("rssKib") {
            let kib = self.data.f("rssKib");
            if kib.is_finite() {
                return Some(kib * 1024.0);
            }
        }
        None
    }

    /// Datenbankgroesse in Bytes (`d.dbBytes`); NaN, wenn fehlend.
    pub fn db_bytes(&self) -> f64 {
        self.data.f("dbBytes")
    }

    /// Antwort von `GET stats?range=24h`, falls vorhanden.
    pub fn stats(&self) -> Option<&Value> {
        self.stats24.as_ref()
    }

    /// `stats24.recent` als Liste; `None` wie `recent == null` im JS
    /// (keine Statistik oder kein Array) — Eintraege mit space/doc/path/updated.
    pub fn recent(&self) -> Option<Vec<Value>> {
        match self.stats24.as_ref().and_then(|s| s.get("recent")) {
            Some(Value::Array(a)) => Some(a.clone()),
            _ => None,
        }
    }
}
