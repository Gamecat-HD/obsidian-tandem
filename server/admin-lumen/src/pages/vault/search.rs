//! Volltextsuche im Baum (app.js 3141-3182: `runSearch`, `renderSearch`,
//! `markText`). Auftrag: P-vault-search.

use crate::core::dom;
use crate::core::fmt::plural;
use crate::core::http::{api, enc, Opts};
use crate::core::json::{list, text as json_text, J};
use crate::core::task::spawn;
use crate::core::util::{display_name, dirname};
use crate::pages::vault::ctx::{SearchState, VaultCtx};
use crate::pages::vault::{editor, tree};
use crate::ui::btn::{button_opts, BtnOpts, Kind};
use crate::ui::page;
use lumen::{el, fragment, View};
use serde_json::Value;
use std::collections::HashMap;
use std::rc::Rc;

/// `runSearch(q)` (app.js 3142-3150): `GET spaces/{space}/search?q=...`
/// (quiet), Treffer in `ctx.search` ablegen, Ergebnisliste malen.
pub async fn run_search(ctx: &VaultCtx, q: &str) {
    let q = q.trim().to_string();
    if q.is_empty() {
        *ctx.search.borrow_mut() = None;
        tree::render_tree(ctx);
        return;
    }
    ctx.tree_scroll.set(|| page::loading_el(Some("Suche …")));
    let path = format!("spaces/{}/search?q={}", enc(&ctx.space), enc(&q));
    let v = match api(
        &path,
        Opts {
            quiet: true,
            ..Default::default()
        },
    )
    .await
    {
        Ok(v) => v,
        Err(e) => {
            let ctx_retry = ctx.clone();
            let q_retry = q.clone();
            let retry: Rc<dyn Fn()> = Rc::new(move || {
                let c = ctx_retry.clone();
                let qq = q_retry.clone();
                spawn(async move {
                    run_search(&c, &qq).await;
                });
            });
            ctx.tree_scroll
                .set(move || page::error_el("Suche fehlgeschlagen", Some(&e), Some(retry)));
            return;
        }
    };
    *ctx.search.borrow_mut() = Some(SearchState {
        q,
        hits: list(&v),
    });
    render_search(ctx);
}

