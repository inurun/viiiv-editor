use std::fmt;
use std::fs;
use std::net::{IpAddr, Ipv6Addr};
use std::thread::sleep;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ureq::http::StatusCode;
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
const MAX_VALUE_BYTES: usize = 256;
const MAX_LOGIN_BYTES: usize = 256;
const MAX_PENDING_VALUES: usize = 8;
const UNAUTHORIZED: u16 = 401;
/// Those that promise that nothing was done.
const NOT_READY: [u16; 3] = [409, 429, 503];
const FIRST_PAUSE: Duration = Duration::from_millis(100);
const MAX_PAUSE: Duration = Duration::from_secs(1);

type Answered = std::result::Result<Vec<u8>, ureq::Error>;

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
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Route {
    pub method: Method,
    pub path: String,
}

impl Route {
    pub(crate) fn is_valid(&self) -> bool {
        let is_segment = |segment: &str| {
            let segment = placeholder(segment).unwrap_or(segment);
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

/// The name in a segment that stands for a value.
fn placeholder(segment: &str) -> Option<&str> {
    segment.strip_prefix('{')?.strip_suffix('}')
}

/// The path with the values in their places. Nothing if they do not fit.
fn fill(path: &str, values: &[String]) -> Option<String> {
    let mut values = values.iter();
    let mut filled = String::with_capacity(path.len());
    for segment in path.split('/').skip(1) {
        filled.push('/');
        if placeholder(segment).is_none() {
            filled.push_str(segment);
            continue;
        }
        let value = values.next()?;
        let is_segment = !["", ".", ".."].contains(&value.as_str())
            && value.len() <= MAX_VALUE_BYTES
            // Some servers take an encoded separator for a real one.
            && !value.contains(|c: char| matches!(c, '/' | '\\') || c.is_control());
        if !is_segment {
            return None;
        }
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                filled.push(char::from(byte));
            } else {
                filled.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    values.next().is_none().then_some(filled)
}

/// What a server asks for with HTTP Basic. No plugin and no log sees it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Login {
    pub user: String,
    pub password: String,
}

impl Login {
    pub(crate) fn is_valid(&self) -> bool {
        let is_valid = |text: &str| {
            (1..=MAX_LOGIN_BYTES).contains(&text.len()) && !text.contains(char::is_control)
        };
        is_valid(&self.user) && !self.user.contains(':') && is_valid(&self.password)
    }

    fn header(&self) -> String {
        let pair = format!("{}:{}", self.user, self.password);
        format!("Basic {}", STANDARD.encode(pair))
    }
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Login")
    }
}

impl From<api::Route> for Route {
    fn from(api::Route { method, path }: api::Route) -> Self {
        let method = match method {
            api::Method::Get => Method::Get,
            api::Method::Post => Method::Post,
            api::Method::Delete => Method::Delete,
        };
        Self { method, path }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Endpoint {
    pub name: String,
    pub origin: Origin,
    pub routes: Vec<Route>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_login: bool,
}

impl Endpoint {
    pub(crate) fn covers(&self, other: &Self) -> bool {
        let is_same = self.name == other.name && self.origin == other.origin;
        let is_same = is_same && (self.has_login || !other.has_login);
        is_same && other.routes.iter().all(|route| self.routes.contains(route))
    }
}

/// A request that fits the approved declaration.
#[derive(Debug)]
pub(crate) struct HttpCall {
    method: Method,
    url: String,
    has_login: bool,
    login: Option<Login>,
    query: Vec<(String, String)>,
    body: Option<ExtValue>,
    wait: Option<Wait>,
    save_as: Option<(Place, String)>,
}

#[derive(Debug)]
enum Wait {
    Status(u16),
    State { field: String, values: Vec<String> },
}

impl Wait {
    fn new(wait: api::Wait, method: Method, is_saved: bool) -> Option<Self> {
        match wait {
            api::Wait::Status(status) => {
                NOT_READY.contains(&status).then_some(Self::Status(status))
            }
            api::Wait::State(api::Pending { field, values }) => {
                let is_asked = method == Method::Get && !is_saved;
                let is_valid = (1..=MAX_PENDING_VALUES).contains(&values.len());
                (is_asked && is_valid).then_some(Self::State { field, values })
            }
        }
    }

    fn is_over(&self, status: u16, body: &[u8]) -> bool {
        match self {
            Self::Status(pending) => status != *pending,
            Self::State { field, values } => {
                let answer: Option<Value> = serde_json::from_slice(body).ok();
                let state = answer
                    .as_ref()
                    .and_then(|answer| answer.get(field)?.as_str());
                !state.is_some_and(|state| values.iter().any(|value| value == state))
            }
        }
    }
}

impl HttpCall {
    pub(crate) fn new(
        call: api::HttpCall,
        endpoint: &Endpoint,
        origin: &Origin,
        login: Option<&Login>,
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
        let path = fill(&route.path, &call.values);
        let path = path.ok_or_else(|| invalid(format!("values for route {:?}", route.path)))?;
        let is_saved = call.save_as.is_some();
        let wait = call.wait.map(|wait| {
            let wait = Wait::new(wait, route.method, is_saved);
            wait.ok_or_else(|| invalid("what to wait for".to_owned()))
        });
        let body = call.body.map(ExtValue::parse).transpose();
        let body = body.map_err(|error| invalid(error.to_string()))?;
        if body.is_some() && route.method != Method::Post {
            return Err(invalid("a body without POST".to_owned()));
        }
        if let Some(path) = call.save_as.as_ref().filter(|path| !is_inner_path(path)) {
            return Err(invalid(format!("file name {path:?}")));
        }
        Ok(Self {
            method: route.method,
            url: format!("{origin}{path}"),
            has_login: endpoint.has_login,
            login: login.filter(|_| endpoint.has_login).cloned(),
            query: call.query,
            body,
            wait: wait.transpose()?,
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

    fn send(&self, limit: Duration, max_bytes: u64) -> std::result::Result<Vec<u8>, Text> {
        let end = Instant::now() + limit;
        let mut pause = FIRST_PAUSE;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let (status, bytes) = self.ask(left, max_bytes)?;
            let is_over =
                |wait: &Wait| wait.is_over(status.as_u16(), bytes.as_deref().unwrap_or_default());
            if self.wait.as_ref().is_none_or(is_over) {
                return self.judge(status, bytes);
            }
            if Instant::now() + pause >= end {
                return Err(texts::timed_out());
            }
            sleep(pause);
            pause = (pause * 2).min(MAX_PAUSE);
        }
    }

    fn judge(&self, status: StatusCode, bytes: Answered) -> std::result::Result<Vec<u8>, Text> {
        if status.is_success() {
            return Ok(bytes?);
        }
        if self.has_login && status.as_u16() == UNAUTHORIZED {
            return Err(match self.login {
                Some(_) => texts::login_refused(),
                None => texts::login_missing(),
            });
        }
        let bytes = bytes.unwrap_or_default();
        let reason = String::from_utf8_lossy(&bytes);
        let reason: String = reason.chars().take(MAX_REASON_CHARS).collect();
        let reason = format!("{status} {reason}");
        Err(Text::Plain(reason.trim_end().to_owned()))
    }

    /// Neither a redirect nor a proxy may lead to a server that nobody approved.
    fn ask(
        &self,
        limit: Duration,
        max_bytes: u64,
    ) -> std::result::Result<(StatusCode, Answered), Text> {
        let config = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(limit))
            .user_agent("viiiv")
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let query = self.query.iter().map(|(name, value)| (&**name, &**value));
        let login = self
            .login
            .iter()
            .map(|login| ("authorization", login.header()));
        let response = match (self.method, &self.body) {
            (Method::Get | Method::Delete, _) => {
                let request = match self.method {
                    Method::Delete => agent.delete(&self.url),
                    _ => agent.get(&self.url),
                };
                let request = request.query_pairs(query);
                login
                    .fold(request, |it, (name, value)| it.header(name, value))
                    .call()
            }
            (Method::Post, body) => {
                let request = agent.post(&self.url).query_pairs(query);
                let request = login.fold(request, |it, (name, value)| it.header(name, value));
                match body {
                    None => request.send_empty(),
                    Some(body) => request
                        .content_type("application/json")
                        .send(body.as_json()),
                }
            }
        };
        let mut response = response?;
        let body = response.body_mut().with_config().limit(max_bytes);
        let bytes = body.read_to_vec();
        Ok((response.status(), bytes))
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
            has_login: false,
        };
        let call = api::HttpCall {
            endpoint: "test".into(),
            route: api::Route {
                method: api::Method::Get,
                path: path.into(),
            },
            values: Vec::new(),
            query: vec![("text".into(), "あ&b=c d#/../".into())],
            body: None,
            wait: None,
            save_as: save_as.map(Into::into),
        };
        HttpCall::new(
            call,
            &endpoint,
            origin,
            None,
            Place::new(root.into(), Vec::new()),
        )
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

    /// Answers one request with each and returns what it received.
    fn serve_all(responses: &'static [&'static str]) -> (Origin, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = origin(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let answer = |response: &&str| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let length = stream.read(&mut request).unwrap();
                let length_line = format!("Content-Length: {}\r\n", response.len() - 4);
                let (status, body) = response.split_at(4);
                let head = format!("HTTP/1.1 {status}X\r\nConnection: close\r\n{length_line}\r\n");
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(body.as_bytes()).unwrap();
                String::from_utf8_lossy(&request[..length]).into_owned()
            };
            responses.iter().map(answer).collect()
        });
        (origin, server)
    }

    fn get(
        origin: &Origin,
        values: &[&str],
        wait: Option<api::Wait>,
        login: Option<&Login>,
    ) -> Result<HttpCall> {
        ask(api::Method::Get, origin, values, wait, login)
    }

    fn ask(
        method: api::Method,
        origin: &Origin,
        values: &[&str],
        wait: Option<api::Wait>,
        login: Option<&Login>,
    ) -> Result<HttpCall> {
        let route = api::Route {
            method,
            path: "/jobs/{id}/wav".into(),
        };
        let endpoint = Endpoint {
            name: "test".into(),
            origin: origin.clone(),
            routes: vec![route.clone().into()],
            has_login: true,
        };
        let call = api::HttpCall {
            endpoint: "test".into(),
            route,
            values: values.iter().map(|&it| it.into()).collect(),
            query: Vec::new(),
            body: None,
            wait,
            save_as: None,
        };
        HttpCall::new(
            call,
            &endpoint,
            origin,
            login,
            Place::new("/".into(), Vec::new()),
        )
    }

    #[test]
    fn a_declared_delete_is_sent() {
        let (origin, server) = serve("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        let call = ask(api::Method::Delete, &origin, &["1"], None, None).unwrap();
        assert_eq!(call.run(Duration::from_secs(5)).unwrap(), "ok");
        assert!(
            server
                .join()
                .unwrap()
                .starts_with("DELETE /jobs/1/wav HTTP")
        );
    }

    fn pending() -> Option<api::Wait> {
        Some(api::Wait::State(api::Pending {
            field: "state".into(),
            values: vec!["queued".into(), "running".into()],
        }))
    }

    #[test]
    fn a_value_stays_in_its_segment() {
        let origin = origin("http://127.0.0.1:1").unwrap();
        let url = |values: &[&str]| get(&origin, values, None, None).map(|call| call.url);
        assert_eq!(url(&["a-1"]).unwrap(), "http://127.0.0.1:1/jobs/a-1/wav");
        assert_eq!(
            url(&["あ?b#c%2F"]).unwrap(),
            "http://127.0.0.1:1/jobs/%E3%81%82%3Fb%23c%252F/wav"
        );
        let long = "a".repeat(MAX_VALUE_BYTES + 1);
        for values in [
            &[][..],
            &["a", "b"],
            &[""],
            &["."],
            &[".."],
            &["a/b"],
            &["a\\b"],
            &["a\nb"],
            &[&long],
        ] {
            assert!(url(values).is_err(), "{values:?}");
        }
    }

    #[test]
    fn a_login_is_sent_but_never_shown() {
        let login = Login {
            user: "me".into(),
            password: "secret".into(),
        };
        let (origin, server) = serve_all(&["200 ok", "401 no", "401 no"]);
        let run = |login| {
            let call = get(&origin, &["a"], None, login).unwrap();
            assert!(!format!("{call:?}").contains("secret"));
            call.run(Duration::from_secs(5))
        };
        assert_eq!(run(Some(&login)).unwrap(), "ok");
        assert_eq!(run(Some(&login)).unwrap_err(), texts::login_refused());
        assert_eq!(run(None).unwrap_err(), texts::login_missing());
        let requests = server.join().unwrap();
        let header = "authorization: Basic bWU6c2VjcmV0";
        assert!(requests[0].contains(header), "{}", requests[0]);
        assert!(!requests[2].contains("authorization"));
    }

    #[test]
    fn a_server_that_is_not_ready_is_asked_again() {
        let (origin, server) = serve_all(&[
            r#"200 {"state":"queued"}"#,
            r#"200 {"state":"running"}"#,
            r#"200 {"state":"failed"}"#,
        ]);
        let call = get(&origin, &["a"], pending(), None).unwrap();
        let answer = call.run(Duration::from_secs(5)).unwrap();
        assert_eq!(answer, r#"{"state":"failed"}"#);
        assert_eq!(server.join().unwrap().len(), 3);

        let (origin, server) = serve_all(&["409 full", "409 full", "200 ok"]);
        let wait = Some(api::Wait::Status(409));
        let call = get(&origin, &["a"], wait, None).unwrap();
        assert_eq!(call.run(Duration::from_secs(5)).unwrap(), "ok");
        server.join().unwrap();

        let (origin, server) = serve_all(&[r#"200 {"state":"queued"}"#]);
        let call = get(&origin, &["a"], pending(), None).unwrap();
        let error = call.run(Duration::from_millis(90)).unwrap_err();
        assert_eq!(error, texts::timed_out());
        server.join().unwrap();
        for status in [200, 404, 500] {
            let wait = Some(api::Wait::Status(status));
            assert!(get(&origin, &["a"], wait, None).is_err());
        }
    }
}
