//! Dynamische Bereiche ohne Lumen-Änderung: Lumens Keyed List mit höchstens
//! einem Eintrag. Ein neuer Schlüssel ersetzt den Bereich; Lumen entfernt die
//! alten Knoten samt Bindungen. Zusätzlich räumt `Region` auf, was die App
//! selbst angelegt hat (Lumen-`Scope`, Cleanup-Liste mit Event-Handlern,
//! Timern, inneren Regionen, `Alive`-Tokens).
//!
//! Async-Seiten bauen ihren Inhalt über `owner()` + `in_owner(&owner, fut)`
//! (jeder Poll läuft im Rahmen und Lumen-Scope des Owners) und setzen ihn mit
//! `Region::set_owned(owner, view)` ein. `OwnerHandle` aus
//! `current_owner_handle()` trägt denselben Rahmen/Scope in spätere Callbacks
//! (z. B. `dom::defer` oder Timer), damit dort angelegte Listener und Effekte
//! dem Inhalt gehören und mit ihm entsorgt werden.
use lumen::{each_signal, signal, Effect, Signal, View};
use lumen_core::Scope;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::{Rc, Weak};

type Cleanup = Box<dyn FnOnce()>;
type Frame = Rc<RefCell<Vec<Cleanup>>>;

struct StackFrame {
    frame: Frame,
    scope: Option<Scope>,
}

thread_local! {
    // Stapel der laufenden Cleanup-Rahmen (innerster zuletzt).
    static FRAMES: RefCell<Vec<StackFrame>> = RefCell::new(Vec::new());
}

fn current_frame() -> Option<Frame> {
    FRAMES.with(|s| s.borrow().last().map(|e| e.frame.clone()))
}

/// Hält einen Rahmen auf dem Stapel und nimmt ihn bei Drop wieder ab.
struct FrameGuard;

impl FrameGuard {
    fn push(frame: Frame) -> Self {
        FRAMES.with(|s| {
            s.borrow_mut().push(StackFrame { frame, scope: None });
        });
        FrameGuard
    }
    fn push_scoped(frame: Frame, scope: Scope) -> Self {
        FRAMES.with(|s| {
            s.borrow_mut().push(StackFrame {
                frame,
                scope: Some(scope),
            });
        });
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
    if list.is_empty() {
        return;
    }
    // Cleanups laufen ohne umgebenden Rahmen, damit sie nicht versehentlich
    // an den noch aktiven äußeren Inhalt andocken.
    struct Restore(Vec<StackFrame>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let saved = std::mem::take(&mut self.0);
            FRAMES.with(|s| *s.borrow_mut() = saved);
        }
    }
    let saved = FRAMES.with(|s| std::mem::take(&mut *s.borrow_mut()));
    let _restore = Restore(saved);
    for f in list.into_iter().rev() {
        f();
    }
}

/// Vorbereiteter Besitzer für asynchron gebaute Inhalte: eigener Lumen-Scope
/// und Cleanup-Rahmen. Wird er nicht per `Region::set_owned` übernommen oder
/// mit `discard` verworfen, räumt `Drop` auf.
pub struct Owner {
    scope: Scope,
    frame: Frame,
    consumed: Cell<bool>,
}

/// Neuer leerer Besitzer (frischer Scope, frischer Cleanup-Rahmen).
pub fn owner() -> Owner {
    Owner {
        scope: Scope::new(),
        frame: Rc::new(RefCell::new(Vec::new())),
        consumed: Cell::new(false),
    }
}

impl Owner {
    /// Führt `f` mit diesem Rahmen auf dem FRAMES-Stapel und innerhalb
    /// `self.scope.run(..)` aus.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        self.scope.run(|| {
            let _guard = FrameGuard::push_scoped(self.frame.clone(), self.scope.clone());
            f()
        })
    }
    fn dispose(&self) {
        if !self.consumed.replace(true) {
            self.scope.dispose();
            run_cleanups(self.frame.clone());
        }
    }
    /// Besitzer samt Inhalt entsorgen (Scope und Cleanups).
    pub fn discard(self) {
        self.dispose();
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.dispose();
    }
}

