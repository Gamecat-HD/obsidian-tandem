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
    let mut norm = String::with_capacity(lower.len());
    for c in lower.chars() {
        match c {
            'ä' => norm.push_str("ae"),
            'ö' => norm.push_str("oe"),
            'ü' => norm.push_str("ue"),
            'ß' => norm.push_str("ss"),
            _ => push_nfkd(c, &mut norm),
        }
    }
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

/// Ein Zeichen wie JS `normalize('NFKD')` ohne U+0300..U+036F ausgeben.
fn push_nfkd(c: char, out: &mut String) {
    if ('\u{300}'..='\u{36f}').contains(&c) {
        return;
    }
    match slug_decomp(c) {
        Some(d) => out.push_str(d),
        None => out.push(c),
    }
}

/// NFKD-Zerlegung fuer `slugify`, generiert aus Unicode 16 (`unicodedata`).
/// Werte enthalten nur [a-z0-9_-]: andere Zerlegungszeichen stehen als "-"
/// (Trenner, wird danach wie im JS gefaltet), U+0300..U+036F fehlt. Zeichen,
/// deren Zerlegung nur aus Trennern bestuende, fehlen (wirken wie es selbst).
fn slug_decomp(c: char) -> Option<&'static str> {
    match c {
        '\u{aa}' => Some("a"),
        '\u{b2}' => Some("2"),
        '\u{b3}' => Some("3"),
        '\u{b9}' => Some("1"),
        '\u{ba}' => Some("o"),
        '\u{bc}' => Some("1-4"),
        '\u{bd}' => Some("1-2"),
        '\u{be}' => Some("3-4"),
        '\u{e0}'..='\u{e5}' => Some("a"),
        '\u{e7}' => Some("c"),
        '\u{e8}'..='\u{eb}' => Some("e"),
        '\u{ec}'..='\u{ef}' => Some("i"),
        '\u{f1}' => Some("n"),
        '\u{f2}'..='\u{f6}' => Some("o"),
        '\u{f9}'..='\u{fc}' => Some("u"),
        '\u{fd}' => Some("y"),
        '\u{ff}' => Some("y"),
        '\u{101}' => Some("a"),
        '\u{103}' => Some("a"),
        '\u{105}' => Some("a"),
        '\u{107}' => Some("c"),
        '\u{109}' => Some("c"),
        '\u{10b}' => Some("c"),
        '\u{10d}' => Some("c"),
        '\u{10f}' => Some("d"),
        '\u{113}' => Some("e"),
        '\u{115}' => Some("e"),
        '\u{117}' => Some("e"),
        '\u{119}' => Some("e"),
        '\u{11b}' => Some("e"),
        '\u{11d}' => Some("g"),
        '\u{11f}' => Some("g"),
        '\u{121}' => Some("g"),
        '\u{123}' => Some("g"),
        '\u{125}' => Some("h"),
        '\u{129}' => Some("i"),
        '\u{12b}' => Some("i"),
        '\u{12d}' => Some("i"),
        '\u{12f}' => Some("i"),
        '\u{133}' => Some("ij"),
        '\u{135}' => Some("j"),
        '\u{137}' => Some("k"),
        '\u{13a}' => Some("l"),
        '\u{13c}' => Some("l"),
        '\u{13e}' => Some("l"),
        '\u{140}' => Some("l-"),
        '\u{144}' => Some("n"),
        '\u{146}' => Some("n"),
        '\u{148}' => Some("n"),
        '\u{149}' => Some("-n"),
        '\u{14d}' => Some("o"),
        '\u{14f}' => Some("o"),
        '\u{151}' => Some("o"),
        '\u{155}' => Some("r"),
        '\u{157}' => Some("r"),
        '\u{159}' => Some("r"),
        '\u{15b}' => Some("s"),
        '\u{15d}' => Some("s"),
        '\u{15f}' => Some("s"),
        '\u{161}' => Some("s"),
        '\u{163}' => Some("t"),
        '\u{165}' => Some("t"),
        '\u{169}' => Some("u"),
        '\u{16b}' => Some("u"),
        '\u{16d}' => Some("u"),
        '\u{16f}' => Some("u"),
        '\u{171}' => Some("u"),
        '\u{173}' => Some("u"),
        '\u{175}' => Some("w"),
        '\u{177}' => Some("y"),
        '\u{17a}' => Some("z"),
        '\u{17c}' => Some("z"),
        '\u{17e}' => Some("z"),
        '\u{17f}' => Some("s"),
        '\u{1a1}' => Some("o"),
        '\u{1b0}' => Some("u"),
        '\u{1c5}' => Some("-z"),
        '\u{1c6}' => Some("dz"),
        '\u{1c8}' => Some("-j"),
        '\u{1c9}' => Some("lj"),
        '\u{1cb}' => Some("-j"),
        '\u{1cc}' => Some("nj"),
        '\u{1ce}' => Some("a"),
        '\u{1d0}' => Some("i"),
        '\u{1d2}' => Some("o"),
        '\u{1d4}' => Some("u"),
        '\u{1d6}' => Some("u"),
        '\u{1d8}' => Some("u"),
        '\u{1da}' => Some("u"),
        '\u{1dc}' => Some("u"),
        '\u{1df}' => Some("a"),
        '\u{1e1}' => Some("a"),
        '\u{1e7}' => Some("g"),
        '\u{1e9}' => Some("k"),
        '\u{1eb}' => Some("o"),
        '\u{1ed}' => Some("o"),
        '\u{1f0}' => Some("j"),
        '\u{1f2}' => Some("-z"),
        '\u{1f3}' => Some("dz"),
        '\u{1f5}' => Some("g"),
        '\u{1f9}' => Some("n"),
        '\u{1fb}' => Some("a"),
        '\u{201}' => Some("a"),
        '\u{203}' => Some("a"),
        '\u{205}' => Some("e"),
        '\u{207}' => Some("e"),
        '\u{209}' => Some("i"),
        '\u{20b}' => Some("i"),
        '\u{20d}' => Some("o"),
        '\u{20f}' => Some("o"),
        '\u{211}' => Some("r"),
        '\u{213}' => Some("r"),
        '\u{215}' => Some("u"),
        '\u{217}' => Some("u"),
        '\u{219}' => Some("s"),
        '\u{21b}' => Some("t"),
        '\u{21f}' => Some("h"),
        '\u{227}' => Some("a"),
        '\u{229}' => Some("e"),
        '\u{22b}' => Some("o"),
        '\u{22d}' => Some("o"),
        '\u{22f}' => Some("o"),
        '\u{231}' => Some("o"),
        '\u{233}' => Some("y"),
        '\u{2b0}' => Some("h"),
        '\u{2b2}' => Some("j"),
        '\u{2b3}' => Some("r"),
        '\u{2b7}' => Some("w"),
        '\u{2b8}' => Some("y"),
        '\u{2e1}' => Some("l"),
        '\u{2e2}' => Some("s"),
        '\u{2e3}' => Some("x"),
        '\u{1d43}' => Some("a"),
        '\u{1d47}' => Some("b"),
        '\u{1d48}' => Some("d"),
        '\u{1d49}' => Some("e"),
        '\u{1d4d}' => Some("g"),
        '\u{1d4f}' => Some("k"),
        '\u{1d50}' => Some("m"),
        '\u{1d52}' => Some("o"),
        '\u{1d56}' => Some("p"),
        '\u{1d57}' => Some("t"),
        '\u{1d58}' => Some("u"),
        '\u{1d5b}' => Some("v"),
        '\u{1d62}' => Some("i"),
        '\u{1d63}' => Some("r"),
        '\u{1d64}' => Some("u"),
        '\u{1d65}' => Some("v"),
        '\u{1d9c}' => Some("c"),
        '\u{1da0}' => Some("f"),
        '\u{1dbb}' => Some("z"),
        '\u{1e01}' => Some("a"),
        '\u{1e03}' => Some("b"),
        '\u{1e05}' => Some("b"),
        '\u{1e07}' => Some("b"),
        '\u{1e09}' => Some("c"),
        '\u{1e0b}' => Some("d"),
        '\u{1e0d}' => Some("d"),
        '\u{1e0f}' => Some("d"),
        '\u{1e11}' => Some("d"),
        '\u{1e13}' => Some("d"),
        '\u{1e15}' => Some("e"),
        '\u{1e17}' => Some("e"),
        '\u{1e19}' => Some("e"),
        '\u{1e1b}' => Some("e"),
        '\u{1e1d}' => Some("e"),
        '\u{1e1f}' => Some("f"),
        '\u{1e21}' => Some("g"),
        '\u{1e23}' => Some("h"),
        '\u{1e25}' => Some("h"),
        '\u{1e27}' => Some("h"),
        '\u{1e29}' => Some("h"),
        '\u{1e2b}' => Some("h"),
        '\u{1e2d}' => Some("i"),
        '\u{1e2f}' => Some("i"),
        '\u{1e31}' => Some("k"),
        '\u{1e33}' => Some("k"),
        '\u{1e35}' => Some("k"),
        '\u{1e37}' => Some("l"),
        '\u{1e39}' => Some("l"),
        '\u{1e3b}' => Some("l"),
        '\u{1e3d}' => Some("l"),
        '\u{1e3f}' => Some("m"),
        '\u{1e41}' => Some("m"),
        '\u{1e43}' => Some("m"),
        '\u{1e45}' => Some("n"),
        '\u{1e47}' => Some("n"),
        '\u{1e49}' => Some("n"),
        '\u{1e4b}' => Some("n"),
        '\u{1e4d}' => Some("o"),
        '\u{1e4f}' => Some("o"),
        '\u{1e51}' => Some("o"),
        '\u{1e53}' => Some("o"),
        '\u{1e55}' => Some("p"),
        '\u{1e57}' => Some("p"),
        '\u{1e59}' => Some("r"),
        '\u{1e5b}' => Some("r"),
        '\u{1e5d}' => Some("r"),
        '\u{1e5f}' => Some("r"),
        '\u{1e61}' => Some("s"),
        '\u{1e63}' => Some("s"),
        '\u{1e65}' => Some("s"),
        '\u{1e67}' => Some("s"),
        '\u{1e69}' => Some("s"),
        '\u{1e6b}' => Some("t"),
        '\u{1e6d}' => Some("t"),
        '\u{1e6f}' => Some("t"),
        '\u{1e71}' => Some("t"),
        '\u{1e73}' => Some("u"),
        '\u{1e75}' => Some("u"),
        '\u{1e77}' => Some("u"),
        '\u{1e79}' => Some("u"),
        '\u{1e7b}' => Some("u"),
        '\u{1e7d}' => Some("v"),
        '\u{1e7f}' => Some("v"),
        '\u{1e81}' => Some("w"),
        '\u{1e83}' => Some("w"),
        '\u{1e85}' => Some("w"),
        '\u{1e87}' => Some("w"),
        '\u{1e89}' => Some("w"),
        '\u{1e8b}' => Some("x"),
        '\u{1e8d}' => Some("x"),
        '\u{1e8f}' => Some("y"),
        '\u{1e91}' => Some("z"),
        '\u{1e93}' => Some("z"),
        '\u{1e95}' => Some("z"),
        '\u{1e96}' => Some("h"),
        '\u{1e97}' => Some("t"),
        '\u{1e98}' => Some("w"),
        '\u{1e99}' => Some("y"),
        '\u{1e9a}' => Some("a-"),
        '\u{1e9b}' => Some("s"),
        '\u{1ea1}' => Some("a"),
        '\u{1ea3}' => Some("a"),
        '\u{1ea5}' => Some("a"),
        '\u{1ea7}' => Some("a"),
        '\u{1ea9}' => Some("a"),
        '\u{1eab}' => Some("a"),
        '\u{1ead}' => Some("a"),
        '\u{1eaf}' => Some("a"),
        '\u{1eb1}' => Some("a"),
        '\u{1eb3}' => Some("a"),
        '\u{1eb5}' => Some("a"),
        '\u{1eb7}' => Some("a"),
        '\u{1eb9}' => Some("e"),
        '\u{1ebb}' => Some("e"),
        '\u{1ebd}' => Some("e"),
        '\u{1ebf}' => Some("e"),
        '\u{1ec1}' => Some("e"),
        '\u{1ec3}' => Some("e"),
        '\u{1ec5}' => Some("e"),
        '\u{1ec7}' => Some("e"),
        '\u{1ec9}' => Some("i"),
        '\u{1ecb}' => Some("i"),
        '\u{1ecd}' => Some("o"),
        '\u{1ecf}' => Some("o"),
        '\u{1ed1}' => Some("o"),
        '\u{1ed3}' => Some("o"),
        '\u{1ed5}' => Some("o"),
        '\u{1ed7}' => Some("o"),
        '\u{1ed9}' => Some("o"),
        '\u{1edb}' => Some("o"),
        '\u{1edd}' => Some("o"),
        '\u{1edf}' => Some("o"),
        '\u{1ee1}' => Some("o"),
        '\u{1ee3}' => Some("o"),
        '\u{1ee5}' => Some("u"),
        '\u{1ee7}' => Some("u"),
        '\u{1ee9}' => Some("u"),
        '\u{1eeb}' => Some("u"),
        '\u{1eed}' => Some("u"),
        '\u{1eef}' => Some("u"),
        '\u{1ef1}' => Some("u"),
        '\u{1ef3}' => Some("y"),
        '\u{1ef5}' => Some("y"),
        '\u{1ef7}' => Some("y"),
        '\u{1ef9}' => Some("y"),
        '\u{2070}' => Some("0"),
        '\u{2071}' => Some("i"),
        '\u{2074}' => Some("4"),
        '\u{2075}' => Some("5"),
        '\u{2076}' => Some("6"),
        '\u{2077}' => Some("7"),
        '\u{2078}' => Some("8"),
        '\u{2079}' => Some("9"),
        '\u{207f}' => Some("n"),
        '\u{2080}' => Some("0"),
        '\u{2081}' => Some("1"),
        '\u{2082}' => Some("2"),
        '\u{2083}' => Some("3"),
        '\u{2084}' => Some("4"),
        '\u{2085}' => Some("5"),
        '\u{2086}' => Some("6"),
        '\u{2087}' => Some("7"),
        '\u{2088}' => Some("8"),
        '\u{2089}' => Some("9"),
        '\u{2090}' => Some("a"),
        '\u{2091}' => Some("e"),
        '\u{2092}' => Some("o"),
        '\u{2093}' => Some("x"),
        '\u{2095}' => Some("h"),
        '\u{2096}' => Some("k"),
        '\u{2097}' => Some("l"),
        '\u{2098}' => Some("m"),
        '\u{2099}' => Some("n"),
        '\u{209a}' => Some("p"),
        '\u{209b}' => Some("s"),
        '\u{209c}' => Some("t"),
        '\u{20a8}' => Some("-s"),
        '\u{2100}' => Some("a-c"),
        '\u{2101}' => Some("a-s"),
        '\u{2105}' => Some("c-o"),
        '\u{2106}' => Some("c-u"),
        '\u{210a}' => Some("g"),
        '\u{210e}' => Some("h"),
        '\u{2113}' => Some("l"),
        '\u{2116}' => Some("-o"),
        '\u{212f}' => Some("e"),
        '\u{2134}' => Some("o"),
        '\u{2139}' => Some("i"),
        '\u{2146}' => Some("d"),
        '\u{2147}' => Some("e"),
        '\u{2148}' => Some("i"),
        '\u{2149}' => Some("j"),
        '\u{2150}' => Some("1-7"),
        '\u{2151}' => Some("1-9"),
        '\u{2152}' => Some("1-10"),
        '\u{2153}' => Some("1-3"),
        '\u{2154}' => Some("2-3"),
        '\u{2155}' => Some("1-5"),
        '\u{2156}' => Some("2-5"),
        '\u{2157}' => Some("3-5"),
        '\u{2158}' => Some("4-5"),
        '\u{2159}' => Some("1-6"),
        '\u{215a}' => Some("5-6"),
        '\u{215b}' => Some("1-8"),
        '\u{215c}' => Some("3-8"),
        '\u{215d}' => Some("5-8"),
        '\u{215e}' => Some("7-8"),
        '\u{215f}' => Some("1-"),
        '\u{2170}' => Some("i"),
        '\u{2171}' => Some("ii"),
        '\u{2172}' => Some("iii"),
        '\u{2173}' => Some("iv"),
        '\u{2174}' => Some("v"),
        '\u{2175}' => Some("vi"),
        '\u{2176}' => Some("vii"),
        '\u{2177}' => Some("viii"),
        '\u{2178}' => Some("ix"),
        '\u{2179}' => Some("x"),
        '\u{217a}' => Some("xi"),
        '\u{217b}' => Some("xii"),
        '\u{217c}' => Some("l"),
        '\u{217d}' => Some("c"),
        '\u{217e}' => Some("d"),
        '\u{217f}' => Some("m"),
        '\u{2189}' => Some("0-3"),
        '\u{2460}' => Some("1"),
        '\u{2461}' => Some("2"),
        '\u{2462}' => Some("3"),
        '\u{2463}' => Some("4"),
        '\u{2464}' => Some("5"),
        '\u{2465}' => Some("6"),
        '\u{2466}' => Some("7"),
        '\u{2467}' => Some("8"),
        '\u{2468}' => Some("9"),
        '\u{2469}' => Some("10"),
        '\u{246a}' => Some("11"),
        '\u{246b}' => Some("12"),
        '\u{246c}' => Some("13"),
        '\u{246d}' => Some("14"),
        '\u{246e}' => Some("15"),
        '\u{246f}' => Some("16"),
        '\u{2470}' => Some("17"),
        '\u{2471}' => Some("18"),
        '\u{2472}' => Some("19"),
        '\u{2473}' => Some("20"),
        '\u{2474}' => Some("-1-"),
        '\u{2475}' => Some("-2-"),
        '\u{2476}' => Some("-3-"),
        '\u{2477}' => Some("-4-"),
        '\u{2478}' => Some("-5-"),
        '\u{2479}' => Some("-6-"),
        '\u{247a}' => Some("-7-"),
        '\u{247b}' => Some("-8-"),
        '\u{247c}' => Some("-9-"),
        '\u{247d}' => Some("-10-"),
        '\u{247e}' => Some("-11-"),
        '\u{247f}' => Some("-12-"),
        '\u{2480}' => Some("-13-"),
        '\u{2481}' => Some("-14-"),
        '\u{2482}' => Some("-15-"),
        '\u{2483}' => Some("-16-"),
        '\u{2484}' => Some("-17-"),
        '\u{2485}' => Some("-18-"),
        '\u{2486}' => Some("-19-"),
        '\u{2487}' => Some("-20-"),
        '\u{2488}' => Some("1-"),
        '\u{2489}' => Some("2-"),
        '\u{248a}' => Some("3-"),
        '\u{248b}' => Some("4-"),
        '\u{248c}' => Some("5-"),
        '\u{248d}' => Some("6-"),
        '\u{248e}' => Some("7-"),
        '\u{248f}' => Some("8-"),
        '\u{2490}' => Some("9-"),
        '\u{2491}' => Some("10-"),
        '\u{2492}' => Some("11-"),
        '\u{2493}' => Some("12-"),
        '\u{2494}' => Some("13-"),
        '\u{2495}' => Some("14-"),
        '\u{2496}' => Some("15-"),
        '\u{2497}' => Some("16-"),
        '\u{2498}' => Some("17-"),
        '\u{2499}' => Some("18-"),
        '\u{249a}' => Some("19-"),
        '\u{249b}' => Some("20-"),
        '\u{249c}' => Some("-a-"),
        '\u{249d}' => Some("-b-"),
        '\u{249e}' => Some("-c-"),
        '\u{249f}' => Some("-d-"),
        '\u{24a0}' => Some("-e-"),
        '\u{24a1}' => Some("-f-"),
        '\u{24a2}' => Some("-g-"),
        '\u{24a3}' => Some("-h-"),
        '\u{24a4}' => Some("-i-"),
        '\u{24a5}' => Some("-j-"),
        '\u{24a6}' => Some("-k-"),
        '\u{24a7}' => Some("-l-"),
        '\u{24a8}' => Some("-m-"),
        '\u{24a9}' => Some("-n-"),
        '\u{24aa}' => Some("-o-"),
        '\u{24ab}' => Some("-p-"),
        '\u{24ac}' => Some("-q-"),
        '\u{24ad}' => Some("-r-"),
        '\u{24ae}' => Some("-s-"),
        '\u{24af}' => Some("-t-"),
        '\u{24b0}' => Some("-u-"),
        '\u{24b1}' => Some("-v-"),
        '\u{24b2}' => Some("-w-"),
        '\u{24b3}' => Some("-x-"),
        '\u{24b4}' => Some("-y-"),
        '\u{24b5}' => Some("-z-"),
        '\u{24d0}' => Some("a"),
        '\u{24d1}' => Some("b"),
        '\u{24d2}' => Some("c"),
        '\u{24d3}' => Some("d"),
        '\u{24d4}' => Some("e"),
        '\u{24d5}' => Some("f"),
        '\u{24d6}' => Some("g"),
        '\u{24d7}' => Some("h"),
        '\u{24d8}' => Some("i"),
        '\u{24d9}' => Some("j"),
        '\u{24da}' => Some("k"),
        '\u{24db}' => Some("l"),
        '\u{24dc}' => Some("m"),
        '\u{24dd}' => Some("n"),
        '\u{24de}' => Some("o"),
        '\u{24df}' => Some("p"),
        '\u{24e0}' => Some("q"),
        '\u{24e1}' => Some("r"),
        '\u{24e2}' => Some("s"),
        '\u{24e3}' => Some("t"),
        '\u{24e4}' => Some("u"),
        '\u{24e5}' => Some("v"),
        '\u{24e6}' => Some("w"),
        '\u{24e7}' => Some("x"),
        '\u{24e8}' => Some("y"),
        '\u{24e9}' => Some("z"),
        '\u{24ea}' => Some("0"),
        '\u{2c7c}' => Some("j"),
        '\u{3251}' => Some("21"),
        '\u{3252}' => Some("22"),
        '\u{3253}' => Some("23"),
        '\u{3254}' => Some("24"),
        '\u{3255}' => Some("25"),
        '\u{3256}' => Some("26"),
        '\u{3257}' => Some("27"),
        '\u{3258}' => Some("28"),
        '\u{3259}' => Some("29"),
        '\u{325a}' => Some("30"),
        '\u{325b}' => Some("31"),
        '\u{325c}' => Some("32"),
        '\u{325d}' => Some("33"),
        '\u{325e}' => Some("34"),
        '\u{325f}' => Some("35"),
        '\u{32b1}' => Some("36"),
        '\u{32b2}' => Some("37"),
        '\u{32b3}' => Some("38"),
        '\u{32b4}' => Some("39"),
        '\u{32b5}' => Some("40"),
        '\u{32b6}' => Some("41"),
        '\u{32b7}' => Some("42"),
        '\u{32b8}' => Some("43"),
        '\u{32b9}' => Some("44"),
        '\u{32ba}' => Some("45"),
        '\u{32bb}' => Some("46"),
        '\u{32bc}' => Some("47"),
        '\u{32bd}' => Some("48"),
        '\u{32be}' => Some("49"),
        '\u{32bf}' => Some("50"),
        '\u{32c0}' => Some("1-"),
        '\u{32c1}' => Some("2-"),
        '\u{32c2}' => Some("3-"),
        '\u{32c3}' => Some("4-"),
        '\u{32c4}' => Some("5-"),
        '\u{32c5}' => Some("6-"),
        '\u{32c6}' => Some("7-"),
        '\u{32c7}' => Some("8-"),
        '\u{32c8}' => Some("9-"),
        '\u{32c9}' => Some("10-"),
        '\u{32ca}' => Some("11-"),
        '\u{32cb}' => Some("12-"),
        '\u{32cc}' => Some("-g"),
        '\u{32cd}' => Some("erg"),
        '\u{32ce}' => Some("e-"),
        '\u{3358}' => Some("0-"),
        '\u{3359}' => Some("1-"),
        '\u{335a}' => Some("2-"),
        '\u{335b}' => Some("3-"),
        '\u{335c}' => Some("4-"),
        '\u{335d}' => Some("5-"),
        '\u{335e}' => Some("6-"),
        '\u{335f}' => Some("7-"),
        '\u{3360}' => Some("8-"),
        '\u{3361}' => Some("9-"),
        '\u{3362}' => Some("10-"),
        '\u{3363}' => Some("11-"),
        '\u{3364}' => Some("12-"),
        '\u{3365}' => Some("13-"),
        '\u{3366}' => Some("14-"),
        '\u{3367}' => Some("15-"),
        '\u{3368}' => Some("16-"),
        '\u{3369}' => Some("17-"),
        '\u{336a}' => Some("18-"),
        '\u{336b}' => Some("19-"),
        '\u{336c}' => Some("20-"),
        '\u{336d}' => Some("21-"),
        '\u{336e}' => Some("22-"),
        '\u{336f}' => Some("23-"),
        '\u{3370}' => Some("24-"),
        '\u{3371}' => Some("h-a"),
        '\u{3372}' => Some("da"),
        '\u{3374}' => Some("bar"),
        '\u{3375}' => Some("o-"),
        '\u{3376}' => Some("pc"),
        '\u{3377}' => Some("dm"),
        '\u{3378}' => Some("dm2"),
        '\u{3379}' => Some("dm3"),
        '\u{3380}' => Some("p-"),
        '\u{3381}' => Some("n-"),
        '\u{3383}' => Some("m-"),
        '\u{3384}' => Some("k-"),
        '\u{3388}' => Some("cal"),
        '\u{3389}' => Some("kcal"),
        '\u{338a}' => Some("p-"),
        '\u{338b}' => Some("n-"),
        '\u{338d}' => Some("-g"),
        '\u{338e}' => Some("mg"),
        '\u{338f}' => Some("kg"),
        '\u{3390}' => Some("-z"),
        '\u{3391}' => Some("k-z"),
        '\u{3392}'..='\u{3394}' => Some("--z"),
        '\u{3395}' => Some("-l"),
        '\u{3396}' => Some("ml"),
        '\u{3397}' => Some("dl"),
        '\u{3398}' => Some("kl"),
        '\u{3399}' => Some("fm"),
        '\u{339a}' => Some("nm"),
        '\u{339b}' => Some("-m"),
        '\u{339c}' => Some("mm"),
        '\u{339d}' => Some("cm"),
        '\u{339e}' => Some("km"),
        '\u{339f}' => Some("mm2"),
        '\u{33a0}' => Some("cm2"),
        '\u{33a1}' => Some("m2"),
        '\u{33a2}' => Some("km2"),
        '\u{33a3}' => Some("mm3"),
        '\u{33a4}' => Some("cm3"),
        '\u{33a5}' => Some("m3"),
        '\u{33a6}' => Some("km3"),
        '\u{33a7}' => Some("m-s"),
        '\u{33a8}' => Some("m-s2"),
        '\u{33a9}' => Some("-a"),
        '\u{33aa}' => Some("k-a"),
        '\u{33ab}'..='\u{33ac}' => Some("--a"),
        '\u{33ad}' => Some("rad"),
        '\u{33ae}' => Some("rad-s"),
        '\u{33af}' => Some("rad-s2"),
        '\u{33b0}' => Some("ps"),
        '\u{33b1}' => Some("ns"),
        '\u{33b2}' => Some("-s"),
        '\u{33b3}' => Some("ms"),
        '\u{33b4}' => Some("p-"),
        '\u{33b5}' => Some("n-"),
        '\u{33b7}' => Some("m-"),
        '\u{33b8}' => Some("k-"),
        '\u{33ba}' => Some("p-"),
        '\u{33bb}' => Some("n-"),
        '\u{33bd}' => Some("m-"),
        '\u{33be}' => Some("k-"),
        '\u{33c0}' => Some("k-"),
        '\u{33c2}' => Some("a-m-"),
        '\u{33c3}' => Some("-q"),
        '\u{33c4}' => Some("cc"),
        '\u{33c5}' => Some("cd"),
        '\u{33c6}' => Some("--kg"),
        '\u{33c7}' => Some("-o-"),
        '\u{33c8}' => Some("d-"),
        '\u{33c9}' => Some("-y"),
        '\u{33ca}' => Some("ha"),
        '\u{33cc}' => Some("in"),
        '\u{33cf}' => Some("kt"),
        '\u{33d0}' => Some("lm"),
        '\u{33d1}' => Some("ln"),
        '\u{33d2}' => Some("log"),
        '\u{33d3}' => Some("lx"),
        '\u{33d4}' => Some("mb"),
        '\u{33d5}' => Some("mil"),
        '\u{33d6}' => Some("mol"),
        '\u{33d8}' => Some("p-m-"),
        '\u{33db}' => Some("sr"),
        '\u{33dc}' => Some("-v"),
        '\u{33dd}' => Some("-b"),
        '\u{33de}'..='\u{33df}' => Some("--m"),
        '\u{33e0}' => Some("1-"),
        '\u{33e1}' => Some("2-"),
        '\u{33e2}' => Some("3-"),
        '\u{33e3}' => Some("4-"),
        '\u{33e4}' => Some("5-"),
        '\u{33e5}' => Some("6-"),
        '\u{33e6}' => Some("7-"),
        '\u{33e7}' => Some("8-"),
        '\u{33e8}' => Some("9-"),
        '\u{33e9}' => Some("10-"),
        '\u{33ea}' => Some("11-"),
        '\u{33eb}' => Some("12-"),
        '\u{33ec}' => Some("13-"),
        '\u{33ed}' => Some("14-"),
        '\u{33ee}' => Some("15-"),
        '\u{33ef}' => Some("16-"),
        '\u{33f0}' => Some("17-"),
        '\u{33f1}' => Some("18-"),
        '\u{33f2}' => Some("19-"),
        '\u{33f3}' => Some("20-"),
        '\u{33f4}' => Some("21-"),
        '\u{33f5}' => Some("22-"),
        '\u{33f6}' => Some("23-"),
        '\u{33f7}' => Some("24-"),
        '\u{33f8}' => Some("25-"),
        '\u{33f9}' => Some("26-"),
        '\u{33fa}' => Some("27-"),
        '\u{33fb}' => Some("28-"),
        '\u{33fc}' => Some("29-"),
        '\u{33fd}' => Some("30-"),
        '\u{33fe}' => Some("31-"),
        '\u{33ff}' => Some("gal"),
        '\u{fb00}' => Some("ff"),
        '\u{fb01}' => Some("fi"),
        '\u{fb02}' => Some("fl"),
        '\u{fb03}' => Some("ffi"),
        '\u{fb04}' => Some("ffl"),
        '\u{fb05}'..='\u{fb06}' => Some("st"),
        '\u{fe33}'..='\u{fe34}' => Some("_"),
        '\u{fe4d}'..='\u{fe4f}' => Some("_"),
        '\u{ff10}' => Some("0"),
        '\u{ff11}' => Some("1"),
        '\u{ff12}' => Some("2"),
        '\u{ff13}' => Some("3"),
        '\u{ff14}' => Some("4"),
        '\u{ff15}' => Some("5"),
        '\u{ff16}' => Some("6"),
        '\u{ff17}' => Some("7"),
        '\u{ff18}' => Some("8"),
        '\u{ff19}' => Some("9"),
        '\u{ff3f}' => Some("_"),
        '\u{ff41}' => Some("a"),
        '\u{ff42}' => Some("b"),
        '\u{ff43}' => Some("c"),
        '\u{ff44}' => Some("d"),
        '\u{ff45}' => Some("e"),
        '\u{ff46}' => Some("f"),
        '\u{ff47}' => Some("g"),
        '\u{ff48}' => Some("h"),
        '\u{ff49}' => Some("i"),
        '\u{ff4a}' => Some("j"),
        '\u{ff4b}' => Some("k"),
        '\u{ff4c}' => Some("l"),
        '\u{ff4d}' => Some("m"),
        '\u{ff4e}' => Some("n"),
        '\u{ff4f}' => Some("o"),
        '\u{ff50}' => Some("p"),
        '\u{ff51}' => Some("q"),
        '\u{ff52}' => Some("r"),
        '\u{ff53}' => Some("s"),
        '\u{ff54}' => Some("t"),
        '\u{ff55}' => Some("u"),
        '\u{ff56}' => Some("v"),
        '\u{ff57}' => Some("w"),
        '\u{ff58}' => Some("x"),
        '\u{ff59}' => Some("y"),
        '\u{ff5a}' => Some("z"),
        '\u{107a5}' => Some("q"),
        '\u{1d41a}' => Some("a"),
        '\u{1d41b}' => Some("b"),
        '\u{1d41c}' => Some("c"),
        '\u{1d41d}' => Some("d"),
        '\u{1d41e}' => Some("e"),
        '\u{1d41f}' => Some("f"),
        '\u{1d420}' => Some("g"),
        '\u{1d421}' => Some("h"),
        '\u{1d422}' => Some("i"),
        '\u{1d423}' => Some("j"),
        '\u{1d424}' => Some("k"),
        '\u{1d425}' => Some("l"),
        '\u{1d426}' => Some("m"),
        '\u{1d427}' => Some("n"),
        '\u{1d428}' => Some("o"),
        '\u{1d429}' => Some("p"),
        '\u{1d42a}' => Some("q"),
        '\u{1d42b}' => Some("r"),
        '\u{1d42c}' => Some("s"),
        '\u{1d42d}' => Some("t"),
        '\u{1d42e}' => Some("u"),
        '\u{1d42f}' => Some("v"),
        '\u{1d430}' => Some("w"),
        '\u{1d431}' => Some("x"),
        '\u{1d432}' => Some("y"),
        '\u{1d433}' => Some("z"),
        '\u{1d44e}' => Some("a"),
        '\u{1d44f}' => Some("b"),
        '\u{1d450}' => Some("c"),
        '\u{1d451}' => Some("d"),
        '\u{1d452}' => Some("e"),
        '\u{1d453}' => Some("f"),
        '\u{1d454}' => Some("g"),
        '\u{1d456}' => Some("i"),
        '\u{1d457}' => Some("j"),
        '\u{1d458}' => Some("k"),
        '\u{1d459}' => Some("l"),
        '\u{1d45a}' => Some("m"),
        '\u{1d45b}' => Some("n"),
        '\u{1d45c}' => Some("o"),
        '\u{1d45d}' => Some("p"),
        '\u{1d45e}' => Some("q"),
        '\u{1d45f}' => Some("r"),
        '\u{1d460}' => Some("s"),
        '\u{1d461}' => Some("t"),
        '\u{1d462}' => Some("u"),
        '\u{1d463}' => Some("v"),
        '\u{1d464}' => Some("w"),
        '\u{1d465}' => Some("x"),
        '\u{1d466}' => Some("y"),
        '\u{1d467}' => Some("z"),
        '\u{1d482}' => Some("a"),
        '\u{1d483}' => Some("b"),
        '\u{1d484}' => Some("c"),
        '\u{1d485}' => Some("d"),
        '\u{1d486}' => Some("e"),
        '\u{1d487}' => Some("f"),
        '\u{1d488}' => Some("g"),
        '\u{1d489}' => Some("h"),
        '\u{1d48a}' => Some("i"),
        '\u{1d48b}' => Some("j"),
        '\u{1d48c}' => Some("k"),
        '\u{1d48d}' => Some("l"),
        '\u{1d48e}' => Some("m"),
        '\u{1d48f}' => Some("n"),
        '\u{1d490}' => Some("o"),
        '\u{1d491}' => Some("p"),
        '\u{1d492}' => Some("q"),
        '\u{1d493}' => Some("r"),
        '\u{1d494}' => Some("s"),
        '\u{1d495}' => Some("t"),
        '\u{1d496}' => Some("u"),
        '\u{1d497}' => Some("v"),
        '\u{1d498}' => Some("w"),
        '\u{1d499}' => Some("x"),
        '\u{1d49a}' => Some("y"),
        '\u{1d49b}' => Some("z"),
        '\u{1d4b6}' => Some("a"),
        '\u{1d4b7}' => Some("b"),
        '\u{1d4b8}' => Some("c"),
        '\u{1d4b9}' => Some("d"),
        '\u{1d4bb}' => Some("f"),
        '\u{1d4bd}' => Some("h"),
        '\u{1d4be}' => Some("i"),
        '\u{1d4bf}' => Some("j"),
        '\u{1d4c0}' => Some("k"),
        '\u{1d4c1}' => Some("l"),
        '\u{1d4c2}' => Some("m"),
        '\u{1d4c3}' => Some("n"),
        '\u{1d4c5}' => Some("p"),
        '\u{1d4c6}' => Some("q"),
        '\u{1d4c7}' => Some("r"),
        '\u{1d4c8}' => Some("s"),
        '\u{1d4c9}' => Some("t"),
        '\u{1d4ca}' => Some("u"),
        '\u{1d4cb}' => Some("v"),
        '\u{1d4cc}' => Some("w"),
        '\u{1d4cd}' => Some("x"),
        '\u{1d4ce}' => Some("y"),
        '\u{1d4cf}' => Some("z"),
        '\u{1d4ea}' => Some("a"),
        '\u{1d4eb}' => Some("b"),
        '\u{1d4ec}' => Some("c"),
        '\u{1d4ed}' => Some("d"),
        '\u{1d4ee}' => Some("e"),
        '\u{1d4ef}' => Some("f"),
        '\u{1d4f0}' => Some("g"),
        '\u{1d4f1}' => Some("h"),
        '\u{1d4f2}' => Some("i"),
        '\u{1d4f3}' => Some("j"),
        '\u{1d4f4}' => Some("k"),
        '\u{1d4f5}' => Some("l"),
        '\u{1d4f6}' => Some("m"),
        '\u{1d4f7}' => Some("n"),
        '\u{1d4f8}' => Some("o"),
        '\u{1d4f9}' => Some("p"),
        '\u{1d4fa}' => Some("q"),
        '\u{1d4fb}' => Some("r"),
        '\u{1d4fc}' => Some("s"),
        '\u{1d4fd}' => Some("t"),
        '\u{1d4fe}' => Some("u"),
        '\u{1d4ff}' => Some("v"),
        '\u{1d500}' => Some("w"),
        '\u{1d501}' => Some("x"),
        '\u{1d502}' => Some("y"),
        '\u{1d503}' => Some("z"),
        '\u{1d51e}' => Some("a"),
        '\u{1d51f}' => Some("b"),
        '\u{1d520}' => Some("c"),
        '\u{1d521}' => Some("d"),
        '\u{1d522}' => Some("e"),
        '\u{1d523}' => Some("f"),
        '\u{1d524}' => Some("g"),
        '\u{1d525}' => Some("h"),
        '\u{1d526}' => Some("i"),
        '\u{1d527}' => Some("j"),
        '\u{1d528}' => Some("k"),
        '\u{1d529}' => Some("l"),
        '\u{1d52a}' => Some("m"),
        '\u{1d52b}' => Some("n"),
        '\u{1d52c}' => Some("o"),
        '\u{1d52d}' => Some("p"),
        '\u{1d52e}' => Some("q"),
        '\u{1d52f}' => Some("r"),
        '\u{1d530}' => Some("s"),
        '\u{1d531}' => Some("t"),
        '\u{1d532}' => Some("u"),
        '\u{1d533}' => Some("v"),
        '\u{1d534}' => Some("w"),
        '\u{1d535}' => Some("x"),
        '\u{1d536}' => Some("y"),
        '\u{1d537}' => Some("z"),
        '\u{1d552}' => Some("a"),
        '\u{1d553}' => Some("b"),
        '\u{1d554}' => Some("c"),
        '\u{1d555}' => Some("d"),
        '\u{1d556}' => Some("e"),
        '\u{1d557}' => Some("f"),
        '\u{1d558}' => Some("g"),
        '\u{1d559}' => Some("h"),
        '\u{1d55a}' => Some("i"),
        '\u{1d55b}' => Some("j"),
        '\u{1d55c}' => Some("k"),
        '\u{1d55d}' => Some("l"),
        '\u{1d55e}' => Some("m"),
        '\u{1d55f}' => Some("n"),
        '\u{1d560}' => Some("o"),
        '\u{1d561}' => Some("p"),
        '\u{1d562}' => Some("q"),
        '\u{1d563}' => Some("r"),
        '\u{1d564}' => Some("s"),
        '\u{1d565}' => Some("t"),
        '\u{1d566}' => Some("u"),
        '\u{1d567}' => Some("v"),
        '\u{1d568}' => Some("w"),
        '\u{1d569}' => Some("x"),
        '\u{1d56a}' => Some("y"),
        '\u{1d56b}' => Some("z"),
        '\u{1d586}' => Some("a"),
        '\u{1d587}' => Some("b"),
        '\u{1d588}' => Some("c"),
        '\u{1d589}' => Some("d"),
        '\u{1d58a}' => Some("e"),
        '\u{1d58b}' => Some("f"),
        '\u{1d58c}' => Some("g"),
        '\u{1d58d}' => Some("h"),
        '\u{1d58e}' => Some("i"),
        '\u{1d58f}' => Some("j"),
        '\u{1d590}' => Some("k"),
        '\u{1d591}' => Some("l"),
        '\u{1d592}' => Some("m"),
        '\u{1d593}' => Some("n"),
        '\u{1d594}' => Some("o"),
        '\u{1d595}' => Some("p"),
        '\u{1d596}' => Some("q"),
        '\u{1d597}' => Some("r"),
        '\u{1d598}' => Some("s"),
        '\u{1d599}' => Some("t"),
        '\u{1d59a}' => Some("u"),
        '\u{1d59b}' => Some("v"),
        '\u{1d59c}' => Some("w"),
        '\u{1d59d}' => Some("x"),
        '\u{1d59e}' => Some("y"),
        '\u{1d59f}' => Some("z"),
        '\u{1d5ba}' => Some("a"),
        '\u{1d5bb}' => Some("b"),
        '\u{1d5bc}' => Some("c"),
        '\u{1d5bd}' => Some("d"),
        '\u{1d5be}' => Some("e"),
        '\u{1d5bf}' => Some("f"),
        '\u{1d5c0}' => Some("g"),
        '\u{1d5c1}' => Some("h"),
        '\u{1d5c2}' => Some("i"),
        '\u{1d5c3}' => Some("j"),
        '\u{1d5c4}' => Some("k"),
        '\u{1d5c5}' => Some("l"),
        '\u{1d5c6}' => Some("m"),
        '\u{1d5c7}' => Some("n"),
        '\u{1d5c8}' => Some("o"),
        '\u{1d5c9}' => Some("p"),
        '\u{1d5ca}' => Some("q"),
        '\u{1d5cb}' => Some("r"),
        '\u{1d5cc}' => Some("s"),
        '\u{1d5cd}' => Some("t"),
        '\u{1d5ce}' => Some("u"),
        '\u{1d5cf}' => Some("v"),
        '\u{1d5d0}' => Some("w"),
        '\u{1d5d1}' => Some("x"),
        '\u{1d5d2}' => Some("y"),
        '\u{1d5d3}' => Some("z"),
        '\u{1d5ee}' => Some("a"),
        '\u{1d5ef}' => Some("b"),
        '\u{1d5f0}' => Some("c"),
        '\u{1d5f1}' => Some("d"),
        '\u{1d5f2}' => Some("e"),
        '\u{1d5f3}' => Some("f"),
        '\u{1d5f4}' => Some("g"),
        '\u{1d5f5}' => Some("h"),
        '\u{1d5f6}' => Some("i"),
        '\u{1d5f7}' => Some("j"),
        '\u{1d5f8}' => Some("k"),
        '\u{1d5f9}' => Some("l"),
        '\u{1d5fa}' => Some("m"),
        '\u{1d5fb}' => Some("n"),
        '\u{1d5fc}' => Some("o"),
        '\u{1d5fd}' => Some("p"),
        '\u{1d5fe}' => Some("q"),
        '\u{1d5ff}' => Some("r"),
        '\u{1d600}' => Some("s"),
        '\u{1d601}' => Some("t"),
        '\u{1d602}' => Some("u"),
        '\u{1d603}' => Some("v"),
        '\u{1d604}' => Some("w"),
        '\u{1d605}' => Some("x"),
        '\u{1d606}' => Some("y"),
        '\u{1d607}' => Some("z"),
        '\u{1d622}' => Some("a"),
        '\u{1d623}' => Some("b"),
        '\u{1d624}' => Some("c"),
        '\u{1d625}' => Some("d"),
        '\u{1d626}' => Some("e"),
        '\u{1d627}' => Some("f"),
        '\u{1d628}' => Some("g"),
        '\u{1d629}' => Some("h"),
        '\u{1d62a}' => Some("i"),
        '\u{1d62b}' => Some("j"),
        '\u{1d62c}' => Some("k"),
        '\u{1d62d}' => Some("l"),
        '\u{1d62e}' => Some("m"),
        '\u{1d62f}' => Some("n"),
        '\u{1d630}' => Some("o"),
        '\u{1d631}' => Some("p"),
        '\u{1d632}' => Some("q"),
        '\u{1d633}' => Some("r"),
        '\u{1d634}' => Some("s"),
        '\u{1d635}' => Some("t"),
        '\u{1d636}' => Some("u"),
        '\u{1d637}' => Some("v"),
        '\u{1d638}' => Some("w"),
        '\u{1d639}' => Some("x"),
        '\u{1d63a}' => Some("y"),
        '\u{1d63b}' => Some("z"),
        '\u{1d656}' => Some("a"),
        '\u{1d657}' => Some("b"),
        '\u{1d658}' => Some("c"),
        '\u{1d659}' => Some("d"),
        '\u{1d65a}' => Some("e"),
        '\u{1d65b}' => Some("f"),
        '\u{1d65c}' => Some("g"),
        '\u{1d65d}' => Some("h"),
        '\u{1d65e}' => Some("i"),
        '\u{1d65f}' => Some("j"),
        '\u{1d660}' => Some("k"),
        '\u{1d661}' => Some("l"),
        '\u{1d662}' => Some("m"),
        '\u{1d663}' => Some("n"),
        '\u{1d664}' => Some("o"),
        '\u{1d665}' => Some("p"),
        '\u{1d666}' => Some("q"),
        '\u{1d667}' => Some("r"),
        '\u{1d668}' => Some("s"),
        '\u{1d669}' => Some("t"),
        '\u{1d66a}' => Some("u"),
        '\u{1d66b}' => Some("v"),
        '\u{1d66c}' => Some("w"),
        '\u{1d66d}' => Some("x"),
        '\u{1d66e}' => Some("y"),
        '\u{1d66f}' => Some("z"),
        '\u{1d68a}' => Some("a"),
        '\u{1d68b}' => Some("b"),
        '\u{1d68c}' => Some("c"),
        '\u{1d68d}' => Some("d"),
        '\u{1d68e}' => Some("e"),
        '\u{1d68f}' => Some("f"),
        '\u{1d690}' => Some("g"),
        '\u{1d691}' => Some("h"),
        '\u{1d692}' => Some("i"),
        '\u{1d693}' => Some("j"),
        '\u{1d694}' => Some("k"),
        '\u{1d695}' => Some("l"),
        '\u{1d696}' => Some("m"),
        '\u{1d697}' => Some("n"),
        '\u{1d698}' => Some("o"),
        '\u{1d699}' => Some("p"),
        '\u{1d69a}' => Some("q"),
        '\u{1d69b}' => Some("r"),
        '\u{1d69c}' => Some("s"),
        '\u{1d69d}' => Some("t"),
        '\u{1d69e}' => Some("u"),
        '\u{1d69f}' => Some("v"),
        '\u{1d6a0}' => Some("w"),
        '\u{1d6a1}' => Some("x"),
        '\u{1d6a2}' => Some("y"),
        '\u{1d6a3}' => Some("z"),
        '\u{1d7ce}' => Some("0"),
        '\u{1d7cf}' => Some("1"),
        '\u{1d7d0}' => Some("2"),
        '\u{1d7d1}' => Some("3"),
        '\u{1d7d2}' => Some("4"),
        '\u{1d7d3}' => Some("5"),
        '\u{1d7d4}' => Some("6"),
        '\u{1d7d5}' => Some("7"),
        '\u{1d7d6}' => Some("8"),
        '\u{1d7d7}' => Some("9"),
        '\u{1d7d8}' => Some("0"),
        '\u{1d7d9}' => Some("1"),
        '\u{1d7da}' => Some("2"),
        '\u{1d7db}' => Some("3"),
        '\u{1d7dc}' => Some("4"),
        '\u{1d7dd}' => Some("5"),
        '\u{1d7de}' => Some("6"),
        '\u{1d7df}' => Some("7"),
        '\u{1d7e0}' => Some("8"),
        '\u{1d7e1}' => Some("9"),
        '\u{1d7e2}' => Some("0"),
        '\u{1d7e3}' => Some("1"),
        '\u{1d7e4}' => Some("2"),
        '\u{1d7e5}' => Some("3"),
        '\u{1d7e6}' => Some("4"),
        '\u{1d7e7}' => Some("5"),
        '\u{1d7e8}' => Some("6"),
        '\u{1d7e9}' => Some("7"),
        '\u{1d7ea}' => Some("8"),
        '\u{1d7eb}' => Some("9"),
        '\u{1d7ec}' => Some("0"),
        '\u{1d7ed}' => Some("1"),
        '\u{1d7ee}' => Some("2"),
        '\u{1d7ef}' => Some("3"),
        '\u{1d7f0}' => Some("4"),
        '\u{1d7f1}' => Some("5"),
        '\u{1d7f2}' => Some("6"),
        '\u{1d7f3}' => Some("7"),
        '\u{1d7f4}' => Some("8"),
        '\u{1d7f5}' => Some("9"),
        '\u{1d7f6}' => Some("0"),
        '\u{1d7f7}' => Some("1"),
        '\u{1d7f8}' => Some("2"),
        '\u{1d7f9}' => Some("3"),
        '\u{1d7fa}' => Some("4"),
        '\u{1d7fb}' => Some("5"),
        '\u{1d7fc}' => Some("6"),
        '\u{1d7fd}' => Some("7"),
        '\u{1d7fe}' => Some("8"),
        '\u{1d7ff}' => Some("9"),
        '\u{1f100}'..='\u{1f101}' => Some("0-"),
        '\u{1f102}' => Some("1-"),
        '\u{1f103}' => Some("2-"),
        '\u{1f104}' => Some("3-"),
        '\u{1f105}' => Some("4-"),
        '\u{1f106}' => Some("5-"),
        '\u{1f107}' => Some("6-"),
        '\u{1f108}' => Some("7-"),
        '\u{1f109}' => Some("8-"),
        '\u{1f10a}' => Some("9-"),
        _ => None,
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
            ("Łódź", "odz"),
            ("ﬁle", "file"),
            ("ＡＢＣ １２３", "abc-123"),
            ("①②", "12"),
            ("½", "1-2"),
            ("Æther", "ther"),
            ("e\u{301}", "e"),
            ("a__b--c  d", "a__b-c-d"),
            ("---", ""),
            ("---a---", "a"),
            ("München–Berlin", "muenchen-berlin"),
            ("İ", "i"),
            ("x⒜y", "x-a-y"),
            ("Ⅻ", "xii"),
            ("ᵃᵇ", "ab"),
            ("㏄", "cc"),
            ("a🐈b", "a-b"),
            ("Ｘ", "x"),
            ("ﬀ", "ff"),
            ("ǆungla", "dzungla"),
            ("𝟏𝟐", "12"),
            ("𝐚𝐛", "ab"),
            ("№5", "o5"),
            ("Kelvin", "kelvin"),
            ("ꮎ", ""),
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
