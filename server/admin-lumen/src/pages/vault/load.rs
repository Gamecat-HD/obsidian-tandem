//! Laden von Vault-Info/Dateien, Titel, Tab-Leiste und Kopfzustand
//! (app.js 2834-2925: `ctx.loadInfo`, `showNotFound`, `updateTitle`,
//! `renderHeadState`, `ctx.loadFiles`, `ctx.loadAll`, `ctx.reload`).
//! Auftrag: P-vault-load.

use crate::core::dom;
use crate::core::http::{enc, get_quiet, ApiError};
use crate::core::json::{list, J};
use crate::core::util::display_name;
use crate::pages::vault::ctx::VaultCtx;
use crate::pages::vault::{backups_tab, devices, doc, members, nav, trash, tree};
use crate::router;
use crate::state;
use crate::ui::page::loading_el;
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets;
use lumen::{el, fragment, View};
use serde_json::{json, Value};

/// `ctx.loadInfo()` (app.js 2835-2848): `GET spaces` (quiet) laden, `info`
/// setzen oder `not_found` zeigen, Titel/E2EE-Abzeichen/Kopf aktualisieren.
pub async fn load_info(ctx: &VaultCtx) {
    match get_quiet("spaces").await {
        Ok(v) => {
            if !ctx.alive.get() {
                return;
            }
            let entries = list(&v);
            state::set_spaces(entries.clone());
            let found = entries
                .iter()
                .find(|s| s.is_object() && s.s("id") == ctx.space)
                .cloned();
            *ctx.info.borrow_mut() = found;
            *ctx.info_error.borrow_mut() = None;
            if ctx.info.borrow().is_none() {
                show_not_found(ctx);
                return;
            }
        }
        Err(e) => {
            if !ctx.alive.get() {
                return;
            }
            *ctx.info_error.borrow_mut() = Some(e);
        }
    }
    let info = ctx.info.borrow().clone();
    let title = info
        .as_ref()
        .map(|i| i.s("name"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| ctx.space.clone());
    ctx.title_text.set(title);
    ctx.title_attr.set(format!("Kennung: {}", ctx.space));
    if let Some(i) = info.as_ref() {
        let st = state::e2ee_of(i);
        ctx.set_e2ee(st);
    }
    // e2eeBadge liest den Zustand aus dem Eintrag; ohne info zählt ctx.e2ee.
    let badge_src = info.unwrap_or_else(|| json!({ "e2ee": ctx.e2ee_state() }));
    match widgets::e2ee_badge(&badge_src, None) {
        Some(b) => ctx.e2ee_slot.set_view(b),
        None => ctx.e2ee_slot.clear(),
    }
    update_title(ctx);
    render_head_state(ctx);
}

/// `showNotFound()` (app.js 2849-2857): Inhalt von `ctx.root` durch die
/// „Vault nicht gefunden“-Seite ersetzen, `ctx.not_found = true`.
pub fn show_not_found(ctx: &VaultCtx) {
    ctx.not_found.set(true);
    state::set_dirty(None, None);
    let space = ctx.space.clone();
    ctx.root.set(move || {
        el("div")
            .class("page")
            .child(
                el("div")
                    .class("page-head")
                    .child(
                        el("h1")
                            .attr("tabindex", "-1")
                            .child("Vault nicht gefunden")
                            .build(),
                    )
                    .build(),
            )
            .child(
                el("p")
                    .child("Einen Vault mit der Kennung ")
                    .child(el("code").child(space).build())
                    .child(" gibt es nicht (mehr).")
                    .build(),
            )
            .child(
                el("p")
                    .child(
                        el("a")
                            .attr("href", "#/vaults")
                            .child("Zu den Vaults")
                            .build(),
                    )
                    .build(),
            )
            .build()
    });
    dom::set_title("Vault nicht gefunden");
}

/// `updateTitle()` (app.js 2858-2864): `document.title` setzen.
pub fn update_title(ctx: &VaultCtx) {
    let vn = ctx
        .info
        .borrow()
        .as_ref()
        .map(|i| i.s("name"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| ctx.space.clone());
    let tab = ctx.current_tab();
    let tab_name = match tab.as_str() {
        "_members" => Some("Mitglieder"),
        "_devices" => Some("Geräte"),
        "_trash" => Some("Papierkorb"),
        "_backups" => Some("Sicherungen"),
        _ => None,
    };
    let dirty = ctx.current_ed().map(|ed| ed.is_dirty()).unwrap_or(false);
    let middle = match tab_name {
        Some(name) => format!("{name} – "),
        None => match ctx.current_doc() {
            Some(d) => format!("{} – ", display_name(&d.path)),
            None => String::new(),
        },
    };
    let prefix = if dirty { "● " } else { "" };
    dom::set_title(&format!("{prefix}{middle}{vn}"));
}

fn count_text(n: Option<usize>) -> String {
    match n {
        Some(n) if n > 0 => n.to_string(),
        _ => String::new(),
    }
}

fn tab_link(tab: &str, label: &str, href: String, active: bool, count: Option<usize>) -> View {
    let mut a = el("a")
        .attr("href", href)
        .attr("data-tab", tab);
    if active {
        a = a.attr("aria-current", "page");
    }
    a.child(el("span").child(label).build())
        .child(el("span").class("n").child(count_text(count)).build())
        .build()
}

/// Tab-Links in `ctx.tabs` malen (Teil von `createVaultCtx` 2769-2771 und
/// `show` 2935-2939): `aria-current`, erster Link zurück zum offenen
/// Dokument, Zähler aus `renderHeadState` 2868-2874.
pub fn render_tabs(ctx: &VaultCtx) {
    let space = ctx.space.as_str();
    let base = format!("#/vault/{}", enc(space));
    let active = ctx.current_tab();
    let doc_href = match ctx.current_doc() {
        Some(d) => format!("{base}/{}", enc(&d.id)),
        None => base.clone(),
    };
    let members_n = if ctx.info.borrow().is_some() {
        Some(ctx.members().len())
    } else {
        None
    };
    let devices_n = ctx.users.borrow().as_ref().map(|users| {
        users
            .iter()
            .map(|u| {
                u.a("devices")
                    .iter()
                    .filter(|d| d.s("space") == ctx.space)
                    .count()
            })
            .sum::<usize>()
    });
    let trash_n = if ctx.files_loaded.get() {
        Some(ctx.files.borrow().iter().filter(|f| f.b("del")).count())
    } else {
        None
    };
    let links = vec![
        tab_link("", "Dateien", doc_href, active.is_empty(), None),
        tab_link(
            "_members",
            "Mitglieder",
            format!("{base}/_members"),
            active == "_members",
            members_n,
        ),
        tab_link(
            "_devices",
            "Geräte",
            format!("{base}/_devices"),
            active == "_devices",
            devices_n,
        ),
        tab_link(
            "_trash",
            "Papierkorb",
            format!("{base}/_trash"),
            active == "_trash",
            trash_n,
        ),
        tab_link(
            "_backups",
            "Sicherungen",
            format!("{base}/_backups"),
            active == "_backups",
            None,
        ),
    ];
    ctx.tabs.set(move || fragment(links));
}

/// `renderHeadState()` (app.js 2865-2880): Mitglieder-Hinweis, Tab-Zähler,
/// Knopf-Zustände, `no-tree`/`hidden`-Zustände, Drawer schließen bei E2EE.
pub fn render_head_state(ctx: &VaultCtx) {
    let members_empty = ctx.members().is_empty();
    let info_present = ctx.info.borrow().is_some();
    ctx.members_peek_hidden
        .set(!(info_present && members_empty));
    render_tabs(ctx);
    let disabled =
        ctx.info.borrow().is_none() || ctx.files_error.borrow().is_some() || ctx.locked();
    if let Some(b) = ctx.new_btn.borrow().as_ref() {
        b.set_disabled(disabled);
    }
    if let Some(b) = ctx.up_btn.borrow().as_ref() {
        b.set_disabled(disabled);
    }
    ctx.refresh_visibility();
    if ctx.locked() {
        ctx.set_drawer_open(false);
    }
}

/// `ctx.loadFiles()` (app.js 2881-2905): `GET spaces/{space}/files` (quiet),
/// E2EE-Sonderfall, Stempel, Kopf/Baum/Chips aktualisieren.
pub async fn load_files(ctx: &VaultCtx) {
    let result: Result<Value, ApiError> = if ctx.locked() {
        Err(ApiError {
            status: 409,
            message: "Ende-zu-Ende-verschlüsselt".to_string(),
            data: json!({ "error": "Ende-zu-Ende-verschlüsselt" }),
        })
    } else {
        let path = format!("spaces/{}/files", enc(&ctx.space));
        get_quiet(&path).await
    };
    if !ctx.alive.get() {
        return;
    }
    match result {
        Ok(r) => {
            *ctx.files.borrow_mut() = r.a("files");
            *ctx.online.borrow_mut() = r.a("online");
            *ctx.files_error.borrow_mut() = None;
            ctx.files_loaded.set(true);
            ctx.set_stamp(true);
        }
        Err(e) => {
            if e.is_e2ee() {
                if ctx.e2ee_state() == "off" {
                    ctx.set_e2ee("on");
                }
                *ctx.files.borrow_mut() = Vec::new();
                *ctx.online.borrow_mut() = Vec::new();
                *ctx.files_error.borrow_mut() = None;
                ctx.files_loaded.set(true);
                *ctx.search.borrow_mut() = None;
                ctx.set_stamp(true);
            } else {
                *ctx.files_error.borrow_mut() = Some(e);
                ctx.set_stamp(false);
            }
        }
    }
    render_head_state(ctx);
    if ctx.current_tab().is_empty() {
        tree::render_tree(ctx);
    }
    if ctx.current_doc().is_some() {
        doc::render_online_chips(ctx);
    }
}

/// `ctx.loadAll()` (app.js 2906-2909): Ladeanzeige in den Baum, Info und
/// Dateien parallel laden.
pub async fn load_all(ctx: &VaultCtx) {
    ctx.tree_scroll.set(|| loading_el(None));
    load_info(ctx).await;
    if !ctx.alive.get() || ctx.not_found.get() {
        return;
    }
    load_files(ctx).await;
}

/// `ctx.reload()` (app.js 2910-2925): `users` verwerfen, Info/Dateien neu
/// laden, aktiven Tab/Bereich bzw. offenes Dokument aktualisieren.
pub async fn reload(ctx: &VaultCtx) {
    *ctx.users.borrow_mut() = None;
    load_info(ctx).await;
    if !ctx.alive.get() || ctx.not_found.get() {
        return;
    }
    load_files(ctx).await;
    if !ctx.alive.get() || ctx.not_found.get() {
        return;
    }
    match ctx.current_tab().as_str() {
        "_members" => members::render_members(ctx).await,
        "_devices" => devices::render_devices(ctx).await,
        "_trash" => trash::render_trash(ctx),
        "_backups" => backups_tab::render_backups_tab(ctx).await,
        _ => {
            if let Some(doc_ref) = ctx.current_doc() {
                if ctx.files_error.borrow().is_some() {
                    return;
                }
                let entry = ctx.entry_by_id(&doc_ref.id);
                let live = match &entry {
                    Some(e) => !e.b("del"),
                    None => false,
                };
                if !live {
                    toast("Die geöffnete Datei wurde inzwischen gelöscht.", ToastKind::Info);
                    *ctx.doc.borrow_mut() = None;
                    *ctx.ed.borrow_mut() = None;
                    state::set_dirty(None, None);
                    router::navigate(&format!("#/vault/{}", enc(&ctx.space)));
                    return;
                }
                if let Some(e) = entry {
                    if let Some(d) = ctx.doc.borrow_mut().as_mut() {
                        d.path = e.s("path");
                    }
                }
                let dirty = ctx.current_ed().map(|ed| ed.is_dirty()).unwrap_or(false);
                if dirty {
                    doc::render_online_chips(ctx);
                    toast(
                        "Ungespeicherte Änderungen bleiben stehen – erst speichern, dann neu laden.",
                        ToastKind::Info,
                    );
                    return;
                }
                doc::open_doc(ctx, doc_ref.id, true).await;
            } else {
                nav::render_empty_pane(ctx);
            }
        }
    }
}
