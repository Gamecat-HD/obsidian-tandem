//! Karte "Angemeldet" (app.js 2595-2604, Teil von `viewAccount`) und
//! Abmelden (app.js 2628-2639, Handler aus `viewAccount`).
use crate::pages::account::ctx::{AccountCtx, AccountData};
use crate::ui::btn::Btn;
use lumen::View;

/// `<section class="card">` "Angemeldet" mit Person, Sitzungsende und
/// Einrichtungs-Befehl (inkl. Kopier-Knopf). Der Abmelde-Knopf kommt
/// aus `ctx.logout_btn` und ruft `logout` auf.
pub fn profile_card(ctx: &AccountCtx, data: &AccountData) -> View {
    todo!()
}

/// Abmelden: erst `confirm_leave`, dann `busy` mit `POST logout`
/// (`noAuth`, `quiet`, Fehler egal), Zustand zurücksetzen, Hauptbereich
/// leeren, Anmeldung erzwingen und neu rendern (app.js 2629-2638).
pub async fn logout(btn: Btn) {
    todo!()
}
