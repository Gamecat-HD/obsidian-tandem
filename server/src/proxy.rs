//! Client-IP hinter Reverse-Proxys.
//!
//! Ohne Konfiguration zählt die Adresse der TCP-Verbindung; Header wie `X-Forwarded-For` werden ignoriert
//! (sonst könnte jeder, der den Server am Proxy vorbei erreicht, seine IP frei wählen).
//! Mit `TANDEM_TRUSTED_PROXIES` (IPs, CIDRs, `private`, `cloudflare`) wertet der Server den Header aus
//! `TANDEM_CLIENT_IP_HEADER` aus – aber nur, wenn die Verbindung von einem dieser Proxys kommt.
//! `X-Forwarded-For` wird von rechts gelesen: vertraute Proxys werden übersprungen, die erste fremde
//! Adresse ist der Client. Was weiter links steht, hat der Client selbst geschrieben und zählt nicht.

use axum::http::HeaderMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Interner Header mit der ermittelten Client-IP. Die Middleware in `server.rs` entfernt einen
/// mitgeschickten Wert immer und setzt ihn selbst; `server::client_ip` liest nur diesen Header.
pub const RESOLVED_HEADER: &str = "x-tandem-client-ip";

/// Header, die Proxys üblicherweise setzen (für die Warnung, wenn kein Proxy konfiguriert ist).
const PROXY_HEADERS: [&str; 3] = ["x-forwarded-for", "x-real-ip", "cf-connecting-ip"];

/// Veröffentlichte Adressbereiche von Cloudflare (https://www.cloudflare.com/ips/, Stand 2026-12).
const CLOUDFLARE: &[&str] = &[
    "173.245.48.0/20", "103.21.244.0/22", "103.22.200.0/22", "103.31.4.0/22", "141.101.64.0/18", "108.162.192.0/18",
    "190.93.240.0/20", "188.114.96.0/20", "197.234.240.0/22", "198.41.128.0/17", "162.158.0.0/15", "104.16.0.0/13",
    "104.24.0.0/14", "172.64.0.0/13", "131.0.72.0/22", "2400:cb00::/32", "2606:4700::/32", "2803:f800::/32",
    "2405:b500::/32", "2405:8100::/32", "2a06:98c0::/29", "2c0f:f248::/32",
];

/// Loopback, private Netze (RFC 1918, ULA) und Link-Local – typisch für Docker-Netze und einen Proxy auf demselben Host.
const PRIVATE: &[&str] = &["127.0.0.0/8", "::1/128", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7", "169.254.0.0/16", "fe80::/10"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Net {
    addr: IpAddr,
    prefix: u8,
}

impl Net {
    pub fn parse(s: &str) -> Option<Net> {
        let (a, p) = match s.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (s, None),
        };
        let addr = a.trim().parse::<IpAddr>().ok()?.to_canonical();
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = match p {
            Some(p) => p.trim().parse::<u8>().ok().filter(|p| *p <= max)?,
            None => max,
        };
        Some(Net { addr, prefix })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, ip.to_canonical()) {
            (IpAddr::V4(n), IpAddr::V4(i)) => {
                let mask = if self.prefix == 0 { 0 } else { u32::MAX << (32 - self.prefix) };
                u32::from(n) & mask == u32::from(i) & mask
            }
            (IpAddr::V6(n), IpAddr::V6(i)) => {
                let mask = if self.prefix == 0 { 0 } else { u128::MAX << (128 - self.prefix) };
                u128::from(n) & mask == u128::from(i) & mask
            }
            _ => false,
        }
    }
}

/// Welcher Header die Client-IP trägt (nur von vertrauten Proxys ausgewertet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    /// `X-Forwarded-For`, von rechts gelesen (Standard; Nginx Proxy Manager, Caddy, Traefik, Cloudflare)
    ForwardedFor,
    /// genau ein Wert, z. B. `X-Real-IP` (Nginx: `proxy_set_header X-Real-IP $remote_addr`) oder `CF-Connecting-IP`
    Single(&'static str),
}

