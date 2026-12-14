//! Mitglieder-Chips (app.js 1558-1564, `memberChips`).
//! Auch von Personen-/Dienste-Listen genutzt (dort synthetische
//! `{id, name, role}`-Objekte), daher eigenständig und `pub`.
//! Auftrag: P-vaults-member_chips.
use lumen::{el, View};
use serde_json::Value;

use crate::core::json::J;
use crate::ui::form::role_label;
use crate::ui::widgets::color_dot;

/// `name || id` wie im JS (leerer Name = Kennung).
fn display_name(m: &Value) -> String {
    let name = m.s("name");
    if name.is_empty() {
        m.s("id")
    } else {
        name
    }
}

/// Chips für höchstens `max` Mitglieder (JS-Standard 99: hier explizit
/// 99 übergeben), Rest als `+N`-Chip; leer -> "–".
pub fn member_chips(members: &[Value], max: usize) -> View {
    if members.is_empty() {
        return el("span").class("dim").child("–".to_string()).build();
    }
    let mut chips: Vec<View> = Vec::new();
    for m in members.iter().take(max) {
        let name = display_name(m);
        let role = m.s("role");
        // Wie JS `${esc(m.name || m.id)} · ${roleLabel(m.role)}`:
        // role_label("") ist "–" (Vertrag in ui::form), also beständig
        // "{name} · –" bei fehlender Rolle.
        let title = format!("{} · {}", name, role_label(&role));
        let mut chip = el("span").class("chip").attr("title", title);
        if let Some(color) = m.so("color") {
            chip = chip.child(color_dot(Some(&color), None));
        }
        chip = chip.child(name.clone());
        // Nur gesetzte Rolle außer "write" als Label anzeigen (JS).
        if !role.is_empty() && role != "write" {
            chip = chip.child(
                el("span")
                    .class("role")
                    .child(role_label(&role))
                    .build(),
            );
        }
        chips.push(chip.build());
    }
    if members.len() > max {
        let rest: Vec<String> = members[max..].iter().map(display_name).collect();
        chips.push(
            el("span")
                .class("chip")
                .class("more")
                .attr("title", rest.join(", "))
                .child(format!("+{}", members.len() - max))
                .build(),
        );
    }
    el("span").class("chips").children(chips).build()
}
