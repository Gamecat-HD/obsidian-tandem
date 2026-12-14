//! Personen, Geräte, Einladungen (app.js 1566-2073).
//!
//! `mod.rs` portiert `viewUsers` (app.js 1573-1645): Seitenrahmen „Personen“,
//! Laden von Personen und Vaults über `crate::state::try_load_users(false)`/
//! `try_load_spaces(false)` (Fehler gehen wie im JS an den Loader),
//! Sortierung (ich zuerst, dann `collate`), Suchfeld,
//! Filter-Segmente, Zähler, Personenliste und Anlegen-Ablauf.
//! Die Geschwister-Module: `ctx` (gemeinsamer Zustand/Helfer, vollständig
//! implementiert), `person` (Personenzeile + Löschen), `person_details`
//! (Vaults/Geräte einer Person), `devices` (Gerätelisten/-zeilen),
//! `user_dialog` (Person anlegen/bearbeiten), `invite_dialog` (Einladungscode),
//! `cleanup_dialog` (Geräte aufräumen). Auftrag: P-users-mod.
pub mod cleanup_dialog;
pub mod ctx;
pub mod devices;
pub mod invite_dialog;
pub mod person;
pub mod person_details;
pub mod user_dialog;

use crate::core::dom;
use crate::core::fmt::{fmt_num, plural};
use crate::core::http::ApiError;
use crate::core::json::J;
use crate::core::region::{alive, Region};
use crate::core::task::spawn;
use crate::core::util::collate;
use crate::pages::users::ctx::UsersCtx;
use crate::state::{try_load_spaces, try_load_users};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::page::{empty_el, page, refresh_button, Loader};
use lumen::{el, fragment, signal, View};
use serde_json::Value;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context as TaskContext, Poll};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlInputElement, ScrollIntoViewOptions, ScrollLogicalPosition};

/// Filterknöpfe (`FILTERS`, app.js 1586): Schlüssel und Beschriftung.
const FILTERS: [(&str, &str); 4] = [
    ("all", "Alle"),
    ("online", "Online"),
    ("novault", "Ohne Vault"),
    ("devices", "Alte/gesperrte Geräte"),
];

