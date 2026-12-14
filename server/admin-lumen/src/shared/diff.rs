//! Port app.js 4368-4433: Zeilen-Diff (LCS mit gemeinsamem Vor-/Nachspann,
//! große Eingaben grob) und seine Darstellung.
use lumen::View;

/// Operationen `('=', zeile)`, `('-', zeile)`, `('+', zeile)`.
pub fn line_diff(a: &str, b: &str) -> Vec<(char, String)> {
    todo!()
}
/// Darstellung wie `diffEl(a, b)`.
pub fn diff_view(a: &str, b: &str) -> View {
    todo!()
}
