//! Tastatur, Kontextmenü und Drag&Drop am Baum (app.js 3041-3079).
//! Auftrag: P-vault-tree_events.
//!
//! Die Registrierung erfolgt in `mod.rs` per `.on("…", …)` an der
//! `aside.tree-pane` bzw. am Baum-Wrapper; diese Handler sind direkte
//! Lumivy-Listener (Blubber-Phase) und bekommen das `web_sys::Event` und den
//! `VaultCtx`.

use crate::core::dom;
use crate::core::events;
use crate::pages::vault::ctx::{VaultCtx, TREE_SCROLL_ID};
use crate::pages::vault::tree;
use crate::pages::vault::upload;
use wasm_bindgen::JsCast;
use web_sys::{DragEvent, Element, Event, HtmlElement, MouseEvent, Node};

/// Nächstes Vorfahren-Element zu `sel` (wie `el.closest(sel)` im JS);
/// Fehler oder kein Treffer ergeben `None`.
fn closest_of(el: &Element, sel: &str) -> Option<Element> {
    el.closest(sel).ok().flatten()
}

/// Erstes Nachfahren-Element zu `sel` in `el` (wie `el.querySelector(sel)`).
fn query_of(el: &Element, sel: &str) -> Option<Element> {
    el.query_selector(sel).ok().flatten()
}

/// Menüknopf der Zeile (`button[aria-haspopup="menu"]`, wie im JS `.more`;
/// `ui::menu::menu_button` vergibt die Klasse `more-btn`).
fn menu_button_in(row: &Element) -> Option<Element> {
    query_of(row, "button[aria-haspopup=\"menu\"]")
}

/// `el.click()` (JS `t.click()`/`more.click()`).
fn click_el(el: &Element) {
    if let Some(h) = el.dyn_ref::<HtmlElement>() {
        h.click();
    }
}

/// Klick nach dem laufenden Keydown-Handler auslösen: ein synchrones
/// `click()` würde den Klick-Listener im selben wasm-Event-Dispatch
/// re-entrant aufrufen (wasm-bindgen wirft dann eine Exception).
fn click_el_deferred(el: &Element) {
    let el = el.clone();
    dom::defer(move || click_el(&el));
}

/// Gleiche DOM-Nodes? (`visible.indexOf(t)` im JS).
fn same_node(a: &Element, b: &Element) -> bool {
    let a_node: &Node = a.unchecked_ref();
    let b_node: &Node = b.unchecked_ref();
    Node::is_same_node(a_node, Some(b_node))
}

/// `move(el)` aus dem JS: Roving-Tabindex auf `el`, Fokus dorthin,
/// dann `preventDefault`. Kein Element → nichts tun.
fn move_to(visible: &[Element], el: Option<Element>, ev: &Event) {
    let Some(el) = el else {
        return;
    };
    for x in visible {
        if let Some(h) = x.dyn_ref::<HtmlElement>() {
            h.set_tab_index(-1);
        }
    }
    if let Some(h) = el.dyn_ref::<HtmlElement>() {
        h.set_tab_index(0);
        dom::focus_el(h, false);
    }
    ev.prevent_default();
}

/// Zugehöriges `relatedTarget` eines Drag-Events (fehlt = außerhalb).
fn related_node(ev: &Event) -> Option<Node> {
    // DragEvent erbt relatedTarget von MouseEvent.
    if let Ok(drag) = ev.clone().dyn_into::<DragEvent>() {
        let mouse: MouseEvent = drag.unchecked_into();
        return mouse.related_target().and_then(|t| t.dyn_into::<Node>().ok());
    }
    // Rückfall über Reflect auf "relatedTarget".
    let v = js_sys::Reflect::get(ev, &wasm_bindgen::JsValue::from_str("relatedTarget")).ok()?;
    v.dyn_into::<Node>().ok()
}

