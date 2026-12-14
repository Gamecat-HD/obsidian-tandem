//! Passkey hinzufügen (app.js 2679-2712, `addPasskey`): Eingabedialog
//! für den Namen, dann WebAuthn-Anlage über
//! `auth::webauthn::passkey_create` und `POST passkeys`.
use crate::pages::account::ctx::Reload;
use crate::ui::btn::Btn;

/// Ablauf von `addPasskey(btn, reload)`: `prompt` ("Passkey hinzufügen"),
/// dann `busy` mit Label "Warte auf Passkey …" — Optionen laden
/// (`POST passkeys/options`, `quiet`), `passkey_create`, Anlage
/// (`POST passkeys`), Toast und neu laden.
pub async fn add_passkey(btn: Btn, reload: Reload) {
    todo!()
}
