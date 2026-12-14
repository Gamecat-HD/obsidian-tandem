//! Port der Markdown-Vorschau (app.js 4107-4367): baut nur Knoten (kein
//! HTML-Parsing), Links nur http(s)/mailto/intern; Frontmatter, Tabellen,
//! Callouts, Zeilenumbrüche, %%Kommentare%%, #tags, ![[bild|breite]],
//! Fußnoten, $Formeln$ als Text.
use lumen::{el, fragment, View};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::core::json::J;
use crate::core::util::{basename, display_name, ext_of};
use crate::shared::files::is_img_ext;

#[derive(Clone, Default)]
pub struct MdOpts {
    /// Wikilink-Ziel auflösen -> Datei-Eintrag (mit `id`, `path`, `kind`) oder None.
    pub resolve: Option<Rc<dyn Fn(&str) -> Option<Value>>>,
    /// Roh-URL für eine Datei-ID (Bilder/Einbettungen).
    pub raw: Option<Rc<dyn Fn(&str) -> String>>,
    /// Link für einen Datei-Eintrag (Standard `#/vault/{space}/{id}`).
    pub href: Option<Rc<dyn Fn(&Value) -> String>>,
}

pub fn render_markdown(src: &str, opts: &MdOpts) -> View {
    let cx = Ctx {
        opts,
        notes: Rc::new(RefCell::new(Vec::new())),
        link_depth: Cell::new(0),
    };
    render_inner(src, &cx, true)
}

// ---------------------------------------------------------------------------
// Kleine Helfer (app.js 176-182, 1240)

// ---------------------------------------------------------------------------
// Callouts

const CALLOUT_LABELS: &[(&str, &str)] = &[
    ("note", "Hinweis"),
    ("info", "Info"),
    ("tip", "Tipp"),
    ("hint", "Tipp"),
    ("important", "Wichtig"),
    ("success", "Erledigt"),
    ("check", "Erledigt"),
    ("done", "Erledigt"),
    ("question", "Frage"),
    ("help", "Frage"),
    ("faq", "Frage"),
    ("warning", "Warnung"),
    ("caution", "Achtung"),
    ("attention", "Achtung"),
    ("failure", "Fehlgeschlagen"),
    ("fail", "Fehlgeschlagen"),
    ("missing", "Fehlt"),
    ("danger", "Gefahr"),
    ("error", "Fehler"),
    ("bug", "Fehler"),
    ("example", "Beispiel"),
    ("quote", "Zitat"),
    ("cite", "Zitat"),
    ("abstract", "Zusammenfassung"),
    ("summary", "Zusammenfassung"),
    ("tldr", "Zusammenfassung"),
    ("todo", "Aufgabe"),
];

fn callout_label(ty: &str) -> Option<&'static str> {
    CALLOUT_LABELS
        .iter()
        .find(|(k, _)| *k == ty)
        .map(|(_, v)| *v)
}

fn callout_tone(ty: &str) -> &'static str {
    match ty {
        "warning" | "caution" | "attention" => "warn",
        "danger" | "error" | "bug" | "failure" | "fail" | "missing" => "danger",
        "success" | "check" | "done" | "tip" | "hint" => "ok",
        _ => "accent",
    }
}

// ---------------------------------------------------------------------------
// Fußnoten-Zustand

struct Note {
    id: String,
    text: String,
    n: usize,
}

struct Ctx<'a> {
    opts: &'a MdOpts,
    notes: Rc<RefCell<Vec<Note>>>,
    /// Verhindert verschachtelte Links (JS würde bei URL-Text endlos rekursieren).
    link_depth: Cell<usize>,
}

impl<'a> Ctx<'a> {
    fn set_note(&self, id: &str, text: &str) {
        let mut notes = self.notes.borrow_mut();
        if let Some(n) = notes.iter_mut().find(|n| n.id == id) {
            n.text = text.to_string();
            n.n = 0;
        } else {
            notes.push(Note {
                id: id.to_string(),
                text: text.to_string(),
                n: 0,
            });
        }
    }

    fn note_ref(&self, id: &str) -> Option<(String, usize)> {
        let mut notes = self.notes.borrow_mut();
        let idx = notes.iter().position(|n| n.id == id)?;
        if notes[idx].n == 0 {
            let max = notes.iter().map(|n| n.n).max().unwrap_or(0);
            notes[idx].n = max + 1;
        }
        Some((notes[idx].text.clone(), notes[idx].n))
    }
}

// ---------------------------------------------------------------------------
// Texthilfen

fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn trim_js(s: &str) -> &str {
    s.trim_matches(is_space)
}

fn starts_ws(s: &str) -> bool {
    s.chars().next().map(is_space).unwrap_or(false)
}

fn skip_ws_chars(s: &str, mut idx: usize) -> usize {
    while idx < s.len() {
        match s[idx..].chars().next() {
            Some(c) if is_space(c) => idx += c.len_utf8(),
            _ => break,
        }
    }
    idx
}

fn next_char_idx(s: &str, idx: usize) -> usize {
    match s[idx..].chars().next() {
        Some(c) => idx + c.len_utf8(),
        None => idx,
    }
}

fn prev_char(s: &str, idx: usize) -> Option<char> {
    s[..idx].chars().next_back()
}

fn char_at(s: &str, idx: usize) -> Option<char> {
    s[idx..].chars().next()
}

// ---------------------------------------------------------------------------
// Einstieg / Blöcke

