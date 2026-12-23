//! HTTP + WebSocket (axum).

use crate::codec::{self, Frame};
use crate::db::{User, sha256_hex};
use crate::hub::{Hub, HubError, Out};
use axum::body::{Body, Bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

pub const MAX_FRAME: usize = 8 << 20;
pub const MAX_BLOB: usize = 100 << 20;
/// Puffer je WebSocket. Der Lesepuffer wird vor jedem Lesen ganz genullt und bleibt damit belegt –
/// die Vorgabe von 128 KiB kostete das je Verbindung.
const WS_READ_BUF: usize = 16 << 10;
const WS_WRITE_BUF: usize = 32 << 10;
/// So viele wartende Frames gehen höchstens zusammen auf die Leitung, bevor der Schreiber wieder auf
/// Schließsignal und Ping schaut.
const WRITE_BATCH: usize = 64;

#[derive(Clone)]
pub struct App {
    pub hub: Arc<Hub>,
    pub blob_dir: PathBuf,
    redeem_limit: Arc<Mutex<RateTable>>,
    pub admin: Arc<crate::admin::AdminState>,
    /// Offene Änderungs-Feeds (Lese-API) je Person/Dienst – für die Dienste-Ansicht im Admin
    pub feeds: Arc<Mutex<HashMap<String, usize>>>,
}

impl App {
    pub fn new(hub: Arc<Hub>, blob_dir: PathBuf) -> Self {
        Self { hub, blob_dir, redeem_limit: Arc::new(Mutex::new(RateTable::new(Duration::from_secs(600), RATE_TABLE_MAX))), admin: Arc::new(crate::admin::AdminState::new()), feeds: Arc::default() }
    }
}

pub fn router(app: App) -> Router {
    let admin = if crate::admin::enabled() { crate::admin::router() } else { Router::new() };
    // Nur das Obsidian-Plugin ruft diese Routen auf → Plugin-Version muss zum Server passen.
    let plugin_only = Router::new()
        .route("/api/invite", post(invite))
        .route("/api/members/{space}", get(members))
        .route("/api/e2ee/{space}", post(e2ee_setup))
        .route("/api/blob/{space}/{hash}", get(blob_get).head(blob_head).put(blob_put))
        .route("/api/history/{space}/{doc}", get(history_list))
        .route("/api/history/{space}/{doc}/{ts}", get(history_get))
        .route_layer(axum::middleware::from_fn(require_plugin_header));
    Router::new()
        .merge(admin)
        .merge(plugin_only)
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(ws_handler))
        .route("/api/redeem", post(redeem))
        .route("/api/status", get(status))
        .route("/api/files/{space}", get(crate::files_api::files))
        .route("/api/file/{space}/{doc}", get(crate::files_api::file))
        .route("/api/changes/{space}", get(crate::files_api::changes))
        .layer(DefaultBodyLimit::max(MAX_BLOB))
        // Ganz außen: jede Route (auch Admin und Fallback) sieht nur die hier ermittelte Client-IP.
        .layer(axum::middleware::from_fn(resolve_client_ip))
        .with_state(app)
}

/// Client-IP aus Verbindung und (nur von vertrauten Proxys) Header bestimmen und als internen Header
/// weitergeben. Ein vom Client mitgeschickter Wert dieses Headers wird immer entfernt.
async fn resolve_client_ip(mut req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let peer = req.extensions().get::<axum::extract::ConnectInfo<std::net::SocketAddr>>().map(|c| c.0.ip());
    let cfg = crate::proxy::config();
    crate::proxy::warn_ignored_headers(cfg, peer, req.headers());
    let ip = crate::proxy::resolve(cfg, peer, req.headers());
    let h = req.headers_mut();
    h.remove(crate::proxy::RESOLVED_HEADER);
    if let Some(v) = ip.and_then(|ip| axum::http::HeaderValue::from_str(&ip.to_string()).ok()) {
        h.insert(crate::proxy::RESOLVED_HEADER, v);
    }
    next.run(req).await
}

// ── Client-Version ───────────────────────────────────────────────────

/// Kennung des Obsidian-Plugins im HELLO bzw. im Header `X-Tandem-Client`: `tandem-plugin/<version>`.
pub const PLUGIN_CLIENT: &str = "tandem-plugin/";
pub const CLIENT_HEADER: &str = "x-tandem-client";
/// Fehlercode im ERROR-Frame, wenn die Plugin-Version nicht passt (426 ist schon „Space verschlüsselt“).
pub const ERR_VERSION: u64 = 505;

/// Der Server bedient nur das Plugin mit genau seiner eigenen Version. Andere Clients (z. B. die
/// Lernplattform) melden sich mit eigener Kennung und sind nicht an die Plugin-Version gebunden.
/// Ohne Kennung = Plugin vor 0.8.2.
pub fn check_client(client: Option<&str>) -> Result<(), String> {
    match client {
        Some(c) if !c.is_empty() && !c.starts_with(PLUGIN_CLIENT) => Ok(()),
        _ => check_plugin(client.and_then(|c| c.strip_prefix(PLUGIN_CLIENT))),
    }
}

