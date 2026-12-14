//! Markdown-Editor, Vorschau-Umschaltung, Speichern und Zeilensprung
//! (app.js 3265-3437: `renderEditor` inkl. `setMode`, `save`, `adoptText`,
//! `resolveLinkTarget`, globaler Tastenkürzel-Handler; `jumpToLine`).
//! Auftrag: P-vault-editor.

use crate::core::dom;
use crate::core::events::{self, Ev, On};
use crate::core::fmt::fmt_time;
use crate::core::http::{api, enc, ApiError, Method, Opts};
use crate::core::json::J;
use crate::core::prefs::{read_pref, write_pref};
use crate::core::region::Region;
use crate::core::task::{spawn, BoxFut};
use crate::core::util::{basename, dirname, strip_ext};
use crate::pages::vault::conflict;
use crate::pages::vault::ctx::{EditorState, VaultCtx, EDITOR_TA_ID};
use crate::pages::vault::{doc, load, util};
use crate::shared::markdown::{render_markdown, MdOpts};
use crate::state;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::dialog::confirm;
use crate::ui::menu::MenuItem;
use crate::ui::toast::{toast, ToastKind};
use lumen::{el, fragment, signal, View};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::{Rc, Weak};
use wasm_bindgen::JsCast;
use web_sys::HtmlTextAreaElement;

/// Textarea-Element aus dem DOM (nie Panik bei fehlendem Knoten).
fn ta_el() -> Option<HtmlTextAreaElement> {
    dom::by_id(EDITOR_TA_ID).and_then(|e| e.dyn_into::<HtmlTextAreaElement>().ok())
}

/// `ta.value`; ohne DOM (z. B. während eines Umbaus) der Signalstand.
fn ta_value(ed: &EditorState) -> String {
    match ta_el() {
        Some(ta) => ta.value(),
        None => ed.text.get_untracked(),
    }
}

/// UTF-16-Einheiten wie JS-Strings (Auswahl-/Cursorpositionen der Textarea).
fn utf16_units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Lebt die Vault-Ansicht noch und ist `ed` noch der aktive Editor?
fn is_current(ctx: &VaultCtx, ed: &Rc<EditorState>) -> bool {
    ctx.alive.get()
        && ctx
            .current_ed()
            .map(|cur| Rc::ptr_eq(&cur, ed))
            .unwrap_or(false)
}

/// `resolveLinkTarget(target)` (app.js 3397-3406).
fn resolve_target(ctx: &VaultCtx, doc_path: &str, target: &str) -> Option<Value> {
    let t = target.strip_prefix("./").unwrap_or(target);
    let t = t.strip_prefix('/').unwrap_or(t);
    let files = ctx.live_files();
    let mut cands = vec![t.to_string(), format!("{t}.md")];
    let base = dirname(doc_path);
    if !base.is_empty() {
        cands.push(format!("{base}/{t}"));
        cands.push(format!("{base}/{t}.md"));
    }
    for c in &cands {
        if let Some(f) = files.iter().find(|x| x.s("path") == *c) {
            return Some(f.clone());
        }
    }
    let lower = t.to_lowercase();
    files.into_iter().find(|x| {
        let path = x.s("path");
        let b = basename(&path).to_lowercase();
        b == lower || strip_ext(&b) == lower || strip_ext(&path).to_lowercase() == lower
    })
}

