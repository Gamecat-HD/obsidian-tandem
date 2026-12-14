//! Karte "Passkeys" (app.js 2646-2677, `renderPasskeysCard`) inkl.
//! Zeilen und Entfernen-Dialog (app.js 2657-2673).
use crate::pages::account::ctx::{AccountCtx, PasskeysResult, Reload};
use crate::ui::btn::Btn;
use lumen::View;
use serde_json::Value;

/// `<section class="card">` "Passkeys (n)" bzw. "Passkeys" mit
/// Hinzufügen-Knopf aus `ctx.add_key_btn` (nur sichtbar bei WebAuthn,
/// Klick ruft `add_passkey` in `add_passkey.rs` auf) und Körper je nach
/// `passkeys`: Fehlerkarte mit "Erneut versuchen", Hinweis ohne
/// WebAuthn, Leerzustand oder Liste.
pub fn passkeys_card(ctx: &AccountCtx, passkeys: &PasskeysResult) -> View {
    todo!()
}

/// Eine Passkey-Zeile (`<li class="row2">`, `data-key="pk:{id}"`) mit
/// Name, Zeitangaben und Entfernen-Knopf (`remove_passkey`).
pub fn passkey_row(key: &Value, reload: Reload) -> View {
    todo!()
}

/// Bestätigungsdialog, dann `busy`: `DELETE passkeys/{id}`, Toast
/// "Passkey entfernt", neu laden (app.js 2659-2667).
pub async fn remove_passkey(btn: Btn, key: Value, reload: Reload) {
    todo!()
}
