//! Zeichnen eines Diagramms (app.js 4800-4896, Funktion `draw` in `chart`):
//! baut das SVG per `core::svg::Svg` (Raster, Achsen, Linien/Balken/Stufen,
//! Endpunkte, "Keine Werte") und hängt es in den Platzhalter der Sitzung.
//! Die leere Hover-Gruppe mit Kennung gehört zum Bild; `chart_hover`
//! füllt sie beim Zeigen eines Wertes.
use super::ctx::{ChartGeom, ChartKind, ChartSession};
use super::{chart_hover, ticks};
use crate::core::svg::Svg;

/// Zahl wie JS `${v}` formatieren (`-0` wird zu `0`).
fn num(v: f64) -> String {
    if v == 0.0 {
        "0".to_string()
    } else {
        format!("{v}")
    }
}

/// `draw()` nach `chart` (app.js 4800-4896): Breite an `session.width`
/// messen (mind. 120), SVG neu aufbauen und in `session.host_id` hängen;
/// danach einen zuvor gewählten Punkt wieder anzeigen
/// (`chart_hover::show_at`). Wird beim Einhängen und bei Breitenänderung
/// aufgerufen (Verdrahtung in `chart.rs`).
pub(crate) fn draw(geom: &ChartGeom, session: &ChartSession) {
    let spec = &geom.spec;
    let mini = spec.mini;
    let h = spec.height_eff();
    let cw = crate::core::dom::by_id(&session.fig_id)
        .map(|e| e.client_width())
        .unwrap_or(0);
    let w = 120.0_f64.max((cw as f64).floor());
    session.width.set(w);
    if w <= 0.0 {
        return;
    }
    let plot_w = geom.plot_w(w);
    let plot_h = geom.plot_h();
    let clip = format!("url(#{}-clip)", spec.id);

    // Wie im JS bleibt das SVG-Element über Neuzeichnungen bestehen; nur
    // seine Kinder werden geleert, damit die Hover-Listener daran haften.
    let Some(host) = crate::core::dom::by_id(&session.host_id) else {
        return;
    };
    let existing = host
        .first_element_child()
        .filter(|e| e.tag_name().eq_ignore_ascii_case("svg"));
    let fresh = existing.is_none();
    let mut root = match existing {
        Some(el) => {
            while let Some(first) = el.first_child() {
                if el.remove_child(&first).is_err() {
                    break;
                }
            }
            Svg { el }
        }
        None => Svg::new("svg"),
    };
    root = root
        .attr("viewBox", &format!("0 0 {} {}", num(w), num(h)))
        .attr("width", &num(w))
        .attr("height", &num(h))
        .attr("aria-hidden", "true");

    let clip_rect = Svg::new("rect")
        .attr("x", &num(geom.pad_l))
        .attr("y", &num(geom.pad_t - 4.0))
        .attr("width", &num(plot_w))
        .attr("height", &num(plot_h + 4.0));
    let cp = Svg::new("clipPath")
        .attr("id", &format!("{}-clip", spec.id))
        .child(clip_rect);
    root = root.child(Svg::new("defs").child(cp));

    if !mini {
        let mut g = Svg::new("g").attr("class", "grid");
        for &v in &geom.y_ticks {
            let y = geom.sy(v);
            let mut line = Svg::new("line")
                .attr("x1", &num(geom.pad_l))
                .attr("x2", &num(w - geom.pad_r))
                .attr("y1", &num(y))
                .attr("y2", &num(y));
            if v == 0.0 {
                line = line.attr("class", "base");
            }
            g = g.child(line);
            let ylab = Svg::new("text")
                .attr("x", &num(geom.pad_l - 6.0))
                .attr("y", &num(y + 3.5))
                .attr("class", "ylab")
                .text(&spec.axis_fmt().apply(v));
            g = g.child(ylab);
        }
        let xticks = ticks::time_ticks(geom.x0, geom.x1);
        let mut last_right = f64::NEG_INFINITY;
        for t in xticks {
            let x = geom.sx(t.t, w);
            if x < geom.pad_l - 1.0 || x > w - geom.pad_r + 1.0 {
                continue;
            }
            let approx_w = t.label.encode_utf16().count() as f64 * 6.2;
            if x - approx_w / 2.0 < last_right + 6.0 {
                continue;
            }
            last_right = x + approx_w / 2.0;
            let tx = (w - approx_w / 2.0 - 2.0).min((geom.pad_l + approx_w / 2.0).max(x));
            let cls = if t.major { "xlab major" } else { "xlab" };
            let xlab = Svg::new("text")
                .attr("x", &num(tx))
                .attr("y", &num(h - 6.0))
                .attr("class", cls)
                .text(&t.label);
            g = g.child(xlab);
            let tick = Svg::new("line")
                .attr("x1", &num(x))
                .attr("x2", &num(x))
                .attr("y1", &num(h - geom.pad_b))
                .attr("y2", &num(h - geom.pad_b + 3.0));
            g = g.child(tick);
        }
        root = root.child(g);
    } else {
        let base = Svg::new("line")
            .attr("class", "mini-base")
            .attr("x1", "0")
            .attr("x2", &num(w))
            .attr("y1", &num(h - 0.5))
            .attr("y2", &num(h - 0.5));
        root = root.child(base);
    }

    let n = geom.n();
    let ts = &spec.ts;
    let dur = &spec.dur;
    let stack = geom.is_stack();
    if spec.kind == ChartKind::Bar || stack {
        let mut base = vec![0.0f64; n];
        for si in geom.draw_order() {
            let s = &spec.series[si];
            let mut g = Svg::new("g")
                .attr("class", &format!("bars s{}", s.slot))
                .attr("clip-path", &clip);
            for i in 0..n {
                if !geom.visible.get(i).copied().unwrap_or(false) {
                    continue;
                }
                let v = s.values.get(i).copied().flatten().unwrap_or(0.0);
                let v = if v.is_finite() { v } else { 0.0 };
                if v <= 0.0 {
                    continue;
                }
                let Some(&tsi) = ts.get(i) else { continue };
                let duri = dur.get(i).copied().unwrap_or(60.0);
                let xa0 = geom.sx(tsi.max(geom.x0), w);
                let xb0 = geom.sx(tsi + duri, w);
                let w_full = xb0 - xa0;
                let gp = if w_full > 6.0 {
                    1.5
                } else if w_full > 3.0 {
                    0.5
                } else {
                    0.0
                };
                let xa = xa0 + gp / 2.0;
                let bw = (w_full - gp).max(0.8);
                let b0 = base.get(i).copied().unwrap_or(0.0);
                let y0 = geom.sy(b0);
                let y = geom.sy(b0 + v);
                let hgt = (y0 - y).max(if stack { 0.5 } else { 1.0 });
                let r = if stack {
                    0.0
                } else {
                    3.0_f64.min(bw / 2.0).min(hgt)
                };
                let d = if r > 0.0 {
                    format!(
                        "M{},{}V{}Q{},{} {},{}H{}Q{},{} {},{}V{}Z",
                        num(xa),
                        num(y0),
                        num(y0 - hgt + r),
                        num(xa),
                        num(y0 - hgt),
                        num(xa + r),
                        num(y0 - hgt),
                        num(xa + bw - r),
                        num(xa + bw),
                        num(y0 - hgt),
                        num(xa + bw),
                        num(y0 - hgt + r),
                        num(y0)
                    )
                } else {
                    format!(
                        "M{},{}V{}H{}V{}Z",
                        num(xa),
                        num(y0),
                        num(y0 - hgt),
                        num(xa + bw),
                        num(y0)
                    )
                };
                g = g.child(Svg::new("path").attr("d", &d));
                if stack {
                    if let Some(slot) = base.get_mut(i) {
                        *slot += v;
                    }
                }
            }
            root = root.child(g);
        }
    } else {
        for s in &spec.series {
            let mut d = String::new();
            let mut area = String::new();
            let mut open = false;
            let mut seg_len: i32 = 0;
            let mut seg_x = 0.0f64;
            let mut seg_y = 0.0f64;
            let mut dots: Vec<(f64, f64)> = Vec::new();
            let mut last_x: Option<f64> = None;
            let mut last_y: Option<f64> = None;
            let sy0 = geom.sy(0.0);
            let close_seg = |open: &mut bool,
                             seg_len: &mut i32,
                             seg_x: f64,
                             seg_y: f64,
                             area: &mut String,
                             dots: &mut Vec<(f64, f64)>| {
                if *open {
                    area.push_str(&format!("V{}Z", num(sy0)));
                    if *seg_len == 1 {
                        dots.push((seg_x, seg_y));
                    }
                }
                *open = false;
                *seg_len = 0;
            };
            for i in 0..n {
                if !geom.visible.get(i).copied().unwrap_or(false) {
                    continue;
                }
                let v = s.values.get(i).copied().flatten();
                if v.is_none() || geom.gap(i) {
                    close_seg(
                        &mut open,
                        &mut seg_len,
                        seg_x,
                        seg_y,
                        &mut area,
                        &mut dots,
                    );
                    if v.is_none() {
                        continue;
                    }
                }
                let Some(v) = v else { continue };
                let Some(&tsi) = ts.get(i) else { continue };
                let duri = dur.get(i).copied().unwrap_or(60.0);
                let y = geom.sy(v);
                if spec.kind == ChartKind::Step {
                    let xa = geom.sx(tsi.max(geom.x0), w);
                    let xb = geom.sx(tsi + duri, w);
                    if !open {
                        d.push_str(&format!("M{},{}", num(xa), num(y)));
                        area.push_str(&format!(
                            "M{},{}L{},{}",
                            num(xa),
                            num(sy0),
                            num(xa),
                            num(y)
                        ));
                        open = true;
                    } else {
                        d.push_str(&format!("V{}", num(y)));
                        area.push_str(&format!("V{}", num(y)));
                    }
                    d.push_str(&format!("H{}", num(xb)));
                    area.push_str(&format!("H{}", num(xb)));
                    seg_len += 2;
                    last_x = Some(xb);
                    last_y = Some(y);
                } else {
                    let x = geom.sx((tsi + duri / 2.0).max(geom.x0), w);
                    if !open {
                        d.push_str(&format!("M{},{}", num(x), num(y)));
                        area.push_str(&format!(
                            "M{},{}L{},{}",
                            num(x),
                            num(sy0),
                            num(x),
                            num(y)
                        ));
                        open = true;
                    } else {
                        d.push_str(&format!("L{},{}", num(x), num(y)));
                        area.push_str(&format!("L{},{}", num(x), num(y)));
                    }
                    seg_len += 1;
                    seg_x = x;
                    seg_y = y;
                    last_x = Some(x);
                    last_y = Some(y);
                }
            }
            close_seg(
                &mut open,
                &mut seg_len,
                seg_x,
                seg_y,
                &mut area,
                &mut dots,
            );
            let mut g = Svg::new("g")
                .attr("class", &format!("lines s{}", s.slot))
                .attr("clip-path", &clip);
            if spec.series.len() == 1 && !area.is_empty() {
                g = g.child(Svg::new("path").attr("class", "area").attr("d", &area));
            }
            if !d.is_empty() {
                g = g.child(Svg::new("path").attr("class", "line").attr("d", &d));
            }
            for (x, y) in dots {
                g = g.child(
                    Svg::new("circle")
                        .attr("class", "dotpt")
                        .attr("cx", &num(x))
                        .attr("cy", &num(y))
                        .attr("r", "2.5"),
                );
            }
            if !mini {
                if let (Some(lx), Some(ly)) = (last_x, last_y) {
                    g = g.child(
                        Svg::new("circle")
                            .attr("class", "end")
                            .attr("cx", &num(lx))
                            .attr("cy", &num(ly))
                            .attr("r", "3.5"),
                    );
                }
            }
            root = root.child(g);
        }
    }

    if geom.all_zero && !mini {
        let nodata = Svg::new("text")
            .attr("x", &num(geom.pad_l + plot_w / 2.0))
            .attr("y", &num(geom.pad_t + plot_h / 2.0))
            .attr("class", "nodata")
            .text("Keine Werte im Zeitraum");
        root = root.child(nodata);
    }

    let hover = Svg::new("g")
        .attr("class", "hover")
        .attr("id", &format!("{}-hover", spec.id))
        .attr("visibility", "hidden");
    root = root.child(hover);

    if fresh {
        while let Some(first) = host.first_child() {
            if host.remove_child(&first).is_err() {
                break;
            }
        }
        if host.append_child(root.element()).is_err() {
            return;
        }
    }
    let cur = session.cur.get();
    if cur >= 0 {
        chart_hover::show_at(geom, session, cur);
    }
}
