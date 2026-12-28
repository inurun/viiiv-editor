use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

use tempfile::TempDir;
use url::Url;

use super::*;

const WAIT: Duration = Duration::from_secs(10);
const EMAIL: &str = "person@example.com";

struct Request {
    path: String,
    token: Option<String>,
    body: Value,
}

/// What the cloud knows. Tokens carry the number of their issue.
struct Server {
    asked: Vec<String>,
    issued: usize,
    /// Refresh tokens that still work.
    live: Vec<String>,
    /// The access token that is accepted last.
    accepted: String,
    plan: &'static str,
    expires_in: u64,
    is_down: bool,
    google: Option<Value>,
    needs_subscription: bool,
    /// Every challenge that was sent and does still work.
    challenges: Vec<String>,
    passes: usize,
}

type Shared = Arc<Mutex<Server>>;

fn refusal(status: u16, code: &str) -> (u16, Value) {
    let error = json!({ "code": code, "message": "secret detail" });
    (status, json!({ "error": error }))
}

impl Server {
    fn issue(&mut self) -> (u16, Value) {
        self.issued += 1;
        let number = self.issued;
        self.live.push(format!("refresh-{number}"));
        self.accepted = format!("access-{number}");
        let answer = json!({
            "access_token": self.accepted,
            "token_type": "Bearer",
            "expires_in": self.expires_in,
            "refresh_token": format!("refresh-{number}"),
            "refresh_expires_in": 5_184_000,
            "user": self.user(),
        });
        (200, answer)
    }

    fn user(&self) -> Value {
        let created_at = "2026-01-01T00:00:00.000Z";
        json!({ "id": "1", "email": EMAIL, "plan": self.plan, "created_at": created_at })
    }

    fn answer(&mut self, request: &Request) -> (u16, Value) {
        self.asked.push(request.path.clone());
        if self.is_down {
            return refusal(503, "auth_not_configured");
        }
        let body = &request.body;
        match request.path.as_str() {
            "/v1/auth/email/start" if body["email"] == EMAIL => {
                let challenge = format!("challenge-{}", self.asked.len());
                self.challenges.push(challenge.clone());
                let answer =
                    json!({ "status": "sent", "challenge_id": challenge, "expires_in": 600 });
                (200, answer)
            }
            "/v1/auth/email/start" => refusal(422, "invalid_email"),
            "/v1/auth/email/verify" => {
                assert!(body["email"].is_null());
                let sent = (self.challenges.iter()).position(|sent| body["challenge_id"] == **sent);
                match sent.filter(|_| body["code"] == "012345") {
                    Some(at) => {
                        self.challenges.remove(at);
                        self.issue()
                    }
                    None => refusal(401, "invalid_code"),
                }
            }
            "/v1/auth/google/start" => {
                assert_eq!(body["code_challenge_method"], "S256");
                self.google = Some(body.clone());
                let url = "http://127.0.0.1:1/authorize?a=b";
                let answer =
                    json!({ "authorization_url": url, "state": "state+1", "expires_in": 600 });
                (200, answer)
            }
            "/v1/auth/google/exchange" => {
                let start = self.google.take().unwrap();
                let verifier = body["code_verifier"].as_str().unwrap();
                let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier));
                assert_eq!(start["code_challenge"], challenge.as_str());
                assert_eq!(start["redirect_uri"], body["redirect_uri"]);
                assert_eq!(body["state"], "state+1");
                match body["code"].as_str().unwrap() {
                    "good" => self.issue(),
                    _ => refusal(409, "email_sign_in_required"),
                }
            }
            "/v1/auth/refresh" => {
                let token = body["refresh_token"].as_str().unwrap();
                let live = self.live.iter().position(|live| live == token);
                match live {
                    Some(at) => {
                        self.live.remove(at);
                        self.issue()
                    }
                    None => {
                        self.live.clear();
                        refusal(401, "refresh_token_reused")
                    }
                }
            }
            "/v1/auth/logout" => {
                self.live.retain(|live| body["refresh_token"] != *live);
                (200, json!({ "status": "logged_out" }))
            }
            "/v1/auth/me" | "/v1/auth/relay-token" | "/v1/auth/logout-all"
                if request.token.as_ref() != Some(&self.accepted) =>
            {
                refusal(401, "unauthorized")
            }
            "/v1/auth/relay-token" => {
                self.passes += 1;
                let token = format!("relay-{}", self.passes);
                let answer = json!({ "relay_token": token, "token_type": "Bearer", "expires_in": self.expires_in });
                (200, answer)
            }
            "/v1/auth/logout-all" => {
                self.live.clear();
                (200, json!({ "status": "logged_out" }))
            }
            "/v1/auth/me" if self.needs_subscription => refusal(403, "subscription_required"),
            "/v1/auth/me" => (200, self.user()),
            path => panic!("{path}"),
        }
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
                let token = header("authorization");
                return Some(Request {
                    path: head.split(' ').nth(1)?.to_owned(),
                    token: token.map(|token| token.strip_prefix("Bearer ").unwrap().to_owned()),
                    body: serde_json::from_str(body).unwrap_or_default(),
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
        accepted: String::new(),
        plan: "free",
        expires_in: 900,
        is_down: false,
        google: None,
        needs_subscription: false,
        challenges: Vec::new(),
        passes: 0,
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
            let (status, body) = shared.lock().unwrap().answer(&request);
            let body = body.to_string();
            let length = body.len();
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(format!("{head}{body}").as_bytes());
        }
    });
    (url, server)
}

