//! Dokument öffnen, Online-Chips, Dateikopf und gemeinsames Aktionsmenü
//! (app.js 3184-3263: `openDoc`, `renderOnlineChips`, `pathEl`, `fileHead`,
//! `commonMenu`). Auftrag: P-vault-doc.

use crate::core::http::{api, download_url, enc, Opts};
use crate::core::json::J;
use crate::core::region::Region;
use crate::core::task::spawn;
use crate::core::util::{basename, dirname, display_name, ext_of};
use crate::pages::vault::ctx::{DocRef, VaultCtx};
use crate::pages::vault::{actions, editor, history, load, nav, preview, tree, util};
use crate::state;
use crate::ui::menu::{menu_button, MenuBtnOpts, MenuItem};
use crate::ui::page::{error_el, loading_el};
use crate::ui::widgets::color_dot;
use lumen::{el, fragment, View};
use serde_json::Value;
use std::rc::Rc;

/// `openDoc(id, force)` (app.js 3185-3218): Eintrag suchen, `ctx.doc` setzen,
/// `GET spaces/{space}/docs/{id}` (quiet) laden und Editor/Ink/Anhang malen.
pub async fn open_doc(ctx: &VaultCtx, id: String, force: bool) {
    // Bereits offen und Dateiinhalt steht noch: nur Baum/Zeilensprung.
    if !force && !ctx.stash.get() {
        if let Some(d) = ctx.current_doc() {
            if d.id == id {
                tree::render_tree(ctx);
                editor::jump_to_line(ctx);
                return;
            }
        }
    }
    let mut e = ctx.entry_by_id(&id);
    if e.is_none() && !ctx.files_loaded.get() {
        let _ = load::load_files(ctx).await;
        if !ctx.alive.get() {
            return;
        }
        e = ctx.entry_by_id(&id);
    }
    ctx.file_pane.clear();
    let live = match &e {
        Some(f) => !f.b("del"),
        None => false,
    };
    if !live {
        nav::close_editor(ctx);
        let files_error = ctx.files_error.borrow().clone();
        let deleted = matches!(&e, Some(f) if f.b("del"));
        let path_text = match &e {
            Some(f) => f.s("path"),
            None => id.clone(),
        };
        let trash_href = format!("#/vault/{}/_trash", enc(&ctx.space));
        let ctx_reload = ctx.clone();
        ctx.file_pane.set(move || {
            let content = if let Some(err) = files_error.as_ref() {
                let c = ctx_reload.clone();
                let retry: Rc<dyn Fn()> = Rc::new(move || {
                    let c2 = c.clone();
                    spawn(async move {
                        load::reload(&c2).await;
                    });
                });
                error_el(
                    "Dateien konnten nicht geladen werden",
                    Some(err),
                    Some(retry),
                )
            } else {
                let prefix = if deleted {
                    "Diese Datei liegt im Papierkorb: "
                } else {
                    "Datei nicht gefunden: "
                };
                let mut empty = el("div").class("empty-pane").child(
                    el("p")
                        .child(prefix)
                        .child(el("code").child(path_text).build())
                        .build(),
                );
                if deleted {
                    empty = empty.child(
                        el("p")
                            .child(
                                el("a")
                                    .attr("href", trash_href)
                                    .child("Zum Papierkorb")
                                    .build(),
                            )
                            .build(),
                    );
                }
                empty.build()
            };
            el("div")
                .class("file-body")
                .class("center")
                .child(content)
                .build()
        });
        tree::render_tree(ctx);
        return;
    }
    let Some(e) = e else {
        return;
    };
    let kind = DocRef::from_entry(&e).kind;
    let doc = DocRef {
        id: id.clone(),
        path: e.s("path"),
        kind: kind.clone(),
        entry: e.clone(),
    };
    *ctx.doc.borrow_mut() = Some(doc);
    *ctx.ed.borrow_mut() = None;
    *ctx.ed_keys.borrow_mut() = None;
    state::set_dirty(None, None);
    load::render_tabs(ctx);
    tree::render_tree(ctx);
    load::update_title(ctx);
    if kind == "blob" {
        preview::render_blob(ctx, &e);
        return;
    }
    ctx.file_pane.set(|| loading_el(None));
    let docs_path = format!("spaces/{}/docs/{}", enc(&ctx.space), enc(&id));
    let opts = Opts {
        quiet: true,
        ..Opts::default()
    };
    let res = api(&docs_path, opts).await;
    if !ctx.alive.get() {
        return;
    }
    let d = match res {
        Ok(v) => v,
        Err(ex) => {
            let same = ctx
                .current_doc()
                .map(|cur| cur.id == id)
                .unwrap_or(false);
            if !same {
                return;
            }
            let ctx_retry = ctx.clone();
            let id_retry = id.clone();
            ctx.file_pane.set(move || {
                let retry: Rc<dyn Fn()> = Rc::new(move || {
                    let c = ctx_retry.clone();
                    let i = id_retry.clone();
                    spawn(async move {
                        open_doc(&c, i, true).await;
                    });
                });
                el("div")
                    .class("file-body")
                    .class("center")
                    .child(error_el(
                        "Dokument konnte nicht geladen werden",
                        Some(&ex),
                        Some(retry),
                    ))
                    .build()
            });
            return;
        }
    };
    let same = ctx
        .current_doc()
        .map(|cur| cur.id == id)
        .unwrap_or(false);
    if !same {
        return;
    }
    let d = match d {
        Value::Null => Value::Object(Default::default()),
        other => other,
    };
    if d.b("path") {
        let new_path = d.s("path");
        if let Some(cur) = ctx.doc.borrow_mut().as_mut() {
            cur.path = new_path;
        }
    }
    if kind == "ink" || d.s("kind") == "ink" {
        preview::render_ink(ctx, &d);
    } else {
        let plain = e.s("kind") == "text" || ext_of(&e.s("path")) == "txt";
        editor::render_editor(ctx, d, plain);
    }
    load::update_title(ctx);
}

