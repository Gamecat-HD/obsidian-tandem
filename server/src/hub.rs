//! Räume (aktive Docs), Verbindungen, Verteilung von Updates/Awareness, Änderungsmeldungen.
//!
//! Speicherverhalten: Ein Doc liegt nur im RAM, solange jemand es abonniert hat (plus kurze Nachlaufzeit).
//! Unbenutzte Docs belegen zusammen höchstens etwa `Config::idle_bytes`: Was darüber liegt, entlädt sofort, wer ein
//! weiteres Doc freigibt – das am längsten unbenutzte zuerst (`trim_idle`). So bleibt der Speicher auch dann begrenzt,
//! wenn Geräte den ganzen Vault durchgehen (Erstabgleich).
//! Persistiert wird jedes Update sofort (SQLite, WAL); beim Entladen bzw. nach vielen Updates wird verdichtet.
//!
//! Sperren – jede Sperre darf nur nehmen, wer höchstens weiter oben stehende hält:
//!   1. `feed`           Reihenfolge der Änderungsmeldungen (CATCHUP und Sammelversand nacheinander)
//!   2. `Room::state`    ein Doc: Inhalt, Abonnenten, Awareness. Nie zwei Räume zugleich.
//!   3. `store`          die schreibende SQLite-Verbindung
//!   4. Blätter          `rooms`, `idle`, `conns`, `pending`, `readers`, `Conn::subs`, `Conn::spaces` – unter ihnen wird
//!                       keine weitere Sperre genommen und nicht auf SQLite gewartet
//! Die Raumsperre bleibt vom Anwenden über den Commit bis zum Verteilen: So sehen alle Abonnenten eines Docs die
//! Reihenfolge der Datenbank, und Abo + Lesen sind ein Schritt.
//!
//! Wer CHANGES(n) bekommt, merkt sich n dauerhaft und fragt nach einem Abbruch nur noch nach Späterem. Darum muss
//! vorher alles bis n zu seinen abonnierten Docs in seinem Kanal liegen (`append`): speichern, verteilen, in `pending`
//! vormerken – in dieser Reihenfolge und ohne die `store`-Sperre dazwischen loszulassen. Das Verteilen legt nur
//! Verweise in Kanäle und wartet nie. Ein Kanal, in den etwas nicht mehr passte, bekommt danach nichts mehr.

use crate::codec::{self, AwEntry};
use crate::db::{Store, User, now};
use axum::body::Bytes;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, TryLockError, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, mpsc};
use tracing::{debug, info, warn};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, ReadTxn, StateVector, Transact, Update};

pub type ConnId = u64;

pub enum Out {
    /// Geteilter Puffer: beim Verteilen bekommt jeder Abonnent nur einen Verweis.
    Frame(Bytes),
}

pub struct Config {
    /// Nachlaufzeit, bis ein Doc ohne Abonnenten entladen wird.
    pub unload_after: Duration,
    /// So viel Speicher (geschätzt, siehe `RoomState::weight`) dürfen Docs ohne Abonnenten zusammen belegen.
    pub idle_bytes: usize,
    /// Ab so vielen gespeicherten Updates wird ein Doc verdichtet.
    pub compact_rows: i64,
    /// Mindestabstand zwischen zwei Snapshots eines Docs (Versionsgeschichte).
    pub snapshot_every: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self { unload_after: Duration::from_secs(30), idle_bytes: 32 << 20, compact_rows: 200, snapshot_every: 3600 }
    }
}

/// Ab dieser Größe (Bytes der gespeicherten Updates) dauert Laden, Kodieren und Verdichten merklich:
/// Dann gibt der Worker seine übrigen Aufgaben vorher ab (`heavy`).
const BIG_DOC: usize = 64 << 10;
/// Schätzung für den Speicherbedarf eines geladenen Docs: fester Anteil + Vielfaches der gespeicherten Bytes.
const ROOM_BASE: usize = 8 << 10;
const ROOM_FACTOR: usize = 6;
/// So viele unbenutzte Docs sieht `trim_idle` je Aufruf höchstens an (je Aufruf kommt höchstens eins dazu).
const TRIM_STEPS: usize = 16;
/// Pause in `trim_idle` nach einem Speicherfehler.
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// So lange bleibt ein unbenutzter Index mindestens geladen: groß, und Abrufe einzelner Dateien brauchen ihn jedes Mal.
const INDEX_KEEP: Duration = Duration::from_secs(5);
/// So viele Leseverbindungen bleiben offen; braucht jemand mehr, werden sie danach wieder geschlossen.
const READERS_KEPT: usize = 2;

/// Lange blockierende Arbeit auf einem tokio-Worker: Die anderen Verbindungen laufen währenddessen weiter.
/// (Außerhalb der mehrfädigen Laufzeit – Tests, Kommandozeile – ein einfacher Aufruf.)
pub fn heavy<R>(f: impl FnOnce() -> R) -> R {
    use tokio::runtime::{Handle, RuntimeFlavor};
    match Handle::try_current() {
        Ok(h) if h.runtime_flavor() == RuntimeFlavor::MultiThread => tokio::task::block_in_place(f),
        _ => f(),
    }
}

fn heavy_if<R>(big: bool, f: impl FnOnce() -> R) -> R {
    if big { heavy(f) } else { f() }
}

/// Sperre nehmen; eine Panik in einem anderen Thread macht sie nicht unbrauchbar.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn internal(e: impl ToString) -> HubError {
    HubError::Internal(e.to_string())
}

#[derive(Default)]
struct Room {
    state: Mutex<RoomState>,
    /// Arbeit an diesem Doc kann dauern – beim Warten auf die Sperre den Worker freigeben.
    big: AtomicBool,
}

/// Räume ohne Abonnenten, der am längsten unbenutzte vorn. Jeder Raum steht höchstens einmal darin
/// (`RoomState::listed`); wird er wieder benutzt, bleibt sein Eintrag stehen und wird erst beim Ansehen berichtigt.
#[derive(Default)]
struct IdleRooms {
    queue: VecDeque<IdleRoom>,
    /// Summe von `RoomState::listed` aller Räume. Ändert sich nur unter der jeweiligen Raumsperre.
    weight: usize,
    /// Speichern hat gerade nicht geklappt: Bis dahin versucht es `trim_idle` nicht wieder.
    retry_at: Option<Instant>,
}

struct IdleRoom {
    name: String,
    room: Weak<Room>,
    since: Instant,
}

impl IdleRooms {
    /// Der am längsten unbenutzte, falls zusammen mehr als `max` Bytes belegt sind. Der zuletzt eingetragene bleibt
    /// immer: Sonst würde ein einzelnes sehr großes Doc bei jedem Zugriff neu geladen.
    fn pop_over(&mut self, max: usize) -> Option<IdleRoom> {
        if self.weight <= max || self.queue.len() < 2 { None } else { self.queue.pop_front() }
    }
}

#[derive(Default)]
struct RoomState {
    /// Erst beim ersten Zugriff geladen (unter der Raumsperre, also nur einmal).
    loaded: bool,
    /// Aus der Tabelle entfernt: Wer noch auf die Sperre gewartet hat, holt sich den Raum neu.
    dead: bool,
    /// None bei Ende-zu-Ende-verschlüsselten Spaces: der Server kennt dort nur Chiffretext.
    doc: Option<Doc>,
    e2ee: bool,
    subs: HashMap<ConnId, Arc<ConnInfo>>,
    aw: HashMap<u64, (AwEntry, ConnId)>,
    idle_since: Option<Instant>,
    /// Steht in `Hub::idle`, dort mit diesem Gewicht gezählt.
    listed: Option<usize>,
    rows: i64,
    /// Bytes der gespeicherten Updates (Näherung, für `BIG_DOC` und `weight`)
    bytes: usize,
    changed: bool,
    captured: Arc<Mutex<Option<Vec<u8>>>>,
    /// Updates, die auf fehlende Vorgänger warten und nach einem Speicherfehler noch nicht in der Datenbank stehen.
    waiting: Vec<Vec<u8>>,
}

impl RoomState {
    fn doc(&self) -> Result<&Doc, HubError> {
        self.doc.as_ref().ok_or(HubError::E2ee)
    }

    /// Abonnieren – erst aufrufen, wenn der aktuelle Stand schon im Kanal liegt. (Die Raumsperre ist gehalten,
    /// ein Update kann also nicht dazwischenkommen.)
    fn subscribe(&mut self, conn: &Arc<ConnInfo>, name: &str) {
        self.subs.insert(conn.id, conn.clone());
        self.idle_since = None;
        // Erst jetzt, nach dem Stand: Ab hier lässt CHANGES das Doc für diese Verbindung weg.
        lock(&conn.subs).insert(name.to_string());
    }

    /// Nach einem Speicherfehler steht etwas nur im RAM (siehe `commit_leftover`).
    fn has_leftover(&self) -> bool {
        !self.waiting.is_empty() || lock(&self.captured).is_some()
    }

    /// Vor dem Entladen muss noch gespeichert oder verdichtet werden.
    fn needs_store(&self) -> bool {
        self.changed || self.rows > 20 || self.has_leftover()
    }

    /// Geschätzter Speicherbedarf.
    fn weight(&self) -> usize {
        ROOM_BASE + ROOM_FACTOR * self.bytes
    }

    fn awareness(&self, name: &str) -> Option<Vec<u8>> {
        (!self.aw.is_empty()).then(|| codec::awareness(name, &codec::encode_awareness(self.aw.values().map(|(e, _)| e))))
    }

    /// An alle Abonnenten außer `from` (0 = niemand ausgenommen).
    fn broadcast(&self, from: ConnId, frame: Vec<u8>) {
        let frame = Bytes::from(frame);
        for c in self.subs.values().filter(|c| c.id != from) {
            c.send(frame.clone());
        }
    }
}

/// Schließsignal einer Verbindung, getrennt vom Kanal: geht auch durch, wenn der Kanal voll ist.
/// Leser und Schreiber haben je ein eigenes `Notify` – `notify_one` weckt nur einen und merkt sich das Signal.
#[derive(Default)]
pub struct Closer {
    closed: AtomicBool,
    pub reader: Notify,
    pub writer: Notify,
}

impl Closer {
    /// Ab jetzt geht nichts mehr an den Client, und seine Frames werden nicht mehr gelesen.
    pub fn close(&self) {
        self.closed.store(true, Relaxed);
        self.reader.notify_one();
        self.writer.notify_one();
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Relaxed)
    }
}

pub struct ConnInfo {
    id: ConnId,
    tx: mpsc::Sender<Out>,
    close: Arc<Closer>,
    pub user: User,
    pub device: String,
    /// sha256 des Geräte-Tokens (zum Trennen nach dem Sperren)
    pub token: String,
    /// space → Rolle
    spaces: RwLock<HashMap<String, String>>,
    subs: Mutex<HashSet<String>>,
    pub stats: Arc<crate::metrics::ConnStats>,
}

impl ConnInfo {
    fn send(&self, frame: impl Into<Bytes>) {
        // Auch nach einem verlorenen Frame: Sonst meldete CHANGES, was nie ankam.
        if self.close.is_closed() {
            return;
        }
        if self.tx.try_send(Out::Frame(frame.into())).is_err() {
            // Client kommt nicht hinterher (oder ist weg) → Verbindung schließen; er synchronisiert neu.
            self.close.close();
        }
    }

    pub fn has_space(&self, space: &str) -> bool {
        self.spaces.read().unwrap_or_else(PoisonError::into_inner).contains_key(space)
    }

    /// Darf die Verbindung im Space schreiben? Fehler: gar kein Zugriff.
    fn may_write(&self, space: &str) -> Result<bool, HubError> {
        self.spaces.read().unwrap_or_else(PoisonError::into_inner).get(space).map(|r| r != "read").ok_or(HubError::Forbidden)
    }
}

/// Änderungsmeldung für Leser ohne WebSocket (Lese-API, `GET /api/changes/<space>`): Space, Sequenz, Docs.
#[derive(Debug)]
pub struct SpaceChanges {
    pub space: String,
    pub seq: u64,
    pub docs: Vec<String>,
}

pub struct Hub {
    /// Freie Leseverbindungen; `reader_path` None = Datenbank im Speicher, dann liest auch `read` über `store`.
    /// Steht vor `store`: Die zuletzt geschlossene Verbindung räumt das WAL auf, und das kann nur eine schreibende.
    readers: Mutex<Vec<Store>>,
    /// Die eine schreibende Verbindung. Nur lesen: `read`.
    pub store: Mutex<Store>,
    reader_path: Option<std::path::PathBuf>,
    rooms: RwLock<HashMap<String, Arc<Room>>>,
    idle: Mutex<IdleRooms>,
    conns: RwLock<HashMap<ConnId, Arc<ConnInfo>>>,
    next_id: AtomicU64,
    /// space → (seq, geänderte Docs) seit dem letzten Versand
    pending: Mutex<HashMap<String, (u64, HashSet<String>)>>,
    feed: Mutex<()>,
    /// Gesammelte Änderungen je Takt an die Abonnenten der Lese-API (SSE)
    pub changes_tx: tokio::sync::broadcast::Sender<Arc<SpaceChanges>>,
    /// true = Server fährt herunter: offene Feeds beenden sich (sonst wartet das geordnete Beenden ewig auf sie)
    pub closing: tokio::sync::watch::Sender<bool>,
    pub cfg: Config,
    pub metrics: crate::metrics::Metrics,
}

#[derive(Debug)]
pub enum HubError {
    Forbidden,
    /// Space ist Ende-zu-Ende-verschlüsselt – Klartext-Zugriff (Yjs-Sync, Admin, Lese-API) nicht möglich.
    E2ee,
    BadRequest(&'static str),
    Internal(String),
}

impl Hub {
    pub fn new(store: Store, cfg: Config) -> Arc<Self> {
        let (changes_tx, _) = tokio::sync::broadcast::channel(256);
        let (closing, _) = tokio::sync::watch::channel(false);
        Arc::new(Self {
            reader_path: store.reader_path(),
            store: Mutex::new(store),
            readers: Mutex::default(),
            rooms: RwLock::default(),
            idle: Mutex::default(),
            conns: RwLock::default(),
            next_id: AtomicU64::new(0),
            pending: Mutex::default(),
            feed: Mutex::default(),
            changes_tx,
            closing,
            cfg,
            metrics: Default::default(),
        })
    }

    /// Nur lesen, ohne die Schreiber aufzuhalten: sieht alles, was beim Aufruf schon committet ist.
    /// Mehrere Abfragen in `f` sehen nicht zwingend denselben Stand (dafür eine Transaktion öffnen).
    pub fn read<R>(&self, f: impl FnOnce(&Store) -> R) -> R {
        let Some(path) = &self.reader_path else { return f(&lock(&self.store)) };
        let free = lock(&self.readers).pop();
        let st = match free.map(Ok).unwrap_or_else(|| Store::open_reader(path)) {
            Ok(st) => st,
            Err(e) => {
                warn!("Leseverbindung: {e}");
                return f(&lock(&self.store));
            }
        };
        let out = f(&st);
        let mut free = lock(&self.readers);
        if free.len() < READERS_KEPT {
            free.push(st);
        }
        out
    }

