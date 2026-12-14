//! Datei- und Ordneraktionen (app.js 3539-3613: `moveFile`, `deleteFile`,
//! `freePath`, `newNote`, `moveFolder`, `deleteFolder`).
//! Auftrag: P-vault-actions.

use crate::core::fmt::plural;
use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::core::prefs::write_pref;
use crate::pages::vault::ctx::{DocRef, VaultCtx};
use crate::pages::vault::doc::refresh_path;
use crate::pages::vault::load::{load_files, update_title};
use crate::pages::vault::nav::close_editor;
use crate::pages::vault::util::validate_path;
use crate::router::navigate;
use crate::ui::dialog::{confirm_view, prompt, PromptOpts};
use crate::ui::toast::{toast, toast_opts, ToastKind, ToastOpts};
use lumen::{el, fragment, View};
use serde_json::json;
use std::rc::Rc;

/// Pfad wie in `newNote`: ohne `.md`/`.txt`-Endung wird „.md“ angehängt.
fn note_full_path(v: &str) -> String {
    let lower = v.to_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".txt") {
        v.to_string()
    } else {
        format!("{v}.md")
    }
}

/// `moveFile(d)` (app.js 3539-3549): Pfad-Dialog, `POST spaces/{space}/move`,
/// Toast „Verschoben“, Kopfpfad aktualisieren, Dateien neu laden.
pub async fn move_file(ctx: &VaultCtx, d: DocRef) {
    let ctx_v = ctx.clone();
    let d_path_v = d.path.clone();
    let to = prompt(
        "Umbenennen / Verschieben",
        PromptOpts {
            label: "Neuer Pfad".to_string(),
            value: d.path.clone(),
            mono: true,
            ok_label: Some("Verschieben".to_string()),
            select_base: true,
            validate: Some(Rc::new(move |v| {
                validate_path(v).or_else(|| {
                    if v != d_path_v && ctx_v.entry_by_path(v).is_some() {
                        Some("Dieser Pfad ist schon belegt.".to_string())
                    } else {
                        None
                    }
                })
            })),
            ..Default::default()
        },
    )
    .await;
    if !ctx.alive.get() {
        return;
    }
    let Some(to) = to else {
        return;
    };
    if to == d.path {
        return;
    }
    let space_enc = enc(&ctx.space);
    match api(
        &format!("spaces/{space_enc}/move"),
        Opts {
            method: Method::Post,
            body: Some(json!({ "from": d.path, "to": to })),
            ..Default::default()
        },
    )
    .await
    {
        Ok(_) => {
            if !ctx.alive.get() {
                return;
            }
            toast("Verschoben", ToastKind::Ok);
            let is_current = ctx
                .current_doc()
                .map(|cur| cur.id == d.id)
                .unwrap_or(false);
            if is_current {
                {
                    let mut guard = ctx.doc.borrow_mut();
                    if let Some(cur) = guard.as_mut() {
                        cur.path = to.clone();
                    }
                }
                refresh_path(ctx);
            }
            load_files(ctx).await;
            if !ctx.alive.get() {
                return;
            }
            update_title(ctx);
        }
        Err(_) => {}
    }
}

