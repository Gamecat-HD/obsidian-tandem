//! Upload-Dialog für Dateien (app.js 3758-3830: `uploadDialog`; der
//! XHR-Upload `xhrUpload` 4080-4104 liegt in `core::http::upload`).
//! Auftrag: P-vault-upload.

use crate::core::dom;
use crate::core::events::{files as ev_files, Ev, On};
use crate::core::fmt::{fmt_bytes, fmt_num, plural};
use crate::core::http::{enc, upload_abortable, Method, UploadAbort};
use crate::core::region::Region;
use crate::core::task::{spawn, BoxFut};
use crate::pages::vault::ctx::VaultCtx;
use crate::pages::vault::load::load_files;
use crate::pages::vault::util::validate_path;
use crate::ui::btn::{Btn, Kind};
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::toast::{toast, ToastKind};
use lumen::{el, fragment, signal, Signal, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{File, HtmlInputElement};

/// Selektoren der beiden Fußknöpfe (Material-Klassen aus `ui::btn`).
const GO_SELECTOR: &str = ".dlg-foot button.md-btn-filled";
const CANCEL_SELECTOR: &str = ".dlg-foot button.md-btn-tonal";

/// Zustand einer Listenzeile; bleibt über Fortschritts-/Statusänderungen
/// hinweg bestehen, solange die Zeile im Listenbereich lebt.
#[derive(Clone)]
struct RowSigs {
    status: Signal<String>,
    class: Signal<String>,
    progress: Signal<String>,
    hidden: Signal<bool>,
}

/// Zielordner bereinigen wie JS `value.trim().replace(/^\/+|\/+$/g, '')`.
fn clean_dir(raw: &str) -> String {
    raw.trim().trim_matches('/').to_string()
}

/// Zielpfad aus bereinigtem Ordner und Dateiname (`target(f)` im JS).
fn target_of(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn foot_el(ctl: &DialogCtl, selector: &str) -> Option<web_sys::Element> {
    let dlg = ctl.element()?;
    dlg.query_selector(selector).ok().flatten()
}

/// `DialogButton.label` ist statisch; Beschriftung daher am DOM nachziehen.
fn set_go_label(ctl: &DialogCtl, label: &str) {
    if let Some(btn) = foot_el(ctl, GO_SELECTOR) {
        btn.set_text_content(Some(label));
    }
}

/// „Abbrechen“ nach Abschluss ausblenden (JS `cancelBtn.hidden = true`).
fn set_cancel_hidden(ctl: &DialogCtl) {
    if let Some(btn) = foot_el(ctl, CANCEL_SELECTOR) {
        let _ = btn.set_attribute("hidden", "");
    }
}

fn focus_go(ctl: &DialogCtl) {
    if let Some(btn) = foot_el(ctl, GO_SELECTOR) {
        if let Some(id) = btn.get_attribute("id") {
            let _ = dom::focus(&id);
        }
    }
}

/// `uploadDialog(folder, preset)` (app.js 3758-3830): öffnet den Dialog
/// „Dateien hochladen“ (Zielordner, Dateiauswahl, Dropzone, Fortschritt,
/// ersetzte Dateien markieren, Abbrechen/Fertig, Fortschritts-XHR) und lädt
/// die Dateien anschließend in den Vault. Synchroner Einstieg, spawnt
/// `open_dialog(..)`.
pub fn upload_dialog(ctx: &VaultCtx, folder: String, preset: Option<Vec<File>>) {
    let ctx = ctx.clone();
    let files: Rc<RefCell<Vec<File>>> = Rc::new(RefCell::new(preset.unwrap_or_default()));
    let running = Rc::new(Cell::new(false));
    let finished = Rc::new(Cell::new(false));
    let ctl_slot: Rc<RefCell<Option<DialogCtl>>> = Rc::new(RefCell::new(None));

    let folder_sig = signal(folder);
    let folder_disabled = signal(false);
    let err_sig = signal(String::new());
    let drop_class = signal("dropzone".to_string());
    let go_disabled = signal(files.borrow().is_empty());
    // Wie JS `xhr`: Handle des gerade laufenden Uploads.
    let abort_slot: Rc<RefCell<Option<UploadAbort>>> = Rc::new(RefCell::new(None));
    let list_region = Region::new();
    let rows: Rc<RefCell<Vec<RowSigs>>> = Rc::new(RefCell::new(Vec::new()));

    // `paintList`: Zeilen neu aufbauen und Hochladen-Knopf nachführen.
    let paint_list: Rc<dyn Fn()> = {
        let ctx_p = ctx.clone();
        let files_p = files.clone();
        let folder_p = folder_sig.clone();
        let rows_p = rows.clone();
        let list_p = list_region.clone();
        let go_dis_p = go_disabled.clone();
        let ctl_p = ctl_slot.clone();
        Rc::new(move || {
            let current = files_p.borrow().clone();
            let dir = clean_dir(&folder_p.get_untracked());
            let mut new_rows = Vec::with_capacity(current.len());
            let mut views: Vec<View> = Vec::with_capacity(current.len());
            for f in &current {
                let p = target_of(&dir, &f.name());
                let exists = ctx_p.entry_by_path(&p).is_some();
                let size = f.size();
                let status_text = if exists {
                    format!("{} · ersetzt vorhandene Datei", fmt_bytes(size))
                } else {
                    fmt_bytes(size)
                };
                let row = RowSigs {
                    status: signal(status_text),
                    class: signal(if exists { "st warn" } else { "st" }.to_string()),
                    progress: signal("0".to_string()),
                    hidden: signal(true),
                };
                views.push(
                    el("div")
                        .class("u")
                        .child(el("span").class("n").child(p).build())
                        .child(
                            el("span")
                                .bound_attr("class", row.class.clone())
                                .child(row.status.clone())
                                .build(),
                        )
                        .child(
                            el("progress")
                                .attr("max", "1")
                                .bound_attr("value", row.progress.clone())
                                .bound_bool_attr("hidden", row.hidden.clone())
                                .build(),
                        )
                        .build(),
                );
                new_rows.push(row);
            }
            let n = current.len();
            *rows_p.borrow_mut() = new_rows;
            list_p.set(|| fragment(views));
            go_dis_p.set(n == 0);
            let label = if n == 0 {
                "Hochladen".to_string()
            } else {
                format!("{} hochladen", plural(n as f64, "Datei", "Dateien"))
            };
            if let Some(ctl) = ctl_p.borrow().clone() {
                set_go_label(&ctl, &label);
            }
        })
    };

    let pick_btn = Btn::new("Dateien auswählen …");
    let pick_view = pick_btn.view(Kind::Tonal, || {
        if let Some(el) = dom::by_id("up-files") {
            if let Ok(input) = el.dyn_into::<HtmlInputElement>() {
                input.click();
            }
        }
    });

    let file_input = el("input")
        .class("sr")
        .attr("id", "up-files")
        .attr("type", "file")
        .attr("multiple", "")
        .on(Ev::Change, {
            let files_c = files.clone();
            let err_c = err_sig.clone();
            let paint = paint_list.clone();
            move |ev| {
                *files_c.borrow_mut() = ev_files(ev);
                err_c.set(String::new());
                paint();
            }
        })
        .build();

    let folder_input = el("input")
        .class("input")
        .class("mono")
        .attr("id", "up-folder")
        .attr("type", "text")
        .attr("placeholder", "(oberste Ebene)")
        .attr("autocomplete", "off")
        .attr("spellcheck", "false")
        .bound_attr("value", folder_sig.clone())
        .bound_bool_attr("disabled", folder_disabled.clone())
        .oninput({
            let folder_c = folder_sig.clone();
            let paint = paint_list.clone();
            move |v: String| {
                folder_c.set(v);
                paint();
            }
        })
        .build();

    let drop_view = el("div")
        .bound_attr("class", drop_class.clone())
        .child(pick_view)
        .child(
            el("span")
                .class("dim")
                .class("small")
                .child("oder hierher ziehen · je max. 100 MiB")
                .build(),
        )
        .on(Ev::DragOver, {
            let cls = drop_class.clone();
            move |ev| {
                ev.prevent_default();
                cls.set("dropzone over".to_string());
            }
        })
        .on(Ev::DragLeave, {
            let cls = drop_class.clone();
            move |_ev| {
                cls.set("dropzone".to_string());
            }
        })
        .on(Ev::Drop, {
            let cls = drop_class.clone();
            let files_c = files.clone();
            let running_c = running.clone();
            let finished_c = finished.clone();
            let paint = paint_list.clone();
            move |ev| {
                ev.prevent_default();
                cls.set("dropzone".to_string());
                if running_c.get() || finished_c.get() {
                    return;
                }
                *files_c.borrow_mut() = ev_files(ev);
                paint();
            }
        })
        .build();

    let err_el = el("div")
        .class("form-error")
        .attr("role", "alert")
        .child(err_sig.clone())
        .build();
    let list_el = el("div")
        .class("upload-list")
        .attr("aria-live", "polite")
        .child(list_region.view())
        .build();

    let body = fragment(vec![
        el("div")
            .class("field")
            .child(el("label").attr("for", "up-folder").child("Zielordner").build())
            .child(folder_input)
            .build(),
        el("div")
            .class("field")
            .child(el("label").attr("for", "up-files").child("Dateien").build())
            .child(file_input)
            .child(drop_view)
            .build(),
        err_el,
        list_el,
    ]);

    let cancel_click = {
        let running_c = running.clone();
        let finished_c = finished.clone();
        let abort_c = abort_slot.clone();
        move |ctl: DialogCtl| -> BoxFut<()> {
            let running_a = running_c.clone();
            let finished_a = finished_c.clone();
            let abort_a = abort_c.clone();
            Box::pin(async move {
                // JS: `if (running && xhr) xhr.abort(); else close(finished);`
                if running_a.get() {
                    if let Some(ab) = abort_a.borrow().clone() {
                        ab.abort();
                        return;
                    }
                }
                let v = if finished_a.get() { "true" } else { "false" };
                ctl.close(Some(v.to_string()));
            })
        }
    };

    let go_click = {
        let ctx_c = ctx.clone();
        let files_c = files.clone();
        let folder_c = folder_sig.clone();
        let running_c = running.clone();
        let finished_c = finished.clone();
        let rows_c = rows.clone();
        let err_c = err_sig.clone();
        let folder_dis_c = folder_disabled.clone();
        let pick_btn_c = pick_btn.clone();
        let abort_c = abort_slot.clone();
        move |ctl: DialogCtl| -> BoxFut<()> {
            let ctx_a = ctx_c.clone();
            let files_a = files_c.clone();
            let folder_a = folder_c.clone();
            let running_a = running_c.clone();
            let finished_a = finished_c.clone();
            let rows_a = rows_c.clone();
            let err_a = err_c.clone();
            let folder_dis_a = folder_dis_c.clone();
            let pick_btn_a = pick_btn_c.clone();
            let abort_a = abort_c.clone();
            Box::pin(async move {
                if finished_a.get() {
                    ctl.close(Some("true".to_string()));
                    return;
                }
                if files_a.borrow().is_empty() {
                    err_a.set("Keine Dateien ausgewählt.".to_string());
                    return;
                }
                let dir = clean_dir(&folder_a.get_untracked());
                if !dir.is_empty() {
                    if let Some(p) = validate_path(&dir) {
                        err_a.set(p);
                        return;
                    }
                }
                err_a.set(String::new());
                running_a.set(true);
                folder_dis_a.set(true);
                pick_btn_a.set_disabled(true);

                let snapshot: Vec<File> = files_a.borrow().clone();
                let rows_snap: Vec<RowSigs> = rows_a.borrow().clone();
                let total = snapshot.len();
                let mut ok_count = 0usize;
                let mut aborted = false;
                for (i, f) in snapshot.iter().enumerate() {
                    if aborted {
                        break;
                    }
                    let path = target_of(&dir, &f.name());
                    let row = rows_snap.get(i).cloned();
                    if let Some(r) = &row {
                        r.hidden.set(false);
                        r.progress.set("0".to_string());
                    }
                    let ft = f.type_();
                    let ctype = if ft.is_empty() {
                        "application/octet-stream".to_string()
                    } else {
                        ft
                    };
                    let up_path = format!(
                        "spaces/{}/upload?path={}",
                        enc(&ctx_a.space),
                        enc(&path)
                    );
                    let prog_sig = row.as_ref().map(|r| r.progress.clone());
                    let on_prog = move |geladen: f64, gesamt: f64| {
                        if gesamt > 0.0 {
                            if let Some(sig) = &prog_sig {
                                sig.set(format!("{}", geladen / gesamt));
                            }
                        }
                    };
                    let abort = UploadAbort::new();
                    *abort_a.borrow_mut() = Some(abort.clone());
                    let res = upload_abortable(
                        &up_path,
                        Method::Post,
                        JsValue::from((*f).clone()),
                        &ctype,
                        on_prog,
                        abort,
                    )
                    .await;
                    *abort_a.borrow_mut() = None;
                    match res {
                        Ok(_) => {
                            if let Some(r) = &row {
                                r.progress.set("1".to_string());
                                r.status.set("fertig".to_string());
                                r.class.set("st ok".to_string());
                            }
                            ok_count += 1;
                        }
                        Err(ex) => {
                            if let Some(r) = &row {
                                r.status.set(ex.message.clone());
                                r.class.set("st err".to_string());
                            }
                            if ex.data.get("error").and_then(|v| v.as_str()) == Some("Abgebrochen") {
                                aborted = true;
                            }
                        }
                    }
                }
                running_a.set(false);
                finished_a.set(true);
                set_cancel_hidden(&ctl);
                set_go_label(&ctl, "Fertig");
                let msg = format!(
                    "{} von {} hochgeladen",
                    fmt_num(ok_count as f64),
                    plural(total as f64, "Datei", "Dateien")
                );
                let kind = if ok_count == total {
                    ToastKind::Ok
                } else {
                    ToastKind::Error
                };
                toast(&msg, kind);
                if !dir.is_empty() {
                    ctx_a.expanded.borrow_mut().insert(dir.clone());
                }
                let _ = load_files(&ctx_a).await;
                focus_go(&ctl);
            })
        }
    };

    let buttons = vec![
        DialogButton::new("Abbrechen", Some("false"), Kind::Tonal).on_click(cancel_click),
        DialogButton::new("Hochladen", None, Kind::Filled)
            .disabled(go_disabled.clone())
            .on_click(go_click),
    ];

    let running_lock = running.clone();
    let mut spec = DialogSpec::new("Dateien hochladen", body, buttons);
    spec.lock = Some(Rc::new(move || running_lock.get()));
    spec.cancel_value = Some("false".to_string());
    spec.on_open = Some(Box::new({
        let ctl_o = ctl_slot.clone();
        let paint = paint_list.clone();
        let files_o = files.clone();
        let pick_id = pick_btn.id.clone();
        move |ctl: DialogCtl| {
            *ctl_o.borrow_mut() = Some(ctl.clone());
            paint();
            if files_o.borrow().is_empty() {
                let _ = dom::focus(&pick_id);
            } else {
                focus_go(&ctl);
            }
        }
    }));

    spawn(async move {
        let _ = open_dialog(spec).await;
    });
}