/// `renderEditor(d, plainText)` (app.js 3266-3421): setzt den Inhalt von
/// `ctx.file_pane` (Kopf: ungespeichert, Bearbeiten/Vorschau, Speichern,
/// Menü; Textarea, Live-Hinweis, Vorschaubereich) und verdrahtet
/// Dirty-Zustand, Strg+S/E, Tab-Einrückung, Linkauflösung und Initialmodus
/// (`vault.mode`, Touch -> Vorschau).
pub fn render_editor(ctx: &VaultCtx, d: Value, plain_text: bool) {
    let mono = read_pref("vault.mono").as_deref() == Some("1");
    let Some(doc_ref) = ctx.current_doc() else {
        return;
    };
    let doc_path = doc_ref.path.clone();
    let text = match d.get("text") {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    let version = d.get("version").cloned().unwrap_or(Value::Null);
    let ed = EditorState::new(doc_ref.id.clone(), text, version, plain_text);
    ed.mono.set(mono);
    *ctx.ed.borrow_mut() = Some(ed.clone());
    let weak: Weak<EditorState> = Rc::downgrade(&ed);

    // --- Knöpfe und Signale
    let save_btn = Btn::new("Gespeichert");
    let edit_btn = Btn::new("Bearbeiten");
    let prev_btn = Btn::new("Vorschau");
    let reload_btn = Btn::new("Neu laden");

    let ta_hidden = signal(false);
    let preview_hidden = signal(true);
    let unsaved_hidden = signal(true);
    let loaded_text = signal(fmt_time(ed.loaded_at.get()));
    let preview_region = Region::new();
    let preview_id = dom::uid("vault-preview");

    // --- Linkauflösung für die Vorschau (Pfad live aus ctx.doc, z. B. nach Umbenennen)
    let ctx_resolve = ctx.clone();
    let resolve_cb: Rc<dyn Fn(&str) -> Option<Value>> = Rc::new(move |target: &str| {
        let current_path = ctx_resolve
            .current_doc()
            .map(|d| d.path)
            .unwrap_or_default();
        resolve_target(&ctx_resolve, &current_path, target)
    });

    // --- setMode(mode, init)
    let set_mode_rc: Rc<dyn Fn(String, bool)> = {
        let weak = weak.clone();
        let edit_id = edit_btn.id.clone();
        let prev_id = prev_btn.id.clone();
        let preview_id = preview_id.clone();
        let preview_region = preview_region.clone();
        let ta_hidden = ta_hidden.clone();
        let preview_hidden = preview_hidden.clone();
        let resolve_cb = resolve_cb.clone();
        let space = ctx.space.clone();
        Rc::new(move |mode: String, init: bool| {
            let Some(ed_m) = weak.upgrade() else {
                return;
            };
            ed_m.mode.set(mode.clone());
            if !init {
                write_pref("vault.mode", &mode);
            }
            if let Some(b) = dom::by_id(&edit_id) {
                let _ = b.set_attribute(
                    "aria-pressed",
                    if mode == "edit" { "true" } else { "false" },
                );
            }
            if let Some(b) = dom::by_id(&prev_id) {
                let _ = b.set_attribute(
                    "aria-pressed",
                    if mode == "preview" { "true" } else { "false" },
                );
            }
            ta_hidden.set(mode != "edit");
            preview_hidden.set(mode != "preview");
            if mode == "preview" {
                let text_now = ta_value(&ed_m);
                let resolve = resolve_cb.clone();
                let space = space.clone();
                preview_region.set(move || {
                    if plain_text {
                        el("div")
                            .class("md-inner")
                            .child(el("pre").class("plain").child(text_now).build())
                            .build()
                    } else {
                        let sp_raw = space.clone();
                        let sp_href = space.clone();
                        let opts = MdOpts {
                            resolve: Some(resolve),
                            raw: Some(Rc::new(move |id: &str| util::raw_url(&sp_raw, id, false))),
                            href: Some(Rc::new(move |f: &Value| {
                                format!("#/vault/{}/{}", enc(&sp_href), enc(&f.s("id")))
                            })),
                        };
                        let view = render_markdown(&text_now, &opts);
                        el("div")
                            .class("md-inner")
                            .child(view)
                            .build()
                    }
                });
                if !init {
                    if let Some(p) = dom::by_id(&preview_id) {
                        dom::focus_el(&p, true);
                    }
                }
            } else if !init {
                if let Some(t) = dom::by_id(EDITOR_TA_ID) {
                    dom::focus_el(&t, false);
                }
            }
        })
    };
    *ed.set_mode.borrow_mut() = Some(set_mode_rc.clone());

    // --- updateDirty
    let update_dirty: Rc<dyn Fn()> = {
        let weak = weak.clone();
        let save_btn = save_btn.clone();
        let unsaved_hidden = unsaved_hidden.clone();
        let ctx_u = ctx.clone();
        Rc::new(move || {
            if !ctx_u.alive.get() {
                return;
            }
            let Some(ed_u) = weak.upgrade() else {
                return;
            };
            if !is_current(&ctx_u, &ed_u) {
                return;
            }
            let dirty = ed_u.is_dirty();
            ed_u.update_dirty_signal();
            unsaved_hidden.set(!dirty);
            let saving = ed_u.saving.get();
            save_btn.set_label(if saving {
                "Speichere …"
            } else if dirty {
                "Speichern"
            } else {
                "Gespeichert"
            });
            if let Some(b) = dom::by_id(&save_btn.id) {
                let _ = b.set_attribute(
                    "class",
                    if dirty {
                        "md-btn md-btn-filled btn-sm"
                    } else {
                        "md-btn md-btn-tonal btn-sm"
                    },
                );
                let _ = b.set_attribute("aria-disabled", if dirty { "false" } else { "true" });
                let _ = b.set_title(if dirty {
                    "Speichern (Strg+S)"
                } else {
                    "Keine ungespeicherten Änderungen"
                });
            }
            load::update_title(&ctx_u);
        })
    };

    // --- adoptText(next)
    let adopt_text: Rc<dyn Fn(String)> = {
        let weak = weak.clone();
        let set_mode = set_mode_rc.clone();
        let update_dirty = update_dirty.clone();
        let ctx_a = ctx.clone();
        Rc::new(move |next: String| {
            let Some(ed_a) = weak.upgrade() else {
                return;
            };
            if !is_current(&ctx_a, &ed_a) {
                return;
            }
            let Some(ta) = ta_el() else {
                *ed_a.saved.borrow_mut() = next.clone();
                ed_a.text.set(next);
                if ed_a.mode.get_untracked() == "preview" {
                    set_mode("preview".to_string(), true);
                }
                update_dirty();
                return;
            };
            let old = ta.value();
            let s = ta.selection_start().ok().flatten().unwrap_or(0) as usize;
            let en = ta.selection_end().ok().flatten().unwrap_or(0) as usize;
            let top = ta.scroll_top();
            let old_u = utf16_units(&old);
            let new_u = utf16_units(&next);
            let mut pre = 0usize;
            let min_len = old_u.len().min(new_u.len());
            while pre < min_len && old_u[pre] == new_u[pre] {
                pre += 1;
            }
            let shift = new_u.len() as i64 - old_u.len() as i64;
            ta.set_value(&next);
            ed_a.text.set(next.clone());
            *ed_a.saved.borrow_mut() = next;
            let fix = |p: usize| -> u32 {
                let pos = if p <= pre {
                    p as i64
                } else {
                    (pre as i64).max(p as i64 + shift)
                };
                if pos > 0 {
                    pos as u32
                } else {
                    0
                }
            };
            let _ = ta.set_selection_range(fix(s), fix(en));
            ta.set_scroll_top(top);
            if ed_a.mode.get_untracked() == "preview" {
                set_mode("preview".to_string(), true);
            }
            update_dirty();
        })
    };

    // --- save() → BoxFut<bool>
    let save_rc: Rc<dyn Fn() -> BoxFut<bool>> = {
        let weak = weak.clone();
        let ctx_s = ctx.clone();
        let update_dirty = update_dirty.clone();
        let adopt_text = adopt_text.clone();
        let loaded_text = loaded_text.clone();
        Rc::new(move || {
            let weak = weak.clone();
            let ctx_s = ctx_s.clone();
            let update_dirty = update_dirty.clone();
            let adopt_text = adopt_text.clone();
            let loaded_text = loaded_text.clone();
            Box::pin(async move {
                let Some(ed_s) = weak.upgrade() else {
                    return false;
                };
                if !is_current(&ctx_s, &ed_s) {
                    return false;
                }
                if ed_s.saving.get() {
                    return false;
                }
                let text = ta_value(&ed_s);
                if ed_s.text.get_untracked() != text {
                    ed_s.text.set(text.clone());
                    ed_s.update_dirty_signal();
                }
                let saved_now = ed_s.saved.borrow().clone();
                if text == saved_now {
                    return true;
                }
                ed_s.saving.set(true);
                ed_s.read_only.set(true);
                update_dirty();
                let version_now = ed_s.version.borrow().clone();
                let path = format!("spaces/{}/docs/{}", enc(&ctx_s.space), enc(&ed_s.id));
                let result: Result<Value, ApiError> = api(
                    &path,
                    Opts {
                        method: Method::Put,
                        body: Some(json!({
                            "text": text,
                            "version": version_now,
                            "base": saved_now,
                        })),
                        expect: vec![409],
                        ..Opts::default()
                    },
                )
                .await;
                if !is_current(&ctx_s, &ed_s) {
                    return false;
                }
                let out = match result {
                    Ok(r) => {
                        if let Some(v) = r.get("version") {
                            *ed_s.version.borrow_mut() = v.clone();
                        }
                        let merged_text = if r.b("merged") {
                            r.get("text")
                                .and_then(|v| v.as_str())
                                .map(str::to_string)
                        } else {
                            None
                        };
                        if let Some(next) = merged_text {
                            adopt_text(next);
                            toast(
                                "Gespeichert – mit Änderungen von anderen Geräten zusammengeführt",
                                ToastKind::Ok,
                            );
                        } else {
                            *ed_s.saved.borrow_mut() = text;
                            toast("Gespeichert", ToastKind::Ok);
                        }
                        let now = dom::now_ms();
                        ed_s.loaded_at.set(now);
                        loaded_text.set(fmt_time(now));
                        true
                    }
                    Err(ex) => {
                        if ex.status == 409 {
                            let out = conflict::conflict_dialog(
                                &ctx_s,
                                ed_s.clone(),
                                text,
                                ex.data.clone(),
                                adopt_text.clone(),
                            )
                            .await;
                            if !is_current(&ctx_s, &ed_s) {
                                return false;
                            }
                            out
                        } else {
                            false
                        }
                    }
                };
                if !is_current(&ctx_s, &ed_s) {
                    return false;
                }
                ed_s.saving.set(false);
                ed_s.read_only.set(false);
                update_dirty();
                out
            })
        })
    };
    *ed.save.borrow_mut() = Some(save_rc.clone());
    state::set_dirty(
        Some(EditorState::make_dirty_check(&ed)),
        Some(EditorState::make_save(&ed)),
    );

    // --- Strg+S / Strg+E (ctx.edKeys; mod.rs ruft es beim Keydown der Datei-Region)
    let ed_keys: Rc<dyn Fn(&web_sys::Event)> = {
        let weak = weak.clone();
        let save_rc = save_rc.clone();
        let set_mode = set_mode_rc.clone();
        Rc::new(move |ev: &web_sys::Event| {
            let (ctrl, meta, alt, _shift) = events::modifiers(ev);
            if !(ctrl || meta) || alt {
                return;
            }
            let k = events::key(ev).to_lowercase();
            if k == "s" {
                ev.prevent_default();
                let save = save_rc.clone();
                spawn(async move {
                    let _ = save().await;
                });
            } else if k == "e" {
                ev.prevent_default();
                let Some(ed_k) = weak.upgrade() else {
                    return;
                };
                let next = if ed_k.mode.get_untracked() == "edit" {
                    "preview"
                } else {
                    "edit"
                };
                set_mode(next.to_string(), false);
            }
        })
    };
    *ctx.ed_keys.borrow_mut() = Some(ed_keys);

    // --- Textarea (wird im file_pane-Rahmen gebaut, damit Handler-Cleanup greift)
    let weak_ta = weak.clone();
    let ed_ta = ed.clone();
    let doc_path_ta = doc_path.clone();
    let update_dirty_ta = update_dirty.clone();
    let ta_hidden_ta = ta_hidden.clone();
    let build_ta = move || -> View {
        let weak = weak_ta;
        let ed = ed_ta;
        let doc_path = doc_path_ta;
        let update_dirty = update_dirty_ta;
        let ta_hidden = ta_hidden_ta;
        let esc_armed: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        let mut ta_builder = el("textarea")
        .attr("id", EDITOR_TA_ID)
        .class("editor")
        .attr(
            "aria-label",
            format!("Inhalt von {}", basename(&doc_path)),
        )
        .attr("spellcheck", "false")
        .attr("autocapitalize", "off")
        .attr(
            "title",
            "Strg+S speichert, Strg+E wechselt zur Vorschau. Tab rückt ein; Esc und danach Tab verlässt das Textfeld.",
        )
        .bound_attr("value", ed.text.clone())
        .bound_bool_attr("readonly", ed.read_only.clone())
        .bound_bool_attr("hidden", ta_hidden.clone());
    if mono {
        ta_builder = ta_builder.class("mono");
    }
    let ta_view = {
        let weak_in = weak.clone();
        let update_in = update_dirty.clone();
        let weak_key = weak.clone();
        let update_key = update_dirty.clone();
        let esc_armed = esc_armed.clone();
        ta_builder
            .oninput(move |v: String| {
                if let Some(ed_i) = weak_in.upgrade() {
                    ed_i.text.set(v);
                }
                update_in();
            })
            .on(Ev::KeyDown, move |ev| {
                let key = events::key(ev);
                let (ctrl, meta, alt, shift) = events::modifiers(ev);
                if key == "Escape" {
                    esc_armed.set(true);
                    return;
                }
                if key == "Tab" && !ctrl && !meta && !alt {
                    if esc_armed.replace(false) {
                        return; // Tab verlässt das Feld
                    }
                    ev.prevent_default();
                    let Some(ed_k) = weak_key.upgrade() else {
                        return;
                    };
                    let Some(ta) = ta_el() else {
                        return;
                    };
                    let v = ta.value();
                    let units = utf16_units(&v);
                    let len = units.len();
                    let s = (ta.selection_start().ok().flatten().unwrap_or(0) as usize).min(len);
                    let en = (ta.selection_end().ok().flatten().unwrap_or(0) as usize).min(len);
                    let nl = b'\n' as u16;
                    let tab = b'\t' as u16;
                    let space = b' ' as u16;
                    let ls = (0..s)
                        .rev()
                        .find(|&i| units.get(i) == Some(&nl))
                        .map(|i| i + 1)
                        .unwrap_or(0);
                    if shift {
                        // Ausrücken: führenden Tab bzw. bis zu 4 Leerzeichen entfernen
                        let m = if units.get(ls) == Some(&tab) {
                            1usize
                        } else {
                            let mut n = 0usize;
                            while n < 4 && units.get(ls + n) == Some(&space) {
                                n += 1;
                            }
                            n
                        };
                        if m > 0 {
                            let _ = ta.set_range_text_with_start_and_end_and_mode(
                                "",
                                ls as u32,
                                (ls + m) as u32,
                                "preserve",
                            );
                            let new_s = s.saturating_sub(m).max(ls);
                            let new_en = en.saturating_sub(m).max(ls);
                            let _ = ta.set_selection_range(new_s as u32, new_en as u32);
                        }
                    } else if s != en
                        && units
                            .get(s..en)
                            .map(|sl| sl.contains(&nl))
                            .unwrap_or(false)
                    {
                        // mehrere Zeilen einrücken
                        let mut block: Vec<u16> = Vec::with_capacity(en - ls + 8);
                        block.push(tab);
                        for &u in &units[ls..en] {
                            block.push(u);
                            if u == nl {
                                block.push(tab);
                            }
                        }
                        let block_s = String::from_utf16_lossy(&block);
                        let _ = ta.set_range_text_with_start_and_end_and_mode(
                            &block_s,
                            ls as u32,
                            en as u32,
                            "select",
                        );
                    } else {
                        let _ = ta.set_range_text_with_start_and_end_and_mode(
                            "\t",
                            s as u32,
                            en as u32,
                            "end",
                        );
                    }
                    let new_v = ta.value();
                    ed_k.text.set(new_v);
                    update_key();
                    return;
                }
                esc_armed.set(false);
            })
            .build()
        };
        ta_view
    };

    // --- Vorschau
    let preview_view = el("div")
        .class("md")
        .attr("id", preview_id.as_str())
        .attr("tabindex", "-1")
        .bound_bool_attr("hidden", preview_hidden.clone())
        .child(preview_region.view())
        .build();

    // --- Live-Hinweis
    let live_note = {
        let weak = weak.clone();
        let ctx_r = ctx.clone();
        let reload_click = move || {
            let weak = weak.clone();
            let ctx_r = ctx_r.clone();
            spawn(async move {
                let Some(ed_r) = weak.upgrade() else {
                    return;
                };
                if !is_current(&ctx_r, &ed_r) {
                    return;
                }
                let cur = ta_value(&ed_r);
                let saved = ed_r.saved.borrow().clone();
                if cur != saved {
                    let ok = confirm(
                        "Neu laden",
                        "Deine ungespeicherten Änderungen gehen dabei verloren.",
                        "Verwerfen und neu laden",
                        true,
                    )
                    .await;
                    if !ok {
                        return;
                    }
                    if !is_current(&ctx_r, &ed_r) {
                        return;
                    }
                }
                *ed_r.saved.borrow_mut() = ta_value(&ed_r);
                ed_r.update_dirty_signal();
                doc::open_doc(&ctx_r, ed_r.id.clone(), true).await;
            });
        };
        let reload_view = reload_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            reload_click,
        );
        let note_text = el("span")
            .child("Auch auf anderen Geräten geöffnet. Angezeigt wird der Stand von ")
            .child(el("span").child(loaded_text.clone()).build())
            .child("; beim Speichern werden Änderungen zusammengeführt.")
            .build();
        el("div")
            .class("live-note")
            .bound_bool_attr("hidden", ctx.live_note_hidden.clone())
            .child(note_text)
            .child(reload_view)
            .build()
    };

    // --- Kopf: ungespeichert, Bearbeiten/Vorschau, Speichern
    let unsaved = el("span")
        .class("unsaved")
        .bound_bool_attr("hidden", unsaved_hidden.clone())
        .child("ungespeichert")
        .build();
    let edit_id = edit_btn.id.clone();
    let edit_view = {
        let set_mode = set_mode_rc.clone();
        edit_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                title: Some("Bearbeiten (Strg+E)".to_string()),
                attrs: vec![("aria-pressed".to_string(), "true".to_string())],
                ..Default::default()
            },
            move || set_mode("edit".to_string(), false),
        )
    };
    let prev_id = prev_btn.id.clone();
    let prev_view = {
        let set_mode = set_mode_rc.clone();
        prev_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                title: Some("Vorschau (Strg+E)".to_string()),
                attrs: vec![("aria-pressed".to_string(), "false".to_string())],
                ..Default::default()
            },
            move || set_mode("preview".to_string(), false),
        )
    };
    let _ = (edit_id, prev_id);
    let save_view = {
        let save_id = save_btn.id.clone();
        let save_rc = save_rc.clone();
        save_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                let disabled = dom::by_id(&save_id)
                    .and_then(|el| el.get_attribute("aria-disabled"))
                    .as_deref()
                    == Some("true");
                if disabled {
                    return;
                }
                let save = save_rc.clone();
                spawn(async move {
                    let _ = save().await;
                });
            },
        )
    };
    let seg = el("span")
        .class("seg")
        .child(edit_view)
        .child(prev_view)
        .build();
    let extra = fragment(vec![unsaved, seg, save_view]);

    // --- Menü: commonMenu(true) + Trenner + Schreibmaschinenschrift
    let menu_items: Rc<dyn Fn() -> Vec<MenuItem>> = {
        let ctx_m = ctx.clone();
        let ed_id = ed.id.clone();
        Rc::new(move || {
            let mut items = doc::common_menu(&ctx_m, true);
            items.push(MenuItem::sep());
            let label = if mono {
                "Proportionalschrift"
            } else {
                "Schreibmaschinenschrift"
            };
            let ctx_click = ctx_m.clone();
            let ed_id_click = ed_id.clone();
            items.push(MenuItem::new(label, move || {
                write_pref("vault.mono", if mono { "0" } else { "1" });
                if let Some(ta) = dom::by_id(EDITOR_TA_ID) {
                    let cl = ta.class_list();
                    if mono {
                        let _ = cl.remove_1("mono");
                    } else {
                        let _ = cl.add_1("mono");
                    }
                }
                let c = ctx_click.clone();
                let id = ed_id_click.clone();
                spawn(async move {
                    doc::open_doc(&c, id, true).await;
                });
            }));
            // Wie JS aufeinanderfolgende Separatoren filtern.
            let mut out: Vec<MenuItem> = Vec::with_capacity(items.len());
            let mut prev_sep = false;
            for item in items {
                let is_sep = matches!(&item, MenuItem::Sep);
                if is_sep && prev_sep {
                    continue;
                }
                prev_sep = is_sep;
                out.push(item);
            }
            out
        })
    };
    let head = doc::file_head(ctx, Some(extra), menu_items);

    ctx.file_pane.set(move || {
        let ta_view = build_ta();
        let body = el("div")
            .class("file-body")
            .child(live_note)
            .child(ta_view)
            .child(preview_view)
            .build();
        fragment(vec![head, body])
    });
    doc::render_online_chips(ctx);

    // --- Startmodus: gemerkt, auf Touch-Geräten Vorschau
    let pref = read_pref("vault.mode");
    let start = if ctx.pending_line.get().is_some() {
        "edit".to_string()
    } else if matches!(pref.as_deref(), Some("preview") | Some("edit")) {
        pref.unwrap_or_else(|| "edit".to_string())
    } else if util::coarse() {
        "preview".to_string()
    } else {
        "edit".to_string()
    };
    set_mode_rc(start.clone(), true);
    update_dirty();
    jump_to_line(ctx);
    if ctx.pending_line.get().is_none() && start == "edit" && !util::coarse() {
        if let Some(ta) = dom::by_id(EDITOR_TA_ID) {
            dom::focus_el(&ta, true);
        }
    }
}

