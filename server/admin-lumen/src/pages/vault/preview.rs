//! Vorschau von Anhängen und Handschrift (app.js 3476-3536: `renderBlob`,
//! `renderInk`). Auftrag: P-vault-preview.

use crate::core::dom;
use crate::core::events::{files, Ev, On};
use crate::core::fmt::{fmt_bytes, fmt_num};
use crate::core::http::{download_url, enc, upload, Method};
use crate::core::json::J;
use crate::core::region::{alive, Region};
use crate::core::task::spawn;
use crate::core::util::{basename, ext_of};
use crate::pages::vault::ctx::VaultCtx;
use crate::pages::vault::{doc, load, util};
use crate::shared::files::{is_audio_ext, is_img_ext, is_text_ext, is_video_ext};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::dialog::confirm_view;
use crate::ui::page::loading_el;
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{badge, person_label, time_el, TimeOpts};
use lumen::{el, fragment, View};
use serde_json::Value;
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlInputElement, Request, RequestCredentials, RequestInit, Response};

/// `renderBlob(e)` (app.js 3477-3515): Bild/PDF/Audio/Video/Textvorschau,
/// „Ersetzen …“ (Upload an denselben Pfad), Herunterladen, Metadaten,
/// Prüfsumme; Kopf mit `common_menu(false)`.
pub fn render_blob(ctx: &VaultCtx, e: &Value) {
    let space = ctx.space.clone();
    let id = e.s("id");
    let path = e.s("path");
    let name = basename(&path);
    let ext = ext_of(&path);
    let url = util::raw_url(&space, &id, false);
    let size = e.f("size");
    let ts = e.f("ts");
    let by = e.s("by");
    let hash = e.s("hash");

    let ctx_in = ctx.clone();
    ctx.file_pane.set(move || {
        let ctx = ctx_in;
        let token = alive();

        // Vorschau je nach Dateityp.
        let preview: Option<View> = if is_img_ext(&ext) {
            Some(
                el("img")
                    .attr("src", url.as_str())
                    .attr("alt", name.as_str())
                    .build(),
            )
        } else if ext == "pdf" {
            Some(
                el("iframe")
                    .attr("src", url.as_str())
                    .attr("title", name.as_str())
                    .build(),
            )
        } else if is_audio_ext(&ext) {
            Some(
                el("audio")
                    .attr("src", url.as_str())
                    .attr("controls", "")
                    .attr("preload", "metadata")
                    .build(),
            )
        } else if is_video_ext(&ext) {
            Some(
                el("video")
                    .attr("src", url.as_str())
                    .attr("controls", "")
                    .attr("preload", "metadata")
                    .build(),
            )
        } else if is_text_ext(&ext) && size <= 256.0 * 1024.0 {
            let region = Region::new();
            region.set(|| loading_el(None));
            let region_view = region.view();
            let fetch_url = url.clone();
            let fetch_ext = ext.clone();
            let token = token.clone();
            spawn(async move {
                let res = fetch_text(&fetch_url).await;
                if !token.get() {
                    return;
                }
                match res {
                    Ok(mut t) => {
                        if fetch_ext == "json" || fetch_ext == "canvas" {
                            if let Some(pretty) = format_json_text(&t) {
                                t = pretty;
                            }
                        }
                        region.set(move || el("span").child(t).build());
                    }
                    Err(msg) => {
                        let line = format!("Vorschau nicht möglich: {msg}");
                        region.set(move || el("span").child(line).build());
                    }
                }
            });
            Some(
                el("pre")
                    .class("text-preview")
                    .child(region_view)
                    .build(),
            )
        } else {
            None
        };

        // „Ersetzen …“: Klick öffnet die versteckte Dateiauswahl.
        let replace_btn = Btn::new("Ersetzen …");
        let input_id = dom::uid("blob-file");
        let click_input_id = input_id.clone();
        let replace_view = replace_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                if let Some(input) = dom::by_id(&click_input_id)
                    .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
                {
                    input.click();
                }
            },
        );

        // „Herunterladen“.
        let download_btn = Btn::new("Herunterladen");
        let dl_space = space.clone();
        let dl_id = id.clone();
        let dl_name = name.clone();
        let download_view = download_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..Default::default()
            },
            move || {
                let u = util::raw_url(&dl_space, &dl_id, true);
                let n = dl_name.clone();
                spawn(async move {
                    let _ = download_url(&u, &n).await;
                });
            },
        );

        // Dateiauswahl: erst bestätigen, dann an denselben Pfad hochladen.
        let change_ctx = ctx.clone();
        let change_id = id.clone();
        let change_path = path.clone();
        let change_name = name.clone();
        let change_input_id = input_id.clone();
        let change_btn = replace_btn.clone();
        let change_token = token.clone();
        let input_view = el("input")
            .attr("type", "file")
            .attr("id", input_id.as_str())
            .attr("hidden", "")
            .attr("aria-hidden", "true")
            .attr("tabindex", "-1")
            .on(Ev::Change, move |ev| {
                let Some(f) = files(ev).into_iter().next() else {
                    return;
                };
                let fname = f.name();
                let fsize = f.size();
                let ftype = f.type_();
                let ctx = change_ctx.clone();
                let id = change_id.clone();
                let path = change_path.clone();
                let name = change_name.clone();
                let input_id = change_input_id.clone();
                let replace_btn = change_btn.clone();
                let token = change_token.clone();
                spawn(async move {
                    let message = format!(
                        "„{name}“ wird durch „{fname}“ ({}) ersetzt. Der Pfad bleibt gleich; der alte Stand bleibt in den Sicherungen.",
                        fmt_bytes(fsize)
                    );
                    let body = el("p").child(message).build();
                    let ok = confirm_view("Anhang ersetzen", body, "Ersetzen", false).await;
                    if !token.get() {
                        return;
                    }
                    if !ok {
                        if let Some(input) = dom::by_id(&input_id)
                            .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
                        {
                            input.set_value("");
                        }
                        return;
                    }
                    let space = ctx.space.clone();
                    let ctype = if ftype.is_empty() {
                        "application/octet-stream".to_string()
                    } else {
                        ftype
                    };
                    let busy_token = token.clone();
                    replace_btn
                        .busy(None, async move {
                            let up_path = format!(
                                "spaces/{}/upload?path={}",
                                enc(&space),
                                enc(&path)
                            );
                            let fval: JsValue = f.unchecked_into();
                            match upload(&up_path, Method::Post, fval, &ctype, |_, _| {}).await {
                                Ok(_) => {
                                    if !busy_token.get() {
                                        return;
                                    }
                                    toast("Anhang ersetzt", ToastKind::Ok);
                                    load::load_files(&ctx).await;
                                    if !busy_token.get() {
                                        return;
                                    }
                                    doc::open_doc(&ctx, id, true).await;
                                }
                                Err(ex) => {
                                    if !busy_token.get() {
                                        return;
                                    }
                                    toast(&ex.message, ToastKind::Error);
                                }
                            }
                        })
                        .await;
                });
            })
            .build();

        // Dateikopf.
        let menu_ctx = ctx.clone();
        let head = doc::file_head(
            &ctx,
            Some(fragment(vec![replace_view, download_view])),
            Rc::new(move || doc::common_menu(&menu_ctx, false)),
        );

        // Inhalt: Vorschau, Metadaten, Prüfsumme, Dateiauswahl.
        let mut body_children: Vec<View> = Vec::new();
        match preview {
            Some(view) => body_children.push(view),
            None => body_children.push(
                el("p")
                    .class("dim")
                    .child("Für diesen Dateityp gibt es keine Vorschau.")
                    .build(),
            ),
        }
        let mut meta = el("p")
            .class("dim")
            .class("small")
            .child(format!("{} · geändert ", fmt_bytes(size)))
            .child(time_el(
                ts,
                TimeOpts {
                    rel: false,
                    ..TimeOpts::default()
                },
            ));
        if !by.is_empty() {
            meta = meta.child(fragment(vec![
                View::Text(" von ".to_string()),
                person_label(&by, false, true),
            ]));
        }
        body_children.push(meta.build());
        if !hash.is_empty() {
            body_children.push(
                el("details")
                    .class("hash")
                    .child(el("summary").child("Prüfsumme").build())
                    .child(el("code").child(hash).build())
                    .build(),
            );
        }
        body_children.push(input_view);

        fragment(vec![
            head,
            el("div").class("blob-view").children(body_children).build(),
        ])
    });
    doc::render_online_chips(ctx);
}

