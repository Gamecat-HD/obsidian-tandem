//! Verlauf: Snapshots (stündlich) und Sicherungen (täglich/von Hand)
//! (app.js 3616-3755: `historyDialog`). Auftrag: P-vault-history.

use crate::core::dom;
use crate::core::fmt::{fmt_abs, fmt_bytes, fmt_num, fmt_rel, fmt_time};
use crate::core::http::{api, enc, ApiError, Method, Opts, API};
use crate::core::json::{list, J};
use crate::core::region::Region;
use crate::core::task::spawn;
use crate::core::util::{basename, ext_of};
use crate::pages::backups::restore::{restore_dialog, RestoreArgs};
use crate::pages::vault::ctx::{DocRef, VaultCtx};
use crate::pages::vault::util::raw_url;
use crate::shared::backup_state::{backup_title, backup_when};
use crate::shared::diff::diff_view;
use crate::shared::files::is_img_ext;
use crate::shared::markdown::{render_markdown, MdOpts};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::dialog::{confirm, open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::page::{error_el, loading_el};
use crate::ui::toast::{toast, toast_opts, ToastKind, ToastOpts};
use lumen::{el, fragment, signal, Signal, View};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
enum Selected {
    Snap { snap: Value, s: Value },
    Backup { b: Value, r: Value },
}

struct HistState {
    ctx: VaultCtx,
    d: DocRef,
    kind: String,
    dialog_alive: Cell<bool>,
    mode: RefCell<String>,
    view_mode: RefCell<String>,
    snaps: RefCell<Option<Vec<Value>>>,
    backups: RefCell<Option<Vec<Value>>>,
    selected: RefCell<Option<Selected>>,
    live_text: RefCell<Option<String>>,
    restore_disabled: Signal<bool>,
    restore_ctl: RefCell<Option<DialogCtl>>,
    list_region: Region,
    view_region: Region,
    list_seq: Cell<u64>,
    view_seq: Cell<u64>,
    item_ids: RefCell<Vec<String>>,
    /// `(Modus, Knopf-ID)` der Quellen-Umschalter.
    seg_ids: RefCell<Vec<(String, String)>>,
}

fn ts_text(s: &Value) -> String {
    match s.get("ts") {
        Some(v) => crate::core::json::text(v),
        None => String::new(),
    }
}

fn editor_text(st: &HistState) -> Option<String> {
    st.ctx
        .current_ed()
        .filter(|ed| ed.id == st.d.id)
        .map(|ed| ed.text.get_untracked())
}

fn loaded_at(st: &HistState) -> Option<String> {
    st.ctx
        .current_ed()
        .filter(|ed| ed.id == st.d.id)
        .map(|ed| fmt_time(ed.loaded_at.get()))
}

fn is_dialog_open(st: &HistState) -> bool {
    st.dialog_alive.get() && st.ctx.alive.get()
}

fn is_list_current(st: &HistState, seq: u64) -> bool {
    is_dialog_open(st) && st.list_seq.get() == seq
}

fn is_view_current(st: &HistState, seq: u64) -> bool {
    is_dialog_open(st) && st.view_seq.get() == seq
}

fn next_view_seq(st: &HistState) -> u64 {
    let n = st.view_seq.get().wrapping_add(1);
    st.view_seq.set(n);
    n
}

/// `getLive()`: Editor-Text, sonst einmal geladener Live-Text (quiet).
async fn get_live(st: &HistState) -> Result<String, ApiError> {
    if let Some(t) = editor_text(st) {
        return Ok(t);
    }
    if let Some(t) = st.live_text.borrow().clone() {
        return Ok(t);
    }
    let path = format!(
        "spaces/{}/docs/{}",
        enc(&st.ctx.space),
        enc(&st.d.id)
    );
    let r = api(
        &path,
        Opts {
            quiet: true,
            ..Default::default()
        },
    )
    .await?;
    let text = match r.get("text") {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    *st.live_text.borrow_mut() = Some(text.clone());
    Ok(text)
}

/// Wiederherstellen-Knopf: Label, Sichtbarkeit und Zustand wie im JS
/// (`DialogButton` hat keinen ref-Rückkanal; der Knopf ist der letzte im Fuß).
fn apply_restore_ui(st: &HistState, disabled: bool) {
    st.restore_disabled.set(disabled);
    let mode = st.mode.borrow().clone();
    let label = if mode == "snapshots" {
        "Diese Version wiederherstellen"
    } else {
        "Diesen Stand wiederherstellen"
    };
    let hidden = mode == "snapshots" && st.kind != "md";
    let Some(ctl) = st.restore_ctl.borrow().clone() else {
        return;
    };
    let Some(dlg) = ctl.element() else {
        return;
    };
    let btn = dlg
        .query_selector(".dlg-foot button:last-child")
        .ok()
        .flatten()
        .or_else(|| dlg.query_selector(".dlg-foot button:nth-child(2)").ok().flatten());
    let Some(btn) = btn else {
        return;
    };
    btn.set_text_content(Some(label));
    if hidden {
        let _ = btn.set_attribute("hidden", "");
    } else {
        let _ = btn.remove_attribute("hidden");
    }
}

/// Nach `busy()` Label/Zustand des Wiederherstellen-Knopfs wieder angleichen.
fn schedule_restore_refresh(st: &Rc<HistState>) {
    let st = st.clone();
    dom::set_timeout(0, move || {
        if !is_dialog_open(&st) {
            return;
        }
        let disabled = st.selected.borrow().is_none();
        apply_restore_ui(&st, disabled);
    })
    .forget();
}

fn start_fill(st: &Rc<HistState>) {
    let st = st.clone();
    spawn(async move {
        fill(st).await;
    });
}

fn start_show_snap(st: &Rc<HistState>, s: &Value) {
    let st = st.clone();
    let s = s.clone();
    spawn(async move {
        show_snap(st, s).await;
    });
}

fn start_show_backup(st: &Rc<HistState>, b: &Value) {
    let st = st.clone();
    let b = b.clone();
    spawn(async move {
        show_backup(st, b).await;
    });
}

fn start_show_selected(st: &Rc<HistState>) {
    let Some(sel) = st.selected.borrow().clone() else {
        return;
    };
    let st = st.clone();
    spawn(async move {
        show_selected(st, sel).await;
    });
}

/// `fill()` (app.js 3638-3657).
async fn fill(st: Rc<HistState>) {
    let mode = st.mode.borrow().clone();
    let list_seq = st.list_seq.get().wrapping_add(1);
    st.list_seq.set(list_seq);
    next_view_seq(&st);

    for (m, id) in st.seg_ids.borrow().iter() {
        if let Some(el) = dom::by_id(id) {
            let _ = el.set_attribute(
                "aria-pressed",
                if *m == mode { "true" } else { "false" },
            );
        }
    }
    *st.selected.borrow_mut() = None;
    apply_restore_ui(&st, true);
    st.list_region.set(|| loading_el(None));
    let placeholder = if mode == "snapshots" {
        "Snapshot links auswählen."
    } else {
        "Sicherung links auswählen."
    };
    st.view_region
        .set(|| el("p").class("dim").child(placeholder).build());

    if mode == "snapshots" {
        // Borrow vor dem `if let` beenden, sonst hält der Ref den `else`-Zweig fest.
        let cached = st.snaps.borrow().clone();
        let items = if let Some(cached) = cached {
            cached
        } else {
            let path = format!(
                "spaces/{}/history/{}",
                enc(&st.ctx.space),
                enc(&st.d.id)
            );
            match api(
                &path,
                Opts {
                    quiet: true,
                    ..Default::default()
                },
            )
            .await
            {
                Ok(r) => {
                    let items = list(&r);
                    *st.snaps.borrow_mut() = Some(items.clone());
                    items
                }
                Err(e) => {
                    if !is_list_current(&st, list_seq) {
                        return;
                    }
                    let st_r = st.clone();
                    let retry: Rc<dyn Fn()> = Rc::new(move || start_fill(&st_r));
                    st.list_region.set(move || {
                        error_el(
                            "Liste konnte nicht geladen werden",
                            Some(&e),
                            Some(retry),
                        )
                    });
                    return;
                }
            }
        };
        if !is_list_current(&st, list_seq) {
            return;
        }
        if items.is_empty() {
            st.list_region.set(|| {
                el("p")
                    .class("dim")
                    .class("pad")
                    .child("Noch keine Snapshots. Sie entstehen höchstens stündlich.")
                    .build()
            });
            return;
        }
        let mut prepared: Vec<(String, View, Option<String>, Rc<dyn Fn()>)> = Vec::new();
        let mut ids = Vec::new();
        for s in &items {
            let id = dom::uid("hist-item");
            ids.push(id.clone());
            let label = el("span")
                .child(
                    el("span")
                        .class("when")
                        .child(fmt_abs(s.f("ts"), false))
                        .build(),
                )
                .child(
                    el("span")
                        .class("dim")
                        .class("small")
                        .child(fmt_rel(s.f("ts")))
                        .build(),
                )
                .build();
            let side = Some(fmt_bytes(s.f("size")));
            let st_c = st.clone();
            let s_c = s.clone();
            let click: Rc<dyn Fn()> = Rc::new(move || start_show_snap(&st_c, &s_c));
            prepared.push((id, label, side, click));
        }
        *st.item_ids.borrow_mut() = ids;
        let st_l = st.clone();
        st.list_region.set(move || {
            let mut views = Vec::with_capacity(prepared.len());
            for (id, label, side, click) in prepared {
                views.push(make_item(&st_l, &id, label, side, click));
            }
            fragment(views)
        });
    } else {
        let cached = st.backups.borrow().clone();
        let items = if let Some(cached) = cached {
            cached
        } else {
            match api(
                "backups",
                Opts {
                    quiet: true,
                    ..Default::default()
                },
            )
            .await
            {
                Ok(r) => {
                    let items = r.a("backups");
                    *st.backups.borrow_mut() = Some(items.clone());
                    items
                }
                Err(e) => {
                    if !is_list_current(&st, list_seq) {
                        return;
                    }
                    let st_r = st.clone();
                    let retry: Rc<dyn Fn()> = Rc::new(move || start_fill(&st_r));
                    st.list_region.set(move || {
                        error_el(
                            "Liste konnte nicht geladen werden",
                            Some(&e),
                            Some(retry),
                        )
                    });
                    return;
                }
            }
        };
        if !is_list_current(&st, list_seq) {
            return;
        }
        if items.is_empty() {
            st.list_region.set(|| {
                el("p")
                    .class("dim")
                    .class("pad")
                    .child("Noch keine Sicherungen. ")
                    .child(
                        el("a")
                            .attr("href", "#/backups")
                            .child("Sicherungen")
                            .build(),
                    )
                    .build()
            });
            return;
        }
        let mut prepared: Vec<(String, View, Option<String>, Rc<dyn Fn()>)> = Vec::new();
        let mut ids = Vec::new();
        for b in &items {
            let id = dom::uid("hist-item");
            ids.push(id.clone());
            let sub = if b.s("kind") == "auto" {
                "automatisch".to_string()
            } else {
                fmt_abs(b.f("created"), false)
            };
            let label = el("span")
                .child(
                    el("span")
                        .class("when")
                        .child(backup_title(b))
                        .build(),
                )
                .child(el("span").class("dim").class("small").child(sub).build())
                .build();
            let st_c = st.clone();
            let b_c = b.clone();
            let click: Rc<dyn Fn()> = Rc::new(move || start_show_backup(&st_c, &b_c));
            prepared.push((id, label, None, click));
        }
        *st.item_ids.borrow_mut() = ids;
        let st_l = st.clone();
        st.list_region.set(move || {
            let mut views = Vec::with_capacity(prepared.len());
            for (id, label, side, click) in prepared {
                views.push(make_item(&st_l, &id, label, side, click));
            }
            fragment(views)
        });
    }
}

/// Listeneintrag (`item(label, side, onClick)`, app.js 3659-3666).
/// Rohes `<button>` wie im JS, weil die Zeile zwei `span`-Kinder hat; die
/// Optik kommt aus `styles/50-markdown.css` (`.history .list button`).
fn make_item(
    st: &Rc<HistState>,
    id: &str,
    label: View,
    side: Option<String>,
    click: Rc<dyn Fn()>,
) -> View {
    let st_c = st.clone();
    let id_owned = id.to_string();
    let mut b = el("button")
        .attr("type", "button")
        .attr("id", id)
        .attr("role", "option")
        .attr("aria-selected", "false")
        .child(label);
    if let Some(side) = side {
        b = b.child(el("span").class("sz").child(side).build());
    }
    b.onclick(move || {
        {
            let ids = st_c.item_ids.borrow();
            for x in ids.iter() {
                if let Some(el) = dom::by_id(x) {
                    let _ = el.set_attribute("aria-selected", "false");
                }
            }
        }
        if let Some(el) = dom::by_id(&id_owned) {
            let _ = el.set_attribute("aria-selected", "true");
        }
        click();
    })
    .build()
}

/// `viewSeg()`: Umschalter Unterschiede/Text.
fn view_seg(st: &Rc<HistState>) -> View {
    let cur = st.view_mode.borrow().clone();
    let mk = |mode: &'static str, label: &str| -> View {
        let btn = Btn::new(label);
        let pressed = if cur == mode { "true" } else { "false" };
        let st_c = st.clone();
        let mode_owned = mode.to_string();
        btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                attrs: vec![("aria-pressed".to_string(), pressed.to_string())],
                ..Default::default()
            },
            move || {
                *st_c.view_mode.borrow_mut() = mode_owned.clone();
                if st_c.selected.borrow().is_some() {
                    start_show_selected(&st_c);
                }
            },
        )
    };
    el("div")
        .class("seg")
        .attr("role", "group")
        .attr("aria-label", "Darstellung")
        .child(mk("diff", "Unterschiede"))
        .child(mk("text", "Text"))
        .build()
}

