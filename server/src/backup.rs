//! Sicherungen der Datenbank: automatisch (täglich, Aufbewahrung nach Tag/Woche/Monat) und von Hand.
//!
//! Eine Sicherung ist eine konsistente Kopie der SQLite-Datenbank (`VACUUM INTO`). Anhänge liegen
//! unveränderlich nach Hash in `data/blobs/` und werden nie gelöscht – jede Sicherung passt daher zu ihnen.
//! Dateinamen: automatisch `tandem-JJJJ-MM-TT.db`, von Hand `manuell-JJJJ-MM-TT-hhmmss[-label].db`.

use crate::db::{Store, now, random_token};
use crate::hub::Hub;
use anyhow::{Result, bail};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// automatische Sicherung an/aus
    pub auto: bool,
    pub keep_daily: u32,
    pub keep_weekly: u32,
    pub keep_monthly: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { auto: true, keep_daily: 7, keep_weekly: 4, keep_monthly: 6 }
    }
}

impl Settings {
    pub fn load(st: &Store) -> Self {
        st.setting("backup").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self, st: &Store) -> Result<()> {
        if self.keep_daily > 365 || self.keep_weekly > 260 || self.keep_monthly > 120 {
            bail!("Aufbewahrung zu groß");
        }
        if self.keep_daily + self.keep_weekly + self.keep_monthly == 0 && self.auto {
            bail!("Mindestens eine automatische Sicherung aufbewahren");
        }
        st.set_setting("backup", &serde_json::to_string(self)?)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub name: String,
    /// "auto" | "manual"
    pub kind: &'static str,
    pub created: i64,
    pub size: u64,
    pub label: Option<String>,
}

/// Tage seit 1970 → (Jahr, Monat, Tag) (Algorithmus von Howard Hinnant).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// (Jahr, Monat, Tag) → Tage seit 1970.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Nur harmlose Dateinamen (kein Pfad).
pub fn valid_name(n: &str) -> bool {
    n.len() <= 120
        && n.ends_with(".db")
        && (n.starts_with("tandem-") || n.starts_with("manuell-"))
        && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        && !n.contains("..")
}

fn parse(name: &str, size: u64, mtime: i64) -> Option<Info> {
    if !valid_name(name) {
        return None;
    }
    let stem = name.strip_suffix(".db")?;
    if let Some(date) = stem.strip_prefix("tandem-") {
        let (y, m, d) = parse_date(date)?;
        return Some(Info { name: name.into(), kind: "auto", created: days_from_civil(y, m, d) * 86400, size, label: None });
    }
    let rest = stem.strip_prefix("manuell-")?;
    let (date, rest) = (rest.get(..10)?, rest.get(10..)?);
    let (y, m, d) = parse_date(date)?;
    let rest = rest.strip_prefix('-')?;
    let (time, label) = (rest.get(..6)?, rest.get(6..).and_then(|l| l.strip_prefix('-')).filter(|l| !l.is_empty()));
    let t: i64 = time.parse().ok()?;
    let secs = (t / 10000) * 3600 + (t / 100 % 100) * 60 + t % 100;
    let created = days_from_civil(y, m, d) * 86400 + secs;
    let _ = mtime;
    Some(Info { name: name.into(), kind: "manual", created, size, label: label.map(|l| l.replace('_', " ")) })
}

fn parse_date(s: &str) -> Option<(i64, u32, u32)> {
    let mut it = s.split('-');
    let y = it.next()?.parse().ok()?;
    let m = it.next()?.parse().ok()?;
    let d = it.next()?.parse().ok()?;
    if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

pub fn list(dir: &Path) -> Vec<Info> {
    let mut v: Vec<Info> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            let mtime = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
            parse(e.file_name().to_str()?, md.len(), mtime)
        })
        .collect();
    v.sort_by(|a, b| b.created.cmp(&a.created).then(b.name.cmp(&a.name)));
    v
}

