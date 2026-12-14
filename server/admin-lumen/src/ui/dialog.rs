//! Port der Dialoge (app.js 857-1004): `openDialog`, `confirmDialog`,
//! `typedConfirm`, `promptDialog`, `leaveDialog`/`confirmLeave`,
//! `closeDialogs`. Modale `<dialog class="dlg md-dialog">` mit Kopf
//! (Titel + ×), Körper, Fuß mit Knöpfen; Enter im Textfeld = Standard-Knopf;
//! Esc/× gesperrt, solange eine Knopf-Aktion läuft oder `lock()` wahr ist.
use crate::core::task::BoxFut;
use crate::ui::btn::Kind;
use lumen::{Signal, View};
use std::rc::Rc;

/// Steuerung eines offenen Dialogs (für Knopf-Aktionen und `on_open`).
#[derive(Clone)]
pub struct DialogCtl {
    pub(crate) id: String,
}
impl DialogCtl {
    /// Schließen mit Ergebnis (`None` = cancel_value).
    pub fn close(&self, value: Option<String>) {
        todo!()
    }
    /// Das `<dialog>`-Element (z. B. zum Fokussieren darin).
    pub fn element(&self) -> Option<web_sys::HtmlDialogElement> {
        todo!()
    }
}

pub struct DialogButton {
    pub label: String,
    /// Ergebnis bei Klick ohne `on_click`.
    pub value: Option<String>,
    pub kind: Kind,
    /// Links im Fuß (`left`).
    pub left: bool,
    /// Standard für Enter (sonst erster Filled-Knopf).
    pub default: bool,
    /// Gebunden an `disabled`.
    pub disabled: Option<Signal<bool>>,
    /// Text während der Aktion.
    pub busy_label: Option<String>,
    /// Async-Aktion; schließt selbst über `ctl.close(..)`, sonst bleibt der Dialog offen.
    pub on_click: Option<Rc<dyn Fn(DialogCtl) -> BoxFut<()>>>,
}
impl DialogButton {
    pub fn new(label: &str, value: Option<&str>, kind: Kind) -> Self {
        todo!()
    }
    pub fn left(self) -> Self {
        todo!()
    }
    pub fn default_btn(self) -> Self {
        todo!()
    }
    pub fn disabled(self, sig: Signal<bool>) -> Self {
        todo!()
    }
    pub fn busy_label(self, s: &str) -> Self {
        todo!()
    }
    pub fn on_click(self, f: impl Fn(DialogCtl) -> BoxFut<()> + 'static) -> Self {
        todo!()
    }
}

pub struct DialogSpec {
    pub title: String,
    pub body: View,
    pub buttons: Vec<DialogButton>,
    pub wide: bool,
    pub cancel_value: Option<String>,
    pub lock: Option<Rc<dyn Fn() -> bool>>,
    pub described_by: Option<String>,
    /// Nach `showModal()`; ohne `on_open` bekommt der erste Knopf den Fokus.
    pub on_open: Option<Box<dyn FnOnce(DialogCtl)>>,
}
impl DialogSpec {
    pub fn new(title: &str, body: View, buttons: Vec<DialogButton>) -> Self {
        todo!()
    }
}

/// Öffnet modal und löst mit dem Ergebnis auf.
pub async fn open_dialog(spec: DialogSpec) -> Option<String> {
    todo!()
}
/// Container, in den Dialoge eingehängt werden; einmal in der Shell.
pub fn host() -> View {
    todo!()
}
/// Alle offenen `dialog.dlg` schließen (beim Seitenwechsel).
pub fn close_all() {
    todo!()
}
pub async fn confirm(title: &str, message: &str, ok_label: &str, danger: bool) -> bool {
    todo!()
}
pub async fn confirm_view(title: &str, body: View, ok_label: &str, danger: bool) -> bool {
    todo!()
}
/// Bestätigen durch Abtippen von `word`.
pub async fn typed_confirm(title: &str, message: View, word: &str, ok_label: &str) -> bool {
    todo!()
}

#[derive(Clone, Default)]
pub struct PromptOpts {
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub mono: bool,
    pub hint: Option<String>,
    /// Standard "OK".
    pub ok_label: Option<String>,
    /// Fehlertext oder `None`; Standard: leer -> "Bitte einen Wert eingeben."
    pub validate: Option<Rc<dyn Fn(&str) -> Option<String>>>,
    /// Beim Öffnen nur den Dateinamen ohne Endung markieren.
    pub select_base: bool,
    pub intro: Option<String>,
    /// Async-Absenden; `Err(text)` bleibt im Dialog als Fehler stehen.
    pub submit: Option<Rc<dyn Fn(String) -> BoxFut<Result<(), String>>>>,
}
/// Eingabedialog; `Some(wert)` (getrimmt) oder `None`.
pub async fn prompt(title: &str, o: PromptOpts) -> Option<String> {
    todo!()
}
/// "Ungespeicherte Änderungen" -> `Some("discard"|"save")` oder `None`.
pub async fn leave_dialog() -> Option<String> {
    todo!()
}
/// `true` = darf weiter (nutzt `state::is_dirty`/`state::save_dirty`).
pub async fn confirm_leave() -> bool {
    todo!()
}
