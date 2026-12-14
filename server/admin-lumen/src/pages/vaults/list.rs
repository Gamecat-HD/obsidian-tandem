//! Vaults-Tabelle (app.js 1449-1472, `renderVaultList` inkl. Zeilen).
//! Auftrag: P-vaults-list.
use crate::pages::vaults::ctx::VaultListCtx;
use lumen::View;
use serde_json::Value;
use std::rc::Rc;

/// Tabelle aller Vaults bzw. Leerzustand ("Noch keine Vaults." mit
/// Knopf über `on_create`, wie JS `createBtn.click()` im Leerzustand).
pub fn render_list(rows: &[Value], ctx: &VaultListCtx, on_create: Rc<dyn Fn()>) -> View {
    let _ = (rows, ctx, on_create);
    todo!()
}

/// Eine Tabellenzeile (`<tr data-key=id>`).
pub fn render_row(s: &Value, ctx: &VaultListCtx) -> View {
    let _ = (s, ctx);
    todo!()
}
