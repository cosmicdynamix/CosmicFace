//! Network context: LAN classification, trusted proxy (XFF) resolution and HTTPS detection.
//!
//! The server may be exposed both on the LAN and on the internet (behind
//! Coolify/Traefik), so the "real client IP" can only be resolved from
//! `X-Forwarded-For` when the TCP peer address is within a trusted proxy range.
//! Safe default: if `COSMICFACE_TRUSTED_PROXIES` is empty nobody is trusted,
//! XFF is ignored and the TCP peer address is used.
//!
//! If ConnectInfo (TCP peer address) is missing from the request extensions,
//! the client is **not considered LAN**: in `lan` mode a token is required, and
//! first-time setup is locked (fail-closed behaviour).

use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;

/// Returns the inner IPv4 address if `ip` is IPv4-mapped IPv6 (`::ffff:a.b.c.d`).
fn unwrap_mapped(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    }
}

/// Is the IP a local network (LAN) address?
///
/// Accepted: RFC1918 (10/8, 172.16/12, 192.168/16), loopback (127/8, ::1),
/// link-local (169.254/16, fe80::/10), IPv6 ULA (fc00::/7), and their
/// IPv4-mapped IPv6 forms.
pub fn is_lan(ip: IpAddr) -> bool {
    match unwrap_mapped(ip) {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || o[0] == 10
                || (o[0] == 172 && (16..=31).contains(&o[1]))
                || (o[0] == 192 && o[1] == 168)
                || (o[0] == 169 && o[1] == 254)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.is_unicast_link_local() || (v6.segments()[0] & 0xfe00) == 0xfc00
        }
    }
}

/// A CIDR block (`a.b.c.d/nn` or `::/nn`); a bare IP is accepted as `/32`|`/128`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpCidr {
    addr: IpAddr,
    prefix: u8,
}

impl IpCidr {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let (addr_s, pfx_s) = match s.split_once('/') {
            Some((a, p)) => (a, p),
            // Bare IP: accepted as /32 (v4) or /128 (v6).
            None => (s, ""),
        };
        let addr: IpAddr = addr_s.trim().parse().ok()?;
        let prefix: u8 = if pfx_s.trim().is_empty() {
            if addr.is_ipv4() {
                32
            } else {
                128
            }
        } else {
            pfx_s.trim().parse().ok()?
        };
        let max = if addr.is_ipv4() { 32 } else { 128 };
        if prefix > max {
            return None;
        }
        Some(Self { addr, prefix })
    }

    /// Is `ip` inside this block? (IPv4-mapped IPv6 matches an IPv4 network.)
    pub fn contains(&self, ip: IpAddr) -> bool {
        let (net, ip) = (unwrap_mapped(self.addr), unwrap_mapped(ip));
        if net.is_ipv4() != ip.is_ipv4() {
            return false;
        }
        match (net, ip) {
            (IpAddr::V4(a), IpAddr::V4(b)) => {
                if self.prefix == 0 {
                    return true;
                }
                let m = !0u32 << (32 - self.prefix);
                u32::from(a) & m == u32::from(b) & m
            }
            (IpAddr::V6(a), IpAddr::V6(b)) => {
                if self.prefix == 0 {
                    return true;
                }
                let m = !0u128 << (128 - self.prefix);
                u128::from(a) & m == u128::from(b) & m
            }
            _ => false,
        }
    }
}

/// Trusted reverse proxy CIDR list (`COSMICFACE_TRUSTED_PROXIES`, comma-separated).
#[derive(Debug, Clone, Default)]
pub struct TrustedProxies {
    cidrs: Vec<IpCidr>,
}

impl TrustedProxies {
    /// Parses a comma-separated CIDR list; invalid entries are logged and skipped.
    pub fn parse_list(s: &str) -> Self {
        let mut cidrs = Vec::new();
        for part in s.split(',') {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            match IpCidr::parse(p) {
                Some(c) => cidrs.push(c),
                None => tracing::warn!("COSMICFACE_TRUSTED_PROXIES: invalid CIDR ignored: {p:?}"),
            }
        }
        Self { cidrs }
    }

    pub fn is_empty(&self) -> bool {
        self.cidrs.is_empty()
    }

    /// Is `ip` within a trusted proxy range?
    pub fn contains(&self, ip: IpAddr) -> bool {
        self.cidrs.iter().any(|c| c.contains(ip))
    }
}

/// Trusted proxy list, read once per process (`COSMICFACE_TRUSTED_PROXIES`).
pub fn trusted_proxies() -> &'static TrustedProxies {
    static T: OnceLock<TrustedProxies> = OnceLock::new();
    T.get_or_init(|| {
        let raw = std::env::var("COSMICFACE_TRUSTED_PROXIES").unwrap_or_default();
        TrustedProxies::parse_list(&raw)
    })
}

