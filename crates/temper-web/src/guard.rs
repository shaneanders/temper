//! Keeps other websites out. There's no login, so any page open in the
//! person's browser could otherwise reach Temper through it.

use std::net::IpAddr;

use axum::http::{HeaderMap, HeaderName, Method, header};

/// Refuses a request, with the reason, if it uses a name that isn't Temper's
/// or would let another website change something.
pub fn check(method: &Method, headers: &HeaderMap, hosts: &[String]) -> Result<(), String> {
    let text = |name: HeaderName| headers.get(name).map(|v| v.to_str().unwrap_or("?"));
    let host = text(header::HOST).unwrap_or_default();
    if !is_ours(host, hosts) {
        return Err(format!(
            "Temper doesn't answer to “{host}”. If that's its address, add the name to TEMPER_HOSTS."
        ));
    }
    if method.is_safe() || is_same_origin(host, &text) {
        Ok(())
    } else {
        Err("That change came from another website, so Temper ignored it.".to_string())
    }
}

/// A website can point its own domain at Temper's address, which makes the
/// browser treat the two as one site. So public names have to be listed;
/// addresses, single-word names and Tailscale's names can't be faked that way.
fn is_ours(host: &str, hosts: &[String]) -> bool {
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    !name.is_empty()
        && (name.parse::<IpAddr>().is_ok()
            || !name.contains('.')
            || name.ends_with(".ts.net")
            || hosts.contains(&name))
}

/// Browsers send `Sec-Fetch-Site` over HTTPS and to localhost, but not over
/// plain HTTP, where `Origin` has to do. Something that sends neither isn't a
/// browser, so no website is behind it.
fn is_same_origin<'a>(host: &str, text: &impl Fn(HeaderName) -> Option<&'a str>) -> bool {
    if let Some(site) = text(HeaderName::from_static("sec-fetch-site")) {
        return matches!(site, "same-origin" | "none");
    }
    match text(header::ORIGIN) {
        Some(origin) => origin
            .split_once("://")
            .is_some_and(|(_, from)| from.eq_ignore_ascii_case(host)),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(method: Method, headers: &[(&'static str, &str)]) -> bool {
        let headers = headers
            .iter()
            .map(|(k, v)| (HeaderName::from_static(k), v.parse().unwrap()))
            .collect();
        check(&method, &headers, &["cards.example.org".into()]).is_ok()
    }

    #[test]
    fn answers_only_to_names_a_website_cannot_take_over() {
        for host in [
            "100.64.1.2:8080",
            "[fd7a::1]:8080",
            "localhost:8080",
            "server",
            "Server.tail1234.ts.net",
            "cards.example.org",
        ] {
            assert!(allowed(Method::GET, &[("host", host)]), "{host}");
        }
        for host in ["evil.example", "ts.net.evil.example:8080", "evilts.net", ""] {
            assert!(!allowed(Method::GET, &[("host", host)]), "{host}");
        }
        assert!(!allowed(Method::GET, &[]));
    }

    #[test]
    fn changes_must_come_from_temper_itself() {
        let post = |k, v| allowed(Method::POST, &[("host", "server:8080"), (k, v)]);
        assert!(post("origin", "http://server:8080"));
        assert!(post("sec-fetch-site", "same-origin"));
        assert!(!post("origin", "http://server:9090"));
        assert!(!post("origin", "null"));
        assert!(!post("sec-fetch-site", "same-site"));
        assert!(!post("sec-fetch-site", "cross-site"));
        assert!(allowed(Method::POST, &[("host", "server:8080")]));
    }
}
