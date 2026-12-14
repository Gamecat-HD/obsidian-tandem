//! Gerätelisten und -zeilen: JS `deviceList` (app.js 1783-1785),
//! `looseDevices` (app.js 1787-1793), `assignControls` (app.js 1795-1807)
//! und `deviceRow` (app.js 1809-1849). Wird auch von der Vault-Ansicht
//! (`deviceList`, app.js 3946) genutzt. Auftrag: P-users-devices.
use crate::core::dom;
use crate::core::events::{target_value, Ev, On};
use crate::core::fmt::{fmt_date_short, fmt_ms, to_ms};
use crate::core::http::{api, enc, Method, Opts};
use crate::core::json::J;
use crate::core::task::{spawn, BoxFut};
use crate::pages::users::ctx::{device_stale, who_of, Reload, VaultTarget};
use crate::ui::btn::{busy_click, Btn, BtnOpts, Kind};
use crate::ui::dialog::{open_dialog, DialogButton, DialogSpec};
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{badge, color_dot, time_el, TimeOpts};
use lumen::{el, fragment, signal, Signal, View};
use serde_json::{json, Value};
use std::cmp::Ordering;

/// JS `Number(x) || 0`: endliche Zahl, sonst 0.
fn num_or_zero(v: &Value, key: &str) -> f64 {
    let f = v.f(key);
    if f.is_finite() {
        f
    } else {
        0.0
    }
}

/// JS `deviceList(list, u, reload, opts)` (app.js 1783): `<ul class="devices">`
/// mit sortierten `deviceRow`-Einträgen. `targets` = `opts.targets`
/// (`Some` nur für Geräte ohne Vault).
pub fn device_list(
    list: &[Value],
    u: &Value,
    reload: Reload,
    targets: Option<Vec<VaultTarget>>,
) -> View {
    let mut sorted: Vec<&Value> = list.iter().collect();
    sorted.sort_by(|a, b| {
        let online_a = if a.b("online") { 1 } else { 0 };
        let online_b = if b.b("online") { 1 } else { 0 };
        let revoked_a = if a.b("revoked") { 1 } else { 0 };
        let revoked_b = if b.b("revoked") { 1 } else { 0 };
        online_b
            .cmp(&online_a)
            .then(revoked_a.cmp(&revoked_b))
            .then(
                num_or_zero(b, "lastSeen")
                    .partial_cmp(&num_or_zero(a, "lastSeen"))
                    .unwrap_or(Ordering::Equal),
            )
    });
    let rows: Vec<View> = sorted
        .iter()
        .map(|d| device_row(d, u, reload.clone(), targets.clone()))
        .collect();
    el("ul").class("devices").children(rows).build()
}

/// JS `looseDevices(list, u, reload, targets)` (app.js 1788): `<div
/// class="device-group">` „Noch keinem Vault zugeordnet“ mit Geräteliste.
pub fn loose_devices(
    list: &[Value],
    u: &Value,
    reload: Reload,
    targets: Vec<VaultTarget>,
) -> View {
    el("div")
        .class("device-group")
        .child(
            el("h4")
                .child("Noch keinem Vault zugeordnet")
                .build(),
        )
        .child(
            el("p")
                .class("dim")
                .class("small")
                .child("Ordnet sich beim nächsten Verbinden aus Obsidian dem geöffneten Vault zu. Bis dahin gilt der Zugang für alle Vaults der Person.")
                .build(),
        )
        .child(device_list(list, u, reload, Some(targets)))
        .build()
}

