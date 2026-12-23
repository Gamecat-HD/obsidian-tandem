//! Gemeinsamer Zustand der Vault-Ansicht (app.js `vaultCtx`, 2743-2833).
//!
//! Diese Datei ist vollständig implementiert (kein Stub); alle Geschwister
//! bauen gegen diese Signaturen. Aufbau wie im JS:
//! - `VaultCtx` ist ein billig klonbarer Handle auf `VaultCtxInner` (wie das
//!   gemeinsame Objekt `vaultCtx`), damit Event-Handler `'static` Klone halten.
//! - Datenfelder sind `RefCell`/`Cell` (Listen bleiben rohe `serde_json::Value`
//!   wie in `state`), DOM-nahe Teile sind Lumivy-`Signal`s bzw. `Region`s.
//! - `ACTIVE` hält die aktive Instanz (thread_local) für `is_active`,
//!   `keeps_editor`, `update` und `deactivate` (Router-Vertrag).
//!
//! Architektur-Entscheidung gegenüber dem JS: Der JS-Bereich `filePane` wird
//! für Tabs (Mitglieder/Geräte/Papierkorb/Sicherungen) geleert und der
//! Editor-DOM in `ctx.stash` geparkt. Hier gibt es zwei feste Regionen im
//! Gerüst: `file_pane` (Datei/Editor/Leerzustand) und `tab_pane` (Tab-Inhalt).
//! Beim Tabwechsel bleibt `file_pane` samt Editor-DOM einfach versteckt
//! (`file_hidden`) und `tab_pane` wird sichtbar (`tab_hidden`). `stash` ist
//! deshalb nur noch ein Merker: `true`, solange `file_pane` den offenen Editor
//! versteckt hält und beim Zurückwechseln nur wieder eingeblendet werden muss.
//!
//! DOM-Kennungen, die das Gerüst (`mod.rs`) setzt und Geschwister für
//! Fokus/Auswahl/Scrollen über `core::dom` ansprechen: siehe Konstanten unten.

use crate::core::dom;
use crate::core::fmt::{fmt_abs, fmt_time};
use crate::core::http::ApiError;
use crate::core::json::J;
use crate::core::region::{alive, Alive, Region};
use crate::core::task::{spawn, BoxFut};
use crate::state;
use crate::ui::btn::Btn;
use lumivy::{signal, Signal};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::ops::Deref;
use std::rc::Rc;
use web_sys::Event;

// Feste Element-Kennungen des Vault-Gerüsts. Das `aside.tree-pane` selbst
// trägt wie im JS die Kennung `format!("tree-{space}")` (aria-controls des
// Drawer-Knopfs).
pub const TREE_SCROLL_ID: &str = "vault-tree-scroll";
pub const FILE_PANE_ID: &str = "vault-file-pane";
pub const TAB_PANE_ID: &str = "vault-tab-pane";
pub const FILTER_ID: &str = "vault-filter";
pub const SEARCH_ID: &str = "vault-search";
pub const DRAWER_BTN_ID: &str = "vault-drawer-btn";
pub const EDITOR_TA_ID: &str = "vault-editor-ta";

/// Aktuell geöffnetes Dokument (`ctx.doc`).
#[derive(Clone)]
pub struct DocRef {
    pub id: String,
    pub path: String,
    /// "md" | "ink" | "blob" (JS: `text` -> `md`).
    pub kind: String,
    /// Eintrag aus `GET spaces/{space}/files` (unverändert).
    pub entry: Value,
}

impl DocRef {
    /// Aus einem Datei-Eintrag wie `fileMenu`/`openDoc` im JS.
    pub fn from_entry(f: &Value) -> Self {
        let raw = f.s("kind");
        let kind = if raw == "text" {
            "md".to_string()
        } else if raw.is_empty() {
            "blob".to_string()
        } else {
            raw
        };
        DocRef {
            id: f.s("id"),
            path: f.s("path"),
            kind,
            entry: f.clone(),
        }
    }
}

/// Trefferliste der Volltextsuche (`ctx.search = {q, hits}`).
#[derive(Clone, Default)]
pub struct SearchState {
    pub q: String,
    pub hits: Vec<Value>,
}

