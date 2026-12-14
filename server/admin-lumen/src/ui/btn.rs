//! Knöpfe im Material-Look (Klassen `md-btn md-btn-*` aus Lumen) mit
//! Signal-Zustand für Text und `disabled`. Ersetzt `busy()` und die
//! Knopf-Rückmeldung von `copyText()` aus app.js.
use crate::core::task::BoxFut;
use lumen::{Signal, View};
use std::future::Future;

/// JS-Klassen -> Material: `primary` = Filled, `btn` (Standard) = Tonal,
/// `ghost` = Text, Outlined = Outlined, `danger` = Outlined + `btn-danger`,
/// `danger solid` = Filled + `btn-danger`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    Filled,
    #[default]
    Tonal,
    Outlined,
    Text,
    Danger,
    DangerFilled,
}

#[derive(Clone, Default)]
pub struct BtnOpts {
    /// Klein (`btn-sm`).
    pub small: bool,
    /// Nur Symbol/Zeichen (`btn-icon`), z. B. "×" oder "…".
    pub icon: bool,
    /// Weitere Klassen.
    pub class: Option<String>,
    pub title: Option<String>,
    pub aria_label: Option<String>,
    /// `type="submit"` statt `button`.
    pub submit: bool,
    /// Zusätzliche Attribute (Name, Wert), z. B. `("aria-haspopup","menu")`.
    pub attrs: Vec<(String, String)>,
}

/// Knopf mit Zustand. `id` ist eindeutig (für Fokus).
#[derive(Clone)]
pub struct Btn {
    pub id: String,
    pub label: Signal<String>,
    pub disabled: Signal<bool>,
}
impl Btn {
    pub fn new(label: &str) -> Self {
        todo!()
    }
    /// `<button type=button id class=… disabled?>label</button>`.
    pub fn view(&self, kind: Kind, on_click: impl Fn() + 'static) -> View {
        todo!()
    }
    pub fn view_opts(&self, kind: Kind, opts: BtnOpts, on_click: impl Fn() + 'static) -> View {
        todo!()
    }
    pub fn set_label(&self, s: &str) {
        todo!()
    }
    pub fn set_disabled(&self, d: bool) {
        todo!()
    }
    /// Port von `busy()`: sperrt, zeigt optional `label`, wartet, stellt
    /// Text/Zustand wieder her und gibt den Fokus zurück, falls er auf dem
    /// Knopf lag.
    pub async fn busy<T>(&self, label: Option<&str>, fut: impl Future<Output = T>) -> T {
        todo!()
    }
    /// Wie `busy`, für mehrere Knöpfe (alle gesperrt, nur der erste zeigt `label`).
    pub async fn busy_all<T>(btns: &[Btn], label: Option<&str>, fut: impl Future<Output = T>) -> T {
        todo!()
    }
    /// Kopieren mit Rückmeldung am Knopf ("Kopiert" / "Nicht möglich" für 1,6 s).
    pub async fn copy(&self, text: &str) -> bool {
        todo!()
    }
}

/// Einfacher Knopf ohne Zustands-Handle.
pub fn button(label: &str, kind: Kind, on_click: impl Fn() + 'static) -> View {
    todo!()
}
pub fn button_opts(label: &str, kind: Kind, opts: BtnOpts, on_click: impl Fn() + 'static) -> View {
    todo!()
}
/// Link im Knopf-Look `<a class="md-btn …" href>`.
pub fn link_button(label: &str, href: &str, kind: Kind, opts: BtnOpts) -> View {
    todo!()
}
/// Kopier-Knopf: kopiert `text` beim Klick, Rückmeldung am Knopf (ohne Toast).
pub fn copy_button(label: &str, text: String, kind: Kind, opts: BtnOpts) -> View {
    todo!()
}
/// Klick-Handler, der eine async-Aktion mit `busy` am Knopf startet.
pub fn busy_click(btn: &Btn, label: Option<&'static str>, f: impl Fn() -> BoxFut<()> + 'static) -> impl Fn() + 'static {
    move || todo!()
}
