//! Dateibaum aufbauen und malen, Datei-/Ordnermenüs (app.js 2997-3139 ohne
//! die Event-Listener 3041-3079: `buildTree`, `renderTree`, `renderNode`,
//! `fileMenu`, `moreFor`). Auftrag: P-vault-tree.

use crate::core::dom;
use crate::core::fmt::plural;
use crate::core::http::{download_url, enc};
use crate::core::json::J;
use crate::core::region::Region;
use crate::core::task::{spawn, BoxFut};
use crate::core::util::{basename, collate, dirname, display_name, ext_of, strip_ext};
use crate::pages::vault::ctx::{DocRef, VaultCtx, DRAWER_BTN_ID, TREE_SCROLL_ID};
use crate::pages::vault::{actions, history, load, search, upload, util};
use crate::router::navigate;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::menu::{show_menu, MenuItem};
use crate::ui::page::{empty_el, error_el_async, loading_el};
use lumen::{el, signal, View};
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, Node, ScrollIntoViewOptions, ScrollLogicalPosition};

/// Wurzel-/Ordnerknoten des Baums (`buildTree`).
#[derive(Clone, Default)]
pub struct TreeNode {
    pub name: String,
    pub path: String,
    pub dirs: Vec<TreeNode>,
    pub files: Vec<Value>,
}

/// `buildTree(files)` (app.js 2997-3010).
pub fn build_tree(files: &[Value]) -> TreeNode {
    let mut root = TreeNode::default();
    for f in files {
        let path = f.s("path");
        let parts: Vec<&str> = path.split('/').collect();
        let mut node = &mut root;
        let dir_count = parts.len().saturating_sub(1);
        for part in &parts[..dir_count] {
            let idx = match node.dirs.iter().position(|d| d.name == *part) {
                Some(i) => i,
                None => {
                    let npath = if node.path.is_empty() {
                        (*part).to_string()
                    } else {
                        format!("{}/{}", node.path, part)
                    };
                    node.dirs.push(TreeNode {
                        name: (*part).to_string(),
                        path: npath,
                        dirs: Vec::new(),
                        files: Vec::new(),
                    });
                    node.dirs.len() - 1
                }
            };
            node = &mut node.dirs[idx];
        }
        node.files.push(f.clone());
    }
    root
}

/// `renderTree()` (app.js 3012-3039): Baum, Suche, Laden/Fehler/Leer in
/// `ctx.tree_scroll`; Ordner des offenen Dokuments aufklappen; Roving-Tabindex.
pub fn render_tree(ctx: &VaultCtx) {
    if ctx.locked() {
        *ctx.search.borrow_mut() = None;
        ctx.tree_scroll.clear();
        return;
    }
    if ctx.search.borrow().is_some() {
        search::render_search(ctx);
        return;
    }
    ctx.tree_scroll.set(|| {
        if let Some(err) = ctx.files_error.borrow().clone() {
            let retry_ctx = ctx.clone();
            let retry: Rc<dyn Fn() -> BoxFut<()>> = Rc::new(move || {
                let c = retry_ctx.clone();
                Box::pin(async move {
                    load::reload(&c).await;
                })
            });
            return error_el_async(
                "Dateien konnten nicht geladen werden",
                Some(&err),
                Some(retry),
            );
        }
        if !ctx.files_loaded.get() {
            return loading_el(None);
        }
        let filter = ctx.filter_text();
        let mut files = ctx.live_files();
        if !filter.is_empty() {
            files.retain(|f| f.s("path").to_lowercase().contains(&filter));
        }
        if files.is_empty() {
            let msg = if filter.is_empty() {
                "Keine Dateien"
            } else {
                "Keine Treffer"
            };
            return empty_el(msg, None);
        }
        if let Some(doc) = ctx.current_doc() {
            if !doc.path.is_empty() {
                let mut d = dirname(&doc.path);
                while !d.is_empty() {
                    ctx.expanded.borrow_mut().insert(d.clone());
                    d = dirname(&d);
                }
            }
        }
        let mut online_count: HashMap<String, usize> = HashMap::new();
        {
            let online = ctx.online.borrow();
            for o in online.iter() {
                for f in o.a("files") {
                    if f.is_object() && f.s("space") == ctx.space {
                        *online_count.entry(f.s("doc")).or_insert(0) += 1;
                    }
                }
            }
        }
        let root = build_tree(&files);
        let tree_ctx = ctx.clone();
        el("div")
            .class("tree")
            .child(render_node(&tree_ctx, &root, &online_count))
            .build()
    });

    // Roving-Tabindex: nur ein Eintrag im Tab-Fluss, Pfeiltasten bewegen.
    let items = dom::query_all(&format!("#{TREE_SCROLL_ID} .ti"));
    if items.is_empty() {
        return;
    }
    for it in &items {
        if let Some(h) = it.dyn_ref::<HtmlElement>() {
            h.set_tab_index(-1);
        }
    }
    let cur = items
        .iter()
        .find(|it| it.get_attribute("aria-current").as_deref() == Some("page"))
        .or_else(|| items.first());
    let Some(cur) = cur else { return };
    if let Some(h) = cur.dyn_ref::<HtmlElement>() {
        h.set_tab_index(0);
    }
    let has_current = cur
        .get_attribute("aria-current")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    if has_current {
        let opts = ScrollIntoViewOptions::new();
        opts.set_block(ScrollLogicalPosition::Nearest);
        cur.scroll_into_view_with_scroll_into_view_options(&opts);
    }
}

