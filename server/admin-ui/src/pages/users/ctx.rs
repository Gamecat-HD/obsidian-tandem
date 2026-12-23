//! Gemeinsamer Bereichs-Zustand der Personen-Seite (app.js 1566-2073):
//! `usersUi` (offene Einträge, Suchtext, Filter; app.js 1569), der
//! `reload`-Haken aus `viewUsers`, die geladenen Listen (`users`/`spaces`)
//! und kleine gemeinsame Helfer (`deviceStale`, `who`/`devices`/`memberships`,
//! `PersonInfo`, `VaultTarget`, `Reload`). Diese Datei ist vollständig
//! implementiert (kein Stub), alle Geschwister bauen gegen diese Signaturen.
//!
//! Datenform (Server: `GET users`, `server/src/admin.rs`):
//! je Person `{id, name, color, admin, spaces: [{id, name, role}], devices:
//! [{id, device, created, lastSeen, online, revoked, rttMs, space}]}`.
//! Listen bleiben als rohe `serde_json::Value` erhalten (wie in `state`).

use crate::core::json::J;
use crate::core::task::BoxFut;
use crate::state::me;
use crate::ui::page::{refocus, Loader};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// `DAY` (app.js 1248), Sekunden pro Tag.
pub const DAY: f64 = 86400.0;

/// JS `reload(key)`: Liste neu laden, danach Fokus auf `data-key` (wenn
/// gesetzt). Wird von Personen-, Geräte-, Dialog- und Vault-Ansicht geteilt.
pub type Reload = Rc<dyn Fn(Option<String>) -> BoxFut<()>>;

thread_local! {
    /// Offengeklappte Personen (`usersUi.open`, app.js 1569); überlebt
    /// Seitenbesuche wie das JS-`Set` auf Modulebene.
    static OPEN: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// Suchtext (`usersUi.q`, app.js 1569).
    static QUERY: RefCell<String> = RefCell::new(String::new());
    /// Filter (`usersUi.filter`, app.js 1569): "all"|"online"|"novault"|"devices".
    static FILTER: RefCell<String> = RefCell::new("all".to_string());
}

/// Ist die Person aufgeklappt? (`usersUi.open.has(id)`)
pub fn is_open(id: &str) -> bool {
    OPEN.with(|o| o.borrow().contains(id))
}

/// Auf-/zuklappen merken (`usersUi.open.add/delete`).
pub fn set_open(id: &str, open: bool) {
    OPEN.with(|o| {
        if open {
            o.borrow_mut().insert(id.to_string());
        } else {
            o.borrow_mut().remove(id);
        }
    });
}

/// Aktueller Suchtext (`usersUi.q`).
pub fn query() -> String {
    QUERY.with(|q| q.borrow().clone())
}
pub fn set_query(q: &str) {
    QUERY.with(|s| *s.borrow_mut() = q.to_string());
}

/// Aktueller Filter (`usersUi.filter`).
pub fn filter() -> String {
    FILTER.with(|f| f.borrow().clone())
}
pub fn set_filter(f: &str) {
    FILTER.with(|s| *s.borrow_mut() = f.to_string());
}

/// Nach dem Anlegen: Suche leeren und Filter auf "all" (`usersUi.q = ''`,
/// `usersUi.filter = 'all'`, app.js 1632).
pub fn reset_filters() {
    set_query("");
    set_filter("all");
}

/// Fokus-Schlüssel einer Person (`'person:' + u.id`).
pub fn person_key(id: &str) -> String {
    format!("person:{id}")
}
/// Fokus-Schlüssel eines Geräts (`'dev:' + d.id`).
pub fn device_key(id: &str) -> String {
    format!("dev:{id}")
}
/// Fokus-Schlüssel der Vault-Hinzufügen-Zeile (`'add:' + u.id`).
pub fn add_key(id: &str) -> String {
    format!("add:{id}")
}

/// Anzeigename (`u.name || u.id`), reiner Text.
pub fn who_of(u: &Value) -> String {
    let name = u.s("name");
    if name.is_empty() {
        u.s("id")
    } else {
        name
    }
}

/// Geräte einer Person (`Array.isArray(u.devices) ? u.devices : []`).
pub fn devices_of(u: &Value) -> Vec<Value> {
    u.a("devices")
}

/// Vault-Zugriffe einer Person (`Array.isArray(u.spaces) ? u.spaces : []`).
pub fn memberships_of(u: &Value) -> Vec<Value> {
    u.a("spaces")
}

