//! Seitenrahmen und Lade-Muster (app.js 451-515, 1168-1182).
use crate::core::dom;
use crate::core::fmt;
use crate::core::http::ApiError;
use crate::core::region::{alive, effect, Alive, Region};
use crate::core::task::{spawn, BoxFut};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use lumen::{el, signal, Signal, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;

thread_local! {
    static STAMP_TEXT: Signal<String> = signal(String::new());
    static STAMP_TITLE: Signal<String> = signal(String::new());
    static STAMP_CLASS: Signal<String> = signal("meta stamp".to_string());
}

fn stamp_text_sig() -> Signal<String> {
    STAMP_TEXT.with(|s| s.clone())
}
fn stamp_title_sig() -> Signal<String> {
    STAMP_TITLE.with(|s| s.clone())
}
fn stamp_class_sig() -> Signal<String> {
    STAMP_CLASS.with(|s| s.clone())
}

/// `<div class="page"><div class="page-head"><h1>title</h1>
/// <span class="meta stamp" aria-live="polite">{stamp}</span>{head_extra}</div>{body}</div>`;
/// setzt `document.title` und leert den Stand-Stempel.
pub fn page(title: &str, head_extra: Option<View>, body: View) -> View {
    stamp_text_sig().set(String::new());
    stamp_title_sig().set(String::new());
    stamp_class_sig().set("meta stamp".to_string());
    dom::set_title(title);

    let stamp = el("span")
        .bound_attr("class", stamp_class_sig())
        .attr("aria-live", "polite")
        .bound_attr("title", stamp_title_sig())
        .child(stamp_text_sig())
        .build();
    let head = el("div")
        .class("page-head")
        .child(el("h1").attr("tabindex", "-1").child(title).build())
        .child(stamp)
        .child_opt(head_extra)
        .build();
    el("div").class("page").child(head).child(body).build()
}
/// Stempel "Stand hh:mm" (ok) bzw. als veraltet markieren (Klasse `bad`).
pub fn set_stamp(ok: bool) {
    if ok {
        let now = dom::now_ms();
        let hm = fmt::fmt_time(now);
        let when = fmt::fmt_abs(now, true);
        stamp_text_sig().set(format!("Stand {hm}"));
        stamp_title_sig().set(format!(
            "Daten geladen {when}. Die Seite aktualisiert sich nicht von selbst."
        ));
        stamp_class_sig().set("meta stamp".to_string());
    } else if !stamp_text().is_empty() {
        stamp_class_sig().set("meta stamp bad".to_string());
    }
}
/// Aktueller Stempeltext ("" wenn keiner).
pub fn stamp_text() -> String {
    STAMP_TEXT.with(|s| s.get_untracked())
}
/// `<div class="loading" role="status">` (Standard "Lade …").
pub fn loading_el(text: Option<&str>) -> View {
    let msg = match text {
        Some(t) if !t.is_empty() => t,
        _ => "Lade …",
    };
    el("div")
        .class("loading")
        .attr("role", "status")
        .child(msg)
        .build()
}
/// `<div class="empty"><p>text</p>{extra}</div>`.
pub fn empty_el(text: &str, extra: Option<View>) -> View {
    el("div")
        .class("empty")
        .child(el("p").child(text).build())
        .child_opt(extra)
        .build()
}
/// `<div class="load-error" role="alert">` mit "Erneut versuchen".
pub fn error_el(text: &str, err: Option<&ApiError>, retry: Option<Rc<dyn Fn()>>) -> View {
    let async_retry: Option<Rc<dyn Fn() -> BoxFut<()>>> = retry.map(|r| {
        let f: Rc<dyn Fn() -> BoxFut<()>> = Rc::new(move || {
            r();
            Box::pin(async {})
        });
        f
    });
    error_el_async(text, err, async_retry)
}
/// Wie `error_el`, erwartet aber eine asynchrone Retry-Aktion und hält den
/// Knopf bis zu deren Abschluss gesperrt (wie JS `busy(btn, retry)` mit `load`).
pub fn error_el_async(
    text: &str,
    err: Option<&ApiError>,
    retry: Option<Rc<dyn Fn() -> BoxFut<()>>>,
) -> View {
    let msg = match err {
        Some(e) if !e.message.is_empty() => format!("{text}: {}", e.message),
        _ => text.to_string(),
    };
    let btn = retry.map(|retry| {
        let btn = Btn::new("Erneut versuchen");
        let click_btn = btn.clone();
        btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                let b = click_btn.clone();
                let r = retry.clone();
                spawn(async move {
                    b.busy(None, async move { r().await }).await;
                });
            },
        )
    });
    el("div")
        .class("load-error")
        .attr("role", "alert")
        .child(el("span").child(msg).build())
        .child_opt(btn)
        .build()
}

