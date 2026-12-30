use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::*;

const WAIT: Duration = Duration::from_secs(10);
const EMAIL: &str = "person@example.com";
const API: &str = "https://api.viiiv.inurun.work";
const RELAY: &str = "https://relay.viiiv.inurun.work";
const REFRESH: &str = "refresh api";
const REFRESH_RELAY: &str = "refresh relay";
const CALL: &str = "/v1/anything";

type Form = HashMap<String, String>;

struct Request {
    path: String,
    token: Option<String>,
    body: String,
}

/// What happens to one request instead of an answer.
#[derive(Clone, Copy)]
enum Trouble {
    /// It is done, but nobody hears of it.
    Lost,
    /// The one before is still being done.
    Busy,
    Status(u16),
}

/// Answers a check of lines, given the path and the request.
type Checker = Box<dyn FnMut(&str, &Value) -> (u16, Value) + Send>;

/// What the servers know. Tokens carry the number of their issue.
struct Server {
    asked: Vec<String>,
    issued: usize,
    /// Refresh tokens that still work, and the client that each was made for.
    live: Vec<(String, String)>,
    /// The last refresh token that was used up, with the answer that is repeated for a while.
    used: Option<(String, Value)>,
    /// The access token that is accepted last.
    accepted: String,
    plan: &'static str,
    expires_in: u64,
    is_down: bool,
    needs_subscription: bool,
    troubles: Vec<Trouble>,
    /// The page that the browser was asked to open last.
    page: Option<Url>,
    checker: Option<Checker>,
}

type Shared = Arc<Mutex<Server>>;

fn refusal(status: u16, code: &str) -> (u16, Value) {
    let detail = "secret detail";
    (
        status,
        json!({ "error": code, "error_description": detail }),
    )
}

pub(crate) fn api_refusal(status: u16, code: &str) -> (u16, Value) {
    let error = json!({ "code": code, "message": "secret detail" });
    (status, json!({ "error": error }))
}

impl Server {
    fn issue(&mut self, client: &str) -> Value {
        self.issued += 1;
        let number = self.issued;
        self.live
            .push((format!("refresh-{number}"), client.to_owned()));
        self.accepted = format!("access-{number}");
        let created_at = "2026-01-01T00:00:00.000Z";
        json!({
            "access_token": self.accepted,
            "token_type": "Bearer",
            "expires_in": self.expires_in,
            "expires_at": 1,
            "refresh_token": format!("refresh-{number}"),
            "scope": "offline_access",
            "user": { "id": "1", "email": EMAIL, "plan": self.plan, "created_at": created_at },
        })
    }

    /// Nothing if the connection just ends.
    fn answer(&mut self, request: &Request) -> Option<(u16, Value)> {
        let form: Form = url::form_urlencoded::parse(request.body.as_bytes())
            .into_owned()
            .collect();
        let resources = request.body.matches("resource=").count();
        self.asked.push(match request.path.as_str() {
            TOKEN if form["grant_type"] == "refresh_token" && form["resource"] == API => {
                REFRESH.to_owned()
            }
            TOKEN if form["grant_type"] == "refresh_token" => REFRESH_RELAY.to_owned(),
            path => path.to_owned(),
        });
        if self.is_down {
            return Some((503, Value::Null));
        }
        let trouble = (!self.troubles.is_empty()).then(|| self.troubles.remove(0));
        match trouble {
            Some(Trouble::Busy) => return Some(refusal(400, "invalid_grant")),
            Some(Trouble::Status(status)) => return Some((status, json!({ "message": "a" }))),
            Some(Trouble::Lost) | None => {}
        }
        let answer = match request.path.as_str() {
            TOKEN => {
                assert_eq!(resources, 1);
                assert!(request.token.is_none());
                match form["grant_type"].as_str() {
                    "authorization_code" => self.exchange(&form),
                    "refresh_token" => self.refresh(&form),
                    grant => panic!("{grant}"),
                }
            }
            REVOKE => {
                assert_eq!(form["token_type_hint"], "refresh_token");
                let ended = (form["token"].clone(), form["client_id"].clone());
                self.live.retain(|live| *live != ended);
                (200, Value::Null)
            }
            CALL if request.token.as_ref() != Some(&self.accepted) => {
                api_refusal(401, "unauthorized")
            }
            CALL if self.needs_subscription => api_refusal(403, "subscription_required"),
            path if path.ends_with("/check") || path.ends_with("/extract") => {
                if request.token.as_ref() != Some(&self.accepted) {
                    return Some(api_refusal(401, "unauthorized"));
                }
                let body = serde_json::from_str(&request.body).unwrap();
                self.checker.as_mut().unwrap()(path, &body)
            }
            CALL => (200, serde_json::from_str(&request.body).unwrap()),
            path => panic!("{path}"),
        };
        (!matches!(trouble, Some(Trouble::Lost))).then_some(answer)
    }

