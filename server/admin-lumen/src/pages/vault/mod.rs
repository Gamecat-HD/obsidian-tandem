//! Vault-Detail (app.js 2715-4106): Baum, Editor, Vorschau, Mitglieder,
//! Geräte, Papierkorb, Sicherungen. Bleibt beim Wechsel zwischen Tabs/Dateien
//! desselben Vaults erhalten (Router ruft dann `update`).
//! Auftrag: P-vault-mod.
pub mod actions;
pub mod backups_tab;
pub mod conflict;
pub mod ctx;
pub mod devices;
pub mod doc;
pub mod editor;
pub mod history;
pub mod load;
pub mod members;
pub mod nav;
pub mod preview;
pub mod search;
pub mod trash;
pub mod trash_conflict;
pub mod tree;
pub mod tree_events;
pub mod upload;
pub mod util;

use crate::core::dom;
use crate::core::events::{key, Ev, On};
use crate::core::http::enc;
use crate::core::region::{effect, on_cleanup};
use crate::core::task::{spawn, BoxFut};
use crate::pages::vaults::ctx::MenuActions;
use crate::pages::vaults::vault_menu;
use crate::router;
use crate::state;
use crate::ui::btn::{busy_click, Btn, BtnOpts, Kind};
use crate::ui::menu::{menu_button, MenuBtnOpts};
use lumen::{el, Signal, View};
use serde_json::json;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, Node};

/// Tabs, zwischen denen der Editor erhalten bleibt (VAULT_TABS im JS).
pub const VAULT_TABS: &[&str] = &["_members", "_devices", "_trash", "_backups"];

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

/// `hidden` eines Knopfs an ein Signal binden (Ziel per Kennung).
fn bind_hidden(id: String, sig: Signal<bool>) {
    effect(move || {
        let hidden = sig.get();
        let id = id.clone();
        with_el(&id, move |el| el.set_hidden(hidden));
    });
}

/// Attribut an ein Signal binden; immer im Microtask, damit beim Neuaufbau
/// nicht ein noch nicht ersetztes altes Element mit fester Kennung getroffen wird.
fn bind_attr_deferred(id: String, name: &'static str, sig: Signal<String>) {
    effect(move || {
        let val = sig.get();
        let id = id.clone();
        dom::defer(move || {
            if let Some(el) = dom::by_id(&id) {
                let _ = el.set_attribute(name, &val);
            }
        });
    });
}

/// JS: `vaultMore.classList.remove('icon')`; `ui::menu` setzt `btn-icon`.
fn strip_menu_icon() {
    dom::defer(|| {
        if let Some(el) = dom::query(".vault .toolbar button[aria-label=\"Vault-Aktionen\"]") {
            let cl = el.class_list();
            let _ = cl.remove_1("icon");
            let _ = cl.remove_1("btn-icon");
        }
    });
}

/// Drawer-Helfer (app.js 2805-2822): Zustand in `ctx`, Fokus hier.
fn toggle_drawer(ctx: &ctx::VaultCtx, open: Option<bool>) {
    let was = ctx.drawer_open.get_untracked();
    let o = open.unwrap_or(!was);
    ctx.set_drawer_open(o);
    if o && !was {
        let _ = dom::focus(ctx::FILTER_ID);
    } else if !o && was && util::narrow() {
        let tree_id = format!("tree-{}", ctx.space);
        if let Some(tree) = dom::by_id(&tree_id) {
            if let Some(active) = dom::active_element() {
                let tree_node: &Node = tree.unchecked_ref();
                let active_node: &Node = active.unchecked_ref();
                if tree_node.contains(Some(active_node)) {
                    let _ = dom::focus(ctx::DRAWER_BTN_ID);
                }
            }
        }
    }
}

