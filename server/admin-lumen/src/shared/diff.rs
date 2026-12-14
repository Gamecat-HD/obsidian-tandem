//! Port app.js 4368-4433: Zeilen-Diff (LCS mit gemeinsamem Vor-/Nachspann,
//! große Eingaben grob) und seine Darstellung.
use lumen::{el, View};

use crate::core::fmt::plural;

/// Operationen `('=', zeile)`, `('-', zeile)`, `('+', zeile)`.
pub fn line_diff(a: &str, b: &str) -> Vec<(char, String)> {
    // JS `split('\n')`: "" -> [""], "a\n" -> ["a", ""]; Rust verhält sich gleich.
    let a_lines: Vec<&str> = a.split('\n').collect();
    let b_lines: Vec<&str> = b.split('\n').collect();

    let mut pre = 0;
    while pre < a_lines.len() && pre < b_lines.len() && a_lines[pre] == b_lines[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a_lines.len() - pre
        && suf < b_lines.len() - pre
        && a_lines[a_lines.len() - 1 - suf] == b_lines[b_lines.len() - 1 - suf]
    {
        suf += 1;
    }
    let a2 = &a_lines[pre..a_lines.len() - suf];
    let b2 = &b_lines[pre..b_lines.len() - suf];

    let mut ops: Vec<(char, String)> = Vec::new();
    for i in 0..pre {
        ops.push(('=', a_lines[i].to_string()));
    }
    let n = a2.len();
    let m = b2.len();
    if (n as u64) * (m as u64) > 4_000_000 {
        for l in a2 {
            ops.push(('-', l.to_string()));
        }
        for l in b2 {
            ops.push(('+', l.to_string()));
        }
    } else {
        let w = m + 1;
        let mut dp = vec![0u32; (n + 1) * w];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i * w + j] = if a2[i] == b2[j] {
                    dp[(i + 1) * w + j + 1] + 1
                } else {
                    dp[(i + 1) * w + j].max(dp[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if a2[i] == b2[j] {
                ops.push(('=', a2[i].to_string()));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
                ops.push(('-', a2[i].to_string()));
                i += 1;
            } else {
                ops.push(('+', b2[j].to_string()));
                j += 1;
            }
        }
        while i < n {
            ops.push(('-', a2[i].to_string()));
            i += 1;
        }
        while j < m {
            ops.push(('+', b2[j].to_string()));
            j += 1;
        }
    }
    for i in (a_lines.len() - suf)..a_lines.len() {
        ops.push(('=', a_lines[i].to_string()));
    }
    ops
}

/// Darstellung wie `diffEl(a, b)`.
pub fn diff_view(a: &str, b: &str) -> View {
    let ops = line_diff(a, b);
    let mut children: Vec<View> = Vec::new();
    if ops.iter().all(|o| o.0 == '=') {
        children.push(
            el("div")
                .class("l gap")
                .child("Kein Unterschied")
                .build(),
        );
        return box_of(children);
    }
    const CTX_N: usize = 3;
    let mut i = 0;
    while i < ops.len() {
        if ops[i].0 == '=' {
            let mut j = i;
            while j < ops.len() && ops[j].0 == '=' {
                j += 1;
            }
            let run = j - i;
            if run > CTX_N * 2 + 2 {
                let head = if i == 0 { 0 } else { CTX_N };
                let tail = if j == ops.len() { 0 } else { CTX_N };
                for op in &ops[i..i + head] {
                    children.push(diff_line(op));
                }
                let gap = format!(
                    "… {} …",
                    plural(
                        (run - head - tail) as f64,
                        "gleiche Zeile",
                        "gleiche Zeilen"
                    )
                );
                children.push(el("div").class("l gap").child(gap).build());
                for op in &ops[j - tail..j] {
                    children.push(diff_line(op));
                }
            } else {
                for op in &ops[i..j] {
                    children.push(diff_line(op));
                }
            }
            i = j;
        } else {
            children.push(diff_line(&ops[i]));
            i += 1;
        }
    }
    box_of(children)
}

fn box_of(children: Vec<View>) -> View {
    el("div")
        .class("diff")
        .attr("role", "region")
        .attr("aria-label", "Unterschiede")
        .attr("tabindex", "0")
        .children(children)
        .build()
}

/// Wie `diffLine([t, text])`.
fn diff_line(op: &(char, String)) -> View {
    let (t, text) = op;
    let cls = if *t == '+' {
        "l add"
    } else if *t == '-' {
        "l del"
    } else {
        "l"
    };
    let sign = if *t == '=' { " " } else { match t { '+' => "+", _ => "-" } };
    let label = match t {
        '+' => Some("hinzugefügt"),
        '-' => Some("entfernt"),
        _ => None,
    };
    let mut sign_el = el("span").class("s");
    if let Some(l) = label {
        sign_el = sign_el.attr("aria-label", l);
    }
    let body = if text.is_empty() { " " } else { text.as_str() };
    el("div")
        .class(cls)
        .child(sign_el.child(sign).build())
        .child(el("span").class("t").child(body).build())
        .build()
}

#[cfg(test)]
mod tests {
    use super::line_diff;

    fn v(pairs: &[(&str, char, &str)]) -> Vec<(char, String)> {
        pairs.iter().map(|p| (p.1, p.0.to_string())).collect()
    }

    #[test]
    fn gleich() {
        assert_eq!(line_diff("a\nb", "a\nb"), v(&[("a", '=', ""), ("b", '=', "")]));
    }

    #[test]
    fn leer() {
        // JS: "".split('\n') == [""]
        assert_eq!(line_diff("", ""), v(&[("", '=', "")]));
        assert_eq!(line_diff("", "x"), v(&[("", '-', ""), ("x", '+', "")]));
        assert_eq!(line_diff("x", ""), v(&[("x", '-', ""), ("", '+', "")]));
    }

    #[test]
    fn einsetzen_und_loeschen() {
        assert_eq!(
            line_diff("a\nc", "a\nb\nc"),
            v(&[("a", '=', ""), ("b", '+', ""), ("c", '=', "")])
        );
        assert_eq!(
            line_diff("a\nb\nc", "a\nc"),
            v(&[("a", '=', ""), ("b", '-', ""), ("c", '=', "")])
        );
    }

    #[test]
    fn ersetzenreihenfolge() {
        // Ersetzung: erst '-', dann '+'
        assert_eq!(
            line_diff("a\nx\nc", "a\ny\nc"),
            v(&[("a", '=', ""), ("x", '-', ""), ("y", '+', ""), ("c", '=', "")])
        );
    }

    #[test]
    fn gleichstand_bevorzugt_loeschen() {
        // LCS-Gleichstand: dp unten >= dp rechts -> '-' zuerst
        assert_eq!(
            line_diff("a\nb", "b\na"),
            v(&[("a", '-', ""), ("b", '=', ""), ("a", '+', "")])
        );
    }

    #[test]
    fn vor_und_nachspann() {
        assert_eq!(
            line_diff("1\n2\n3\n4\n5", "1\n2\nX\n4\n5"),
            v(&[
                ("1", '=', ""),
                ("2", '=', ""),
                ("3", '-', ""),
                ("X", '+', ""),
                ("4", '=', ""),
                ("5", '=', "")
            ])
        );
    }

    #[test]
    fn abschliessendes_newline() {
        // "a\n" splittet zu ["a", ""]
        assert_eq!(
            line_diff("a\n", "a\nb\n"),
            v(&[("a", '=', ""), ("b", '+', ""), ("", '=', "")])
        );
        assert_eq!(
            line_diff("a\nb\n", "a\n"),
            v(&[("a", '=', ""), ("b", '-', ""), ("", '=', "")])
        );
    }

    #[test]
    fn doppelte_zeilen() {
        assert_eq!(
            line_diff("x\nx\nx", "x\nx"),
            v(&[("x", '=', ""), ("x", '=', ""), ("x", '-', "")])
        );
        assert_eq!(
            line_diff("x\nx", "x\nx\nx"),
            v(&[("x", '=', ""), ("x", '=', ""), ("x", '+', "")])
        );
    }

    #[test]
    fn grosse_eingabe_grob() {
        // 2001 x 2001 = 4_004_001 > 4_000_000: grob (alle '-', dann alle '+')
        let a: Vec<String> = (0..2001).map(|i| format!("a{i}")).collect();
        let b: Vec<String> = (0..2001).map(|i| format!("b{i}")).collect();
        let ops = line_diff(&a.join("\n"), &b.join("\n"));
        assert_eq!(ops.len(), 4002);
        assert!(ops[..2001].iter().all(|o| o.0 == '-'));
        assert!(ops[2001..].iter().all(|o| o.0 == '+'));
        assert_eq!(ops[0], ('-', "a0".to_string()));
        assert_eq!(ops[2001], ('+', "b0".to_string()));
        assert_eq!(ops[4001], ('+', "b2000".to_string()));
    }

    #[test]
    fn grenze_genau_4m_geht_in_dp() {
        // 2000 x 2000 = 4_000_000, nicht >: LCS-Pfad findet die gemeinsame
        // Mittelzeile (grob wäre alles '-' gefolgt von allem '+').
        let mut a: Vec<String> = (0..2000).map(|i| format!("a{i}")).collect();
        let mut b: Vec<String> = (0..2000).map(|i| format!("b{i}")).collect();
        a[1000] = "M".to_string();
        b[1000] = "M".to_string();
        let ops = line_diff(&a.join("\n"), &b.join("\n"));
        assert_eq!(ops.len(), 3999);
        // Walk: erst alle a-Zeilen vor M löschen, dann alle b-Zeilen vor M
        // hinzufügen, dann '=' M, danach Rest.
        assert!(ops[..1000].iter().all(|o| o.0 == '-'));
        assert!(ops[1000..2000].iter().all(|o| o.0 == '+'));
        assert_eq!(ops[1000], ('+', "b0".to_string()));
        assert_eq!(ops[2000], ('=', "M".to_string()));
        assert!(ops[2001..3000].iter().all(|o| o.0 == '-'));
        assert!(ops[3000..].iter().all(|o| o.0 == '+'));
    }
}
