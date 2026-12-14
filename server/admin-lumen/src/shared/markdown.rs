//! Port der Markdown-Vorschau (app.js 4107-4367): baut nur Knoten (kein
//! HTML-Parsing), Links nur http(s)/mailto/intern; Frontmatter, Tabellen,
//! Callouts, Zeilenumbrüche, %%Kommentare%%, #tags, ![[bild|breite]],
//! Fußnoten, $Formeln$ als Text.
use lumen::View;
use serde_json::Value;
use std::rc::Rc;

#[derive(Clone, Default)]
pub struct MdOpts {
    /// Wikilink-Ziel auflösen -> Datei-Eintrag (mit `id`, `path`, `kind`) oder None.
    pub resolve: Option<Rc<dyn Fn(&str) -> Option<Value>>>,
    /// Roh-URL für eine Datei-ID (Bilder/Einbettungen).
    pub raw: Option<Rc<dyn Fn(&str) -> String>>,
    /// Link für einen Datei-Eintrag (Standard `#/vault/{space}/{id}`).
    pub href: Option<Rc<dyn Fn(&Value) -> String>>,
}
pub fn render_markdown(src: &str, opts: &MdOpts) -> View {
    todo!()
}
