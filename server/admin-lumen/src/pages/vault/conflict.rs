//! Konfliktdialog beim Speichern (app.js 3439-3474: `conflictDialog`).
//! Auftrag: P-vault-conflict.

use crate::pages::vault::ctx::{EditorState, VaultCtx};
use serde_json::Value;
use std::rc::Rc;

/// `conflictDialog(ed, mine, server, adopt)` (app.js 3440-3474): zeigt den
/// Diff (Serverstand vs. eigener Text), erlaubt Verwerfen, erneutes
/// Überschreiben (409 aktualisiert den Vergleich) oder Weiterbearbeiten.
/// `adopt` übernimmt Servertext in den Editor.
pub async fn conflict_dialog(
    ctx: &VaultCtx,
    ed: Rc<EditorState>,
    mine: String,
    server: Value,
    adopt: Rc<dyn Fn(String)>,
) -> bool {
    todo!()
}
