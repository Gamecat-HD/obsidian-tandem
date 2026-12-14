//! Nachladen von Protokollseiten: JS-`fetchPage` (app.js 2492-2502)
//! mit `query`/`inCat` (2475-2490, Logik in `ctx::Filter`). Kategorien
//! mit mehreren Aktionspräfixen füllen clientseitig auf, bis genug
//! Treffer da sind (begrenzt), damit die Anzeige nicht leer wirkt.
use super::ctx::{AuditRow, Filter, PageResult};
use crate::core::dom::now_ms;
use crate::core::http::{get_quiet, ApiError};
use crate::core::json::list;

/// Feste Obergrenze je Server-Seite (`audit_log(..., 100, …)` in
/// `server/src/admin.rs`/`db.rs`; im JS als Magic-Number 100).
const PAGE_SIZE: usize = 100;
/// Ziel: mindestens so viele gefilterte Zeilen je Anzeige-Seite.
const TARGET_ROWS: usize = 50;
/// Höchstens so viele Server-Seiten je Anzeige-Seite.
const MAX_PAGES: usize = 10;

/// Eine Seite laden: `GET audit?…` (ruhig, ohne Toast) ab `before`
/// (Cursor der zuletzt gelesenen Zeile; `None` = von vorn).
pub async fn fetch_page(filter: &Filter, before: Option<i64>) -> Result<PageResult, ApiError> {
    let mut got: Vec<AuditRow> = Vec::new();
    let mut cursor = before;
    let mut pages = 0;
    loop {
        // Zeitpunkt je Server-Seite neu bestimmen (wie `query()` im JS).
        let now_s = (now_ms() / 1000.0).floor() as i64;
        let v = get_quiet(&filter.api_path(cursor, now_s)).await?;
        let last: Vec<AuditRow> = list(&v).iter().map(AuditRow::from_value).collect();
        // Cursor aus der letzten Zeile der Rohseite, auch wenn sie verworfen wird.
        if let Some(l) = last.last() {
            cursor = Some(l.id);
        }
        got.extend(last.iter().filter(|r| filter.in_cat(r)).cloned());
        pages += 1;
        if !(last.len() >= PAGE_SIZE && got.len() < TARGET_ROWS && pages < MAX_PAGES) {
            return Ok(PageResult {
                rows: got,
                cursor,
                ended: last.len() < PAGE_SIZE,
            });
        }
    }
}
