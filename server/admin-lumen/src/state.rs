//! Globaler Zustand (app.js 366-449): angemeldete Person, Listen-Caches,
//! Editor-Dirty-Check.
use crate::core::http::{get_quiet, ApiError};
use crate::core::json::{list, J};
use crate::core::task::BoxFut;
use lumen::{signal, Signal};
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// Angemeldete Person (`state.me`); die Kopfzeile bindet an dieses Signal.
    static ME: RefCell<Signal<Option<Value>>> = RefCell::new(signal(None));
    /// Zuletzt geladene Personen (`state.users`); `None` = noch nicht geladen.
    static USERS: RefCell<Option<Vec<Value>>> = RefCell::new(None);
    /// Zuletzt geladene Vaults (`state.spaces`); `None` = noch nicht geladen.
    static SPACES: RefCell<Option<Vec<Value>>> = RefCell::new(None);
    /// Dirty-Prüfung des offenen Editors (`state.dirtyCheck`).
    static DIRTY_CHECK: RefCell<Option<Rc<dyn Fn() -> bool>>> = RefCell::new(None);
    /// Speicherfunktion des offenen Editors (`state.saveDirty`).
    static SAVE_DIRTY: RefCell<Option<Rc<dyn Fn() -> BoxFut<bool>>>> = RefCell::new(None);
    /// Zuletzt gerenderter Hash (`state.hash`); `None` = noch nicht gesetzt,
    /// dann wird er beim ersten Lesen aus `location.hash` übernommen.
    static CURRENT_HASH: RefCell<Option<String>> = RefCell::new(None);
}

/// Erstes Objekt mit passender Kennung (`x && x.id === id`, strikter Vergleich).
fn find_by_id<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
    list.iter()
        .find(|x| x.get("id").and_then(Value::as_str) == Some(id))
}

