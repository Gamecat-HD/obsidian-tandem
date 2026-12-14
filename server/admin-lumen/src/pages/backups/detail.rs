//! Sicherungs-Detail (app.js 5436-5506, 5508-5522, 5524-5578):
//! createBackupCtx, notFound, ctx.init, renderHead, renderTabs, ctx.go, loadFiles.
use super::ctx::{current, BackupCtx, BackupFilesData, ROOT_ID};
use super::{detail_files, detail_preview, detail_result, dialogs};
use crate::core::dom;
use crate::core::events::{target_value, Ev, On};
use crate::core::fmt::{fmt_bytes, fmt_num};
use crate::core::http::{api, enc, Opts};
use crate::core::json::{list, J};
use crate::core::prefs;
use crate::core::task::spawn;
use crate::router::navigate;
use crate::shared::backup_state::{backup_title, backup_when, is_safety};
use crate::state;
use crate::ui::btn::{button, Kind};
use crate::ui::menu::{menu_button, MenuBtnOpts, MenuItem};
use crate::ui::page::{empty_el, error_el, loading_el};
use crate::ui::widgets::e2ee_notice;
use lumen::{el, fragment, View};
use serde_json::Value;
use std::rc::Rc;
use wasm_bindgen::JsCast;

/// Statischer Rahmen des Details (JS 5438-5447): headBox + content mit den
/// Regionen aus `ctx`. Wird von `mod::detail_view` in `ctx.shell` gesetzt.
pub fn shell_view(ctx: &Rc<BackupCtx>) -> View {
    let head_box = el("div")
        .class("bk-head")
        .child(ctx.head.view())
        .build();
    let tabs_box = el("div")
        .class("bk-vaults")
        .child(ctx.tabs.view())
        .build();
    let result_box = el("div")
        .class("bk-result")
        .child(ctx.result_box.view())
        .build();
    let tools_box = el("div")
        .class("bk-tools")
        .child(ctx.tools.view())
        .build();
    let list_box = el("div")
        .bound_attr("class", ctx.list_class.clone())
        .bound_attr("aria-busy", ctx.list_aria_busy.clone())
        .attr("role", "region")
        .attr("aria-label", "Dateien der Sicherung")
        .child(ctx.list.view())
        .build();
    let preview_box = el("section")
        .class("bk-preview")
        .attr("aria-label", "Vorschau")
        .child(ctx.preview.view())
        .build();
    let body_el = el("div")
        .bound_attr("class", ctx.body_class.clone())
        .bound_bool_attr("hidden", ctx.body_hidden.clone())
        .child(list_box)
        .child(preview_box)
        .build();
    let selbar = el("div")
        .class("selbar")
        .attr("role", "region")
        .attr("aria-label", "Auswahl")
        .bound_bool_attr("hidden", ctx.selbar_hidden.clone())
        .child(ctx.selbar.view())
        .build();
    let content = el("div")
        .class("bk-content")
        .child(tabs_box)
        .child(result_box)
        .child(tools_box)
        .child(body_el)
        .child(selbar)
        .build();
    fragment(vec![head_box, content])
}

