//! Vault-Detail (app.js 2715-4106): Baum, Editor, Vorschau, Mitglieder,
//! Geräte, Papierkorb, Sicherungen. Bleibt beim Wechsel zwischen Tabs/Dateien
//! desselben Vaults erhalten (Router ruft dann `update`).
use lumen::View;
/// Tabs, zwischen denen der Editor erhalten bleibt (VAULT_TABS im JS).
pub const VAULT_TABS: &[&str] = &[];
pub fn view(space: String, sub: String) -> View {
    todo!()
}
/// Ist die Vault-Ansicht für `space` gerade aktiv (im DOM)?
pub fn is_active(space: &str) -> bool {
    todo!()
}
/// Würde ein Wechsel zu `sub` den Editor behalten (vaultKeepsEditor)?
pub fn keeps_editor(space: &str, sub: &str) -> bool {
    todo!()
}
/// Innerhalb der aktiven Vault-Ansicht zu `sub` wechseln.
pub fn update(sub: String) {
    todo!()
}
/// Aktive Ansicht vergessen (Router beim Verlassen).
pub fn deactivate() {
    todo!()
}