/// JS `assignControls(d, name, reload, targets)` (app.js 1796): Zuordnen-
/// Auswahl (bei mehreren Zielen) und Knopf; leer bei gesperrten Geräten
/// oder ohne Ziele.
pub fn assign_controls(
    d: &Value,
    name: &str,
    reload: Reload,
    targets: Option<Vec<VaultTarget>>,
) -> Vec<View> {
    if d.b("revoked") {
        return Vec::new();
    }
    let Some(targets) = targets else {
        return Vec::new();
    };
    if targets.is_empty() {
        return Vec::new();
    }
    let Some(first) = targets.first().cloned() else {
        return Vec::new();
    };
    let device_id = d.s("id");
    let name_owned = name.to_string();
    let has_sel = targets.len() > 1;
    let selected: Option<Signal<String>> = if has_sel {
        Some(signal(first.id.clone()))
    } else {
        None
    };

    let sel_view: Option<View> = selected.clone().map(|sel_sig| {
        let options: Vec<View> = targets
            .iter()
            .map(|t| {
                el("option")
                    .attr("value", t.id.as_str())
                    .child(t.name.clone())
                    .build()
            })
            .collect();
        el("select")
            .class("select")
            .class("sm")
            .attr("aria-label", format!("Vault für {name_owned}"))
            .on(Ev::Change, move |e| {
                sel_sig.set(target_value(e));
            })
            .children(options)
            .build()
    });

    let btn_label = if has_sel {
        "Zuordnen".to_string()
    } else {
        format!("„{}“ zuordnen", first.name)
    };
    let btn = Btn::new(&btn_label);
    let click = busy_click(&btn, None, {
        let reload_c = reload.clone();
        let targets_c = targets.clone();
        let selected_c = selected.clone();
        let name_c = name_owned.clone();
        let device_id_c = device_id.clone();
        move || {
            let reload = reload_c.clone();
            let targets = targets_c.clone();
            let selected = selected_c.clone();
            let name = name_c.clone();
            let device_id = device_id_c.clone();
            Box::pin(async move {
                let target = if let Some(sel) = &selected {
                    let want = sel.get_untracked();
                    targets.iter().find(|t| t.id == want).cloned()
                } else {
                    targets.first().cloned()
                };
                let Some(target) = target else {
                    return;
                };
                let path = format!("devices/{}/space", enc(&device_id));
                let body = json!({ "space": target.id });
                if api(
                    &path,
                    Opts {
                        method: Method::Post,
                        body: Some(body),
                        ..Opts::default()
                    },
                )
                .await
                .is_err()
                {
                    return;
                }
                toast(
                    &format!("„{name}“ gehört jetzt zu „{}“", target.name),
                    ToastKind::Ok,
                );
                reload(Some(format!("dev:{device_id}"))).await;
            }) as BoxFut<()>
        }
    });
    let btn_view = btn.view_opts(
        Kind::Tonal,
        BtnOpts {
            small: true,
            aria_label: if has_sel {
                Some(format!("{name_owned} dem gewählten Vault zuordnen"))
            } else {
                None
            },
            attrs: vec![("data-key".to_string(), format!("dev:{device_id}"))],
            ..BtnOpts::default()
        },
        click,
    );
    match sel_view {
        Some(sel) => vec![sel, btn_view],
        None => vec![btn_view],
    }
}

