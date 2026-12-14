//! Geräte-Tab des Vaults, nach Person gruppiert (app.js 3915-3962:
//! `renderDevices`). Auftrag: P-vault-devices.

use crate::pages::vault::ctx::VaultCtx;

/// `renderDevices()` (app.js 3915-3962): Geräte der Mitglieder, Geräte ohne
/// Vault („Noch keinem Vault zugeordnet“), „Gerät einladen“ in `ctx.tab_pane`;
/// nutzt `deviceList`/`looseDevices`/`inviteDialog` aus `pages::users`.
pub async fn render_devices(ctx: &VaultCtx) {
    todo!()
}
