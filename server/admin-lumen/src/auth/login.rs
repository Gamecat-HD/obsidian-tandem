//! Port von `showLogin`, `showSecondFactor`, `applyLock`, `markInvalid`
//! (app.js 563-750).
use crate::auth::overlay::{hide_overlay, show_overlay};
use crate::auth::webauthn::{has_webauthn, passkey_assert};
use crate::core::dom;
use crate::core::events::{target_el, Ev, On};
use crate::core::fmt;
use crate::core::http::{api, ApiError, Method, Opts};
use crate::core::json::J;
use crate::core::prefs;
use crate::core::task::spawn;
use crate::state::{me, set_me};
use crate::ui::btn::{button_opts, Btn, BtnOpts, Kind};
use crate::ui::form::{text_input, totp_input, InputOpts};
use lumen::{el, signal, Signal, View};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    /// Gemeinsamer Sperr-Timer (wie `lockTimer` im JS).
    static LOCK_TIMER: RefCell<Option<dom::Timer>> = RefCell::new(None);
}

/// Schritt 1: Kennung + Passwort. `done` nach erfolgreicher Anmeldung.
pub fn show_login(done: Rc<dyn Fn()>, reason: &str, note: Option<String>) {
    let err = signal(String::new());
    let invalid_user = signal(false);
    let invalid_pass = signal(false);

    let me_val = me().get_untracked();
    let me_present = me_val.as_ref().map_or(false, |v| !v.is_null());

    let mut initial_user = String::new();
    if reason != "logout" {
        if let Some(v) = me_val.as_ref() {
            if !v.is_null() {
                let u = v.o("user");
                if !u.is_null() {
                    initial_user = u.s("id");
                }
            }
        }
    }
    if initial_user.is_empty() {
        initial_user = prefs::read_pref("login.user").unwrap_or_default();
    }

    let user_val = signal(initial_user);
    let pass_val = signal(String::new());

    let sub: Option<String> = note
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if reason == "expired" && me_present {
                Some("Die Sitzung ist abgelaufen. Nach der Anmeldung geht es an derselben Stelle weiter.".to_string())
            } else if reason == "logout" {
                Some("Abgemeldet.".to_string())
            } else {
                None
            }
        });

    let submit_btn = Btn::new("Weiter");
    let submitting = Rc::new(Cell::new(false));

    let on_submit: Rc<dyn Fn()> = {
        let err = err.clone();
        let invalid_user = invalid_user.clone();
        let invalid_pass = invalid_pass.clone();
        let user_val = user_val.clone();
        let pass_val = pass_val.clone();
        let submit_btn = submit_btn.clone();
        let submitting = submitting.clone();
        let done = done.clone();
        Rc::new(move || {
            if submitting.get() || submit_btn.disabled.get_untracked() {
                return;
            }
            submitting.set(true);
            if user_val.get_untracked().trim().is_empty() {
                submitting.set(false);
                mark_invalid_login(&invalid_user, &invalid_pass, &err, Some("l-user"), "Kennung eingeben.");
                return;
            }
            if pass_val.get_untracked().is_empty() {
                submitting.set(false);
                mark_invalid_login(&invalid_user, &invalid_pass, &err, Some("l-pass"), "Passwort eingeben.");
                return;
            }
            mark_invalid_login(&invalid_user, &invalid_pass, &err, None, "");

            let btn = submit_btn.clone();
            let btn_call = btn.clone();
            let user_val = user_val.clone();
            let pass_val = pass_val.clone();
            let err = err.clone();
            let invalid_user = invalid_user.clone();
            let invalid_pass = invalid_pass.clone();
            let submitting = submitting.clone();
            let done = done.clone();
            spawn(async move {
                btn_call
                    .busy(Some("Prüfe …"), async move {
                        let uid = user_val.get_untracked().trim().to_string();
                        let password = pass_val.get_untracked();
                        let opts = Opts {
                            method: Method::Post,
                            body: Some(json!({ "user": uid, "password": password })),
                            quiet: true,
                            no_auth: true,
                            ..Default::default()
                        };
                        match api("login", opts).await {
                            Ok(r) => {
                                prefs::write_pref("login.user", &uid);
                                let r = if r.is_null() { json!({}) } else { r };
                                show_second_factor(done.clone(), r, uid);
                            }
                            Err(ex) => {
                                if apply_lock(&ex, &btn, &err) {
                                    return;
                                }
                                err.set(ex.message.clone());
                                if ex.status == 401 {
                                    pass_val.set(String::new());
                                    mark_invalid_login(
                                        &invalid_user,
                                        &invalid_pass,
                                        &err,
                                        Some("l-pass"),
                                        &ex.message,
                                    );
                                }
                            }
                        }
                    })
                    .await;
                submitting.set(false);
            });
        })
    };

    let user_input = text_input(
        "l-user",
        user_val.clone(),
        InputOpts {
            autocomplete: Some("username".to_string()),
            required: true,
            aria_describedby: Some("auth-error".to_string()),
            spellcheck_off: true,
            invalid: Some(invalid_user.clone()),
            ..Default::default()
        },
    );
    let pass_input = text_input(
        "l-pass",
        pass_val.clone(),
        InputOpts {
            kind: Some("password".to_string()),
            autocomplete: Some("current-password".to_string()),
            required: true,
            aria_describedby: Some("auth-error".to_string()),
            invalid: Some(invalid_pass.clone()),
            ..Default::default()
        },
    );

    let submit_handler = on_submit.clone();
    let form = el("form")
        .class("auth")
        .attr("novalidate", "")
        .onsubmit(move || submit_handler())
        .child(el("h1").attr("id", "auth-title").child("Tandem Admin").build())
        .child_opt(sub.map(|s| el("p").class("sub").child(s).build()))
        .child(
            el("div")
                .class("field")
                .child(el("label").attr("for", "l-user").child("Kennung").build())
                .child(user_input)
                .build(),
        )
        .child(
            el("div")
                .class("field")
                .child(el("label").attr("for", "l-pass").child("Passwort").build())
                .child(pass_input)
                .build(),
        )
        .child(
            el("div")
                .class("form-error")
                .attr("id", "auth-error")
                .attr("role", "alert")
                .child(err.clone())
                .build(),
        )
        .child(submit_btn.view_opts(
            Kind::Filled,
            BtnOpts {
                submit: true,
                ..Default::default()
            },
            || {},
        ))
        .build();

    show_overlay(form, "Anmelden");
    let focus_id = if !user_val.get_untracked().is_empty() {
        "l-pass"
    } else {
        "l-user"
    };
    let _ = dom::focus(focus_id);
}

