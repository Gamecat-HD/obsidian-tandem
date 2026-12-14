//! Port der Dialoge (app.js 857-1004): `openDialog`, `confirmDialog`,
//! `typedConfirm`, `promptDialog`, `leaveDialog`/`confirmLeave`,
//! `closeDialogs`. Modale `<dialog class="dlg md-dialog">` mit Kopf
//! (Titel + ×), Körper, Fuß mit Knöpfen; Enter im Textfeld = Standard-Knopf;
//! Esc/× gesperrt, solange eine Knopf-Aktion läuft oder `lock()` wahr ist.
use crate::core::dom;
use crate::core::events::{self, Ev, On};
use crate::core::region::Region;
use crate::core::task::{spawn, BoxFut};
use crate::state;
use crate::ui::btn::{button_opts, Btn, BtnOpts, Kind};
use crate::ui::toast;
use lumen::{each_signal, el, fragment, signal, Signal, View};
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
        // Rückfall, falls der Lumen-Effekt das Schließen nicht ausführt.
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
    /// Liste der offenen Dialoge für `each_signal`: Schlüssel = Dialog-ID.
    static DIALOG_LIST: Signal<Vec<(String, View)>> = signal(Vec::new());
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
    let title_id = dom::uid("dlg-t");
    let open_sig = signal(false);
    let running = Rc::new(Cell::new(false));
    let result = Rc::new(RefCell::new(cancel_value.clone()));
    let closed = Rc::new(Cell::new(false));
    let slot = Rc::new(RefCell::new(SlotState::Pending(None)));
    let region = Region::new();
    let ctl = DialogCtl { id: id.clone() };

    let has_buttons = !buttons.is_empty();
    let mut foot_children: Vec<View> = Vec::new();
    let mut ui_buttons: Vec<UiButton> = Vec::new();
    let mut first_btn_id: Option<String> = None;

    for b in buttons {
        let DialogButton {
            label,
            value,
            kind,
            left,
            default,
            disabled,
            busy_label,
            on_click,
        } = b;
        let mut btn = Btn::new(&label);
        if let Some(sig) = disabled {
            // Wie JS: ein externes disabled-Signal ist der Knopfzustand selbst.
            btn.disabled = sig;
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
                spawn(async move {
                    btn_a.busy(label_a.as_deref(), fut).await;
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

    let head = el("div")
        .class("dlg-head")
        .child(el("h2").attr("id", title_id.as_str()).child(title).build())
        .child(x_view)
        .build();
    let body_el = el("div").class("dlg-body").child(body).build();
    let foot_opt = if has_buttons {
        Some(el("div").class("dlg-foot").children(foot_children).build())
    } else {
        None
    };

    let trigger_submit = trigger.clone();
    let trigger_key = trigger.clone();
    let form_keydown = move |ev: &WebEvent| {
        if events::key(ev) != "Enter" || events::is_composing(ev) {
            return;
        }
        let Some(target) = events::target_el(ev) else {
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
        move |ev: &WebEvent| {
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
        let region_f = region.clone();
        move |_ev: &WebEvent| {
            if closed_f.replace(true) {
                return;
            }
            let res = result_f.borrow().clone();
            ENTRIES.with(|m| {
                m.borrow_mut().remove(&id_f);
            });
            region_f.clear();
            let list = DIALOG_LIST.with(|s| s.clone());
            list.update(|v| v.retain(|(k, _)| k != &id_f));
            resolve_slot(&slot_f, res);
        }
    };

    let id_view = id.clone();
    let open_view = open_sig.clone();
    let desc_view = described_by.filter(|s| !s.is_empty());
    region.set(|| {
        let form = el("form")
            .attr("method", "dialog")
            .class("dlg-form")
            .onsubmit(move || trigger_submit())
            .on(Ev::KeyDown, form_keydown)
            .child(head)
            .child(body_el)
            .child_opt(foot_opt)
            .build();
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
        dlg.bound_bool_attr("open", open_view)
            .on(Ev::Close, finish)
            .on(Ev::Cancel, cancel_handler)
            .child(form)
            .build()
    });

    ENTRIES.with(|m| {
        m.borrow_mut().insert(
            id.clone(),
            Rc::new(Entry {
                open: open_sig.clone(),
                cancel_value,
                result,
                closed,
            }),
        );
    });
    let list = DIALOG_LIST.with(|s| s.clone());
    list.update(|v| v.push((id.clone(), region.view())));

    // Lumen synchronisiert `open` per showModal()/close().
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

    DialogFut { slot }.await
}

struct UiButton {
    btn: Btn,
    kind: Kind,
    default: bool,
    click: Rc<dyn Fn()>,
}

/// Container, in den Dialoge eingehängt werden; einmal in der Shell.
pub fn host() -> View {
    let items = DIALOG_LIST.with(|s| s.clone());
    el("div")
        .attr("id", "dialogs")
        .child(each_signal(items))
        .build()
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
    let body = el("p").child(message).build();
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
    let dis = ok_disabled.clone();
    let word_owned = word.to_string();
    let input = el("input")
        .class("input")
        .class("mono")
        .attr("id", id.as_str())
        .attr("autocomplete", "off")
        .attr("spellcheck", "false")
        .oninput(move |v: String| {
            dis.set(v != word_owned);
        })
        .build();
    let label = el("label")
        .attr("for", id.as_str())
        .child("Zur Bestätigung ")
        .child(el("code").child(word).build())
        .child(" eingeben")
        .build();
    let field = el("div").class("field").child(label).child(input).build();
    // Wie JS: ein reiner Text wird in `<p>` gesetzt, ein fertiger View nicht.
    let message = match message {
        View::Text(s) => el("p").child(s).build(),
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
        .bound_attr("aria-invalid", invalid_sig.clone())
        .oninput({
            let value_in = value_sig.clone();
            let err_in = err_sig.clone();
            let invalid_in = invalid_sig.clone();
            move |v: String| {
                value_in.set(v);
                err_in.set(String::new());
                invalid_in.set("false".to_string());
            }
        })
        .build();

    let label = el("label").attr("for", id.as_str()).child(o.label).build();
    let mut field_b = el("div").class("field").child(label).child(input);
    if let Some(h) = hint.as_deref() {
        field_b = field_b.child(
            el("span")
                .class("hint")
                .attr("id", hint_id.as_str())
                .child(h)
                .build(),
        );
    }
    let err_el = el("div")
        .class("form-error")
        .attr("id", err_id.as_str())
        .attr("role", "alert")
        .child(err_sig.clone())
        .build();
    let field = field_b.child(err_el).build();

    let mut body_items = Vec::new();
    if let Some(intro) = intro {
        body_items.push(el("p").child(intro).build());
    }
    body_items.push(field);
    let body = fragment(body_items);

    let ok_btn = DialogButton::new(&ok_label, None, Kind::Filled).on_click({
        let value_c = value_sig.clone();
        let err_c = err_sig.clone();
        let invalid_c = invalid_sig.clone();
        let input_id = id.clone();
        let validate = o.validate.clone();
        let submit = o.submit.clone();
        move |ctl: DialogCtl| {
            let value_c = value_c.clone();
            let err_c = err_c.clone();
            let invalid_c = invalid_c.clone();
            let input_id = input_id.clone();
            let validate = validate.clone();
            let submit = submit.clone();
            Box::pin(async move {
                let v = value_c.get_untracked().trim().to_string();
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
                    err_c.set(p);
                    invalid_c.set("true".to_string());
                    let _ = dom::focus(&input_id);
                    return;
                }
                if let Some(f) = submit {
                    if let Err(msg) = f(v.clone()).await {
                        err_c.set(msg);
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
    let body = el("p")
        .child("Die geöffnete Notiz hat Änderungen, die noch nicht gespeichert sind.")
        .build();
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