    /// Token prüfen → Person und gebundener Vault. „Zuletzt gesehen“ hat Sekundenauflösung: Innerhalb derselben
    /// Sekunde bleibt es beim Lesen, viele Abrufe hintereinander halten die Schreiber also nicht auf.
    pub fn auth(&self, token: &str) -> anyhow::Result<Option<(User, Option<String>)>> {
        let Some(a) = self.read(|st| st.auth_lookup(token))? else { return Ok(None) };
        if a.last_seen.is_none_or(|t| t < now()) {
            lock(&self.store).touch_tokens(std::iter::once(&a.hash))?;
        }
        Ok(Some((a.user, a.space)))
    }

    // ── Verbindungen ─────────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    pub fn register(
        &self,
        tx: mpsc::Sender<Out>,
        close: Arc<Closer>,
        user: User,
        device: String,
        token: String,
        spaces: HashMap<String, String>,
        stats: Arc<crate::metrics::ConnStats>,
    ) -> ConnId {
        let id = self.next_id.fetch_add(1, Relaxed) + 1;
        let c = ConnInfo { id, tx, close, user, device, token, spaces: RwLock::new(spaces), subs: Mutex::default(), stats };
        self.conns.write().unwrap_or_else(PoisonError::into_inner).insert(id, Arc::new(c));
        id
    }

    fn conn(&self, id: ConnId) -> Option<Arc<ConnInfo>> {
        self.conns.read().unwrap_or_else(PoisonError::into_inner).get(&id).cloned()
    }

    /// Solange gehalten, kann sich keine Verbindung eintragen.
    #[cfg(test)]
    pub fn hold_conns(&self) -> impl Drop + '_ {
        self.conns.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn all_conns(&self) -> Vec<Arc<ConnInfo>> {
        self.conns.read().unwrap_or_else(PoisonError::into_inner).values().cloned().collect()
    }

    /// Ungebundenes Gerät an den Vault binden, den es gerade öffnet; die Verbindung sieht danach nur noch diesen.
    /// false: Kein Zugriff auf den Space, die Bindung steht noch aus.
    pub fn bind_conn(&self, id: ConnId, space: &str) -> Result<bool, HubError> {
        let Some(c) = self.conn(id) else { return Ok(false) };
        if !c.has_space(space) {
            return Ok(false);
        }
        let bound = lock(&self.store).bind_token(&c.token, space).map_err(internal)?;
        c.spaces.write().unwrap_or_else(PoisonError::into_inner).retain(|s, _| bound.as_deref() == Some(s));
        Ok(true)
    }

    /// Direkt nach `register`: Wurde seit der Token-Prüfung gesperrt oder umberechtigt, sah `kick_where` diese
    /// Verbindung noch nicht. `rights` sind die Rechte aus der Prüfung; stimmen sie nicht mehr, wird getrennt.
    pub fn recheck(&self, id: ConnId, token: &str, rights: &[crate::db::SpaceRole]) {
        let now = self.read(|st| st.device_spaces(token)).ok().flatten();
        if now.as_deref() != Some(rights) {
            self.kick_where(|c| c.id == id);
        }
    }

    pub fn unregister(&self, id: ConnId) {
        let Some(c) = self.conns.write().unwrap_or_else(PoisonError::into_inner).remove(&id) else { return };
        // „Zuletzt gesehen“ = Ende der Verbindung (sonst bliebe der Verbindungsbeginn stehen)
        let _ = lock(&self.store).touch_tokens(std::iter::once(&c.token));
        let subs = std::mem::take(&mut *lock(&c.subs));
        for doc in subs {
            self.leave(id, &doc);
        }
    }

    pub fn send_to(&self, to: ConnId, frame: Vec<u8>) {
        if let Some(c) = self.conn(to) {
            c.send(frame);
        }
    }

    // ── Räume ────────────────────────────────────────────────────────

