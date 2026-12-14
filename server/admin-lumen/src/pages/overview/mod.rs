//! Uebersicht (app.js 1293-1433).
pub mod ctx;
pub mod lists;
pub mod render;
pub mod state_card;
pub mod stats_card;

use crate::core::http::{get_quiet, ApiError};
use crate::core::task::BoxFut;
use crate::pages::overview::ctx::OverviewCtx;
use crate::pages::overview::render::render_overview;
use crate::state::{load_spaces, load_users};
use crate::ui::page::{page, refresh_button, Loader};
use lumen::{el, View};
use std::cell::RefCell;
use std::rc::Rc;

pub fn view() -> View {
    // Slot fuer den Loader: Die Lade-Closure braucht schon eine
    // Reload-Funktion fuer den Kontext, bevor der Loader existiert.
    // Nach `Loader::new` wird der Slot gefuellt (wie in account::ctx).
    let slot: Rc<RefCell<Option<Loader>>> = Rc::new(RefCell::new(None));
    let slot2 = slot.clone();

    let loader = Loader::new("Die Übersicht", move || {
        let slot = slot2.clone();
        Box::pin(async move {
            // JS: Promise.all([api('overview', {quiet:true}),
            // api('stats?range=24h', {quiet:true}).catch(() => null),
            // loadUsers(true).catch(() => []), loadSpaces(true).catch(() => [])])
            // In Rust nacheinander. Nur 'overview' hat im JS kein .catch:
            // dessen Fehler propagiert in den Loader-catch (Fehlerkarte
            // mit „Erneut versuchen“), daher hier mit `?`. Die anderen
            // Fehler werden wie im JS abgefedert (.ok() / interne Behandlung).
            let data = get_quiet("overview").await?;
            let stats24 = get_quiet("stats?range=24h").await.ok();
            load_users(true).await;
            load_spaces(true).await;

            // Loader aus dem Slot klonen (kurzer Borrow, kein await darunter).
            let loaded = slot.borrow().clone();
            let reload: Rc<dyn Fn() -> BoxFut<()>> = match loaded {
                Some(loader) => {
                    let l = loader.clone();
                    Rc::new(move || {
                        let l = l.clone();
                        Box::pin(async move { l.reload_async().await })
                    })
                }
                None => Rc::new(|| Box::pin(async {})),
            };

            let ctx = OverviewCtx::new(data, stats24, reload);
            Ok::<View, ApiError>(render_overview(&ctx))
        }) as BoxFut<Result<View, ApiError>>
    });
    *slot.borrow_mut() = Some(loader.clone());

    // JS: body ist <div class="overview">; der Loader liefert die div.box selbst.
    let body = el("div").class("overview").child(loader.view()).build();
    let view = page("Übersicht", Some(refresh_button(&loader)), body);

    // Erstes Laden starten (JS: await load() am Ende von viewOverview).
    // Der aktuelle Loader loest beim Einsetzen von view() keinen Start aus.
    loader.reload();

    view
}
