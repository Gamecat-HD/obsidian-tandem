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
use lumivy::{el, fragment, signal, view, View};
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
        let legend = view! {
            <div class="diff-legend">
                <span class="del">{format!("− Sicherung ({})", backup_when(info))}</span>
                <span class="add">"+ Heute"</span>
            </div>
        };
        fragment(vec![legend, diff_view(bt, lt.unwrap_or(""))])
    } else {
        let src = if mode == "backup" {
            bt
        } else {
            lt.unwrap_or("")
        };
        view! {
            <div class="md">{render_markdown(src, &MdOpts::default())}</div>
        }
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
            .child(view! { <span class="lbl">"Bearbeitet gerade"</span> });
        for o in &open {
            let name = {
                let n = o.s("name");
                if n.is_empty() {
                    o.s("user")
                } else {
                    n
                }
            };
            let chip = view! {
                <span class="chip" title={o.s("device")}>
                    {color_dot(o.so("color").as_deref(), None)}
                    {name}
                </span>
            };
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
        foot = foot.child(view! { <span class="dim">"Unverändert seit der Sicherung."</span> });
    }
    foot.build()
}

/// Vorschau der aktiven Datei in `ctx.preview` (Vergleich, Sicherung, Heute,
/// Anhang/Handschrift, Fuß mit "Diesen Stand wiederherstellen").
pub async fn render_preview(ctx: Rc<BackupCtx>) {
    let Some(id) = ctx.doc_id() else {
        ctx.preview.set(|| {
            view! {
                <div class="center dim">
                    <p>"Datei links auswählen, um sie mit heute zu vergleichen."</p>
                </div>
            }
        });
        return;
    };
    let data = ctx.data.borrow().clone();
    let Some(data) = data else {
        ctx.preview.set(|| {
            view! {
                <div class="center dim">
                    <p>"Datei links auswählen, um sie mit heute zu vergleichen."</p>
                </div>
            }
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
        view! { <a class="back-link" href={back_href.as_str()}>"‹ Zurück zur Liste"</a> }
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
            view! { <span class="path" title={path.as_str()}>{path.clone()}</span> },
        );
        h = h.child_opt(restore::status_badge(&status_head));
        if let Some(lp) = f_head
            .so("livePath")
            .filter(|_| f_head.s("status") != "added")
        {
            h = h.child(
                view! {
                    <span class="dim small">
                        "heute unter "
                        <code>{lp}</code>
                    </span>
                },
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
                view! { <p>"Diese Datei gab es zum Zeitpunkt der Sicherung noch nicht."</p> },
                view! { <p><a href={href.as_str()}>"Im Vault öffnen"</a></p> },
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
            let stroke_c = stroke.clone();
            let region_c = body_region.clone();
            let bt_c = bt.clone();
            let lt_c = lt.clone();
            let info_c = info.clone();
            let m_owned = m.to_string();
            seg_children.push(btn.view_opts(Kind::Tonal, opts, move || {
                mode.set_always(m_owned.clone());
                stroke_c();
                let m_build = m_owned.clone();
                let bt_b = bt_c.clone();
                let lt_b = lt_c.clone();
                let info_b = info_c.clone();
                region_c.set(move || md_body(&m_build, &bt_b, lt_b.as_deref(), &info_b));
            }));
        }
        let seg = view! {
            <div class="seg" role="group" aria-label="Darstellung">{seg_children}</div>
        };
        let tools = view! { <div class="pv-tools">{seg}</div> };
        let body = view! { <div class="pv-body">{body_region.view()}</div> };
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
            view! { <code title={hash_raw}>{hash7(&b.s("hash"))}</code> },
        );
        if let Some(lf) = &live {
            let lh_raw = lf.s("hash");
            hash_dd = hash_dd.child(" · ").child(
                view! { <code title={lh_raw}>{hash7(&lf.s("hash"))}</code> },
            );
        }
        let mut dl = el("dl")
            .class("kv")
            .child(view! { <dt>"Größe"</dt> })
            .child(view! { <dd>{size_text}</dd> })
            .child(view! { <dt>"Prüfsumme"</dt> })
            .child(hash_dd.build());
        if is_img {
            let mut compare = el("div").class("compare").child(
                view! {
                    <figure>
                        <img
                            src={format!(
                                "{}backups/{}/spaces/{}/raw/{}",
                                API,
                                enc(&ctx.name),
                                enc(&space),
                                enc(&id)
                            )}
                            alt="Stand der Sicherung"
                        />
                        <figcaption>"Sicherung"</figcaption>
                    </figure>
                },
            );
            if live.is_some() {
                compare = compare.child(
                    view! {
                        <figure>
                            <img
                                src={format!("{}spaces/{}/raw/{}", API, enc(&space), enc(&id))}
                                alt="Heute"
                            />
                            <figcaption>"Heute"</figcaption>
                        </figure>
                    },
                );
            }
            dl = dl.child(compare.build());
        }
        let body = view! { <div class="pv-body">{dl.build()}</div> };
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
        let body = view! {
            <div class="pv-body">
                <dl class="kv">
                    <dt>"Striche"</dt>
                    <dd>{strokes_text}</dd>
                </dl>
                <p class="dim small">"Handschrift lässt sich hier nicht anzeigen. Wiederherstellen geht trotzdem."</p>
            </div>
        };
        let foot = pv_foot(&ctx, &f, &id, &space);
        ctx.preview
            .set(move || fragment(vec![back(), head(), body, foot]));
    }
}
