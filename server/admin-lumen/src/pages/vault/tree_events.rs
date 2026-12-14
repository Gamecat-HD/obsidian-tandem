//! Tastatur, Kontextmenü und Drag&Drop am Baum (app.js 3041-3079).
//! Auftrag: P-vault-tree_events.

use crate::pages::vault::ctx::VaultCtx;
use web_sys::Event;

/// `treeScroll` keydown (app.js 3041-3062): Pfeiltasten/Home/End bewegen den
/// Roving-Tabindex, ArrowRight/Left klappen Ordner auf/zu, ContextMenu bzw.
/// Shift+F10 öffnet das Zeilenmenü.
pub fn on_tree_keydown(ctx: &VaultCtx, ev: &Event) {
    todo!()
}

/// `treeScroll` contextmenu (app.js 3063-3069): menü der Zeile unter dem
/// Zeiger an den Koordinaten öffnen.
pub fn on_tree_context_menu(ctx: &VaultCtx, ev: &Event) {
    todo!()
}

/// `treePane` dragover (app.js 3071): Dateien über dem Baum markieren.
pub fn on_tree_dragover(ctx: &VaultCtx, ev: &Event) {
    todo!()
}

/// `treePane` dragleave (app.js 3072): Markierung entfernen, wenn der Zeiger
/// den Baum verlässt.
pub fn on_tree_dragleave(ctx: &VaultCtx, ev: &Event) {
    todo!()
}

/// `treePane` drop (app.js 3073-3079): Dateien in den Ordner unter dem
/// Zeiger (bzw. oberste Ebene) hochladen.
pub fn on_tree_drop(ctx: &VaultCtx, ev: &Event) {
    todo!()
}