/// `jumpToLine()` (app.js 3423-3437): `ctx.pending_line` anspringen,
/// Zeile markieren und scrollen.
pub fn jump_to_line(ctx: &VaultCtx) {
    let line = ctx.pending_line.take();
    let Some(line) = line else {
        return;
    };
    let Some(ed) = ctx.current_ed() else {
        return;
    };
    if ed.mode.get_untracked() == "preview" {
        let set_mode = ed.set_mode.borrow().clone();
        if let Some(f) = set_mode {
            f("edit".to_string(), true);
        }
    }
    let Some(ta) = ta_el() else {
        return;
    };
    let v = ta.value();
    let lines: Vec<&str> = v.split('\n').collect();
    let max_idx = lines.len().saturating_sub(1);
    let idx = line.saturating_sub(1).min(max_idx);
    let mut start = 0usize;
    for l in &lines[..idx] {
        start += l.encode_utf16().count() + 1;
    }
    let end = start + lines[idx].encode_utf16().count();
    dom::focus_el(&ta, false);
    let _ = ta.set_selection_range(start as u32, end as u32);
    let lh = dom::window()
        .get_computed_style(&ta)
        .ok()
        .flatten()
        .and_then(|css| css.get_property_value("line-height").ok())
        .map(|s| js_sys::parse_float(&s))
        .filter(|v| v.is_finite() && *v != 0.0)
        .unwrap_or(20.0);
    let top = ((idx as f64 - 3.0) * lh).max(0.0);
    ta.set_scroll_top(top as i32);
}
