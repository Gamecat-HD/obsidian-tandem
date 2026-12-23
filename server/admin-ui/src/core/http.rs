//! Port von `api()`, `ApiError`, `enc/dec`, `downloadUrl` (app.js 293-363).
//! Schreibende Anfragen tragen `X-Tandem-Admin: 1` (CSRF). 401 öffnet die
//! Anmeldung (`auth::overlay::require_login("expired")`) und wiederholt einmal.
//! Fehler zeigen einen Toast, außer `quiet` oder Status in `expect`.
use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{json, Value};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Headers, HtmlAnchorElement, ProgressEvent, Request, RequestCredentials, RequestInit, Response,
    XmlHttpRequest,
};

use crate::auth::overlay::require_login;
use crate::ui::toast::{toast, ToastKind};

pub const API: &str = "/admin/api/";

#[derive(Clone, Debug)]
pub struct ApiError {
    /// 0 = keine Verbindung.
    pub status: u16,
    /// `data.error` oder "Fehler {status}" bzw. "Keine Verbindung zum Server".
    pub message: String,
    /// Antwort-JSON (oder `{}`).
    pub data: Value,
}
impl ApiError {
    /// 409 mit "Ende-zu-Ende" in der Meldung (isE2eeErr).
    pub fn is_e2ee(&self) -> bool {
        self.status == 409 && self.message.contains("Ende-zu-Ende")
    }
    /// Bestätigungsdialog abgebrochen (der Toast dazu ist schon gezeigt).
    pub fn is_reauth_cancelled(&self) -> bool {
        self.data.get("code").and_then(|v| v.as_str()) == Some(crate::auth::reauth::REAUTH_CANCELLED)
    }
}

/// 403 mit `code: "reauth_required"`: die Aktion braucht eine frische Bestätigung.
fn is_reauth_required(status: u16, data: &Value) -> bool {
    status == 403 && data.get("code").and_then(|v| v.as_str()) == Some(crate::auth::reauth::REAUTH_REQUIRED)
}

/// Fehler nach abgebrochenem Bestätigungsdialog; zeigt immer einen Toast.
fn reauth_cancelled() -> ApiError {
    let msg = crate::auth::reauth::CANCELLED_MSG;
    toast(msg, ToastKind::Info);
    ApiError {
        status: 403,
        message: msg.to_string(),
        data: json!({ "error": msg, "code": crate::auth::reauth::REAUTH_CANCELLED }),
    }
}
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }
}

#[derive(Clone, Default)]
pub struct Opts {
    pub method: Method,
    /// JSON-Body (bei schreibenden Methoden; fehlt er, wird `{}` gesendet).
    pub body: Option<Value>,
    /// Roh-Body statt JSON (z. B. Blob/Uint8Array/String als JsValue).
    pub raw: Option<wasm_bindgen::JsValue>,
    /// Content-Type für `raw` (Standard `application/octet-stream`).
    pub content_type: Option<String>,
    /// Kein Toast bei Fehlern.
    pub quiet: bool,
    /// Diese Status ohne Toast.
    pub expect: Vec<u16>,
    /// 401 nicht abfangen.
    pub no_auth: bool,
}