/// JS `viewUsers(focusId)` (app.js 1573): Personenliste mit Filterwerkzeugen;
/// `focus` = Kennung einer Person aus der Route (`#/users/<id>`), die nach
/// dem Laden aufgeklappt und fokussiert wird.
pub fn view(focus: Option<String>) -> View {
    // JS `if (focusId) usersUi.open.add(focusId)` (leerer String ist falsch).
    let focus_id = focus.filter(|f| !f.is_empty());
    if let Some(id) = focus_id.as_deref() {
        ctx::set_open(id, true);
    }

    // Listen vor dem Loader anlegen: dessen Closure füllt sie beim Laden,
    // der Kontext entsteht erst hinterher über dieselbe `SharedLists`.
    let lists = ctx::new_lists();
    // Slot für den erst nach `Loader::new` erzeugten Kontext (Muster wie in
    // services/account): die Loader-Closure baut die Zeilen mit genau dieser
    // Instanz, die Kopfknöpfe nutzen dieselbe.
    let ctx_slot: Rc<RefCell<Option<UsersCtx>>> = Rc::new(RefCell::new(None));

    // Aktuelle IDs der Werkzeuge für DOM-Updates außerhalb der Loader-Closure
    // (z. B. Suchfeld leeren und Filter „all“ nach dem Anlegen).
    let search_slot: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let filter_slot: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));

    let cleanup_btn = Btn::new("Geräte aufräumen");
    let cleanup_for_load = cleanup_btn.clone();
    let ctx_slot_load = ctx_slot.clone();
    let search_slot_load = search_slot.clone();
    let filter_slot_load = filter_slot.clone();

    let loader = Loader::new("Die Personenliste", move || {
        let cleanup_btn = cleanup_for_load.clone();
        let ctx_slot = ctx_slot_load.clone();
        let search_slot = search_slot_load.clone();
        let filter_slot = filter_slot_load.clone();
        Box::pin(async move {
            // JS `await Promise.all([loadUsers(), loadSpaces()])` ohne
            // `.catch`: Fehler propagiert in den Loader (Fehlerkarte mit
            // „Erneut versuchen“), daher hier `?`.
            let (mut users, spaces) = LoadBoth::new().await?;
            // JS-Sortierung: ich zuerst, sonst `coll.compare(name || id)`.
            users.sort_by(|a, b| {
                let am = ctx::is_me(a);
                let bm = ctx::is_me(b);
                match (am, bm) {
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    _ => collate(&ctx::who_of(a), &ctx::who_of(b)),
                }
            });

            let Some(ctx) = ctx_slot.borrow().clone() else {
                // Slot ist vor dem ersten Laden gefüllt; ohne Kontext nichts
                // anzeigen statt abstürzen.
                return Ok::<View, ApiError>(View::Empty);
            };
            ctx.set_lists(users.clone(), spaces);

            let region = Region::new();
            let count_sig = signal(String::new());

            // `renderList()` (app.js 1602-1616): Zähler, Leerzustand, Zeilen,
            // Aufräum-Kandidaten im Knopf.
            let render: Rc<dyn Fn()> = {
                let ctx = ctx.clone();
                let users = users.clone();
                let region = region.clone();
                let count_sig = count_sig.clone();
                let cleanup_btn = cleanup_btn.clone();
                Rc::new(move || {
                    let shown: Vec<Value> = users.iter().filter(|u| matches(u)).cloned().collect();
                    let total = users.len();
                    let text = if shown.len() == total {
                        plural(total as f64, "Person", "Personen")
                    } else {
                        format!(
                            "{} von {}",
                            fmt_num(shown.len() as f64),
                            plural(total as f64, "Person", "Personen")
                        )
                    };
                    count_sig.set(text);

                    if total == 0 {
                        region.set(|| empty_el("Noch keine Personen.", None));
                        return;
                    }
                    if shown.is_empty() {
                        region.set(|| empty_el("Keine Person passt zum Filter.", None));
                        return;
                    }
                    let cand =
                        cleanup_dialog::cleanup_candidates(&users, true, 90.0).len();
                    let ctx_rows = ctx.clone();
                    region.set(move || {
                        let rows: Vec<View> = shown
                            .iter()
                            .map(|u| person::person_el(&ctx_rows, u))
                            .collect();
                        fragment(rows)
                    });
                    if cand > 0 {
                        cleanup_btn.set_label(&format!("Geräte aufräumen · {cand}"));
                    } else {
                        cleanup_btn.set_label("Geräte aufräumen");
                    }
                })
            };

            // Suchfeld `search` (app.js 1582).
            let search_id = dom::uid("people-search");
            *search_slot.borrow_mut() = Some(search_id.clone());
            let render_input = render.clone();
            let search = el("input")
                .class("input")
                .attr("id", search_id.as_str())
                .attr("type", "search")
                .attr("placeholder", "Name, Kennung oder Gerät")
                .attr("aria-label", "Personen filtern")
                .attr("autocomplete", "off")
                .attr("value", ctx::query())
                .oninput(move |v: String| {
                    ctx::set_query(&v);
                    render_input();
                })
                .build();

            // Filter-Segmente `seg` (app.js 1583-1585).
            let filter_btns: Vec<(&'static str, &'static str, Btn)> = FILTERS
                .iter()
                .map(|(k, l)| (*k, *l, Btn::new(l)))
                .collect();
            let filter_ids: Vec<(String, String)> = filter_btns
                .iter()
                .map(|(k, _, b)| ((*k).to_string(), b.id.clone()))
                .collect();
            *filter_slot.borrow_mut() = filter_ids.clone();
            let ids_shared = Rc::new(filter_ids);
            let mut seg_children: Vec<View> = Vec::new();
            for (k, _, btn) in filter_btns {
                let pressed = if ctx::filter() == k { "true" } else { "false" };
                let ids_click = ids_shared.clone();
                let render_click = render.clone();
                let k_owned = k.to_string();
                let view = btn.view_opts(
                    Kind::Tonal,
                    BtnOpts {
                        small: true,
                        attrs: vec![
                            ("data-k".to_string(), k.to_string()),
                            ("aria-pressed".to_string(), pressed.to_string()),
                        ],
                        ..Default::default()
                    },
                    move || {
                        ctx::set_filter(&k_owned);
                        set_filter_buttons(ids_click.as_slice(), &k_owned);
                        render_click();
                    },
                );
                seg_children.push(view);
            }
            let seg = el("div")
                .class("seg")
                .attr("role", "group")
                .attr("aria-label", "Anzeigen")
                .children(seg_children)
                .build();

            let count_el = el("span")
                .class("dim")
                .class("small")
                .class("count")
                .attr("aria-live", "polite")
                .child(count_sig)
                .build();

            // Erster Aufbau der Liste vor dem Zurückgeben (wie im JS).
            render();

            let tools = el("div")
                .class("people-tools")
                .child(search)
                .child(seg)
                .child(count_el)
                .build();
            let card = el("div")
                .class("card")
                .child(el("div").class("people").child(region.view()).build())
                .build();
            Ok::<View, ApiError>(fragment(vec![tools, card]))
        })
    });

    let ctx = UsersCtx::new_with_lists(loader.clone(), lists);
    *ctx_slot.borrow_mut() = Some(ctx.clone());

    let alive_tok = alive();

    // `cleanupBtn` (app.js 1590-1591).
    let cleanup_ctx = ctx.clone();
    let cleanup_alive = alive_tok.clone();
    let cleanup_btn_view = cleanup_btn.view(Kind::Tonal, move || {
        let ctx = cleanup_ctx.clone();
        let alive_tok = cleanup_alive.clone();
        spawn(async move {
            let users = ctx.users_snapshot();
            if cleanup_dialog::cleanup_dialog(&users).await && alive_tok.get() {
                ctx.reload(None).await;
            }
        });
    });

    // `createBtn` (app.js 1627-1640).
    let create_ctx = ctx.clone();
    let create_alive = alive_tok.clone();
    let create_search = search_slot.clone();
    let create_filter = filter_slot.clone();
    let create_btn_view = Btn::new("Neue Person").view(Kind::Filled, move || {
        let ctx = create_ctx.clone();
        let alive_tok = create_alive.clone();
        let search_slot = create_search.clone();
        let filter_slot = create_filter.clone();
        spawn(async move {
            let spaces = ctx.spaces_snapshot();
            let Some(r) = user_dialog::user_dialog(None, &spaces).await else {
                return;
            };
            if !alive_tok.get() {
                return;
            }
            ctx::set_open(&r.id, true);
            ctx::reset_filters();
            // Wie JS: `search.value = ''` und alle Knöpfe auf `all`.
            if let Some(id) = search_slot.borrow().as_deref() {
                clear_input_value(id);
            }
            let ids = filter_slot.borrow().clone();
            set_filter_buttons(&ids, "all");

            ctx.reload(Some(&ctx::person_key(&r.id))).await;
            if !alive_tok.get() {
                return;
            }
            mark_fresh(&r.id);
            if r.invite {
                let users = ctx.users_snapshot();
                if let Some(u) = users.iter().find(|x| x.s("id") == r.id) {
                    let spaces_now = ctx.spaces_snapshot();
                    invite_dialog::invite_dialog(
                        u,
                        &spaces_now,
                        ctx.reload_fn(),
                        invite_dialog::InviteOpts::default(),
                    )
                    .await;
                }
            }
        });
    });

    let head = fragment(vec![
        refresh_button(&loader),
        cleanup_btn_view,
        create_btn_view,
    ]);
    let out = page("Personen", Some(head), loader.view());

    // JS `page(...); await load(); ...`: erstes Laden über `ctx.reload(None)`,
    // danach ggf. Fokus auf die Person aus der Route.
    let load_ctx = ctx;
    let load_alive = alive_tok;
    spawn(async move {
        load_ctx.reload(None).await;
        if !load_alive.get() {
            return;
        }
        if let Some(id) = focus_id.as_deref() {
            focus_entry(id);
        }
    });

    out
}