/// Editorzustand (`ctx.ed`, app.js 3271): Signale für gebundene DOM-Teile
/// plus Zähler/Version für Speichern und Konfliktbehandlung.
pub struct EditorState {
    pub id: String,
    /// DOM-Kennung der Textarea (immer `EDITOR_TA_ID`).
    pub ta_id: String,
    /// Textarea-Inhalt (zweiseitig an die Textarea gebunden).
    pub text: Signal<String>,
    /// Zuletzt gespeicherter/übernommener Stand (`ed.saved`).
    pub saved: RefCell<String>,
    /// Serverversion (`ed.version`, Rohwert aus JSON, meist String).
    pub version: RefCell<Value>,
    /// "edit" | "preview" (`ed.mode`).
    pub mode: Signal<String>,
    /// `Date.now()` beim Laden/letzten Speichern (`ed.loadedAt`).
    pub loaded_at: Cell<f64>,
    /// Läuft gerade eine Speicheranfrage? (`ed.saving`).
    pub saving: Cell<bool>,
    /// Textarea `readOnly` während des Speicherns.
    pub read_only: Signal<bool>,
    /// `ta.value !== ed.saved` (für Knopf/Anzeige).
    pub dirty: Signal<bool>,
    /// `.txt`-Datei: Vorschau als `<pre class="plain">` statt Markdown.
    pub plain_text: bool,
    /// Schreibmaschinenschrift (`vault.mono`).
    pub mono: Cell<bool>,
    /// Speicherfunktion (`ed.save`, für `state.save_dirty`).
    pub save: RefCell<Option<Rc<dyn Fn() -> BoxFut<bool>>>>,
    /// Moduswechsler `setMode(mode, init)` aus `renderEditor`, damit
    /// `jump_to_line` aus der Vorschau in den Bearbeiten-Modus schalten kann.
    pub set_mode: RefCell<Option<Rc<dyn Fn(String, bool)>>>,
}

impl EditorState {
    /// Legt den Zustand an; `text` ist der geladene Dokumenttext,
    /// `version` der Rohwert von `d.version` (oder `Value::Null`).
    pub fn new(id: String, text: String, version: Value, plain_text: bool) -> Rc<Self> {
        let saved = text.clone();
        Rc::new(EditorState {
            id,
            ta_id: EDITOR_TA_ID.to_string(),
            text: signal(text),
            saved: RefCell::new(saved),
            version: RefCell::new(version),
            mode: signal("edit".to_string()),
            loaded_at: Cell::new(dom::now_ms()),
            saving: Cell::new(false),
            read_only: signal(false),
            dirty: signal(false),
            plain_text,
            mono: Cell::new(false),
            save: RefCell::new(None),
            set_mode: RefCell::new(None),
        })
    }

    /// Wie `ta.value !== ed.saved`.
    pub fn is_dirty(&self) -> bool {
        let saved = self.saved.borrow();
        self.text.get_untracked() != *saved
    }

    /// `ed.dirty`-Signal neu setzen (nach Text-/Saved-Änderung aufrufen).
    pub fn update_dirty_signal(&self) {
        self.dirty.set(self.is_dirty());
    }

    /// Abschluss für `state::set_dirty(Some(..), ..)`.
    pub fn make_dirty_check(ed: &Rc<EditorState>) -> Rc<dyn Fn() -> bool> {
        let ed = ed.clone();
        Rc::new(move || ed.is_dirty())
    }

    /// Abschluss für `state::set_dirty(.., Some(..))`: ruft `ed.save` auf.
    pub fn make_save(ed: &Rc<EditorState>) -> Rc<dyn Fn() -> BoxFut<bool>> {
        let ed = ed.clone();
        Rc::new(move || match ed.save.borrow().clone() {
            Some(f) => f(),
            None => Box::pin(async { false }),
        })
    }
}

/// Innere Felder des Vault-Kontexts (über `VaultCtx` dereferenziert).
pub struct VaultCtxInner {
    pub space: String,
    /// Wird beim Verlassen des Lumivy-Inhalts `false` (wie `main.contains(root)`).
    pub alive: Alive,