struct Fixture {
    dir: TempDir,
    url: String,
    server: Shared,
    account: Arc<Account>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (url, server) = serve();
        let account = open(&dir, &url);
        Self {
            dir,
            url,
            server,
            account,
        }
    }

    fn signed_in() -> Self {
        let fixture = Self::new();
        fixture.account.start_email(EMAIL).unwrap();
        fixture.account.verify_email("012345").unwrap();
        fixture.server().asked.clear();
        fixture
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

    /// Where the browser is sent back to.
    fn callback(&self) -> String {
        let server = self.server();
        let start = server.google.as_ref().unwrap();
        start["redirect_uri"].as_str().unwrap().to_owned()
    }

    fn until(&self, is_done: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let view = self.view();
            if is_done(&view) {
                return view;
            }
            assert!(Instant::now() < deadline, "{view}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn open(dir: &TempDir, url: &str) -> Arc<Account> {
    Account::open(dir.path(), url, Box::new(|_| Ok(()))).unwrap()
}

fn shown(plan: &str) -> Value {
    json!({ "plan": plan, "email": EMAIL, "signIn": null, "problem": null })
}

fn signed_out(problem: Option<&str>) -> Value {
    json!({ "plan": "none", "signIn": null, "problem": problem })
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
fn a_code_from_an_email_signs_in_and_survives_a_restart() {
    let fixture = Fixture::new();
    let account = &fixture.account;
    assert_eq!(fixture.view(), signed_out(None));
    assert_eq!(account.verify_email("012345").unwrap_err(), CANCELED);
    assert_eq!(account.start_email("nobody").unwrap_err(), "invalid_email");
    account.start_email(&format!(" {EMAIL} ")).unwrap();
    assert_eq!(
        fixture.view()["signIn"],
        json!({ "type": "code", "email": EMAIL })
    );

    fixture.server().asked.clear();
    assert_eq!(account.verify_email("12345").unwrap_err(), INVALID_CODE);
    assert!(fixture.server().asked.is_empty(), "a try was wasted");
    assert_eq!(account.verify_email("999999").unwrap_err(), INVALID_CODE);
    assert_eq!(account.verify_email(" ０１２ 345\n"), Ok(()));
    assert_eq!(fixture.view(), shown("free"));
    assert_eq!(account.start_email(EMAIL).unwrap_err(), ALREADY_SIGNED_IN);
    assert_eq!(account.start_google().unwrap_err(), ALREADY_SIGNED_IN);

    let opened = open(&fixture.dir, &fixture.url);
    assert_eq!(opened.view(), account.view());
    assert!(opened.token().unwrap().expose() == "access-1");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = fixture.dir.path().join("account.json");
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
}

#[test]
fn a_code_counts_only_for_the_challenge_that_was_sent_last() {
    let fixture = Fixture::new();
    let account = &fixture.account;
    account.start_email(EMAIL).unwrap();
    account.start_email(EMAIL).unwrap();
    let last = fixture.server().challenges.pop().unwrap();
    assert_eq!(account.verify_email("012345").unwrap_err(), INVALID_CODE);
    // Another person who asks for a code to the same address does not get in the way.
    fixture.server().challenges = vec![last, "of-another-person".to_owned()];
    account.verify_email("012345").unwrap();
    assert_eq!(fixture.server().challenges, ["of-another-person"]);
    assert_eq!(fixture.view(), shown("free"));
}

#[test]
fn a_damaged_file_and_an_unknown_plan_do_no_harm() {
    let fixture = Fixture::signed_in();
    let saved = fixture.saved().unwrap();
    let file = fixture.dir.path().join("account.json");
    fs::write(&file, saved.replace("\"free\"", "\"team\"")).unwrap();
    let opened = open(&fixture.dir, &fixture.url);
    assert_eq!(serde_json::to_value(opened.view()).unwrap(), shown("free"));
    fs::write(&file, "{").unwrap();
    let damaged = open(&fixture.dir, &fixture.url).view();
    assert_eq!(serde_json::to_value(damaged).unwrap(), signed_out(None));
}

#[test]
fn google_signs_in_only_with_the_state_of_this_sign_in() {
    let fixture = Fixture::new();
    fixture.account.start_google().unwrap();
    assert_eq!(fixture.view()["signIn"], json!({ "type": "google" }));
    let callback = fixture.callback();
    assert!(callback.starts_with("http://127.0.0.1:"));
    let base = callback.strip_suffix("/callback").unwrap();
    for wrong in [
        format!("{callback}?state=other&code=good"),
        format!("{callback}?code=good"),
        format!("{callback}?state=state%2B1"),
        format!("{callback}?state=other&state=state%2B1&code=good"),
        format!("{callback}?state=other&error=access_denied"),
        format!("{callback}?state=<script>alert(1)</script>&code=good"),
        format!("{base}/?state=state%2B1&code=good"),
    ] {
        let page = browse(&wrong);
        assert!(page.starts_with("HTTP/1.1 404 "), "{wrong}");
        assert!(!page.contains("script>"), "{page}");
    }
    // A connection that is never used does not hold up the browser for long.
    let idle = TcpStream::connect(base.strip_prefix("http://").unwrap()).unwrap();
    let page = browse(&format!("{callback}?state=state%2B1&code=good&scope=email"));
    drop(idle);
    assert!(page.starts_with("HTTP/1.1 200 "), "{page}");
    assert!(page.contains("default-src 'none'"));
    assert!(!page.contains("good"));
    let view = fixture.until(|view| view["plan"] != "none");
    assert_eq!(view, shown("free"));
}

#[test]
fn google_can_fail_be_denied_and_be_canceled() {
    let fixture = Fixture::new();
    for (query, problem) in [
        ("error=access_denied", GOOGLE_DENIED),
        ("code=unknown", "email_sign_in_required"),
    ] {
        fixture.account.start_google().unwrap();
        browse(&format!("{}?state=state%2B1&{query}", fixture.callback()));
        let view = fixture.until(|view| view["signIn"].is_null());
        assert_eq!(view, signed_out(Some(problem)));
    }

    fixture.account.start_google().unwrap();
    let address = fixture.callback();
    let address = address.strip_prefix("http://").unwrap();
    let address = address.strip_suffix("/callback").unwrap();
    fixture.account.cancel_sign_in();
    assert_eq!(fixture.view(), signed_out(None));
    let deadline = Instant::now() + WAIT;
    while TcpStream::connect(address).is_ok() {
        assert!(Instant::now() < deadline, "still listening");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(fixture.view(), signed_out(None));

    let refuse: Browser = Box::new(|_| Err(io::ErrorKind::NotFound.into()));
    let blind = Account::open(fixture.dir.path(), &fixture.url, refuse).unwrap();
    assert_eq!(blind.start_google().unwrap_err(), NO_BROWSER);
}

#[test]
fn a_sign_in_that_was_given_up_leaves_no_session() {
    let fixture = Fixture::new();
    fixture.account.start_email(EMAIL).unwrap();
    let (_, issued) = fixture.server().issue();
    let attempt = fixture.account.state().attempt;
    fixture.account.cancel_sign_in();
    let issued = serde_json::from_value(issued).unwrap();
    let accepted = fixture.account.accept(attempt, issued);
    assert_eq!(accepted.unwrap_err(), CANCELED);
    assert!(fixture.server().live.is_empty());
    assert!(fixture.saved().is_none());
    assert_eq!(fixture.view(), signed_out(None));
}

#[test]
fn a_token_is_renewed_once_however_many_ask() {
    let fixture = Fixture::signed_in();
    let old = fixture.account.token().unwrap();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| assert!(fixture.account.renew(&old).unwrap().expose() == "access-2"));
        }
    });
    // Another viiiv on this PC has the token from before.
    let other = open(&fixture.dir, &fixture.url);
    let current = fixture.account.token().unwrap();
    assert!(fixture.account.renew(&current).unwrap().expose() == "access-3");
    assert!(other.renew(&current).unwrap().expose() == "access-3");
    assert_eq!(
        fixture.server().asked,
        ["/v1/auth/refresh", "/v1/auth/refresh"]
    );

    fixture.server().expires_in = 30;
    let current = fixture.account.token().unwrap();
    fixture.account.renew(&current).unwrap();
    fixture.server().asked.clear();
    assert!(fixture.account.token().unwrap().expose() == "access-5");
    assert_eq!(fixture.server().asked, ["/v1/auth/refresh"]);
}

