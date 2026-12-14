//! Dateivorschau mit Vergleich zu heute (app.js 5753-5835): renderPreview.
use super::ctx::BackupCtx;
use super::{detail_files, detail_result, restore};
use super::restore::RestoreArgs;
use crate::core::fmt::{fmt_bytes, fmt_num};
use crate::core::http::{api, enc, Opts, API};
use crate::core::json::J;
use crate::core::region::Region;
use crate::core::task::spawn;
use crate::core::util::ext_of;
use crate::shared::backup_state::backup_when;
use crate::shared::diff::diff_view;
use crate::shared::files::is_img_ext;
use crate::shared::markdown::{render_markdown, MdOpts};
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::page::{empty_el, error_el, loading_el};
use crate::ui::widgets::color_dot;
use lumen::{el, fragment, signal, View};
use serde_json::Value;
use std::rc::Rc;

/// `String(hash || '–').slice(0, 7)`.
fn hash7(raw: &str) -> String {
    let base = if raw.is_empty() { "–" } else { raw };
    base.chars().take(7).collect()
}

/// Textinhalt des md-Vorschaukastens je Modus (JS `paint()` in renderPreview).
fn md_body(mode: &str, bt: &str, lt: Option<&str>, info: &Value) -> View {
    if mode == "diff" {
        let legend = el("div")
            .class("diff-legend")
            .child(
                el("span")
                    .class("del")
                    .child(format!("− Sicherung ({})", backup_when(info)))
                    .build(),
            )
            .child(el("span").class("add").child("+ Heute").build())
            .build();
        fragment(vec![legend, diff_view(bt, lt.unwrap_or(""))])
    } else {
        let src = if mode == "backup" {
            bt
        } else {
            lt.unwrap_or("")
        };
        el("div")
            .class("md")
            .child(render_markdown(src, &MdOpts::default()))
            .build()
    }
}

/// Fuß `div.pv-foot`: wer die Datei offen hat, und Wiederherstellen-Knopf.
fn pv_foot(ctx: &Rc<BackupCtx>, f: &Value, id: &str, space: &str) -> View {
    let online = ctx.online.borrow().clone();
    let open: Vec<Value> = online
        .iter()
        .filter(|o| {
            o.a("files")
                .iter()
                .any(|x| x.s("doc") == id && x.s("space") == space)
        })
        .cloned()
        .collect();
    let mut foot = el("div").class("pv-foot");
    if !open.is_empty() {
        let mut chips = el("span")
            .class("chips")
            .attr("role", "group")
            .attr("aria-label", "Gerade geöffnet bei")
            .child(el("span").class("lbl").child("Bearbeitet gerade").build());
        for o in &open {
            let name = {
                let n = o.s("name");
                if n.is_empty() {
                    o.s("user")
                } else {
                    n
                }
            };
            let chip = el("span")
                .class("chip")
                .attr("title", o.s("device"))
                .child(color_dot(o.so("color").as_deref(), None))
                .child(name)
                .build();
            chips = chips.child(chip);
        }
        foot = foot.child(chips.build());
    }
    if detail_files::selectable(ctx.as_ref(), f) {
        let ctx_click = ctx.clone();
        let f_click = f.clone();
        let space_click = space.to_string();
        let btn = Btn::new("Diesen Stand wiederherstellen").view(Kind::Filled, move || {
            let ctx_c = ctx_click.clone();
            let f_c = f_click.clone();
            let space_c = space_click.clone();
            spawn(async move {
                let online = ctx_c.online.borrow().clone();
                let args = RestoreArgs {
                    backup: ctx_c.info_obj(),
                    space: space_c,
                    entries: vec![f_c.clone()],
                    online,
                    ..Default::default()
                };
                if let Some(res) = restore::restore_dialog(args).await {
                    detail_result::after_restore(ctx_c, res, vec![f_c]).await;
                }
            });
        });
        foot = foot.child(btn);
    } else if f.s("status") == "same" {
        foot = foot.child(
            el("span")
                .class("dim")
                .child("Unverändert seit der Sicherung.")
                .build(),
        );
    }
    foot.build()
}

