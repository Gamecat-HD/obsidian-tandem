//! SVG ohne Lumen: Lumen erzeugt Elemente ohne Namespace, SVG würde nicht
//! gezeichnet. Lumen rendert einen Platzhalter (`host`), danach baut die App
//! das SVG per `createElementNS` und hängt es hinein (`fill_host`, am besten
//! über `dom::defer` nach dem Rendern).
use lumen::{el, View};

pub const NS: &str = "http://www.w3.org/2000/svg";

pub struct Svg {
    pub el: web_sys::Element,
}
impl Svg {
    pub fn new(tag: &str) -> Self {
        let doc = super::dom::document();
        // Schlägt der Tag fehl, statt zu werfen eine leere Gruppe nehmen;
        // nur wenn auch die nicht geht, ist das Dokument kaputt.
        let el = doc
            .create_element_ns(Some(NS), tag)
            .or_else(|_| doc.create_element_ns(Some(NS), "g"))
            .unwrap_or_else(|_| panic!("SVG-Element '{tag}' kann nicht erzeugt werden"));
        Self { el }
    }
    pub fn attr(self, k: &str, v: &str) -> Self {
        let _ = self.el.set_attribute(k, v);
        self
    }
    pub fn child(self, c: Svg) -> Self {
        let _ = self.el.append_child(&c.el);
        self
    }
    /// Textknoten anhängen (z. B. für `<text>`, `<title>`).
    pub fn text(self, t: &str) -> Self {
        let node = super::dom::document().create_text_node(t);
        let _ = self.el.append_child(&node);
        self
    }
    pub fn element(&self) -> &web_sys::Element {
        &self.el
    }
}
/// Platzhalter `<div id class>` für späteres SVG.
pub fn host(id: &str, class: &str) -> View {
    el("div").attr("id", id).class(class).build()
}
/// Inhalt des Platzhalters durch `svg` ersetzen; `false`, wenn er fehlt.
pub fn fill_host(id: &str, svg: Svg) -> bool {
    let Some(host) = super::dom::by_id(id) else {
        return false;
    };
    // Wie `clear(el)` im JS: alle Kinder entfernen.
    while let Some(first) = host.first_child() {
        if host.remove_child(&first).is_err() {
            break;
        }
    }
    host.append_child(&svg.el).is_ok()
}