/// Gerüst `createVaultCtx` (app.js 2766-2803).
fn build_root(ctx: &ctx::VaultCtx) -> View {
    // --- Kopf
    let drawer_btn = {
        let mut b = Btn::new("Ordner");
        b.id = ctx::DRAWER_BTN_ID.to_string();
        b
    };
    let drawer_id = drawer_btn.id.clone();
    let c_drawer = ctx.clone();
    let drawer_view = drawer_btn.view_opts(
        Kind::Tonal,
        BtnOpts {
            class: Some("drawer-btn".into()),
            attrs: vec![
                ("aria-controls".into(), format!("tree-{}", ctx.space)),
                ("aria-expanded".into(), "false".into()),
            ],
            ..Default::default()
        },
        move || toggle_drawer(&c_drawer, None),
    );
    bind_attr_deferred(drawer_id, "aria-expanded", ctx.drawer_expanded.clone());

    let new_btn = Btn::new("Neue Notiz");
    *ctx.new_btn.borrow_mut() = Some(new_btn.clone());
    let c_new = ctx.clone();
    let new_view = new_btn.view_opts(Kind::Tonal, BtnOpts::default(), move || {
        let c = c_new.clone();
        spawn(async move {
            let folder = c.current_folder();
            actions::new_note(&c, &folder).await;
        });
    });
    bind_hidden(new_btn.id.clone(), ctx.new_hidden.clone());

    let up_btn = Btn::new("Hochladen");
    *ctx.up_btn.borrow_mut() = Some(up_btn.clone());
    let c_up = ctx.clone();
    let up_view = up_btn.view_opts(
        Kind::Tonal,
        BtnOpts {
            title: Some("Dateien hochladen".into()),
            ..Default::default()
        },
        move || {
            upload::upload_dialog(&c_up, c_up.current_folder(), None);
        },
    );
    bind_hidden(up_btn.id.clone(), ctx.up_hidden.clone());

    let stamp = el("span")
        .bound_attr("class", ctx.stamp_class.clone())
        .attr("aria-live", "polite")
        .bound_attr("title", ctx.stamp_title.clone())
        .child(ctx.stamp_text.clone())
        .build();

    let refresh_btn = Btn::new("Aktualisieren");
    *ctx.refresh_btn.borrow_mut() = Some(refresh_btn.clone());
    let c_refresh = ctx.clone();
    let refresh_click = busy_click(&refresh_btn, Some("Aktualisiere …"), move || {
        let c = c_refresh.clone();
        Box::pin(async move {
            load::reload(&c).await;
        })
    });
    let refresh_view = refresh_btn.view_opts(Kind::Tonal, BtnOpts::default(), refresh_click);

    let c_menu = ctx.clone();
    let fallback_space = ctx.space.clone();
    let menu_view = menu_button(
        "Vault-Aktionen",
        move || {
            let info = c_menu.info.borrow().clone().unwrap_or_else(|| {
                json!({
                    "id": fallback_space.clone(),
                    "name": fallback_space.clone(),
                    "stats": {},
                    "members": []
                })
            });
            let c_change = c_menu.clone();
            vault_menu(
                info,
                MenuActions {
                    on_change: Some(Rc::new(move |_id: Option<String>| -> BoxFut<()> {
                        let c = c_change.clone();
                        Box::pin(async move {
                            load::load_info(&c).await;
                        })
                    })),
                    on_delete: Some(Rc::new(|| -> BoxFut<()> {
                        Box::pin(async move {
                            ctx::deactivate_active();
                            state::set_dirty(None, None);
                            router::navigate("#/vaults");
                        })
                    })),
                },
            )
        },
        MenuBtnOpts {
            small: false,
            title: Some("Umbenennen, exportieren, wiederherstellen, löschen".into()),
            text: Some("Vault …".into()),
        },
    );
    strip_menu_icon();

    let toolbar = el("div")
        .class("toolbar")
        .child(drawer_view)
        .child(new_view)
        .child(up_view)
        .child(stamp)
        .child(refresh_view)
        .child(menu_view)
        .build();

    let head = el("div")
        .class("vault-head")
        .child(
            el("div")
                .class("vh-title")
                .child(
                    el("span")
                        .class("crumb")
                        .child(el("a").attr("href", "#/vaults").child("Vaults").build())
                        .child(
                            el("span")
                                .attr("aria-hidden", "true")
                                .child(" / ")
                                .build(),
                        )
                        .build(),
                )
                .child(
                    el("h1")
                        .attr("title", ctx.title_attr.clone())
                        .child(ctx.title_text.clone())
                        .build(),
                )
                .child(
                    el("span")
                        .class("e2ee-slot")
                        .child(ctx.e2ee_slot.view())
                        .build(),
                )
                .child(
                    el("a")
                        .class("members-peek")
                        .class("none")
                        .attr("href", format!("#/vault/{}/_members", enc(&ctx.space)))
                        .bound_bool_attr("hidden", ctx.members_peek_hidden.clone())
                        .child("Niemand hat Zugriff")
                        .build(),
                )
                .build(),
        )
        .child(
            el("nav")
                .class("tabs")
                .attr("aria-label", "Vault-Bereiche")
                .child(ctx.tabs.view())
                .build(),
        )
        .child(toolbar)
        .build();

    // --- Baum-Leiste
    let close_btn = Btn::new("Schließen");
    let c_close = ctx.clone();
    let close_view = close_btn.view_opts(
        Kind::Tonal,
        BtnOpts {
            small: true,
            class: Some("drawer-close".into()),
            ..Default::default()
        },
        move || toggle_drawer(&c_close, Some(false)),
    );

    let c_filter_in = ctx.clone();
    let filter_input = el("input")
        .class("input")
        .attr("type", "search")
        .attr("placeholder", "Dateien filtern")
        .attr("aria-label", "Dateien filtern")
        .attr("autocomplete", "off")
        .attr("id", ctx::FILTER_ID)
        .bound_attr("value", ctx.filter_input.clone())
        .oninput(move |v: String| {
            c_filter_in.filter_input.set(v);
            c_filter_in.search.borrow_mut().take();
            tree::render_tree(&c_filter_in);
        })
        .on(Ev::KeyDown, {
            let c = ctx.clone();
            move |e| {
                if key(e) == "Escape" && !c.filter_input.get_untracked().is_empty() {
                    e.prevent_default();
                    e.stop_propagation();
                    c.filter_input.set(String::new());
                    tree::render_tree(&c);
                }
            }
        })
        .build();

    let c_search_in = ctx.clone();
    let search_input = el("input")
        .class("input")
        .attr("type", "search")
        .attr("placeholder", "Volltext suchen (Enter)")
        .attr("aria-label", "Volltext suchen")
        .attr("autocomplete", "off")
        .attr("id", ctx::SEARCH_ID)
        .bound_attr("value", ctx.search_input.clone())
        .oninput(move |v: String| {
            c_search_in.search_input.set(v.clone());
            if v.trim().is_empty() && c_search_in.search.borrow().is_some() {
                c_search_in.search.borrow_mut().take();
                tree::render_tree(&c_search_in);
            }
        })
        .on(Ev::KeyDown, {
            let c = ctx.clone();
            move |e| {
                if key(e) == "Enter" {
                    e.prevent_default();
                    let q = c.search_input.get_untracked().trim().to_string();
                    let cc = c.clone();
                    spawn(async move {
                        search::run_search(&cc, &q).await;
                    });
                }
            }
        })
        .build();

    let tree_scroll = el("div")
        .class("tree-scroll")
        .attr("id", ctx::TREE_SCROLL_ID)
        .child(ctx.tree_scroll.view())
        .build();

    let tree_tools = el("div")
        .class("tree-tools")
        .child(close_view)
        .child(filter_input)
        .child(search_input)
        .build();

    let c_key = ctx.clone();
    let c_ctxm = ctx.clone();
    let c_dragover = ctx.clone();
    let c_dragleave = ctx.clone();
    let c_drop = ctx.clone();
    let aside = el("aside")
        .bound_attr("class", ctx.tree_class.clone())
        .attr("id", format!("tree-{}", ctx.space))
        .attr("aria-label", "Dateien")
        .bound_bool_attr("inert", ctx.tree_inert.clone())
        .child(tree_tools)
        .child(tree_scroll)
        .on(Ev::KeyDown, move |e| {
            if key(e) == "Escape" && c_key.drawer_open.get_untracked() {
                e.prevent_default();
                toggle_drawer(&c_key, Some(false));
            }
            tree_events::on_tree_keydown(&c_key, e);
        })
        .on(Ev::ContextMenu, move |e| {
            tree_events::on_tree_context_menu(&c_ctxm, e);
        })
        .on(Ev::DragOver, move |e| {
            tree_events::on_tree_dragover(&c_dragover, e);
        })
        .on(Ev::DragLeave, move |e| {
            tree_events::on_tree_dragleave(&c_dragleave, e);
        })
        .on(Ev::Drop, move |e| {
            tree_events::on_tree_drop(&c_drop, e);
        })
        .build();

    let c_backdrop = ctx.clone();
    let backdrop = el("div")
        .bound_attr("class", ctx.backdrop_class.clone())
        .onclick(move || toggle_drawer(&c_backdrop, Some(false)))
        .build();

    let c_file_keys = ctx.clone();
    let file_pane = el("section")
        .class("file-pane")
        .attr("id", ctx::FILE_PANE_ID)
        .attr("aria-label", "Inhalt")
        .bound_bool_attr("hidden", ctx.file_hidden.clone())
        .child(ctx.file_pane.view())
        .on(Ev::KeyDown, move |e| {
            let f = c_file_keys.ed_keys.borrow().clone();
            if let Some(f) = f {
                f(e);
            }
        })
        .build();

    let tab_pane = el("section")
        .class("file-pane")
        .class("tab-pane")
        .attr("id", ctx::TAB_PANE_ID)
        .bound_bool_attr("hidden", ctx.tab_hidden.clone())
        .child(ctx.tab_pane.view())
        .build();

    let body = el("div")
        .class("vault-body")
        .child(aside)
        .child(backdrop)
        .child(file_pane)
        .child(tab_pane)
        .build();

    el("div")
        .bound_attr("class", ctx.root_class.clone())
        .child(head)
        .child(body)
        .build()
}

