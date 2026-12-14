//! Sicherungen-Tab des Vaults: Export und Einstieg in die Wiederherstellung
//! (app.js 4049-4074: `renderBackupsTab`). Auftrag: P-vault-backups_tab.

use crate::core::http::{enc, get_quiet};
use crate::core::json::J;
use crate::core::task::spawn;
use crate::pages::vault::ctx::VaultCtx;
use crate::shared::backup_state::{backup_title, backup_when, is_safety};
use crate::shared::files::export_vault;
use crate::ui::btn::{link_button, Btn, BtnOpts, Kind};
use crate::ui::page::{empty_el, Loader};
use crate::ui::widgets::{card, e2ee_notice};
use lumen::{el, View};

/// `renderBackupsTab()` (app.js 4049-4074): E2EE-Hinweis oder Export-Karte
/// (`exportVault(space)`) plus Liste der letzten Sicherungen über
/// `Loader`/`GET backups` in `ctx.tab_pane`.
pub async fn render_backups_tab(ctx: &VaultCtx) {
    if ctx.locked() {
        let state = ctx.e2ee_state();
        ctx.tab_pane.set(|| {
            el("div")
                .class("page")
                .child(e2ee_notice(
                    &state,
                    Some(
                        el("p")
                            .class("small")
                            .child("Die Sicherungen der ganzen Datenbank enthalten diesen Vault weiterhin (verschlüsselt). ")
                            .child(
                                el("a")
                                    .attr("href", "#/backups")
                                    .child("Zu den Sicherungen")
                                    .build(),
                            )
                            .build(),
                    ),
                ))
                .build()
        });
        return;
    }

    // Loader: `GET backups` (quiet), leerer Zustand oder die ersten 10
    // Sicherungen als Liste.
    let loader_ctx = ctx.clone();
    let loader_space = ctx.space.clone();
    let loader = Loader::new("Die Liste der Sicherungen", move || {
        let _ctx = loader_ctx.clone();
        let space = loader_space.clone();
        Box::pin(async move {
            let r = get_quiet("backups").await?;
            let list = r.a("backups");
            if list.is_empty() {
                return Ok(empty_el(
                    "Noch keine Sicherungen.",
                    Some(
                        el("a")
                            .attr("href", "#/backups")
                            .child("Zu den Sicherungen")
                            .build(),
                    ),
                ));
            }
            let rows: Vec<View> = list
                .iter()
                .take(10)
                .map(|b| {
                    let href = format!("#/backups/{}/{}", enc(&b.s("name")), enc(&space));
                    let kind_text = if b.s("kind") == "auto" {
                        "automatisch"
                    } else if is_safety(b) {
                        "Sicherheitskopie"
                    } else {
                        "von Hand"
                    };
                    el("li")
                        .class("row2")
                        .child(
                            el("div")
                                .class("main")
                                .child(
                                    el("a")
                                        .attr("href", href.as_str())
                                        .child(backup_title(b))
                                        .build(),
                                )
                                .child(
                                    el("span")
                                        .class("dim")
                                        .class("small")
                                        .child(format!("{} · {}", kind_text, backup_when(b)))
                                        .build(),
                                )
                                .build(),
                        )
                        .child(
                            el("div")
                                .class("side")
                                .child(link_button(
                                    "Vergleichen",
                                    &href,
                                    Kind::Tonal,
                                    BtnOpts {
                                        small: true,
                                        ..Default::default()
                                    },
                                ))
                                .build(),
                        )
                        .build()
                })
                .collect();
            Ok(el("ul").class("rows").children(rows).build())
        })
    });

    // Seite in `ctx.tab_pane` bauen; die Loader-Ansicht erst innerhalb der
    // Region montieren, damit der Kasten und sein Laden sofort erscheinen.
    let export_space = ctx.space.clone();
    let loader_in_region = loader.clone();
    ctx.tab_pane.set(|| {
        let export_btn = Btn::new("Heutigen Stand exportieren (.tar)");
        let export_view = export_btn.view(Kind::Tonal, move || {
            let space = export_space.clone();
            spawn(async move {
                export_vault(&space, None).await;
            });
        });
        let loader_view = loader_in_region.view();
        let restore_head = el("div")
            .class("card-head")
            .child(
                el("h2")
                    .child("Aus einer Sicherung wiederherstellen")
                    .build(),
            )
            .child(
                el("a")
                    .attr("href", "#/backups")
                    .child("Alle Sicherungen")
                    .build(),
            )
            .build();
        el("div")
            .class("page")
            .child(card(
                "Export",
                None,
                vec![el("div")
                    .class("card-body")
                    .child(el("p").child(export_view).build())
                    .child(
                        el("p")
                            .class("dim")
                            .class("small")
                            .child("Notizen, Handschrift und Anhänge als Ordnerstruktur, z. B. zum Einchecken in Git.")
                            .build(),
                    )
                    .build()],
            ))
            .child(
                el("section")
                    .class("card")
                    .class("md-card")
                    .child(restore_head)
                    .child(loader_view)
                    .build(),
            )
            .build()
    });
    // JS: Seite einsetzen, dann `await load()`.
    loader.reload_async().await;
}
