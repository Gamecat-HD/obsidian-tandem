//! Ergebnis nach dem Wiederherstellen (app.js 5688-5751):
//! afterRestore, renderResult, recreateVault.
use super::ctx::{BackupCtx, RestoreResultState};
use super::detail;
use crate::core::dom;
use crate::core::fmt::{fmt_num, plural};
use crate::core::http::{api, enc, post, Opts};
use crate::core::json::J;
use crate::shared::backup_state::backup_title;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use crate::ui::dialog::confirm;
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{table, th, TableOpts};
use lumen::{el, fragment, text, View};
use serde_json::{json, Value};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

/// JS `Number(res.restored) || 0` für sinnvolle Werte: endlich und > 0.
fn restored_count(res: &Value) -> f64 {
    let v = res.f("restored");
    if v.is_finite() && v > 0.0 {
        v
    } else {
        0.0
    }
}

/// Nach dem Wiederherstellen: Ergebnis merken, Liste neu laden, Hinweis und
/// Toast zeigen (JS 5688-5705).
pub async fn after_restore(ctx: Rc<BackupCtx>, res: Value, entries: Vec<Value>) {
    ctx.sel.borrow_mut().clear();
    ctx.cache_clear();
    let skipped = res.a("skipped");
    *ctx.result.borrow_mut() = Some(RestoreResultState {
        res: res.clone(),
        entries: entries.clone(),
        skipped: skipped.clone(),
        again: 0,
    });
    detail::load_files(ctx.clone()).await;
    // Seitdem schon wieder bearbeitet? (JS 5695)
    let files = ctx
        .data
        .borrow()
        .as_ref()
        .map(|d| d.files.clone())
        .unwrap_or_default();
    let again = entries
        .iter()
        .filter(|e| !skipped.iter().any(|s| s.s("path") == e.s("path")))
        .filter(|e| {
            files
                .iter()
                .any(|f| f.s("id") == e.s("id") && f.s("status") != "same")
        })
        .count();
    if let Some(r) = ctx.result.borrow_mut().as_mut() {
        r.again = again;
    }
    render_result(&ctx);
    let n = restored_count(&res);
    if !skipped.is_empty() {
        toast(
            &format!(
                "{} wiederhergestellt, {} übersprungen",
                fmt_num(n),
                fmt_num(skipped.len() as f64)
            ),
            ToastKind::Error,
        );
    } else if n > 0.0 {
        toast(
            &format!("{} wiederhergestellt", plural(n, "Datei", "Dateien")),
            ToastKind::Ok,
        );
    } else {
        toast("Nichts zu ändern", ToastKind::Ok);
    }
    // Fokus auf den Ergebnis-Hinweis (JS `.focus()`).
    if let Some(note) = dom::query(".bk-result .result-note") {
        if let Ok(el) = note.dyn_into::<HtmlElement>() {
            dom::focus_el(&el, false);
        }
    }
    // Sicherheitskopie ist eine neue Sicherung → Liste für Kopf/Löschen auffrischen.
    if let Ok(r) = api(
        "backups",
        Opts {
            quiet: true,
            ..Default::default()
        },
    )
    .await
    {
        *ctx.all.borrow_mut() = r.a("backups");
    }
}

/// Grund eines übersprungenen Eintrags (JS 5721-5729): bei belegtem Pfad
/// Link auf die heute dort liegende Datei, sonst der Grundtext.
fn reason_view(s: &Value, live: &[Value], added: &[Value], space: &str) -> View {
    let reason = s.s("reason");
    // Muster ^Pfad belegt \(heute andere Datei, ([^)]+)\)$ ohne Regex.
    if let Some(rest) = reason.strip_prefix("Pfad belegt (heute andere Datei, ") {
        if let Some(id) = rest.strip_suffix(')') {
            if !id.is_empty() && !id.contains(')') {
                let occ = live
                    .iter()
                    .find(|f| f.s("id") == id)
                    .or_else(|| added.iter().find(|f| f.s("id") == id));
                return match occ {
                    Some(occ) => fragment(vec![
                        text("Unter diesem Pfad liegt heute eine andere Datei: "),
                        el("a")
                            .attr(
                                "href",
                                format!("#/vault/{}/{}", enc(space), enc(&occ.s("id"))),
                            )
                            .child(occ.s("path"))
                            .build(),
                    ]),
                    None => text(reason),
                };
            }
        }
    }
    if reason.contains("Anhangs fehlt") {
        return text(format!("{} (z. B. mit dem Vault gelöscht)", reason));
    }
    text(reason)
}