/// `renderNode(node, onlineCount)` (app.js 3099-3139): `<ul>` mit Ordnern
/// und Dateien; Ordner-/Dateizeilen mit `more_for`. `online_count` zählt
/// offene Geräte je Datei-ID.
pub fn render_node(ctx: &VaultCtx, node: &TreeNode, online_count: &HashMap<String, usize>) -> View {
    let filter = ctx.filter_text();
    let mut items: Vec<View> = Vec::new();

    let mut dirs = node.dirs.clone();
    dirs.sort_by(|a, b| collate(&a.name, &b.name));
    for d in dirs {
        let open = !filter.is_empty() || ctx.expanded.borrow().contains(&d.path);
        let expanded = signal(open.to_string());
        let children_region = Region::new();
        if open {
            let c = ctx.clone();
            let dn = d.clone();
            let oc = online_count.clone();
            children_region.set(move || render_node(&c, &dn, &oc));
        }
        let path = d.path.clone();
        let name = d.name.clone();
        let btn = {
            let c = ctx.clone();
            let click_node = d.clone();
            let click_oc = online_count.clone();
            let region = children_region.clone();
            let exp = expanded.clone();
            let p = path.clone();
            el("button")
                .class("folder-btn")
                .class("ti")
                .attr("type", "button")
                .bound_attr("aria-expanded", expanded.clone())
                .attr("title", path.as_str())
                .child(
                    el("span")
                        .class("chev")
                        .attr("aria-hidden", "true")
                        .child("▸")
                        .build(),
                )
                .child(el("span").class("name").child(name.as_str()).build())
                .onclick(move || {
                    let now = exp.get_untracked() != "true";
                    if now {
                        c.expanded.borrow_mut().insert(p.clone());
                    } else {
                        c.expanded.borrow_mut().remove(&p);
                    }
                    exp.set(now.to_string());
                    if now {
                        let c2 = c.clone();
                        let dn = click_node.clone();
                        let oc = click_oc.clone();
                        region.set(move || render_node(&c2, &dn, &oc));
                    } else {
                        region.clear();
                    }
                })
                .build()
        };
        let more = {
            let c = ctx.clone();
            let p = path.clone();
            more_for(
                &format!("Aktionen für Ordner {}", name),
                Rc::new(move || folder_menu(&c, &p)),
            )
        };
        items.push(
            el("li")
                .attr("data-folder", path.as_str())
                .attr("data-kind", "folder")
                .child(el("div").class("row").child(btn).child(more).build())
                .child(children_region.view())
                .build(),
        );
    }

    let mut files = node.files.clone();
    files.sort_by(|a, b| {
        collate(&basename(&a.s("path")), &basename(&b.s("path")))
    });
    let current_id = ctx.current_doc().map(|d| d.id);
    let space = ctx.space.clone();
    for f in files {
        let path = f.s("path");
        let id = f.s("id");
        let cur = current_id.as_deref() == Some(id.as_str());
        let n = online_count.get(&id).copied().unwrap_or(0);
        let ext = ext_of(&path);
        let base = basename(&path);
        let show_ext = !ext.is_empty() && ext != "md" && ext != "txt";
        let label = if show_ext {
            strip_ext(&base)
        } else {
            display_name(&path)
        };
        let mut a = el("a")
            .class("ti")
            .attr(
                "href",
                format!("#/vault/{}/{}", enc(&space), enc(&id)),
            )
            .attr("title", path.as_str());
        if cur {
            a = a.attr("aria-current", "page");
        }
        let click_ctx = ctx.clone();
        a = a.onclick(move || {
            // Drawer schließen wie `toggleDrawer(false)`: Fokus zurück zum Knopf.
            let was = click_ctx.drawer_open.get_untracked();
            click_ctx.set_drawer_open(false);
            if was && util::narrow() {
                let tree_id = format!("tree-{}", click_ctx.space);
                if let Some(tree) = dom::by_id(&tree_id) {
                    if let Some(active) = dom::active_element() {
                        let tree_node: &Node = tree.unchecked_ref();
                        let active_node: &Node = active.unchecked_ref();
                        if tree_node.contains(Some(active_node)) {
                            let _ = dom::focus(DRAWER_BTN_ID);
                        }
                    }
                }
            }
        });
        a = a
            .child(
                el("span")
                    .class("file-ind")
                    .attr("aria-hidden", "true")
                    .build(),
            )
            .child(el("span").class("name").child(label).build());
        if show_ext {
            a = a.child(
                el("span")
                    .class("ext")
                    .attr("title", base.as_str())
                    .child(ext.to_uppercase())
                    .build(),
            );
        }
        if n > 0 {
            let title = format!(
                "Gerade auf {} geöffnet",
                plural(n as f64, "Gerät", "Geräten")
            );
            a = a
                .child(
                    el("span")
                        .class("online-n")
                        .attr("aria-hidden", "true")
                        .attr("title", title)
                        .child("●")
                        .build(),
                )
                .child(
                    el("span")
                        .class("sr")
                        .child(" (gerade geöffnet)")
                        .build(),
                );
        }
        let link = a.build();
        let more = {
            let c = ctx.clone();
            let f = f.clone();
            more_for(
                &format!("Aktionen für {}", base),
                Rc::new(move || file_menu(&c, &f)),
            )
        };
        items.push(
            el("li")
                .attr("data-folder", dirname(&path).as_str())
                .attr("data-kind", "file")
                .attr("data-id", id.as_str())
                .attr("data-path", path.as_str())
                .child(el("div").class("row").child(link).child(more).build())
                .build(),
        );
    }

    el("ul").children(items).build()
}