    fn exchange(&mut self, form: &Form) -> (u16, Value) {
        let asked: Form = self
            .page
            .take()
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"]));
        assert_eq!(asked["code_challenge"], challenge);
        for same in ["client_id", "redirect_uri"] {
            assert_eq!(asked[same], form[same]);
        }
        assert_eq!(form["resource"], API);
        match form["code"].as_str() {
            "good" => (200, self.issue(&form["client_id"])),
            _ => refusal(400, "invalid_grant"),
        }
    }

    fn refresh(&mut self, form: &Form) -> (u16, Value) {
        assert!([API, RELAY].contains(&form["resource"].as_str()));
        let token = (form["refresh_token"].clone(), form["client_id"].clone());
        if let Some((used, answer)) = &self.used
            && *used == token.0
        {
            return (200, answer.clone());
        }
        let Some(at) = self.live.iter().position(|live| *live == token) else {
            self.live.clear();
            return refusal(400, "invalid_grant");
        };
        self.live.remove(at);
        let answer = self.issue(&token.1);
        self.used = Some((token.0, answer.clone()));
        (200, answer)
    }
}

fn receive(stream: &mut TcpStream) -> Option<Request> {
    let mut bytes = Vec::new();
    let mut part = [0; 4096];
    loop {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let header = |name: &str| {
                let mut lines = head.lines().filter_map(|line| line.split_once(": "));
                lines
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.to_owned())
            };
            let length = header("content-length").map_or(0, |length| length.parse().unwrap());
            if body.len() >= length {
                assert!(header("origin").is_none() && header("cookie").is_none());
                let token = header("authorization");
                return Some(Request {
                    path: head.split(' ').nth(1)?.to_owned(),
                    token: token.map(|token| token.strip_prefix("Bearer ").unwrap().to_owned()),
                    body: body.to_owned(),
                });
            }
        }
        match stream.read(&mut part).ok()? {
            0 => return None,
            length => bytes.extend_from_slice(&part[..length]),
        }
    }
}

fn serve() -> (String, Shared) {
    let server = Arc::new(Mutex::new(Server {
        asked: Vec::new(),
        issued: 0,
        live: Vec::new(),
        used: None,
        accepted: String::new(),
        plan: "free",
        expires_in: 900,
        is_down: false,
        needs_subscription: false,
        troubles: Vec::new(),
        page: None,
        checker: None,
    }));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let shared = server.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let Some(request) = receive(&mut stream) else {
                continue;
            };
            let Some((status, body)) = shared.lock().unwrap().answer(&request) else {
                continue;
            };
            let body = body.to_string();
            let length = body.len();
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nRetry-After: 60\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(format!("{head}{body}").as_bytes());
        }
    });
    (url, server)
}

pub(crate) struct Fixture {
    dir: TempDir,
    url: String,
    server: Shared,
    pub(crate) account: Arc<Account>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (url, server) = serve();
        let account = open(&dir, &url, &server);
        Self {
            dir,
            url,
            server,
            account,
        }
    }

    /// Signed in on this PC, with the first of all tokens.
    pub(crate) fn signed_in() -> Self {
        let fixture = Self::new();
        fixture.account.start_sign_in().unwrap();
        browse(&fixture.back("code=good"));
        fixture.until(|view| view["plan"] != "none");
        fixture.server().asked.clear();
        fixture
    }

    pub(crate) fn check_with(
        &self,
        checker: impl FnMut(&str, &Value) -> (u16, Value) + Send + 'static,
    ) {
        self.server().checker = Some(Box::new(checker));
    }

    /// Another viiiv on this PC.
    fn another(&self) -> Arc<Account> {
        open(&self.dir, &self.url, &self.server)
    }

    fn server(&self) -> MutexGuard<'_, Server> {
        self.server.lock().unwrap()
    }

    fn view(&self) -> Value {
        serde_json::to_value(self.account.view()).unwrap()
    }

    fn saved(&self) -> Option<String> {
        fs::read_to_string(self.dir.path().join("account.json")).ok()
    }

    /// Where the sign-in server sends the browser back to.
    fn back(&self, result: &str) -> String {
        back(self.server().page.as_ref().unwrap(), &self.url, result)
    }

    fn until(&self, is_done: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let view = self.view();
            if is_done(&view) {
                return view;
            }
            assert!(Instant::now() < deadline, "{view}");
            sleep(Duration::from_millis(5));
        }
    }

    fn token(&self) -> String {
        let token = self.account.token(Resource::Api);
        token.ok().unwrap().expose().to_owned()
    }

    fn renew(&self) -> Result<Token, NoToken> {
        let old = self.account.kept(Resource::Api);
        self.account.renew(Resource::Api, old.as_ref())
    }

    fn call(&self) -> Result<Value, NoToken> {
        self.account.call(CALL, &json!({ "a": 1 }))
    }
}

