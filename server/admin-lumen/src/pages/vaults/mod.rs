//! Vaults-Liste und Vault-Aktionen (app.js 1434-1565).
//! Einstieg `view` = `viewVaults` (app.js 1437-1481): Seite, Loader über
//! `GET spaces`, Kopf mit Aktualisieren- und "Neuer Vault"-Knopf.
//! Auftrag für `view`: P-vaults-mod. `ctx` ist vollständig implementiert,
//! alle anderen Dateien sind Stubs mit endgültigen Signaturen.
pub mod actions;
pub mod ctx;
pub mod list;
pub mod member_chips;
pub mod new_vault;

pub use actions::{delete_vault, rename_vault, vault_menu};
pub use member_chips::member_chips;
pub use new_vault::new_vault_dialog;

use lumen::View;

pub fn view() -> View {
    todo!()
}
