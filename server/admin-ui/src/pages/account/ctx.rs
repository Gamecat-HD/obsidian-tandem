//! Gemeinsamer Kontext und Lade-Daten des Kontos (app.js 2578-2595).
//! Vollständig implementiert (kein Stub), damit die Schwester-Dateien
//! dagegen bauen können. Kein DOM-Aufbau hier außer `Btn`-Zustand.

use crate::auth::webauthn::has_webauthn;
use crate::core::http::{get_quiet, ApiError};
use crate::core::json::{list, J};
use crate::core::task::BoxFut;
use crate::ui::btn::Btn;
use crate::ui::page::Loader;
use lumivy::{signal, Signal};
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

/// Neu laden der Seite und warten (`Loader::reload_async`).
pub type Reload = Rc<dyn Fn() -> BoxFut<()>>;

/// `Reload` aus einem erst später gefüllten `Loader`-Slot bauen.
/// Damit kann der Lade-Abschluss in `mod.rs` schon vor `Loader::new`
/// eine Reload-Funktion an den Kontext übergeben.
pub fn make_reload(slot: Rc<RefCell<Option<Loader>>>) -> Reload {
    Rc::new(move || {
        let slot = slot.clone();
        Box::pin(async move {
            let loader = slot.borrow().clone();
            if let Some(loader) = loader {
                loader.reload_async().await;
            }
        })
    })
}

/// Ergebnis von `GET passkeys`: Fehler wird in der Karte selbst gezeigt
/// (wie `keysR instanceof Error` im JS), nicht als Seitenfehler.
#[derive(Clone)]
pub enum PasskeysResult {
    Loaded(Vec<Value>),
    Failed(ApiError),
}

/// Geladene Daten der Konto-Seite (JS: `me`, `sessions`, `ov`, `keysR`).
#[derive(Clone)]
pub struct AccountData {
    /// `me.user` als Objekt (`{}`-Ersatz: Null, wenn `me` fehlt).
    pub user: Value,
    /// Sitzungen (`GET sessions`), je Eintrag u. a. `current`, `created`,
    /// `lastSeen`, `ip`, `agent`.
    pub sessions: Vec<Value>,
    /// `overview.admins` (leer, wenn die Übersicht nicht lädt):
    /// je Eintrag `user`, `created`, `lastLogin`.
    pub admins: Vec<Value>,
    /// Passkeys oder der Ladefehler dazu.
    pub passkeys: PasskeysResult,
    /// „Anmeldung nur mit Passkey“ (`me.passkeyOnly`).
    pub passkey_only: bool,
}

/// `SETUP_CMD(u)` (app.js 751): Befehl zum Neu-Einrichten des Zugangs.
pub fn setup_cmd(user_id: &str) -> String {
    let u = if user_id.is_empty() { "<kennung>" } else { user_id };
    format!("docker exec tandem /tandem-server admin setup {u}")
}

/// Aktuelle Sitzung (`sessions.find(s => s.current)`).
pub fn current_session(sessions: &[Value]) -> Option<Value> {
    sessions.iter().find(|s| s.b("current")).cloned()
}

/// Anzahl der anderen Sitzungen (`sessions.filter(s => !s.current).length`).
pub fn others_count(sessions: &[Value]) -> usize {
    sessions.iter().filter(|s| !s.b("current")).count()
}

/// Spätestes Sitzungsende der aktuellen Sitzung: `created + 12 h`
/// (JS: `cur && cur.created ? Number(cur.created) + 12 * 3600 : null`).
pub fn session_latest_expiry(sessions: &[Value]) -> Option<f64> {
    let cur = current_session(sessions)?;
    let created = cur.f("created");
    if created.is_finite() && created != 0.0 {
        Some(created + 12.0 * 3600.0)
    } else {
        None
    }
}

/// Daten laden wie im JS-`Promise.all` (app.js 2584):
/// `me` und `sessions` müssen gelingen (Fehler -> Seitenfehler des
/// Loaders), `overview` fällt still auf "keine Admins" zurück,
/// `passkeys` wird als `PasskeysResult::Failed` in der Karte gezeigt.
/// Umgesetzt nacheinander statt parallel (Reihenfolge wie im JS).
/// Setzt bei Erfolg den globalen Zustand (`state::set_me`).
pub async fn load_data() -> Result<AccountData, ApiError> {
    let me = get_quiet("me").await?;
    if !me.is_null() {
        crate::state::set_me(Some(me.clone()));
    }
    let sessions = list(&get_quiet("sessions").await?);
    let admins = match get_quiet("overview").await {
        Ok(ov) => ov.a("admins"),
        Err(_) => Vec::new(),
    };
    let passkeys = match get_quiet("passkeys").await {
        Ok(v) => PasskeysResult::Loaded(list(&v)),
        Err(e) => PasskeysResult::Failed(e),
    };
    let user = if me.is_null() { Value::Null } else { me.o("user") };
    let passkey_only = me.b("passkeyOnly");
    Ok(AccountData { user, sessions, admins, passkeys, passkey_only })
}

/// Zustand der Konto-Seite: die drei Knöpfe aus `viewAccount`
/// (app.js 2580-2582) samt Sichtbarkeit und Reload.
#[derive(Clone)]
pub struct AccountCtx {
    /// "Andere Sitzungen beenden" (`btn sm`).
    pub end_btn: Btn,
    /// Tooltip zu `end_btn` ("Keine anderen Sitzungen aktiv" oder leer);
    /// beim Kartenbau als statischer `title` gelesen (Karte wird pro
    /// Laden neu gebaut).
    pub end_btn_title: Signal<String>,
    /// "Abmelden" (`btn sm`).
    pub logout_btn: Btn,
    /// "Passkey hinzufügen" (`btn sm`); sichtbar nur mit WebAuthn.
    pub add_key_btn: Btn,
    /// Sichtbarkeit von `add_key_btn` (JS: `addBtn.hidden = !supported`).
    pub add_key_visible: Signal<bool>,
    /// Seite neu laden und warten.
    pub reload: Reload,
}

impl AccountCtx {
    pub fn new(reload: Reload) -> Self {
        Self {
            end_btn: Btn::new("Andere Sitzungen beenden"),
            end_btn_title: signal("Keine anderen Sitzungen aktiv".to_string()),
            logout_btn: Btn::new("Abmelden"),
            add_key_btn: Btn::new("Passkey hinzufügen"),
            add_key_visible: signal(has_webauthn()),
            reload,
        }
    }

    /// Nach erfolgreichem Laden: `endBtn.disabled`/`.title` setzen wie
    /// in app.js 2589-2590.
    pub fn apply_loaded(&self, data: &AccountData) {
        let others = others_count(&data.sessions);
        self.end_btn.set_disabled(others == 0);
        self.end_btn_title.set(if others == 0 {
            "Keine anderen Sitzungen aktiv".to_string()
        } else {
            String::new()
        });
    }
}