/// Eine Personengruppe für die Online-Chips (Reihenfolge wie im JS-Map).
struct ChipGroup {
    user: String,
    o: Value,
    devices: Vec<String>,
}

/// `renderOnlineChips()` (app.js 3221-3236): Chips „Offen bei“ in
/// `ctx.chips_region` malen, `chips_hidden`/`live_note_hidden` setzen.
pub fn render_online_chips(ctx: &VaultCtx) {
    let region = match ctx.chips_region.borrow().clone() {
        Some(r) => r,
        None => return,
    };
    let Some(doc) = ctx.current_doc() else {
        return;
    };
    let mut groups: Vec<ChipGroup> = Vec::new();
    for o in ctx.online_in_doc(&doc.id) {
        let key = o.s("user");
        let device = {
            let d = o.s("device");
            if d.is_empty() {
                "Gerät".to_string()
            } else {
                d
            }
        };
        if let Some(g) = groups.iter_mut().find(|g| g.user == key) {
            g.devices.push(device);
        } else {
            groups.push(ChipGroup {
                user: key,
                o,
                devices: vec![device],
            });
        }
    }
    let empty = groups.is_empty();
    if empty {
        region.clear();
    } else {
        region.set(move || {
            let mut items: Vec<View> = Vec::with_capacity(groups.len() + 1);
            items.push(el("span").class("lbl").child("Offen bei").build());
            for g in groups {
                let title = g.devices.join(", ");
                let name = if g.o.b("name") {
                    g.o.s("name")
                } else {
                    g.o.s("user")
                };
                let mut chip = el("span")
                    .class("chip")
                    .attr("title", title)
                    .child(color_dot(g.o.so("color").as_deref(), None))
                    .child(name);
                if g.devices.len() > 1 {
                    chip = chip.child(
                        el("span")
                            .class("role")
                            .child(format!("{} Geräte", g.devices.len()))
                            .build(),
                    );
                }
                items.push(chip.build());
            }
            fragment(items)
        });
    }
    ctx.chips_hidden.set(empty);
    ctx.live_note_hidden
        .set(empty || ctx.current_ed().is_none());
}

