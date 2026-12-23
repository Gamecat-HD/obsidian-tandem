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
use lumivy::{view, View};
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
    let name_cell = view! {
        <td>
            <a class="row-link" href={vault_href.clone()}>{name_with_id(&label, &id)}</a>
            {e2ee_badge(s, None)}
            <div class="dim small show-sm">{sub}</div>
        </td>
    };

    // 2. Mitglieder oder Warnlink
    let members_inner: View = if !members.is_empty() {
        view! {
            <span class="members-cell">
                {crate::pages::vaults::member_chips::member_chips(&members, 3)}
                <a
                    class="manage"
                    href={members_href.clone()}
                    aria-label={format!("Mitglieder von {label} verwalten")}
                >"Verwalten"</a>
            </span>
        }
    } else {
        view! {
            <a class="warn-link" href={members_href.clone()}>"Niemand – Mitglied hinzufügen"</a>
        }
    };
    let members_cell = view! { <td>{members_inner}</td> };

    // 3. Dateien
    let docs_cell = view! { <td class="num hide-sm">{fmt_num(docs)}</td> };

    // 4. Anhänge
    let blobs_text = if blobs > 0.0 {
        format!("{} · {}", fmt_num(blobs), fmt_bytes(blob_bytes))
    } else {
        "–".to_string()
    };
    let blobs_cell = view! { <td class="num hide-sm">{blobs_text}</td> };

    // 5. Letzte Änderung (JS `timeEl(updated, { none: "noch nie" })`)
    let time_view = if to_ms(updated).is_nan() {
        view! { <span class="dim">"noch nie"</span> }
    } else {
        time_el(
            updated,
            TimeOpts {
                rel: true,
                ..TimeOpts::default()
            },
        )
    };
    let time_cell = view! { <td class="hide-sm">{time_view}</td> };

    // 6. Geräte online
    let online_title = plural(online0, "Gerät verbunden", "Geräte verbunden");
    let online_text = if online > 0.0 {
        fmt_num(online)
    } else {
        "–".to_string()
    };
    let online_cell = view! {
        <td class="num hide-sm" title={online_title}>{online_text}</td>
    };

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
    let actions_cell = view! { <td class="actions">{menu}</td> };

    view! {
        <tr data-key={id}>
            {name_cell}
            {members_cell}
            {docs_cell}
            {blobs_cell}
            {time_cell}
            {online_cell}
            {actions_cell}
        </tr>
    }
}

fn th(text: &str, class: Option<&str>) -> Th {
    Th {
        text: text.to_string(),
        class: class.map(|c| c.to_string()),
        sr: None,
    }
}