/// Port von `loader()`: Kasten, dessen Inhalt `f` liefert. Erstes Laden
/// "Lade …"; danach bleibt der alte Inhalt (Klasse `reloading`, `aria-busy`),
/// Fehler erscheinen an Ort und Stelle mit "Erneut versuchen"; veraltete
/// Antworten (ältere Aufrufe) werden verworfen; Erfolg setzt den Stempel.
#[derive(Clone)]
pub struct Loader {
    pub(crate) inner: Rc<LoaderInner>,
}
pub(crate) struct LoaderInner {
    what: String,
    f: Rc<dyn Fn() -> BoxFut<Result<View, ApiError>>>,
    seq: Cell<u64>,
    loaded: Cell<bool>,
    class_sig: Signal<String>,
    busy_sig: Signal<String>,
    /// Fehlerzeile über dem alten Inhalt (nur nach bereits geladenem Stand).
    top: Region,
    /// Ladeanzeige, Inhalt oder Erstfehler.
    main: Region,
    /// Erst in `view()` an den lebenden Seitenbereich gebunden.
    alive: RefCell<Option<Alive>>,
}
impl Loader {
    pub fn new(what: &str, f: impl Fn() -> BoxFut<Result<View, ApiError>> + 'static) -> Self {
        Self {
            inner: Rc::new(LoaderInner {
                what: what.to_string(),
                f: Rc::new(f),
                seq: Cell::new(0),
                loaded: Cell::new(false),
                class_sig: signal("box".to_string()),
                busy_sig: signal("false".to_string()),
                top: Region::new(),
                main: Region::new(),
                alive: RefCell::new(None),
            }),
        }
    }
    /// Kasten `<div class="box">` für den Baum (einmal einsetzen).
    pub fn view(&self) -> View {
        // Alive-Token gehört dem Bereich, in den der Loader eingesetzt wird.
        *self.inner.alive.borrow_mut() = Some(alive());
        // Hält den Loader am Leben, solange der Seiteninhalt besteht.
        let keep = self.inner.clone();
        effect(move || {
            let _keep = &keep;
        });
        el("div")
            .bound_attr("class", self.inner.class_sig.clone())
            .bound_attr("aria-busy", self.inner.busy_sig.clone())
            .child(self.inner.top.view())
            .child(self.inner.main.view())
            .build()
    }
    /// Neu laden (fire and forget).
    pub fn reload(&self) {
        let (my, had) = self.inner.begin();
        let inner = self.inner.clone();
        spawn(async move {
            execute_load(inner, my, had).await;
        });
    }
    /// Neu laden und warten.
    pub async fn reload_async(&self) {
        let (my, had) = self.inner.begin();
        let inner = self.inner.clone();
        execute_load(inner, my, had).await;
    }
}

impl LoaderInner {
    fn begin(self: &Rc<Self>) -> (u64, bool) {
        let my = self.seq.get().wrapping_add(1);
        self.seq.set(my);
        let had = self.loaded.get();
        self.busy_sig.set("true".to_string());
        if had {
            self.class_sig.set("box reloading".to_string());
        } else {
            self.class_sig.set("box".to_string());
            self.top.clear();
            self.main.set(|| loading_el(None));
        }
        (my, had)
    }
}

fn retry_for(inner: &Rc<LoaderInner>) -> Rc<dyn Fn() -> BoxFut<()>> {
    let weak = Rc::downgrade(inner);
    Rc::new(move || {
        let weak = weak.clone();
        Box::pin(async move {
            if let Some(inner) = weak.upgrade() {
                Loader { inner }.reload_async().await;
            }
        })
    })
}

