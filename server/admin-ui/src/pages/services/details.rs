//! Aufgeklappte Details eines Eintrags: Vault-Zugriffe (hinzufügen/
//! entfernen) und Tokens (sperren/aufheben/entfernen) — JS `serviceDetails`
//! (app.js 2192-2261) mit den internen Zeilenbauern `vaultRows` und
//! `tokenRow`.

use super::ctx::{self, ServicesCtx, E2EE_NO_API};
use crate::core::dom;
use crate::core::fmt;
use crate::core::http::{api, enc, post, Method, Opts};
use crate::core::json::J;
use crate::core::region::alive;
use crate::core::task::{spawn, BoxFut};
use crate::shared::members;
use crate::state;
use crate::ui::btn::{busy_click, Btn, BtnOpts, Kind};
use crate::ui::dialog::confirm;
use crate::ui::toast::{toast, ToastKind};
use crate::ui::widgets::{name_with_id, table, time_el, TableOpts, Th, TimeOpts};
use lumivy::{el, fragment, signal, text, view, View};
use serde_json::{json, Value};
use std::cmp::Ordering;

/// JS `serviceDetails(s, spaces, reload, {who, tokens, memberships})`
/// (app.js 2192). `who`, Tokens und Zugriffe leitet diese Funktion aus
/// `service` ab (`ctx::who_of`, `ctx::tokens_of`, `ctx::memberships_of`);
/// Vault-Liste und Neuladen kommen über `ctx`.
pub fn service_details(ctx: &ServicesCtx, service: &Value) -> View {
    let who = ctx::who_of(service);
    let memberships = ctx::memberships_of(service);
    let tokens = sorted_tokens(ctx::tokens_of(service));

    let vaults_section = vaults_section(ctx, service, &who, &memberships);
    let token_section = token_section(ctx, service, &who, &tokens);

    view! {
        <div class="person-grid">
            {vaults_section}
            {token_section}
        </div>
    }
}

/// Vault-Abschnitt inkl. Hinzufügen-Zeile (app.js 2193-2228).
fn vaults_section(
    ctx: &ServicesCtx,
    service: &Value,
    who: &str,
    memberships: &[Value],
) -> View {
    let rows: Vec<View> = memberships
        .iter()
        .map(|m| vault_row(ctx, service, who, m))
        .collect();
    let body = if memberships.is_empty() {
        view! { <p class="warn-note">"Noch kein Vault-Zugriff – der Token liefert nichts."</p> }
    } else {
        // JS: table(['Vault', {text:'', class:'actions'}], …)
        let headers = vec![
            Th {
                text: "Vault".to_string(),
                ..Th::default()
            },
            Th {
                class: Some("actions".to_string()),
                sr: Some("Aktionen".to_string()),
                ..Th::default()
            },
        ];
        table(
            headers,
            rows,
            TableOpts {
                class: Some("controls".to_string()),
                cols: vec!["c-name".to_string(), "c-act".to_string()],
                ..TableOpts::default()
            },
        )
    };
    let add_row = add_row(ctx, service, who, memberships);

    view! {
        <section class="person-section" aria-label={format!("Vaults von {who}")}>
            <h3>{format!("Vaults ({})", fmt::fmt_num(memberships.len() as f64))}</h3>
            {body}
            {add_row}
        </section>
    }
}

