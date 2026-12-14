//! Port des Routers (app.js 1063-1166): Hash-Routen, Dirty-Rückfrage,
//! Vault-/Sicherungs-Ansicht bleiben beim Wechsel innerhalb erhalten,
//! Fokus auf h1 nach Seitenwechsel, "Seite nicht gefunden".
use crate::core::dom;
use crate::core::http::{dec, get};
use crate::core::region::Region;
use crate::core::task::spawn;
use crate::pages;
use crate::state;
use crate::{auth, ui};
use lumen::Signal;
use std::cell::{Cell, RefCell};
use wasm_bindgen::JsCast;
use web_sys::EventTarget;

thread_local! {
    static MAIN_REGION: RefCell<Option<Region>> = const { RefCell::new(None) };
    static ACTIVE_NAV: RefCell<Option<Signal<String>>> = const { RefCell::new(None) };
    static RENDERED: Cell<bool> = const { Cell::new(false) };
}

enum Route {
    Overview,
    Vaults,
    Vault { space: String, sub: String },
    Users { focus: Option<String> },
    Services { focus: Option<String> },
    BackupsList,
    Backup { name: String, space: Option<String>, doc: Option<String> },
    Stats,
    Audit { query: String },
    Account,
    NotFound,
}

impl Route {
    fn nav(&self) -> &'static str {
        match self {
            Route::Overview => "overview",
            Route::Vaults | Route::Vault { .. } => "vaults",
            Route::Users { .. } => "users",
            Route::Services { .. } => "services",
            Route::BackupsList | Route::Backup { .. } => "backups",
            Route::Stats => "stats",
            Route::Audit { .. } => "audit",
            Route::Account => "account",
            Route::NotFound => "",
        }
    }
    fn is_not_found(&self) -> bool {
        matches!(self, Route::NotFound)
    }
}

fn is_exact(hash: &str, base: &str) -> bool {
    matches!(hash.strip_prefix(base), Some("") | Some("/"))
}

/// `#/users` / `#/users/<segment>` (optional Schrägstrich am Ende).
fn opt_segment(hash: &str, base: &str) -> Option<Option<String>> {
    let rest = hash.strip_prefix(base)?;
    if rest.is_empty() || rest == "/" {
        return Some(None);
    }
    let body = rest.strip_prefix('/')?;
    let body = body.strip_suffix('/').unwrap_or(body);
    if body.is_empty() || body.contains('/') || body.contains('?') {
        return None;
    }
    Some(Some(dec(body)))
}

/// `^#\/vault\/([^/?]+)(?:\/([^/?]*))?\/?$`
fn parse_vault(hash: &str) -> Option<(String, String)> {
    let rest = hash.strip_prefix("#/vault/")?;
    if rest.contains('?') {
        return None;
    }
    let trimmed = rest.strip_suffix('/').unwrap_or(rest);
    if trimmed.is_empty() {
        return None;
    }
    let (space, sub) = match trimmed.split_once('/') {
        Some((a, b)) => (a, b),
        None => (trimmed, ""),
    };
    if space.is_empty() || sub.contains('/') {
        return None;
    }
    Some((dec(space), dec(sub)))
}

/// `^#\/backups\/([^/?]+)(?:\/([^/?]+))?(?:\/([^/?]+))?\/?$`
fn parse_backup(hash: &str) -> Option<(String, Option<String>, Option<String>)> {
    let rest = hash.strip_prefix("#/backups/")?;
    if rest.contains('?') {
        return None;
    }
    let trimmed = rest.strip_suffix('/').unwrap_or(rest);
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('/').collect();
    if parts.len() > 3 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    let name = dec(parts[0]);
    let space = parts.get(1).map(|s| dec(s));
    let doc = parts.get(2).map(|s| dec(s));
    Some((name, space, doc))
}