/// `renderInk(d)` (app.js 3518-3536): Handschrift-Infoseite (Striche,
/// Zeilen, Geändert, Kopfdaten); Kopf mit Badge „Handschrift“ und
/// `common_menu(true)`.
pub fn render_ink(ctx: &VaultCtx, d: &Value) {
    let strokes = count_value(d.get("strokes"));
    let lines = count_value(d.get("lines"));
    let head_text = match d.get("head") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => stringify_pretty(other).unwrap_or_else(|| js_string(other)),
    };

    let ctx_in = ctx.clone();
    ctx.file_pane.set(move || {
        let ctx = ctx_in;
        let menu_ctx = ctx.clone();
        let head = doc::file_head(
            &ctx,
            Some(badge("Handschrift", None)),
            Rc::new(move || doc::common_menu(&menu_ctx, true)),
        );
        let strokes_text = match strokes {
            Some(n) => fmt_num(n),
            None => "–".to_string(),
        };
        let lines_text = match lines {
            Some(n) => fmt_num(n),
            None => "–".to_string(),
        };
        let entry = ctx
            .current_doc()
            .map(|doc_ref| doc_ref.entry)
            .unwrap_or(Value::Null);
        let ts = entry.f("ts");
        let by = entry.s("by");
        let mut changed = el("dd").child(time_el(
            ts,
            TimeOpts {
                rel: false,
                ..TimeOpts::default()
            },
        ));
        if !by.is_empty() {
            changed = changed
                .child(View::Text(" von ".to_string()))
                .child(person_label(&by, false, true));
        }
        let mut info_children = vec![
            el("p")
                .class("dim")
                .child("Handschrift-Fläche aus Obsidian Ink Blocks. Hier nur lesbar; bearbeitet wird sie in Obsidian.")
                .build(),
            el("dl")
                .class("kv")
                .child(el("dt").child("Striche").build())
                .child(el("dd").child(strokes_text).build())
                .child(el("dt").child("Zeilen").build())
                .child(el("dd").child(lines_text).build())
                .child(el("dt").child("Geändert").build())
                .child(changed.build())
                .build(),
        ];
        if !head_text.is_empty() {
            info_children.push(
                el("details")
                    .child(el("summary").child("Kopfdaten").build())
                    .child(el("pre").child(head_text).build())
                    .build(),
            );
        }
        fragment(vec![
            head,
            el("div").class("ink-info").children(info_children).build(),
        ])
    });
    doc::render_online_chips(ctx);
}

