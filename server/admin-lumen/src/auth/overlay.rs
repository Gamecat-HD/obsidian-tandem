//! Port des Overlays (app.js 518-562): `<dialog class="overlay" closedby="none">`
//! für Anmeldung und Einrichtung, lässt die Seite unangetastet; Esc schließt nicht.
use crate::auth::login;
use crate::core::dom;
use crate::core::events::{Ev, On};
use crate::core::http::get;
use crate::core::region::Region;
use crate::core::task::spawn;
use crate::state;
use lumen::{el, View};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlDialogElement, HtmlElement};

struct OverlayState {
    region: Option<Region>,
    held: bool,
    title_before: Option<String>,
}

thread_local! {
    static OVERLAY: RefCell<OverlayState> = RefCell::new(OverlayState {
        region: None,
        held: false,
        title_before: None,
    });
}

struct LoginSlot {
    /// `done` darf nur einmal wirksam werden.
    claimed: Cell<bool>,
    /// Alle Wartenden dürfen weiter.
    finished: Cell<bool>,
    wakers: RefCell<Vec<Waker>>,
}

struct WaitLogin(Rc<LoginSlot>);

impl Future for WaitLogin {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0.finished.get() {
            return Poll::Ready(());
        }
        self.0.wakers.borrow_mut().push(cx.waker().clone());
        if self.0.finished.get() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

thread_local! {
    static LOGIN: RefCell<Option<Rc<LoginSlot>>> = RefCell::new(None);
}

fn dialog_el() -> Option<HtmlDialogElement> {
    dom::by_id("overlay").and_then(|el| el.dyn_into::<HtmlDialogElement>().ok())
}

/// Host-Element; einmal in der Shell.
pub fn host() -> View {
    let region = Region::new();
    OVERLAY.with(|s| {
        s.borrow_mut().region = Some(region.clone());
    });
    el("dialog")
        .class("overlay md-dialog")
        .attr("id", "overlay")
        .attr("closedby", "none")
        .on(Ev::Cancel, |e| {
            // Esc schließt das Overlay nicht.
            e.prevent_default();
        })
        .on(Ev::Close, |_| {
            // Rückfall für Browser ohne closedby="none": sofort wieder öffnen.
            let held = OVERLAY.with(|s| s.borrow().held);
            if held {
                if let Some(dlg) = dialog_el() {
                    if !dlg.open() {
                        let _ = dlg.show_modal();
                    }
                }
            }
        })
        .child(region.view())
        .build()
}

pub fn show_overlay(content: View, title: &str) {
    let title_now = dom::document().title();
    let region = OVERLAY.with(|s| {
        let mut st = s.borrow_mut();
        st.held = true;
        if st.title_before.is_none() {
            st.title_before = Some(title_now);
        }
        let region = st.region.get_or_insert_with(Region::new).clone();
        region
    });
    region.set_view(content);
    if let Some(el) = dom::by_id("overlay") {
        let _ = el.set_attribute("aria-labelledby", "auth-title");
    }
    dom::set_title(title);
    if let Some(dlg) = dialog_el() {
        if !dlg.open() {
            let _ = dlg.show_modal();
        }
    }
    crate::ui::toast::raise();
}

pub fn hide_overlay() {
    let (region, title_before) = OVERLAY.with(|s| {
        let mut st = s.borrow_mut();
        st.held = false;
        (st.region.clone(), st.title_before.take())
    });
    if let Some(dlg) = dialog_el() {
        if dlg.open() {
            dlg.close();
        }
    }
    if let Some(region) = region {
        region.clear();
    }
    if let Some(title) = title_before {
        dom::document().set_title(&title);
    }
}

fn is_disabled(el: &Element) -> bool {
    js_sys::Reflect::get(
        el.unchecked_ref::<wasm_bindgen::JsValue>(),
        &wasm_bindgen::JsValue::from_str("disabled"),
    )
    .ok()
    .and_then(|v| v.as_bool())
    .unwrap_or(false)
}

/// Fokus an den Auslöser zurück (sobald wieder bedienbar), sonst auf den Inhalt.
fn restore_focus(back: Option<Element>) {
    dom::set_timeout(0, move || {
        if let Some(el) = back.as_ref() {
            let usable = el.is_connected() && el.tag_name() != "BODY" && !is_disabled(el);
            if usable {
                if let Some(h) = el.dyn_ref::<HtmlElement>() {
                    dom::focus_el(h, true);
                    return;
                }
            }
        }
        if let Some(main) = dom::by_id("main") {
            dom::focus_el(&main, true);
        }
    })
    .forget();
}

/// Anmeldung erzwingen (`reason`: "expired" | "logout" | "again" | "start");
/// löst auf, sobald wieder angemeldet. Gleichzeitige Aufrufe teilen sich eine Anmeldung.
pub async fn require_login(reason: &str) {
    let existing = LOGIN.with(|c| c.borrow().clone());
    if let Some(slot) = existing {
        WaitLogin(slot).await;
        return;
    }
    let slot = Rc::new(LoginSlot {
        claimed: Cell::new(false),
        finished: Cell::new(false),
        wakers: RefCell::new(Vec::new()),
    });
    let installed = LOGIN.with(|c| {
        let mut b = c.borrow_mut();
        if b.is_some() {
            false
        } else {
            *b = Some(slot.clone());
            true
        }
    });
    if !installed {
        let existing = LOGIN.with(|c| c.borrow().clone());
        if let Some(other) = existing {
            WaitLogin(other).await;
        }
        return;
    }

    let back = dom::active_element();
    let done_slot = slot.clone();
    let done: Rc<dyn Fn()> = Rc::new(move || {
        if done_slot.claimed.replace(true) {
            return;
        }
        let slot = done_slot.clone();
        let back = back.clone();
        spawn(async move {
            match get("me").await {
                Ok(me) => state::set_me(Some(me)),
                Err(_) => state::set_me(None),
            }
            hide_overlay();
            LOGIN.with(|c| {
                let mut b = c.borrow_mut();
                let same = b
                    .as_ref()
                    .map(|s| Rc::ptr_eq(s, &slot))
                    .unwrap_or(false);
                if same {
                    *b = None;
                }
            });
            slot.finished.set(true);
            let wakers: Vec<Waker> = slot.wakers.borrow_mut().drain(..).collect();
            for w in wakers {
                w.wake();
            }
            restore_focus(back);
        });
    });
    login::show_login(done, reason, None);
    WaitLogin(slot).await;
}