fn servers(url: &str) -> Servers<'_> {
    Servers {
        auth: url,
        api: url,
    }
}

fn open(dir: &TempDir, url: &str, server: &Shared) -> Arc<Account> {
    let server = server.clone();
    let browser = move |page: &str| {
        server.lock().unwrap().page = Some(Url::parse(page).unwrap());
        Ok(())
    };
    Account::open(dir.path(), servers(url), Box::new(browser)).unwrap()
}

fn back(page: &Url, issuer: &str, result: &str) -> String {
    let asked: Form = page.query_pairs().into_owned().collect();
    let issuer: String = url::form_urlencoded::byte_serialize(issuer.as_bytes()).collect();
    let (target, state) = (&asked["redirect_uri"], &asked["state"]);
    format!("{target}?{result}&state={state}&iss={issuer}")
}

fn shown(plan: &str) -> Value {
    json!({ "plan": plan, "email": EMAIL, "isSigningIn": false, "problem": null })
}

fn signed_out(problem: Option<&str>) -> Value {
    json!({ "plan": "none", "isSigningIn": false, "problem": problem })
}

fn browse(url: &str) -> String {
    let target = Url::parse(url).unwrap();
    let mut stream = TcpStream::connect(target.socket_addrs(|| None).unwrap()[0]).unwrap();
    let query = target.query().map_or(String::new(), |q| format!("?{q}"));
    let head = format!("GET {}{query} HTTP/1.1\r\nHost: a\r\n\r\n", target.path());
    stream.write_all(head.as_bytes()).unwrap();
    let mut page = String::new();
    stream.read_to_string(&mut page).unwrap();
    page
}

#[test]
fn the_browser_gets_a_page_that_asks_for_both_servers() {
    let fixture = Fixture::new();
    fixture.account.start_sign_in().unwrap();
    let page = fixture.server().page.clone().unwrap();
    assert!(
        page.as_str()
            .starts_with(&format!("{}/api/auth/oauth2/authorize?", fixture.url))
    );
    let resources = page.query_pairs().filter(|(key, _)| key == "resource");
    let resources: Vec<_> = resources.map(|(_, value)| value.into_owned()).collect();
    assert_eq!(resources, [API, RELAY]);
    let asked: Form = page.query_pairs().into_owned().collect();
    for (key, value) in [
        ("response_type", "code"),
        ("client_id", "viiiv-desktop"),
        ("scope", "offline_access"),
        ("code_challenge_method", "S256"),
    ] {
        assert_eq!(asked[key], value);
    }
    assert!(asked["redirect_uri"].starts_with("http://127.0.0.1:"));
    assert!(asked["redirect_uri"].ends_with("/callback"));
    assert_eq!(
        (asked["state"].len(), asked["code_challenge"].len()),
        (43, 43)
    );
    assert!(fixture.server().asked.is_empty());

    fixture.account.open_account_page().unwrap();
    let page = fixture.server().page.clone().unwrap();
    assert_eq!(page.as_str(), format!("{}/account", fixture.url));
}

