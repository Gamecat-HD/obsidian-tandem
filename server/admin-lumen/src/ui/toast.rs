//! Port der Toasts (app.js 213-254): oben im Top Layer (Popover), gleiche
//! Meldungen zusammengefasst ("(2×)"), höchstens 4, Fehler 9 s mit
//! Schließen-Knopf, sonst 4 s. Optik: Material-Snackbar-Farben.
use std::cell::RefCell;

use lumen::{each_signal, el, signal, Signal, View};
use wasm_bindgen::{JsCast, JsValue};

use crate::core::dom::{by_id, set_timeout, Timer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Ok,
    Warn,
    Error,
}
impl ToastKind {
    pub fn class(self) -> &'static str {
        match self {
            ToastKind::Info => "info",
            ToastKind::Ok => "ok",
            ToastKind::Warn => "warn",
            ToastKind::Error => "error",
        }
    }
}

#[derive(Clone, Default)]
pub struct ToastOpts {
    /// Anzeigedauer in ms (Standard: 9000 bei Fehler, sonst 4000).
    pub ms: Option<u32>,
    pub href: Option<String>,
    /// Linktext (Standard "Öffnen").
    pub link_text: Option<String>,
}

/// Ein sichtbarer Toast: Metadaten plus die gebaute View (Text über Signal).
struct Entry {
    key: String,
    msg: String,
    kind: ToastKind,
    n: u32,
    txt: Signal<String>,
    view: View,
    timer: Option<Timer>,
}

struct State {
    entries: Vec<Entry>,
    items: Signal<Vec<(String, View)>>,
    next: u64,
}

impl State {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            items: signal(Vec::new()),
            next: 1,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::new());
}

/// Aktuelle `(schlüssel, View)`-Liste für `each_signal` (Schnappschuss).
fn snapshot(state: &State) -> Vec<(String, View)> {
    state
        .entries
        .iter()
        .map(|e| (e.key.clone(), e.view.clone()))
        .collect()
}

/// Items-Signal neu setzen und Popover nachführen: leer -> hidePopover,
/// sonst `raise()` (Aufruf nach jeder Änderung, ohne gehaltenen Borrow).
fn publish() {
    let (items, views) = STATE.with(|st| {
        let st = st.borrow();
        (st.items.clone(), snapshot(&st))
    });
    let empty = views.is_empty();
    items.set_always(views);
    if empty {
        hide_popover();
    } else {
        raise();
    }
}

/// Wie JS `dropToast`: Eintrag samt Timer entfernen; fehlende Schlüssel ignorieren.
fn drop_entry(key: &str) {
    let removed = STATE.with(|st| {
        let mut st = st.borrow_mut();
        match st.entries.iter().position(|e| e.key == key) {
            Some(pos) => {
                st.entries.remove(pos);
                true
            }
            None => false,
        }
    });
    if removed {
        publish();
    }
}

fn start_timer(key: &str, ms: u32) -> Timer {
    let key = key.to_string();
    set_timeout(ms, move || drop_entry(&key))
}

pub fn toast(msg: &str, kind: ToastKind) {
    toast_opts(msg, kind, ToastOpts::default());
}

