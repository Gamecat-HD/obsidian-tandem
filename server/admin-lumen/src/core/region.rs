//! Dynamische Bereiche ohne Lumen-Änderung: Lumens Keyed List mit höchstens
//! einem Eintrag. Ein neuer Schlüssel ersetzt den Bereich; Lumen entfernt die
//! alten Knoten samt Bindungen. Zusätzlich räumt `Region` auf, was die App
//! selbst angelegt hat (Lumen-`Scope`, Cleanup-Liste mit Event-Handlern,
//! Timern, inneren Regionen, `Alive`-Tokens).
use lumen::{each_signal, signal, Effect, Signal, View};
use lumen_core::Scope;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

type Cleanup = Box<dyn FnOnce()>;
type Frame = Rc<RefCell<Vec<Cleanup>>>;

thread_local! {
    // Stapel der laufenden Cleanup-Rahmen (innerster zuletzt).
    static FRAMES: RefCell<Vec<Frame>> = RefCell::new(Vec::new());
}

fn current_frame() -> Option<Frame> {
    FRAMES.with(|s| s.borrow().last().cloned())
}

/// Hält einen Rahmen auf dem Stapel und nimmt ihn bei Drop wieder ab.
struct FrameGuard;

impl FrameGuard {
    fn push(frame: Frame) -> Self {
        FRAMES.with(|s| s.borrow_mut().push(frame));
        FrameGuard
    }
}

impl Drop for FrameGuard {
    fn drop(&mut self) {
        let popped = FRAMES.with(|s| s.borrow_mut().pop());
        drop(popped);
    }
}

fn run_cleanups(frame: Frame) {
    // Liste herausnehmen, damit die Closure-Aufrufe keinen Borrow halten.
    let list = {
        let mut b = frame.borrow_mut();
        std::mem::take(&mut *b)
    };
    for f in list.into_iter().rev() {
        f();
    }
}

struct Content {
    scope: Scope,
    cleanups: Frame,
}

#[derive(Clone)]
pub struct Region {
    pub(crate) inner: Rc<RegionInner>,
}
pub(crate) struct RegionInner {
    items: Signal<Vec<(String, View)>>,
    next_key: Cell<u64>,
    content: RefCell<Option<Content>>,
}

impl Drop for RegionInner {
    fn drop(&mut self) {
        // Letzte starke Referenz weg (z. B. Effekt-Closure vor dem
        // Cleanup-Rahmen gedroppt): Inhalt trotzdem entsorgen.
        let content = self.content.borrow_mut().take();
        self.items.set_always(Vec::new());
        if let Some(c) = content {
            c.scope.dispose();
            run_cleanups(c.cleanups);
        }
    }
}

