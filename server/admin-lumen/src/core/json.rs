//! Bequemer Zugriff auf `serde_json::Value` wie im JS (fehlend = leer/0/false).
use serde_json::{Number, Value};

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
        match self.get(k) {
            Some(v) => text(v),
            None => String::new(),
        }
    }

    fn so(&self, k: &str) -> Option<String> {
        match self.get(k) {
            // Nur leer zählt als fehlend, Whitespace bleibt erhalten.
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            Some(Value::Number(n)) => Some(number_text(n)),
            _ => None,
        }
    }

    fn f(&self, k: &str) -> f64 {
        match self.get(k) {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            Some(Value::String(s)) => parse_number_str(s),
            _ => f64::NAN,
        }
    }

    fn i(&self, k: &str) -> i64 {
        let v = self.f(k);
        if v.is_nan() {
            0
        } else {
            // Abschneiden gegen 0 (wie JS `| 0`), sättigend statt Überschlag.
            v as i64
        }
    }

    fn b(&self, k: &str) -> bool {
        match self.get(k) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
            Some(Value::String(s)) => !s.is_empty(),
            // JS-Truthiness: Arrays/Objekte sind immer truthy, auch leer.
            Some(Value::Array(_) | Value::Object(_)) => true,
            _ => false,
        }
    }

    fn a(&self, k: &str) -> Vec<Value> {
        match self.get(k) {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        }
    }

    fn o(&self, k: &str) -> Value {
        match self.get(k) {
            Some(v @ Value::Object(_)) => v.clone(),
            _ => Value::Null,
        }
    }

    fn has(&self, k: &str) -> bool {
        matches!(self.get(k), Some(v) if !v.is_null())
    }
}

/// Wert als Liste (Array geklont, sonst leer) — für `Array.isArray(r) ? r : []`.
pub fn list(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        _ => Vec::new(),
    }
}

/// Wert als Text wie `String(v)` (null = "").
///
/// Abweichung zu JS `String(v)`: Arrays/Objekte werden "" statt
/// "1,2" / "[object Object]" (würde sonst in der UI landen).
pub fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => number_text(n),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// Zahl als JS-Text: i64/u64 exakt, Floats nach JS-Regeln (z. B. 1.0 -> "1").
fn number_text(n: &Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    match n.as_f64() {
        Some(f) => js_f64_str(f),
        None => String::new(),
    }
}

