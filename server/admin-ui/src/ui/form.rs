//! Formularbausteine im App-Stil (Klassen `field`, `input`, `select`,
//! `hint`, `form-error`) mit Material-Farben.
use crate::core::dom::{self, Timer};
use crate::core::http::ApiError;
use crate::core::region::{alive, keep_effect, on_cleanup, Alive};
use crate::core::task::{spawn, BoxFut};
use lumivy::{el, view, ElementBuilder, Event, Signal, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, HtmlInputElement, HtmlSelectElement};

#[derive(Clone, Default)]
pub struct InputOpts {
    /// "text" (Standard), "password", "search", "email", "number", "url".
    pub kind: Option<String>,
    pub placeholder: Option<String>,
    pub mono: bool,
    pub autocomplete: Option<String>,
    pub maxlength: Option<u32>,
    pub aria_label: Option<String>,
    pub aria_describedby: Option<String>,
    pub required: bool,
    pub inputmode: Option<String>,
    pub pattern: Option<String>,
    pub spellcheck_off: bool,
    pub class: Option<String>,
    /// Gebunden an `aria-invalid="true"`.
    pub invalid: Option<Signal<bool>>,
    pub disabled: Option<Signal<bool>>,
}
/// `<input id class="input">`, schreibt Eingaben in `value` zurück.
pub fn text_input(id: &str, value: Signal<String>, opts: InputOpts) -> View {
    // Wie im JS: Tippen nimmt `aria-invalid` zurück.
    let bad = opts.invalid;
    let mut b = el("input")
        .class("input")
        .attr("id", id)
        .attr("type", opts.kind.clone().unwrap_or_else(|| "text".to_string()))
        .bind_value(value)
        .on_input(move |_| {
            if let Some(b) = bad {
                b.set(false);
            }
        });
    if opts.mono {
        b = b.class("mono");
    }
    if let Some(c) = opts.class.as_deref() {
        b = b.class(c);
    }
    if let Some(p) = opts.placeholder.as_deref() {
        b = b.attr("placeholder", p);
    }
    if let Some(a) = opts.autocomplete.as_deref() {
        b = b.attr("autocomplete", a);
    }
    if let Some(m) = opts.maxlength {
        b = b.attr("maxlength", m.to_string());
    }
    if let Some(l) = opts.aria_label.as_deref() {
        b = b.attr("aria-label", l);
    }
    if let Some(d) = opts.aria_describedby.as_deref() {
        b = b.attr("aria-describedby", d);
    }
    if let Some(m) = opts.inputmode.as_deref() {
        b = b.attr("inputmode", m);
    }
    if let Some(p) = opts.pattern.as_deref() {
        b = b.attr("pattern", p);
    }
    if opts.required {
        b = b.attr("required", "");
    }
    if opts.spellcheck_off {
        b = b.attr("spellcheck", "false");
    }
    if let Some(d) = opts.disabled {
        b = b.bound_bool_attr("disabled", d);
    }
    if let Some(bad) = opts.invalid {
        bind_invalid(id, bad);
    }
    b.build()
}
/// `<textarea id class="input">`, zweiseitig gebunden.
pub fn textarea(id: &str, value: Signal<String>, opts: InputOpts) -> View {
    let mut b = el("textarea")
        .class("input")
        .attr("id", id)
        .bind_value(value);
    if opts.mono {
        b = b.class("mono");
    }
    if let Some(c) = opts.class.as_deref() {
        b = b.class(c);
    }
    if let Some(p) = opts.placeholder.as_deref() {
        b = b.attr("placeholder", p);
    }
    if let Some(l) = opts.aria_label.as_deref() {
        b = b.attr("aria-label", l);
    }
    if let Some(d) = opts.aria_describedby.as_deref() {
        b = b.attr("aria-describedby", d);
    }
    if let Some(m) = opts.maxlength {
        b = b.attr("maxlength", m.to_string());
    }
    if opts.required {
        b = b.attr("required", "");
    }
    if opts.spellcheck_off {
        b = b.attr("spellcheck", "false");
    }
    if let Some(d) = opts.disabled {
        b = b.bound_bool_attr("disabled", d);
    }
    if let Some(bad) = opts.invalid {
        bind_invalid(id, bad);
    }
    b.build()
}
/// `<div class="field"><label for>label</label>{input}<span class="hint">…</span><div class="form-error" role="alert">{error}</div></div>`.
pub fn field(label: &str, input_id: &str, input: View, hint: Option<&str>, error: Option<Signal<String>>) -> View {
    let mut err = el("div")
        .class("form-error")
        .attr("id", format!("{}-err", input_id))
        .attr("role", "alert");
    if let Some(sig) = error {
        err = err.child(sig);
    }
    view! {
        <div class="field">
            <label for={input_id}>{label}</label>
            {input}
            {hint.map(|h| view! {
                <span class="hint" id={format!("{}-hint", input_id)}>{h}</span>
            })}
            {err.build()}
        </div>
    }
}
/// `<select class="select">`; `value` gebunden, `on_change` bei Auswahl.
pub fn select(id: &str, options: Vec<(String, String)>, value: Signal<String>, on_change: impl Fn(String) + 'static) -> View {
    let initial = normalize(&options, &value.get_untracked());
    select_view(id, &options, &initial, None, None)
        .bind_value(value)
        .on_change(move |want| on_change(want))
        .build()
}
pub const ROLES: [&str; 3] = ["read", "write", "owner"];
pub const ROLE_HINT: &str = "Lesen: nur ansehen · Schreiben: bearbeiten · Verwalten: zusätzlich in Obsidian einladen";
/// "Verwalten" / "Schreiben" / "Lesen".
pub fn role_label(r: &str) -> String {
    match r {
        "owner" => "Verwalten".to_string(),
        "write" => "Schreiben".to_string(),
        "read" => "Lesen".to_string(),
        // Wie `esc(r) || '–'`: unbekannte Rolle unverändert, leer als Gedankenstrich.
        "" => "–".to_string(),
        other => other.to_string(),
    }
}
/// Rollenauswahl (`roleSelect`).
pub fn role_select(id: &str, value: Signal<String>, label: &str, on_change: impl Fn(String) + 'static) -> View {
    let options: Vec<(String, String)> = ROLES
        .iter()
        .map(|r| ((*r).to_string(), role_label(r)))
        .collect();
    let initial = normalize(&options, &value.get_untracked());
    select_view(id, &options, &initial, Some(label), Some(ROLE_HINT))
        .bind_value(value)
        .on_change(move |want| on_change(want))
        .build()
}
/// Port von `commitSelect`: speichert erst die endgültige Wahl (700 ms nach
/// `change`, bei `blur` oder Enter), setzt bei Fehler zurück, `aria-busy`
/// während des Speicherns. `commit(neu, alt)`.
pub fn commit_select(
    id: &str,
    options: Vec<(String, String)>,
    initial: &str,
    label: &str,
    commit: impl Fn(String, String) -> BoxFut<Result<(), ApiError>> + 'static,
) -> View {
    commit_select_opts(id, options, initial, label, None, commit)
}