impl Header {
    fn name(&self) -> &'static str {
        match self {
            Header::ForwardedFor => "x-forwarded-for",
            Header::Single(n) => n,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub trusted: Vec<Net>,
    pub header: Header,
    /// Eingabe für die Startmeldung
    pub spec: String,
}

impl Default for Config {
    fn default() -> Self {
        Config { trusted: Vec::new(), header: Header::ForwardedFor, spec: String::new() }
    }
}

impl Config {
    /// `trusted`: Liste, getrennt durch Komma oder Leerzeichen; `header`: `x-forwarded-for` (leer = Standard),
    /// `x-real-ip` oder `cf-connecting-ip`.
    pub fn parse(trusted: &str, header: &str) -> Result<Config, String> {
        let mut nets = Vec::new();
        for item in trusted.split([',', ' ', '\t', '\n']).map(str::trim).filter(|s| !s.is_empty()) {
            match item.to_ascii_lowercase().as_str() {
                "none" => {}
                "private" => nets.extend(PRIVATE.iter().filter_map(|s| Net::parse(s))),
                "cloudflare" => nets.extend(CLOUDFLARE.iter().filter_map(|s| Net::parse(s))),
                _ => nets.push(Net::parse(item).ok_or_else(|| format!("TANDEM_TRUSTED_PROXIES: „{item}“ ist keine IP-Adresse oder kein CIDR-Bereich"))?),
            }
        }
        let header = match header.trim().to_ascii_lowercase().as_str() {
            "" | "x-forwarded-for" => Header::ForwardedFor,
            "x-real-ip" => Header::Single("x-real-ip"),
            "cf-connecting-ip" => Header::Single("cf-connecting-ip"),
            h => return Err(format!("TANDEM_CLIENT_IP_HEADER: „{h}“ – erlaubt sind x-forwarded-for, x-real-ip, cf-connecting-ip")),
        };
        Ok(Config { trusted: nets, header, spec: trusted.trim().to_string() })
    }

    pub fn from_env() -> Result<Config, String> {
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        Config::parse(&var("TANDEM_TRUSTED_PROXIES"), &var("TANDEM_CLIENT_IP_HEADER"))
    }

    pub fn trusts(&self, ip: IpAddr) -> bool {
        self.trusted.iter().any(|n| n.contains(ip))
    }

    pub fn describe(&self) -> String {
        if self.trusted.is_empty() {
            "keine Proxys vertraut (TANDEM_TRUSTED_PROXIES leer) – es zählt die Adresse der Verbindung".into()
        } else {
            format!("vertraute Proxys: {} → Client-IP aus {}", self.spec, self.header.name())
        }
    }
}

static CONFIG: OnceLock<Config> = OnceLock::new();

/// Beim Start aufrufen: falsche Angaben brechen den Start ab (statt still alle Header zu ignorieren).
pub fn init() -> Result<&'static Config, String> {
    if let Some(c) = CONFIG.get() {
        return Ok(c);
    }
    let c = Config::from_env()?;
    Ok(CONFIG.get_or_init(|| c))
}

/// Aktuelle Konfiguration (ohne vorheriges `init`, z. B. in Tests: aus der Umgebung, Fehler → nichts vertraut).
pub fn config() -> &'static Config {
    CONFIG.get_or_init(|| Config::from_env().unwrap_or_else(|e| {
        tracing::error!("{e} – vertraue keinem Proxy");
        Config::default()
    }))
}

/// Eine Adresse aus einem Header: `1.2.3.4`, `1.2.3.4:5678`, `[2001:db8::1]:443` oder `2001:db8::1`.
fn parse_hop(s: &str) -> Option<IpAddr> {
    let s = s.trim();
    if s.is_empty() || s.len() > 64 {
        return None;
    }
    s.parse::<IpAddr>().ok().or_else(|| s.parse::<SocketAddr>().ok().map(|a| a.ip())).map(|ip| ip.to_canonical())
}