/// Port von `ctx.init(space, doc)` (JS 5457-5490).
pub async fn init(ctx: Rc<BackupCtx>, mut space: Option<String>, doc: Option<String>) {
    let name_head = ctx.name.clone();
    ctx.head.set(move || {
        fragment(vec![
            el("span")
                .class("crumb")
                .child(
                    el("a")
                        .attr("href", "#/backups")
                        .child("Sicherungen")
                        .build(),
                )
                .child(" / ")
                .build(),
            el("h1").child(name_head).build(),
        ])
    });
    ctx.tabs.set(|| loading_el(Some("Lade Vaults …")));
    ctx.tools.clear();
    ctx.list.clear();
    ctx.preview.clear();
    dom::set_title(&format!("{} – Sicherungen", ctx.name));

    let r_res = api(
        "backups",
        Opts {
            quiet: true,
            ..Default::default()
        },
    )
    .await;
    let sp_path = format!("backups/{}/spaces", enc(&ctx.name));
    let sp_res = api(
        &sp_path,
        Opts {
            quiet: true,
            expect: vec![404],
            ..Default::default()
        },
    )
    .await;
    let live = state::load_spaces(false).await;
    if !is_active_detail(&ctx) {
        return;
    }

    let combined = match r_res {
        Err(e) => Err(e),
        Ok(r) => match sp_res {
            Err(e) => Err(e),
            Ok(sp) => Ok((r, sp)),
        },
    };
    let (r, sp) = match combined {
        Ok(x) => x,
        Err(e) => {
            if e.status == 404 {
                not_found(&ctx, None);
                return;
            }
            if e.is_e2ee() {
                *ctx.info.borrow_mut() = None;
                let r2 = api(
                    "backups",
                    Opts {
                        quiet: true,
                        ..Default::default()
                    },
                )
                .await;
                if !is_active_detail(&ctx) {
                    return;
                }
                if let Ok(r2) = r2 {
                    let backups = r2.a("backups");
                    let found = backups
                        .iter()
                        .find(|b| b.is_object() && b.s("name") == ctx.name)
                        .cloned();
                    *ctx.info.borrow_mut() = found.clone();
                    if found.is_some() {
                        *ctx.all.borrow_mut() = backups;
                        render_head(&ctx);
                    }
                }
                ctx.body_hidden.set(true);
                ctx.selbar_hidden.set(true);
                ctx.tabs.set(|| {
                    e2ee_notice(
                        "on",
                        Some(
                            el("p")
                                .child("Diese Sicherung enthält einen Ende-zu-Ende-verschlüsselten Vault; ihre Inhalte lassen sich hier nicht durchsehen. Herunterladen (.db) und Löschen sind weiterhin möglich.")
                                .build(),
                        ),
                    )
                });
                return;
            }
            let ctx2 = ctx.clone();
            let space2 = space.clone();
            let doc2 = doc.clone();
            let retry: Rc<dyn Fn()> = Rc::new(move || {
                let c = ctx2.clone();
                let s = space2.clone();
                let d = doc2.clone();
                spawn(init(c, s, d));
            });
            ctx.tabs.set(|| {
                error_el(
                    "Sicherung konnte nicht geöffnet werden",
                    Some(&e),
                    Some(retry.clone()),
                )
            });
            return;
        }
    };

    let backups = r.a("backups");
    let info = backups
        .iter()
        .find(|b| b.is_object() && b.s("name") == ctx.name)
        .cloned();
    if info.is_none() {
        not_found(&ctx, None);
        return;
    }
    *ctx.info.borrow_mut() = info;
    *ctx.all.borrow_mut() = backups;
    *ctx.spaces.borrow_mut() = list(&sp);
    *ctx.live.borrow_mut() = live;
    render_head(&ctx);

    if space.is_none() {
        let pref = prefs::read_pref("backups.space").unwrap_or_default();
        let spaces_snap = ctx.spaces.borrow().clone();
        let pick = spaces_snap
            .iter()
            .find(|s| s.s("id") == pref)
            .or_else(|| spaces_snap.iter().find(|s| s.f("files") > 0.0))
            .or_else(|| spaces_snap.first())
            .cloned();
        if let Some(s) = pick {
            let id = s.s("id");
            let h2 = ctx.path(Some(&id), None);
            dom::replace_hash(&h2);
            state::set_current_hash(&h2);
            space = Some(id);
        }
    }

    if !is_active_detail(&ctx) {
        return;
    }
    go(ctx.clone(), space, doc, true).await;
}

/// Port von `notFound(msg)` (JS 5451-5455): ersetzt `ctx.shell`.
pub fn not_found(ctx: &Rc<BackupCtx>, msg: Option<&str>) {
    let text = msg.unwrap_or("Sie wurde gelöscht oder beim Ausdünnen entfernt.");
    ctx.shell.set(|| {
        fragment(vec![
            el("div")
                .class("page-head")
                .child(
                    el("h1")
                        .attr("tabindex", "-1")
                        .child("Diese Sicherung gibt es nicht mehr")
                        .build(),
                )
                .build(),
            el("p").child(text).build(),
            el("p")
                .child(
                    el("a")
                        .attr("href", "#/backups")
                        .child("Zu den Sicherungen")
                        .build(),
                )
                .build(),
        ])
    });
    dom::set_title("Sicherung nicht gefunden");
}