/// Eine Vault-Zeile (`vaultRows`, app.js 2194-2207).
fn vault_row(ctx: &ServicesCtx, service: &Value, who: &str, m: &Value) -> View {
    let id = m.s("id");
    let name = if m.b("name") { m.s("name") } else { id.clone() };
    let sname = name.clone();
    let service_id = service.s("id");

    let btn = Btn::new("Entfernen");
    let rm_view = {
        let who = who.to_string();
        let sname = sname.clone();
        let ctx = ctx.clone();
        let m_id = id.clone();
        let service_id = service_id.clone();
        let aria = format!("{who} aus {sname} entfernen");
        let alive_tok = alive();
        let click_btn = btn.clone();
        let click = move || {
            let who = who.clone();
            let sname = sname.clone();
            let ctx = ctx.clone();
            let m_id = m_id.clone();
            let service_id = service_id.clone();
            let alive_tok = alive_tok.clone();
            let click_btn = click_btn.clone();
            spawn(async move {
                // JS: Confirm vor `busy`, Knopf erst während der API-Arbeit sperren.
                let msg = format!("{who} kann „{sname}“ nicht mehr lesen.");
                if !confirm("Zugriff entziehen", &msg, "Zugriff entziehen", true).await {
                    return;
                }
                if !alive_tok.get() {
                    return;
                }
                click_btn
                    .busy(
                        None,
                        async {
                            if members::remove_member(&m_id, &service_id).await.is_err() {
                                return;
                            }
                            if !alive_tok.get() {
                                return;
                            }
                            toast(&format!("{who} aus „{sname}“ entfernt"), ToastKind::Ok);
                            ctx.reload(Some(&format!("add:{service_id}"))).await;
                        },
                    )
                    .await;
            });
        };
        btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                aria_label: Some(aria),
                ..BtnOpts::default()
            },
            click,
        )
    };

    let st = if state::e2ee_of(m) != "off" {
        state::e2ee_of(m)
    } else {
        state::space_e2ee(&id)
    };
    let link = view! {
        <a class="row-link" href={format!("#/vault/{}", enc(&id))}>
            {name_with_id(&name, &id)}
        </a>
    };
    let mut cell = el("td").child(link);
    if st != "off" {
        cell = cell.child(
            view! {
                <span class="badge warn" title={E2EE_NO_API}>
                    "verschlüsselt – nicht lesbar"
                </span>
            },
        );
    }
    view! {
        <tr>
            {cell.build()}
            <td class="actions">{rm_view}</td>
        </tr>
    }
}

/// Hinzufügen-Zeile bzw. Hinweis (app.js 2208-2222).
fn add_row(
    ctx: &ServicesCtx,
    service: &Value,
    who: &str,
    memberships: &[Value],
) -> View {
    let service_id = service.s("id");
    let member_ids = ctx::member_id_set(memberships);
    let spaces = ctx.spaces_snapshot();
    let has_spaces = !spaces.is_empty();
    let rest: Vec<Value> = spaces
        .iter()
        .filter(|x| x.is_object() && !member_ids.contains(&x.s("id")))
        .cloned()
        .collect();
    let candidates: Vec<Value> = rest
        .iter()
        .filter(|x| state::e2ee_of(x) == "off")
        .cloned()
        .collect();

    if !candidates.is_empty() {
        let first_id = candidates
            .first()
            .map(|x| x.s("id"))
            .unwrap_or_default();
        let selected = signal(first_id);
        let options: Vec<View> = candidates
            .iter()
            .map(|x| {
                let id = x.s("id");
                let label = if x.b("name") { x.s("name") } else { id.clone() };
                view! { <option value={id}>{label}</option> }
            })
            .collect();
        let select = view! {
            <select
                class="select"
                aria-label="Vault"
                data-key={format!("add:{service_id}")}
                on:change={move |v: String| {
                    selected.set(v);
                }}
            >
                {options}
            </select>
        };

        let add_btn = Btn::new("Hinzufügen");
        let click = {
            let ctx = ctx.clone();
            let service_id = service_id.clone();
            let who = who.to_string();
            let spaces_for_names = spaces.clone();
            let alive_tok = alive();
            busy_click(&add_btn, None, move || {
                let ctx = ctx.clone();
                let service_id = service_id.clone();
                let who = who.clone();
                let spaces_for_names = spaces_for_names.clone();
                let alive_tok = alive_tok.clone();
                Box::pin(async move {
                    let space_id = selected.get_untracked();
                    if members::set_member(&space_id, &service_id, "read", false)
                        .await
                        .is_err()
                    {
                        return;
                    }
                    if !alive_tok.get() {
                        return;
                    }
                    let space_name = state::space_name(&space_id, Some(&spaces_for_names));
                    toast(
                        &format!("{who} kann jetzt „{space_name}“ lesen"),
                        ToastKind::Ok,
                    );
                    ctx.reload(Some(&format!("add:{service_id}"))).await;
                }) as BoxFut<()>
            })
        };
        let add_view = add_btn.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                ..BtnOpts::default()
            },
            click,
        );
        view! {
            <div class="add-row">
                <label class="lbl">"Zugriff geben:"</label>
                {select}
                {add_view}
            </div>
        }
    } else {
        let content: View = if !rest.is_empty() {
            text("Die übrigen Vaults sind verschlüsselt – für die Lese-API nicht lesbar.")
        } else if has_spaces {
            text("Liest alle Vaults.")
        } else {
            fragment(vec![
                text("Es gibt noch keinen Vault – unter "),
                view! { <a href="#/vaults">"Vaults"</a> },
                text(" anlegen."),
            ])
        };
        view! {
            <p class="dim small" data-key={format!("add:{service_id}")} tabindex="-1">
                {content}
            </p>
        }
    }
}

