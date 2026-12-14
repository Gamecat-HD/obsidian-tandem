//! WebAuthn/Passkeys über `navigator.credentials` (app.js 579-610 und Konto).
//!
//! Fehlerkontrakt der async-Funktionen: `Err("NotAllowedError")` heißt vom
//! Nutzer/Browser abgebrochen (JS: still bleiben), `Err("InvalidStateError")`
//! bzw. `Err("SecurityError")` sind die im JS gesondert behandelten Namen;
//! alle übrigen Fehler liefern die Meldung (`ex.message`).
use crate::core::json::J;
use js_sys::{Array, Object, Promise, Reflect, Uint8Array};
use serde_json::{json, Value};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// `hasWebAuthn`: `!!(window.PublicKeyCredential && navigator.credentials && navigator.credentials.get)`.
pub fn has_webauthn() -> bool {
    let window = match web_sys::window() {
        Some(w) => w,
        None => return false,
    };
    let win: wasm_bindgen::JsValue = window.into();
    let pkc = match Reflect::get(&win, &wasm_bindgen::JsValue::from_str("PublicKeyCredential")) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if !truthy(&pkc) {
        return false;
    }
    let nav = match Reflect::get(&win, &wasm_bindgen::JsValue::from_str("navigator")) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let creds = match Reflect::get(&nav, &wasm_bindgen::JsValue::from_str("credentials")) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if !truthy(&creds) {
        return false;
    }
    match Reflect::get(&creds, &wasm_bindgen::JsValue::from_str("get")) {
        Ok(v) => truthy(&v),
        Err(_) => false,
    }
}

/// Base64url (ohne Padding) -> Bytes, entspricht `b64urlToBuf` ohne Padding.
pub fn b64url_to_bytes(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for &c in s.as_bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' | b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => continue,
        };
        buf = (buf << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    out
}

/// Bytes -> Base64url ohne Padding, entspricht `bufToB64url`.
pub fn bytes_to_b64url(b: &[u8]) -> String {
    let mut out = String::with_capacity((b.len() + 2) / 3 * 4);
    let mut i = 0;
    while i + 3 <= b.len() {
        let n = (u32::from(b[i]) << 16) | (u32::from(b[i + 1]) << 8) | u32::from(b[i + 2]);
        out.push(B64URL[((n >> 18) & 63) as usize] as char);
        out.push(B64URL[((n >> 12) & 63) as usize] as char);
        out.push(B64URL[((n >> 6) & 63) as usize] as char);
        out.push(B64URL[(n & 63) as usize] as char);
        i += 3;
    }
    let rest = b.len() - i;
    if rest == 1 {
        let n = u32::from(b[i]);
        out.push(B64URL[((n >> 2) & 63) as usize] as char);
        out.push(B64URL[((n << 4) & 63) as usize] as char);
    } else if rest == 2 {
        let n = (u32::from(b[i]) << 8) | u32::from(b[i + 1]);
        out.push(B64URL[((n >> 10) & 63) as usize] as char);
        out.push(B64URL[((n >> 4) & 63) as usize] as char);
        out.push(B64URL[((n << 2) & 63) as usize] as char);
    }
    out
}

