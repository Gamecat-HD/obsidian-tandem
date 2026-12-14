//! Navigation innerhalb des Vaults: Tab-/Dateiwechsel, Editor schließen,
//! leerer Inhaltsbereich (app.js 2927-2994: `ctx.show`, `closeEditor`,
//! `renderEmptyPane`). Auftrag: P-vault-nav.

use crate::core::dom;
use crate::core::http::enc;
use crate::core::json::J;
use crate::core::task::spawn;
use crate::core::util::{dirname, display_name};
use crate::pages::vault::ctx::VaultCtx;
use crate::state;
use crate::ui::btn::{button, Kind};
use crate::ui::page::{error_el, loading_el};
use crate::ui::widgets::{e2ee_notice, time_el, TimeOpts};
use lumen::{el, fragment, View};
use std::cmp::Ordering;
use std::rc::Rc;

use super::{actions, backups_tab, devices, doc, load, members, trash, tree, upload, VAULT_TABS};

/// `ctx.show(sub)` (app.js 2928-2965): Tab oder Dokument anzeigen; beim
/// Wechsel Dateien -> Tab bleibt der Editor in `file_pane` versteckt
/// (`ctx.stash`), beim Zurückwechseln zum selben Dokument nur einblenden.
pub async fn show(ctx: &VaultCtx, sub: String) {
    let mut sub = sub;
    let tab = if VAULT_TABS.contains(&sub.as_str()) {
        sub.clone()
    } else {
        String::new()
    };
    if ctx.current_tab().is_empty() && !tab.is_empty() && ctx.current_doc().is_some() {
        ctx.stash.set(true);
    }
    ctx.set_tab(&tab);
    load::render_tabs(ctx);
    if !tab.is_empty() || ctx.locked() {
        ctx.set_drawer_open(false);
    }
    load::update_title(ctx);
    match tab.as_str() {
        "_members" => {
            members::render_members(ctx).await;
            return;
        }
        "_devices" => {
            devices::render_devices(ctx).await;
            return;
        }
        "_trash" => {
            trash::render_trash(ctx);
            return;
        }
        "_backups" => {
            backups_tab::render_backups_tab(ctx).await;
            return;
        }
        _ => {}
    }
    if !sub.is_empty() && ctx.locked() {
        let to = format!("#/vault/{}", enc(&ctx.space));
        dom::replace_hash(&to);
        state::set_current_hash(&to);
        sub.clear();
    }
    if sub.is_empty() {
        ctx.stash.set(false);
        close_editor(ctx);
        render_empty_pane(ctx);
        tree::render_tree(ctx);
        load::update_title(ctx);
        return;
    }
    if ctx.stash.get() {
        if let Some(current) = ctx.current_doc() {
            if current.id == sub {
                ctx.stash.set(false);
                tree::render_tree(ctx);
                load::update_title(ctx);
                return;
            }
        }
    }
    ctx.stash.set(false);
    doc::open_doc(ctx, sub, false).await;
}

/// `closeEditor()` (app.js 2967-2974): `doc`/`ed`/`edKeys` leeren, Dirty-Hooks
/// lösen, erster Tab-Link ohne Dokument.
pub fn close_editor(ctx: &VaultCtx) {
    *ctx.doc.borrow_mut() = None;
    *ctx.ed.borrow_mut() = None;
    *ctx.ed_keys.borrow_mut() = None;
    state::set_dirty(None, None);
    load::render_tabs(ctx);
}

/// Hinweis „Noch niemand hat Zugriff …“ (app.js 2978/2987): nur wenn `info`
/// geladen ist und der Vault keine Mitglieder hat.
fn members_note(ctx: &VaultCtx) -> Option<View> {
    if ctx.info.borrow().is_some() && ctx.members().is_empty() {
        Some(
            el("p")
                .class("warn-note")
                .child("Noch niemand hat Zugriff auf diesen Vault. ")
                .child(
                    el("a")
                        .attr(
                            "href",
                            format!("#/vault/{}/_members", enc(&ctx.space)),
                        )
                        .child("Mitglieder hinzufügen")
                        .build(),
                )
                .build(),
        )
    } else {
        None
    }
}

