//! Bequemer Zugriff auf `serde_json::Value` wie im JS (fehlend = leer/0/false).
use serde_json::Value;

pub trait J {
    /// String-Feld; Zahlen/Bools als Text; fehlend/null = "".
    fn s(&self, k: &str) -> String;
    /// `Some` nur bei vorhandenem, nicht-leerem String (oder Zahl).
    fn so(&self, k: &str) -> Option<String>;
    /// Zahl als f64; fehlend/ungültig = NaN.
    fn f(&self, k: &str) -> f64;
    /// Zahl als i64; fehlend = 0.
    fn i(&self, k: &str) -> i64;
    /// Wahrheitswert wie JS-Truthiness (true, Zahl != 0, nicht-leerer String).
    fn b(&self, k: &str) -> bool;
    /// Array-Feld geklont; fehlend/kein Array = leer.
    fn a(&self, k: &str) -> Vec<Value>;
    /// Unterobjekt geklont; fehlend = Null.
    fn o(&self, k: &str) -> Value;
    /// Feld vorhanden und nicht null?
    fn has(&self, k: &str) -> bool;
}
impl J for Value {
    fn s(&self, k: &str) -> String {
        todo!()
    }
    fn so(&self, k: &str) -> Option<String> {
        todo!()
    }
    fn f(&self, k: &str) -> f64 {
        todo!()
    }
    fn i(&self, k: &str) -> i64 {
        todo!()
    }
    fn b(&self, k: &str) -> bool {
        todo!()
    }
    fn a(&self, k: &str) -> Vec<Value> {
        todo!()
    }
    fn o(&self, k: &str) -> Value {
        todo!()
    }
    fn has(&self, k: &str) -> bool {
        todo!()
    }
}
/// Wert als Liste (Array geklont, sonst leer) — für `Array.isArray(r) ? r : []`.
pub fn list(v: &Value) -> Vec<Value> {
    todo!()
}
/// Wert als Text wie `String(v)` (null = "").
pub fn text(v: &Value) -> String {
    todo!()
}
