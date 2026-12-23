//! Port der Toasts (app.js 213-254): oben im Top Layer (Popover), gleiche
//! Meldungen zusammengefasst ("(2×)"), höchstens 4, Fehler 9 s mit
//! Schließen-Knopf, sonst 4 s. Optik: Material-Snackbar-Farben.
use std::cell::RefCell;
use std::rc::Rc;

use lumivy::{el, for_each, signal, view, Signal, View};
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

/// Daten eines Toasts; die View wird erst in `for_each` gebaut.
#[derive(Clone)]
struct ToastData {
    key: String,
    kind: ToastKind,
    txt: Signal<String>,
    href: Option<String>,
    link_text: String,
    /// Klick auf Link oder Schließen entfernt den Toast.
    on_dismiss: Rc<dyn Fn()>,
}

/// Ein sichtbarer Toast: Metadaten plus die Daten für den View-Aufbau.
struct Entry {
    msg: String,
    n: u32,
    timer: Option<Timer>,
    data: ToastData,
}

struct State {
    entries: Vec<Entry>,
    items: Signal<Vec<ToastData>>,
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

/// Aktuelle Datenliste für `for_each` (Schnappschuss).
fn snapshot(state: &State) -> Vec<ToastData> {
    state.entries.iter().map(|e| e.data.clone()).collect()
}

/// Items-Signal neu setzen und Popover nachführen: leer -> hidePopover,
/// sonst `raise()` (Aufruf nach jeder Änderung, ohne gehaltenen Borrow).
fn publish() {
    let (items, data) = STATE.with(|st| {
        let st = st.borrow();
        (st.items, snapshot(&st))
    });
    let empty = data.is_empty();
    items.set_always(data);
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
        match st.entries.iter().position(|e| e.data.key == key) {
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
            .find(|e| e.msg == msg && e.data.kind == kind)
        {
            Some(e) => {
                e.n = e.n.saturating_add(1);
                let text = format!("{} ({}×)", e.msg, e.n);
                e.timer = Some(start_timer(&e.data.key, ms));
                Some((e.data.txt, text))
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
    let on_dismiss: Rc<dyn Fn()> = {
        let key = key.clone();
        Rc::new(move || drop_entry(&key))
    };

    let timer = start_timer(&key, ms);
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        st.entries.push(Entry {
            msg,
            n: 1,
            timer: Some(timer),
            data: ToastData {
                key,
                kind,
                txt,
                href,
                link_text,
                on_dismiss,
            },
        });
        // Höchstens 4: ältesten entfernen (dessen Timer fällt beim Drop weg).
        while st.entries.len() > 4 {
            st.entries.remove(0);
        }
    });
    publish();
}

/// View eines Toasts aus seinen Daten bauen.
fn toast_view(d: &ToastData) -> View {
    let link_view = d.href.clone().map(|href| {
        let dismiss = d.on_dismiss.clone();
        view! { <a href={href} on:click={move || dismiss()}>{d.link_text.clone()}</a> }
    });
    let close_view = (d.kind == ToastKind::Error).then(|| {
        let dismiss = d.on_dismiss.clone();
        view! {
            <button class="x" type="button" aria-label="Meldung schließen" on:click={move || dismiss()}>"×"</button>
        }
    });

    let mut builder = el("div").class("toast").class(d.kind.class());
    if d.kind == ToastKind::Error {
        builder = builder.attr("role", "alert");
    }
    builder
        .child(el("span").class("t").child(d.txt).build())
        .child_opt(link_view)
        .child_opt(close_view)
        .build()
}

/// Container `<div class="toasts" id="toasts" popover="manual" role="status" aria-live="polite">`; einmal in der Shell.
pub fn host() -> View {
    let items = STATE.with(|st| st.borrow().items);
    view! {
        <div class="toasts" id="toasts" popover="manual" role="status" aria-live="polite" aria-atomic="false">
            {for_each(items, |d| d.key.clone(), |d| toast_view(&d))}
        </div>
    }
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