    // --- Signale für direkt gebundene DOM-Teile
    /// Überschrift `h1` im Kopf (Vault-Name oder Kennung).
    pub title_text: Signal<String>,
    /// `title`-Attribut der Überschrift (`Kennung: {space}`).
    pub title_attr: Signal<String>,
    /// "off" | "pending" | "on"; `locked()` ist `e2ee != "off"`.
    pub e2ee: Signal<String>,
    /// Klassen des Wurzel-`.vault` ("vault" bzw. "vault no-tree").
    pub root_class: Signal<String>,
    /// `file_pane` versteckt, solange ein Tab aktiv ist.
    pub file_hidden: Signal<bool>,
    /// `tab_pane` versteckt, solange der Dateien-Tab aktiv ist.
    pub tab_hidden: Signal<bool>,
    /// Mitglieder-Hinweis im Kopf (`membersPeek.hidden`).
    pub members_peek_hidden: Signal<bool>,
    /// „Neue Notiz“/„Hochladen“ ausgeblendet (Tab aktiv oder E2EE).
    pub new_hidden: Signal<bool>,
    pub up_hidden: Signal<bool>,
    /// Drawer (unter 900 px) offen (`drawer_open`), `aria-expanded` ("true"/"false").
    pub drawer_open: Signal<bool>,
    pub drawer_expanded: Signal<String>,
    /// Klasse des `aside.tree-pane` inkl. "open"/"drop".
    pub tree_class: Signal<String>,
    /// Klasse des `div.drawer-backdrop` inkl. "open".
    pub backdrop_class: Signal<String>,
    /// `treePane.inert` (schmal & Drawer zu).
    pub tree_inert: Signal<bool>,
    /// Drag-over über dem Baum (Dateien ziehen).
    pub drop_active: Signal<bool>,
    /// Filterfeld (roher Eingabewert; `filter_text()` trimmt/kleinschreibt).
    pub filter_input: Signal<String>,
    /// Suchfeld (roher Eingabewert).
    pub search_input: Signal<String>,
    /// Eigener Stand-Stempel im Vault-Kopf (nicht `ui::page`).
    pub stamp_text: Signal<String>,
    pub stamp_title: Signal<String>,
    /// Klasse des Stempels (`meta stamp` / `meta stamp bad`).
    pub stamp_class: Signal<String>,
    /// Chips-Leiste im Dateikopf versteckt (niemand hat die Datei offen).
    pub chips_hidden: Signal<bool>,
    /// Hinweis „Auch auf anderen Geräten geöffnet“ versteckt.
    pub live_note_hidden: Signal<bool>,

    // --- Regionen des Gerüsts (von mod.rs eingesetzt)
    /// Gesamter Vault-Inhalt; `load::show_not_found` ersetzt ihn.
    pub root: Region,
    /// E2EE-Abzeichen im Kopf (`replace(e2eeSlot, e2eeBadge(..))`).
    pub e2ee_slot: Region,
    /// Inhalt von `nav.tabs` (Links, `aria-current`, Zähler).
    pub tabs: Region,
    /// Baum, Suche, Laden/Fehler im `tree-scroll`.
    pub tree_scroll: Region,
    /// Datei/Editor/Leerzustand (bleibt beim Tabwechsel versteckt erhalten).
    pub file_pane: Region,
    /// Mitglieder/Geräte/Papierkorb/Sicherungen.
    pub tab_pane: Region,
    /// Chips-Innenbereich im Dateikopf (von `file_head` angelegt).
    pub chips_region: RefCell<Option<Region>>,
    /// Pfad-Region im Dateikopf (für `doc::refresh_path` nach Umbenennen).
    pub path_region: RefCell<Option<Region>>,
    /// Knopf-Handles aus dem Gerüst (für disabled/busy).
    pub new_btn: RefCell<Option<Btn>>,
    pub up_btn: RefCell<Option<Btn>>,
    pub refresh_btn: RefCell<Option<Btn>>,

