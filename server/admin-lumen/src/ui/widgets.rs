//! Kleine Bausteine (app.js 44-57, 170-175, 394-429, 1184-1205).
use lumen::View;
use serde_json::Value;

#[derive(Clone, Default)]
pub struct Th {
    pub text: String,
    pub class: Option<String>,
    /// Text nur für Screenreader (leere Kopfzelle, Standard "Aktionen").
    pub sr: Option<String>,
}
pub fn th(text: &str) -> Th {
    todo!()
}
#[derive(Clone, Default)]
pub struct TableOpts {
    /// Standard "Keine Einträge".
    pub empty: Option<String>,
    pub caption: Option<String>,
    pub class: Option<String>,
    pub cols: Vec<String>,
}
/// `<div class="table-wrap"><table class="table">…` (rows = `<tr>`-Views).
pub fn table(headers: Vec<Th>, rows: Vec<View>, opts: TableOpts) -> View {
    todo!()
}
/// Kennzahl `stat(v, l, sub, {tone, href})`.
pub fn stat(value: &str, label: &str, sub: Option<&str>, tone: Option<&str>, href: Option<&str>) -> View {
    todo!()
}
/// `<section class="card md-card"><div class="card-head"><h2>title</h2>{extra}</div>{body}</section>`.
pub fn card(title: &str, extra: Option<View>, body: Vec<View>) -> View {
    todo!()
}
/// Farbpunkt; nur gültige Hex-Farben (#rgb … #rrggbbaa) werden gesetzt.
pub fn color_dot(color: Option<&str>, extra_class: Option<&str>) -> View {
    todo!()
}
/// Personenmarke: Anfangsbuchstabe auf der Personenfarbe.
pub fn avatar(user: &Value, size: Option<u32>) -> View {
    todo!()
}
/// `<span class="badge {tone}">`.
pub fn badge(text: &str, tone: Option<&str>) -> View {
    todo!()
}
#[derive(Clone, Default)]
pub struct TimeOpts {
    pub with_sec: bool,
    /// Relativ ("vor 3 min") statt absolut.
    pub rel: bool,
}
/// `<time datetime title>` (Port von `timeEl`).
pub fn time_el(t: f64, opts: TimeOpts) -> View {
    todo!()
}
/// Badge für E2EE-Vaults (`None` wenn aus).
pub fn e2ee_badge(space: &Value, class: Option<&str>) -> Option<View> {
    todo!()
}
/// Hinweis statt Baum/Suche/Export bei E2EE.
pub fn e2ee_notice(state: &str, extra: Option<View>) -> View {
    todo!()
}
/// Name, dahinter die Kennung gedimmt, wenn sie sich unterscheidet.
pub fn name_with_id(name: &str, id: &str) -> View {
    todo!()
}
/// Person mit Farbpunkt, optional als Link auf `#/users/{id}`.
pub fn person_label(id: &str, link: bool, no_dot: bool) -> View {
    todo!()
}