/// `deleteFile(d)` (app.js 3551-3564): Bestätigung (mit geöffneten Geräten),
/// `POST spaces/{space}/delete`, Toast mit Papierkorb-Link, ggf. Editor zu,
/// Dateien laden, zur Vault-Startseite navigieren.
pub async fn delete_file(ctx: &VaultCtx, d: DocRef) {
    let mut open: Vec<String> = Vec::new();
    for o in ctx.online_in_doc(&d.id) {
        let name = o.s("name");
        let label = if name.is_empty() { o.s("user") } else { name };
        if !open.contains(&label) {
            open.push(label);
        }
    }
    let mut parts: Vec<View> = vec![el("p")
        .child(el("code").child(d.path.clone()).build())
        .child(" kommt in den Papierkorb und lässt sich von dort wiederherstellen. Verbundene Geräte löschen die Datei sofort.")
        .build()];
    if !open.is_empty() {
        parts.push(
            el("p")
                .class("warn-note")
                .child(format!("Gerade geöffnet bei {}.", open.join(" und ")))
                .build(),
        );
    }
    let ok = confirm_view("Datei löschen", fragment(parts), "Löschen", true).await;
    if !ctx.alive.get() {
        return;
    }
    if !ok {
        return;
    }
    let space_enc = enc(&ctx.space);
    match api(
        &format!("spaces/{space_enc}/delete"),
        Opts {
            method: Method::Post,
            body: Some(json!({ "path": d.path })),
            ..Default::default()
        },
    )
    .await
    {
        Ok(_) => {
            if !ctx.alive.get() {
                return;
            }
            toast_opts(
                "In den Papierkorb verschoben",
                ToastKind::Ok,
                ToastOpts {
                    href: Some(format!("#/vault/{space_enc}/_trash")),
                    link_text: Some("Papierkorb".to_string()),
                    ..Default::default()
                },
            );
            let is_current = ctx
                .current_doc()
                .map(|cur| cur.id == d.id)
                .unwrap_or(false);
            if is_current {
                close_editor(ctx);
            }
            load_files(ctx).await;
            if !ctx.alive.get() {
                return;
            }
            navigate(&format!("#/vault/{space_enc}"));
        }
        Err(_) => {}
    }
}

/// `freePath(folder, base, ext)` (app.js 3566-3571): freien Pfad
/// `{base}.{ext}` / `{base} {i}.{ext}` finden.
pub fn free_path(ctx: &VaultCtx, folder: &str, base: &str, ext: &str) -> String {
    let pre = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    let mut p = format!("{pre}{base}.{ext}");
    let mut i = 1;
    while ctx.entry_by_path(&p).is_some() && i < 1000 {
        p = format!("{pre}{base} {i}.{ext}");
        i += 1;
    }
    p
}

/// `newNote(folder)` (app.js 3573-3587): Pfad-Dialog, `POST spaces/{space}/files`
/// mit `{path, text: ""}`, Toast „Notiz angelegt“, Dateien laden, `vault.mode`
/// auf "edit" und zur neuen Datei navigieren.
pub async fn new_note(ctx: &VaultCtx, folder: &str) {
    let ctx_v = ctx.clone();
    let p = prompt(
        "Neue Notiz",
        PromptOpts {
            label: "Pfad".to_string(),
            value: free_path(ctx, folder, "Unbenannt", "md"),
            mono: true,
            ok_label: Some("Anlegen".to_string()),
            select_base: true,
            hint: Some("Ohne Endung wird „.md“ angehängt.".to_string()),
            validate: Some(Rc::new(move |v| {
                let full = note_full_path(v);
                validate_path(&full).or_else(|| {
                    if ctx_v.entry_by_path(&full).is_some() {
                        Some("Dieser Pfad ist schon belegt.".to_string())
                    } else {
                        None
                    }
                })
            })),
            ..Default::default()
        },
    )
    .await;
    if !ctx.alive.get() {
        return;
    }
    let Some(p) = p else {
        return;
    };
    let full = note_full_path(&p);
    let space_enc = enc(&ctx.space);
    match api(
        &format!("spaces/{space_enc}/files"),
        Opts {
            method: Method::Post,
            body: Some(json!({ "path": full, "text": "" })),
            ..Default::default()
        },
    )
    .await
    {
        Ok(r) => {
            if !ctx.alive.get() {
                return;
            }
            toast("Notiz angelegt", ToastKind::Ok);
            load_files(ctx).await;
            if !ctx.alive.get() {
                return;
            }
            let id = r.s("id");
            if !id.is_empty() {
                write_pref("vault.mode", "edit");
                navigate(&format!("#/vault/{space_enc}/{}", enc(&id)));
            }
        }
        Err(_) => {}
    }
}