/// JS `matches(u)` (app.js 1593-1601): Filter und Suchtext.
fn matches(u: &Value) -> bool {
    let devs = ctx::devices_of(u);
    let filter = ctx::filter();
    if filter == "online" && !devs.iter().any(|d| d.b("online")) {
        return false;
    }
    if filter == "novault" && !ctx::memberships_of(u).is_empty() {
        return false;
    }
    if filter == "devices"
        && !devs
            .iter()
            .any(|d| d.b("revoked") || ctx::device_stale(d) || !d.has("lastSeen"))
    {
        return false;
    }
    let q = ctx::query().trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    u.s("id").to_lowercase().contains(&q)
        || u.s("name").to_lowercase().contains(&q)
        || devs
            .iter()
            .any(|d| d.s("device").to_lowercase().contains(&q))
}

/// `aria-pressed` aller Filterknöpfe auf den aktiven Schlüssel setzen.
fn set_filter_buttons(ids: &[(String, String)], active: &str) {
    for (k, id) in ids {
        if let Some(el) = dom::by_id(id) {
            let _ = el.set_attribute(
                "aria-pressed",
                if k == active { "true" } else { "false" },
            );
        }
    }
}

/// Wert eines Suchfelds per DOM leeren.
fn clear_input_value(id: &str) {
    if let Some(el) = dom::by_id(id) {
        if let Ok(input) = el.dyn_into::<HtmlInputElement>() {
            input.set_value("");
        }
    }
}

