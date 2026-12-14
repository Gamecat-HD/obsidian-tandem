//! Delegierte Events für alles, was Lumens `ElementBuilder` nicht kennt
//! (Lumen hat nur onclick/oninput/onsubmit). `install()` setzt einmalig
//! Capture-Listener am Dokument; `.on(Ev, f)` speichert `f` in einer Tabelle
//! und hängt `data-ev-<name>="<id>"` ans Element. Beim Event wird vom Ziel
//! aufwärts jedes Element mit passendem Attribut bedient (bis `stopPropagation`).
//! Nicht blubbernde Events (toggle, close, cancel, pointerleave, scroll,
//! load, error, blur) bedienen nur das Ziel selbst; FocusIn/FocusOut
//! blubbern wie im DOM.
//! Handler werden über `region::on_cleanup` wieder entfernt.
//!
//! Wichtig: Die Listener laufen in der Capture-Phase am Dokument, also
//! VOR Lumens eigenen onclick/oninput-Handlern am Ziel. `preventDefault`
//! und `stopPropagation` (`cancel_bubble`) funktionieren trotzdem normal.
//! Pro Element und Eventname ist nur ein Handler wirksam (s. `On::on`).
use lumen::ElementBuilder;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{
    DragEvent, Element, Event, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement,
    KeyboardEvent, MouseEvent, PointerEvent,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ev {
    Click,
    Input,
    Change,
    KeyDown,
    FocusIn,
    FocusOut,
    Blur,
    DragEnter,
    DragOver,
    DragLeave,
    Drop,
    ContextMenu,
    Toggle,
    Close,
    Cancel,
    PointerDown,
    PointerMove,
    PointerLeave,
    Paste,
    Scroll,
    Load,
    Error,
}

const ALL: [Ev; 22] = [
    Ev::Click,
    Ev::Input,
    Ev::Change,
    Ev::KeyDown,
    Ev::FocusIn,
    Ev::FocusOut,
    Ev::Blur,
    Ev::DragEnter,
    Ev::DragOver,
    Ev::DragLeave,
    Ev::Drop,
    Ev::ContextMenu,
    Ev::Toggle,
    Ev::Close,
    Ev::Cancel,
    Ev::PointerDown,
    Ev::PointerMove,
    Ev::PointerLeave,
    Ev::Paste,
    Ev::Scroll,
    Ev::Load,
    Ev::Error,
];

impl Ev {
    /// DOM-Eventname, z. B. `"keydown"`.
    pub fn name(self) -> &'static str {
        match self {
            Ev::Click => "click",
            Ev::Input => "input",
            Ev::Change => "change",
            Ev::KeyDown => "keydown",
            Ev::FocusIn => "focusin",
            Ev::FocusOut => "focusout",
            Ev::Blur => "blur",
            Ev::DragEnter => "dragenter",
            Ev::DragOver => "dragover",
            Ev::DragLeave => "dragleave",
            Ev::Drop => "drop",
            Ev::ContextMenu => "contextmenu",
            Ev::Toggle => "toggle",
            Ev::Close => "close",
            Ev::Cancel => "cancel",
            Ev::PointerDown => "pointerdown",
            Ev::PointerMove => "pointermove",
            Ev::PointerLeave => "pointerleave",
            Ev::Paste => "paste",
            Ev::Scroll => "scroll",
            Ev::Load => "load",
            Ev::Error => "error",
        }
    }

    /// Blubbert das Event im DOM bis zu den Vorfahren? (FocusIn/Out ja,
    /// Blur nein.) Nicht blubbernde Events bedienen nur das Ziel selbst.
    fn bubbles(self) -> bool {
        !matches!(
            self,
            Ev::Toggle
                | Ev::Close
                | Ev::Cancel
                | Ev::PointerLeave
                | Ev::Scroll
                | Ev::Load
                | Ev::Error
                | Ev::Blur
        )
    }
}

thread_local! {
    static HANDLERS: RefCell<HashMap<u64, Rc<dyn Fn(&Event)>>> =
        RefCell::new(HashMap::new());
    static NEXT_ID: RefCell<u64> = RefCell::new(1);
    static INSTALLED: RefCell<bool> = RefCell::new(false);
}

