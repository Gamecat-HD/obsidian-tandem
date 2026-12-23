//! Dynamische Bereiche: ein `dyn_view`, das einen einzelnen Slot liest. Ein
//! neuer Inhalt ersetzt den Bereich; Lumivy entfernt die alten Knoten samt
//! Bindungen. Zusätzlich räumt `Region` auf, was die App selbst angelegt hat
//! (Lumivy-`Scope` für Event-Handler, Timer, innere Regionen, `Alive`-Tokens).
//!
//! Async-Seiten bauen ihren Inhalt über `owner()` + `in_owner(&owner, fut)`
//! (jeder Poll läuft im Lumivy-Scope des Owners) und setzen ihn mit
//! `Region::set_owned(owner, view)` ein. `OwnerHandle` aus
//! `current_owner_handle()` trägt denselben Scope in spätere Callbacks
//! (z. B. `dom::defer` oder Timer), damit dort angelegte Listener und Effekte
//! dem Inhalt gehören und mit ihm entsorgt werden.
use lumivy::{dyn_view, fragment, signal, Scope, Signal, View};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::{Rc, Weak};

thread_local! {
    // Zählt laufende Scope-Entsorgungen; Cleanups sollen nicht am äußeren
    // Inhalt andocken (entspricht dem früheren leeren Rahmenstapel).
    static DISPOSING: Cell<u32> = const { Cell::new(0) };
}

fn is_disposing() -> bool {
    DISPOSING.try_with(|d| d.get() > 0).unwrap_or(false)
}

struct SuspendDisposing(Option<u32>);
impl Drop for SuspendDisposing {
    fn drop(&mut self) {
        if let Some(prev) = self.0 {
            let _ = DISPOSING.try_with(|d| d.set(prev));
        }
    }
}

fn suspend_disposing() -> SuspendDisposing {
    let prev = DISPOSING
        .try_with(|d| {
            let prev = d.get();
            d.set(0);
            prev
        })
        .ok();
    SuspendDisposing(prev)
}

// Explizites Betreten eines frischen/übernommenen Scopes: dort dürfen
// Cleanups wieder an den Scope andocken.
fn run_in_scope<R>(scope: Scope, f: impl FnOnce() -> R) -> R {
    let _suspend = suspend_disposing();
    scope.run(f)
}

struct ResumeDisposing;
impl Drop for ResumeDisposing {
    fn drop(&mut self) {
        let _ = DISPOSING.try_with(|d| d.set(d.get().saturating_sub(1)));
    }
}

// LUMIVY-LÜCKE: Scope::dispose gibt Signale nicht frei (Lumivy: „Signals
// created inside remain readable“, nur dispose_all gibt frei). Jede Seite und
// jede Region lässt ihre Signale bis zum Neuladen im Speicher; dispose_all
// wäre wegen möglicher Use-after-free (globale/überlebende Signale) unsicher
// und wird bewusst nicht verwendet (Entscheidung Koordinator, Messung Welle E).
fn dispose_scope(scope: Scope) {
    if DISPOSING
        .try_with(|d| {
            d.set(d.get().saturating_add(1));
        })
        .is_ok()
    {
        let _resume = ResumeDisposing;
        scope.dispose();
    } else {
        scope.dispose();
    }
}

fn add_cleanup(f: impl FnOnce() + 'static) {
    if is_disposing() {
        drop(f);
        return;
    }
    match lumivy::current_scope() {
        Some(scope) => scope.on_cleanup(f),
        None => drop(f),
    }
}

/// Vorbereiteter Besitzer für asynchron gebaute Inhalte: eigener Lumivy-Scope.
/// Wird er nicht per `Region::set_owned` übernommen oder mit `discard`
/// verworfen, räumt `Drop` auf.
pub struct Owner {
    scope: Scope,
    consumed: Cell<bool>,
}

/// Neuer leerer Besitzer (frischer Scope).
pub fn owner() -> Owner {
    Owner {
        scope: Scope::new(),
        consumed: Cell::new(false),
    }
}

impl Owner {
    /// Führt `f` in diesem Scope aus.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        run_in_scope(self.scope, f)
    }
    fn dispose(&self) {
        if !self.consumed.replace(true) {
            dispose_scope(self.scope);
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

/// Führt jeden Poll von `fut` im Scope von `owner` aus. So gehören alle
/// synchronen Teile des Futures (Views, `on_cleanup`, `alive()`,
/// `Region::new`, Lumivy-Effekte) dem Besitzer.
pub fn in_owner<F: Future>(owner: &Owner, fut: F) -> impl Future<Output = F::Output> {
    let scope = owner.scope;
    let mut inner = Box::pin(fut);
    std::future::poll_fn(move |cx| run_in_scope(scope, || inner.as_mut().poll(cx)))
}

/// Handle auf den aktuellen Lumivy-Scope für spätere Callbacks. `run` führt
/// den Callback nur aus, solange der Inhalt noch lebt.
#[derive(Clone)]
pub struct OwnerHandle {
    scope: Scope,
}

/// Handle für den aktuell laufenden Scope; `None` außerhalb eines Scopes.
pub fn current_owner_handle() -> Option<OwnerHandle> {
    lumivy::current_scope().map(|scope| OwnerHandle { scope })
}

impl OwnerHandle {
    /// Führt `f` im gemerkten Scope aus; `None`, wenn der Inhalt bereits
    /// entsorgt ist.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        if self.scope.is_disposed() {
            return None;
        }
        Some(run_in_scope(self.scope, f))
    }
}