    // --- Daten (wie im JS-Objekt ctx)
    /// Eintrag aus `GET spaces` (`ctx.info`).
    pub info: RefCell<Option<Value>>,
    pub info_error: RefCell<Option<ApiError>>,
    /// Alle Einträge inkl. gelöschter (`ctx.files`).
    pub files: RefCell<Vec<Value>>,
    pub files_error: RefCell<Option<ApiError>>,
    pub files_loaded: Cell<bool>,
    /// Online-Einträge mit `files: [{space, doc, path}]`/`docs`.
    pub online: RefCell<Vec<Value>>,
    /// Aufgeklappte Ordnerpfade (`ctx.expanded`).
    pub expanded: RefCell<BTreeSet<String>>,
    /// Aktuelle Suche (`ctx.search`), bleibt bis „Zurück zum Baum“.
    pub search: RefCell<Option<SearchState>>,
    /// Geöffnetes Dokument (`ctx.doc`).
    pub doc: RefCell<Option<DocRef>>,
    /// Editorzustand (`ctx.ed`).
    pub ed: RefCell<Option<Rc<EditorState>>>,
    /// Tastenkürzel im Inhaltsbereich (`ctx.edKeys`; Strg+S/Strg+E).
    pub ed_keys: RefCell<Option<Rc<dyn Fn(&Event)>>>,
    /// Editor-DOM liegt versteckt in `file_pane` (siehe Modul-Doku).
    pub stash: Cell<bool>,
    /// Zeile, zu der nach dem Öffnen gesprungen wird.
    pub pending_line: Cell<Option<usize>>,
    /// Zuletzt geklickter Suchtreffer `"{id}:{line}"` (für `aria-current`).
    pub last_hit: RefCell<Option<String>>,
    /// Geladene Personenliste (`ctx.users`; `None` = noch nicht geladen).
    pub users: RefCell<Option<Vec<Value>>>,
    /// Aktiver Tab: "" | "_members" | "_devices" | "_trash" | "_backups".
    pub tab: RefCell<String>,
    pub not_found: Cell<bool>,
    /// Papierkorb-Dateien mit belegtem Pfad (409), `ctx.trashConflicts`.
    pub trash_conflicts: RefCell<HashSet<String>>,
}

/// Billig klonbarer Handle auf den aktiven Vault-Kontext.
#[derive(Clone)]
pub struct VaultCtx {
    pub(crate) inner: Rc<VaultCtxInner>,
}

impl Deref for VaultCtx {
    type Target = VaultCtxInner;
    fn deref(&self) -> &VaultCtxInner {
        &self.inner
    }
}

thread_local! {
    /// Aktive Vault-Ansicht (`vaultCtx` im JS).
    static ACTIVE: RefCell<Option<VaultCtx>> = const { RefCell::new(None) };
}

impl VaultCtx {
    /// Neuer Kontext für `space` (wie `createVaultCtx(space)`); Signale und
    /// Regionen sind leer, das Gerüst baut `mod.rs`.
    pub fn new(space: String) -> VaultCtx {
        let ctx = VaultCtx {
            inner: Rc::new(VaultCtxInner {
                title_text: signal(space.clone()),
                title_attr: signal(format!("Kennung: {space}")),
                e2ee: signal("off".to_string()),
                root_class: signal("vault".to_string()),
                file_hidden: signal(false),
                tab_hidden: signal(true),
                members_peek_hidden: signal(true),
                new_hidden: signal(false),
                up_hidden: signal(false),
                drawer_open: signal(false),
                drawer_expanded: signal("false".to_string()),
                tree_class: signal("tree-pane".to_string()),
                backdrop_class: signal("drawer-backdrop".to_string()),
                tree_inert: signal(false),
                drop_active: signal(false),
                filter_input: signal(String::new()),
                search_input: signal(String::new()),
                stamp_text: signal(String::new()),
                stamp_title: signal(String::new()),
                stamp_class: signal("meta stamp".to_string()),
                chips_hidden: signal(true),
                live_note_hidden: signal(true),
                root: Region::new(),
                e2ee_slot: Region::new(),
                tabs: Region::new(),
                tree_scroll: Region::new(),
                file_pane: Region::new(),
                tab_pane: Region::new(),
                chips_region: RefCell::new(None),
                path_region: RefCell::new(None),
                new_btn: RefCell::new(None),
                up_btn: RefCell::new(None),
                refresh_btn: RefCell::new(None),
                info: RefCell::new(None),
                info_error: RefCell::new(None),
                files: RefCell::new(Vec::new()),
                files_error: RefCell::new(None),
                files_loaded: Cell::new(false),
                online: RefCell::new(Vec::new()),
                expanded: RefCell::new(BTreeSet::new()),
                search: RefCell::new(None),
                doc: RefCell::new(None),
                ed: RefCell::new(None),
                ed_keys: RefCell::new(None),
                stash: Cell::new(false),
                pending_line: Cell::new(None),
                last_hit: RefCell::new(None),
                users: RefCell::new(None),
                tab: RefCell::new(String::new()),
                not_found: Cell::new(false),
                trash_conflicts: RefCell::new(HashSet::new()),
                space,
                alive: alive(),
            }),
        };
        ctx.sync_inert();
        ctx
    }