fn register(f: impl Fn(&Event) + 'static) -> u64 {
    let id = NEXT_ID.with(|n| {
        let mut n = n.borrow_mut();
        let id = *n;
        *n += 1;
        id
    });
    HANDLERS.with(|h| {
        h.borrow_mut().insert(id, Rc::new(f));
    });
    id
}

fn remove(id: u64) {
    HANDLERS.with(|h| {
        h.borrow_mut().remove(&id);
    });
}

fn handler(id: u64) -> Option<Rc<dyn Fn(&Event)>> {
    HANDLERS.with(|h| h.borrow().get(&id).cloned())
}

/// Einmal beim Start aufrufen. Setzt für jedes `Ev` einen Capture-Listener
/// (`addEventListener(name, cb, true)`) ans Dokument, dauerhaft (`forget`).
/// Läuft unser Handler in der Capture-Phase am Dokument, läuft er vor
/// Lumens eigenen Handlern am Ziel; `preventDefault` wirkt normal.
pub fn install() {
    if INSTALLED.with(|i| *i.borrow()) {
        return;
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    INSTALLED.with(|i| *i.borrow_mut() = true);
    for ev in ALL {
        let cb: Closure<dyn FnMut(Event)> = Closure::wrap(Box::new(move |event: Event| {
            dispatch(ev, &event);
        }));
        let _ = document.add_event_listener_with_callback_and_bool(
            ev.name(),
            cb.as_ref().unchecked_ref(),
            true,
        );
        cb.forget();
    }
}

/// Handler am Element `el` (falls `data-ev-<name>` gesetzt) aufrufen.
/// `true`, wenn danach gestoppt werden soll (`cancel_bubble`).
fn serve(el: &Element, attr: &str, ev: &Event) -> bool {
    let Some(raw) = el.get_attribute(attr) else {
        return false;
    };
    let Some(id) = raw.trim().parse::<u64>().ok() else {
        return false;
    };
    // Handler klonen, Borrow freigeben, dann aufrufen: Handler dürfen
    // selbst neue registrieren oder entfernen.
    let Some(f) = handler(id) else {
        return false;
    };
    f(ev);
    ev.cancel_bubble()
}

fn dispatch(kind: Ev, ev: &Event) {
    let Some(target) = target_el(ev) else {
        return;
    };
    let attr = format!("data-ev-{}", kind.name());
    if !kind.bubbles() {
        serve(&target, &attr, ev);
        return;
    }
    // Kette vorher einsammeln (vom Ziel aufwärts bis inkl. `documentElement`):
    // ein Handler kann den Baum umbauen, der Eventweg bleibt wie beim Eintreffen.
    let mut chain: Vec<Element> = Vec::new();
    let mut cur: Option<Element> = Some(target);
    while let Some(el) = cur {
        cur = el.parent_element();
        chain.push(el);
    }
    for el in &chain {
        if serve(el, &attr, ev) {
            break;
        }
    }
}

pub trait On {
    /// Handler für `ev` an dieses Element hängen.
    ///
    /// Nur ein Handler pro Element und Eventname ist wirksam: das Attribut
    /// `data-ev-<name>` kann nur eine ID tragen (eine Leerzeichen-Liste ist
    /// nicht möglich, weil Lumen doppelte Attribute nicht zusammenführt —
    /// beim Rendern überschreibt das spätere Attribut das frühere). Wer
    /// für dasselbe Event am selben Builder zweimal `.on(..)` aufruft,
    /// bekommt daher nur den letzten wirksamen Handler; der erste bleibt
    /// bis zu seinem Cleanup registriert, wird aber nie gefunden.
    fn on(self, ev: Ev, f: impl Fn(&Event) + 'static) -> Self;
}
impl On for ElementBuilder {
    fn on(self, ev: Ev, f: impl Fn(&Event) + 'static) -> Self {
        let id = register(f);
        crate::core::region::on_cleanup(move || remove(id));
        self.attr(&format!("data-ev-{}", ev.name()), id.to_string())
    }
}

fn as_keyboard(ev: &Event) -> Option<KeyboardEvent> {
    ev.clone().dyn_into::<KeyboardEvent>().ok()
}

fn as_mouse(ev: &Event) -> Option<MouseEvent> {
    if let Ok(m) = ev.clone().dyn_into::<MouseEvent>() {
        return Some(m);
    }
    // PointerEvent erbt von MouseEvent; Fallback, falls `dyn_into` es
    // anders handhabt.
    let p: PointerEvent = ev.clone().dyn_into().ok()?;
    Some(p.unchecked_into())
}

/// `KeyboardEvent.key` (leer bei anderen Events).
pub fn key(ev: &Event) -> String {
    as_keyboard(ev).map(|k| k.key()).unwrap_or_default()
}
/// Strg/Meta/Alt/Shift gedrückt? `(ctrl, meta, alt, shift)`.
pub fn modifiers(ev: &Event) -> (bool, bool, bool, bool) {
    if let Some(k) = as_keyboard(ev) {
        return (k.ctrl_key(), k.meta_key(), k.alt_key(), k.shift_key());
    }
    if let Some(m) = as_mouse(ev) {
        return (m.ctrl_key(), m.meta_key(), m.alt_key(), m.shift_key());
    }
    (false, false, false, false)
}
/// `isComposing` bei Tastatur-Events.
pub fn is_composing(ev: &Event) -> bool {
    as_keyboard(ev).map(|k| k.is_composing()).unwrap_or(false)
}
/// Wert des Ziels (input, textarea, select), sonst leer.
pub fn target_value(ev: &Event) -> String {
    let Some(target) = ev.target() else {
        return String::new();
    };
    if let Ok(input) = target.clone().dyn_into::<HtmlInputElement>() {
        return input.value();
    }
    if let Ok(area) = target.clone().dyn_into::<HtmlTextAreaElement>() {
        return area.value();
    }
    if let Ok(select) = target.clone().dyn_into::<HtmlSelectElement>() {
        return select.value();
    }
    String::new()
}
/// `checked` eines Checkbox-/Radio-Ziels.
pub fn target_checked(ev: &Event) -> bool {
    let Some(target) = ev.target() else {
        return false;
    };
    target
        .dyn_into::<HtmlInputElement>()
        .map(|input| input.checked())
        .unwrap_or(false)
}
/// Ziel als Element.
pub fn target_el(ev: &Event) -> Option<Element> {
    ev.target()?.dyn_into::<Element>().ok()
}
/// `(clientX, clientY)` bei Maus-/Pointer-Events.
pub fn client_xy(ev: &Event) -> (f64, f64) {
    as_mouse(ev)
        .map(|m| (m.client_x() as f64, m.client_y() as f64))
        .unwrap_or((0.0, 0.0))
}

fn file_list(list: Option<web_sys::FileList>) -> Vec<web_sys::File> {
    let Some(list) = list else {
        return Vec::new();
    };
    let len = list.length();
    let mut out = Vec::with_capacity(len as usize);
    for i in 0..len {
        if let Some(file) = list.item(i) {
            out.push(file);
        }
    }
    out
}

/// Dateien aus `drop`/`change` (`dataTransfer.files` bzw. `input.files`).
pub fn files(ev: &Event) -> Vec<web_sys::File> {
    if let Ok(drag) = ev.clone().dyn_into::<DragEvent>() {
        if let Some(dt) = drag.data_transfer() {
            return file_list(dt.files());
        }
        return Vec::new();
    }
    let Some(target) = ev.target() else {
        return Vec::new();
    };
    if let Ok(input) = target.dyn_into::<HtmlInputElement>() {
        return file_list(input.files());
    }
    Vec::new()
}
/// Enthält `dataTransfer.types` den Eintrag `"Files"`?
pub fn has_files(ev: &Event) -> bool {
    let Ok(drag) = ev.clone().dyn_into::<DragEvent>() else {
        return false;
    };
    let Some(dt) = drag.data_transfer() else {
        return false;
    };
    // `types` ist ein JS-Array (`js_sys::Array`).
    let types: js_sys::Array = dt.types();
    for i in 0..types.length() {
        if types.get(i).as_string().as_deref() == Some("Files") {
            return true;
        }
    }
    false
}
