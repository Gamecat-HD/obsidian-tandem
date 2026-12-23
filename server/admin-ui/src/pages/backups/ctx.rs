//! Gemeinsamer Zustand und Typen des Bereichs Sicherungen.
//! Enthält den Listen-Zustand (viewBackups, app.js 5094) und den
//! Detail-Kontext (backupCtx, app.js 5436-5449). Vollständig implementiert;
//! alle anderen Dateien des Bereichs bauen darauf auf.
use crate::core::dom;
use crate::core::http::enc;
use crate::core::json::J;
use crate::core::region::Region;
use crate::core::task::BoxFut;
use crate::ui::page::Loader;
use lumivy::{signal, Signal};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::HtmlInputElement;

/// Kennung des Wurzelelements der Detailansicht (`is_active` prüft es).
pub const ROOT_ID: &str = "bk-detail-root";

/// Asynchrone Rückruf-Aktion (JS `async () => { .. }`).
pub type AsyncCb = Rc<dyn Fn() -> BoxFut<()>>;

/// `ctx.data`: Dateien der Sicherung + heute neue Dateien (app.js 5558).
#[derive(Clone, Debug, Default)]
pub struct BackupFilesData {
    pub files: Vec<Value>,
    pub added: Vec<Value>,
}

/// Zähler aus `counts()` (app.js 5580-5586).
#[derive(Clone, Debug, Default)]
pub struct BackupCounts {
    pub changed: usize,
    pub moved: usize,
    pub missing: usize,
    pub same: usize,
    pub added: usize,
    pub diff: usize,
    pub all: usize,
    /// Bei neuen Statuswerten aus dem Server (JS `c[f.status] = (c[f.status] || 0) + 1`).
    pub other: HashMap<String, usize>,
}

/// `ctx.result`: Ergebnis eines Wiederherstellens (app.js 5692).
#[derive(Clone, Debug)]
pub struct RestoreResultState {
    pub res: Value,
    pub entries: Vec<Value>,
    pub skipped: Vec<Value>,
    /// Anzahl der Dateien, die seitdem schon wieder bearbeitet wurden.
    pub again: usize,
}

/// `ctx.cache`: zuletzt geladene Dateipaare (Sicherung, heute), höchstens 20.
#[derive(Default)]
pub struct BackupCache {
    map: HashMap<String, (Value, Value)>,
    order: VecDeque<String>,
}
impl BackupCache {
    pub fn get(&self, id: &str) -> Option<(Value, Value)> {
        self.map.get(id).cloned()
    }
    /// Wie `Map.set` mit anschließendem Löschen des ältesten Schlüssels über 20.
    pub fn set(&mut self, id: &str, b: Value, l: Value) {
        if !self.map.contains_key(id) {
            self.order.push_back(id.to_string());
        }
        self.map.insert(id.to_string(), (b, l));
        while self.map.len() > 20 {
            let Some(old) = self.order.pop_front() else { break };
            if old != id {
                self.map.remove(&old);
            } else {
                self.order.push_back(old);
                break;
            }
        }
    }
    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<BackupCtx>>> = RefCell::new(None);
}

/// Aktiver Detail-Kontext (JS `backupCtx`).
pub fn current() -> Option<Rc<BackupCtx>> {
    CURRENT.with(|c| c.borrow().clone())
}
pub fn set_current(ctx: Option<Rc<BackupCtx>>) {
    CURRENT.with(|c| *c.borrow_mut() = ctx);
}

