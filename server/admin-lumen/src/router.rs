//! Port des Routers (app.js 1063-1166): Hash-Routen, Dirty-Rückfrage,
//! Vault-/Sicherungs-Ansicht bleiben beim Wechsel innerhalb erhalten,
//! Fokus auf h1 nach Seitenwechsel, "Seite nicht gefunden".
use crate::core::region::Region;

/// Hashchange-Listener setzen und erste Seite rendern.
pub fn start() {
    todo!()
}
/// Region für `<main id="main">` (vom App-Rahmen eingesetzt).
pub fn main_region() -> Region {
    todo!()
}
/// Zu `hash` wechseln (bzw. neu rendern, wenn schon dort).
pub fn navigate(hash: &str) {
    todo!()
}
/// Hash ändern ohne Neurendern (z. B. Filter im Protokoll).
pub fn set_hash_quiet(hash: &str) {
    todo!()
}
/// Aktuelle Route rendern.
pub fn render() {
    todo!()
}
/// Aktiven Navigationspunkt setzen ("overview", "vaults", …, "" = keiner).
pub fn set_nav(name: &str) {
    todo!()
}
