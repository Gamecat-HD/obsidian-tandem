//! Dialog „Gerät einladen“ samt Einladungscode-Anzeige und Anleitung:
//! JS `inviteDialog` (app.js 1941-2010). Wird auch von der Vault-Ansicht
//! (app.js 3946, mit `opts.space`) genutzt. Auftrag: P-users-invite_dialog.
use crate::pages::users::ctx::Reload;
use serde_json::Value;

/// Optionen von `inviteDialog(u, spaces, reload, opts)`: `space` = fester
/// Vault (aus der Vault-Ansicht), sonst `None`.
#[derive(Clone, Default)]
pub struct InviteOpts {
    pub space: Option<String>,
}

/// JS `inviteDialog(u, spaces, reload, opts)` (app.js 1942): Einladungscode
/// für genau einen Vault erzeugen (ggf. vorher Vault-Zugriff zuweisen),
/// Code/Anleitung anzeigen, danach ggf. neu laden.
pub async fn invite_dialog(u: &Value, spaces: &[Value], reload: Reload, opts: InviteOpts) {
    todo!()
}
