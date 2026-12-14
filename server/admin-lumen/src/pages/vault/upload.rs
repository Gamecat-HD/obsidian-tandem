//! Upload-Dialog für Dateien (app.js 3758-3830: `uploadDialog`; der
//! XHR-Upload `xhrUpload` 4080-4104 liegt in `core::http::upload`).
//! Auftrag: P-vault-upload.

use crate::pages::vault::ctx::VaultCtx;
use web_sys::File;

/// `uploadDialog(folder, preset)` (app.js 3758-3830): öffnet den Dialog
/// „Dateien hochladen“ (Zielordner, Dateiauswahl, Dropzone, Fortschritt,
/// ersetzte Dateien markieren, Abbrechen/Fertig, Fortschritts-XHR) und lädt
/// die Dateien anschließend in den Vault. Synchroner Einstieg, spawnt
/// `open_dialog(..)`.
pub fn upload_dialog(ctx: &VaultCtx, folder: String, preset: Option<Vec<File>>) {
    todo!()
}
