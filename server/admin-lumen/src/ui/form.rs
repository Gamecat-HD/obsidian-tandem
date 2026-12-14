//! Formularbausteine im App-Stil (Klassen `field`, `input`, `select`,
//! `hint`, `form-error`) mit Material-Farben.
use crate::core::http::ApiError;
use crate::core::task::BoxFut;
use lumen::{Signal, View};

#[derive(Clone, Default)]
pub struct InputOpts {
    /// "text" (Standard), "password", "search", "email", "number", "url".
    pub kind: Option<String>,
    pub placeholder: Option<String>,
    pub mono: bool,
    pub autocomplete: Option<String>,
    pub maxlength: Option<u32>,
    pub aria_label: Option<String>,
    pub aria_describedby: Option<String>,
    pub required: bool,
    pub inputmode: Option<String>,
    pub pattern: Option<String>,
    pub spellcheck_off: bool,
    pub class: Option<String>,
    /// Gebunden an `aria-invalid="true"`.
    pub invalid: Option<Signal<bool>>,
    pub disabled: Option<Signal<bool>>,
}
/// `<input id class="input">`, schreibt Eingaben in `value` zurück.
pub fn text_input(id: &str, value: Signal<String>, opts: InputOpts) -> View {
    todo!()
}
/// `<textarea id class="input">`, zweiseitig gebunden.
pub fn textarea(id: &str, value: Signal<String>, opts: InputOpts) -> View {
    todo!()
}
/// `<div class="field"><label for>label</label>{input}<span class="hint">…</span><div class="form-error" role="alert">{error}</div></div>`.
pub fn field(label: &str, input_id: &str, input: View, hint: Option<&str>, error: Option<Signal<String>>) -> View {
    todo!()
}
/// `<select class="select">`; `value` gebunden, `on_change` bei Auswahl.
pub fn select(id: &str, options: Vec<(String, String)>, value: Signal<String>, on_change: impl Fn(String) + 'static) -> View {
    todo!()
}
pub const ROLES: [&str; 3] = ["read", "write", "owner"];
pub const ROLE_HINT: &str = "Lesen: nur ansehen · Schreiben: bearbeiten · Verwalten: zusätzlich in Obsidian einladen";
/// "Verwalten" / "Schreiben" / "Lesen".
pub fn role_label(r: &str) -> String {
    todo!()
}
/// Rollenauswahl (`roleSelect`).
pub fn role_select(id: &str, value: Signal<String>, label: &str, on_change: impl Fn(String) + 'static) -> View {
    todo!()
}
/// Port von `commitSelect`: speichert erst die endgültige Wahl (700 ms nach
/// `change`, bei `blur` oder Enter), setzt bei Fehler zurück, `aria-busy`
/// während des Speicherns. `commit(neu, alt)`.
pub fn commit_select(
    id: &str,
    options: Vec<(String, String)>,
    initial: &str,
    label: &str,
    commit: impl Fn(String, String) -> BoxFut<Result<(), ApiError>> + 'static,
) -> View {
    todo!()
}
/// Echte Checkbox `<label class="check"><input type=checkbox>label</label>`, gebunden.
pub fn checkbox(id: &str, label: &str, checked: Signal<bool>, on_change: impl Fn(bool) + 'static) -> View {
    todo!()
}
/// Feld für 6-stellige Codes (`totpInput`): Ziffern, Leerzeichen beim Einfügen entfernen.
pub fn totp_input(id: &str, value: Signal<String>) -> View {
    todo!()
}