/// `version`: Version aus `tandem-plugin/<version>`, `None` = keine Plugin-Kennung (Plugin vor 0.8.2).
pub fn check_plugin(version: Option<&str>) -> Result<(), String> {
    let server = env!("CARGO_PKG_VERSION");
    if version == Some(server) {
        return Ok(());
    }
    let plugin = version.unwrap_or("vor 0.8.2");
    Err(format!(
        "Tandem-Server {server} bedient nur Tandem-Plugin {server} (dieses Gerät: {plugin}). Plugin aktualisieren: Einstellungen → Tandem → Version."
    ))
}

/// Für die Plugin-Routen: Header `X-Tandem-Client: tandem-plugin/<version>` mit passender Version.
async fn require_plugin_header(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let version = req.headers().get(CLIENT_HEADER).and_then(|v| v.to_str().ok()).and_then(|c| c.strip_prefix(PLUGIN_CLIENT));
    match check_plugin(version) {
        Ok(()) => next.run(req).await,
        Err(msg) => (StatusCode::UPGRADE_REQUIRED, msg).into_response(),
    }
}

// ── WebSocket ────────────────────────────────────────────────────────

async fn ws_handler(ws: WebSocketUpgrade, State(app): State<App>) -> Response {
    ws.max_message_size(MAX_FRAME).max_frame_size(MAX_FRAME).read_buffer_size(WS_READ_BUF).write_buffer_size(WS_WRITE_BUF).on_upgrade(move |s| handle_socket(s, app))
}

