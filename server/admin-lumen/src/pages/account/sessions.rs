//! Karte "Sitzungen" (app.js 2605-2611, Teil von `viewAccount`) und
//! "Andere Sitzungen beenden" (app.js 2622-2627, Handler aus `viewAccount`).
use crate::pages::account::ctx::{AccountCtx, AccountData, Reload};
use crate::ui::btn::Btn;
use lumen::View;

/// `<section class="card">` "Sitzungen (n)" mit Liste und dem
/// Beenden-Knopf aus `ctx.end_btn` (Zustand aus `ctx.apply_loaded`,
/// Klick ruft `end_other_sessions` auf).
pub fn sessions_card(ctx: &AccountCtx, data: &AccountData) -> View {
    todo!()
}

/// `busy`: `POST sessions/end-others`, Toast mit `plural(ended, …)`,
/// dann neu laden (app.js 2622-2627).
pub async fn end_other_sessions(btn: Btn, reload: Reload) {
    todo!()
}
