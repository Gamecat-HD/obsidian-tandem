//! Haupt-Zusammenbau der Statistik (app.js 4543-4661, `renderStats`):
//! Hinweis zur verspäteten Aufzeichnung, Kennzahlen-Gruppen, Diagramme
//! und Karten. Verlauf und Normierung liefert `timeseries::prepare_series`,
//! Kennzahlen `kpis::stats_kpis`, Einzelkarten die Geschwister-Dateien.
use super::chart::chart;
use super::ctx::{num_or, ChartKind, ChartSeries, ChartSpec, FmtKind};
use super::heatmap::heatmap_card;
use super::kpis::stats_kpis;
use super::tables::{chart_card, devices_card, recent_card, usage_cards};
use super::timeseries::prepare_series;
use super::updates::updates_card;
use crate::core::fmt::{fmt_abs, fmt_rel, plural};
use crate::core::json::J;
use crate::shared::backup_state::DAY;
use crate::ui::page::empty_el;
use crate::ui::widgets::stat;
use lumen::{el, View};
use serde_json::Value;

/// `renderStats(s, users, spaces, range)` (app.js 4543-4661): baut den
/// gesamten Inhalt unter der Kopfzeile (ohne die Lade-Logik in `mod.rs`).
/// `users`/`spaces` sind die (ggf. gecachten) Listen aus `state`.
pub fn render_stats(s: &Value, users: &[Value], spaces: &[Value], range: &str) -> View {
    let prep = prepare_series(s, range);
    let k = stats_kpis(s);
    let devices = s.a("devices");
    let total = s.o("total");
    let mut out: Vec<View> = Vec::new();

    // Hinweis, wenn die Aufzeichnung erst nach Beginn des Zeitraums einsetzt
    let ts0 = prep.ts.first().copied().unwrap_or(0.0);
    let dur0 = prep.dur.first().copied().unwrap_or(prep.step);
    if !prep.ts.is_empty() && ts0 > prep.from + (2.0 * prep.step).max(dur0) {
        let started = s.f("startedAt");
        let restart = s.b("startedAt") && (started - ts0).abs() <= dur0 + 120.0;
        let mut txt = format!("Die Aufzeichnung beginnt am {}", fmt_abs(ts0, false));
        if restart {
            txt.push_str(&format!(" (Server-Start {})", fmt_rel(started)));
        }
        txt.push_str(". Für die Zeit davor gibt es keine Messwerte.");
        out.push(
            el("p")
                .class("notice-line")
                .child(txt)
                .build(),
        );
    }

    // Kennzahlen-Gruppen: Tempo und Nutzung
    let rtt_sub = match &k.rtt_now {
        Some(n) => format!("jetzt {n}"),
        None => k.rtt_sub.clone(),
    };
    let blob_val = format!("{} / {}", k.blob_up, k.blob_down);
    let blob_sub = format!("{} / {}", k.blob_up_sub, k.blob_down_sub);
    let online_sub = if k.online_sub.is_empty() {
        "jetzt".to_string()
    } else {
        k.online_sub.clone()
    };
    let tempo = el("section")
        .class("card")
        .child(
            el("div")
                .class("card-head")
                .child(el("h2").child("Tempo").build())
                .build(),
        )
        .child(
            el("div")
                .class("stat-grid")
                .class("three")
                .attr("role", "group")
                .attr("aria-label", "Tempo")
                .child(stat(&k.rtt, "Ping-Laufzeit", Some(&rtt_sub), None, None))
                .child(stat(
                    &k.p50,
                    "Verarbeitung typisch",
                    Some("Median je Änderung"),
                    None,
                    None,
                ))
                .child(stat(
                    &k.p95,
                    "Verarbeitung Spitze",
                    Some("p95, Höchstwert"),
                    None,
                    None,
                ))
                .build(),
        )
        .build();
    let nutzung = el("section")
        .class("card")
        .child(
            el("div")
                .class("card-head")
                .child(el("h2").child("Nutzung").build())
                .build(),
        )
        .child(
            el("div")
                .class("stat-grid")
                .class("four")
                .attr("role", "group")
                .attr("aria-label", "Nutzung")
                .child(stat(&k.updates, "Änderungen", Some("aller Geräte"), None, None))
                .child(stat(
                    &k.traffic,
                    "Datenverkehr",
                    Some(&k.traffic_sub),
                    None,
                    None,
                ))
                .child(stat(
                    &blob_val,
                    "Anhänge ↑ / ↓",
                    Some(&blob_sub),
                    None,
                    None,
                ))
                .child(stat(
                    &k.online,
                    &k.online_label,
                    Some(&online_sub),
                    None,
                    None,
                ))
                .build(),
        )
        .build();
    out.push(
        el("div")
            .class("kpi-groups")
            .child(tempo)
            .child(nutzung)
            .build(),
    );

    // Server-Zeile
    let conns = plural(
        num_or(&total, "conns"),
        "Verbindung",
        "Verbindungen",
    );
    out.push(
        el("p")
            .class("server-line")
            .class("dim")
            .class("small")
            .child(format!(
                "Server: {} Arbeitsspeicher · läuft seit {} · höchstens {} gleichzeitig",
                k.ram, k.uptime, conns
            ))
            .build(),
    );

    if prep.is_empty() {
        out.push(
            el("section")
                .class("card")
                .child(empty_el(
                    "Noch keine Daten – Messwerte entstehen minütlich.",
                    None,
                ))
                .build(),
        );
    } else {
        let any_upd: Vec<bool> = prep.series.iter().map(|p| p.updates > 0.0).collect();

        // Ping-Laufzeit und Server-Verarbeitung je Änderung
        let mut ping = ChartSpec::from_prepared(&prep, ChartKind::Line);
        ping.format = FmtKind::Ms;
        ping.name = "Ping-Laufzeit".to_string();
        ping.series = vec![ChartSeries::opt(
            "Mittel der Geräte",
            1,
            prep.series
                .iter()
                .map(|p| if p.rtt_ms > 0.0 { Some(p.rtt_ms) } else { None })
                .collect(),
        )];
        let mut proc = ChartSpec::from_prepared(&prep, ChartKind::Line);
        proc.format = FmtKind::Ms;
        proc.name = "Verarbeitung".to_string();
        proc.series = vec![
            ChartSeries::opt(
                "typisch (p50)",
                1,
                prep.series
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        if any_upd[i] {
                            Some(p.proc_p50_us / 1000.0)
                        } else {
                            None
                        }
                    })
                    .collect(),
            ),
            ChartSeries::opt(
                "Spitze (p95)",
                2,
                prep.series
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        if any_upd[i] {
                            Some(p.proc_p95_us / 1000.0)
                        } else {
                            None
                        }
                    })
                    .collect(),
            ),
        ];
        out.push(
            el("div")
                .class("grid-2")
                .child(chart_card(
                    "Ping-Laufzeit",
                    chart(ping),
                    Some("Lücken: keine Messung (kein Gerät verbunden)"),
                ))
                .child(chart_card(
                    "Server-Verarbeitung je Änderung",
                    chart(proc),
                    Some("Lücken: keine Änderungen"),
                ))
                .build(),
        );

        out.push(updates_card(&prep, users, spaces));

        // Datenverkehr je Minute/Stunde
        let bytes_in = prep.sums("bytesIn");
        let bytes_out = prep.sums("bytesOut");
        let mut s_in = ChartSeries::new("rein (Geräte → Server)", 1, prep.rate(&bytes_in));
        s_in.sums = Some(bytes_in);
        let mut s_out = ChartSeries::new("raus (Server → Geräte)", 2, prep.rate(&bytes_out));
        s_out.sums = Some(bytes_out);
        let mut traffic = ChartSpec::from_prepared(&prep, ChartKind::Line);
        traffic.format = FmtKind::Bytes;
        traffic.name = "Datenverkehr".to_string();
        traffic.per_unit = Some(prep.unit_name.to_string());
        traffic.series = vec![s_in, s_out];
        let traffic_title = format!("Datenverkehr je {}", prep.unit_name);
        let traffic_note = format!("Mittel je {}", prep.unit_name);
        out.push(chart_card(
            &traffic_title,
            chart(traffic),
            Some(&traffic_note),
        ));

        // Verbindungen und Arbeitsspeicher
        let mut conns_spec = ChartSpec::from_prepared(&prep, ChartKind::Step);
        conns_spec.format = FmtKind::Num;
        conns_spec.integer = true;
        conns_spec.name = "Verbindungen".to_string();
        conns_spec.series = vec![ChartSeries::new("Spitze", 1, prep.sums("conns"))];
        let mut ram_spec = ChartSpec::from_prepared(&prep, ChartKind::Line);
        ram_spec.format = FmtKind::Bytes;
        ram_spec.name = "Arbeitsspeicher".to_string();
        ram_spec.series = vec![ChartSeries::new(
            "Spitze",
            1,
            prep.sums_scaled("rssKib", 1024.0),
        )];
        out.push(
            el("div")
                .class("grid-2")
                .child(chart_card(
                    "Verbindungen",
                    chart(conns_spec),
                    Some("Höchstwert je Abschnitt"),
                ))
                .child(chart_card(
                    "Arbeitsspeicher",
                    chart(ram_spec),
                    Some("Höchstwert je Abschnitt"),
                ))
                .build(),
        );

        if prep.range_secs >= 7.0 * DAY {
            out.push(heatmap_card(&prep));
        }
    }

    // Tabellen und Listen am Ende
    let recent = s.a("recent");
    out.push(usage_cards(s, users, spaces));
    out.push(devices_card(&devices));
    out.push(recent_card(&recent, spaces));

    el("div").class("stats").children(out).build()
}