/// `mdView(text, legendOld)` (app.js 3673-3679).
async fn md_view(
    st: &Rc<HistState>,
    text: &str,
    legend_old: &str,
    seq: u64,
) -> Result<(), ApiError> {
    let vm = st.view_mode.borrow().clone();
    let cur = if vm == "diff" {
        Some(get_live(st).await?)
    } else {
        None
    };
    if !is_view_current(st, seq) {
        return Ok(());
    }
    let st_c = st.clone();
    let text_c = text.to_string();
    let legend = legend_old.to_string();
    let vm_c = vm;
    st.view_region.set(move || {
        let tools = el("div")
            .class("view-tools")
            .child(view_seg(&st_c))
            .build();
        if vm_c == "diff" {
            let add = match (editor_text(&st_c), loaded_at(&st_c)) {
                (Some(_), Some(t)) => format!("+ Editor (geladen {})", t),
                _ => "+ heute".to_string(),
            };
            let legend_v = el("div")
                .class("diff-legend")
                .child(
                    el("span")
                        .class("del")
                        .child(format!("− {}", legend))
                        .build(),
                )
                .child(el("span").class("add").child(add).build())
                .build();
            let diff = diff_view(&text_c, cur.as_deref().unwrap_or(""));
            fragment(vec![tools, legend_v, diff])
        } else {
            let md = el("div")
                .class("md")
                .class("snap-md")
                .child(render_markdown(&text_c, &MdOpts::default()))
                .build();
            fragment(vec![tools, md])
        }
    });
    Ok(())
}