/// `navigator.credentials.get` mit den Optionen vom Server; Antwort fürs Backend
/// (gleiche Felder wie `passkeyAssert` im JS). `Err` mit Meldung bei Abbruch/Fehler.
pub async fn passkey_assert(pk: &Value) -> Result<Value, String> {
    let public_key = Object::new();

    let challenge = b64url_js(&pk.s("challenge"));
    set_prop(public_key.as_ref(), "challenge", &challenge);

    if let Some(rp_id) = pk.so("rpId") {
        set_prop(public_key.as_ref(), "rpId", &wasm_bindgen::JsValue::from_str(&rp_id));
    }

    let timeout = pk.f("timeout");
    let timeout = if timeout.is_finite() && timeout != 0.0 { timeout } else { 120000.0 };
    set_prop(public_key.as_ref(), "timeout", &wasm_bindgen::JsValue::from_f64(timeout));

    let uv = pk.so("userVerification").unwrap_or_else(|| "required".to_string());
    set_prop(public_key.as_ref(), "userVerification", &wasm_bindgen::JsValue::from_str(&uv));

    let allow = Array::new();
    for c in pk.a("allowCredentials") {
        let item = Object::new();
        let ty = c.so("type").unwrap_or_else(|| "public-key".to_string());
        set_prop(item.as_ref(), "type", &wasm_bindgen::JsValue::from_str(&ty));
        set_prop(item.as_ref(), "id", &b64url_js(&c.s("id")));
        allow.push(item.as_ref());
    }
    set_prop(public_key.as_ref(), "allowCredentials", allow.as_ref());

    let arg = Object::new();
    set_prop(arg.as_ref(), "publicKey", public_key.as_ref());

    let cred = call_credentials(
        "get",
        arg.as_ref(),
        &["NotAllowedError", "SecurityError"],
    )
    .await?;

    let get = |key: &str| -> Result<wasm_bindgen::JsValue, String> {
        Reflect::get(&cred, &wasm_bindgen::JsValue::from_str(key))
            .map_err(|e| error_string(&e, &["NotAllowedError", "SecurityError"]))
    };
    let id = get("id")?.as_string().unwrap_or_default();
    let response = get("response")?;
    let get_resp = |key: &str| -> Result<wasm_bindgen::JsValue, String> {
        Reflect::get(&response, &wasm_bindgen::JsValue::from_str(key))
            .map_err(|e| error_string(&e, &["NotAllowedError", "SecurityError"]))
    };
    let client_data = buffer_b64(&get_resp("clientDataJSON")?);
    let auth_data = buffer_b64(&get_resp("authenticatorData")?);
    let signature = buffer_b64(&get_resp("signature")?);

    Ok(json!({
        "id": id,
        "response": {
            "clientDataJSON": client_data,
            "authenticatorData": auth_data,
            "signature": signature,
        }
    }))
}

/// `navigator.credentials.create` (Passkey anlegen); Antwort fürs Backend.
pub async fn passkey_create(opts: &Value) -> Result<Value, String> {
    let public_key = json_to_js(opts);
    if !public_key.is_object() {
        return Err("Ungültige Passkey-Optionen.".to_string());
    }

    let challenge = b64url_js(&opts.s("challenge"));
    set_prop(&public_key, "challenge", &challenge);

    let user_src = opts.o("user");
    let user = json_to_js(&user_src);
    if !user.is_object() {
        return Err("Ungültige Passkey-Optionen.".to_string());
    }
    set_prop(&user, "id", &b64url_js(&user_src.s("id")));
    set_prop(&public_key, "user", &user);

    let exclude = Array::new();
    for c in opts.a("excludeCredentials") {
        let item = Object::new();
        let ty = c.so("type").unwrap_or_else(|| "public-key".to_string());
        set_prop(item.as_ref(), "type", &wasm_bindgen::JsValue::from_str(&ty));
        set_prop(item.as_ref(), "id", &b64url_js(&c.s("id")));
        exclude.push(item.as_ref());
    }
    set_prop(&public_key, "excludeCredentials", exclude.as_ref());

    let arg = Object::new();
    set_prop(arg.as_ref(), "publicKey", &public_key);

    let cred = call_credentials(
        "create",
        arg.as_ref(),
        &["NotAllowedError", "InvalidStateError"],
    )
    .await?;

    let get = |key: &str| -> Result<wasm_bindgen::JsValue, String> {
        Reflect::get(&cred, &wasm_bindgen::JsValue::from_str(key))
            .map_err(|e| error_string(&e, &["NotAllowedError", "InvalidStateError"]))
    };
    let response = get("response")?;
    let get_resp = |key: &str| -> Result<wasm_bindgen::JsValue, String> {
        Reflect::get(&response, &wasm_bindgen::JsValue::from_str(key))
            .map_err(|e| error_string(&e, &["NotAllowedError", "InvalidStateError"]))
    };
    let client_data = buffer_b64(&get_resp("clientDataJSON")?);
    let attestation = buffer_b64(&get_resp("attestationObject")?);

    Ok(json!({
        "response": {
            "clientDataJSON": client_data,
            "attestationObject": attestation,
        }
    }))
}