/// Vorschau der aktiven Datei in `ctx.preview` (Vergleich, Sicherung, Heute,
/// Anhang/Handschrift, Fuß mit "Diesen Stand wiederherstellen").
pub async fn render_preview(ctx: Rc<BackupCtx>) {
    let Some(id) = ctx.doc_id() else {
        ctx.preview.set(|| {
            el("div")
                .class("center")
                .class("dim")
                .child(
                    el("p")
                        .child("Datei links auswählen, um sie mit heute zu vergleichen.")
                        .build(),
                )
                .build()
        });
        return;
    };
    let data = ctx.data.borrow().clone();
    let Some(data) = data else {
        ctx.preview.set(|| {
            el("div")
                .class("center")
                .class("dim")
                .child(
                    el("p")
                        .child("Datei links auswählen, um sie mit heute zu vergleichen.")
                        .build(),
                )
                .build()
        });
        return;
    };
    let space0 = ctx.space_id().unwrap_or_default();
    let mut f = data
        .files
        .iter()
        .find(|x| x.s("id") == id)
        .cloned();
    if f.is_none() {
        if let Some(mut added) = data
            .added
            .iter()
            .find(|x| x.s("id") == id)
            .cloned()
        {
            if let Value::Object(ref mut m) = added {
                m.insert("status".to_string(), Value::String("added".to_string()));
            }
            f = Some(added);
        }
    }
    let back_href = ctx.path(Some(&space0), None);
    let back = move || {
        el("a")
            .class("back-link")
            .attr("href", back_href.as_str())
            .child("‹ Zurück zur Liste")
            .build()
    };
    let Some(f) = f else {
        ctx.preview.set(|| {
            fragment(vec![
                back(),
                empty_el("Diese Datei gibt es in der Sicherung nicht.", None),
            ])
        });
        return;
    };
    let status = f.s("status");
    let status_head = status.clone();
    let f_head = f.clone();
    let head = move || {
        let path = f_head.s("path");
        let mut h = el("div").class("pv-head").child(
            el("span")
                .class("path")
                .attr("title", path.as_str())
                .child(path.clone())
                .build(),
        );
        h = h.child_opt(restore::status_badge(&status_head));
        if let Some(lp) = f_head
            .so("livePath")
            .filter(|_| f_head.s("status") != "added")
        {
            h = h.child(
                el("span")
                    .class("dim")
                    .class("small")
                    .child("heute unter ")
                    .child(el("code").child(lp).build())
                    .build(),
            );
        }
        h.build()
    };
    if status == "added" {
        let href = format!("#/vault/{}/{}", enc(&space0), enc(&f.s("id")));
        ctx.preview.set(|| {
            fragment(vec![
                back(),
                head(),
                el("p")
                    .child("Diese Datei gab es zum Zeitpunkt der Sicherung noch nicht.")
                    .build(),
                el("p")
                    .child(
                        el("a")
                            .attr("href", href.as_str())
                            .child("Im Vault öffnen")
                            .build(),
                    )
                    .build(),
            ])
        });
        return;
    }
    ctx.preview
        .set(|| fragment(vec![back(), head(), loading_el(None)]));
    let kind = if f.s("kind") == "text" {
        "md".to_string()
    } else {
        f.s("kind")
    };
    let deleted = detail_files::is_deleted(ctx.as_ref());
    let cached = ctx.cache_get(&id);
    let (b, l) = match cached {
        Some(pair) => pair,
        None => {
            let path_b = format!(
                "backups/{}/spaces/{}/docs/{}",
                enc(&ctx.name),
                enc(&space0),
                enc(&id)
            );
            let b = match api(
                &path_b,
                Opts {
                    quiet: true,
                    ..Default::default()
                },
            )
            .await
            {
                Ok(v) => v,
                Err(e) => {
                    if ctx.doc_id().as_deref() == Some(id.as_str()) {
                        let ctx_retry = ctx.clone();
                        let retry: Rc<dyn Fn()> = Rc::new(move || {
                            spawn(render_preview(ctx_retry.clone()));
                        });
                        ctx.preview.set(move || {
                            fragment(vec![
                                back(),
                                head(),
                                error_el(
                                    "Datei konnte nicht geladen werden",
                                    Some(&e),
                                    Some(retry),
                                ),
                            ])
                        });
                    }
                    return;
                }
            };
            let l = if f.s("status") != "missing" && !deleted && kind != "blob" {
                api(
                    &format!("spaces/{}/docs/{}", enc(&space0), enc(&id)),
                    Opts {
                        quiet: true,
                        expect: vec![404],
                        ..Default::default()
                    },
                )
                .await
                .unwrap_or(Value::Null)
            } else {
                Value::Null
            };
            ctx.cache_set(&id, b.clone(), l.clone());
            if ctx.doc_id().as_deref() != Some(id.as_str()) {
                return;
            }
            (b, l)
        }
    };

    let space = ctx.space_id().unwrap_or_default();
    if kind == "md" {
        let bt = if b.get("text").map(|v| v.is_string()).unwrap_or(false) {
            b.s("text")
        } else {
            String::new()
        };
        let lt: Option<String> =
            if !l.is_null() && l.get("text").map(|v| v.is_string()).unwrap_or(false) {
                Some(l.s("text"))
            } else {
                None
            };
        let initial_mode = if f.s("status") == "missing" || lt.is_none() {
            "backup"
        } else {
            "diff"
        };
        let mode = signal(initial_mode.to_string());
        let info = ctx.info_obj();
        let body_region = Region::new();
        {
            let m = initial_mode.to_string();
            let bt_c = bt.clone();
            let lt_c = lt.clone();
            let info_c = info.clone();
            body_region.set(move || md_body(&m, &bt_c, lt_c.as_deref(), &info_c));
        }
        let defs: [(&str, &str); 3] = [
            ("diff", "Vergleich"),
            ("backup", "Stand der Sicherung"),
            ("live", "Heute"),
        ];
        let btns: Rc<Vec<(String, Btn)>> = Rc::new(
            defs.iter()
                .map(|(m, label)| (m.to_string(), Btn::new(label)))
                .collect(),
        );
        for (m, btn) in btns.iter() {
            if m != "backup" && lt.is_none() {
                btn.set_disabled(true);
            }
        }
        let stroke: Rc<dyn Fn()> = {
            let mode = mode.clone();
            let btns = btns.clone();
            Rc::new(move || {
                let cur = mode.get_untracked();
                for (m, btn) in btns.iter() {
                    if let Some(el) = crate::core::dom::by_id(&btn.id) {
                        let _ = el.set_attribute(
                            "aria-pressed",
                            if *m == cur { "true" } else { "false" },
                        );
                    }
                }
            })
        };
        let mut seg_children: Vec<View> = Vec::with_capacity(defs.len());
        for ((m, _label), (_key, btn)) in defs.iter().zip(btns.iter()) {
            let start = if *m == initial_mode { "true" } else { "false" };
            let opts = BtnOpts {
                small: true,
                attrs: vec![
                    ("data-m".to_string(), m.to_string()),
                    ("aria-pressed".to_string(), start.to_string()),
                ],
                ..Default::default()
            };
            let mode_c = mode.clone();
            let stroke_c = stroke.clone();
            let region_c = body_region.clone();
            let bt_c = bt.clone();
            let lt_c = lt.clone();
            let info_c = info.clone();
            let m_owned = m.to_string();
            seg_children.push(btn.view_opts(Kind::Tonal, opts, move || {
                mode_c.set_always(m_owned.clone());
                stroke_c();
                let m_build = m_owned.clone();
                let bt_b = bt_c.clone();
                let lt_b = lt_c.clone();
                let info_b = info_c.clone();
                region_c.set(move || md_body(&m_build, &bt_b, lt_b.as_deref(), &info_b));
            }));
        }
        let seg = el("div")
            .class("seg")
            .attr("role", "group")
            .attr("aria-label", "Darstellung")
            .children(seg_children)
            .build();
        let tools = el("div").class("pv-tools").child(seg).build();
        let body = el("div")
            .class("pv-body")
            .child(body_region.view())
            .build();
        let foot = pv_foot(&ctx, &f, &id, &space);
        ctx.preview
            .set(move || fragment(vec![back(), head(), tools, body, foot]));
    } else if kind == "blob" {
        let live = ctx
            .live_files
            .borrow()
            .iter()
            .find(|x| x.s("id") == id && !x.b("del"))
            .cloned();
        let is_img = is_img_ext(&ext_of(&f.s("path")));
        let size_text = format!(
            "{} (Sicherung){}",
            fmt_bytes(b.f("size")),
            live.as_ref()
                .map(|x| format!(" · {} (heute)", fmt_bytes(x.f("size"))))
                .unwrap_or_default()
        );
        let hash_raw = b.s("hash");
        let mut hash_dd = el("dd").child(
            el("code")
                .attr("title", hash_raw)
                .child(hash7(&b.s("hash")))
                .build(),
        );
        if let Some(lf) = &live {
            let lh_raw = lf.s("hash");
            hash_dd = hash_dd.child(" · ").child(
                el("code")
                    .attr("title", lh_raw)
                    .child(hash7(&lf.s("hash")))
                    .build(),
            );
        }
        let mut dl = el("dl")
            .class("kv")
            .child(el("dt").child("Größe").build())
            .child(el("dd").child(size_text).build())
            .child(el("dt").child("Prüfsumme").build())
            .child(hash_dd.build());
        if is_img {
            let mut compare = el("div").class("compare").child(
                el("figure")
                    .child(
                        el("img")
                            .attr(
                                "src",
                                format!(
                                    "{}backups/{}/spaces/{}/raw/{}",
                                    API,
                                    enc(&ctx.name),
                                    enc(&space),
                                    enc(&id)
                                ),
                            )
                            .attr("alt", "Stand der Sicherung")
                            .build(),
                    )
                    .child(el("figcaption").child("Sicherung").build())
                    .build(),
            );
            if live.is_some() {
                compare = compare.child(
                    el("figure")
                        .child(
                            el("img")
                                .attr(
                                    "src",
                                    format!("{}spaces/{}/raw/{}", API, enc(&space), enc(&id)),
                                )
                                .attr("alt", "Heute")
                                .build(),
                        )
                        .child(el("figcaption").child("Heute").build())
                        .build(),
                );
            }
            dl = dl.child(compare.build());
        }
        let body = el("div").class("pv-body").child(dl.build()).build();
        let foot = pv_foot(&ctx, &f, &id, &space);
        ctx.preview
            .set(move || fragment(vec![back(), head(), body, foot]));
    } else {
        let s_n = if b
            .get("strokes")
            .map(|v| v.is_array())
            .unwrap_or(false)
        {
            Some(b.a("strokes").len())
        } else {
            None
        };
        let l_n = if !l.is_null()
            && l.get("strokes").map(|v| v.is_array()).unwrap_or(false)
        {
            Some(l.a("strokes").len())
        } else {
            None
        };
        let strokes_text = format!(
            "{} (Sicherung){}",
            s_n.map(|x| fmt_num(x as f64))
                .unwrap_or_else(|| "–".to_string()),
            l_n.map(|x| format!(" · {} (heute)", fmt_num(x as f64)))
                .unwrap_or_default()
        );
        let body = el("div")
            .class("pv-body")
            .child(
                el("dl")
                    .class("kv")
                    .child(el("dt").child("Striche").build())
                    .child(el("dd").child(strokes_text).build())
                    .build(),
            )
            .child(
                el("p")
                    .class("dim")
                    .class("small")
                    .child("Handschrift lässt sich hier nicht anzeigen. Wiederherstellen geht trotzdem.")
                    .build(),
            )
            .build();
        let foot = pv_foot(&ctx, &f, &id, &space);
        ctx.preview
            .set(move || fragment(vec![back(), head(), body, foot]));
    }
}