/// `fileMenu(f)` (app.js 3081-3091): Öffnen, Umbenennen/Verschieben,
/// Herunterladen, Verlauf/Ältere Stände, Löschen.
pub fn file_menu(ctx: &VaultCtx, f: &Value) -> Vec<MenuItem> {
    let d = DocRef::from_entry(f);
    let space = ctx.space.clone();

    let open = {
        let space = space.clone();
        let id = d.id.clone();
        MenuItem::new("Öffnen", move || {
            navigate(&format!("#/vault/{}/{}", enc(&space), enc(&id)));
        })
    };

    let rename = {
        let c = ctx.clone();
        let d = d.clone();
        MenuItem::new("Umbenennen / Verschieben …", move || {
            let c = c.clone();
            let d = d.clone();
            spawn(async move {
                actions::move_file(&c, d).await;
            });
        })
    };

    let download = {
        let space = space.clone();
        let d = d.clone();
        MenuItem::new("Herunterladen", move || {
            let s = space.clone();
            let id = d.id.clone();
            let name = basename(&d.path);
            spawn(async move {
                download_url(&util::raw_url(&s, &id, true), &name).await;
            });
        })
    };

    let is_blob = d.kind == "blob";
    let hist_label = if is_blob { "Ältere Stände …" } else { "Verlauf …" };
    let start_mode = if is_blob { "backups" } else { "snapshots" };
    let history_item = {
        let c = ctx.clone();
        let d = d.clone();
        MenuItem::new(hist_label, move || {
            let c = c.clone();
            let d = d.clone();
            spawn(async move {
                history::history_dialog(&c, d, start_mode).await;
            });
        })
    };

    let delete = {
        let c = ctx.clone();
        let d = d.clone();
        MenuItem::new("Löschen …", move || {
            let c = c.clone();
            let d = d.clone();
            spawn(async move {
                actions::delete_file(&c, d).await;
            });
        })
        .danger()
    };

    vec![
        open,
        rename,
        download,
        history_item,
        MenuItem::sep(),
        delete,
    ]
}

