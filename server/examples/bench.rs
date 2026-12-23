//! Lastprogramm für den Server: startet fertige Binärdateien und misst sie von außen (WebSocket/HTTP),
//! abwechselnd A/B/B/A, damit Störungen der Maschine beide Seiten treffen. Ausgabe: Median [min–max].
//!
//!   cargo build --release && cargo build --release --example bench
//!   taskset -c 4-7,12-15 target/release/examples/bench --a ALT --b NEU [--runs 5] [--pin 0-3] [szenario …]
//!
//! Der Server läuft auf den Kernen `--pin` (Vorgabe 0-3, wie ein VPS mit 4 vCPU), Daten liegen in
//! `TANDEM_BENCH_DIR` (Vorgabe `target/bench-data`, also auf einer echten Platte statt tmpfs).

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use yrs::{Any, Doc, Map, ReadTxn, StateVector, Text, Transact, WriteTxn};

type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Metrics = Vec<(String, f64)>;

// ── Frames ───────────────────────────────────────────────────────────

fn vu(b: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        b.push(n as u8 | 0x80);
        n >>= 7;
    }
    b.push(n as u8);
}
fn vb(b: &mut Vec<u8>, d: &[u8]) {
    vu(b, d.len() as u64);
    b.extend_from_slice(d);
}
fn rd(b: &[u8], p: &mut usize) -> u64 {
    let (mut n, mut s) = (0, 0);
    loop {
        let x = b[*p];
        *p += 1;
        n |= ((x & 0x7f) as u64) << s;
        if x < 0x80 {
            return n;
        }
        s += 7;
    }
}
fn rb<'a>(b: &'a [u8], p: &mut usize) -> &'a [u8] {
    let n = rd(b, p) as usize;
    let r = &b[*p..*p + n];
    *p += n;
    r
}
fn sync(doc: &str, sub: u64, data: &[u8]) -> Vec<u8> {
    let mut b = vec![2];
    vb(&mut b, doc.as_bytes());
    vu(&mut b, sub);
    vb(&mut b, data);
    b
}
fn step1(doc: &str) -> Vec<u8> {
    sync(doc, 0, &[0])
}
fn plain(ty: u8, doc: &str, data: &[u8]) -> Vec<u8> {
    let mut b = vec![ty];
    vb(&mut b, doc.as_bytes());
    vb(&mut b, data);
    b
}
fn unsub(doc: &str) -> Vec<u8> {
    let mut b = vec![4];
    vb(&mut b, doc.as_bytes());
    b
}
fn with_num(ty: u8, name: &str, n: u64) -> Vec<u8> {
    let mut b = vec![ty];
    vb(&mut b, name.as_bytes());
    vu(&mut b, n);
    b
}
fn awareness(doc: &str, client: u64, clock: u64) -> Vec<u8> {
    let mut a = vec![1];
    vu(&mut a, client);
    vu(&mut a, clock);
    vb(&mut a, format!("{{\"user\":{{\"id\":\"u{client}\",\"name\":\"Person {client}\",\"color\":\"#e5534b\"}},\"cursor\":{{\"anchor\":{clock},\"head\":{clock}}}}}").as_bytes());
    plain(3, doc, &a)
}
/// (Typ, Untertyp bei SYNC)
fn kind(f: &[u8]) -> (u8, u64) {
    if f[0] != 2 {
        return (f[0], 0);
    }
    let mut p = 1;
    rb(f, &mut p);
    (2, rd(f, &mut p))
}

// ── Client ───────────────────────────────────────────────────────────

struct Client {
    tx: SplitSink<WebSocketStream<TcpStream>, Message>,
    rx: SplitStream<WebSocketStream<TcpStream>>,
}

