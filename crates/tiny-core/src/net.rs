//! Addresses a person may point the server at: a mailbox's IMAP/SMTP
//! host (tiny-crm), an order source's URL (tiny-orders).
//!
//! Whoever may configure such an address could otherwise make the
//! server connect to services inside its own network (the metadata
//! service of a cloud host, a database on the compose network, another
//! app's port on loopback). So addresses inside the server's own
//! network are refused unless the operator allows them
//! (`TINY_ALLOW_INTERNAL_HOSTS=1`, for a mail server or shop on the
//! same host or network, and for local development).
//!
//! The check is made twice: when the setting is saved
//! ([`check_at_save`], so the person gets a message) and when
//! connecting ([`resolve_checked`]). Only the second one protects: a
//! public name can resolve to `127.0.0.1`, and can change between
//! saving and use. A caller therefore connects to the addresses
//! `resolve_checked` returned and does not resolve the name again.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

/// Whether addresses inside the server's own network may be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InternalHosts {
    /// The default: loopback, private and link-local addresses are refused.
    #[default]
    Refuse,
    Allow,
}

impl InternalHosts {
    /// `TINY_ALLOW_INTERNAL_HOSTS`: `1` or `true` allows. (Other
    /// switches take only `1`; this one loosens nothing a person can
    /// reach without the right to configure a mailbox or source, and an
    /// operator who wrote `true` should not be left with refusals.)
    pub fn from_env() -> Self {
        match crate::config::get("TINY_ALLOW_INTERNAL_HOSTS").as_deref().map(str::trim) {
            Some("1") => Self::Allow,
            Some(v) if v.eq_ignore_ascii_case("true") => Self::Allow,
            _ => Self::Refuse,
        }
    }

    pub fn allowed(self) -> bool {
        self == Self::Allow
    }
}

/// Why an address was not used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    /// `host` is, or resolves to, `addr` inside the server's own network.
    Internal { host: String, addr: IpAddr },
    /// The name did not resolve (connect time only).
    Unresolved { host: String, reason: String },
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Internal { host, addr } => write!(
                f,
                "{host} is an address inside the server's own network ({addr}) and is not used; \
                 an operator can allow such addresses with TINY_ALLOW_INTERNAL_HOSTS=1"
            ),
            Self::Unresolved { host, reason } => write!(f, "{host} could not be resolved: {reason}"),
        }
    }
}

impl std::error::Error for HostError {}

/// Whether `ip` is inside the server's own network or otherwise no
/// address of a server on the internet: loopback, private (RFC 1918),
/// link-local, unique-local, carrier-grade NAT, unspecified, multicast,
/// reserved, and the IPv6 forms that carry such an IPv4 address.
pub fn is_internal(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_internal_v4(v4),
        IpAddr::V6(v6) => is_internal_v6(v6),
    }
}

fn is_internal_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        // 0.0.0.0/8: "this network"; 0.0.0.0 reaches the host itself.
        || a == 0
        // 100.64.0.0/10: carrier-grade NAT (also used by overlay networks).
        || (a == 100 && (b & 0xc0) == 64)
        // 192.0.0.0/24: protocol assignments; 198.18.0.0/15: benchmarking.
        || (a == 192 && b == 0 && ip.octets()[2] == 0)
        || (a == 198 && (b & 0xfe) == 18)
        // 240.0.0.0/4: reserved.
        || a >= 240
}

fn is_internal_v6(ip: Ipv6Addr) -> bool {
    let seg = ip.segments();
    if let Some(v4) = embedded_v4(ip) {
        return is_internal_v4(v4);
    }
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // fc00::/7 unique-local, fe80::/10 link-local, fec0::/10 site-local (deprecated).
        || (seg[0] & 0xfe00) == 0xfc00
        || (seg[0] & 0xffc0) == 0xfe80
        || (seg[0] & 0xffc0) == 0xfec0
}

/// The IPv4 address an IPv6 address stands for: IPv4-mapped
/// (`::ffff:a.b.c.d`), IPv4-compatible (`::a.b.c.d`, deprecated), NAT64
/// (`64:ff9b::/96`) and 6to4 (`2002::/16`).
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let seg = ip.segments();
    let low = || Ipv4Addr::new((seg[6] >> 8) as u8, seg[6] as u8, (seg[7] >> 8) as u8, seg[7] as u8);
    if let Some(v4) = ip.to_ipv4_mapped() {
        return Some(v4);
    }
    // `::` and `::1` are not IPv4-compatible addresses.
    if seg[..6] == [0; 6] && !ip.is_loopback() && !ip.is_unspecified() {
        return Some(low());
    }
    if seg[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return Some(low());
    }
    if seg[0] == 0x2002 {
        return Some(Ipv4Addr::new((seg[1] >> 8) as u8, seg[1] as u8, (seg[2] >> 8) as u8, seg[2] as u8));
    }
    None
}

/// `host` without the brackets of an IPv6 literal and a trailing dot.
fn bare(host: &str) -> &str {
    let host = host.trim();
    let host = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    host.strip_suffix('.').unwrap_or(host)
}

