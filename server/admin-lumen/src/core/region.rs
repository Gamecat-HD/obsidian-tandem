//! Dynamische Bereiche ohne Lumen-Änderung: Lumens Keyed List mit höchstens
//! einem Eintrag. Ein neuer Schlüssel ersetzt den Bereich; Lumen entfernt die
//! alten Knoten samt Bindungen. Zusätzlich räumt `Region` auf, was die App
//! selbst angelegt hat (Lumen-`Scope`, Cleanup-Liste mit Event-Handlern,
//! Timern, inneren Regionen, `Alive`-Tokens).
use lumen::{Signal, View};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub struct Region {
    pub(crate) inner: Rc<RegionInner>,
}
pub(crate) struct RegionInner {}

impl Region {
    /// Neue, leere Region. Wird sie innerhalb eines anderen Region-Inhalts
    /// erzeugt, meldet sie ihr `clear` bei dessen Cleanup an (innere Regionen
    /// sterben mit dem äußeren Inhalt).
    pub fn new() -> Self {
        todo!()
    }
    /// Platzhalter für den Baum; genau einmal einsetzen.
    pub fn view(&self) -> View {
        todo!()
    }
    /// Inhalt ersetzen. `build` läuft in einem frischen Lumen-`Scope` und
    /// einem frischen Cleanup-Rahmen (Effekte, `on_cleanup`, `alive()` und
    /// Bindungen gehören dem neuen Inhalt). Danach wird der alte Inhalt
    /// entsorgt. DOM ist bei Rückkehr aktualisiert (außer wenn aus einem
    /// laufenden Effekt aufgerufen; dann direkt nach dessen Ende).
    pub fn set(&self, build: impl FnOnce() -> View) {
        todo!()
    }
    /// Kurzform für `set(|| v)`.
    pub fn set_view(&self, v: View) {
        todo!()
    }
    /// Inhalt entfernen und aufräumen.
    pub fn clear(&self) {
        todo!()
    }
}

impl Default for Region {
    fn default() -> Self {
        Self::new()
    }
}

/// Aufräumfunktion für den Inhalt, der gerade gebaut wird (innerster
/// `Region::set`). Ohne Rahmen (App-Wurzel) läuft sie nie.
pub fn on_cleanup(f: impl FnOnce() + 'static) {
    todo!()
}

/// Wird `false`, sobald der Inhalt, in dem es erzeugt wurde, aufgeräumt ist.
/// Nach jedem `.await` prüfen, bevor man Ergebnisse anzeigt.
#[derive(Clone)]
pub struct Alive(pub(crate) Rc<Cell<bool>>);
impl Alive {
    pub fn get(&self) -> bool {
        self.0.get()
    }
}
/// `Alive` für den aktuellen Inhalt (ohne Rahmen: immer `true`).
pub fn alive() -> Alive {
    todo!()
}

/// Bereich, der sich bei jeder Änderung von `sig` neu baut. Der erste Bau ist
/// synchron; spätere über `dom::defer`, damit Signal-Lesungen im Builder
/// nicht vom Effekt verfolgt werden. Der Effekt gehört dem aktuellen Inhalt.
pub fn show<T: Clone + PartialEq + 'static>(sig: &Signal<T>, build: impl Fn(T) -> View + 'static) -> View {
    todo!()
}
/// Inhalt nur, solange `sig` wahr ist.
pub fn show_if(sig: &Signal<bool>, build: impl Fn() -> View + 'static) -> View {
    todo!()
}