pub fn toast_opts(msg: &str, kind: ToastKind, opts: ToastOpts) {
    let msg = msg.to_string();
    // Wie JS `opts.ms || ...`: 0/leer fällt auf den Standard zurück.
    let ms = opts
        .ms
        .filter(|m| *m > 0)
        .unwrap_or(if kind == ToastKind::Error { 9000 } else { 4000 });

    // Gleiche Meldung + Art: Zähler erhöhen, Text und Timer erneuern.
    let merged = STATE.with(|st| {
        let mut st = st.borrow_mut();
        match st
            .entries
            .iter_mut()
            .find(|e| e.msg == msg && e.kind == kind)
        {
            Some(e) => {
                e.n = e.n.saturating_add(1);
                let text = format!("{} ({}×)", e.msg, e.n);
                e.timer = Some(start_timer(&e.key, ms));
                Some((e.txt.clone(), text))
            }
            None => None,
        }
    });
    if let Some((txt, text)) = merged {
        txt.set(text);
        raise();
        return;
    }

    let key = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let key = format!("toast-{}", st.next);
        st.next += 1;
        key
    });

    let txt = signal(msg.clone());
    let href = opts.href.filter(|h| !h.is_empty());
    let link_text = opts
        .link_text
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Öffnen".to_string());

    let link_view = href.map(|href| {
        let key = key.clone();
        el("a")
            .attr("href", href)
            .child(link_text)
            .onclick(move || drop_entry(&key))
            .build()
    });
    let close_view = (kind == ToastKind::Error).then(|| {
        let key = key.clone();
        el("button")
            .class("x")
            .attr("type", "button")
            .attr("aria-label", "Meldung schließen")
            .child("×")
            .onclick(move || drop_entry(&key))
            .build()
    });

    let mut builder = el("div").class("toast").class(kind.class());
    if kind == ToastKind::Error {
        builder = builder.attr("role", "alert");
    }
    let view = builder
        .child(el("span").class("t").child(txt.clone()).build())
        .child_opt(link_view)
        .child_opt(close_view)
        .build();

    let timer = start_timer(&key, ms);
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        st.entries.push(Entry {
            key,
            msg,
            kind,
            n: 1,
            txt,
            view,
            timer: Some(timer),
        });
        // Höchstens 4: ältesten entfernen (dessen Timer fällt beim Drop weg).
        while st.entries.len() > 4 {
            st.entries.remove(0);
        }
    });
    publish();
}

/// Container `<div class="toasts" id="toasts" popover="manual" role="status" aria-live="polite">`; einmal in der Shell.
pub fn host() -> View {
    let items = STATE.with(|st| st.borrow().items.clone());
    el("div")
        .class("toasts")
        .attr("id", "toasts")
        .attr("popover", "manual")
        .attr("role", "status")
        .attr("aria-live", "polite")
        .attr("aria-atomic", "false")
        .child(each_signal(items))
        .build()
}

/// Toasts wieder über offene Dialoge heben (raiseToasts).
pub fn raise() {
    let Some(box_el) = by_id("toasts") else {
        return;
    };
    let obj: JsValue = box_el.clone().into();
    let Some(show) = popover_fn(&obj, "showPopover") else {
        return;
    };
    // JS try/catch: Fehler (z. B. alter Browser) werden ignoriert.
    if popover_open(&obj) {
        if let Some(hide) = popover_fn(&obj, "hidePopover") {
            let _ = hide.call0(&obj);
        }
    }
    if box_el.children().length() > 0 {
        let _ = show.call0(&obj);
    }
}

/// `hidePopover` in try-Manier (JS `dropToast` bei leerer Liste).
fn hide_popover() {
    let Some(box_el) = by_id("toasts") else {
        return;
    };
    let obj: JsValue = box_el.clone().into();
    if let Some(hide) = popover_fn(&obj, "hidePopover") {
        let _ = hide.call0(&obj);
    }
}

/// Methode des Elements über `Reflect` holen (Popover-APIs fehlen in web-sys).
fn popover_fn(obj: &JsValue, name: &str) -> Option<js_sys::Function> {
    let f = js_sys::Reflect::get(obj, &JsValue::from_str(name)).ok()?;
    f.dyn_into::<js_sys::Function>().ok()
}

/// `el.matches(':popover-open')` über `Reflect`, Fehler -> `false`.
fn popover_open(obj: &JsValue) -> bool {
    let Some(matches) = popover_fn(obj, "matches") else {
        return false;
    };
    matches
        .call1(obj, &JsValue::from_str(":popover-open"))
        .map(|v| v.as_bool().unwrap_or(false))
        .unwrap_or(false)
}
