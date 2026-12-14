//! WebAuthn/Passkeys über `navigator.credentials` (app.js 579-610 und Konto).
use serde_json::Value;

pub fn has_webauthn() -> bool {
    todo!()
}
pub fn b64url_to_bytes(s: &str) -> Vec<u8> {
    todo!()
}
pub fn bytes_to_b64url(b: &[u8]) -> String {
    todo!()
}
/// `navigator.credentials.get` mit den Optionen vom Server; Antwort fürs Backend
/// (gleiche Felder wie `passkeyAssert` im JS). `Err` mit Meldung bei Abbruch/Fehler.
pub async fn passkey_assert(pk: &Value) -> Result<Value, String> {
    todo!()
}
/// `navigator.credentials.create` (Passkey anlegen); Antwort fürs Backend.
pub async fn passkey_create(opts: &Value) -> Result<Value, String> {
    todo!()
}
