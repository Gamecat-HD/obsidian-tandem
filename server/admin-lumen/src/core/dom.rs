//! Direkter DOM-Zugriff. Nur für Fokus, Auswahl, Scrollen, Messen, Titel,
//! Hash/History, Timer und Listener — Inhalte baut Lumen.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Element, Event, EventTarget, FocusOptions, HtmlElement, Window};

pub fn window() -> Window {
    match web_sys::window() {
        Some(w) => w,
        None => panic!("kein window"),
    }
}
pub fn document() -> Document {
    match window().document() {
        Some(d) => d,
        None => panic!("kein document"),
    }
}
pub fn by_id(id: &str) -> Option<HtmlElement> {
    document()
        .get_element_by_id(id)
        .and_then(|e| e.dyn_into::<HtmlElement>().ok())
}
pub fn query(sel: &str) -> Option<Element> {
    document().query_selector(sel).ok().flatten()
}
pub fn query_all(sel: &str) -> Vec<Element> {
    let list = match document().query_selector_all(sel) {
        Ok(l) => l,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for i in 0..list.length() {
        if let Some(node) = list.item(i) {
            if let Ok(el) = node.dyn_into::<Element>() {
                out.push(el);
            }
        }
    }
    out
}
/// Eindeutige Kennung wie `nextId` im JS: `"{prefix}-{n}"` mit globalem Zähler.
pub fn uid(prefix: &str) -> String {
    thread_local! {
        static UID: Cell<u32> = const { Cell::new(0) };
    }
    UID.with(|c| {
        let n = c.get().wrapping_add(1);
        c.set(n);
        format!("{prefix}-{n}")
    })
}
/// Element mit `id` fokussieren (`preventScroll: true`); `false`, wenn es fehlt.
pub fn focus(id: &str) -> bool {
    match by_id(id) {
        Some(el) => {
            focus_el(&el, true);
            true
        }
        None => false,
    }
}
/// Element fokussieren; `prevent_scroll` wie `focus({preventScroll})`.
pub fn focus_el(el: &HtmlElement, prevent_scroll: bool) {
    let opts = FocusOptions::new();
    opts.set_prevent_scroll(prevent_scroll);
    let _ = el.focus_with_options(&opts);
}
pub fn active_element() -> Option<Element> {
    document().active_element()
}
/// `document.title = "{title} – Tandem Admin"`.
pub fn set_title(title: &str) {
    document().set_title(&format!("{title} – Tandem Admin"));
}
pub fn scroll_to_top() {
    window().scroll_to_with_x_and_y(0.0, 0.0);
}
/// `location.hash` (mit `#`).
pub fn location_hash() -> String {
    window().location().hash().unwrap_or_default()
}
/// `location.hash = hash` (löst `hashchange` aus).
pub fn set_hash(hash: &str) {
    let _ = window().location().set_hash(hash);
}
/// `history.replaceState(null, "", pathname + search + hash)` ohne Event.
pub fn replace_hash(hash: &str) {
    let w = window();
    let loc = w.location();
    let pathname = loc.pathname().unwrap_or_default();
    let search = loc.search().unwrap_or_default();
    let url = format!("{pathname}{search}{hash}");
    if let Ok(hist) = w.history() {
        let _ = hist.replace_state_with_url(&JsValue::NULL, "", Some(&url));
    }
}
/// Nach der laufenden synchronen Arbeit ausführen (`queueMicrotask`).
/// Läuft außerhalb jedes Lumen-Effekts, Signal-Lesungen werden dort nicht verfolgt.
pub fn defer(f: impl FnOnce() + 'static) {
    let cb = Closure::once_into_js(move || f());
    let w: JsValue = window().into();
    if let Ok(qm) = js_sys::Reflect::get(&w, &JsValue::from_str("queueMicrotask")) {
        if let Ok(qm) = qm.dyn_into::<js_sys::Function>() {
            let res: Result<JsValue, JsValue> = qm.call1(&JsValue::UNDEFINED, &cb);
            if res.is_ok() {
                return;
            }
        }
    }
    // Rückfall ohne queueMicrotask: Promise.resolve().then(cb).
    let Ok(func) = cb.dyn_into::<js_sys::Function>() else { return; };
    let p = js_sys::Promise::resolve(&JsValue::UNDEFINED);
    if let Ok(then) = js_sys::Reflect::get(&p, &JsValue::from_str("then")) {
        if let Ok(then) = then.dyn_into::<js_sys::Function>() {
            let res: Result<JsValue, JsValue> = then.call1(&p, &func);
            let _ = res;
        }
    }
}
/// `requestAnimationFrame`.
pub fn next_frame(f: impl FnOnce() + 'static) {
    let cb = Closure::once_into_js(move || f());
    if let Ok(func) = cb.dyn_into::<js_sys::Function>() {
        let _ = window().request_animation_frame(&func);
    }
}
/// `Date.now()` in Millisekunden.
pub fn now_ms() -> f64 {
    js_sys::Date::now()
}
/// `(innerWidth, innerHeight)`.
pub fn viewport() -> (f64, f64) {
    let w = window();
    let width = w
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let height = w
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    (width, height)
}

/// Laufender Timeout; `Drop` bricht ihn ab, `forget` lässt ihn laufen.
pub struct Timer {
    pub(crate) id: i32,
    pub(crate) cb: Option<wasm_bindgen::closure::Closure<dyn FnMut()>>,
}
impl Timer {
    pub fn forget(mut self) {
        if let Some(cb) = self.cb.take() {
            cb.forget();
        }
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        if self.cb.is_some() {
            if let Some(w) = web_sys::window() {
                w.clear_timeout_with_handle(self.id);
            }
        }
    }
}
pub fn set_timeout(ms: u32, f: impl FnOnce() + 'static) -> Timer {
    let slot = Rc::new(RefCell::new(Some(f)));
    let cb = Closure::wrap(Box::new(move || {
        let f = slot.borrow_mut().take();
        if let Some(f) = f {
            f();
        }
    }) as Box<dyn FnMut()>);
    let timeout = i32::try_from(ms).unwrap_or(i32::MAX);
    match window().set_timeout_with_callback_and_timeout_and_arguments_0(
        cb.as_ref().unchecked_ref::<js_sys::Function>(),
        timeout,
    ) {
        Ok(id) => Timer { id, cb: Some(cb) },
        Err(_) => Timer { id: 0, cb: None },
    }
}

/// Registrierter DOM-Listener; `Drop` entfernt ihn, `forget` behält ihn für immer.
pub struct Listener {
    pub(crate) target: EventTarget,
    pub(crate) event: String,
    pub(crate) capture: bool,
    pub(crate) cb: Option<wasm_bindgen::closure::Closure<dyn FnMut(Event)>>,
}
impl Listener {
    pub fn forget(mut self) {
        if let Some(cb) = self.cb.take() {
            cb.forget();
        }
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        if let Some(cb) = self.cb.take() {
            let func: &js_sys::Function = cb.as_ref().unchecked_ref();
            let _ = self.target.remove_event_listener_with_callback_and_bool(
                &self.event,
                func,
                self.capture,
            );
        }
    }
}
pub fn listen(target: &EventTarget, event: &str, capture: bool, f: impl FnMut(Event) + 'static) -> Listener {
    let cb = Closure::wrap(Box::new(f) as Box<dyn FnMut(Event)>);
    let _ = target.add_event_listener_with_callback_and_bool(
        event,
        cb.as_ref().unchecked_ref::<js_sys::Function>(),
        capture,
    );
    Listener {
        target: target.clone(),
        event: event.to_string(),
        capture,
        cb: Some(cb),
    }
}