/// `fetch(API + path)`; Antwort als JSON (`Value::Null` bei 204/leer).
pub async fn api(path: &str, opts: Opts) -> Result<Value, ApiError> {
    let url = format!("{API}{path}");
    let method = opts.method.as_str();
    // Höchstens eine Anmeldung (401) und eine Bestätigung (403 reauth_required), dann je einmal wiederholen.
    let mut reauthed = false;
    let mut logins = 0u8;
    for _attempt in 0..3 {
        let headers = match Headers::new() {
            Ok(h) => h,
            Err(_) => return Err(connection_error(opts.quiet)),
        };
        let _ = headers.set("Accept", "application/json");
        let init = RequestInit::new();
        init.set_method(method);
        init.set_credentials(RequestCredentials::SameOrigin);
        if method != "GET" && method != "HEAD" {
            let _ = headers.set("X-Tandem-Admin", "1");
            if let Some(raw) = &opts.raw {
                let ct = opts
                    .content_type
                    .as_deref()
                    .unwrap_or("application/octet-stream");
                let _ = headers.set("Content-Type", ct);
                init.set_body(raw);
            } else {
                let _ = headers.set("Content-Type", "application/json");
                let body = opts.body.clone().unwrap_or_else(|| json!({}));
                let txt = serde_json::to_string(&body).unwrap_or_else(|_| "{}".to_string());
                init.set_body(&JsValue::from_str(&txt));
            }
        }
        init.set_headers_headers(&headers);
        let req = match Request::new_with_str_and_init(&url, &init) {
            Ok(r) => r,
            Err(_) => return Err(connection_error(opts.quiet)),
        };
        let promise = match web_sys::window() {
            Some(w) => w.fetch_with_request(&req),
            None => return Err(connection_error(opts.quiet)),
        };
        let resp_val = match JsFuture::from(promise).await {
            Ok(v) => v,
            Err(_) => return Err(connection_error(opts.quiet)),
        };
        let resp: Response = match resp_val.dyn_into() {
            Ok(r) => r,
            Err(_) => return Err(connection_error(opts.quiet)),
        };
        let status = resp.status();
        if status == 401 && !opts.no_auth {
            drop(resp);
            require_login("expired").await;
            logins += 1;
            if logins >= 2 {
                break;
            }
            continue;
        }
        let data = if status == 204 {
            Value::Null
        } else {
            let txt = match resp.text() {
                Ok(p) => match JsFuture::from(p).await {
                    Ok(v) => v.as_string().unwrap_or_default(),
                    Err(_) => return Err(connection_error(opts.quiet)),
                },
                Err(_) => return Err(connection_error(opts.quiet)),
            };
            parse_body(&txt)
        };
        if !opts.no_auth && !reauthed && is_reauth_required(status, &data) {
            reauthed = true;
            if crate::auth::reauth::confirm().await {
                continue;
            }
            return Err(reauth_cancelled());
        }
        if !(200..300).contains(&status) {
            let data = data_or_empty(data);
            let err = ApiError {
                status,
                message: error_message(status, &data),
                data,
            };
            if !opts.quiet && !opts.expect.contains(&status) {
                toast(&err.message, ToastKind::Error);
            }
            return Err(err);
        }
        return Ok(data);
    }
    Err(ApiError {
        status: 401,
        message: "Nicht angemeldet".to_string(),
        data: json!({ "error": "Nicht angemeldet" }),
    })
}

pub async fn get(path: &str) -> Result<Value, ApiError> {
    api(path, Opts::default()).await
}
/// GET ohne Toast.
pub async fn get_quiet(path: &str) -> Result<Value, ApiError> {
    api(
        path,
        Opts {
            quiet: true,
            ..Opts::default()
        },
    )
    .await
}
pub async fn post(path: &str, body: Value) -> Result<Value, ApiError> {
    api(
        path,
        Opts {
            method: Method::Post,
            body: Some(body),
            ..Opts::default()
        },
    )
    .await
}
pub async fn put(path: &str, body: Value) -> Result<Value, ApiError> {
    api(
        path,
        Opts {
            method: Method::Put,
            body: Some(body),
            ..Opts::default()
        },
    )
    .await
}
pub async fn delete(path: &str) -> Result<Value, ApiError> {
    api(
        path,
        Opts {
            method: Method::Delete,
            ..Opts::default()
        },
    )
    .await
}
/// `encodeURIComponent`.
pub fn enc(s: &str) -> String {
    String::from(js_sys::encode_uri_component(s))
}
/// `decodeURIComponent`, bei Fehler unverändert.
pub fn dec(s: &str) -> String {
    match js_sys::decode_uri_component(s) {
        Ok(v) => String::from(v),
        Err(_) => s.to_string(),
    }
}
/// Download über einen temporären `<a download>`; prüft vorher die Sitzung (`me`, quiet).
pub async fn download_url(url: &str, filename: &str) -> bool {
    download_checked("me", url, filename).await
}

/// Wie `download_url`, aber für Downloads, die eine frische Bestätigung brauchen (z. B. Sicherungen):
/// `GET reauth/check` zeigt bei Bedarf vorher den Bestätigungsdialog; Abbruch = kein Download.
pub async fn download_url_confirmed(url: &str, filename: &str) -> bool {
    download_checked("reauth/check", url, filename).await
}

async fn download_checked(check_path: &str, url: &str, filename: &str) -> bool {
    let check = Opts {
        quiet: true,
        ..Opts::default()
    };
    if api(check_path, check).await.is_err() {
        return false;
    }
    let doc = match web_sys::window().and_then(|w| w.document()) {
        Some(d) => d,
        None => return false,
    };
    let a: HtmlAnchorElement = match doc
        .create_element("a")
        .ok()
        .and_then(|e| e.dyn_into::<HtmlAnchorElement>().ok())
    {
        Some(a) => a,
        None => return false,
    };
    a.set_href(url);
    a.set_download(filename);
    if let Some(body) = doc.body() {
        let _ = body.append_child(&a);
    }
    a.click();
    let _ = a.remove();
    true
}
/// Griff zum Abbrechen eines laufenden Uploads (wie `xhr.abort()` in app.js).
#[derive(Clone)]
pub struct UploadAbort {
    slot: Rc<RefCell<Option<XmlHttpRequest>>>,
    cancelled: Rc<std::cell::Cell<bool>>,
}

