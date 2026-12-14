//! Gemeinsamer Bereichs-Zustand der Schnittstellen-Seite: offengeklappte
//! Einträge (`servicesUi.open`, app.js 2077), die gerade geladenen Listen
//! (`services`/`spaces` aus `viewServices`) und der Neulade-Haken (`reload`).
//! Diese Datei ist vollständig implementiert; die Port-Agenten bauen dagegen.
//!
//! Datenform (Server: `GET services`, `server/src/admin.rs` fn `services`):
//! je Dienst `{id, name, color, spaces: [{id, name, role, e2ee}], tokens:
//! [{id, device, created, lastSeen, revoked, space}], feeds}`. Listen bleiben
//! als rohe `serde_json::Value` erhalten (wie in `state`/`ui::widgets`).

use crate::core::json::J;
use crate::core::util::collate;
use crate::ui::page::{refocus, Loader};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// Hinweis bei E2EE-Vaults in der Lese-API (app.js 2078, wörtlich).
pub const E2EE_NO_API: &str =
    "Ende-zu-Ende-verschlüsselt – die Lese-API liefert für diesen Vault nichts (409).";

thread_local! {
    /// Offengeklappte Schnittstellen (`servicesUi.open`, app.js 2077);
    /// überlebt Seitenbesuche wie das JS-`Set` auf Modulebene.
    static OPEN: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// Ist der Eintrag aufgeklappt?
pub fn is_open(id: &str) -> bool {
    OPEN.with(|o| o.borrow().contains(id))
}

/// Eintrag auf-/zuklappen merken (`servicesUi.open.add/delete`).
pub fn set_open(id: &str, open: bool) {
    OPEN.with(|o| {
        if open {
            o.borrow_mut().insert(id.to_string());
        } else {
            o.borrow_mut().remove(id);
        }
    });
}

/// Eintrag vergessen (nach dem Löschen, app.js 2181).
pub fn forget(id: &str) {
    set_open(id, false);
}

/// Fokus-Schlüssel eines Eintrags (`'person:' + s.id`, app.js 2124).
pub fn person_key(id: &str) -> String {
    format!("person:{id}")
}

/// Anzeige-Name eines Dienstes: `s.name || s.id` (app.js 2123).
pub fn who_of(service: &Value) -> String {
    let name = service.s("name");
    if name.is_empty() {
        service.s("id")
    } else {
        name
    }
}

/// Tokens eines Dienstes (`s.tokens`, sonst leer).
pub fn tokens_of(service: &Value) -> Vec<Value> {
    service.a("tokens")
}

/// Vault-Zugriffe eines Dienstes (`s.spaces`, sonst leer).
pub fn memberships_of(service: &Value) -> Vec<Value> {
    service.a("spaces")
}

/// Aktive (nicht gesperrte) Tokens, Reihenfolge wie in der Antwort.
pub fn active_tokens(tokens: &[Value]) -> Vec<Value> {
    tokens.iter().filter(|t| !t.b("revoked")).cloned().collect()
}

/// Jüngstes `lastSeen` der aktiven Tokens in Sekunden; 0 = nie gelesen
/// (`active.reduce(max)`, app.js 2126; fehlendes/null `lastSeen` zählt 0).
pub fn last_seen_of_active(tokens: &[Value]) -> f64 {
    active_tokens(tokens)
        .iter()
        .map(|t| finite_or_zero(t.f("lastSeen")))
        .fold(0.0, f64::max)
}

/// Zahl offener Änderungs-Feeds (`s.feeds`); fehlend = 0.
pub fn feeds_of(service: &Value) -> f64 {
    finite_or_zero(service.f("feeds"))
}

fn finite_or_zero(n: f64) -> f64 {
    if n.is_finite() {
        n
    } else {
        0.0
    }
}

/// Dienstliste nach Anzeige-Name sortieren (`coll.compare(a.name || a.id, …)`,
/// app.js 2088).
pub fn sort_services(services: &mut [Value]) {
    services.sort_by(|a, b| collate(&who_of(a), &who_of(b)));
}

/// Kennungen der Vault-Zugriffe als Menge (für „übrige Vaults“, app.js 2193).
pub fn member_id_set(memberships: &[Value]) -> HashSet<String> {
    memberships.iter().map(|m| m.s("id")).collect()
}

/// Ergebnis von `serviceDialog` (app.js 2263/2298):
/// `{id, name, token, spaces}` (`spaces` = gewählte Vault-Kennungen).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewService {
    pub id: String,
    pub name: String,
    pub token: String,
    pub spaces: Vec<String>,
}

/// Geteilte geladene Listen (`services`/`spaces` in `viewServices`):
/// Der `Loader`-Closure schreibt sie, Kopf-Knöpfe und Zeilen lesen sie.
pub type SharedLists = Rc<RefCell<(Vec<Value>, Vec<Value>)>>;

/// Leere geteilte Listen erzeugen (vor dem `Loader` anlegen, damit dessen
/// Closure sie füllen und der `ServicesCtx` sie hinterher teilen kann).
pub fn new_lists() -> SharedLists {
    Rc::new(RefCell::new((Vec::new(), Vec::new())))
}

/// Kontext der Schnittstellen-Seite: Loader plus die zuletzt geladenen
/// Listen. Ersetzt die JS-Closure-Variablen und den `reload`-Parameter,
/// den `serviceEl`/`serviceDetails` durchreichen.
#[derive(Clone)]
pub struct ServicesCtx {
    loader: Loader,
    lists: SharedLists,
}

impl ServicesCtx {
    /// Neue Listen intern anlegen (für Aufrufer ohne Loader-Closure).
    pub fn new(loader: Loader) -> Self {
        Self {
            loader,
            lists: new_lists(),
        }
    }

    /// Kontext zu bereits angelegten Listen (der `Loader`-Closure in
    /// `mod.rs` schreibt in dieselbe `SharedLists`, bevor der Kontext sie hält).
    pub fn new_with_lists(loader: Loader, lists: SharedLists) -> Self {
        Self { loader, lists }
    }

    /// Der Loader der Seite (für `refresh_button`).
    pub fn loader(&self) -> &Loader {
        &self.loader
    }

    /// Zuletzt geladene Dienste (Momentaufnahme, Klon).
    pub fn services_snapshot(&self) -> Vec<Value> {
        self.lists.borrow().0.clone()
    }

    /// Zuletzt geladene Vaults (Momentaufnahme, Klon).
    pub fn spaces_snapshot(&self) -> Vec<Value> {
        self.lists.borrow().1.clone()
    }

    /// Ergebnis eines Ladedurchlaufs ablegen (aus der Loader-Closure).
    pub fn set_lists(&self, services: Vec<Value>, spaces: Vec<Value>) {
        *self.lists.borrow_mut() = (services, spaces);
    }

    /// Wie `reload(key)` in app.js 2096-2099: neu laden, danach Fokus auf
    /// `[data-key=key]` zurück (ohne Schlüssel kein Refokus).
    /// Hinweis: Der JS-Rückfall auf das `<h1>` (`refocus(list, key, h1)`)
    /// hat in `ui::page::refocus` noch kein Gegenstück.
    pub async fn reload(&self, key: Option<&str>) {
        self.loader.reload_async().await;
        if let Some(k) = key {
            let _ = refocus(k);
        }
    }
}
