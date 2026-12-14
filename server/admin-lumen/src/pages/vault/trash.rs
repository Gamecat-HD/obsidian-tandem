//! Papierkorb-Tab, nach Ordner gruppiert (app.js 3965-4018: `renderTrash`).
//! Auftrag: P-vault-trash.

use crate::core::dom;
use crate::core::fmt::{fmt_num, plural};
use crate::core::http::{api, enc, ApiError, Method, Opts};
use crate::core::json::J;
use crate::core::task::spawn;
use crate::core::util::{basename, collate, dirname};
use crate::pages::vault::ctx::VaultCtx;
use crate::pages::vault::{load, trash_conflict};
use crate::shared::files::kind_label;
use crate::ui::btn::{busy_click, Btn, BtnOpts, Kind};
use crate::ui::dialog::{open_dialog, DialogButton, DialogSpec};
use crate::ui::page::{empty_el, error_el, loading_el, refocus};
use crate::ui::toast::{toast, toast_opts, ToastKind, ToastOpts};
use crate::ui::widgets::{e2ee_notice, person_label, table, th, time_el, TableOpts, Th, TimeOpts};
use lumen::{el, fragment, View};
use serde_json::Value;
use std::rc::Rc;
use wasm_bindgen::JsCast;

/// `renderTrash()` (app.js 3965-4018): gelöschte Dateien nach Ordner,
/// „Alle N wiederherstellen“ je Gruppe, Einzel-Wiederherstellen mit
/// Konfliktbehandlung (`trash_conflict`), in `ctx.tab_pane`.
pub fn render_trash(ctx: &VaultCtx) {
    if ctx.locked() {
        let state = ctx.e2ee_state();
        ctx.tab_pane.set(|| {
            el("div")
                .class("page")
                .child(e2ee_notice(&state, None))
                .build()
        });
        return;
    }

    let files_error = ctx.files_error.borrow().clone();
    if let Some(err) = files_error {
        let retry_ctx = ctx.clone();
        let retry: Rc<dyn Fn()> = Rc::new(move || {
            let c = retry_ctx.clone();
            spawn(async move {
                load::reload(&c).await;
            });
        });
        ctx.tab_pane.set(move || {
            el("div")
                .class("page")
                .child(error_el(
                    "Papierkorb konnte nicht geladen werden",
                    Some(&err),
                    Some(retry),
                ))
                .build()
        });
        return;
    }

    if !ctx.files_loaded.get() {
        ctx.tab_pane.set(|| loading_el(None));
        return;
    }

    // Gelöschte Dateien, nach Pfad sortiert (collate).
    let mut gone: Vec<Value> = ctx
        .files
        .borrow()
        .iter()
        .filter(|f| {
            f.is_object()
                && f.b("del")
                && f.get("path").map(|p| p.is_string()).unwrap_or(false)
        })
        .cloned()
        .collect();
    gone.sort_by(|a, b| collate(&a.s("path"), &b.s("path")));

    // Gruppen nach Ordner, in Reihenfolge ihres ersten Auftretens; Index in
    // `gone` mitführen (für den Fokus auf die nächste Datei).
    let mut groups: Vec<(String, Vec<(usize, Value)>)> = Vec::new();
    for (idx, f) in gone.iter().enumerate() {
        let dir = dirname(&f.s("path"));
        if let Some(g) = groups.iter_mut().find(|(d, _)| *d == dir) {
            g.1.push((idx, f.clone()));
        } else {
            groups.push((dir, vec![(idx, f.clone())]));
        }
    }
    groups.sort_by(|a, b| collate(&a.0, &b.0));

    let mut rows: Vec<View> = Vec::new();
    for (dir, list) in groups {
        let list_len = list.len();
        if list_len > 1 || !dir.is_empty() {
            let all_opt = if list_len > 1 {
                let all_label = format!(
                    "Alle {} wiederherstellen",
                    fmt_num(list_len as f64)
                );
                let all_btn = Btn::new(&all_label);
                let all_aria = format!(
                    "Alle Dateien in {} wiederherstellen",
                    if dir.is_empty() { "oberster Ebene" } else { &dir }
                );
                let click_ctx = ctx.clone();
                let click_list: Vec<Value> = list.iter().map(|(_, f)| f.clone()).collect();
                let click_dir = dir.clone();
                let click = busy_click(&all_btn, None, move || {
                    let ctx = click_ctx.clone();
                    let list = click_list.clone();
                    let dir = click_dir.clone();
                    Box::pin(async move {
                        let mut ok = 0usize;
                        let mut bad: Vec<String> = Vec::new();
                        for f in &list {
                            match restore_one(&ctx, f).await {
                                Ok(()) => ok += 1,
                                Err(_) => bad.push(f.s("path")),
                            }
                        }
                        if !bad.is_empty() {
                            let items: Vec<View> = bad
                                .iter()
                                .map(|p| el("li").child(p.clone()).build())
                                .collect();
                            let body = fragment(vec![
                                el("p")
                                    .child(format!(
                                        "{} wiederhergestellt. Bei {} ist der Pfad inzwischen belegt:",
                                        plural(ok as f64, "Datei", "Dateien"),
                                        plural(bad.len() as f64, "Datei", "Dateien")
                                    ))
                                    .build(),
                                el("ul")
                                    .class("plain-list")
                                    .class("mono")
                                    .class("small")
                                    .children(items)
                                    .build(),
                                el("p")
                                    .class("dim")
                                    .class("small")
                                    .child("Diese einzeln über „Wiederherstellen“ unter anderem Namen zurückholen.")
                                    .build(),
                            ]);
                            let _ = open_dialog(DialogSpec::new(
                                "Teilweise wiederhergestellt",
                                body,
                                vec![DialogButton::new("OK", Some("true"), Kind::Filled)],
                            ))
                            .await;
                        } else {
                            toast(
                                &format!(
                                    "{} wiederhergestellt",
                                    plural(ok as f64, "Datei", "Dateien")
                                ),
                                ToastKind::Ok,
                            );
                        }
                        after(&ctx, format!("grp:{dir}")).await;
                    })
                });
                Some(all_btn.view_opts(
                    Kind::Tonal,
                    BtnOpts {
                        small: true,
                        aria_label: Some(all_aria),
                        ..Default::default()
                    },
                    click,
                ))
            } else {
                None
            };
            let dir_label = if dir.is_empty() {
                "(oberste Ebene)"
            } else {
                &dir
            };
            let group_path = format!(
                "{}{}",
                dir_label,
                if dir.is_empty() { "" } else { "/" }
            );
            rows.push(
                el("tr")
                    .class("group")
                    .attr("data-key", format!("grp:{dir}"))
                    .child(
                        el("td")
                            .attr("colspan", "2")
                            .child(el("span").class("path").child(group_path).build())
                            .child(
                                el("span")
                                    .class("dim")
                                    .class("small")
                                    .child(format!(
                                        " · {}",
                                        plural(list_len as f64, "Datei", "Dateien")
                                    ))
                                    .build(),
                            )
                            .build(),
                    )
                    .child(el("td").class("actions").child_opt(all_opt).build())
                    .build(),
            );
        }

        for (gone_idx, f) in &list {
            let path = f.s("path");
            let id = f.s("id");
            let base = basename(&path);

            let next_id = gone
                .get(gone_idx + 1)
                .map(|g| g.s("id"))
                .unwrap_or_default();

            let btn = Btn::new("Wiederherstellen");
            let click_ctx = ctx.clone();
            let click_f = f.clone();
            let click_id = id.clone();
            let click = busy_click(&btn, None, move || {
                let ctx = click_ctx.clone();
                let f = click_f.clone();
                let id = click_id.clone();
                let next_id = next_id.clone();
                Box::pin(async move {
                    match restore_one(&ctx, &f).await {
                        Ok(()) => {
                            let path = f.s("path");
                            let space = ctx.space.clone();
                            toast_opts(
                                &format!("„{}“ wiederhergestellt", basename(&path)),
                                ToastKind::Ok,
                                ToastOpts {
                                    href: Some(format!(
                                        "#/vault/{}/{}",
                                        enc(&space),
                                        enc(&id)
                                    )),
                                    ..Default::default()
                                },
                            );
                            after(&ctx, format!("t:{}", next_id)).await;
                        }
                        Err(ex) => {
                            if ex.status != 409 {
                                toast(&ex.message, ToastKind::Error);
                                return;
                            }
                            trash_conflict::trash_conflict(&ctx, f.clone()).await;
                            after(&ctx, format!("t:{}", id)).await;
                        }
                    }
                })
            });
            let btn_view = btn.view_opts(
                Kind::Tonal,
                BtnOpts {
                    small: true,
                    aria_label: Some(format!("{} wiederherstellen", base)),
                    ..Default::default()
                },
                click,
            );

            let by_id = f.s("by");
            let by = if !by_id.is_empty() {
                Some(person_label(&by_id, false, true))
            } else {
                None
            };
            let info_line = el("div")
                .class("dim")
                .class("small")
                .child(kind_label(&f.s("kind")))
                .child_opt(by.map(|b| {
                    fragment(vec![View::Text(" · gelöscht von ".to_string()), b])
                }))
                .build();
            let conflict = ctx.trash_conflicts.borrow().contains(&id);
            let name_cell = el("td")
                .child(
                    el("span")
                        .class("name")
                        .attr("title", path.as_str())
                        .child(base)
                        .build(),
                )
                .child_opt(if conflict {
                    Some(
                        el("span")
                            .class("badge")
                            .class("warn")
                            .child("Pfad belegt")
                            .build(),
                    )
                } else {
                    None
                })
                .child(info_line)
                .build();
            let time_cell = el("td")
                .child(time_el(f.f("ts"), TimeOpts::default()))
                .build();
            let actions_cell = el("td").class("actions").child(btn_view).build();

            let mut tr = el("tr").attr("data-key", format!("t:{id}"));
            if !dir.is_empty() || list_len > 1 {
                tr = tr.class("sub");
            }
            rows.push(
                tr.child(name_cell)
                    .child(time_cell)
                    .child(actions_cell)
                    .build(),
            );
        }
    }

    let space = ctx.space.clone();
    let title = format!("Papierkorb ({})", fmt_num(gone.len() as f64));
    let is_empty = gone.is_empty();
    ctx.tab_pane.set(move || {
        let content = if is_empty {
            empty_el("Der Papierkorb ist leer.", None)
        } else {
            table(
                vec![
                    th("Datei"),
                    th("Gelöscht"),
                    Th {
                        text: "".into(),
                        class: Some("actions".into()),
                        sr: None,
                    },
                ],
                rows,
                TableOpts {
                    caption: Some("Papierkorb".into()),
                    class: Some("trash".into()),
                    ..Default::default()
                },
            )
        };
        let head = el("div")
            .class("card-head")
            .child(el("h2").attr("tabindex", "-1").child(title).build())
            .build();
        let card = el("section")
            .class("card")
            .child(head)
            .child(content)
            .build();
        let foot = el("p")
            .class("dim")
            .class("small")
            .child("Älteres oder endgültig Verlorenes: ")
            .child(
                el("a")
                    .attr("href", format!("#/vault/{}/_backups", enc(&space)))
                    .child("Aus einer Sicherung wiederherstellen")
                    .build(),
            )
            .build();
        el("div")
            .class("page")
            .child(card)
            .child(foot)
            .build()
    });

    load::render_head_state(ctx);
}

