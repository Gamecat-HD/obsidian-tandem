//! Port von `showMenu`/`menuButton`/`closeMenu` (app.js 1006-1060):
//! schwebendes Menü an einem Anker oder an Koordinaten, Pfeiltasten,
//! Home/End, Esc (Fokus zurück zum Anker), Tab und Klick außerhalb schließen.
use crate::core::dom::{self, Listener, Timer};
use crate::core::events;
use crate::core::region::Region;
use crate::ui::btn::BtnOpts;
use lumivy::{el, view, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement};

#[derive(Clone)]
pub enum MenuItem {
    Item {
        label: String,
        danger: bool,
        disabled: bool,
        title: Option<String>,
        on: Rc<dyn Fn()>,
    },
    Sep,
}
impl MenuItem {
    pub fn new(label: &str, on: impl Fn() + 'static) -> Self {
        MenuItem::Item {
            label: label.to_string(),
            danger: false,
            disabled: false,
            title: None,
            on: Rc::new(on),
        }
    }
    pub fn danger(self) -> Self {
        let mut this = self;
        if let MenuItem::Item { danger, .. } = &mut this {
            *danger = true;
        }
        this
    }
    pub fn disabled(self, d: bool) -> Self {
        let mut this = self;
        if let MenuItem::Item { disabled, .. } = &mut this {
            *disabled = d;
        }
        this
    }
    pub fn title(self, t: &str) -> Self {
        let mut this = self;
        if let MenuItem::Item { title, .. } = &mut this {
            *title = Some(t.to_string());
        }
        this
    }
    pub fn sep() -> Self {
        MenuItem::Sep
    }
}

#[derive(Clone)]
pub struct MenuBtnOpts {
    /// Standard true (`sm`).
    pub small: bool,
    pub title: Option<String>,
    /// Knopftext, Standard "…".
    pub text: Option<String>,
}
impl Default for MenuBtnOpts {
    fn default() -> Self {
        Self {
            small: true,
            title: None,
            text: None,
        }
    }
}

/// Offenes Menü (JS `activeMenu`): Anker, Menü-Element, laufende
/// Listener/Timer. Der Timer hält die Registrierung per `set_timeout(0)`
/// und wird beim Schließen verworfen (bricht den Timeout ab).
struct Active {
    seq: u64,
    anchor: Element,
    menu: HtmlElement,
    listeners: Vec<Listener>,
    timer: Option<Timer>,
}

thread_local! {
    /// Host-Region für das Menü; wird einmal in der Shell eingehängt.
    static HOST: RefCell<Option<Region>> = RefCell::new(None);
    /// Aktuell offenes Menü, wenn überhaupt (`activeMenu` im JS).
    static ACTIVE: RefCell<Option<Active>> = RefCell::new(None);
    /// Laufnummer, damit verspätete Timer nur zum eigenen Menü registrieren.
    static NEXT_SEQ: Cell<u64> = Cell::new(1);
}

/// Host-Region holen oder erzeugen (die Shell hängt `host()` einmal ein).
fn host_region() -> Region {
    HOST.with(|h| {
        let mut slot = h.borrow_mut();
        match &*slot {
            Some(r) => r.clone(),
            None => {
                let r = Region::new();
                *slot = Some(r.clone());
                r
            }
        }
    })
}

/// Host leeren, ohne eine Region zu erzeugen, falls es noch keine gibt.
fn clear_host() {
    let region = HOST.with(|h| h.borrow().clone());
    if let Some(r) = region {
        r.clear();
    }
}

/// Schnappschuss des offenen Menüs: `(seq, anchor, menu)`.
fn active_snapshot() -> Option<(u64, Element, HtmlElement)> {
    ACTIVE.with(|a| {
        a.borrow()
            .as_ref()
            .map(|act| (act.seq, act.anchor.clone(), act.menu.clone()))
    })
}

/// Aktive Knöpfe des Menüs (`button:not([disabled])` wie im JS).
fn menu_buttons(menu: &HtmlElement) -> Vec<HtmlElement> {
    let Ok(list) = menu.query_selector_all("button:not([disabled])") else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.length() as usize);
    for i in 0..list.length() {
        if let Some(node) = list.item(i) {
            if let Ok(el) = node.dyn_into::<HtmlElement>() {
                out.push(el);
            }
        }
    }
    out
}

