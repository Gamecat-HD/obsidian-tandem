//! Port der Toasts (app.js 213-254): oben im Top Layer (Popover), gleiche
//! Meldungen zusammengefasst ("(2×)"), höchstens 4, Fehler 9 s mit
//! Schließen-Knopf, sonst 4 s. Optik: Material-Snackbar-Farben.
use lumen::View;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Ok,
    Warn,
    Error,
}
impl ToastKind {
    pub fn class(self) -> &'static str {
        match self {
            ToastKind::Info => "info",
            ToastKind::Ok => "ok",
            ToastKind::Warn => "warn",
            ToastKind::Error => "error",
        }
    }
}

#[derive(Clone, Default)]
pub struct ToastOpts {
    /// Anzeigedauer in ms (Standard: 9000 bei Fehler, sonst 4000).
    pub ms: Option<u32>,
    pub href: Option<String>,
    /// Linktext (Standard "Öffnen").
    pub link_text: Option<String>,
}

pub fn toast(msg: &str, kind: ToastKind) {
    todo!()
}
pub fn toast_opts(msg: &str, kind: ToastKind, opts: ToastOpts) {
    todo!()
}
/// Container `<div class="toasts" id="toasts" popover="manual" role="status" aria-live="polite">`; einmal in der Shell.
pub fn host() -> View {
    todo!()
}
/// Toasts wieder über offene Dialoge heben (raiseToasts).
pub fn raise() {
    todo!()
}
