//! Kleine Helfer (app.js 176-211).
use std::cmp::Ordering;

pub fn basename(p: &str) -> String {
    todo!()
}
pub fn dirname(p: &str) -> String {
    todo!()
}
/// Endung klein, ohne Punkt; "" wenn keine.
pub fn ext_of(p: &str) -> String {
    todo!()
}
pub fn strip_ext(p: &str) -> String {
    todo!()
}
/// Notizname wie in Obsidian: ohne ".md".
pub fn display_name(path: &str) -> String {
    todo!()
}
/// "Projekt Ü 2" -> "projekt-ue-2".
pub fn slugify(s: &str) -> String {
    todo!()
}
/// Kurzform eines User-Agents: "Firefox 144 · Linux".
pub fn ua_label(ua: &str) -> String {
    todo!()
}
/// `Intl.Collator('de', {numeric: true, sensitivity: 'base'}).compare`.
pub fn collate(a: &str, b: &str) -> Ordering {
    todo!()
}
