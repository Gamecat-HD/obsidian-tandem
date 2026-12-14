//! Papierkorb-Konfliktdialog „Pfad ist belegt“ (app.js 4020-4046:
//! `trashConflict`). Auftrag: P-vault-trash_conflict.

use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::core::task::BoxFut;
use crate::core::util::{basename, dirname, ext_of, strip_ext};
use crate::pages::vault::ctx::VaultCtx;
use crate::pages::vault::util::validate_path;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, prompt, DialogButton, DialogSpec, PromptOpts};
use crate::ui::toast::{toast_opts, ToastKind, ToastOpts};
use lumen::{el, fragment};
use serde_json::{json, Value};
use std::rc::Rc;

/// `trashConflict(f)` (app.js 4020-4046): Dialog mit „Vorhandene öffnen“/
/// „Unter anderem Namen …“, danach `promptDialog` mit `POST spaces/{space}/undelete`
/// als `submit`.
pub async fn trash_conflict(ctx: &VaultCtx, f: Value) {
    let path = f.s("path");
    let id = f.s("id");
    let space = ctx.space.clone();
    let occupant = ctx.entry_by_path(&path);

    // Knöpfe wie im JS (`.filter(Boolean)`): „Vorhandene öffnen“ nur mit Beleger.
    let mut buttons = vec![DialogButton::new("Abbrechen", None, Kind::Tonal)];
    if occupant.is_some() {
        buttons.push(DialogButton::new(
            "Vorhandene öffnen",
            Some("open"),
            Kind::Tonal,
        ));
    }
    buttons.push(DialogButton::new(
        "Unter anderem Namen …",
        Some("rename"),
        Kind::Filled,
    ));

    let body = fragment(vec![
        el("p")
            .child("Unter ")
            .child(el("code").child(path.clone()).build())
            .child(" liegt inzwischen eine andere Datei.")
            .build(),
        el("p")
            .class("dim small")
            .child("Die gelöschte Datei lässt sich unter einem anderen Namen zurückholen.")
            .build(),
    ]);
    let choice =
        open_dialog(DialogSpec::new("Pfad ist belegt", body, buttons)).await;

    if choice.as_deref() == Some("open") {
        if let Some(occ) = occupant {
            crate::router::navigate(&format!(
                "#/vault/{}/{}",
                enc(&space),
                enc(&occ.s("id"))
            ));
        }
        return;
    }
    if choice.as_deref() != Some("rename") {
        return;
    }

    // Namensvorschlag „… (wiederhergestellt)“ bzw. „… (wiederhergestellt N)“.
    let ext = ext_of(&path);
    let base = strip_ext(&basename(&path));
    let dir = dirname(&path);
    let pre = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    let ext_suffix = if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    };
    let mut suggestion = format!("{pre}{base} (wiederhergestellt){ext_suffix}");
    let mut i = 2;
    while ctx.entry_by_path(&suggestion).is_some() && i < 100 {
        suggestion = format!("{pre}{base} (wiederhergestellt {i}){ext_suffix}");
        i += 1;
    }

    let ctx_validate = ctx.clone();
    let ext_validate = ext.clone();
    let space_submit = space.clone();
    let id_submit = id.clone();
    let p = prompt(
        "Unter anderem Namen wiederherstellen",
        PromptOpts {
            label: "Neuer Pfad".to_string(),
            value: suggestion,
            mono: true,
            select_base: true,
            ok_label: Some("Wiederherstellen".to_string()),
            validate: Some(Rc::new(move |v: &str| {
                validate_path(v)
                    .or_else(|| {
                        if ctx_validate.entry_by_path(v).is_some() {
                            Some("Dieser Pfad ist auch belegt.".to_string())
                        } else {
                            None
                        }
                    })
                    .or_else(|| {
                        if ext_of(v) != ext_validate {
                            Some(format!("Die Endung muss „.{ext_validate}“ bleiben."))
                        } else {
                            None
                        }
                    })
            })),
            submit: Some(Rc::new(move |v: String| -> BoxFut<Result<(), String>> {
                let space = space_submit.clone();
                let id = id_submit.clone();
                Box::pin(async move {
                    // JS-`submit` ruft `api(... quiet:true)` ohne `expect`;
                    // Fehler erscheinen als `ex.message` im Dialog, kein Toast.
                    api(
                        &format!("spaces/{}/undelete", enc(&space)),
                        Opts {
                            method: Method::Post,
                            body: Some(json!({ "doc": id, "path": v })),
                            quiet: true,
                            ..Default::default()
                        },
                    )
                    .await
                    .map(|_| ())
                    .map_err(|e| e.message)
                })
            })),
            ..Default::default()
        },
    )
    .await;

    let Some(p) = p else {
        return;
    };
    ctx.trash_conflicts.borrow_mut().remove(&id);
    toast_opts(
        &format!("Als „{}“ wiederhergestellt", basename(&p)),
        ToastKind::Ok,
        ToastOpts {
            href: Some(format!("#/vault/{}/{}", enc(&space), enc(&id))),
            ..Default::default()
        },
    );
}
