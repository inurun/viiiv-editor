use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::thread::sleep;
use std::time::{Duration, Instant};

use url::Url;
use viiiv_plugin_host::FALLBACK;

use crate::texts;

const PATH: &str = "/callback";
const POLL: Duration = Duration::from_millis(50);
/// A browser may open a connection ahead of time and never use it.
const READ_LIMIT: Duration = Duration::from_secs(1);
const MAX_HEAD_BYTES: usize = 16 << 10;

/// Nothing from the request appears in it.
fn page(locale: &str, text: &str) -> String {
    format!(
        "<!doctype html><html lang=\"{locale}\"><meta charset=\"utf-8\"><title>viiiv</title>\
         <p>{text}</p></html>"
    )
}

struct Request {
    target: String,
    /// The language that the browser wants most, if there is a page in it.
    locale: &'static str,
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

    /// Hands every page that the browser opens here to `take`, until one is taken or `is_wanted` says no.
    pub(crate) fn wait<T>(
        &self,
        take: impl Fn(&Url) -> Option<T>,
        is_wanted: impl Fn() -> bool,
    ) -> Option<T> {
        let origin = Url::parse(&self.redirect_uri()).ok()?;
        while is_wanted() {
            // Every page on this PC can ask here, so whatever does not know the state changes nothing.
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let take = |target: &str| take(&origin.join(target).ok()?);
                    if let Ok(Some(taken)) = answer(stream, take) {
                        return Some(taken);
                    }
                }
                Err(_) => sleep(POLL),
            }
        }
        None
    }
}

fn answer<T>(mut stream: TcpStream, take: impl Fn(&str) -> Option<T>) -> io::Result<Option<T>> {
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(READ_LIMIT))?;
    let request = request(&mut stream)?;
    let taken = request.as_ref().and_then(|it| take(&it.target));
    let (status, text) = match taken {
        Some(_) => ("200 OK", texts::signed_in_page()),
        None => ("404 Not Found", texts::unusable_page()),
    };
    let locale = request.map_or(FALLBACK, |request| request.locale);
    let page = page(locale, text.get(locale));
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
    Ok(taken)
}

/// A complete `GET` request.
fn request(stream: &mut TcpStream) -> io::Result<Option<Request>> {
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
    let wanted = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("accept-language")
            .then(|| value.trim().to_ascii_lowercase())
    });
    let is_japanese = wanted.is_some_and(|wanted| wanted.starts_with("ja"));
    Ok(target.map(|target| Request {
        target: target.to_owned(),
        locale: if is_japanese { "ja" } else { FALLBACK },
    }))
}
