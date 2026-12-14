//! Dialog „Neue Person“ / „Person bearbeiten“ mit Farbwahl, Vault-Zugriffen
//! und Erfolgsansicht: JS `COLORS` und `userDialog` (app.js 1851-1939).
//! Auftrag: P-users-user_dialog.
use serde_json::Value;

/// Ergebnis von `userDialog`: `{ id, invite }`. `invite` nur beim Anlegen:
/// in der Erfolgsansicht wurde „Einladungscode erzeugen“ gewählt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserDialogResult {
    pub id: String,
    pub invite: bool,
}

/// JS `userDialog(u, spaces)` (app.js 1854): legt eine Person an (mit
/// Vault-Zuweisungen und Erfolgsansicht) oder bearbeitet sie; `None` bei
/// Abbruch. `u = None` heißt neu anlegen.
pub async fn user_dialog(u: Option<&Value>, spaces: &[Value]) -> Option<UserDialogResult> {
    todo!()
}
