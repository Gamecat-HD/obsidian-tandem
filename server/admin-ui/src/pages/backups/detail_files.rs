//! Dateiliste, Filter und Auswahl im Sicherungs-Detail (app.js 5580-5686):
//! counts, isDeleted, selectable, renderTools, visibleEntries, renderList,
//! renderSelbar.
use super::ctx::{BackupCounts, BackupCtx};
use super::detail_result::{after_restore, recreate_vault};
use super::restore::{restore_dialog, status_badge, RestoreArgs};
use crate::core::dom;
use crate::core::fmt::fmt_num;
use crate::core::json::J;
use crate::core::task::spawn;
use crate::core::util::{collate, dirname, display_name, ext_of};
use crate::shared::files::export_vault;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::page::empty_el;
use lumivy::{el, fragment, view, View};
use serde_json::{json, Value};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{HtmlInputElement, ScrollIntoViewOptions, ScrollLogicalPosition};

/// Zähler über `ctx.data` (JS 5580-5586).
pub fn counts(ctx: &BackupCtx) -> BackupCounts {
    let data = ctx.data.borrow();
    let Some(data) = data.as_ref() else {
        return BackupCounts::default();
    };
    let mut c = BackupCounts {
        added: data.added.len(),
        ..Default::default()
    };
    for f in &data.files {
        let status = f.s("status");
        match status.as_str() {
            "changed" => c.changed += 1,
            "moved" => c.moved += 1,
            "missing" => c.missing += 1,
            "same" => c.same += 1,
            // JS zählt c[f.status] fort, also auch ein "added" aus files.
            "added" => c.added += 1,
            other => *c.other.entry(other.to_string()).or_insert(0) += 1,
        }
    }
    c.diff = c.changed + c.moved + c.missing;
    c.all = data.files.len() + c.added;
    c
}

/// Vault heute nicht mehr vorhanden? (JS 5587)
pub fn is_deleted(ctx: &BackupCtx) -> bool {
    let space = ctx.space.borrow().clone();
    let Some(space) = space else {
        return true;
    };
    !ctx.live.borrow().iter().any(|l| l.s("id") == space)
}

/// Datei auswählbar? (JS 5588)
pub fn selectable(ctx: &BackupCtx, f: &Value) -> bool {
    let status = f.s("status");
    !is_deleted(ctx) && matches!(status.as_str(), "changed" | "moved" | "missing")
}

/// `updateAllCb()` (JS 5661-5664): `checked`/`indeterminate` der
/// "Alle auswählen"-Checkbox per DOM-Property nachziehen.
fn update_all_cb(ctx: &BackupCtx, sel_ids: &[String]) {
    let n = sel_ids
        .iter()
        .filter(|id| ctx.sel.borrow().contains(*id))
        .count();
    if let Some(el) = dom::by_id("bk-all") {
        if let Ok(input) = el.dyn_into::<HtmlInputElement>() {
            input.set_checked(!sel_ids.is_empty() && n == sel_ids.len());
            input.set_indeterminate(n > 0 && n < sel_ids.len());
        }
    }
}