fn show_snap_error(st: &Rc<HistState>, s: &Value, e: ApiError) {
    let st_r = st.clone();
    let s_r = s.clone();
    let retry: Rc<dyn Fn()> = Rc::new(move || start_show_snap(&st_r, &s_r));
    st.view_region
        .set(move || error_el("Snapshot konnte nicht geladen werden", Some(&e), Some(retry)));
}

fn show_backup_error(st: &Rc<HistState>, b: &Value, e: ApiError) {
    let st_r = st.clone();
    let b_r = b.clone();
    let retry: Rc<dyn Fn()> = Rc::new(move || start_show_backup(&st_r, &b_r));
    st.view_region
        .set(move || error_el("Stand konnte nicht geladen werden", Some(&e), Some(retry)));
}

/// `showSnap(s)` (app.js 3680-3688).
async fn show_snap(st: Rc<HistState>, s: Value) {
    let my = next_view_seq(&st);
    st.view_region.set(|| loading_el(None));
    let path = format!(
        "spaces/{}/history/{}/{}",
        enc(&st.ctx.space),
        enc(&st.d.id),
        enc(&ts_text(&s))
    );
    match api(
        &path,
        Opts {
            quiet: true,
            ..Default::default()
        },
    )
    .await
    {
        Ok(snap) => {
            if !is_view_current(&st, my) {
                return;
            }
            *st.selected.borrow_mut() = Some(Selected::Snap {
                snap: snap.clone(),
                s: s.clone(),
            });
            apply_restore_ui(&st, st.kind != "md");
            if let Err(e) = show_snap_data(&st, &snap, &s, my).await {
                if !is_view_current(&st, my) {
                    return;
                }
                show_snap_error(&st, &s, e);
            }
        }
        Err(e) => {
            if !is_view_current(&st, my) {
                return;
            }
            show_snap_error(&st, &s, e);
        }
    }
}