#[derive(Clone)]
pub struct Region {
    pub(crate) inner: Rc<RegionInner>,
}
pub(crate) struct RegionInner {
    ver: Signal<u64>,
    // Inhaltsnummer für die Torbereiche (siehe `gate`); wird vor `ver`
    // erhöht, damit alte innere Bereiche ihre Knoten selbst entfernen.
    epoch: Signal<u64>,
    slot: Rc<RefCell<Option<View>>>,
    content: RefCell<Option<Scope>>,
    // Zähler für verschachtelte set/clear-Aufrufe.
    generation: Cell<u64>,
}

impl Drop for RegionInner {
    fn drop(&mut self) {
        // Letzte starke Referenz weg: Inhalt trotzdem entsorgen.
        let content = self.content.borrow_mut().take();
        *self.slot.borrow_mut() = None;
        self.epoch.update(|v| *v += 1);
        self.ver.update(|v| *v += 1);
        if let Some(scope) = content {
            dispose_scope(scope);
        }
    }
}

impl Region {
    /// Neue, leere Region. Wird sie innerhalb eines anderen Region-Inhalts
    /// erzeugt, meldet sie ihr `clear` bei dessen Scope an (innere Regionen
    /// sterben mit dem äußeren Inhalt).
    pub fn new() -> Self {
        let inner = Rc::new(RegionInner {
            ver: signal(0u64),
            epoch: signal(0u64),
            slot: Rc::new(RefCell::new(None)),
            content: RefCell::new(None),
            generation: Cell::new(0),
        });
        let weak: Weak<RegionInner> = Rc::downgrade(&inner);
        // Bekannt: hängt pro Region eine kleine Cleanup-Closure (nur Weak) an
        // den aktuellen Scope; in langlebigen Scopes sammeln sich diese an,
        // bis der Scope entsorgt wird (bewusst so belassen).
        add_cleanup(move || {
            if let Some(inner) = weak.upgrade() {
                Region { inner }.clear();
            }
        });
        Region { inner }
    }
    /// Platzhalter für den Baum; genau einmal einsetzen.
    pub fn view(&self) -> View {
        let ver = self.inner.ver;
        let slot = self.inner.slot.clone();
        dyn_view(move || {
            ver.get();
            // Borrow nur für das Herausnehmen halten, nicht für den Rückgabewert.
            let next = slot.borrow_mut().take();
            next.unwrap_or_else(|| fragment(Vec::new()))
        })
    }
    fn next_epoch(&self) -> u64 {
        self.inner.epoch.get_untracked().wrapping_add(1)
    }
    fn next_generation(&self) -> u64 {
        let g = self.inner.generation.get().wrapping_add(1);
        self.inner.generation.set(g);
        g
    }
    /// Inhalt ersetzen. `build` läuft in einem frischen Lumivy-`Scope`
    /// (Effekte, `on_cleanup`, `alive()` und Bindungen gehören dem neuen
    /// Inhalt). Danach wird der alte Scope entsorgt. DOM ist bei Rückkehr
    /// aktualisiert (außer wenn aus einem laufenden Effekt aufgerufen; dann
    /// direkt nach dessen Ende).
    pub fn set(&self, build: impl FnOnce() -> View) {
        let old = self.inner.content.borrow_mut().take();
        let my_gen = self.next_generation();
        let scope = Scope::new();
        let view = run_in_scope(scope, build);
        let epoch = self.next_epoch();
        let view = run_in_scope(scope, || gate(view, self.inner.epoch, epoch));
        // Reentranter set/clear während build(): verdrängten Inhalt
        // übernehmen und später regulär entsorgen.
        let mut displaced = None;
        if self.inner.generation.get() != my_gen {
            displaced = self.inner.content.borrow_mut().take();
        }
        self.inner.epoch.set(epoch);
        *self.inner.slot.borrow_mut() = Some(view);
        *self.inner.content.borrow_mut() = Some(scope);
        self.inner.ver.update(|v| *v += 1);
        // Alten/verdrängten Inhalt nach dem Signal-Set entsorgen; ein
        // reentranter set/clear aus dem Signal hat den Slot bereits übernommen.
        if let Some(old) = old {
            dispose_scope(old);
        }
        if let Some(displaced) = displaced {
            dispose_scope(displaced);
        }
    }
    /// Wie `set`, übernimmt aber den Scope aus einem bereits gebauten [`Owner`]
    /// statt einen neuen anzulegen.
    pub fn set_owned(&self, owner: Owner, view: View) {
        let old = self.inner.content.borrow_mut().take();
        self.next_generation();
        let scope = owner.scope;
        owner.consumed.set(true);
        let epoch = self.next_epoch();
        let view = run_in_scope(scope, || gate(view, self.inner.epoch, epoch));
        self.inner.epoch.set(epoch);
        *self.inner.slot.borrow_mut() = Some(view);
        *self.inner.content.borrow_mut() = Some(scope);
        self.inner.ver.update(|v| *v += 1);
        if let Some(old) = old {
            dispose_scope(old);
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
        let epoch = self.next_epoch();
        self.inner.epoch.set(epoch);
        *self.inner.slot.borrow_mut() = None;
        self.inner.ver.update(|v| *v += 1);
        if let Some(old) = old {
            dispose_scope(old);
        }
    }
}

// LUMIVY-LÜCKE: Ein dynamischer Bereich (`dyn_view`, `show`, `Region::view`)
// merkt sich die Knoten seines Inhalts nur beim Aufbau. Steht im Inhalt auf
// oberster Ebene wieder ein dynamischer Bereich, der sich später neu aufbaut,
// entfernt der äußere beim Austausch nur die veralteten Knoten; die neuen
// bleiben im DOM stehen (Tabellen stapeln sich, alte Seiten bleiben stehen).
// Workaround ohne Hüllelement: Jeder dynamische Bereich auf oberster Ebene des
// Inhalts wird durch einen eigenen Torbereich ersetzt, der dessen Aufbau
// selbst ausführt (seine Knotenliste stimmt damit immer) und bei neuer
// Inhaltsnummer leer wird. `set`/`clear` erhöhen die Nummer vor `ver`, so
// entfernen die Torbereiche ihre aktuellen Knoten, bevor der äußere Bereich
// tauscht. Offen: `for_each` auf oberster Ebene und mehrere dynamische
// Geschwister im Ergebnis eines inneren Bereichs.
fn gate(view: View, epoch: Signal<u64>, mine: u64) -> View {
    match view {
        View::DynamicView(dv) => dyn_view(move || {
            if epoch.get() != mine {
                return View::Empty;
            }
            inline_dynamic(dv.build())
        }),
        View::Show(sv) => {
            // Zweig nur bei echtem Wechsel neu bauen (wie `show`).
            let cond_sv = sv.clone();
            let cond = lumivy::computed(move || cond_sv.eval_cond_tracked());
            dyn_view(move || {
                if epoch.get() != mine {
                    return View::Empty;
                }
                let branch = cond.get();
                inline_dynamic(lumivy::untrack(|| sv.build_branch(branch)))
            })
        }
        View::Fragment(children) => View::Fragment(
            children
                .into_iter()
                .map(|c| gate(c, epoch, mine))
                .collect(),
        ),
        other => other,
    }
}

// Ketten `dyn_view(|| dyn_view(..))` im selben Torbereich auswerten, damit
// kein innerer Bereich mit eigener Knotenliste auf oberster Ebene steht.
fn inline_dynamic(mut view: View) -> View {
    loop {
        match view {
            View::DynamicView(dv) => view = dv.build(),
            other => return other,
        }
    }
}

impl Default for Region {
    fn default() -> Self {
        Self::new()
    }
}

/// Aufräumfunktion für den aktuellen Lumivy-Scope (innerster `Region::set`
/// bzw. Owner). Ohne Scope läuft sie nie.
pub fn on_cleanup(f: impl FnOnce() + 'static) {
    add_cleanup(f);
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
/// `Alive` für den aktuellen Inhalt (ohne Scope: immer `true`).
pub fn alive() -> Alive {
    let flag = Rc::new(Cell::new(true));
    let f = flag.clone();
    add_cleanup(move || f.set(false));
    Alive(flag)
}

/// Effekt, der auch ohne aktiven Scope weiterlebt (Ersatz für das alte
/// `region::effect`). Läuft ein Scope, gehört der Effekt ihm und stirbt mit
/// ihm; ohne Scope (Klick-Handler, nach `await`) bleibt er bewusst bestehen,
/// statt wie ein verworfenes `lumivy::effect` sofort zu stoppen.
pub fn keep_effect(f: impl FnMut() + 'static) {
    std::mem::forget(lumivy::effect(f));
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumivy::Effect;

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
    fn ohne_rahmen_ist_alive_immer_wahr() {
        let token = alive();
        assert!(token.get());
        // on_cleanup ohne Scope wird nicht ausgeführt (Closure wird verworfen).
        let ran = Rc::new(Cell::new(false));
        let r = ran.clone();
        on_cleanup(move || r.set(true));
        assert!(!ran.get());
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
        assert!(region.inner.slot.borrow().is_some());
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
        let outer = Scope::new();
        outer.run(|| {
            let slot = slot.clone();
            region.set(move || {
                let slot = slot.clone();
                on_cleanup(move || {
                    *slot.borrow_mut() = Some(alive());
                });
                View::Empty
            });
            region.clear();
        });
        let token = slot.borrow_mut().take().expect("alive im Cleanup");
        assert!(token.get());
        outer.dispose();
        assert!(token.get());
    }

    #[test]
    fn signal_set_zeigt_fremden_effekten_nicht_den_neuen_rahmen() {
        let region = Region::new();
        let tokens: Rc<RefCell<Vec<Alive>>> = Rc::new(RefCell::new(Vec::new()));
        let _handle = Effect::new({
            let ver = region.inner.ver;
            let tokens = tokens.clone();
            move || {
                let _ = ver.get();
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
        assert!(region.inner.slot.borrow().is_some());
        region.set(|| View::Text("y".into()));
        assert_eq!(&*log.borrow(), &["build", "cleanup"]);
    }

    // Regression (E2E audit): Loader-Inhalt liest ein Signal; erst wird das
    // Signal geändert, dann der Inhalt per set_owned ersetzt. Es darf immer
    // genau eine Tabelle im DOM stehen.
    #[test]
    fn set_owned_ersetzt_inhalt_mit_signal_lesendem_dyn_view() {
        let rows = signal(vec![1u32, 2, 3]);
        let region = Region::new();
        let ui = lumivy::testing::mount(&lumivy::el("div").child(region.view()).build());
        let content = move || {
            lumivy::dyn_view(move || {
                let r = rows.get();
                lumivy::untrack(|| {
                    let cells: Vec<View> = r
                        .iter()
                        .map(|n| lumivy::el("tr").child(n.to_string()).build())
                        .collect();
                    lumivy::el("table").children(cells).build()
                })
            })
        };
        let load = |vals: Vec<u32>| {
            let o = owner();
            let v = o.run(|| {
                rows.set(vals);
                content()
            });
            region.set_owned(o, v);
        };
        load(vec![4, 5]);
        load(vec![6]);
        load(vec![7, 8, 9, 10]);
        rows.set(vec![11]);
        load(vec![12, 13]);
        let html = ui.html();
        assert_eq!(html.matches("<table").count(), 1, "{html}");
        assert_eq!(html.matches("<tr").count(), 2, "{html}");
        region.set(|| View::Text("leer".into()));
        let html = ui.html();
        assert_eq!(html.matches("<table").count(), 0, "{html}");
    }

    // Regression (E2E parity): Innere Region direkt als Inhalt der äußeren
    // (Vault-Seite in main_region); innere wird ersetzt, danach die äußere.
    #[test]
    fn innere_region_als_inhalt_wird_beim_ersetzen_entfernt() {
        let outer = Region::new();
        let ui = lumivy::testing::mount(&lumivy::el("main").child(outer.view()).build());
        let inner_keep: Rc<RefCell<Option<Region>>> = Rc::new(RefCell::new(None));
        {
            let inner_keep = inner_keep.clone();
            outer.set(move || {
                let inner = Region::new();
                inner.set(|| lumivy::el("div").child("vault").build());
                let v = inner.view();
                *inner_keep.borrow_mut() = Some(inner);
                v
            });
        }
        let inner = inner_keep.borrow().clone().expect("innere Region");
        inner.set(|| lumivy::el("div").child("nicht gefunden").build());
        assert_eq!(ui.html(), "<main><div>nicht gefunden</div></main>");
        outer.set(|| lumivy::el("div").child("users").build());
        assert_eq!(ui.html(), "<main><div>users</div></main>");
        outer.clear();
        assert_eq!(ui.html(), "<main></main>");
    }

    // `show` auf oberster Ebene: Zweigwechsel nach dem Aufbau, dann Austausch.
    #[test]
    fn show_auf_oberster_ebene_wird_entfernt() {
        let flag = signal(false);
        let region = Region::new();
        let ui = lumivy::testing::mount(&lumivy::el("main").child(region.view()).build());
        region.set(move || {
            lumivy::show_or(
                move || flag.get(),
                || lumivy::el("b").child("ja").build(),
                || lumivy::el("i").child("nein").build(),
            )
        });
        flag.set(true);
        assert_eq!(ui.html(), "<main><b>ja</b></main>");
        region.set(|| lumivy::el("p").child("neu").build());
        assert_eq!(ui.html(), "<main><p>neu</p></main>");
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