/// Detail-Kontext einer Sicherung (JS `createBackupCtx`, app.js 5436-5449).
/// Alle Felder entsprechen 1:1 den Feldern von `ctx` im JS; DOM-Boxen sind
/// `Region`s.
pub struct BackupCtx {
    pub name: String,
    /// `b` der geöffneten Sicherung (None, solange nicht geladen).
    pub info: RefCell<Option<Value>>,
    /// Alle Sicherungen (`ctx.all`, für Löschen im Kopf).
    pub all: RefCell<Vec<Value>>,
    /// Vaults in der Sicherung (`GET backups/{name}/spaces`).
    pub spaces: RefCell<Vec<Value>>,
    /// Heutige Vaults (`loadSpaces(false)`).
    pub live: RefCell<Vec<Value>>,
    /// Heutige Dateien des Vaults (`GET spaces/{space}/files`).
    pub live_files: RefCell<Vec<Value>>,
    /// Aktiver Vault (`ctx.space`).
    pub space: RefCell<Option<String>>,
    /// Aktive Datei (`ctx.doc`).
    pub doc: RefCell<Option<String>>,
    /// Vergleichsdaten des aktiven Vaults (`ctx.data`).
    pub data: RefCell<Option<BackupFilesData>>,
    /// Ausgewählte Datei-IDs (`ctx.sel`).
    pub sel: RefCell<HashSet<String>>,
    /// Filter (`diff` | `changed` | `moved` | `missing` | `added` | `all` | None).
    pub filter: RefCell<Option<String>>,
    /// Suchtext (klein, getrimmt).
    pub query: RefCell<String>,
    /// Geräte mit geöffneten Dateien (`ctx.online`).
    pub online: RefCell<Vec<Value>>,
    /// Angezeigte Zeilen (`ctx.shown`, Standard 300).
    pub shown: Cell<usize>,
    /// `listBox.dataset.space`: Vault, dessen Dateien gerade geladen sind.
    pub loaded_space: RefCell<Option<String>>,
    /// Ergebnis des letzten Wiederherstellens (None = kein Hinweis).
    pub result: RefCell<Option<RestoreResultState>>,
    cache: RefCell<BackupCache>,
    show_preview: Cell<bool>,
    e2ee: Cell<bool>,
    /// Klassenstring von `div.bk-body` ("bk-body", ggf. `show-preview`/`e2ee`).
    pub body_class: Signal<String>,
    /// `hidden` von `div.bk-body` (E2EE-Fall in init).
    pub body_hidden: Signal<bool>,
    /// `hidden` der Auswahl-Leiste `div.selbar`.
    pub selbar_hidden: Signal<bool>,
    /// Klassen von `div.bk-list` ("bk-list", beim Nachladen `reloading`).
    pub list_class: Signal<String>,
    /// `aria-busy` von `div.bk-list` ("true"/"false").
    pub list_aria_busy: Signal<String>,
    /// Austauschbarer Wurzelinhalt (Shell) der Detailansicht; `notFound` setzt
    /// hier die Fehlerseite, sonst `detail::shell_view`.
    pub shell: Region,
    /// Kopf `div.bk-head`.
    pub head: Region,
    /// Vault-Reiter `div.bk-vaults`.
    pub tabs: Region,
    /// Ergebnis-Hinweis `div.bk-result`.
    pub result_box: Region,
    /// Werkzeuge `div.bk-tools`.
    pub tools: Region,
    /// Dateiliste `div.bk-list`.
    pub list: Region,
    /// Vorschau `section.bk-preview`.
    pub preview: Region,
    /// Auswahl-Leiste `div.selbar`.
    pub selbar: Region,
}

impl BackupCtx {
    pub fn new(name: &str) -> Rc<Self> {
        Rc::new(Self {
            name: name.to_string(),
            info: RefCell::new(None),
            all: RefCell::new(Vec::new()),
            spaces: RefCell::new(Vec::new()),
            live: RefCell::new(Vec::new()),
            live_files: RefCell::new(Vec::new()),
            space: RefCell::new(None),
            doc: RefCell::new(None),
            data: RefCell::new(None),
            sel: RefCell::new(HashSet::new()),
            filter: RefCell::new(None),
            query: RefCell::new(String::new()),
            online: RefCell::new(Vec::new()),
            shown: Cell::new(300),
            loaded_space: RefCell::new(None),
            result: RefCell::new(None),
            cache: RefCell::new(BackupCache::default()),
            show_preview: Cell::new(false),
            e2ee: Cell::new(false),
            body_class: signal("bk-body".to_string()),
            body_hidden: signal(false),
            selbar_hidden: signal(true),
            list_class: signal("bk-list".to_string()),
            list_aria_busy: signal("false".to_string()),
            shell: Region::new(),
            head: Region::new(),
            tabs: Region::new(),
            result_box: Region::new(),
            tools: Region::new(),
            list: Region::new(),
            preview: Region::new(),
            selbar: Region::new(),
        })
    }

    /// Link auf das Detail: `#/backups/{name}[/{space}[/{doc}]]` (JS `path`).
    pub fn path(&self, space: Option<&str>, doc: Option<&str>) -> String {
        let mut s = format!("#/backups/{}", enc(&self.name));
        if let Some(sp) = space.filter(|x| !x.is_empty()) {
            s.push('/');
            s.push_str(&enc(sp));
            if let Some(d) = doc.filter(|x| !x.is_empty()) {
                s.push('/');
                s.push_str(&enc(d));
            }
        }
        s
    }

    /// Aktueller Vault (geklont).
    pub fn space_id(&self) -> Option<String> {
        self.space.borrow().clone()
    }
    /// Aktive Datei (geklont).
    pub fn doc_id(&self) -> Option<String> {
        self.doc.borrow().clone()
    }
    /// `ctx.info` als Objekt (Null, wenn leer).
    pub fn info_obj(&self) -> Value {
        self.info.borrow().clone().unwrap_or(Value::Null)
    }