impl UploadAbort {
    pub fn new() -> Self {
        UploadAbort {
            slot: Rc::new(RefCell::new(None)),
            cancelled: Rc::new(std::cell::Cell::new(false)),
        }
    }

    /// Bricht den laufenden XHR ab; idempotent, harmlos wenn schon fertig.
    pub fn abort(&self) {
        self.cancelled.set(true);
        let xhr = self.slot.borrow().clone();
        if let Some(x) = xhr {
            let _ = x.abort();
        }
    }
}

impl Default for UploadAbort {
    fn default() -> Self {
        Self::new()
    }
}

/// Upload per XMLHttpRequest mit Fortschritt `(geladen, gesamt)`; gleiche
/// Fehler-/401-Regeln wie `api`. `method` meist Put oder Post.
pub async fn upload(
    path: &str,
    method: Method,
    body: wasm_bindgen::JsValue,
    content_type: &str,
    on_progress: impl Fn(f64, f64) + 'static,
) -> Result<Value, ApiError> {
    upload_abortable(
        path,
        method,
        body,
        content_type,
        on_progress,
        UploadAbort::new(),
    )
    .await
}

/// Wie `upload`, aber über `abort` abbrechbar. Ein Abbruch liefert
/// `status: 0`, `message: "Abgebrochen"`, `data: {"error": "Abgebrochen", "aborted": true}`.
pub async fn upload_abortable(
    path: &str,
    method: Method,
    body: wasm_bindgen::JsValue,
    content_type: &str,
    on_progress: impl Fn(f64, f64) + 'static,
    abort: UploadAbort,
) -> Result<Value, ApiError> {
    let url = format!("{API}{path}");
    let method = method.as_str();
    let on_progress: Rc<dyn Fn(f64, f64)> = Rc::new(on_progress);
    for _attempt in 0..2 {
        let (status, data) = xhr_upload_once(
            &url,
            method,
            &body,
            content_type,
            on_progress.clone(),
            Some(&abort),
        )
        .await?;
        if status == 401 {
            require_login("expired").await;
            continue;
        }
        if !(200..300).contains(&status) {
            let data = data_or_empty(data);
            return Err(ApiError {
                status,
                message: error_message(status, &data),
                data,
            });
        }
        return Ok(data);
    }
    Err(ApiError {
        status: 401,
        message: "Nicht angemeldet".to_string(),
        data: json!({ "error": "Nicht angemeldet" }),
    })
}

/// `data || {}` wie im JS-Konstruktor von `ApiError`.
fn data_or_empty(data: Value) -> Value {
    let falsy = match &data {
        Value::Null => true,
        Value::Bool(false) => true,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        _ => false,
    };
    if falsy {
        json!({})
    } else {
        data
    }
}

fn error_message(status: u16, data: &Value) -> String {
    if let Some(s) = data.get("error").and_then(|v| v.as_str()) {
        if !s.is_empty() {
            return s.to_string();
        }
    }
    if status != 0 {
        format!("Fehler {status}")
    } else {
        "Keine Verbindung zum Server".to_string()
    }
}

fn connection_error(quiet: bool) -> ApiError {
    let err = ApiError {
        status: 0,
        message: "Keine Verbindung zum Server".to_string(),
        data: json!({}),
    };
    if !quiet {
        toast(&err.message, ToastKind::Error);
    }
    err
}

/// Antworttext wie in `api`/`xhrUpload` auswerten (leer -> Null, kein JSON -> `{error: ..}`).
fn parse_body(txt: &str) -> Value {
    if txt.is_empty() {
        return Value::Null;
    }
    match serde_json::from_str::<Value>(txt) {
        Ok(v) => v,
        Err(_) => {
            let cut: String = txt.chars().take(200).collect();
            json!({ "error": cut })
        }
    }
}