#[test]
fn a_token_for_the_relay_is_kept_until_it_is_refused_or_expires() {
    let fixture = Fixture::new();
    let account = &fixture.account;
    assert!(account.relay_token().err() == Some(NoToken::SignedOut));
    account.start_email(EMAIL).unwrap();
    account.verify_email("012345").unwrap();
    let first = account.relay_token().unwrap();
    assert!(first.expose() == "relay-1" && account.relay_token().unwrap() == first);
    assert!(!fixture.saved().unwrap().contains("relay-1"));

    account.drop_relay_token(&first);
    let second = account.relay_token().unwrap();
    assert!(second.expose() == "relay-2");
    account.drop_relay_token(&first);
    assert!(account.relay_token().unwrap() == second);

    // The cloud does not know the token of this PC anymore, but renews it.
    account.drop_relay_token(&second);
    fixture.server().accepted = "another".to_owned();
    fixture.server().expires_in = 30;
    fixture.server().asked.clear();
    assert!(account.relay_token().unwrap().expose() == "relay-3");
    let renewed = [
        "/v1/auth/relay-token",
        "/v1/auth/refresh",
        "/v1/auth/relay-token",
    ];
    assert_eq!(fixture.server().asked, renewed);
    assert!(
        account.relay_token().unwrap().expose() == "relay-4",
        "about to expire"
    );

    account.sign_out().unwrap();
    assert!(account.relay_token().err() == Some(NoToken::SignedOut));
}