/// `^#\/audit\/?(?:\?(.*))?$`
fn parse_audit(hash: &str) -> Option<String> {
    let rest = hash.strip_prefix("#/audit")?;
    if rest.is_empty() || rest == "/" {
        return Some(String::new());
    }
    if let Some(q) = rest.strip_prefix('?') {
        return Some(q.to_string());
    }
    if let Some(q) = rest.strip_prefix("/?") {
        return Some(q.to_string());
    }
    None
}

fn parse(hash: &str) -> Route {
    if hash == "#" || hash == "#/" {
        return Route::Overview;
    }
    if is_exact(hash, "#/vaults") {
        return Route::Vaults;
    }
    if let Some((space, sub)) = parse_vault(hash) {
        return Route::Vault { space, sub };
    }
    if let Some(focus) = opt_segment(hash, "#/users") {
        return Route::Users { focus };
    }
    if let Some(focus) = opt_segment(hash, "#/services") {
        return Route::Services { focus };
    }
    if is_exact(hash, "#/backups") {
        return Route::BackupsList;
    }
    if let Some((name, space, doc)) = parse_backup(hash) {
        return Route::Backup { name, space, doc };
    }
    if is_exact(hash, "#/stats") {
        return Route::Stats;
    }
    if let Some(query) = parse_audit(hash) {
        return Route::Audit { query };
    }
    if is_exact(hash, "#/account") {
        return Route::Account;
    }
    Route::NotFound
}

/// Hashchange-Listener setzen und erste Seite rendern.
pub fn start() {
    let cur = dom::location_hash();
    if cur.is_empty() || cur == "#" {
        dom::replace_hash("#/");
    }
    state::set_current_hash(&dom::location_hash());
    let w = dom::window();
    let target: &EventTarget = w.unchecked_ref();
    dom::listen(target, "hashchange", false, |_| {
        spawn(async move {
            let next = dom::location_hash();
            if !next.starts_with("#/") && !next.starts_with("#setup=") {
                // z. B. Sprunglink „#main“: keine Route
                if next == "#main" {
                    if let Some(main) = dom::by_id("main") {
                        dom::focus_el(&main, false);
                    }
                }
                dom::replace_hash(&state::current_hash());
                return;
            }
            let cur = state::current_hash();
            if next != cur && state::is_dirty() && !vault_keeps_editor(&next) {
                // Erst zurück auf die alte Route, dann fragen
                dom::replace_hash(&cur);
                if !ui::dialog::confirm_leave().await {
                    return;
                }
                state::set_current_hash(&next);
                dom::replace_hash(&next);
                render();
                return;
            }
            state::set_current_hash(&next);
            render();
        });
    })
    .forget();
    render();
}

/// Region für `<main id="main">` (vom App-Rahmen eingesetzt).
pub fn main_region() -> Region {
    MAIN_REGION.with(|cell| {
        let mut b = cell.borrow_mut();
        b.get_or_insert_with(Region::new).clone()
    })
}

/// Zu `hash` wechseln (bzw. neu rendern, wenn schon dort).
pub fn navigate(hash: &str) {
    if dom::location_hash() != hash {
        dom::set_hash(hash);
    } else {
        render();
    }
}

/// Hash ändern ohne Neurendern (z. B. Filter im Protokoll).
pub fn set_hash_quiet(hash: &str) {
    if dom::location_hash() != hash {
        dom::replace_hash(hash);
        state::set_current_hash(hash);
    }
}