async fn handle_socket(socket: WebSocket, app: App) {
    let (mut sink, mut stream) = socket.split();

    // 1. HELLO (innerhalb von 10 s)
    let hello = match tokio::time::timeout(Duration::from_secs(10), stream.next()).await {
        Ok(Some(Ok(Message::Binary(b)))) => b,
        _ => return,
    };
    let (user, token, bound, device, token_hash) = match codec::decode_client(&hello) {
        Ok(Frame::Hello { version: 1, token, device, client }) => {
            if let Err(msg) = check_client(client) {
                debug!(device, client, "Plugin-Version passt nicht – abgelehnt");
                let _ = sink.send(Message::Binary(codec::error(ERR_VERSION, "", &msg).into())).await;
                let _ = sink.close().await;
                return;
            }
            let u = app.hub.auth(token).ok().flatten();
            match u {
                Some((u, _)) if app.hub.read(|st| st.is_service(&u.id)).unwrap_or(false) => {
                    let _ = sink.send(Message::Binary(codec::error(403, "", "Dienste nutzen die Lese-API, nicht den WebSocket").into())).await;
                    let _ = sink.close().await;
                    return;
                }
                Some((u, bound)) => {
                    let (device, hash) = (device.chars().take(64).collect::<String>(), sha256_hex(token.as_bytes()));
                    let _ = app.hub.store.lock().unwrap_or_else(|e| e.into_inner()).rename_token(&hash, &device);
                    (u, token, bound, device, hash)
                }
                None => {
                    let _ = sink.send(Message::Binary(codec::error(401, "", "Token ungültig").into())).await;
                    let _ = sink.close().await;
                    return;
                }
            }
        }
        Ok(Frame::Hello { .. }) => {
            let _ = sink.send(Message::Binary(codec::error(400, "", "Protokollversion nicht unterstützt").into())).await;
            return;
        }
        _ => return,
    };
    let mut spaces_list = app.hub.read(|st| st.spaces_of(&user.id)).unwrap_or_default();
    // Ein Gerät gehört zu einem Vault: Gebunden sieht es nur diesen, sonst bindet es sich beim ersten Zugriff (unten).
    let mut unbound = bound.is_none();
    if let Some(b) = &bound {
        spaces_list.retain(|s| &s.id == b);
    }
    let spaces: HashMap<String, String> = spaces_list.iter().map(|s| (s.id.clone(), s.role.clone())).collect();
    let welcome = serde_json::json!({ "user": &user, "spaces": &spaces_list }).to_string();
    if sink.send(Message::Binary(codec::welcome(&welcome).into())).await.is_err() {
        return;
    }

    let (tx, mut rx) = mpsc::channel::<Out>(2048);
    let close = Arc::new(crate::hub::Closer::default());
    let stats = Arc::new(crate::metrics::ConnStats::default());
    stats.connected_at.store(crate::db::now() as u64, Relaxed);
    let id = app.hub.register(tx, close.clone(), user.clone(), device.clone(), token_hash, spaces, stats.clone());
    app.hub.recheck(id, token, &spaces_list);
    // Zeitpunkt des letzten Pings (µs seit `epoch`) → Laufzeit beim Pong
    let epoch = Instant::now();
    let ping_at = Arc::new(AtomicU64::new(0));
    info!(user = user.id, device, conn = id, "verbunden");

    // 2. Schreiber: Frames + WS-Pings (hält Proxys wie Cloudflare wach; die Pong-Laufzeit ist die Latenz des Geräts)
    let mut writer = {
        let (stats, ping_at, hub, close) = (stats.clone(), ping_at.clone(), app.hub.clone(), close.clone());
        tokio::spawn(async move {
            let mut ping = tokio::time::interval(Duration::from_secs(30));
            ping.reset_after(Duration::from_secs(2)); // erste Messung kurz nach dem Verbinden
            loop {
                tokio::select! {
                    biased; // Schließen vor dem Abarbeiten der restlichen Frames
                    _ = close.writer.notified() => { let _ = sink.close().await; break }
                    out = rx.recv() => match out {
                        // Alles, was schon wartet, zusammen schreiben: ein Systemaufruf statt einer je Frame.
                        Some(first) => {
                            let mut next = Some(first);
                            let mut n = 0;
                            let mut ok = true;
                            while let Some(Out::Frame(f)) = next.take() {
                                stats.bytes_out.fetch_add(f.len() as u64, Relaxed);
                                hub.metrics.frame_out(f.len());
                                if sink.feed(Message::Binary(f)).await.is_err() { ok = false; break }
                                n += 1;
                                if n < WRITE_BATCH { next = rx.try_recv().ok() }
                            }
                            if !ok || sink.flush().await.is_err() { break }
                        }
                        None => { let _ = sink.close().await; break }
                    },
                    _ = ping.tick() => {
                        ping_at.store(epoch.elapsed().as_micros() as u64, Relaxed);
                        if sink.send(Message::Ping(Bytes::new())).await.is_err() { break }
                    }
                }
            }
        })
    };

    // 3. Leser
    loop {
        let msg = tokio::select! {
            biased; // Getrennt: auch schon empfangene Frames nicht mehr annehmen
            _ = close.reader.notified() => break,
            m = tokio::time::timeout(Duration::from_secs(90), stream.next()) => match m {
                Ok(Some(Ok(m))) => m,
                _ => break,
            },
        };
        let data = match msg {
            Message::Binary(b) => b,
            Message::Close(_) => break,
            Message::Pong(_) => {
                let sent = ping_at.swap(0, Relaxed);
                if sent > 0 {
                    stats.rtt_us.store((epoch.elapsed().as_micros() as u64).saturating_sub(sent).max(1), Relaxed);
                }
                continue;
            }
            _ => continue,
        };
        stats.bytes_in.fetch_add(data.len() as u64, Relaxed);
        app.hub.metrics.frame_in(data.len());
        let frame = codec::decode_client(&data);
        if unbound
            && let Some(space) = frame.as_ref().ok().and_then(frame_space)
        {
            match app.hub.bind_conn(id, space) {
                Ok(done) => unbound = !done,
                Err(e) => warn!(conn = id, "Gerät nicht an den Vault gebunden: {e:?}"),
            }
        }
        let res = match frame {
            Ok(Frame::Sync { doc, sub, data }) => app.hub.on_sync(id, doc, sub, data).map_err(|e| (doc.to_string(), e)),
            Ok(Frame::Awareness { doc, data }) => app.hub.on_awareness(id, doc, data).map_err(|e| (doc.to_string(), e)),
            Ok(Frame::Unsub { doc }) => {
                app.hub.on_unsub(id, doc);
                Ok(())
            }
            Ok(Frame::Catchup { space, since }) => app.hub.on_catchup(id, space, since).map_err(|e| (space.to_string(), e)),
            Ok(Frame::Ping) => {
                app.hub.send_to(id, codec::pong());
                Ok(())
            }
            Ok(Frame::ESub { doc, since }) => app.hub.on_esub(id, doc, since).map_err(|e| (doc.to_string(), e)),
            Ok(Frame::EUpd { doc, data }) => app.hub.on_eupd(id, doc, data).map_err(|e| (doc.to_string(), e)),
            Ok(Frame::ECompact { doc, upto, data }) => app.hub.on_ecompact(id, doc, upto, data).map_err(|e| (doc.to_string(), e)),
            Ok(Frame::Hello { .. }) => Ok(()),
            Err(_) => Err((String::new(), HubError::BadRequest("Frame ungültig"))),
        };
        if let Err((doc, e)) = res {
            let (code, msg) = match e {
                HubError::Forbidden => (403, "kein Zugriff".to_string()),
                HubError::E2ee => (426, "Space ist Ende-zu-Ende-verschlüsselt – Tandem-Plugin aktualisieren (ab 0.5)".to_string()),
                HubError::BadRequest(m) => (400, m.to_string()),
                HubError::Internal(m) => {
                    warn!(conn = id, doc, "interner Fehler: {m}");
                    (500, "interner Fehler".to_string())
                }
            };
            debug!(conn = id, doc, code, msg, "Fehler an Client");
            app.hub.send_to(id, codec::error(code, &doc, &msg));
        }
    }
    app.hub.unregister(id);
    if close.is_closed() {
        // Vom Server getrennt: Close-Frame noch hinausgehen lassen und auf die Antwort warten, damit der Client ein
        // ordentliches Ende sieht. Was er bis dahin schickt, wird verworfen; wer nicht antwortet, fliegt raus.
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            let _ = (&mut writer).await;
            while let Some(Ok(_)) = stream.next().await {}
        })
        .await;
    }
    writer.abort();
    info!(user = user.id, conn = id, "getrennt");
}

/// Der Space, den ein Frame anspricht (für die Bindung eines neuen Geräts).
fn frame_space<'a>(f: &Frame<'a>) -> Option<&'a str> {
    match f {
        Frame::Sync { doc, .. } | Frame::Awareness { doc, .. } | Frame::ESub { doc, .. } | Frame::EUpd { doc, .. } | Frame::ECompact { doc, .. } => codec::split_doc(doc).map(|(s, _)| s),
        Frame::Catchup { space, .. } => Some(space),
        _ => None,
    }
}