/// Ein XHR-Versuch; liefert `(status, data)` oder den jeweiligen Fehler.
async fn xhr_upload_once(
    url: &str,
    method: &str,
    body: &JsValue,
    content_type: &str,
    on_progress: Rc<dyn Fn(f64, f64)>,
    abort: Option<&UploadAbort>,
) -> Result<(u16, Value), ApiError> {
    let xhr = XmlHttpRequest::new().map_err(|_| connection_error(true))?;
    xhr.open(method, url)
        .map_err(|_| connection_error(true))?;
    if let Some(a) = abort {
        *a.slot.borrow_mut() = Some(xhr.clone());
    }
    let _ = xhr.set_request_header("X-Tandem-Admin", "1");
    let _ = xhr.set_request_header("Content-Type", content_type);
    let _ = xhr.set_request_header("Accept", "application/json");
    let upload = xhr.upload().map_err(|_| connection_error(true))?;

    // Fortschritts-Closure erst nach Abschluss freigeben.
    let prog_holder: Rc<RefCell<Option<Closure<dyn FnMut(ProgressEvent)>>>> =
        Rc::new(RefCell::new(None));
    let prog = Closure::<dyn FnMut(ProgressEvent)>::new(move |e: ProgressEvent| {
        if e.length_computable() {
            on_progress(e.loaded(), e.total());
        }
    });
    upload.set_onprogress(Some(prog.as_ref().unchecked_ref()));
    *prog_holder.borrow_mut() = Some(prog);

    let promise = {
        let x_load = xhr.clone();
        let up_load = upload.clone();
        let ph_load = prog_holder.clone();
        let mut exec = move |resolve: js_sys::Function, _reject: js_sys::Function| {
            // load
            let x = x_load.clone();
            let up = up_load.clone();
            let ph = ph_load.clone();
            let ab = abort.cloned();
            let resolve_load = resolve.clone();
            let onload = Closure::once_into_js(move || {
                let _ = up.set_onprogress(None);
                ph.borrow_mut().take();
                if let Some(a) = &ab {
                    a.slot.borrow_mut().take();
                }
                let status = x.status().unwrap_or(0);
                let txt = x.response_text().ok().flatten().unwrap_or_default();
                resolve_with(&resolve_load, &[0.into(), status.into(), txt.into()]);
            });
            x_load.set_onload(Some(onload.unchecked_ref()));

            // Netzwerkfehler
            let x_err = xhr.clone();
            let up_err = upload.clone();
            let ph_err = prog_holder.clone();
            let ab = abort.cloned();
            let resolve_err = resolve.clone();
            let onerror = Closure::once_into_js(move || {
                let _ = up_err.set_onprogress(None);
                ph_err.borrow_mut().take();
                if let Some(a) = &ab {
                    a.slot.borrow_mut().take();
                }
                let _ = x_err.status();
                resolve_with(&resolve_err, &[1.into()]);
            });
            xhr.set_onerror(Some(onerror.unchecked_ref()));

            // Abbruch
            let up_abort = upload.clone();
            let ph_abort = prog_holder.clone();
            let ab = abort.cloned();
            let resolve_abort = resolve.clone();
            let onabort = Closure::once_into_js(move || {
                let _ = up_abort.set_onprogress(None);
                ph_abort.borrow_mut().take();
                if let Some(a) = &ab {
                    a.slot.borrow_mut().take();
                }
                resolve_with(&resolve_abort, &[2.into()]);
            });
            xhr.set_onabort(Some(onabort.unchecked_ref()));

            // Schon vor dem Senden abgebrochen?
            if abort.map(|a| a.cancelled.get()).unwrap_or(false) {
                if let Some(a) = abort {
                    a.slot.borrow_mut().take();
                }
                resolve_with(&resolve, &[2.into()]);
                return;
            }

            // x.send(body) dynamisch, damit jeder JsValue-Typ (Blob, Uint8Array, ...) geht.
            let sent = js_sys::Reflect::get(&xhr, &JsValue::from_str("send"))
                .ok()
                .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
                .map(|f| f.call1(&xhr, body).is_ok())
                .unwrap_or(false);
            if !sent {
                if let Some(a) = abort {
                    a.slot.borrow_mut().take();
                }
                resolve_with(&resolve, &[1.into()]);
            }
        };
        js_sys::Promise::new(&mut exec)
    };

    let val = JsFuture::from(promise).await;
    if let Some(a) = abort {
        a.slot.borrow_mut().take();
    }
    let val = val.map_err(|_| connection_error(true))?;
    let arr = val
        .dyn_into::<js_sys::Array>()
        .map_err(|_| connection_error(true))?;
    let kind = arr.get(0).as_f64().unwrap_or(1.0);
    match kind as i32 {
        0 => {
            let status = arr.get(1).as_f64().unwrap_or(0.0) as u16;
            let txt = arr.get(2).as_string().unwrap_or_default();
            Ok((status, parse_body(&txt)))
        }
        2 => Err(ApiError {
            status: 0,
            message: "Abgebrochen".to_string(),
            data: json!({ "error": "Abgebrochen", "aborted": true }),
        }),
        _ => Err(connection_error(true)),
    }
}

fn resolve_with(resolve: &js_sys::Function, values: &[JsValue]) {
    let arr = js_sys::Array::new();
    for v in values {
        arr.push(v);
    }
    let _ = resolve.call1(&JsValue::NULL, &arr);
}
