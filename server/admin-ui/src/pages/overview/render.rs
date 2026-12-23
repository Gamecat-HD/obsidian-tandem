//! Zusammenbau der Uebersicht (app.js 1305-1372, `renderOverview`):
//! Zustand-Karte, "Gerade online | Zuletzt geaendert", 24-h-Karte, Server-Karte.
use super::ctx::OverviewCtx;
use super::{lists, state_card, stats_card};
use lumivy::{fragment, view, View};

/// Gesamter Inhalt unter dem Kopfbereich als Fragment (wie `out` in `renderOverview`).
pub fn render_overview(ctx: &OverviewCtx) -> View {
    // Reihenfolge wie die vier `out.append(..)`-Aufrufe im JS.
    fragment(vec![
        state_card::state_card(ctx),
        view! {
            <div class="grid-2">
                {lists::online_card(ctx)}
                {lists::recent_card(ctx)}
            </div>
        },
        stats_card::stats_card(ctx),
        state_card::server_card(ctx),
    ])
}