/// Kopf mit Titel, Art, Größe und Aktionen (JS 5492-5506).
pub fn render_head(ctx: &Rc<BackupCtx>) {
    let b = match ctx.info.borrow().clone() {
        Some(b) if !b.is_null() => b,
        _ => return,
    };
    let title = backup_title(&b);
    let kind = if is_safety(&b) {
        "Sicherheitskopie"
    } else if b.s("kind") == "auto" {
        "automatisch"
    } else {
        "von Hand"
    };
    let meta = format!("{} · {}", backup_when(&b), fmt_bytes(b.f("size")));
    let ctx_head = ctx.clone();
    let title_head = title.clone();
    ctx.head.set(move || {
        let b_dl = b.clone();
        let b_menu = b.clone();
        let ctx_menu = ctx_head;
        let dl = button("Herunterladen (.db)", Kind::Tonal, move || {
            let b2 = b_dl.clone();
            spawn(async move {
                dialogs::download_backup(b2).await;
            });
        });
        let menu = menu_button(
            "Weitere Aktionen für diese Sicherung",
            move || {
                let b3 = b_menu.clone();
                let ctx3 = ctx_menu.clone();
                vec![MenuItem::new("Sicherung löschen …", move || {
                    let b4 = b3.clone();
                    let ctx4 = ctx3.clone();
                    spawn(async move {
                        let all = ctx4.all.borrow().clone();
                        let all = if all.is_empty() {
                            vec![b4.clone()]
                        } else {
                            all
                        };
                        if dialogs::delete_backup(b4, all, None).await {
                            navigate("#/backups");
                        }
                    });
                })
                .danger()]
            },
            MenuBtnOpts {
                small: false,
                ..Default::default()
            },
        );
        fragment(vec![
            el("span")
                .class("crumb")
                .child(
                    el("a")
                        .attr("href", "#/backups")
                        .child("Sicherungen")
                        .build(),
                )
                .child(
                    el("span")
                        .attr("aria-hidden", "true")
                        .child(" / ")
                        .build(),
                )
                .build(),
            el("h1").child(title_head).build(),
            el("span").class("badge").child(kind).build(),
            el("span").class("meta").child(meta).build(),
            el("span").class("acts").child(dl).child(menu).build(),
        ])
    });
    dom::set_title(&format!("{} – Sicherungen", title));
}

/// Name oder Kennung eines Vaults (`x.name || x.id`).
fn display_name(v: &Value) -> String {
    let n = v.s("name");
    if n.is_empty() {
        v.s("id")
    } else {
        n
    }
}

/// Zahl der Dateien in der Sicherung, `None` bei `files == null` (verschlüsselt).
fn files_count(v: &Value) -> Option<f64> {
    match v.get("files") {
        Some(x) if !x.is_null() => Some(v.f("files")),
        _ => None,
    }
}