/// `onMenuOutside`: Klick außerhalb des Menüs schließt es.
fn on_outside(ev: &Event, menu: &HtmlElement) {
    let inside = match events::target_el(ev) {
        Some(el) => {
            let node: web_sys::Node = el.into();
            menu.contains(Some(&node))
        }
        None => false,
    };
    if !inside {
        close_menu();
    }
}

/// Pfeil-/Home-/End-Navigation wie `onMenuKey` im JS.
fn focus_nav(menu: &HtmlElement, ev: &Event, nav: Nav) {
    let btns = menu_buttons(menu);
    if btns.is_empty() {
        return;
    }
    ev.prevent_default();
    let len = btns.len() as i64;
    let cur = active_index(&btns);
    let idx = match nav {
        Nav::Down => (cur + 1).rem_euclid(len),
        Nav::Up => (cur - 1).rem_euclid(len),
        Nav::Home => 0,
        Nav::End => len - 1,
    };
    dom::focus_el(&btns[idx as usize], false);
}

#[derive(Clone, Copy)]
enum Nav {
    Down,
    Up,
    Home,
    End,
}

/// Index des fokussierten Knopfes in `btns`, sonst -1 (wie JS `indexOf`).
fn active_index(btns: &[HtmlElement]) -> i64 {
    let Some(active) = dom::active_element() else {
        return -1;
    };
    let active_node: web_sys::Node = active.into();
    for (i, b) in btns.iter().enumerate() {
        if b.is_same_node(Some(&active_node)) {
            return i as i64;
        }
    }
    -1
}

/// `onMenuKey` wie im JS (Esc/Tab/Pfeile/Home/End).
fn on_menu_key(ev: &Event) {
    let Some((_, anchor, menu)) = active_snapshot() else {
        return;
    };
    match events::key(ev).as_str() {
        "Escape" => {
            ev.prevent_default();
            // Capture am Dokument: stoppt Ziel- und Vorfahren-Handler; zusätzlich
            // andere Listener am selben Ziel (Dokument) unterbinden.
            ev.stop_immediate_propagation();
            close_menu();
            if let Some(html) = anchor.dyn_ref::<HtmlElement>() {
                dom::focus_el(html, false);
            }
        }
        "ArrowDown" => focus_nav(&menu, ev, Nav::Down),
        "ArrowUp" => focus_nav(&menu, ev, Nav::Up),
        "Home" => focus_nav(&menu, ev, Nav::Home),
        "End" => focus_nav(&menu, ev, Nav::End),
        "Tab" => close_menu(),
        _ => {}
    }
}

/// Capture-Listener nach `set_timeout(0)` registrieren und im offenen
/// Menü halten; nur, wenn dieses Menü noch das offene ist.
fn register_listeners(seq: u64) {
    let is_current = matches!(active_snapshot(), Some((s, _, _)) if s == seq);
    if !is_current {
        return;
    }
    let doc = dom::document();
    let outside = dom::listen(&doc, "pointerdown", true, move |ev| {
        let Some((s, _, menu)) = active_snapshot() else {
            return;
        };
        if s == seq {
            on_outside(&ev, &menu);
        }
    });
    let keys = dom::listen(&doc, "keydown", true, move |ev| {
        let Some((s, _, _)) = active_snapshot() else {
            return;
        };
        if s == seq {
            on_menu_key(&ev);
        }
    });
    ACTIVE.with(|a| {
        let mut slot = a.borrow_mut();
        if let Some(act) = slot.as_mut() {
            if act.seq == seq {
                act.listeners.push(outside);
                act.listeners.push(keys);
            }
        }
    });
}

