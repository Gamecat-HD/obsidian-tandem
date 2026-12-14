//! Dialog "Neuer Vault" (app.js 1523-1556, `newVaultDialog`).
//! Auftrag: P-vaults-new_vault.
use serde_json::Value;

/// Gibt die Kennung des angelegten Vaults zurück (`Some(id)`), Abbruch `None`.
pub async fn new_vault_dialog(existing: Vec<Value>) -> Option<String> {
    let _ = existing;
    todo!()
}