/// Label für Dateinamen säubern: a-z, 0-9, _ (max. 40 Zeichen).
fn clean_label(l: &str) -> String {
    let s: String = l
        .trim()
        .chars()
        .map(|c| match c {
            'ä' | 'Ä' => 'a',
            'ö' | 'Ö' => 'o',
            'ü' | 'Ü' => 'u',
            'ß' => 's',
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ => '_',
        })
        .collect();
    s.trim_matches('_').chars().take(40).collect()
}

/// Immer nur eine Sicherung zugleich (gleicher Dateiname in derselben Sekunde, Last auf der Platte).
static RUNNING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Sicherung von Hand. Kopiert über eine Leseverbindung – geschrieben wird währenddessen weiter.
pub fn create_manual(hub: &Hub, dir: &Path, label: Option<&str>) -> Result<Info> {
    let _one = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let raw_label = label;
    std::fs::create_dir_all(dir)?;
    let t = now();
    let (y, m, d) = civil_from_days(t.div_euclid(86400));
    let s = t.rem_euclid(86400);
    let label = label.map(clean_label).filter(|l| !l.is_empty());
    let base = format!("manuell-{y:04}-{m:02}-{d:02}-{:02}{:02}{:02}", s / 3600, s / 60 % 60, s % 60);
    let label = label.unwrap_or_default();
    // Gleiche Sekunde, gleiches Label: Zähler anhängen (wird Teil des Labels)
    let mut n = 1;
    let (name, path) = loop {
        let l = match (label.is_empty(), n) {
            (true, 1) => String::new(),
            (true, n) => format!("-{n}"),
            (false, 1) => format!("-{label}"),
            (false, n) => format!("-{label}_{n}"),
        };
        let name = format!("{base}{l}.db");
        let path = dir.join(&name);
        if !path.exists() {
            break (name, path);
        }
        n += 1;
        if n > 99 {
            bail!("Zu viele Sicherungen in derselben Sekunde");
        }
    };
    hub.read(|st| st.backup(&path))?;
    let size = std::fs::metadata(&path)?.len();
    let mut info = parse(&name, size, t).expect("eigener Name");
    // Bezeichnung unverfälscht merken (der Dateiname kennt nur a-z, 0-9, _)
    if let Some(raw) = raw_label.map(str::trim).filter(|l| !l.is_empty()) {
        let raw: String = raw.chars().filter(|c| !c.is_control()).take(80).collect();
        hub.store.lock().unwrap_or_else(|e| e.into_inner()).set_setting(&format!("backup-label:{name}"), &raw)?;
        info.label = Some(raw);
    }
    Ok(info)
}

/// So beginnen unfertige Sicherungen (`Store::backup`) – von `list`/`valid_name` nie als Sicherung erkannt.
pub const TMP_PREFIX: &str = ".tandem-backup-";
const DOWNLOAD_PREFIX: &str = ".tandem-download-";

/// Reste abgebrochener Sicherungen und Downloads löschen (beim Start, bevor etwas Neues beginnt).
pub fn remove_leftovers(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let Some(n) = name.to_str() else { continue };
        if (n.starts_with(TMP_PREFIX) || n.starts_with(DOWNLOAD_PREFIX)) && n.contains(".tmp") {
            match std::fs::remove_file(e.path()) {
                Ok(()) => tracing::info!("Rest einer abgebrochenen Sicherung gelöscht: {n}"),
                Err(e) => tracing::warn!("{n} nicht gelöscht: {e}"),
            }
        }
    }
}

/// Automatische Tagessicherung (falls heute noch keine) und Ausdünnen. Liefert den Pfad einer neuen Sicherung.
pub fn auto_backup(hub: &Hub, dir: &Path) -> Result<Option<PathBuf>> {
    let _one = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = hub.read(Settings::load);
    if !cfg.auto {
        return Ok(None);
    }
    std::fs::create_dir_all(dir)?;
    let (y, m, d) = civil_from_days(now().div_euclid(86400));
    let file = dir.join(format!("tandem-{y:04}-{m:02}-{d:02}.db"));
    let created = if file.exists() {
        None
    } else {
        hub.read(|st| st.backup(&file))?;
        Some(file)
    };
    prune(dir, &cfg)?;
    Ok(created)
}