/// `renderSearch()` (app.js 3151-3176): Treffer nach Datei gruppiert in
/// `ctx.tree_scroll`; Klick auf Treffer setzt `pending_line`/`last_hit`.
pub fn render_search(ctx: &VaultCtx) {
    let Some(state) = ctx.search.borrow().clone() else {
        return;
    };
    let q = state.q;
    let hits = state.hits;
    let doc_id = ctx.current_doc().map(|d| d.id);
    let last_hit = ctx.last_hit.borrow().clone();

    // Gruppen nach hit.id in Reihenfolge des ersten Auftretens.
    let mut groups: Vec<(String, String, Vec<Value>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for hit in &hits {
        let id = hit.s("id");
        let gi = match index.get(&id) {
            Some(&i) => i,
            None => {
                index.insert(id.clone(), groups.len());
                groups.push((id.clone(), hit.s("path"), Vec::new()));
                groups.len() - 1
            }
        };
        groups[gi].2.push(hit.clone());
    }

    let mut status = format!(
        "{} in {}",
        plural(hits.len() as f64, "Treffer", "Treffer"),
        plural(groups.len() as f64, "Datei", "Dateien")
    );
    if hits.len() >= 200 {
        status.push_str(" (Höchstzahl erreicht)");
    }

    let ctx_back = ctx.clone();
    let back = button_opts(
        "Zurück zum Baum",
        Kind::Tonal,
        BtnOpts {
            small: true,
            ..Default::default()
        },
        move || {
            ctx_back.search_input.set(String::new());
            *ctx_back.search.borrow_mut() = None;
            tree::render_tree(&ctx_back);
        },
    );
    let inline = el("div")
        .class("inline")
        .child(back)
        .child(
            el("span")
                .class("dim small")
                .attr("role", "status")
                .child(status)
                .build(),
        )
        .build();

    let mut children: Vec<View> = vec![inline];
    if hits.is_empty() {
        children.push(page::empty_el("Keine Treffer", None));
    } else {
        let space_enc = enc(&ctx.space);
        for (_gid, gpath, ghits) in &groups {
            let dir = dirname(gpath);
            let dir_text = if dir.is_empty() {
                String::new()
            } else {
                format!(" · {dir}")
            };
            let header = el("div")
                .class("p")
                .attr("title", gpath.as_str())
                .child(display_name(gpath))
                .child(el("span").class("dim").child(dir_text).build())
                .build();
            let mut group_children: Vec<View> = vec![header];
            for hit in ghits {
                let hit_id = hit.s("id");
                let line_text = hit.s("line");
                let hit_key = format!("{}:{}", hit_id, line_text);
                let cur = doc_id.as_deref() == Some(hit_id.as_str())
                    && last_hit.as_deref() == Some(hit_key.as_str());
                let link_id = dom::uid("hit");
                let href = format!("#/vault/{}/{}", space_enc, enc(&hit_id));
                let hit_text = match hit.get("text") {
                    Some(v) => json_text(v),
                    None => String::new(),
                };
                let line_f = hit.f("line");

                let ctx_hit = ctx.clone();
                let hit_id_click = hit_id.clone();
                let line_text_click = line_text.clone();
                let link_id_click = link_id.clone();
                let mut a = el("a")
                    .class("hit")
                    .attr("href", href.as_str())
                    .attr("id", link_id.as_str());
                if cur {
                    a = a.attr("aria-current", "true");
                }
                if hit.has("line") {
                    a = a.child(el("span").class("ln").child(line_text.clone()).build());
                }
                a = a.child(
                    el("span")
                        .class("t")
                        .child(mark_text(&hit_text, &q))
                        .build(),
                );
                let a_view = a
                    .onclick(move || {
                        ctx_hit.pending_line.set(
                            if line_f.is_finite() && line_f > 0.0 {
                                Some(line_f as usize)
                            } else {
                                None
                            },
                        );
                        *ctx_hit.last_hit.borrow_mut() =
                            Some(format!("{}:{}", hit_id_click, line_text_click));
                        for elem in dom::query_all("#vault-tree-scroll .hit[aria-current]") {
                            let _ = elem.remove_attribute("aria-current");
                        }
                        if let Some(clicked) = dom::by_id(&link_id_click) {
                            let _ = clicked.set_attribute("aria-current", "true");
                        }
                        ctx_hit.set_drawer_open(false);
                        if let Some(doc) = ctx_hit.current_doc() {
                            if doc.id == hit_id_click {
                                editor::jump_to_line(&ctx_hit);
                            }
                        }
                    })
                    .build();
                group_children.push(a_view);
            }
            children.push(
                el("div")
                    .class("hit-group")
                    .children(group_children)
                    .build(),
            );
        }
    }

    let root = el("div").class("search-results").children(children).build();
    ctx.tree_scroll.set(move || root);
}

/// `markText(text, q)` (app.js 3178-3182): erstes Vorkommen (ohne
/// Groß/Klein) als `<mark>` hervorheben.
pub fn mark_text(text: &str, q: &str) -> View {
    if q.is_empty() {
        return View::Text(text.to_string());
    }
    // Kleingeschriebene Zeichenfolge mit Rückverweis auf die
    // Original-Bytebereiche, damit nie mitten in einem Zeichen geschnitten
    // wird (auch bei Zeichen, deren Kleinform mehrere Zeichen hat).
    let mut lower: Vec<char> = Vec::new();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (start, ch) in text.char_indices() {
        let end = start + ch.len_utf8();
        for lc in ch.to_lowercase() {
            lower.push(lc);
            ranges.push((start, end));
        }
    }
    let q_lower: Vec<char> = q.chars().flat_map(|c| c.to_lowercase()).collect();
    if q_lower.is_empty() || q_lower.len() > lower.len() {
        return View::Text(text.to_string());
    }
    let mut found: Option<usize> = None;
    'outer: for start in 0..=(lower.len() - q_lower.len()) {
        for k in 0..q_lower.len() {
            if lower[start + k] != q_lower[k] {
                continue 'outer;
            }
        }
        found = Some(start);
        break;
    }
    let Some(start) = found else {
        return View::Text(text.to_string());
    };
    let start_byte = ranges[start].0;
    let end_byte = ranges[start + q_lower.len() - 1].1;
    fragment(vec![
        View::Text(text[..start_byte].to_string()),
        el("mark")
            .child(text[start_byte..end_byte].to_string())
            .build(),
        View::Text(text[end_byte..].to_string()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen::render_to_string;

    #[test]
    fn mark_text_cases() {
        assert_eq!(
            render_to_string(&mark_text("Hallo Welt", "welt")),
            "Hallo <mark>Welt</mark>"
        );
        assert_eq!(
            render_to_string(&mark_text("Grüße aus München", "MÜNCHEN")),
            "Grüße aus <mark>München</mark>"
        );
        // ß entspricht nicht "ss" (wie JS toLowerCase/indexOf), schneidet aber nie.
        assert_eq!(render_to_string(&mark_text("Straße", "STRASSE")), "Straße");
        assert_eq!(
            render_to_string(&mark_text("Straße", "straße")),
            "<mark>Straße</mark>"
        );
        // Kleinform aus mehreren Zeichen wird ganz markiert.
        assert_eq!(
            render_to_string(&mark_text("\u{130}stanbul", "i\u{307}")),
            "<mark>\u{130}</mark>stanbul"
        );
        assert_eq!(render_to_string(&mark_text("ohne", "")), "ohne");
        assert_eq!(render_to_string(&mark_text("ohne", "x")), "ohne");
    }
}
