//! Vault-Detail (app.js 2715-4106): Baum, Editor, Vorschau, Mitglieder,
//! Geräte, Papierkorb, Sicherungen. Bleibt beim Wechsel zwischen Tabs/Dateien
//! desselben Vaults erhalten (Router ruft dann `update`).
//! Auftrag: P-vault-mod.
pub mod actions;
pub mod backups_tab;
pub mod conflict;
pub mod ctx;
pub mod devices;
pub mod doc;
pub mod editor;
pub mod history;
pub mod load;
pub mod members;
pub mod nav;
pub mod preview;
pub mod search;
pub mod trash;
pub mod trash_conflict;
pub mod tree;
pub mod tree_events;
pub mod upload;
pub mod util;

use lumen::View;
/// Tabs, zwischen denen der Editor erhalten bleibt (VAULT_TABS im JS).
pub const VAULT_TABS: &[&str] = &["_members", "_devices", "_trash", "_backups"];
pub fn view(space: String, sub: String) -> View {
    todo!()
}
/// Ist die Vault-Ansicht für `space` gerade aktiv (im DOM)?
pub fn is_active(space: &str) -> bool {
    ctx::is_active(space)
}
/// Würde ein Wechsel zu `sub` den Editor behalten (vaultKeepsEditor)?
pub fn keeps_editor(space: &str, sub: &str) -> bool {
    ctx::keeps_editor(space, sub)
}
/// Innerhalb der aktiven Vault-Ansicht zu `sub` wechseln.
pub fn update(sub: String) {
    todo!()
}
/// Aktive Ansicht vergessen (Router beim Verlassen).
pub fn deactivate() {
    ctx::deactivate_active()
}