/// Filterleiste, Suche, Export- und Zurücksetzen-Knopf (JS 5590-5618).
pub fn render_tools(ctx: &Rc<BackupCtx>) {
    let c = counts(ctx);
    if ctx.filter.borrow().is_none() {
        *ctx.filter.borrow_mut() = Some(if c.diff > 0 {
            "diff".to_string()
        } else {
            "all".to_string()
        });
    }
    let space = ctx.space_id().unwrap_or_default();
    let sp = ctx
        .spaces
        .borrow()
        .iter()
        .find(|s| s.s("id") == space)
        .cloned()
        .unwrap_or_else(|| json!({ "id": space.clone() }));
    let title = {
        let name = sp.s("name");
        if name.is_empty() {
            sp.s("id")
        } else {
            name
        }
    };
    if is_deleted(ctx) {
        let ctx_t = ctx.clone();
        let sp_t = sp.clone();
        let space_t = space.clone();
        let name_t = ctx.name.clone();
        ctx.tools.set(move || {
            let export_btn = Btn::new("Exportieren (.tar)");
            let space_e = space_t.clone();
            let name_e = name_t.clone();
            let export_view = export_btn.view_opts(
                Kind::Tonal,
                BtnOpts {
                    small: true,
                    ..Default::default()
                },
                move || {
                    let space_e = space_e.clone();
                    let name_e = name_e.clone();
                    spawn(async move {
                        export_vault(&space_e, Some(&name_e)).await;
                    });
                },
            );
            let recreate_btn = Btn::new("Vault neu anlegen und wiederherstellen …");
            let btn_c = recreate_btn.clone();
            let ctx_c = ctx_t.clone();
            let sp_c = sp_t.clone();
            let recreate_view = recreate_btn.view_opts(
                Kind::Tonal,
                BtnOpts {
                    small: true,
                    ..Default::default()
                },
                move || {
                    let ctx2 = ctx_c.clone();
                    let btn2 = btn_c.clone();
                    let sp2 = sp_c.clone();
                    spawn(async move {
                        recreate_vault(ctx2, btn2, sp2).await;
                    });
                },
            );
            view! {
                <div class="warn-note">
                    <p>
                        {format!(
                            "Den Vault „{space_t}“ gibt es heute nicht mehr. Er lässt sich aus dieser Sicherung exportieren oder neu anlegen und wiederherstellen."
                        )}
                    </p>
                    <div class="toolbar">{export_view}{recreate_view}</div>
                </div>
            }
        });
        return;
    }
    let current = ctx
        .filter
        .borrow()
        .clone()
        .unwrap_or_else(|| "all".to_string());
    let ctx_t = ctx.clone();
    ctx.tools.set(move || {
        let filters: [(&str, &str, usize); 6] = [
            ("diff", "Abweichend", c.diff),
            ("changed", "Geändert", c.changed),
            ("moved", "Verschoben", c.moved),
            ("missing", "Fehlt heute", c.missing),
            ("added", "Neu seit Sicherung", c.added),
            ("all", "Alle", c.all),
        ];
        let seg_id = dom::uid("bk-filters");
        let mut seg_children: Vec<View> = Vec::new();
        for (k, l, n) in filters {
            let is_cur = current == k;
            let disabled = n == 0 && k != "all" && !is_cur;
            let ctx_f = ctx_t.clone();
            let k_owned = k.to_string();
            let seg_id_c = seg_id.clone();
            // Rohes <button> statt ui::btn: der Zähler steht in einem
            // span.n im Knopf; ui::btn kann nur reinen Text. Klassen
            // md-btn-Klein entsprechen Kind::Tonal + small.
            let btn_view = view! {
                <button
                    class="md-btn md-btn-tonal btn-sm btn sm"
                    type="button"
                    data-k={k}
                    aria-pressed={if is_cur { "true" } else { "false" }}
                    disabled={disabled}
                    on:click={move || {
                        *ctx_f.filter.borrow_mut() = Some(k_owned.clone());
                        ctx_f.shown.set(300);
                        // Wie JS: nur aria-pressed an den vorhandenen Knöpfen
                        // nachziehen, Toolbar nicht neu aufbauen (Fokus/Suche).
                        for b in dom::query_all(&format!("#{seg_id_c} button")) {
                            let pressed = b.get_attribute("data-k").as_deref() == Some(k_owned.as_str());
                            let _ = b.set_attribute("aria-pressed", if pressed { "true" } else { "false" });
                        }
                        render_list(&ctx_f);
                    }}
                >
                    {l}" "<span class="n">{fmt_num(n as f64)}</span>
                </button>
            };
            seg_children.push(btn_view);
        }
        let seg = view! {
            <div id={seg_id} class="seg filters" role="group" aria-label="Anzeigen">
                {seg_children}
            </div>
        };
        let ctx_q = ctx_t.clone();
        let query_init = ctx_t.query.borrow().clone();
        let q = view! {
            <input
                class="input"
                type="search"
                placeholder="Pfad filtern"
                aria-label="Pfad filtern"
                autocomplete="off"
                value={query_init}
                on:input={move |v: String| {
                    *ctx_q.query.borrow_mut() = v.trim().to_lowercase();
                    ctx_q.shown.set(300);
                    render_list(&ctx_q);
                }}
            />
        };
        let space_ex = space.clone();
        let name_ex = ctx_t.name.clone();
        let export_btn = Btn::new("Vault exportieren (.tar)");
        let export_view = export_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                title: Some("Vault im Stand der Sicherung herunterladen".to_string()),
                ..Default::default()
            },
            move || {
                let space_e = space_ex.clone();
                let name_e = name_ex.clone();
                spawn(async move {
                    export_vault(&space_e, Some(&name_e)).await;
                });
            },
        );
        let reset_disabled = c.diff == 0 && c.added == 0;
        let reset_btn = Btn::new("Ganzen Vault zurücksetzen …");
        if reset_disabled {
            reset_btn.set_disabled(true);
        }
        let ctx_r = ctx_t.clone();
        let title_r = title.clone();
        let c_r = c.clone();
        let reset_view = reset_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                title: if reset_disabled {
                    Some("Der Vault entspricht bereits dieser Sicherung.".to_string())
                } else {
                    None
                },
                ..Default::default()
            },
            move || {
                let ctx2 = ctx_r.clone();
                let title2 = title_r.clone();
                let counts2 = c_r.clone();
                spawn(async move {
                    let (files, added) = match ctx2.data.borrow().clone() {
                        Some(d) => (d.files, d.added),
                        None => (Vec::new(), Vec::new()),
                    };
                    let online = ctx2.online.borrow().clone();
                    let info = ctx2.info_obj();
                    let space_id = ctx2.space_id().unwrap_or_default();
                    let res = restore_dialog(RestoreArgs {
                        backup: info,
                        space: space_id,
                        entries: Vec::new(),
                        all: true,
                        added,
                        online,
                        space_title: Some(title2),
                        counts: counts2,
                    })
                    .await;
                    if let Some(res) = res {
                        let entries: Vec<Value> = files
                            .into_iter()
                            .filter(|f| f.s("status") != "same")
                            .collect();
                        after_restore(ctx2, res, entries).await;
                    }
                });
            },
        );
        let actions = view! {
            <div class="bk-actions">{q}{export_view}{reset_view}</div>
        };
        fragment(vec![seg, actions])
    });
}

