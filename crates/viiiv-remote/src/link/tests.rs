use serde_json::{Value, json};
use tempfile::TempDir;
use viiiv_core::{ClientId, Kind, RowId};
use viiiv_host::Desk;

use super::*;
use crate::channel::tests::{Greeter, greet};
use crate::channel::{Content, fragments};
use crate::store::KeyPair;

const WAIT: Duration = Duration::from_secs(20);

/// Nothing answers there.
const NOWHERE: &str = "ws://127.0.0.1:1";
const NO_CLOUD: &str = "http://127.0.0.1:1";

fn sign_in(dir: &TempDir) {
    let session = json!({
        "user": { "id": "1", "email": "person@example.com", "plan": "pro" },
        "access_token": "secret.access.token",
        "access_expires_at": u32::MAX,
        "refresh_token": "secret-refresh-token",
        "refresh_expires_at": u32::MAX,
    });
    std::fs::write(dir.path().join("account.json"), session.to_string()).unwrap();
}

struct Host {
    dir: TempDir,
    desk: Arc<Desk>,
    account: Arc<Account>,
    remote: Arc<Remote>,
    session: Session,
    queue: mpsc::Sender<Message>,
    waiting: mpsc::Receiver<Message>,
    connections: u32,
}

/// The app side of one connection.
struct Phone {
    connection: u32,
    channel: Channel,
}

fn desktop() -> ClientId {
    "desktop".to_owned().into()
}

fn text_of(at: usize) -> String {
    format!("secret line {at}")
}

impl Host {
    fn start(rows: usize) -> Self {
        Self::open(tempfile::tempdir().unwrap(), rows)
    }

    fn open(dir: TempDir, rows: usize) -> Self {
        Self::open_with(dir, rows, NOWHERE)
    }

    fn open_with(dir: TempDir, rows: usize, official: &str) -> Self {
        Self::open_in(dir, rows, official, NO_CLOUD)
    }

    fn open_in(dir: TempDir, rows: usize, official: &str, cloud: &str) -> Self {
        let desk = Arc::new(Desk::new(dir.path().to_owned()));
        desk.open(&desktop(), "").unwrap();
        for at in 0..rows {
            let text = text_of(at);
            desk.edit(&desktop(), |session| {
                session.insert(&desktop(), None, Kind::Line, &text)
            })
            .unwrap();
        }
        let account = Account::open(dir.path(), cloud, Box::new(|_| Ok(()))).unwrap();
        let remote = Remote::start(desk.clone(), account.clone(), official, dir.path()).unwrap();
        let (queue, waiting) = mpsc::channel(MAX_WAITING_FRAMES);
        Self {
            session: Session {
                remote: Arc::downgrade(&remote),
                peers: HashMap::new(),
            },
            dir,
            desk,
            account,
            remote,
            queue,
            waiting,
            connections: 0,
        }
    }

