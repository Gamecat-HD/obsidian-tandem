//! App-Rahmen (index.html + init aus app.js 5841-5860): Skip-Link, Kopf mit
//! Marke, Hauptnavigation und Konto-Link, `<main id="main">` (Router-Region),
//! Hosts für Toasts, Dialoge, Menü und Anmelde-Overlay; globale Tasten ("/"
//! springt ins Such-/Filterfeld), `beforeunload` bei ungespeicherten
//! Änderungen, Navigation mit Überlauf-Kante.
use crate::core::dom;
use crate::core::events::{self, Ev, On};
use crate::core::json::J;
use crate::core::region;
use lumen::{el, fragment, Computed, View};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::HtmlInputElement;

/// Navigationspunkte wie in index.html (`data-route`, `href`, Beschriftung).
const NAV: [(&str, &str, &str); 8] = [
    ("overview", "#/", "Übersicht"),
    ("vaults", "#/vaults", "Vaults"),
    ("users", "#/users", "Personen"),
    ("services", "#/services", "Schnittstellen"),
    ("backups", "#/backups", "Sicherungen"),
    ("stats", "#/stats", "Statistik"),
    ("audit", "#/audit", "Protokoll"),
    ("account", "#/account", "Konto"),
];

/// Einstieg aus `lib.rs`.
pub fn start() {
    // Panics mit Meldung in die Konsole (sonst nur "unreachable").
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&format!("panic: {info}").into());
    }));
    events::install();

    // Leerer Hash: wie `history.replaceState(... + '#/')` im JS, ohne Event.
    let hash = dom::location_hash();
    if hash.is_empty() || hash == "#" {
        dom::replace_hash("#/");
    }

    let view = shell();
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(app) = dom::by_id("app") {
            let mount = lumen::mount(&view, &app);
            std::mem::forget(mount);
        }
    }

    // setNav-Verhalten aus dem JS: aktiven Punkt bei Überlauf sichtbar machen.
    scroll_active_into_view();
    // Überlauf-Kante auch einmalig nach dem Einsetzen bewerten (setNav im JS);
    // danach bei jeder Größenänderung.
    update_nav_overflow();

    // "/" springt ins Such-/Filterfeld (Port von app.js 5851-5857).
    dom::listen(&dom::document(), "keydown", false, on_keydown).forget();
    // beforeunload bei ungespeicherten Änderungen (app.js 447-449).
    dom::listen(&dom::window(), "beforeunload", false, |e| {
        if crate::state::is_dirty() {
            e.prevent_default();
            let _ = js_sys::Reflect::set(
                &e,
                &JsValue::from_str("returnValue"),
                &JsValue::from_str(""),
            );
        }
    })
    .forget();
    dom::listen(&dom::window(), "resize", false, |_| update_nav_overflow()).forget();

    crate::router::start();
}

/// Wurzelbaum der Shell (ersetzt die statische Struktur aus index.html).
fn shell() -> View {
    // Skip-Link: kein Sprung per href, sondern Fokus auf <main> (app.js 5848).
    let skip = el("a")
        .class("skip")
        .attr("id", "skip")
        .attr("href", "#main")
        .on(Ev::Click, move |e| {
            e.prevent_default();
            if let Some(main) = dom::by_id("main") {
                dom::focus_el(&main, false);
            }
        })
        .child("Zum Inhalt springen")
        .build();

    let brand = el("a")
        .class("brand")
        .attr("href", "#/")
        .child("Tandem")
        .build();

    let nav = el("nav")
        .class("nav")
        .attr("id", "nav")
        .attr("aria-label", "Hauptnavigation")
        .children(NAV.iter().map(|&(route, href, label)| nav_link(route, href, label)))
        .build();

    let header = el("header")
        .class("top")
        .child(brand)
        .child(nav)
        .child(who_link())
        .build();

    let region = crate::router::main_region();
    let main = el("main")
        .attr("id", "main")
        .attr("tabindex", "-1")
        .child(region.view())
        .build();

    fragment(vec![
        skip,
        header,
        main,
        crate::ui::toast::host(),
        crate::ui::dialog::host(),
        crate::ui::menu::host(),
        crate::auth::overlay::host(),
    ])
}

