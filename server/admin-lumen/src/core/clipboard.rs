//! Port von `copyText` ohne Knopf-Rückmeldung (die macht `ui::btn`).
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Document, Element, HtmlElement, HtmlTextAreaElement};

/// In die Zwischenablage kopieren; Rückfall über temporäre Textarea + execCommand.
pub async fn copy_text(text: &str) -> bool {
    if write_clipboard(text).await {
        return true;
    }
    fallback_copy(text)
}

/// `navigator.clipboard.writeText(text)` und dessen Promise abwarten.
/// Über `Reflect`, damit fehlendes `navigator.clipboard` (z. B. http) nicht wirft.
async fn write_clipboard(text: &str) -> bool {
    let Some(win) = web_sys::window() else { return false; };
    let nav: JsValue = win.navigator().into();
    let Ok(clip) = js_sys::Reflect::get(&nav, &JsValue::from_str("clipboard")) else { return false; };
    if clip.is_undefined() || clip.is_null() {
        return false;
    }
    let Ok(write) = js_sys::Reflect::get(&clip, &JsValue::from_str("writeText")) else { return false; };
    let Ok(write) = write.dyn_into::<js_sys::Function>() else { return false; };
    let Ok(res) = write.call1(&clip, &JsValue::from_str(text)) else { return false; };
    let promise: js_sys::Promise = match res.dyn_into::<js_sys::Promise>() {
        Ok(p) => p,
        Err(v) => return v.as_bool().unwrap_or(false),
    };
    JsFuture::from(promise).await.is_ok()
}

fn document() -> Option<Document> {
    web_sys::window().and_then(|w| w.document())
}

/// Rückfall wie im JS: unsichtbare Textarea in offenen Dialog bzw. body hängen,
/// `select()`, `document.execCommand('copy')`, danach entfernen.
fn fallback_copy(text: &str) -> bool {
    let Some(doc) = document() else { return false; };
    let Ok(el) = doc.create_element("textarea") else { return false; };
    let Ok(ta) = el.dyn_into::<HtmlTextAreaElement>() else { return false; };
    let _ = ta.set_attribute("class", "input");
    let _ = ta.set_attribute("readonly", "");
    let _ = ta.set_attribute("aria-hidden", "true");
    let _ = ta.set_attribute("style", "position:fixed;top:0;left:0;opacity:0;pointer-events:none;");
    ta.set_value(text);

    let host = open_dialog(&doc).or_else(|| doc.body().map(|b| b.unchecked_into::<HtmlElement>()));
    let Some(host) = host else { return false; };
    if host.append_child(ta.as_ref() as &Element).is_err() {
        return false;
    }
    let _ = ta.select();
    let ok = exec_copy(&doc);
    let _ = ta.remove();
    ok
}

fn open_dialog(doc: &Document) -> Option<HtmlElement> {
    let el = doc.query_selector("dialog[open]").ok().flatten()?;
    el.dyn_into::<HtmlElement>().ok()
}

fn exec_copy(doc: &Document) -> bool {
    let doc: JsValue = doc.clone().into();
    let Ok(f) = js_sys::Reflect::get(&doc, &JsValue::from_str("execCommand")) else { return false; };
    let Ok(f) = f.dyn_into::<js_sys::Function>() else { return false; };
    match f.call1(&doc, &JsValue::from_str("copy")) {
        Ok(v) => v.as_bool().unwrap_or(false),
        Err(_) => false,
    }
}
