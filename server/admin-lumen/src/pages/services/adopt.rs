//! „Als Schnittstelle übernehmen …“ aus dem Personen-Aktionsmenü —
//! JS `adoptService` (app.js 2326-2338). Wird auch von der Personen-Seite
//! aufgerufen (`crate::pages::services::adopt_service`, Re-Export in `mod.rs`).

use super::ctx::who_of;
use crate::core::http::{enc, post};
use crate::core::json::J;
use crate::router::navigate;
use crate::ui::dialog::confirm_view;
use crate::ui::toast::{toast, ToastKind};
use lumen::{el, fragment};
use serde_json::{json, Value};

/// JS `adoptService(u)` (app.js 2326): Bestätigungsdialog, dann
/// `POST users/{id}/service`, Eintrag im Personen-Bereich schließen und
/// zur Schnittstelle navigieren (`#/services/{id}`).
pub async fn adopt_service(user: &Value) {
    let id = user.s("id");
    let who = who_of(user);
    let body = fragment(vec![
        el("p")
            .child(el("strong").child(who.clone()).build())
            .child(" wird zur Schnittstelle der Lese-API.")
            .build(),
        el("ul")
            .children(vec![
                el("li")
                    .child("Die bestehenden Tokens bleiben gültig.")
                    .build(),
                el("li")
                    .child("In allen Vaults gilt nur noch „Lesen“.")
                    .build(),
                el("li")
                    .child("Verbinden aus Obsidian und Einladungen sind nicht mehr möglich; verbundene Geräte werden getrennt.")
                    .build(),
            ])
            .build(),
        el("p")
            .class("dim")
            .class("small")
            .child("Das lässt sich hier nicht rückgängig machen.")
            .build(),
    ]);
    if !confirm_view("Als Schnittstelle übernehmen", body, "Übernehmen", true).await {
        return;
    }
    if post(&format!("users/{}/service", enc(&id)), json!({}))
        .await
        .is_err()
    {
        return;
    }
    // `usersUi.open.delete(u.id)`
    crate::pages::users::ctx::set_open(&id, false);
    // NEEDS: `state.users = null` — `state::invalidate_users()` in `src/state.rs` ergänzen und hier davor aufrufen.
    toast(
        &format!("{who} ist jetzt eine Schnittstelle"),
        ToastKind::Ok,
    );
    navigate(&format!("#/services/{}", enc(&id)));
}