/// Führt jeden Poll von `fut` im Rahmen/Scope von `owner` aus. So gehören alle
/// synchronen Teile des Futures (Views, `show`, `effect`, `on_cleanup`,
/// `alive()`, `Region::new`, Lumen-Effekte) dem Besitzer.
pub fn in_owner<F: Future>(owner: &Owner, fut: F) -> impl Future<Output = F::Output> {
    let scope = owner.scope.clone();
    let frame = owner.frame.clone();
    let mut inner = Box::pin(fut);
    std::future::poll_fn(move |cx| {
        scope.run(|| {
            let _guard = FrameGuard::push_scoped(frame.clone(), scope.clone());
            inner.as_mut().poll(cx)
        })
    })
}

/// Handle auf den aktuellen Inhalts-Owner (Scope und Cleanup-Rahmen) für
/// spätere Callbacks. `run` führt den Callback nur aus, solange der Inhalt
/// noch lebt.
#[derive(Clone)]
pub struct OwnerHandle {
    frame: Frame,
    scope: Option<Scope>,
}

/// Handle für den aktuell laufenden Cleanup-Rahmen; `None` außerhalb eines
/// Inhalts (z. B. App-Wurzel).
pub fn current_owner_handle() -> Option<OwnerHandle> {
    FRAMES.with(|s| {
        s.borrow().last().map(|e| OwnerHandle {
            frame: e.frame.clone(),
            scope: e.scope.clone(),
        })
    })
}

