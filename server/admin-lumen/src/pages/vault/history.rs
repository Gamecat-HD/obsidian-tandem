//! Verlauf: Snapshots (stündlich) und Sicherungen (täglich/von Hand)
//! (app.js 3616-3755: `historyDialog`). Auftrag: P-vault-history.

use crate::pages::vault::ctx::{DocRef, VaultCtx};

/// `historyDialog(d, startMode = 'snapshots')` (app.js 3616-3755): Dialog
/// „Verlauf“/„Ältere Stände“ mit Quellen-Umschaltung (Snapshots/Sicherungen),
/// Ständeliste, Diff/Text-Vorschau und Wiederherstellen.
pub async fn history_dialog(ctx: &VaultCtx, d: DocRef, start_mode: &str) {
    todo!()
}
