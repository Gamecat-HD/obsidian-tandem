//! SVG ohne Lumen: Lumen erzeugt Elemente ohne Namespace, SVG würde nicht
//! gezeichnet. Lumen rendert einen Platzhalter (`host`), danach baut die App
//! das SVG per `createElementNS` und hängt es hinein (`fill_host`, am besten
//! über `dom::defer` nach dem Rendern).
use lumen::View;

pub const NS: &str = "http://www.w3.org/2000/svg";

pub struct Svg {
    pub el: web_sys::Element,
}
impl Svg {
    pub fn new(tag: &str) -> Self {
        todo!()
    }
    pub fn attr(self, k: &str, v: &str) -> Self {
        todo!()
    }
    pub fn child(self, c: Svg) -> Self {
        todo!()
    }
    /// Textknoten anhängen (z. B. für `<text>`, `<title>`).
    pub fn text(self, t: &str) -> Self {
        todo!()
    }
    pub fn element(&self) -> &web_sys::Element {
        &self.el
    }
}
/// Platzhalter `<div id class>` für späteres SVG.
pub fn host(id: &str, class: &str) -> View {
    todo!()
}
/// Inhalt des Platzhalters durch `svg` ersetzen; `false`, wenn er fehlt.
pub fn fill_host(id: &str, svg: Svg) -> bool {
    todo!()
}
