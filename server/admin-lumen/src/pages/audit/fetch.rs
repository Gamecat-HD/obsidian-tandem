//! Nachladen von Protokollseiten: JS-`fetchPage` (app.js 2492-2502)
//! mit `query`/`inCat` (2475-2490, Logik in `ctx::Filter`). Kategorien
//! mit mehreren Aktionspräfixen füllen clientseitig auf, bis genug
//! Treffer da sind (begrenzt), damit die Anzeige nicht leer wirkt.
use super::ctx::{Filter, PageResult};
use crate::core::http::ApiError;

/// Eine Seite laden: `GET audit?…` (ruhig, ohne Toast) ab `before`
/// (Cursor der zuletzt gelesenen Zeile; `None` = von vorn).
pub async fn fetch_page(filter: &Filter, before: Option<i64>) -> Result<PageResult, ApiError> {
    todo!()
}