fn render_inner(src: &str, cx: &Ctx, top: bool) -> View {
    let normalized = src.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned = strip_comments(&normalized);
    let mut lines: Vec<&str> = cleaned.split('\n').collect();
    let mut out: Vec<View> = Vec::new();
    let mut i = 0usize;

    // Frontmatter (nur ganz oben)
    if top && lines.first().copied() == Some("---") {
        let end = lines.iter().enumerate().skip(1).find(|(_, l)| **l == "---").map(|(k, _)| k);
        if let Some(end) = end {
            if end > 0 {
                out.push(frontmatter_el(&lines[1..end]));
                i = end + 1;
            }
        }
    }
    // Fußnoten-Definitionen einsammeln
    if top {
        let mut kept: Vec<&str> = Vec::with_capacity(lines.len());
        for (k, l) in lines.iter().enumerate() {
            if k < i {
                kept.push(l);
                continue;
            }
            if let Some((id, text)) = parse_footnote_def(l) {
                cx.set_note(id, text);
                continue;
            }
            kept.push(l);
        }
        lines = kept;
    }

    let mut para: Vec<&str> = Vec::new();
    while i < lines.len() {
        let line = lines[i];

        // Code-Fence
        if let Some((fence, lang)) = parse_fence_open(line) {
            flush_para(&mut out, &mut para, cx);
            i += 1;
            let mut buf: Vec<&str> = Vec::new();
            while i < lines.len() && !trim_js(lines[i]).starts_with(&fence) {
                buf.push(lines[i]);
                i += 1;
            }
            i += 1;
            let text = buf.join("\n");
            if lang == "math" {
                out.push(
                    el("pre")
                        .class("math")
                        .child(el("code").child(text).build())
                        .build(),
                );
            } else {
                let code = if !lang.is_empty() {
                    let sanitized: String = lang
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                        .collect();
                    el("code")
                        .class(&format!("lang-{}", sanitized))
                        .child(text)
                        .build()
                } else {
                    el("code").child(text).build()
                };
                out.push(el("pre").child(code).build());
            }
            continue;
        }
        // $$-Block
        if trim_js(line) == "$$" {
            flush_para(&mut out, &mut para, cx);
            i += 1;
            let mut buf: Vec<&str> = Vec::new();
            while i < lines.len() && trim_js(lines[i]) != "$$" {
                buf.push(lines[i]);
                i += 1;
            }
            i += 1;
            out.push(
                el("pre")
                    .class("math")
                    .child(el("code").child(buf.join("\n")).build())
                    .build(),
            );
            continue;
        }
        if trim_js(line).is_empty() {
            flush_para(&mut out, &mut para, cx);
            i += 1;
            continue;
        }
        // Überschrift
        if let Some((level, text)) = parse_heading(line) {
            flush_para(&mut out, &mut para, cx);
            out.push(
                el(&format!("h{}", level))
                    .children(inline(&text, cx))
                    .build(),
            );
            i += 1;
            continue;
        }
        // Trennlinie
        if is_hr(line) {
            flush_para(&mut out, &mut para, cx);
            out.push(el("hr").build());
            i += 1;
            continue;
        }
        // Zitat / Callout
        if is_quote_line(line) {
            flush_para(&mut out, &mut para, cx);
            let mut buf: Vec<&str> = Vec::new();
            while i < lines.len() && is_quote_line(lines[i]) {
                buf.push(strip_quote_marker(lines[i]));
                i += 1;
            }
            if let Some((ty, orig, sign, title)) = parse_callout_header(buf[0]) {
                let label = if !title.is_empty() {
                    title
                } else if let Some(l) = callout_label(&ty) {
                    l.to_string()
                } else {
                    orig
                };
                let title_view = inline(&label, cx);
                let inner_src = buf[1..].join("\n");
                let content = render_inner(&inner_src, cx, false);
                let body = el("div").class("callout-body").child(content).build();
                let mut boxv = el("div").class("callout").class(callout_tone(&ty)).attr("data-type", ty.clone());
                if let Some(sign) = sign {
                    let mut det = el("details");
                    if sign == '+' {
                        det = det.attr("open", "");
                    }
                    det = det
                        .child(
                            el("summary")
                                .class("callout-title")
                                .children(title_view.clone())
                                .build(),
                        )
                        .child(body);
                    boxv = boxv.child(det.build());
                } else {
                    boxv = boxv
                        .child(
                            el("div")
                                .class("callout-title")
                                .children(title_view)
                                .build(),
                        )
                        .child(body);
                }
                out.push(boxv.build());
            } else {
                let inner_src = buf.join("\n");
                out.push(
                    el("blockquote")
                        .child(render_inner(&inner_src, cx, false))
                        .build(),
                );
            }
            continue;
        }
        // Tabelle
        if line.contains('|')
            && i + 1 < lines.len()
            && lines[i + 1].contains('-')
            && is_table_sep(lines[i + 1])
        {
            flush_para(&mut out, &mut para, cx);
            let head = split_table_cells(line);
            let sep_cells = split_table_cells(lines[i + 1]);
            let align: Vec<Option<char>> = sep_cells
                .iter()
                .map(|c| {
                    if c.starts_with(':') && c.ends_with(':') {
                        Some('c')
                    } else if c.ends_with(':') {
                        Some('r')
                    } else {
                        None
                    }
                })
                .collect();
            i += 2;
            let mut body: Vec<Vec<String>> = Vec::new();
            while i < lines.len() && lines[i].contains('|') && !trim_js(lines[i]).is_empty() {
                body.push(split_table_cells(lines[i]));
                i += 1;
            }
            let mut tr_head = el("tr");
            for (k, c) in head.iter().enumerate() {
                let mut th = el("th");
                if let Some(Some(a)) = align.get(k) {
                    th = th.class(&format!("al-{}", a));
                }
                tr_head = tr_head.child(th.children(inline(c, cx)).build());
            }
            let thead = el("thead").child(tr_head.build()).build();
            let mut tbody = el("tbody");
            for r in &body {
                let mut tr = el("tr");
                for (k, _) in head.iter().enumerate() {
                    let mut td = el("td");
                    if let Some(Some(a)) = align.get(k) {
                        td = td.class(&format!("al-{}", a));
                    }
                    let cell = r.get(k).map(|s| s.as_str()).unwrap_or("");
                    td = td.children(inline(cell, cx));
                    tr = tr.child(td.build());
                }
                tbody = tbody.child(tr.build());
            }
            let table = el("table")
                .class("table")
                .child(thead)
                .child(tbody.build())
                .build();
            out.push(el("div").class("table-wrap").class("md-table").child(table).build());
            continue;
        }
        // Liste
        if is_list_start(line) {
            flush_para(&mut out, &mut para, cx);
            let (view, next) = parse_list(&lines, i, cx);
            out.push(view);
            i = next;
            continue;
        }
        para.push(line);
        i += 1;
    }
    flush_para(&mut out, &mut para, cx);

    // Fußnoten am Ende
    if top {
        let mut used: Vec<String> = Vec::new();
        {
            let notes = cx.notes.borrow();
            let mut refs: Vec<&Note> = notes.iter().filter(|n| n.n > 0).collect();
            refs.sort_by_key(|n| n.n);
            for n in refs {
                used.push(n.text.clone());
            }
        }
        if !used.is_empty() {
            let mut ol = el("ol");
            for text in &used {
                ol = ol.child(el("li").children(inline(text, cx)).build());
            }
            out.push(
                el("section")
                    .class("footnotes")
                    .attr("aria-label", "Fußnoten")
                    .child(el("hr").build())
                    .child(ol.build())
                    .build(),
            );
        }
    }

    fragment(out)
}

fn flush_para(out: &mut Vec<View>, para: &mut Vec<&str>, cx: &Ctx) {
    if para.is_empty() {
        return;
    }
    let mut p = el("p");
    for (k, l) in para.iter().enumerate() {
        if k > 0 {
            p = p.child(el("br").build());
        }
        p = p.children(inline(l, cx));
    }
    out.push(p.build());
    para.clear();
}

fn strip_comments(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    loop {
        match rest.find("%%") {
            None => {
                out.push_str(rest);
                break;
            }
            Some(a) => {
                let after = &rest[a + 2..];
                match after.find("%%") {
                    None => {
                        out.push_str(rest);
                        break;
                    }
                    Some(b) => {
                        out.push_str(&rest[..a]);
                        rest = &after[b + 2..];
                    }
                }
            }
        }
    }
    out
}

fn parse_footnote_def(l: &str) -> Option<(&str, &str)> {
    if !l.starts_with("[^") {
        return None;
    }
    let mut idx = 2usize;
    let start = idx;
    while idx < l.len() {
        let c = char_at(l, idx)?;
        if c == ']' || is_space(c) {
            break;
        }
        idx += c.len_utf8();
    }
    if idx == start {
        return None;
    }
    let id = &l[start..idx];
    if !l[idx..].starts_with("]:") {
        return None;
    }
    idx += 2;
    idx = skip_ws_chars(l, idx);
    Some((id, &l[idx..]))
}

fn parse_fence_open(line: &str) -> Option<(String, String)> {
    let mut idx = skip_ws_chars(line, 0);
    let c = char_at(line, idx)?;
    if c != '`' && c != '~' {
        return None;
    }
    let start = idx;
    while idx < line.len() && char_at(line, idx) == Some(c) {
        idx += 1;
    }
    let run = idx - start;
    if run < 3 {
        return None;
    }
    let fence = line[start..idx].to_string();
    idx = skip_ws_chars(line, idx);
    let lang_start = idx;
    while idx < line.len() {
        match char_at(line, idx) {
            Some(ch) if ch.is_ascii_alphanumeric() || ch == '_' || ch == '+' || ch == '-' => {
                idx += 1;
            }
            _ => break,
        }
    }
    Some((fence, line[lang_start..idx].to_string()))
}

fn parse_heading(line: &str) -> Option<(usize, String)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let mut idx = hashes;
    // \s+
    let before = idx;
    idx = skip_ws_chars(line, idx);
    if idx == before {
        return None;
    }
    let mut text = &line[idx..];
    // (.*?)\s*#*\s*$
    text = trim_js(text);
    while text.ends_with('#') {
        text = &text[..text.len() - 1];
    }
    text = trim_js(text);
    Some((hashes, text.to_string()))
}

