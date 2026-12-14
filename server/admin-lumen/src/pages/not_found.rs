//! "Seite nicht gefunden" (app.js 1160-1165).
use crate::core::dom;
use lumen::{el, View};

pub fn view() -> View {
    dom::set_title("Nicht gefunden");
    el("div")
        .class("page")
        .child(
            el("div")
                .class("page-head")
                .child(
                    el("h1")
                        .attr("tabindex", "-1")
                        .child("Seite nicht gefunden")
                        .build(),
                )
                .build(),
        )
        .child(
            el("p")
                .child(el("a").attr("href", "#/").child("Zur Übersicht").build())
                .build(),
        )
        .build()
}