/// Ergebnis-Hinweis im `ctx.result_box` zeichnen (JS 5707-5735).
pub fn render_result(ctx: &Rc<BackupCtx>) {
    let result = ctx.result.borrow().clone();
    let data = ctx.data.borrow().clone();
    let (Some(r), Some(data)) = (result, data) else {
        ctx.result_box.clear();
        return;
    };
    let res = r.res.clone();
    let skipped = r.skipped.clone();
    let n = restored_count(&res);
    let live = ctx.live_files.borrow().clone();
    let added = data.added.clone();
    let space = ctx.space_id().unwrap_or_default();
    let info = ctx.info_obj();

    let ctx_close = ctx.clone();
    let close_btn = Btn::new("×").view_opts(
        Kind::Text,
        BtnOpts {
            small: true,
            icon: true,
            aria_label: Some("Hinweis schließen".to_string()),
            ..Default::default()
        },
        move || {
            *ctx_close.result.borrow_mut() = None;
            render_result(&ctx_close);
        },
    );

    let safety_link = res.so("safety").map(|safety| {
        el("a")
            .attr(
                "href",
                format!("#/backups/{}/{}", enc(&safety), enc(&space)),
            )
            .child("Sicherheitskopie ansehen")
            .build()
    });

    let mut parts: Vec<View> = Vec::new();
    if n > 0.0 {
        parts.push(
            el("strong")
                .child(format!(
                    "{} wiederhergestellt",
                    plural(n, "Datei", "Dateien")
                ))
                .build(),
        );
        parts.push(text(format!(" aus „{}“.", backup_title(&info))));
    } else {
        parts.push(el("strong").child("Nichts zu ändern").build());
        parts.push(text(" – die Dateien entsprachen bereits der Sicherung."));
    }
    let trashed = res.f("trashed");
    if trashed > 0.0 {
        parts.push(text(" "));
        parts.push(text(format!(
            "{} in den ",
            plural(trashed, "neue Datei", "neue Dateien")
        )));
        parts.push(
            el("a")
                .attr("href", format!("#/vault/{}/_trash", enc(&space)))
                .child("Papierkorb")
                .build(),
        );
        parts.push(text(" gelegt."));
    }
    if r.again > 0 {
        parts.push(text(" "));
        parts.push(text(format!(
            "{} seitdem schon wieder bearbeitet.",
            plural(r.again as f64, "Datei wurde", "Dateien wurden")
        )));
    }

    let mut p_children = parts;
    if let Some(safety) = safety_link {
        p_children.push(text(
            " Den vorherigen Stand hält die Sicherheitskopie fest: ",
        ));
        p_children.push(safety);
        p_children.push(text("."));
    }
    let head = el("div")
        .class("rn-head")
        .child(el("p").children(p_children).build())
        .child(close_btn)
        .build();

    let mut note_children: Vec<View> = vec![head];
    if !skipped.is_empty() {
        let rows: Vec<View> = skipped
            .iter()
            .map(|s| {
                el("tr")
                    .child(el("td").class("path").child(s.s("path")).build())
                    .child(
                        el("td")
                            .child(reason_view(s, &live, &added, &space))
                            .build(),
                    )
                    .build()
            })
            .collect();
        note_children.push(table(
            vec![th("Übersprungen"), th("Grund")],
            rows,
            TableOpts {
                caption: Some("Übersprungene Dateien".to_string()),
                ..Default::default()
            },
        ));
        if skipped
            .iter()
            .any(|s| s.s("reason").contains("Pfad belegt"))
        {
            note_children.push(
                el("p")
                    .class("small")
                    .child("Tipp: Die belegende Datei im Vault umbenennen und dann erneut wiederherstellen.")
                    .build(),
            );
        }
    }

    let note_class = if skipped.is_empty() {
        "result-note"
    } else {
        "warn-note result-note"
    };
    let view = el("div")
        .class(note_class)
        .attr("role", "status")
        .attr("tabindex", "-1")
        .children(note_children)
        .build();
    ctx.result_box.set(|| view);
}