async fn show_snap_data(
    st: &Rc<HistState>,
    snap: &Value,
    s: &Value,
    seq: u64,
) -> Result<(), ApiError> {
    if st.kind == "md" {
        let text = match snap.get("text") {
            Some(Value::String(t)) => t.clone(),
            _ => String::new(),
        };
        let legend = format!("Snapshot {}", fmt_abs(s.f("ts"), false));
        md_view(st, &text, &legend, seq).await
    } else {
        if !is_view_current(st, seq) {
            return Ok(());
        }
        let strokes = match snap.get("strokes") {
            Some(Value::Array(a)) => fmt_num(a.len() as f64),
            _ => "–".to_string(),
        };
        let view = el("dl")
            .class("kv")
            .child(el("dt").child("Striche").build())
            .child(el("dd").child(strokes).build())
            .build();
        st.view_region.set(|| view);
        Ok(())
    }
}

/// `showBackup(b)` (app.js 3693-3706).
async fn show_backup(st: Rc<HistState>, b: Value) {
    let my = next_view_seq(&st);
    st.view_region.set(|| loading_el(None));
    let path = format!(
        "backups/{}/spaces/{}/docs/{}",
        enc(&b.s("name")),
        enc(&st.ctx.space),
        enc(&st.d.id)
    );
    let opts = Opts {
        quiet: true,
        expect: vec![404],
        ..Default::default()
    };
    match api(&path, opts).await {
        Ok(r) => {
            if !is_view_current(&st, my) {
                return;
            }
            *st.selected.borrow_mut() = Some(Selected::Backup {
                b: b.clone(),
                r: r.clone(),
            });
            apply_restore_ui(&st, false);
            if let Err(e) = show_backup_data(&st, &b, &r, my).await {
                if !is_view_current(&st, my) {
                    return;
                }
                show_backup_error(&st, &b, e);
            }
        }
        Err(e) => {
            if !is_view_current(&st, my) {
                return;
            }
            *st.selected.borrow_mut() = None;
            apply_restore_ui(&st, true);
            if e.status == 404 {
                st.view_region.set(|| {
                    el("p")
                        .class("dim")
                        .child("In dieser Sicherung gab es die Datei noch nicht.")
                        .build()
                });
            } else {
                show_backup_error(&st, &b, e);
            }
        }
    }
}