/// "…"-Knopf; `items` wird bei jedem Öffnen neu erzeugt.
pub fn menu_button(
    label: &str,
    items: impl Fn() -> Vec<MenuItem> + 'static,
    opts: MenuBtnOpts,
) -> View {
    // Wie im JS (`opts.title || label`, `opts.text || "…"`): leer = Standard.
    let text = opts
        .text
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "…".to_string());
    let title = opts
        .title
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| label.to_string());
    let btn = crate::ui::btn::Btn::new(&text);
    let btn_id = btn.id.clone();
    btn.view_opts(
        crate::ui::btn::Kind::Tonal,
        BtnOpts {
            small: opts.small,
            icon: true,
            class: Some("more-btn".to_string()),
            title: Some(title),
            aria_label: Some(label.to_string()),
            attrs: vec![
                ("aria-haspopup".to_string(), "menu".to_string()),
                ("aria-expanded".to_string(), "false".to_string()),
            ],
            ..BtnOpts::default()
        },
        move || {
            if let Some(anchor) = dom::by_id(&btn_id) {
                let anchor: Element = anchor.into();
                show_menu(&anchor, items(), None);
            }
        },
    )
}
/// Menü an `anchor` (oder an `at` = (x, y) im Viewport) öffnen.
pub fn show_menu(anchor: &web_sys::Element, items: Vec<MenuItem>, at: Option<(f64, f64)>) {
    close_menu();

    let mut children: Vec<View> = Vec::with_capacity(items.len());
    for it in items {
        match it {
            MenuItem::Sep => children.push(view! { <hr /> }),
            MenuItem::Item {
                label,
                danger,
                disabled,
                title,
                on,
            } => {
                let mut b = el("button").attr("type", "button").attr("role", "menuitem");
                if danger {
                    b = b.class("danger");
                }
                if disabled {
                    b = b.attr("disabled", "");
                }
                if let Some(t) = title.filter(|t| !t.is_empty()) {
                    b = b.attr("title", t);
                }
                b = b.on_click(move || {
                    close_menu();
                    on();
                });
                children.push(b.child(label).build());
            }
        }
    }
    let view = view! { <div class="menu" role="menu">{children}</div> };
    host_region().set(move || view);

    // Menü-Element im DOM suchen, Größe messen und wie im JS platzieren.
    let Some(menu_el) = dom::query(".menu").and_then(|e| e.dyn_into::<HtmlElement>().ok()) else {
        // Host nicht in der Shell eingehängt oder DOM noch nicht aktualisiert:
        // kein aktives Menü setzen und den Host leeren.
        clear_host();
        return;
    };
    let (r_left, r_top, r_right, r_bottom) = match at {
        Some((x, y)) => (x, y, x, y),
        None => {
            let r = anchor.get_bounding_client_rect();
            (r.left(), r.top(), r.right(), r.bottom())
        }
    };
    let (vw, vh) = dom::viewport();
    let mw = menu_el.offset_width() as f64;
    let mh = menu_el.offset_height() as f64;
    let mut left = r_left;
    let mut top = r_bottom + 2.0;
    if left + mw > vw - 8.0 {
        left = (r_right.min(vw) - mw).max(8.0);
    }
    if top + mh > vh - 8.0 {
        top = (r_top - mh - 2.0).max(8.0);
    }
    let _ = menu_el.set_attribute("style", &format!("left:{left}px;top:{top}px"));
    let _ = anchor.set_attribute("aria-expanded", "true");

    let seq = NEXT_SEQ.with(|n| {
        let s = n.get();
        n.set(s.wrapping_add(1));
        s
    });
    ACTIVE.with(|a| {
        *a.borrow_mut() = Some(Active {
            seq,
            anchor: anchor.clone(),
            menu: menu_el.clone(),
            listeners: Vec::new(),
            timer: None,
        });
    });

    if let Some(first) = menu_buttons(&menu_el).into_iter().next() {
        dom::focus_el(&first, false);
    }

    let timer = dom::set_timeout(0, move || register_listeners(seq));
    ACTIVE.with(|a| {
        let mut slot = a.borrow_mut();
        if let Some(act) = slot.as_mut() {
            if act.seq == seq {
                act.timer = Some(timer);
            }
        }
    });
}
pub fn close_menu() {
    let active = ACTIVE.with(|a| a.borrow_mut().take());
    let Some(active) = active else {
        return;
    };
    let _ = active.anchor.set_attribute("aria-expanded", "false");
    clear_host();
    // Listener und Timer fallen mit `active` weg (Drop entfernt/bricht ab).
    // Erst per Microtask droppen: Ein gerade laufender eigener Listener
    // (Escape/Außenklick) darf seinen Closure-Kontext nicht selbst freigeben.
    // Bis dahin sind die Handler über die Seq-Nummer abgesichert.
    dom::defer(move || drop(active));
}
/// Container für das Menü; einmal in der Shell.
pub fn host() -> View {
    host_region().view()
}