/// `Number(ts) || 0` (app.js 2983): fehlend/ungültig zählt als 0.
fn ts_or_zero(f: &serde_json::Value) -> f64 {
    let v = f.f("ts");
    if v.is_nan() {
        0.0
    } else {
        v
    }
}

/// `renderEmptyPane()` (app.js 2976-2994): E2EE-Hinweis, Ladefehler,
/// Ladeanzeige oder Leerzustand mit „Zuletzt geändert“ in `ctx.file_pane`.
pub fn render_empty_pane(ctx: &VaultCtx) {
    let view: View = if ctx.locked() {
        let e2ee_state = ctx.e2ee_state();
        el("div")
            .class("file-body center")
            .child(e2ee_notice(&e2ee_state, members_note(ctx)))
            .build()
    } else if let Some(err) = ctx.files_error.borrow().clone() {
        let retry_ctx = ctx.clone();
        let retry: Rc<dyn Fn()> = Rc::new(move || {
            let c = retry_ctx.clone();
            spawn(async move {
                load::reload(&c).await;
            });
        });
        el("div")
            .class("file-body center")
            .child(error_el(
                "Dateien konnten nicht geladen werden",
                Some(&err),
                Some(retry),
            ))
            .build()
    } else if !ctx.files_loaded.get() {
        loading_el(None)
    } else {
        let files = ctx.live_files();
        let mut recent = files.clone();
        recent.sort_by(|a, b| ts_or_zero(b).partial_cmp(&ts_or_zero(a)).unwrap_or(Ordering::Equal));
        recent.truncate(5);
        let has_info = ctx.info.borrow().is_some();

        let rows: Vec<View> = recent
            .iter()
            .map(|f| {
                let path = f.s("path");
                let href = format!("#/vault/{}/{}", enc(&ctx.space), enc(&f.s("id")));
                el("li")
                    .class("row2")
                    .child(
                        el("div")
                            .class("main")
                            .child(
                                el("a")
                                    .attr("href", href)
                                    .attr("title", path.clone())
                                    .child(display_name(&path))
                                    .build(),
                            )
                            .child(
                                el("span")
                                    .class("dim small ell")
                                    .child(dirname(&path))
                                    .build(),
                            )
                            .build(),
                    )
                    .child(
                        el("div")
                            .class("side")
                            .child(time_el(f.f("ts"), TimeOpts::default()))
                            .build(),
                    )
                    .build()
            })
            .collect();
        let recent_view = if rows.is_empty() {
            None
        } else {
            Some(fragment(vec![
                el("h3").child("Zuletzt geändert").build(),
                el("ul").class("rows").children(rows).build(),
            ]))
        };

        let buttons_view = if files.is_empty() && has_info {
            let note_ctx = ctx.clone();
            let up_ctx = ctx.clone();
            Some(
                el("p")
                    .child(button("Neue Notiz", Kind::Tonal, move || {
                        let c = note_ctx.clone();
                        spawn(async move {
                            actions::new_note(&c, "").await;
                        });
                    }))
                    .child(" ")
                    .child(button("Hochladen", Kind::Tonal, move || {
                        upload::upload_dialog(&up_ctx, String::new(), None);
                    }))
                    .build(),
            )
        } else {
            None
        };

        el("div")
            .class("file-body center")
            .child(
                el("div")
                    .class("empty-pane")
                    .child(
                        el("p")
                            .child(if files.is_empty() {
                                "Dieser Vault ist noch leer."
                            } else {
                                "Datei im Baum auswählen."
                            })
                            .build(),
                    )
                    .child_opt(members_note(ctx))
                    .child_opt(recent_view)
                    .child_opt(buttons_view)
                    .build(),
            )
            .build()
    };
    ctx.file_pane.set(move || view);
}
