//! Knöpfe im Material-Look (Klassen `md-btn md-btn-*` aus Lumen) mit
//! Signal-Zustand für Text und `disabled`. Ersetzt `busy()` und die
//! Knopf-Rückmeldung von `copyText()` aus app.js.
use crate::core::clipboard;
use crate::core::dom;
use crate::core::task::{spawn, BoxFut};
use lumen::{el, signal, Signal, View};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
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
        Self {
            id: dom::uid("btn"),
            label: signal(label.to_string()),
            disabled: signal(false),
        }
    }
    /// `<button type=button id class=… disabled?>label</button>`.
    pub fn view(&self, kind: Kind, on_click: impl Fn() + 'static) -> View {
        self.view_opts(kind, BtnOpts::default(), on_click)
    }
    pub fn view_opts(&self, kind: Kind, opts: BtnOpts, on_click: impl Fn() + 'static) -> View {
        let mut b = el("button")
            .attr("type", if opts.submit { "submit" } else { "button" })
            .attr("id", self.id.as_str())
            .class(&classes(kind, &opts));
        if let Some(t) = opts.title.as_deref() {
            b = b.attr("title", t);
        }
        if let Some(a) = opts.aria_label.as_deref() {
            b = b.attr("aria-label", a);
        }
        for (name, value) in &opts.attrs {
            b = b.attr(name.as_str(), value.as_str());
        }
        b.bound_bool_attr("disabled", self.disabled.clone())
            .child(self.label.clone())
            .onclick(on_click)
            .build()
    }
    pub fn set_label(&self, s: &str) {
        self.label.set_always(s.to_string());
    }
    pub fn set_disabled(&self, d: bool) {
        self.disabled.set_always(d);
    }
    /// Port von `busy()`: sperrt, zeigt optional `label`, wartet, stellt
    /// Text/Zustand wieder her und gibt den Fokus zurück, falls er auf dem
    /// Knopf lag.
    pub async fn busy<T>(&self, label: Option<&str>, fut: impl Future<Output = T>) -> T {
        Self::busy_all(std::slice::from_ref(self), label, fut).await
    }
    /// Wie `busy`, für mehrere Knöpfe (alle gesperrt, nur der erste zeigt `label`).
    pub async fn busy_all<T>(btns: &[Btn], label: Option<&str>, fut: impl Future<Output = T>) -> T {
        // Im JS ist ein leerer String falsch und bedeutet "kein Label".
        let label = label.filter(|l| !l.is_empty());
        let focused = btns.iter().find(|b| is_active(&b.id)).map(|b| b.id.clone());
        for b in btns {
            b.disabled.set_always(true);
        }
        let old = match (label, btns.first()) {
            (Some(l), Some(b)) => {
                let old = b.label.get_untracked();
                b.label.set_always(l.to_string());
                Some(old)
            }
            _ => None,
        };
        let out = fut.await;
        for b in btns {
            b.disabled.set_always(false);
        }
        if let (Some(old), Some(b)) = (old, btns.first()) {
            b.label.set_always(old);
        }
        if let Some(id) = focused {
            // Nur zurückgeben, wenn kein anderes Element mehr fokussiert ist.
            if active_is_free() {
                let _ = dom::focus(&id);
            }
        }
        out
    }
    /// Kopieren mit Rückmeldung am Knopf ("Kopiert" / "Nicht möglich" für 1,6 s).
    pub async fn copy(&self, text: &str) -> bool {
        let host = dom::by_id(&self.id).and_then(|e| e.closest("dialog").ok().flatten());
        let ok = clipboard::copy_text_in(text, host.as_ref()).await;
        let id = self.id.clone();
        // Wie `btn.dataset.label`: ein zweiter Klick während der Rückmeldung
        // merkt sich weiterhin den ursprünglichen Text.
        let old = COPY_OLD
            .with(|m| m.borrow().get(&id).map(|(o, _)| o.clone()))
            .unwrap_or_else(|| self.label.get_untracked());
        let r#gen = next_copy_gen();
        COPY_OLD.with(|m| {
            m.borrow_mut().insert(id.clone(), (old.clone(), r#gen));
        });
        self.label.set_always(if ok { "Kopiert" } else { "Nicht möglich" }.to_string());
        let btn = self.clone();
        dom::set_timeout(1600, move || {
            let current = COPY_OLD.with(|m| m.borrow().get(&id).map(|(_, g)| *g));
            if current != Some(r#gen) {
                return;
            }
            COPY_OLD.with(|m| {
                m.borrow_mut().remove(&id);
            });
            if dom::by_id(&id).is_some() {
                btn.label.set_always(old);
            }
        })
        .forget();
        ok
    }
}

thread_local! {
    /// Laufende Kopier-Rückmeldung: Knopf-ID -> (Originaltext, Generation).
    static COPY_OLD: RefCell<HashMap<String, (String, u64)>> = RefCell::new(HashMap::new());
    static COPY_GEN: Cell<u64> = Cell::new(0);
}

fn next_copy_gen() -> u64 {
    COPY_GEN.with(|g| {
        let n = g.get().wrapping_add(1);
        g.set(n);
        n
    })
}

fn is_active(id: &str) -> bool {
    dom::active_element()
        .and_then(|el| el.get_attribute("id"))
        .as_deref()
        == Some(id)
}

/// JS-Bedingung `!document.activeElement || document.activeElement === body`.
fn active_is_free() -> bool {
    match dom::active_element() {
        None => true,
        Some(el) => el.tag_name().eq_ignore_ascii_case("body"),
    }
}

fn classes(kind: Kind, opts: &BtnOpts) -> String {
    let mut c = String::from(match kind {
        Kind::Filled => "md-btn md-btn-filled",
        Kind::Tonal => "md-btn md-btn-tonal",
        Kind::Outlined => "md-btn md-btn-outlined",
        Kind::Text => "md-btn md-btn-text",
        Kind::Danger => "md-btn md-btn-outlined btn-danger",
        Kind::DangerFilled => "md-btn md-btn-filled btn-danger",
    });
    if opts.small {
        c.push_str(" btn-sm");
    }
    if opts.icon {
        c.push_str(" btn-icon");
    }
    if let Some(extra) = opts.class.as_deref() {
        let extra = extra.trim();
        if !extra.is_empty() {
            c.push(' ');
            c.push_str(extra);
        }
    }
    c
}

/// Einfacher Knopf ohne Zustands-Handle.
pub fn button(label: &str, kind: Kind, on_click: impl Fn() + 'static) -> View {
    Btn::new(label).view(kind, on_click)
}
pub fn button_opts(label: &str, kind: Kind, opts: BtnOpts, on_click: impl Fn() + 'static) -> View {
    Btn::new(label).view_opts(kind, opts, on_click)
}
/// Link im Knopf-Look `<a class="md-btn …" href>`.
pub fn link_button(label: &str, href: &str, kind: Kind, opts: BtnOpts) -> View {
    let mut b = el("a").class(&classes(kind, &opts)).attr("href", href);
    if let Some(t) = opts.title.as_deref() {
        b = b.attr("title", t);
    }
    if let Some(a) = opts.aria_label.as_deref() {
        b = b.attr("aria-label", a);
    }
    for (name, value) in &opts.attrs {
        b = b.attr(name.as_str(), value.as_str());
    }
    b.child(label).build()
}
/// Kopier-Knopf: kopiert `text` beim Klick, Rückmeldung am Knopf (ohne Toast).
pub fn copy_button(label: &str, text: String, kind: Kind, opts: BtnOpts) -> View {
    let btn = Btn::new(label);
    let b = btn.clone();
    btn.view_opts(kind, opts, move || {
        let b = b.clone();
        let text = text.clone();
        spawn(async move {
            let _ = b.copy(&text).await;
        });
    })
}
/// Klick-Handler, der eine async-Aktion mit `busy` am Knopf startet.
pub fn busy_click(btn: &Btn, label: Option<&'static str>, f: impl Fn() -> BoxFut<()> + 'static) -> impl Fn() + 'static {
    let btn = btn.clone();
    move || {
        let b = btn.clone();
        let fut = f();
        spawn(async move {
            b.busy(label, fut).await;
        });
    }
}