/// Names that mean this host whatever a resolver says (RFC 6761).
fn is_localhost_name(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "localhost" || host.ends_with(".localhost")
}

/// What can be said about `host` without asking a resolver: an IP
/// literal inside the server's own network, or a localhost name.
pub fn check_literal(host: &str, policy: InternalHosts) -> Result<(), HostError> {
    if policy.allowed() {
        return Ok(());
    }
    let name = bare(host);
    if let Ok(addr) = name.parse::<IpAddr>() {
        if is_internal(addr) {
            return Err(HostError::Internal { host: name.to_string(), addr });
        }
    } else if is_localhost_name(name) {
        return Err(HostError::Internal { host: name.to_string(), addr: IpAddr::V4(Ipv4Addr::LOCALHOST) });
    }
    Ok(())
}

/// How long the check at save time waits for a resolver.
const SAVE_LOOKUP_TIMEOUT: Duration = Duration::from_secs(3);

/// The check when a setting is saved, for a message to the person.
/// Refuses an internal IP literal, a localhost name, and a name that
/// resolves to an internal address right now. A name that doesn't
/// resolve (yet) is let through: this check is a courtesy, the one at
/// connect time ([`resolve_checked`]) is the rule.
pub async fn check_at_save(host: &str, policy: InternalHosts) -> Result<(), HostError> {
    check_literal(host, policy)?;
    let name = bare(host);
    if policy.allowed() || name.is_empty() || name.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    // The port plays no part in resolving; 0 only satisfies the signature.
    let Ok(Ok(found)) = tokio::time::timeout(SAVE_LOOKUP_TIMEOUT, tokio::net::lookup_host((name, 0))).await else {
        return Ok(());
    };
    match found.map(|a| a.ip()).find(|ip| is_internal(*ip)) {
        Some(addr) => Err(HostError::Internal { host: name.to_string(), addr }),
        None => Ok(()),
    }
}

/// Resolve `host` for a connection and check every address it has.
/// One internal address refuses the host: otherwise a name with a
/// public and an internal address would get through on a retry.
/// Connect to the addresses returned; resolving again would ask a
/// second time and could get another answer.
pub async fn resolve_checked(host: &str, port: u16, policy: InternalHosts) -> Result<Vec<SocketAddr>, HostError> {
    let name = bare(host);
    check_literal(name, policy)?;
    let addrs: Vec<SocketAddr> = match name.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::net::lookup_host((name, port))
            .await
            .map_err(|e| HostError::Unresolved { host: name.to_string(), reason: e.to_string() })?
            .collect(),
    };
    if addrs.is_empty() {
        return Err(HostError::Unresolved { host: name.to_string(), reason: "no address".to_string() });
    }
    if !policy.allowed() {
        if let Some(addr) = addrs.iter().map(SocketAddr::ip).find(|ip| is_internal(*ip)) {
            return Err(HostError::Internal { host: name.to_string(), addr });
        }
    }
    Ok(addrs)
}

/// A resolver for a `reqwest` client that fetches from one checked
/// host: it answers with the addresses [`resolve_checked`] returned
/// and refuses every other name, so nothing the client does (a
/// redirect, a next page) can make it look up a name on its own.
/// IP literals never reach a resolver; check them before the request.
pub struct PinnedResolver {
    host: String,
    addrs: Vec<SocketAddr>,
}

impl PinnedResolver {
    pub fn new(host: &str, addrs: Vec<SocketAddr>) -> Self {
        Self { host: bare(host).to_ascii_lowercase(), addrs }
    }
}

impl reqwest::dns::Resolve for PinnedResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let found = bare(name.as_str()).eq_ignore_ascii_case(&self.host).then(|| self.addrs.clone());
        let asked = name.as_str().to_string();
        Box::pin(async move {
            match found {
                Some(addrs) => Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs),
                None => Err(format!("{asked} is not the host this client was made for").into()),
            }
        })
    }
}

