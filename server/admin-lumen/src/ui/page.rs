//! Seitenrahmen und Lade-Muster (app.js 451-515, 1168-1182).
use crate::core::http::ApiError;
use crate::core::task::BoxFut;
use lumen::View;
use std::rc::Rc;

/// `<div class="page"><div class="page-head"><h1>title</h1>
/// <span class="meta stamp" aria-live="polite">{stamp}</span>{head_extra}</div>{body}</div>`;
/// setzt `document.title` und leert den Stand-Stempel.
pub fn page(title: &str, head_extra: Option<View>, body: View) -> View {
    todo!()
}
/// Stempel "Stand hh:mm" (ok) bzw. als veraltet markieren (Klasse `bad`).
pub fn set_stamp(ok: bool) {
    todo!()
}
/// Aktueller Stempeltext ("" wenn keiner).
pub fn stamp_text() -> String {
    todo!()
}
/// `<div class="loading" role="status">` (Standard "Lade …").
pub fn loading_el(text: Option<&str>) -> View {
    todo!()
}
/// `<div class="empty"><p>text</p>{extra}</div>`.
pub fn empty_el(text: &str, extra: Option<View>) -> View {
    todo!()
}
/// `<div class="load-error" role="alert">` mit "Erneut versuchen".
pub fn error_el(text: &str, err: Option<&ApiError>, retry: Option<Rc<dyn Fn()>>) -> View {
    todo!()
}

/// Port von `loader()`: Kasten, dessen Inhalt `f` liefert. Erstes Laden
/// "Lade …"; danach bleibt der alte Inhalt (Klasse `reloading`, `aria-busy`),
/// Fehler erscheinen an Ort und Stelle mit "Erneut versuchen"; veraltete
/// Antworten (ältere Aufrufe) werden verworfen; Erfolg setzt den Stempel.
#[derive(Clone)]
pub struct Loader {
    pub(crate) inner: Rc<LoaderInner>,
}
pub(crate) struct LoaderInner {}
impl Loader {
    pub fn new(what: &str, f: impl Fn() -> BoxFut<Result<View, ApiError>> + 'static) -> Self {
        todo!()
    }
    /// Kasten `<div class="box">` für den Baum (einmal einsetzen).
    pub fn view(&self) -> View {
        todo!()
    }
    /// Neu laden (fire and forget).
    pub fn reload(&self) {
        todo!()
    }
    /// Neu laden und warten.
    pub async fn reload_async(&self) {
        todo!()
    }
}
/// Knopf "Aktualisieren" (busy "Aktualisiere …").
pub fn refresh_button(loader: &Loader) -> View {
    todo!()
}
/// Nach Neuaufbau Fokus auf `[data-key=key]` bzw. dessen erstes fokussierbares Kind.
pub fn refocus(key: &str) -> bool {
    todo!()
}