impl OwnerHandle {
    /// Führt `f` im gemerkten Scope/Rahmen aus; `None`, wenn der Inhalt
    /// bereits entsorgt ist.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        if let Some(scope) = &self.scope {
            if scope.is_disposed() {
                return None;
            }
            return Some(scope.run(|| {
                let _guard = FrameGuard::push_scoped(self.frame.clone(), scope.clone());
                f()
            }));
        }
        let _guard = FrameGuard::push(self.frame.clone());
        Some(f())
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
    // Cleanups, die an der Region selbst hängen (z. B. show-Effekt).
    lifetime: Frame,
    // Zähler für verschachtelte set/clear-Aufrufe.
    generation: Cell<u64>,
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
        run_cleanups(self.lifetime.clone());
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
            lifetime: Rc::new(RefCell::new(Vec::new())),
            generation: Cell::new(0),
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
    fn next_generation(&self) -> u64 {
        let g = self.inner.generation.get().wrapping_add(1);
        self.inner.generation.set(g);
        g
    }
    fn push_lifetime(&self, f: impl FnOnce() + 'static) {
        self.inner.lifetime.borrow_mut().push(Box::new(f));
    }
    /// Inhalt ersetzen. `build` läuft in einem frischen Lumen-`Scope` und
    /// einem frischen Cleanup-Rahmen (Effekte, `on_cleanup`, `alive()` und
    /// Bindungen gehören dem neuen Inhalt). Danach wird der alte Inhalt
    /// entsorgt. DOM ist bei Rückkehr aktualisiert (außer wenn aus einem
    /// laufenden Effekt aufgerufen; dann direkt nach dessen Ende).
    pub fn set(&self, build: impl FnOnce() -> View) {
        let old = self.inner.content.borrow_mut().take();
        let my_gen = self.next_generation();
        let scope = Scope::new();
        let frame: Frame = Rc::new(RefCell::new(Vec::new()));
        let key = format!("r-{}", self.inner.next_key.get());
        self.inner.next_key.set(self.inner.next_key.get() + 1);
        // Scope umfasst build und das Setzen des Signals (Lumen baut die
        // neuen Zeilen samt Bindungs-Effekten synchron dabei). Der Rahmen
        // gilt nur für build; fremde, durch das Signal ausgelöste Effekte
        // sollen nicht am neuen Inhalt andocken.
        let view = scope.run(|| {
            let guard = FrameGuard::push_scoped(frame.clone(), scope.clone());
            let view = build();
            drop(guard);
            view
        });
        // Reentranter set/clear während build(): verdrängten Inhalt
        // übernehmen und später regulär mit Cleanups entsorgen.
        let mut displaced = Vec::new();
        if self.inner.generation.get() != my_gen {
            if let Some(c) = self.inner.content.borrow_mut().take() {
                displaced.push(c);
            }
        }
        // Alte/verdrängte Scopes vor dem Signal-Set entsorgen, damit keine
        // alten Bindungs-Effekte mehr laufen, während neue Zeilen bauen.
        if let Some(c) = &old {
            c.scope.dispose();
        }
        for c in &displaced {
            c.scope.dispose();
        }
        let signal_scope = scope.clone();
        // Neuen Inhalt vor dem Signal-Set merken, damit reentrante set/clear
        // aus Effekten den neuen Inhalt sehen und dessen Cleanups laufen.
        *self.inner.content.borrow_mut() = Some(Content {
            scope,
            cleanups: frame,
        });
        let gen_before_signal = self.inner.generation.get();
        signal_scope.run(|| {
            self.inner.items.set_always(vec![(key, view)]);
        });
        // Hat ein Effekt während des Signal-Sets erneut set/clear gerufen,
        // gehört der Slot jetzt dem inneren Aufruf (dieser hat unseren
        // Inhalt bereits regulär entsorgt).
        let _reentrant_signal = self.inner.generation.get() != gen_before_signal;
        // Cleanups erst nach dem Entfernen des alten Inhalts; der neue
        // Inhalt steht bereits im Slot, falls ein Cleanup erneut `set` ruft.
        for c in displaced.into_iter().chain(old.into_iter()) {
            run_cleanups(c.cleanups);
        }
    }
    /// Wie `set`, übernimmt aber Scope und Cleanup-Rahmen aus einem bereits
    /// gebauten [`Owner`] statt neue anzulegen.
    pub fn set_owned(&self, owner: Owner, view: View) {
        let old = self.inner.content.borrow_mut().take();
        self.next_generation();
        let scope = owner.scope.clone();
        let frame = owner.frame.clone();
        owner.consumed.set(true);
        let key = format!("r-{}", self.inner.next_key.get());
        self.inner.next_key.set(self.inner.next_key.get() + 1);
        // Alten Scope vor dem Signal-Set entsorgen, damit keine alten
        // Bindungs-Effekte mehr laufen, während neue Zeilen bauen.
        if let Some(c) = &old {
            c.scope.dispose();
        }
        let signal_scope = scope.clone();
        *self.inner.content.borrow_mut() = Some(Content {
            scope,
            cleanups: frame,
        });
        let gen_before_signal = self.inner.generation.get();
        signal_scope.run(|| {
            self.inner.items.set_always(vec![(key, view)]);
        });
        // Wie in `set`: Ein Effekt während des Signal-Sets kann den Slot
        // bereits regulär übernommen und unseren Inhalt entsorgt haben.
        let _reentrant_signal = self.inner.generation.get() != gen_before_signal;
        if let Some(old) = old {
            run_cleanups(old.cleanups);
        }
    }
    /// Kurzform für `set(|| v)`.
    pub fn set_view(&self, v: View) {
        self.set(|| v);
    }
    /// Inhalt entfernen und aufräumen.
    pub fn clear(&self) {
        self.next_generation();
        let old = self.inner.content.borrow_mut().take();
        if let Some(c) = &old {
            c.scope.dispose();
        }
        self.inner.items.set_always(Vec::new());
        if let Some(old) = old {
            run_cleanups(old.cleanups);
        }
        run_cleanups(self.inner.lifetime.clone());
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

#[cfg(test)]
fn defer_rebuild(f: impl FnOnce() + 'static) {
    // Nativ gibt es keinen Microtask; Tests bauen synchron in einem
    // Wegwerf-Effekt neu, damit Builder-Signale nicht am äußeren Effekt hängen.
    let mut f = Some(f);
    let handle = Effect::new(move || {
        if let Some(f) = f.take() {
            f();
        }
    });
    drop(handle);
}

#[cfg(not(test))]
fn defer_rebuild(f: impl FnOnce() + 'static) {
    crate::core::dom::defer(f);
}

/// Bereich, der sich bei jeder Änderung von `sig` neu baut. Der erste Bau ist
/// synchron und läuft VOR dem Effekt, damit Signal-Lesungen im Builder nicht
/// vom Effekt verfolgt werden; spätere Bauten über `dom::defer`. Der Effekt
/// gehört dem aktuellen Inhalt.
pub fn show<T: Clone + PartialEq + 'static>(sig: &Signal<T>, build: impl Fn(T) -> View + 'static) -> View {
    let region = Region::new();
    let flag = Rc::new(Cell::new(true));
    let alive_tok = Alive(flag.clone());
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
    let keep = region.clone();
    {
        let sig = sig.clone();
        let alive_tok = alive_tok.clone();
        let weak = weak.clone();
        let pending = pending.clone();
        let scheduled = scheduled.clone();
        let build = build.clone();
        let handle = Effect::new(move || {
            // Starke Region-Referenz: die Region lebt so lange wie der Effekt.
            let _keep = &keep;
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
            defer_rebuild(move || {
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
        // Effekt-Handle und Alive-Token hängen an der Region selbst, nicht
        // am zufällig aktiven Cleanup-Rahmen.
        region.push_lifetime(move || drop(handle));
        region.push_lifetime(move || flag.set(false));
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

    fn items_of(view: &View) -> Vec<(String, View)> {
        match view {
            View::KeyedList(sig) => sig.get_untracked(),
            _ => panic!("show liefert KeyedList"),
        }
    }

    #[test]
    fn show_haelt_region_am_leben_und_baut_neu() {
        let driver = signal(0u32);
        let builds = Rc::new(Cell::new(0u32));
        let view = show(&driver, {
            let builds = builds.clone();
            move |v| {
                builds.set(builds.get() + 1);
                View::Text(format!("wert-{v}"))
            }
        });
        assert_eq!(builds.get(), 1);
        let items = items_of(&view);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].0, "r-0");
        driver.set(1);
        assert_eq!(builds.get(), 2);
        let items = items_of(&view);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].0, "r-1");
    }

    #[test]
    fn show_builder_verfolgt_fremdes_signal_auch_nach_neubau_nicht() {
        let driver = signal(0u32);
        let foreign = signal(0u32);
        let builds = Rc::new(Cell::new(0u32));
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
        driver.set(1);
        assert_eq!(builds.get(), 2);
        foreign.set(1);
        assert_eq!(builds.get(), 2);
    }

    #[test]
    fn show_region_stirbt_mit_aeusserem_inhalt() {
        let outer = Region::new();
        let driver = signal(0u32);
        let builds = Rc::new(Cell::new(0u32));
        outer.set({
            let builds = builds.clone();
            let driver = driver.clone();
            move || {
                let b = builds.clone();
                show(&driver, move |_| {
                    b.set(b.get() + 1);
                    View::Text("x".into())
                });
                View::Text("aussen".into())
            }
        });
        assert_eq!(builds.get(), 1);
        driver.set(1);
        assert_eq!(builds.get(), 2);
        outer.clear();
        driver.set(2);
        assert_eq!(builds.get(), 2);
    }

    #[test]
    fn reentrant_set_waehrend_build_entsorgt_verdraengten_inhalt() {
        let region = Region::new();
        let log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
        {
            let log = log.clone();
            let r = region.clone();
            region.set(move || {
                log.borrow_mut().push("outer-build");
                let log2 = log.clone();
                r.set(move || {
                    log2.borrow_mut().push("inner-build");
                    let l = log2.clone();
                    on_cleanup(move || l.borrow_mut().push("inner-cleanup"));
                    View::Text("innen".into())
                });
                let l = log.clone();
                on_cleanup(move || l.borrow_mut().push("outer-cleanup"));
                View::Text("aussen".into())
            });
        }
        assert_eq!(
            &*log.borrow(),
            &["outer-build", "inner-build", "inner-cleanup"]
        );
        assert_eq!(region.inner.items.get_untracked().len(), 1);
        region.clear();
        assert_eq!(
            &*log.borrow(),
            &[
                "outer-build",
                "inner-build",
                "inner-cleanup",
                "outer-cleanup"
            ]
        );
    }

    #[test]
    fn cleanups_laufen_ohne_umgebenden_rahmen() {
        let region = Region::new();
        let slot: Rc<RefCell<Option<Alive>>> = Rc::new(RefCell::new(None));
        let frame: Frame = Rc::new(RefCell::new(Vec::new()));
        let _g = FrameGuard::push(frame.clone());
        {
            let slot = slot.clone();
            region.set(move || {
                let slot = slot.clone();
                on_cleanup(move || {
                    *slot.borrow_mut() = Some(alive());
                });
                View::Empty
            });
        }
        region.clear();
        let token = slot.borrow_mut().take().expect("alive im Cleanup");
        assert!(token.get());
        run_cleanups(frame);
        assert!(token.get());
    }

    #[test]
    fn signal_set_zeigt_fremden_effekten_nicht_den_neuen_rahmen() {
        let region = Region::new();
        let tokens: Rc<RefCell<Vec<Alive>>> = Rc::new(RefCell::new(Vec::new()));
        let _handle = Effect::new({
            let items = region.inner.items.clone();
            let tokens = tokens.clone();
            move || {
                let _ = items.get();
                tokens.borrow_mut().push(alive());
            }
        });
        region.set(|| View::Text("a".into()));
        let first_set_token = tokens.borrow().last().cloned().expect("Effekt lief");
        region.set(|| View::Text("b".into()));
        assert!(first_set_token.get());
    }

    fn block_on<F: std::future::Future>(fut: F) -> F::Output {
        use std::task::{Context, Poll, Wake, Waker};
        struct NoopWake;
        impl Wake for NoopWake {
            fn wake(self: std::sync::Arc<Self>) {}
        }
        let waker = Waker::from(std::sync::Arc::new(NoopWake));
        let mut cx = Context::from_waker(&waker);
        let mut fut = Box::pin(fut);
        loop {
            match fut.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => {}
            }
        }
    }

    #[test]
    fn in_owner_cleanup_erst_nach_set_owned_und_ersetzen() {
        let region = Region::new();
        let log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
        let owner = owner();
        let view = {
            let log = log.clone();
            block_on(in_owner(&owner, async move {
                log.borrow_mut().push("build");
                let l = log.clone();
                on_cleanup(move || l.borrow_mut().push("cleanup"));
                View::Text("x".into())
            }))
        };
        assert_eq!(&*log.borrow(), &["build"]);
        region.set_owned(owner, view);
        assert_eq!(&*log.borrow(), &["build"]);
        assert_eq!(region.inner.items.get_untracked().len(), 1);
        region.set(|| View::Text("y".into()));
        assert_eq!(&*log.borrow(), &["build", "cleanup"]);
    }

    #[test]
    fn owner_discard_fuehrt_cleanups_aus() {
        let ran = Rc::new(Cell::new(false));
        let owner = owner();
        owner.run(|| {
            let r = ran.clone();
            on_cleanup(move || r.set(true));
        });
        assert!(!ran.get());
        owner.discard();
        assert!(ran.get());
    }

    #[test]
    fn owner_drop_ohne_uebergabe_raeumt_auf() {
        let ran = Rc::new(Cell::new(false));
        {
            let owner = owner();
            owner.run(|| {
                let r = ran.clone();
                on_cleanup(move || r.set(true));
            });
        }
        assert!(ran.get());
    }

    #[test]
    fn owner_handle_nach_entsorgung_nicht_ausgefuehrt() {
        let region = Region::new();
        let owner = owner();
        let ran = Rc::new(Cell::new(false));
        let (view, handle) = {
            let ran = ran.clone();
            block_on(in_owner(&owner, async move {
                let handle = current_owner_handle().expect("Handle im Owner");
                let r = ran.clone();
                assert_eq!(handle.run(move || r.set(true)), Some(()));
                (View::Text("x".into()), handle)
            }))
        };
        assert!(ran.get());
        ran.set(false);
        region.set_owned(owner, view);
        let r = ran.clone();
        assert_eq!(handle.run(move || r.set(true)), Some(()));
        assert!(ran.get());
        ran.set(false);
        region.clear();
        let r = ran.clone();
        assert_eq!(handle.run(move || r.set(true)), None);
        assert!(!ran.get());
    }
}