fn is_alive(inner: &LoaderInner) -> bool {
    inner
        .alive
        .borrow()
        .as_ref()
        .map(|a| a.get())
        .unwrap_or(true)
}

async fn execute_load(inner: Rc<LoaderInner>, my: u64, had: bool) {
    if !is_alive(&inner) {
        return;
    }
    let owner = crate::core::region::owner();
    let f_inner = inner.clone();
    let res = crate::core::region::in_owner(&owner, async move { (f_inner.f)().await }).await;
    if !is_alive(&inner) || my != inner.seq.get() {
        owner.discard();
        return;
    }
    match res {
        Ok(content) => {
            inner.main.set_owned(owner, content);
            inner.top.clear();
            inner.loaded.set(true);
            set_stamp(true);
        }
        Err(err) => {
            owner.discard();
            let retry = retry_for(&inner);
            if had {
                let s = stamp_text();
                let msg = if s.is_empty() {
                    "Aktualisieren fehlgeschlagen".to_string()
                } else {
                    format!("Aktualisieren fehlgeschlagen – angezeigt wird der {s}")
                };
                inner.top.set_view(error_el_async(&msg, Some(&err), Some(retry)));
                set_stamp(false);
            } else {
                let msg = format!("{} konnte nicht geladen werden", inner.what);
                inner.main.set_view(error_el_async(&msg, Some(&err), Some(retry)));
            }
        }
    }
    if my == inner.seq.get() {
        inner.class_sig.set("box".to_string());
        inner.busy_sig.set("false".to_string());
    }
}

/// Knopf "Aktualisieren" (busy "Aktualisiere …").
pub fn refresh_button(loader: &Loader) -> View {
    let btn = Btn::new("Aktualisieren");
    let click_btn = btn.clone();
    let l = loader.clone();
    btn.view_opts(Kind::Tonal, BtnOpts::default(), move || {
        let b = click_btn.clone();
        let l = l.clone();
        spawn(async move {
            b.busy(Some("Aktualisiere …"), l.reload_async()).await;
        });
    })
}
/// Nach Neuaufbau Fokus auf `[data-key=key]` innerhalb `#main` bzw. dessen
/// erstes fokussierbares Kind; ohne Treffer Rückfall auf `#main h1`.
pub fn refocus(key: &str) -> bool {
    refocus_in("#main", key, Some("#main h1"))
}
/// Wie `refocus`, aber mit wählbarem Rückfall-Selektor (z. B. `"#main h2"`).
pub fn refocus_with_fallback(key: &str, fallback: Option<&str>) -> bool {
    refocus_in("#main", key, fallback)
}
/// Wie JS `refocus(root, key, fallback)`: sucht `[data-key=key]` nur im
/// Wurzelbereich, fokussiert das Element oder sein erstes fokussierbares Kind.
/// Ohne Treffer wird `fallback` (CSS-Selektor im Dokument) mit
/// `preventScroll` fokussiert; Rückgabe bleibt `false`.
pub fn refocus_in(root_selector: &str, key: &str, fallback: Option<&str>) -> bool {
    let mut found = None;
    if !key.is_empty() {
        if let Some(root) = dom::query(root_selector) {
            if let Ok(list) = root.query_selector_all("[data-key]") {
                for i in 0..list.length() {
                    if let Some(node) = list.item(i) {
                        if let Ok(el) = node.dyn_into::<web_sys::Element>() {
                            if el.get_attribute("data-key").as_deref() == Some(key) {
                                found = Some(el);
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(el) = found {
        let is_focusable = el
            .matches("a[href], button, input, select, textarea, [tabindex]")
            .unwrap_or(false);
        let target = if is_focusable {
            Some(el)
        } else {
            el.query_selector("a[href], button:not([disabled]), select, input")
                .ok()
                .flatten()
        };
        if let Some(target) = target {
            if let Ok(h) = target.dyn_into::<web_sys::HtmlElement>() {
                dom::focus_el(&h, false);
                return true;
            }
        }
    }
    if let Some(sel) = fallback {
        if let Some(el) = dom::query(sel) {
            if let Ok(h) = el.dyn_into::<web_sys::HtmlElement>() {
                dom::focus_el(&h, true);
            }
        }
    }
    false
}