/// `moveFolder(folder)` (app.js 3589-3599): Ordnerpfad-Dialog,
/// `POST spaces/{space}/move`, Toast „N Dateien verschoben“, Ordner aufklappen,
/// Dateien laden, ggf. Kopfpfad aktualisieren.
pub async fn move_folder(ctx: &VaultCtx, folder: &str) {
    let to = prompt(
        "Ordner umbenennen / verschieben",
        PromptOpts {
            label: "Neuer Ordnerpfad".to_string(),
            value: folder.to_string(),
            mono: true,
            ok_label: Some("Verschieben".to_string()),
            validate: Some(Rc::new(validate_path)),
            ..Default::default()
        },
    )
    .await;
    if !ctx.alive.get() {
        return;
    }
    let Some(to) = to else {
        return;
    };
    if to == folder {
        return;
    }
    let space_enc = enc(&ctx.space);
    match api(
        &format!("spaces/{space_enc}/move"),
        Opts {
            method: Method::Post,
            body: Some(json!({ "from": folder, "to": to })),
            ..Default::default()
        },
    )
    .await
    {
        Ok(r) => {
            if !ctx.alive.get() {
                return;
            }
            let moved = if r.has("moved") { r.f("moved") } else { 0.0 };
            toast(
                &format!("{} verschoben", plural(moved, "Datei", "Dateien")),
                ToastKind::Ok,
            );
            ctx.expanded.borrow_mut().insert(to.clone());
            load_files(ctx).await;
            if !ctx.alive.get() {
                return;
            }
            if let Some(cur_doc) = ctx.current_doc() {
                if let Some(e) = ctx.entry_by_id(&cur_doc.id) {
                    let new_path = e.s("path");
                    {
                        let mut guard = ctx.doc.borrow_mut();
                        if let Some(cur) = guard.as_mut() {
                            cur.path = new_path;
                        }
                    }
                    refresh_path(ctx);
                }
            }
        }
        Err(_) => {}
    }
}

/// `deleteFolder(folder)` (app.js 3601-3613): Bestätigung mit Dateizahl,
/// `POST spaces/{space}/delete`, Toast mit Papierkorb-Link, ggf. Editor zu,
/// Dateien laden, zur Vault-Startseite navigieren.
pub async fn delete_folder(ctx: &VaultCtx, folder: &str) {
    let prefix = format!("{folder}/");
    let n = ctx
        .live_files()
        .iter()
        .filter(|f| f.s("path").starts_with(&prefix))
        .count() as f64;
    let body = fragment(vec![el("p")
        .child("Der Ordner ")
        .child(el("code").child(folder.to_string()).build())
        .child(format!(
            " mit {} kommt in den Papierkorb.",
            plural(n, "Datei", "Dateien")
        ))
        .build()]);
    let ok = confirm_view("Ordner löschen", body, "Löschen", true).await;
    if !ctx.alive.get() {
        return;
    }
    if !ok {
        return;
    }
    let space_enc = enc(&ctx.space);
    match api(
        &format!("spaces/{space_enc}/delete"),
        Opts {
            method: Method::Post,
            body: Some(json!({ "path": folder })),
            ..Default::default()
        },
    )
    .await
    {
        Ok(r) => {
            if !ctx.alive.get() {
                return;
            }
            let count = if r.has("deleted") { r.f("deleted") } else { n };
            toast_opts(
                &format!(
                    "{} in den Papierkorb verschoben",
                    plural(count, "Datei", "Dateien")
                ),
                ToastKind::Ok,
                ToastOpts {
                    href: Some(format!("#/vault/{space_enc}/_trash")),
                    link_text: Some("Papierkorb".to_string()),
                    ..Default::default()
                },
            );
            let inside = ctx
                .current_doc()
                .map(|cur| cur.path.starts_with(&prefix))
                .unwrap_or(false);
            if inside {
                close_editor(ctx);
            }
            load_files(ctx).await;
            if !ctx.alive.get() {
                return;
            }
            if inside {
                navigate(&format!("#/vault/{space_enc}"));
            }
        }
        Err(_) => {}
    }
}