/// Antwort von `GET me` (oder `None`); Kopfzeile bindet daran.
pub fn me() -> Signal<Option<Value>> {
    ME.with(|m| m.borrow().clone())
}
pub fn set_me(v: Option<Value>) {
    // Nur Zustand setzen; die Kopfzeile rendert über `me()` selbst (kein DOM hier).
    ME.with(|m| m.borrow().set(v));
}
/// `GET users` wie JS-`loadUsers`: mit `cached` vorhandene Antwort wiederverwenden,
/// Fehler weiterreichen (Aufrufer zeigen Fehlerzustand mit „Erneut versuchen“);
/// bei Fehler bleibt der bisherige Cache stehen.
pub async fn try_load_users(cached: bool) -> Result<Vec<Value>, ApiError> {
    if cached {
        if let Some(v) = USERS.with(|c| c.borrow().clone()) {
            return Ok(v);
        }
    }
    let v = get_quiet("users").await?;
    let l = list(&v);
    set_users(l.clone());
    Ok(l)
}
/// `GET users`; Fehler werden verschluckt (wie `loadUsers(...).catch(() => [])`
/// an den Stellen, die das im JS tun). Der bisherige Cache bleibt stehen.
pub async fn load_users(cached: bool) -> Vec<Value> {
    try_load_users(cached).await.unwrap_or_default()
}
/// `GET spaces` wie JS-`loadSpaces`: mit `cached` vorhandene Antwort wiederverwenden,
/// Fehler weiterreichen; bei Fehler bleibt der bisherige Cache stehen.
pub async fn try_load_spaces(cached: bool) -> Result<Vec<Value>, ApiError> {
    if cached {
        if let Some(v) = SPACES.with(|c| c.borrow().clone()) {
            return Ok(v);
        }
    }
    let v = get_quiet("spaces").await?;
    let l = list(&v);
    set_spaces(l.clone());
    Ok(l)
}
/// `GET spaces`; Fehler werden verschluckt (wie `loadSpaces(...).catch(() => [])`).
/// Der bisherige Cache bleibt stehen.
pub async fn load_spaces(cached: bool) -> Vec<Value> {
    try_load_spaces(cached).await.unwrap_or_default()
}
/// Letzter Stand (ohne Laden).
pub fn users() -> Vec<Value> {
    USERS.with(|c| c.borrow().clone().unwrap_or_default())
}
pub fn spaces() -> Vec<Value> {
    SPACES.with(|c| c.borrow().clone().unwrap_or_default())
}
pub fn set_users(v: Vec<Value>) {
    USERS.with(|c| *c.borrow_mut() = Some(v));
}
pub fn set_spaces(v: Vec<Value>) {
    SPACES.with(|c| *c.borrow_mut() = Some(v));
}
/// Cache verwerfen (JS `state.users = null`); `load_users(true)` lädt neu.
pub fn invalidate_users() {
    USERS.with(|c| *c.borrow_mut() = None);
}
/// Cache verwerfen (JS `state.spaces = null`); `load_spaces(true)` lädt neu.
pub fn invalidate_spaces() {
    SPACES.with(|c| *c.borrow_mut() = None);
}
pub fn user_by_id(id: &str) -> Option<Value> {
    USERS.with(|c| {
        c.borrow()
            .as_ref()
            .and_then(|l| find_by_id(l, id).cloned())
    })
}
/// Name des Vaults (sonst die Kennung); `spaces` optional statt Cache.
pub fn space_name(id: &str, spaces: Option<&[Value]>) -> String {
    // Eigener Stand nur laden, wenn keine Liste übergeben wurde.
    let owned;
    let list: &[Value] = match spaces {
        Some(s) => s,
        None => {
            owned = SPACES.with(|c| c.borrow().clone().unwrap_or_default());
            &owned
        }
    };
    match find_by_id(list, id) {
        Some(s) => {
            // JS: `s && s.name ? s.name : id` (Truthiness, nicht nur nichtleer).
            if s.b("name") {
                let name = s.s("name");
                if name.is_empty() {
                    id.to_string()
                } else {
                    name
                }
            } else {
                id.to_string()
            }
        }
        None => id.to_string(),
    }
}
/// "off" | "pending" | "on".
pub fn e2ee_of(space: &Value) -> &'static str {
    match space.s("e2ee").as_str() {
        "on" => "on",
        "pending" => "pending",
        _ => "off",
    }
}
pub fn space_e2ee(id: &str) -> &'static str {
    match SPACES.with(|c| {
        c.borrow()
            .as_ref()
            .and_then(|l| find_by_id(l, id).map(|s| e2ee_of(s)))
    }) {
        Some(st) => st,
        None => "off",
    }
}
/// Editor meldet ungespeicherte Änderungen (`dirtyCheck`) und Speichern (`saveDirty`).
pub fn set_dirty(check: Option<Rc<dyn Fn() -> bool>>, save: Option<Rc<dyn Fn() -> BoxFut<bool>>>) {
    DIRTY_CHECK.with(|c| *c.borrow_mut() = check);
    SAVE_DIRTY.with(|c| *c.borrow_mut() = save);
}
pub fn is_dirty() -> bool {
    // Rc herausklonen, damit die Prüffunktion nicht unter dem Borrow läuft.
    let check = DIRTY_CHECK.with(|c| c.borrow().clone());
    match check {
        Some(f) => f(),
        None => false,
    }
}
/// Speichert über `saveDirty`; `false` ohne Speicherfunktion oder bei Fehler.
pub async fn save_dirty() -> bool {
    // Rc herausklonen, damit die Speicherfunktion nicht unter dem Borrow läuft.
    let save = SAVE_DIRTY.with(|c| c.borrow().clone());
    match save {
        Some(f) => f().await,
        None => false,
    }
}
/// Zuletzt gerenderter Hash (`state.hash`).
pub fn current_hash() -> String {
    CURRENT_HASH.with(|c| {
        let mut slot = c.borrow_mut();
        if slot.is_none() {
            // Wie `hash: location.hash` beim Start des JS.
            *slot = Some(crate::core::dom::location_hash());
        }
        slot.clone().unwrap_or_default()
    })
}
pub fn set_current_hash(h: &str) {
    CURRENT_HASH.with(|c| *c.borrow_mut() = Some(h.to_string()));
}
