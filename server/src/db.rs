//! SQLite-Speicher: Nutzer, Tokens, Einladungen, Spaces, Doc-Updates, Snapshots, Blob-Metadaten.

use anyhow::{Context, Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

pub fn random_token(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::fill(&mut b[..]);
    hex::encode(b)
}

/// Gut abtippbarer Einladungscode: XXXX-XXXX-XXXX (ohne 0/O/1/I).
pub fn invite_code() -> String {
    const A: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut b = [0u8; 12];
    rand::fill(&mut b[..]);
    let s: String = b.iter().map(|x| A[(*x as usize) % A.len()] as char).collect();
    format!("{}-{}-{}", &s[0..4], &s[4..8], &s[8..12])
}

#[derive(Debug, Clone, Serialize)]
pub struct User {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpaceRole {
    pub id: String,
    pub name: String,
    pub role: String,
    /// Ende-zu-Ende-Verschlüsselung: fehlt = Klartext, `"pending"` = Besitzer muss die Passphrase noch
    /// festlegen, sonst die öffentlichen Schlüsselparameter `{v, salt, iter, check}` (siehe docs/E2EE.md).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub e2ee: Option<serde_json::Value>,
}

/// Wert der Spalte `spaces.e2ee` für „verschlüsselt, Passphrase noch nicht festgelegt“.
pub const E2EE_PENDING: &str = "\"pending\"";

pub struct Store {
    pub conn: Connection,
    path: std::path::PathBuf,
    /// Steht nach `conn`, wird also erst danach geschlossen.
    checkpointer: Option<Checkpointer>,
}

/// Ab so vielen neuen WAL-Seiten wird in die Datenbankdatei übertragen (Vorgabe von SQLite).
const CHECKPOINT_PAGES: i32 = 1000;
/// Ab dieser Länge (32 MiB) überträgt zusätzlich der Schreiber selbst nach jedem Commit. Keine Obergrenze: Von vorn
/// beginnt das WAL erst, wenn alles übertragen ist und niemand mehr darin liest. Unter Dauerlast wurden 70 MiB
/// gemessen; während einer Sicherung (ein Lesestand über die ganze Dauer, bei `VACUUM INTO` unvermeidbar) wächst es
/// um alles, was derweil geschrieben wird. Danach kürzt `journal_size_limit` die Datei wieder auf 32 MiB. Suche und
/// Export lesen Doc für Doc und halten keinen Lesestand fest.
const CHECKPOINT_MAX: i32 = 8 * CHECKPOINT_PAGES;

/// Überträgt das WAL in einem eigenen Thread mit eigener Verbindung. Sonst tut es der Commit, der die Schwelle
/// überschreitet – samt fsync, während alle anderen Schreiber warten.
struct Checkpointer {
    wake: Option<std::sync::mpsc::SyncSender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Checkpointer {
    fn drop(&mut self) {
        drop(self.wake.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Ergebnis von `auth_lookup`.
pub struct Auth {
    pub user: User,
    /// Vault, an den das Gerät gebunden ist
    pub space: Option<String>,
    pub last_seen: Option<i64>,
    pub hash: String,
}

/// Zeile aus `tokens` für die Verwaltungsansicht: (Kennung, Nutzer, Gerät, Vault, erstellt, zuletzt, gesperrt).
pub type TokenRow = (String, String, String, Option<String>, i64, Option<i64>, bool);
/// Einrichtungscode: (Nutzer, Passwort-Hash, TOTP-Geheimnis, Fehlversuche).
pub type AdminSetup = (String, Option<String>, Option<String>, i64);
/// Passkey: (Kennung, Name, erstellt, zuletzt benutzt).
pub type PasskeyRow = (String, String, i64, Option<i64>);

const COLORS: &[&str] = &["#e5534b", "#3b82f6", "#22c55e", "#a855f7", "#f59e0b", "#14b8a6", "#ec4899", "#6366f1"];

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        let conn = Connection::open(path).with_context(|| format!("DB öffnen: {}", path.display()))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             PRAGMA busy_timeout=5000;
             CREATE TABLE IF NOT EXISTS users (id TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL, created INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS tokens (hash TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 device TEXT NOT NULL, created INTEGER NOT NULL, last_seen INTEGER, revoked INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS invites (hash TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 expires INTEGER NOT NULL, used INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS spaces (id TEXT PRIMARY KEY, name TEXT NOT NULL, seq INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS members (space TEXT NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
                 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, role TEXT NOT NULL, PRIMARY KEY (space, user_id));
             CREATE TABLE IF NOT EXISTS updates (id INTEGER PRIMARY KEY AUTOINCREMENT, doc TEXT NOT NULL, data BLOB NOT NULL, ts INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS updates_doc ON updates(doc, id);
             CREATE TABLE IF NOT EXISTS docs (doc TEXT PRIMARY KEY, space TEXT NOT NULL, seq INTEGER NOT NULL, updated INTEGER NOT NULL, size INTEGER NOT NULL DEFAULT 0);
             CREATE INDEX IF NOT EXISTS docs_space_seq ON docs(space, seq);
             CREATE TABLE IF NOT EXISTS snapshots (doc TEXT NOT NULL, ts INTEGER NOT NULL, data BLOB NOT NULL, PRIMARY KEY (doc, ts));
             CREATE TABLE IF NOT EXISTS blobs (space TEXT NOT NULL, hash TEXT NOT NULL, size INTEGER NOT NULL, created INTEGER NOT NULL, PRIMARY KEY (space, hash));
             CREATE TABLE IF NOT EXISTS admins (user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE, pw_hash TEXT NOT NULL,
                 totp_secret TEXT NOT NULL, totp_last INTEGER NOT NULL DEFAULT 0, failed INTEGER NOT NULL DEFAULT 0,
                 locked_until INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL, last_login INTEGER);
             CREATE TABLE IF NOT EXISTS admin_setup (hash TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 expires INTEGER NOT NULL, pw_hash TEXT, totp_secret TEXT, tries INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS admin_sessions (hash TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                 created INTEGER NOT NULL, last_seen INTEGER NOT NULL, ip TEXT NOT NULL, agent TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS admin_passkeys (id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES admins(user_id) ON DELETE CASCADE,
                 name TEXT NOT NULL, cose BLOB NOT NULL, alg INTEGER NOT NULL, sign_count INTEGER NOT NULL DEFAULT 0,
                 created INTEGER NOT NULL, last_used INTEGER);
             CREATE TABLE IF NOT EXISTS metrics_hourly (ts INTEGER PRIMARY KEY, data TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS audit (id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, user_id TEXT NOT NULL,
                 ip TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS audit_action ON audit(action, id);",
        )?;
        // Migration 0.5: Ende-zu-Ende-Verschlüsselung pro Space (NULL = Klartext, sonst JSON).
        let has_e2ee: bool = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('spaces') WHERE name = 'e2ee'", [], |r| r.get::<_, i64>(0))? > 0;
        if !has_e2ee {
            conn.execute_batch("ALTER TABLE spaces ADD COLUMN e2ee TEXT")?;
        }
        // Migration 0.6: Geräte gehören zu genau einem Vault (NULL = noch nicht gebunden, bindet sich beim ersten Verbinden).
        let has_token_space: bool = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('tokens') WHERE name = 'space'", [], |r| r.get::<_, i64>(0))? > 0;
        if !has_token_space {
            conn.execute_batch("ALTER TABLE tokens ADD COLUMN space TEXT; ALTER TABLE invites ADD COLUMN space TEXT;")?;
        }
        // Migration 0.10: Dienste (Lese-API) sind Personen mit service = 1 – nur Lesen, kein WebSocket.
        let has_service: bool = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('users') WHERE name = 'service'", [], |r| r.get::<_, i64>(0))? > 0;
        if !has_service {
            conn.execute_batch("ALTER TABLE users ADD COLUMN service INTEGER NOT NULL DEFAULT 0")?;
        }
        // Migration 0.12: „Nur Passkey“ je Admin (kein TOTP als Ausweichweg) und Zeitpunkt der letzten
        // Bestätigung je Sitzung (Anmeldung oder erneute Bestätigung für kritische Aktionen).
        let has_passkey_only: bool = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('admins') WHERE name = 'passkey_only'", [], |r| r.get::<_, i64>(0))? > 0;
        if !has_passkey_only {
            conn.execute_batch("ALTER TABLE admins ADD COLUMN passkey_only INTEGER NOT NULL DEFAULT 0")?;
        }
        let has_auth_at: bool = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('admin_sessions') WHERE name = 'auth_at'", [], |r| r.get::<_, i64>(0))? > 0;
        if !has_auth_at {
            conn.execute_batch("ALTER TABLE admin_sessions ADD COLUMN auth_at INTEGER NOT NULL DEFAULT 0")?;
        }
        conn.set_prepared_statement_cache_capacity(64);
        Ok(Self { conn, path: path.to_path_buf(), checkpointer: None })
    }

    /// Zusätzliche Verbindung nur zum Lesen (WAL: Leser und Schreiber behindern sich nicht).
    /// None bei einer Datenbank im Speicher – die gibt es nur auf ihrer einen Verbindung.
    pub fn reader_path(&self) -> Option<std::path::PathBuf> {
        (self.path != Path::new(":memory:")).then(|| self.path.clone())
    }

    pub fn open_reader(path: &Path) -> Result<Self> {
        use rusqlite::OpenFlags;
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.execute_batch("PRAGMA busy_timeout=5000;")?;
        Ok(Self { conn, path: path.to_path_buf(), checkpointer: None })
    }

    /// Checkpoints in den Hintergrund verlegen (nur im laufenden Server). Schwelle und `synchronous` bleiben gleich.
    pub fn checkpoint_in_background(&mut self) -> Result<()> {
        use rusqlite::hooks::Wal;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
        let Some(path) = self.reader_path() else { return Ok(()) };
        let conn = Connection::open(&path)?;
        // Ein großes WAL (z. B. während einer Sicherung entstanden) nach dem Übertragen wieder kürzen.
        self.conn.execute_batch("PRAGMA journal_size_limit=33554432;")?;
        conn.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000; PRAGMA wal_autocheckpoint=0;")?;
        let (wake, rx) = std::sync::mpsc::sync_channel::<()>(1);
        // Schon übertragene Seiten des laufenden WAL
        let done = Arc::new(AtomicI32::new(0));
        let d = done.clone();
        let thread = std::thread::Builder::new().name("checkpoint".into()).spawn(move || {
            while rx.recv().is_ok() {
                match conn.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |r| r.get::<_, i32>(2)) {
                    Ok(n) => d.store(n, Relaxed),
                    Err(e) => tracing::warn!("Checkpoint fehlgeschlagen: {e}"),
                }
            }
        })?;
        let w = wake.clone();
        self.conn.wal_hook(Some(move |wal: &mut Wal, pages: i32| {
            let d = done.load(Relaxed);
            // Weniger Seiten als übertragen: Das WAL hat von vorn begonnen.
            let d = if pages < d {
                done.store(0, Relaxed);
                0
            } else {
                d
            };
            if pages >= CHECKPOINT_MAX {
                // Ein Fehler hier (z. B. der Hintergrund ist gerade dran) darf den schon erfolgten Commit nicht als
                // gescheitert melden.
                if let Err(e) = wal.checkpoint() {
                    tracing::debug!("Checkpoint verschoben: {e}");
                }
            } else if pages - d >= CHECKPOINT_PAGES {
                let _ = w.try_send(());
            }
            Ok(())
        }))?;
        self.checkpointer = Some(Checkpointer { wake: Some(wake), thread: Some(thread) });
        Ok(())
    }

    // ── Nutzer & Spaces ──────────────────────────────────────────────

    pub fn add_user(&self, id: &str, name: &str, color: Option<&str>) -> Result<User> {
        if !crate::codec::valid_id(id) {
            bail!("Nutzer-ID nur a-z, 0-9, _ und - (max. 64 Zeichen)");
        }
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        let color = color.map(str::to_string).unwrap_or_else(|| COLORS[n as usize % COLORS.len()].to_string());
        self.conn
            .execute("INSERT INTO users (id, name, color, created) VALUES (?1, ?2, ?3, ?4)", params![id, name, color, now()])
            .context("Nutzer anlegen (existiert er schon?)")?;
        Ok(User { id: id.into(), name: name.into(), color })
    }

    pub fn user(&self, id: &str) -> Result<Option<User>> {
        Ok(self
            .conn
            .query_row("SELECT id, name, color FROM users WHERE id = ?1", [id], |r| {
                Ok(User { id: r.get(0)?, name: r.get(1)?, color: r.get(2)? })
            })
            .optional()?)
    }

    pub fn users(&self) -> Result<Vec<User>> {
        let mut st = self.conn.prepare("SELECT id, name, color FROM users ORDER BY id")?;
        let v = st.query_map([], |r| Ok(User { id: r.get(0)?, name: r.get(1)?, color: r.get(2)? }))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Dienste (Lese-API-Zugänge) statt Personen.
    pub fn services(&self) -> Result<Vec<User>> {
        let mut st = self.conn.prepare("SELECT id, name, color FROM users WHERE service = 1 ORDER BY id")?;
        let v = st.query_map([], |r| Ok(User { id: r.get(0)?, name: r.get(1)?, color: r.get(2)? }))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn is_service(&self, id: &str) -> Result<bool> {
        Ok(self.conn.query_row("SELECT service FROM users WHERE id = ?1", [id], |r| r.get::<_, i64>(0)).optional()? == Some(1))
    }

    /// Person zum Dienst machen: alle Rollen werden „Lesen“, Tokens bleiben gültig.
    pub fn make_service(&self, id: &str) -> Result<()> {
        if self.conn.execute("UPDATE users SET service = 1 WHERE id = ?1", [id])? == 0 {
            bail!("Nutzer {id} nicht gefunden");
        }
        self.conn.execute("UPDATE members SET role = 'read' WHERE user_id = ?1", [id])?;
        self.conn.execute("DELETE FROM invites WHERE user_id = ?1", [id])?;
        Ok(())
    }

    /// Neuen Token für einen Dienst ausstellen und alle bisherigen sperren. Liefert die vollen Hashes der gesperrten.
    pub fn replace_token(&mut self, user: &str, device: &str) -> Result<(String, Vec<String>)> {
        let tx = self.conn.transaction()?;
        let old: Vec<String> = {
            let mut st = tx.prepare("SELECT hash FROM tokens WHERE user_id = ?1 AND revoked = 0")?;
            st.query_map([user], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        tx.execute("UPDATE tokens SET revoked = 1 WHERE user_id = ?1", [user])?;
        let token = random_token(32);
        tx.execute("INSERT INTO tokens (hash, user_id, device, created) VALUES (?1, ?2, ?3, ?4)", params![sha256_hex(token.as_bytes()), user, device, now()])?;
        tx.commit()?;
        Ok((token, old))
    }

    pub fn delete_user(&self, id: &str) -> Result<()> {
        if self.conn.execute("DELETE FROM users WHERE id = ?1", [id])? == 0 {
            bail!("Nutzer {id} nicht gefunden");
        }
        Ok(())
    }

    pub fn add_space(&self, id: &str, name: &str) -> Result<()> {
        if !crate::codec::valid_id(id) {
            bail!("Vault-ID: nur a-z, 0-9, _ und - (max. 64 Zeichen)");
        }
        self.conn
            .execute("INSERT INTO spaces (id, name, created) VALUES (?1, ?2, ?3)", params![id, name, now()])
            .context("Vault anlegen (gibt es die ID schon?)")?;
        Ok(())
    }

    pub fn set_member(&self, space: &str, user: &str, role: &str) -> Result<()> {
        if !matches!(role, "owner" | "write" | "read") {
            bail!("Rolle muss owner, write oder read sein");
        }
        if role != "read" && self.is_service(user)? {
            bail!("Dienste können nur lesen");
        }
        self.conn.execute(
            "INSERT INTO members (space, user_id, role) VALUES (?1, ?2, ?3) ON CONFLICT(space, user_id) DO UPDATE SET role = excluded.role",
            params![space, user, role],
        )?;
        Ok(())
    }

    pub fn remove_member(&self, space: &str, user: &str) -> Result<()> {
        self.conn.execute("DELETE FROM members WHERE space = ?1 AND user_id = ?2", params![space, user])?;
        Ok(())
    }

    /// Vaults, die ein Gerät gerade sieht – wie bei der Anmeldung: gebunden nur seinen, sonst alle der Person.
    /// None: Token ungültig oder gesperrt, oder es gehört einem Dienst.
    pub fn device_spaces(&self, token: &str) -> Result<Option<Vec<SpaceRole>>> {
        let Some(a) = self.auth_lookup(token)? else { return Ok(None) };
        if self.is_service(&a.user.id)? {
            return Ok(None);
        }
        let mut v = self.spaces_of(&a.user.id)?;
        if let Some(b) = &a.space {
            v.retain(|s| &s.id == b);
        }
        Ok(Some(v))
    }

    pub fn spaces_of(&self, user: &str) -> Result<Vec<SpaceRole>> {
        let mut st = self.conn.prepare(
            "SELECT s.id, s.name, m.role, s.e2ee FROM members m JOIN spaces s ON s.id = m.space WHERE m.user_id = ?1 ORDER BY s.id",
        )?;
        let v = st
            .query_map([user], |r| {
                let e2ee: Option<String> = r.get(3)?;
                Ok(SpaceRole { id: r.get(0)?, name: r.get(1)?, role: r.get(2)?, e2ee: e2ee.and_then(|j| serde_json::from_str(&j).ok()) })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    // ── Ende-zu-Ende-Verschlüsselung ─────────────────────────────────

    /// Roh-JSON der E2EE-Einstellung eines Space (None = Klartext).
    pub fn space_e2ee(&self, space: &str) -> Result<Option<String>> {
        Ok(self.conn.prepare_cached("SELECT e2ee FROM spaces WHERE id = ?1")?.query_row([space], |r| r.get(0)).optional()?.flatten())
    }

    /// Hat der Space noch keinerlei Inhalt (keine Docs, keine Anhänge)?
    pub fn space_empty(&self, space: &str) -> Result<bool> {
        let docs: i64 = self.conn.query_row("SELECT COUNT(*) FROM docs WHERE space = ?1", [space], |r| r.get(0))?;
        let blobs: i64 = self.conn.query_row("SELECT COUNT(*) FROM blobs WHERE space = ?1", [space], |r| r.get(0))?;
        Ok(docs == 0 && blobs == 0)
    }

    /// E2EE-Einstellung setzen. Nur erlaubt, solange der Space leer ist oder auf die Passphrase wartet
    /// – sonst lägen Klartext und Chiffretext gemischt im selben Space.
    pub fn set_space_e2ee(&self, space: &str, value: Option<&str>) -> Result<()> {
        let cur = self.conn.query_row("SELECT e2ee FROM spaces WHERE id = ?1", [space], |r| r.get::<_, Option<String>>(0)).optional()?;
        let Some(cur) = cur else { bail!("Vault {space} nicht gefunden") };
        let pending = cur.as_deref() == Some(E2EE_PENDING);
        if !pending && !self.space_empty(space)? {
            bail!("Der Vault enthält schon Dateien – Verschlüsselung lässt sich nur für einen leeren Vault ein- oder ausschalten");
        }
        self.conn.execute("UPDATE spaces SET e2ee = ?2 WHERE id = ?1", params![space, value])?;
        Ok(())
    }

    pub fn spaces(&self) -> Result<Vec<(String, String, i64, i64)>> {
        let mut st = self.conn.prepare(
            "SELECT s.id, s.name, s.seq, (SELECT COUNT(*) FROM members m WHERE m.space = s.id) FROM spaces s ORDER BY s.id",
        )?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    // ── Tokens & Einladungen ─────────────────────────────────────────

    /// Einladung erzeugen. Mit `space` gilt das eingelöste Gerät nur für diesen Vault,
    /// ohne bindet es sich beim ersten Verbinden an den Vault, den es öffnet.
    pub fn create_invite(&self, user: &str, hours: i64, space: Option<&str>) -> Result<String> {
        if self.user(user)?.is_none() {
            bail!("Nutzer {user} nicht gefunden");
        }
        if let Some(s) = space
            && self.role(s, user)?.is_none()
        {
            bail!("{user} hat keinen Zugriff auf den Vault {s}");
        }
        let code = invite_code();
        self.conn.execute(
            "INSERT INTO invites (hash, user_id, expires, space) VALUES (?1, ?2, ?3, ?4)",
            params![sha256_hex(normalize_code(&code).as_bytes()), user, now() + hours * 3600, space],
        )?;
        Ok(code)
    }

    /// Einladung einlösen → neues Geräte-Token (Klartext nur hier sichtbar) samt Person und Vault der Einladung.
    pub fn redeem(&self, code: &str, device: &str) -> Result<(String, User, Option<String>)> {
        let hash = sha256_hex(normalize_code(code).as_bytes());
        let row: Option<(String, i64, i64, Option<String>)> = self
            .conn
            .query_row("SELECT user_id, expires, used, space FROM invites WHERE hash = ?1", [&hash], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?;
        let Some((user_id, expires, used, space)) = row else { bail!("Code ungültig") };
        if used != 0 || expires < now() {
            bail!("Code abgelaufen oder schon benutzt");
        }
        let token = random_token(32);
        let device: String = device.chars().take(64).collect();
        self.conn.execute("UPDATE invites SET used = 1 WHERE hash = ?1", [&hash])?;
        self.conn.execute(
            "INSERT INTO tokens (hash, user_id, device, created, space) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![sha256_hex(token.as_bytes()), user_id, device, now(), space],
        )?;
        let user = self.user(&user_id)?.ok_or_else(|| anyhow!("Nutzer fehlt"))?;
        Ok((token, user, space))
    }

    /// Noch nicht eingelösten Einladungscode einer anderen Person zuordnen.
    pub fn move_invite(&self, code: &str, user: &str) -> Result<()> {
        if self.user(user)?.is_none() {
            bail!("Nutzer {user} nicht gefunden");
        }
        let n = self.conn.execute(
            "UPDATE invites SET user_id = ?2 WHERE hash = ?1 AND used = 0",
            params![sha256_hex(normalize_code(code).as_bytes()), user],
        )?;
        if n == 0 {
            bail!("Code unbekannt oder schon eingelöst");
        }
        Ok(())
    }

    /// Direkt ein Token ausstellen (CLI, Tests).
    pub fn issue_token(&self, user: &str, device: &str) -> Result<String> {
        if self.user(user)?.is_none() {
            bail!("Nutzer {user} nicht gefunden");
        }
        let token = random_token(32);
        self.conn.execute(
            "INSERT INTO tokens (hash, user_id, device, created) VALUES (?1, ?2, ?3, ?4)",
            params![sha256_hex(token.as_bytes()), user, device, now()],
        )?;
        Ok(token)
    }

    /// Token prüfen → Person und der Vault, an den das Gerät gebunden ist (None = noch keiner).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn auth(&self, token: &str) -> Result<Option<(User, Option<String>)>> {
        let Some(a) = self.auth_lookup(token)? else { return Ok(None) };
        self.touch_tokens(std::iter::once(&a.hash))?;
        Ok(Some((a.user, a.space)))
    }

    /// Token nur nachsehen (Leseverbindung); „zuletzt gesehen“ schreibt der Aufrufer (`Hub::auth`).
    pub fn auth_lookup(&self, token: &str) -> Result<Option<Auth>> {
        if token.is_empty() || token.len() > 256 {
            return Ok(None);
        }
        let hash = sha256_hex(token.as_bytes());
        Ok(self
            .conn
            .prepare_cached(
                "SELECT u.id, u.name, u.color, t.space, t.last_seen FROM tokens t JOIN users u ON u.id = t.user_id WHERE t.hash = ?1 AND t.revoked = 0",
            )?
            .query_row([&hash], |r| {
                Ok(Auth { user: User { id: r.get(0)?, name: r.get(1)?, color: r.get(2)? }, space: r.get(3)?, last_seen: r.get(4)?, hash: hash.clone() })
            })
            .optional()?)
    }

    /// Noch ungebundenes Gerät an einen Vault binden. Liefert die danach gültige Bindung.
    pub fn bind_token(&self, hash: &str, space: &str) -> Result<Option<String>> {
        self.conn.execute("UPDATE tokens SET space = ?2 WHERE hash = ?1 AND space IS NULL", params![hash, space])?;
        Ok(self.conn.query_row("SELECT space FROM tokens WHERE hash = ?1", [hash], |r| r.get(0)).optional()?.flatten())
    }

    /// Den im Plugin gewählten Gerätenamen übernehmen.
    pub fn rename_token(&self, hash: &str, device: &str) -> Result<()> {
        if !device.is_empty() {
            self.conn.execute("UPDATE tokens SET device = ?2 WHERE hash = ?1 AND device <> ?2", params![hash, device])?;
        }
        Ok(())
    }

    /// Gerät von Hand einem Vault zuordnen (nur Vaults, auf die die Person Zugriff hat). Liefert den vollen Hash zum Trennen.
    pub fn assign_device(&self, id: &str, space: &str) -> Result<String> {
        if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("Kennung ungültig");
        }
        let rows: Vec<(String, String)> = {
            let mut st = self.conn.prepare("SELECT hash, user_id FROM tokens WHERE substr(hash,1,12) = ?1")?;
            st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        let [(hash, user)] = rows.as_slice() else { bail!("Gerät nicht eindeutig gefunden") };
        if self.role(space, user)?.is_none() {
            bail!("{user} hat keinen Zugriff auf diesen Vault");
        }
        self.conn.execute("UPDATE tokens SET space = ?2 WHERE hash = ?1", params![hash, space])?;
        Ok(hash.clone())
    }

    pub fn tokens(&self) -> Result<Vec<TokenRow>> {
        let mut st = self.conn.prepare("SELECT substr(hash,1,12), user_id, device, space, created, last_seen, revoked FROM tokens ORDER BY created")?;
        let v = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get::<_, i64>(6)? != 0)))?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn revoke(&self, prefix: &str) -> Result<usize> {
        if prefix.len() < 6 {
            bail!("Mindestens 6 Zeichen der Token-Kennung angeben");
        }
        Ok(self.conn.execute("UPDATE tokens SET revoked = 1 WHERE hash LIKE ?1 || '%'", [prefix])?)
    }

    // ── Docs ─────────────────────────────────────────────────────────

    /// Gespeicherte Updates nach `since` samt Zeilen-ID (verschlüsselte Spaces: das Log ist die Wahrheit).
    pub fn load_updates_since(&self, doc: &str, since: u64) -> Result<Vec<(u64, Vec<u8>)>> {
        let mut st = self.conn.prepare_cached("SELECT id, data FROM updates WHERE doc = ?1 AND id > ?2 ORDER BY id")?;
        let v = st.query_map(params![doc, since as i64], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn load_updates(&self, doc: &str) -> Result<Vec<Vec<u8>>> {
        let mut st = self.conn.prepare_cached("SELECT data FROM updates WHERE doc = ?1 ORDER BY id")?;
        let v = st.query_map([doc], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Update speichern, Sequenznummer des Space erhöhen. Liefert die neue Sequenz.
    #[cfg(test)]
    pub fn append_update(&mut self, space: &str, doc: &str, data: &[u8]) -> Result<u64> {
        let e2ee = self.space_e2ee(space)?.is_some();
        Ok(self.append_update_id(space, doc, data, e2ee)?.1)
    }

    /// Wie `append_update`, liefert (Zeilen-ID, Sequenz). `e2ee`: `data` ist Chiffretext – passt das nicht (mehr) zum
    /// Space, wird nichts gespeichert (ein Raum kann noch aus der Zeit vor dem Umstellen geladen sein).
    pub fn append_update_id(&mut self, space: &str, doc: &str, data: &[u8], e2ee: bool) -> Result<(u64, u64)> {
        let tx = self.conn.transaction()?;
        let ts = now();
        tx.prepare_cached("INSERT INTO updates (doc, data, ts) VALUES (?1, ?2, ?3)")?.execute(params![doc, data, ts])?;
        let id = tx.last_insert_rowid();
        // Zwei Anweisungen statt RETURNING: Dafür legt SQLite jedes Mal eine flüchtige Tabelle an (mit musl +35 % CPU je Update).
        tx.prepare_cached("UPDATE spaces SET seq = seq + 1 WHERE id = ?1")?.execute([space])?;
        // Gibt es den Space nicht (mehr), liefert das keine Zeile → Fehler, nichts wird gespeichert.
        let (seq, is_e2ee): (i64, bool) =
            tx.prepare_cached("SELECT seq, e2ee IS NOT NULL FROM spaces WHERE id = ?1")?.query_row([space], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if is_e2ee != e2ee {
            bail!("Verschlüsselung von {space} wurde inzwischen umgestellt");
        }
        tx.prepare_cached(
            "INSERT INTO docs (doc, space, seq, updated, size) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(doc) DO UPDATE SET seq = excluded.seq, updated = excluded.updated, size = docs.size + excluded.size",
        )?
        .execute(params![doc, space, seq, ts, data.len() as i64])?;
        tx.commit()?;
        Ok((id as u64, seq as u64))
    }

    /// Verdichten durch einen Client (verschlüsselte Spaces): alle Zeilen bis einschließlich `upto` durch
    /// `merged` ersetzen. Die neue Zeile behält die ID `upto`, damit Clients, die schon bis dorthin gelesen
    /// haben, sie nicht noch einmal laden. `upto` muss eine vorhandene Zeile dieses Docs sein.
    /// Liefert die Zahl der ersetzten Zeilen.
    pub fn compact_upto(&mut self, doc: &str, upto: u64, merged: &[u8]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let exists: i64 = tx.query_row("SELECT COUNT(*) FROM updates WHERE doc = ?1 AND id = ?2", params![doc, upto as i64], |r| r.get(0))?;
        if exists == 0 {
            bail!("Zeile {upto} gehört nicht zu {doc}");
        }
        let n = tx.execute("DELETE FROM updates WHERE doc = ?1 AND id <= ?2", params![doc, upto as i64])?;
        tx.execute("INSERT INTO updates (id, doc, data, ts) VALUES (?1, ?2, ?3, ?4)", params![upto as i64, doc, merged, now()])?;
        let size: i64 = tx.query_row("SELECT COALESCE(SUM(length(data)),0) FROM updates WHERE doc = ?1", [doc], |r| r.get(0))?;
        tx.execute("UPDATE docs SET size = ?2 WHERE doc = ?1", params![doc, size])?;
        tx.commit()?;
        Ok(n)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn update_count(&self, doc: &str) -> Result<i64> {
        Ok(self.conn.prepare_cached("SELECT COUNT(*) FROM updates WHERE doc = ?1")?.query_row([doc], |r| r.get(0))?)
    }

    /// Alle Updates eines Docs durch ein verdichtetes ersetzen (nur Updates bis `max_id`).
    /// false: Es gibt keine (mehr), dann wird auch nichts angelegt.
    pub fn compact(&mut self, doc: &str, merged: &[u8]) -> Result<bool> {
        let tx = self.conn.transaction()?;
        let max_id: Option<i64> = tx.prepare_cached("SELECT MAX(id) FROM updates WHERE doc = ?1")?.query_row([doc], |r| r.get(0))?;
        if let Some(max_id) = max_id {
            tx.prepare_cached("DELETE FROM updates WHERE doc = ?1 AND id <= ?2")?.execute(params![doc, max_id])?;
            tx.prepare_cached("INSERT INTO updates (doc, data, ts) VALUES (?1, ?2, ?3)")?.execute(params![doc, merged, now()])?;
            tx.prepare_cached("UPDATE docs SET size = ?2 WHERE doc = ?1")?.execute(params![doc, merged.len() as i64])?;
        }
        tx.commit()?;
        Ok(max_id.is_some())
    }

    pub fn space_exists(&self, space: &str) -> Result<bool> {
        Ok(self.conn.query_row("SELECT 1 FROM spaces WHERE id = ?1", [space], |_| Ok(())).optional()?.is_some())
    }

    pub fn space_seq(&self, space: &str) -> Result<u64> {
        let s: Option<i64> = self.conn.query_row("SELECT seq FROM spaces WHERE id = ?1", [space], |r| r.get(0)).optional()?;
        Ok(s.unwrap_or(0) as u64)
    }

    pub fn changed_since(&self, space: &str, since: u64) -> Result<Vec<String>> {
        let mut st = self.conn.prepare_cached("SELECT doc FROM docs WHERE space = ?1 AND seq > ?2 ORDER BY seq")?;
        let v = st.query_map(params![space, since as i64], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    // ── Snapshots (Versionsgeschichte) ────────────────────────────────

    pub fn last_snapshot_ts(&self, doc: &str) -> Result<Option<i64>> {
        Ok(self.conn.prepare_cached("SELECT MAX(ts) FROM snapshots WHERE doc = ?1")?.query_row([doc], |r| r.get(0))?)
    }

    pub fn add_snapshot(&self, doc: &str, ts: i64, data: &[u8]) -> Result<()> {
        self.conn.execute("INSERT OR REPLACE INTO snapshots (doc, ts, data) VALUES (?1, ?2, ?3)", params![doc, ts, data])?;
        Ok(())
    }

    pub fn snapshots(&self, doc: &str) -> Result<Vec<(i64, i64)>> {
        let mut st = self.conn.prepare("SELECT ts, length(data) FROM snapshots WHERE doc = ?1 ORDER BY ts DESC")?;
        let v = st.query_map([doc], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn snapshot(&self, doc: &str, ts: i64) -> Result<Option<Vec<u8>>> {
        Ok(self.conn.query_row("SELECT data FROM snapshots WHERE doc = ?1 AND ts = ?2", params![doc, ts], |r| r.get(0)).optional()?)
    }

    /// Snapshots ausdünnen: 2 Tage alle (stündlich), bis 30 Tage einer pro Tag, bis 1 Jahr einer pro Woche.
    pub fn prune_snapshots(&self) -> Result<usize> {
        let t = now();
        let mut n = self.conn.execute("DELETE FROM snapshots WHERE ts < ?1", params![t - 365 * 86400])?;
        // Pro Doc und Zeitraum nur den neuesten behalten
        for (older_than, bucket) in [(2 * 86400, 86400), (30 * 86400, 7 * 86400)] {
            n += self.conn.execute(
                "DELETE FROM snapshots WHERE ts < ?1 AND rowid NOT IN (
                     SELECT rowid FROM (SELECT rowid, ROW_NUMBER() OVER (PARTITION BY doc, ts / ?2 ORDER BY ts DESC) AS r
                     FROM snapshots WHERE ts < ?1) WHERE r = 1)",
                params![t - older_than, bucket],
            )?;
        }
        Ok(n)
    }

    // ── Blobs ────────────────────────────────────────────────────────

    pub fn add_blob(&self, space: &str, hash: &str, size: i64) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO blobs (space, hash, size, created) VALUES (?1, ?2, ?3, ?4)",
            params![space, hash, size, now()],
        )?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn has_blob(&self, space: &str, hash: &str) -> Result<bool> {
        Ok(self.conn.query_row("SELECT 1 FROM blobs WHERE space = ?1 AND hash = ?2", params![space, hash], |_| Ok(())).optional()?.is_some())
    }

    pub fn stats(&self) -> Result<serde_json::Value> {
        let q = |sql: &str| -> Result<i64> { Ok(self.conn.query_row(sql, [], |r| r.get(0))?) };
        Ok(serde_json::json!({
            "users": q("SELECT COUNT(*) FROM users")?,
            "spaces": q("SELECT COUNT(*) FROM spaces")?,
            "docs": q("SELECT COUNT(*) FROM docs")?,
            "update_rows": q("SELECT COUNT(*) FROM updates")?,
            "update_bytes": q("SELECT COALESCE(SUM(length(data)),0) FROM updates")?,
            "snapshots": q("SELECT COUNT(*) FROM snapshots")?,
            "blobs": q("SELECT COUNT(*) FROM blobs")?,
            "blob_bytes": q("SELECT COALESCE(SUM(size),0) FROM blobs")?,
        }))
    }

    /// Konsistente Kopie nach `to`. Unter diesem Namen erscheint sie erst, wenn sie vollständig auf der Platte liegt;
    /// bis dahin (und nach einem Absturz) gibt es nur eine `.tmp`-Datei daneben.
    pub fn backup(&self, to: &Path) -> Result<()> {
        if to.exists() {
            bail!("{} existiert schon", to.display());
        }
        let dir = to.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let tmp = dir.join(format!("{}{}.tmp", crate::backup::TMP_PREFIX, random_token(8)));
        let res = (|| {
            self.conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
            std::fs::File::open(&tmp)?.sync_all()?;
            std::fs::rename(&tmp, to)?;
            std::fs::File::open(dir)?.sync_all()?;
            Ok(())
        })();
        if res.is_err() {
            let _ = std::fs::remove_file(&tmp);
            let _ = std::fs::remove_file(tmp.with_extension("tmp-journal"));
        }
        res
    }

    /// Mitglieder eines Space mit ihren (nicht gesperrten) Geräten dieses Space.
    pub fn members(&self, space: &str) -> Result<Vec<serde_json::Value>> {
        let mut st = self.conn.prepare(
            "SELECT u.id, u.name, u.color, m.role, u.service FROM members m JOIN users u ON u.id = m.user_id WHERE m.space = ?1 ORDER BY u.name",
        )?;
        let rows: Vec<(String, String, String, String, i64)> =
            st.query_map([space], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?;
        let mut dev = self.conn.prepare("SELECT device, last_seen FROM tokens WHERE user_id = ?1 AND revoked = 0 AND (space IS NULL OR space = ?2) ORDER BY created")?;
        let mut out = Vec::new();
        for (id, name, color, role, service) in rows {
            let devices: Vec<serde_json::Value> = dev
                .query_map(params![&id, space], |r| Ok(serde_json::json!({ "device": r.get::<_, String>(0)?, "lastSeen": r.get::<_, Option<i64>>(1)? })))?
                .collect::<Result<_, _>>()?;
            out.push(serde_json::json!({ "id": id, "name": name, "color": color, "role": role, "service": service == 1, "devices": devices }));
        }
        Ok(out)
    }

    pub fn role(&self, space: &str, user: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT role FROM members WHERE space = ?1 AND user_id = ?2")?
            .query_row(params![space, user], |r| r.get(0))
            .optional()?)
    }
}

/// Filter für das Protokoll.
#[derive(Default)]
pub struct AuditFilter {
    pub user: Option<String>,
    pub action: Option<String>,
    pub q: Option<String>,
    pub since: Option<i64>,
}

/// Admin-Zugang (Passwort-Hash + TOTP-Geheimnis) eines Nutzers.
pub struct AdminCred {
    pub user_id: String,
    pub pw_hash: String,
    pub totp_secret: String,
    pub totp_last: i64,
    pub locked_until: i64,
    /// „Nur Passkey“: zweiter Faktor nur per Passkey (wirkt nur, solange ein Passkey existiert).
    pub passkey_only: bool,
}

/// Ergebnis von `remove_passkey`.
#[derive(Debug, PartialEq, Eq)]
pub enum PasskeyRemoval {
    Removed,
    NotFound,
    /// Letzter Passkey bei eingeschaltetem „Nur Passkey“ – wird nicht entfernt (sonst Aussperrung).
    LastWithPasskeyOnly,
}

/// Angemeldete Sitzung: Person, Kennung (erste 12 Zeichen des Hashes), Ablauf, letzte Bestätigung.
pub struct SessionInfo {
    pub user: User,
    pub sid: String,
    pub expires: i64,
    pub auth_at: i64,
}

/// Audit-Log: Fehlversuche (`login.failed`) und übrige Einträge werden getrennt begrenzt.
pub const AUDIT_FAILED: &str = "login.failed";
pub const AUDIT_MAX_FAILED: i64 = 1000;
pub const AUDIT_MAX: i64 = 5000;

/// Sitzungsdauer: Leerlauf bzw. absolut (Sekunden).
pub const SESSION_IDLE: i64 = 30 * 60;
pub const SESSION_MAX: i64 = 12 * 3600;

impl Store {
    // ── Admin ────────────────────────────────────────────────────────

    /// Einmal-Code zum Einrichten (oder Zurücksetzen) des Admin-Zugangs, 30 min gültig.
    pub fn create_admin_setup(&self, user: &str) -> Result<String> {
        if self.user(user)?.is_none() {
            bail!("Nutzer {user} nicht gefunden");
        }
        self.conn.execute("DELETE FROM admin_setup WHERE user_id = ?1 OR expires < ?2", params![user, now()])?;
        let code = random_token(24);
        self.conn.execute(
            "INSERT INTO admin_setup (hash, user_id, expires) VALUES (?1, ?2, ?3)",
            params![sha256_hex(code.as_bytes()), user, now() + 1800],
        )?;
        Ok(code)
    }

    /// Einrichtung: (user, pw_hash, totp_secret, tries) zu einem gültigen Code.
    pub fn admin_setup(&self, code: &str) -> Result<Option<AdminSetup>> {
        if code.len() > 128 {
            return Ok(None);
        }
        Ok(self
            .conn
            .query_row(
                "SELECT user_id, pw_hash, totp_secret, tries FROM admin_setup WHERE hash = ?1 AND expires >= ?2",
                params![sha256_hex(code.as_bytes()), now()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?)
    }

    pub fn admin_setup_stage(&self, code: &str, pw_hash: &str, totp_secret: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE admin_setup SET pw_hash = ?2, totp_secret = ?3, tries = 0 WHERE hash = ?1",
            params![sha256_hex(code.as_bytes()), pw_hash, totp_secret],
        )?;
        Ok(())
    }

    /// Fehlversuch bei der Einrichtung zählen; nach 5 ist der Code verbraucht.
    pub fn admin_setup_fail(&self, code: &str) -> Result<()> {
        let h = sha256_hex(code.as_bytes());
        self.conn.execute("UPDATE admin_setup SET tries = tries + 1 WHERE hash = ?1", [&h])?;
        self.conn.execute("DELETE FROM admin_setup WHERE hash = ?1 AND tries >= 5", [&h])?;
        Ok(())
    }

    /// Einrichtung abschließen: Zugang speichern, Code verbrauchen, alte Sitzungen beenden.
    pub fn admin_setup_finish(&mut self, code: &str, totp_step: i64) -> Result<String> {
        let tx = self.conn.transaction()?;
        let h = sha256_hex(code.as_bytes());
        let (user, pw, secret): (String, Option<String>, Option<String>) =
            tx.query_row("SELECT user_id, pw_hash, totp_secret FROM admin_setup WHERE hash = ?1", [&h], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let (Some(pw), Some(secret)) = (pw, secret) else { bail!("Einrichtung unvollständig") };
        tx.execute(
            "INSERT INTO admins (user_id, pw_hash, totp_secret, totp_last, created, last_login) VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(user_id) DO UPDATE SET pw_hash = excluded.pw_hash, totp_secret = excluded.totp_secret,
                 totp_last = excluded.totp_last, failed = 0, locked_until = 0, passkey_only = 0, last_login = excluded.last_login",
            params![user, pw, secret, totp_step, now()],
        )?;
        tx.execute("DELETE FROM admin_setup WHERE hash = ?1", [&h])?;
        tx.execute("DELETE FROM admin_sessions WHERE user_id = ?1", [&user])?;
        // Neu einrichten = sauberer Neuanfang: alte Passkeys (evtl. auf verlorenem Gerät) gelten nicht mehr,
        // „Nur Passkey“ ist aus (Notfallweg, falls der letzte Passkey verloren ist).
        tx.execute("DELETE FROM admin_passkeys WHERE user_id = ?1", [&user])?;
        tx.commit()?;
        Ok(user)
    }

    pub fn admin_cred(&self, user: &str) -> Result<Option<AdminCred>> {
        Ok(self
            .conn
            .query_row(
                "SELECT user_id, pw_hash, totp_secret, totp_last, locked_until, passkey_only FROM admins WHERE user_id = ?1",
                [user],
                |r| {
                    Ok(AdminCred {
                        user_id: r.get(0)?,
                        pw_hash: r.get(1)?,
                        totp_secret: r.get(2)?,
                        totp_last: r.get(3)?,
                        locked_until: r.get(4)?,
                        passkey_only: r.get::<_, i64>(5)? != 0,
                    })
                },
            )
            .optional()?)
    }

    /// Fehlversuch beim **zweiten Faktor** (Code/Passkey – erst nach richtigem Passwort möglich):
    /// ab 5 Fehlern Sperre, die sich mit jedem weiteren Fünferblock verdoppelt (max. 24 h).
    /// Falsche Passwörter sperren nicht, sie bremsen nur (admin.rs, `brake`).
    pub fn admin_login_failed(&self, user: &str) -> Result<()> {
        let failed: i64 = self.conn.query_row("UPDATE admins SET failed = failed + 1 WHERE user_id = ?1 RETURNING failed", [user], |r| r.get(0))?;
        if failed % 5 == 0 {
            let mins = (15i64 << ((failed / 5 - 1).min(7))).min(24 * 60);
            self.conn.execute("UPDATE admins SET locked_until = ?2 WHERE user_id = ?1", params![user, now() + mins * 60])?;
        }
        Ok(())
    }

    /// Erfolgreiche Anmeldung. Mit TOTP-Schritt: nur, wenn dieser Code noch nicht benutzt wurde
    /// (verhindert, dass zwei gleichzeitige Anmeldungen denselben Code verbrauchen). Liefert false bei Wiederholung.
    pub fn admin_login_ok(&self, user: &str, totp_step: Option<i64>) -> Result<bool> {
        let n = match totp_step {
            Some(step) => self.conn.execute(
                "UPDATE admins SET failed = 0, locked_until = 0, totp_last = ?2, last_login = ?3 WHERE user_id = ?1 AND totp_last < ?2",
                params![user, step, now()],
            )?,
            None => self.conn.execute("UPDATE admins SET failed = 0, locked_until = 0, last_login = ?2 WHERE user_id = ?1", params![user, now()])?,
        };
        Ok(n == 1)
    }

    /// Erfolgreiche erneute Bestätigung (Sitzung besteht schon): wie `admin_login_ok`, aber ohne
    /// `last_login`. Mit TOTP-Schritt nur, wenn dieser Code noch unbenutzt ist.
    pub fn admin_reauth_ok(&self, user: &str, totp_step: Option<i64>) -> Result<bool> {
        let n = match totp_step {
            Some(step) => self.conn.execute(
                "UPDATE admins SET failed = 0, locked_until = 0, totp_last = ?2 WHERE user_id = ?1 AND totp_last < ?2",
                params![user, step],
            )?,
            None => self.conn.execute("UPDATE admins SET failed = 0, locked_until = 0 WHERE user_id = ?1", [user])?,
        };
        Ok(n == 1)
    }

    /// „Nur Passkey“ schalten. Einschalten nur mit mindestens einem Passkey (sonst false).
    pub fn set_passkey_only(&self, user: &str, on: bool) -> Result<bool> {
        let n = if on {
            self.conn.execute(
                "UPDATE admins SET passkey_only = 1 WHERE user_id = ?1 AND EXISTS (SELECT 1 FROM admin_passkeys WHERE user_id = ?1)",
                [user],
            )?
        } else {
            self.conn.execute("UPDATE admins SET passkey_only = 0 WHERE user_id = ?1", [user])?
        };
        Ok(n == 1)
    }

    // ── Passkeys (zweiter Faktor) ────────────────────────────────────

    pub fn add_passkey(&self, user: &str, id: &str, name: &str, cose: &[u8], alg: i64, count: u32) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO admin_passkeys (id, user_id, name, cose, alg, sign_count, created) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, user, name, cose, alg, count, now()],
            )
            .context("Passkey ist schon eingerichtet")?;
        Ok(())
    }

    /// (id, name, created, last_used)
    pub fn passkeys(&self, user: &str) -> Result<Vec<PasskeyRow>> {
        let mut st = self.conn.prepare("SELECT id, name, created, last_used FROM admin_passkeys WHERE user_id = ?1 ORDER BY created")?;
        let v = st.query_map([user], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Öffentlicher Schlüssel + Zähler eines Passkeys dieses Nutzers.
    pub fn passkey(&self, user: &str, id: &str) -> Result<Option<(Vec<u8>, u32)>> {
        Ok(self
            .conn
            .query_row("SELECT cose, sign_count FROM admin_passkeys WHERE user_id = ?1 AND id = ?2", params![user, id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    pub fn passkey_used(&self, id: &str, count: u32) -> Result<()> {
        self.conn.execute("UPDATE admin_passkeys SET sign_count = ?2, last_used = ?3 WHERE id = ?1", params![id, count, now()])?;
        Ok(())
    }

    /// Passkey entfernen – nicht den letzten, solange „Nur Passkey“ an ist (eine Anweisung, also ohne
    /// Wettlauf zwischen Prüfen und Löschen).
    pub fn remove_passkey(&self, user: &str, id: &str) -> Result<PasskeyRemoval> {
        let n = self.conn.execute(
            "DELETE FROM admin_passkeys WHERE user_id = ?1 AND id = ?2
               AND (COALESCE((SELECT passkey_only FROM admins WHERE user_id = ?1), 0) = 0
                    OR (SELECT COUNT(*) FROM admin_passkeys WHERE user_id = ?1) > 1)",
            params![user, id],
        )?;
        if n > 0 {
            return Ok(PasskeyRemoval::Removed);
        }
        Ok(if self.passkey(user, id)?.is_some() { PasskeyRemoval::LastWithPasskeyOnly } else { PasskeyRemoval::NotFound })
    }

    pub fn admins(&self) -> Result<Vec<(String, i64, Option<i64>)>> {
        let mut st = self.conn.prepare("SELECT user_id, created, last_login FROM admins ORDER BY user_id")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn remove_admin(&self, user: &str) -> Result<bool> {
        self.conn.execute("DELETE FROM admin_sessions WHERE user_id = ?1", [user])?;
        Ok(self.conn.execute("DELETE FROM admins WHERE user_id = ?1", [user])? > 0)
    }

    pub fn create_session(&self, user: &str, ip: &str, agent: &str) -> Result<String> {
        let token = random_token(32);
        let t = now();
        self.conn.execute("DELETE FROM admin_sessions WHERE last_seen < ?1 OR created < ?2", params![t - SESSION_IDLE, t - SESSION_MAX])?;
        let agent: String = agent.chars().take(160).collect();
        self.conn.execute(
            "INSERT INTO admin_sessions (hash, user_id, created, last_seen, ip, agent, auth_at) VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?3)",
            params![sha256_hex(token.as_bytes()), user, t, ip, agent],
        )?;
        Ok(token)
    }

    /// Sitzung prüfen (und Leerlauf-Zähler zurücksetzen). Nur wer weiterhin Admin ist, kommt durch.
    pub fn session(&self, token: &str) -> Result<Option<SessionInfo>> {
        if token.len() != 64 {
            return Ok(None);
        }
        let h = sha256_hex(token.as_bytes());
        let t = now();
        let row: Option<(String, i64, i64, i64)> = self
            .conn
            .query_row(
                "SELECT s.user_id, s.created, s.last_seen, s.auth_at FROM admin_sessions s JOIN admins a ON a.user_id = s.user_id WHERE s.hash = ?1",
                [&h],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((uid, created, last, auth_at)) = row else { return Ok(None) };
        if last < t - SESSION_IDLE || created < t - SESSION_MAX {
            self.conn.execute("DELETE FROM admin_sessions WHERE hash = ?1", [&h])?;
            return Ok(None);
        }
        if t - last >= 30 {
            self.conn.execute("UPDATE admin_sessions SET last_seen = ?2 WHERE hash = ?1", params![h, t])?;
        }
        let expires = (t + SESSION_IDLE).min(created + SESSION_MAX);
        Ok(self.user(&uid)?.map(|user| SessionInfo { user, sid: h[..12].to_string(), expires, auth_at }))
    }

    /// Sitzung als gerade bestätigt markieren (erneute Bestätigung für kritische Aktionen).
    pub fn confirm_session(&self, token: &str) -> Result<()> {
        self.conn.execute("UPDATE admin_sessions SET auth_at = ?2 WHERE hash = ?1", params![sha256_hex(token.as_bytes()), now()])?;
        Ok(())
    }

    pub fn delete_session(&self, token: &str) -> Result<()> {
        self.conn.execute("DELETE FROM admin_sessions WHERE hash = ?1", [sha256_hex(token.as_bytes())])?;
        Ok(())
    }

    pub fn sessions(&self, user: &str) -> Result<Vec<serde_json::Value>> {
        let t = now();
        let mut st = self.conn.prepare(
            "SELECT substr(hash,1,12), created, last_seen, ip, agent FROM admin_sessions WHERE user_id = ?1 AND last_seen >= ?2 AND created >= ?3 ORDER BY last_seen DESC",
        )?;
        let v = st
            .query_map(params![user, t - SESSION_IDLE, t - SESSION_MAX], |r| {
                Ok(serde_json::json!({ "id": r.get::<_, String>(0)?, "created": r.get::<_, i64>(1)?, "lastSeen": r.get::<_, i64>(2)?,
                    "ip": r.get::<_, String>(3)?, "agent": r.get::<_, String>(4)? }))
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Alle Sitzungen eines Nutzers außer `keep` (Kennung = erste 12 Zeichen des Hashes) beenden.
    pub fn end_sessions(&self, user: &str, keep: Option<&str>) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM admin_sessions WHERE user_id = ?1 AND substr(hash,1,12) != ?2",
            params![user, keep.unwrap_or("")],
        )?)
    }

    pub fn audit(&self, user: &str, ip: &str, action: &str, detail: &str) {
        let detail: String = detail.chars().take(500).collect();
        let _ = self.conn.execute(
            "INSERT INTO audit (ts, user_id, ip, action, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![now(), user, ip, action, detail],
        );
        // Protokoll begrenzen – Fehlversuche getrennt: Wer ohne Anmeldung viele Fehlversuche erzeugt,
        // verdrängt nur ältere Fehlversuche, nie die Spuren echter Admin-Aktionen.
        let _ = if action == AUDIT_FAILED {
            self.conn.execute(
                "DELETE FROM audit WHERE action = ?1 AND id <= (SELECT id FROM audit WHERE action = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)",
                params![AUDIT_FAILED, AUDIT_MAX_FAILED],
            )
        } else {
            self.conn.execute(
                "DELETE FROM audit WHERE action != ?1 AND id <= (SELECT id FROM audit WHERE action != ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)",
                params![AUDIT_FAILED, AUDIT_MAX],
            )
        };
    }

    pub fn audit_log(&self, before: Option<i64>, limit: i64, f: &AuditFilter) -> Result<Vec<serde_json::Value>> {
        let mut st = self.conn.prepare(
            "SELECT id, ts, user_id, ip, action, detail FROM audit
             WHERE id < ?1 AND (?3 IS NULL OR user_id = ?3) AND (?4 IS NULL OR substr(action, 1, length(?4)) = ?4)
               AND (?5 IS NULL OR instr(lower(detail), lower(?5)) > 0) AND (?6 IS NULL OR ts >= ?6)
             ORDER BY id DESC LIMIT ?2",
        )?;
        let v = st
            .query_map(params![before.unwrap_or(i64::MAX), limit.clamp(1, 500), f.user, f.action, f.q, f.since], |r| {
                Ok(serde_json::json!({ "id": r.get::<_, i64>(0)?, "ts": r.get::<_, i64>(1)?, "user": r.get::<_, String>(2)?,
                    "ip": r.get::<_, String>(3)?, "action": r.get::<_, String>(4)?, "detail": r.get::<_, String>(5)? }))
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    // ── Verwaltung (Admin-Oberfläche) ────────────────────────────────

    pub fn update_user(&self, id: &str, name: Option<&str>, color: Option<&str>) -> Result<()> {
        if let Some(n) = name {
            self.conn.execute("UPDATE users SET name = ?2 WHERE id = ?1", params![id, n])?;
        }
        if let Some(c) = color {
            self.conn.execute("UPDATE users SET color = ?2 WHERE id = ?1", params![id, c])?;
        }
        Ok(())
    }

    pub fn rename_space(&self, id: &str, name: &str) -> Result<()> {
        if self.conn.execute("UPDATE spaces SET name = ?2 WHERE id = ?1", params![id, name])? == 0 {
            bail!("Vault {id} nicht gefunden");
        }
        Ok(())
    }

    /// Space samt Docs, Verlauf, Blob-Metadaten und seinen Geräten löschen (die Blob-Dateien löscht der Aufrufer).
    pub fn delete_space(&mut self, id: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        let prefix = format!("{id}/");
        let n = prefix.chars().count() as i64;
        tx.execute("DELETE FROM tokens WHERE space = ?1", [id])?;
        tx.execute("DELETE FROM invites WHERE space = ?1", [id])?;
        tx.execute("DELETE FROM updates WHERE substr(doc, 1, ?2) = ?1", params![prefix, n])?;
        tx.execute("DELETE FROM snapshots WHERE substr(doc, 1, ?2) = ?1", params![prefix, n])?;
        tx.execute("DELETE FROM docs WHERE space = ?1", [id])?;
        tx.execute("DELETE FROM blobs WHERE space = ?1", [id])?;
        if tx.execute("DELETE FROM spaces WHERE id = ?1", [id])? == 0 {
            bail!("Vault {id} nicht gefunden");
        }
        tx.commit()?;
        Ok(())
    }

    /// Kennzahlen je Space: (docs, Bytes in updates, blobs, Blob-Bytes).
    pub fn space_stats(&self, id: &str) -> Result<serde_json::Value> {
        let docs: i64 = self.conn.query_row("SELECT COUNT(*) FROM docs WHERE space = ?1", [id], |r| r.get(0))?;
        let bytes: i64 = self.conn.query_row("SELECT COALESCE(SUM(size),0) FROM docs WHERE space = ?1", [id], |r| r.get(0))?;
        let (blobs, blob_bytes): (i64, i64) =
            self.conn.query_row("SELECT COUNT(*), COALESCE(SUM(size),0) FROM blobs WHERE space = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let updated: Option<i64> = self.conn.query_row("SELECT MAX(updated) FROM docs WHERE space = ?1", [id], |r| r.get(0))?;
        Ok(serde_json::json!({ "docs": docs, "docBytes": bytes, "blobs": blobs, "blobBytes": blob_bytes, "updated": updated }))
    }

    /// Geräte (Tokens) eines Nutzers.
    pub fn devices(&self, user: &str) -> Result<Vec<serde_json::Value>> {
        let mut st = self.conn.prepare("SELECT substr(hash,1,12), device, created, last_seen, revoked, space FROM tokens WHERE user_id = ?1 ORDER BY created")?;
        let v = st
            .query_map([user], |r| {
                Ok(serde_json::json!({ "id": r.get::<_, String>(0)?, "device": r.get::<_, String>(1)?, "created": r.get::<_, i64>(2)?,
                    "lastSeen": r.get::<_, Option<i64>>(3)?, "revoked": r.get::<_, i64>(4)? != 0, "space": r.get::<_, Option<String>>(5)? }))
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Genau ein Token über seine 12-stellige Kennung sperren; liefert den vollen Hash.
    pub fn revoke_one(&self, id: &str) -> Result<String> {
        if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("Kennung ungültig");
        }
        let hashes: Vec<String> = {
            let mut st = self.conn.prepare("SELECT hash FROM tokens WHERE substr(hash,1,12) = ?1")?;
            st.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        if hashes.len() != 1 {
            bail!("Gerät nicht eindeutig gefunden");
        }
        self.conn.execute("UPDATE tokens SET revoked = 1 WHERE hash = ?1", [&hashes[0]])?;
        Ok(hashes[0].clone())
    }

    /// „Zuletzt gesehen“ für verbundene Geräte fortschreiben (Minutentakt, Trennen).
    pub fn touch_tokens<'a>(&self, hashes: impl IntoIterator<Item = &'a String>) -> Result<()> {
        let t = now();
        let mut st = self.conn.prepare_cached("UPDATE tokens SET last_seen = ?1 WHERE hash = ?2")?;
        for h in hashes {
            st.execute(params![t, h])?;
        }
        Ok(())
    }

    /// Gesperrtes Gerät wieder zulassen.
    pub fn unrevoke(&self, id: &str) -> Result<()> {
        if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("Kennung ungültig");
        }
        if self.conn.execute("UPDATE tokens SET revoked = 0 WHERE substr(hash,1,12) = ?1", [id])? != 1 {
            bail!("Gerät nicht eindeutig gefunden");
        }
        Ok(())
    }

    /// Gerät endgültig entfernen (Token-Eintrag löschen). Liefert den vollen Hash zum Trennen.
    pub fn delete_device(&self, id: &str) -> Result<String> {
        if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("Kennung ungültig");
        }
        let hashes: Vec<String> = {
            let mut st = self.conn.prepare("SELECT hash FROM tokens WHERE substr(hash,1,12) = ?1")?;
            st.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        if hashes.len() != 1 {
            bail!("Gerät nicht eindeutig gefunden");
        }
        self.conn.execute("DELETE FROM tokens WHERE hash = ?1", [&hashes[0]])?;
        Ok(hashes[0].clone())
    }

    /// Alte Geräte aufräumen: gesperrte und/oder seit `inactive_days` nicht mehr gesehene. Liefert die Hashes.
    /// `keep`: Hashes gerade verbundener Geräte – die bleiben (last_seen wird nur beim Verbinden gesetzt).
    pub fn cleanup_devices(&self, revoked: bool, inactive_days: Option<i64>, keep: &std::collections::HashSet<String>) -> Result<Vec<String>> {
        let cutoff = inactive_days.map(|d| now() - d.max(1) * 86400);
        let mut st = self.conn.prepare("SELECT hash, revoked, COALESCE(last_seen, created) FROM tokens")?;
        let rows: Vec<(String, i64, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        let mut gone = Vec::new();
        for (h, rev, seen) in rows {
            if keep.contains(&h) && rev == 0 {
                continue;
            }
            if (revoked && rev != 0) || cutoff.is_some_and(|c| seen < c) {
                self.conn.execute("DELETE FROM tokens WHERE hash = ?1", [&h])?;
                gone.push(h);
            }
        }
        Ok(gone)
    }

    // ── Statistik ─────────────────────────────────────────────────────

    pub fn save_metrics_hour(&self, p: &crate::metrics::Point) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO metrics_hourly (ts, data) VALUES (?1, ?2)",
            params![p.ts, serde_json::to_string(p)?],
        )?;
        self.conn.execute("DELETE FROM metrics_hourly WHERE ts < ?1", [now() - crate::metrics::HOURS_KEPT_DAYS * 86400])?;
        Ok(())
    }

    pub fn metrics_hours(&self, since: i64) -> Result<Vec<crate::metrics::Point>> {
        let mut st = self.conn.prepare("SELECT data FROM metrics_hourly WHERE ts >= ?1 ORDER BY ts")?;
        let v: Vec<String> = st.query_map([since], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(v
            .into_iter()
            .filter_map(|s| serde_json::from_str::<crate::metrics::Point>(&s).ok())
            .map(|p| crate::metrics::Point { dur: if p.dur > 0 { p.dur.min(3600) } else { 3600 }, ..p })
            .collect())
    }

    /// Änderungszähler und gespeicherte Größe eines Docs.
    pub fn doc_stat(&self, doc: &str) -> Result<Option<(i64, i64)>> {
        Ok(self.conn.prepare_cached("SELECT seq, size FROM docs WHERE doc = ?1")?.query_row([doc], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    /// Zuletzt geänderte Docs (ohne Index): (space, doc, updated).
    pub fn recent_docs(&self, limit: i64) -> Result<Vec<(String, String, i64)>> {
        let mut st = self.conn.prepare("SELECT space, doc, updated FROM docs WHERE substr(doc, -7) != '/_index' ORDER BY updated DESC LIMIT ?1")?;
        let v = st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Anhänge insgesamt (Zahl, Bytes) – liegen außerhalb der Datenbank.
    pub fn blob_totals(&self) -> (i64, i64) {
        self.conn.query_row("SELECT COUNT(*), COALESCE(SUM(size),0) FROM blobs", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or((0, 0))
    }

    /// Hinweise für die Übersicht: Vaults ohne Mitglieder, Geräte lange nicht gesehen, gesperrte Geräte,
    /// fehlgeschlagene Anmeldungen (24 h).
    pub fn attention(&self) -> Result<serde_json::Value> {
        let t = now();
        let mut st = self.conn.prepare("SELECT id, name FROM spaces s WHERE NOT EXISTS (SELECT 1 FROM members m WHERE m.space = s.id) ORDER BY id")?;
        let empty: Vec<serde_json::Value> =
            st.query_map([], |r| Ok(serde_json::json!({ "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)? })))?.collect::<Result<_, _>>()?;
        let mut st = self.conn.prepare(
            "SELECT substr(t.hash,1,12), t.user_id, u.name, t.device, COALESCE(t.last_seen, t.created) FROM tokens t JOIN users u ON u.id = t.user_id
             WHERE t.revoked = 0 AND COALESCE(t.last_seen, t.created) < ?1 ORDER BY 5",
        )?;
        let stale: Vec<serde_json::Value> = st
            .query_map([t - 30 * 86400], |r| {
                Ok(serde_json::json!({ "id": r.get::<_, String>(0)?, "user": r.get::<_, String>(1)?, "name": r.get::<_, String>(2)?,
                    "device": r.get::<_, String>(3)?, "lastSeen": r.get::<_, i64>(4)? }))
            })?
            .collect::<Result<_, _>>()?;
        let revoked: i64 = self.conn.query_row("SELECT COUNT(*) FROM tokens WHERE revoked = 1", [], |r| r.get(0))?;
        let failed: i64 = self.conn.query_row("SELECT COUNT(*) FROM audit WHERE action = 'login.failed' AND ts >= ?1", [t - 86400], |r| r.get(0))?;
        Ok(serde_json::json!({ "vaultsWithoutMembers": empty, "staleDevices": stale, "revokedDevices": revoked, "failedLogins24h": failed }))
    }

    pub fn db_bytes(&self) -> i64 {
        self.conn.query_row("SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()", [], |r| r.get(0)).unwrap_or(0)
    }
}

fn normalize_code(c: &str) -> String {
    c.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Store {
        Store::open(Path::new(":memory:")).unwrap()
    }

    /// L2: Fehlversuche verdrängen nie die übrigen Einträge, beide Teile sind getrennt begrenzt.
    #[test]
    fn audit_getrennt_begrenzt() {
        let s = mem();
        for i in 0..20 {
            s.audit("admin", "1.2.3.4", "user.add", &format!("u{i}"));
        }
        for i in 0..(AUDIT_MAX_FAILED + 50) {
            s.audit("admin", "6.6.6.6", AUDIT_FAILED, &format!("f{i}"));
        }
        let count = |sql: &str| s.conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM audit WHERE action = 'login.failed'"), AUDIT_MAX_FAILED);
        assert_eq!(count("SELECT COUNT(*) FROM audit WHERE action != 'login.failed'"), 20, "Admin-Aktionen bleiben erhalten");
        // Die neuesten Fehlversuche bleiben
        let last: String = s.conn.query_row("SELECT detail FROM audit ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
        assert_eq!(last, format!("f{}", AUDIT_MAX_FAILED + 49));
        for i in 0..(AUDIT_MAX + 10) {
            s.audit("admin", "1.2.3.4", "file.edit", &format!("e{i}"));
        }
        assert_eq!(count("SELECT COUNT(*) FROM audit WHERE action != 'login.failed'"), AUDIT_MAX);
        assert_eq!(count("SELECT COUNT(*) FROM audit WHERE action = 'login.failed'"), AUDIT_MAX_FAILED, "Fehlversuche unberührt");
    }

    #[test]
    fn invite_flow() {
        let s = mem();
        s.add_user("anna", "Anna", None).unwrap();
        s.add_space("schule", "Schule").unwrap();
        s.set_member("schule", "anna", "write").unwrap();
        let code = s.create_invite("anna", 1, None).unwrap();
        let (tok, u, _) = s.redeem(&code.to_lowercase(), "Laptop").unwrap();
        assert_eq!(u.id, "anna");
        assert!(s.redeem(&code, "x").is_err(), "Code nur einmal");
        s.add_user("nico", "Nico", None).unwrap();
        let c2 = s.create_invite("anna", 1, None).unwrap();
        s.move_invite(&c2, "nico").unwrap();
        assert_eq!(s.redeem(&c2, "Tablet").unwrap().1.id, "nico");
        assert!(s.move_invite(&c2, "anna").is_err(), "eingelöste Codes nicht umhängen");
        assert_eq!(s.auth(&tok).unwrap().unwrap().0.id, "anna");
        assert!(s.auth("falsch").unwrap().is_none());
        let prefix = sha256_hex(tok.as_bytes())[..12].to_string();
        assert_eq!(s.revoke(&prefix).unwrap(), 1);
        assert!(s.auth(&tok).unwrap().is_none());
        assert_eq!(s.spaces_of("anna").unwrap()[0].role, "write");
    }

    /// Zwei Vaults auf demselben Rechner: zwei Geräte-Einträge, jeder gehört genau einem Vault.
    #[test]
    fn devices_belong_to_one_vault() {
        let mut s = mem();
        s.add_user("anna", "Anna", None).unwrap();
        for sp in ["schule", "rust"] {
            s.add_space(sp, sp).unwrap();
            s.set_member(sp, "anna", "owner").unwrap();
        }
        s.add_space("fremd", "Fremd").unwrap();
        assert!(s.create_invite("anna", 1, Some("fremd")).is_err(), "nur Vaults mit Zugriff");

        // Code für einen Vault → Gerät ist sofort gebunden
        let (t1, _, sp1) = s.redeem(&s.create_invite("anna", 1, Some("schule")).unwrap(), "Desktop").unwrap();
        assert_eq!(sp1.as_deref(), Some("schule"));
        assert_eq!(s.auth(&t1).unwrap().unwrap().1.as_deref(), Some("schule"));

        // Altes/ungebundenes Gerät bindet sich einmalig
        let t2 = s.issue_token("anna", "Desktop").unwrap();
        let h2 = sha256_hex(t2.as_bytes());
        assert_eq!(s.auth(&t2).unwrap().unwrap().1, None);
        assert_eq!(s.bind_token(&h2, "rust").unwrap().as_deref(), Some("rust"));
        assert_eq!(s.bind_token(&h2, "schule").unwrap().as_deref(), Some("rust"), "Bindung bleibt");

        // Geräteliste und Mitgliederliste trennen nach Vault
        let devs = s.devices("anna").unwrap();
        assert_eq!(devs.iter().filter(|d| d["space"] == "schule").count(), 1);
        assert_eq!(devs.iter().filter(|d| d["space"] == "rust").count(), 1);
        assert_eq!(s.members("rust").unwrap()[0]["devices"].as_array().unwrap().len(), 1);

        // Name aus dem Plugin wird übernommen
        s.rename_token(&h2, "Desktop (Rust)").unwrap();
        assert!(s.devices("anna").unwrap().iter().any(|d| d["device"] == "Desktop (Rust)"));
        s.rename_token(&h2, "").unwrap();
        assert!(s.devices("anna").unwrap().iter().any(|d| d["device"] == "Desktop (Rust)"), "leerer Name ändert nichts");

        // Von Hand zuordnen: nur mit Zugriff
        let t3 = s.issue_token("anna", "Tablet").unwrap();
        let id3 = sha256_hex(t3.as_bytes())[..12].to_string();
        assert!(s.assign_device(&id3, "fremd").is_err());
        s.assign_device(&id3, "schule").unwrap();
        assert_eq!(s.auth(&t3).unwrap().unwrap().1.as_deref(), Some("schule"));

        // Vault gelöscht → seine Geräte und offenen Codes sind weg, die des anderen Vaults bleiben
        let offen = s.create_invite("anna", 1, Some("rust")).unwrap();
        s.delete_space("rust").unwrap();
        assert!(s.auth(&t2).unwrap().is_none());
        assert!(s.redeem(&offen, "x").is_err());
        assert!(s.auth(&t1).unwrap().is_some());
    }

    /// Bestehende Datenbanken bekommen die Spalten, vorhandene Geräte bleiben gültig und ungebunden.
    #[test]
    fn migration_keeps_tokens() {
        let dir = std::env::temp_dir().join(format!("tandem-mig-{}", random_token(6)));
        let path = dir.join("t.db");
        let tok = {
            let s = Store::open(&path).unwrap();
            s.add_user("anna", "Anna", None).unwrap();
            let t = s.issue_token("anna", "Laptop").unwrap();
            s.conn.execute_batch("ALTER TABLE tokens DROP COLUMN space; ALTER TABLE invites DROP COLUMN space;").unwrap();
            t
        };
        let s = Store::open(&path).unwrap();
        assert_eq!(s.auth(&tok).unwrap().unwrap().1, None);
        drop(s);
        Store::open(&path).unwrap(); // zweites Öffnen migriert nicht erneut
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn service_keeps_token_and_only_reads() {
        let mut s = mem();
        s.add_space("schule", "Schule").unwrap();
        s.add_user("lp", "Lernplattform", None).unwrap();
        s.set_member("schule", "lp", "write").unwrap();
        let old = s.issue_token("lp", "lernplattform").unwrap();
        s.make_service("lp").unwrap();
        assert!(s.auth(&old).unwrap().is_some(), "Übernehmen behält den Token");
        assert_eq!(s.role("schule", "lp").unwrap().as_deref(), Some("read"));
        assert!(s.set_member("schule", "lp", "owner").is_err());
        assert_eq!(s.services().unwrap().len(), 1);
        let (new, revoked) = s.replace_token("lp", "Lernplattform").unwrap();
        assert_eq!(revoked.len(), 1);
        assert!(s.auth(&old).unwrap().is_none());
        assert!(s.auth(&new).unwrap().is_some());
    }

    #[test]
    fn seq_and_changes() {
        let mut s = mem();
        s.add_space("sp", "Sp").unwrap();
        assert_eq!(s.append_update("sp", "sp/a", &[0, 0]).unwrap(), 1);
        assert_eq!(s.append_update("sp", "sp/b", &[0, 0]).unwrap(), 2);
        assert_eq!(s.append_update("sp", "sp/a", &[0, 0]).unwrap(), 3);
        assert_eq!(s.changed_since("sp", 2).unwrap(), vec!["sp/a"]);
        assert_eq!(s.changed_since("sp", 0).unwrap().len(), 2);
        s.compact("sp/a", &[0, 0]).unwrap();
        assert_eq!(s.update_count("sp/a").unwrap(), 1);
    }
}