/// Schritt 2: Passkey (sofort abgefragt) oder Code. `r` = Antwort von POST login.
pub fn show_second_factor(done: Rc<dyn Fn()>, r: Value, uid: String) {
    let r = if r.is_null() { json!({}) } else { r };
    let methods = r.a("methods");
    let passkey_val = r.o("passkey");
    let has_passkey = r.b("passkey") || passkey_val.is_object();
    let can_passkey =
        methods.iter().any(|m| crate::core::json::text(m) == "passkey") && has_passkey && has_webauthn();
    let ticket = r.s("ticket");

    let err = signal(String::new());
    let finished = Rc::new(Cell::new(false));
    let pk_shown = Rc::new(Cell::new(false));

    let finish: Rc<dyn Fn(Value)> = {
        let finished = finished.clone();
        let done = done.clone();
        Rc::new(move |me_v: Value| {
            finished.set(true);
            let me_opt = if me_v.is_null() { None } else { Some(me_v) };
            set_me(me_opt);
            hide_overlay();
            done();
        })
    };

    let restart: Rc<dyn Fn(String)> = {
        let finished = finished.clone();
        let done = done.clone();
        Rc::new(move |msg: String| {
            if !finished.get() {
                let note = if msg.is_empty() {
                    "Anmeldung abgelaufen – bitte noch einmal mit Passwort anmelden.".to_string()
                } else {
                    msg
                };
                show_login(done.clone(), "again", Some(note));
            }
        })
    };

    // --- Code-Eingabe (immer möglich)
    let totp_sig = signal(String::new());
    let code_btn = Btn::new("Anmelden");
    let code_busy = Rc::new(Cell::new(false));

    let submit_totp: Rc<dyn Fn()> = {
        let totp_sig = totp_sig.clone();
        let code_btn = code_btn.clone();
        let code_busy = code_busy.clone();
        let err = err.clone();
        let finished = finished.clone();
        let ticket = ticket.clone();
        let finish = finish.clone();
        let restart = restart.clone();
        Rc::new(move || {
            if code_busy.get() || code_btn.disabled.get_untracked() || finished.get() {
                return;
            }
            code_busy.set(true);
            let code = totp_sig.get_untracked().trim().to_string();
            if !is_six_digits(&code) {
                code_busy.set(false);
                mark_invalid_totp(&err, true, "Sechsstelligen Code aus der Authenticator-App eingeben.");
                return;
            }
            mark_invalid_totp(&err, false, "");

            let btn = code_btn.clone();
            let btn_call = btn.clone();
            let totp_sig = totp_sig.clone();
            let code_busy = code_busy.clone();
            let err = err.clone();
            let finished = finished.clone();
            let ticket = ticket.clone();
            let finish = finish.clone();
            let restart = restart.clone();
            spawn(async move {
                btn_call
                    .busy(Some("Anmelden …"), async move {
                        let opts = Opts {
                            method: Method::Post,
                            body: Some(json!({ "ticket": ticket, "code": code })),
                            quiet: true,
                            no_auth: true,
                            ..Default::default()
                        };
                        match api("login/totp", opts).await {
                            Ok(v) => {
                                if !finished.get() {
                                    finish(v);
                                }
                            }
                            Err(ex) => {
                                if is_expired(&ex) {
                                    restart(ex.message.clone());
                                    return;
                                }
                                totp_sig.set(String::new());
                                if !apply_lock(&ex, &btn, &err) {
                                    mark_invalid_totp(&err, true, &ex.message);
                                } else {
                                    let _ = dom::focus("l-totp");
                                }
                            }
                        }
                    })
                    .await;
                code_busy.set(false);
            });
        })
    };

    let build_code: Rc<dyn Fn() -> View> = {
        let err = err.clone();
        let totp_sig = totp_sig.clone();
        let code_btn = code_btn.clone();
        let submit_totp = submit_totp.clone();
        let done = done.clone();
        let uid = uid.clone();
        Rc::new(move || {
            let submit_input = submit_totp.clone();
            let totp_check_sig = totp_sig.clone();
            let totp_node = totp_input("l-totp", totp_sig.clone());
            let totp_wrap = el("div")
                .on(Ev::Input, move |e| {
                    if let Some(t) = target_el(e) {
                        let _ = t.remove_attribute("aria-invalid");
                    }
                    let submit = submit_input.clone();
                    let sig = totp_check_sig.clone();
                    dom::defer(move || {
                        if is_six_digits(sig.get_untracked().trim()) {
                            submit();
                        }
                    });
                })
                .child(totp_node)
                .build();

            let submit_form = submit_totp.clone();
            let back = back_anchor(done.clone(), None);
            el("form")
                .class("auth")
                .attr("novalidate", "")
                .onsubmit(move || submit_form())
                .child(el("h1").attr("id", "auth-title").child("Tandem Admin").build())
                .child(
                    el("p")
                        .class("sub")
                        .child("Konto ")
                        .child(el("strong").child(uid.clone()).build())
                        .child(" · zweiter Schritt")
                        .build(),
                )
                .child(
                    el("div")
                        .class("field")
                        .child(
                            el("label")
                                .attr("for", "l-totp")
                                .child("Code aus der Authenticator-App")
                                .build(),
                        )
                        .child(totp_wrap)
                        .build(),
                )
                .child(
                    el("div")
                        .class("form-error")
                        .attr("id", "auth-error")
                        .attr("role", "alert")
                        .child(err.clone())
                        .build(),
                )
                .child(code_btn.view_opts(
                    Kind::Filled,
                    BtnOpts {
                        submit: true,
                        ..Default::default()
                    },
                    || {},
                ))
                .child(el("p").class("back").child(back).build())
                .build()
        })
    };

    let show_code: Rc<dyn Fn()> = {
        let build_code = build_code.clone();
        let err = err.clone();
        let pk_shown = pk_shown.clone();
        Rc::new(move || {
            err.set(String::new());
            pk_shown.set(false);
            show_overlay(build_code(), "Anmelden");
            let _ = dom::focus("l-totp");
        })
    };

    if !can_passkey {
        show_code();
        return;
    }

    // --- Passkey
    let ctx = PasskeyCtx {
        ticket,
        pk: passkey_val,
        err: err.clone(),
        finished: finished.clone(),
        pk_shown: pk_shown.clone(),
        running: Rc::new(Cell::new(false)),
        finish: finish.clone(),
        restart: restart.clone(),
    };

    let pk_btn = Btn::new("Mit Passkey bestätigen");
    let pk_click_ctx = ctx.clone();
    let pk_click_btn = pk_btn.clone();
    let code_link = button_opts(
        "Stattdessen Code eingeben",
        Kind::Text,
        BtnOpts::default(),
        move || show_code(),
    );

    let back_cb: Option<Rc<dyn Fn()>> = {
        let pk_shown = pk_shown.clone();
        Some(Rc::new(move || pk_shown.set(false)))
    };
    let back = back_anchor(done.clone(), back_cb);

    let pk_box = el("div")
        .class("auth")
        .child(el("h1").attr("id", "auth-title").child("Tandem Admin").build())
        .child(
            el("p")
                .class("sub")
                .child("Konto ")
                .child(el("strong").child(uid.clone()).build())
                .child(" · zweiter Schritt")
                .build(),
        )
        .child(
            el("p")
                .class("sub")
                .attr("aria-live", "polite")
                .child("Bitte den Passkey bestätigen – z. B. per Fingerabdruck, Gesicht oder Sicherheitsschlüssel.")
                .build(),
        )
        .child(
            el("div")
                .class("form-error")
                .attr("id", "auth-error")
                .attr("role", "alert")
                .child(err.clone())
                .build(),
        )
        .child(pk_btn.view(Kind::Filled, move || {
            begin_passkey(pk_click_ctx.clone(), pk_click_btn.clone());
        }))
        .child(
            el("p")
                .class("back")
                .child(code_link)
                .child(" · ")
                .child(back)
                .build(),
        )
        .build();

    pk_shown.set(true);
    show_overlay(pk_box, "Anmelden");
    let _ = dom::focus(&pk_btn.id);
    begin_passkey(ctx, pk_btn);
}

