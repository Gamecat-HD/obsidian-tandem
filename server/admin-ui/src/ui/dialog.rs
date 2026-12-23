//! Port der Dialoge (app.js 857-1004): `openDialog`, `confirmDialog`,
//! `typedConfirm`, `promptDialog`, `leaveDialog`/`confirmLeave`,
//! `closeDialogs`. Modale `<dialog class="dlg md-dialog">` mit Kopf
//! (Titel + ×), Körper, Fuß mit Knöpfen; Enter im Textfeld = Standard-Knopf;
//! Esc/× gesperrt, solange eine Knopf-Aktion läuft oder `lock()` wahr ist.
use crate::core::dom;
use crate::core::events;
use crate::core::task::{spawn, BoxFut};
use crate::state;
use crate::ui::btn::{button_opts, Btn, BtnOpts, Kind};
use crate::ui::toast;
use lumivy::{
    el, for_each, fragment, signal, view, AttrValue, Effect, Event, Scope, Signal, View,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use wasm_bindgen::JsCast;
use web_sys::{Event as WebEvent, HtmlDialogElement, HtmlInputElement};

/// Steuerung eines offenen Dialogs (für Knopf-Aktionen und `on_open`).
#[derive(Clone)]
pub struct DialogCtl {
    pub(crate) id: String,
}
impl DialogCtl {
    /// Schließen mit Ergebnis (`None` = cancel_value).
    pub fn close(&self, value: Option<String>) {
        let entry = ENTRIES.with(|m| m.borrow().get(&self.id).cloned());
        let Some(entry) = entry else {
            return;
        };
        if entry.closed.get() {
            return;
        }
        let r = value.or_else(|| entry.cancel_value.clone());
        *entry.result.borrow_mut() = r;
        entry.open.set(false);
        // Rückfall, falls der Lumivy-Effekt das Schließen nicht ausführt.
        if let Some(dlg) = self.element() {
            if dlg.open() {
                dlg.close();
            }
        }
    }
    /// Das `<dialog>`-Element (z. B. zum Fokussieren darin).
    pub fn element(&self) -> Option<HtmlDialogElement> {
        dom::by_id(&self.id).and_then(|e| e.dyn_into::<HtmlDialogElement>().ok())
    }
}

pub struct DialogButton {
    pub label: String,
    /// Ergebnis bei Klick ohne `on_click`.
    pub value: Option<String>,
    pub kind: Kind,
    /// Links im Fuß (`left`).
    pub left: bool,
    /// Standard für Enter (sonst erster Filled-Knopf).
    pub default: bool,
    /// Gebunden an `disabled`.
    pub disabled: Option<Signal<bool>>,
    /// Reaktive Beschriftung statt `label`; `busy_label` hat während der Aktion Vorrang.
    pub label_sig: Option<Signal<String>>,
    /// Gebunden an `hidden`.
    pub hidden: Option<Signal<bool>>,
    /// Text während der Aktion.
    pub busy_label: Option<String>,
    /// Async-Aktion; schließt selbst über `ctl.close(..)`, sonst bleibt der Dialog offen.
    pub on_click: Option<Rc<dyn Fn(DialogCtl) -> BoxFut<()>>>,
}
impl DialogButton {
    pub fn new(label: &str, value: Option<&str>, kind: Kind) -> Self {
        Self {
            label: label.to_string(),
            value: value.map(str::to_string),
            kind,
            left: false,
            default: false,
            disabled: None,
            label_sig: None,
            hidden: None,
            busy_label: None,
            on_click: None,
        }
    }
    pub fn left(mut self) -> Self {
        self.left = true;
        self
    }
    pub fn default_btn(mut self) -> Self {
        self.default = true;
        self
    }
    pub fn disabled(mut self, sig: Signal<bool>) -> Self {
        self.disabled = Some(sig);
        self
    }
    pub fn label_sig(mut self, s: Signal<String>) -> Self {
        self.label_sig = Some(s);
        self
    }
    pub fn hidden(mut self, s: Signal<bool>) -> Self {
        self.hidden = Some(s);
        self
    }
    pub fn busy_label(mut self, s: &str) -> Self {
        self.busy_label = Some(s.to_string());
        self
    }
    pub fn on_click(self, f: impl Fn(DialogCtl) -> BoxFut<()> + 'static) -> Self {
        let mut b = self;
        b.on_click = Some(Rc::new(f));
        b
    }
}

pub struct DialogSpec {
    pub title: String,
    pub body: View,
    pub buttons: Vec<DialogButton>,
    pub wide: bool,
    pub cancel_value: Option<String>,
    pub lock: Option<Rc<dyn Fn() -> bool>>,
    pub described_by: Option<String>,
    /// Nach `showModal()`; ohne `on_open` bekommt der erste Knopf den Fokus.
    pub on_open: Option<Box<dyn FnOnce(DialogCtl)>>,
}
impl DialogSpec {
    pub fn new(title: &str, body: View, buttons: Vec<DialogButton>) -> Self {
        Self {
            title: title.to_string(),
            body,
            buttons,
            wide: false,
            cancel_value: None,
            lock: None,
            described_by: None,
            on_open: None,
        }
    }
}

thread_local! {
    /// Offene Dialoge für `for_each`: stabile Schlüssel.
    static DIALOG_LIST: Signal<Vec<u64>> = signal(Vec::new());
    /// Schlüssel -> gebaute Dialog-View (wird beim Rendern entnommen).
    static DIALOG_VIEWS: RefCell<HashMap<u64, Option<View>>> = RefCell::new(HashMap::new());
    /// Nächster Dialog-Schlüssel.
    static NEXT_DIALOG_KEY: Cell<u64> = const { Cell::new(0) };
    /// Zustand der offenen Dialoge nach ID.
    static ENTRIES: RefCell<HashMap<String, Rc<Entry>>> = RefCell::new(HashMap::new());
}

struct Entry {
    open: Signal<bool>,
    cancel_value: Option<String>,
    result: Rc<RefCell<Option<String>>>,
    closed: Rc<Cell<bool>>,
}

enum SlotState {
    Pending(Option<Waker>),
    Ready(Option<String>),
}

fn resolve_slot(slot: &Rc<RefCell<SlotState>>, value: Option<String>) {
    let waker = {
        let mut st = slot.borrow_mut();
        match &mut *st {
            SlotState::Ready(_) => None,
            SlotState::Pending(w) => {
                let w = w.take();
                *st = SlotState::Ready(value);
                w
            }
        }
    };
    if let Some(w) = waker {
        w.wake();
    }
}

struct DialogFut {
    slot: Rc<RefCell<SlotState>>,
}

impl Future for DialogFut {
    type Output = Option<String>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<String>> {
        let mut st = self.slot.borrow_mut();
        match &mut *st {
            SlotState::Ready(v) => Poll::Ready(v.clone()),
            SlotState::Pending(w) => {
                *w = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

fn is_locked(running: &Rc<Cell<bool>>, lock: &Option<Rc<dyn Fn() -> bool>>) -> bool {
    running.get() || lock.as_ref().map(|f| f()).unwrap_or(false)
}

/// Öffnet modal und löst mit dem Ergebnis auf.
pub async fn open_dialog(spec: DialogSpec) -> Option<String> {
    let DialogSpec {
        title,
        body,
        buttons,
        wide,
        cancel_value,
        lock,
        described_by,
        on_open,
    } = spec;

    let id = dom::uid("dlg");
    let key = NEXT_DIALOG_KEY.with(|c| {
        let k = c.get();
        c.set(k + 1);
        k
    });
    let title_id = dom::uid("dlg-t");
    let open_sig = signal(false);
    let running = Rc::new(Cell::new(false));
    let result = Rc::new(RefCell::new(cancel_value.clone()));
    let closed = Rc::new(Cell::new(false));
    let slot = Rc::new(RefCell::new(SlotState::Pending(None)));
    let ctl = DialogCtl { id: id.clone() };

    let has_buttons = !buttons.is_empty();
    let mut foot_children: Vec<View> = Vec::new();
    let mut ui_buttons: Vec<UiButton> = Vec::new();
    let mut first_btn_id: Option<String> = None;
    let label_scope = Scope::new();

    for b in buttons {
        let DialogButton {
            label,
            value,
            kind,
            left,
            default,
            disabled,
            label_sig,
            hidden,
            busy_label,
            on_click,
        } = b;
        let mut btn = Btn::new(&label);
        if let Some(sig) = disabled {
            // Wie JS: ein externes disabled-Signal ist der Knopfzustand selbst.
            btn.disabled = sig;
        }
        let sync_busy = busy_label.as_deref().is_some_and(|s| !s.is_empty());
        let busy_sig = signal(false);
        if let Some(sig) = label_sig {
            let target = btn.label;
            target.set_always(sig.get_untracked());
            // Externe Beschriftung spiegeln; während einer Aktion mit `busy_label`
            // bleibt der Aktionstext stehen.
            Effect::new_in(label_scope, move || {
                let text = sig.get();
                if !(sync_busy && busy_sig.get()) {
                    target.set_always(text);
                }
            });
        }
        let click: Rc<dyn Fn()> = if let Some(f) = on_click {
            let btn_c = btn.clone();
            let running_c = running.clone();
            let ctl_c = ctl.clone();
            Rc::new(move || {
                if btn_c.disabled.get_untracked() {
                    return;
                }
                running_c.set(true);
                let fut = f(ctl_c.clone());
                let btn_a = btn_c.clone();
                let running_a = running_c.clone();
                let label_a = busy_label.clone();
                if sync_busy {
                    busy_sig.set(true);
                }
                spawn(async move {
                    btn_a.busy(label_a.as_deref(), fut).await;
                    if sync_busy {
                        busy_sig.set(false);
                    }
                    running_a.set(false);
                });
            })
        } else {
            let ctl_c = ctl.clone();
            let value_c = value.clone();
            Rc::new(move || ctl_c.close(value_c.clone()))
        };
        if first_btn_id.is_none() {
            first_btn_id = Some(btn.id.clone());
        }
        let click_view = click.clone();
        let mut opts = BtnOpts::default();
        if left {
            opts.class = Some("left".to_string());
        }
        let view = btn.view_opts(kind, opts, move || click_view());
        let view = match (hidden, view) {
            (Some(sig), View::Element(mut e)) => {
                e.attrs.push(("hidden".to_string(), AttrValue::BoundBool(sig)));
                View::Element(e)
            }
            // `btn.rs::view_opts` muss ein `el(...)`-Builder bleiben; eine
            // Template-View hätte keine `Element`-Struktur mehr für `hidden`.
            (hidden, view) => {
                debug_assert!(hidden.is_none(), "hidden braucht View::Element aus btn.rs");
                view
            }
        };
        foot_children.push(view);
        ui_buttons.push(UiButton {
            btn,
            kind,
            default,
            click,
        });
    }

    let ui_rc = Rc::new(ui_buttons);
    let trigger: Rc<dyn Fn()> = {
        let ui_rc = ui_rc.clone();
        Rc::new(move || {
            let idx = ui_rc
                .iter()
                .position(|b| b.default)
                .or_else(|| ui_rc.iter().position(|b| b.kind == Kind::Filled));
            if let Some(i) = idx {
                let b = &ui_rc[i];
                if !b.btn.disabled.get_untracked() {
                    (b.click)();
                }
            }
        })
    };

    let x_view = button_opts(
        "×",
        Kind::Text,
        BtnOpts {
            icon: true,
            aria_label: Some("Schließen".to_string()),
            ..Default::default()
        },
        {
            let ctl_x = ctl.clone();
            let running_x = running.clone();
            let lock_x = lock.clone();
            move || {
                if !is_locked(&running_x, &lock_x) {
                    ctl_x.close(None);
                }
            }
        },
    );

    let head = view! {
        <div class="dlg-head">
            <h2 id={title_id.as_str()}>{title}</h2>
            {x_view}
        </div>
    };
    let body_el = view! { <div class="dlg-body">{body}</div> };
    let foot_opt = if has_buttons {
        Some(view! { <div class="dlg-foot">{foot_children}</div> })
    } else {
        None
    };

    let trigger_submit = trigger.clone();
    let trigger_key = trigger.clone();
    let form_keydown = move |ev: &Event| {
        let Some(raw) = ev.raw().and_then(|r| r.downcast_ref::<WebEvent>()) else {
            return;
        };
        if events::key(raw) != "Enter" || events::is_composing(raw) {
            return;
        }
        let Some(target) = events::target_el(raw) else {
            return;
        };
        if !target.tag_name().eq_ignore_ascii_case("INPUT") {
            return;
        }
        let Ok(input) = target.dyn_into::<HtmlInputElement>() else {
            return;
        };
        let t = input.type_();
        if matches!(
            t.as_str(),
            "checkbox" | "radio" | "button" | "file" | "color"
        ) {
            return;
        }
        ev.prevent_default();
        trigger_key();
    };

    let cancel_handler = {
        let ctl_c = ctl.clone();
        let running_c = running.clone();
        let lock_c = lock.clone();
        move |ev: &Event| {
            ev.prevent_default();
            if !is_locked(&running_c, &lock_c) {
                ctl_c.close(None);
            }
        }
    };

    let finish = {
        let id_f = id.clone();
        let result_f = result.clone();
        let closed_f = closed.clone();
        let slot_f = slot.clone();
        // Auch wenn die Future vor dem Schließen verworfen wird, enden hier
        // die label_sig-Effekte des Dialogs.
        let label_scope_f = label_scope;
        move |_ev: &Event| {
            if closed_f.replace(true) {
                return;
            }
            label_scope_f.dispose();
            let res = result_f.borrow().clone();
            ENTRIES.with(|m| {
                m.borrow_mut().remove(&id_f);
            });
            DIALOG_VIEWS.with(|m| {
                m.borrow_mut().remove(&key);
            });
            let list = DIALOG_LIST.with(|s| *s);
            list.update(|v| v.retain(|k| *k != key));
            resolve_slot(&slot_f, res);
        }
    };

    let id_view = id.clone();
    let desc_view = described_by.filter(|s| !s.is_empty());
    let view = {
        let form = el("form")
            .attr("method", "dialog")
            .class("dlg-form")
            .on_submit(move || trigger_submit())
            .on("keydown", form_keydown)
            .child(head)
            .child(body_el);
        let form = match foot_opt {
            Some(foot) => form.child(foot),
            None => form,
        };
        let mut dlg = el("dialog").class("dlg").class("md-dialog");
        if wide {
            dlg = dlg.class("wide");
        }
        dlg = dlg
            .attr("id", id_view.as_str())
            .attr("aria-labelledby", title_id.as_str());
        if let Some(ds) = desc_view.as_deref() {
            dlg = dlg.attr("aria-describedby", ds);
        }
        dlg.bound_bool_attr("open", open_sig)
            .on("close", finish)
            .on("cancel", cancel_handler)
            .child(form.build())
            .build()
    };
    DIALOG_VIEWS.with(|m| {
        m.borrow_mut().insert(key, Some(view));
    });

    ENTRIES.with(|m| {
        m.borrow_mut().insert(
            id.clone(),
            Rc::new(Entry {
                open: open_sig,
                cancel_value,
                result,
                closed,
            }),
        );
    });
    let list = DIALOG_LIST.with(|s| *s);
    list.update(|v| v.push(key));

    // Lumivy synchronisiert `open` per showModal()/close().
    open_sig.set(true);
    if let Some(dlg) = ctl.element() {
        if !dlg.open() {
            let _ = dlg.show_modal();
        }
    }
    toast::raise();
    if let Some(f) = on_open {
        f(ctl.clone());
    } else if let Some(first) = first_btn_id.as_deref() {
        let _ = dom::focus(first);
    }

    let res = DialogFut { slot }.await;
    label_scope.dispose();
    res
}

struct UiButton {
    btn: Btn,
    kind: Kind,
    default: bool,
    click: Rc<dyn Fn()>,
}

/// Container, in den Dialoge eingehängt werden; einmal in der Shell.
pub fn host() -> View {
    let items = DIALOG_LIST.with(|s| *s);
    view! {
        <div id="dialogs">
            {for_each(items, |id| *id, move |id| {
                DIALOG_VIEWS
                    .with(|m| m.borrow_mut().remove(&id).flatten())
                    .unwrap_or_else(|| fragment(Vec::new()))
            })}
        </div>
    }
}

/// Alle offenen `dialog.dlg` schließen (beim Seitenwechsel).
pub fn close_all() {
    for e in dom::query_all("dialog.dlg[open]") {
        if let Ok(dlg) = e.dyn_into::<HtmlDialogElement>() {
            dlg.close();
        }
    }
}

pub async fn confirm(title: &str, message: &str, ok_label: &str, danger: bool) -> bool {
    let body = view! { <p>{message}</p> };
    confirm_view(title, body, ok_label, danger).await
}

pub async fn confirm_view(title: &str, body: View, ok_label: &str, danger: bool) -> bool {
    let buttons = vec![
        DialogButton::new("Abbrechen", Some("false"), Kind::Tonal),
        DialogButton::new(
            ok_label,
            Some("true"),
            if danger {
                Kind::DangerFilled
            } else {
                Kind::Filled
            },
        ),
    ];
    let mut spec = DialogSpec::new(title, body, buttons);
    spec.cancel_value = Some("false".to_string());
    let res = open_dialog(spec).await;
    matches!(res.as_deref(), Some("true"))
}

/// Bestätigen durch Abtippen von `word`.
pub async fn typed_confirm(title: &str, message: View, word: &str, ok_label: &str) -> bool {
    let id = dom::uid("tc");
    let ok_disabled = signal(true);
    let word_owned = word.to_string();
    let input = view! {
        <input
            class="input"
            class="mono"
            id={id.as_str()}
            autocomplete="off"
            spellcheck="false"
            on:input={move |v: String| {
                ok_disabled.set(v != word_owned);
            }}
        />
    };
    let label = view! {
        <label for={id.as_str()}>
            "Zur Bestätigung "
            <code>{word}</code>
            " eingeben"
        </label>
    };
    let field = view! { <div class="field">{label}{input}</div> };
    // Wie JS: ein reiner Text wird in `<p>` gesetzt, ein fertiger View nicht.
    let message = match message {
        View::Text(s) => view! { <p>{s}</p> },
        other => other,
    };
    let body = fragment([message, field]);
    let buttons = vec![
        DialogButton::new("Abbrechen", Some("false"), Kind::Tonal),
        DialogButton::new(ok_label, Some("true"), Kind::DangerFilled)
            .disabled(ok_disabled)
            .default_btn(),
    ];
    let mut spec = DialogSpec::new(title, body, buttons);
    spec.cancel_value = Some("false".to_string());
    let focus_id = id.clone();
    spec.on_open = Some(Box::new(move |_ctl| {
        let _ = dom::focus(&focus_id);
    }));
    let res = open_dialog(spec).await;
    matches!(res.as_deref(), Some("true"))
}

#[derive(Clone, Default)]
pub struct PromptOpts {
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub mono: bool,
    pub hint: Option<String>,
    /// Standard "OK".
    pub ok_label: Option<String>,
    /// Fehlertext oder `None`; Standard: leer -> "Bitte einen Wert eingeben."
    pub validate: Option<Rc<dyn Fn(&str) -> Option<String>>>,
    /// Beim Öffnen nur den Dateinamen ohne Endung markieren.
    pub select_base: bool,
    pub intro: Option<String>,
    /// Async-Absenden; `Err(text)` bleibt im Dialog als Fehler stehen.
    pub submit: Option<Rc<dyn Fn(String) -> BoxFut<Result<(), String>>>>,
}

/// Eingabedialog; `Some(wert)` (getrimmt) oder `None`.
pub async fn prompt(title: &str, o: PromptOpts) -> Option<String> {
    let id = dom::uid("pd");
    let err_id = format!("{id}-err");
    let hint_id = format!("{id}-hint");
    let intro = o.intro.filter(|s| !s.is_empty());
    let hint = o.hint.filter(|s| !s.is_empty());
    let ok_label = o
        .ok_label
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "OK".to_string());
    let described_by = if hint.is_some() {
        format!("{err_id} {hint_id}")
    } else {
        err_id.clone()
    };

    let value_sig = signal(o.value.clone());
    let err_sig = signal(String::new());
    let invalid_sig = signal("false".to_string());

    let mut input_b = el("input").class("input");
    if o.mono {
        input_b = input_b.class("mono");
    }
    let input = input_b
        .attr("id", id.as_str())
        .attr("value", o.value.as_str())
        .attr("placeholder", o.placeholder.as_str())
        .attr("autocomplete", "off")
        .attr("spellcheck", "false")
        .attr("aria-describedby", described_by.as_str())
        .bound_attr("aria-invalid", invalid_sig)
        .on_input(move |v: String| {
            value_sig.set(v);
            err_sig.set(String::new());
            invalid_sig.set("false".to_string());
        })
        .build();

    let label = view! { <label for={id.as_str()}>{o.label}</label> };
    let mut field_b = el("div").class("field").child(label).child(input);
    if let Some(h) = hint.as_deref() {
        field_b = field_b.child(
            view! { <span class="hint" id={hint_id.as_str()}>{h}</span> },
        );
    }
    let err_el = view! {
        <div class="form-error" id={err_id.as_str()} role="alert">{err_sig}</div>
    };
    let field = field_b.child(err_el).build();

    let mut body_items = Vec::new();
    if let Some(intro) = intro {
        body_items.push(view! { <p>{intro}</p> });
    }
    body_items.push(field);
    let body = fragment(body_items);

    let ok_btn = DialogButton::new(&ok_label, None, Kind::Filled).on_click({
        let input_id = id.clone();
        let validate = o.validate.clone();
        let submit = o.submit.clone();
        move |ctl: DialogCtl| {
            let input_id = input_id.clone();
            let validate = validate.clone();
            let submit = submit.clone();
            Box::pin(async move {
                let v = value_sig.get_untracked().trim().to_string();
                let problem = match &validate {
                    Some(f) => f(&v),
                    None => {
                        if v.is_empty() {
                            Some("Bitte einen Wert eingeben.".to_string())
                        } else {
                            None
                        }
                    }
                };
                if let Some(p) = problem {
                    err_sig.set(p);
                    invalid_sig.set("true".to_string());
                    let _ = dom::focus(&input_id);
                    return;
                }
                if let Some(f) = submit {
                    if let Err(msg) = f(v.clone()).await {
                        err_sig.set(msg);
                        let _ = dom::focus(&input_id);
                        return;
                    }
                }
                ctl.close(Some(v));
            })
        }
    });
    let buttons = vec![DialogButton::new("Abbrechen", None, Kind::Tonal), ok_btn];
    let mut spec = DialogSpec::new(title, body, buttons);
    let focus_id = id.clone();
    let select_base = o.select_base;
    spec.on_open = Some(Box::new(move |_ctl| {
        let _ = dom::focus(&focus_id);
        let Some(input) = dom::by_id(&focus_id).and_then(|e| e.dyn_into::<HtmlInputElement>().ok())
        else {
            return;
        };
        let val = input.value();
        if select_base && !val.is_empty() {
            let b = crate::core::util::basename(&val);
            let start = utf16_len(&val).saturating_sub(utf16_len(&b));
            let end = match b.rfind('.') {
                Some(byte) => {
                    let dot = utf16_len(&b[..byte]);
                    if dot > 0 {
                        start.saturating_add(dot)
                    } else {
                        utf16_len(&val)
                    }
                }
                None => utf16_len(&val),
            };
            let _ = input.set_selection_range(start, end);
        } else {
            input.select();
        }
    }));
    open_dialog(spec).await
}

fn utf16_len(s: &str) -> u32 {
    u32::try_from(s.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// "Ungespeicherte Änderungen" -> `Some("discard"|"save")` oder `None`.
pub async fn leave_dialog() -> Option<String> {
    let body = view! {
        <p>"Die geöffnete Notiz hat Änderungen, die noch nicht gespeichert sind."</p>
    };
    let buttons = vec![
        DialogButton::new("Zurück", None, Kind::Tonal),
        DialogButton::new("Verwerfen", Some("discard"), Kind::Danger),
        DialogButton::new("Speichern und weiter", Some("save"), Kind::Filled),
    ];
    let mut spec = DialogSpec::new("Ungespeicherte Änderungen", body, buttons);
    spec.cancel_value = None;
    open_dialog(spec).await
}

/// `true` = darf weiter (nutzt `state::is_dirty`/`state::save_dirty`).
pub async fn confirm_leave() -> bool {
    if !state::is_dirty() {
        return true;
    }
    let c = leave_dialog().await;
    match c.as_deref() {
        Some("discard") => {
            state::set_dirty(None, None);
            true
        }
        Some("save") => state::save_dirty().await,
        _ => false,
    }
}