/// Sichtbare, gefilterte und nach Pfad sortierte Einträge (JS 5620-5626).
pub fn visible_entries(ctx: &BackupCtx) -> Vec<Value> {
    let data = ctx.data.borrow();
    let Some(data) = data.as_ref() else {
        return Vec::new();
    };
    let c = ctx
        .filter
        .borrow()
        .clone()
        .unwrap_or_else(|| "all".to_string());
    let mut list: Vec<Value> = if c == "added" {
        Vec::new()
    } else {
        data.files
            .iter()
            .filter(|f| {
                let status = f.s("status");
                c == "all"
                    || (if c == "diff" {
                        status != "same"
                    } else {
                        status == c
                    })
            })
            .cloned()
            .collect()
    };
    if c == "added" || c == "all" {
        for a in &data.added {
            let mut obj = a.clone();
            if let Some(map) = obj.as_object_mut() {
                map.insert("status".to_string(), json!("added"));
            }
            list.push(obj);
        }
    }
    let q = ctx.query.borrow().clone();
    if !q.is_empty() {
        list.retain(|f| {
            f.s("path").to_lowercase().contains(&q) || f.s("livePath").to_lowercase().contains(&q)
        });
    }
    list.sort_by(|a, b| collate(&a.s("path"), &b.s("path")));
    list
}