/// Ein Navigationslink; `aria-current` hängt am aktiven Namen des Routers
/// ("page" für den aktiven Punkt, sonst "false" — gültiger ARIA-Wert, und
/// die CSS-Regel `.nav a[aria-current="page"]` greift nur beim aktiven).
fn nav_link(route: &'static str, href: &'static str, label: &'static str) -> View {
    let active = crate::router::active_nav();
    let route_owned = route.to_string();
    let aria = Computed::new(move || {
        if active.get() == route_owned {
            "page".to_string()
        } else {
            "false".to_string()
        }
    });
    let sig = aria.as_signal();
    // Die Shell-Wurzel lebt für die ganze Sitzungsdauer.
    std::mem::forget(aria);
    el("a")
        .attr("href", href)
        .attr("data-route", route)
        .bound_attr("aria-current", sig)
        .child(label)
        .build()
}

/// Konto-Link aus `state::me()` (Port von `setMe`, app.js 431-443):
/// ohne angemeldete Person gar kein Link (statt `hidden` im JS).
fn who_link() -> View {
    let me = crate::state::me();
    region::show(&me, move |me_val| {
        let Some(me_val) = me_val else {
            return fragment(Vec::<View>::new());
        };
        if !me_val.has("user") {
            return fragment(Vec::<View>::new());
        }
        let user = me_val.o("user");
        if user.is_null() {
            return fragment(Vec::<View>::new());
        }
        let id = user.s("id");
        let name = user.so("name").unwrap_or_else(|| id.clone());
        el("a")
            .class("who")
            .attr("id", "who")
            .attr("href", "#/account")
            .attr("aria-label", format!("Konto: {name}"))
            .attr("title", format!("Angemeldet als {id}"))
            .child(crate::ui::widgets::color_dot(
                user.so("color").as_deref(),
                None,
            ))
            .child(el("span").class("n").child(name).build())
            .build()
    })
}

/// Aktiven Navigationspunkt bei Überlauf in den sichtbaren Bereich holen
/// (Teil von `setNav`, app.js 1122).
fn scroll_active_into_view() {
    let active = crate::router::active_nav();
    region::effect(move || {
        let name = active.get();
        if name.is_empty() {
            return;
        }
        let Some(nav) = dom::by_id("nav") else {
            return;
        };
        if nav.scroll_width() <= nav.client_width() {
            return;
        }
        let links = dom::query_all("#nav a");
        let Some(link) = links.iter().find(|a| {
            a.get_attribute("data-route").as_deref() == Some(name.as_str())
        }) else {
            return;
        };
        let opts = web_sys::ScrollIntoViewOptions::new();
        opts.set_block(web_sys::ScrollLogicalPosition::Nearest);
        opts.set_inline(web_sys::ScrollLogicalPosition::Nearest);
        link.scroll_into_view_with_scroll_into_view_options(&opts);
    });
}

/// Klasse `overflowing` setzen, solange die Navigation überläuft
/// (app.js 5858, zusätzlich in `setNav` app.js 1125).
fn update_nav_overflow() {
    let Some(nav) = dom::by_id("nav") else {
        return;
    };
    let over = nav.scroll_width() > nav.client_width() + 1;
    let list = nav.class_list();
    if over {
        let _ = list.add_1("overflowing");
    } else {
        let _ = list.remove_1("overflowing");
    }
}

/// Globale Taste "/" (app.js 5851-5857).
fn on_keydown(ev: web_sys::Event) {
    if events::key(&ev) != "/" {
        return;
    }
    let (ctrl, meta, alt, _) = events::modifiers(&ev);
    if ctrl || meta || alt {
        return;
    }
    if let Some(a) = dom::active_element() {
        let editable = a
            .clone()
            .dyn_into::<web_sys::HtmlElement>()
            .map(|el| el.is_content_editable())
            .unwrap_or(false);
        let tag = a.tag_name().to_ascii_uppercase();
        if editable || matches!(tag.as_str(), "INPUT" | "TEXTAREA" | "SELECT") {
            return;
        }
    }
    if dom::query("dialog[open]").is_some() {
        return;
    }
    let Some(f) = dom::query("#main input[type=\"search\"]") else {
        return;
    };
    let Ok(input) = f.dyn_into::<HtmlInputElement>() else {
        return;
    };
    if input.offset_parent().is_none() {
        return;
    }
    ev.prevent_default();
    let _ = input.focus();
    let _ = input.select();
}
