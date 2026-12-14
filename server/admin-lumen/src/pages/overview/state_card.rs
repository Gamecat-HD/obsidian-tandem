//! Zustand- und Server-Karte (app.js 1312-1341 Hinweise + Zustand,
//! 1360-1370 Server-Karte aus `renderOverview`).
use super::ctx::OverviewCtx;
use lumen::View;

/// Hinweis-Zeilen (`notes`): Vaults ohne Mitglieder, alte Geraete,
/// gesperrte Geraete, fehlgeschlagene Anmeldungen; ein Sicherungs-Hinweis
/// (`health.warn`) steht an erster Stelle.
pub fn notes_views(ctx: &OverviewCtx) -> Vec<View> {
    todo!()
}

/// Karte "Zustand" (`section.card.state`): Server, Sicherung (mit
/// Knopf "Jetzt sichern", wenn der Sicherungs-Zustand nicht ok ist), Hinweise.
pub fn state_card(ctx: &OverviewCtx) -> View {
    todo!()
}

/// Karte "Server": Version, Laufzeit, Arbeitsspeicher, Speicher, Inhalt.
pub fn server_card(ctx: &OverviewCtx) -> View {
    todo!()
}