/// Gelöschten Vault neu anlegen und wiederherstellen (JS 5737-5751).
pub async fn recreate_vault(ctx: Rc<BackupCtx>, btn: Btn, sp: Value) {
    let sp_id = sp.s("id");
    let sp_name = sp.s("name");
    let display_name = if sp_name.is_empty() {
        sp_id.clone()
    } else {
        sp_name.clone()
    };
    let ok = confirm(
        "Vault wiederherstellen",
        &format!(
            "Legt den Vault „{}“ mit dem Namen „{}“ neu an und stellt alle {} Dateien aus dieser Sicherung wieder her. Mitglieder werden nicht wiederhergestellt – bitte danach unter „Mitglieder“ zuweisen.",
            sp_id, display_name, fmt_num(sp.f("files"))
        ),
        "Anlegen und wiederherstellen",
        false,
    )
    .await;
    if !ok {
        return;
    }
    let sp_id_busy = sp_id.clone();
    let body_name = if sp_name.is_empty() {
        sp_id.clone()
    } else {
        sp_name.clone()
    };
    btn.busy(Some("Stelle wieder her …"), async move {
        // Vault neu anlegen; Fehler zeigt api als Toast (JS try/catch return).
        if post(
            "spaces",
            json!({ "id": sp_id_busy.clone(), "name": body_name }),
        )
        .await
        .is_err()
        {
            return;
        }
        let r = match post(
            &format!("backups/{}/restore", enc(&ctx.name)),
            json!({ "space": sp_id_busy.clone(), "all": true }),
        )
        .await
        {
            Ok(r) => r,
            Err(_) => return,
        };
        // JS: loadSpaces(false).catch(() => bisherige Liste + neuer Eintrag).
        // try_load_spaces unterscheidet Fehler von einer erfolgreichen
        // leeren Liste: nur bei Err den JS-Fallback selbst nachbauen.
        let l = match crate::state::try_load_spaces(false).await {
            Ok(l) => l,
            Err(_) => {
                let mut cur = ctx.live.borrow().clone();
                if !cur.iter().any(|x| x.s("id") == sp_id_busy) {
                    cur.push(json!({ "id": sp_id_busy.clone(), "name": sp_name }));
                }
                cur
            }
        };
        *ctx.live.borrow_mut() = l;
        let r_obj = if r.is_null() { json!({}) } else { r };
        let entries = ctx
            .data
            .borrow()
            .as_ref()
            .map(|d| d.files.clone())
            .unwrap_or_default();
        let skipped = r_obj.a("skipped");
        *ctx.result.borrow_mut() = Some(RestoreResultState {
            res: r_obj.clone(),
            entries,
            skipped,
            again: 0,
        });
        detail::render_tabs(&ctx);
        detail::load_files(ctx.clone()).await;
        render_result(&ctx);
        // Mitglieder-Link per DOM anhängen: render_result hat den Knoten
        // über die Region gerade neu gebaut (JS 5748).
        if let Some(note) = dom::query(".bk-result .result-note") {
            let doc = dom::document();
            if let (Ok(p), Ok(a)) = (doc.create_element("p"), doc.create_element("a")) {
                let _ = a.set_attribute("href", &format!("#/vault/{}/_members", enc(&sp_id_busy)));
                a.set_text_content(Some("Mitglieder zuweisen"));
                let _ = p.append_child(&a);
                let _ = note.append_child(&p);
            }
        }
        toast("Vault wiederhergestellt", ToastKind::Ok);
    })
    .await;
}