/// Eintrag per `[data-key="person:<id>"]` suchen.
fn entry_el(id: &str) -> Option<Element> {
    let want = format!("person:{id}");
    dom::query_all("[data-key]")
        .into_iter()
        .find(|el| el.get_attribute("data-key").as_deref() == Some(want.as_str()))
}

/// `scrollIntoView({ block })` für ein gefundenes Element.
fn scroll_into(el: &Element, block: ScrollLogicalPosition) {
    let opts = ScrollIntoViewOptions::new();
    opts.set_block(block);
    el.scroll_into_view_with_scroll_into_view_options(&opts);
}

/// Neu angelegte Person hervorheben und in die Mitte scrollen
/// (app.js 1636-1637).
fn mark_fresh(id: &str) {
    let Some(el) = entry_el(id) else { return; };
    if let Ok(Some(person)) = el.closest(".person") {
        let _ = person.class_list().add_1("fresh");
    }
    scroll_into(&el, ScrollLogicalPosition::Center);
}

/// Eingangs-Fokus nach dem ersten Laden (app.js 1642-1643).
fn focus_entry(id: &str) {
    let Some(el) = entry_el(id) else { return; };
    scroll_into(&el, ScrollLogicalPosition::Start);
    if let Some(html) = el.dyn_ref::<web_sys::HtmlElement>() {
        dom::focus_el(html, true);
    }
}

/// Beide Lade-Anfragen parallel wie `Promise.all` (app.js 1611):
/// `loadUsers()` und `loadSpaces()` ohne Cache. Fehler werden wie im JS
/// an den Loader weitergereicht (vorrangig der Fehler der Personen).
struct LoadBoth {
    users: Option<Pin<Box<dyn Future<Output = Result<Vec<Value>, ApiError>>>>>,
    spaces: Option<Pin<Box<dyn Future<Output = Result<Vec<Value>, ApiError>>>>>,
    users_res: Option<Result<Vec<Value>, ApiError>>,
    spaces_res: Option<Result<Vec<Value>, ApiError>>,
}

impl LoadBoth {
    fn new() -> Self {
        Self {
            users: Some(Box::pin(try_load_users(false))),
            spaces: Some(Box::pin(try_load_spaces(false))),
            users_res: None,
            spaces_res: None,
        }
    }
}

impl Future for LoadBoth {
    type Output = Result<(Vec<Value>, Vec<Value>), ApiError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        let users_ready = match self.users.as_mut() {
            Some(f) => match f.as_mut().poll(cx) {
                Poll::Ready(v) => Some(v),
                Poll::Pending => None,
            },
            None => None,
        };
        if let Some(v) = users_ready {
            self.users = None;
            self.users_res = Some(v);
        }
        let spaces_ready = match self.spaces.as_mut() {
            Some(f) => match f.as_mut().poll(cx) {
                Poll::Ready(v) => Some(v),
                Poll::Pending => None,
            },
            None => None,
        };
        if let Some(v) = spaces_ready {
            self.spaces = None;
            self.spaces_res = Some(v);
        }
        match (self.users_res.take(), self.spaces_res.take()) {
            (Some(u), Some(s)) => Poll::Ready(match (u, s) {
                (Ok(u), Ok(s)) => Ok((u, s)),
                (Err(e), _) => Err(e),
                (_, Err(e)) => Err(e),
            }),
            (u, s) => {
                self.users_res = u;
                self.spaces_res = s;
                Poll::Pending
            }
        }
    }
}