async fn call_credentials(
    method: &str,
    arg: &wasm_bindgen::JsValue,
    special: &[&str],
) -> Result<wasm_bindgen::JsValue, String> {
    let window = web_sys::window().ok_or_else(|| "Kein Browserfenster.".to_string())?;
    let win: wasm_bindgen::JsValue = window.into();
    let nav = Reflect::get(&win, &wasm_bindgen::JsValue::from_str("navigator"))
        .map_err(|e| error_string(&e, special))?;
    let creds = Reflect::get(&nav, &wasm_bindgen::JsValue::from_str("credentials"))
        .map_err(|e| error_string(&e, special))?;
    if !truthy(&creds) {
        return Err("Dieser Browser unterstützt keine Passkeys.".to_string());
    }
    let func_val = Reflect::get(&creds, &wasm_bindgen::JsValue::from_str(method))
        .map_err(|e| error_string(&e, special))?;
    let func: js_sys::Function = func_val
        .dyn_into()
        .map_err(|_| "Dieser Browser unterstützt keine Passkeys.".to_string())?;
    let result = Reflect::apply(&func, &creds, &Array::of1(arg))
        .map_err(|e| error_string(&e, special))?;
    let promise: Promise = result
        .dyn_into()
        .map_err(|_| "Passkey nicht möglich.".to_string())?;
    JsFuture::from(promise)
        .await
        .map_err(|e| error_string(&e, special))
}

fn truthy(v: &wasm_bindgen::JsValue) -> bool {
    if v.is_null() || v.is_undefined() {
        return false;
    }
    if let Some(b) = v.as_bool() {
        return b;
    }
    if let Some(n) = v.as_f64() {
        return n != 0.0 && !n.is_nan();
    }
    if let Some(s) = v.as_string() {
        return !s.is_empty();
    }
    true
}

fn set_prop(obj: &wasm_bindgen::JsValue, key: &str, val: &wasm_bindgen::JsValue) {
    let _ = Reflect::set(obj, &wasm_bindgen::JsValue::from_str(key), val);
}

fn b64url_js(s: &str) -> wasm_bindgen::JsValue {
    let bytes = b64url_to_bytes(s);
    Uint8Array::from(bytes.as_slice()).into()
}

fn buffer_b64(v: &wasm_bindgen::JsValue) -> String {
    let bytes = Uint8Array::new(v).to_vec();
    bytes_to_b64url(&bytes)
}

/// Fehler wie im JS: Sondernamen unverändert, sonst `ex.message` bzw. `ex`.
fn error_string(err: &wasm_bindgen::JsValue, special: &[&str]) -> String {
    let name = prop_string(err, "name");
    if special.iter().any(|s| *s == name) {
        return name;
    }
    let msg = prop_string(err, "message");
    if !msg.is_empty() {
        return msg;
    }
    if !name.is_empty() {
        return name;
    }
    if let Some(s) = err.as_string() {
        return s;
    }
    "Unbekannter Fehler".to_string()
}

fn prop_string(v: &wasm_bindgen::JsValue, key: &str) -> String {
    Reflect::get(v, &wasm_bindgen::JsValue::from_str(key))
        .ok()
        .and_then(|x| x.as_string())
        .unwrap_or_default()
}

/// serde_json-Wert -> JS-Wert (Objekt/Array/Zahl/String/Bool/null).
fn json_to_js(v: &Value) -> wasm_bindgen::JsValue {
    match v {
        Value::Null => wasm_bindgen::JsValue::NULL,
        Value::Bool(b) => wasm_bindgen::JsValue::from_bool(*b),
        Value::Number(n) => n
            .as_f64()
            .map(wasm_bindgen::JsValue::from_f64)
            .unwrap_or(wasm_bindgen::JsValue::NULL),
        Value::String(s) => wasm_bindgen::JsValue::from_str(s),
        Value::Array(items) => {
            let arr = Array::new();
            for item in items {
                arr.push(&json_to_js(item));
            }
            arr.into()
        }
        Value::Object(map) => {
            let obj = Object::new();
            for (k, val) in map {
                set_prop(obj.as_ref(), k, &json_to_js(val));
            }
            obj.into()
        }
    }
}
