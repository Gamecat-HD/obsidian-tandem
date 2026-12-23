//! Helfer für DOM-Events: lesen `key`, `modifiers`, Dateien, Ziel und
//! Koordinaten aus einem rohen `web_sys::Event`, wie man es über
//! `lumivy::Event::raw()` im Handler bekommt.
use wasm_bindgen::JsCast;
use web_sys::{
    DragEvent, Element, Event, HtmlInputElement, KeyboardEvent, MouseEvent, PointerEvent,
};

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