#[test]
fn only_the_return_of_this_sign_in_signs_in_and_it_survives_a_restart() {
    let fixture = Fixture::new();
    assert_eq!(fixture.view(), signed_out(None));
    fixture.account.start_sign_in().unwrap();
    assert_eq!(fixture.view()["isSigningIn"], true);
    let good = fixture.back("code=good");
    let (callback, query) = good.split_once('?').unwrap();
    let base = callback.strip_suffix("/callback").unwrap();
    let (rest, issuer) = query.split_once("&iss=").unwrap();
    let (_, state) = rest.split_once("&state=").unwrap();
    let wrong = [
        format!("{callback}?code=good&state=other&iss={issuer}"),
        format!("{callback}?code=good&iss={issuer}"),
        format!("{callback}?state={state}&iss={issuer}"),
        format!("{callback}?code=good&state=other&state={state}&iss={issuer}"),
        format!("{callback}?error=access_denied&state=other&iss={issuer}"),
        format!("{callback}?code=good&state={state}"),
        format!("{callback}?code=good&state={state}&iss=https%3A%2F%2Fother.example"),
        format!("{callback}?code=good&state={state}&iss={issuer}%2F"),
        format!("{callback}?code=<script>alert(1)</script>&state=a&iss={issuer}"),
        format!("{base}/?{query}"),
        format!("{callback}/?{query}"),
    ];
    for wrong in &wrong {
        let page = browse(wrong);
        assert!(page.starts_with("HTTP/1.1 404 "), "{wrong}");
        assert!(!page.contains("script>"), "{page}");
        let pasted = fixture.account.finish_sign_in(wrong);
        assert_eq!(pasted.unwrap_err(), coded(WRONG_RETURN), "{wrong}");
    }
    let elsewhere = format!("http://127.0.0.1:1/callback?{query}");
    for wrong in [elsewhere.as_str(), "", "not a URL"] {
        let pasted = fixture.account.finish_sign_in(wrong);
        assert_eq!(pasted.unwrap_err(), coded(WRONG_RETURN), "{wrong}");
    }
    assert!(fixture.server().asked.is_empty());
    assert_eq!(fixture.view()["isSigningIn"], true);

    // A connection that is never used does not hold up the browser for long.
    let idle = TcpStream::connect(base.strip_prefix("http://").unwrap()).unwrap();
    let page = browse(&good);
    drop(idle);
    assert!(page.starts_with("HTTP/1.1 200 "), "{page}");
    assert!(page.contains("default-src 'none'"));
    assert!(!page.contains("good"));
    let view = fixture.until(|view| view["plan"] != "none");
    assert_eq!(view, shown("free"));
    let account = &fixture.account;
    assert_eq!(
        account.start_sign_in().unwrap_err(),
        coded(ALREADY_SIGNED_IN)
    );
    let again = account.start_sign_in_on_device();
    assert_eq!(again.unwrap_err(), coded(ALREADY_SIGNED_IN));

    let saved = fixture.saved().unwrap();
    assert!(saved.contains("refresh-1") && !saved.contains("access-1"));
    let opened = fixture.another();
    assert_eq!(opened.view(), account.view());
    assert!(opened.token(Resource::Api).unwrap().expose() == "access-2");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = fixture.dir.path().join("account.json");
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
}

#[test]
fn a_copied_url_does_the_same_as_the_browser_and_only_once() {
    let fixture = Fixture::new();
    let nothing = fixture
        .account
        .finish_sign_in("http://127.0.0.1:1/callback");
    assert_eq!(nothing.unwrap_err(), coded(CANCELED));
    fixture.account.start_sign_in().unwrap();
    let good = format!(" {}\n", fixture.back("code=good"));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let finished = fixture.account.finish_sign_in(&good);
                assert!(finished.is_ok() || finished.unwrap_err() == coded(ALREADY_SIGNED_IN));
            });
        }
    });
    assert_eq!(fixture.until(|view| view["plan"] != "none"), shown("free"));
    assert_eq!(fixture.server().asked, [TOKEN]);
}

#[test]
fn a_device_signs_in_with_its_own_browser_and_learns_no_secret() {
    let fixture = Fixture::new();
    let page = fixture.account.start_sign_in_on_device().unwrap();
    assert!(fixture.server().page.is_none(), "a browser opened here");
    let page = Url::parse(&page).unwrap();
    let verifier = {
        let state = fixture.account.state();
        state.sign_in.as_ref().unwrap().pending.verifier.clone()
    };
    assert!(!page.as_str().contains(&verifier));
    fixture.server().page = Some(page);
    let good = fixture.back("code=good");
    assert!(good.starts_with("work.inurun.viiiv:/oauth/callback?code=good&"));
    let other = good.replace("viiiv:/", "other:/");
    let refused = fixture.account.finish_sign_in(&other);
    assert_eq!(refused.unwrap_err(), coded(WRONG_RETURN));
    fixture.account.finish_sign_in(&good).unwrap();
    assert_eq!(fixture.view(), shown("free"));

    // The tokens belong to the client that the device signed in as.
    fixture.account.refresh().unwrap();
    assert_eq!(fixture.server().live[0].1, "viiiv-mobile");
    fixture.account.sign_out().unwrap();
    assert!(fixture.server().live.is_empty());
}