/// Client-IP bestimmen. `peer`: Gegenstelle der TCP-Verbindung (`None` nur ohne ConnectInfo, z. B. in Tests).
pub fn resolve(cfg: &Config, peer: Option<IpAddr>, h: &HeaderMap) -> Option<IpAddr> {
    let peer = peer?.to_canonical();
    if !cfg.trusts(peer) {
        return Some(peer);
    }
    match cfg.header {
        Header::ForwardedFor => {
            // Mehrere Header-Zeilen gelten als eine Liste in ihrer Reihenfolge.
            let values: Vec<String> = h.get_all("x-forwarded-for").iter().map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).collect();
            let mut current = peer;
            for hop in values.iter().flat_map(|v| v.split(',')).rev().take(64) {
                match parse_hop(hop) {
                    Some(ip) if cfg.trusts(ip) => current = ip,
                    Some(ip) => return Some(ip),
                    // Unlesbarer Eintrag: nicht weiter nach links lesen, der letzte vertraute Hop gilt.
                    None => return Some(current),
                }
            }
            Some(current)
        }
        Header::Single(name) => {
            let mut values = h.get_all(name).iter();
            match (values.next(), values.next()) {
                (Some(v), None) => Some(v.to_str().ok().and_then(parse_hop).unwrap_or(peer)),
                _ => Some(peer),
            }
        }
    }
}

static WARNED_UNCONFIGURED: AtomicBool = AtomicBool::new(false);
static WARNED_UNTRUSTED: AtomicBool = AtomicBool::new(false);