/// Wie [`commit_select`], zusätzlich mit `title` (im JS trägt die
/// Rollenauswahl den Hinweis `ROLE_HINT`).
pub fn commit_select_opts(
    id: &str,
    options: Vec<(String, String)>,
    initial: &str,
    label: &str,
    title: Option<&str>,
    commit: impl Fn(String, String) -> BoxFut<Result<(), ApiError>> + 'static,
) -> View {
    let init = normalize(&options, initial);
    let st = Rc::new(CommitSel {
        id: id.to_string(),
        last: RefCell::new(init.clone()),
        running: Cell::new(false),
        timer: RefCell::new(None),
        commit: Rc::new(commit),
    });
    let a = alive();

    // `change`: 700 ms warten (Pfeiltasten lösen sonst bei jedem Schritt aus).
    let change = {
        let st = st.clone();
        let a = a.clone();
        move |_ev: &Event| {
            if let Some(old) = st.timer.borrow_mut().take() {
                drop(old);
            }
            let st2 = st.clone();
            let a2 = a.clone();
            *st.timer.borrow_mut() = Some(dom::set_timeout(700, move || commit_run(st2.clone(), a2.clone())));
        }
    };
    let enter = {
        let st = st.clone();
        let a = a.clone();
        move |ev: &Event| {
            if ev.key().as_deref() == Some("Enter") {
                ev.prevent_default();
                commit_run(st.clone(), a.clone());
            }
        }
    };
    // `blur` als nativer Listener statt Lumivy-`on_blur`: Lumivy leitet alle
    // Events über eine gemeinsame Closure; ein synchron während eines
    // Lumivy-Handlers ausgelöstes blur würde sie rekursiv aufrufen.
    let blur_listener: Rc<RefCell<Option<dom::Listener>>> = Rc::new(RefCell::new(None));
    let blur_id = id.to_string();
    let mount_listener = blur_listener.clone();
    let mount_st = st.clone();
    let mount_a = a.clone();
    // Offener Timer und Listener sterben mit dem Bereich.
    let stc = st.clone();
    let cleanup_listener = blur_listener.clone();
    on_cleanup(move || {
        let _ = stc.timer.borrow_mut().take();
        cleanup_listener.borrow_mut().take();
    });

    select_view(id, &options, &init, Some(label), title)
        .on("change", change)
        .on("keydown", enter)
        .on_mount(move || {
            if let Some(el) = dom::by_id(&blur_id) {
                let st = mount_st.clone();
                let a = mount_a.clone();
                *mount_listener.borrow_mut() = Some(dom::listen(&el, "blur", false, move |_| {
                    commit_run(st.clone(), a.clone());
                }));
            }
        })
        .build()
}
/// Echte Checkbox `<label class="check"><input type=checkbox>label</label>`, gebunden.
pub fn checkbox(id: &str, label: &str, checked: Signal<bool>, on_change: impl Fn(bool) + 'static) -> View {
    let input = view! {
        <input type="checkbox" id={id} bind:checked={checked} on:change={move |_| on_change(checked.get())} />
    };
    // `checked`-Attribut ist nur der Startwert; die Property muss mit.
    let id_owned = id.to_string();
    keep_effect(move || {
        let on = checked.get();
        set_checked(&id_owned, on);
    });
    view! { <label class="check">{input}{label}</label> }
}
/// Feld für 6-stellige Codes (`totpInput`): Ziffern, Leerzeichen beim Einfügen entfernen.
pub fn totp_input(id: &str, value: Signal<String>) -> View {
    let id_owned = id.to_string();
    view! {
        <input
            class="input code"
            id={id}
            name="totp"
            inputmode="numeric"
            autocomplete="one-time-code"
            pattern="[0-9]{6}"
            maxlength="7"
            required
            aria-describedby="auth-error"
            bind:value={value}
            on:input={move |raw: String| {
                // Wie JS: alles außer Ziffern weg, höchstens sechs Stellen.
                let clean: String = raw.chars().filter(|c| c.is_ascii_digit()).take(6).collect();
                if clean != raw {
                    // Signal kann schon passen; Feld trotzdem direkt bereinigen.
                    set_input_value(&id_owned, &clean);
                }
                value.set(clean);
            }}
        />
    }
}