/// Dateiliste inkl. "Alle auswählen" (JS 5628-5672).
pub fn render_list(ctx: &Rc<BackupCtx>) {
    if ctx.data.borrow().is_none() {
        return;
    }
    let space = ctx.space_id().unwrap_or_default();
    if is_deleted(ctx) {
        let mut files = match ctx.data.borrow().clone() {
            Some(d) => d.files,
            None => Vec::new(),
        };
        files.sort_by(|a, b| collate(&a.s("path"), &b.s("path")));
        if files.is_empty() {
            ctx.list
                .set(|| empty_el("Der Vault war zum Zeitpunkt der Sicherung leer.", None));
        } else {
            let shown = ctx.shown.get();
            let ctx_l = ctx.clone();
            let space_l = space.clone();
            ctx.list.set(move || {
                let rows: Vec<View> = files
                    .iter()
                    .take(shown)
                    .map(|f| {
                        let fid = f.s("id");
                        let path = f.s("path");
                        let href = ctx_l.path(Some(&space_l), Some(&fid));
                        view! {
                            <li class="row">
                                <a class="nm" href={href} title={path.clone()}>{path}</a>
                            </li>
                        }
                    })
                    .collect();
                view! { <ul class="bk-files">{rows}</ul> }
            });
        }
        return;
    }
    let all = visible_entries(ctx);
    let (files_empty, added_empty) = match ctx.data.borrow().clone() {
        Some(d) => (d.files.is_empty(), d.added.is_empty()),
        None => (true, true),
    };
    if files_empty && added_empty {
        ctx.list
            .set(|| empty_el("Der Vault war zum Zeitpunkt der Sicherung leer.", None));
        render_selbar(ctx);
        return;
    }
    if all.is_empty() {
        let text = if counts(ctx).diff == 0 && ctx.filter.borrow().as_deref() == Some("diff") {
            "Dieser Vault entspricht dem Stand der Sicherung."
        } else {
            "Keine Dateien in diesem Filter."
        };
        ctx.list.set(|| empty_el(text, None));
        render_selbar(ctx);
        return;
    }
    let sel_ids: Vec<String> = all
        .iter()
        .filter(|f| selectable(ctx, f))
        .map(|f| f.s("id"))
        .collect();
    let n_sel = sel_ids
        .iter()
        .filter(|id| ctx.sel.borrow().contains(*id))
        .count();
    let shown = ctx.shown.get();
    let all_len = all.len();
    let label_text = if all_len > shown && !sel_ids.is_empty() {
        format!("Alle {} auswählen", fmt_num(sel_ids.len() as f64))
    } else {
        format!(
            "Alle sichtbaren auswählen ({})",
            fmt_num(sel_ids.len() as f64)
        )
    };
    let doc_opt = ctx.doc.borrow().clone();
    let ctx_l = ctx.clone();
    let sel_ids_rows = sel_ids.clone();
    let space_rows = space.clone();
    ctx.list.set(move || {
        let ctx_all = ctx_l.clone();
        let sel_all = sel_ids_rows.clone();
        let all_checked = !sel_all.is_empty() && n_sel == sel_all.len();
        let all_cb = view! {
            <input
                type="checkbox"
                id="bk-all"
                checked={all_checked}
                disabled={sel_all.is_empty()}
                on:change={move |_v: String| {
                    let on = lumivy::current_event()
                        .and_then(|ev| ev.checked())
                        .unwrap_or(false);
                    {
                        let mut sel = ctx_all.sel.borrow_mut();
                        for id in &sel_all {
                            if on {
                                sel.insert(id.clone());
                            } else {
                                sel.remove(id);
                            }
                        }
                    }
                    render_list(&ctx_all);
                    dom::focus("bk-all");
                }}
            />
        };
        let bk_all_div = view! {
            <div class="bk-all">
                {all_cb}
                <label for="bk-all">{label_text.clone()}</label>
            </div>
        };
        let mut rows: Vec<View> = Vec::new();
        let mut dir: Option<String> = None;
        for f in all.iter().take(shown) {
            let path = f.s("path");
            let d = dirname(&path);
            if dir.as_deref() != Some(d.as_str()) {
                dir = Some(d.clone());
                if !d.is_empty() {
                    rows.push(view! {
                        <li class="folder" aria-hidden="true">{format!("{d}/")}</li>
                    });
                }
            }
            let status = f.s("status");
            let fid = f.s("id");
            let cb_view: View = if selectable(&ctx_l, f) {
                let checked = ctx_l.sel.borrow().contains(&fid);
                let ctx_cb = ctx_l.clone();
                let sel_cb = sel_ids_rows.clone();
                let fid_cb = fid.clone();
                view! {
                    <input
                        type="checkbox"
                        checked={checked}
                        aria-label={path.clone()}
                        on:change={move |_v: String| {
                            let on = lumivy::current_event()
                                .and_then(|ev| ev.checked())
                                .unwrap_or(false);
                            if on {
                                ctx_cb.sel.borrow_mut().insert(fid_cb.clone());
                            } else {
                                ctx_cb.sel.borrow_mut().remove(&fid_cb);
                            }
                            update_all_cb(&ctx_cb, &sel_cb);
                            render_selbar(&ctx_cb);
                        }}
                    />
                }
            } else {
                view! {
                    <span class="cb-space" aria-hidden="true"></span>
                }
            };
            let href = ctx_l.path(Some(&space_rows), Some(&fid));
            let mut a = el("a")
                .class("nm")
                .attr("href", href)
                .attr("title", path.clone());
            if doc_opt.as_deref() == Some(fid.as_str()) {
                a = a.attr("aria-current", "page");
            }
            let ext = ext_of(&path);
            let ext_view = if !ext.is_empty() && ext != "md" {
                Some(view! { <span class="ext">{ext.to_uppercase()}</span> })
            } else {
                None
            };
            let link = a
                .child(el("span").class("name").child(display_name(&path)).build())
                .child_opt(ext_view)
                .build();
            let live_path = f.s("livePath");
            let live_view = if !live_path.is_empty() && status != "added" {
                Some(view! {
                    <span class="live dim small" title={live_path.clone()}>{format!("heute: {live_path}")}</span>
                })
            } else {
                None
            };
            let row_class = format!(
                "row{}{}",
                if status == "same" { " same" } else { "" },
                if d.is_empty() { "" } else { " in" }
            );
            rows.push(view! {
                <li class={row_class}>
                    {cb_view}
                    {link}
                    {status_badge(&status)}
                    {live_view}
                </li>
            });
        }
        let ul = view! { <ul class="bk-files">{rows}</ul> };
        let mut parts: Vec<View> = vec![bk_all_div, ul];
        if all_len > shown {
            let more_btn = Btn::new(&format!(
                "Weitere {} anzeigen",
                fmt_num((all_len - shown) as f64)
            ));
            let ctx_m = ctx_l.clone();
            let more_view = more_btn.view_opts(
                Kind::Tonal,
                BtnOpts {
                    small: true,
                    class: Some("more-rows".to_string()),
                    ..Default::default()
                },
                move || {
                    ctx_m.shown.set(all_len);
                    render_list(&ctx_m);
                },
            );
            parts.push(more_view);
        }
        fragment(parts)
    });
    update_all_cb(ctx, &sel_ids);
    if let Some(el) = dom::query(".bk-list [aria-current=\"page\"]") {
        let opts = ScrollIntoViewOptions::new();
        opts.set_block(ScrollLogicalPosition::Nearest);
        el.scroll_into_view_with_scroll_into_view_options(&opts);
    }
    render_selbar(ctx);
}