#[test]
fn only_the_cloud_ends_a_session() {
    let fixture = Fixture::signed_in();
    let token = fixture.account.token().unwrap();
    fixture.server().is_down = true;
    let reason = NoToken::Unavailable("auth_not_configured".to_owned());
    assert!(fixture.account.renew(&token).err() == Some(reason));
    assert_eq!(fixture.view(), shown("free"));

    fixture.server().is_down = false;
    fixture.server().live.clear();
    assert!(fixture.account.renew(&token).err() == Some(NoToken::SignedOut));
    assert_eq!(fixture.view(), signed_out(Some(SESSION_ENDED)));
    assert!(fixture.saved().is_none());
    assert!(fixture.account.token().err() == Some(NoToken::SignedOut));

    let dir = tempfile::tempdir().unwrap();
    let offline = open(&dir, "http://127.0.0.1:1");
    assert_eq!(offline.start_email(EMAIL).unwrap_err(), "offline");
}

#[test]
fn a_new_plan_arrives_with_a_new_token() {
    let fixture = Fixture::signed_in();
    fixture.account.refresh().unwrap();
    assert_eq!(fixture.server().asked, ["/v1/auth/me"]);

    fixture.server().plan = "pro";
    fixture.account.refresh().unwrap();
    assert_eq!(fixture.view(), shown("pro"));
    assert!(fixture.account.token().unwrap().expose() == "access-2");

    fixture.server().accepted = "another".to_owned();
    fixture.account.refresh().unwrap();
    assert!(fixture.account.token().unwrap().expose() == "access-3");
}

