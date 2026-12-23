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

use crate::core::dom;
use crate::core::http::{enc, get_quiet};
use crate::core::region::alive;
use crate::router::navigate;
use crate::ui::btn::{busy_click, Btn, Kind};
use crate::ui::page::{page, refresh_button, Loader};
use crate::ui::toast::{toast, ToastKind};
use ctx::VaultListCtx;
use lumivy::{fragment, View};
use std::rc::Rc;

pub fn view() -> View {
    let ctx = VaultListCtx::new();
    let create_btn = Btn::new("Neuer Vault");

    // Erstell-Aktion einmal bauen: für den Kopf-Knopf und den Leerzustand
    // der Liste (JS: `createBtn.click()` aus `renderVaultList`).
    let alive_tok = alive();
    let ctx_click = ctx.clone();
    let click = busy_click(&create_btn, None, move || {
        let ctx = ctx_click.clone();
        let alive_tok = alive_tok.clone();
        Box::pin(async move {
            let existing = ctx.spaces_snapshot();
            let id = new_vault_dialog(existing).await;
            if !alive_tok.get() {
                return;
            }
            if let Some(id) = id {
                toast("Vault angelegt – jetzt Mitglieder hinzufügen", ToastKind::Ok);
                navigate(&format!("#/vault/{}/_members", enc(&id)));
            }
        })
    });
    let on_create: Rc<dyn Fn()> = Rc::new(click);

    // Loader: `spaces` laden, sortieren (`set_spaces`) und Liste bauen.
    let loader_ctx = ctx.clone();
    let loader_on_create = on_create.clone();
    let loader = Loader::new("Die Vault-Liste", move || {
        let ctx = loader_ctx.clone();
        let on_create = loader_on_create.clone();
        Box::pin(async move {
            let v = get_quiet("spaces").await?;
            let rows = ctx.set_spaces(crate::core::json::list(&v));
            Ok(list::render_list(&rows, &ctx, on_create))
        })
    });
    // Damit `ctx.reload(key)` (Refokus nach Umbenennen/Löschen) neu laden kann.
    ctx.attach_loader(loader.clone());

    let head_create = on_create.clone();
    let head = fragment(vec![
        refresh_button(&loader),
        create_btn.view(Kind::Filled, move || head_create()),
    ]);
    let view = page("Vaults", Some(head), loader.view());
    // JS: Seite einsetzen, dann `await load()`. Per Microtask, wenn die
    // Loader-Ansicht montiert ist.
    let l = loader.clone();
    dom::defer(move || l.reload());
    view
}