// ── HTTP ─────────────────────────────────────────────────────────────

fn bearer(h: &HeaderMap) -> Option<&str> {
    h.get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")
}

fn auth(app: &App, h: &HeaderMap) -> Result<(User, Option<String>), StatusCode> {
    let t = bearer(h).ok_or(StatusCode::UNAUTHORIZED)?;
    app.hub.auth(t).ok().flatten().ok_or(StatusCode::UNAUTHORIZED)
}

pub(crate) fn require_role(app: &App, h: &HeaderMap, space: &str, write: bool) -> Result<User, StatusCode> {
    let (u, bound) = auth(app, h)?;
    if bound.is_some_and(|b| b != space) {
        return Err(StatusCode::FORBIDDEN);
    }
    let role = app.hub.read(|st| st.role(space, &u.id)).ok().flatten().ok_or(StatusCode::FORBIDDEN)?;
    if write && role == "read" {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(u)
}

/// Client-IP (von `resolve_client_ip` ermittelt, siehe `proxy.rs`). Immer eine gültige IP-Adresse
/// oder „unbekannt“ – nie roher Header-Text des Clients.
pub fn client_ip(h: &HeaderMap) -> String {
    h.get(crate::proxy::RESOLVED_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<std::net::IpAddr>().ok())
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "unbekannt".into())
}

/// Höchstzahl der Einträge in Zähler-Tabellen (Fehlversuche je IP o. ä.) – gegen Speicherwachstum.
pub const RATE_TABLE_MAX: usize = 10_000;

/// Zähler je Schlüssel in einem Zeitfenster (ab dem ersten Ereignis). Abgelaufene Einträge fallen weg;
/// ist die Tabelle voll, verdrängt ein neuer Schlüssel den ältesten Eintrag.
pub struct RateTable {
    map: HashMap<String, (u32, Instant)>,
    window: Duration,
    max: usize,
}

impl RateTable {
    pub fn new(window: Duration, max: usize) -> Self {
        Self { map: HashMap::new(), window, max: max.max(1) }
    }

    fn prune(&mut self, now: Instant) {
        let w = self.window;
        self.map.retain(|_, (_, t)| now.duration_since(*t) < w);
    }

    /// Ereignisse für `key` im laufenden Fenster.
    pub fn count(&mut self, key: &str) -> u32 {
        self.prune(Instant::now());
        self.map.get(key).map_or(0, |e| e.0)
    }

    /// Ereignis zählen; liefert den neuen Stand.
    pub fn hit(&mut self, key: &str) -> u32 {
        let now = Instant::now();
        self.prune(now);
        if !self.map.contains_key(key)
            && self.map.len() >= self.max
            && let Some(oldest) = self.map.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| k.clone())
        {
            self.map.remove(&oldest);
        }
        let e = self.map.entry(key.to_string()).or_insert((0, now));
        e.0 = e.0.saturating_add(1);
        e.0
    }

    pub fn reset(&mut self, key: &str) {
        self.map.remove(key);
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.map.len()
    }
}

#[derive(Deserialize)]
struct RedeemReq {
    code: String,
    device: String,
}