pub fn view(space: String, sub: String) -> View {
    let ctx = ctx::VaultCtx::new(space);
    let ctx_build = ctx.clone();
    ctx.root.set(move || build_root(&ctx_build));
    let v = ctx.root.view();
    load::render_tabs(&ctx);
    // Drawer-Inert bei Breitenwechsel unter 900 px nachziehen.
    let ctx_mq = ctx.clone();
    if let Ok(Some(mql)) = dom::window().match_media("(max-width: 900px)") {
        let target: &web_sys::EventTarget = mql.unchecked_ref();
        let listener = dom::listen(target, "change", false, move |_| {
            ctx_mq.sync_inert();
        });
        on_cleanup(move || drop(listener));
    }
    ctx::install(ctx.clone());
    let c = ctx.clone();
    spawn(async move {
        load::load_all(&c).await;
        if !c.alive.get() || c.not_found.get() {
            return;
        }
        nav::show(&c, sub).await;
    });
    v
}
/// Ist die Vault-Ansicht für `space` gerade aktiv (im DOM)?
pub fn is_active(space: &str) -> bool {
    ctx::is_active(space)
}
/// Würde ein Wechsel zu `sub` den Editor behalten (vaultKeepsEditor)?
pub fn keeps_editor(space: &str, sub: &str) -> bool {
    ctx::keeps_editor(space, sub)
}
/// Innerhalb der aktiven Vault-Ansicht zu `sub` wechseln.
pub fn update(sub: String) {
    ctx::update_active(sub);
}
/// Aktive Ansicht vergessen (Router beim Verlassen).
pub fn deactivate() {
    ctx::deactivate_active();
}
