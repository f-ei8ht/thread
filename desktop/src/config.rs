use std::{env, net::IpAddr, str::FromStr};
use ureq::http::Uri;

#[derive(Clone)]
pub struct Backend(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidBackend;

impl Backend {
    pub fn from_env() -> Result<Option<Self>, InvalidBackend> {
        match env::var("THREAD_BACKEND_URL") {
            Ok(value) => value.parse().map(Some),
            Err(env::VarError::NotPresent) => Ok(None),
            Err(env::VarError::NotUnicode(_)) => Err(InvalidBackend),
        }
    }

    pub(crate) fn origin(&self) -> &str {
        &self.0
    }
}

impl FromStr for Backend {
    type Err = InvalidBackend;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let origin = value.strip_suffix('/').unwrap_or(value);
        let (scheme, authority) = origin.split_once("://").ok_or(InvalidBackend)?;
        if !matches!(scheme, "http" | "https")
            || authority.contains(['/', '?', '#', '@', '%', '\\'])
        {
            return Err(InvalidBackend);
        }
        let uri = origin.parse::<Uri>().map_err(|_| InvalidBackend)?;
        let host = uri.host().ok_or(InvalidBackend)?;
        let port = authority.strip_prefix(host).ok_or(InvalidBackend)?;
        if !port.is_empty()
            && (uri.port_u16().unwrap_or(0) == 0
                || !port
                    .strip_prefix(':')
                    .is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_digit())))
        {
            return Err(InvalidBackend);
        }
        let ip = host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .unwrap_or(host)
            .parse::<IpAddr>();
        if host.starts_with('[') && !matches!(ip, Ok(IpAddr::V6(_))) {
            return Err(InvalidBackend);
        }
        if ip.is_err()
            && (host.len() > 253
                || host.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }))
        {
            return Err(InvalidBackend);
        }
        // Do not base permission to send plaintext on DNS resolution.
        if scheme == "http" && !ip.as_ref().is_ok_and(|addr| addr.is_loopback()) {
            return Err(InvalidBackend);
        }
        let host = if let Ok(IpAddr::V6(addr)) = ip {
            format!("[{addr}]")
        } else {
            host.to_ascii_lowercase()
        };
        let port = uri
            .port_u16()
            .filter(|p| !matches!((scheme, *p), ("http", 80) | ("https", 443)));
        Ok(Self(match port {
            Some(port) => format!("{scheme}://{host}:{port}"),
            None => format!("{scheme}://{host}"),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_origins_and_requires_tls_off_loopback() {
        for url in [
            "http://127.0.0.1:8080",
            "http://[::1]:8080",
            "https://api.example.test",
        ] {
            assert_eq!(format!("{url}/").parse::<Backend>().unwrap().origin(), url);
        }
        for url in [
            "",
            "localhost:8080",
            "http://localhost",
            "http://127.1",
            "http://[127.0.0.1]",
            "http://127.0.0.1:+80",
            "http://192.0.2.1",
            "http://127.0.0.1.example.test",
            "https://",
            "https://bad..test",
            "https://host:",
            "https://host:0",
            "https://host:65536",
            "https://host:bad",
            "https://user:pass@example.test",
            "https://host/path",
            "https://host//",
            "https://host#secret",
            "https://host?x",
            "file:///tmp",
        ] {
            assert!(url.parse::<Backend>().is_err(), "accepted {url}");
        }
    }
}