/// Menüeinträge eines Ordners (app.js 3115-3121): Neue Notiz hier,
/// Hierher hochladen, Umbenennen/Verschieben, Ordner löschen.
pub fn folder_menu(ctx: &VaultCtx, path: &str) -> Vec<MenuItem> {
    let folder = path.to_string();

    let new_note = {
        let c = ctx.clone();
        let p = folder.clone();
        MenuItem::new("Neue Notiz hier …", move || {
            let c = c.clone();
            let p = p.clone();
            spawn(async move {
                actions::new_note(&c, &p).await;
            });
        })
    };

    let upload_item = {
        let c = ctx.clone();
        let p = folder.clone();
        MenuItem::new("Hierher hochladen …", move || {
            let c = c.clone();
            let p = p.clone();
            upload::upload_dialog(&c, p, None);
        })
    };

    let rename = {
        let c = ctx.clone();
        let p = folder.clone();
        MenuItem::new("Umbenennen / Verschieben …", move || {
            let c = c.clone();
            let p = p.clone();
            spawn(async move {
                actions::move_folder(&c, &p).await;
            });
        })
    };

    let delete = {
        let c = ctx.clone();
        let p = folder;
        MenuItem::new("Ordner löschen …", move || {
            let c = c.clone();
            let p = p.clone();
            spawn(async move {
                actions::delete_folder(&c, &p).await;
            });
        })
        .danger()
    };

    vec![new_note, upload_item, rename, MenuItem::sep(), delete]
}

/// `moreFor(label, items)` (app.js 3092-3097): „…“-Knopf mit dynamischem Menü.
pub fn more_for(label: &str, items: Rc<dyn Fn() -> Vec<MenuItem>>) -> View {
    // Wie JS `moreFor`: `btn ghost icon sm more`, tabindex=-1, kein title.
    let btn = Btn::new("…");
    let btn_id = btn.id.clone();
    btn.view_opts(
        Kind::Text,
        BtnOpts {
            small: true,
            icon: true,
            class: Some("more".to_string()),
            aria_label: Some(label.to_string()),
            attrs: vec![
                ("tabindex".to_string(), "-1".to_string()),
                ("aria-haspopup".to_string(), "menu".to_string()),
                ("aria-expanded".to_string(), "false".to_string()),
            ],
            ..BtnOpts::default()
        },
        move || {
            if let Some(anchor) = dom::by_id(&btn_id) {
                let anchor: Element = anchor.into();
                show_menu(&anchor, items(), None);
            }
        },
    )
}