#[derive(Clone)]
struct PasskeyCtx {
    ticket: String,
    pk: Value,
    err: Signal<String>,
    finished: Rc<Cell<bool>>,
    pk_shown: Rc<Cell<bool>>,
    running: Rc<Cell<bool>>,
    finish: Rc<dyn Fn(Value)>,
    restart: Rc<dyn Fn(String)>,
}

enum PasskeyErr {
    Cancelled,
    Security,
    Other,
}

fn classify_passkey_error(msg: &str) -> PasskeyErr {
    let m = msg.trim();
    if m == "NotAllowedError"
        || m.starts_with("NotAllowedError:")
        || m.contains("NotAllowedError")
        || m.contains("timed out or was not allowed")
        || m.contains("not allowed")
    {
        PasskeyErr::Cancelled
    } else if m == "SecurityError"
        || m.starts_with("SecurityError:")
        || m.contains("SecurityError")
        || m.contains("relying party")
        || m.contains("registrable domain")
    {
        PasskeyErr::Security
    } else {
        PasskeyErr::Other
    }
}

fn begin_passkey(ctx: PasskeyCtx, btn: Btn) {
    let btn_outer = btn.clone();
    spawn(async move {
        let ctx_inner = ctx.clone();
        let btn_inner = btn_outer.clone();
        btn_outer
            .busy(Some("Warte auf Passkey …"), async move {
                passkey_attempt(ctx_inner, btn_inner).await;
            })
            .await;
    });
}