// --- intern ---------------------------------------------------------------

/// Zustand von `commitSelect`.
struct CommitSel {
    id: String,
    /// Zuletzt gespeicherter Wert.
    last: RefCell<String>,
    /// Läuft gerade ein Speichern?
    running: Cell<bool>,
    /// Offener 700-ms-Timer.
    timer: RefCell<Option<Timer>>,
    commit: Rc<dyn Fn(String, String) -> BoxFut<Result<(), ApiError>>>,
}

/// Ein Durchlauf von `run()` aus `commitSelect`.
fn commit_run(st: Rc<CommitSel>, a: Alive) {
    if st.running.get() {
        return;
    }
    let want = match select_value(&st.id) {
        Some(v) => v,
        None => return,
    };
    let last = st.last.borrow().clone();
    if want == last {
        return;
    }
    st.running.set(true);
    set_attr_opt(&st.id, "aria-busy", Some("true"));
    let commit = st.commit.clone();
    let id = st.id.clone();
    spawn(async move {
        let res = commit(want.clone(), last.clone()).await;
        if !a.get() {
            return;
        }
        match res {
            Ok(()) => {
                *st.last.borrow_mut() = want;
            }
            Err(_) => {
                // Fehler: Auswahl zurücksetzen (Toast kommt aus `api`).
                set_select_value(&id, &last);
            }
        }
        st.running.set(false);
        set_attr_opt(&id, "aria-busy", None);
        if select_value(&id).unwrap_or_default() != *st.last.borrow() {
            commit_run(st.clone(), a.clone());
        }
    });
}

