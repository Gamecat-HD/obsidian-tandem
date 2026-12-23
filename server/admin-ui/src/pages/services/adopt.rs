//! „Als Schnittstelle übernehmen …“ aus dem Personen-Aktionsmenü —
//! JS `adoptService` (app.js 2326-2338). Wird auch von der Personen-Seite
//! aufgerufen (`crate::pages::services::adopt_service`, Re-Export in `mod.rs`).

use super::ctx::who_of;
use crate::core::http::{enc, post};
use crate::core::json::J;
use crate::router::navigate;
use crate::ui::dialog::confirm_view;
use crate::ui::toast::{toast, ToastKind};
use lumivy::view;
use serde_json::{json, Value};

/// JS `adoptService(u)` (app.js 2326): Bestätigungsdialog, dann
/// `POST users/{id}/service`, Eintrag im Personen-Bereich schließen und
/// zur Schnittstelle navigieren (`#/services/{id}`).
pub async fn adopt_service(user: &Value) {
    let id = user.s("id");
    let who = who_of(user);
    let body = view! {
        <p><strong>{who.clone()}</strong>" wird zur Schnittstelle der Lese-API."</p>
        <ul>
            <li>"Die bestehenden Tokens bleiben gültig."</li>
            <li>"In allen Vaults gilt nur noch „Lesen“."</li>
            <li>"Verbinden aus Obsidian und Einladungen sind nicht mehr möglich; verbundene Geräte werden getrennt."</li>
        </ul>
        <p class="dim small">"Das lässt sich hier nicht rückgängig machen."</p>
    };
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
    crate::state::invalidate_users();
    toast(
        &format!("{who} ist jetzt eine Schnittstelle"),
        ToastKind::Ok,
    );
    navigate(&format!("#/services/{}", enc(&id)));
}