/// Textinhalt per `fetch(url, {credentials: "same-origin"})` holen.
async fn fetch_text(url: &str) -> Result<String, String> {
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_credentials(RequestCredentials::SameOrigin);
    let req = Request::new_with_str_and_init(url, &init)
        .map_err(|e| js_error_message(&e))?;
    let Some(window) = web_sys::window() else {
        return Err("Keine Verbindung".to_string());
    };
    let promise = window.fetch_with_request(&req);
    let resp_val: JsValue = JsFuture::from(promise)
        .await
        .map_err(|e| js_error_message(&e))?;
    let resp: Response = resp_val
        .dyn_into()
        .map_err(|_| "Keine Verbindung".to_string())?;
    if !resp.ok() {
        return Err(format!("Fehler {}", resp.status()));
    }
    let text_promise = resp.text().map_err(|e| js_error_message(&e))?;
    let text_val: JsValue = JsFuture::from(text_promise)
        .await
        .map_err(|e| js_error_message(&e))?;
    Ok(text_val.as_string().unwrap_or_default())
}

/// Fehlermeldung eines abgelehnten fetch/Response-Promises (`ex.message`).
fn js_error_message(err: &JsValue) -> String {
    if let Ok(message) = js_sys::Reflect::get(err, &JsValue::from_str("message")) {
        if let Some(s) = message.as_string() {
            if !s.is_empty() {
                return s;
            }
        }
    }
    if let Some(s) = err.as_string() {
        if !s.is_empty() {
            return s;
        }
    }
    "Keine Verbindung".to_string()
}