#[test]
fn a_call_that_needs_a_subscription_is_repeated_once() {
    let fixture = Fixture::signed_in();
    fixture.server().plan = "pro";
    fixture.server().needs_subscription = true;
    let call = Call::Get("/v1/auth/me");
    let answer = fixture.account.call::<Value>(call);
    let reason = NoToken::Unavailable("subscription_required".to_owned());
    assert_eq!(answer.unwrap_err(), reason);
    let asked = ["/v1/auth/me", "/v1/auth/refresh", "/v1/auth/me"];
    assert_eq!(fixture.server().asked, asked);
    assert_eq!(fixture.view(), shown("free"));
}

#[test]
fn signing_out_forgets_everything_even_offline() {
    let fixture = Fixture::signed_in();
    fixture.account.sign_out().unwrap();
    assert_eq!(fixture.view(), signed_out(None));
    assert!(fixture.saved().is_none());
    assert!(fixture.server().live.is_empty());
    assert_eq!(fixture.server().asked, ["/v1/auth/logout"]);

    let fixture = Fixture::signed_in();
    fixture.server().is_down = true;
    fixture.account.sign_out().unwrap();
    assert!(fixture.saved().is_none());
    assert_eq!(
        open(&fixture.dir, &fixture.url).view(),
        fixture.account.view()
    );
}

#[test]
fn signing_out_everywhere_needs_the_cloud() {
    let fixture = Fixture::signed_in();
    fixture.server().live.push("of-another-pc".to_owned());
    fixture.server().is_down = true;
    let refused = fixture.account.sign_out_everywhere();
    assert_eq!(refused.unwrap_err(), "auth_not_configured");
    assert_eq!(fixture.view(), shown("free"));

    fixture.server().is_down = false;
    fixture.account.sign_out_everywhere().unwrap();
    assert!(fixture.server().live.is_empty());
    assert!(fixture.saved().is_none());
    assert_eq!(fixture.view(), signed_out(None));
    let again = fixture.account.sign_out_everywhere();
    assert_eq!(again.unwrap_err(), SIGNED_OUT);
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
    let first = fixture.account.token().unwrap();
    fixture.account.renew(&first).unwrap();
    let saved = fixture.saved();

    allow(0o500);
    let second = fixture.account.token().unwrap();
    let third = fixture.account.renew(&second).unwrap();
    let fourth = fixture.account.renew(&third).unwrap();
    allow(0o700);
    assert!(third.expose() == "access-3" && fourth.expose() == "access-4");
    assert!(fixture.account.token().unwrap() == fourth);
    assert!(fixture.saved() == saved);
    assert_eq!(fixture.view()["plan"], "free");
    assert_eq!(fixture.view()["problem"], NOT_SAVED);

    let fifth = fixture.account.renew(&fourth).unwrap();
    assert!(fifth.expose() == "access-5");
    assert_eq!(fixture.view(), shown("free"));
    let opened = open(&fixture.dir, &fixture.url);
    assert!(opened.token().unwrap() == fifth);

    allow(0o500);
    fixture.account.renew(&fifth).unwrap();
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
    let opened = open(&fixture.dir, &fixture.url);
    let view = serde_json::to_value(opened.view()).unwrap();
    assert_eq!(view, signed_out(Some(NOT_READABLE)));
    assert!(opened.token().err() == Some(NoToken::SignedOut));
}