/// Liste mit den gespeicherten (unverfälschten) Bezeichnungen.
pub fn list_labeled(st: &Store, dir: &Path) -> Vec<Info> {
    let mut v = list(dir);
    for i in &mut v {
        if let Some(l) = st.setting(&format!("backup-label:{}", i.name)) {
            i.label = Some(l);
        }
    }
    v
}

/// Automatische Sicherungen nach Großvater-Vater-Sohn ausdünnen: die neuesten `keep_daily`, dazu je Woche
/// bzw. Monat die neueste für die letzten `keep_weekly` Wochen und `keep_monthly` Monate. Manuelle bleiben.
pub fn prune(dir: &Path, cfg: &Settings) -> Result<Vec<String>> {
    // Ist die automatische Sicherung aus, bleiben vorhandene automatische Sicherungen unangetastet.
    if !cfg.auto {
        return Ok(Vec::new());
    }
    let autos: Vec<Info> = list(dir).into_iter().filter(|i| i.kind == "auto").collect(); // neueste zuerst
    let keep = to_keep(&autos, cfg);
    let mut gone = Vec::new();
    for i in autos {
        if !keep.contains(&i.name) {
            std::fs::remove_file(dir.join(&i.name))?;
            gone.push(i.name);
        }
    }
    Ok(gone)
}

fn to_keep(autos_newest_first: &[Info], cfg: &Settings) -> std::collections::HashSet<String> {
    use std::collections::HashSet;
    let mut keep: HashSet<String> = HashSet::new();
    for i in autos_newest_first.iter().take(cfg.keep_daily as usize) {
        keep.insert(i.name.clone());
    }
    let mut weeks = HashSet::new();
    let mut months = HashSet::new();
    for i in autos_newest_first {
        let day = i.created.div_euclid(86400);
        let week = (day + 3).div_euclid(7); // Wochen ab Montag
        let (y, m, _) = civil_from_days(day);
        if weeks.len() < cfg.keep_weekly as usize && weeks.insert(week) {
            keep.insert(i.name.clone());
        }
        if months.len() < cfg.keep_monthly as usize && months.insert((y, m)) {
            keep.insert(i.name.clone());
        }
    }
    keep
}

/// Sicherung nur lesend öffnen.
pub fn open(dir: &Path, name: &str) -> Result<Connection> {
    if !valid_name(name) {
        bail!("Name ungültig");
    }
    let path = dir.join(name);
    if !path.exists() {
        bail!("Sicherung nicht gefunden");
    }
    Ok(Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?)
}

// ── Download-Kopie ohne Zugangsdaten ─────────────────────────────────

/// Tabellen, die eine ältere Sicherung noch nicht haben kann.
fn table_exists(conn: &Connection, name: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [name], |r| r.get::<_, i64>(0))? > 0)
}

/// Leert in einer geöffneten Kopie alle Zugangsdaten: Sitzungen, offene Setup-Codes (samt dort
/// zwischengespeicherter Hashes/Geheimnisse), Geräte- und Dienst-Tokens, offene Einladungscodes,
/// Passwort-Hashes und TOTP-Geheimnisse der Admins. Passkey-Public-Keys, Personen, Vaults samt
/// Inhalt, Verlauf, Einstellungen und Protokoll bleiben unverändert. Danach `VACUUM`, damit die
/// geleerten Werte auch nicht in freien Seiten der Datei zurückbleiben.
pub fn sanitize_for_download(conn: &Connection) -> Result<()> {
    // Kein Rollback-Journal auf der Platte (darin stünden die alten Zeilen), gelöschte Seiten überschreiben.
    conn.execute_batch("PRAGMA journal_mode=MEMORY; PRAGMA secure_delete=ON;")?;
    let tx = conn.unchecked_transaction()?;
    if table_exists(&tx, "admin_sessions")? {
        tx.execute("DELETE FROM admin_sessions", [])?;
    }
    if table_exists(&tx, "admin_setup")? {
        tx.execute("DELETE FROM admin_setup", [])?;
    }
    if table_exists(&tx, "invites")? {
        // Eingelöste Codes sind keine Zugangsdaten mehr und bleiben als Historie stehen.
        tx.execute("DELETE FROM invites WHERE used = 0", [])?;
    }
    if table_exists(&tx, "tokens")? {
        tx.execute("DELETE FROM tokens", [])?;
    }
    if table_exists(&tx, "admins")? {
        // Zeilen bleiben, damit die Admin-Rolle der Person erkennbar bleibt; ohne Hash/Geheimnis kein Login.
        tx.execute("UPDATE admins SET pw_hash = '', totp_secret = '', totp_last = 0", [])?;
    }
    tx.commit()?;
    conn.execute_batch("VACUUM;")?;
    Ok(())
}