async fn redeem(State(app): State<App>, h: HeaderMap, Json(req): Json<RedeemReq>) -> Response {
    {
        // Höchstens 10 Versuche pro IP und 10 Minuten.
        let mut lim = app.redeem_limit.lock().unwrap_or_else(|e| e.into_inner());
        if lim.hit(&client_ip(&h)) > 10 {
            return (StatusCode::TOO_MANY_REQUESTS, "Zu viele Versuche").into_response();
        }
    }
    let st = app.hub.store.lock().unwrap_or_else(|e| e.into_inner());
    match st.redeem(&req.code, &req.device) {
        Ok((token, user, space)) => {
            let mut spaces = st.spaces_of(&user.id).unwrap_or_default();
            if let Some(b) = &space {
                spaces.retain(|s| &s.id == b);
            }
            info!(user = user.id, device = req.device, "Einladung eingelöst");
            Json(serde_json::json!({ "token": token, "user": user, "spaces": spaces, "space": space })).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct InviteReq {
    space: String,
    /// Kennung der Person (a-z, 0-9, _ und -). Gibt es sie noch nicht, wird sie angelegt.
    user: String,
    name: Option<String>,
    /// owner | write | read – ohne Angabe: bestehende Rolle behalten bzw. write für Neue
    role: Option<String>,
    hours: Option<i64>,
}

/// Einladungscode erzeugen – nur für Besitzer des Space (aus Obsidian heraus, ohne Konsole).
async fn invite(State(app): State<App>, h: HeaderMap, Json(req): Json<InviteReq>) -> Response {
    let me = match require_role(&app, &h, &req.space, true) {
        Ok(u) => u,
        Err(c) => return c.into_response(),
    };
    let st = app.hub.store.lock().unwrap_or_else(|e| e.into_inner());
    if st.role(&req.space, &me.id).ok().flatten().as_deref() != Some("owner") {
        return (StatusCode::FORBIDDEN, "Nur Besitzer des Space können einladen").into_response();
    }
    let user = req.user.trim().to_lowercase();
    if !codec::valid_id(&user) {
        return (StatusCode::BAD_REQUEST, "Kennung: nur a-z, 0-9, _ und - (max. 64 Zeichen)").into_response();
    }
    let hours = req.hours.unwrap_or(72).clamp(1, 24 * 30);
    let res = (|| -> anyhow::Result<(String, String)> {
        if st.user(&user)?.is_none() {
            let name = req.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&user);
            st.add_user(&user, name, None)?;
        }
        let current = st.role(&req.space, &user)?;
        let role = match (&req.role, &current) {
            (Some(r), _) => r.clone(),
            (None, Some(c)) => c.clone(),
            (None, None) => "write".to_string(),
        };
        st.set_member(&req.space, &user, &role)?;
        Ok((st.create_invite(&user, hours, Some(&req.space))?, role))
    })();
    match res {
        Ok((code, role)) => {
            info!(by = me.id, user, role, "Einladung erzeugt");
            Json(serde_json::json!({ "code": code, "user": user, "role": role, "hours": hours })).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

/// Öffentliche Schlüsselparameter eines verschlüsselten Space prüfen. Die Passphrase selbst und der
/// Schlüssel verlassen nie das Gerät; `check` ist ein mit dem Schlüssel verschlüsselter Prüfwert.
pub fn valid_e2ee_params(v: &serde_json::Value) -> Option<String> {
    let o = v.as_object()?;
    let b64 = |k: &str, max: usize| o.get(k)?.as_str().filter(|s| !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))).map(str::to_string);
    if o.get("v")?.as_u64()? != 1 || o.get("kdf")?.as_str()? != "pbkdf2-sha256" {
        return None;
    }
    let iter = o.get("iter")?.as_u64().filter(|i| (100_000..=10_000_000).contains(i))?;
    let (salt, check) = (b64("salt", 64)?, b64("check", 256)?);
    Some(serde_json::json!({ "v": 1, "kdf": "pbkdf2-sha256", "iter": iter, "salt": salt, "check": check }).to_string())
}

/// Ende-zu-Ende-Verschlüsselung für einen Space festlegen (nur Besitzer, nur solange der Space leer ist
/// oder auf die Passphrase wartet). Danach verbinden sich alle Geräte neu und bekommen die Parameter.
async fn e2ee_setup(State(app): State<App>, h: HeaderMap, Path(space): Path<String>, Json(params): Json<serde_json::Value>) -> Response {
    let me = match require_role(&app, &h, &space, true) {
        Ok(u) => u,
        Err(c) => return c.into_response(),
    };
    let Some(params) = valid_e2ee_params(&params) else {
        return (StatusCode::BAD_REQUEST, "Schlüsselparameter ungültig").into_response();
    };
    {
        let st = app.hub.store.lock().unwrap_or_else(|e| e.into_inner());
        if st.role(&space, &me.id).ok().flatten().as_deref() != Some("owner") {
            return (StatusCode::FORBIDDEN, "Nur Besitzer des Space können die Verschlüsselung einrichten").into_response();
        }
        if let Err(e) = st.set_space_e2ee(&space, Some(&params)) {
            return (StatusCode::CONFLICT, e.to_string()).into_response();
        }
        st.audit(&me.id, &client_ip(&h), "space.e2ee", &space);
    }
    app.hub.drop_space(&space);
    let n = app.hub.kick_where(|k| k.has_space(&space));
    info!(by = me.id, space, kicked = n, "Ende-zu-Ende-Verschlüsselung eingerichtet");
    StatusCode::NO_CONTENT.into_response()
}

async fn members(State(app): State<App>, h: HeaderMap, Path(space): Path<String>) -> Response {
    if let Err(c) = require_role(&app, &h, &space, false) {
        return c.into_response();
    }
    match app.hub.read(|st| st.members(&space)) {
        Ok(m) => Json(m).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn status(State(app): State<App>, h: HeaderMap) -> Response {
    if let Err(c) = auth(&app, &h) {
        return c.into_response();
    }
    let stats = crate::hub::heavy(|| app.hub.read(|st| st.stats())).unwrap_or_default();
    Json(serde_json::json!({ "live": app.hub.status(), "store": stats, "rss_kib": rss_kib() })).into_response()
}

pub fn rss_kib() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    s.lines().find(|l| l.starts_with("VmRSS:"))?.split_whitespace().nth(1)?.parse().ok()
}

fn valid_hash(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn blob_path(app: &App, space: &str, hash: &str) -> PathBuf {
    app.blob_dir.join(space).join(&hash[..2]).join(hash)
}

async fn blob_head(State(app): State<App>, h: HeaderMap, Path((space, hash)): Path<(String, String)>) -> StatusCode {
    if let Err(c) = require_role(&app, &h, &space, false) {
        return c;
    }
    if !valid_hash(&hash) || !codec::valid_id(&space) {
        return StatusCode::BAD_REQUEST;
    }
    if blob_path(&app, &space, &hash).exists() { StatusCode::OK } else { StatusCode::NOT_FOUND }
}

async fn blob_get(State(app): State<App>, h: HeaderMap, Path((space, hash)): Path<(String, String)>) -> Response {
    if let Err(c) = require_role(&app, &h, &space, false) {
        return c.into_response();
    }
    if !valid_hash(&hash) || !codec::valid_id(&space) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match open_blob(&app, &space, &hash).await {
        Some((len, body)) => (
            [
                (header::CONTENT_TYPE, "application/octet-stream".to_string()),
                (header::CACHE_CONTROL, "private, max-age=31536000, immutable".to_string()),
                (header::CONTENT_LENGTH, len.to_string()),
            ],
            body,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Anhang zum Streamen öffnen: (Größe, Body). Der Inhalt wird stückweise gelesen, nie ganz in den RAM.
pub async fn open_blob(app: &App, space: &str, hash: &str) -> Option<(u64, Body)> {
    if !valid_hash(hash) || !codec::valid_id(space) {
        return None;
    }
    let file = tokio::fs::File::open(blob_path(app, space, hash)).await.ok()?;
    let len = file.metadata().await.ok()?.len();
    app.hub.metrics.blob_down(len);
    Some((len, file_body(file)))
}

fn file_body(file: tokio::fs::File) -> Body {
    use tokio::io::AsyncReadExt;
    let stream = futures_util::stream::unfold(file, |mut f| async move {
        let mut buf = vec![0u8; 64 << 10];
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<_, std::io::Error>(Bytes::from(buf)), f))
            }
            Err(e) => Some((Err(e), f)),
        }
    });
    Body::from_stream(stream)
}

async fn blob_put(State(app): State<App>, h: HeaderMap, Path((space, hash)): Path<(String, String)>, body: Body) -> Response {
    if let Err(c) = require_role(&app, &h, &space, true) {
        return c.into_response();
    }
    if !valid_hash(&hash) || !codec::valid_id(&space) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match receive_blob(&app, &space, Some(&hash), body).await {
        Ok(_) => StatusCode::CREATED.into_response(),
        Err((code, msg)) => (code, msg).into_response(),
    }
}

/// Anhang streamend annehmen: Stück für Stück in eine Temp-Datei schreiben und dabei hashen, dann atomar
/// unter dem Hash ablegen und in der Datenbank vermerken. Der RAM-Bedarf ist unabhängig von der Dateigröße
/// (vorher lag der ganze Upload – kurzzeitig doppelt – im Speicher; große PDFs sprengten so das 128-MiB-Limit).
/// `expected`: vom Client angegebener Hash, muss passen. Liefert (Hash, Größe).
pub async fn receive_blob(app: &App, space: &str, expected: Option<&str>, body: Body) -> Result<(String, u64), (StatusCode, &'static str)> {
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncWriteExt;
    if !codec::valid_id(space) || expected.is_some_and(|h| !valid_hash(h)) {
        return Err((StatusCode::BAD_REQUEST, "Space oder Hash ungültig"));
    }
    let dir = app.blob_dir.join(space);
    let internal = |e: std::io::Error| {
        warn!(space, "Blob speichern: {e}");
        (StatusCode::INTERNAL_SERVER_ERROR, "Speichern fehlgeschlagen")
    };
    tokio::fs::create_dir_all(&dir).await.map_err(internal)?;
    // Eindeutiger Temp-Name: gleiche Inhalte können gleichzeitig hochgeladen werden (zwei Dateien, ein Hash).
    let tmp = dir.join(format!(".upload.{}.tmp", crate::db::random_token(8)));
    let res: Result<(String, u64), (StatusCode, &'static str)> = async {
        let file = tokio::fs::File::create(&tmp).await.map_err(internal)?;
        let mut out = tokio::io::BufWriter::with_capacity(256 << 10, file);
        let mut hasher = Sha256::new();
        let mut size: u64 = 0;
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| (StatusCode::BAD_REQUEST, "Upload abgebrochen"))?;
            size += chunk.len() as u64;
            if size > MAX_BLOB as u64 {
                return Err((StatusCode::PAYLOAD_TOO_LARGE, "Anhang zu groß"));
            }
            hasher.update(&chunk);
            out.write_all(&chunk).await.map_err(internal)?;
        }
        out.flush().await.map_err(internal)?;
        out.into_inner().sync_all().await.map_err(internal)?;
        Ok((hex::encode(hasher.finalize()), size))
    }
    .await;
    let (hash, size) = match res {
        Ok(v) => v,
        Err(e) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(e);
        }
    };
    if expected.is_some_and(|h| h != hash) {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err((StatusCode::BAD_REQUEST, "Hash stimmt nicht"));
    }
    let path = blob_path(app, space, &hash);
    if path.exists() {
        let _ = tokio::fs::remove_file(&tmp).await;
    } else {
        let res = async {
            tokio::fs::create_dir_all(path.parent().unwrap()).await?;
            tokio::fs::rename(&tmp, &path).await
        }
        .await;
        if let Err(e) = res {
            let _ = tokio::fs::remove_file(&tmp).await;
            // Ein paralleler Upload desselben Inhalts war schneller → kein Fehler.
            if !path.exists() {
                return Err(internal(e));
            }
        }
    }
    let _ = app.hub.store.lock().unwrap_or_else(|e| e.into_inner()).add_blob(space, &hash, size as i64);
    app.hub.metrics.blob_up(size);
    Ok((hash, size))
}

async fn history_list(State(app): State<App>, h: HeaderMap, Path((space, doc)): Path<(String, String)>) -> Response {
    if let Err(c) = require_role(&app, &h, &space, false) {
        return c.into_response();
    }
    let name = format!("{space}/{doc}");
    if codec::split_doc(&name).is_none() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let list = app.hub.read(|st| st.snapshots(&name)).unwrap_or_default();
    Json(list.into_iter().map(|(ts, size)| serde_json::json!({ "ts": ts, "size": size })).collect::<Vec<_>>()).into_response()
}

async fn history_get(State(app): State<App>, h: HeaderMap, Path((space, doc, ts)): Path<(String, String, i64)>) -> Response {
    if let Err(c) = require_role(&app, &h, &space, false) {
        return c.into_response();
    }
    let name = format!("{space}/{doc}");
    if codec::split_doc(&name).is_none() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match app.hub.read(|st| st.snapshot(&name, ts)) {
        Ok(Some(d)) => ([(header::CONTENT_TYPE, "application/octet-stream")], d).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod client_version_tests {
    use super::*;
    const V: &str = env!("CARGO_PKG_VERSION");

    #[test]
    fn nur_passendes_plugin() {
        assert!(check_client(Some(&format!("tandem-plugin/{V}"))).is_ok());
        assert!(check_client(Some("tandem-plugin/0.0.1")).unwrap_err().contains("0.0.1"));
        assert!(check_client(None).unwrap_err().contains("vor 0.8.2"));
        assert!(check_client(Some("")).is_err());
        assert!(check_client(Some("tandem-plugin/")).is_err());
    }

    #[test]
    fn andere_clients_frei() {
        assert!(check_client(Some("lernplattform")).is_ok());
    }

    #[test]
    fn rate_table_begrenzt() {
        let mut t = RateTable::new(Duration::from_secs(60), 3);
        assert_eq!(t.hit("a"), 1);
        assert_eq!(t.hit("a"), 2);
        t.hit("b");
        t.hit("c");
        assert_eq!(t.len(), 3);
        // voll: neuer Schlüssel verdrängt den ältesten („a“)
        t.hit("d");
        assert_eq!(t.len(), 3);
        assert_eq!(t.count("a"), 0);
        assert_eq!(t.count("d"), 1);
        t.reset("d");
        assert_eq!(t.count("d"), 0);
        // abgelaufene Einträge fallen weg
        let mut t = RateTable::new(Duration::from_millis(1), 10);
        t.hit("x");
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(t.count("x"), 0);
        assert_eq!(t.len(), 0);
    }

    #[test]
    fn client_ip_nur_gueltige_adressen() {
        let mut h = HeaderMap::new();
        assert_eq!(client_ip(&h), "unbekannt");
        h.insert(crate::proxy::RESOLVED_HEADER, "x".repeat(500).parse().unwrap());
        assert_eq!(client_ip(&h), "unbekannt");
        h.insert(crate::proxy::RESOLVED_HEADER, "::ffff:1.2.3.4".parse().unwrap());
        assert_eq!(client_ip(&h), "::ffff:1.2.3.4");
        h.insert(crate::proxy::RESOLVED_HEADER, "203.0.113.5".parse().unwrap());
        assert_eq!(client_ip(&h), "203.0.113.5");
    }

    /// Ein vom Client mitgeschickter interner Header und Proxy-Header ändern ohne Konfiguration nichts.
    #[tokio::test]
    async fn middleware_ersetzt_internen_header() {
        use axum::extract::ConnectInfo;
        let app = Router::new()
            .route("/ip", get(|h: HeaderMap| async move { client_ip(&h) }))
            .layer(axum::middleware::from_fn(resolve_client_ip));
        let call = |peer: Option<&str>| {
            let mut req = axum::http::Request::builder()
                .uri("/ip")
                .header(crate::proxy::RESOLVED_HEADER, "203.0.113.1")
                .header("cf-connecting-ip", "203.0.113.2")
                .header("x-forwarded-for", "203.0.113.3")
                .body(Body::empty())
                .unwrap();
            if let Some(p) = peer {
                req.extensions_mut().insert(ConnectInfo(p.parse::<std::net::SocketAddr>().unwrap()));
            }
            let app = app.clone();
            async move {
                use tower::ServiceExt;
                let res = app.oneshot(req).await.unwrap();
                String::from_utf8(axum::body::to_bytes(res.into_body(), 1024).await.unwrap().to_vec()).unwrap()
            }
        };
        // Ohne TANDEM_TRUSTED_PROXIES (in Tests nicht gesetzt): Verbindungsadresse
        assert_eq!(call(Some("198.51.100.9:4444")).await, "198.51.100.9");
        assert_eq!(call(None).await, "unbekannt");
    }

    #[test]
    fn http_nur_plugin() {
        assert!(check_plugin(Some(V)).is_ok());
        assert!(check_plugin(None).is_err());
        assert!(check_plugin(Some("0.0.1")).is_err());
    }
}

/// Trennen mit echten WebSockets.
#[cfg(test)]
mod kick_tests {
    use super::*;
    use crate::db::Store;
    use tokio_tungstenite::tungstenite::Message as Msg;
    use yrs::{Doc, Text, Transact, WriteTxn};

    type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

    struct Srv {
        hub: Arc<Hub>,
        url: String,
        token: String,
    }

    async fn server() -> Srv {
        let st = Store::open(std::path::Path::new(":memory:")).unwrap();
        st.add_user("a", "A", None).unwrap();
        st.add_space("sp", "Sp").unwrap();
        st.set_member("sp", "a", "write").unwrap();
        let token = st.issue_token("a", "d").unwrap();
        let hub = Hub::new(st, Default::default());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/ws", l.local_addr().unwrap());
        let app = router(App::new(hub.clone(), std::env::temp_dir()));
        tokio::spawn(async move { axum::serve(l, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await });
        Srv { hub, url, token }
    }

    fn var(out: &mut Vec<u8>, b: &[u8]) {
        assert!(b.len() < 128 * 128);
        if b.len() >= 128 {
            out.push(b.len() as u8 | 128);
            out.push((b.len() >> 7) as u8);
        } else {
            out.push(b.len() as u8);
        }
        out.extend_from_slice(b);
    }

    /// Verbinden und anmelden; liefert die Verbindung und die Antwort (WELCOME oder Fehler).
    async fn connect(s: &Srv) -> (Ws, u64) {
        let (mut ws, _) = tokio_tungstenite::connect_async(&s.url).await.unwrap();
        let mut hello = vec![0, 1];
        for f in [s.token.as_str(), "d", "test"] {
            var(&mut hello, f.as_bytes());
        }
        ws.send(Msg::Binary(hello.into())).await.unwrap();
        let Msg::Binary(b) = ws.next().await.unwrap().unwrap() else { panic!() };
        (ws, codec::Reader::new(&b).var_uint().unwrap())
    }

    fn update() -> Vec<u8> {
        let d = Doc::new();
        let mut t = d.transact_mut();
        t.get_or_insert_text("content").insert(&mut t, 0, "x");
        t.encode_update_v1()
    }

    fn rows(s: &Srv) -> i64 {
        s.hub.read(|st| st.update_count("sp/x")).unwrap()
    }

    async fn until(what: &str, mut f: impl FnMut() -> bool) {
        for _ in 0..1000 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("Zeit abgelaufen: {what}");
    }

    async fn send_update(ws: &mut Ws) -> bool {
        ws.send(Msg::Binary(codec::sync("sp/x", codec::UPDATE, &update()).into())).await.is_ok()
    }

    /// Sperren wirkt sofort – auch bei einem Client, der das Schließen ignoriert und einfach weiterschreibt.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn revoked_device_cannot_write() {
        let s = server().await;
        let (mut ws, welcome) = connect(&s).await;
        assert_eq!(welcome, codec::WELCOME);
        assert!(send_update(&mut ws).await);
        until("erstes Update", || rows(&s) == 1).await;
        let hash = sha256_hex(s.token.as_bytes());
        s.hub.store.lock().unwrap().revoke(&hash).unwrap();
        assert_eq!(s.hub.kick_where(|k| k.token == hash), 1);
        for _ in 0..20 {
            send_update(&mut ws).await; // liest nie, beantwortet das Schließen also nicht
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(rows(&s), 1, "nach der Sperre noch geschrieben");
        until("Verbindung abgemeldet", || s.hub.status()["connections"] == 0).await;
        assert_ne!(connect(&s).await.1, codec::WELCOME, "neu anmelden geht nicht mehr");
    }

    /// Nach einer Rechteänderung schließt der Server sauber (Close-Frame), und das Gerät kommt mit den neuen Rechten wieder.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn kicked_device_reconnects() {
        let s = server().await;
        let (mut ws, _) = connect(&s).await;
        assert!(send_update(&mut ws).await);
        until("erstes Update", || rows(&s) == 1).await;
        s.hub.kick_where(|_| true);
        let mut closed = false;
        while let Some(Ok(m)) = ws.next().await {
            closed |= matches!(m, Msg::Close(_));
        }
        assert!(closed, "ohne Close-Frame getrennt");
        let (mut ws, welcome) = connect(&s).await;
        assert_eq!(welcome, codec::WELCOME);
        assert!(send_update(&mut ws).await);
        until("Update nach dem Neuverbinden", || rows(&s) == 2).await;
    }

    /// Gesperrt zwischen Token-Prüfung und Eintrag in die Verbindungsliste: `kick_where` sah die Verbindung noch nicht.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn revoked_while_connecting() {
        // Eigene Laufzeit: Die angehaltene Anmeldung blockiert dort einen Worker samt Netzwerk.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let s = rt.spawn(server()).await.unwrap();
        // Hält die Anmeldung genau zwischen WELCOME und Eintrag an.
        let hold = s.hub.hold_conns();
        let (mut ws, welcome) = connect(&s).await;
        assert_eq!(welcome, codec::WELCOME);
        s.hub.store.lock().unwrap().revoke(&sha256_hex(s.token.as_bytes())).unwrap();
        // `kick_where` fände hier niemanden.
        drop(hold);
        send_update(&mut ws).await;
        let end = tokio::time::timeout(Duration::from_secs(3), async { while let Some(Ok(_)) = ws.next().await {} });
        assert!(end.await.is_ok(), "nicht getrennt");
        assert_eq!(rows(&s), 0, "gesperrt und trotzdem geschrieben");
        rt.shutdown_background();
    }
}
