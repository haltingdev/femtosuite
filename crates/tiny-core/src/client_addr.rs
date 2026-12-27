//! The address of a client, as limits per client count it (ADR 59).

/// The address a request came from, as the key of a
/// limit per client (ADR 59). The peer address comes from the server
/// ([`crate::serve::serve`] puts it on every request). Never fails: a
/// request without a known address is counted as `unknown`, together
/// with every other such request.
pub struct ClientAddr(pub String);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for ClientAddr {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<axum::extract::ConnectInfo<std::net::SocketAddr>>().map(|c| c.0.ip());
        let forwarded = parts.headers.get("x-forwarded-for").and_then(|v| v.to_str().ok());
        Ok(ClientAddr(client_key(peer, forwarded)))
    }
}

/// The client address of a request with socket peer `peer` and the
/// `X-Forwarded-For` header `forwarded`.
///
/// A proxy in front of the app connects from the same machine or
/// the stack's private network and appends the address it saw to
/// `X-Forwarded-For`; only then is the header believed, and only its
/// last entry, the one that proxy wrote. A client connecting directly
/// from a public address is counted by that address whatever headers
/// it sends. IPv6 addresses are counted by their /64, the size of
/// network one customer usually gets.
pub fn client_key(peer: Option<std::net::IpAddr>, forwarded: Option<&str>) -> String {
    use std::net::IpAddr;
    fn canonical(ip: IpAddr) -> IpAddr {
        match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
            v4 => v4,
        }
    }
    fn is_proxy(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
            // Loopback and unique local addresses (fc00::/7).
            IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
        }
    }
    let Some(peer) = peer.map(canonical) else {
        return "unknown".to_string();
    };
    let forwarded = forwarded.and_then(|v| v.rsplit(',').next()).and_then(|v| v.trim().parse::<IpAddr>().ok()).map(canonical);
    let ip = match forwarded {
        Some(client) if is_proxy(peer) => client,
        _ => peer,
    };
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::client_key;

    fn key(peer: &str, forwarded: Option<&str>) -> String {
        client_key(Some(peer.parse().unwrap()), forwarded)
    }

    #[test]
    fn a_direct_client_is_its_own_address_whatever_it_claims() {
        assert_eq!(key("203.0.113.7", None), "203.0.113.7");
        assert_eq!(key("203.0.113.7", Some("198.51.100.1")), "203.0.113.7");
    }

    #[test]
    fn a_proxy_is_believed_for_the_entry_it_wrote() {
        assert_eq!(key("127.0.0.1", Some("198.51.100.1")), "198.51.100.1");
        assert_eq!(key("172.18.0.4", Some("10.9.9.9, 198.51.100.1")), "198.51.100.1");
        assert_eq!(key("::1", Some("spoofed, 198.51.100.1")), "198.51.100.1");
        // Nothing usable from the proxy: the proxy itself.
        assert_eq!(key("127.0.0.1", Some("198.51.100.1, nonsense")), "127.0.0.1");
        assert_eq!(key("127.0.0.1", None), "127.0.0.1");
    }

    #[test]
    fn ipv6_counts_by_network() {
        assert_eq!(key("2001:db8:1:2:aaaa::1", None), key("2001:db8:1:2:bbbb::2", None));
        assert_ne!(key("2001:db8:1:2::1", None), key("2001:db8:1:3::1", None));
        assert_eq!(key("::ffff:203.0.113.7", None), "203.0.113.7");
    }

    #[test]
    fn no_peer_is_one_shared_key() {
        assert_eq!(client_key(None, Some("198.51.100.1")), "unknown");
    }
}