async fn show_backup_data(
    st: &Rc<HistState>,
    b: &Value,
    r: &Value,
    seq: u64,
) -> Result<(), ApiError> {
    if st.kind == "md" {
        let text = match r.get("text") {
            Some(Value::String(t)) => t.clone(),
            _ => String::new(),
        };
        let legend = format!("Sicherung {}", backup_when(b));
        md_view(st, &text, &legend, seq).await
    } else if st.kind == "blob" {
        if !is_view_current(st, seq) {
            return Ok(());
        }
        let e = st.ctx.entry_by_id(&st.d.id).unwrap_or(Value::Null);
        let same = !e.s("hash").is_empty() && e.s("hash") == r.s("hash");
        let is_img = is_img_ext(&ext_of(&st.d.path));
        let size_text = format!(
            "{} (Sicherung) · {} (heute)",
            fmt_bytes(r.f("size")),
            fmt_bytes(e.f("size"))
        );
        let content = if same {
            "gleich wie heute"
        } else {
            "anders als heute"
        };
        let dl = el("dl")
            .class("kv")
            .child(el("dt").child("Größe").build())
            .child(el("dd").child(size_text).build())
            .child(el("dt").child("Inhalt").build())
            .child(el("dd").child(content).build())
            .build();
        let mut children = vec![dl];
        if is_img {
            let src_old = format!(
                "{}backups/{}/spaces/{}/raw/{}",
                API,
                enc(&b.s("name")),
                enc(&st.ctx.space),
                enc(&st.d.id)
            );
            let src_new = raw_url(&st.ctx.space, &st.d.id, false);
            let fig_old = el("figure")
                .child(
                    el("img")
                        .attr("src", src_old.as_str())
                        .attr("alt", "Stand der Sicherung")
                        .build(),
                )
                .child(el("figcaption").child("Sicherung").build())
                .build();
            let fig_new = el("figure")
                .child(
                    el("img")
                        .attr("src", src_new.as_str())
                        .attr("alt", "Heute")
                        .build(),
                )
                .child(el("figcaption").child("Heute").build())
                .build();
            children.push(
                el("div")
                    .class("compare")
                    .child(fig_old)
                    .child(fig_new)
                    .build(),
            );
        }
        let view = fragment(children);
        st.view_region.set(|| view);
        Ok(())
    } else {
        if !is_view_current(st, seq) {
            return Ok(());
        }
        let strokes = match r.get("strokes") {
            Some(Value::Array(a)) => fmt_num(a.len() as f64),
            _ => "–".to_string(),
        };
        let view = el("dl")
            .class("kv")
            .child(el("dt").child("Striche").build())
            .child(el("dd").child(strokes).build())
            .build();
        st.view_region.set(|| view);
        Ok(())
    }
}