/// Auswahl-Leiste unten (JS 5674-5686).
pub fn render_selbar(ctx: &Rc<BackupCtx>) {
    let n = ctx.sel.borrow().len();
    ctx.selbar_hidden.set(n == 0);
    if n == 0 {
        ctx.selbar.clear();
        return;
    }
    let ctx_bar = ctx.clone();
    ctx.selbar.set(move || {
        let span = view! {
            <span aria-live="polite">{format!("{} ausgewählt", fmt_num(n as f64))}</span>
        };
        let ctx_r = ctx_bar.clone();
        let restore_btn = Btn::new("Auswahl wiederherstellen …");
        let primary = restore_btn.view_opts(
            Kind::Filled,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                let ctx2 = ctx_r.clone();
                spawn(async move {
                    let files_all = match ctx2.data.borrow().clone() {
                        Some(d) => d.files,
                        None => Vec::new(),
                    };
                    let sel_set = ctx2.sel.borrow().clone();
                    let entries: Vec<Value> = files_all
                        .into_iter()
                        .filter(|f| sel_set.contains(&f.s("id")))
                        .collect();
                    let online = ctx2.online.borrow().clone();
                    let info = ctx2.info_obj();
                    let space = ctx2.space_id().unwrap_or_default();
                    let res = restore_dialog(RestoreArgs {
                        backup: info,
                        space,
                        entries: entries.clone(),
                        online,
                        ..Default::default()
                    })
                    .await;
                    if let Some(res) = res {
                        after_restore(ctx2, res, entries).await;
                    }
                });
            },
        );
        let ctx_g = ctx_bar.clone();
        let clear_btn = Btn::new("Auswahl aufheben");
        let ghost = clear_btn.view_opts(
            Kind::Text,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                ctx_g.sel.borrow_mut().clear();
                render_list(&ctx_g);
            },
        );
        fragment(vec![span, primary, ghost])
    });
}
