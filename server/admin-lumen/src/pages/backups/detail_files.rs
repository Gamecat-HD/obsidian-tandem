//! Dateiliste, Filter und Auswahl im Sicherungs-Detail (app.js 5580-5686):
//! counts, isDeleted, selectable, renderTools, visibleEntries, renderList,
//! renderSelbar.
use super::ctx::{BackupCtx, BackupCounts};
use serde_json::Value;
use std::rc::Rc;

/// Zähler über `ctx.data` (JS 5580-5586).
pub fn counts(ctx: &BackupCtx) -> BackupCounts {
    todo!()
}

/// Vault heute nicht mehr vorhanden? (JS 5587)
pub fn is_deleted(ctx: &BackupCtx) -> bool {
    todo!()
}

/// Datei auswählbar? (JS 5588)
pub fn selectable(ctx: &BackupCtx, f: &Value) -> bool {
    todo!()
}

/// Filterleiste, Suche, Export- und Zurücksetzen-Knopf (JS 5590-5618).
pub fn render_tools(ctx: &Rc<BackupCtx>) {
    todo!()
}

/// Sichtbare, gefilterte und nach Pfad sortierte Einträge (JS 5620-5626).
pub fn visible_entries(ctx: &BackupCtx) -> Vec<Value> {
    todo!()
}

/// Dateiliste inkl. "Alle auswählen" (JS 5628-5672).
pub fn render_list(ctx: &Rc<BackupCtx>) {
    todo!()
}

/// Auswahl-Leiste unten (JS 5674-5686).
pub fn render_selbar(ctx: &Rc<BackupCtx>) {
    todo!()
}