/// Vault-Reiter bzw. -Auswahl (JS 5508-5522).
pub fn render_tabs(ctx: &Rc<BackupCtx>) {
    let spaces = ctx.spaces.borrow().clone();
    let live_all = ctx.live.borrow().clone();
    let cur_space = ctx.space.borrow().clone();
    if spaces.is_empty() {
        ctx.tabs
            .set(|| empty_el("Diese Sicherung enthält keine Vaults.", None));
        return;
    }
    let later: Vec<Value> = live_all
        .iter()
        .filter(|l| !spaces.iter().any(|s| s.s("id") == l.s("id")))
        .cloned()
        .collect();
    let items: Vec<(Value, bool)> = spaces
        .iter()
        .map(|s| {
            let deleted = !live_all.iter().any(|l| l.s("id") == s.s("id"));
            (s.clone(), deleted)
        })
        .collect();
    let select_mode = items.len() + later.len() >= 6;

    let view: View = if select_mode {
        let options: Vec<View> = items
            .iter()
            .map(|(s, deleted)| {
                let sid = s.s("id");
                let name = display_name(s);
                let files_part = match files_count(s) {
                    Some(n) => fmt_num(n),
                    None => "verschlüsselt".to_string(),
                };
                let label = format!(
                    "{} ({}){}",
                    name,
                    files_part,
                    if *deleted { " – heute gelöscht" } else { "" }
                );
                let mut o = el("option").attr("value", sid.clone()).child(label);
                if cur_space.as_deref() == Some(sid.as_str()) {
                    o = o.attr("selected", "");
                }
                o.build()
            })
            .collect();
        let ctx_change = ctx.clone();
        let sel = el("select")
            .class("select")
            .attr("id", "bk-space")
            .on(Ev::Change, move |e| {
                let val = target_value(e);
                navigate(&ctx_change.path(Some(&val), None));
            })
            .children(options)
            .build();
        el("div")
            .class("field")
            .class("row")
            .child(
                el("label")
                    .attr("for", "bk-space")
                    .child("Vault")
                    .build(),
            )
            .child(sel)
            .build()
    } else {
        let mut children: Vec<View> = Vec::new();
        for (s, deleted) in &items {
            let sid = s.s("id");
            let mut a = el("a").attr("href", ctx.path(Some(&sid), None));
            if cur_space.as_deref() == Some(sid.as_str()) {
                a = a.attr("aria-current", "page");
            }
            a = a.child(display_name(s)).child(" ");
            if let Some(n) = files_count(s) {
                a = a.child(el("span").class("n").child(fmt_num(n)).build());
            }
            if *deleted {
                a = a.child(
                    el("span")
                        .class("badge")
                        .class("warn")
                        .child("gelöscht")
                        .build(),
                );
            }
            if s.b("e2ee") || state::space_e2ee(&sid) != "off" {
                a = a.child(
                    el("span")
                        .class("badge")
                        .class("e2ee")
                        .child("verschlüsselt")
                        .build(),
                );
            }
            children.push(a.build());
        }
        for l in &later {
            children.push(
                el("span")
                    .class("tab-disabled")
                    .attr("aria-disabled", "true")
                    .attr(
                        "title",
                        "Gab es zum Zeitpunkt der Sicherung noch nicht",
                    )
                    .child(display_name(l))
                    .child(" ")
                    .child(
                        el("span")
                            .class("dim")
                            .class("small")
                            .child("später angelegt")
                            .build(),
                    )
                    .build(),
            );
        }
        el("nav")
            .class("tabs")
            .attr("aria-label", "Vault in der Sicherung")
            .children(children)
            .build()
    };
    ctx.tabs.set(|| view);
    if select_mode {
        // JS `sel.value = ctx.space || ''`.
        let want = cur_space.unwrap_or_default();
        if let Some(select) = dom::query("#bk-space")
            .and_then(|e| e.dyn_into::<web_sys::HtmlSelectElement>().ok())
        {
            let _ = select.set_value(&want);
        }
    }
}

/// Port von `ctx.go(space, doc, first)` (JS 5524-5546).
pub async fn go(ctx: Rc<BackupCtx>, space: Option<String>, doc: Option<String>, first: bool) {
    let old = ctx.space.borrow().clone();
    let space_changed = space != old || first;
    *ctx.space.borrow_mut() = space.clone();
    *ctx.doc.borrow_mut() = doc.clone();
    render_tabs(&ctx);
    let Some(sp) = space else {
        ctx.list.clear();
        ctx.tools.clear();
        ctx.preview.clear();
        return;
    };
    let exists = ctx.spaces.borrow().iter().any(|s| s.s("id") == sp);
    if !exists {
        let live = ctx
            .live
            .borrow()
            .iter()
            .find(|l| l.s("id") == sp)
            .cloned();
        ctx.tools.clear();
        ctx.preview.clear();
        ctx.result_box.clear();
        let text = if let Some(l) = live {
            format!(
                "„{}“ gab es zum Zeitpunkt dieser Sicherung ({}) noch nicht.",
                display_name(&l),
                backup_when(&ctx.info_obj())
            )
        } else {
            format!(
                "Den Vault „{}“ gab es zum Zeitpunkt dieser Sicherung ({}) noch nicht.",
                sp,
                backup_when(&ctx.info_obj())
            )
        };
        ctx.list.set(|| {
            empty_el(
                &text,
                Some(
                    el("a")
                        .attr("href", "#/backups")
                        .child("Andere Sicherung wählen")
                        .build(),
                ),
            )
        });
        return;
    }
    prefs::write_pref("backups.space", &sp);
    ctx.set_show_preview(doc.is_some());
    if space_changed {
        ctx.sel.borrow_mut().clear();
        *ctx.filter.borrow_mut() = None;
        *ctx.query.borrow_mut() = String::new();
        ctx.shown.set(300);
        ctx.cache_clear();
        if !first {
            *ctx.result.borrow_mut() = None;
        }
        detail_result::render_result(&ctx);
        load_files(ctx.clone()).await;
    } else {
        detail_files::render_list(&ctx);
        spawn(detail_preview::render_preview(ctx.clone()));
    }
}