/// The real client IP.
///
/// - No peer address (no ConnectInfo) → `None`: the client is not considered LAN
///   (fail-closed behaviour).
/// - Peer address NOT in a trusted proxy → XFF is ignored and the TCP peer
///   address is returned (a forged `X-Forwarded-For` header has no effect on
///   this path).
/// - Peer address in a trusted proxy → XFF is scanned right to left; the first
///   valid address that is not itself a trusted proxy is the client. If none is
///   found, the peer address is returned.
pub fn client_ip(peer: Option<SocketAddr>, headers: &http::HeaderMap) -> Option<IpAddr> {
    client_ip_with(peer, headers, trusted_proxies())
}

/// [`client_ip`] with the list passed in from outside (for tests).
pub fn client_ip_with(
    peer: Option<SocketAddr>,
    headers: &http::HeaderMap,
    trusted: &TrustedProxies,
) -> Option<IpAddr> {
    let peer = peer?;
    if !trusted.contains(peer.ip()) {
        return Some(peer.ip());
    }
    if let Some(v) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        for part in v.split(',').rev() {
            let s = part.trim().trim_matches(|c| c == '[' || c == ']');
            if let Ok(ip) = s.parse::<IpAddr>() {
                if !trusted.contains(ip) {
                    return Some(ip);
                }
            }
        }
    }
    Some(peer.ip())
}

/// Did the request arrive over HTTPS? Only a trusted proxy's
/// `X-Forwarded-Proto: https` header is trusted; on direct (proxy-less)
/// connections HTTP is assumed.
pub fn request_is_https(headers: &http::HeaderMap, peer: Option<SocketAddr>) -> bool {
    request_is_https_with(headers, peer, trusted_proxies())
}

/// [`request_is_https`] with the list passed in from outside (for tests).
pub fn request_is_https_with(
    headers: &http::HeaderMap,
    peer: Option<SocketAddr>,
    trusted: &TrustedProxies,
) -> bool {
    let Some(peer) = peer else { return false };
    if !trusted.contains(peer.ip()) {
        return false;
    }
    let Some(v) = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()) else {
        return false;
    };
    v.split(',')
        .next()
        .map(str::trim)
        .is_some_and(|p| p.eq_ignore_ascii_case("https"))
}