fn is_hr(line: &str) -> bool {
    let t: String = trim_js(line).chars().filter(|c| !is_space(*c)).collect();
    if t.len() < 3 {
        return false;
    }
    let mut chars = t.chars();
    let first = match chars.next() {
        Some(c) if c == '-' || c == '*' || c == '_' => c,
        _ => return false,
    };
    chars.all(|c| c == first)
}

fn is_quote_line(line: &str) -> bool {
    let idx = skip_ws_chars(line, 0);
    char_at(line, idx) == Some('>')
}

fn strip_quote_marker(line: &str) -> &str {
    let idx = skip_ws_chars(line, 0);
    let mut idx = idx + 1; // '>'
    if let Some(c) = char_at(line, idx) {
        if is_space(c) {
            idx += c.len_utf8();
        }
    }
    &line[idx..]
}

fn parse_callout_header(s: &str) -> Option<(String, String, Option<char>, String)> {
    if !s.starts_with("[!") {
        return None;
    }
    let mut idx = 2usize;
    let start = idx;
    while idx < s.len() {
        let c = char_at(s, idx)?;
        if c.is_ascii_alphanumeric() || c == '_' {
            idx += 1;
        } else {
            break;
        }
    }
    if idx == start {
        return None;
    }
    let orig = s[start..idx].to_string();
    if !s[idx..].starts_with(']') {
        return None;
    }
    idx += 1;
    let mut sign = None;
    if s[idx..].starts_with('+') {
        sign = Some('+');
        idx += 1;
    } else if s[idx..].starts_with('-') {
        sign = Some('-');
        idx += 1;
    }
    idx = skip_ws_chars(s, idx);
    Some((orig.to_ascii_lowercase(), orig, sign, s[idx..].to_string()))
}

// ---------------------------------------------------------------------------
// Tabellen

fn parse_sep_cell(s: &str, idx: &mut usize) -> bool {
    if char_at(s, *idx) == Some(':') {
        *idx += 1;
    }
    let start = *idx;
    while char_at(s, *idx) == Some('-') {
        *idx += 1;
    }
    if *idx == start {
        return false;
    }
    if char_at(s, *idx) == Some(':') {
        *idx += 1;
    }
    *idx = skip_ws_chars(s, *idx);
    true
}

fn is_table_sep(line: &str) -> bool {
    let mut idx = skip_ws_chars(line, 0);
    if char_at(line, idx) == Some('|') {
        idx += 1;
        idx = skip_ws_chars(line, idx);
    }
    if !parse_sep_cell(line, &mut idx) {
        return false;
    }
    loop {
        if idx >= line.len() {
            return true;
        }
        if char_at(line, idx) == Some('|') {
            idx += 1;
            idx = skip_ws_chars(line, idx);
            if idx >= line.len() {
                return true;
            }
            if !parse_sep_cell(line, &mut idx) {
                return false;
            }
        } else {
            return false;
        }
    }
}

fn split_table_cells(l: &str) -> Vec<String> {
    let mut s = trim_js(l).to_string();
    if s.starts_with('|') {
        s = s[1..].to_string();
    }
    if s.ends_with('|') && !s.ends_with("\\|") {
        s.pop();
    }
    let mut raw: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (idx, c) in s.char_indices() {
        if c == '|' {
            let escaped = idx > 0 && s.as_bytes()[idx - 1] == b'\\';
            if !escaped {
                raw.push(cur);
                cur = String::new();
                continue;
            }
        }
        cur.push(c);
    }
    raw.push(cur);
    raw.into_iter()
        .map(|c| trim_js(&c).replace("\\|", "|"))
        .collect()
}

// ---------------------------------------------------------------------------
// Listen

struct ListItem {
    indent: usize,
    ordered: bool,
    start: usize,
    text: String,
}

fn parse_list_item_line(line: &str) -> Option<ListItem> {
    let mut idx = skip_ws_chars(line, 0);
    let ws = &line[..idx];
    let mut indent = 0usize;
    for c in ws.chars() {
        if c == '\t' {
            indent += 4;
        } else {
            indent += c.len_utf16();
        }
    }
    let c = char_at(line, idx)?;
    let (ordered, start) = if c == '-' || c == '*' || c == '+' {
        idx += 1;
        (false, 0usize)
    } else if c.is_ascii_digit() {
        let mut val = 0usize;
        while let Some(d) = char_at(line, idx) {
            if d.is_ascii_digit() {
                val = val
                    .saturating_mul(10)
                    .saturating_add((d as u8 - b'0') as usize);
                idx += 1;
            } else {
                break;
            }
        }
        match char_at(line, idx) {
            Some('.') | Some(')') => idx += 1,
            _ => return None,
        }
        (true, val)
    } else {
        return None;
    };
    // \s+
    let before = idx;
    idx = skip_ws_chars(line, idx);
    if idx == before {
        return None;
    }
    Some(ListItem {
        indent,
        ordered,
        start,
        text: line[idx..].to_string(),
    })
}

fn is_list_start(line: &str) -> bool {
    parse_list_item_line(line).is_some()
}

fn parse_task(text: &str) -> Option<(char, &str)> {
    if !text.starts_with('[') {
        return None;
    }
    let c = char_at(text, 1)?;
    if !(c == ' ' || c == 'x' || c == 'X' || c == '/' || c == '-') {
        return None;
    }
    if !text[1 + c.len_utf8()..].starts_with(']') {
        return None;
    }
    let mut idx = 1 + c.len_utf8() + 1;
    let before = idx;
    idx = skip_ws_chars(text, idx);
    if idx == before {
        return None;
    }
    Some((c, &text[idx..]))
}

fn parse_list(lines: &[&str], start_i: usize, cx: &Ctx) -> (View, usize) {
    let mut items: Vec<ListItem> = Vec::new();
    let mut i = start_i;
    while i < lines.len() {
        if let Some(it) = parse_list_item_line(lines[i]) {
            items.push(it);
            i += 1;
            continue;
        }
        if !items.is_empty() && !trim_js(lines[i]).is_empty() && starts_ws(lines[i]) {
            if let Some(last) = items.last_mut() {
                last.text.push('\n');
                last.text.push_str(trim_js(lines[i]));
            }
            i += 1;
            continue;
        }
        break;
    }
    if items.is_empty() {
        return (fragment(Vec::new()), i);
    }
    let top = items[0].indent;
    for it in items.iter_mut() {
        if it.indent < top {
            it.indent = top;
        }
    }
    let (el, _next) = build_list(&items, 0, top, cx);
    (el, i)
}

fn line_parts(t: &str, cx: &Ctx) -> Vec<View> {
    let mut out = Vec::new();
    for (n, l) in t.split('\n').enumerate() {
        if n > 0 {
            out.push(el("br").build());
        }
        out.extend(inline(l, cx));
    }
    out
}

fn build_list(items: &[ListItem], start: usize, indent: usize, cx: &Ctx) -> (View, usize) {
    let first = &items[start];
    let ordered = first.ordered;
    let mut list = el(if ordered { "ol" } else { "ul" });
    if ordered && first.start > 1 {
        list = list.attr("start", first.start.to_string());
    }
    let mut lis: Vec<lumen::ElementBuilder> = Vec::new();
    let mut k = start;
    while k < items.len() && items[k].indent >= indent {
        if items[k].indent > indent && !lis.is_empty() {
            let nested_indent = items[k].indent;
            let (nested, next) = build_list(items, k, nested_indent, cx);
            if let Some(last) = lis.pop() {
                lis.push(last.child(nested));
            }
            k = next;
            continue;
        }
        let it = &items[k];
        let mut li = el("li");
        if let Some((mark, rest)) = parse_task(&it.text) {
            let done = mark != ' ';
            li = li.class(if done { "task done" } else { "task" });
            let mut inp = el("input").attr("type", "checkbox").attr("disabled", "");
            if done {
                inp = inp.attr("checked", "");
            }
            inp = inp
                .attr("tabindex", "-1")
                .attr("aria-label", if done { "erledigt" } else { "offen" });
            li = li.child(inp.build()).children(line_parts(rest, cx));
        } else {
            li = li.children(line_parts(&it.text, cx));
        }
        lis.push(li);
        k += 1;
    }
    let children: Vec<View> = lis.into_iter().map(|b| b.build()).collect();
    (list.children(children).build(), k)
}