async fn passkey_attempt(ctx: PasskeyCtx, btn: Btn) {
    if ctx.finished.get() || ctx.running.replace(true) {
        return;
    }
    ctx.err.set(String::new());
    passkey_steps(&ctx, &btn).await;
    ctx.running.set(false);
}

async fn passkey_steps(ctx: &PasskeyCtx, btn: &Btn) {
    let credential = match passkey_assert(&ctx.pk).await {
        Ok(c) => c,
        Err(msg) => {
            match classify_passkey_error(&msg) {
                PasskeyErr::Cancelled => {}
                PasskeyErr::Security => {
                    ctx.err.set("Der Passkey passt nicht zu dieser Adresse.".to_string());
                }
                PasskeyErr::Other => {
                    ctx.err.set(format!("Passkey nicht möglich: {msg}"));
                }
            }
            return;
        }
    };
    if ctx.finished.get() || !ctx.pk_shown.get() {
        return;
    }
    let opts = Opts {
        method: Method::Post,
        body: Some(json!({ "ticket": ctx.ticket, "credential": credential })),
        quiet: true,
        no_auth: true,
        ..Default::default()
    };
    match api("login/passkey", opts).await {
        Ok(me_v) => {
            if !ctx.finished.get() {
                (ctx.finish)(me_v);
            }
        }
        Err(ex) => {
            if is_expired(&ex) {
                (ctx.restart)(ex.message.clone());
            } else if !apply_lock(&ex, btn, &ctx.err) {
                ctx.err.set(ex.message.clone());
            }
        }
    }
}

