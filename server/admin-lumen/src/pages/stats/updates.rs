//! Karte "Änderungen je Minute/Stunde" (app.js 4663-4699, `updatesCard`):
//! Gesamt-Balken oder gestapelt nach Person/Vault (nur Stundenpunkte
//! tragen die Aufteilung). Umschalter als Segment-Knöpfe in der Kopfzeile.
use super::chart::chart;
use super::ctx::{split_name, ChartKind, ChartSeries, ChartSpec, FmtKind, Point, Prepared};
use crate::core::dom::{by_id, defer};
use crate::core::prefs::{read_pref, write_pref};
use crate::core::region::Region;
use crate::ui::btn::{Btn, BtnOpts, Kind};
use lumen::{el, signal, View};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Aufteilungs-Karte eines Punktes je Modus (`p[mode]` im JS).
fn split_map<'a>(p: &'a Point, mode: &str) -> &'a BTreeMap<String, f64> {
    if mode == "users" {
        &p.users
    } else {
        &p.spaces
    }
}

/// Diagramm je Modus bauen (JS `paint()`-Körper in `updatesCard`):
/// "all" = Balken der Gesamtsumme, sonst Stapel aus hoechstens drei
/// benannten Reihen plus Rest "Andere". Rohwerte je Punkt stehen in
/// `sums`, die Normierung liefert `prep.rate`.
fn build_chart(prep: &Prepared, users: &[Value], spaces: &[Value], mode: &str) -> View {
    if mode == "all" {
        let sums = prep.sums("updates");
        let mut series = ChartSeries::new("Änderungen", 1, prep.rate(&sums));
        series.sums = Some(sums);
        let mut spec = ChartSpec::from_prepared(prep, ChartKind::Bar);
        spec.format = FmtKind::Num;
        spec.axis_format = Some(FmtKind::Compact);
        spec.name = "Änderungen".to_string();
        spec.per_unit = Some(prep.unit_name.to_string());
        spec.series = vec![series];
        return chart(spec);
    }
    // Summen je Kennung ueber alle Punkte der Karte.
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();
    for p in &prep.series {
        for (id, v) in split_map(p, mode) {
            *totals.entry(id.clone()).or_insert(0.0) += *v;
        }
    }
    // Top 3 nach Summe absteigend; Gleichstand deterministisch nach
    // Kennung aufsteigend (Abweichung zum JS, dort Einfuegereihenfolge).
    let mut ranked: Vec<(String, f64)> =
        totals.iter().map(|(id, v)| (id.clone(), *v)).collect();
    ranked.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    ranked.truncate(3);
    // Fuer die Slots 1-3 Kennungen aufsteigend sortieren (JS `sort()`).
    let mut top_ids: Vec<String> = ranked.into_iter().map(|(id, _)| id).collect();
    top_ids.sort();

    let mut series: Vec<ChartSeries> = Vec::new();
    for (i, id) in top_ids.iter().enumerate() {
        let raw: Vec<f64> = prep
            .series
            .iter()
            .map(|p| split_map(p, mode).get(id).copied().unwrap_or(0.0))
            .collect();
        let mut s = ChartSeries::new(
            &split_name(mode, id, users, spaces),
            (i + 1) as i64,
            prep.rate(&raw),
        );
        s.sums = Some(raw);
        series.push(s);
    }
    // Rest je Punkt: `max(0, updates - Summe der Top-3)`.
    let rest_raw: Vec<f64> = prep
        .series
        .iter()
        .map(|p| {
            let top_sum: f64 = top_ids
                .iter()
                .map(|id| split_map(p, mode).get(id).copied().unwrap_or(0.0))
                .sum();
            (p.updates - top_sum).max(0.0)
        })
        .collect();
    if rest_raw.iter().any(|v| *v > 0.0) {
        let mut s = ChartSeries::new("Andere", 0, prep.rate(&rest_raw));
        s.sums = Some(rest_raw);
        series.push(s);
    }
    let mut spec = ChartSpec::from_prepared(prep, ChartKind::Stack);
    spec.format = FmtKind::Num;
    spec.axis_format = Some(FmtKind::Compact);
    spec.name = "Änderungen".to_string();
    spec.per_unit = Some(prep.unit_name.to_string());
    spec.series = series;
    chart(spec)
}

