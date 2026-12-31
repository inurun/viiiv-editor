use std::fmt;
use std::fs;
use std::net::{IpAddr, Ipv6Addr};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use viiiv_core::ExtValue;

use crate::bindings::exports::viiiv::plugin::api;
use crate::error::{Error, Result};
use crate::folder::{Place, is_inner_path, is_made, replace, resolve};
use crate::text::Text;
use crate::texts;

const MAX_PATH_BYTES: usize = 256;
const MAX_BODY_BYTES: u64 = 4 << 20;
const MAX_SAVED_BYTES: u64 = 64 << 20;
const MAX_REASON_CHARS: usize = 300;

/// The scheme, host and port of a server. Only `http` is supported.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Origin {
    host: String,
    port: u16,
}

impl Origin {
    pub(crate) fn is_loopback(&self) -> bool {
        let host = self.host.trim_matches(['[', ']']);
        host.parse().is_ok_and(|ip: IpAddr| ip.is_loopback())
    }
}

impl TryFrom<String> for Origin {
    type Error = Error;

    fn try_from(text: String) -> Result<Self> {
        let parse = || {
            let rest = text.trim().strip_prefix("http://")?;
            let (host, port) = rest.strip_suffix('/').unwrap_or(rest).rsplit_once(':')?;
            let is_host = match host.strip_prefix('[') {
                Some(ip) => ip.strip_suffix(']')?.parse::<Ipv6Addr>().is_ok(),
                None => {
                    let is_label = |label: &str| {
                        !label.is_empty()
                            && label
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    };
                    host.split('.').all(is_label)
                }
            };
            let is_number = port.bytes().all(|b| b.is_ascii_digit());
            let port = port.parse().ok().filter(|port| *port > 0)?;
            (is_host && is_number).then(|| Self {
                host: host.to_ascii_lowercase(),
                port,
            })
        };
        parse().ok_or_else(|| Error::InvalidOrigin(text.clone()))
    }
}