/// Schreibt eine für den Download bereinigte Kopie der Datenbank `src` nach `dst` und liefert ihre
/// Größe. `dst` muss neu sein und wird nur für den Besitzer lesbar angelegt.
pub fn write_download_copy(src: &Path, dst: &Path) -> Result<u64> {
    let mut input = std::fs::File::open(src)?;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut out = opts.open(dst)?;
    std::io::copy(&mut input, &mut out)?;
    out.sync_all()?;
    drop(out);
    let conn = Connection::open(dst)?;
    sanitize_for_download(&conn)?;
    conn.close().map_err(|(_, e)| anyhow::anyhow!(e))?;
    Ok(std::fs::metadata(dst)?.len())
}

/// Bereinigte Download-Kopie einer Sicherung im Verzeichnis `dir`; wird beim Ablegen gelöscht.
/// Die Datei heißt `.tandem-download-*.tmp` und wird von `list`/`valid_name` nie als Sicherung erkannt.
pub struct DownloadCopy {
    path: PathBuf,
    file: Option<tokio::fs::File>,
    pub len: u64,
}

impl DownloadCopy {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub async fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use tokio::io::AsyncReadExt;
        match self.file.as_mut() {
            Some(f) => f.read(buf).await,
            None => Ok(0),
        }
    }
}

impl Drop for DownloadCopy {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
        for suffix in ["-journal", "-wal", "-shm"] {
            let mut os = self.path.as_os_str().to_os_string();
            os.push(suffix);
            let _ = std::fs::remove_file(PathBuf::from(os));
        }
    }
}

/// Erzeugt die bereinigte Download-Kopie einer Sicherung (blockierend; im Server per `spawn_blocking`).
pub fn prepare_download(dir: &Path, name: &str) -> Result<DownloadCopy> {
    if !valid_name(name) {
        bail!("Name ungültig");
    }
    let src = dir.join(name);
    if !src.is_file() {
        bail!("Sicherung nicht gefunden");
    }
    let mut tmp = None;
    for _ in 0..8 {
        let p = dir.join(format!("{DOWNLOAD_PREFIX}{}.tmp", random_token(16)));
        match write_download_copy(&src, &p) {
            Ok(len) => {
                tmp = Some((p, len));
                break;
            }
            Err(e) if e.downcast_ref::<std::io::Error>().is_some_and(|io| io.kind() == std::io::ErrorKind::AlreadyExists) => continue,
            Err(e) => {
                let _ = std::fs::remove_file(&p);
                return Err(e);
            }
        }
    }
    let (path, len) = tmp.ok_or_else(|| anyhow::anyhow!("Kein freier Name für die Download-Kopie"))?;
    match std::fs::File::open(&path) {
        Ok(f) => Ok(DownloadCopy { path, file: Some(tokio::fs::File::from_std(f)), len }),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(e.into())
        }
    }
}