/// Tokens nach JS 2257: aktive zuerst, dann `created` absteigend.
fn sorted_tokens(mut tokens: Vec<Value>) -> Vec<Value> {
    tokens.sort_by(|a, b| {
        let ra = if a.b("revoked") { 1 } else { 0 };
        let rb = if b.b("revoked") { 1 } else { 0 };
        if ra != rb {
            return ra.cmp(&rb);
        }
        let cb = created_num(b);
        let ca = created_num(a);
        cb.partial_cmp(&ca).unwrap_or(Ordering::Equal)
    });
    tokens
}

/// `Number(created) || 0`.
fn created_num(t: &Value) -> f64 {
    let n = t.f("created");
    if n.is_finite() {
        n
    } else {
        0.0
    }
}

/// Erzeugt-Datum wie `dfShort.format(new Date(toMs(t.created) || Date.now()))`.
fn created_label(t: &Value) -> String {
    let raw = t.f("created");
    let ms = fmt::to_ms(raw);
    let value = if ms.is_nan() { dom::now_ms() } else { raw };
    fmt::fmt_date_short(value)
}

/// Token-Abschnitt (app.js 2254-2258).
fn token_section(ctx: &ServicesCtx, service: &Value, who: &str, tokens: &[Value]) -> View {
    let body = if tokens.is_empty() {
        view! { <p class="dim small">"Kein Token – im Menü „Token neu erzeugen“."</p> }
    } else {
        let rows: Vec<View> = tokens
            .iter()
            .map(|t| token_row(ctx, service, who, t))
            .collect();
        view! { <ul class="devices">{rows}</ul> }
    };
    view! {
        <section class="person-section" aria-label={format!("Tokens von {who}")}>
            <h3>{format!("Tokens ({})", fmt::fmt_num(tokens.len() as f64))}</h3>
            {body}
        </section>
    }
}