/// `selected.show()` beim Umschalten der Darstellung.
async fn show_selected(st: Rc<HistState>, sel: Selected) {
    let my = next_view_seq(&st);
    match sel {
        Selected::Snap { snap, s } => {
            if let Err(e) = show_snap_data(&st, &snap, &s, my).await {
                if !is_view_current(&st, my) {
                    return;
                }
                show_snap_error(&st, &s, e);
            }
        }
        Selected::Backup { b, r } => {
            if let Err(e) = show_backup_data(&st, &b, &r, my).await {
                if !is_view_current(&st, my) {
                    return;
                }
                show_backup_error(&st, &b, e);
            }
        }
    }
}

async fn restore_click(st: Rc<HistState>, ctl: DialogCtl) {
    let Some(selected) = st.selected.borrow().clone() else {
        return;
    };
    let dirty = st
        .ctx
        .current_ed()
        .filter(|ed| ed.id == st.d.id)
        .map(|ed| ed.is_dirty())
        .unwrap_or(false);
    if dirty
        && !confirm(
            "Ungespeicherte Änderungen",
            "Ungespeicherte Änderungen im Editor gehen dabei verloren.",
            "Verwerfen und wiederherstellen",
            true,
        )
        .await
    {
        return;
    }
    if !st.ctx.alive.get() {
        return;
    }
    match selected {
        Selected::Snap { s, .. } => {
            let path = format!(
                "spaces/{}/history/{}/{}/restore",
                enc(&st.ctx.space),
                enc(&st.d.id),
                enc(&ts_text(&s))
            );
            let res = api(
                &path,
                Opts {
                    method: Method::Post,
                    ..Default::default()
                },
            )
            .await;
            if res.is_err() || !st.ctx.alive.get() {
                return;
            }
            ctl.close(Some("true".to_string()));
            toast("Version wiederhergestellt", ToastKind::Ok);
        }
        Selected::Backup { b, r } => {
            ctl.close(Some("true".to_string()));
            let entry_path = r.s("path");
            let path = if entry_path.is_empty() {
                st.d.path.clone()
            } else {
                entry_path.clone()
            };
            let live_path = if st.d.path != entry_path {
                Some(st.d.path.clone())
            } else {
                None
            };
            let entries = vec![json!({
                "id": st.d.id.clone(),
                "path": path,
                "kind": st.kind.clone(),
                "status": "changed",
                "livePath": live_path,
            })];
            let args = RestoreArgs {
                backup: b.clone(),
                space: st.ctx.space.clone(),
                entries,
                all: false,
                added: vec![],
                online: st.ctx.online.borrow().clone(),
                space_title: None,
                counts: Default::default(),
            };
            let Some(res) = restore_dialog(args).await else {
                return;
            };
            if !st.ctx.alive.get() {
                return;
            }
            let msg = if res.b("restored") {
                "Stand aus der Sicherung wiederhergestellt"
            } else {
                "Nichts zu ändern – entsprach schon der Sicherung"
            };
            toast_opts(
                msg,
                ToastKind::Ok,
                ToastOpts {
                    href: Some(format!(
                        "#/backups/{}/{}",
                        enc(&res.s("safety")),
                        enc(&st.ctx.space)
                    )),
                    link_text: Some("Sicherheitskopie".to_string()),
                    ..Default::default()
                },
            );
        }
    }
    if let Some(ed) = st.ctx.current_ed() {
        if ed.id == st.d.id {
            *ed.saved.borrow_mut() = ed.text.get_untracked();
            ed.update_dirty_signal();
        }
    }
    crate::pages::vault::load::load_files(&st.ctx).await;
    if !st.ctx.alive.get() {
        return;
    }
    if st
        .ctx
        .current_doc()
        .map(|doc| doc.id == st.d.id)
        .unwrap_or(false)
    {
        crate::pages::vault::doc::open_doc(&st.ctx, st.d.id.clone(), true).await;
    }
}