    fn lock_room(room: &Room) -> MutexGuard<'_, RoomState> {
        if room.big.load(Relaxed) {
            if let Ok(g) = room.state.try_lock() {
                return g;
            }
            return heavy(|| lock(&room.state));
        }
        lock(&room.state)
    }

    fn find_room(&self, name: &str) -> Option<Arc<Room>> {
        self.rooms.read().unwrap_or_else(PoisonError::into_inner).get(name).cloned()
    }

    /// Raum aus der Tabelle nehmen (Raumsperre gehalten). Wer schon auf ihn wartet, sieht `dead` und fängt neu an.
    fn retire(&self, name: &str, room: &Arc<Room>, g: &mut RoomState) {
        g.dead = true;
        // Gleich freigeben, auch wenn noch jemand einen Verweis auf den Raum hat.
        g.doc = None;
        self.unlist(g);
        let mut rooms = self.rooms.write().unwrap_or_else(PoisonError::into_inner);
        if rooms.get(name).is_some_and(|r| Arc::ptr_eq(r, room)) {
            rooms.remove(name);
        }
    }

    /// Mit dem geladenen Raum arbeiten (lädt bei Bedarf). Ohne Abonnenten läuft danach die Nachlaufzeit.
    fn with_room<R>(&self, name: &str, f: impl FnOnce(&Room, &mut RoomState) -> Result<R, HubError>) -> Result<R, HubError> {
        loop {
            let room = match self.find_room(name) {
                Some(r) => r,
                None => self.rooms.write().unwrap_or_else(PoisonError::into_inner).entry(name.to_string()).or_default().clone(),
            };
            let mut g = Self::lock_room(&room);
            if g.dead {
                continue;
            }
            if !g.loaded {
                match self.load(name) {
                    Ok(st) => *g = st,
                    Err(e) => {
                        self.retire(name, &room, &mut g);
                        return Err(e);
                    }
                }
                room.big.store(g.bytes >= BIG_DOC, Relaxed);
            }
            let out = f(&room, &mut g);
            self.mark_idle(name, &room, &mut g);
            drop(g);
            self.trim_idle();
            return out;
        }
    }

    /// Hat der Raum keine Abonnenten, beginnt hier (neu) die Nachlaufzeit (Raumsperre gehalten).
    fn mark_idle(&self, name: &str, room: &Arc<Room>, g: &mut RoomState) {
        if !g.subs.is_empty() || !g.loaded || g.dead {
            return;
        }
        let since = Instant::now();
        g.idle_since = Some(since);
        if g.listed.is_none() {
            g.listed = Some(0);
            lock(&self.idle).queue.push_back(IdleRoom { name: name.to_string(), room: Arc::downgrade(room), since });
        }
        self.reweigh(g);
    }

    /// Größe hat sich geändert: Ist der Raum als unbenutzt eingetragen, das Gewicht nachziehen (Raumsperre gehalten).
    fn reweigh(&self, g: &mut RoomState) {
        let Some(old) = g.listed else { return };
        let weight = g.weight();
        if weight != old {
            g.listed = Some(weight);
            let mut idle = lock(&self.idle);
            idle.weight = idle.weight + weight - old;
        }
    }

    /// Zählt nicht mehr als unbenutzt (Raumsperre gehalten, sein Eintrag ist schon entnommen oder läuft ins Leere).
    fn unlist(&self, g: &mut RoomState) {
        if let Some(w) = g.listed.take() {
            lock(&self.idle).weight -= w;
        }
    }

    /// Belegen unbenutzte Docs zu viel Speicher, die am längsten unbenutzten entladen. Ohne Raumsperre aufrufen.
    fn trim_idle(&self) {
        for _ in 0..TRIM_STEPS {
            let (e, may_store) = {
                let mut idle = lock(&self.idle);
                let Some(e) = idle.pop_over(self.cfg.idle_bytes) else { return };
                (e, idle.retry_at.is_none_or(|t| Instant::now() >= t))
            };
            let Some(room) = e.room.upgrade() else { continue };
            let again = |e, since| lock(&self.idle).queue.push_back(IdleRoom { since, ..e });
            let Some(mut g) = Self::try_lock_room(&room) else {
                let since = e.since;
                again(e, since); // gerade in Arbeit
                continue;
            };
            if g.dead {
                continue;
            }
            if !g.subs.is_empty() {
                self.unlist(&mut g); // beim Abmelden wird er neu eingetragen
                continue;
            }
            // Seit dem Eintragen noch einmal benutzt?
            let since = g.idle_since.unwrap_or(e.since);
            let keep = since > e.since || (e.name.ends_with("/_index") && since.elapsed() < INDEX_KEEP);
            if keep || (g.needs_store() && !may_store) {
                again(e, since);
                continue;
            }
            if self.commit_leftover(&room, &mut g, &e.name).is_err() || !self.unload(&e.name, &room, &mut g) {
                // Speichern klappt gerade nicht: geladen lassen. Gespeichertes darf weiter entladen werden.
                lock(&self.idle).retry_at = Some(Instant::now() + RETRY_AFTER);
                again(e, since);
            }
        }
    }

    fn try_lock_room(room: &Room) -> Option<MutexGuard<'_, RoomState>> {
        match room.state.try_lock() {
            Ok(g) => Some(g),
            Err(TryLockError::WouldBlock) => None,
            Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        }
    }

    /// Unbenutztes Doc verdichten und entladen (Raumsperre gehalten). false: Das Verdichten hat nicht geklappt, dann
    /// bleibt es geladen.
    fn unload(&self, name: &str, room: &Arc<Room>, g: &mut RoomState) -> bool {
        if g.needs_store() && !self.compact(g, name) {
            return false;
        }
        self.retire(name, room, g);
        debug!(doc = name, "Doc entladen");
        true
    }

    /// Doc aus der Datenbank aufbauen.
    fn load(&self, name: &str) -> Result<RoomState, HubError> {
        let (space, _) = codec::split_doc(name).ok_or(HubError::BadRequest("Doc-Name ungültig"))?;
        // None: verschlüsselt – nur Verwaltung (Abonnenten, Awareness), Inhalte bleiben in der Datenbank.
        let rows = self
            .read(|st| -> anyhow::Result<_> { if st.space_e2ee(space)?.is_some() { Ok(None) } else { Ok(Some(st.load_updates(name)?)) } })
            .map_err(internal)?;
        let Some(rows) = rows else {
            let rows = self.read(|st| st.update_count(name)).map_err(internal)?;
            return Ok(RoomState { loaded: true, e2ee: true, rows, ..Default::default() });
        };
        let bytes: usize = rows.iter().map(Vec::len).sum();
        let doc = Doc::new();
        heavy_if(bytes >= BIG_DOC, || {
            let mut txn = doc.transact_mut();
            for r in &rows {
                match Update::decode_v1(r) {
                    Ok(u) => {
                        if let Err(e) = txn.apply_update(u) {
                            warn!(doc = name, "gespeichertes Update nicht anwendbar: {e}");
                        }
                    }
                    Err(e) => warn!(doc = name, "gespeichertes Update defekt: {e}"),
                }
            }
        });
        let captured: Arc<Mutex<Option<Vec<u8>>>> = Arc::default();
        let c = captured.clone();
        // Liefert das kanonische Update jeder Änderung – leer bei Wiederholungen (z. B. Step2 mit bekanntem Inhalt).
        doc.observe_update_v1("tandem", move |_, e| {
            let mut slot = lock(&c);
            *slot = Some(match slot.take() {
                Some(prev) => yrs::merge_updates_v1([prev.as_slice(), e.update.as_slice()]).unwrap_or_else(|_| e.update.clone()),
                None => e.update.clone(),
            });
        })
        .map_err(internal)?;
        debug!(doc = name, rows = rows.len(), "Doc geladen");
        Ok(RoomState { loaded: true, doc: Some(doc), rows: rows.len() as i64, bytes, captured, ..Default::default() })
    }

    /// Update speichern, mit `publish` (bekommt die Zeilen-ID) verteilen und für die Änderungsmeldungen vormerken –
    /// alles unter der Schreibsperre: `pending` nennt nie eine Sequenz, bis zu der noch etwas fehlt (siehe oben).
    fn append(&self, g: &RoomState, space: &str, name: &str, data: &[u8], publish: impl FnOnce(u64)) -> Result<(), HubError> {
        let mut st = lock(&self.store);
        let (id, seq) = st.append_update_id(space, name, data, g.e2ee).map_err(internal)?;
        publish(id);
        let mut pending = lock(&self.pending);
        let p = match pending.get_mut(space) {
            Some(p) => p,
            None => pending.entry(space.to_string()).or_default(),
        };
        p.0 = seq;
        if !p.1.contains(name) {
            p.1.insert(name.to_string());
        }
        Ok(())
    }

    /// Neues Update eines geladenen Docs: speichern, dann verteilen, bei Bedarf verdichten.
    fn commit(&self, room: &Room, g: &mut RoomState, from: ConnId, name: &str, canonical: Vec<u8>) -> Result<(), HubError> {
        let (space, _) = codec::split_doc(name).ok_or(HubError::BadRequest("Doc-Name ungültig"))?;
        g.changed = true;
        let frame = codec::sync(name, codec::UPDATE, &canonical);
        if let Err(e) = self.append(g, space, name, &canonical, |_| g.broadcast(from, frame)) {
            // Steht jetzt nur im RAM: zurücklegen, damit es mit dem nächsten Update (oder durch den Janitor)
            // gespeichert und verteilt wird. Sonst fehlte den anderen der Vorgänger.
            *lock(&g.captured) = Some(canonical);
            return Err(e);
        }
        g.rows += 1;
        g.bytes += canonical.len();
        self.reweigh(g);
        room.big.store(g.bytes >= BIG_DOC, Relaxed);
        if g.rows >= self.cfg.compact_rows {
            self.compact(g, name);
        }
        Ok(())
    }

    /// Nach einem Speicherfehler liegen gebliebenen Inhalt speichern und an alle verteilen (meist: nichts zu tun).
    fn commit_leftover(&self, room: &Room, g: &mut RoomState, name: &str) -> Result<(), HubError> {
        while let Some(data) = g.waiting.first() {
            let (space, _) = codec::split_doc(name).ok_or(HubError::BadRequest("Doc-Name ungültig"))?;
            self.append(g, space, name, data, |_| ())?;
            g.rows += 1;
            g.bytes += data.len();
            g.waiting.remove(0);
            self.reweigh(g);
        }
        let left = lock(&g.captured).take();
        left.map_or(Ok(()), |c| self.commit(room, g, 0, name, c))
    }

    /// SYNC-Frame eines Clients verarbeiten.
    pub fn on_sync(&self, conn: ConnId, name: &str, sub: u64, data: &[u8]) -> Result<(), HubError> {
        let t0 = Instant::now();
        let (space, _) = codec::split_doc(name).ok_or(HubError::BadRequest("Doc-Name ungültig"))?;
        let c = self.conn(conn).ok_or(HubError::Forbidden)?;
        let write = c.may_write(space)?;
        match sub {
            codec::STEP1 => {
                let sv = StateVector::decode_v1(data);
                self.with_room(name, |room, g| {
                    // Klappt es noch immer nicht, bleibt es liegen – lesen soll trotzdem gehen.
                    let _ = self.commit_leftover(room, g, name);
                    let doc = g.doc()?;
                    let sv = sv.map_err(|_| HubError::BadRequest("State-Vector defekt"))?;
                    let (diff, server_sv) = heavy_if(g.bytes >= BIG_DOC, || {
                        let txn = doc.transact();
                        (txn.encode_state_as_update_v1(&sv), txn.state_vector().encode_v1())
                    });
                    c.send(codec::sync(name, codec::STEP2, &diff));
                    g.subscribe(&c, name);
                    if write {
                        c.send(codec::sync(name, codec::STEP1, &server_sv));
                    }
                    if let Some(aw) = g.awareness(name) {
                        c.send(aw);
                    }
                    Ok(())
                })
            }
            codec::STEP2 | codec::UPDATE => {
                // Vor der Raumsperre dekodieren; gemeldet wird ein Fehler erst nach den übrigen Prüfungen.
                let update = Update::decode_v1(data);
                let new = self.with_room(name, |room, g| {
                    let doc = g.doc()?;
                    // Noch einmal nachsehen: Auf die Raumsperre gewartet, inzwischen vielleicht getrennt.
                    if !c.may_write(space)? {
                        return Err(HubError::Forbidden);
                    }
                    let update = update.map_err(|_| HubError::BadRequest("Update defekt"))?;
                    if update.is_empty() {
                        return Ok(false);
                    }
                    // Liegt noch etwas von einem Speicherfehler, kennt es auch der Absender nicht unbedingt → an alle.
                    let from = if lock(&g.captured).is_some() { 0 } else { conn };
                    heavy_if(data.len() >= BIG_DOC, || doc.transact_mut().apply_update(update))
                        .map_err(|e| HubError::BadRequest(if e.to_string().is_empty() { "Update" } else { "Update nicht anwendbar" }))?;
                    let canonical = lock(&g.captured).take();
                    if let Some(canonical) = canonical {
                        self.commit(room, g, from, name, canonical)?;
                        return Ok(true);
                    }
                    // Nichts Neues (oder wartet auf fehlende Vorgänger – dann roh sichern, damit nichts verloren geht).
                    if doc.transact().has_missing_updates() {
                        if let Err(e) = self.append(g, space, name, data, |_| ()) {
                            // Steht nur im RAM: wie bei `commit` später nachholen.
                            if !g.waiting.iter().any(|w| w == data) {
                                g.waiting.push(data.to_vec());
                            }
                            return Err(e);
                        }
                        g.rows += 1;
                        g.bytes += data.len();
                    }
                    Ok(false)
                })?;
                if new {
                    c.stats.updates.fetch_add(1, Relaxed);
                    self.metrics.update(&c.user.id, space, Some(t0.elapsed().as_micros() as u64));
                }
                Ok(())
            }
            _ => Err(HubError::BadRequest("Sync-Typ")),
        }
    }

    /// Doc verdichten (Raumsperre gehalten). false: hat nicht geklappt, die Zeilen stehen noch einzeln da.
    fn compact(&self, g: &mut RoomState, name: &str) -> bool {
        // Verschlüsselte Docs verdichtet ein Client (ECOMPACT), der Server kann es nicht.
        let Some(doc) = g.doc.as_ref() else { return true };
        let changed = g.changed;
        let bytes = heavy_if(g.bytes >= BIG_DOC, || {
            let state = doc.transact().encode_state_as_update_v1(&StateVector::default());
            let mut st = lock(&self.store);
            // Eine einzige Zeile ist schon der ganze Stand (neue Notiz): nicht noch einmal schreiben. Außer etwas steht
            // nur im RAM: nach einem Speicherfehler oder weil ein Teil auf Vorgänger wartet.
            let whole = g.rows == 1 && !g.has_leftover() && !doc.transact().has_missing_updates();
            let done = if whole { st.update_count(name).map(|n| n > 0) } else { st.compact(name, &state) };
            let stored = match done {
                Ok(s) => s,
                Err(e) => {
                    warn!(doc = name, "Verdichten fehlgeschlagen: {e}");
                    return None;
                }
            };
            // Ohne Zeilen (Vault inzwischen gelöscht) auch kein Snapshot.
            if changed && stored {
                let ts = now();
                let last = st.last_snapshot_ts(name).ok().flatten().unwrap_or(0);
                if ts - last >= self.cfg.snapshot_every {
                    let _ = st.add_snapshot(name, ts, &state);
                }
            }
            Some(state.len())
        });
        let Some(bytes) = bytes else { return false };
        g.rows = 1;
        g.bytes = bytes;
        self.reweigh(g);
        debug!(doc = name, bytes, "verdichtet");
        true
    }

    // ── Ende-zu-Ende-verschlüsselte Spaces ───────────────────────────

    /// Raum eines verschlüsselten Docs (lädt bei Bedarf); Fehler, wenn der Space Klartext ist.
    fn with_e2ee_room<R>(&self, name: &str, f: impl FnOnce(&mut RoomState) -> Result<R, HubError>) -> Result<R, HubError> {
        self.with_room(name, |_, g| if g.e2ee { f(g) } else { Err(HubError::BadRequest("Space ist nicht Ende-zu-Ende-verschlüsselt")) })
    }

    /// ESUB: verschlüsseltes Doc abonnieren und alle Log-Zeilen nach `since` schicken.
    /// Abo und Lesen geschehen unter derselben Sperre – spätere Zeilen kommen sicher per EUPD.
    pub fn on_esub(&self, conn: ConnId, name: &str, since: u64) -> Result<(), HubError> {
        let (space, _) = codec::split_doc(name).ok_or(HubError::BadRequest("Doc-Name ungültig"))?;
        let c = self.conn(conn).ok_or(HubError::Forbidden)?;
        c.may_write(space)?;
        self.with_e2ee_room(name, |g| {
            let (rows, total) = self.read(|st| anyhow::Ok((st.load_updates_since(name, since)?, st.update_count(name)?))).map_err(internal)?;
            c.send(codec::elog(name, total as u64, rows.iter().map(|(id, d)| (*id, d.as_slice()))));
            g.subscribe(&c, name);
            g.rows = total;
            if let Some(aw) = g.awareness(name) {
                c.send(aw);
            }
            Ok(())
        })
    }

    /// EUPD: verschlüsseltes Update unverändert anhängen, an die anderen Abonnenten verteilen, dem Absender
    /// die Zeilen-ID bestätigen (EACK).
    pub fn on_eupd(&self, conn: ConnId, name: &str, data: &[u8]) -> Result<(), HubError> {
        let t0 = Instant::now();
        let (space, _) = codec::split_doc(name).ok_or(HubError::BadRequest("Doc-Name ungültig"))?;
        let c = self.conn(conn).ok_or(HubError::Forbidden)?;
        if !c.may_write(space)? {
            return Err(HubError::Forbidden);
        }
        if data.is_empty() {
            return Err(HubError::BadRequest("Update leer"));
        }
        self.with_e2ee_room(name, |g| {
            // Noch einmal nachsehen: Auf die Raumsperre gewartet, inzwischen vielleicht getrennt.
            if !c.may_write(space)? {
                return Err(HubError::Forbidden);
            }
            self.append(g, space, name, data, |id| {
                g.broadcast(conn, codec::eupd(name, id, data));
                c.send(codec::eack(name, id));
            })?;
            g.rows += 1;
            g.changed = true;
            Ok(())
        })?;
        c.stats.updates.fetch_add(1, Relaxed);
        self.metrics.update(&c.user.id, space, Some(t0.elapsed().as_micros() as u64));
        Ok(())
    }

    /// ECOMPACT: Ein Client hat alle Zeilen bis `upto` gelesen und schickt den verschlüsselten Gesamtstand.
    /// Ersetzt das Log bis dorthin; dient außerdem als Snapshot für die Versionsgeschichte.
    pub fn on_ecompact(&self, conn: ConnId, name: &str, upto: u64, data: &[u8]) -> Result<(), HubError> {
        let (space, _) = codec::split_doc(name).ok_or(HubError::BadRequest("Doc-Name ungültig"))?;
        if !self.conn(conn).ok_or(HubError::Forbidden)?.may_write(space)? {
            return Err(HubError::Forbidden);
        }
        if data.is_empty() {
            return Err(HubError::BadRequest("Stand leer"));
        }
        self.with_e2ee_room(name, |g| {
            let (n, rows) = heavy_if(data.len() >= BIG_DOC, || {
                let mut st = lock(&self.store);
                let n = st.compact_upto(name, upto, data).map_err(|_| HubError::BadRequest("Verdichten nicht möglich"))?;
                let ts = now();
                let last = st.last_snapshot_ts(name).ok().flatten().unwrap_or(0);
                if ts - last >= self.cfg.snapshot_every {
                    let _ = st.add_snapshot(name, ts, data);
                }
                Ok((n, st.update_count(name).unwrap_or(1)))
            })?;
            g.rows = rows;
            debug!(doc = name, replaced = n, bytes = data.len(), "vom Client verdichtet");
            Ok(())
        })
    }

    // ── Awareness, Abmelden ──────────────────────────────────────────

    pub fn on_awareness(&self, conn: ConnId, name: &str, data: &[u8]) -> Result<(), HubError> {
        let (space, _) = codec::split_doc(name).ok_or(HubError::BadRequest("Doc-Name ungültig"))?;
        if data.len() > 64 * 1024 {
            return Err(HubError::BadRequest("Awareness zu groß"));
        }
        let entries = codec::decode_awareness(data).map_err(|_| HubError::BadRequest("Awareness defekt"))?;
        self.metrics.awareness();
        self.conn(conn).ok_or(HubError::Forbidden)?.may_write(space)?;
        let Some(room) = self.find_room(name) else { return Ok(()) };
        let mut g = Self::lock_room(&room);
        if !g.subs.contains_key(&conn) {
            return Ok(());
        }
        for e in entries {
            if e.state == "null" {
                g.aw.remove(&e.client);
            } else {
                g.aw.insert(e.client, (e, conn));
            }
        }
        g.broadcast(conn, codec::awareness(name, data));
        Ok(())
    }

    pub fn on_unsub(&self, conn: ConnId, name: &str) {
        if let Some(c) = self.conn(conn) {
            lock(&c.subs).remove(name);
        }
        self.leave(conn, name);
    }

    fn leave(&self, conn: ConnId, name: &str) {
        let Some(room) = self.find_room(name) else { return };
        let mut g = Self::lock_room(&room);
        g.subs.remove(&conn);
        let gone: Vec<AwEntry> =
            g.aw.iter().filter(|(_, (_, c))| *c == conn).map(|(_, (e, _))| AwEntry { client: e.client, clock: e.clock + 1, state: "null".into() }).collect();
        for e in &gone {
            g.aw.remove(&e.client);
        }
        if !gone.is_empty() {
            g.broadcast(0, codec::awareness(name, &codec::encode_awareness(&gone)));
        }
        self.mark_idle(name, &room, &mut g);
        drop(g);
        self.trim_idle();
    }

    // ── Änderungsmeldungen ───────────────────────────────────────────

    pub fn on_catchup(&self, conn: ConnId, space: &str, since: u64) -> Result<(), HubError> {
        let c = self.conn(conn).ok_or(HubError::Forbidden)?;
        c.may_write(space)?;
        let _feed = lock(&self.feed);
        let (seq, docs) = self
            .read(|st| -> anyhow::Result<_> {
                // Ein Lesestand für beide Abfragen: Kein Doc mit höherer Sequenz als der gemeldeten.
                let _tx = st.conn.unchecked_transaction()?;
                let seq = st.space_seq(space)?;
                // Client ist „aus der Zukunft“ (Server-DB zurückgesetzt) → alles melden.
                let since = if since > seq { 0 } else { since };
                Ok((seq, st.changed_since(space, since)?))
            })
            .map_err(internal)?;
        // Gelesen wird auch, was gerade erst gespeichert und noch nicht verteilt ist: den laufenden Schreiber abwarten.
        drop(lock(&self.store));
        // In Portionen, damit einzelne Frames klein bleiben.
        if docs.is_empty() {
            c.send(codec::changes(space, seq, &[]));
        }
        for chunk in docs.chunks(500) {
            let refs: Vec<&str> = chunk.iter().map(String::as_str).collect();
            c.send(codec::changes(space, seq, &refs));
        }
        Ok(())
    }

    /// Gesammelte Änderungsmeldungen verschicken (periodisch aufrufen).
    pub fn flush_changes(&self) {
        let _feed = lock(&self.feed);
        let pending = std::mem::take(&mut *lock(&self.pending));
        if pending.is_empty() {
            return;
        }
        let conns = self.all_conns();
        for (space, (seq, docs)) in pending {
            // Lese-API (SSE): nur senden, wenn jemand zuhört
            if self.changes_tx.receiver_count() > 0 {
                let mut list: Vec<String> = docs.iter().cloned().collect();
                list.sort();
                let _ = self.changes_tx.send(Arc::new(SpaceChanges { space: space.clone(), seq, docs: list }));
            }
            // Wer keines der Docs abonniert hat, bekommt dieselbe Meldung.
            let mut full: Option<Bytes> = None;
            for c in conns.iter().filter(|c| c.has_space(&space)) {
                let list: Vec<&str> = {
                    let subs = lock(&c.subs);
                    docs.iter().filter(|d| !subs.contains(*d)).map(String::as_str).collect()
                };
                // Auch ohne Docs senden, damit der Client seine Sequenz nachzieht.
                if list.len() == docs.len() {
                    c.send(full.get_or_insert_with(|| codec::changes(&space, seq, &list).into()).clone());
                } else {
                    c.send(codec::changes(&space, seq, &list));
                }
            }
        }
    }

    // ── Entladen, Beenden ────────────────────────────────────────────

    fn all_rooms(&self) -> Vec<(String, Arc<Room>)> {
        self.rooms.read().unwrap_or_else(PoisonError::into_inner).iter().map(|(k, r)| (k.clone(), r.clone())).collect()
    }

    /// Unbenutzte Docs entladen (vorher verdichten), periodisch aufrufen.
    pub fn janitor(&self) {
        let now = Instant::now();
        for (name, room) in self.all_rooms() {
            // Gerade in Arbeit → nicht unbenutzt
            let Some(mut g) = Self::try_lock_room(&room) else { continue };
            if g.dead {
                continue;
            }
            // Panik beim ersten Zugriff: nie als unbenutzt eingetragen bzw. gar nicht geladen
            if !g.loaded {
                self.retire(&name, &room, &mut g);
                continue;
            }
            if g.listed.is_none() && g.idle_since.is_none() {
                self.mark_idle(&name, &room, &mut g);
            }
            // Nach einem Speicherfehler regulär nachholen, auch bei offenen Docs. Klappt es nicht, bleibt das Doc
            // geladen – außer der Vault ist gelöscht, dann gibt es nichts mehr zu retten.
            if self.commit_leftover(&room, &mut g, &name).is_err() {
                let space = name.split('/').next().unwrap_or_default();
                if !matches!(self.read(|st| st.space_exists(space)), Ok(false)) {
                    continue;
                }
            }
            let idle = g.subs.is_empty() && g.idle_since.is_some_and(|t| now.saturating_duration_since(t) >= self.cfg.unload_after);
            if !idle {
                continue;
            }
            // Klappt das Verdichten nicht, versucht es der nächste Durchgang wieder.
            self.unload(&name, &room, &mut g);
        }
        // Einträge entladener Räume aufräumen (gezählt werden sie schon nicht mehr).
        lock(&self.idle).queue.retain(|e| e.room.strong_count() > 0);
    }

    /// Beim Beenden: alle geänderten Docs verdichten.
    pub fn shutdown(&self) {
        for (name, room) in self.all_rooms() {
            let mut g = Self::lock_room(&room);
            // Scheitert es, versucht es das Verdichten noch einmal mit dem ganzen Stand.
            let _ = self.commit_leftover(&room, &mut g, &name);
            if g.needs_store() {
                self.compact(&mut g, &name);
            }
            self.retire(&name, &room, &mut g);
        }
    }

    /// Alle geladenen Docs eines Space verwerfen (nach dem Löschen des Space).
    pub fn drop_space(&self, space: &str) {
        let prefix = format!("{space}/");
        for (name, room) in self.all_rooms().into_iter().filter(|(k, _)| k.starts_with(&prefix)) {
            let mut g = Self::lock_room(&room);
            self.retire(&name, &room, &mut g);
        }
        lock(&self.pending).remove(space);
    }

    // ── Lesen und Ändern durch den Server ────────────────────────────

    /// Doc lesen – aus dem RAM, falls geladen, sonst kurz aus der Datenbank (ohne es zu behalten).
    /// Der Index eines Space bleibt danach wie ein verlassenes Doc kurz geladen: Wer Dateien einzeln abruft,
    /// baut ihn sonst für jede neu auf.
    pub fn read_doc<R>(&self, name: &str, f: impl FnOnce(&Doc) -> R) -> Result<R, HubError> {
        heavy(|| {
            if name.ends_with("/_index") {
                return self.with_room(name, |_, g| Ok(f(g.doc()?)));
            }
            if let Some(room) = self.find_room(name) {
                let g = Self::lock_room(&room);
                if g.loaded && !g.dead {
                    return Ok(f(g.doc()?));
                }
            }
            Ok(f(self.load(name)?.doc()?))
        })
    }

    /// Änderung durch den Server selbst (Admin-Oberfläche): wie ein Client-Update speichern,
    /// an alle Abonnenten verteilen und als CHANGES melden. Liefert das Ergebnis von `f`.
    pub fn edit_doc<R>(&self, name: &str, f: impl FnOnce(&Doc) -> R) -> Result<R, HubError> {
        let (space, _) = codec::split_doc(name).ok_or(HubError::BadRequest("Doc-Name ungültig"))?;
        heavy(|| {
            self.with_room(name, |room, g| {
                let out = f(g.doc()?);
                let canonical = lock(&g.captured).take();
                if let Some(canonical) = canonical {
                    self.commit(room, g, 0, name, canonical)?;
                    self.metrics.update("admin-web", space, None);
                }
                Ok(out)
            })
        })
    }

    // ── Auskunft, Trennen ────────────────────────────────────────────

    pub fn status(&self) -> serde_json::Value {
        let conns = self.all_conns();
        serde_json::json!({
            "connections": conns.len(),
            "rooms": self.rooms.read().unwrap_or_else(PoisonError::into_inner).len(),
            "users_online": conns.iter().map(|c| &c.user.id).collect::<HashSet<_>>().len(),
            "devices": conns.iter().map(|c| format!("{} ({})", c.user.id, c.device)).collect::<Vec<_>>(),
        })
    }

    /// Wer ist gerade verbunden – je Space: Nutzer, Gerät und abonnierte Docs.
    pub fn online(&self, space: Option<&str>) -> Vec<serde_json::Value> {
        let prefix = space.map(|s| format!("{s}/"));
        self.all_conns()
            .iter()
            .filter(|c| space.is_none_or(|s| c.has_space(s)))
            .map(|c| {
                let docs: Vec<String> = lock(&c.subs).iter().filter(|d| prefix.as_deref().is_none_or(|p| d.starts_with(p))).cloned().collect();
                let s = &c.stats;
                let ld = |a: &AtomicU64| a.load(Relaxed);
                let rtt = ld(&s.rtt_us);
                serde_json::json!({ "user": c.user.id, "name": c.user.name, "color": c.user.color, "device": c.device,
                    "token": &c.token[..12.min(c.token.len())], "deviceId": &c.token[..12.min(c.token.len())], "docs": docs,
                    "rttMs": if rtt > 0 { serde_json::json!((rtt as f64 / 100.0).round() / 10.0) } else { serde_json::Value::Null },
                    "bytesIn": ld(&s.bytes_in), "bytesOut": ld(&s.bytes_out), "updates": ld(&s.updates), "since": ld(&s.connected_at) })
            })
            .collect()
    }

    /// Verbindungen trennen, deren Nutzer bzw. Token passt (danach melden sich die Geräte neu an
    /// und bekommen ihre aktuellen Rechte – oder werden abgewiesen). Wirkt sofort: Die Verbindung verliert alle
    /// Rechte, auch wenn der Client das Schließen ignoriert.
    pub fn kick_where(&self, pred: impl Fn(&ConnInfo) -> bool) -> usize {
        let mut n = 0;
        for c in self.all_conns().iter().filter(|c| pred(c)) {
            // In dieser Reihenfolge: Andersherum bekäme der Client für ein gerade laufendes Frame noch „kein Zugriff“.
            c.close.close();
            c.spaces.write().unwrap_or_else(PoisonError::into_inner).clear();
            n += 1;
        }
        n
    }

    /// sha256-Hashes aller verbundenen Geräte-Tokens.
    pub fn online_tokens(&self) -> HashSet<String> {
        self.all_conns().iter().map(|c| c.token.clone()).collect()
    }

    /// Für den Minutentakt: Zahl der Verbindungen und ihre letzten Ping-Laufzeiten (µs).
    pub fn conn_rtts(&self) -> (u64, Vec<u64>) {
        let conns = self.all_conns();
        (conns.len() as u64, conns.iter().map(|c| c.stats.rtt_us.load(Relaxed)).collect())
    }

    /// Alle Verbindungen eines Nutzers schließen (z. B. nach Widerruf).
    pub fn kick_all(&self) {
        self.kick_where(|_| true);
        info!("alle Verbindungen geschlossen");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use yrs::{GetString, Text};

    fn hub() -> Arc<Hub> {
        let st = Store::open(Path::new(":memory:")).unwrap();
        st.add_user("a", "A", None).unwrap();
        st.add_space("sp", "Sp").unwrap();
        st.set_member("sp", "a", "write").unwrap();
        Hub::new(st, Config::default())
    }

    fn user() -> User {
        User { id: "a".into(), name: "A".into(), color: "#000".into() }
    }

    /// Ungebundenes Gerät: Der erste Zugriff legt den Vault fest, danach ist der andere Vault der Person tabu.
    #[test]
    fn device_binds_to_first_vault() {
        let h = hub();
        let token = {
            let st = h.store.lock().unwrap();
            st.add_space("zwei", "Zwei").unwrap();
            st.set_member("zwei", "a", "write").unwrap();
            crate::db::sha256_hex(st.issue_token("a", "d").unwrap().as_bytes())
        };
        let (tx, _rx) = mpsc::channel(100);
        let spaces = HashMap::from([("sp".to_string(), "write".to_string()), ("zwei".to_string(), "write".to_string())]);
        let c = h.register(tx, Default::default(), user(), "d".into(), token, spaces, Default::default());
        let step1 = StateVector::default().encode_v1();
        assert!(!h.bind_conn(c, "fremd").unwrap(), "ohne Zugriff keine Bindung");
        h.on_sync(c, "zwei/x", codec::STEP1, &step1).unwrap();
        assert!(h.bind_conn(c, "sp").unwrap());
        h.on_sync(c, "sp/x", codec::STEP1, &step1).unwrap();
        assert!(matches!(h.on_sync(c, "zwei/y", codec::STEP1, &step1), Err(HubError::Forbidden)));
        assert!(matches!(h.on_catchup(c, "zwei", 0), Err(HubError::Forbidden)));
        assert_eq!(h.online(Some("zwei")).len(), 0, "zählt nicht mehr als online im anderen Vault");
        assert_eq!(h.online(Some("sp")).len(), 1);
    }

    #[test]
    fn repeated_and_delete_only_updates() {
        let h = hub();
        let (tx, mut rx) = mpsc::channel(100);
        let spaces = HashMap::from([("sp".to_string(), "write".to_string())]);
        let c = h.register(tx, Default::default(), user(), "d".into(), "t".into(), spaces, Default::default());
        h.on_sync(c, "sp/x", codec::STEP1, &StateVector::default().encode_v1()).unwrap();

        let client = Doc::new();
        let t = client.get_or_insert_text("content");
        let u1 = {
            let mut txn = client.transact_mut();
            t.insert(&mut txn, 0, "hallo welt");
            txn.encode_update_v1()
        };
        h.on_sync(c, "sp/x", codec::UPDATE, &u1).unwrap();
        // Wiederholung: nichts Neues → keine neue Zeile
        h.on_sync(c, "sp/x", codec::STEP2, &u1).unwrap();
        assert_eq!(h.store.lock().unwrap_or_else(|e| e.into_inner()).update_count("sp/x").unwrap(), 1);
        // Reine Löschung ändert den State-Vector nicht, muss aber gespeichert werden
        let u2 = {
            let mut txn = client.transact_mut();
            t.remove_range(&mut txn, 5, 5);
            txn.encode_update_v1()
        };
        h.on_sync(c, "sp/x", codec::UPDATE, &u2).unwrap();
        assert_eq!(h.store.lock().unwrap_or_else(|e| e.into_inner()).update_count("sp/x").unwrap(), 2);

        // Nach Entladen + Neuladen ist der Text korrekt
        h.on_unsub(c, "sp/x");
        {
            let room = h.find_room("sp/x").unwrap();
            lock(&room.state).idle_since = Some(Instant::now() - Duration::from_secs(60));
        }
        h.janitor();
        assert_eq!(h.status()["rooms"], 0);
        assert_eq!(h.store.lock().unwrap_or_else(|e| e.into_inner()).update_count("sp/x").unwrap(), 1, "beim Entladen verdichtet");
        while rx.try_recv().is_ok() {}
        h.on_sync(c, "sp/x", codec::STEP1, &StateVector::default().encode_v1()).unwrap();
        let Out::Frame(f) = rx.try_recv().unwrap();
        let mut r = codec::Reader::new(&f);
        assert_eq!(r.var_uint().unwrap(), codec::SYNC);
        r.string().unwrap();
        assert_eq!(r.var_uint().unwrap(), codec::STEP2);
        let upd = r.bytes().unwrap();
        let d2 = Doc::new();
        let t2 = d2.get_or_insert_text("content");
        d2.transact_mut().apply_update(Update::decode_v1(upd).unwrap()).unwrap();
        assert_eq!(t2.get_string(&d2.transact()), "hallo");
    }

    #[test]
    fn reader_cannot_write() {
        let h = hub();
        let (tx, _rx) = mpsc::channel(100);
        let c = h.register(tx, Default::default(), user(), "d".into(), "t".into(), HashMap::from([("sp".to_string(), "read".to_string())]), Default::default());
        h.on_sync(c, "sp/x", codec::STEP1, &StateVector::default().encode_v1()).unwrap();
        let client = Doc::new();
        let t = client.get_or_insert_text("content");
        let u = {
            let mut txn = client.transact_mut();
            t.insert(&mut txn, 0, "x");
            txn.encode_update_v1()
        };
        assert!(matches!(h.on_sync(c, "sp/x", codec::UPDATE, &u), Err(HubError::Forbidden)));
        assert!(matches!(h.on_sync(c, "other/x", codec::STEP1, &[0]), Err(HubError::Forbidden)));
    }

    fn frames(rx: &mut mpsc::Receiver<Out>) -> Vec<Vec<u8>> {
        let mut v = Vec::new();
        while let Ok(Out::Frame(f)) = rx.try_recv() {
            v.push(f.to_vec());
        }
        v
    }

    /// ELOG lesen → (total, [(id, data)])
    fn read_elog(f: &[u8]) -> (u64, Vec<(u64, Vec<u8>)>) {
        let mut r = codec::Reader::new(f);
        assert_eq!(r.var_uint().unwrap(), codec::ELOG);
        r.string().unwrap();
        let total = r.var_uint().unwrap();
        let n = r.var_uint().unwrap();
        (total, (0..n).map(|_| (r.var_uint().unwrap(), r.bytes().unwrap().to_vec())).collect())
    }

    #[test]
    fn e2ee_relay() {
        let h = hub();
        {
            let st = h.store.lock().unwrap();
            st.add_space("enc", "Enc").unwrap();
            st.set_member("enc", "a", "write").unwrap();
            st.set_space_e2ee("enc", Some(crate::db::E2EE_PENDING)).unwrap();
            st.set_space_e2ee("enc", Some("{\"v\":1}")).unwrap();
        }
        let spaces = HashMap::from([("enc".to_string(), "write".to_string())]);
        let (tx1, mut rx1) = mpsc::channel(100);
        let (tx2, mut rx2) = mpsc::channel(100);
        let c1 = h.register(tx1, Default::default(), user(), "d1".into(), "t1".into(), spaces.clone(), Default::default());
        let c2 = h.register(tx2, Default::default(), user(), "d2".into(), "t2".into(), spaces, Default::default());

        // Klartext-Yjs ist in verschlüsselten Spaces gesperrt, ebenso der Server-Lesezugriff
        assert!(matches!(h.on_sync(c1, "enc/x", codec::STEP1, &StateVector::default().encode_v1()), Err(HubError::E2ee)));
        assert!(matches!(h.read_doc("enc/x", |_| ()), Err(HubError::E2ee)));
        // …und umgekehrt keine E-Frames in Klartext-Spaces
        assert!(h.on_esub(c1, "sp/x", 0).is_err());

        h.on_esub(c1, "enc/x", 0).unwrap();
        h.on_esub(c2, "enc/x", 0).unwrap();
        assert_eq!(read_elog(&frames(&mut rx1)[0]), (0, vec![]));
        frames(&mut rx2);

        h.on_eupd(c1, "enc/x", b"chiffre-1").unwrap();
        h.on_eupd(c1, "enc/x", b"chiffre-2").unwrap();
        // Absender bekommt EACKs, der andere die Updates unverändert
        let f1 = frames(&mut rx1);
        assert_eq!(f1.len(), 2);
        let mut r = codec::Reader::new(&f1[1]);
        assert_eq!(r.var_uint().unwrap(), codec::EACK);
        r.string().unwrap();
        let id2 = r.var_uint().unwrap();
        let f2 = frames(&mut rx2);
        assert_eq!(f2.len(), 2);
        assert_eq!(f2[1], codec::eupd("enc/x", id2, b"chiffre-2"));

        // Nachladen ab 0 → beide Zeilen; ab id2 → nichts
        h.on_esub(c2, "enc/x", 0).unwrap();
        let (total, rows) = read_elog(&frames(&mut rx2)[0]);
        assert_eq!((total, rows.len()), (2, 2));
        assert_eq!(rows[1], (id2, b"chiffre-2".to_vec()));
        h.on_esub(c2, "enc/x", id2).unwrap();
        assert_eq!(read_elog(&frames(&mut rx2)[0]).1.len(), 0);

        // Verdichten durch den Client: Zeile behält die ID id2, Snapshot entsteht
        h.on_eupd(c1, "enc/x", b"chiffre-3").unwrap();
        h.on_ecompact(c1, "enc/x", id2, b"gesamt-1-2").unwrap();
        h.on_esub(c2, "enc/x", 0).unwrap();
        let (_, rows) = read_elog(frames(&mut rx2).last().unwrap());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], (id2, b"gesamt-1-2".to_vec()));
        assert_eq!(rows[1].1, b"chiffre-3".to_vec());
        assert_eq!(h.store.lock().unwrap().snapshots("enc/x").unwrap().len(), 1);
        // Fremde Zeilen-ID → abgelehnt
        assert!(h.on_ecompact(c1, "enc/x", 999_999, b"x").is_err());

        // Lesende dürfen nichts anhängen
        let (tx3, _rx3) = mpsc::channel(100);
        let c3 = h.register(tx3, Default::default(), user(), "d3".into(), "t3".into(), HashMap::from([("enc".to_string(), "read".to_string())]), Default::default());
        assert!(matches!(h.on_eupd(c3, "enc/x", b"x"), Err(HubError::Forbidden)));
        // Verschlüsselung lässt sich bei Inhalt nicht mehr umschalten
        assert!(h.store.lock().unwrap().set_space_e2ee("enc", None).is_err());
    }

    #[test]
    fn full_channel_still_closes() {
        use futures_util::FutureExt;
        let h = hub();
        let (tx, _rx) = mpsc::channel(1);
        let close = Arc::new(Closer::default());
        let c = h.register(tx, close.clone(), user(), "d".into(), "t".into(), HashMap::new(), Default::default());
        h.send_to(c, vec![1]);
        assert!(close.writer.notified().now_or_never().is_none(), "Platz im Kanal → offen lassen");
        h.send_to(c, vec![2]); // Kanal voll
        assert!(close.writer.notified().now_or_never().is_some(), "Schließsignal darf nicht verloren gehen");
        assert!(close.reader.notified().now_or_never().is_some(), "auch der Leser hört auf");
    }

    // ── Nebenläufigkeit (echte Threads, Datei-Datenbank mit Leseverbindungen) ──

    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn file_hub(cfg: Config) -> (Dir, Arc<Hub>) {
        let dir = Dir(std::env::temp_dir().join(format!("tandem-hub-{}", crate::db::random_token(6))));
        let mut st = Store::open(&dir.0.join("t.db")).unwrap();
        st.checkpoint_in_background().unwrap();
        st.add_user("a", "A", None).unwrap();
        for sp in ["sp", "enc"] {
            st.add_space(sp, sp).unwrap();
            st.set_member(sp, "a", "write").unwrap();
        }
        st.set_space_e2ee("enc", Some("{\"v\":1}")).unwrap();
        (dir, Hub::new(st, cfg))
    }

    fn connect(h: &Hub) -> (ConnId, mpsc::Receiver<Out>) {
        let (tx, rx) = mpsc::channel(100_000);
        let spaces = HashMap::from([("sp".to_string(), "write".to_string()), ("enc".to_string(), "write".to_string())]);
        (h.register(tx, Default::default(), user(), "d".into(), "t".into(), spaces, Default::default()), rx)
    }

    /// Kleiner Client: eigenes Doc, Änderungen als Updates.
    fn insert(doc: &Doc, at_end: bool, s: &str) -> Vec<u8> {
        let t = doc.get_or_insert_text("content");
        let mut txn = doc.transact_mut();
        let at = if at_end { t.len(&txn) } else { 0 };
        t.insert(&mut txn, at, s);
        txn.encode_update_v1()
    }

    fn text(doc: &Doc) -> String {
        doc.get_or_insert_text("content").get_string(&doc.transact())
    }

    /// Alle SYNC-Frames zu `name` in `doc` einspielen; liefert die Zahl der UPDATE-Frames.
    fn apply_frames(doc: &Doc, name: &str, rx: &mut mpsc::Receiver<Out>) -> usize {
        let mut n = 0;
        for f in frames(rx) {
            let mut r = codec::Reader::new(&f);
            if r.var_uint().unwrap() != codec::SYNC || r.string().unwrap() != name {
                continue;
            }
            let sub = r.var_uint().unwrap();
            if sub != codec::STEP1 {
                doc.transact_mut().apply_update(Update::decode_v1(r.bytes().unwrap()).unwrap()).unwrap();
                n += usize::from(sub == codec::UPDATE);
            }
        }
        n
    }

    fn stored(h: &Hub, name: &str) -> String {
        text(h.load(name).unwrap().doc().unwrap())
    }

    /// Viele Schreiber auf einem gemeinsamen und je einem eigenen Doc: Alle Kopien, der Server und die Datenbank
    /// stimmen überein, die Sequenz ist lückenlos, und das Verdichten mittendrin ändert daran nichts.
    #[test]
    fn parallel_writers_converge() {
        let (_dir, h) = file_hub(Config { compact_rows: 25, ..Default::default() });
        const W: usize = 6;
        const N: usize = 150;
        let docs: Vec<Doc> = std::thread::scope(|s| {
            let js: Vec<_> = (0..W)
                .map(|w| {
                    let h = &h;
                    s.spawn(move || {
                        let (c, rx) = connect(h);
                        let sv = StateVector::default().encode_v1();
                        let own = format!("sp/own{w}");
                        h.on_sync(c, "sp/both", codec::STEP1, &sv).unwrap();
                        h.on_sync(c, &own, codec::STEP1, &sv).unwrap();
                        let (both, mine) = (Doc::new(), Doc::new());
                        for i in 0..N {
                            h.on_sync(c, "sp/both", codec::UPDATE, &insert(&both, i % 2 == 0, &format!("{w}.{i} "))).unwrap();
                            h.on_sync(c, &own, codec::UPDATE, &insert(&mine, true, &format!("{i} "))).unwrap();
                            if i % 40 == 0 {
                                h.flush_changes();
                            }
                        }
                        (c, rx, both, mine, own)
                    })
                })
                .collect();
            let done: Vec<_> = js.into_iter().map(|j| j.join().unwrap()).collect();
            done.into_iter()
                .map(|(_, mut rx, both, mine, own)| {
                    apply_frames(&both, "sp/both", &mut rx);
                    assert_eq!(text(&mine), stored(&h, &own));
                    both
                })
                .collect()
        });
        let want = text(&docs[0]);
        assert_eq!(want.split_whitespace().count(), W * N, "kein Update verloren");
        for d in &docs {
            assert_eq!(text(d), want);
        }
        assert_eq!(h.read_doc("sp/both", text).unwrap(), want);
        assert_eq!(stored(&h, "sp/both"), want, "Datenbank = RAM");
        assert_eq!(h.read(|st| st.space_seq("sp")).unwrap(), (2 * W * N) as u64, "Sequenz lückenlos");
        // Nach dem Beenden (alles verdichtet) derselbe Stand
        h.shutdown();
        assert_eq!(stored(&h, "sp/both"), want);
        assert_eq!(h.read(|st| st.update_count("sp/both")).unwrap(), 1);
    }

    /// Abonnieren, während andere schreiben: Step2 + spätere Updates ergeben immer den vollen Stand.
    /// Gleichzeitig wird das Doc ständig entladen und neu geladen.
    #[test]
    fn subscribe_and_unload_while_writing() {
        let (_dir, h) = file_hub(Config { unload_after: Duration::ZERO, compact_rows: 40, ..Default::default() });
        let stop = AtomicBool::new(false);
        const N: usize = 300;
        std::thread::scope(|s| {
            let _stop = StopOnDrop(&stop);
            let writers: Vec<_> = (0..2)
                .map(|w| {
                    let h = &h;
                    s.spawn(move || {
                        let (c, _rx) = connect(h);
                        let d = Doc::new();
                        for i in 0..N {
                            // Ohne eigenes Abo: Der Raum ist zwischendurch leer und darf entladen werden.
                            h.on_sync(c, "sp/x", codec::UPDATE, &insert(&d, true, &format!("{w}.{i} "))).unwrap();
                        }
                    })
                })
                .collect();
            let cleaner = s.spawn(|| {
                while !stop.load(Relaxed) {
                    h.janitor();
                    std::thread::yield_now();
                }
            });
            let readers: Vec<_> = (0..3)
                .map(|_| {
                    let (h, stop) = (&h, &stop);
                    s.spawn(move || {
                        let mut kept = Vec::new();
                        while !stop.load(Relaxed) {
                            let (c, rx) = connect(h);
                            h.on_sync(c, "sp/x", codec::STEP1, &StateVector::default().encode_v1()).unwrap();
                            std::thread::sleep(Duration::from_millis(1));
                            if kept.len() < 3 {
                                kept.push(rx); // bleibt bis zum Ende abonniert
                            } else {
                                h.unregister(c);
                            }
                        }
                        kept
                    })
                })
                .collect();
            for w in writers {
                w.join().unwrap();
            }
            stop.store(true, Relaxed);
            cleaner.join().unwrap();
            let want = stored(&h, "sp/x");
            assert_eq!(want.split_whitespace().count(), 2 * N, "nichts verloren");
            for mut rx in readers.into_iter().flat_map(|r| r.join().unwrap()) {
                let d = Doc::new();
                apply_frames(&d, "sp/x", &mut rx);
                assert_eq!(text(&d), want, "Abo + Updates = voller Stand");
            }
        });
        assert_eq!(h.read(|st| st.space_seq("sp")).unwrap(), (2 * N) as u64);
    }

    /// Verschlüsselte Docs: ELOG ab der letzten bekannten Zeile + EUPD ergibt jede Zeile genau einmal, in Reihenfolge.
    #[test]
    fn e2ee_subscribe_while_writing() {
        let (_dir, h) = file_hub(Config::default());
        const N: usize = 200;
        std::thread::scope(|s| {
            let writers: Vec<_> = (0..3)
                .map(|w| {
                    let h = &h;
                    s.spawn(move || {
                        let (c, mut rx) = connect(h);
                        for i in 0..N {
                            h.on_eupd(c, "enc/x", format!("{w}.{i}").as_bytes()).unwrap();
                        }
                        let acks = frames(&mut rx).len();
                        assert_eq!(acks, N, "jedes Update bestätigt");
                    })
                })
                .collect();
            let readers: Vec<_> = (0..4)
                .map(|i| {
                    let h = &h;
                    s.spawn(move || {
                        std::thread::sleep(Duration::from_millis(2 * i));
                        let (c, rx) = connect(h);
                        h.on_esub(c, "enc/x", 0).unwrap();
                        rx
                    })
                })
                .collect();
            for w in writers {
                w.join().unwrap();
            }
            let all: Vec<u64> = h.read(|st| st.load_updates_since("enc/x", 0)).unwrap().iter().map(|r| r.0).collect();
            assert_eq!(all.len(), 3 * N);
            for r in readers {
                let mut rx = r.join().unwrap();
                let fs = frames(&mut rx);
                let mut ids: Vec<u64> = read_elog(&fs[0]).1.iter().map(|r| r.0).collect();
                for f in &fs[1..] {
                    let mut r = codec::Reader::new(f);
                    assert_eq!(r.var_uint().unwrap(), codec::EUPD);
                    r.string().unwrap();
                    ids.push(r.var_uint().unwrap());
                }
                assert_eq!(ids, all);
            }
        });
        assert_eq!(h.read(|st| st.space_seq("enc")).unwrap(), (3 * N) as u64);
    }

    /// CHANGES und CATCHUP: Wer sich nach jeder Meldung die Sequenz merkt und damit nachholt, verpasst nie ein Doc.
    #[test]
    fn change_feed_skips_nothing() {
        let (_dir, h) = file_hub(Config::default());
        let (listener, mut rx) = connect(&h);
        let (_only_changes, mut rx2) = connect(&h);
        let stop = AtomicBool::new(false);
        const N: usize = 300;
        std::thread::scope(|s| {
            let _stop = StopOnDrop(&stop);
            let writers: Vec<_> = (0..4)
                .map(|w| {
                    let h = &h;
                    s.spawn(move || {
                        let (c, _rx) = connect(h);
                        for i in 0..N {
                            h.on_sync(c, &format!("sp/w{w}-{i}"), codec::UPDATE, &insert(&Doc::new(), true, "x")).unwrap();
                        }
                    })
                })
                .collect();
            let flusher = s.spawn(|| {
                while !stop.load(Relaxed) {
                    h.flush_changes();
                    h.on_catchup(listener, "sp", u64::MAX >> 1).unwrap(); // „aus der Zukunft“ → alles
                    std::thread::sleep(Duration::from_millis(3));
                }
            });
            for w in writers {
                w.join().unwrap();
            }
            stop.store(true, Relaxed);
            flusher.join().unwrap();
        });
        h.flush_changes();
        // docs.seq ist hier eindeutig (jedes Doc genau einmal geschrieben)
        let seqs: HashMap<String, u64> = h.read(|st| {
            let mut q = st.conn.prepare("SELECT doc, seq FROM docs").unwrap();
            q.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64))).unwrap().map(Result::unwrap).collect()
        });
        assert_eq!(seqs.len(), 4 * N);
        // (Sequenz, Docs) je Frame
        let parse = |f: &[u8]| {
            let mut r = codec::Reader::new(f);
            assert_eq!(r.var_uint().unwrap(), codec::CHANGES);
            r.string().unwrap();
            let (seq, n) = (r.var_uint().unwrap(), r.var_uint().unwrap());
            (seq, (0..n).map(|_| r.string().unwrap().to_string()).collect::<Vec<_>>())
        };
        for rx in [&mut rx, &mut rx2] {
            let fs: Vec<_> = frames(rx).iter().map(|f| parse(f)).collect();
            let mut seen: HashSet<&str> = HashSet::new();
            for (i, (seq, docs)) in fs.iter().enumerate() {
                seen.extend(docs.iter().map(String::as_str));
                // Eine Meldung kann aus mehreren Frames bestehen – geprüft wird, wenn die Sequenz weiterspringt.
                if fs.get(i + 1).is_none_or(|n| n.0 != *seq) {
                    let missing = seqs.iter().filter(|(d, s)| **s <= *seq && !seen.contains(d.as_str())).count();
                    assert_eq!(missing, 0, "bis Sequenz {seq} fehlen Docs");
                }
            }
            assert_eq!(fs.last().unwrap().0, (4 * N) as u64);
        }
    }

    /// Space löschen, während geschrieben wird: kein Hängen, keine Reste, spätere Updates werden abgelehnt.
    #[test]
    fn drop_space_while_writing() {
        let (_dir, h) = file_hub(Config::default());
        let gone = AtomicBool::new(false);
        std::thread::scope(|s| {
            for w in 0..3 {
                let (h, gone) = (&h, &gone);
                s.spawn(move || {
                    let (c, _rx) = connect(h);
                    let d = Doc::new();
                    h.on_sync(c, &format!("sp/{w}"), codec::STEP1, &StateVector::default().encode_v1()).unwrap();
                    for _ in 0..100_000 {
                        let was_gone = gone.load(Relaxed);
                        let r = h.on_sync(c, &format!("sp/{w}"), codec::UPDATE, &insert(&d, true, "x"));
                        if was_gone {
                            assert!(matches!(r, Err(HubError::Internal(_))), "Space ist weg: {r:?}");
                            return;
                        }
                    }
                    panic!("Löschen kam nie an");
                });
            }
            std::thread::sleep(Duration::from_millis(30));
            h.drop_space("sp");
            lock(&h.store).delete_space("sp").unwrap();
            gone.store(true, Relaxed);
        });
        let left: i64 = h.read(|st| st.conn.query_row("SELECT (SELECT COUNT(*) FROM updates) + (SELECT COUNT(*) FROM docs)", [], |r| r.get(0)).unwrap());
        assert_eq!(left, 0);
    }

    /// Sicherung über die Leseverbindung: konsistent, während geschrieben wird.
    #[test]
    fn backup_while_writing_is_consistent() {
        let (dir, h) = file_hub(Config::default());
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            let _stop = StopOnDrop(&stop);
            s.spawn(|| {
                let (c, _rx) = connect(&h);
                let d = Doc::new();
                while !stop.load(Relaxed) {
                    h.on_sync(c, "sp/x", codec::UPDATE, &insert(&d, true, "x")).unwrap();
                }
            });
            wait_for("erstes Update", || h.read(|st| st.space_seq("sp")).unwrap() > 0);
            for i in 0..5 {
                std::thread::sleep(Duration::from_millis(10));
                let f = dir.0.join(format!("b{i}.db"));
                h.read(|st| st.backup(&f)).unwrap();
                let b = Store::open(&f).unwrap();
                let (seq, doc_seq): (i64, i64) =
                    b.conn.query_row("SELECT s.seq, d.seq FROM spaces s JOIN docs d ON d.space = s.id WHERE s.id = 'sp'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
                assert_eq!(seq, doc_seq);
                let ok: String = b.conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
                assert_eq!(ok, "ok");
            }
            stop.store(true, Relaxed);
        });
    }

    // ── Reihenfolge und Speicherfehler (gezielt angehalten statt auf Zufall gehofft) ──

    /// Beendet Endlosschleifen anderer Threads auch dann, wenn eine Prüfung scheitert (sonst hängt der Test).
    struct StopOnDrop<'a>(&'a AtomicBool);
    impl Drop for StopOnDrop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Relaxed);
        }
    }

    fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !f() {
            assert!(Instant::now() < end, "Zeit abgelaufen: {what}");
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    /// Bleibt `f` eine Weile wahr? (Für „darf jetzt noch nicht passieren“.)
    fn stays(mut f: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(60);
        while Instant::now() < end {
            if !f() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        true
    }

    fn kind(f: &[u8]) -> u64 {
        codec::Reader::new(f).var_uint().unwrap()
    }

    fn kinds(rx: &mut mpsc::Receiver<Out>) -> Vec<u64> {
        frames(rx).iter().map(|f| kind(f)).collect()
    }

    fn sub(h: &Hub, c: ConnId, name: &str) {
        if name.starts_with("enc/") {
            h.on_esub(c, name, 0).unwrap();
        } else {
            h.on_sync(c, name, codec::STEP1, &StateVector::default().encode_v1()).unwrap();
        }
    }

    fn write(h: &Hub, c: ConnId, name: &str) -> Result<(), HubError> {
        if name.starts_with("enc/") { h.on_eupd(c, name, b"chiffre") } else { h.on_sync(c, name, codec::UPDATE, &insert(&Doc::new(), true, "x")) }
    }

    /// Ab jetzt scheitert jedes Speichern in `updates` (auch das Verdichten).
    fn break_store(h: &Hub) {
        lock(&h.store).conn.execute_batch("CREATE TRIGGER kaputt BEFORE INSERT ON updates BEGIN SELECT RAISE(ABORT, 'Platte voll'); END").unwrap();
    }

    fn repair_store(h: &Hub) {
        lock(&h.store).conn.execute_batch("DROP TRIGGER kaputt").unwrap();
    }

    /// Wer CHANGES(n) bekommt, hat jedes Update bis n zu seinen abonnierten Docs schon im Kanal: Das Plugin
    /// merkt sich n dauerhaft und fragt nach einem Abbruch nur noch nach späteren.
    #[test]
    fn changes_never_overtake_updates() {
        for space in ["sp", "enc"] {
            let (_dir, h) = file_hub(Config::default());
            let docs = [format!("{space}/a"), format!("{space}/b")];
            let (c, mut rx) = connect(&h);
            docs.iter().for_each(|d| sub(&h, c, d));
            frames(&mut rx);
            let stop = AtomicBool::new(false);
            std::thread::scope(|s| {
                let _stop = StopOnDrop(&stop);
                let ws: Vec<_> = docs
                    .iter()
                    .map(|d| {
                        let h = &h;
                        s.spawn(move || {
                            let (c, _rx) = connect(h);
                            for _ in 0..1500 {
                                write(h, c, d).unwrap();
                            }
                        })
                    })
                    .collect();
                for catchup in [false, true] {
                    let (h, stop) = (&h, &stop);
                    s.spawn(move || {
                        while !stop.load(Relaxed) {
                            if catchup { h.on_catchup(c, space, 0).unwrap() } else { h.flush_changes() }
                        }
                    });
                }
                ws.into_iter().for_each(|w| w.join().unwrap());
                stop.store(true, Relaxed);
            });
            let (mut updates, mut early, mut total) = (0, 0, 0);
            for f in frames(&mut rx) {
                let mut r = codec::Reader::new(&f);
                if r.var_uint().unwrap() != codec::CHANGES {
                    updates += 1;
                    continue;
                }
                r.string().unwrap();
                total += 1;
                early += usize::from(r.var_uint().unwrap() > updates);
            }
            assert_eq!(updates, 3000);
            assert_eq!(early, 0, "{space}: {early} von {total} Meldungen vor ihrem Update");
        }
    }

    /// Verteilen und Vormerken geschehen in dieser Reihenfolge unter der `store`-Sperre.
    #[test]
    fn append_publishes_before_pending_under_store_lock() {
        for name in ["sp/x", "enc/x"] {
            let (_dir, h) = file_hub(Config::default());
            let (reader, mut rx) = connect(&h);
            let (writer, _rx) = connect(&h);
            sub(&h, reader, name);
            frames(&mut rx);
            std::thread::scope(|s| {
                let pending = lock(&h.pending);
                s.spawn(|| write(&h, writer, name).unwrap());
                wait_for("Update verteilt, bevor es vorgemerkt ist", || !rx.is_empty());
                assert!(stays(|| h.store.try_lock().is_err()), "store freigegeben, bevor vorgemerkt ist");
                assert!(pending.is_empty());
            });
            assert_eq!(lock(&h.pending).len(), 1);
        }
    }

    /// CATCHUP liest auf einer eigenen Verbindung, darf aber nichts melden, was noch nicht verteilt ist.
    #[test]
    fn catchup_waits_for_running_writer() {
        let (_dir, h) = file_hub(Config::default());
        let (c, mut rx) = connect(&h);
        std::thread::scope(|s| {
            let store = lock(&h.store);
            s.spawn(|| h.on_catchup(c, "sp", 0).unwrap());
            assert!(stays(|| rx.is_empty()), "Meldung, während noch ein Schreiber läuft");
            drop(store);
            wait_for("CATCHUP beantwortet", || !rx.is_empty());
        });
        assert_eq!(kinds(&mut rx), [codec::CHANGES]);
    }

    /// Abo: erst den Stand schicken, dann als abonniert führen – sonst ließe CHANGES das Doc schon vorher weg.
    #[test]
    fn subscription_sends_state_first() {
        for (name, first) in [("sp/x", codec::SYNC), ("enc/x", codec::ELOG)] {
            let (_dir, h) = file_hub(Config::default());
            let (c, mut rx) = connect(&h);
            let info = h.conn(c).unwrap();
            std::thread::scope(|s| {
                let subs = lock(&info.subs);
                s.spawn(|| sub(&h, c, name));
                wait_for("Stand geschickt, bevor das Abo gilt", || !rx.is_empty());
                assert!(subs.is_empty());
            });
            assert_eq!(kinds(&mut rx)[0], first);
            assert!(lock(&info.subs).contains(name));
        }
    }

    /// Ging ein Frame verloren (Kanal voll), kommt keiner mehr hinterher – auch wenn wieder Platz ist.
    #[test]
    fn nothing_follows_a_dropped_frame() {
        let h = hub();
        let (tx, mut rx) = mpsc::channel(1);
        let spaces = HashMap::from([("sp".to_string(), "write".to_string())]);
        let c = h.register(tx, Default::default(), user(), "d".into(), "t".into(), spaces, Default::default());
        h.send_to(c, vec![1]);
        h.send_to(c, vec![2]); // passt nicht mehr
        assert_eq!(frames(&mut rx), [vec![1]]);
        h.on_catchup(c, "sp", 0).unwrap();
        assert!(frames(&mut rx).is_empty(), "CHANGES nach verlorenem Update");
    }

    /// CATCHUP und Sammelversand laufen nacheinander: `feed` bleibt vom Abholen bis zum Verschicken gehalten.
    #[test]
    fn flush_and_catchup_exclude_each_other() {
        let (_dir, h) = file_hub(Config::default());
        let (c, mut rx) = connect(&h);
        write(&h, c, "sp/x").unwrap();
        frames(&mut rx);
        std::thread::scope(|s| {
            let feed = lock(&h.feed);
            s.spawn(|| h.flush_changes());
            assert!(stays(|| rx.is_empty() && !lock(&h.pending).is_empty()), "Versand ohne `feed`");
            drop(feed);
        });
        assert_eq!(kinds(&mut rx), [codec::CHANGES]);
        write(&h, c, "sp/x").unwrap();
        std::thread::scope(|s| {
            let conns = h.conns.write().unwrap();
            s.spawn(|| h.flush_changes());
            wait_for("abgeholt", || lock(&h.pending).is_empty());
            assert!(stays(|| h.feed.try_lock().is_err()), "`feed` vor dem Verschicken freigegeben");
            drop(conns);
        });
        frames(&mut rx);
        std::thread::scope(|s| {
            let feed = lock(&h.feed);
            s.spawn(|| h.on_catchup(c, "sp", 0).unwrap());
            assert!(stays(|| rx.is_empty()), "CATCHUP ohne `feed`");
            drop(feed);
        });
    }

    /// Speichern scheitert: nichts verteilt, nichts bestätigt, nichts gemeldet. Danach geht es weiter, und der
    /// Inhalt, der nur im RAM ankam, wird beim Entladen nachgeholt.
    #[test]
    fn storage_error_publishes_nothing() {
        for name in ["sp/x", "enc/x"] {
            let (_dir, h) = file_hub(Config::default());
            let ((a, mut rxa), (b, mut rxb)) = (connect(&h), connect(&h));
            sub(&h, a, name);
            sub(&h, b, name);
            write(&h, a, name).unwrap();
            h.flush_changes();
            frames(&mut rxa);
            frames(&mut rxb);
            break_store(&h);
            assert!(matches!(write(&h, a, name), Err(HubError::Internal(_))));
            h.flush_changes();
            assert!(frames(&mut rxa).is_empty(), "{name}: EACK oder Meldung ohne Speichern");
            assert!(frames(&mut rxb).is_empty(), "{name}: verteilt ohne Speichern");
            repair_store(&h);
            write(&h, a, name).unwrap();
            assert_eq!(frames(&mut rxb).len(), 1);
            // E2EE: EACK. Klartext: Das Nachgeholte geht an alle, auch an den Absender.
            assert_eq!(frames(&mut rxa).len(), 1);
            assert_eq!(h.read(|st| st.update_count(name)).unwrap(), 2);
        }
    }

    /// EACK und EUPD bzw. UPDATE gehen erst raus, wenn die Zeile in der Datenbank steht.
    #[test]
    fn ack_and_broadcast_after_commit() {
        for name in ["sp/x", "enc/x"] {
            let (_dir, h) = file_hub(Config::default());
            let ((a, mut rxa), (b, mut rxb)) = (connect(&h), connect(&h));
            sub(&h, a, name);
            sub(&h, b, name);
            frames(&mut rxa);
            frames(&mut rxb);
            std::thread::scope(|s| {
                let store = lock(&h.store);
                s.spawn(|| write(&h, a, name).unwrap());
                assert!(stays(|| rxa.is_empty() && rxb.is_empty()), "{name}: vor dem Speichern verschickt");
                drop(store);
            });
            assert_eq!(frames(&mut rxb).len(), 1);
        }
    }

    /// Klappt das Verdichten beim Entladen nicht, bleibt das Doc geladen und wird später noch einmal versucht.
    #[test]
    fn failed_compaction_keeps_room() {
        let (_dir, h) = file_hub(Config { unload_after: Duration::ZERO, ..Default::default() });
        let (c, _rx) = connect(&h);
        write(&h, c, "sp/x").unwrap();
        h.janitor(); // entladen → der Raum weiß danach nichts mehr von früheren Änderungen
        assert_eq!(h.status()["rooms"], 0);
        break_store(&h);
        // Kommt nur im RAM an
        write(&h, c, "sp/x").unwrap_err();
        h.janitor();
        assert_eq!(h.status()["rooms"], 1, "trotz gescheiterten Verdichtens entladen");
        assert_eq!(h.read_doc("sp/x", text).unwrap(), "xx");
        repair_store(&h);
        h.janitor();
        assert_eq!(h.status()["rooms"], 0);
        assert_eq!(stored(&h, "sp/x"), "xx", "beim Entladen nachgeholt");
    }

    // ── Begrenzter Speicher für unbenutzte Docs ──

    fn is_loaded(h: &Hub, name: &str) -> bool {
        h.find_room(name).is_some()
    }

    fn visit(h: &Hub, c: ConnId, name: &str) {
        sub(h, c, name);
        h.on_unsub(c, name);
    }

    /// Die Buchführung stimmt: jeder eingetragene Raum genau einmal, kein unbenutzter fehlt, Summe richtig.
    fn check_idle(h: &Hub) {
        let idle = lock(&h.idle);
        let mut names: Vec<&str> = idle.queue.iter().filter(|e| e.room.strong_count() > 0).map(|e| e.name.as_str()).collect();
        names.sort();
        let (mut listed, mut sum) = (Vec::new(), 0);
        for (name, room) in h.all_rooms() {
            let g = lock(&room.state);
            assert!(!g.subs.is_empty() || g.listed == Some(g.weight()), "{name} unbenutzt, aber falsch eingetragen");
            if let Some(w) = g.listed {
                sum += w;
                listed.push(name);
            }
        }
        listed.sort();
        assert_eq!(names, listed);
        assert_eq!(idle.weight, sum);
    }

    /// Ein Gerät geht den ganzen Vault durch: Geladen bleibt nur, was ins Budget passt – die zuletzt benutzten Docs
    /// und alles, was jemand geöffnet hat.
    #[test]
    fn idle_docs_stay_within_budget() {
        for space in ["sp", "enc"] {
            let (_dir, h) = file_hub(Config { idle_bytes: 10 * ROOM_BASE, ..Default::default() });
            let ((c, _rx), (reader, _rxr)) = (connect(&h), connect(&h));
            let open = format!("{space}/offen");
            sub(&h, reader, &open);
            let often = format!("{space}/oft");
            for i in 0..500 {
                visit(&h, c, &format!("{space}/n{i}"));
                if i % 5 == 0 {
                    visit(&h, c, &often);
                }
                if i > 5 {
                    assert!(is_loaded(&h, &often), "häufig benutztes Doc entladen (Runde {i})");
                }
                assert!(h.all_rooms().len() <= 13, "Runde {i}: {} Docs geladen", h.all_rooms().len());
            }
            assert!(is_loaded(&h, &open), "geöffnetes Doc entladen");
            assert!(is_loaded(&h, &format!("{space}/n499")) && !is_loaded(&h, &format!("{space}/n0")));
            check_idle(&h);
            // Danach gilt wieder die normale Nachlaufzeit.
            h.janitor();
            assert!(is_loaded(&h, &format!("{space}/n499")));
            check_idle(&h);
        }
    }

    /// Große Docs zählen nach Bytes. Das zuletzt benutzte bleibt, auch wenn es allein zu groß ist.
    #[test]
    fn big_idle_docs_count_by_bytes() {
        let (_dir, h) = file_hub(Config { idle_bytes: 1 << 20, ..Default::default() });
        let (c, _rx) = connect(&h);
        for i in 0..4 {
            let name = format!("sp/g{i}");
            h.on_sync(c, &name, codec::UPDATE, &insert(&Doc::new(), true, &"x".repeat(400_000))).unwrap();
            assert!(is_loaded(&h, &name));
            assert_eq!(h.status()["rooms"], 1);
        }
        for i in 0..4 {
            assert_eq!(stored(&h, &format!("sp/g{i}")).len(), 400_000);
        }
    }

    /// Früher entladen heißt nicht weniger sorgfältig: vorher verdichten, Versionsstand anlegen, beim Speicherfehler behalten.
    #[test]
    fn early_unload_saves_first() {
        let (_dir, h) = file_hub(Config { idle_bytes: 0, ..Default::default() });
        let (c, _rx) = connect(&h);
        let d = Doc::new();
        sub(&h, c, "sp/x");
        for s in ["a", "b", "c"] {
            h.on_sync(c, "sp/x", codec::UPDATE, &insert(&d, true, s)).unwrap();
        }
        h.on_unsub(c, "sp/x");
        visit(&h, c, "sp/y");
        assert!(!is_loaded(&h, "sp/x"));
        assert_eq!(stored(&h, "sp/x"), "abc");
        assert_eq!(h.read(|st| (st.update_count("sp/x").unwrap(), st.snapshots("sp/x").unwrap().len())), (1, 1));
        // Neue Notiz aus einem Stück: eine Zeile genügt, der Versionsstand entsteht trotzdem.
        write(&h, c, "sp/neu").unwrap();
        visit(&h, c, "sp/y");
        assert!(!is_loaded(&h, "sp/neu"));
        assert_eq!(h.read(|st| (st.update_count("sp/neu").unwrap(), st.snapshots("sp/neu").unwrap().len())), (1, 1));

        break_store(&h);
        write(&h, c, "sp/z").unwrap_err(); // nur im RAM
        for i in 0..20 {
            visit(&h, c, &format!("sp/n{i}"));
        }
        assert!(is_loaded(&h, "sp/z"), "Ungespeichertes entladen");
        assert_eq!(h.read_doc("sp/z", text).unwrap(), "x");
        assert!(h.all_rooms().len() <= 3, "Speicherfehler hält auch gespeicherte Docs im RAM");
        check_idle(&h);
        repair_store(&h);
        lock(&h.idle).retry_at = None; // Pause vorbei
        for i in 0..20 {
            visit(&h, c, &format!("sp/n{i}"));
        }
        assert!(!is_loaded(&h, "sp/z"));
        assert_eq!(stored(&h, "sp/z"), "x", "beim Entladen nachgeholt");
        assert_eq!(h.status()["rooms"], 1);
    }

    /// Abonnieren, Schreiben, Abmelden und Entladen durcheinander, ohne jedes Budget für unbenutzte Docs:
    /// Nichts geht verloren, und wer dauerhaft abonniert ist, bekommt alles.
    #[test]
    fn early_unload_races_with_use() {
        let (_dir, h) = file_hub(Config { idle_bytes: 0, compact_rows: 15, ..Default::default() });
        const DOCS: usize = 5;
        const W: usize = 5;
        const N: usize = 200;
        let name = |i: usize| format!("sp/d{}", i % DOCS);
        let (reader, mut rx) = connect(&h);
        std::thread::scope(|s| {
            for w in 0..W {
                let h = &h;
                s.spawn(move || {
                    let (c, mut rx) = connect(h);
                    let docs: Vec<Doc> = (0..DOCS).map(|_| Doc::new()).collect();
                    for i in 0..N {
                        let d = (i * (w + 1) + w) % DOCS;
                        if i % 3 > 0 {
                            sub(h, c, &name(d));
                        }
                        h.on_sync(c, &name(d), codec::UPDATE, &insert(&docs[d], true, &format!("{w}.{i} "))).unwrap();
                        if i % 3 == 1 {
                            // Eigenes Update ist im gerade gelieferten oder nächsten Stand enthalten
                            sub(h, c, &name(d));
                            let got = Doc::new();
                            apply_frames(&got, &name(d), &mut rx);
                            assert!(text(&got).contains(&format!("{w}.{i} ")));
                        }
                        h.on_unsub(c, &name(d));
                        if i % 50 == 0 {
                            h.janitor();
                        }
                    }
                });
            }
            // Mittendrin dazukommen und bleiben
            s.spawn(|| (0..DOCS).for_each(|i| sub(&h, reader, &name(i))));
        });
        check_idle(&h);
        let mut words = 0;
        let got = frames(&mut rx);
        for i in 0..DOCS {
            let want = stored(&h, &name(i));
            words += want.split_whitespace().count();
            let d = Doc::new();
            for f in &got {
                let mut r = codec::Reader::new(f);
                if r.var_uint().unwrap() == codec::SYNC && r.string().unwrap() == name(i) && r.var_uint().unwrap() != codec::STEP1 {
                    d.transact_mut().apply_update(Update::decode_v1(r.bytes().unwrap()).unwrap()).unwrap();
                }
            }
            assert_eq!(text(&d), want, "Abonnent hat den vollen Stand");
            assert!(is_loaded(&h, &name(i)), "geöffnetes Doc entladen");
        }
        assert_eq!(words, W * N, "nichts verloren");
        h.unregister(reader);
        assert_eq!(h.status()["rooms"], 1, "nach dem Schließen bleibt nur das letzte");
        check_idle(&h);
    }

    // ── Zufallsläufe und Fehlerfälle beim Entladen ──

    use std::panic::{AssertUnwindSafe, catch_unwind};

    struct Rng(u64);
    impl Rng {
        fn n(&mut self, m: usize) -> usize {
            self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17;
            (self.0 >> 11) as usize % m
        }
    }
    fn aw_frame(client: u64, clock: u64) -> Vec<u8> {
        codec::encode_awareness(&[AwEntry { client, clock, state: "{\"u\":1}".into() }]).to_vec()
    }

    fn stress(seed: u64, idle_bytes: usize, faults: bool, panics: bool) {
        const W: usize = 12;
        const DOCS: usize = 20;
        const N: usize = 500;
        let (_dir, h) = file_hub(Config { idle_bytes, compact_rows: 15, unload_after: Duration::from_millis(3), ..Default::default() });
        let nm = |i: usize| if i % 4 == 3 { format!("enc/d{i}") } else { format!("sp/d{i}") };
        let (reader, mut rrx) = connect(&h);
        for i in 0..DOCS / 4 { sub(&h, reader, &nm(i)); }
        let stop = AtomicBool::new(false);
        let max_rooms = AtomicU64::new(0);
        let errs = AtomicU64::new(0);
        let sent: Vec<(usize, String)> = std::thread::scope(|s| {
            let _stop = StopOnDrop(&stop);
            let js: Vec<_> = (0..W).map(|w| {
                let (h, nm, errs) = (&h, &nm, &errs);
                s.spawn(move || {
                    let mut r = Rng(seed.wrapping_mul(7919) + 1 + w as u64 * 104729);
                    let docs: Vec<Doc> = (0..DOCS).map(|_| Doc::new()).collect();
                    let (mut c, mut rx) = connect(h);
                    let mut sent = vec![];
                    for i in 0..N {
                        let d = if r.n(3) == 0 { r.n(3) } else { r.n(DOCS) };
                        let name = nm(d);
                        match r.n(20) {
                            0..=4 => { sub(h, c, &name); let _ = h.on_awareness(c, &name, &aw_frame(c, i as u64)); }
                            5..=8 => h.on_unsub(c, &name),
                            9..=16 => {
                                let word = format!("{w}.{i}");
                                if name.starts_with("enc") {
                                    // Fehler = nicht gespeichert, der Client sendet erneut; nur Bestätigtes zählt
                                    match h.on_eupd(c, &name, word.as_bytes()) {
                                        Ok(()) => sent.push((d, word)),
                                        Err(_) => { errs.fetch_add(1, Relaxed); }
                                    }
                                } else {
                                    let u = insert(&docs[d], true, &format!("{word} "));
                                    if h.on_sync(c, &name, codec::UPDATE, &u).is_err() { errs.fetch_add(1, Relaxed); }
                                    sent.push((d, word));
                                }
                            }
                            17 => { h.unregister(c); (c, rx) = connect(h); }
                            18 => h.janitor(),
                            _ if panics => { let _ = catch_unwind(AssertUnwindSafe(|| h.edit_doc(&name, |_| panic!("absichtlich")))); }
                            _ => { let _ = h.read_doc(&name, text); }
                        }
                        if i % 64 == 0 { frames(&mut rx); }
                    }
                    h.unregister(c);
                    sent
                })
            }).collect();
            if faults {
                s.spawn(|| while !stop.load(Relaxed) {
                    break_store(&h); std::thread::sleep(Duration::from_millis(2));
                    repair_store(&h); std::thread::sleep(Duration::from_millis(6));
                });
            }
            s.spawn(|| while !stop.load(Relaxed) {
                max_rooms.fetch_max(h.all_rooms().len() as u64, Relaxed); std::thread::sleep(Duration::from_micros(200));
            });
            let out = js.into_iter().flat_map(|j| j.join().unwrap()).collect();
            stop.store(true, Relaxed);
            out
        });
        std::thread::sleep(Duration::from_millis(5));
        if !panics { check_idle(&h); }
        h.janitor(); h.janitor();
        let loaded: Vec<String> = h.all_rooms().into_iter().map(|(n, _)| n).collect();
        let mut stuck: Vec<_> = loaded.iter().filter(|n| !(0..DOCS / 4).any(|i| nm(i) == **n)).collect();
        stuck.sort();
        if panics { println!("  hängen geblieben: {stuck:?}"); } else { assert!(stuck.is_empty(), "{stuck:?}"); check_idle(&h); }
        for (n, room) in h.all_rooms() {
            let g = lock(&room.state);
            assert!(g.aw.is_empty(), "{n}: Awareness ohne Verbindung");
            assert!(g.subs.keys().all(|c| *c == reader));
        }
        let got = frames(&mut rrx);
        let mut total = 0;
        for d in 0..DOCS {
            let name = nm(d);
            let mut want: Vec<&str> = sent.iter().filter(|(x, _)| *x == d).map(|(_, w)| w.as_str()).collect();
            want.sort();
            total += want.len();
            let raw: Vec<String> = if name.starts_with("enc") {
                h.read(|st| st.load_updates(&name).unwrap()).iter().map(|b| String::from_utf8(b.clone()).unwrap()).collect()
            } else { stored(&h, &name).split_whitespace().map(String::from).collect() };
            let mut have: Vec<&str> = raw.iter().map(|s| s.as_str()).collect();
            have.sort();
            assert_eq!(have, want, "{name}: Datenbank ≠ gesendet");
            if d < DOCS / 4 && !name.starts_with("enc") {
                let doc = Doc::new();
                for f in &got {
                    let mut r = codec::Reader::new(f);
                    if r.var_uint().unwrap() == codec::SYNC && r.string().unwrap() == name && r.var_uint().unwrap() != codec::STEP1 {
                        doc.transact_mut().apply_update(Update::decode_v1(r.bytes().unwrap()).unwrap()).unwrap();
                    }
                }
                assert_eq!(text(&doc), stored(&h, &name), "{name}: Dauerabonnent weicht ab");
            }
        }
        println!("seed {seed} idle {idle_bytes}: {total} Updates, {} Fehler, max {} Räume", errs.load(Relaxed), max_rooms.load(Relaxed));
    }

    #[test]
    fn stress_plain() { for s in 0..6 { stress(s, [0, 3 * ROOM_BASE][s as usize % 2], false, false); } }
    #[test]
    fn stress_faults() { for s in 100..110 { stress(s, [0, 3 * ROOM_BASE][s as usize % 2], true, false); } }
    #[test]
    fn stress_panics() { for s in 200..206 { stress(s, 0, true, true); } }

    fn three(d: &Doc) -> (Vec<u8>, Vec<u8>) {
        let (a, b, c) = (insert(d, true, "a"), insert(d, true, "b"), insert(d, true, "c"));
        (yrs::merge_updates_v1([a.as_slice(), c.as_slice()]).unwrap(), b)
    }

    /// Erstes Update einer neuen Notiz: teils anwendbar, teils wartet es auf einen Vorgänger.
    #[test]
    fn partial_first_update_survives_unload() {
        let (_dir, h) = file_hub(Config { unload_after: Duration::ZERO, ..Default::default() });
        let (c, _rx) = connect(&h);
        let (ac, b) = three(&Doc::new());
        h.on_sync(c, "sp/x", codec::UPDATE, &ac).unwrap();
        h.janitor();
        assert!(!is_loaded(&h, "sp/x"));
        h.on_sync(c, "sp/x", codec::UPDATE, &b).unwrap();
        assert_eq!(h.read_doc("sp/x", text).unwrap(), "abc");
    }

    /// Wartendes Update, dessen Speichern scheitert.
    #[test]
    fn pending_store_error_survives_unload() {
        let (_dir, h) = file_hub(Config { unload_after: Duration::ZERO, ..Default::default() });
        let (c, _rx) = connect(&h);
        let d = Doc::new();
        let (a, b) = (insert(&d, true, "a"), insert(&d, true, "b"));
        break_store(&h);
        h.on_sync(c, "sp/x", codec::UPDATE, &b).unwrap_err();
        repair_store(&h);
        h.janitor();
        h.on_sync(c, "sp/x", codec::UPDATE, &a).unwrap();
        assert_eq!(h.read_doc("sp/x", text).unwrap(), "ab");
    }

    /// Leer eingetragen, danach gewachsen: Gewicht muss mitwachsen.
    #[test]
    fn weight_follows_growth() {
        let (_dir, h) = file_hub(Config { idle_bytes: 1 << 20, ..Default::default() });
        let (c, _rx) = connect(&h);
        for i in 0..100 { visit(&h, c, &format!("sp/n{i}")); }
        for i in 0..100 {
            let n = format!("sp/n{i}");
            sub(&h, c, &n);
            h.on_sync(c, &n, codec::UPDATE, &insert(&Doc::new(), true, &"x".repeat(100_000))).unwrap();
            h.on_unsub(c, &n);
        }
        let real: usize = h.all_rooms().iter().map(|(_, r)| lock(&r.state).weight()).sum();
        println!("Räume {}, wirklich {real}, gezählt {}", h.all_rooms().len(), lock(&h.idle).weight);
        assert!(real <= 3 << 20);
    }

    /// Wiederholte Fehlversuche dürfen die Zähler nicht hochtreiben.
    #[test]
    fn retries_do_not_inflate() {
        let (_dir, h) = file_hub(Config { idle_bytes: 0, ..Default::default() });
        let (c, _rx) = connect(&h);
        break_store(&h);
        h.on_sync(c, "sp/z", codec::UPDATE, &insert(&Doc::new(), true, &"x".repeat(10_000))).unwrap_err();
        for i in 0..200 { visit(&h, c, &format!("sp/n{i}")); }
        let room = h.find_room("sp/z").unwrap();
        let g = lock(&room.state);
        println!("rows {} bytes {} weight {}", g.rows, g.bytes, g.weight());
        assert!(g.bytes < 30_000);
    }

    /// Panik beim ersten Zugriff: Raum muss trotzdem irgendwann entladen werden.
    #[test]
    fn panic_does_not_leak_room() {
        let (_dir, h) = file_hub(Config { unload_after: Duration::ZERO, idle_bytes: 0, ..Default::default() });
        let (c, _rx) = connect(&h);
        let _ = catch_unwind(AssertUnwindSafe(|| h.edit_doc("sp/x", |_| panic!("absichtlich"))));
        visit(&h, c, "sp/y"); visit(&h, c, "sp/z");
        h.janitor(); h.janitor();
        assert_eq!(h.status()["rooms"], 0);
    }

    /// Ein Update scheitert, der Server fährt mit kaputter Platte weiter herunter und wieder: eine vorhandene Zeile gilt
    /// dann nicht als ganzer Stand.
    #[test]
    fn single_row_with_leftover_is_not_whole() {
        let (_dir, h) = file_hub(Config::default());
        let (c, _rx) = connect(&h);
        let d = Doc::new();
        h.on_sync(c, "sp/x", codec::UPDATE, &insert(&d, true, "a")).unwrap();
        break_store(&h);
        h.on_sync(c, "sp/x", codec::UPDATE, &insert(&d, true, "b")).unwrap_err();
        let room = h.find_room("sp/x").unwrap();
        assert!(!h.compact(&mut lock(&room.state), "sp/x"), "hält die eine Zeile für den ganzen Stand");
        repair_store(&h);
        assert!(h.compact(&mut lock(&room.state), "sp/x"));
        assert_eq!(stored(&h, "sp/x"), "ab");
    }

    /// Ein Index, der allein über der Grenze liegt, wird beim Abrufen einzelner Dateien nicht jedes Mal neu geladen.
    #[test]
    fn big_index_stays_for_a_while() {
        let (_dir, h) = file_hub(Config { idle_bytes: 0, ..Default::default() });
        let (c, _rx) = connect(&h);
        h.read_doc("sp/_index", |_| ()).unwrap();
        let room = Arc::downgrade(&h.find_room("sp/_index").unwrap());
        for i in 0..50 {
            visit(&h, c, &format!("sp/n{i}"));
            h.read_doc("sp/_index", |_| ()).unwrap();
        }
        assert!(room.upgrade().is_some(), "neu geladen");
        assert!(h.all_rooms().len() <= 3);
    }

    /// Ein gelöschter Space wird nicht mehr gemeldet.
    #[test]
    fn drop_space_forgets_pending_changes() {
        let (_dir, h) = file_hub(Config::default());
        let (c, mut rx) = connect(&h);
        write(&h, c, "sp/x").unwrap();
        write(&h, c, "enc/x").unwrap();
        frames(&mut rx);
        h.drop_space("sp");
        h.flush_changes();
        let spaces: Vec<String> = frames(&mut rx).iter().map(|f| { let mut r = codec::Reader::new(f); r.var_uint().unwrap(); r.string().unwrap().to_string() }).collect();
        assert_eq!(spaces, ["enc"]);
    }

    /// Eine Panik unter der Raumsperre hält das Doc nicht für immer im RAM.
    #[test]
    fn poisoned_room_is_unloaded() {
        let (_dir, h) = file_hub(Config { unload_after: Duration::ZERO, ..Default::default() });
        let (c, _rx) = connect(&h);
        write(&h, c, "sp/x").unwrap();
        let room = h.find_room("sp/x").unwrap();
        std::thread::scope(|s| {
            let _ = s.spawn(|| { let _g = room.state.lock(); panic!("absichtlich") }).join();
        });
        assert!(room.state.is_poisoned());
        h.janitor();
        assert_eq!(h.status()["rooms"], 0);
        assert_eq!(stored(&h, "sp/x"), "x");
    }

    /// Verspätetes Update nach dem Löschen des Vaults: Der Raum wird verworfen, ohne einen Snapshot zu hinterlassen.
    #[test]
    fn deleted_space_gets_no_snapshot() {
        let (_dir, h) = file_hub(Config { unload_after: Duration::ZERO, ..Default::default() });
        let (c, _rx) = connect(&h);
        write(&h, c, "sp/x").unwrap();
        lock(&h.store).delete_space("sp").unwrap();
        write(&h, c, "sp/x").unwrap_err();
        h.janitor();
        assert_eq!(h.status()["rooms"], 0);
        assert_eq!(h.read(|st| st.snapshots("sp/x")).unwrap(), []);
    }

    /// Verschlüsselung umgestellt, während der Raum noch geladen ist (vor `drop_space`): nichts mehr anhängen.
    #[test]
    fn loaded_room_respects_e2ee_switch() {
        let (_dir, h) = file_hub(Config::default());
        let ((c, _rx), (reader, mut rx)) = (connect(&h), connect(&h));
        for (name, to) in [("sp/x", Some("{\"v\":1}")), ("enc/x", None)] {
            sub(&h, reader, name);
            frames(&mut rx);
            lock(&h.store).set_space_e2ee(name.split_once('/').unwrap().0, to).unwrap();
            assert!(write(&h, c, name).is_err(), "{name}");
            assert!(frames(&mut rx).is_empty());
            assert_eq!(h.read(|st| st.update_count(name)).unwrap(), 0);
        }
    }

    /// Getrennt heißt ohne Rechte – auch für Frames, die der Leser schon in der Hand hat.
    #[test]
    fn kicked_connection_has_no_rights() {
        let (_dir, h) = file_hub(Config::default());
        let (c, mut rx) = connect(&h);
        write(&h, c, "sp/x").unwrap();
        // Wartet beim Trennen gerade auf den Raum
        let room = h.find_room("sp/x").unwrap();
        std::thread::scope(|s| {
            let g = lock(&room.state);
            let late = s.spawn(|| write(&h, c, "sp/x"));
            std::thread::sleep(Duration::from_millis(30));
            assert_eq!(h.kick_where(|k| k.id == c), 1);
            drop(g);
            assert!(matches!(late.join().unwrap(), Err(HubError::Forbidden)));
        });
        for name in ["sp/x", "enc/x"] {
            assert!(matches!(write(&h, c, name), Err(HubError::Forbidden)));
        }
        frames(&mut rx);
        assert!(matches!(h.on_catchup(c, "sp", 0), Err(HubError::Forbidden)));
        assert!(frames(&mut rx).is_empty());
        assert_eq!(h.read(|st| st.space_seq("sp")).unwrap(), 1);
    }

    /// Erst schließen, dann die Rechte nehmen: Sonst bekäme der Client noch ein falsches „kein Zugriff“.
    #[test]
    fn kick_closes_before_taking_rights() {
        let (_dir, h) = file_hub(Config::default());
        let (c, _rx) = connect(&h);
        let info = h.conn(c).unwrap();
        std::thread::scope(|s| {
            let rights = info.spaces.read().unwrap();
            s.spawn(|| h.kick_where(|k| k.id == c));
            wait_for("Schließsignal vor dem Rechteentzug", || info.close.is_closed());
            assert!(!rights.is_empty());
        });
        assert!(matches!(write(&h, c, "sp/x"), Err(HubError::Forbidden)));
    }

    /// Scheitert das Speichern, geht der Inhalt mit dem nächsten Update hinaus – auch an dessen Absender.
    #[test]
    fn failed_update_travels_with_the_next() {
        for by_admin in [false, true] {
            let (_dir, h) = file_hub(Config::default());
            let ((a, _rxa), (b, mut rxb), (c, mut rxc)) = (connect(&h), connect(&h), connect(&h));
            [a, b, c].iter().for_each(|c| sub(&h, *c, "sp/x"));
            let (da, db, dc) = (Doc::new(), Doc::new(), Doc::new());
            let edit = |s: &str| {
                h.edit_doc("sp/x", |d| {
                    let t = d.get_or_insert_text("content");
                    t.insert(&mut d.transact_mut(), 0, s);
                })
            };
            break_store(&h);
            if by_admin { edit("eins ").unwrap_err() } else { h.on_sync(a, "sp/x", codec::UPDATE, &insert(&da, true, "eins ")).unwrap_err() };
            apply_frames(&dc, "sp/x", &mut rxc);
            assert_eq!(text(&dc), "", "verteilt, ohne gespeichert zu sein");
            repair_store(&h);
            if by_admin { edit("zwei ").unwrap() } else { h.on_sync(b, "sp/x", codec::UPDATE, &insert(&db, true, "zwei ")).unwrap() };
            apply_frames(&db, "sp/x", &mut rxb);
            apply_frames(&dc, "sp/x", &mut rxc);
            let want = h.read_doc("sp/x", text).unwrap();
            assert!(want.contains("eins") && want.contains("zwei"));
            assert_eq!([text(&db), text(&dc), stored(&h, "sp/x")], [want.clone(), want.clone(), want]);
        }
    }

    /// Kommt kein weiteres Update, holt der Janitor das Speichern nach und verteilt – auch bei offenen Docs.
    #[test]
    fn janitor_retries_failed_update() {
        let (_dir, h) = file_hub(Config::default());
        let ((a, _rxa), (b, mut rxb)) = (connect(&h), connect(&h));
        sub(&h, b, "sp/x");
        break_store(&h);
        write(&h, a, "sp/x").unwrap_err();
        h.janitor();
        let d = Doc::new();
        apply_frames(&d, "sp/x", &mut rxb);
        assert_eq!(text(&d), "");
        repair_store(&h);
        h.janitor();
        h.janitor(); // nur einmal
        assert_eq!(apply_frames(&d, "sp/x", &mut rxb), 1);
        assert_eq!([text(&d), stored(&h, "sp/x")], ["x", "x"]);
        assert_eq!(h.read(|st| st.space_seq("sp")).unwrap(), 1);
        h.flush_changes();
        assert_eq!(kinds(&mut rxb), [codec::CHANGES]);
    }

    #[test]
    fn awareness_removal_is_forwarded() {
        let h = hub();
        let (tx1, mut rx1) = mpsc::channel(100);
        let (tx2, mut rx2) = mpsc::channel(100);
        let spaces = HashMap::from([("sp".to_string(), "write".to_string())]);
        let c1 = h.register(tx1, Default::default(), user(), "d1".into(), "t1".into(), spaces.clone(), Default::default());
        let c2 = h.register(tx2, Default::default(), user(), "d2".into(), "t2".into(), spaces, Default::default());
        h.on_sync(c1, "sp/x", codec::STEP1, &StateVector::default().encode_v1()).unwrap();
        h.on_sync(c2, "sp/x", codec::STEP1, &StateVector::default().encode_v1()).unwrap();
        frames(&mut rx1);
        frames(&mut rx2);

        // c1 meldet einen Zustand, dann entfernt er ihn (null) – c2 bekommt beides sofort weiter.
        let aw_set = codec::encode_awareness(&[AwEntry { client: 1, clock: 1, state: "{\"a\":1}".into() }]);
        let aw_null = codec::encode_awareness(&[AwEntry { client: 1, clock: 2, state: "null".into() }]);
        h.on_awareness(c1, "sp/x", &aw_set).unwrap();
        h.on_awareness(c1, "sp/x", &aw_null).unwrap();

        let got = frames(&mut rx2);
        assert_eq!(got.len(), 2, "Zustand und Entfernung werden sofort weitergereicht");
        let mut r = codec::Reader::new(&got[0]);
        assert_eq!(r.var_uint().unwrap(), codec::AWARENESS);
        r.string().unwrap();
        let e1 = codec::decode_awareness(r.bytes().unwrap()).unwrap();
        assert_eq!(e1[0].state, "{\"a\":1}");
        let mut r = codec::Reader::new(&got[1]);
        assert_eq!(r.var_uint().unwrap(), codec::AWARENESS);
        r.string().unwrap();
        let e2 = codec::decode_awareness(r.bytes().unwrap()).unwrap();
        assert_eq!(e2[0].state, "null", "Entfernung (null) erreicht den anderen Client");
    }

    #[test]
    fn orphan_room_is_unloaded() {
        let h = hub();
        let (tx, _rx) = mpsc::channel(100);
        let c = h.register(tx, Default::default(), user(), "d".into(), "t".into(), HashMap::from([("sp".to_string(), "write".to_string())]), Default::default());
        // UPDATE ohne vorheriges Abo (STEP1): der Raum darf nicht dauerhaft im RAM bleiben.
        let client = Doc::new();
        let t = client.get_or_insert_text("content");
        let u = {
            let mut txn = client.transact_mut();
            t.insert(&mut txn, 0, "x");
            txn.encode_update_v1()
        };
        h.on_sync(c, "sp/x", codec::UPDATE, &u).unwrap();
        assert_eq!(h.status()["rooms"], 1);
        {
            let room = h.find_room("sp/x").unwrap();
            lock(&room.state).idle_since = Some(Instant::now() - Duration::from_secs(60));
        }
        h.janitor();
        assert_eq!(h.status()["rooms"], 0, "verwaister Raum wird entladen");
    }

    /// Messung: wie lange dauert das Laden eines Docs mit vielen Updates, und wie viel bringt das Verdichten?
    /// Läuft nur explizit (`cargo test -- --ignored`), weil es absichtlich 10 000 Updates erzeugt.
    #[test]
    #[ignore]
    fn benchmark_update_storage() {
        let mut st = Store::open(Path::new(":memory:")).unwrap();
        st.add_user("a", "A", None).unwrap();
        st.add_space("sp", "Sp").unwrap();
        st.set_member("sp", "a", "write").unwrap();

        // 10 000 kleine Updates (je ein Zeichen) wie beim Tippen erzeugen
        let doc = Doc::new();
        let text = doc.get_or_insert_text("content");
        let mut updates = Vec::with_capacity(10_000);
        for i in 0..10_000u32 {
            let u = {
                let mut txn = doc.transact_mut();
                text.insert(&mut txn, i, "x");
                txn.encode_update_v1()
            };
            updates.push(u);
        }

        // Unverdichtet in die Datenbank (wie ein Raum, der nie verdichtet würde)
        let t0 = Instant::now();
        for u in &updates {
            st.append_update("sp", "sp/bench", u).unwrap();
        }
        let store_time = t0.elapsed();
        let rows_before = st.update_count("sp/bench").unwrap();
        let bytes_before: usize = st.load_updates("sp/bench").unwrap().iter().map(|r| r.len()).sum();

        // Laden: Zeilen lesen + in ein Doc anwenden
        let t0 = Instant::now();
        let rows = st.load_updates("sp/bench").unwrap();
        let read_before = t0.elapsed();
        let t0 = Instant::now();
        let loaded = Doc::new();
        {
            let mut txn = loaded.transact_mut();
            for r in &rows {
                txn.apply_update(Update::decode_v1(r).unwrap()).unwrap();
            }
        }
        let apply_before = t0.elapsed();

        // Verdichten (ein State statt aller Updates) und erneut laden
        let state = loaded.transact().encode_state_as_update_v1(&StateVector::default());
        st.compact("sp/bench", &state).unwrap();
        let rows_after = st.update_count("sp/bench").unwrap();
        let bytes_after: usize = st.load_updates("sp/bench").unwrap().iter().map(|r| r.len()).sum();
        let t0 = Instant::now();
        let rows2 = st.load_updates("sp/bench").unwrap();
        let read_after = t0.elapsed();

        println!("Unverdichtet: {rows_before} Zeilen, {bytes_before} Bytes, speichern {store_time:?}, lesen {read_before:?}, anwenden {apply_before:?}");
        println!("Verdichtet:   {rows_after} Zeile, {bytes_after} Bytes, lesen {read_after:?}");
        assert_eq!(rows_after, 1);
        assert_eq!(rows2.len(), 1);
        assert!(bytes_after < bytes_before, "Verdichten spart Speicher");
        assert_eq!(loaded.transact().encode_state_as_update_v1(&StateVector::default()).len(), state.len());
    }
}
