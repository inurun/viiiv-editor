use std::sync::Arc;
use std::time::Duration;

use ureq::tls::TlsConfig;
use url::{Host, Url};

use crate::error::{Error, Result};
use crate::text::Text;
use crate::texts;

const MAX_REDIRECTS: usize = 5;

/// Where the Host itself may ask: `https` on another PC.
/// Only a server for development may be on this PC. What it names may be there too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address(Url);

impl Address {
    pub fn parse(text: &str) -> Result<Self> {
        Self::check(url_of(text)?, false)
    }

    /// Also accepts `http` on this PC.
    pub fn parse_for_development(text: &str) -> Result<Self> {
        Self::check(url_of(text)?, true)
    }

    pub fn is_for_development(&self) -> bool {
        self.0.scheme() == "http"
    }

    /// Where `reference` leads from here. No server elsewhere can point the Host at this PC.
    pub(crate) fn follow(&self, reference: &str) -> Result<Self> {
        let url = self
            .0
            .join(reference)
            .map_err(|_| Error::Download(texts::not_a_url()))?;
        Self::check(url, self.is_for_development())
    }

    fn check(url: Url, is_for_development: bool) -> Result<Self> {
        let is_here = match url.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback() || ip.is_unspecified(),
            Some(Host::Ipv6(ip)) => {
                let ip = ip.to_canonical();
                ip.is_loopback() || ip.is_unspecified()
            }
            Some(Host::Domain(name)) => {
                let name = name.trim_end_matches('.');
                name == "localhost" || name.ends_with(".localhost")
            }
            None => false,
        };
        match url.scheme() {
            "http" if is_for_development && is_here => {}
            "https" if !is_here => {}
            "https" => return Err(Error::Download(texts::on_this_pc())),
            _ => return Err(Error::Download(texts::not_https())),
        }
        if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
            return Err(Error::Download(texts::unsafe_address()));
        }
        Ok(Self(url))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Where the signature of the file at this address is.
    pub(crate) fn signature(&self) -> Result<Self> {
        let mut url = self.0.clone();
        url.set_path(&format!("{}.sig", url.path()));
        Self::check(url, self.is_for_development())
    }

    pub(crate) fn names_wasm(&self) -> bool {
        self.0.path().ends_with(".wasm")
    }

    /// Checks every redirect like the address itself.
    pub(crate) fn fetch(&self, max_bytes: u64, limit: Duration) -> Result<Vec<u8>> {
        let failed = |error: ureq::Error| match error {
            ureq::Error::BodyExceedsLimit(_) => Error::Download(texts::download_too_large()),
            error => Error::Download(error.into()),
        };
        let agent = agent(limit);
        let mut address = self.clone();
        for _ in 0..=MAX_REDIRECTS {
            let mut response = agent.get(address.0.as_str()).call().map_err(failed)?;
            let status = response.status();
            if status.is_redirection() {
                let location = response.headers().get("location");
                let location = location.and_then(|location| location.to_str().ok());
                address = address
                    .follow(location.ok_or_else(|| Error::Download(texts::no_location()))?)?;
                continue;
            }
            if status.as_u16() == 404 {
                return Err(Error::Download(texts::not_published()));
            }
            if !status.is_success() {
                return Err(Error::Download(Text::Plain(status.to_string())));
            }
            let body = response.body_mut().with_config().limit(max_bytes);
            return body.read_to_vec().map_err(failed);
        }
        Err(Error::Download(texts::too_many_redirects()))
    }
}

/// Sends the requests of the Host itself. Neither a proxy nor a redirect leads them elsewhere.
pub fn agent(limit: Duration) -> ureq::Agent {
    #[allow(
        deprecated,
        reason = "the relay connection uses ring as well, and the other provider needs a C toolchain"
    )]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = TlsConfig::builder().unversioned_rustls_crypto_provider(provider);
    let config = ureq::Agent::config_builder()
        .tls_config(tls.build())
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(limit))
        .user_agent("viiiv")
        .build();
    ureq::Agent::new_with_config(config)
}

fn url_of(text: &str) -> Result<Url> {
    Url::parse(text.trim()).map_err(|_| Error::Download(texts::not_a_url()))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(5);

    /// Answers one request per response.
    fn serve(responses: Vec<String>) -> Address {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/a", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                assert!(stream.read(&mut [0; 4096]).unwrap() > 0);
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        Address::parse_for_development(&address).unwrap()
    }

    fn redirect(location: &str) -> String {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    fn ok(body: &str) -> String {
        let length = body.len();
        format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
    }

    #[test]
    fn only_https_is_accepted_and_this_pc_only_for_development() {
        let https = "https://example.com/a.wasm";
        assert!(Address::parse(https).is_ok());
        assert!(Address::parse_for_development(https).is_ok());
        for address in ["http://127.0.0.1:1/a", "http://[::1]:1/a"] {
            assert!(Address::parse(address).is_err(), "{address}");
            assert!(Address::parse_for_development(address).is_ok(), "{address}");
        }
        for address in [
            "",
            "a.wasm",
            "http://example.com/a.wasm",
            "https://localhost:1/a",
            "https://a.localhost./a",
            "https://127.0.0.1:1/a",
            "https://0.0.0.0:1/a",
            "https://[::1]:1/a",
            "https://[::ffff:127.0.0.1]:1/a",
            "http://192.168.0.2/a",
            "http://127.0.0.1.example.com/a",
            "file:///etc/passwd",
            "ftp://example.com/a",
            "data:,a",
            "https://user:pass@example.com/a",
            "https://user@example.com/a",
            "https://example.com/a#b",
        ] {
            assert!(Address::parse(address).is_err(), "{address}");
            let parsed = Address::parse_for_development(address);
            assert!(parsed.is_err(), "{address}");
        }
    }

    #[test]
    fn https_never_leads_to_this_pc() {
        let https = Address::parse("https://example.com/a/plugins.json").unwrap();
        let next = https.follow("b.wasm").unwrap();
        assert_eq!(next.0.as_str(), "https://example.com/a/b.wasm");
        assert!(https.follow("https://other.example/b").is_ok());
        for reference in [
            "http://127.0.0.1:1/b",
            "https://127.0.0.1:1/b",
            "http://example.com/b",
            "file:///b",
        ] {
            assert!(https.follow(reference).is_err(), "{reference}");
        }
    }

    #[test]
    fn every_redirect_is_checked() {
        let address = serve(vec![redirect("/b"), ok("body")]);
        assert_eq!(address.fetch(4, LIMIT).unwrap(), b"body");
        for location in ["http://192.0.2.1/b", "file:///etc/passwd", "ftp://a/b"] {
            let error = serve(vec![redirect(location)]).fetch(4, LIMIT);
            assert!(error.unwrap_err().to_string().contains("refused"));
        }
        let endless = serve(vec![redirect("/a"); MAX_REDIRECTS + 1]);
        let error = endless.fetch(4, LIMIT).unwrap_err();
        assert!(error.to_string().contains("too many"), "{error}");
    }

    #[test]
    fn a_body_that_is_too_large_or_cut_or_missing_is_an_error() {
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\n12345\r\n0\r\n\r\n";
        for response in [
            ok("12345"),
            chunked.to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n12".to_owned(),
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 500 Oops\r\nContent-Length: 0\r\n\r\n".to_owned(),
        ] {
            let error = serve(vec![response.clone()]).fetch(4, LIMIT);
            assert!(matches!(error, Err(Error::Download(_))), "{response}");
        }
    }
}