/// `Number.toString()` (Radix 10) wie in JS: Dezimalform zwischen 1e-6 und
/// 1e21, sonst Exponentialform ("1e+21", "1.5e-7"). Digits kommen aus
/// Rusts kürzester `{:e}`-Form, die Schwellen sind die JS-Spezifikation.
fn js_f64_str(f: f64) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    if f == 0.0 {
        return "0".to_string(); // auch -0, wie JS String(-0)
    }
    let s = format!("{:e}", f); // z. B. "-1.2345e-7", "5e0"
    let (mant, exp) = match s.split_once('e') {
        Some((m, e)) => (m, e.parse::<i32>().unwrap_or(0)),
        None => (s.as_str(), 0),
    };
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return String::new(); // unerreichbar (f endlich, != 0), defensiv
    }
    let k = digits.len() as i32; // Anzahl Digits
    let n = exp + 1; // Dezimalpunkt-Stellung wie in der JS-Spezifikation
    let mut out = String::new();
    if mant.starts_with('-') {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        for _ in k..n {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        let cut = n as usize;
        out.push_str(&digits[..cut]);
        out.push('.');
        out.push_str(&digits[cut..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        if exp >= 0 {
            out.push('+');
        }
        out.push_str(&exp.to_string());
    }
    out
}

/// String wie JS `Number(str)` lesen — aber leerer String = NaN
/// (JS wäre 0; leer = nicht numerisch, sonst würde z. B. ein fehlender
/// Zeitstempel als Epoche 0 statt "ungültig" durchrutschen).
fn parse_number_str(raw: &str) -> f64 {
    let t = raw.trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}');
    if t.is_empty() {
        return f64::NAN;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    // Radix-Formen ohne Vorzeichen, wie JS `Number("0x10")` = 16.
    if let Some(r) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return parse_radix(r, 16);
    }
    if let Some(r) = t.strip_prefix("0o").or_else(|| t.strip_prefix("0O")) {
        return parse_radix(r, 8);
    }
    if let Some(r) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        return parse_radix(r, 2);
    }
    // Rusts `parse` akzeptiert "inf"/"infinity"/"NaN" case-insensitiv — JS nicht.
    let body = t
        .strip_prefix('+')
        .or_else(|| t.strip_prefix('-'))
        .unwrap_or(t);
    if matches!(
        body.to_ascii_lowercase().as_str(),
        "inf" | "infinity" | "nan"
    ) {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// Ziffernfolge in Basis `radix` als f64 (sehr lange Folgen laufen gegen
/// Infinity wie in JS); ungültige/leere Folge = NaN.
fn parse_radix(rest: &str, radix: u32) -> f64 {
    if rest.is_empty() {
        return f64::NAN;
    }
    let base = radix as f64;
    let mut v = 0.0f64;
    for c in rest.chars() {
        match c.to_digit(radix) {
            Some(d) => v = v * base + d as f64,
            None => return f64::NAN,
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-12, "{a} != {b}");
    }

    // ---------- s ----------

    #[test]
    fn s_string_field() {
        assert_eq!(json!({"x": "hallo"}).s("x"), "hallo");
    }

    #[test]
    fn s_missing_and_null_are_empty() {
        assert_eq!(json!({"x": 1}).s("y"), "");
        assert_eq!(json!({"x": null}).s("x"), "");
        assert_eq!(json!(null).s("x"), "");
    }

    #[test]
    fn s_numbers_and_bools_as_js_text() {
        assert_eq!(json!({"x": 42}).s("x"), "42");
        assert_eq!(json!({"x": -7}).s("x"), "-7");
        assert_eq!(json!({"x": 1.0}).s("x"), "1"); // JS String(1.0)
        assert_eq!(json!({"x": 1.5}).s("x"), "1.5");
        assert_eq!(json!({"x": true}).s("x"), "true");
        assert_eq!(json!({"x": false}).s("x"), "false");
    }

    #[test]
    fn s_composites_are_empty() {
        // Entscheidung: keine "[object Object]"/"1,2"-Ausgaben in der UI.
        assert_eq!(json!({"x": [1, 2]}).s("x"), "");
        assert_eq!(json!({"x": {"a": 1}}).s("x"), "");
    }

    #[test]
    fn s_on_non_object_is_empty() {
        assert_eq!(json!(5).s("x"), "");
        assert_eq!(json!([1]).s("x"), "");
        assert_eq!(json!("text").s("x"), "");
    }

    // ---------- so ----------

    #[test]
    fn so_nonempty_string_and_numbers() {
        assert_eq!(json!({"x": "a"}).so("x"), Some("a".to_string()));
        assert_eq!(json!({"x": 42}).so("x"), Some("42".to_string()));
        assert_eq!(json!({"x": 0}).so("x"), Some("0".to_string())); // Zahl, auch 0
        assert_eq!(json!({"x": 1.5}).so("x"), Some("1.5".to_string()));
    }

    #[test]
    fn so_none_cases() {
        assert_eq!(json!({"x": ""}).so("x"), None);
        assert_eq!(json!({"x": null}).so("x"), None);
        assert_eq!(json!({}).so("x"), None);
        assert_eq!(json!({"x": true}).so("x"), None); // nur String/Zahl
        assert_eq!(json!({"x": [1]}).so("x"), None);
        assert_eq!(json!({"x": {}}).so("x"), None);
        assert_eq!(json!(5).so("x"), None);
    }

    #[test]
    fn so_whitespace_string_counts_as_nonempty() {
        // Wörtlich "nicht-leer": kein Trim.
        assert_eq!(json!({"x": " "}).so("x"), Some(" ".to_string()));
    }

    // ---------- f ----------

    #[test]
    fn f_numbers() {
        assert_eq!(json!({"x": 42}).f("x"), 42.0);
        assert_eq!(json!({"x": -3}).f("x"), -3.0);
        approx(json!({"x": 3.14}).f("x"), 3.14);
        approx(json!({"x": 1e10}).f("x"), 1e10);
    }

    #[test]
    fn f_numeric_strings_like_js_number() {
        approx(json!({"x": "3.14"}).f("x"), 3.14);
        assert_eq!(json!({"x": "42"}).f("x"), 42.0);
        assert_eq!(json!({"x": "-2.5"}).f("x"), -2.5);
        assert_eq!(json!({"x": " 42 "}).f("x"), 42.0); // JS trimmt
        assert_eq!(json!({"x": "1e3"}).f("x"), 1000.0);
        assert_eq!(json!({"x": ".5"}).f("x"), 0.5);
        assert_eq!(json!({"x": "5."}).f("x"), 5.0);
        assert_eq!(json!({"x": "+12"}).f("x"), 12.0);
        assert_eq!(json!({"x": "077"}).f("x"), 77.0); // kein Oktal im String
    }

    #[test]
    fn f_radix_and_infinity_strings_like_js() {
        assert_eq!(json!({"x": "0x10"}).f("x"), 16.0);
        assert_eq!(json!({"x": "0Xff"}).f("x"), 255.0);
        assert_eq!(json!({"x": "0o17"}).f("x"), 15.0);
        assert_eq!(json!({"x": "0b101"}).f("x"), 5.0);
        assert_eq!(json!({"x": "Infinity"}).f("x"), f64::INFINITY);
        assert_eq!(json!({"x": "+Infinity"}).f("x"), f64::INFINITY);
        assert_eq!(json!({"x": "-Infinity"}).f("x"), f64::NEG_INFINITY);
        assert_eq!(json!({"x": "  Infinity  "}).f("x"), f64::INFINITY);
    }

    #[test]
    fn f_nan_cases() {
        assert!(json!({}).f("x").is_nan()); // fehlend
        assert!(json!({"x": null}).f("x").is_nan());
        assert!(json!({"x": true}).f("x").is_nan()); // Bool ist kein numerischer String
        assert!(json!({"x": false}).f("x").is_nan());
        assert!(json!({"x": "abc"}).f("x").is_nan());
        assert!(json!({"x": "12a"}).f("x").is_nan());
        assert!(json!({"x": "1_000"}).f("x").is_nan());
        assert!(json!({"x": "."}).f("x").is_nan());
        assert!(json!({"x": "infinity"}).f("x").is_nan()); // JS ist case-sensitiv
        assert!(json!({"x": "inf"}).f("x").is_nan());
        assert!(json!({"x": "NaN"}).f("x").is_nan());
        assert!(json!({"x": "-0x10"}).f("x").is_nan()); // Vorzeichen vor Radix = JS NaN
        assert!(json!({"x": "0x"}).f("x").is_nan());
        assert!(json!({"x": "0b102"}).f("x").is_nan());
        assert!(json!({"x": [1]}).f("x").is_nan());
        assert!(json!({"x": {}}).f("x").is_nan());
        assert!(json!(5).f("x").is_nan()); // kein Objekt
    }

    #[test]
    fn f_empty_string_is_nan() {
        // Entscheidung (Abweichung von JS Number("")=0): leer = nicht numerisch.
        assert!(json!({"x": ""}).f("x").is_nan());
        assert!(json!({"x": "   "}).f("x").is_nan());
    }

    // ---------- i ----------

    #[test]
    fn i_truncates_toward_zero() {
        assert_eq!(json!({"x": 42}).i("x"), 42);
        assert_eq!(json!({"x": 3.9}).i("x"), 3); // kein Runden
        assert_eq!(json!({"x": -3.9}).i("x"), -3); // kein Floor (-4)
        assert_eq!(json!({"x": -0.5}).i("x"), 0);
        assert_eq!(json!({"x": "2.7"}).i("x"), 2);
        assert_eq!(json!({"x": "0x10"}).i("x"), 16);
    }

    #[test]
    fn i_nan_is_zero() {
        assert_eq!(json!({}).i("x"), 0);
        assert_eq!(json!({"x": null}).i("x"), 0);
        assert_eq!(json!({"x": "abc"}).i("x"), 0);
        assert_eq!(json!({"x": true}).i("x"), 0);
        assert_eq!(json!({"x": ""}).i("x"), 0);
    }

    #[test]
    fn i_saturates_on_overflow() {
        assert_eq!(json!({"x": 1e30}).i("x"), i64::MAX);
        assert_eq!(json!({"x": -1e30}).i("x"), i64::MIN);
        assert_eq!(json!({"x": "Infinity"}).i("x"), i64::MAX);
    }

    // ---------- b ----------

    #[test]
    fn b_js_truthiness_scalars() {
        assert!(json!({"x": true}).b("x"));
        assert!(!json!({"x": false}).b("x"));
        assert!(json!({"x": 1}).b("x"));
        assert!(json!({"x": -1}).b("x"));
        assert!(!json!({"x": 0}).b("x"));
        assert!(!json!({"x": 0.0}).b("x"));
        assert!(json!({"x": "a"}).b("x"));
        assert!(!json!({"x": ""}).b("x"));
        // JS: jeder nicht-leere String ist truthy, auch "0"/"false".
        assert!(json!({"x": "0"}).b("x"));
        assert!(json!({"x": "false"}).b("x"));
    }

    #[test]
    fn b_js_truthiness_missing_null_and_composites() {
        assert!(!json!({}).b("x"));
        assert!(!json!({"x": null}).b("x"));
        assert!(!json!(5).b("x")); // kein Objekt
                                   // JS: Arrays/Objekte immer truthy — auch leer.
        assert!(json!({"x": []}).b("x"));
        assert!(json!({"x": {}}).b("x"));
        assert!(json!({"x": [0]}).b("x"));
    }

    // ---------- a / o / has ----------

    #[test]
    fn a_array_field_cloned_else_empty() {
        assert_eq!(
            json!({"x": [1, "a", null]}).a("x"),
            vec![json!(1), json!("a"), Value::Null]
        );
        assert_eq!(json!({"x": []}).a("x"), Vec::<Value>::new());
        assert_eq!(json!({}).a("x"), Vec::<Value>::new());
        assert_eq!(json!({"x": "a"}).a("x"), Vec::<Value>::new());
        assert_eq!(json!({"x": 1}).a("x"), Vec::<Value>::new());
        assert_eq!(json!({"x": {}}).a("x"), Vec::<Value>::new());
        assert_eq!(json!({"x": null}).a("x"), Vec::<Value>::new());
        assert_eq!(json!(5).a("x"), Vec::<Value>::new());
    }

    #[test]
    fn o_object_field_cloned_else_null() {
        assert_eq!(json!({"x": {"a": 1}}).o("x"), json!({"a": 1}));
        assert_eq!(json!({}).o("x"), Value::Null);
        assert_eq!(json!({"x": null}).o("x"), Value::Null);
        // Kein Objekt -> Null (nicht der fremde Wert).
        assert_eq!(json!({"x": 5}).o("x"), Value::Null);
        assert_eq!(json!({"x": [1]}).o("x"), Value::Null);
        assert_eq!(json!({"x": "s"}).o("x"), Value::Null);
        assert_eq!(json!(5).o("x"), Value::Null);
    }

    #[test]
    fn has_present_and_not_null() {
        assert!(json!({"x": "a"}).has("x"));
        assert!(json!({"x": ""}).has("x")); // leer ist vorhanden
        assert!(json!({"x": 0}).has("x"));
        assert!(json!({"x": false}).has("x"));
        assert!(json!({"x": []}).has("x"));
        assert!(!json!({"x": null}).has("x"));
        assert!(!json!({}).has("x"));
        assert!(!json!(5).has("x")); // kein Objekt
        assert!(!json!(null).has("x"));
    }

    // ---------- list / text ----------

    #[test]
    fn list_array_cloned_else_empty() {
        assert_eq!(list(&json!([1, 2])), vec![json!(1), json!(2)]);
        assert_eq!(list(&json!([])), Vec::<Value>::new());
        assert_eq!(list(&json!({})), Vec::<Value>::new());
        assert_eq!(list(&json!("a")), Vec::<Value>::new());
        assert_eq!(list(&json!(5)), Vec::<Value>::new());
        assert_eq!(list(&Value::Null), Vec::<Value>::new());
    }

    #[test]
    fn text_scalars_like_js_string() {
        assert_eq!(text(&json!("hallo")), "hallo");
        assert_eq!(text(&json!(42)), "42");
        assert_eq!(text(&json!(-7)), "-7");
        assert_eq!(text(&json!(1.5)), "1.5");
        assert_eq!(text(&json!(true)), "true");
        assert_eq!(text(&json!(false)), "false");
        assert_eq!(text(&Value::Null), ""); // Override zu JS String(null)="null"
    }

    #[test]
    fn text_number_formatting_like_js() {
        assert_eq!(text(&json!(1.0)), "1"); // kein ".0"
        assert_eq!(text(&json!(100.0)), "100");
        assert_eq!(text(&json!(123.45)), "123.45");
        assert_eq!(text(&json!(0.5)), "0.5");
        assert_eq!(text(&json!(-0.0)), "0"); // JS String(-0) = "0"
        assert_eq!(text(&json!(1e20)), "100000000000000000000");
        assert_eq!(text(&json!(1e21)), "1e+21");
        assert_eq!(text(&json!(1.5e21)), "1.5e+21");
        assert_eq!(text(&json!(0.000001)), "0.000001"); // 1e-6 noch dezimal
        assert_eq!(text(&json!(1e-7)), "1e-7");
        assert_eq!(text(&json!(1.23e-7)), "1.23e-7");
        assert_eq!(text(&json!(-2.5e-8)), "-2.5e-8");
    }

    #[test]
    fn text_large_integers_exact() {
        // serde erhaelt i64/u64 exakt (JS haette >2^53 gerundet) — bewusste Abweichung.
        assert_eq!(text(&json!(i64::MIN)), "-9223372036854775808");
        assert_eq!(text(&json!(u64::MAX)), "18446744073709551615");
    }

    #[test]
    fn text_composites_are_empty() {
        assert_eq!(text(&json!([1, 2])), "");
        assert_eq!(text(&json!({"a": 1})), "");
    }
}