/// Port von `markInvalid` für die beiden Felder aus Schritt 1.
fn mark_invalid_login(
    invalid_user: &Signal<bool>,
    invalid_pass: &Signal<bool>,
    err: &Signal<String>,
    bad: Option<&str>,
    text: &str,
) {
    invalid_user.set(false);
    invalid_pass.set(false);
    if let Some(id) = bad {
        if id == "l-user" {
            invalid_user.set(true);
        } else if id == "l-pass" {
            invalid_pass.set(true);
        }
        let _ = dom::focus(id);
    }
    err.set(text.to_string());
}

/// `markInvalid` für das TOTP-Feld (`totp_input` liefert kein Invalid-Signal).
fn mark_invalid_totp(err: &Signal<String>, bad: bool, text: &str) {
    if let Some(el) = dom::by_id("l-totp") {
        if bad {
            let _ = el.set_attribute("aria-invalid", "true");
        } else {
            let _ = el.remove_attribute("aria-invalid");
        }
    }
    if bad {
        let _ = dom::focus("l-totp");
    }
    err.set(text.to_string());
}

fn is_six_digits(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_expired(ex: &ApiError) -> bool {
    ex.status == 401
        && (ex.message.contains("abgelaufen") || ex.message.contains("nicht mehr vorhanden"))
}

fn parse_lock_minutes(message: &str) -> Option<u64> {
    let bytes = message.as_bytes();
    let mut i = 0usize;
    while i + 4 <= bytes.len() {
        if &bytes[i..i + 3] == b"in " {
            let start = i + 3;
            let mut j = start;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > start && j + 4 <= bytes.len() && &bytes[j..j + 4] == b" min" {
                let digits = std::str::from_utf8(&bytes[start..j]).ok()?;
                if let Ok(n) = digits.parse::<u64>() {
                    return Some(n);
                }
            }
        }
        i += 1;
    }
    None
}

/// Port von `applyLock`: 429 mit "in N min" sperrt den Knopf lokal.
fn apply_lock(ex: &ApiError, submit: &Btn, err: &Signal<String>) -> bool {
    if ex.status != 429 {
        return false;
    }
    let Some(mins) = parse_lock_minutes(&ex.message) else {
        return false;
    };
    let until = dom::now_ms() + (mins as f64) * 60000.0;
    err.set(format!(
        "Zu viele Fehlversuche. Anmelden wieder ab {} Uhr möglich.",
        fmt::fmt_time(until)
    ));

    let btn_now = submit.clone();
    dom::set_timeout(0, move || btn_now.set_disabled(true)).forget();

    let remaining = (until - dom::now_ms()).max(0.0);
    let ms = if remaining > u32::MAX as f64 {
        u32::MAX
    } else {
        remaining.ceil() as u32
    };
    let btn_later = submit.clone();
    let err_later = err.clone();
    let timer = dom::set_timeout(ms, move || {
        btn_later.set_disabled(false);
        err_later.set(String::new());
    });
    LOCK_TIMER.with(|slot| {
        *slot.borrow_mut() = Some(timer);
    });
    true
}

/// `<a href="#/">Zurück</a>` mit `preventDefault` und zurück zu Schritt 1.
fn back_anchor(done: Rc<dyn Fn()>, extra: Option<Rc<dyn Fn()>>) -> View {
    el("a")
        .attr("href", "#/")
        .child("Zurück")
        .on(Ev::Click, move |e| {
            e.prevent_default();
            if let Some(f) = &extra {
                f();
            }
            show_login(done.clone(), "", None);
        })
        .build()
}