#[test]
fn a_sign_in_can_fail_be_denied_and_be_canceled() {
    let fixture = Fixture::new();
    for (result, problem) in [
        ("error=access_denied", DENIED),
        ("error=server_error", FAILED),
        ("code=unknown", "invalid_grant"),
    ] {
        fixture.account.start_sign_in().unwrap();
        browse(&fixture.back(result));
        let view = fixture.until(|view| view["isSigningIn"] == false);
        assert_eq!(view, signed_out(Some(problem)));
    }

    // A code that may have been used is never sent again.
    fixture.server().asked.clear();
    fixture.server().troubles = vec![Trouble::Lost];
    fixture.account.start_sign_in().unwrap();
    let back = fixture.back("code=good");
    assert_eq!(
        fixture.account.finish_sign_in(&back).unwrap_err(),
        coded("offline")
    );
    assert_eq!(fixture.server().asked, [TOKEN]);
    assert_eq!(fixture.view(), signed_out(Some("offline")));

    fixture.account.start_sign_in().unwrap();
    let address = fixture.back("code=good");
    let address = address.strip_prefix("http://").unwrap();
    let address = address.split('/').next().unwrap();
    fixture.account.cancel_sign_in();
    assert_eq!(fixture.view(), signed_out(None));
    let deadline = Instant::now() + WAIT;
    while TcpStream::connect(address).is_ok() {
        assert!(Instant::now() < deadline, "still listening");
        sleep(Duration::from_millis(5));
    }
    assert_eq!(fixture.view(), signed_out(None));

    let refuse: Browser = Box::new(|_| Err(io::ErrorKind::NotFound.into()));
    let blind = Account::open(fixture.dir.path(), servers(&fixture.url), refuse).unwrap();
    assert_eq!(blind.start_sign_in().unwrap_err(), coded(NO_BROWSER));
    assert_eq!(blind.open_account_page().unwrap_err(), coded(NO_BROWSER));
}

#[test]
fn a_sign_in_that_was_given_up_leaves_no_session() {
    let fixture = Fixture::new();
    fixture.account.start_sign_in_on_device().unwrap();
    let issued = fixture.server().issue("viiiv-mobile");
    let attempt = fixture.account.state().attempt;
    fixture.account.cancel_sign_in();
    let issued = serde_json::from_value(issued).unwrap();
    let accepted = fixture.account.accept(attempt, Client::Mobile, issued);
    assert_eq!(accepted.unwrap_err(), coded(CANCELED));
    assert!(fixture.server().live.is_empty());
    assert!(fixture.saved().is_none());
    assert_eq!(fixture.view(), signed_out(None));
}

#[test]
fn a_damaged_file_and_an_unknown_plan_do_no_harm() {
    let fixture = Fixture::signed_in();
    let saved = fixture.saved().unwrap();
    let file = fixture.dir.path().join("account.json");
    fs::write(&file, saved.replace("\"free\"", "\"team\"")).unwrap();
    let opened = fixture.another().view();
    assert_eq!(serde_json::to_value(opened).unwrap(), shown("free"));
    for damaged in ["{".to_owned(), saved.replace("viiiv-desktop", "other")] {
        fs::write(&file, damaged).unwrap();
        let opened = fixture.another().view();
        assert_eq!(serde_json::to_value(opened).unwrap(), signed_out(None));
    }
}