    fn restart(self) -> Self {
        let Self {
            dir,
            desk,
            remote,
            session,
            ..
        } = self;
        drop((session, remote, desk));
        // Guests finish what they have accepted before they let go of the script.
        let deadline = std::time::Instant::now() + WAIT;
        while viiiv_core::Script::open(
            &viiiv_host::default_script(dir.path()),
            viiiv_core::Durability::PowerLoss,
        )
        .is_err()
        {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        Self::open(dir, 0)
    }

    fn code(&self) -> Secret {
        // Nothing connects, because nothing listens there.
        self.remote
            .set_relay(Some("ws://127.0.0.1:2".to_owned()))
            .unwrap();
        self.remote.offer().unwrap();
        self.remote.offered().unwrap()
    }

    fn send(&mut self, connection: u32, kind: u8, payload: &[u8]) -> Vec<Vec<u8>> {
        let header = [&[kind][..], &connection.to_be_bytes()].concat();
        let answer = self
            .session
            .receive(&[&header, payload].concat(), &self.queue);
        let answer = answer.into_iter().map(|message| match message {
            Message::Binary(frame) => frame.to_vec(),
            _ => unreachable!(),
        });
        answer.collect()
    }

    fn greet(
        &mut self,
        device: &KeyPair,
        code: Option<&Secret>,
    ) -> Option<(u32, Greeter, Vec<u8>)> {
        let greeter = greet(device, &self.remote.keys().public, code);
        let kind = if code.is_some() { 1 } else { 2 };
        self.connections += 1;
        let connection = self.connections;
        self.send(connection, OPENED, &[]);
        let answer = self.send(connection, DATA, &[&[kind][..], &greeter.message].concat());
        assert_eq!(answer.len(), 1);
        let reply = answer[0][HEADER_BYTES..].to_vec();
        (answer[0][0] == DATA).then_some((connection, greeter, reply))
    }

    fn connect(&mut self, device: &KeyPair, code: Option<&Secret>) -> Option<Phone> {
        let (connection, greeter, reply) = self.greet(device, code)?;
        let phone = Phone {
            connection,
            channel: greeter.finish(&reply).ok()?,
        };
        let answer = self.tell(&phone, &json!({ "name": "phone" }));
        let is_refused = answer
            .iter()
            .any(|frame| frame[0] == CLOSED && frame[1..HEADER_BYTES] == connection.to_be_bytes());
        (!is_refused).then_some(phone)
    }

    fn tell(&mut self, phone: &Phone, message: &Value) -> Vec<Vec<u8>> {
        let message = serde_json::to_vec(message).unwrap();
        let mut answer = Vec::new();
        for fragment in fragments(Content::Json, &message) {
            let sealed = phone.channel.seal(&fragment).unwrap();
            answer.extend(self.send(phone.connection, DATA, &sealed));
        }
        answer
    }

    /// The next message for the phone, and the size of its frames.
    fn hear(&mut self, phone: &Phone) -> (Value, usize) {
        let mut assembly = Assembly::default();
        let mut bytes = 0;
        let deadline = std::time::Instant::now() + WAIT;
        loop {
            let Ok(Message::Binary(frame)) = self.waiting.try_recv() else {
                assert!(std::time::Instant::now() < deadline, "no message");
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            if frame[1..HEADER_BYTES] != phone.connection.to_be_bytes() {
                continue;
            }
            bytes += frame.len();
            assert!(!String::from_utf8_lossy(&frame).contains("secret line"));
            let fragment = phone.channel.open(&frame[HEADER_BYTES..]).unwrap();
            if let Some(message) = assembly.add(&fragment).unwrap() {
                return (serde_json::from_slice(&message).unwrap(), bytes);
            }
        }
    }

    fn hear_a(&mut self, phone: &Phone, kind: &str) -> Value {
        loop {
            let (message, _) = self.hear(phone);
            if message["type"] == kind {
                return message;
            }
        }
    }

    fn show(&mut self, phone: &Phone, row: Option<u64>) -> Value {
        let show = json!({ "type": "show", "start": 0, "count": 100, "row": row });
        self.tell(phone, &show);
        self.hear_a(phone, "rows")
    }

    fn text(&self, row: u64) -> String {
        let row = self.desk.with(|session| session.row(RowId(row)));
        row.unwrap().unwrap().text.into()
    }

    fn until_link(&self, is_done: impl Fn(&Link) -> bool) -> Link {
        let deadline = std::time::Instant::now() + WAIT;
        loop {
            let link = self.remote.view().link;
            if is_done(&link) {
                return link;
            }
            assert!(std::time::Instant::now() < deadline, "{link:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn device_count(&self) -> usize {
        self.remote.view().devices.len()
    }
}

fn request(rows: &Value, seq: u64, action: &Value) -> Value {
    json!({
        "type": "request",
        "script": rows["script"],
        "client": "client",
        "seq": seq,
        "settled": 0,
        "base": rows["ver"],
        "action": action,
    })
}

fn set_text(rows: &Value, seq: u64, row: u64, text: &str) -> Value {
    let action = json!({ "type": "setText", "row": row, "text": text });
    request(rows, seq, &action)
}

fn manage(id: u32, action: &Value) -> Value {
    json!({ "type": "manage", "id": id, "action": action })
}

fn assign(rows: &Value, seq: u64, row: u64) -> Value {
    let plugin = "viiiv.plain-speaker";
    let action = json!({ "type": "act", "plugin": plugin, "row": row, "action": "assign:x" });
    request(rows, seq, &action)
}

#[test]
fn only_the_address_of_a_relay_is_accepted() {
    for (relay, parsed) in [
        ("wss://relay.example.com", "wss://relay.example.com"),
        (" ws://localhost:8787/ ", "ws://localhost:8787"),
    ] {
        assert_eq!(parse(relay).unwrap(), parsed);
    }
    for relay in [
        "",
        "relay.example.com",
        "https://relay.example.com",
        "wss://relay.example.com/a",
        "wss://relay.example.com?a",
        "wss://name@relay.example.com",
    ] {
        assert!(parse(relay).is_err(), "{relay}");
    }
}

#[test]
fn a_code_pairs_one_device_which_stays_paired_until_it_is_revoked() {
    let mut host = Host::start(1);
    let (device, other) = (KeyPair::random().unwrap(), KeyPair::random().unwrap());
    assert!(host.connect(&device, None).is_none(), "not paired yet");
    let code = host.code();
    assert!(host.connect(&device, Some(&code)).is_some());
    assert_eq!(host.device_count(), 1);
    assert!(host.remote.view().devices[0].is_connected);
    assert_eq!(host.remote.view().offer, None);

    assert!(host.connect(&other, Some(&code)).is_none(), "used");
    let retried = host.connect(&device, Some(&code));
    assert!(
        retried.is_some(),
        "the device may have missed the first answer"
    );
    assert_eq!(host.device_count(), 1);

    let mut host = host.restart();
    assert!(host.connect(&device, Some(&code)).is_none(), "forgotten");
    let phone = host.connect(&device, None).unwrap();
    let id = host.remote.view().devices[0].id.clone();
    host.remote.revoke(&id).unwrap();
    assert_eq!(host.device_count(), 0);
    let rows = json!({ "script": "", "ver": 9 });
    host.tell(&phone, &set_text(&rows, 1, 1, "revoked"));
    assert!(host.connect(&device, None).is_none());
    assert!(host.connect(&device, Some(&code)).is_none());
    assert_eq!(host.text(1), text_of(0));
}

#[test]
fn what_a_revoked_device_has_sent_is_thrown_away() {
    let mut host = Host::start(1);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let phone = host.connect(&device, Some(&code)).unwrap();
    let rows = host.show(&phone, None);
    let id = host.remote.view().devices[0].id.clone();
    let desk = host.desk.clone();
    // Nothing can be edited meanwhile, so all of it waits, even after the connection is gone.
    desk.with(|_| {
        for seq in 1..=9 {
            host.tell(&phone, &set_text(&rows, seq, 1, "revoked"));
        }
        host.send(phone.connection, CLOSED, &[]);
        host.remote.revoke(&id).unwrap();
    })
    .unwrap();
    drop(desk);
    let host = host.restart();
    assert_eq!(host.text(1), text_of(0));
}

#[test]
fn a_device_that_sends_more_than_may_wait_is_cut_off_and_can_come_back() {
    let mut host = Host::start(1);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let phone = host.connect(&device, Some(&code)).unwrap();
    let rows = host.show(&phone, None);
    let desk = host.desk.clone();
    let accepted = desk.with(|_| {
        (1..1_000_u64)
            .take_while(|seq| {
                let text = seq.to_string();
                host.tell(&phone, &set_text(&rows, *seq, 1, &text))
                    .is_empty()
            })
            .count()
    });
    let accepted = accepted.unwrap();
    assert!((200..300).contains(&accepted), "{accepted}");
    assert!(!host.remote.view().devices[0].is_connected);

    // What was accepted is still done, though nobody hears the replies.
    let deadline = std::time::Instant::now() + WAIT;
    while host.text(1) != accepted.to_string() {
        assert!(std::time::Instant::now() < deadline, "{}", host.text(1));
        let _ = host.waiting.try_recv();
    }
    let phone = host.connect(&device, None).unwrap();
    let next = u64::try_from(accepted).unwrap() + 1;
    host.tell(&phone, &set_text(&rows, next, 1, "back"));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    assert_eq!(host.text(1), "back");
}

#[test]
fn a_copied_greeting_or_frame_changes_nothing() {
    let mut host = Host::start(1);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let greeter = greet(&device, &host.remote.keys().public, Some(&code));
    let greeting = [&[1][..], &greeter.message].concat();
    host.send(1, OPENED, &[]);
    assert_eq!(host.send(1, DATA, &greeting)[0][0], DATA);
    let answer = host.send(1, DATA, &greeting);
    assert_eq!(answer[0][0], CLOSED);
    assert_eq!(host.device_count(), 0);

    let phone = host.connect(&device, Some(&code)).unwrap();
    let rows = host.show(&phone, None);
    let message = serde_json::to_vec(&set_text(&rows, 1, 1, "once")).unwrap();
    let fragment = fragments(Content::Json, &message).next().unwrap();
    let sealed = phone.channel.seal(&fragment).unwrap();
    assert!(host.send(phone.connection, DATA, &sealed).is_empty());
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    let answer = host.send(phone.connection, DATA, &sealed);
    assert_eq!(answer[0][0], CLOSED);
    assert!(!host.remote.view().devices[0].is_connected);
    assert_eq!(host.text(1), "once");
}

#[test]
fn requests_sent_again_after_a_reconnection_or_restart_apply_once() {
    let mut host = Host::start(1);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let phone = host.connect(&device, Some(&code)).unwrap();
    let rows = host.show(&phone, Some(1));
    let insert = json!({ "type": "insert", "after": 1, "kind": "line", "text": "new" });
    let requests = [
        request(&rows, 1, &insert),
        assign(&rows, 2, 1),
        set_text(&rows, 3, 1, "after"),
    ];
    let mut errors = Vec::new();
    for attempt in 0..3 {
        if attempt == 2 {
            host = host.restart();
        }
        let phone = host.connect(&device, None).unwrap();
        assert_eq!(host.show(&phone, Some(1))["script"], rows["script"]);
        for request in &requests {
            host.tell(&phone, request);
        }
        let mut replies: Vec<_> = (0..3).map(|_| host.hear_a(&phone, "reply")).collect();
        replies.sort_by_key(|reply| reply["seq"].as_u64());
        errors.push(
            replies
                .iter()
                .map(|r| r["error"].clone())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(errors[0], errors[1]);
    assert_eq!(errors[2][0], Value::Null);
    assert_eq!(errors[2][2], Value::Null);
    let window = host.desk.with(|session| session.window(0, 10)).unwrap();
    let texts: Vec<_> = window.rows.iter().map(|row| &*row.text).collect();
    assert_eq!(texts, ["after", "new"]);
}

#[test]
fn an_edit_that_would_hide_a_newer_one_is_refused() {
    let mut host = Host::start(2);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let phone = host.connect(&device, Some(&code)).unwrap();
    let rows = host.show(&phone, None);
    let edit = |session: &mut viiiv_host::Session| {
        session.set_text(&desktop(), RowId(1), "desktop", u64::MAX)
    };
    host.desk.edit(&desktop(), edit).unwrap();
    let update = host.hear_a(&phone, "rows");
    assert_eq!(update["ids"], Value::Null);
    assert_eq!(update["rows"].as_array().unwrap().len(), 1);

    host.tell(&phone, &set_text(&rows, 1, 1, "phone"));
    assert!(host.hear_a(&phone, "reply")["error"].is_string());
    host.tell(&phone, &set_text(&update, 2, 1, "phone"));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    let author = desktop();
    let stale = |session: &mut viiiv_host::Session| {
        session.set_text(&author, RowId(1), "stale", rows["ver"].as_u64().unwrap())
    };
    assert!(host.desk.edit(&author, stale).is_err());

    let undo = json!({ "type": "undo" });
    host.tell(&phone, &request(&rows, 3, &undo));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    assert_eq!(host.text(1), "desktop");
    host.tell(&phone, &request(&rows, 4, &undo));
    assert!(host.hear_a(&phone, "reply")["error"].is_string());
}

#[test]
fn a_request_for_another_script_is_refused() {
    let mut host = Host::start(1);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let phone = host.connect(&device, Some(&code)).unwrap();
    let rows = host.show(&phone, None);
    let other = host.dir.path().join("other");
    host.desk.open(&desktop(), other.to_str().unwrap()).unwrap();
    let opened = host.hear_a(&phone, "rows");
    assert_ne!(opened["script"], rows["script"]);
    assert_eq!(opened["ids"], json!([]));
    host.tell(&phone, &set_text(&rows, 1, 1, "wrong script"));
    assert!(host.hear_a(&phone, "reply")["error"].is_string());
}

#[test]
fn the_traffic_of_an_edit_does_not_grow_with_the_script() {
    let traffic = |rows| {
        let mut host = Host::start(rows);
        let device = KeyPair::random().unwrap();
        let code = host.code();
        let phone = host.connect(&device, Some(&code)).unwrap();
        let shown = host.show(&phone, None);
        assert_eq!(shown["total"], rows);
        host.tell(&phone, &set_text(&shown, 1, 1, "edited"));
        let (message, bytes) = host.hear(&phone);
        assert_eq!(message["type"], "rows");
        bytes
    };
    assert_eq!(traffic(200), traffic(900));
}

#[test]
fn the_keys_are_outside_the_project_of_the_default_script() {
    let host = Host::start(1);
    let script = host.desk.with(|session| session.dir().to_owned()).unwrap();
    let project = script.ancestors().nth(2).unwrap();
    let keys = host.dir.path().join("remote.json").canonicalize().unwrap();
    assert!(!keys.starts_with(project), "{keys:?} is in {project:?}");
}

#[test]
fn a_device_installs_and_approves_a_plugin_and_sees_only_changes() {
    let mut host = Host::start(1);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let phone = host.connect(&device, Some(&code)).unwrap();
    host.tell(&phone, &json!({ "type": "watchStore" }));
    let store = host.hear_a(&phone, "store")["store"].clone();
    assert_eq!(store["state"], Value::Null);
    assert_eq!(store["app"]["state"], "unconfigured");
    let offer = &store["offers"][0];
    let plugin = offer["id"].clone();
    assert_eq!(plugin, "viiiv.voicevox");

    let install = json!({ "type": "install", "plugin": plugin, "sha256": offer["sha256"] });
    host.tell(&phone, &manage(1, &install));
    let store = host.hear_a(&phone, "store")["store"].clone();
    let installed = &store["plugins"][1];
    assert_eq!(installed["id"], plugin);
    assert_eq!(installed["approved"], json!([]));
    let managed = json!({ "type": "managed", "id": 1, "error": null });
    assert_eq!(host.hear_a(&phone, "managed"), managed);

    let pending = &installed["pending"];
    let approve = json!({ "type": "approve", "plugin": plugin, "shown": pending });
    host.tell(&phone, &manage(2, &approve));
    let store = host.hear_a(&phone, "store")["store"].clone();
    assert_eq!(store["plugins"][1]["approved"], *pending);
    assert_eq!(store["plugins"][1]["pending"], json!([]));
    host.hear_a(&phone, "managed");

    // Asking for the same again changes nothing, so only the answer comes.
    host.tell(&phone, &manage(3, &approve));
    let (answer, _) = loop {
        let heard = host.hear(&phone);
        if heard.0["type"] != "panel" && heard.0["type"] != "rows" {
            break heard;
        }
    };
    assert_eq!(answer["id"], 3);
    let bad = json!({ "type": "sideload", "from": "http://192.0.2.1/a.wasm" });
    host.tell(&phone, &manage(4, &bad));
    assert!(host.hear_a(&phone, "managed")["error"].is_string());
}

#[test]
fn a_device_that_is_not_paired_manages_nothing() {
    let mut host = Host::start(1);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let phone = host.connect(&device, Some(&code)).unwrap();
    let id = host.remote.view().devices[0].id.clone();
    host.remote.revoke(&id).unwrap();
    let enable = json!({ "type": "enable", "plugin": "viiiv.plain-speaker", "isEnabled": false });
    host.tell(&phone, &manage(1, &enable));
    assert!(host.connect(&device, None).is_none());
    let store = serde_json::to_value(host.desk.store().unwrap()).unwrap();
    assert_eq!(store["plugins"][0]["isEnabled"], true);
}

/// Refuses every connection with `status` and tells what it was asked.
fn refusing(status: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
    let (address, heard) = answering(move |_| format!("{status}\r\nContent-Length: 0\r\n\r\n"));
    (format!("ws://{address}"), heard)
}

/// A cloud that gives out numbered tokens for the relay.
fn cloud() -> (String, std::sync::mpsc::Receiver<String>) {
    let (address, heard) = answering(|count| {
        let body = json!({ "relay_token": format!("secret.relay.{count}"), "expires_in": 900 });
        let body = body.to_string();
        let length = body.len();
        format!("200 OK\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{body}")
    });
    (format!("http://{address}"), heard)
}

fn answering(
    answer: impl Fn(usize) -> String + Send + 'static,
) -> (String, std::sync::mpsc::Receiver<String>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (asked, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (count, stream) in listener.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            let mut part = [0; 4096];
            while !head.windows(4).any(|end| end == b"\r\n\r\n") {
                let length = stream.read(&mut part).unwrap();
                head.extend_from_slice(&part[..length]);
            }
            let answer = format!("HTTP/1.1 {}", answer(count + 1));
            stream.write_all(answer.as_bytes()).unwrap();
            if asked.send(String::from_utf8(head).unwrap()).is_err() {
                return;
            }
        }
    });
    (address, heard)
}

#[test]
fn only_the_official_relay_gets_the_token() {
    let (official, asked) = refusing("429 Too Many Requests");
    let (own, asked_own) = refusing("500 Oops");
    let (cloud, asked_cloud) = cloud();
    let dir = tempfile::tempdir().unwrap();
    sign_in(&dir);
    let host = Host::open_in(dir, 0, &official, &cloud);
    host.remote.set_relay(Some(own.clone())).unwrap();
    let request = asked_own.recv_timeout(WAIT).unwrap();
    assert!(!request.contains("secret."), "{request}");
    assert_eq!(host.remote.view().relay, Some(own));

    // The address of the official relay means the same as its name.
    for relay in ["official", &official] {
        host.remote.set_relay(Some(relay.to_owned())).unwrap();
        assert_eq!(host.remote.view().relay.as_deref(), Some("official"));
        let request = asked.recv_timeout(WAIT).unwrap();
        let (line, headers) = request.split_once("\r\n").unwrap();
        assert!(!line.contains("secret"), "{line}");
        assert!(headers.contains("viiiv.relay.v1, viiiv.jwt.secret.relay.1\r\n"));
        assert!(!headers.contains("secret.access"), "{headers}");
    }
    let request = asked_cloud.recv_timeout(WAIT).unwrap();
    assert!(request.starts_with("POST /v1/auth/relay-token "));
    assert!(request.contains("Bearer secret.access.token\r\n"));
    assert!(
        asked_cloud.try_recv().is_err(),
        "a token was not used again"
    );
    let failed = host.until_link(|link| matches!(link, Link::Failed(_)));
    assert_eq!(failed, Link::Failed(TOO_MANY_ERROR.to_owned()));
}

#[test]
fn a_token_that_the_relay_refuses_is_replaced_once() {
    let (official, asked) = refusing("401 Unauthorized");
    let (cloud, asked_cloud) = cloud();
    let dir = tempfile::tempdir().unwrap();
    sign_in(&dir);
    let host = Host::open_in(dir, 0, &official, &cloud);
    host.remote.set_relay(Some("official".to_owned())).unwrap();
    for token in ["relay.1", "relay.2", "relay.2"] {
        let request = asked.recv_timeout(WAIT).unwrap();
        assert!(request.contains(&format!("viiiv.jwt.secret.{token}\r\n")));
    }
    assert_eq!(asked_cloud.try_iter().count(), 2);
}

#[test]
fn a_relay_that_is_asked_too_often_does_not_blame_the_account() {
    let (relay, _asked) = refusing("429 Too Many Requests\r\nRetry-After: 60");
    let host = Host::start(0);
    host.remote.set_relay(Some(relay)).unwrap();
    let failed = host.until_link(|link| matches!(link, Link::Failed(_)));
    assert_eq!(failed, Link::Failed(TOO_OFTEN_ERROR.to_owned()));
}

#[test]
fn the_official_relay_waits_for_an_account_and_ends_with_it() {
    let (official, asked) = refusing("503 Down");
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open_with(dir, 0, &official);
    host.remote.set_relay(Some("official".to_owned())).unwrap();
    host.until_link(|link| *link == Link::SignedOut);
    assert!(asked.try_recv().is_err());
    let own = "ws://127.0.0.1:2".to_owned();
    host.remote.set_relay(Some(own)).unwrap();
    host.until_link(|link| matches!(link, Link::Failed(_)));

    let dir = tempfile::tempdir().unwrap();
    sign_in(&dir);
    let (cloud, _asked_cloud) = cloud();
    let host = Host::open_in(dir, 0, &official, &cloud);
    host.remote.set_relay(Some("official".to_owned())).unwrap();
    asked.recv_timeout(WAIT).unwrap();
    host.account.sign_out().unwrap();
    host.until_link(|link| *link == Link::SignedOut);
}

#[test]
fn the_official_relay_needs_a_private_connection() {
    for (relay, expected) in [
        ("wss://relay.example.com", true),
        ("ws://127.0.0.1:8787", true),
        ("ws://[::1]:8787", true),
        ("ws://relay.example.com", false),
        ("ws://127.0.0.1.example.com", false),
        ("ws://192.168.0.2:8787", false),
    ] {
        assert_eq!(is_private(relay), expected, "{relay}");
    }
    assert!(is_private(crate::OFFICIAL_RELAY));
}

#[test]
fn a_device_sees_the_account_but_no_token() {
    let dir = tempfile::tempdir().unwrap();
    sign_in(&dir);
    let mut host = Host::open(dir, 1);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let phone = host.connect(&device, Some(&code)).unwrap();
    host.tell(&phone, &json!({ "type": "watchStore" }));
    let (first, _) = host.hear(&phone);
    let account = json!({
        "plan": "pro",
        "email": "person@example.com",
        "signIn": null,
        "problem": null,
    });
    assert_eq!(first, json!({ "type": "account", "account": account }));

    host.tell(&phone, &manage(1, &json!({ "type": "signOut" })));
    let account = host.hear_a(&phone, "account")["account"].clone();
    assert_eq!(account["plan"], "none");
    assert_eq!(host.hear_a(&phone, "managed")["error"], Value::Null);
    let start = json!({ "type": "startEmail", "email": "person@example.com" });
    host.tell(&phone, &manage(2, &start));
    assert_eq!(host.hear_a(&phone, "managed")["error"], "offline");
}