/// `JSON.stringify(JSON.parse(text), null, 2)`; `None` bei Fehler (Rohtext).
fn format_json_text(raw: &str) -> Option<String> {
    let val = js_sys::JSON::parse(raw).ok()?;
    let out = js_sys::JSON::stringify_with_replacer_and_space(
        &val,
        &JsValue::NULL,
        &JsValue::from_f64(2.0),
    )
    .ok()?;
    Some(String::from(out))
}

/// `JSON.stringify(v, null, 2)` für einen serde-Wert.
fn stringify_pretty(v: &Value) -> Option<String> {
    let raw = serde_json::to_string(v).ok()?;
    format_json_text(&raw)
}

/// Fallback `String(v)` wie im JS.
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(_) => crate::core::json::text(v),
        _ => {
            let raw = serde_json::to_string(v).unwrap_or_else(|_| "null".to_string());
            let jv = js_sys::JSON::parse(&raw).unwrap_or(JsValue::NULL);
            let global = js_sys::global();
            let func = js_sys::Reflect::get(&global, &JsValue::from_str("String"))
                .ok()
                .and_then(|f| f.dyn_into::<js_sys::Function>().ok());
            func.and_then(|f| f.call1(&JsValue::NULL, &jv).ok())
                .and_then(|x| x.as_string())
                .unwrap_or_default()
        }
    }
}

/// Striche/Zeilen zählen: Array -> Länge, sonst `Number(v)` wenn endlich.
fn count_value(v: Option<&Value>) -> Option<f64> {
    match v {
        None => None,
        Some(Value::Array(items)) => Some(items.len() as f64),
        Some(other) => {
            let n = js_number(other);
            if n.is_finite() {
                Some(n)
            } else {
                None
            }
        }
    }
}

/// `Number(v)` für JSON-Werte (leerer String = 0 wie im JS).
fn js_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => parse_js_number(s),
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::Null => 0.0,
        Value::Array(items) => match items.len() {
            0 => 0.0,
            1 => js_number(&items[0]),
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
    }
}

fn parse_js_number(raw: &str) -> f64 {
    let t = raw.trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}');
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if let Some(r) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return parse_radix(r, 16);
    }
    if let Some(r) = t.strip_prefix("0o").or_else(|| t.strip_prefix("0O")) {
        return parse_radix(r, 8);
    }
    if let Some(r) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        return parse_radix(r, 2);
    }
    let body = t
        .strip_prefix('+')
        .or_else(|| t.strip_prefix('-'))
        .unwrap_or(t);
    if matches!(
        body.to_ascii_lowercase().as_str(),
        "inf" | "infinity" | "nan"
    ) {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

fn parse_radix(rest: &str, radix: u32) -> f64 {
    if rest.is_empty() {
        return f64::NAN;
    }
    let base = radix as f64;
    let mut v = 0.0f64;
    for c in rest.chars() {
        match c.to_digit(radix) {
            Some(d) => v = v * base + d as f64,
            None => return f64::NAN,
        }
    }
    v
}