/// `pathEl(p)` (app.js 3238-3241): `<span class="path">` mit Ordner + Name.
pub fn path_el(p: &str) -> View {
    let dir = dirname(p);
    let mut span = el("span").class("path").attr("title", p);
    if !dir.is_empty() {
        span = span.child(el("span").class("dir").child(format!("{dir}/")).build());
    }
    span.child(
        el("span")
            .class("fname")
            .child(display_name(p))
            .build(),
    )
    .build()
}

/// `fileHead(extra, menuItems)` (app.js 3243-3251): Dateikopf mit Pfad,
/// Chips-Bereich (Region in `ctx.chips_region`) und „Weitere Aktionen“.
pub fn file_head(
    ctx: &VaultCtx,
    extra: Option<View>,
    menu_items: Rc<dyn Fn() -> Vec<MenuItem>>,
) -> View {
    let chips_region = Region::new();
    *ctx.chips_region.borrow_mut() = Some(chips_region.clone());
    let chips = el("span")
        .class("chips")
        .class("live")
        .attr("role", "group")
        .attr("aria-label", "Gerade geöffnet bei")
        .bound_bool_attr("hidden", ctx.chips_hidden.clone())
        .child(chips_region.view())
        .build();

    let path_region = Region::new();
    let p = ctx
        .current_doc()
        .map(|d| d.path)
        .unwrap_or_default();
    path_region.set(move || path_el(&p));
    *ctx.path_region.borrow_mut() = Some(path_region.clone());

    let more = menu_button(
        "Weitere Aktionen",
        move || menu_items(),
        MenuBtnOpts {
            small: false,
            title: None,
            text: None,
        },
    );
    el("div")
        .class("file-head")
        .child(path_region.view())
        .child(chips)
        .child(
            el("div")
                .class("actions")
                .child_opt(extra)
                .child(more)
                .build(),
        )
        .build()
}

/// `commonMenu(withHistory)` (app.js 3253-3263): Umbenennen/Verschieben,
/// Herunterladen, Verlauf bzw. Ältere Stände, Löschen.
pub fn common_menu(ctx: &VaultCtx, with_history: bool) -> Vec<MenuItem> {
    let Some(d) = ctx.current_doc() else {
        return Vec::new();
    };
    let ctx_move = ctx.clone();
    let d_move = d.clone();
    let rename = MenuItem::new("Umbenennen / Verschieben …", move || {
        let c = ctx_move.clone();
        let dd = d_move.clone();
        spawn(async move {
            actions::move_file(&c, dd).await;
        });
    });

    let space = ctx.space.clone();
    let doc_id = d.id.clone();
    let doc_path = d.path.clone();
    let download = MenuItem::new("Herunterladen", move || {
        let space = space.clone();
        let doc_id = doc_id.clone();
        let doc_path = doc_path.clone();
        spawn(async move {
            let url = util::raw_url(&space, &doc_id, true);
            let name = basename(&doc_path);
            download_url(&url, &name).await;
        });
    });

    let ctx_hist = ctx.clone();
    let d_hist = d.clone();
    let (hist_label, hist_mode) = if with_history {
        ("Verlauf …", "snapshots")
    } else {
        ("Ältere Stände …", "backups")
    };
    let hist = MenuItem::new(hist_label, move || {
        let c = ctx_hist.clone();
        let dd = d_hist.clone();
        spawn(async move {
            history::history_dialog(&c, dd, hist_mode).await;
        });
    });

    let ctx_del = ctx.clone();
    let d_del = d.clone();
    let delete = MenuItem::new("Löschen …", move || {
        let c = ctx_del.clone();
        let dd = d_del.clone();
        spawn(async move {
            actions::delete_file(&c, dd).await;
        });
    })
    .danger();

    vec![rename, download, hist, MenuItem::sep(), delete]
}

/// Pfad-Region im Dateikopf (`ctx.path_region`) neu setzen, nachdem sich
/// `ctx.doc.path` geändert hat (Ersatz für `.file-head .path`-Austausch).
pub fn refresh_path(ctx: &VaultCtx) {
    let region = match ctx.path_region.borrow().clone() {
        Some(r) => r,
        None => return,
    };
    let p = ctx
        .current_doc()
        .map(|d| d.path)
        .unwrap_or_default();
    region.set(move || path_el(&p));
}
