use super::Error;
use crate::config::Backend;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::time::Duration;
use ureq::{
    Agent,
    http::{
        Method, Request, StatusCode,
        header::{self, HeaderValue},
    },
};

const MAX_RESPONSE: u64 = 1024 * 1024;

#[derive(Clone)]
pub struct Client {
    backend: Backend,
    agent: Agent,
}

#[derive(Deserialize)]
struct Problem {
    status: u16,
}

impl Client {
    pub fn new(backend: Backend) -> Self {
        Self::with_timeouts(backend, Duration::from_secs(3), Duration::from_secs(8))
    }

    fn with_timeouts(backend: Backend, connect: Duration, total: Duration) -> Self {
        let config = Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(connect))
            .timeout_global(Some(total))
            .user_agent(concat!("Thread-Desktop/", env!("CARGO_PKG_VERSION")))
            .build();
        Self {
            backend,
            agent: config.into(),
        }
    }

    /// Blocking. Call only from a worker. Paths are fixed API routes, never absolute URLs.
    pub fn json<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        expected: StatusCode,
        body: Option<&impl Serialize>,
        bearer: Option<&str>,
    ) -> Result<T, Error> {
        if !path.starts_with('/') || path.starts_with("//") || path.contains(['#', '\\']) {
            return Err(Error::InvalidRequest);
        }
        let mut builder = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.backend.origin()))
            .header(header::ACCEPT, "application/json, application/problem+json");
        if let Some(token) = bearer {
            if token.is_empty()
                || !token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return Err(Error::InvalidRequest);
            }
            let mut value = HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|_| Error::InvalidRequest)?;
            value.set_sensitive(true);
            builder = builder.header(header::AUTHORIZATION, value);
        }
        let bytes = zeroize::Zeroizing::new(if let Some(data) = body {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            serde_json::to_vec(data).map_err(|_| Error::InvalidRequest)?
        } else {
            Vec::new()
        });
        let request = builder
            .body(bytes.as_slice())
            .map_err(|_| Error::InvalidRequest)?;
        let mut response = self.agent.run(request)?;
        let status = response.status();
        let mut types = response.headers().get_all(header::CONTENT_TYPE).iter();
        let mime = types
            .next()
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .unwrap_or("")
            .trim();
        if types.next().is_some() {
            return Err(Error::InvalidResponse);
        }
        let problem = mime.eq_ignore_ascii_case("application/problem+json");
        if !status.is_success() && !problem {
            return Err(Error::Http(status.as_u16()));
        }
        if status == StatusCode::NO_CONTENT && status == expected {
            return serde_json::from_slice(b"null").map_err(|_| Error::InvalidResponse);
        }
        if status.is_success()
            && (status != expected || !mime.eq_ignore_ascii_case("application/json"))
        {
            return Err(Error::InvalidResponse);
        }
        let data = zeroize::Zeroizing::new(
            response
                .body_mut()
                .with_config()
                .limit(MAX_RESPONSE)
                .read_to_vec()?,
        );
        if problem {
            let parsed: Problem =
                serde_json::from_slice(&data).map_err(|_| Error::InvalidResponse)?;
            if parsed.status != status.as_u16() {
                return Err(Error::InvalidResponse);
            }
            return Err(Error::Problem(parsed.status));
        }
        serde_json::from_slice(&data).map_err(|_| Error::InvalidResponse)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    fn fixture() -> (Client, TcpListener) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let backend = format!("http://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        (Client::new(backend), listener)
    }

    fn respond(listener: TcpListener, status: u16, mime: &str, body: &str) -> String {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut input = BufReader::new(&stream);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(input.read_line(&mut headers).unwrap(), 0);
        }
        let length = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().unwrap())
            })
            .unwrap_or(0);
        let mut payload = vec![0; length];
        input.read_exact(&mut payload).unwrap();
        write!(stream, "HTTP/1.1 {status} Test\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
        let _ = stream.write_all(body.as_bytes());
        headers + &String::from_utf8(payload).unwrap()
    }

    #[test]
    fn validates_status_media_type_and_readiness_shape() {
        for (status, mime, body, expected) in [
            (
                200,
                "application/json; charset=utf-8",
                r#"{"status":"ok"}"#,
                Ok(()),
            ),
            (
                200,
                "application/json",
                r#"{"status":"starting"}"#,
                Err(Error::InvalidResponse),
            ),
            (200, "application/json", "{", Err(Error::InvalidResponse)),
            (200, "text/html", "<html>", Err(Error::InvalidResponse)),
            (
                201,
                "application/json",
                r#"{"status":"ok"}"#,
                Err(Error::InvalidResponse),
            ),
            (
                503,
                "application/problem+json",
                r#"{"status":503,"detail":"private"}"#,
                Err(Error::Problem(503)),
            ),
            (
                503,
                "application/problem+json",
                r#"{"status":401}"#,
                Err(Error::InvalidResponse),
            ),
            (502, "text/plain", "private", Err(Error::Http(502))),
        ] {
            let (client, listener) = fixture();
            let server = thread::spawn(move || respond(listener, status, mime, body));
            assert_eq!(client.ready(), expected);
            let request = server.join().unwrap();
            assert!(request.starts_with("GET /readyz HTTP/1.1"));
            assert!(!request.to_ascii_lowercase().contains("authorization:"));
        }
    }

    #[test]
    fn sends_json_and_bearer_only_on_explicit_requests() {
        let (client, listener) = fixture();
        let server = thread::spawn(move || respond(listener, 201, "application/json", "42"));
        let answer: u32 = client
            .json(
                Method::POST,
                "/fixture",
                StatusCode::CREATED,
                Some(&serde_json::json!({"value":7})),
                Some("fixture-token"),
            )
            .unwrap();
        assert_eq!(answer, 42);
        let wire = server.join().unwrap().to_ascii_lowercase();
        assert!(wire.contains("authorization: bearer fixture-token\r\n"));
        assert!(wire.contains("content-type: application/json\r\n"));
        assert!(wire.ends_with(r#"{"value":7}"#));
        for path in ["//other.test", "https://other.test", "/bad#fragment"] {
            assert_eq!(
                client.json::<u32>(Method::GET, path, StatusCode::OK, None::<&()>, None),
                Err(Error::InvalidRequest)
            );
        }
    }

    #[test]
    fn ignores_redirect_destinations_and_limits_body_size() {
        let (client, listener) = fixture();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = [0; 1024];
            assert!(stream.read(&mut bytes).unwrap() > 0);
            stream.write_all(b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        assert_eq!(client.ready(), Err(Error::Http(307)));
        server.join().unwrap();
        let (client, listener) = fixture();
        let server = thread::spawn(move || {
            respond(
                listener,
                200,
                "application/json",
                &" ".repeat(MAX_RESPONSE as usize + 1),
            )
        });
        assert_eq!(client.ready(), Err(Error::InvalidResponse));
        server.join().unwrap();
    }

    #[test]
    fn deadlines_and_connection_failures_are_distinct() {
        assert_eq!(
            Error::from(ureq::Error::Timeout(ureq::Timeout::Connect)),
            Error::Timeout
        );
        let (client, listener) = fixture();
        let short = Client::with_timeouts(
            client.backend.clone(),
            Duration::from_secs(1),
            Duration::from_millis(150),
        );
        let server = thread::spawn(move || {
            let (_stream, _) = listener.accept().unwrap();
            thread::sleep(Duration::from_millis(500));
        });
        assert_eq!(short.ready(), Err(Error::Timeout));
        server.join().unwrap();
        assert_eq!(client.ready(), Err(Error::Network));
    }

    #[test]
    fn same_client_recovers_when_server_restarts() {
        let (client, listener) = fixture();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        assert_eq!(client.ready(), Err(Error::Network));
        let listener = TcpListener::bind(addr).unwrap();
        let server =
            thread::spawn(move || respond(listener, 200, "application/json", r#"{"status":"ok"}"#));
        assert_eq!(client.ready(), Ok(()));
        server.join().unwrap();
    }
}
