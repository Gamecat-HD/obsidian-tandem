//! Konto (app.js 2576-2714).
//!
//! `view` ist die Port-Aufgabe für `viewAccount` (app.js 2578-2643):
//! Rahmen mit `Loader`, der `ctx::load_data` lädt und die Karten aus
//! `profile`, `sessions`, `passkeys` und `admins` baut. Die Knopf-
//! Handler liegen in den Karten-Dateien (`profile::logout`,
//! `sessions::end_other_sessions`, `add_passkey::add_passkey`).
pub mod add_passkey;
pub mod admins;
pub mod ctx;
pub mod passkeys;
pub mod profile;
pub mod sessions;

use crate::core::http::ApiError;
use crate::core::task::BoxFut;
use crate::pages::account::ctx::AccountCtx;
use crate::ui::page::{self, Loader};
use lumivy::{fragment, View};
use std::cell::RefCell;
use std::rc::Rc;

pub fn view() -> View {
    let slot: Rc<RefCell<Option<Loader>>> = Rc::new(RefCell::new(None));
    let reload = ctx::make_reload(slot.clone());
    let actx = AccountCtx::new(reload);

    let loader = {
        let actx = actx.clone();
        Loader::new("Das Konto", move || {
            let actx = actx.clone();
            Box::pin(async move {
                // JS: `await loadUsers(true).catch(() => [])` vor `page(..)`/`load()`.
                let _ = crate::state::try_load_users(true).await;
                let data = ctx::load_data().await?;
                actx.apply_loaded(&data);
                let mut cards: Vec<View> = Vec::with_capacity(4);
                cards.push(profile::profile_card(&actx, &data));
                cards.push(sessions::sessions_card(&actx, &data));
                cards.push(passkeys::passkeys_card(&actx, &data.passkeys, data.passkey_only));
                if let Some(card) = admins::admins_card(&data.admins) {
                    cards.push(card);
                }
                Ok::<View, ApiError>(fragment(cards))
            }) as BoxFut<Result<View, ApiError>>
        })
    };
    *slot.borrow_mut() = Some(loader.clone());

    let view = page::page("Konto", Some(page::refresh_button(&loader)), loader.view());
    // Loader startet nicht von selbst; erstes Laden anstoßen.
    loader.reload();
    view
}
