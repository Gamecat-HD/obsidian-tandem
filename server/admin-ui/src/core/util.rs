//! Kleine Helfer (app.js 176-211).
use std::cmp::Ordering;

pub fn basename(p: &str) -> String {
    match p.rfind('/') {
        Some(i) => p[i + 1..].to_string(),
        None => p.to_string(),
    }
}

pub fn dirname(p: &str) -> String {
    match p.rfind('/') {
        Some(i) => p[..i].to_string(),
        None => String::new(),
    }
}

/// Endung klein, ohne Punkt; "" wenn keine.
pub fn ext_of(p: &str) -> String {
    let b = basename(p);
    match b.rfind('.') {
        Some(i) if i > 0 => b[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

pub fn strip_ext(p: &str) -> String {
    let dot = p.rfind('.');
    let slash = p.rfind('/');
    match dot {
        Some(d) if slash.map_or(true, |s| d > s) => p[..d].to_string(),
        _ => p.to_string(),
    }
}

/// Notizname wie in Obsidian: ohne ".md".
pub fn display_name(path: &str) -> String {
    let b = basename(path);
    let bytes = b.as_bytes();
    if bytes.len() >= 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".md") {
        b[..b.len() - 3].to_string()
    } else {
        b
    }
}

/// "Projekt Ü 2" -> "projekt-ue-2".
pub fn slugify(s: &str) -> String {
    // JS: trim().toLowerCase(), dann ä/ö/ü/ß ersetzen (vor der Normalisierung).
    let lower = s.trim().to_lowercase();
    let mut pre = String::with_capacity(lower.len());
    for c in lower.chars() {
        match c {
            'ä' => pre.push_str("ae"),
            'ö' => pre.push_str("oe"),
            'ü' => pre.push_str("ue"),
            'ß' => pre.push_str("ss"),
            _ => pre.push(c),
        }
    }
    let norm = normalize(&pre);
    // [^a-z0-9_-]+ -> "-", "-+" -> "-", ^-/ -$ weg, dann slice(0, 64).
    let mut out = String::with_capacity(norm.len().min(64));
    for c in norm.chars() {
        if matches!(c, 'a'..='z' | '0'..='9' | '_' | '-') {
            if c == '-' && (out.is_empty() || out.ends_with('-')) {
                continue;
            }
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    if out.ends_with('-') {
        out.pop();
    }
    out.truncate(64);
    out
}

/// NFKD normalisieren und Kombinationszeichen U+0300..U+036F entfernen (app.js 187).
#[cfg(target_arch = "wasm32")]
fn normalize(s: &str) -> String {
    let js = js_sys::JsString::from(s);
    let nfkd = js.normalize("NFKD");
    let text: String = nfkd.into();
    text.chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect()
}

/// Kleiner Rueckfall fuer native Tests: haeufige lateinische Diakritika.
#[cfg(not(target_arch = "wasm32"))]
fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if ('\u{300}'..='\u{36f}').contains(&c) {
            continue;
        }
        out.push(fold_latin(c));
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn fold_latin(c: char) -> char {
    match c {
        '\u{e0}'..='\u{e5}' | '\u{101}' | '\u{103}' | '\u{105}' => 'a',
        '\u{e7}' | '\u{107}' | '\u{109}' | '\u{10b}' | '\u{10d}' => 'c',
        '\u{f0}' | '\u{10f}' | '\u{111}' => 'd',
        '\u{e8}'..='\u{eb}' | '\u{113}' | '\u{115}' | '\u{117}' | '\u{119}' | '\u{11b}' => 'e',
        '\u{11d}' | '\u{11f}' | '\u{121}' | '\u{123}' => 'g',
        '\u{125}' | '\u{127}' => 'h',
        '\u{ec}'..='\u{ef}' | '\u{129}' | '\u{12b}' | '\u{12d}' | '\u{12f}' | '\u{131}' => 'i',
        '\u{135}' | '\u{137}' => 'j',
        '\u{138}' => 'k',
        '\u{13a}' | '\u{13c}' | '\u{13e}' | '\u{142}' => 'l',
        '\u{f1}' | '\u{144}' | '\u{146}' | '\u{148}' => 'n',
        '\u{f2}'..='\u{f6}' | '\u{f8}' | '\u{14d}' | '\u{14f}' | '\u{151}' => 'o',
        '\u{154}' | '\u{155}' | '\u{157}' | '\u{159}' => 'r',
        '\u{15b}' | '\u{15d}' | '\u{15f}' | '\u{161}' => 's',
        '\u{163}' | '\u{165}' | '\u{167}' => 't',
        '\u{f9}'..='\u{fc}' | '\u{169}' | '\u{16b}' | '\u{16d}' | '\u{16f}' | '\u{171}' | '\u{173}' => 'u',
        '\u{175}' => 'w',
        '\u{fd}' | '\u{ff}' | '\u{177}' | '\u{179}' => 'y',
        '\u{17a}' | '\u{17c}' | '\u{17e}' => 'z',
        _ => c,
    }
}

/// JS-Zeichenklasse `\s`.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// Ziffernfolge ab Byte `start` (JS `\d` = [0-9]).
fn digit_run_at(ua: &str, start: usize) -> String {
    ua[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect()
}

/// Linkester Treffer von `marker` + Ziffern (Regex-Suche, kein Anker).
fn find_version(ua: &str, marker: &str) -> Option<String> {
    let mut from = 0;
    while from < ua.len() {
        let Some(rel) = ua[from..].find(marker) else {
            break;
        };
        let at = from + rel;
        let digits = digit_run_at(ua, at + marker.len());
        if !digits.is_empty() {
            return Some(digits);
        }
        from = at + 1;
    }
    None
}

/// `Chrom(?:e|ium)/(\d+)` wie im JS.
fn find_chrome(ua: &str) -> Option<String> {
    let mut from = 0;
    while from < ua.len() {
        let Some(rel) = ua[from..].find("Chrom") else {
            break;
        };
        let at = from + rel;
        let rest = &ua[at + 5..];
        let marker_len = if rest.starts_with("e/") {
            2
        } else if rest.starts_with("ium/") {
            4
        } else {
            from = at + 1;
            continue;
        };
        let digits = digit_run_at(ua, at + 5 + marker_len);
        if !digits.is_empty() {
            return Some(digits);
        }
        from = at + 1;
    }
    None
}

/// `Version/(\d+)[.\d]*.*Safari`: Safari muss danach auf derselben Zeile stehen.
fn find_safari_version(ua: &str) -> Option<String> {
    let mut from = 0;
    while from < ua.len() {
        let Some(rel) = ua[from..].find("Version/") else {
            break;
        };
        let at = from + rel;
        let digits = digit_run_at(ua, at + 8);
        if digits.is_empty() {
            from = at + 1;
            continue;
        }
        let rest_start = at + 8 + digits.len();
        let mut sfrom = rest_start;
        while sfrom < ua.len() {
            let Some(srel) = ua[sfrom..].find("Safari") else {
                break;
            };
            let sat = sfrom + srel;
            if !ua[rest_start..sat].contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
                return Some(digits);
            }
            sfrom = sat + 1;
        }
        from = at + 1;
    }
    None
}

/// `^([^/\s]+)/(\d+)` wie im JS.
fn leading_token(ua: &str) -> Option<String> {
    let mut end = 0;
    for (i, c) in ua.char_indices() {
        if c == '/' || js_space(c) {
            break;
        }
        end = i + c.len_utf8();
    }
    if end == 0 || !ua[end..].starts_with('/') {
        return None;
    }
    let digits = digit_run_at(ua, end + 1);
    if digits.is_empty() {
        None
    } else {
        Some(format!("{} {}", &ua[..end], digits))
    }
}

/// `ua.slice(0, 40)` in UTF-16-Einheiten (Schnitt an der Zeichengrenze).
fn first40(ua: &str) -> String {
    let mut out = String::new();
    let mut units = 0;
    for c in ua.chars() {
        let u = c.len_utf16();
        if units + u > 40 {
            break;
        }
        units += u;
        out.push(c);
    }
    out
}

/// Kurzform eines User-Agents: "Firefox 144 · Linux".
pub fn ua_label(ua: &str) -> String {
    if ua.is_empty() {
        return "–".to_string();
    }
    let b = if let Some(d) = find_version(ua, "Edg/") {
        format!("Edge {d}")
    } else if let Some(d) = find_version(ua, "Firefox/") {
        format!("Firefox {d}")
    } else if let Some(d) = find_version(ua, "HeadlessChrome/") {
        format!("Chrome {d} (headless)")
    } else if let Some(d) = find_chrome(ua) {
        format!("Chrome {d}")
    } else if let Some(d) = find_safari_version(ua) {
        format!("Safari {d}")
    } else if let Some(t) = leading_token(ua) {
        t
    } else {
        first40(ua)
    };
    let os = if ua.contains("Windows") {
        Some("Windows")
    } else if ua.contains("iPhone") || ua.contains("iPad") {
        Some("iOS")
    } else if ua.contains("Mac OS X") {
        Some("macOS")
    } else if ua.contains("Android") {
        Some("Android")
    } else if ua.contains("Linux") {
        Some("Linux")
    } else {
        None
    };
    match os {
        Some(os) => format!("{b} · {os}"),
        None => b,
    }
}

thread_local! {
    /// `Intl.Collator('de', {numeric: true, sensitivity: 'base'})`, Vergleichsfn.
    static COLLATOR: std::cell::RefCell<Option<js_sys::Function>> =
        const { std::cell::RefCell::new(None) };
}

/// `Intl.Collator('de', {numeric: true, sensitivity: 'base'}).compare`.
pub fn collate(a: &str, b: &str) -> Ordering {
    COLLATOR.with(|cell| {
        let mut slot = cell.borrow_mut();
        let compare = slot.get_or_insert_with(|| {
            let opts = js_sys::Object::new();
            let _ = js_sys::Reflect::set(
                &opts,
                &wasm_bindgen::JsValue::from_str("numeric"),
                &wasm_bindgen::JsValue::from_bool(true),
            );
            let _ = js_sys::Reflect::set(
                &opts,
                &wasm_bindgen::JsValue::from_str("sensitivity"),
                &wasm_bindgen::JsValue::from_str("base"),
            );
            let locales = js_sys::Array::of1(&wasm_bindgen::JsValue::from_str("de"));
            js_sys::Intl::Collator::new(&locales, &opts).compare()
        });
        match compare.call2(
            &wasm_bindgen::JsValue::NULL,
            &wasm_bindgen::JsValue::from_str(a),
            &wasm_bindgen::JsValue::from_str(b),
        ) {
            Ok(v) => match v.as_f64() {
                Some(x) if x < 0.0 => Ordering::Less,
                Some(x) if x > 0.0 => Ordering::Greater,
                _ => Ordering::Equal,
            },
            Err(_) => Ordering::Equal,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basename_dirname() {
        assert_eq!(basename(""), "");
        assert_eq!(basename("a/b/c.txt"), "c.txt");
        assert_eq!(basename("c.txt"), "c.txt");
        assert_eq!(basename("a/b/"), "");
        assert_eq!(basename("/x"), "x");
        assert_eq!(basename("a//b"), "b");
        assert_eq!(dirname(""), "");
        assert_eq!(dirname("a/b/c"), "a/b");
        assert_eq!(dirname("c"), "");
        assert_eq!(dirname("/x"), "");
        assert_eq!(dirname("a/b/"), "a/b");
        assert_eq!(dirname("/"), "");
    }

    #[test]
    fn ext_and_strip() {
        assert_eq!(ext_of("a/b.TXT"), "txt");
        assert_eq!(ext_of("file"), "");
        assert_eq!(ext_of(".hidden"), "");
        assert_eq!(ext_of("a/b.c/d"), "");
        assert_eq!(ext_of("file."), "");
        assert_eq!(ext_of(".hidden.txt"), "txt");
        assert_eq!(ext_of("a.tar.GZ"), "gz");
        assert_eq!(ext_of(""), "");
        assert_eq!(strip_ext("file.txt"), "file");
        assert_eq!(strip_ext("dir/file.txt"), "dir/file");
        assert_eq!(strip_ext("dir.with.dots/file"), "dir.with.dots/file");
        assert_eq!(strip_ext("file"), "file");
        // JS-Eselsbrücke: Punkt am Anfang wird als Endung gelesen.
        assert_eq!(strip_ext(".hidden"), "");
        assert_eq!(strip_ext("dir/.hidden"), "dir/");
        assert_eq!(strip_ext("a.b/c.d"), "a.b/c");
        assert_eq!(strip_ext(""), "");
        assert_eq!(strip_ext("file."), "file");
    }

    #[test]
    fn display_names() {
        assert_eq!(display_name("notes/Mein Tag.md"), "Mein Tag");
        assert_eq!(display_name("x.MD"), "x");
        assert_eq!(display_name("x.Md.txt"), "x.Md.txt");
        assert_eq!(display_name("md"), "md");
        assert_eq!(display_name(".md"), "");
        assert_eq!(display_name("a.md"), "a");
        assert_eq!(display_name("dir.md/file"), "file");
    }

    #[test]
    fn slugify_cases() {
        let cases: &[(&str, &str)] = &[
            ("Projekt Ü 2", "projekt-ue-2"),
            ("", ""),
            ("   ", ""),
            ("  Hallo Welt!  ", "hallo-welt"),
            ("Ärger & Wut", "aerger-wut"),
            ("Crème brûlée", "creme-brulee"),
            ("naïve café", "naive-cafe"),
            ("Straße", "strasse"),
            ("e\u{301}", "e"),
            ("a__b--c  d", "a__b-c-d"),
            ("---", ""),
            ("---a---", "a"),
            ("München–Berlin", "muenchen-berlin"),
            ("a🐈b", "a-b"),
        ];
        for (input, want) in cases {
            assert_eq!(slugify(input), *want, "slugify({input:?})");
        }
        assert_eq!(slugify(&"a".repeat(70)), "a".repeat(64));
        // JS schneidet erst nach dem Entfernen ab: hinten darf "-" stehen bleiben.
        let mut want = "a".repeat(63);
        want.push('-');
        assert_eq!(slugify(&format!("{} b", "a".repeat(63))), want);
    }

    #[test]
    fn ua_label_cases() {
        assert_eq!(ua_label(""), "–");
        assert_eq!(
            ua_label("Mozilla/5.0 (X11; Linux x86_64; rv:144.0) Gecko/20100101 Firefox/144.0"),
            "Firefox 144 · Linux"
        );
        assert_eq!(
            ua_label("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36"),
            "Chrome 140 · Windows"
        );
        assert_eq!(
            ua_label("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0"),
            "Edge 140 · Windows"
        );
        assert_eq!(
            ua_label("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 HeadlessChrome/140.0 Safari/537.36"),
            "Chrome 140 (headless) · Linux"
        );
        assert_eq!(
            ua_label("Chromium/120.0 (X11; Linux)"),
            "Chrome 120 · Linux"
        );
        assert_eq!(
            ua_label("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Safari/605.1.15"),
            "Safari 17 · macOS"
        );
        assert_eq!(
            ua_label("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Version/17.0 Mobile/15E148 Safari/604.1"),
            "Safari 17 · iOS"
        );
        assert_eq!(
            ua_label("Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/130.0 Mobile Safari/537.36"),
            "Chrome 130 · Android"
        );
        assert_eq!(ua_label("MyAgent/42 (Linux)"), "MyAgent 42 · Linux");
        assert_eq!(ua_label("Edg/x Edg/99"), "Edge 99");
        assert_eq!(ua_label("Foo Safari/1"), "Foo Safari/1");
        assert_eq!(ua_label("  "), "  ");
        assert_eq!(
            ua_label("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZmore"),
            "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMN"
        );
    }
}
