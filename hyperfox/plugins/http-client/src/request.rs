/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use ureq::http;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::Agent;
use url::{Host, Url};

pub const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

const TIMEOUT: Duration = Duration::from_secs(60);
/// The name comes from `container_name` in the native host.
const LOOPBACK_HINT: &str = "\
Windows keeps isolated programs from reaching servers on this computer. To allow it for this \
client, run this in a terminal as administrator:\n\
CheckNetIsolation LoopbackExempt -a -n=hyperfox.org.hyperfox.http-client";

const MAX_BODY: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<Header>,
    pub body: String,
    pub follow_redirects: bool,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            method: METHODS[0].into(),
            url: String::new(),
            headers: vec![Header::default()],
            body: String::new(),
            follow_redirects: true,
        }
    }
}

#[derive(Debug)]
pub struct Response {
    pub status: String,
    pub ok: bool,
    pub elapsed: Duration,
    pub size: usize,
    pub headers: String,
    pub body: String,
}

/// Adds the scheme people leave out: https, except on this computer.
fn complete_url(input: &str) -> String {
    let input = input.trim();
    if input.contains("://") {
        return input.into();
    }
    let host = input.split(['/', '?', '#']).next().unwrap_or_default();
    let is_local = ["localhost", "127.0.0.1", "[::1]"]
        .iter()
        .any(|local| host == *local || host.starts_with(&format!("{local}:")));
    let scheme = if is_local { "http" } else { "https" };
    format!("{scheme}://{input}")
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

/// The connection for one request. Shutting it down cancels the request.
pub fn agent(request: &Request) -> Agent {
    Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .max_redirects(if request.follow_redirects { 10 } else { 0 })
        .max_redirects_will_error(request.follow_redirects)
        .user_agent(concat!("hyperfox-http-client/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

pub fn send(agent: &Agent, request: &Request) -> Result<Response, String> {
    let url = Url::parse(&complete_url(&request.url)).map_err(|e| e.to_string())?;
    let mut builder = http::Request::builder()
        .method(request.method.as_str())
        .uri(url.as_str());
    for header in &request.headers {
        let name = header.name.trim();
        if !name.is_empty() {
            builder = builder.header(name, header.value.trim());
        }
    }

    let start = Instant::now();
    let result = if request.body.is_empty() {
        agent.run(builder.body(()).map_err(|e| e.to_string())?)
    } else {
        agent.run(
            builder
                .body(request.body.as_str())
                .map_err(|e| e.to_string())?,
        )
    };
    let mut response = result.map_err(|e| {
        if cfg!(windows) && is_loopback(&url) {
            return format!("{e}\n\n{LOOPBACK_HINT}");
        }
        e.to_string()
    })?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let elapsed = start.elapsed();

    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| format!("{name}: {}\n", String::from_utf8_lossy(value.as_bytes())))
        .collect();
    Ok(Response {
        status: response.status().to_string(),
        ok: response.status().as_u16() < 400,
        elapsed,
        size: bytes.len(),
        headers,
        body: format_body(bytes),
    })
}

/// Indents JSON and leaves other text alone.
fn format_body(bytes: Vec<u8>) -> String {
    if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes) {
        if json.is_object() || json.is_array() {
            return format!("{json:#}");
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| "The response isn't text.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread::{self, JoinHandle};

    fn send(request: &Request) -> Result<Response, String> {
        super::send(&agent(request), request)
    }

    /// Answers one connection per response and returns what was received.
    fn serve(responses: Vec<&'static [u8]>) -> (String, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = thread::spawn(move || {
            responses
                .into_iter()
                .map(|response| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut received = Vec::new();
                    let mut buffer = [0; 4096];
                    while !is_complete(&received) {
                        let count = stream.read(&mut buffer).unwrap();
                        assert_ne!(count, 0, "incomplete request");
                        received.extend_from_slice(&buffer[..count]);
                    }
                    stream.write_all(response).unwrap();
                    String::from_utf8(received).unwrap()
                })
                .collect()
        });
        (address, server)
    }

    fn is_complete(received: &[u8]) -> bool {
        let text = String::from_utf8_lossy(received).to_lowercase();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            return false;
        };
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .map_or(0, |length| length.parse().unwrap());
        body.len() >= length
    }

    #[test]
    fn completes_urls() {
        for (input, expected) in [
            ("api.example.com/v1", "https://api.example.com/v1"),
            (" localhost:8080/x ", "http://localhost:8080/x"),
            ("127.0.0.1", "http://127.0.0.1"),
            ("localhost.example.com", "https://localhost.example.com"),
            ("http://example.com", "http://example.com"),
        ] {
            assert_eq!(complete_url(input), expected);
        }
    }

    #[test]
    fn encodes_addresses() {
        let (address, server) = serve(vec![b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"]);
        send(&Request {
            url: format!("{address}/café?q=a b"),
            ..Default::default()
        })
        .unwrap();
        let received = server.join().unwrap().remove(0);
        assert!(
            received.starts_with("GET /caf%C3%A9?q=a%20b "),
            "{received}"
        );
    }

    #[test]
    fn sends_method_headers_and_body() {
        for method in ["POST", "GET", "DELETE"] {
            let (address, server) = serve(vec![
                b"HTTP/1.1 201 Created\r\nX-Test: yes\r\nContent-Length: 13\r\n\r\n{\"b\":1,\"a\":2}",
            ]);
            let response = send(&Request {
                method: method.into(),
                url: format!("{address}/items?q=1"),
                headers: vec![
                    Header {
                        name: "X-Token".into(),
                        value: "abc".into(),
                    },
                    Header::default(),
                ],
                body: "{}".into(),
                follow_redirects: true,
            })
            .unwrap();
            let received = server.join().unwrap().remove(0).to_lowercase();
            let method = method.to_lowercase();
            assert!(received.starts_with(&format!("{method} /items?q=1 ")));
            assert!(received.contains("\r\nx-token: abc\r\n"));
            assert!(received.ends_with("\r\n\r\n{}"));

            assert_eq!(response.status, "201 Created");
            assert!(response.ok);
            assert_eq!(response.size, 13);
            assert!(response.headers.contains("x-test: yes\n"));
            assert_eq!(response.body, "{\n  \"b\": 1,\n  \"a\": 2\n}");
        }
    }

    #[test]
    fn reports_error_statuses_and_binary_bodies() {
        let (address, server) = serve(vec![
            b"HTTP/1.1 500 Oops\r\nContent-Length: 2\r\n\r\n\xff\xfe",
        ]);
        let response = send(&Request {
            url: address,
            ..Default::default()
        })
        .unwrap();
        server.join().unwrap();
        assert_eq!(response.status, "500 Internal Server Error");
        assert!(!response.ok);
        assert_eq!(response.body, "The response isn't text.");
    }

    #[test]
    fn redirects_are_optional() {
        const REDIRECT: &[u8] =
            b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi";
        for (follow_redirects, responses, status, body) in [
            (false, vec![REDIRECT], "302 Found", ""),
            (true, vec![REDIRECT, OK], "200 OK", "hi"),
        ] {
            let (address, server) = serve(responses);
            let response = send(&Request {
                url: address,
                follow_redirects,
                ..Default::default()
            })
            .unwrap();
            server.join().unwrap();
            assert_eq!(
                (response.status.as_str(), response.body.as_str()),
                (status, body)
            );
        }
    }

    #[test]
    fn can_be_cancelled() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let request = Request {
            url: listener.local_addr().unwrap().to_string(),
            ..Default::default()
        };
        let agent = agent(&request);
        let worker = {
            let agent = agent.clone();
            thread::spawn(move || super::send(&agent, &request))
        };
        let _connection = listener.accept().unwrap();
        agent.shutdown();
        assert!(worker.join().unwrap().is_err());
    }

    #[test]
    fn reports_invalid_input() {
        assert!(send(&Request::default()).is_err());
        let bad_header = Request {
            url: "localhost".into(),
            headers: vec![Header {
                name: "a b".into(),
                value: String::new(),
            }],
            ..Default::default()
        };
        assert!(send(&bad_header).is_err());
    }
}
