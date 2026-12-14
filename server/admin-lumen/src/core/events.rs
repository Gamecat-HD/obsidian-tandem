//! Delegierte Events für alles, was Lumens `ElementBuilder` nicht kennt
//! (Lumen hat nur onclick/oninput/onsubmit). `install()` setzt einmalig
//! Capture-Listener am Dokument; `.on(Ev, f)` speichert `f` in einer Tabelle
//! und hängt `data-ev-<name>="<id>"` ans Element. Beim Event wird vom Ziel
//! aufwärts jedes Element mit passendem Attribut bedient (bis `stopPropagation`).
//! Nicht blubbernde Events (toggle, close, cancel, focusin/out als Ziel,
//! pointerleave, scroll, load, error) bedienen nur das Ziel selbst.
//! Handler werden über `region::on_cleanup` wieder entfernt.
use lumen::ElementBuilder;
use web_sys::Event;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ev {
    Click,
    Input,
    Change,
    KeyDown,
    FocusIn,
    FocusOut,
    Blur,
    DragEnter,
    DragOver,
    DragLeave,
    Drop,
    ContextMenu,
    Toggle,
    Close,
    Cancel,
    PointerDown,
    PointerMove,
    PointerLeave,
    Paste,
    Scroll,
    Load,
    Error,
}

impl Ev {
    /// DOM-Eventname, z. B. `"keydown"`.
    pub fn name(self) -> &'static str {
        todo!()
    }
}

/// Einmal beim Start aufrufen.
pub fn install() {
    todo!()
}

pub trait On {
    /// Handler für `ev` an dieses Element hängen.
    fn on(self, ev: Ev, f: impl Fn(&Event) + 'static) -> Self;
}
impl On for ElementBuilder {
    fn on(self, ev: Ev, f: impl Fn(&Event) + 'static) -> Self {
        todo!()
    }
}

/// `KeyboardEvent.key` (leer bei anderen Events).
pub fn key(ev: &Event) -> String {
    todo!()
}
/// Strg/Meta/Alt/Shift gedrückt? `(ctrl, meta, alt, shift)`.
pub fn modifiers(ev: &Event) -> (bool, bool, bool, bool) {
    todo!()
}
/// `isComposing` bei Tastatur-Events.
pub fn is_composing(ev: &Event) -> bool {
    todo!()
}
/// Wert des Ziels (input, textarea, select), sonst leer.
pub fn target_value(ev: &Event) -> String {
    todo!()
}
/// `checked` eines Checkbox-/Radio-Ziels.
pub fn target_checked(ev: &Event) -> bool {
    todo!()
}
/// Ziel als Element.
pub fn target_el(ev: &Event) -> Option<web_sys::Element> {
    todo!()
}
/// `(clientX, clientY)` bei Maus-/Pointer-Events.
pub fn client_xy(ev: &Event) -> (f64, f64) {
    todo!()
}
/// Dateien aus `drop`/`change` (`dataTransfer.files` bzw. `input.files`).
pub fn files(ev: &Event) -> Vec<web_sys::File> {
    todo!()
}
/// Enthält `dataTransfer.types` den Eintrag `"Files"`?
pub fn has_files(ev: &Event) -> bool {
    todo!()
}
