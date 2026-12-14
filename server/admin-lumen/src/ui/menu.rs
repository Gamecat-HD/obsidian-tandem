//! Port von `showMenu`/`menuButton`/`closeMenu` (app.js 1006-1060):
//! schwebendes Menü an einem Anker oder an Koordinaten, Pfeiltasten,
//! Home/End, Esc (Fokus zurück zum Anker), Tab und Klick außerhalb schließen.
use lumen::View;
use std::rc::Rc;

#[derive(Clone)]
pub enum MenuItem {
    Item {
        label: String,
        danger: bool,
        disabled: bool,
        title: Option<String>,
        on: Rc<dyn Fn()>,
    },
    Sep,
}
impl MenuItem {
    pub fn new(label: &str, on: impl Fn() + 'static) -> Self {
        todo!()
    }
    pub fn danger(self) -> Self {
        todo!()
    }
    pub fn disabled(self, d: bool) -> Self {
        todo!()
    }
    pub fn title(self, t: &str) -> Self {
        todo!()
    }
    pub fn sep() -> Self {
        MenuItem::Sep
    }
}

#[derive(Clone)]
pub struct MenuBtnOpts {
    /// Standard true (`sm`).
    pub small: bool,
    pub title: Option<String>,
    /// Knopftext, Standard "…".
    pub text: Option<String>,
}
impl Default for MenuBtnOpts {
    fn default() -> Self {
        Self { small: true, title: None, text: None }
    }
}

/// "…"-Knopf; `items` wird bei jedem Öffnen neu erzeugt.
pub fn menu_button(label: &str, items: impl Fn() -> Vec<MenuItem> + 'static, opts: MenuBtnOpts) -> View {
    todo!()
}
/// Menü an `anchor` (oder an `at` = (x, y) im Viewport) öffnen.
pub fn show_menu(anchor: &web_sys::Element, items: Vec<MenuItem>, at: Option<(f64, f64)>) {
    todo!()
}
pub fn close_menu() {
    todo!()
}
/// Container für das Menü; einmal in der Shell.
pub fn host() -> View {
    todo!()
}