/// `updatesCard(series, ts, dur, common, rate, sums, unitName, users,
/// spaces)` (app.js 4664-4699): `prep` ersetzt `series`/`ts`/`dur`/
/// `common`/`sums`/`rate` (`ctx::Prepared`). Modi "Gesamt",
/// "nach Person", "nach Vault"; Anfangsmodus aus Pref `stats.split`,
/// Split-Knöpfe ohne Stunden-Aufteilung gesperrt.
pub fn updates_card(prep: &Prepared, users: &[Value], spaces: &[Value]) -> View {
    // `canSplit`: mindestens die Haelfte der Punkte traegt eine
    // nicht-leere `users`-Karte (Minutenpunkte haben keine).
    let with_maps = prep.series.iter().filter(|p| !p.users.is_empty()).count();
    let can_split = (with_maps as f64) >= (prep.series.len() as f64 * 0.5).max(1.0);
    // Anfangsmodus: Pref nur wenn ueberhaupt aufteilbar; ungueltig = "all".
    let initial_mode: String = if can_split {
        match read_pref("stats.split").as_deref() {
            Some("users") => "users".to_string(),
            Some("spaces") => "spaces".to_string(),
            _ => "all".to_string(),
        }
    } else {
        "all".to_string()
    };
    let mode = signal(initial_mode.clone());

    let prep_owned = prep.clone();
    let users_owned: Vec<Value> = users.to_vec();
    let spaces_owned: Vec<Value> = spaces.to_vec();

    // Diagramm-Bereich; beim Bau einmal mit dem Anfangsmodus fuellen
    // (JS `paint()` vor der Rueckgabe).
    let region = Region::new();
    {
        let p = prep_owned.clone();
        let u = users_owned.clone();
        let s = spaces_owned.clone();
        let m = initial_mode.clone();
        region.set(move || build_chart(&p, &u, &s, &m));
    }

    // Segment-Knoepfe behalten (wie in `mod.rs`), damit `aria-pressed`
    // per `by_id` nachgestrichelt werden kann.
    let defs: [(&str, &str); 3] = [
        ("all", "Gesamt"),
        ("users", "nach Person"),
        ("spaces", "nach Vault"),
    ];
    let btns: Rc<Vec<(String, Btn)>> = Rc::new(
        defs.iter()
            .map(|(m, label)| (m.to_string(), Btn::new(label)))
            .collect(),
    );
    if !can_split {
        for (m, btn) in btns.iter() {
            if m != "all" {
                btn.set_disabled(true);
            }
        }
    }

    // Segment streichen: `aria-pressed` je Knopf auf den Modus setzen.
    let stroke: Rc<dyn Fn()> = {
        let mode = mode.clone();
        let btns = btns.clone();
        Rc::new(move || {
            let cur = mode.get_untracked();
            for (m, btn) in btns.iter() {
                if let Some(el) = by_id(&btn.id) {
                    let _ = el.set_attribute(
                        "aria-pressed",
                        if *m == cur { "true" } else { "false" },
                    );
                }
            }
        })
    };

    let mut seg_children: Vec<View> = Vec::new();
    for ((m, _label), (_key, btn)) in defs.iter().zip(btns.iter()) {
        let start = if *m == initial_mode { "true" } else { "false" };
        let opts = BtnOpts {
            small: true,
            title: if *m != "all" && !can_split {
                Some("Aufteilung gibt es nur für Stundenwerte (ab 24 h)".to_string())
            } else {
                None
            },
            attrs: vec![("aria-pressed".to_string(), start.to_string())],
            ..Default::default()
        };
        let mode_c = mode.clone();
        let stroke_c = stroke.clone();
        let region_c = region.clone();
        let prep_c = prep_owned.clone();
        let users_c = users_owned.clone();
        let spaces_c = spaces_owned.clone();
        let m_owned = m.to_string();
        seg_children.push(btn.view_opts(Kind::Tonal, opts, move || {
            mode_c.set_always(m_owned.clone());
            write_pref("stats.split", &m_owned);
            stroke_c();
            let p = prep_c.clone();
            let u = users_c.clone();
            let s = spaces_c.clone();
            let mm = m_owned.clone();
            region_c.set(move || build_chart(&p, &u, &s, &mm));
        }));
    }
    let seg = el("div")
        .class("seg")
        .attr("role", "group")
        .attr("aria-label", "Aufteilung")
        .children(seg_children)
        .build();

    // Initiales Streichen erst, wenn die Knoepfe im DOM haengen.
    let stroke_init = stroke.clone();
    defer(move || stroke_init());

    let heading = format!("Änderungen je {}", prep.unit_name);
    let note = format!(
        "Mittel je {}; der Tooltip zeigt zusätzlich die Summe des Abschnitts.",
        prep.unit_name
    );
    el("section")
        .class("card")
        .class("chart-card")
        .child(
            el("div")
                .class("card-head")
                .child(el("h2").child(heading).build())
                .child(seg)
                .build(),
        )
        .child(
            el("div")
                .class("card-body")
                .child(region.view())
                .child(
                    el("p")
                        .class("dim")
                        .class("small")
                        .class("cap")
                        .child(note)
                        .build(),
                )
                .build(),
        )
        .build()
}