/// Kennung der angemeldeten Person (`state.me.user.id`), sonst `None`.
pub fn me_id() -> Option<String> {
    let m = me().get_untracked()?;
    if m.is_null() {
        return None;
    }
    let u = m.o("user");
    if u.is_null() || !u.has("id") {
        None
    } else {
        Some(u.s("id"))
    }
}

/// Ist `u` die angemeldete Person? (`state.me.user.id === u.id`)
pub fn is_me(u: &Value) -> bool {
    match me_id() {
        Some(id) => u.has("id") && u.s("id") == id,
        None => false,
    }
}

/// `Number(d.lastSeen || d.created)`: `lastSeen` wenn truthy/nicht 0,
/// sonst `created` (fehlend = NaN).
pub fn device_time(d: &Value) -> f64 {
    let last = d.f("lastSeen");
    if last.is_finite() && last != 0.0 {
        last
    } else {
        d.f("created")
    }
}

/// `deviceStale(d)` (app.js 1571): offline, Zeit bekannt und älter als 30 Tage.
pub fn device_stale(d: &Value) -> bool {
    let t = device_time(d);
    !d.b("online") && t.is_finite() && t > 0.0 && js_sys::Date::now() / 1000.0 - t > 30.0 * DAY
}

/// Werte für `personDetails` (JS `{ who, isMe, devices, memberships }`).
#[derive(Clone)]
pub struct PersonInfo {
    /// Anzeigename (`u.name || u.id`), reiner Text.
    pub who: String,
    pub is_me: bool,
    pub devices: Vec<Value>,
    pub memberships: Vec<Value>,
}

/// Vault-Ziel für `assignControls`/`looseDevices` (`{id, name}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultTarget {
    pub id: String,
    pub name: String,
}

/// Gemeinsame geladene Listen `(users, spaces)` in `viewUsers`.
pub type SharedLists = Rc<RefCell<(Vec<Value>, Vec<Value>)>>;

/// Leere geteilte Listen erzeugen (vor dem `Loader` anlegen, damit dessen
/// Closure sie füllen und der `UsersCtx` sie hinterher teilen kann).
pub fn new_lists() -> SharedLists {
    Rc::new(RefCell::new((Vec::new(), Vec::new())))
}

/// Kontext der Personen-Seite: Loader plus die zuletzt geladenen, sortierten
/// Personen und Vaults. Ersetzt die JS-Closure-Variablen und den
/// `reload`-Parameter, der durch `personEl`/`personDetails`/Dialoge läuft.
#[derive(Clone)]
pub struct UsersCtx {
    loader: Loader,
    lists: SharedLists,
}

impl UsersCtx {
    /// Neue Listen intern anlegen (für Aufrufer ohne Loader-Closure).
    pub fn new(loader: Loader) -> Self {
        Self {
            loader,
            lists: new_lists(),
        }
    }

    /// Kontext zu bereits angelegten Listen (die Loader-Closure in `mod.rs`
    /// schreibt in dieselbe `SharedLists`, bevor der Kontext sie hält).
    pub fn new_with_lists(loader: Loader, lists: SharedLists) -> Self {
        Self { loader, lists }
    }

    /// Der Loader der Seite (für `refresh_button`).
    pub fn loader(&self) -> &Loader {
        &self.loader
    }

    /// Zuletzt geladene Personen (sortiert, wie in `viewUsers`).
    pub fn users_snapshot(&self) -> Vec<Value> {
        self.lists.borrow().0.clone()
    }

    /// Zuletzt geladene Vaults.
    pub fn spaces_snapshot(&self) -> Vec<Value> {
        self.lists.borrow().1.clone()
    }

    /// Ergebnis eines Ladedurchlaufs ablegen (aus der Loader-Closure).
    pub fn set_lists(&self, users: Vec<Value>, spaces: Vec<Value>) {
        *self.lists.borrow_mut() = (users, spaces);
    }

    /// Wie `reload(key)` in app.js 1622-1625: neu laden, danach Fokus auf
    /// `[data-key=key]` zurück (ohne Schlüssel kein Refokus).
    pub async fn reload(&self, key: Option<&str>) {
        self.loader.reload_async().await;
        if let Some(k) = key {
            let _ = refocus(k);
        }
    }

    /// `Reload`-Closure für Geschwister-Funktionen und die Vault-Ansicht.
    pub fn reload_fn(&self) -> Reload {
        let ctx = self.clone();
        Rc::new(move |key: Option<String>| -> BoxFut<()> {
            let ctx = ctx.clone();
            Box::pin(async move {
                ctx.reload(key.as_deref()).await;
            })
        })
    }
}
