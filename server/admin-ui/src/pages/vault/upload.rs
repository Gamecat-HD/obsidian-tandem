//! Upload-Dialog für Dateien (app.js 3758-3830: `uploadDialog`; der
//! XHR-Upload `xhrUpload` 4080-4104 liegt in `core::http::upload`).
//! Auftrag: P-vault-upload.

use crate::core::dom;
use crate::core::events::files as ev_files;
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
use lumivy::{el, fragment, signal, view, Event, Signal, View};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{File, HtmlInputElement};

/// Selektoren des Fußknopfs (Material-Klassen aus `ui::btn`).
const GO_SELECTOR: &str = ".dlg-foot button.md-btn-filled";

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

/// Beschriftung des Hochladen-Knopfs je Dateianzahl.
fn upload_label(n: usize) -> String {
    if n == 0 {
        "Hochladen".to_string()
    } else {
        format!("{} hochladen", plural(n as f64, "Datei", "Dateien"))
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

    let folder_sig = signal(folder);
    let folder_disabled = signal(false);
    let err_sig = signal(String::new());
    let drop_over = signal(false);
    let go_disabled = signal(files.borrow().is_empty());
    let go_label = signal(upload_label(files.borrow().len()));
    let cancel_hidden = signal(false);
    // Wie JS `xhr`: Handle des gerade laufenden Uploads.
    let abort_slot: Rc<RefCell<Option<UploadAbort>>> = Rc::new(RefCell::new(None));
    let list_region = Region::new();
    let rows: Rc<RefCell<Vec<RowSigs>>> = Rc::new(RefCell::new(Vec::new()));

    // `paintList`: Zeilen neu aufbauen und Hochladen-Knopf nachführen.
    let paint_list: Rc<dyn Fn()> = {
        let ctx_p = ctx.clone();
        let files_p = files.clone();
        let rows_p = rows.clone();
        let list_p = list_region.clone();
        Rc::new(move || {
            let current = files_p.borrow().clone();
            let dir = clean_dir(&folder_sig.get_untracked());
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
                views.push(view! {
                    <div class="u">
                        <span class="n">{p}</span>
                        <span class={row.class}>{row.status}</span>
                        <progress max="1" value={row.progress} hidden={row.hidden}></progress>
                    </div>
                });
                new_rows.push(row);
            }
            let n = current.len();
            *rows_p.borrow_mut() = new_rows;
            list_p.set(|| fragment(views));
            go_disabled.set(n == 0);
            go_label.set(upload_label(n));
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
        .on("change", {
            let files_c = files.clone();
            let paint = paint_list.clone();
            move |ev: &Event| {
                if let Some(raw) = ev.raw().and_then(|r| r.downcast_ref::<web_sys::Event>()) {
                    *files_c.borrow_mut() = ev_files(raw);
                }
                err_sig.set(String::new());
                paint();
            }
        })
        .build();

    let paint_input = paint_list.clone();
    let folder_input = view! {
        <input
            class="input mono"
            id="up-folder"
            type="text"
            placeholder="(oberste Ebene)"
            autocomplete="off"
            spellcheck="false"
            bind:value={folder_sig}
            disabled={folder_disabled}
            on:input={move |_| paint_input()}
        />
    };

    let drop_view = {
        let files_drop = files.clone();
        let running_drop = running.clone();
        let finished_drop = finished.clone();
        let paint_drop = paint_list.clone();
        view! {
            <div
                class="dropzone"
                class:over={drop_over}
                on:dragover={move |ev: &Event| {
                    ev.prevent_default();
                    drop_over.set(true);
                }}
                on:dragleave={move |_ev: &Event| {
                    drop_over.set(false);
                }}
                on:drop={move |ev: &Event| {
                    ev.prevent_default();
                    drop_over.set(false);
                    if running_drop.get() || finished_drop.get() {
                        return;
                    }
                    if let Some(raw) = ev.raw().and_then(|r| r.downcast_ref::<web_sys::Event>()) {
                        *files_drop.borrow_mut() = ev_files(raw);
                    }
                    paint_drop();
                }}
            >
                {pick_view}
                <span class="dim small">"oder hierher ziehen · je max. 100 MiB"</span>
            </div>
        }
    };

    let err_el = view! {
        <div class="form-error" role="alert">{err_sig}</div>
    };
    let list_el = view! {
        <div class="upload-list" aria-live="polite">{list_region.view()}</div>
    };

    let body = fragment(vec![
        view! {
            <div class="field">
                <label for="up-folder">"Zielordner"</label>
                {folder_input}
            </div>
        },
        view! {
            <div class="field">
                <label for="up-files">"Dateien"</label>
                {file_input}
                {drop_view}
            </div>
        },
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
        let running_c = running.clone();
        let finished_c = finished.clone();
        let rows_c = rows.clone();
        let pick_btn_c = pick_btn.clone();
        let abort_c = abort_slot.clone();
        move |ctl: DialogCtl| -> BoxFut<()> {
            let ctx_a = ctx_c.clone();
            let files_a = files_c.clone();
            let running_a = running_c.clone();
            let finished_a = finished_c.clone();
            let rows_a = rows_c.clone();
            let pick_btn_a = pick_btn_c.clone();
            let abort_a = abort_c.clone();
            Box::pin(async move {
                if finished_a.get() {
                    ctl.close(Some("true".to_string()));
                    return;
                }
                if files_a.borrow().is_empty() {
                    err_sig.set("Keine Dateien ausgewählt.".to_string());
                    return;
                }
                let dir = clean_dir(&folder_sig.get_untracked());
                if !dir.is_empty() {
                    if let Some(p) = validate_path(&dir) {
                        err_sig.set(p);
                        return;
                    }
                }
                err_sig.set(String::new());
                running_a.set(true);
                folder_disabled.set(true);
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
                    let prog_sig = row.as_ref().map(|r| r.progress);
                    let on_prog = move |geladen: f64, gesamt: f64| {
                        if gesamt > 0.0 {
                            if let Some(sig) = prog_sig {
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
                cancel_hidden.set(true);
                go_label.set("Fertig".to_string());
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
        DialogButton::new("Abbrechen", Some("false"), Kind::Tonal)
            .hidden(cancel_hidden)
            .on_click(cancel_click),
        DialogButton::new("Hochladen", None, Kind::Filled)
            .label_sig(go_label)
            .disabled(go_disabled)
            .on_click(go_click),
    ];

    let running_lock = running.clone();
    let mut spec = DialogSpec::new("Dateien hochladen", body, buttons);
    spec.lock = Some(Rc::new(move || running_lock.get()));
    spec.cancel_value = Some("false".to_string());
    spec.on_open = Some(Box::new({
        let paint = paint_list.clone();
        let files_o = files.clone();
        let pick_id = pick_btn.id.clone();
        move |ctl: DialogCtl| {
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
