//! Vault-Aktionen (app.js 1483-1521): `vaultMenu`, `renameVault`,
//! `deleteVault`. Wird auch von der Vault-Detailansicht genutzt
//! (Menü im Vault-Kopf), daher alles `pub`.
//! Auftrag: P-vaults-actions.
use crate::pages::vaults::ctx::{AfterCb, ChangeCb, MenuActions};
use crate::ui::menu::MenuItem;
use serde_json::Value;

/// `vaultMenu(s, { onChange, onDelete })` -> Menüeinträge.
pub fn vault_menu(s: Value, actions: MenuActions) -> Vec<MenuItem> {
    let _ = (s, actions);
    todo!()
}

/// `renameVault(s, onChange)`; `on_change` bekommt danach `Some(id)`.
pub async fn rename_vault(s: Value, on_change: Option<ChangeCb>) {
    let _ = (s, on_change);
    todo!()
}

/// `deleteVault(s, after)`; `after` läuft nach erfolgreichem Löschen.
pub async fn delete_vault(s: Value, after: Option<AfterCb>) {
    let _ = (s, after);
    todo!()
}
