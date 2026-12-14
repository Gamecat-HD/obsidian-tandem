//! Datei- und Ordneraktionen (app.js 3539-3613: `moveFile`, `deleteFile`,
//! `freePath`, `newNote`, `moveFolder`, `deleteFolder`).
//! Auftrag: P-vault-actions.

use crate::pages::vault::ctx::{DocRef, VaultCtx};

/// `moveFile(d)` (app.js 3539-3549): Pfad-Dialog, `POST spaces/{space}/move`,
/// Toast „Verschoben“, Kopfpfad aktualisieren, Dateien neu laden.
pub async fn move_file(ctx: &VaultCtx, d: DocRef) {
    todo!()
}

/// `deleteFile(d)` (app.js 3551-3564): Bestätigung (mit geöffneten Geräten),
/// `POST spaces/{space}/delete`, Toast mit Papierkorb-Link, ggf. Editor zu,
/// Dateien laden, zur Vault-Startseite navigieren.
pub async fn delete_file(ctx: &VaultCtx, d: DocRef) {
    todo!()
}

/// `freePath(folder, base, ext)` (app.js 3566-3571): freien Pfad
/// `{base}.{ext}` / `{base} {i}.{ext}` finden.
pub fn free_path(ctx: &VaultCtx, folder: &str, base: &str, ext: &str) -> String {
    todo!()
}

/// `newNote(folder)` (app.js 3573-3587): Pfad-Dialog, `POST spaces/{space}/files`
/// mit `{path, text: ""}`, Toast „Notiz angelegt“, Dateien laden, `vault.mode`
/// auf "edit" und zur neuen Datei navigieren.
pub async fn new_note(ctx: &VaultCtx, folder: &str) {
    todo!()
}

/// `moveFolder(folder)` (app.js 3589-3599): Ordnerpfad-Dialog,
/// `POST spaces/{space}/move`, Toast „N Dateien verschoben“, Ordner aufklappen,
/// Dateien laden, ggf. Kopfpfad aktualisieren.
pub async fn move_folder(ctx: &VaultCtx, folder: &str) {
    todo!()
}

/// `deleteFolder(folder)` (app.js 3601-3613): Bestätigung mit Dateizahl,
/// `POST spaces/{space}/delete`, Toast mit Papierkorb-Link, ggf. Editor zu,
/// Dateien laden, zur Vault-Startseite navigieren.
pub async fn delete_folder(ctx: &VaultCtx, folder: &str) {
    todo!()
}
