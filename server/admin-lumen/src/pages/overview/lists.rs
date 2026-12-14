//! Karten "Gerade online" und "Zuletzt geaendert" (app.js 1343-1355)
//! samt Zeile fuer eine Online-Person (`onlineRow`, app.js 1374-1387).
use super::ctx::OverviewCtx;
use lumen::View;
use serde_json::Value;

/// Eintrag aus `d.online` (user/name/color/device, files[{space,doc,path}],
/// rttMs, since) als `li.row2`.
pub fn online_row(o: &Value) -> View {
    todo!()
}

/// Karte "Gerade online": Liste der Online-Personen oder Leerzustand.
pub fn online_card(ctx: &OverviewCtx) -> View {
    todo!()
}

/// Karte "Zuletzt geaendert": bis zu 6 Eintraege aus `stats24.recent`
/// (space/doc/path/updated) oder Leer-/Fehlerzustand.
pub fn recent_card(ctx: &OverviewCtx) -> View {
    todo!()
}