/// `restoreOne(f)` (app.js 3973-3979): `POST spaces/{space}/undelete`;
/// 409 merkt sich die Datei in `trash_conflicts`, liefert aber den Fehler.
async fn restore_one(ctx: &VaultCtx, f: &Value) -> Result<(), ApiError> {
    let id = f.s("id");
    let res = api(
        &format!("spaces/{}/undelete", enc(&ctx.space)),
        Opts {
            method: Method::Post,
            body: Some(serde_json::json!({ "doc": id })),
            expect: vec![409],
            quiet: true,
            ..Default::default()
        },
    )
    .await;
    match res {
        Ok(_) => {
            ctx.trash_conflicts.borrow_mut().remove(&id);
            Ok(())
        }
        Err(ex) => {
            if ex.status == 409 {
                ctx.trash_conflicts.borrow_mut().insert(id);
            }
            Err(ex)
        }
    }
}

/// `after(key)` (app.js 3980): Dateien neu laden, Papierkorb neu malen und
/// Fokus auf `[data-key=key]` bzw. auf die Papierkorb-Überschrift legen.
async fn after(ctx: &VaultCtx, key: String) {
    let _ = load::load_files(ctx).await;
    render_trash(ctx);
    if !refocus(&key) {
        if let Some(h) = dom::query("#vault-tab-pane h2") {
            let _ = h.set_attribute("tabindex", "-1");
            if let Ok(h) = h.dyn_into::<web_sys::HtmlElement>() {
                dom::focus_el(&h, true);
            }
        }
    }
}