/// Doc aus einer Sicherung zusammensetzen (None, wenn es dort keine Updates gibt).
pub fn load_doc(conn: &Connection, doc: &str) -> Result<Option<yrs::Doc>> {
    use yrs::Transact;
    use yrs::updates::decoder::Decode;
    let mut st = conn.prepare_cached("SELECT data FROM updates WHERE doc = ?1 ORDER BY id")?;
    let rows: Vec<Vec<u8>> = st.query_map([doc], |r| r.get(0))?.collect::<Result<_, _>>()?;
    if rows.is_empty() {
        return Ok(None);
    }
    let d = yrs::Doc::new();
    {
        let mut txn = d.transact_mut();
        for r in rows {
            if let Ok(u) = yrs::Update::decode_v1(&r) {
                let _ = txn.apply_update(u);
            }
        }
    }
    Ok(Some(d))
}

/// Vault aus einer Datenbank (laufende oder Sicherung, nur lesend) als tar schreiben – für die Kommandozeile.
/// Liefert die Zahl der Dateien. Bei Pfad-Doppelungen gewinnt wie im Plugin die kleinste docId.
pub fn export_tar(conn: &Connection, blob_dir: &Path, space: &str, out: &mut impl std::io::Write) -> Result<usize> {
    use crate::vault;
    if !spaces(conn)?.iter().any(|s| s.0 == space) {
        bail!("Vault {space} nicht gefunden");
    }
    if is_e2ee(conn, space) {
        bail!("Vault {space} ist Ende-zu-Ende-verschlüsselt – exportieren lässt er sich nur aus Obsidian heraus");
    }
    let entries = load_doc(conn, &format!("{space}/{}", vault::INDEX))?.map(|d| vault::read_index(&d)).unwrap_or_default();
    let mut winners: std::collections::BTreeMap<String, &vault::Entry> = std::collections::BTreeMap::new();
    for e in entries.iter().filter(|e| !e.del) {
        let w = winners.entry(e.path.clone()).or_insert(e);
        if e.id < w.id {
            *w = e;
        }
    }
    let mut n = 0;
    for (path, e) in winners {
        let mtime = (e.ts / 1000.0).max(0.0) as u64;
        let docname = format!("{space}/{}", e.id);
        let bytes: Option<Vec<u8>> = match e.kind.as_str() {
            "md" => load_doc(conn, &docname)?.map(|d| vault::read_text(&d).into_bytes()),
            "ink" => load_doc(conn, &docname)?.and_then(|d| crate::files_api::encode_ink(&d)).map(String::into_bytes),
            _ => None,
        };
        if let Some(b) = bytes {
            out.write_all(&crate::tar::file_header(&path, b.len() as u64, mtime))?;
            out.write_all(&b)?;
            out.write_all(&vec![0u8; crate::tar::padding(b.len() as u64)])?;
            n += 1;
        } else if e.kind == "blob" {
            let Some(h) = e.hash.as_deref().filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())) else { continue };
            let p = blob_dir.join(space).join(&h[..2]).join(h);
            let Ok(mut f) = std::fs::File::open(&p) else { continue };
            let size = f.metadata()?.len();
            out.write_all(&crate::tar::file_header(&path, size, mtime))?;
            let copied = std::io::copy(&mut (&mut f).take(size), out)?;
            if copied < size {
                out.write_all(&vec![0u8; (size - copied) as usize])?;
            }
            out.write_all(&vec![0u8; crate::tar::padding(size)])?;
            n += 1;
        }
    }
    out.write_all(&crate::tar::trailer())?;
    Ok(n)
}

/// Ist der Space in dieser Datenbank Ende-zu-Ende-verschlüsselt? (Ältere Sicherungen haben die Spalte nicht.)
pub fn is_e2ee(conn: &Connection, space: &str) -> bool {
    conn.query_row("SELECT e2ee FROM spaces WHERE id = ?1", [space], |r| r.get::<_, Option<String>>(0)).ok().flatten().is_some()
}