#[test]
fn a_token_is_renewed_once_however_many_ask() {
    let fixture = Fixture::signed_in();
    let old = fixture.account.kept(Resource::Api);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let renewed = fixture.account.renew(Resource::Api, old.as_ref());
                assert!(renewed.unwrap().expose() == "access-2");
            });
        }
    });
    assert_eq!(fixture.server().asked, [REFRESH]);

    // Another viiiv on this PC uses up the refresh token, and neither goes back to an old one.
    let other = fixture.another();
    assert!(other.token(Resource::Api).unwrap().expose() == "access-3");
    assert!(fixture.renew().unwrap().expose() == "access-4");
    assert!(other.relay_token().unwrap().expose() == "access-5");

    fixture.server().expires_in = 30;
    fixture.renew().unwrap();
    fixture.server().asked.clear();
    assert_eq!(fixture.token(), "access-7", "about to expire");
    assert_eq!(fixture.server().asked, [REFRESH]);
}

#[test]
fn the_relay_gets_its_own_token_that_is_kept_until_it_is_refused_or_expires() {
    let fixture = Fixture::new();
    assert!(fixture.account.relay_token().err() == Some(NoToken::SignedOut));
    let fixture = Fixture::signed_in();
    let account = &fixture.account;
    let first = account.relay_token().unwrap();
    assert!(first.expose() == "access-2" && account.relay_token().unwrap() == first);
    assert_eq!(fixture.token(), "access-1");
    assert_eq!(fixture.server().asked, [REFRESH_RELAY]);
    let saved = fixture.saved().unwrap();
    assert!(saved.contains("refresh-2") && !saved.contains("access-2"));

    account.drop_relay_token(&first);
    let second = account.relay_token().unwrap();
    assert!(second.expose() == "access-3");
    account.drop_relay_token(&first);
    assert!(account.relay_token().unwrap() == second);

    account.sign_out().unwrap();
    assert!(account.relay_token().err() == Some(NoToken::SignedOut));
}

#[test]
fn a_refresh_whose_answer_was_lost_is_sent_again_until_the_cloud_repeats_it() {
    let fixture = Fixture::signed_in();
    fixture.server().troubles = vec![Trouble::Lost, Trouble::Busy, Trouble::Busy];
    assert!(fixture.renew().unwrap().expose() == "access-2");
    assert_eq!(fixture.server().asked, [REFRESH; 4]);
    assert_eq!(fixture.server().live.len(), 1);
    assert_eq!(fixture.view(), shown("free"));

    fixture.server().troubles = vec![Trouble::Status(502), Trouble::Status(429)];
    let limited = fixture.renew();
    let reason = NoToken::Unavailable("rate_limited".to_owned());
    assert!(limited.err() == Some(reason));
    assert_eq!(fixture.view(), shown("free"));
}

#[test]
fn a_refresh_that_stays_refused_ends_the_session_after_the_limit() {
    let fixture = Fixture::signed_in();
    fixture.server().troubles = [vec![Trouble::Lost], vec![Trouble::Busy; 100]].concat();
    let start = Instant::now();
    assert!(fixture.renew().err() == Some(NoToken::SignedOut));
    let spent = start.elapsed();
    assert!(spent > RESEND_LIMIT / 2 && spent < WAIT, "{spent:?}");
    assert_eq!(fixture.view(), signed_out(Some(SESSION_ENDED)));
}

#[test]
fn only_the_cloud_ends_a_session() {
    let fixture = Fixture::signed_in();
    fixture.server().is_down = true;
    let reason = NoToken::Unavailable("unexpected_response".to_owned());
    assert!(fixture.renew().err() == Some(reason));
    assert_eq!(fixture.view(), shown("free"));

    fixture.server().is_down = false;
    fixture.server().asked.clear();
    fixture.server().live.clear();
    assert!(fixture.renew().err() == Some(NoToken::SignedOut));
    assert_eq!(fixture.server().asked, [REFRESH], "nothing was lost");
    assert_eq!(fixture.view(), signed_out(Some(SESSION_ENDED)));
    assert!(fixture.saved().is_none());
    assert!(fixture.account.token(Resource::Api).err() == Some(NoToken::SignedOut));

    let fixture = Fixture::signed_in();
    let nowhere = servers("http://127.0.0.1:1");
    let offline = Account::open(fixture.dir.path(), nowhere, Box::new(|_| Ok(()))).unwrap();
    let reason = NoToken::Unavailable("offline".to_owned());
    assert!(offline.token(Resource::Api).err() == Some(reason));
    // Not measured in time, because Windows takes seconds to refuse a connection.
    let failure = offline.cloud.auth(TOKEN, &[]).unwrap_err();
    assert_eq!(failure, Failure::Offline);
    assert!(!failure.leaves_doubt(), "nothing was sent");
}