    pub fn cache_get(&self, id: &str) -> Option<(Value, Value)> {
        self.cache.borrow().get(id)
    }
    pub fn cache_set(&self, id: &str, b: Value, l: Value) {
        self.cache.borrow_mut().set(id, b, l);
    }
    pub fn cache_clear(&self) {
        self.cache.borrow_mut().clear();
    }

    /// `bodyEl.classList.toggle('show-preview', !!doc)`.
    pub fn set_show_preview(&self, on: bool) {
        self.show_preview.set(on);
        self.refresh_body_class();
    }
    /// `bodyEl.classList.add/remove('e2ee')`.
    pub fn set_e2ee_class(&self, on: bool) {
        self.e2ee.set(on);
        self.refresh_body_class();
    }
    fn refresh_body_class(&self) {
        let mut c = String::from("bk-body");
        if self.show_preview.get() {
            c.push_str(" show-preview");
        }
        if self.e2ee.get() {
            c.push_str(" e2ee");
        }
        self.body_class.set(c);
    }
}

/// Zustand der Sicherungen-Liste (viewBackups, app.js 5094). Die DOM-Box
/// `box` ist `content`; `repaint` entspricht `replace(box, render())`.
pub struct ListState {
    /// Antwort von `GET backups` (Objekt oder Null).
    pub data: RefCell<Value>,
    /// Bearbeiteter Entwurf der Aufbewahrung (auto, keepDaily, …).
    pub draft: RefCell<Value>,
    /// Name der gerade angelegten Sicherung (Hervorhebung `fresh`).
    pub fresh_name: RefCell<Option<String>>,
    pub show_all_auto: Cell<bool>,
    pub show_all_safety: Cell<bool>,
    /// Aktueller Inhalt (von `list::list_view` gesetzt); repaint nutzt ihn.
    pub content: RefCell<Option<Region>>,
    /// Loader der Seite (für `reload`/`reload_async`).
    pub loader: RefCell<Option<Loader>>,
}

impl ListState {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            data: RefCell::new(Value::Null),
            draft: RefCell::new(json!({})),
            fresh_name: RefCell::new(None),
            show_all_auto: Cell::new(false),
            show_all_safety: Cell::new(false),
            content: RefCell::new(None),
            loader: RefCell::new(None),
        })
    }

    /// `list()` aus app.js 5260: `data.backups`, sonst leer.
    pub fn backups(&self) -> Vec<Value> {
        self.data.borrow().a("backups")
    }

    /// `data.settings || {}`.
    pub fn settings(&self) -> Value {
        let s = self.data.borrow().o("settings");
        if s.is_object() {
            s
        } else {
            json!({})
        }
    }

    /// Gesamten Listeninhalt neu bauen (JS `replace(box, render())`).
    pub fn repaint(self: &Rc<Self>) {
        let content = self.content.borrow().clone();
        if let Some(region) = content {
            region.set(|| super::list::render(self.clone()));
        }
    }

    /// Port von `repaint(focusId)` (app.js 5219-5224): neu zeichnen und Fokus
    /// (samt Cursorposition in Zahlenfeldern) im selben Feld halten.
    pub fn repaint_focus(self: &Rc<Self>, focus_id: Option<&str>) {
        let pos = focus_id.and_then(|id| {
            let ae = dom::active_element()?;
            let input: HtmlInputElement = ae.dyn_into().ok()?;
            if input.id() == id
                && input.get_attribute("type").as_deref() == Some("number")
            {
                Some(input.value().len() as u32)
            } else {
                None
            }
        });
        self.repaint();
        if let Some(id) = focus_id {
            if let Some(el) = dom::by_id(id) {
                dom::focus_el(&el, true);
                if let Some(pos) = pos {
                    if let Ok(input) = el.dyn_into::<HtmlInputElement>() {
                        let _ = input.set_selection_range(pos, pos);
                    }
                }
            }
        }
    }

    /// `await load()`: Loader neu laden und abwarten.
    pub async fn reload(&self) {
        let loader = self.loader.borrow().clone();
        if let Some(l) = loader {
            l.reload_async().await;
        }
    }
}

/// Anfangswert für `draft` aus `data.settings` (app.js 5099):
/// `{ ...(data.settings || { auto: true, keepDaily: 7, keepWeekly: 4, keepMonthly: 6 }) }`.
pub fn draft_from_settings(settings: &Value) -> Value {
    if settings.is_object() {
        settings.clone()
    } else {
        json!({ "auto": true, "keepDaily": 7, "keepWeekly": 4, "keepMonthly": 6 })
    }
}
