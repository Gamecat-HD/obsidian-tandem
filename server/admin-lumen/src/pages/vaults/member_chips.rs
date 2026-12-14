//! Mitglieder-Chips (app.js 1558-1564, `memberChips`).
//! Auch von Personen-/Dienste-Listen genutzt (dort synthetische
//! `{id, name, role}`-Objekte), daher eigenständig und `pub`.
//! Auftrag: P-vaults-member_chips.
use lumen::View;
use serde_json::Value;

/// Chips für höchstens `max` Mitglieder (JS-Standard 99: hier explizit
/// 99 übergeben), Rest als `+N`-Chip; leer -> "–".
pub fn member_chips(members: &[Value], max: usize) -> View {
    let _ = (members, max);
    todo!()
}