impl Client {
    async fn connect(env: &Env, space: &str) -> Res<Self> {
        let s = TcpStream::connect(("127.0.0.1", env.port)).await?;
        s.set_nodelay(true)?;
        let (ws, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{}/ws", env.port), s).await?;
        let (tx, rx) = ws.split();
        let mut c = Self { tx, rx };
        let mut h = vec![0, 1];
        vb(&mut h, format!("token-{space}").as_bytes());
        vb(&mut h, b"bench");
        vb(&mut h, b"bench");
        c.send(h).await?;
        assert_eq!(c.next().await?[0], 1, "WELCOME");
        Ok(c)
    }
    async fn send(&mut self, f: Vec<u8>) -> Res<()> {
        Ok(self.tx.send(Message::Binary(f.into())).await?)
    }
    async fn feed(&mut self, f: Vec<u8>) -> Res<()> {
        Ok(self.tx.feed(Message::Binary(f.into())).await?)
    }
    async fn next(&mut self) -> Res<tokio_tungstenite::tungstenite::Bytes> {
        next(&mut self.rx).await
    }
    async fn wait(&mut self, ty: u8, sub: u64) -> Res<tokio_tungstenite::tungstenite::Bytes> {
        loop {
            let f = self.next().await?;
            if kind(&f) == (ty, sub) {
                return Ok(f);
            }
        }
    }
    async fn open(&mut self, doc: &str) -> Res<()> {
        self.send(step1(doc)).await?;
        self.wait(2, 1).await?;
        Ok(())
    }
}

async fn next(rx: &mut SplitStream<WebSocketStream<TcpStream>>) -> Res<tokio_tungstenite::tungstenite::Bytes> {
    loop {
        match tokio::time::timeout(Duration::from_secs(60), rx.next()).await? {
            Some(Ok(Message::Binary(b))) => {
                if b[0] == 5 {
                    return Err(format!("ERROR-Frame: {}", String::from_utf8_lossy(&b)).into());
                }
                return Ok(b);
            }
            Some(Ok(Message::Close(_))) | None => return Err("Verbindung vom Server getrennt".into()),
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err(e.into()),
        }
    }
}

/// Tippt fortlaufend einzelne Zeichen wie ein Mensch (ab und zu springt der Cursor).
struct Typist {
    doc: Doc,
    pos: u32,
    n: u32,
}
impl Typist {
    fn new() -> Self {
        Self { doc: Doc::new(), pos: 0, n: 0 }
    }
    fn key(&mut self) -> Vec<u8> {
        let mut txn = self.doc.transact_mut();
        let t = txn.get_or_insert_text("content");
        self.n += 1;
        if self.n % 50 == 0 {
            self.pos = (self.n * 7919) % (t.len(&txn) + 1);
        }
        t.insert(&mut txn, self.pos, "x");
        self.pos += 1;
        txn.encode_update_v1()
    }
}

// ── Umgebung ─────────────────────────────────────────────────────────

struct Env {
    port: u16,
    dir: PathBuf,
    proc: Child,
}

#[derive(Clone, Copy, Default)]
struct Seed {
    /// Notizen im Space `big`
    docs: usize,
    /// Update-Zeilen je Notiz (1 = verdichtet)
    rows: usize,
    /// Größe je Notiz bei `rows` 1 (Wiederholungen eines Absatzes à rund 55 Bytes)
    repeat: usize,
    /// Absätze in umgekehrter Reihenfolge geschrieben: je einer ein Block (braucht im RAM ein Vielfaches)
    blocks: bool,
    huge: bool,
}

fn sha(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

fn state(doc: &Doc) -> Vec<u8> {
    doc.transact().encode_state_as_update_v1(&StateVector::default())
}

/// Großes, zerstückeltes Doc (viele Blöcke) – einmal erzeugt und zwischengespeichert.
fn huge(dir: &Path) -> Vec<u8> {
    let f = dir.join("huge.bin");
    if let Ok(b) = std::fs::read(&f) {
        return b;
    }
    let doc = Doc::new();
    for i in 0..60_000u32 {
        let mut txn = doc.transact_mut();
        let t = txn.get_or_insert_text("content");
        let at = i.wrapping_mul(2_654_435_761) % (t.len(&txn) + 1);
        t.insert(&mut txn, at, "zwanzig Zeichen Text");
    }
    let b = state(&doc);
    std::fs::write(&f, &b).unwrap();
    b
}

impl Env {
    async fn start(bin: &Path, base: &Path, pin: &str, seed: Seed) -> Res<Self> {
        std::fs::create_dir_all(base)?;
        let dir = base.join(format!("run-{}-{}", std::process::id(), Instant::now().elapsed().as_nanos() + rand::random::<u32>() as u128));
        std::fs::create_dir_all(&dir)?;
        let ok = Command::new(bin).arg("--data").arg(&dir).arg("stats").stdout(Stdio::null()).status()?.success();
        assert!(ok, "Datenbank anlegen");
        {
            let mut c = rusqlite::Connection::open(dir.join("tandem.db"))?;
            let tx = c.transaction()?;
            tx.execute("INSERT INTO users (id, name, color, created) VALUES ('u', 'U', '#000000', 1)", [])?;
            for sp in ["test", "enc", "big"] {
                tx.execute("INSERT INTO spaces (id, name, created) VALUES (?1, ?1, 1)", [sp])?;
                tx.execute("INSERT INTO members (space, user_id, role) VALUES (?1, 'u', 'owner')", [sp])?;
                tx.execute("INSERT INTO tokens (hash, user_id, device, created, space) VALUES (?1, 'u', 'bench', 1, ?2)", [sha(&format!("token-{sp}")), sp.to_string()])?;
            }
            tx.execute("UPDATE spaces SET e2ee = '{\"v\":1}' WHERE id = 'enc'", [])?;
            // Admin-Sitzung (nur für diese Wegwerf-Datenbank)
            tx.execute("INSERT INTO admins (user_id, pw_hash, totp_secret, created) VALUES ('u', '', '', 1)", [])?;
            tx.execute("INSERT INTO admin_sessions (hash, user_id, created, last_seen, ip, agent) VALUES (?1, 'u', unixepoch(), unixepoch(), '', '')", [sha(&"a".repeat(64))])?;
            // Gibt es erst nach 0.10.2; ohne die Spalte braucht der Server auch keine Bestätigung.
            let _ = tx.execute("UPDATE admin_sessions SET auth_at = unixepoch()", []);
            let mut seq = 0i64;
            let mut put = |space: &str, id: &str, rows: &[Vec<u8>]| -> Res<()> {
                let doc = format!("{space}/{id}");
                for r in rows {
                    tx.execute("INSERT INTO updates (doc, data, ts) VALUES (?1, ?2, 1)", rusqlite::params![doc, r])?;
                }
                seq += 1;
                let size: usize = rows.iter().map(Vec::len).sum();
                tx.execute("INSERT INTO docs (doc, space, seq, updated, size) VALUES (?1, ?2, ?3, 1, ?4)", rusqlite::params![doc, space, seq, size as i64])?;
                Ok(())
            };
            if seed.docs > 0 {
                let index = Doc::new();
                let mut txn = index.transact_mut();
                let files = txn.get_or_insert_map("files");
                for i in 0..seed.docs {
                    let id = format!("n{i:013}");
                    let d = Doc::new();
                    let rows: Vec<Vec<u8>> = (0..seed.rows.max(1))
                        .map(|r| {
                            let mut t = d.transact_mut();
                            let x = t.get_or_insert_text("content");
                            let part = format!("Notiz {i} Absatz {r}: Lorem ipsum dolor sit amet.\n");
                            let at = x.len(&t);
                            if seed.blocks {
                                (0..seed.repeat).for_each(|_| x.insert(&mut t, 0, &part));
                            } else {
                                x.insert(&mut t, at, &if seed.rows <= 1 { part.repeat(seed.repeat) } else { part });
                            }
                            t.encode_update_v1()
                        })
                        .collect();
                    put("big", &id, &rows)?;
                    let m: std::collections::HashMap<String, Any> = [
                        ("path".to_string(), Any::from(format!("Ordner {}/Notiz {i}.md", i % 50))),
                        ("kind".to_string(), Any::from("md")),
                        ("by".to_string(), Any::from("u")),
                        ("ts".to_string(), Any::from(1.0e12)),
                    ]
                    .into();
                    files.insert(&mut txn, id, Any::Map(Arc::new(m)));
                }
                drop(txn);
                put("big", "_index", &[state(&index)])?;
            }
            if seed.huge {
                put("big", "huge", &[huge(base)])?;
            }
            tx.execute("UPDATE spaces SET seq = ?1 WHERE id = 'big'", [seq])?;
            tx.commit()?;
            c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
        }
        let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let proc = Command::new("taskset")
            .args(["-c", pin])
            .arg(bin)
            .arg("--data")
            .arg(&dir)
            .args(["serve", "--listen", &format!("127.0.0.1:{port}")])
            .env("RUST_LOG", "tandem_server=warn")
            .stdout(Stdio::null())
            .spawn()?;
        for _ in 0..200 {
            if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok(Self { port, dir, proc })
    }

    fn status(&self, key: &str) -> f64 {
        let s = std::fs::read_to_string(format!("/proc/{}/status", self.proc.id())).unwrap_or_default();
        s.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0
    }

    /// Bisherige CPU-Zeit des Servers (s)
    fn cpu(&self) -> f64 {
        let s = std::fs::read_to_string(format!("/proc/{}/stat", self.proc.id())).unwrap_or_default();
        let f: Vec<&str> = s.rsplit(')').next().unwrap_or("").split_whitespace().collect();
        (f[11].parse::<f64>().unwrap_or(0.0) + f[12].parse::<f64>().unwrap_or(0.0)) / 100.0
    }

    /// HTTP-Anfrage; liefert Antwort samt Kopf.
    async fn http(&self, method: &str, path: &str, body: &str) -> Res<Vec<u8>> {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).await?;
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nAuthorization: Bearer token-big\r\nCookie: __Host-tandem-admin={}\r\nX-Tandem-Admin: 1\r\nAccept-Encoding: gzip, deflate, br\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            "a".repeat(64),
            body.len()
        );
        s.write_all(req.as_bytes()).await?;
        let mut out = Vec::new();
        s.read_to_end(&mut out).await?;
        if !out.starts_with(b"HTTP/1.1 200") {
            return Err(format!("{path}: {}", String::from_utf8_lossy(&out[..out.len().min(300)])).into());
        }
        Ok(out)
    }

    async fn stop(mut self) {
        let _ = Command::new("kill").arg(self.proc.id().to_string()).status();
        for _ in 0..500 {
            if self.proc.try_wait().ok().flatten().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let _ = self.proc.kill();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = self.proc.kill();
        let _ = self.proc.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn lat(name: &str, v: &mut [f64], out: &mut Metrics) {
    for (n, p) in [("p50", 0.5), ("p95", 0.95), ("p99", 0.99), ("max", 1.0)] {
        out.push((format!("{name} {n} ms"), pct(v, p)));
    }
}

// ── Szenarien ────────────────────────────────────────────────────────

/// `w` Schreiber auf eigenen Docs, je `n` Updates in Fenstern; PONG bzw. EACK bestätigt die Verarbeitung.
async fn writers(env: &Arc<Env>, w: usize, n: usize, window: usize, e2ee: bool) -> Res<Metrics> {
    let gate = Arc::new(tokio::sync::Barrier::new(w + 1));
    let mut js = Vec::new();
    for i in 0..w {
        let (env, gate) = (env.clone(), gate.clone());
        js.push(tokio::spawn(async move {
            let mut c = Client::connect(&env, if e2ee { "enc" } else { "test" }).await?;
            let doc = if e2ee { format!("enc/w{i}") } else { format!("test/w{i}") };
            if e2ee {
                c.send(with_num(10, &doc, 0)).await?;
                c.wait(11, 0).await?;
            } else {
                c.open(&doc).await?;
            }
            let mut t = Typist::new();
            let ups: Vec<Vec<u8>> = (0..n).map(|_| t.key()).collect();
            gate.wait().await;
            let mut lats = Vec::new();
            for chunk in ups.chunks(window) {
                let t0 = Instant::now();
                for u in chunk {
                    c.feed(if e2ee { plain(12, &doc, u) } else { sync(&doc, 2, u) }).await?;
                }
                if e2ee {
                    c.tx.flush().await?;
                    for _ in chunk {
                        c.wait(13, 0).await?;
                    }
                } else {
                    c.send(vec![8]).await?;
                    c.wait(9, 0).await?;
                }
                lats.push(t0.elapsed().as_secs_f64() * 1e3);
            }
            Res::Ok(lats)
        }));
    }
    gate.wait().await;
    let (t0, cpu0) = (Instant::now(), env.cpu());
    let mut lats = Vec::new();
    for j in js {
        lats.extend(j.await??);
    }
    let dt = t0.elapsed().as_secs_f64();
    let total = (w * n) as f64;
    let mut m = vec![("Updates/s".into(), total / dt), ("Server-CPU µs/Update".into(), (env.cpu() - cpu0) * 1e6 / total)];
    lat(&format!("Fenster à {window}"), &mut lats, &mut m);
    Ok(m)
}

/// Verteilung: jede Nachricht geht an alle anderen Abonnenten; Fenster erst weiter, wenn alle alles haben.
async fn fanout(env: &Arc<Env>, subs: usize, n: usize, senders: usize, aware: bool) -> Res<Metrics> {
    let got = Arc::new(AtomicU64::new(0));
    let doc = "test/fan";
    let want = if aware { (3, 0) } else { (2, 2) };
    let mut txs = Vec::new();
    for i in 0..subs + senders {
        let mut c = Client::connect(env, "test").await?;
        c.open(doc).await?;
        let got = got.clone();
        let Client { tx, mut rx } = c;
        tokio::spawn(async move {
            while let Ok(f) = next(&mut rx).await {
                if kind(&f) == want {
                    got.fetch_add(1, Relaxed);
                }
            }
        });
        txs.push((i, tx));
    }
    let mut typists: Vec<Typist> = (0..senders).map(|_| Typist::new()).collect();
    let window = 32;
    let (t0, cpu0) = (Instant::now(), env.cpu());
    let mut sent = 0u64;
    let mut clock = 0;
    while sent < n as u64 {
        for _ in 0..window {
            for s in 0..senders {
                clock += 1;
                let f = if aware { awareness(doc, s as u64 + 1, clock) } else { sync(doc, 2, &typists[s].key()) };
                txs[s].1.feed(Message::Binary(f.into())).await?;
                sent += 1;
            }
        }
        for (_, t) in txs.iter_mut().take(senders) {
            t.flush().await?;
        }
        let goal = sent * (subs + senders - 1) as u64;
        let t = Instant::now();
        while got.load(Relaxed) < goal {
            if t.elapsed() > Duration::from_secs(60) {
                return Err(format!("nur {} von {goal} zugestellt", got.load(Relaxed)).into());
            }
            tokio::time::sleep(Duration::from_micros(100)).await;
        }
    }
    let total = sent as f64 * (subs + senders - 1) as f64;
    Ok(vec![("Zustellungen/s".into(), total / t0.elapsed().as_secs_f64()), ("Server-CPU µs/Zustellung".into(), (env.cpu() - cpu0) * 1e6 / total)])
}

/// Tippen: A schreibt alle `every`, B empfängt. Mit `cursor` folgt jedem Update gleich ein Cursor-Frame.
async fn typing(env: &Env, secs: f64, every: Duration, cursor: bool) -> Res<(Vec<f64>, Vec<f64>)> {
    let doc = "test/probe";
    let mut a = Client::connect(env, "test").await?;
    let mut b = Client::connect(env, "test").await?;
    a.open(doc).await?;
    b.open(doc).await?;
    let n = (secs / every.as_secs_f64()) as usize;
    let sent: Arc<std::sync::Mutex<Vec<Instant>>> = Arc::default();
    let s2 = sent.clone();
    let recv = tokio::spawn(async move {
        let (mut up, mut aw) = (Vec::new(), Vec::new());
        while up.len() < n || (cursor && aw.len() < n) {
            let f = b.next().await?;
            let v = match kind(&f) {
                (2, 2) => &mut up,
                (3, 0) => &mut aw,
                _ => continue,
            };
            let at = s2.lock().unwrap()[v.len()];
            v.push(at.elapsed().as_secs_f64() * 1e3);
        }
        Res::Ok((up, aw))
    });
    let mut t = Typist::new();
    let mut tick = tokio::time::interval(every);
    for i in 0..n {
        tick.tick().await;
        let f = sync(doc, 2, &t.key());
        sent.lock().unwrap().push(Instant::now());
        a.send(f).await?;
        if cursor {
            a.send(awareness(doc, 1, i as u64)).await?;
        }
    }
    // A offen halten, bis B alles hat
    let r = recv.await??;
    drop(a);
    Ok(r)
}

/// Tipplatenz, während im Hintergrund etwas anderes läuft.
async fn disturbed(env: &Arc<Env>, what: &'static str, secs: f64) -> Res<Metrics> {
    let stop = Arc::new(AtomicBool::new(false));
    let mut js: Vec<tokio::task::JoinHandle<Res<Vec<f64>>>> = Vec::new();
    let par = match what {
        "ruhe" => 0,
        "sync" => 4,
        _ => 1,
    };
    for i in 0..par {
        let (env, stop) = (env.clone(), stop.clone());
        js.push(tokio::spawn(async move {
            let mut times = Vec::new();
            let mut c = Client::connect(&env, "big").await?;
            let mut t = Typist::new();
            let mut k = 0usize;
            if what == "verdichten" {
                c.open("big/huge").await?;
            }
            while !stop.load(Relaxed) {
                let t0 = Instant::now();
                k += 1;
                match what {
                    // großes Doc immer wieder laden (Verlassen entlädt erst nach 30 s → lesen über die Lese-API)
                    "laden" => {
                        c.open("big/huge").await?;
                        c.send(plain(4, "big/huge", &[])[..10].to_vec()).await?;
                    }
                    // Tippen im großen Doc: alle 200 Updates wird es verdichtet
                    "verdichten" => {
                        for _ in 0..50 {
                            c.feed(sync("big/huge", 2, &t.key())).await?;
                        }
                        c.send(vec![8]).await?;
                        c.wait(9, 0).await?;
                    }
                    "sync" => {
                        for j in 0..64 {
                            c.feed(step1(&format!("big/n{:013}", (k * 64 + j + i * 1000) % 5000))).await?;
                        }
                        c.tx.flush().await?;
                        for _ in 0..64 {
                            c.wait(2, 1).await?;
                        }
                    }
                    "files" => drop(env.http("GET", "/api/files/big", "").await?),
                    "file" => drop(env.http("GET", &format!("/api/file/big/n{:013}", k % 5000), "").await?),
                    "status" => drop(env.http("GET", "/api/status", "").await?),
                    "admin" => {
                        env.http("GET", "/admin/api/overview", "").await?;
                        env.http("GET", "/admin/api/spaces/big/files", "").await?;
                    }
                    "suche" => drop(env.http("GET", "/admin/api/spaces/big/search?q=gibtsnicht", "").await?),
                    "export" => drop(env.http("GET", "/admin/api/spaces/big/export", "").await?),
                    "backup" => {
                        env.http("POST", "/admin/api/backups", "{\"label\":\"x\"}").await?;
                        let _ = std::fs::remove_dir_all(env.dir.join("backups"));
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    _ => unreachable!(),
                }
                times.push(t0.elapsed().as_secs_f64() * 1e3);
            }
            Ok(times)
        }));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (mut up, _) = typing(env, secs, Duration::from_millis(7), false).await?;
    stop.store(true, Relaxed);
    let mut m = Vec::new();
    lat("Tippen", &mut up, &mut m);
    let mut ops = Vec::new();
    for j in js {
        ops.extend(j.await??);
    }
    if !ops.is_empty() {
        m.push(("Störvorgänge/s".into(), ops.len() as f64 / secs));
        m.push(("Störvorgang p50 ms".into(), pct(&mut ops, 0.5)));
    }
    m.push(("RSS-Spitze MiB".into(), env.status("VmHWM")));
    Ok(m)
}

/// Erstabgleich: `par` neue Geräte holen je alle Docs, höchstens `window` gleichzeitig (Plugin: 16).
async fn initial(env: &Arc<Env>, par: usize, docs: usize, window: usize, e2ee: bool) -> Res<Metrics> {
    let (t0, cpu0) = (Instant::now(), env.cpu());
    let mut js = Vec::new();
    for _ in 0..par {
        let env = env.clone();
        js.push(tokio::spawn(async move {
            let mut c = Client::connect(&env, "big").await?;
            let name = |i: usize| format!("big/n{i:013}");
            let mut inflight = 0;
            let mut bytes = 0;
            for i in 0..docs {
                c.feed(step1(&name(i))).await?;
                inflight += 1;
                if inflight >= window || i + 1 == docs {
                    c.tx.flush().await?;
                    let keep = if i + 1 == docs { 0 } else { window / 2 };
                    while inflight > keep {
                        bytes += c.wait(2, 1).await?.len();
                        inflight -= 1;
                    }
                }
            }
            Res::Ok(bytes)
        }));
    }
    let _ = e2ee;
    let mut bytes = 0;
    for j in js {
        bytes += j.await??;
    }
    let dt = t0.elapsed().as_secs_f64();
    assert!(bytes > docs * 50);
    let total = (par * docs) as f64;
    Ok(vec![
        ("Docs/s".into(), total / dt),
        ("Dauer ms".into(), dt * 1e3),
        ("Server-CPU µs/Doc".into(), (env.cpu() - cpu0) * 1e6 / total),
        ("RSS danach MiB".into(), env.status("VmRSS")),
    ])
}

/// Wie das Plugin: höchstens 64 Notizen gleichzeitig abgleichen, jede kurz danach (hier: 200 später) abmelden.
/// `par` Geräte gehen den ganzen Vault durch, leicht versetzt.
async fn migrate(env: &Arc<Env>, par: usize, docs: usize) -> Res<Metrics> {
    let (t0, cpu0) = (Instant::now(), env.cpu());
    let mut js = Vec::new();
    for dev in 0..par {
        let env = env.clone();
        js.push(tokio::spawn(async move {
            let mut c = Client::connect(&env, "big").await?;
            let name = |i: usize| format!("big/n{:013}", (i + dev * 700) % docs);
            let mut inflight = 0;
            for i in 0..docs {
                c.feed(step1(&name(i))).await?;
                if i >= 200 {
                    c.feed(unsub(&name(i - 200))).await?;
                }
                inflight += 1;
                if inflight >= 64 || i + 1 == docs {
                    c.tx.flush().await?;
                    let keep = if i + 1 == docs { 0 } else { 32 };
                    while inflight > keep {
                        c.wait(2, 1).await?;
                        inflight -= 1;
                    }
                }
            }
            Res::Ok(())
        }));
    }
    for j in js {
        j.await??;
    }
    memory(env, t0, cpu0, par * docs)
}

/// Erstimport: ein Gerät lädt `docs` neue Notizen hoch (Abo, Inhalt, Abmelden).
async fn import(env: &Arc<Env>, docs: usize) -> Res<Metrics> {
    let mut c = Client::connect(env, "test").await?;
    let notes: Vec<Vec<u8>> = (0..docs)
        .map(|i| {
            let d = Doc::new();
            let mut t = d.transact_mut();
            let x = t.get_or_insert_text("content");
            x.insert(&mut t, 0, &format!("Notiz {i}: Lorem ipsum dolor sit amet, consectetur.\n").repeat(120));
            t.encode_update_v1()
        })
        .collect();
    let name = |i: usize| format!("test/n{i:013}");
    let (t0, cpu0) = (Instant::now(), env.cpu());
    for start in (0..docs).step_by(64) {
        let part = start..(start + 64).min(docs);
        for i in part.clone() {
            c.feed(step1(&name(i))).await?;
            c.feed(sync(&name(i), 1, &notes[i])).await?;
        }
        for i in part {
            if i >= 200 {
                c.feed(unsub(&name(i - 200))).await?;
            }
        }
        c.send(vec![8]).await?;
        c.wait(9, 0).await?;
    }
    let mut m = memory(env, t0, cpu0, docs)?;
    // Verdichten und Snapshots gehören dazu, auch wenn sie erst nach der Nachlaufzeit (30 s + 10 s) laufen.
    drop(c);
    tokio::time::sleep(Duration::from_secs(45)).await;
    m.push(("Server-CPU µs/Doc mit Nachlauf".into(), (env.cpu() - cpu0) * 1e6 / docs as f64));
    Ok(m)
}

fn memory(env: &Env, t0: Instant, cpu0: f64, total: usize) -> Res<Metrics> {
    let dt = t0.elapsed().as_secs_f64();
    Ok(vec![
        ("Docs/s".into(), total as f64 / dt),
        ("Server-CPU µs/Doc".into(), (env.cpu() - cpu0) * 1e6 / total as f64),
        ("RSS-Spitze MiB".into(), env.status("VmHWM")),
    ])
}

async fn catchup(env: &Arc<Env>, par: usize, n: usize, docs: usize) -> Res<Metrics> {
    let mut js = Vec::new();
    for _ in 0..par {
        let env = env.clone();
        js.push(tokio::spawn(async move {
            let mut c = Client::connect(&env, "big").await?;
            let mut lats = Vec::new();
            for _ in 0..n {
                let t0 = Instant::now();
                c.send(with_num(7, "big", 0)).await?;
                let mut got = 0;
                while got < docs {
                    let f = c.wait(6, 0).await?;
                    let mut p = 1;
                    rb(&f, &mut p);
                    rd(&f, &mut p);
                    got += rd(&f, &mut p) as usize;
                }
                lats.push(t0.elapsed().as_secs_f64() * 1e3);
            }
            Res::Ok(lats)
        }));
    }
    let mut l = Vec::new();
    for j in js {
        l.extend(j.await??);
    }
    let mut m = Vec::new();
    lat("CATCHUP", &mut l, &mut m);
    Ok(m)
}

async fn idle(env: &Arc<Env>, conns: usize) -> Res<Metrics> {
    let r0 = env.status("VmRSS");
    let mut keep = Vec::new();
    for i in 0..conns {
        let mut c = Client::connect(env, "test").await?;
        c.open(&format!("test/i{}", i % 20)).await?;
        keep.push(c);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r1 = env.status("VmRSS");
    Ok(vec![("RSS leer MiB".into(), r0), (format!("RSS mit {conns} Verbindungen MiB"), r1), ("KiB je Verbindung".into(), (r1 - r0) * 1024.0 / conns as f64)])
}

async fn api(env: &Arc<Env>, docs: usize) -> Res<Metrics> {
    let mut m = Vec::new();
    let cpu0 = env.cpu();
    for (name, path, n) in [
        ("GET /api/files", "/api/files/big", 20),
        ("GET /api/file", "", 200),
        ("Admin overview", "/admin/api/overview", 20),
        ("Admin stats", "/admin/api/stats?range=24h", 20),
        ("Admin files", "/admin/api/spaces/big/files", 20),
        ("Admin Suche", "/admin/api/spaces/big/search?q=gibtsnicht", 3),
        ("Admin Export", "/admin/api/spaces/big/export", 3),
    ] {
        let mut l = Vec::new();
        for i in 0..n {
            let p = if path.is_empty() { format!("/api/file/big/n{:013}", i * 7 % docs) } else { path.to_string() };
            let t0 = Instant::now();
            env.http("GET", &p, "").await?;
            l.push(t0.elapsed().as_secs_f64() * 1e3);
        }
        m.push((format!("{name} p50 ms"), pct(&mut l, 0.5)));
    }
    let mut bytes = 0;
    let t0 = Instant::now();
    for f in ["", "app.css", "boot.js", "admin.js", "admin_bg.wasm"] {
        bytes += env.http("GET", &format!("/admin/{f}"), "").await?.len();
    }
    m.push(("Admin-Seite übertragen KB".into(), bytes as f64 / 1e3));
    m.push(("Admin-Seite laden ms".into(), t0.elapsed().as_secs_f64() * 1e3));
    m.push(("Server-CPU s".into(), env.cpu() - cpu0));
    m.push(("RSS-Spitze MiB".into(), env.status("VmHWM")));
    Ok(m)
}

const ALL: &[&str] = &[
    "schreiben-1", "schreiben-8", "schreiben-64", "e2ee-8", "e2ee-64", "verteilen-100", "awareness-50", "tippen", "tippen-cursor", "erstabgleich-1", "erstabgleich-8",
    "erstabgleich-zeilen", "umstieg-1", "umstieg-3", "erstimport", "catchup", "leerlauf", "api", "stoer-verdichten", "stoer-laden", "stoer-sync", "stoer-files", "stoer-file", "stoer-status", "stoer-admin",
    "stoer-suche", "stoer-export", "stoer-backup",
];

async fn scenario(name: &str, bin: &Path, base: &Path, pin: &str, secs: f64) -> Res<Metrics> {
    let seed = match name {
        "erstabgleich-1" | "erstabgleich-8" | "api" | "stoer-sync" | "stoer-files" | "stoer-file" | "stoer-status" | "stoer-admin" | "stoer-suche" | "stoer-export" => Seed { docs: 5000, rows: 1, repeat: 40, blocks: false, huge: false },
        "erstabgleich-zeilen" => Seed { docs: 2000, rows: 50, repeat: 0, blocks: false, huge: false },
        "umstieg-1" | "umstieg-3" => Seed { docs: 20_000, rows: 1, repeat: 120, blocks: true, huge: false },
        "catchup" => Seed { docs: 20_000, rows: 2, repeat: 0, blocks: false, huge: false },
        "stoer-backup" => Seed { docs: 5000, rows: 20, repeat: 0, blocks: false, huge: true },
        "stoer-verdichten" | "stoer-laden" => Seed { docs: 0, rows: 0, repeat: 0, blocks: false, huge: true },
        _ => Seed::default(),
    };
    let env = Arc::new(Env::start(bin, base, pin, seed).await?);
    let m = match name {
        "schreiben-1" => writers(&env, 1, 10_000, 1, false).await,
        "schreiben-8" => writers(&env, 8, 5000, 32, false).await,
        "schreiben-64" => writers(&env, 64, 1500, 32, false).await,
        "e2ee-8" => writers(&env, 8, 5000, 32, true).await,
        "e2ee-64" => writers(&env, 64, 1500, 32, true).await,
        "verteilen-100" => fanout(&env, 100, 6400, 1, false).await,
        "awareness-50" => fanout(&env, 45, 12_800, 5, true).await,
        "tippen" => typing(&env, secs, Duration::from_millis(7), false).await.map(|(mut u, _)| {
            let mut m = Vec::new();
            lat("Tippen", &mut u, &mut m);
            m
        }),
        "tippen-cursor" => typing(&env, secs, Duration::from_millis(100), true).await.map(|(mut u, mut a)| {
            let mut m = Vec::new();
            lat("Zeichen", &mut u, &mut m);
            lat("Cursor", &mut a, &mut m);
            m
        }),
        "erstabgleich-1" => initial(&env, 1, 5000, 16, false).await,
        "erstabgleich-8" => initial(&env, 8, 5000, 16, false).await,
        "erstabgleich-zeilen" => initial(&env, 4, 2000, 16, false).await,
        "umstieg-1" => migrate(&env, 1, 20_000).await,
        "umstieg-3" => migrate(&env, 3, 20_000).await,
        "erstimport" => import(&env, 5000).await,
        "catchup" => catchup(&env, 4, 20, 20_000).await,
        "leerlauf" => idle(&env, 200).await,
        "api" => api(&env, 5000).await,
        s => {
            let what = ALL.iter().find(|a| **a == s).and_then(|a| a.strip_prefix("stoer-")).ok_or("unbekanntes Szenario")?;
            disturbed(&env, what, secs).await
        }
    };
    if let Ok(e) = Arc::try_unwrap(env) {
        e.stop().await;
    }
    m
}

fn main() -> Res<()> {
    let mut args = std::env::args().skip(1);
    let (mut bins, mut runs, mut pin, mut secs, mut names) = (Vec::new(), 5usize, "0-3".to_string(), 5.0, Vec::new());
    while let Some(a) = args.next() {
        let mut val = || args.next().expect("Wert fehlt");
        match a.as_str() {
            "--a" | "--b" | "--c" => bins.push((a[2..].to_uppercase(), PathBuf::from(val()))),
            "--runs" => runs = val().parse()?,
            "--pin" => pin = val(),
            "--secs" => secs = val().parse()?,
            _ => names.push(a),
        }
    }
    if names.is_empty() {
        names = ALL.iter().map(|s| s.to_string()).collect();
    }
    let base = std::env::var("TANDEM_BENCH_DIR").map(PathBuf::from).unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/target/bench-data").into());
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(8).enable_all().build()?;
    println!("Server-Kerne {pin}, {runs} Läufe je Binärdatei, Median [min–max]");
    for name in &names {
        let mut all: Vec<Vec<Metrics>> = vec![Vec::new(); bins.len()];
        for r in 0..runs {
            let mut order: Vec<usize> = (0..bins.len()).collect();
            if r % 2 == 1 {
                order.reverse();
            }
            for i in order {
                match rt.block_on(scenario(name, &bins[i].1, &base, &pin, secs)) {
                    Ok(m) => all[i].push(m),
                    Err(e) => println!("  {name} {} Lauf {r}: FEHLER {e}", bins[i].0),
                }
            }
        }
        println!("\n### {name}");
        let Some(keys) = all.iter().flatten().next().map(|m| m.iter().map(|k| k.0.clone()).collect::<Vec<_>>()) else { continue };
        for (k, key) in keys.iter().enumerate() {
            let mut line = format!("{key:<34}");
            for (i, rs) in all.iter().enumerate() {
                let mut v: Vec<f64> = rs.iter().map(|m| m[k].1).collect();
                let med = pct(&mut v, 0.5);
                line += &format!(" | {} {med:>10.3} [{:.3}–{:.3}]", bins[i].0, pct(&mut v, 0.0), pct(&mut v, 1.0));
            }
            println!("{line}");
        }
    }
    Ok(())
}
