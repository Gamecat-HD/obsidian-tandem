//! "Seite nicht gefunden" (app.js 1160-1165).
use crate::core::dom;
use lumivy::{view, View};

pub fn view() -> View {
    dom::set_title("Nicht gefunden");
    view! {
        <div class="page">
            <div class="page-head">
                <h1 tabindex="-1">"Seite nicht gefunden"</h1>
            </div>
            <p><a href="#/">"Zur Übersicht"</a></p>
        </div>
    }
}
