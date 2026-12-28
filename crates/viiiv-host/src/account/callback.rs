use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::thread::sleep;
use std::time::{Duration, Instant};

use url::Url;

const PATH: &str = "/callback";
const POLL: Duration = Duration::from_millis(50);
/// A browser may open a connection ahead of time and never use it.
const READ_LIMIT: Duration = Duration::from_secs(1);
const MAX_HEAD_BYTES: usize = 16 << 10;

/// Nothing from the request appears in it.
const DONE: &str = "<!doctype html><html lang=\"ja\"><meta charset=\"utf-8\"><title>viiiv</title>\
<p>viiiv に戻ってください。このタブは閉じてかまいません。</p></html>";
const NOT_FOUND: &str = "<!doctype html><html lang=\"ja\"><meta charset=\"utf-8\"><title>viiiv</title>\
<p>このページは使えません。viiiv でログインをやり直してください。</p></html>";

/// What the browser brings back.
pub(crate) enum Returned {
    Code(String),
    Denied,
}

/// Waits on this PC for the browser to come back from the sign-in.
pub(crate) struct Callback {
    listener: TcpListener,
    port: u16,
}

impl Callback {
    pub(crate) fn bind() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port })
    }

    pub(crate) fn redirect_uri(&self) -> String {
        format!("http://{}:{}{PATH}", Ipv4Addr::LOCALHOST, self.port)
    }

    /// Nothing if the person did not come back in time or `is_wanted` says no.
    pub(crate) fn wait(
        &self,
        state: &str,
        limit: Duration,
        is_wanted: impl Fn() -> bool,
    ) -> Option<Returned> {
        let start = Instant::now();
        while start.elapsed() < limit && is_wanted() {
            // Every page on this PC can ask here, so whatever does not know the state changes nothing.
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Ok(Some(returned)) = answer(stream, state) {
                        return Some(returned);
                    }
                }
                Err(_) => sleep(POLL),
            }
        }
        None
    }
}

fn answer(mut stream: TcpStream, state: &str) -> io::Result<Option<Returned>> {
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(READ_LIMIT))?;
    let returned = target(&mut stream)?.and_then(|target| read(&target, state));
    let (status, page) = match returned {
        Some(_) => ("200 OK", DONE),
        None => ("404 Not Found", NOT_FOUND),
    };
    let length = page.len();
    let response = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {length}\r\n\
         Content-Security-Policy: default-src 'none'\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n{page}"
    );
    // The sign-in goes on even if the browser does not wait for the page.
    let _ = stream.write_all(response.as_bytes());
    Ok(returned)
}

/// The target of a complete `GET` request.
fn target(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let deadline = Instant::now() + READ_LIMIT;
    let mut head = Vec::new();
    let mut part = [0; 1 << 10];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || head.len() > MAX_HEAD_BYTES {
            return Ok(None);
        }
        stream.set_read_timeout(Some(left))?;
        let length = stream.read(&mut part)?;
        if length == 0 {
            return Ok(None);
        }
        head.extend_from_slice(&part[..length]);
    }
    let head = String::from_utf8_lossy(&head);
    let line = head.lines().next().unwrap_or_default();
    let target = line
        .strip_prefix("GET ")
        .and_then(|rest| rest.split(' ').next());
    Ok(target.map(str::to_owned))
}

fn read(target: &str, state: &str) -> Option<Returned> {
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    if url.path() != PATH {
        return None;
    }
    let only = |name: &str| {
        let mut values = url.query_pairs().filter(|(key, _)| key == name);
        let value = values.next().map(|(_, value)| value.into_owned());
        value.filter(|_| values.next().is_none())
    };
    if only("state")? != state {
        return None;
    }
    match only("code").filter(|code| !code.is_empty()) {
        Some(code) => Some(Returned::Code(code)),
        None => only("error").map(|_| Returned::Denied),
    }
}
