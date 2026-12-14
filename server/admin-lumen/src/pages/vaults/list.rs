//! Vaults-Tabelle (app.js 1449-1472, `renderVaultList` inkl. Zeilen).
//! Auftrag: P-vaults-list.
use crate::core::fmt::{fmt_bytes, fmt_num, fmt_rel, plural, to_ms};
use crate::core::http::enc;
use crate::core::json::J;
use crate::pages::vaults::actions::vault_menu;
use crate::pages::vaults::ctx::{self, ChangeCb, MenuActions, VaultListCtx};
use crate::ui::btn::{button, Kind};
use crate::ui::menu::{menu_button, MenuBtnOpts};
use crate::ui::page::empty_el;
use crate::ui::widgets::{e2ee_badge, name_with_id, table, time_el, TableOpts, Th, TimeOpts};
use lumen::{el, View};
use serde_json::Value;
use std::rc::Rc;

/// Tabelle aller Vaults bzw. Leerzustand ("Noch keine Vaults." mit
/// Knopf über `on_create`, wie JS `createBtn.click()` im Leerzustand).
pub fn render_list(rows: &[Value], ctx: &VaultListCtx, on_create: Rc<dyn Fn()>) -> View {
    if rows.is_empty() {
        let cb = on_create;
        return empty_el(
            "Noch keine Vaults.",
            Some(button("Neuer Vault", Kind::Tonal, move || cb())),
        );
    }
    let headers = vec![
        th("Vault", None),
        th("Mitglieder", None),
        th("Dateien", Some("num hide-sm")),
        th("Anhänge", Some("num hide-sm")),
        th("Letzte Änderung", Some("hide-sm")),
        th("Geräte online", Some("num hide-sm")),
        th("", Some("actions")),
    ];
    let cells: Vec<View> = rows.iter().map(|s| render_row(s, ctx)).collect();
    table(
        headers,
        cells,
        TableOpts {
            caption: Some("Vaults".to_string()),
            class: Some("vaults".to_string()),
            ..TableOpts::default()
        },
    )
}

/// Eine Tabellenzeile (`<tr data-key=id>`).
pub fn render_row(s: &Value, ctx: &VaultListCtx) -> View {
    let id = ctx::space_id(s);
    let label = ctx::space_label(s);
    let st = s.o("stats");
    let members = ctx::space_members(s);
    let docs = st.f("docs");
    let updated = st.f("updated");
    let blobs = st.f("blobs");
    let blob_bytes = st.f("blobBytes");
    let online = s.f("online");
    let online0 = if online.is_nan() { 0.0 } else { online };

    let vault_href = format!("#/vault/{}", enc(&id));
    let members_href = format!("#/vault/{}/_members", enc(&id));

    // 1. Name, E2EE-Badge und Kurzinfo (schmale Ansicht)
    let updated_text = if updated != 0.0 && !updated.is_nan() {
        fmt_rel(updated)
    } else {
        "noch nie geändert".to_string()
    };
    let sub = format!(
        "{} · {}",
        plural(docs, "Datei", "Dateien"),
        updated_text
    );
    let name_cell = el("td")
        .child(
            el("a")
                .class("row-link")
                .attr("href", vault_href.clone())
                .child(name_with_id(&label, &id))
                .build(),
        )
        .child_opt(e2ee_badge(s, None))
        .child(el("div").class("dim").class("small").class("show-sm").child(sub).build())
        .build();

    // 2. Mitglieder oder Warnlink
    let members_inner: View = if !members.is_empty() {
        el("span")
            .class("members-cell")
            .child(crate::pages::vaults::member_chips::member_chips(&members, 3))
            .child(
                el("a")
                    .class("manage")
                    .attr("href", members_href.clone())
                    .attr(
                        "aria-label",
                        format!("Mitglieder von {label} verwalten"),
                    )
                    .child("Verwalten")
                    .build(),
            )
            .build()
    } else {
        el("a")
            .class("warn-link")
            .attr("href", members_href.clone())
            .child("Niemand – Mitglied hinzufügen")
            .build()
    };
    let members_cell = el("td").child(members_inner).build();

    // 3. Dateien
    let docs_cell = el("td")
        .class("num")
        .class("hide-sm")
        .child(fmt_num(docs))
        .build();

    // 4. Anhänge
    let blobs_text = if blobs > 0.0 {
        format!("{} · {}", fmt_num(blobs), fmt_bytes(blob_bytes))
    } else {
        "–".to_string()
    };
    let blobs_cell = el("td")
        .class("num")
        .class("hide-sm")
        .child(blobs_text)
        .build();

    // 5. Letzte Änderung (JS `timeEl(updated, { none: "noch nie" })`)
    let time_view = if to_ms(updated).is_nan() {
        el("span").class("dim").child("noch nie").build()
    } else {
        time_el(
            updated,
            TimeOpts {
                rel: true,
                ..TimeOpts::default()
            },
        )
    };
    let time_cell = el("td").class("hide-sm").child(time_view).build();

    // 6. Geräte online
    let online_title = plural(online0, "Gerät verbunden", "Geräte verbunden");
    let online_text = if online > 0.0 {
        fmt_num(online)
    } else {
        "–".to_string()
    };
    let online_cell = el("td")
        .class("num")
        .class("hide-sm")
        .attr("title", online_title)
        .child(online_text)
        .build();

    // 7. Aktionsmenü
    let ctx2 = ctx.clone();
    let on_change: ChangeCb = Rc::new(move |key: Option<String>| {
        let ctx = ctx2.clone();
        Box::pin(async move {
            ctx.reload(key).await;
        })
    });
    let s_menu = s.clone();
    let menu = menu_button(
        &format!("Aktionen für {label}"),
        move || {
            vault_menu(
                s_menu.clone(),
                MenuActions {
                    on_change: Some(on_change.clone()),
                    on_delete: None,
                },
            )
        },
        MenuBtnOpts::default(),
    );
    let actions_cell = el("td").class("actions").child(menu).build();

    el("tr")
        .attr("data-key", id)
        .child(name_cell)
        .child(members_cell)
        .child(docs_cell)
        .child(blobs_cell)
        .child(time_cell)
        .child(online_cell)
        .child(actions_cell)
        .build()
}

fn th(text: &str, class: Option<&str>) -> Th {
    Th {
        text: text.to_string(),
        class: class.map(|c| c.to_string()),
        sr: None,
    }
}