impl From<Origin> for String {
    fn from(origin: Origin) -> Self {
        origin.to_string()
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "http://{}:{}", self.host, self.port)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Get,
    Post,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Route {
    pub method: Method,
    pub path: String,
}

impl Route {
    pub(crate) fn is_valid(&self) -> bool {
        let is_segment = |segment: &str| {
            !["", ".", ".."].contains(&segment)
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
        };
        let path = self.path.strip_prefix('/');
        self.path.len() <= MAX_PATH_BYTES
            && path.is_some_and(|path| path.is_empty() || path.split('/').all(is_segment))
    }
}

impl From<api::Route> for Route {
    fn from(api::Route { method, path }: api::Route) -> Self {
        let method = match method {
            api::Method::Get => Method::Get,
            api::Method::Post => Method::Post,
        };
        Self { method, path }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Endpoint {
    pub name: String,
    pub origin: Origin,
    pub routes: Vec<Route>,
}

impl Endpoint {
    pub(crate) fn covers(&self, other: &Self) -> bool {
        let is_same = self.name == other.name && self.origin == other.origin;
        is_same && other.routes.iter().all(|route| self.routes.contains(route))
    }
}

/// A request that fits the approved declaration.
#[derive(Debug)]
pub(crate) struct HttpCall {
    method: Method,
    url: String,
    query: Vec<(String, String)>,
    body: Option<ExtValue>,
    save_as: Option<(Place, String)>,
}

impl HttpCall {
    pub(crate) fn new(
        call: api::HttpCall,
        endpoint: &Endpoint,
        origin: &Origin,
        artifacts: Place,
    ) -> Result<Self> {
        let invalid = |what| {
            let reason = format!("{what} for endpoint {:?}", endpoint.name);
            Error::InvalidRequest(reason)
        };
        let route = Route::from(call.route);
        if !endpoint.routes.contains(&route) {
            return Err(invalid(format!("route {:?} is not declared", route.path)));
        }
        let body = call.body.map(ExtValue::parse).transpose();
        let body = body.map_err(|error| invalid(error.to_string()))?;
        if body.is_some() && route.method == Method::Get {
            return Err(invalid("GET takes no body".to_owned()));
        }
        if let Some(path) = call.save_as.as_ref().filter(|path| !is_inner_path(path)) {
            return Err(invalid(format!("file name {path:?}")));
        }
        Ok(Self {
            method: route.method,
            url: format!("{origin}{}", route.path),
            query: call.query,
            body,
            save_as: call.save_as.map(|path| (artifacts, path)),
        })
    }

    pub(crate) fn run(&self, limit: Duration) -> std::result::Result<String, Text> {
        let Some((place, path)) = &self.save_as else {
            let bytes = self.send(limit, MAX_BODY_BYTES)?;
            return String::from_utf8(bytes).map_err(|error| texts::not_utf8(&error.to_string()));
        };
        let file = place.create().and_then(|folder| resolve(&folder, path))?;
        if !is_made(&file) {
            let bytes = self.send(limit, MAX_SAVED_BYTES)?;
            if bytes.is_empty() {
                return Err(texts::empty_response());
            }
            file.parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| replace(&file, &[&bytes]))?;
        }
        Ok(String::new())
    }

    /// Neither a redirect nor a proxy may lead to a server that nobody approved.
    fn send(&self, limit: Duration, max_bytes: u64) -> std::result::Result<Vec<u8>, Text> {
        let config = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(limit))
            .user_agent("viiiv")
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let query = self.query.iter().map(|(name, value)| (&**name, &**value));
        let response = match (self.method, &self.body) {
            (Method::Get, _) => agent.get(&self.url).query_pairs(query).call(),
            (Method::Post, None) => agent.post(&self.url).query_pairs(query).send_empty(),
            (Method::Post, Some(body)) => agent
                .post(&self.url)
                .query_pairs(query)
                .content_type("application/json")
                .send(body.as_json()),
        };
        let mut response = response?;
        let body = response.body_mut().with_config().limit(max_bytes);
        let bytes = body.read_to_vec();
        if response.status().is_success() {
            return Ok(bytes?);
        }
        let bytes = bytes.unwrap_or_default();
        let reason = String::from_utf8_lossy(&bytes);
        let reason: String = reason.chars().take(MAX_REASON_CHARS).collect();
        let reason = format!("{} {reason}", response.status());
        Err(Text::Plain(reason.trim_end().to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    use super::*;

    fn origin(text: &str) -> Result<Origin> {
        Origin::try_from(text.to_owned())
    }

    /// Answers one request and returns what it received.
    fn serve(response: &'static str) -> (Origin, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = origin(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let length = stream.read(&mut request).unwrap();
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8_lossy(&request[..length]).into_owned()
        });
        (origin, server)
    }

    fn call(origin: &Origin, path: &str, save_as: Option<&str>, root: &str) -> Result<HttpCall> {
        let endpoint = Endpoint {
            name: "test".into(),
            origin: origin.clone(),
            routes: vec![Route {
                method: Method::Get,
                path: "/a".into(),
            }],
        };
        let call = api::HttpCall {
            endpoint: "test".into(),
            route: api::Route {
                method: api::Method::Get,
                path: path.into(),
            },
            query: vec![("text".into(), "あ&b=c d#/../".into())],
            body: None,
            save_as: save_as.map(Into::into),
        };
        HttpCall::new(call, &endpoint, origin, Place::new(root.into(), Vec::new()))
    }

    #[test]
    fn an_origin_is_only_a_host_and_a_port() {
        for (text, is_loopback) in [
            ("http://127.0.0.1:50021", true),
            ("http://[::1]:50021/", true),
            ("http://localhost:50021", false),
            ("http://192.168.0.2:50021", false),
            ("http://engine.example:80", false),
        ] {
            let origin = origin(text).unwrap();
            assert_eq!(origin.is_loopback(), is_loopback, "{text}");
            assert_eq!(origin.to_string(), text.trim_end_matches('/'));
        }
        for text in [
            "",
            "127.0.0.1:50021",
            "https://127.0.0.1:50021",
            "file:///etc/passwd",
            "http://127.0.0.1",
            "http://127.0.0.1:0",
            "http://127.0.0.1:+80",
            "http://127.0.0.1:65536",
            "http://:80",
            "http://user@host:80",
            "http://127.0.0.1:80@evil.example:80",
            "http://host:80/path",
            "http://host:80?query",
            "http://a b:80",
            "http://[::1:80",
        ] {
            assert!(origin(text).is_err(), "{text}");
        }
    }

    #[test]
    fn only_declared_routes_are_sent_and_values_stay_in_the_query() {
        let (origin, server) = serve("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        for path in ["/b", "/a/../b", "/a?x", "//evil.example/a", "/a#"] {
            assert!(call(&origin, path, None, "/").is_err(), "{path}");
        }
        for name in ["../a.wav", "/a.wav", "a:b"] {
            assert!(call(&origin, "/a", Some(name), "/").is_err(), "{name}");
        }
        let call = call(&origin, "/a", None, "/").unwrap();
        assert_eq!(call.run(Duration::from_secs(5)).unwrap(), "ok");
        let request = server.join().unwrap();
        let (target, _) = request["GET ".len()..].split_once(' ').unwrap();
        assert!(target.starts_with("/a?text=%E3%81%82%26b%3Dc"), "{target}");
        assert!(!target.contains(['#', '&']), "{target}");
    }

    #[test]
    fn redirects_and_errors_are_not_followed_or_saved() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        for (response, reason) in [
            (
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n",
                "302",
            ),
            (
                "HTTP/1.1 422 Unprocessable\r\nContent-Length: 3\r\n\r\nbad",
                "bad",
            ),
            ("HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\ncut", ""),
            ("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", "empty"),
        ] {
            let (origin, server) = serve(response);
            let call = call(&origin, "/a", Some("v/1.wav"), root).unwrap();
            let error = call.run(Duration::from_secs(5)).unwrap_err();
            assert!(error.get("en").contains(reason), "{error}");
            server.join().unwrap();
            assert!(!dir.path().join("v/1.wav").exists());
        }
    }

    #[test]
    fn only_a_saved_response_with_content_is_not_asked_for_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let (origin, server) = serve("HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nRIFF");
        let call = call(&origin, "/a", Some("v/1.wav"), root).unwrap();
        fs::create_dir(dir.path().join("v")).unwrap();
        fs::write(dir.path().join("v/1.wav"), "").unwrap();
        for _ in 0..2 {
            assert_eq!(call.run(Duration::from_secs(5)).unwrap(), "");
        }
        server.join().unwrap();
        assert_eq!(fs::read(dir.path().join("v/1.wav")).unwrap(), b"RIFF");
        fs::remove_file(dir.path().join("v/1.wav")).unwrap();
        assert!(call.run(Duration::from_secs(5)).is_err());
    }
}
