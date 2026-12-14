//! Port von `api()`, `ApiError`, `enc/dec`, `downloadUrl` (app.js 293-363).
//! Schreibende Anfragen tragen `X-Tandem-Admin: 1` (CSRF). 401 öffnet die
//! Anmeldung (`auth::overlay::require_login("expired")`) und wiederholt einmal.
//! Fehler zeigen einen Toast, außer `quiet` oder Status in `expect`.
use serde_json::Value;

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
        todo!()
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
    todo!()
}
pub async fn get(path: &str) -> Result<Value, ApiError> {
    todo!()
}
/// GET ohne Toast.
pub async fn get_quiet(path: &str) -> Result<Value, ApiError> {
    todo!()
}
pub async fn post(path: &str, body: Value) -> Result<Value, ApiError> {
    todo!()
}
pub async fn put(path: &str, body: Value) -> Result<Value, ApiError> {
    todo!()
}
pub async fn delete(path: &str) -> Result<Value, ApiError> {
    todo!()
}
/// `encodeURIComponent`.
pub fn enc(s: &str) -> String {
    todo!()
}
/// `decodeURIComponent`, bei Fehler unverändert.
pub fn dec(s: &str) -> String {
    todo!()
}
/// Download über einen temporären `<a download>`; prüft vorher die Sitzung (`me`, quiet).
pub async fn download_url(url: &str, filename: &str) -> bool {
    todo!()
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
    todo!()
}