/// Aktuelle Route rendern.
pub fn render() {
    ui::menu::close_menu();
    ui::dialog::close_all();
    let stored = state::current_hash();
    let hash = if stored.is_empty() { "#/".to_string() } else { stored };
    if let Some(code) = hash.strip_prefix("#setup=") {
        auth::setup::show_setup(code.to_string());
        return;
    }
    if state::me().get_untracked().is_none() {
        spawn(async move {
            match get("me").await {
                Ok(v) => {
                    state::set_me(Some(v));
                    render();
                }
                Err(_) => {}
            }
        });
        return;
    }
    let first = !RENDERED.with(|c| c.replace(true));
    let route = parse(&hash);
    set_nav(route.nav());
    let keep_vault = match &route {
        Route::Vault { space, .. } => pages::vault::is_active(space),
        _ => false,
    };
    let keep_backup = match &route {
        Route::Backup { name, .. } => pages::backups::is_active(name),
        _ => false,
    };
    if !keep_vault {
        pages::vault::deactivate();
        state::set_dirty(None, None);
    }
    if !keep_backup {
        pages::backups::deactivate();
    }
    let not_found = route.is_not_found();
    match route {
        Route::Overview => {
            main_region().set(|| pages::overview::view());
        }
        Route::Vaults => {
            main_region().set(|| pages::vaults::view());
        }
        Route::Vault { space, sub } => {
            if keep_vault {
                pages::vault::update(sub);
            } else {
                main_region().set(|| pages::vault::view(space, sub));
            }
        }
        Route::Users { focus } => {
            main_region().set(|| pages::users::view(focus));
        }
        Route::Services { focus } => {
            main_region().set(|| pages::services::view(focus));
        }
        Route::BackupsList => {
            main_region().set(|| pages::backups::list_view());
        }
        Route::Backup { name, space, doc } => {
            if keep_backup {
                pages::backups::update(space, doc);
            } else {
                main_region().set(|| pages::backups::detail_view(name, space, doc));
            }
        }
        Route::Stats => {
            main_region().set(|| pages::stats::view());
        }
        Route::Audit { query } => {
            main_region().set(|| pages::audit::view(query));
        }
        Route::Account => {
            main_region().set(|| pages::account::view());
        }
        Route::NotFound => {
            main_region().set(|| pages::not_found::view());
        }
    }
    // Neue Seite: Fokus auf die Überschrift (Screenreader hören den Wechsel), nicht beim ersten Laden
    if !first && !keep_vault && !keep_backup && !not_found {
        focus_heading_later();
    }
}

fn focus_heading_later() {
    dom::defer(|| {
        let active = dom::active_element();
        let body = dom::document().body();
        let main = dom::by_id("main");
        let should = match &active {
            None => true,
            Some(a) => {
                let a_node: &web_sys::Node = a.unchecked_ref();
                let is_body = match &body {
                    Some(b) => {
                        let b_node: &web_sys::Node = b.unchecked_ref();
                        web_sys::Node::is_same_node(a_node, Some(b_node))
                    }
                    None => false,
                };
                let is_main = match &main {
                    Some(m) => {
                        let m_node: &web_sys::Node = m.unchecked_ref();
                        web_sys::Node::is_same_node(a_node, Some(m_node))
                    }
                    None => false,
                };
                let in_main = match &main {
                    Some(m) => {
                        let m_node: &web_sys::Node = m.unchecked_ref();
                        web_sys::Node::contains(m_node, Some(a_node))
                    }
                    None => false,
                };
                is_body || is_main || !in_main
            }
        };
        if !should {
            return;
        }
        dom::scroll_to_top();
        if let Some(h1) = dom::query("#main h1") {
            if let Some(h) = h1.dyn_ref::<web_sys::HtmlElement>() {
                h.set_tab_index(-1);
                dom::focus_el(h, true);
            }
        }
    });
}

/// Beim Wechsel zwischen Tabs desselben Vaults bleibt der Editor erhalten.
fn vault_keeps_editor(next_hash: &str) -> bool {
    match parse_vault(next_hash) {
        Some((space, sub)) => {
            pages::vault::is_active(&space) && pages::vault::keeps_editor(&space, &sub)
        }
        None => false,
    }
}

/// Aktiven Navigationsnamen (app.rs bindet `aria-current` daran).
pub fn active_nav() -> Signal<String> {
    ACTIVE_NAV.with(|cell| {
        let mut b = cell.borrow_mut();
        b.get_or_insert_with(|| lumen::signal(String::new())).clone()
    })
}

/// Aktiven Navigationspunkt setzen ("overview", "vaults", …, "" = keiner).
pub fn set_nav(name: &str) {
    active_nav().set(name.to_string());
}
