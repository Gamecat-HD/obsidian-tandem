//! Lesbare Detailzeile eines Protokolleintrags: `auditDetail(r)`
//! (app.js 2388-2440). Rollen übersetzen, Bytes/Dateien formatieren,
//! Verbindungszählungen dimmen, Vault/Person/Sicherung verlinken.
use super::ctx::AuditRow;
use lumen::View;

/// Detailzelle zu einer Zeile bauen (JS-`auditDetail`).
pub fn detail_view(row: &AuditRow) -> View {
    todo!()
}