    /// `locked()`: Inhalt ist für die Oberfläche verborgen (E2EE).
    pub fn locked(&self) -> bool {
        self.e2ee.get_untracked() != "off"
    }

    /// Aktueller E2EE-Zustand "off" | "pending" | "on".
    pub fn e2ee_state(&self) -> String {
        self.e2ee.get_untracked()
    }

    /// `ctx.e2ee = ..` (nur setzen, wenn sich etwas ändert).
    pub fn set_e2ee(&self, state: &str) {
        self.e2ee.set(state.to_string());
    }

    /// Aktueller Filter als getrimmter Kleinbuchstabe (`ctx.filter`).
    pub fn filter_text(&self) -> String {
        self.filter_input.get_untracked().trim().to_lowercase()
    }

    /// Aktueller Tab-Wert ("" | "_members" | "_devices" | "_trash" | "_backups").
    pub fn current_tab(&self) -> String {
        self.tab.borrow().clone()
    }

    /// `currentFolder()`: Ordner des geöffneten Dokuments oder "".
    pub fn current_folder(&self) -> String {
        match &*self.doc.borrow() {
            Some(d) => crate::core::util::dirname(&d.path),
            None => String::new(),
        }
    }

    /// `liveFiles()`: Einträge ohne `del` mit String-`path`.
    pub fn live_files(&self) -> Vec<Value> {
        self.files
            .borrow()
            .iter()
            .filter(|f| {
                f.is_object()
                    && !f.b("del")
                    && f.get("path").map(|p| p.is_string()).unwrap_or(false)
            })
            .cloned()
            .collect()
    }

    /// `entryById(id)`: erster Eintrag in `ctx.files` (auch gelöscht).
    pub fn entry_by_id(&self, id: &str) -> Option<Value> {
        self.files
            .borrow()
            .iter()
            .find(|f| f.is_object() && f.s("id") == id)
            .cloned()
    }

    /// `entryByPath(p)`: erster lebender Eintrag mit genau diesem Pfad.
    pub fn entry_by_path(&self, path: &str) -> Option<Value> {
        self.live_files().into_iter().find(|f| f.s("path") == path)
    }

    /// `onlineInDoc(id)`: Online-Einträge, die dieses Dokument offen haben.
    pub fn online_in_doc(&self, id: &str) -> Vec<Value> {
        let full = format!("{}/{}", self.space, id);
        self.online
            .borrow()
            .iter()
            .filter(|o| {
                let in_files = o
                    .a("files")
                    .iter()
                    .any(|f| f.s("doc") == id && f.s("space") == self.space);
                let in_docs = o
                    .a("docs")
                    .iter()
                    .any(|d| d.as_str() == Some(full.as_str()));
                in_files || in_docs
            })
            .cloned()
            .collect()
    }

    /// `members()`: Mitglieder aus `ctx.info` (sonst leer).
    pub fn members(&self) -> Vec<Value> {
        self.info
            .borrow()
            .as_ref()
            .map(|i| i.a("members"))
            .unwrap_or_default()
    }

    /// Aktuell geöffnetes Dokument (Klon) oder `None`.
    pub fn current_doc(&self) -> Option<DocRef> {
        self.doc.borrow().clone()
    }

    /// Aktueller Editorzustand (Handle) oder `None`.
    pub fn current_ed(&self) -> Option<Rc<EditorState>> {
        self.ed.borrow().clone()
    }

    /// `ctx.tab = tab`.
    pub fn set_tab(&self, tab: &str) {
        *self.tab.borrow_mut() = tab.to_string();
        self.refresh_visibility();
    }