impl Region {
    /// Neue, leere Region. Wird sie innerhalb eines anderen Region-Inhalts
    /// erzeugt, meldet sie ihr `clear` bei dessen Cleanup an (innere Regionen
    /// sterben mit dem äußeren Inhalt).
    pub fn new() -> Self {
        let inner = Rc::new(RegionInner {
            items: signal(Vec::new()),
            next_key: Cell::new(0),
            content: RefCell::new(None),
        });
        if let Some(frame) = current_frame() {
            let weak: Weak<RegionInner> = Rc::downgrade(&inner);
            frame.borrow_mut().push(Box::new(move || {
                if let Some(inner) = weak.upgrade() {
                    Region { inner }.clear();
                }
            }));
        }
        Region { inner }
    }
    /// Platzhalter für den Baum; genau einmal einsetzen.
    pub fn view(&self) -> View {
        each_signal(self.inner.items.clone())
    }
    /// Inhalt ersetzen. `build` läuft in einem frischen Lumen-`Scope` und
    /// einem frischen Cleanup-Rahmen (Effekte, `on_cleanup`, `alive()` und
    /// Bindungen gehören dem neuen Inhalt). Danach wird der alte Inhalt
    /// entsorgt. DOM ist bei Rückkehr aktualisiert (außer wenn aus einem
    /// laufenden Effekt aufgerufen; dann direkt nach dessen Ende).
    pub fn set(&self, build: impl FnOnce() -> View) {
        let old = self.inner.content.borrow_mut().take();
        let scope = Scope::new();
        let frame: Frame = Rc::new(RefCell::new(Vec::new()));
        let guard = FrameGuard::push(frame.clone());
        let key = format!("r-{}", self.inner.next_key.get());
        self.inner.next_key.set(self.inner.next_key.get() + 1);
        // Rahmen und Scope umfassen auch das Setzen des Signals: Lumen baut
        // die neuen Zeilen (und deren Bindungs-Effekte) synchron dabei.
        scope.run(|| {
            let view = build();
            self.inner.items.set_always(vec![(key, view)]);
        });
        drop(guard);
        // Neuen Inhalt zuerst merken, damit Cleanups erneut `set` rufen können.
        *self.inner.content.borrow_mut() = Some(Content {
            scope,
            cleanups: frame,
        });
        if let Some(old) = old {
            old.scope.dispose();
            run_cleanups(old.cleanups);
        }
    }
    /// Kurzform für `set(|| v)`.
    pub fn set_view(&self, v: View) {
        self.set(|| v);
    }
    /// Inhalt entfernen und aufräumen.
    pub fn clear(&self) {
        let old = self.inner.content.borrow_mut().take();
        self.inner.items.set_always(Vec::new());
        if let Some(old) = old {
            old.scope.dispose();
            run_cleanups(old.cleanups);
        }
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
    if let Some(frame) = current_frame() {
        frame.borrow_mut().push(Box::new(f));
    }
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
    if let Some(frame) = current_frame() {
        let flag = Rc::new(Cell::new(true));
        let f = flag.clone();
        frame.borrow_mut().push(Box::new(move || f.set(false)));
        Alive(flag)
    } else {
        Alive(Rc::new(Cell::new(true)))
    }
}

/// Statt `Effect::new` mit verworfenem Handle verwenden. Der Effekt lebt,
/// solange der aktuelle Inhalt lebt (Cleanup-Rahmen); ohne Rahmen (App-Wurzel)
/// für die Laufzeit der App. Bei Lumen-Scope-Besitz ist Drop des Handles
/// unschädlich, der Scope entsorgt den Effekt.
pub fn effect(f: impl FnMut() + 'static) {
    let handle = Effect::new(f);
    if current_frame().is_some() {
        on_cleanup(move || drop(handle));
    } else {
        std::mem::forget(handle);
    }
}

/// Bereich, der sich bei jeder Änderung von `sig` neu baut. Der erste Bau ist
/// synchron und läuft VOR dem Effekt, damit Signal-Lesungen im Builder nicht
/// vom Effekt verfolgt werden; spätere Bauten über `dom::defer`. Der Effekt
/// gehört dem aktuellen Inhalt.
pub fn show<T: Clone + PartialEq + 'static>(sig: &Signal<T>, build: impl Fn(T) -> View + 'static) -> View {
    let region = Region::new();
    let alive_tok = alive();
    let build: Rc<dyn Fn(T) -> View> = Rc::new(build);
    let weak = Rc::downgrade(&region.inner);
    let pending: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
    let scheduled = Rc::new(Cell::new(false));
    // Erster Bau außerhalb des Effekts: Builder-Signale werden nicht verfolgt.
    let initial = sig.get_untracked();
    {
        let b = build.clone();
        region.set(move || b(initial));
    }
    let mut first = true;
    {
        let sig = sig.clone();
        let alive_tok = alive_tok.clone();
        let weak = weak.clone();
        let pending = pending.clone();
        let scheduled = scheduled.clone();
        let build = build.clone();
        effect(move || {
            let val = sig.get();
            if first {
                first = false;
                return;
            }
            *pending.borrow_mut() = Some(val);
            if scheduled.replace(true) {
                return;
            }
            let pending = pending.clone();
            let scheduled = scheduled.clone();
            let alive_tok = alive_tok.clone();
            let weak = weak.clone();
            let build = build.clone();
            crate::core::dom::defer(move || {
                scheduled.set(false);
                let Some(inner) = weak.upgrade() else {
                    pending.borrow_mut().take();
                    return;
                };
                if !alive_tok.get() {
                    pending.borrow_mut().take();
                    return;
                }
                let Some(val) = pending.borrow_mut().take() else {
                    return;
                };
                Region { inner }.set(move || build(val));
            });
        });
    }
    region.view()
}
/// Inhalt nur, solange `sig` wahr ist.
pub fn show_if(sig: &Signal<bool>, build: impl Fn() -> View + 'static) -> View {
    let build: Rc<dyn Fn() -> View> = Rc::new(build);
    show(sig, move |on| {
        if on {
            build()
        } else {
            View::Empty
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_laeuft_lifo_und_setzt_alive() {
        let order: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
        let region = Region::new();
        let token = {
            let order = order.clone();
            let mut token = None;
            region.set(|| {
                let a = alive();
                token = Some(a);
                let o1 = order.clone();
                on_cleanup(move || o1.borrow_mut().push("a"));
                let o2 = order.clone();
                on_cleanup(move || o2.borrow_mut().push("b"));
                View::Text("x".into())
            });
            token
        };
        let token = token.expect("Token im Inhalt erzeugt");
        assert!(token.get());
        assert!(order.borrow().is_empty());
        region.clear();
        assert!(!token.get());
        assert_eq!(&*order.borrow(), &["b", "a"]);
    }

    #[test]
    fn set_baut_neu_vor_altem_cleanup() {
        let log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
        let region = Region::new();
        {
            let log = log.clone();
            region.set(|| {
                log.borrow_mut().push("build1");
                let l = log.clone();
                on_cleanup(move || l.borrow_mut().push("cleanup1"));
                View::Text("1".into())
            });
        }
        {
            let log = log.clone();
            region.set(|| {
                log.borrow_mut().push("build2");
                let l = log.clone();
                on_cleanup(move || l.borrow_mut().push("cleanup2"));
                View::Text("2".into())
            });
        }
        assert_eq!(&*log.borrow(), &["build1", "build2", "cleanup1"]);
        region.clear();
        assert_eq!(
            &*log.borrow(),
            &["build1", "build2", "cleanup1", "cleanup2"]
        );
    }

    #[test]
    fn innere_region_stirbt_mit_aeusserem_inhalt() {
        let cleared = Rc::new(Cell::new(false));
        let inner_slot: Rc<RefCell<Option<Region>>> = Rc::new(RefCell::new(None));
        let outer = Region::new();
        {
            let inner_slot = inner_slot.clone();
            let cleared = cleared.clone();
            outer.set(move || {
                let ir = Region::new();
                let slot = inner_slot.clone();
                let c = cleared.clone();
                ir.set(move || {
                    let c = c.clone();
                    on_cleanup(move || c.set(true));
                    View::Text("innen".into())
                });
                *slot.borrow_mut() = Some(ir);
                View::Text("aussen".into())
            });
        }
        assert!(!cleared.get());
        outer.clear();
        assert!(cleared.get());
        assert!(inner_slot.borrow().is_some());
    }

    #[test]
    fn inner_region_im_effekt_wird_trotzdem_aufgeraeumt() {
        let cleared = Rc::new(Cell::new(false));
        let outer = Region::new();
        {
            let cleared = cleared.clone();
            outer.set(move || {
                let inner = Region::new();
                inner.set({
                    let c = cleared.clone();
                    move || {
                        on_cleanup(move || c.set(true));
                        View::Empty
                    }
                });
                // Effekt hält die einzige starke Referenz auf die innere Region.
                let keep = inner.clone();
                let _e = Effect::new(move || {
                    let _ = &keep;
                });
                View::Empty
            });
        }
        assert!(!cleared.get());
        outer.clear();
        assert!(cleared.get());
    }

    #[test]
    fn show_builder_verfolgt_fremdes_signal_nicht() {
        let driver = signal(0u32);
        let foreign = signal(0u32);
        let builds = Rc::new(Cell::new(0usize));
        let _view = show(&driver, {
            let foreign = foreign.clone();
            let builds = builds.clone();
            move |_| {
                let _ = foreign.get();
                builds.set(builds.get() + 1);
                View::Text("x".into())
            }
        });
        assert_eq!(builds.get(), 1);
        foreign.set(1);
        foreign.set(2);
        assert_eq!(builds.get(), 1);
    }

    #[test]
    fn effect_ohne_rahmen_lebt_weiter() {
        let s = signal(0u32);
        let runs = Rc::new(Cell::new(0usize));
        effect({
            let s = s.clone();
            let runs = runs.clone();
            move || {
                let _ = s.get();
                runs.set(runs.get() + 1);
            }
        });
        assert_eq!(runs.get(), 1);
        s.set(1);
        assert_eq!(runs.get(), 2);
    }

    #[test]
    fn effect_stirbt_mit_cleanup_rahmen() {
        let s = signal(0u32);
        let runs = Rc::new(Cell::new(0usize));
        let frame: Frame = Rc::new(RefCell::new(Vec::new()));
        {
            let _g = FrameGuard::push(frame.clone());
            effect({
                let s = s.clone();
                let runs = runs.clone();
                move || {
                    let _ = s.get();
                    runs.set(runs.get() + 1);
                }
            });
        }
        assert_eq!(runs.get(), 1);
        run_cleanups(frame);
        s.set(1);
        assert_eq!(runs.get(), 1);
    }

    #[test]
    fn ohne_rahmen_ist_alive_immer_wahr() {
        let token = alive();
        assert!(token.get());
        // on_cleanup ohne Rahmen wird nicht ausgeführt (Closure wird verworfen).
        let ran = Rc::new(Cell::new(false));
        let r = ran.clone();
        on_cleanup(move || r.set(true));
        assert!(!ran.get());
    }
}
