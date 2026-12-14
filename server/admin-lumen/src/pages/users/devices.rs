//! Gerätelisten und -zeilen: JS `deviceList` (app.js 1783-1785),
//! `looseDevices` (app.js 1787-1793), `assignControls` (app.js 1795-1807)
//! und `deviceRow` (app.js 1809-1849). Wird auch von der Vault-Ansicht
//! (`deviceList`, app.js 3946) genutzt. Auftrag: P-users-devices.
use crate::pages::users::ctx::{Reload, VaultTarget};
use lumen::View;
use serde_json::Value;

/// JS `deviceList(list, u, reload, opts)` (app.js 1783): `<ul class="devices">`
/// mit sortierten `deviceRow`-Einträgen. `targets` = `opts.targets`
/// (`Some` nur für Geräte ohne Vault).
pub fn device_list(
    list: &[Value],
    u: &Value,
    reload: Reload,
    targets: Option<Vec<VaultTarget>>,
) -> View {
    todo!()
}

/// JS `looseDevices(list, u, reload, targets)` (app.js 1788): `<div
/// class="device-group">` „Noch keinem Vault zugeordnet“ mit Geräteliste.
pub fn loose_devices(
    list: &[Value],
    u: &Value,
    reload: Reload,
    targets: Vec<VaultTarget>,
) -> View {
    todo!()
}

/// JS `assignControls(d, name, reload, targets)` (app.js 1796): Zuordnen-
/// Auswahl (bei mehreren Zielen) und Knopf; leer bei gesperrten Geräten
/// oder ohne Ziele.
pub fn assign_controls(
    d: &Value,
    name: &str,
    reload: Reload,
    targets: Option<Vec<VaultTarget>>,
) -> Vec<View> {
    todo!()
}

/// JS `deviceRow(d, u, reload, opts)` (app.js 1809): `<li class="device">`
/// mit Status, Aktionen (zuordnen, Sperre aufheben, entfernen).
pub fn device_row(
    d: &Value,
    u: &Value,
    reload: Reload,
    targets: Option<Vec<VaultTarget>>,
) -> View {
    todo!()
}