/// JS `deviceRow(d, u, reload, opts)` (app.js 1809): `<li class="device">`
/// mit Status, Aktionen (zuordnen, Sperre aufheben, entfernen).
pub fn device_row(
    d: &Value,
    u: &Value,
    reload: Reload,
    targets: Option<Vec<VaultTarget>>,
) -> View {
    let name_raw = d.s("device");
    let name = if name_raw.is_empty() {
        "Gerät ohne Namen".to_string()
    } else {
        name_raw
    };
    let who = who_of(u);
    let device_id = d.s("id");
    let user_id = u.s("id");
    let key = format!("dev:{device_id}");
    let revoked = d.b("revoked");
    let online = d.b("online");

    let status: View = if revoked {
        badge("gesperrt", None)
    } else if online {
        let has_rtt = d.has("rttMs");
        let text = if has_rtt {
            format!("online · {}", fmt_ms(d.f("rttMs")))
        } else {
            "online".to_string()
        };
        let mut s = el("span").class("ok-text");
        if has_rtt {
            s = s.attr("title", "Ping-Laufzeit gerade");
        }
        s.child(text).build()
    } else if !d.has("lastSeen") {
        el("span").class("dim").child("noch nie verbunden").build()
    } else {
        el("span")
            .class(if device_stale(d) { "warn-text" } else { "dim" })
            .child("zuletzt verbunden ")
            .child(time_el(
                d.f("lastSeen"),
                TimeOpts {
                    with_sec: false,
                    rel: true,
                },
            ))
            .build()
    };

    let mut actions = assign_controls(d, &name, reload.clone(), targets.clone());

    if revoked {
        let un = Btn::new("Sperre aufheben");
        let click = busy_click(&un, None, {
            let reload_c = reload.clone();
            let device_id_c = device_id.clone();
            let name_c = name.clone();
            let key_c = key.clone();
            move || {
                let reload = reload_c.clone();
                let device_id = device_id_c.clone();
                let name = name_c.clone();
                let key = key_c.clone();
                Box::pin(async move {
                    let path = format!("devices/{}/unrevoke", enc(&device_id));
                    if api(
                        &path,
                        Opts {
                            method: Method::Post,
                            ..Opts::default()
                        },
                    )
                    .await
                    .is_err()
                    {
                        return;
                    }
                    toast(
                        &format!("„{name}“ kann sich wieder verbinden"),
                        ToastKind::Ok,
                    );
                    reload(Some(key)).await;
                }) as BoxFut<()>
            }
        });
        actions.push(un.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                aria_label: Some(format!("Sperre von {name} aufheben")),
                attrs: vec![("data-key".to_string(), key.clone())],
                ..BtnOpts::default()
            },
            click,
        ));
    }

    // Entfernen: data-key nur ohne Sperre und ohne bisherige Aktionen
    // (vor dem Anhängen an `actions` berechnet, wie im JS).
    let has_data_key = !revoked && actions.is_empty();
    let del = Btn::new("Entfernen");
    let del_view = {
        let del_click = del.clone();
        let name_c = name.clone();
        let who_c = who.clone();
        let key_c = key.clone();
        let device_id_c = device_id.clone();
        let user_id_c = user_id.clone();
        let reload_c = reload.clone();
        del.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                aria_label: Some(format!("{name} entfernen")),
                attrs: if has_data_key {
                    vec![("data-key".to_string(), key.clone())]
                } else {
                    Vec::new()
                },
                ..BtnOpts::default()
            },
            move || {
                let del_b = del_click.clone();
                let name = name_c.clone();
                let who = who_c.clone();
                let key = key_c.clone();
                let device_id = device_id_c.clone();
                let user_id = user_id_c.clone();
                let reload = reload_c.clone();
                spawn(async move {
                    let msg = if revoked {
                        format!("Der gesperrte Eintrag „{name}“ von {who} wird endgültig entfernt.")
                    } else {
                        format!(
                            "„{name}“ von {who} wird endgültig entfernt{}. Für einen neuen Zugang braucht es einen Einladungscode.",
                            if online { " und sofort getrennt" } else { "" }
                        )
                    };
                    let mut body_parts: Vec<View> =
                        vec![el("p").child(msg).build()];
                    if !revoked {
                        body_parts.push(
                            el("p")
                                .class("dim")
                                .class("small")
                                .child("„Nur sperren“ trennt das Gerät ebenfalls, behält aber den Eintrag. Die Sperre lässt sich später aufheben.")
                                .build(),
                        );
                    }
                    let body = fragment(body_parts);
                    let mut buttons =
                        vec![DialogButton::new("Abbrechen", None, Kind::Tonal)];
                    if !revoked {
                        buttons.push(DialogButton::new(
                            "Nur sperren",
                            Some("revoke"),
                            Kind::Tonal,
                        ));
                    }
                    buttons.push(DialogButton::new(
                        "Entfernen",
                        Some("delete"),
                        Kind::DangerFilled,
                    ));
                    let mut spec =
                        DialogSpec::new("Gerät entfernen", body, buttons);
                    spec.cancel_value = None;
                    let Some(choice) = open_dialog(spec).await else {
                        return;
                    };
                    del_b
                        .busy(None, async move {
                            if choice == "revoke" {
                                let path =
                                    format!("devices/{}/revoke", enc(&device_id));
                                if api(
                                    &path,
                                    Opts {
                                        method: Method::Post,
                                        ..Opts::default()
                                    },
                                )
                                .await
                                .is_err()
                                {
                                    return;
                                }
                                toast(&format!("„{name}“ gesperrt"), ToastKind::Ok);
                                reload(Some(key)).await;
                            } else {
                                let path = format!("devices/{}", enc(&device_id));
                                if api(
                                    &path,
                                    Opts {
                                        method: Method::Delete,
                                        ..Opts::default()
                                    },
                                )
                                .await
                                .is_err()
                                {
                                    return;
                                }
                                toast(&format!("„{name}“ entfernt"), ToastKind::Ok);
                                reload(Some(format!("person:{user_id}"))).await;
                            }
                        })
                        .await;
                });
            },
        )
    };
    actions.push(del_view);

    let created_ms = to_ms(d.f("created"));
    let df_short = fmt_date_short(if created_ms.is_finite() && created_ms != 0.0 {
        created_ms
    } else {
        dom::now_ms()
    });

    let mut name_span = el("span")
        .class("name")
        .child(color_dot(
            None,
            Some(if online { "online" } else { "offline" }),
        ))
        .child(el("span").child(name.clone()).build());
    if online {
        name_span = name_span.child(el("span").class("sr").child(" (online)").build());
    }

    let main = el("div")
        .class("main")
        .child(name_span.build())
        .child(
            el("span")
                .class("small")
                .child(status)
                .child(
                    el("span")
                        .class("dim")
                        .attr("title", format!("Geräte-ID {device_id}"))
                        .child(format!(" · eingerichtet {df_short}"))
                        .build(),
                )
                .build(),
        )
        .build();

    el("li")
        .class(if revoked { "device revoked" } else { "device" })
        .child(main)
        .child(el("div").class("acts").children(actions).build())
        .build()
}