/// `historyDialog(d, startMode = 'snapshots')` (app.js 3616-3755): Dialog
/// „Verlauf“/„Ältere Stände“ mit Quellen-Umschaltung (Snapshots/Sicherungen),
/// Ständeliste, Diff/Text-Vorschau und Wiederherstellen.
pub async fn history_dialog(ctx: &VaultCtx, d: DocRef, start_mode: &str) {
    let kind = d.kind.clone();
    let initial_mode = if kind == "blob" {
        "backups".to_string()
    } else if start_mode.is_empty() {
        "snapshots".to_string()
    } else {
        start_mode.to_string()
    };
    let st = Rc::new(HistState {
        ctx: ctx.clone(),
        d: d.clone(),
        kind: kind.clone(),
        dialog_alive: Cell::new(true),
        mode: RefCell::new(initial_mode.clone()),
        view_mode: RefCell::new("diff".to_string()),
        snaps: RefCell::new(None),
        backups: RefCell::new(None),
        selected: RefCell::new(None),
        live_text: RefCell::new(None),
        restore_disabled: signal(true),
        restore_ctl: RefCell::new(None),
        list_region: Region::new(),
        view_region: Region::new(),
        list_seq: Cell::new(0),
        view_seq: Cell::new(0),
        item_ids: RefCell::new(Vec::new()),
        seg_ids: RefCell::new(Vec::new()),
    });

    let snap_btn = Btn::new("Snapshots");
    let backup_btn = Btn::new("Sicherungen");
    st.seg_ids
        .borrow_mut()
        .push(("snapshots".to_string(), snap_btn.id.clone()));
    st.seg_ids
        .borrow_mut()
        .push(("backups".to_string(), backup_btn.id.clone()));

    let snap_opts = BtnOpts {
        small: true,
        attrs: vec![
            ("data-m".to_string(), "snapshots".to_string()),
            (
                "aria-pressed".to_string(),
                if initial_mode == "snapshots" {
                    "true".to_string()
                } else {
                    "false".to_string()
                },
            ),
        ],
        ..Default::default()
    };
    let snap_view = snap_btn.view_opts(Kind::Tonal, snap_opts, {
        let st_c = st.clone();
        move || {
            let same = st_c.mode.borrow().as_str() == "snapshots";
            if !same {
                *st_c.mode.borrow_mut() = "snapshots".to_string();
                start_fill(&st_c);
            }
        }
    });
    let backup_opts = BtnOpts {
        small: true,
        attrs: vec![
            ("data-m".to_string(), "backups".to_string()),
            (
                "aria-pressed".to_string(),
                if initial_mode == "backups" {
                    "true".to_string()
                } else {
                    "false".to_string()
                },
            ),
        ],
        ..Default::default()
    };
    let backup_view = backup_btn.view_opts(Kind::Tonal, backup_opts, {
        let st_c = st.clone();
        move || {
            let same = st_c.mode.borrow().as_str() == "backups";
            if !same {
                *st_c.mode.borrow_mut() = "backups".to_string();
                start_fill(&st_c);
            }
        }
    });
    let mut seg_b = el("div")
        .class("seg")
        .attr("role", "group")
        .attr("aria-label", "Quelle")
        .child(snap_view)
        .child(backup_view);
    if kind == "blob" {
        seg_b = seg_b.attr("hidden", "");
    }
    let seg = seg_b.build();

    let list_el = el("div")
        .class("list")
        .attr("role", "listbox")
        .attr("aria-label", "Stände")
        .child(st.list_region.view())
        .build();
    let view_el = el("div")
        .class("view")
        .child(st.view_region.view())
        .build();
    let body = fragment(vec![
        seg,
        el("div")
            .class("history")
            .child(list_el)
            .child(view_el)
            .build(),
    ]);

    let restore_btn = DialogButton::new("Wiederherstellen", None, Kind::Filled)
        .disabled(st.restore_disabled.clone())
        .busy_label("Stelle wieder her …")
        .on_click({
            let st_c = st.clone();
            move |ctl: DialogCtl| {
                let st_click = st_c.clone();
                let st_after = st_c.clone();
                Box::pin(async move {
                    restore_click(st_click, ctl).await;
                    schedule_restore_refresh(&st_after);
                })
            }
        });

    let title = format!(
        "{}: {}",
        if kind == "blob" {
            "Ältere Stände"
        } else {
            "Verlauf"
        },
        basename(&d.path)
    );
    let spec = DialogSpec {
        title,
        body,
        buttons: vec![
            DialogButton::new("Schließen", Some("false"), Kind::Tonal),
            restore_btn,
        ],
        wide: true,
        cancel_value: Some("false".to_string()),
        lock: None,
        described_by: None,
        on_open: Some(Box::new({
            let st_o = st.clone();
            move |ctl: DialogCtl| {
                *st_o.restore_ctl.borrow_mut() = Some(ctl);
                start_fill(&st_o);
            }
        })),
    };

    let _ = open_dialog(spec).await;
    st.dialog_alive.set(false);
}