/// `treeScroll` keydown (app.js 3041-3062): Pfeiltasten/Home/End bewegen den
/// Roving-Tabindex, ArrowRight/Left klappen Ordner auf/zu, ContextMenu bzw.
/// Shift+F10 öffnet das Zeilenmenü.
pub fn on_tree_keydown(ctx: &VaultCtx, ev: &Event) {
    let _ = ctx;
    let Some(target) = events::target_el(ev) else {
        return;
    };
    if !target.class_list().contains("ti") {
        return;
    }
    // Sichtbare `.ti` im Baum (JS: `x.offsetParent !== null`).
    let all = dom::query_all(&format!("#{TREE_SCROLL_ID} .ti"));
    let visible: Vec<Element> = all
        .into_iter()
        .filter(|x| {
            x.dyn_ref::<HtmlElement>()
                .map(|h| h.offset_parent().is_some())
                .unwrap_or(false)
        })
        .collect();
    let i: isize = visible
        .iter()
        .position(|x| same_node(x, &target))
        .map(|p| p as isize)
        .unwrap_or(-1);
    let at = |idx: isize| -> Option<Element> {
        if idx < 0 {
            return None;
        }
        visible.get(idx as usize).cloned()
    };
    let is_folder = target.class_list().contains("folder-btn");
    let expanded = target.get_attribute("aria-expanded").as_deref() == Some("true");
    let (_ctrl, _meta, _alt, shift) = events::modifiers(ev);
    let key = events::key(ev);
    match key.as_str() {
        "ArrowDown" => move_to(&visible, at(i + 1), ev),
        "ArrowUp" => move_to(&visible, at(i - 1), ev),
        "Home" => move_to(&visible, visible.first().cloned(), ev),
        "End" => move_to(&visible, visible.last().cloned(), ev),
        "ArrowRight" if is_folder => {
            if !expanded {
                click_el_deferred(&target);
                ev.prevent_default();
            } else {
                move_to(&visible, at(i + 1), ev);
            }
        }
        "ArrowLeft" => {
            if is_folder && expanded {
                click_el_deferred(&target);
                ev.prevent_default();
                return;
            }
            // Elternzeile: `t.closest('li').parentElement.closest('li')`.
            let parent_li = closest_of(&target, "li")
                .and_then(|li| li.parent_element())
                .and_then(|p| closest_of(&p, "li"));
            if let Some(parent_li) = parent_li {
                let parent_ti = query_of(&parent_li, ":scope > .row > .ti");
                move_to(&visible, parent_ti, ev);
            }
        }
        _ if key == "ContextMenu" || (key == "F10" && shift) => {
            let row = closest_of(&target, ".row");
            if let Some(row) = row {
                if let Some(more) = menu_button_in(&row) {
                    ev.prevent_default();
                    click_el_deferred(&more);
                }
            }
        }
        _ => {}
    }
}

/// `treeScroll` contextmenu (app.js 3063-3069): Menü der Zeile unter dem
/// Zeiger an den Koordinaten öffnen.
pub fn on_tree_context_menu(ctx: &VaultCtx, ev: &Event) {
    let Some(target) = events::target_el(ev) else {
        return;
    };
    let Some(row) = closest_of(&target, ".row") else {
        return;
    };
    let Some(more) = menu_button_in(&row) else {
        return;
    };
    ev.prevent_default();
    // Menüeinträge aus den `li`-Attributen (`tree.rs` setzt `data-kind`,
    // `data-folder`, `data-id`, `data-path` an der Zeile); sicherheitshalber
    // auch die `.row` selbst prüfen, falls die Attribute dort landen.
    let li = closest_of(&row, "li");
    let attr = |name: &str| -> Option<String> {
        li.as_ref()
            .and_then(|l| l.get_attribute(name))
            .or_else(|| row.get_attribute(name))
    };
    let kind = attr("data-kind").unwrap_or_default();
    let ctx2 = ctx.clone();
    let items = if kind == "folder" {
        let folder = attr("data-folder").unwrap_or_default();
        tree::folder_menu(&ctx2, &folder)
    } else if kind == "file" {
        let id = attr("data-id").unwrap_or_default();
        let Some(entry) = ctx.entry_by_id(&id) else {
            return;
        };
        tree::file_menu(&ctx2, &entry)
    } else if let Some(folder) = attr("data-folder") {
        tree::folder_menu(&ctx2, &folder)
    } else if let Some(id) = attr("data-id") {
        let Some(entry) = ctx.entry_by_id(&id) else {
            return;
        };
        tree::file_menu(&ctx2, &entry)
    } else {
        return;
    };
    crate::ui::menu::show_menu(&more, items, Some(events::client_xy(ev)));
}

/// `treePane` dragover (app.js 3071): Dateien über dem Baum markieren.
pub fn on_tree_dragover(ctx: &VaultCtx, ev: &Event) {
    if events::has_files(ev) && ctx.info.borrow().is_some() {
        ev.prevent_default();
        ctx.set_drop_active(true);
    }
}

/// `treePane` dragleave (app.js 3072): Markierung entfernen, wenn der Zeiger
/// den Baum verlässt.
pub fn on_tree_dragleave(ctx: &VaultCtx, ev: &Event) {
    let inside = match (dom::by_id(&format!("tree-{}", ctx.space)), related_node(ev)) {
        (Some(pane), Some(rel)) => {
            let pane_node: &Node = pane.unchecked_ref();
            Node::contains(pane_node, Some(&rel))
        }
        _ => false,
    };
    if !inside {
        ctx.set_drop_active(false);
    }
}

/// `treePane` drop (app.js 3073-3079): Dateien in den Ordner unter dem
/// Zeiger (bzw. oberste Ebene) hochladen.
pub fn on_tree_drop(ctx: &VaultCtx, ev: &Event) {
    ctx.set_drop_active(false);
    if events::files(ev).is_empty() || ctx.info.borrow().is_none() {
        return;
    }
    ev.prevent_default();
    let files = events::files(ev);
    let folder = events::target_el(ev)
        .and_then(|t| closest_of(&t, "[data-folder]"))
        .and_then(|el| el.get_attribute("data-folder"))
        .unwrap_or_default();
    upload::upload_dialog(ctx, folder, Some(files));
}