/// `COSMICFACE_PUBLIC_URL` (e.g. `https://cf.example.com`); `None` if unset.
pub fn public_url() -> Option<&'static str> {
    static U: OnceLock<Option<String>> = OnceLock::new();
    U.get_or_init(|| {
        std::env::var("COSMICFACE_PUBLIC_URL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
    .as_deref()
}

/// The origin of the public URL (`scheme://host[:port]`, path/query stripped,
/// no trailing `/`). Accepted in the CSRF (`same_origin`) check in addition to
/// the Host header.
pub fn public_origin() -> Option<String> {
    let u = public_url()?;
    let (scheme, rest) = u.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty() {
        return None;
    }
    Some(format!("{}://{}", scheme.to_ascii_lowercase(), host.to_ascii_lowercase()))
}

/// Should the session cookie carry `Secure`?
///
/// When the request arrived over HTTPS (trusted proxy + `X-Forwarded-Proto: https`)
/// OR the public URL starts with `https://`. If there is no public URL or it is
/// http, cookies work as before for plain-http LAN usage.
pub fn cookie_secure(headers: &http::HeaderMap, peer: Option<SocketAddr>) -> bool {
    request_is_https(headers, peer)
        || public_url().is_some_and(|u| u.to_ascii_lowercase().starts_with("https://"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(s: &str) -> IpAddr {
        s.parse().unwrap()
    }
    fn v6(s: &str) -> IpAddr {
        s.parse().unwrap()
    }
    fn peer(ip: &str) -> Option<SocketAddr> {
        Some(format!("{ip}:54321").parse().unwrap())
    }
    fn headers_with_xff(xff: &str) -> http::HeaderMap {
        let mut h = http::HeaderMap::new();
        h.insert("x-forwarded-for", xff.parse().unwrap());
        h
    }

    #[test]
    fn lan_rfc1918_and_special() {
        for ip in [
            "10.0.0.1", "10.255.255.255", "172.16.0.1", "172.31.255.255", "192.168.1.5",
            "127.0.0.1", "169.254.10.10",
        ] {
            assert!(is_lan(v4(ip)), "{ip} should be LAN");
        }
        for ip in ["172.15.0.1", "172.32.0.1", "11.0.0.1", "192.169.1.1", "8.8.8.8", "1.1.1.1"] {
            assert!(!is_lan(v4(ip)), "{ip} should not be LAN");
        }
    }

    #[test]
    fn lan_ipv6() {
        // fe80::/10 → fe80..febf: fe90 is link-local too.
        for ip in ["::1", "fe80::1", "fe90::1", "febf::1", "fd12:3456::1", "fc00::abc"] {
            assert!(is_lan(v6(ip)), "{ip} should be LAN");
        }
        for ip in ["2606:4700::1111", "2001:4860:4860::8888", "fec0::1", "ff02::1"] {
            assert!(!is_lan(v6(ip)), "{ip} should not be LAN");
        }
    }

    #[test]
    fn lan_ipv4_mapped_ipv6() {
        assert!(is_lan(v6("::ffff:192.168.1.5")));
        assert!(is_lan(v6("::ffff:10.0.0.1")));
        assert!(is_lan(v6("::ffff:127.0.0.1")));
        assert!(!is_lan(v6("::ffff:8.8.8.8")));
        assert!(!is_lan(v6("::ffff:172.32.0.1")));
    }

    #[test]
    fn cidr_parse_and_contains() {
        let c = IpCidr::parse("10.0.0.0/8").unwrap();
        assert!(c.contains(v4("10.1.2.3")));
        assert!(c.contains(v6("::ffff:10.9.9.9"))); // mapped matches
        assert!(!c.contains(v4("11.0.0.1")));

        let c = IpCidr::parse("192.168.50.0/24").unwrap();
        assert!(c.contains(v4("192.168.50.42")));
        assert!(!c.contains(v4("192.168.51.42")));

        let c = IpCidr::parse("fc00::/7").unwrap();
        assert!(c.contains(v6("fd12:3456::1")));
        assert!(!c.contains(v6("fe80::1")));

        let c = IpCidr::parse("127.0.0.1").unwrap(); // bare IP → /32
        assert!(c.contains(v4("127.0.0.1")));
        assert!(!c.contains(v4("127.0.0.2")));

        assert!(IpCidr::parse("10.0.0.0/33").is_none());
        assert!(IpCidr::parse("abc").is_none());
        assert!(IpCidr::parse("10.0.0.0/x").is_none());
        assert!(IpCidr::parse("0.0.0.0/0").unwrap().contains(v4("8.8.8.8")));
    }

    #[test]
    fn trusted_list_parse() {
        let t = TrustedProxies::parse_list("127.0.0.1/32, 172.18.0.0/16 , invalid");
        assert!(t.contains(v4("127.0.0.1")));
        assert!(t.contains(v4("172.18.5.5")));
        assert!(!t.contains(v4("8.8.8.8")));
        assert!(TrustedProxies::parse_list("").is_empty());
    }

    #[test]
    fn xff_ignored_without_trusted_peer() {
        let trusted = TrustedProxies::parse_list("127.0.0.1/32");
        // Peer is not a trusted proxy → XFF is ignored, the IP cannot be forged.
        let h = headers_with_xff("1.2.3.4");
        assert_eq!(
            client_ip_with(peer("203.0.113.9"), &h, &trusted),
            Some(v4("203.0.113.9"))
        );
        // Same when the trusted list is empty (the default).
        let empty = TrustedProxies::default();
        assert_eq!(client_ip_with(peer("10.0.0.5"), &h, &empty), Some(v4("10.0.0.5")));
    }

    #[test]
    fn xff_resolved_behind_trusted_proxy() {
        let trusted = TrustedProxies::parse_list("127.0.0.1/32");
        // Right to left: the first untrusted address is the client.
        let h = headers_with_xff("198.51.100.7, 10.0.0.1");
        assert_eq!(client_ip_with(peer("127.0.0.1"), &h, &trusted), Some(v4("10.0.0.1")));
        // If the end of the chain is a trusted proxy, the one before it is taken.
        let h = headers_with_xff("203.0.113.5, 127.0.0.1");
        assert_eq!(client_ip_with(peer("127.0.0.1"), &h, &trusted), Some(v4("203.0.113.5")));
        // No XFF / malformed XFF → the peer address's IP.
        let empty_h = http::HeaderMap::new();
        assert_eq!(client_ip_with(peer("127.0.0.1"), &empty_h, &trusted), Some(v4("127.0.0.1")));
        let bad = headers_with_xff("not-an-ip, ???");
        assert_eq!(client_ip_with(peer("127.0.0.1"), &bad, &trusted), Some(v4("127.0.0.1")));
    }

    #[test]
    fn no_peer_means_unknown_ip() {
        // No ConnectInfo → IP cannot be resolved → lan mode requires a token
        // (fail-closed behaviour).
        let trusted = TrustedProxies::parse_list("127.0.0.1/32");
        let h = headers_with_xff("192.168.1.5");
        assert_eq!(client_ip_with(None, &h, &trusted), None);
    }

    #[test]
    fn https_only_behind_trusted_proxy() {
        let trusted = TrustedProxies::parse_list("172.18.0.0/16");
        let mut h = http::HeaderMap::new();
        h.insert("x-forwarded-proto", "https".parse().unwrap());
        assert!(request_is_https_with(&h, peer("172.18.0.2"), &trusted));
        // Untrusted peer → XFP is ignored.
        assert!(!request_is_https_with(&h, peer("8.8.8.8"), &trusted));
        // No header / no peer → false.
        let empty = http::HeaderMap::new();
        assert!(!request_is_https_with(&empty, peer("172.18.0.2"), &trusted));
        assert!(!request_is_https_with(&empty, None, &trusted));
    }

    #[test]
    fn public_origin_shape() {
        // public_url is read from the environment (OnceLock); here the format
        // rule is verified.
        let u = "https://cf.example.com/";
        let (scheme, rest) = u.split_once("://").unwrap();
        let host = rest.split(['/', '?', '#']).next().unwrap();
        assert_eq!(format!("{scheme}://{host}"), "https://cf.example.com");
    }
}