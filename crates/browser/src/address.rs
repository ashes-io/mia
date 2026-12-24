//! Which addresses lead where.

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs as _};

/// The host of an address in a private network, or `None` if the address leads to the public
/// web or to this machine. Asks the name server, so it can take a while.
pub fn private_host(address: &str) -> Option<String> {
    let host = host(address)?;
    let found: Vec<IpAddr> = match host.trim_matches(['[', ']']).parse() {
        Ok(ip) => vec![ip],
        // A name that cannot be found leads nowhere.
        Err(_) => (host, 443)
            .to_socket_addrs()
            .into_iter()
            .flatten()
            .map(|found| found.ip())
            .collect(),
    };
    found.into_iter().any(is_private).then(|| host.to_owned())
}

/// Completes what the user typed as an address.
pub fn complete(typed: &str) -> String {
    let typed = typed.trim();
    if typed.contains("://") || typed.starts_with("about:") {
        return typed.to_owned();
    }
    let host = typed.split(['/', '?', '#']).next().unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let is_near = !name.contains('.') || name.parse::<Ipv4Addr>().is_ok();
    let scheme = if is_near { "http" } else { "https" };
    format!("{scheme}://{typed}")
}

/// The kinds of addresses that stay in the browser.
pub const INSIDE: [&str; 6] = ["about:", "blob:", "data:", "http:", "https:", "javascript:"];

pub fn is_web(address: &str) -> bool {
    let scheme = address.split_once("://").map(|(scheme, _)| scheme);
    scheme.is_some_and(|scheme| {
        ["http", "https"]
            .iter()
            .any(|web| scheme.eq_ignore_ascii_case(web))
    })
}

/// The host of an address in the form that the browser gives it.
pub fn host(address: &str) -> Option<&str> {
    let (_, rest) = address.split_once("://")?;
    let place = rest.split(['/', '?', '#']).next()?;
    let place = place.rsplit_once('@').map_or(place, |(_, place)| place);
    let host = match place.find(']') {
        Some(end) => &place[..=end],
        None => place.split(':').next()?,
    };
    (!host.is_empty()).then_some(host)
}

fn is_private(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            // The last are networks that providers and VPNs share out among their users.
            let is_shared = ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64;
            ip.is_private() || ip.is_link_local() || is_shared
        }
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_networks_are_told_from_the_web_and_from_this_machine() {
        for private in [
            "http://10.1.2.3/",
            "https://192.168.0.1:8443/admin?x=1",
            "http://user:secret@172.16.0.9/",
            "http://169.254.169.254/latest/meta-data",
            "http://100.100.1.1/",
            "http://[fd00::1]:3000/",
            "http://[fe80::1]/",
            "http://[::ffff:10.0.0.1]/",
        ] {
            assert!(private_host(private).is_some(), "{private}");
        }
        for free in [
            "http://127.0.0.1:3000/",
            "http://[::1]/",
            "http://localhost:8080/",
            "http://93.184.215.14/",
            "http://172.32.0.1/",
            "http://198.18.0.7/",
            "http://name.invalid/",
            "about:blank",
        ] {
            assert_eq!(private_host(free), None, "{free}");
        }
    }

    #[test]
    fn the_user_need_not_type_the_whole_address() {
        for (typed, meant) in [
            ("example.com", "https://example.com"),
            (" example.com/a?b ", "https://example.com/a?b"),
            ("localhost:3000", "http://localhost:3000"),
            ("127.0.0.1:3000/x", "http://127.0.0.1:3000/x"),
            ("http://example.com", "http://example.com"),
        ] {
            assert_eq!(complete(typed), meant);
        }
    }
}