// ---------------------------------------------------------------------------
// Frontmatter

struct FmDd {
    text: Option<String>,
    chips: Option<Vec<String>>,
}

enum FmNode {
    Dt(String),
    Dd(FmDd),
}

fn is_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == ' ' || c == '.' || c == '-'
}

fn parse_key_line(l: &str) -> Option<(&str, &str)> {
    let mut idx = 0usize;
    while idx < l.len() {
        let c = char_at(l, idx)?;
        if is_key_char(c) {
            idx += c.len_utf8();
        } else {
            break;
        }
    }
    if idx == 0 || char_at(l, idx) != Some(':') {
        return None;
    }
    let key = &l[..idx];
    idx += 1;
    idx = skip_ws_chars(l, idx);
    Some((key, &l[idx..]))
}

fn strip_quotes(s: &str) -> String {
    let mut t = s;
    if t.starts_with('"') || t.starts_with('\'') {
        t = &t[1..];
    }
    if t.ends_with('"') || t.ends_with('\'') {
        t = &t[..t.len() - 1];
    }
    t.to_string()
}

fn is_continuation_line(l: &str) -> bool {
    let mut idx = skip_ws_chars(l, 0);
    if char_at(l, idx) != Some('-') {
        return false;
    }
    idx += 1;
    let before = idx;
    idx = skip_ws_chars(l, idx);
    idx > before
}

fn continuation_chip(l: &str) -> String {
    let mut idx = skip_ws_chars(l, 0);
    idx += 1; // '-'
    idx = skip_ws_chars(l, idx);
    strip_quotes(&l[idx..])
}

fn frontmatter_el(lines: &[&str]) -> View {
    let mut nodes: Vec<FmNode> = Vec::new();
    let mut last_dd: Option<usize> = None;
    for &l in lines {
        if let Some((key, raw_val)) = parse_key_line(l) {
            let mut v = trim_js(raw_val).to_string();
            let dd = if v.starts_with('[') && v.ends_with(']') {
                let inner = &v[1..v.len() - 1];
                let chips: Vec<String> = inner
                    .split(',')
                    .map(|x| strip_quotes(trim_js(x)))
                    .filter(|x| !x.is_empty())
                    .collect();
                FmDd {
                    text: None,
                    chips: Some(chips),
                }
            } else {
                v = strip_quotes(&v);
                FmDd {
                    text: Some(v),
                    chips: None,
                }
            };
            nodes.push(FmNode::Dt(key.to_string()));
            nodes.push(FmNode::Dd(dd));
            last_dd = Some(nodes.len() - 1);
        } else if let Some(li) = last_dd {
            if is_continuation_line(l) {
                let chip = continuation_chip(l);
                if let Some(FmNode::Dd(d)) = nodes.get_mut(li) {
                    if d.chips.is_none() {
                        d.chips = Some(Vec::new());
                    }
                    if let Some(chips) = d.chips.as_mut() {
                        chips.push(chip);
                    }
                }
            }
        }
    }
    let mut dl = el("dl").class("kv").class("props");
    for node in nodes {
        match node {
            FmNode::Dt(k) => dl = dl.child(el("dt").child(k).build()),
            FmNode::Dd(d) => {
                let mut dd = el("dd");
                if let Some(t) = d.text {
                    dd = dd.child(t);
                }
                if let Some(chips) = d.chips {
                    let cells: Vec<View> = chips
                        .into_iter()
                        .map(|c| el("span").class("chip").child(c).build())
                        .collect();
                    dd = dd.child(el("span").class("chips").children(cells).build());
                }
                dl = dl.child(dd.build());
            }
        }
    }
    el("div")
        .class("props-box")
        .attr("role", "group")
        .attr("aria-label", "Eigenschaften")
        .child(dl.build())
        .build()
}

// ---------------------------------------------------------------------------
// Inline-Parser (Port von INLINE_RE)

