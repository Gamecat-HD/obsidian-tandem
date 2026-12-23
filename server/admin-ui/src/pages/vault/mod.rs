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
use crate::core::http::enc;
use crate::core::region::on_cleanup;
use crate::core::task::{spawn, BoxFut};
use crate::pages::vaults::ctx::MenuActions;
use crate::pages::vaults::vault_menu;
use crate::router;
use crate::state;
use crate::ui::btn::{busy_click, Btn, BtnOpts, Kind};
use crate::ui::menu::{menu_button, MenuBtnOpts};
use lumivy::{effect, view, Signal, View};
use serde_json::json;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, Node};

/// Tabs, zwischen denen der Editor erhalten bleibt (VAULT_TABS im JS).
pub const VAULT_TABS: &[&str] = &["_members", "_devices", "_trash", "_backups"];

/// Rohes DOM-Event aus einem Lumivy-Event.
fn raw_event(ev: &lumivy::Event) -> Option<&web_sys::Event> {
    ev.raw().and_then(|r| r.downcast_ref::<web_sys::Event>())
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
    bind_attr_deferred(drawer_id, "aria-expanded", ctx.drawer_expanded);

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
    bind_hidden(new_btn.id.clone(), ctx.new_hidden);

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
    bind_hidden(up_btn.id.clone(), ctx.up_hidden);

    let stamp = view! {
        <span class={ctx.stamp_class} aria-live="polite" title={ctx.stamp_title}>{ctx.stamp_text}</span>
    };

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

    let toolbar = view! {
        <div class="toolbar">
            {drawer_view}
            {new_view}
            {up_view}
            {stamp}
            {refresh_view}
            {menu_view}
        </div>
    };

    let head = view! {
        <div class="vault-head">
            <div class="vh-title">
                <span class="crumb">
                    <a href="#/vaults">"Vaults"</a>
                    <span aria-hidden="true">" / "</span>
                </span>
                <h1 title={ctx.title_attr}>{ctx.title_text}</h1>
                <span class="e2ee-slot">{ctx.e2ee_slot.view()}</span>
                <a
                    class="members-peek"
                    class="none"
                    href={format!("#/vault/{}/_members", enc(&ctx.space))}
                    hidden={ctx.members_peek_hidden}
                >"Niemand hat Zugriff"</a>
            </div>
            <nav class="tabs" aria-label="Vault-Bereiche">{ctx.tabs.view()}</nav>
            {toolbar}
        </div>
    };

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
    let c = ctx.clone();
    let filter_input = view! {
        <input
            class="input"
            type="search"
            placeholder="Dateien filtern"
            aria-label="Dateien filtern"
            autocomplete="off"
            id={ctx::FILTER_ID}
            bind:value={ctx.filter_input}
            on:input={move |_v: String| {
                c_filter_in.search.borrow_mut().take();
                tree::render_tree(&c_filter_in);
            }}
            on:keydown={move |key: String| {
                // Das Filterfeld behandelt Escape selbst; Ereignis nicht
                // zusätzlich als Drawer-Schließen werten.
                if key == "Escape"
                    && !c.filter_input.get_untracked().is_empty()
                {
                    if let Some(ev) = lumivy::current_event() {
                        ev.prevent_default();
                        ev.stop_propagation();
                    }
                    c.filter_input.set(String::new());
                    tree::render_tree(&c);
                }
            }}
        />
    };

    let c_search_in = ctx.clone();
    let c = ctx.clone();
    let search_input = view! {
        <input
            class="input"
            type="search"
            placeholder="Volltext suchen (Enter)"
            aria-label="Volltext suchen"
            autocomplete="off"
            id={ctx::SEARCH_ID}
            bind:value={ctx.search_input}
            on:input={move |v: String| {
                if v.trim().is_empty() && c_search_in.search.borrow().is_some() {
                    c_search_in.search.borrow_mut().take();
                    tree::render_tree(&c_search_in);
                }
            }}
            on:keydown={move |key: String| {
                if key == "Enter" {
                    if let Some(ev) = lumivy::current_event() {
                        ev.prevent_default();
                    }
                    let q = c.search_input.get_untracked().trim().to_string();
                    let cc = c.clone();
                    spawn(async move {
                        search::run_search(&cc, &q).await;
                    });
                }
            }}
        />
    };

    let tree_scroll = view! {
        <div class="tree-scroll" id={ctx::TREE_SCROLL_ID}>{ctx.tree_scroll.view()}</div>
    };

    let tree_tools = view! {
        <div class="tree-tools">
            {close_view}
            {filter_input}
            {search_input}
        </div>
    };

    let c_key = ctx.clone();
    let c_ctxm = ctx.clone();
    let c_dragover = ctx.clone();
    let c_dragleave = ctx.clone();
    let c_drop = ctx.clone();
    let aside = view! {
        <aside
            class={ctx.tree_class}
            id={format!("tree-{}", ctx.space)}
            aria-label="Dateien"
            inert={ctx.tree_inert}
            on:keydown={move |key: String| {
                let ev = lumivy::current_event();
                let raw = ev.as_ref().and_then(raw_event);
                if key == "Escape" {
                    if c_key.drawer_open.get_untracked() {
                        if let Some(ev) = &ev {
                            ev.prevent_default();
                        }
                        toggle_drawer(&c_key, Some(false));
                    }
                }
                if let Some(raw) = raw {
                    tree_events::on_tree_keydown(&c_key, raw);
                }
            }}
            on:contextmenu={move |ev: &lumivy::Event| {
                if let Some(raw) = raw_event(ev) {
                    tree_events::on_tree_context_menu(&c_ctxm, raw);
                }
            }}
            on:dragover={move |ev: &lumivy::Event| {
                if let Some(raw) = raw_event(ev) {
                    tree_events::on_tree_dragover(&c_dragover, raw);
                }
            }}
            on:dragleave={move |ev: &lumivy::Event| {
                if let Some(raw) = raw_event(ev) {
                    tree_events::on_tree_dragleave(&c_dragleave, raw);
                }
            }}
            on:drop={move |ev: &lumivy::Event| {
                if let Some(raw) = raw_event(ev) {
                    tree_events::on_tree_drop(&c_drop, raw);
                }
            }}
        >
            {tree_tools}
            {tree_scroll}
        </aside>
    };

    let c_backdrop = ctx.clone();
    let backdrop = view! {
        <div class={ctx.backdrop_class} on:click={move || toggle_drawer(&c_backdrop, Some(false))}></div>
    };

    let c_file_keys = ctx.clone();
    let file_pane = view! {
        <section
            class="file-pane"
            id={ctx::FILE_PANE_ID}
            aria-label="Inhalt"
            hidden={ctx.file_hidden}
            on:keydown={move |_key: String| {
                let ev = lumivy::current_event();
                let Some(raw) = ev.as_ref().and_then(raw_event) else {
                    return;
                };
                let f = c_file_keys.ed_keys.borrow().clone();
                if let Some(f) = f {
                    f(raw);
                }
            }}
        >
            {ctx.file_pane.view()}
        </section>
    };

    let tab_pane = view! {
        <section
            class="file-pane"
            class="tab-pane"
            id={ctx::TAB_PANE_ID}
            hidden={ctx.tab_hidden}
        >
            {ctx.tab_pane.view()}
        </section>
    };

    let body = view! {
        <div class="vault-body">
            {aside}
            {backdrop}
            {file_pane}
            {tab_pane}
        </div>
    };

    view! {
        <div class={ctx.root_class}>
            {head}
            {body}
        </div>
    }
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
