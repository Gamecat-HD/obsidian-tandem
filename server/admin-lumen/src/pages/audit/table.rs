//! Protokolltabelle: JS-`render()` in `viewAudit` (app.js 2504-2537).
//! Fasst gleiche, direkt aufeinanderfolgende Einträge zusammen, setzt
//! Tages-Zwischenzeilen und blendet die IP-Spalte aus, wenn alle
//! Einträge direkt (ohne Proxy) verbunden waren.
use super::ctx::AuditRow;
use lumen::View;

/// `<div class="card">…<table class="table audit">…` zu den Zeilen.
/// `filtered`: ob irgendein Filter aktiv ist (für den Leertext
/// „Keine Einträge zu diesem Filter.“ statt „Noch keine Einträge.“).
pub fn table_view(rows: &[AuditRow], filtered: bool) -> View {
    todo!()
}
