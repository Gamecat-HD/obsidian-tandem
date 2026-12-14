//! Karte "Änderungen je Minute/Stunde" (app.js 4663-4699, `updatesCard`):
//! Gesamt-Balken oder gestapelt nach Person/Vault (nur Stundenpunkte
//! tragen die Aufteilung). Umschalter als Segment-Knöpfe in der Kopfzeile.
use super::ctx::Prepared;
use lumen::View;
use serde_json::Value;

/// `updatesCard(series, ts, dur, common, rate, sums, unitName, users,
/// spaces)` (app.js 4664-4699): `prep` ersetzt `series`/`ts`/`dur`/
/// `common`/`sums`/`rate` (`ctx::Prepared`). Modi "Gesamt",
/// "nach Person", "nach Vault"; Anfangsmodus aus Pref `stats.split`,
/// Split-Knöpfe ohne Stunden-Aufteilung gesperrt.
pub fn updates_card(prep: &Prepared, users: &[Value], spaces: &[Value]) -> View {
    todo!()
}