/// Port von `loadFiles()` (JS 5548-5577).
pub async fn load_files(ctx: Rc<BackupCtx>) {
    let Some(space) = ctx.space_id() else {
        return;
    };
    let sp = ctx
        .spaces
        .borrow()
        .iter()
        .find(|s| s.s("id") == space)
        .cloned();
    let had = ctx.data.borrow().is_some()
        && ctx.loaded_space.borrow().as_deref() == Some(space.as_str());
    if had {
        ctx.list_class.set("bk-list reloading".to_string());
    } else {
        ctx.tools.clear();
        ctx.preview.clear();
        let many = sp.as_ref().map(|s| s.f("files") > 50.0).unwrap_or(false);
        let text = if many {
            format!(
                "Vergleiche {} Dateien mit dem heutigen Stand …",
                fmt_num(sp.as_ref().map(|s| s.f("files")).unwrap_or(f64::NAN))
            )
        } else {
            "Vergleiche mit dem heutigen Stand …".to_string()
        };
        ctx.list.set(|| loading_el(Some(&text)));
    }
    ctx.list_aria_busy.set("true".to_string());

    let live = ctx.live.borrow().iter().any(|l| l.s("id") == space);
    let backup_path = format!(
        "backups/{}/spaces/{}/files",
        enc(&ctx.name),
        enc(&space)
    );
    let r_res = api(
        &backup_path,
        Opts {
            quiet: true,
            expect: vec![404],
            ..Default::default()
        },
    )
    .await;
    if !is_active_detail(&ctx) {
        return;
    }
    let files_res = if live {
        let live_path = format!("spaces/{}/files", enc(&space));
        api(
            &live_path,
            Opts {
                quiet: true,
                ..Default::default()
            },
        )
        .await
        .ok()
    } else {
        None
    };
    if !is_active_detail(&ctx) {
        return;
    }

    match r_res {
        Ok(r) => {
            *ctx.data.borrow_mut() = Some(BackupFilesData {
                files: r.a("files"),
                added: r.a("added"),
            });
            let (online, live_files) = match files_res {
                Some(f) => (f.a("online"), f.a("files")),
                None => (Vec::new(), Vec::new()),
            };
            *ctx.online.borrow_mut() = online;
            *ctx.live_files.borrow_mut() = live_files;
            *ctx.loaded_space.borrow_mut() = Some(space.clone());
            ctx.set_e2ee_class(false);
            ctx.list_class.set("bk-list".to_string());
            ctx.list_aria_busy.set("false".to_string());
        }
        Err(e) => {
            if e.status == 404 {
                ctx.list_class.set("bk-list".to_string());
                ctx.list_aria_busy.set("false".to_string());
                not_found(&ctx, None);
                return;
            }
            if e.is_e2ee() {
                *ctx.data.borrow_mut() = None;
                ctx.tools.clear();
                ctx.preview.clear();
                ctx.result_box.clear();
                ctx.set_e2ee_class(true);
                let e2ee_state = if state::space_e2ee(&space) == "pending" {
                    "pending"
                } else {
                    "on"
                };
                ctx.list.set(|| e2ee_notice(e2ee_state, None));
                ctx.list_class.set("bk-list".to_string());
                ctx.list_aria_busy.set("false".to_string());
                return;
            }
            let ctx2 = ctx.clone();
            let retry: Rc<dyn Fn()> = Rc::new(move || {
                let c = ctx2.clone();
                spawn(load_files(c));
            });
            ctx.list.set(|| {
                error_el(
                    "Dateien konnten nicht geladen werden",
                    Some(&e),
                    Some(retry.clone()),
                )
            });
            ctx.list_class.set("bk-list".to_string());
            ctx.list_aria_busy.set("false".to_string());
            return;
        }
    }

    detail_files::render_tools(&ctx);
    detail_files::render_list(&ctx);
    spawn(detail_preview::render_preview(ctx.clone()));
}

/// Ist diese Detailansicht noch aktiv (nicht durch Navigation ersetzt)?
fn is_active_detail(ctx: &Rc<BackupCtx>) -> bool {
    match current() {
        Some(c) => c.name == ctx.name && dom::by_id(ROOT_ID).is_some(),
        None => false,
    }
}