/// Spaces einer Sicherung.
pub fn spaces(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut st = conn.prepare("SELECT id, name FROM spaces ORDER BY id")?;
    let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str) -> Info {
        parse(name, 1, 0).unwrap()
    }

    #[test]
    fn names() {
        assert!(valid_name("tandem-2026-11-02.db"));
        assert!(valid_name("manuell-2026-11-02-171501-vor_umbau.db"));
        for bad in ["../x.db", "tandem-2026.db/..", "x.db", "tandem-2026-11-02.sqlite", "manuell-a/b.db"] {
            assert!(!valid_name(bad) || parse(bad, 0, 0).is_none(), "{bad}");
        }
        let m = info("manuell-2026-11-02-171501-vor_umbau.db");
        assert_eq!(m.kind, "manual");
        assert_eq!(m.label.as_deref(), Some("vor umbau"));
        assert_eq!(m.created, days_from_civil(2026, 11, 2) * 86400 + 17 * 3600 + 15 * 60 + 1);
        assert_eq!(info("tandem-2026-11-02.db").created, days_from_civil(2026, 11, 2) * 86400);
        assert_eq!(clean_label("Vor dem Umbau! (Größe)"), "vor_dem_umbau___grose");
        for d in [0, 20759, 11016, -1] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
    }

    #[test]
    fn gfs_retention() {
        // 120 Tage täglich, neueste zuerst
        let start = days_from_civil(2026, 11, 2);
        let autos: Vec<Info> = (0..120)
            .map(|i| {
                let (y, m, d) = civil_from_days(start - i);
                info(&format!("tandem-{y:04}-{m:02}-{d:02}.db"))
            })
            .collect();
        let keep = to_keep(&autos, &Settings { auto: true, keep_daily: 7, keep_weekly: 4, keep_monthly: 3 });
        // 7 tägliche; Wochen 1–4 enthalten die neueste (schon gezählt) bzw. je eine ältere; Monate: Nov/Okt/Sep
        assert!(keep.contains("tandem-2026-11-02.db") && keep.contains("tandem-2026-10-27.db"));
        assert!(!keep.contains("tandem-2026-10-26.db") || keep.len() <= 7 + 4 + 3);
        assert!(keep.contains("tandem-2026-09-30.db"), "neueste im September");
        assert!(!keep.iter().any(|k| k.starts_with("tandem-2026-08")), "August liegt außerhalb von 3 Monaten");
        assert!(keep.len() <= 14);
    }

    fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
        !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
    }

    #[tokio::test]
    async fn download_copy_has_no_credentials_but_all_vault_data() {
        use crate::db::sha256_hex;
        let norm = |c: &str| c.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect::<String>();
        let dir = std::env::temp_dir().join(format!("tandem-dl-{}", random_token(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("tandem.db");
        let mut s = Store::open(&db).unwrap();
        s.add_user("anna", "Anna", None).unwrap();
        s.add_space("notes", "Notizen").unwrap();
        s.set_member("notes", "anna", "owner").unwrap();
        s.append_update("notes", "notes/doc1", &[1, 2, 3, 4]).unwrap();
        s.add_blob("notes", &"a".repeat(64), 123).unwrap();
        s.add_snapshot("notes/doc1", 1700000000, &[9, 8, 7]).unwrap();
        s.audit("anna", "127.0.0.1", "login", "Test");
        s.set_setting("backup", "{}").unwrap();

        // Admin mit Passwort-Hash, TOTP-Geheimnis, Passkey, Sitzung, Tokens und Einladungen
        let code = s.create_admin_setup("anna").unwrap();
        let pw_hash = crate::auth::hash_password("sehr-langes-geheimnis").unwrap();
        let totp = "JBSWY3DPEHPK3PXPJBSWY3DP";
        s.admin_setup_stage(&code, &pw_hash, totp).unwrap();
        s.admin_setup_finish(&code, 42).unwrap();
        s.add_passkey("anna", "pk1", "Laptop", &[0xA5, 0x01, 0x02], -7, 0).unwrap();
        let offener_setup = s.create_admin_setup("anna").unwrap();
        let offener_setup_hash = sha256_hex(offener_setup.as_bytes());
        let stufe_pw = crate::auth::hash_password("zweites-geheimnis").unwrap();
        s.admin_setup_stage(&offener_setup, &stufe_pw, "NOPQRS2345UVWXYZ").unwrap();
        let session = s.create_session("anna", "127.0.0.1", "Test").unwrap();
        let session_hash = sha256_hex(session.as_bytes());
        let token = s.issue_token("anna", "Laptop").unwrap();
        let token_hash = sha256_hex(token.as_bytes());
        let code_used = s.create_invite("anna", 1, None).unwrap();
        s.redeem(&code_used, "Altgerät").unwrap();
        let code_open = s.create_invite("anna", 1, None).unwrap();
        let open_hash = sha256_hex(norm(&code_open).as_bytes());

        let name = "manuell-2026-12-21-120000-test.db";
        s.backup(&dir.join(name)).unwrap();
        let conn = open(&dir, name).unwrap();

        let mut copy = prepare_download(&dir, name).unwrap();
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = copy.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&buf[..n]);
        }
        assert_eq!(bytes.len() as u64, copy.len);

        // Rohbytes: keine Geheimnisse, auch nicht in freien Seiten
        for needle in [
            pw_hash.as_bytes(),
            stufe_pw.as_bytes(),
            totp.as_bytes(),
            b"NOPQRS2345UVWXYZ".as_slice(),
            session_hash.as_bytes(),
            token_hash.as_bytes(),
            open_hash.as_bytes(),
            offener_setup_hash.as_bytes(),
        ] {
            assert!(!contains_bytes(&bytes, needle), "Geheimnis noch in der Download-Datei: {}", String::from_utf8_lossy(&needle[..needle.len().min(16)]));
        }
        assert!(!contains_bytes(&bytes, offener_setup.as_bytes()));
        assert!(contains_bytes(&bytes, "Notizen".as_bytes()));

        // Struktur der Kopie
        let clean = Connection::open_with_flags(copy.path(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let q = |sql: &str| -> i64 { clean.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(q("SELECT COUNT(*) FROM admin_sessions"), 0, "Sitzungen geleert");
        assert_eq!(q("SELECT COUNT(*) FROM admin_setup"), 0, "Setup-Codes geleert");
        assert_eq!(q("SELECT COUNT(*) FROM tokens"), 0, "Geräte-/Dienst-Tokens geleert");
        assert_eq!(q("SELECT COUNT(*) FROM invites WHERE used = 0"), 0, "offene Einladungen geleert");
        assert_eq!(q("SELECT COUNT(*) FROM invites WHERE used = 1"), 1, "eingelöste Einladung bleibt");
        assert_eq!(q("SELECT COUNT(*) FROM admins WHERE pw_hash = '' AND totp_secret = ''"), 1, "Admin-Hash und TOTP-Secret geleert");
        assert_eq!(q("SELECT COUNT(*) FROM admin_passkeys"), 1, "Passkey-Public-Key bleibt");
        assert_eq!(q("SELECT COUNT(*) FROM users WHERE id = 'anna'"), 1);
        // Vault-Daten vollständig
        for table in ["users", "spaces", "members", "updates", "docs", "snapshots", "blobs", "audit", "settings"] {
            let a: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap();
            let b: i64 = clean.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap();
            assert_eq!(a, b, "{table}");
            assert!(a > 0, "{table} sollte Daten haben");
        }
        let upd: Vec<u8> = clean.query_row("SELECT data FROM updates WHERE doc = 'notes/doc1'", [], |r| r.get(0)).unwrap();
        assert_eq!(upd, vec![1, 2, 3, 4]);
        let (sp, blob_hash, size): (String, String, i64) =
            clean.query_row("SELECT space, hash, size FROM blobs", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((sp.as_str(), blob_hash.as_str(), size), ("notes", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 123));

        // Temp-Datei wird beim Ablegen gelöscht, und zwar vollständig (keine Journal-Reste)
        drop(clean);
        let clean_path = copy.path().to_path_buf();
        drop(copy);
        assert!(!clean_path.exists(), "Download-Kopie gelöscht");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".tandem-download-"))
            .collect();
        assert!(leftovers.is_empty(), "Reste: {leftovers:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn test_hub(name: &str, rows: usize) -> (PathBuf, std::sync::Arc<Hub>) {
        let dir = std::env::temp_dir().join(format!("tandem-{name}-{}", random_token(6)));
        let mut st = Store::open(&dir.join("t.db")).unwrap();
        st.add_space("sp", "Sp").unwrap();
        let data: Vec<u8> = (0..1u32 << 20).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
        for _ in 0..rows {
            st.append_update("sp", "sp/x", &data).unwrap();
        }
        (dir, Hub::new(st, Default::default()))
    }

    fn names_in(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
    }

    /// Während eine Sicherung läuft, ist unter ihrem Namen nichts zu sehen – und danach gleich die ganze.
    #[test]
    fn unfinished_backup_is_invisible() {
        let (dir, hub) = test_hub("sicherung", 60);
        let b = dir.join("backups");
        let done = std::sync::atomic::AtomicBool::new(false);
        let polls = std::thread::scope(|s| {
            let watcher = s.spawn(|| {
                let mut seen_running = 0;
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    for i in list(&b) {
                        let c = open(&b, &i.name).unwrap();
                        assert_eq!(spaces(&c).expect("unvollständige Sicherung in der Liste").len(), 1);
                        assert_eq!(std::fs::metadata(b.join(&i.name)).unwrap().len(), i.size, "wächst noch");
                    }
                    seen_running += usize::from(b.exists() && !names_in(&b).is_empty() && list(&b).is_empty());
                }
                seen_running
            });
            let r = (create_manual(&hub, &b, Some("a")), auto_backup(&hub, &b));
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            r.0.unwrap();
            r.1.unwrap().unwrap();
            watcher.join().unwrap()
        });
        assert!(polls > 0, "Beobachter war zu langsam, um eine laufende Sicherung zu sehen");
        assert_eq!(list(&b).len(), 2);
        assert_eq!(names_in(&b).len(), 2, "keine Reste");
        std::fs::remove_dir_all(dir).ok();
    }

    /// Scheitert die Sicherung, bleibt nichts liegen, und die heutige gilt weiter als fehlend.
    #[test]
    fn failed_backup_leaves_nothing() {
        let (dir, hub) = test_hub("fehlschlag", 1);
        let b = dir.join("backups");
        // Kopie mit beschädigter zweiter Hälfte (dort liegt das Update): Die Sicherung bricht mittendrin ab.
        hub.store.lock().unwrap().conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        let mut bad = std::fs::read(dir.join("t.db")).unwrap();
        let half = bad.len() / 2;
        bad[half..].fill(0xAA);
        std::fs::write(dir.join("kaputt.db"), &bad).unwrap();
        let hub2 = Hub::new(Store::open(&dir.join("kaputt.db")).unwrap(), Default::default());
        assert!(auto_backup(&hub2, &b).is_err());
        assert_eq!(names_in(&b), Vec::<String>::new());
        assert!(auto_backup(&hub, &b).unwrap().is_some(), "wird nachgeholt");
        std::fs::remove_dir_all(dir).ok();
    }

    /// Reste eines Absturzes: nie gelistet, nie öffnbar, beim Start gelöscht. Alles andere bleibt.
    #[test]
    fn leftovers_are_removed_at_start() {
        let dir = std::env::temp_dir().join(format!("tandem-reste-{}", random_token(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let rest = [".tandem-backup-abc.tmp", ".tandem-backup-abc.tmp-journal", ".tandem-download-abc.tmp", ".tandem-download-abc.tmp-journal"];
        let keep = ["tandem-2026-12-22.db", "manuell-2026-12-22-120000.db", "notiz.tmp"];
        for n in rest.iter().chain(&keep) {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        assert_eq!(list(&dir).len(), 2);
        for n in rest {
            assert!(open(&dir, n).is_err() && prepare_download(&dir, n).is_err());
        }
        remove_leftovers(&dir);
        let mut left = names_in(&dir);
        left.sort();
        assert_eq!(left, ["manuell-2026-12-22-120000.db", "notiz.tmp", "tandem-2026-12-22.db"]);
        std::fs::remove_dir_all(dir).ok();
    }
}