/// Eine Token-Zeile (`tokenRow`, app.js 2230-2253).
fn token_row(ctx: &ServicesCtx, service: &Value, who: &str, t: &Value) -> View {
    let token_id = t.s("id");
    let name = format!("Token {token_id}");
    let key = format!("dev:{token_id}");
    let revoked = t.b("revoked");
    let service_id = service.s("id");

    let status: View = if revoked {
        view! { <span class="badge">"gesperrt"</span> }
    } else if t.get("lastSeen").map(|v| v.is_null()).unwrap_or(true) {
        view! { <span class="dim">"noch nie benutzt"</span> }
    } else {
        view! {
            <span class="dim">
                "zuletzt gelesen "
                {time_el(t.f("lastSeen"), TimeOpts::default())}
            </span>
        }
    };

    // Sperren/Sperre aufheben
    let flip_label = if revoked { "Sperre aufheben" } else { "Sperren" };
    let flip = Btn::new(flip_label);
    let flip_view = {
        let flip_aria = format!("{name} {}", if revoked { "entsperren" } else { "sperren" });
        let alive_tok = alive();
        let click = busy_click(&flip, None, {
            let ctx = ctx.clone();
            let token_id = token_id.clone();
            let name = name.clone();
            let key = key.clone();
            let alive_tok = alive_tok.clone();
            move || {
                let ctx = ctx.clone();
                let token_id = token_id.clone();
                let name = name.clone();
                let key = key.clone();
                let alive_tok = alive_tok.clone();
                Box::pin(async move {
                    let endpoint = if revoked { "unrevoke" } else { "revoke" };
                    let path = format!("devices/{}/{}", enc(&token_id), endpoint);
                    if post(&path, json!({})).await.is_err() {
                        return;
                    }
                    if !alive_tok.get() {
                        return;
                    }
                    let msg = if revoked {
                        format!("{name} gilt wieder")
                    } else {
                        format!("{name} gesperrt")
                    };
                    toast(&msg, ToastKind::Ok);
                    ctx.reload(Some(&key)).await;
                }) as BoxFut<()>
            }
        });
        flip.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                aria_label: Some(flip_aria),
                attrs: vec![("data-key".to_string(), key.clone())],
                ..BtnOpts::default()
            },
            click,
        )
    };

    // Entfernen
    let del = Btn::new("Entfernen");
    let del_view = {
        let alive_tok = alive();
        let click_btn = del.clone();
        let click = {
            let ctx = ctx.clone();
            let token_id = token_id.clone();
            let name = name.clone();
            let who = who.to_string();
            let service_id = service_id.clone();
            move || {
                let ctx = ctx.clone();
                let token_id = token_id.clone();
                let name = name.clone();
                let who = who.clone();
                let service_id = service_id.clone();
                let alive_tok = alive_tok.clone();
                let click_btn = click_btn.clone();
                spawn(async move {
                    // JS: Confirm vor `busy`, Knopf erst während der API-Arbeit sperren.
                    let suffix = if revoked { "" } else { " und ist sofort ungültig" };
                    let msg = format!("{name} von {who} wird endgültig entfernt{suffix}.");
                    if !confirm("Token entfernen", &msg, "Entfernen", true).await {
                        return;
                    }
                    if !alive_tok.get() {
                        return;
                    }
                    click_btn
                        .busy(
                            None,
                            async {
                                let path = format!("devices/{}", enc(&token_id));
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
                                if !alive_tok.get() {
                                    return;
                                }
                                toast(&format!("{name} entfernt"), ToastKind::Ok);
                                ctx.reload(Some(&format!("person:{service_id}"))).await;
                            },
                        )
                        .await;
                });
            }
        };
        del.view_opts(
            Kind::Tonal,
            BtnOpts {
                small: true,
                aria_label: Some(format!("{name} entfernen")),
                ..BtnOpts::default()
            },
            click,
        )
    };

    let mut name_span = el("span")
        .class("name")
        .child(view! { <code>{token_id.clone()}</code> });
    let device = t.s("device");
    if t.b("device") && device != service.s("name") {
        name_span = name_span.child(view! { <span class="dim">{format!(" {device}")}</span> });
    }
    let main = view! {
        <div class="main">
            {name_span.build()}
            <span class="small">
                {status}
                <span class="dim">{format!(" · erzeugt {}", created_label(t))}</span>
            </span>
        </div>
    };

    let mut li = el("li").class("device");
    if revoked {
        li = li.class("revoked");
    }
    li.child(main)
        .child(view! { <div class="acts">{flip_view}{del_view}</div> })
        .build()
}
