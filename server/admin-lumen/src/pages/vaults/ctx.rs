//! Gemeinsamer Bereichs-Zustand der Vaults-Liste (app.js 1437-1481) und
//! Typen/Helfer für die Vault-Aktionen (`vaultMenu`/`renameVault`/
//! `deleteVault`, app.js 1483-1521), die auch die Vault-Detailansicht nutzt.
//! Diese Datei ist vollständig implementiert (kein Stub), alle Geschwister
//! bauen gegen diese Signaturen.
use crate::core::json::J;
use crate::core::task::BoxFut;
use crate::core::util::collate;
use crate::ui::page::{refocus, Loader};
use lumen::{signal, Signal};
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

/// JS-`onChange(key)`: nach Umbenennen die Kennung, sonst `None`.
pub type ChangeCb = Rc<dyn Fn(Option<String>) -> BoxFut<()>>;
/// JS-`after()`/`onDelete`: ohne Argument, nach dem Löschen.
pub type AfterCb = Rc<dyn Fn() -> BoxFut<()>>;

/// Optionen von `vaultMenu(s, { onChange, onDelete })`.
#[derive(Clone, Default)]
pub struct MenuActions {
    pub on_change: Option<ChangeCb>,
    pub on_delete: Option<AfterCb>,
}
impl MenuActions {
    pub fn new(on_change: Option<ChangeCb>, on_delete: Option<AfterCb>) -> Self {
        Self { on_change, on_delete }
    }
    pub fn on_change_only(on_change: ChangeCb) -> Self {
        Self { on_change: Some(on_change), on_delete: None }
    }
}

/// Kennung eines Vaults (`s.id`); "" wenn fehlend.
pub fn space_id(s: &Value) -> String {
    s.s("id")
}
/// Anzeige-Name (`s.name || s.id`).
pub fn space_label(s: &Value) -> String {
    let name = s.s("name");
    if name.is_empty() {
        space_id(s)
    } else {
        name
    }
}
/// Mitglieder eines Vaults (`s.members`, sonst leer).
pub fn space_members(s: &Value) -> Vec<Value> {
    s.a("members")
}
/// Nicht Ende-zu-Ende-verschlüsselt (`e2eeOf(s) === 'off'`).
pub fn is_plain(s: &Value) -> bool {
    crate::state::e2ee_of(s) == "off"
}
/// Sortierung der Vault-Liste (`coll.compare(a.name || a.id, …)`).
pub fn sort_spaces(mut list: Vec<Value>) -> Vec<Value> {
    list.sort_by(|a, b| collate(&space_label(a), &space_label(b)));
    list
}

/// Zustand der Vaults-Liste: geladene Vaults (nach `spaces` sortiert),
/// der Loader (wird von `mod::view` angehängt) und der Fokus-Schlüssel
/// für `reload(key)` wie im JS (`reload`/`refocus`).
#[derive(Clone)]
pub struct VaultListCtx {
    inner: Rc<VaultListInner>,
}
struct VaultListInner {
    spaces: Signal<Vec<Value>>,
    loader: RefCell<Option<Loader>>,
    focus_key: RefCell<Option<String>>,
}
impl Default for VaultListCtx {
    fn default() -> Self {
        Self::new()
    }
}
impl VaultListCtx {
    pub fn new() -> Self {
        Self {
            inner: Rc::new(VaultListInner {
                spaces: signal(Vec::new()),
                loader: RefCell::new(None),
                focus_key: RefCell::new(None),
            }),
        }
    }
    /// Signal der (sortierten) Vaults; für künftige Bindungen offen.
    pub fn spaces_signal(&self) -> Signal<Vec<Value>> {
        self.inner.spaces.clone()
    }
    /// Aktueller Stand ohne Verfolgung (z. B. für `newVaultDialog(existing)`).
    pub fn spaces_snapshot(&self) -> Vec<Value> {
        self.inner.spaces.get_untracked()
    }
    /// Sortiert, schreibt `state.spaces` (wie `state.spaces = list` im JS)
    /// und gibt die sortierte Liste zurück.
    pub fn set_spaces(&self, list: Vec<Value>) -> Vec<Value> {
        let sorted = sort_spaces(list);
        crate::state::set_spaces(sorted.clone());
        self.inner.spaces.set(sorted.clone());
        sorted
    }
    /// Loader eintragen (einmal von `view()` nach `Loader::new`).
    pub fn attach_loader(&self, loader: Loader) {
        *self.inner.loader.borrow_mut() = Some(loader);
    }
    pub fn loader(&self) -> Option<Loader> {
        self.inner.loader.borrow().clone()
    }
    pub fn set_focus_key(&self, key: Option<String>) {
        *self.inner.focus_key.borrow_mut() = key;
    }
    pub fn focus_key(&self) -> Option<String> {
        self.inner.focus_key.borrow().clone()
    }
    /// JS-`reload(key)`: merken, neu laden, dann Fokus auf
    /// `[data-key=key]` zurücksetzen (`ui::page::refocus`).
    pub async fn reload(&self, key: Option<String>) {
        self.set_focus_key(key.clone());
        if let Some(loader) = self.loader() {
            loader.reload_async().await;
        }
        if let Some(k) = key {
            let _ = refocus(&k);
        }
    }
}
