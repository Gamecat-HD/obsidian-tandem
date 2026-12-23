//! Konfliktdialog beim Speichern (app.js 3439-3474: `conflictDialog`).
//! Auftrag: P-vault-conflict.

use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::core::region::Region;
use crate::pages::vault::ctx::{EditorState, VaultCtx};
use crate::shared::diff::{diff_view, line_diff};
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::toast::{toast, ToastKind};
use lumivy::{fragment, signal, view};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// `conflictDialog(ed, mine, server, adopt)` (app.js 3440-3474): zeigt den
/// Diff (Serverstand vs. eigener Text), erlaubt Verwerfen, erneutes
/// Überschreiben (409 aktualisiert den Vergleich) oder Weiterbearbeiten.
/// `adopt` übernimmt Servertext in den Editor.
pub async fn conflict_dialog(
    ctx: &VaultCtx,
    ed: Rc<EditorState>,
    mine: String,
    server: Value,
    adopt: Rc<dyn Fn(String)>,
) -> bool {
    let theirs: Rc<RefCell<String>> = Rc::new(RefCell::new(
        server
            .get("text")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_default(),
    ));
    let new_version: Rc<RefCell<Value>> = Rc::new(RefCell::new(
        server.get("version").cloned().unwrap_or(Value::Null),
    ));
    let space = ctx.space.clone();

    let diff_region = Region::new();
    // Anfangszustand wie beim ersten `paint` (kein Aufblitzen eines
    // fälschlich aktiven Überschreiben-Knopfs vor `on_open`).
    let over_hidden = signal({
        let t = theirs.borrow().clone();
        !line_diff(&t, &mine).iter().any(|o| o.0 == '-')
    });

    // `paint` malt Diff neu und setzt den Überschreiben-Knopf: ausblenden,
    // wenn es keine entfernte Zeile gibt (JS: `overBtn.hidden`).
    let paint: Rc<dyn Fn()> = {
        let theirs_p = theirs.clone();
        let region_p = diff_region.clone();
        let hidden_p = over_hidden;
        let mine_p = mine.clone();
        Rc::new(move || {
            let t = theirs_p.borrow().clone();
            let has_minus = line_diff(&t, &mine_p).iter().any(|o| o.0 == '-');
            region_p.set_view(diff_view(&t, &mine_p));
            hidden_p.set(!has_minus);
        })
    };

    let legend = view! {
        <div class="diff-legend">
            <span class="del">"− wird entfernt (von anderen geschrieben)"</span>
            <span class="add">"+ deine Änderungen"</span>
        </div>
    };
    let body = fragment(vec![
        view! {
            <p>"Jemand hat inzwischen an denselben Stellen geschrieben, deshalb ließ sich nicht automatisch zusammenführen."</p>
        },
        legend,
        diff_region.view(),
    ]);

    let discard_button = DialogButton::new("Meine Änderungen verwerfen", None, Kind::Tonal)
        .on_click({
            let ed_d = ed.clone();
            let nv_d = new_version.clone();
            let th_d = theirs.clone();
            let adopt_d = adopt.clone();
            move |ctl: DialogCtl| {
                let ed_d = ed_d.clone();
                let nv_d = nv_d.clone();
                let th_d = th_d.clone();
                let adopt_d = adopt_d.clone();
                Box::pin(async move {
                    *ed_d.version.borrow_mut() = nv_d.borrow().clone();
                    let t = th_d.borrow().clone();
                    adopt_d(t);
                    ctl.close(Some("true".to_string()));
                    toast("Stand vom Server übernommen", ToastKind::Info);
                })
            }
        });

    let over_button = DialogButton::new("Trotzdem überschreiben", None, Kind::DangerFilled)
        .busy_label("Speichere …")
        .hidden(over_hidden)
        .on_click({
            let ed_o = ed.clone();
            let mine_o = mine.clone();
            let theirs_o = theirs.clone();
            let nv_o = new_version.clone();
            let paint_o = paint.clone();
            let adopt_o = adopt.clone();
            let space_o = space.clone();
            move |ctl: DialogCtl| {
                let ed_o = ed_o.clone();
                let mine_o = mine_o.clone();
                let theirs_o = theirs_o.clone();
                let nv_o = nv_o.clone();
                let paint_o = paint_o.clone();
                let adopt_o = adopt_o.clone();
                let space_o = space_o.clone();
                Box::pin(async move {
                    let version_snapshot = nv_o.borrow().clone();
                    let theirs_snapshot = theirs_o.borrow().clone();
                    let path = format!("spaces/{}/docs/{}", enc(&space_o), enc(&ed_o.id));
                    let req_body = json!({
                        "text": mine_o.clone(),
                        "version": version_snapshot.clone(),
                        "base": theirs_snapshot,
                    });
                    match api(
                        &path,
                        Opts {
                            method: Method::Put,
                            body: Some(req_body),
                            expect: vec![409],
                            ..Default::default()
                        },
                    )
                    .await
                    {
                        Ok(r) => {
                            let version = r
                                .get("version")
                                .cloned()
                                .unwrap_or_else(|| version_snapshot.clone());
                            *ed_o.version.borrow_mut() = version;
                            let merged_text = if r.b("merged") {
                                r.get("text")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string)
                            } else {
                                None
                            };
                            match merged_text {
                                Some(text) => adopt_o(text),
                                None => {
                                    *ed_o.saved.borrow_mut() = mine_o.clone();
                                    adopt_o(mine_o.clone());
                                }
                            }
                            ctl.close(Some("true".to_string()));
                            toast("Gespeichert", ToastKind::Ok);
                        }
                        Err(ex) => {
                            if ex.status == 409 {
                                if let Some(text) =
                                    ex.data.get("text").and_then(|v| v.as_str())
                                {
                                    *theirs_o.borrow_mut() = text.to_string();
                                }
                                *nv_o.borrow_mut() = ex.data
                                    .get("version")
                                    .cloned()
                                    .unwrap_or(Value::Null);
                                paint_o();
                                toast(
                                    "Inzwischen erneut geändert – Vergleich aktualisiert.",
                                    ToastKind::Error,
                                );
                            }
                            // Andere Fehler: Toast kam aus `api()`; Dialog bleibt offen.
                        }
                    }
                })
            }
        });

    let buttons = vec![
        DialogButton::new("Weiter bearbeiten", Some("false"), Kind::Tonal),
        discard_button,
        over_button,
    ];
    let mut spec = DialogSpec::new("Konflikt beim Speichern", body, buttons);
    spec.wide = true;
    spec.cancel_value = Some("false".to_string());
    spec.on_open = Some(Box::new({
        let paint_open = paint.clone();
        move |_ctl: DialogCtl| paint_open()
    }));
    let result = open_dialog(spec).await;
    matches!(result.as_deref(), Some("true"))
}