/// `<select>` mit statischen Optionen; die zum Startwert passende ist `selected`.
fn select_view(
    id: &str,
    options: &[(String, String)],
    initial: &str,
    aria_label: Option<&str>,
    title: Option<&str>,
) -> ElementBuilder {
    let mut b = el("select").class("select").attr("id", id);
    if let Some(l) = aria_label {
        b = b.attr("aria-label", l);
    }
    if let Some(t) = title {
        b = b.attr("title", t);
    }
    for (v, l) in options {
        let mut o = el("option").attr("value", v.as_str()).child(l.as_str());
        if v == initial {
            o = o.attr("selected", "");
        }
        b = b.child(o.build());
    }
    b
}

/// `aria-invalid="true"` solange `bad`, sonst Attribut entfernt.
fn bind_invalid(id: &str, bad: Signal<bool>) {
    let id = id.to_string();
    keep_effect(move || {
        let on = bad.get();
        set_attr_opt(&id, "aria-invalid", if on { Some("true") } else { None });
    });
}

/// Startwert, der wirklich in den Optionen vorkommt (sonst die erste).
fn normalize(options: &[(String, String)], want: &str) -> String {
    if options.iter().any(|(v, _)| v == want) {
        want.to_string()
    } else {
        options.first().map(|(v, _)| v.clone()).unwrap_or_default()
    }
}

/// Element per `id`; fehlt es noch (Effekt vor dem Einhängen), im Microtask erneut.
fn with_el(id: &str, f: impl Fn(&HtmlElement) + Clone + 'static) {
    if let Some(el) = dom::by_id(id) {
        f(&el);
        return;
    }
    let id = id.to_string();
    dom::defer(move || {
        if let Some(el) = dom::by_id(&id) {
            f(&el);
        }
    });
}

fn set_select_value(id: &str, v: &str) {
    let v = v.to_string();
    with_el(id, move |el| {
        if let Some(sel) = el.clone().dyn_into::<HtmlSelectElement>().ok() {
            if sel.value() != v {
                sel.set_value(&v);
            }
        }
    });
}

fn set_input_value(id: &str, v: &str) {
    let v = v.to_string();
    with_el(id, move |el| {
        if let Some(input) = el.clone().dyn_into::<HtmlInputElement>().ok() {
            if input.value() != v {
                input.set_value(&v);
            }
        }
    });
}

fn set_checked(id: &str, on: bool) {
    with_el(id, move |el| {
        if let Some(input) = el.clone().dyn_into::<HtmlInputElement>().ok() {
            if input.checked() != on {
                input.set_checked(on);
            }
        }
    });
}

fn set_attr_opt(id: &str, name: &'static str, val: Option<&'static str>) {
    with_el(id, move |el| match val {
        Some(v) => {
            let _ = el.set_attribute(name, v);
        }
        None => {
            let _ = el.remove_attribute(name);
        }
    });
}

fn select_value(id: &str) -> Option<String> {
    let el = dom::by_id(id)?;
    el.dyn_into::<HtmlSelectElement>().ok().map(|s| s.value())
}
