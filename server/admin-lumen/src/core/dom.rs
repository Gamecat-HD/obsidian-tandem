//! Direkter DOM-Zugriff. Nur für Fokus, Auswahl, Scrollen, Messen, Titel,
//! Hash/History, Timer und Listener — Inhalte baut Lumen.
use web_sys::{Document, Element, Event, EventTarget, HtmlElement, Window};

pub fn window() -> Window {
    todo!()
}
pub fn document() -> Document {
    todo!()
}
pub fn by_id(id: &str) -> Option<HtmlElement> {
    todo!()
}
pub fn query(sel: &str) -> Option<Element> {
    todo!()
}
pub fn query_all(sel: &str) -> Vec<Element> {
    todo!()
}
/// Eindeutige Kennung wie `nextId` im JS: `"{prefix}-{n}"` mit globalem Zähler.
pub fn uid(prefix: &str) -> String {
    todo!()
}
/// Element mit `id` fokussieren (`preventScroll: true`); `false`, wenn es fehlt.
pub fn focus(id: &str) -> bool {
    todo!()
}
/// Element fokussieren; `prevent_scroll` wie `focus({preventScroll})`.
pub fn focus_el(el: &HtmlElement, prevent_scroll: bool) {
    todo!()
}
pub fn active_element() -> Option<Element> {
    todo!()
}
/// `document.title = "{title} – Tandem Admin"`.
pub fn set_title(title: &str) {
    todo!()
}
pub fn scroll_to_top() {
    todo!()
}
/// `location.hash` (mit `#`).
pub fn location_hash() -> String {
    todo!()
}
/// `location.hash = hash` (löst `hashchange` aus).
pub fn set_hash(hash: &str) {
    todo!()
}
/// `history.replaceState(null, "", pathname + search + hash)` ohne Event.
pub fn replace_hash(hash: &str) {
    todo!()
}
/// Nach der laufenden synchronen Arbeit ausführen (`queueMicrotask`).
/// Läuft außerhalb jedes Lumen-Effekts, Signal-Lesungen werden dort nicht verfolgt.
pub fn defer(f: impl FnOnce() + 'static) {
    todo!()
}
/// `requestAnimationFrame`.
pub fn next_frame(f: impl FnOnce() + 'static) {
    todo!()
}
/// `Date.now()` in Millisekunden.
pub fn now_ms() -> f64 {
    todo!()
}
/// `(innerWidth, innerHeight)`.
pub fn viewport() -> (f64, f64) {
    todo!()
}

/// Laufender Timeout; `Drop` bricht ihn ab, `forget` lässt ihn laufen.
pub struct Timer {
    pub(crate) id: i32,
    pub(crate) cb: Option<wasm_bindgen::closure::Closure<dyn FnMut()>>,
}
impl Timer {
    pub fn forget(mut self) {
        todo!()
    }
}
impl Drop for Timer {
    fn drop(&mut self) {}
}
pub fn set_timeout(ms: u32, f: impl FnOnce() + 'static) -> Timer {
    todo!()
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
        todo!()
    }
}
impl Drop for Listener {
    fn drop(&mut self) {}
}
pub fn listen(target: &EventTarget, event: &str, capture: bool, f: impl FnMut(Event) + 'static) -> Listener {
    todo!()
}