/// Einmalige Warnung, wenn Proxy-Header ankommen, aber nicht ausgewertet werden.
pub fn warn_ignored_headers(cfg: &Config, peer: Option<IpAddr>, h: &HeaderMap) {
    let Some(name) = PROXY_HEADERS.iter().find(|k| h.contains_key(**k)) else { return };
    let peer = peer.map(|p| p.to_canonical().to_string()).unwrap_or_else(|| "?".into());
    if cfg.trusted.is_empty() {
        if !WARNED_UNCONFIGURED.swap(true, Relaxed) {
            tracing::warn!(
                "Anfrage mit Proxy-Header {name} von {peer}, aber TANDEM_TRUSTED_PROXIES ist nicht gesetzt: Der Header wird ignoriert, \
                 alle Anfragen über diesen Proxy zählen unter {peer} (gemeinsame Fehlversuchs-Bremse, Audit-IP). \
                 Hinter einem Proxy z. B. TANDEM_TRUSTED_PROXIES=private setzen (siehe docs/INSTALL.md)."
            );
        }
    } else if !peer.parse::<IpAddr>().is_ok_and(|p| cfg.trusts(p)) && !WARNED_UNTRUSTED.swap(true, Relaxed) {
        tracing::warn!("Anfrage mit Proxy-Header {name} von nicht vertrauter Adresse {peer} – Header ignoriert (weitere Fälle werden nicht gemeldet)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }
    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(*k, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn cidr() {
        let n = Net::parse("172.16.0.0/12").unwrap();
        assert!(n.contains(ip("172.20.1.2")) && n.contains(ip("::ffff:172.31.255.255")));
        assert!(!n.contains(ip("172.32.0.1")) && !n.contains(ip("::1")));
        assert!(Net::parse("2a06:98c0::/29").unwrap().contains(ip("2a06:98c7::1")));
        assert!(Net::parse("10.0.0.1").unwrap().contains(ip("10.0.0.1")) && !Net::parse("10.0.0.1").unwrap().contains(ip("10.0.0.2")));
        assert!(Net::parse("0.0.0.0/0").unwrap().contains(ip("8.8.8.8")));
        assert!(Net::parse("10.0.0.0/33").is_none() && Net::parse("nginx").is_none());
    }

    #[test]
    fn config_parsen() {
        assert!(Config::parse("", "").unwrap().trusted.is_empty());
        assert!(Config::parse("none", "").unwrap().trusted.is_empty());
        let c = Config::parse("private, cloudflare 203.0.113.9", "X-Real-IP").unwrap();
        assert!(c.trusts(ip("172.18.0.5")) && c.trusts(ip("162.158.1.1")) && c.trusts(ip("203.0.113.9")) && !c.trusts(ip("8.8.8.8")));
        assert_eq!(c.header, Header::Single("x-real-ip"));
        assert!(Config::parse("cloudflair", "").is_err());
        assert!(Config::parse("", "forwarded").is_err());
    }

    #[test]
    fn ohne_konfiguration_zaehlt_die_verbindung() {
        let c = Config::default();
        let h = headers(&[("cf-connecting-ip", "203.0.113.77"), ("x-real-ip", "203.0.113.78"), ("x-forwarded-for", "203.0.113.79")]);
        assert_eq!(resolve(&c, Some(ip("198.51.100.4")), &h), Some(ip("198.51.100.4")));
        assert_eq!(resolve(&c, Some(ip("::ffff:127.0.0.1")), &h), Some(ip("127.0.0.1")));
        assert_eq!(resolve(&c, None, &h), None);
    }

    #[test]
    fn nicht_vertraute_gegenstelle_kann_nichts_faelschen() {
        let c = Config::parse("10.0.0.0/8", "cf-connecting-ip").unwrap();
        let h = headers(&[("cf-connecting-ip", "203.0.113.77")]);
        assert_eq!(resolve(&c, Some(ip("198.51.100.4")), &h), Some(ip("198.51.100.4")));
        assert_eq!(resolve(&c, Some(ip("10.1.2.3")), &h), Some(ip("203.0.113.77")));
        // ungültig oder doppelt → Proxy-Adresse
        assert_eq!(resolve(&c, Some(ip("10.1.2.3")), &headers(&[("cf-connecting-ip", "x".repeat(8000).as_str())])), Some(ip("10.1.2.3")));
        assert_eq!(resolve(&c, Some(ip("10.1.2.3")), &headers(&[("cf-connecting-ip", "1.1.1.1"), ("cf-connecting-ip", "2.2.2.2")])), Some(ip("10.1.2.3")));
        // anderer Header als konfiguriert zählt nicht
        assert_eq!(resolve(&c, Some(ip("10.1.2.3")), &headers(&[("x-forwarded-for", "203.0.113.5")])), Some(ip("10.1.2.3")));
    }

    #[test]
    fn forwarded_for_von_rechts() {
        let c = Config::parse("private,cloudflare", "").unwrap();
        let npm = Some(ip("172.18.0.2"));
        // Client → Cloudflare → NPM → Tandem: „Client, Cloudflare-Edge“
        let h = headers(&[("x-forwarded-for", "203.0.113.7, 162.158.10.20")]);
        assert_eq!(resolve(&c, npm, &h), Some(ip("203.0.113.7")));
        // Der Client fälscht links etwas dazu – zählt nicht
        let h = headers(&[("x-forwarded-for", "1.2.3.4, 203.0.113.7, 162.158.10.20")]);
        assert_eq!(resolve(&c, npm, &h), Some(ip("203.0.113.7")));
        // Cloudflare umgangen, direkt an NPM: rechts steht die echte Adresse des Angreifers
        let h = headers(&[("x-forwarded-for", "1.2.3.4, 198.51.100.66"), ("cf-connecting-ip", "1.2.3.4")]);
        assert_eq!(resolve(&c, npm, &h), Some(ip("198.51.100.66")));
        // Mehrere Header-Zeilen, Ports, IPv6
        let h = headers(&[("x-forwarded-for", "9.9.9.9"), ("x-forwarded-for", "[2001:db8::5]:443, 10.0.0.1:80")]);
        assert_eq!(resolve(&c, npm, &h), Some(ip("2001:db8::5")));
        // Unlesbar → letzter vertrauter Hop
        let h = headers(&[("x-forwarded-for", "203.0.113.7, unsinn, 10.0.0.9")]);
        assert_eq!(resolve(&c, npm, &h), Some(ip("10.0.0.9")));
        // Kein Header → Proxy selbst
        assert_eq!(resolve(&c, npm, &HeaderMap::new()), npm);
    }
}
