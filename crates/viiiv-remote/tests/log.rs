use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tracing_subscriber::fmt::MakeWriter;
use viiiv_host::{Account, Desk, Servers};
use viiiv_remote::Remote;

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Log {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}

/// Gives a token for the relay to whoever asks first, and answers nobody after that.
fn cloud() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        drop(listener);
        let mut request = Vec::new();
        while !request.ends_with(b"relay.viiiv.inurun.work") {
            let mut part = [0; 4096];
            let length = stream.read(&mut part).unwrap();
            request.extend_from_slice(&part[..length]);
        }
        let body = json!({
            "access_token": "private.relay.token",
            "expires_in": 900,
            "refresh_token": "private-refresh-token-2",
            "user": { "id": "private-id", "email": "private@example.com", "plan": "pro" },
        });
        let body = body.to_string();
        let length = body.len();
        let answer = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n{body}");
        stream.write_all(answer.as_bytes()).unwrap();
    });
    address
}

#[test]
fn neither_keys_nor_pairing_codes_nor_the_relay_nor_the_account_are_logged() {
    let log = Log::default();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(log.clone());
    // The connection has its own thread, so only the subscriber of the whole process hears it.
    tracing::subscriber::set_global_default(subscriber.finish()).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let account = json!({
        "client": "viiiv-desktop",
        "user": { "id": "private-id", "email": "private@example.com", "plan": "pro" },
        "refresh_token": "private-refresh-token",
    });
    fs::write(dir.path().join("account.json"), account.to_string()).unwrap();
    let cloud = cloud();
    let servers = Servers {
        auth: &cloud,
        api: &cloud,
    };
    let account = Account::open(dir.path(), servers, Box::new(|_| Ok(()))).unwrap();
    let relay = "ws://127.0.0.1:1";
    let remote = Remote::start(desk, account.clone(), relay, dir.path()).unwrap();
    remote.set_relay(Some("official".to_owned())).unwrap();
    let grant = json!({ "role": "owner", "scope": { "type": "allProjects" } });
    remote
        .offer(serde_json::from_value(grant).unwrap())
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !log.text().contains(r#""state":"failed""#) {
        assert!(Instant::now() < deadline, "{}", log.text());
        std::thread::sleep(Duration::from_millis(5));
    }

    assert!(account.refresh().is_err());
    let token = account.relay_token().ok().unwrap();
    account.drop_relay_token(&token);
    assert!(account.relay_token().is_err());
    account.sign_out().unwrap();
    let page = account.start_sign_in_on_device().unwrap();
    let (_, state) = page.split_once("&state=").unwrap();
    let state = state.split('&').next().unwrap();
    let returned = format!("work.inurun.viiiv:/oauth/callback?code=private-code&state={state}");
    assert!(account.finish_sign_in(&returned).is_err());
    let issuer = cloud.replace(':', "%3A").replace('/', "%2F");
    let failed = account.finish_sign_in(&format!("{returned}&iss={issuer}"));
    assert_eq!(failed.unwrap_err().get("en"), "offline");

    let code = remote.view().offer.unwrap().code;
    let settings = fs::read(dir.path().join("remote.json")).unwrap();
    let settings: Value = serde_json::from_slice(&settings).unwrap();
    let log = log.text();
    assert!(log.contains("relay changed"));
    assert!(log.contains("signed out"));
    assert!(!log.contains("private"), "{log}");
    for private in [
        code.as_str(),
        code.strip_prefix("viiiv1:").unwrap(),
        settings["keys"]["private"].as_str().unwrap(),
        settings["room_secret"].as_str().unwrap(),
        "127.0.0.1:1",
        state,
    ] {
        assert!(!log.contains(private), "{private}");
    }
}