#[derive(Debug)]
enum IMatch<'a> {
    Code(&'a str),
    Embed(&'a str),
    Wiki(&'a str),
    Image(&'a str, &'a str),
    Link(&'a str, &'a str),
    Strong(&'a str),
    Em(&'a str),
    Del(&'a str),
    AutoUrl(&'a str),
    Mark(&'a str),
    Foot(&'a str),
    Tag { prefix: &'a str, tag: &'a str },
    Math(&'a str),
    Url(&'a str),
}

fn match_at<'a>(s: &'a str, pos: usize) -> Option<(IMatch<'a>, usize)> {
    let rest = &s[pos..];

    // 1. Code-Spans: (`+)([\s\S]*?[^`])\1(?!`)
    if rest.starts_with('`') {
        let run = rest.bytes().take_while(|&b| b == b'`').count();
        // `+` ist gierig, backtrackt aber zu kürzeren Zäunen.
        for k in (1..=run).rev() {
            let content_start = pos + k;
            let mut idx = content_start + 1;
            while idx <= s.len() {
                if s.as_bytes().get(idx) == Some(&b'`')
                    && idx > content_start
                    && s.as_bytes()[idx - 1] != b'`'
                    && idx + k <= s.len()
                    && s.as_bytes()[idx..idx + k].iter().all(|&b| b == b'`')
                    && s.as_bytes().get(idx + k) != Some(&b'`')
                {
                    return Some((IMatch::Code(&s[content_start..idx]), idx + k));
                }
                if idx == s.len() {
                    break;
                }
                idx += 1;
            }
        }
        // Kein gültiger Abschluss: weiter mit anderen Alternativen
    }

    // 2. Einbettung: !\[\[([^\]\n]+)\]\]
    if rest.starts_with("![[") {
        let content_start = pos + 3;
        if let Some((inner, end)) = scan_until_two(s, content_start) {
            return Some((IMatch::Embed(inner), end));
        }
    }

    // 3. Wikilink: \[\[([^\]\n]+)\]\]
    if rest.starts_with("[[") {
        let content_start = pos + 2;
        if let Some((inner, end)) = scan_until_two(s, content_start) {
            return Some((IMatch::Wiki(inner), end));
        }
    }

    // 4. Bild: !\[([^\]\n]*)\]\(url...)
    if rest.starts_with("![") {
        let start = pos + 2;
        if let Some((alt, after)) = scan_bracket_content(s, start, true) {
            if let Some((url, end)) = parse_link_tail(s, after) {
                return Some((IMatch::Image(alt, url), end));
            }
        }
    }

    // 5. Link: \[([^\]\n]+)\]\(url...)
    if rest.starts_with('[') {
        let start = pos + 1;
        if let Some((text, after)) = scan_bracket_content(s, start, false) {
            if let Some((url, end)) = parse_link_tail(s, after) {
                return Some((IMatch::Link(text, url), end));
            }
        }
    }

    // 6. Fett: (\*\*|__)(?=\S)([\s\S]*?\S)\9
    if rest.starts_with("**") || rest.starts_with("__") {
        let delim = &rest[..2];
        let after = pos + 2;
        if char_at(s, after).map(|c| !is_space(c)).unwrap_or(false) {
            let mut c = next_char_idx(s, after);
            while c < s.len() {
                if s[c..].starts_with(delim)
                    && prev_char(s, c).map(|p| !is_space(p)).unwrap_or(false)
                {
                    return Some((IMatch::Strong(&s[after..c]), c + 2));
                }
                c = next_char_idx(s, c);
            }
        }
    }

    // 7. Kursiv: (\*|_)(?=\S)([^*_\n]*?\S)\11
    if rest.starts_with('*') || rest.starts_with('_') {
        let delim = rest.chars().next().unwrap_or('*');
        let after = pos + delim.len_utf8();
        if char_at(s, after).map(|c| !is_space(c)).unwrap_or(false) {
            let mut j = after;
            loop {
                match char_at(s, j) {
                    Some('*') | Some('_') | Some('\n') | None => break,
                    Some(ch) => j += ch.len_utf8(),
                }
            }
            if let Some(spec) = char_at(s, j) {
                // Kandidat 1: Sonderzeichen schließt direkt
                if spec == delim
                    && j > after
                    && prev_char(s, j).map(|p| !is_space(p)).unwrap_or(false)
                {
                    return Some((IMatch::Em(&s[after..j]), j + 1));
                }
                // Kandidat 2: Sonderzeichen ist letztes \S, danach schließt Delimiter
                if (spec == '*' || spec == '_') && char_at(s, j + 1) == Some(delim) {
                    return Some((IMatch::Em(&s[after..j + 1]), j + 2));
                }
            }
        }
    }

    // 8. Durchgestrichen: ~~(?=\S)([\s\S]*?\S)~~
    if rest.starts_with("~~") {
        let after = pos + 2;
        if char_at(s, after).map(|c| !is_space(c)).unwrap_or(false) {
            let mut c = next_char_idx(s, after);
            while c < s.len() {
                if s[c..].starts_with("~~")
                    && prev_char(s, c).map(|p| !is_space(p)).unwrap_or(false)
                {
                    return Some((IMatch::Del(&s[after..c]), c + 2));
                }
                c = next_char_idx(s, c);
            }
        }
    }

    // 9. Autolink: <(https?:\/\/[^\s>]+)>
    if rest.starts_with('<') {
        if let Some(scheme) = ["https://", "http://"].iter().find(|sc| rest[1..].starts_with(**sc)) {
            let url_start = pos + 1;
            let mut idx = url_start + scheme.len();
            while idx < s.len() {
                match char_at(s, idx) {
                    Some('>') => {
                        if idx > url_start {
                            return Some((IMatch::AutoUrl(&s[url_start..idx]), idx + 1));
                        }
                        break;
                    }
                    Some(c) if is_space(c) => break,
                    Some(c) => idx += c.len_utf8(),
                    None => break,
                }
            }
        }
    }

    // 10. Markiert: ==(?=\S)([\s\S]*?\S)==
    if rest.starts_with("==") {
        let after = pos + 2;
        if char_at(s, after).map(|c| !is_space(c)).unwrap_or(false) {
            let mut c = next_char_idx(s, after);
            while c < s.len() {
                if s[c..].starts_with("==")
                    && prev_char(s, c).map(|p| !is_space(p)).unwrap_or(false)
                {
                    return Some((IMatch::Mark(&s[after..c]), c + 2));
                }
                c = next_char_idx(s, c);
            }
        }
    }

    // 11. Fußnoten-Referenz: \[\^([^\]\s]+)\]
    if rest.starts_with("[^") {
        let after = pos + 2;
        let mut idx = after;
        while idx < s.len() {
            let c = char_at(s, idx).unwrap_or('\0');
            if c == ']' {
                if idx > after {
                    return Some((IMatch::Foot(&s[after..idx]), idx + 1));
                }
                break;
            }
            if is_space(c) {
                break;
            }
            idx += c.len_utf8();
        }
    }

    // 12. Tag: (^|[\s(])#([\p{L}\p{N}_/-]*\p{L}[\p{L}\p{N}_/-]*)
    {
        let mut prefix: Option<&str> = None;
        let mut hash_pos = pos;
        if pos == 0 && rest.starts_with('#') {
            prefix = Some("");
        } else if let Some(c) = char_at(s, pos) {
            if is_space(c) || c == '(' {
                let next = pos + c.len_utf8();
                if char_at(s, next) == Some('#') {
                    prefix = Some(&s[pos..next]);
                    hash_pos = next;
                }
            }
        }
        if let Some(pre) = prefix {
            let tag_start = hash_pos + 1;
            let mut idx = tag_start;
            let mut has_letter = false;
            while idx < s.len() {
                let c = char_at(s, idx).unwrap_or('\0');
                if c.is_alphabetic() || c.is_numeric() || c == '_' || c == '/' || c == '-' {
                    if c.is_alphabetic() {
                        has_letter = true;
                    }
                    idx += c.len_utf8();
                } else {
                    break;
                }
            }
            if idx > tag_start && has_letter {
                return Some((
                    IMatch::Tag {
                        prefix: pre,
                        tag: &s[tag_start..idx],
                    },
                    idx,
                ));
            }
        }
    }

    // 13. Formel: \$(?=\S)([^$\n]*?\S)\$(?!\d)
    if rest.starts_with('$') {
        let after = pos + 1;
        if char_at(s, after).map(|c| !is_space(c)).unwrap_or(false) {
            let mut p = after;
            while p < s.len() {
                match char_at(s, p) {
                    Some('$') | Some('\n') | None => break,
                    Some(c) => p += c.len_utf8(),
                }
            }
            if p < s.len() && char_at(s, p) == Some('$') {
                let mut matched: Option<(&str, usize)> = None;
                // Kandidat 1: erstes $ schließt
                if p > after {
                    let last_ok = prev_char(s, p).map(|c| !is_space(c)).unwrap_or(false);
                    let next_ok = !matches!(char_at(s, p + 1), Some(d) if d.is_ascii_digit());
                    if last_ok && next_ok {
                        matched = Some((&s[after..p], p + 1));
                    }
                }
                // Kandidat 2: erstes $ ist letztes \S der Formel, nächstes $ schließt
                if matched.is_none()
                    && char_at(s, p + 1) == Some('$')
                    && !matches!(char_at(s, p + 2), Some(d) if d.is_ascii_digit())
                {
                    matched = Some((&s[after..p + 1], p + 2));
                }
                if let Some((inner, end)) = matched {
                    return Some((IMatch::Math(inner), end));
                }
            }
        }
    }

    // 14. Nackte URL: (https?:\/\/[^\s<>()]+[^\s<>().,;:!?"'])
    if let Some(scheme) = ["https://", "http://"].iter().find(|sc| rest.starts_with(**sc)) {
        let mut end = pos + scheme.len();
        while end < s.len() {
            let c = char_at(s, end).unwrap_or('\0');
            if is_space(c) || c == '<' || c == '>' || c == '(' || c == ')' {
                break;
            }
            end += c.len_utf8();
        }
        let mut trimmed = end;
        while trimmed > pos + scheme.len() {
            let c = prev_char(s, trimmed).unwrap_or('\0');
            if matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'') {
                trimmed -= c.len_utf8();
            } else {
                break;
            }
        }
        if trimmed > pos + scheme.len() {
            return Some((IMatch::Url(&s[pos..trimmed]), trimmed));
        }
    }

    None
}

fn scan_until_two<'a>(s: &'a str, start: usize) -> Option<(&'a str, usize)> {
    let mut idx = start;
    while idx < s.len() {
        let c = char_at(s, idx)?;
        if c == ']' {
            if idx > start && s[idx..].starts_with("]]") {
                return Some((&s[start..idx], idx + 2));
            }
            return None;
        }
        if c == '\n' {
            return None;
        }
        idx += c.len_utf8();
    }
    None
}

/// Liefert (Inhalt, Position nach `](`)? Nein: Position direkt hinter `]`.
fn scan_bracket_content<'a>(s: &'a str, start: usize, allow_empty: bool) -> Option<(&'a str, usize)> {
    let mut idx = start;
    while idx < s.len() {
        let c = char_at(s, idx)?;
        if c == ']' {
            if idx == start && !allow_empty {
                return None;
            }
            if s[idx..].starts_with("](") {
                return Some((&s[start..idx], idx + 2));
            }
            return None;
        }
        if c == '\n' {
            return None;
        }
        idx += c.len_utf8();
    }
    None
}

fn parse_link_tail<'a>(s: &'a str, url_start: usize) -> Option<(&'a str, usize)> {
    let mut cur = url_start;
    loop {
        let c = char_at(s, cur)?;
        if c == ')' || is_space(c) {
            break;
        }
        if c == '(' {
            // \( [^()\s]* \)
            let mut j = cur + 1;
            let mut ok = false;
            while j < s.len() {
                let d = char_at(s, j)?;
                if d == ')' {
                    j += 1;
                    ok = true;
                    break;
                }
                if d == '(' || is_space(d) {
                    break;
                }
                j += d.len_utf8();
            }
            if ok {
                cur = j;
                continue;
            }
            break;
        }
        // ')' und '(' sind oben behandelt; einzelnes Zeichen
        cur += c.len_utf8();
    }
    if cur == url_start {
        return None;
    }
    let url = &s[url_start..cur];
    // Optionaler Titel: (?:\s+"[^"]*")?
    if char_at(s, cur) == Some(')') {
        return Some((url, cur + 1));
    }
    if char_at(s, cur).map(is_space).unwrap_or(false) {
        let mut p = skip_ws_chars(s, cur);
        if char_at(s, p) == Some('"') {
            p += 1;
            let mut end_quote = None;
            let mut j = p;
            while j < s.len() {
                let d = char_at(s, j)?;
                if d == '"' {
                    end_quote = Some(j);
                    break;
                }
                j += d.len_utf8();
            }
            if let Some(q) = end_quote {
                if char_at(s, q + 1) == Some(')') {
                    return Some((url, q + 2));
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Inline-Knoten

fn inline(text: &str, cx: &Ctx) -> Vec<View> {
    let mut out: Vec<View> = Vec::new();
    let mut last = 0usize;
    let mut pos = 0usize;
    while pos < text.len() {
        if let Some((m, end)) = match_at(text, pos) {
            if pos > last {
                out.push(text[last..pos].to_string().into());
            }
            last = end;
            match m {
                IMatch::Code(c) => {
                    out.push(el("code").child(strip_code_spaces(c)).build());
                }
                IMatch::Embed(inner) => out.push(embed_node(inner, cx)),
                IMatch::Wiki(inner) => out.push(wikilink_node(inner, cx)),
                IMatch::Image(alt, url) => out.push(image_node(alt, url, cx)),
                IMatch::Link(t, url) => out.push(link_node(t, url, cx)),
                IMatch::Strong(inner) => {
                    out.push(el("strong").children(inline(inner, cx)).build());
                }
                IMatch::Em(inner) => {
                    out.push(el("em").children(inline(inner, cx)).build());
                }
                IMatch::Del(inner) => {
                    out.push(el("del").children(inline(inner, cx)).build());
                }
                IMatch::AutoUrl(url) => out.push(url_link_node(url, cx)),
                IMatch::Mark(inner) => {
                    out.push(el("mark").children(inline(inner, cx)).build());
                }
                IMatch::Foot(id) => {
                    if let Some((n_text, n)) = cx.note_ref(id) {
                        out.push(
                            el("sup")
                                .class("fn")
                                .attr("title", n_text)
                                .child(n.to_string())
                                .build(),
                        );
                    } else {
                        out.push(text[pos..end].to_string().into());
                    }
                }
                IMatch::Tag { prefix, tag } => {
                    out.push(prefix.to_string().into());
                    out.push(
                        el("span")
                            .class("tag")
                            .child(format!("#{}", tag))
                            .build(),
                    );
                }
                IMatch::Math(inner) => {
                    out.push(el("span").class("math").child(inner.to_string()).build());
                }
                IMatch::Url(url) => out.push(url_link_node(url, cx)),
            }
            pos = end;
        } else {
            pos = next_char_idx(text, pos);
        }
    }
    if last < text.len() {
        out.push(text[last..].to_string().into());
    }
    out
}

fn strip_code_spaces(c: &str) -> String {
    if c.len() >= 2 && c.starts_with(' ') && c.ends_with(' ') {
        let inner = &c[1..c.len() - 1];
        if !inner.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
            return inner.to_string();
        }
    }
    c.to_string()
}

// ---------------------------------------------------------------------------
// Links / Einbettungen

struct FileEntry {
    id: String,
    path: String,
    raw: Value,
}

enum Href {
    Ext(String),
    File(FileEntry),
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|x| x != 0.0 && !x.is_nan()).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn file_entry(v: &Value) -> FileEntry {
    FileEntry {
        id: v.s("id"),
        path: v.s("path"),
        raw: v.clone(),
    }
}

fn resolve_target(target: &str, cx: &Ctx) -> Option<FileEntry> {
    if target.is_empty() {
        return None;
    }
    let resolve = cx.opts.resolve.as_ref()?;
    let v = resolve(target)?;
    if !truthy(&v) {
        return None;
    }
    Some(file_entry(&v))
}

fn file_href(f: &FileEntry, cx: &Ctx) -> String {
    match &cx.opts.href {
        Some(h) => h(&f.raw),
        None => "#".to_string(),
    }
}

fn raw_url(f: &FileEntry, cx: &Ctx) -> Option<String> {
    cx.opts.raw.as_ref().map(|r| r(&f.id))
}

fn decode_uri(raw: &str) -> String {
    const RESERVED: &[u8] = b";,/?:@&=+$#";
    fn hex(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    let bytes = raw.as_bytes();
    let mut out = String::new();
    let mut pending: Vec<u8> = Vec::new();
    let flush = |out: &mut String, pending: &mut Vec<u8>| -> Option<()> {
        if pending.is_empty() {
            return Some(());
        }
        match std::str::from_utf8(pending) {
            Ok(s) => {
                out.push_str(s);
                pending.clear();
                Some(())
            }
            Err(_) => None,
        }
    };
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' {
            if i + 2 >= bytes.len() {
                return raw.to_string();
            }
            let hi = match hex(bytes[i + 1]) {
                Some(h) => h,
                None => return raw.to_string(),
            };
            let lo = match hex(bytes[i + 2]) {
                Some(h) => h,
                None => return raw.to_string(),
            };
            let val = (hi << 4) | lo;
            if RESERVED.contains(&val) {
                if flush(&mut out, &mut pending).is_none() {
                    return raw.to_string();
                }
                out.push_str(&raw[i..i + 3]);
            } else {
                pending.push(val);
            }
            i += 3;
        } else if b < 0x80 {
            if flush(&mut out, &mut pending).is_none() {
                return raw.to_string();
            }
            out.push(b as char);
            i += 1;
        } else {
            // Nicht-ASCII direkt übernehmen (Zeichen aus raw)
            if flush(&mut out, &mut pending).is_none() {
                return raw.to_string();
            }
            let ch = raw[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    if flush(&mut out, &mut pending).is_none() {
        return raw.to_string();
    }
    out
}

fn has_scheme_prefix(url: &str) -> bool {
    let bytes = url.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    let mut i = 1usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b':' {
            return true;
        }
        if b.is_ascii_alphanumeric() || b == b'+' || b == b'.' || b == b'-' {
            i += 1;
        } else {
            return false;
        }
    }
    false
}

fn classify_href(url: &str, cx: &Ctx) -> Option<Href> {
    let url = trim_js(url);
    if url.is_empty() {
        return None;
    }
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("http:")
        || lower.starts_with("https:")
        || lower.starts_with("mailto:")
    {
        return Some(Href::Ext(url.to_string()));
    }
    if has_scheme_prefix(url) || url.starts_with("//") || url.starts_with('#') {
        return None;
    }
    let d = match url.find('#') {
        Some(i) => &url[..i],
        None => url,
    };
    let d = decode_uri(d);
    match resolve_target(&d, cx) {
        Some(f) => Some(Href::File(f)),
        None => None,
    }
}

fn wrap_link(content: Vec<View>, url: &str, cx: &Ctx) -> View {
    match classify_href(url, cx) {
        None => el("span")
            .class("deadlink")
            .attr("title", "Link nicht erlaubt oder Ziel nicht gefunden")
            .children(content)
            .build(),
        Some(Href::Ext(u)) => el("a")
            .class("ext")
            .attr("href", u)
            .attr("target", "_blank")
            .attr("rel", "noopener noreferrer")
            .children(content)
            .build(),
        Some(Href::File(f)) => {
            let href = file_href(&f, cx);
            el("a").attr("href", href).children(content).build()
        }
    }
}

fn link_node(t: &str, url: &str, cx: &Ctx) -> View {
    let depth = cx.link_depth.get();
    let content = if depth > 0 {
        vec![t.to_string().into()]
    } else {
        cx.link_depth.set(depth + 1);
        let v = inline(t, cx);
        cx.link_depth.set(depth);
        v
    };
    wrap_link(content, url, cx)
}

fn url_link_node(url: &str, cx: &Ctx) -> View {
    if cx.link_depth.get() > 0 {
        return url.to_string().into();
    }
    wrap_link(vec![url.to_string().into()], url, cx)
}

fn split_first_two(s: &str) -> (&str, Option<&str>) {
    let mut it = s.splitn(3, '|');
    let first = it.next().unwrap_or("");
    let second = it.next();
    (first, second)
}

fn wikilink_node(inner: &str, cx: &Ctx) -> View {
    let (target_raw, alias) = split_first_two(inner);
    let target = target_raw.split('#').next().unwrap_or("").trim();
    let label_src = match alias {
        Some(a) if !a.is_empty() => a,
        _ => target_raw,
    };
    let label = label_src.trim();
    let f = resolve_target(target, cx);
    match f {
        None => el("span")
            .class("wikilink")
            .class("dead")
            .attr("title", "Datei nicht gefunden")
            .child(label.to_string())
            .build(),
        Some(f) => {
            let href = file_href(&f, cx);
            el("a")
                .class("wikilink")
                .attr("href", href)
                .attr("title", f.path.clone())
                .child(label.to_string())
                .build()
        }
    }
}

fn parse_embed_size(size: &str) -> Option<u32> {
    let s = trim_js(size);
    let (w, h) = match s.find('x') {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    if w.is_empty() || w.len() > 4 || !w.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if let Some(h) = h {
        if h.is_empty() || h.len() > 4 || !h.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let n: u32 = w.bytes().fold(0u32, |a, b| a * 10 + (b - b'0') as u32);
    Some(n.min(2000))
}

fn embed_node(inner: &str, cx: &Ctx) -> View {
    let (target_raw, size) = split_first_two(inner);
    let target = target_raw.split('#').next().unwrap_or("").trim();
    let f = match resolve_target(target, cx) {
        Some(f) => f,
        None => {
            return el("span")
                .class("embed-missing")
                .child(format!("![[{}]]", inner))
                .build();
        }
    };
    if is_img_ext(&ext_of(&f.path)) {
        if let Some(src) = raw_url(&f, cx) {
            let alt = basename(&f.path);
            let mut img = el("img").attr("src", src).attr("alt", alt).attr("loading", "lazy");
            if let Some(size) = size {
                if let Some(w) = parse_embed_size(size) {
                    img = img.attr("style", format!("width:{}px", w));
                }
            }
            return img.build();
        }
    }
    let href = file_href(&f, cx);
    el("a")
        .class("embed-note")
        .attr("href", href)
        .attr("title", f.path.clone())
        .child(
            el("span")
                .class("dim")
                .class("small")
                .child("Eingebettet: ")
                .build(),
        )
        .child(display_name(&f.path))
        .build()
}

fn image_node(alt: &str, url: &str, cx: &Ctx) -> View {
    let c = classify_href(url, cx);
    match c {
        Some(Href::File(f)) if is_img_ext(&ext_of(&f.path)) => {
            if let Some(src) = raw_url(&f, cx) {
                let alt_text = if !alt.is_empty() {
                    alt.to_string()
                } else {
                    basename(&f.path)
                };
                return el("img")
                    .attr("src", src)
                    .attr("alt", alt_text)
                    .attr("loading", "lazy")
                    .build();
            }
            el("span")
                .class("embed-missing")
                .child(format!("![{}]({})", alt, url))
                .build()
        }
        Some(Href::Ext(u)) => {
            let t = if !alt.is_empty() { alt.to_string() } else { url.to_string() };
            el("a")
                .class("ext")
                .attr("href", u)
                .attr("target", "_blank")
                .attr("rel", "noopener noreferrer")
                .child(t)
                .build()
        }
        _ => el("span")
            .class("embed-missing")
            .child(format!("![{}]({})", alt, url))
            .build(),
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn html(src: &str) -> String {
        lumen::render_to_string(&render_markdown(src, &MdOpts::default()))
    }

    fn html_opts(src: &str, opts: &MdOpts) -> String {
        lumen::render_to_string(&render_markdown(src, opts))
    }

    fn file(id: &str, path: &str) -> Value {
        json!({ "id": id, "path": path, "kind": "md" })
    }

    #[test]
    fn heading_absatz_inline() {
        assert_eq!(
            html("# Hallo **Welt**\n\nAbsatz mit *kursiv*, ~~weg~~ und ==mark==."),
            "<h1>Hallo <strong>Welt</strong></h1><p>Absatz mit <em>kursiv</em>, <del>weg</del> und <mark>mark</mark>.</p>"
        );
        assert_eq!(
            html("Zeile eins\nZeile zwei"),
            "<p>Zeile eins<br>Zeile zwei</p>"
        );
    }

    #[test]
    fn code_und_bloecke() {
        assert_eq!(
            html("` a ` und ``x ` y``"),
            "<p><code>a</code> und <code>x ` y</code></p>"
        );
        assert_eq!(
            html("```rust\nfn main() {}\n```"),
            "<pre><code class=\"lang-rust\">fn main() {}</code></pre>"
        );
        assert_eq!(
            html("$$\nx^2\n$$"),
            "<pre class=\"math\"><code>x^2</code></pre>"
        );
        assert_eq!(
            html("```math\na+b\n```"),
            "<pre class=\"math\"><code>a+b</code></pre>"
        );
        assert_eq!(html("---"), "<hr>");
    }

    #[test]
    fn frontmatter_arrays_und_fortsetzung() {
        let src = "---\ntitle: \"Test\"\ntags: [a, b, \"c\"]\nlist:\n  - eins\n  - \"zwei\"\n---\n\nText";
        assert_eq!(
            html(src),
            "<div class=\"props-box\" role=\"group\" aria-label=\"Eigenschaften\"><dl class=\"kv props\"><dt>title</dt><dd>Test</dd><dt>tags</dt><dd><span class=\"chips\"><span class=\"chip\">a</span><span class=\"chip\">b</span><span class=\"chip\">c</span></span></dd><dt>list</dt><dd><span class=\"chips\"><span class=\"chip\">eins</span><span class=\"chip\">zwei</span></span></dd></dl></div><p>Text</p>"
        );
    }

    #[test]
    fn fussnoten() {
        let src = "Text[^a] und [^b] und [^fehlt] und [^a]\n\n[^b]: B\n[^a]: A";
        assert_eq!(
            html(src),
            "<p>Text<sup class=\"fn\" title=\"A\">1</sup> und <sup class=\"fn\" title=\"B\">2</sup> und [^fehlt] und <sup class=\"fn\" title=\"A\">1</sup></p><section class=\"footnotes\" aria-label=\"Fußnoten\"><hr><ol><li>A</li><li>B</li></ol></section>"
        );
    }

    #[test]
    fn callouts() {
        assert_eq!(
            html("> [!warning] Achtung\n> Text **fett**"),
            "<div class=\"callout warn\" data-type=\"warning\"><div class=\"callout-title\">Achtung</div><div class=\"callout-body\"><p>Text <strong>fett</strong></p></div></div>"
        );
        assert_eq!(
            html("> [!tip]-\n> zu"),
            "<div class=\"callout ok\" data-type=\"tip\"><details><summary class=\"callout-title\">Tipp</summary><div class=\"callout-body\"><p>zu</p></div></details></div>"
        );
        assert_eq!(
            html("> [!note]+ Titel\n> Inhalt"),
            "<div class=\"callout accent\" data-type=\"note\"><details open=\"\"><summary class=\"callout-title\">Titel</summary><div class=\"callout-body\"><p>Inhalt</p></div></details></div>"
        );
        assert_eq!(
            html("> normales Zitat"),
            "<blockquote><p>normales Zitat</p></blockquote>"
        );
    }

    #[test]
    fn tabellen() {
        assert_eq!(
            html("| A | B | C |\n|:-:|--:|---|\n| 1 | 2 | 3 |\n| 4 |"),
            "<div class=\"table-wrap md-table\"><table class=\"table\"><thead><tr><th class=\"al-c\">A</th><th class=\"al-r\">B</th><th>C</th></tr></thead><tbody><tr><td class=\"al-c\">1</td><td class=\"al-r\">2</td><td>3</td></tr><tr><td class=\"al-c\">4</td><td class=\"al-r\"></td><td></td></tr></tbody></table></div>"
        );
        assert_eq!(
            html("| a \\| b | c |\n|---|---|\n| x \\| y | z |"),
            "<div class=\"table-wrap md-table\"><table class=\"table\"><thead><tr><th>a | b</th><th>c</th></tr></thead><tbody><tr><td>x | y</td><td>z</td></tr></tbody></table></div>"
        );
    }

    #[test]
    fn listen_verschachtelt_und_aufgaben() {
        let src = "- [ ] offen\n- [x] fertig\n  - nested\n- a\n  fort";
        assert_eq!(
            html(src),
            "<ul><li class=\"task\"><input type=\"checkbox\" disabled=\"\" tabindex=\"-1\" aria-label=\"offen\">offen</li><li class=\"task done\"><input type=\"checkbox\" disabled=\"\" checked=\"\" tabindex=\"-1\" aria-label=\"erledigt\">fertig<ul><li>nested</li></ul></li><li>a<br>fort</li></ul>"
        );
        assert_eq!(
            html("3. drei\n4. vier"),
            "<ol start=\"3\"><li>drei</li><li>vier</li></ol>"
        );
    }

    #[test]
    fn wikilinks_einbettungen_bilder() {
        let map: std::collections::HashMap<&str, Value> = [
            ("Ziel", file("z1", "Ordner/Ziel.md")),
            ("bild.png", file("b1", "bilder/bild.png")),
            ("note.md", file("n1", "Ordner/note.md")),
            ("docs/bild.png", file("b2", "docs/bild.png")),
        ]
        .into_iter()
        .collect();
        let map = std::rc::Rc::new(map);
        let opts = MdOpts {
            resolve: Some(std::rc::Rc::new(move |d: &str| map.get(d).cloned())),
            raw: Some(std::rc::Rc::new(|id: &str| format!("/raw/{}", id))),
            href: Some(std::rc::Rc::new(|f: &Value| {
                format!("#/vault/sp/{}", f.s("id"))
            })),
        };
        assert_eq!(
            html_opts("[[Ziel#Kopf|Anzeige]] [[Fehlt]] ![[bild.png|120]] ![[note.md]]", &opts),
            "<p><a class=\"wikilink\" href=\"#/vault/sp/z1\" title=\"Ordner/Ziel.md\">Anzeige</a> <span class=\"wikilink dead\" title=\"Datei nicht gefunden\">Fehlt</span> <img src=\"/raw/b1\" alt=\"bild.png\" loading=\"lazy\" style=\"width:120px\"> <a class=\"embed-note\" href=\"#/vault/sp/n1\" title=\"Ordner/note.md\"><span class=\"dim small\">Eingebettet: </span>note</a></p>"
        );
        assert_eq!(
            html_opts("![alt](docs/bild.png) ![x](docs/weg.png)", &opts),
            "<p><img src=\"/raw/b2\" alt=\"alt\" loading=\"lazy\"> <span class=\"embed-missing\">![x](docs/weg.png)</span></p>"
        );
        // Ohne opts.href: Standard "#".
        let opts_hash = MdOpts {
            resolve: opts.resolve.clone(),
            ..Default::default()
        };
        assert_eq!(
            html_opts("[[Ziel]]", &opts_hash),
            "<p><a class=\"wikilink\" href=\"#\" title=\"Ordner/Ziel.md\">Ziel</a></p>"
        );
    }

    #[test]
    fn links_und_filter() {
        let map: std::collections::HashMap<&str, Value> =
            [("docs/a.md", file("a1", "docs/a.md"))].into_iter().collect();
        let map = std::rc::Rc::new(map);
        let opts = MdOpts {
            resolve: Some(std::rc::Rc::new(move |d: &str| map.get(d).cloned())),
            href: Some(std::rc::Rc::new(|f: &Value| {
                format!("#/vault/sp/{}", f.s("id"))
            })),
            ..Default::default()
        };
        assert_eq!(
            html_opts(
                "[Tandem](https://example.com) [rel](docs/a.md) [dead](javascript:x) [mail](mailto:a@b.c) [hash](#top)",
                &opts
            ),
            "<p><a class=\"ext\" href=\"https://example.com\" target=\"_blank\" rel=\"noopener noreferrer\">Tandem</a> <a href=\"#/vault/sp/a1\">rel</a> <span class=\"deadlink\" title=\"Link nicht erlaubt oder Ziel nicht gefunden\">dead</span> <a class=\"ext\" href=\"mailto:a@b.c\" target=\"_blank\" rel=\"noopener noreferrer\">mail</a> <span class=\"deadlink\" title=\"Link nicht erlaubt oder Ziel nicht gefunden\">hash</span></p>"
        );
    }

    #[test]
    fn tags_formeln_kommentare_und_zeilenenden() {
        assert_eq!(
            html("#tag und (#zwei) #123 #a/b-c $a+b$ $x $y$"),
            "<p><span class=\"tag\">#tag</span> und (<span class=\"tag\">#zwei</span>) #123 <span class=\"tag\">#a/b-c</span> <span class=\"math\">a+b</span> $x <span class=\"math\">y</span></p>"
        );
        assert_eq!(html("a%%weg%%b\r\nc%%x\ny%%d"), "<p>ab<br>cd</p>");
        assert_eq!(
            html("<script>\"x\"</script> & y"),
            "<p>&lt;script&gt;&quot;x&quot;&lt;/script&gt; &amp; y</p>"
        );
    }

    #[test]
    fn autolinks_und_nackte_urls() {
        assert_eq!(
            html("Siehe https://example.com/a. Und <https://auto.test/x>"),
            "<p>Siehe <a class=\"ext\" href=\"https://example.com/a\" target=\"_blank\" rel=\"noopener noreferrer\">https://example.com/a</a>. Und <a class=\"ext\" href=\"https://auto.test/x\" target=\"_blank\" rel=\"noopener noreferrer\">https://auto.test/x</a></p>"
        );
        assert_eq!(
            html("[https://a.test](https://a.test)"),
            "<p><a class=\"ext\" href=\"https://a.test\" target=\"_blank\" rel=\"noopener noreferrer\">https://a.test</a></p>"
        );
    }

    #[test]
    fn decode_uri_wie_js() {
        assert_eq!(decode_uri("docs/a%20b.md"), "docs/a b.md");
        assert_eq!(decode_uri("a%2Fb"), "a%2Fb");
        assert_eq!(decode_uri("%C3%BC"), "ü");
        assert_eq!(decode_uri("%ZZ"), "%ZZ");
        assert_eq!(decode_uri("%FF"), "%FF");
    }
}