/// The host and port of an absolute http(s) URL, as the URL parser
/// reads them: `http://2130706433/` and `http://127.1/` are
/// `127.0.0.1`. IPv6 literals come without brackets.
pub fn url_host_port(url: &str) -> Option<(String, u16)> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let host = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    Some((host.to_string(), parsed.port_or_known_default()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn addresses_inside_the_own_network_are_internal() {
        for internal in [
            "127.0.0.1",
            "127.255.255.254",
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.127.255.255",
            "0.0.0.0",
            "0.1.2.3",
            "224.0.0.1",
            "255.255.255.255",
            "240.0.0.1",
            "198.18.0.1",
            "192.0.0.8",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "fc00::1",
            "fec0::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.5",
            "::ffff:169.254.169.254",
            "::127.0.0.1",
            "64:ff9b::10.0.0.5",
            "2002:7f00:1::1",
            "2002:c0a8:101::1",
        ] {
            assert!(is_internal(ip(internal)), "{internal}");
        }
    }

    #[test]
    fn addresses_on_the_internet_are_not() {
        for public in [
            "8.8.8.8",
            "1.1.1.1",
            "100.63.255.255",
            "100.128.0.1",
            "172.15.255.255",
            "172.32.0.1",
            "169.253.0.1",
            "192.0.1.1",
            "198.20.0.1",
            "203.0.113.7",
            "2001:4860:4860::8888",
            "2606:4700:4700::1111",
            "::ffff:8.8.8.8",
            "64:ff9b::8.8.8.8",
            "2002:808:808::1",
        ] {
            assert!(!is_internal(ip(public)), "{public}");
        }
    }

    #[test]
    fn literals_and_localhost_names_are_refused_without_a_resolver() {
        for host in
            ["127.0.0.1", "10.0.0.5", "[::1]", "::1", "169.254.169.254", "localhost", "LocalHost.", "shop.localhost", " 192.168.0.9 "]
        {
            assert!(matches!(check_literal(host, InternalHosts::Refuse), Err(HostError::Internal { .. })), "{host}");
            assert_eq!(check_literal(host, InternalHosts::Allow), Ok(()), "{host}");
        }
        for host in ["8.8.8.8", "shop.example.com", "localhost.example.com", "mailpit", ""] {
            assert_eq!(check_literal(host, InternalHosts::Refuse), Ok(()), "{host}");
        }
    }

    #[tokio::test]
    async fn a_name_that_resolves_to_loopback_is_refused() {
        // `localhost` by name; a literal without a lookup.
        for host in ["localhost", "127.0.0.1", "[::1]", "10.0.0.5", "169.254.169.254"] {
            let err = resolve_checked(host, 80, InternalHosts::Refuse).await.unwrap_err();
            assert!(matches!(err, HostError::Internal { .. }), "{host}: {err}");
            assert!(err.to_string().contains("inside the server's own network"), "{err}");
            assert!(check_at_save(host, InternalHosts::Refuse).await.is_err(), "{host}");
            assert_eq!(check_at_save(host, InternalHosts::Allow).await, Ok(()), "{host}");
        }
        let addrs = resolve_checked("127.0.0.1", 8080, InternalHosts::Allow).await.unwrap();
        assert_eq!(addrs, vec!["127.0.0.1:8080".parse().unwrap()]);
        let addrs = resolve_checked("[::1]", 993, InternalHosts::Allow).await.unwrap();
        assert_eq!(addrs, vec!["[::1]:993".parse().unwrap()]);
        assert!(!resolve_checked("localhost", 80, InternalHosts::Allow).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_public_literal_passes_and_keeps_its_port() {
        assert_eq!(resolve_checked("203.0.113.7", 443, InternalHosts::Refuse).await.unwrap(), vec!["203.0.113.7:443".parse().unwrap()]);
        assert_eq!(check_at_save("203.0.113.7", InternalHosts::Refuse).await, Ok(()));
    }

    /// The client connects where the pinned addresses say, without
    /// asking a resolver for the name, and looks up no other name.
    #[tokio::test]
    async fn a_pinned_client_goes_to_the_checked_addresses_only() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let app = axum::Router::new().route("/", axum::routing::get(|| async { "pinned" }));
            let _ = axum::serve(listener, app).await;
        });
        // `.invalid` never resolves (RFC 6761).
        let client = reqwest::Client::builder()
            .dns_resolver(std::sync::Arc::new(PinnedResolver::new("Shop.Invalid.", vec![addr])))
            .no_proxy()
            .build()
            .unwrap();
        let body = client.get(format!("http://shop.invalid:{}/", addr.port())).send().await.unwrap().text().await.unwrap();
        assert_eq!(body, "pinned");
        assert!(client.get(format!("http://localhost:{}/", addr.port())).send().await.is_err(), "another name is not looked up");
    }

    #[test]
    fn url_hosts_are_read_as_the_client_reads_them() {
        assert_eq!(url_host_port("https://shop.example.com/v2"), Some(("shop.example.com".to_string(), 443)));
        assert_eq!(url_host_port("http://127.0.0.1:9911"), Some(("127.0.0.1".to_string(), 9911)));
        assert_eq!(url_host_port("http://[::1]:8080/x"), Some(("::1".to_string(), 8080)));
        // Other spellings of 127.0.0.1.
        for url in ["http://2130706433/", "http://127.1/", "http://0x7f.0.0.1/", "http://0177.0.0.1/"] {
            assert_eq!(url_host_port(url), Some(("127.0.0.1".to_string(), 80)), "{url}");
        }
        assert_eq!(url_host_port("ftp://example.com/"), None);
        assert_eq!(url_host_port("not-a-url"), None);
    }

    #[test]
    fn only_1_or_true_allows() {
        for (value, allowed) in [("1", true), ("true", true), ("TRUE", true), ("yes", false), ("0", false), ("", false)] {
            std::env::set_var("TINY_ALLOW_INTERNAL_HOSTS", value);
            assert_eq!(InternalHosts::from_env().allowed(), allowed, "{value:?}");
        }
        std::env::remove_var("TINY_ALLOW_INTERNAL_HOSTS");
        assert_eq!(InternalHosts::from_env(), InternalHosts::Refuse);
    }
}