    /// Sichtbarkeit von Baum/Datei-/Tab-Bereich und Aktionsknöpfen wie in
    /// `show`/`renderHeadState`: `no-tree`, `hidden`, `new/up`.
    pub fn refresh_visibility(&self) {
        let tab = self.current_tab();
        let locked = self.locked();
        let no_tree = !tab.is_empty() || locked;
        self.root_class
            .set(if no_tree { "vault no-tree".to_string() } else { "vault".to_string() });
        self.file_hidden.set(!tab.is_empty());
        self.tab_hidden.set(tab.is_empty());
        let hide_actions = !tab.is_empty() || locked;
        self.new_hidden.set(hide_actions);
        self.up_hidden.set(hide_actions);
    }

    /// `syncInert()`: Baum unter 900 px bei geschlossenem Drawer inert.
    pub fn sync_inert(&self) {
        let narrow = crate::pages::vault::util::narrow();
        self.tree_inert
            .set(narrow && !self.drawer_open.get_untracked());
    }

    fn update_tree_class(&self) {
        let mut cls = String::from("tree-pane");
        if self.drawer_open.get_untracked() {
            cls.push_str(" open");
        }
        if self.drop_active.get_untracked() {
            cls.push_str(" drop");
        }
        self.tree_class.set(cls);
    }

    /// Drawer öffnen/schließen (Zustand; Fokus macht `mod.rs`).
    pub fn set_drawer_open(&self, open: bool) {
        self.drawer_open.set(open);
        self.backdrop_class.set(if open {
            "drawer-backdrop open".to_string()
        } else {
            "drawer-backdrop".to_string()
        });
        self.drawer_expanded
            .set(if open { "true".to_string() } else { "false".to_string() });
        self.sync_inert();
        self.update_tree_class();
    }

    /// Drag-over-Zustand des Baums (`tree-pane.drop`).
    pub fn set_drop_active(&self, on: bool) {
        self.drop_active.set(on);
        self.update_tree_class();
    }

    /// `setStamp(ok, stamp)` für den eigenen Stempel im Vault-Kopf.
    pub fn set_stamp(&self, ok: bool) {
        if ok {
            let now = dom::now_ms();
            self.stamp_text.set(format!("Stand {}", fmt_time(now)));
            self.stamp_title.set(format!(
                "Daten geladen {}. Die Seite aktualisiert sich nicht von selbst.",
                fmt_abs(now, true)
            ));
            self.stamp_class.set("meta stamp".to_string());
        } else if !self.stamp_text.get_untracked().is_empty() {
            self.stamp_class.set("meta stamp bad".to_string());
        }
    }
}

/// `vaultCtx` setzen (nach dem Anlegen in `view`).
pub fn install(ctx: VaultCtx) {
    ACTIVE.with(|a| *a.borrow_mut() = Some(ctx));
}

/// Aktive Vault-Instanz (Klon) oder `None`.
pub fn active() -> Option<VaultCtx> {
    ACTIVE.with(|a| a.borrow().clone())
}

/// `is_active(space)`: aktive Instanz gehört zu `space` und lebt noch
/// (entspricht `vaultCtx && vaultCtx.space === space && main.contains(root)`).
pub fn is_active(space: &str) -> bool {
    ACTIVE.with(|a| match &*a.borrow() {
        Some(c) => c.space == space && c.alive.get(),
        None => false,
    })
}

/// `vaultKeepsEditor`: Wechsel zu `sub` im selben Vault behält den Editor
/// (Tab aus `VAULT_TABS` oder dasselbe Dokument).
pub fn keeps_editor(space: &str, sub: &str) -> bool {
    ACTIVE.with(|a| match &*a.borrow() {
        Some(c) if c.space == space => {
            super::VAULT_TABS.contains(&sub)
                || c.doc
                    .borrow()
                    .as_ref()
                    .map(|d| d.id == sub)
                    .unwrap_or(false)
        }
        _ => false,
    })
}

/// Router-Vertrag `update(sub)`: in der aktiven Ansicht zu `sub` wechseln.
pub fn update_active(sub: String) {
    if let Some(ctx) = active() {
        spawn(async move {
            crate::pages::vault::nav::show(&ctx, sub).await;
        });
    }
}

/// Router-Vertrag `deactivate`: aktive Ansicht vergessen und Editor-Guards
/// lösen (wie `vaultCtx = null; state.dirtyCheck = null; state.saveDirty = null`).
pub fn deactivate_active() {
    let old = ACTIVE.with(|a| a.borrow_mut().take());
    state::set_dirty(None, None);
    drop(old);
}