#[test]
fn the_cloud_is_left_alone_for_as_long_as_it_asks() {
    let fixture = Fixture::signed_in();
    fixture.server().troubles = vec![Trouble::Status(429)];
    let reason = NoToken::Unavailable("rate_limited".to_owned());
    for _ in 0..3 {
        assert!(fixture.renew().err() == Some(reason.clone()));
    }
    assert_eq!(fixture.server().asked, [REFRESH]);
    assert_eq!(fixture.view(), shown("free"));
}

#[test]
fn a_new_plan_arrives_with_a_new_token() {
    let fixture = Fixture::signed_in();
    fixture.server().plan = "pro";
    fixture.account.refresh().unwrap();
    assert_eq!(fixture.view(), shown("pro"));
    assert_eq!(fixture.token(), "access-2");
    assert_eq!(fixture.server().asked, [REFRESH]);
}

#[test]
fn a_call_is_repeated_once_with_a_new_token() {
    let fixture = Fixture::signed_in();
    assert_eq!(fixture.call().unwrap(), json!({ "a": 1 }));
    assert_eq!(fixture.server().asked, [CALL]);

    fixture.server().asked.clear();
    fixture.server().accepted = "another".to_owned();
    assert_eq!(fixture.call().unwrap(), json!({ "a": 1 }));
    assert_eq!(fixture.server().asked, [CALL, REFRESH, CALL]);

    fixture.server().asked.clear();
    fixture.server().plan = "pro";
    fixture.server().needs_subscription = true;
    let reason = NoToken::Unavailable("subscription_required".to_owned());
    assert_eq!(fixture.call().unwrap_err(), reason);
    assert_eq!(fixture.view(), shown("free"));
    // The API has just said the same about a new token.
    assert_eq!(fixture.call().unwrap_err(), reason);
    assert_eq!(fixture.server().asked, [CALL, REFRESH, CALL, CALL]);

    fixture.server().needs_subscription = false;
    fixture.account.refresh().unwrap();
    assert_eq!(fixture.view(), shown("pro"));
    fixture.call().unwrap();
}

#[test]
fn signing_out_forgets_everything_even_offline() {
    let fixture = Fixture::signed_in();
    fixture.account.sign_out().unwrap();
    assert_eq!(fixture.view(), signed_out(None));
    assert!(fixture.saved().is_none());
    assert!(fixture.server().live.is_empty());
    assert_eq!(fixture.server().asked, [REVOKE]);
    assert_eq!(fixture.account.refresh().unwrap_err(), coded(SIGNED_OUT));

    let fixture = Fixture::signed_in();
    fixture.server().is_down = true;
    fixture.account.sign_out().unwrap();
    assert!(fixture.saved().is_none());
    assert_eq!(fixture.another().view(), fixture.account.view());
}

#[cfg(unix)]
#[test]
fn a_renewed_session_that_cannot_be_saved_is_kept_and_saved_later() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::signed_in();
    let allow = |mode| {
        let mode = fs::Permissions::from_mode(mode);
        fs::set_permissions(fixture.dir.path(), mode).unwrap();
    };
    fixture.renew().unwrap();
    let saved = fixture.saved();

    allow(0o500);
    fixture.renew().unwrap();
    let kept = fixture.renew().unwrap();
    allow(0o700);
    assert!(kept.expose() == "access-4");
    assert!(fixture.saved() == saved);
    assert_eq!(fixture.view()["plan"], "free");
    assert_eq!(fixture.view()["problem"], NOT_SAVED);

    assert!(fixture.renew().unwrap().expose() == "access-5");
    assert_eq!(fixture.view(), shown("free"));
    assert!(fixture.saved().unwrap().contains("refresh-5"));

    allow(0o500);
    fixture.renew().unwrap();
    allow(0o700);
    fixture.account.sign_out().unwrap();
    assert!(
        fixture.server().live.is_empty(),
        "the kept session lives on"
    );
}

#[test]
fn a_file_that_cannot_be_read_starts_signed_out_and_says_so() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.dir.path().join("account.json")).unwrap();
    let opened = fixture.another();
    let view = serde_json::to_value(opened.view()).unwrap();
    assert_eq!(view, signed_out(Some(NOT_READABLE)));
    assert!(opened.token(Resource::Api).err() == Some(NoToken::SignedOut));
}
