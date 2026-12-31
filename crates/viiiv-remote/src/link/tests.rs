use std::slice;

use serde_json::{Value, json};
use tempfile::TempDir;
use viiiv_core::{ClientId, Kind, RowId, Ver};
use viiiv_host::{Desk, ProjectId, Role, ScriptId, ScriptKey, Seat, Servers, no_script};
use viiiv_plugin_host::{Note, Origin, PluginId, RowNotes, Text};

use super::*;
use crate::channel::tests::{Greeter, greet};
use crate::channel::{Content, fragments};
use crate::grant::{Grant, Scope};
use crate::store::KeyPair;

/// A slow PC takes long to compile all bundled plugins without a cache.
const WAIT: Duration = Duration::from_secs(60);

/// Nothing answers there.
const NOWHERE: &str = "ws://127.0.0.1:1";
const NO_CLOUD: &str = "http://127.0.0.1:1";

fn sign_in(dir: &TempDir) {
    let session = json!({
        "client": "viiiv-desktop",
        "user": { "id": "1", "email": "person@example.com", "plan": "pro" },
        "refresh_token": "secret-refresh-token",
    });
    std::fs::write(dir.path().join("account.json"), session.to_string()).unwrap();
}

struct Host {
    dir: TempDir,
    desk: Arc<Desk>,
    seat: Seat,
    account: Arc<Account>,
    remote: Arc<Remote>,
    session: Session,
    queue: mpsc::Sender<Message>,
    waiting: mpsc::Receiver<Message>,
    unread: Vec<Vec<u8>>,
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
        let seat = desk.seat(&ScriptKey::default()).unwrap();
        for at in 0..rows {
            let text = text_of(at);
            seat.edit(&desktop(), |session| {
                session.insert(&desktop(), None, Kind::Line, &text)
            })
            .unwrap();
        }
        let servers = Servers {
            auth: cloud,
            api: cloud,
        };
        let account = Account::open(dir.path(), servers, Box::new(|_| Ok(()))).unwrap();
        desk.use_account(account.clone());
        let remote = Remote::start(desk.clone(), account.clone(), official, dir.path()).unwrap();
        let (queue, waiting) = mpsc::channel(MAX_WAITING_FRAMES);
        Self {
            session: Session {
                remote: Arc::downgrade(&remote),
                peers: HashMap::new(),
            },
            dir,
            desk,
            seat,
            account,
            remote,
            queue,
            waiting,
            unread: Vec::new(),
            connections: 0,
        }
    }

    fn restart(self) -> Self {
        let Self {
            dir,
            desk,
            seat,
            remote,
            session,
            ..
        } = self;
        drop((session, remote, seat, desk));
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
        self.invite(&Grant::everything())
    }

    /// A phone that has just been paired with this grant.
    fn pair(&mut self, grant: &Grant) -> Phone {
        let code = self.invite(grant);
        self.connect(&KeyPair::random().unwrap(), Some(&code))
            .unwrap()
    }

    fn invite(&self, grant: &Grant) -> Secret {
        // Nothing connects, because nothing listens there.
        self.remote
            .set_relay(Some("ws://127.0.0.1:2".to_owned()))
            .unwrap();
        self.remote.offer(grant.clone()).unwrap();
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
            while let Ok(Message::Binary(frame)) = self.waiting.try_recv() {
                self.unread.push(frame.to_vec());
            }
            let is_for_phone =
                |frame: &Vec<u8>| frame[1..HEADER_BYTES] == phone.connection.to_be_bytes();
            let Some(at) = self.unread.iter().position(is_for_phone) else {
                assert!(std::time::Instant::now() < deadline, "no message");
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            let frame = self.unread.remove(at);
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
        self.tell(phone, &show(&ScriptKey::default(), row));
        self.hear_a(phone, "rows")
    }

    fn text(&self, row: u64) -> String {
        let row = self.seat.with(|session| session.row(RowId(row)));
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

fn inspector(row: impl Into<Option<u64>>) -> Value {
    json!({ "surface": "inspector", "row": row.into() })
}

fn show(at: &ScriptKey, row: Option<u64>) -> Value {
    json!({ "type": "show", "at": at, "start": 0, "count": 100, "client": "client", "row": row,
        "views": [inspector(row)],
    })
}

fn request(rows: &Value, seq: u64, action: &Value) -> Value {
    json!({
        "type": "request",
        "at": rows["at"],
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

/// The plugin that the Host brings but does not install.
fn find_offer(store: &Value) -> Value {
    let mut offers = store["offers"].as_array().unwrap().iter();
    offers
        .find(|offer| offer["tier"] == "official")
        .unwrap()
        .clone()
}

fn find_plugin<'a>(store: &'a Value, id: &Value) -> &'a Value {
    let mut plugins = store["plugins"].as_array().unwrap().iter();
    plugins.find(|plugin| plugin["id"] == *id).unwrap()
}

fn assign(rows: &Value, seq: u64, row: u64) -> Value {
    let plugin = "viiiv.plain-speaker";
    let action = json!({
        "type": "setSlot", "plugin": plugin, "view": inspector(row),
        "slot": "speaker", "value": ["x"],
    });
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
    let rows = json!({ "at": ScriptKey::default(), "ver": 9 });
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
    let seat = host.seat.clone();
    // Nothing can be edited meanwhile, so all of it waits, even after the connection is gone.
    seat.with(|_| {
        for seq in 1..=9 {
            host.tell(&phone, &set_text(&rows, seq, 1, "revoked"));
        }
        host.send(phone.connection, CLOSED, &[]);
        host.remote.revoke(&id).unwrap();
    })
    .unwrap();
    drop(seat);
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
    let seat = host.seat.clone();
    let accepted = seat.with(|_| {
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
    let insert = json!({ "type": "insert", "after": 1, "kind": "line", "texts": ["new"] });
    let requests = [
        request(&rows, 1, &insert),
        assign(&rows, 2, 1),
        set_text(&rows, 3, 1, "after"),
    ];
    let mut errors = Vec::new();
    let mut inserted = Vec::new();
    for attempt in 0..3 {
        if attempt == 2 {
            host = host.restart();
        }
        let phone = host.connect(&device, None).unwrap();
        assert_eq!(host.show(&phone, Some(1))["at"], rows["at"]);
        for request in &requests {
            host.tell(&phone, request);
        }
        let mut replies: Vec<_> = (0..3).map(|_| host.hear_a(&phone, "reply")).collect();
        replies.sort_by_key(|reply| reply["seq"].as_u64());
        inserted.push(replies[0]["inserted"].clone());
        errors.push(
            replies
                .iter()
                .map(|r| r["error"]["en"].clone())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(errors[0], errors[1]);
    assert_eq!(errors[2][0], Value::Null);
    assert_eq!(errors[2][2], Value::Null);
    assert_eq!(inserted, [2, 2, 2]);
    let window = host.seat.with(|session| session.window(0, 10)).unwrap();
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
    host.seat.edit(&desktop(), edit).unwrap();
    let update = host.hear_a(&phone, "rows");
    assert_eq!(update["ids"], Value::Null);
    assert_eq!(update["rows"].as_array().unwrap().len(), 1);

    host.tell(&phone, &set_text(&rows, 1, 1, "phone"));
    assert!(host.hear_a(&phone, "reply")["error"]["en"].is_string());
    host.tell(&phone, &set_text(&update, 2, 1, "phone"));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    let author = desktop();
    let stale = |session: &mut viiiv_host::Session| {
        session.set_text(&author, RowId(1), "stale", rows["ver"].as_u64().unwrap())
    };
    assert!(host.seat.edit(&author, stale).is_err());

    let undo = json!({ "type": "undo" });
    host.tell(&phone, &request(&rows, 3, &undo));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    assert_eq!(host.text(1), "desktop");
    host.tell(&phone, &request(&rows, 4, &undo));
    assert!(host.hear_a(&phone, "reply")["error"]["en"].is_string());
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
        loop {
            let (message, bytes) = host.hear(&phone);
            if message["type"] == "rows" {
                return bytes;
            }
        }
    };
    assert_eq!(traffic(200), traffic(900));
}

#[test]
fn the_keys_are_outside_the_project_of_the_default_script() {
    let host = Host::start(1);
    let script = host.seat.with(|session| session.dir().to_owned()).unwrap();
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
    let offer = find_offer(&store);
    let plugin = offer["id"].clone();
    assert_eq!(plugin, "viiiv.voicevox");

    let install = json!({ "type": "install", "plugin": plugin, "sha256": offer["sha256"] });
    host.tell(&phone, &manage(1, &install));
    let store = host.hear_a(&phone, "store")["store"].clone();
    let installed = find_plugin(&store, &plugin);
    assert_eq!(installed["approved"], json!([]));
    let managed = json!({ "type": "managed", "id": 1, "error": null });
    assert_eq!(host.hear_a(&phone, "managed"), managed);

    let pending = &installed["pending"];
    let approve = json!({ "type": "approve", "plugin": plugin, "shown": pending });
    host.tell(&phone, &manage(2, &approve));
    let store = host.hear_a(&phone, "store")["store"].clone();
    let approved = find_plugin(&store, &plugin);
    assert_eq!(approved["approved"], *pending);
    assert_eq!(approved["pending"], json!([]));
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
    assert!(host.hear_a(&phone, "managed")["error"]["en"].is_string());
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
    let plugin = find_plugin(&store, &json!("viiiv.plain-speaker"));
    assert_eq!(plugin["isEnabled"], true);
}

/// Refuses every connection with `status` and tells what it was asked.
fn refusing(status: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
    let (address, heard) = answering(move |_| format!("{status}\r\nContent-Length: 0\r\n\r\n"));
    (format!("ws://{address}"), heard)
}

/// A cloud that gives out numbered tokens for the relay.
fn cloud() -> (String, std::sync::mpsc::Receiver<String>) {
    let (address, heard) = answering(|count| {
        let body = json!({
            "access_token": format!("secret.relay.{count}"),
            "expires_in": 900,
            "refresh_token": format!("secret-refresh-token-{count}"),
            "user": { "id": "1", "email": "person@example.com", "plan": "pro" },
        });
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
            let mut request = Vec::new();
            let mut part = [0; 4096];
            while !is_complete(&request) {
                let length = stream.read(&mut part).unwrap();
                request.extend_from_slice(&part[..length]);
            }
            let answer = format!("HTTP/1.1 {}", answer(count + 1));
            stream.write_all(answer.as_bytes()).unwrap();
            if asked.send(String::from_utf8(request).unwrap()).is_err() {
                return;
            }
        }
    });
    (address, heard)
}

fn is_complete(request: &[u8]) -> bool {
    let request = String::from_utf8_lossy(request).to_ascii_lowercase();
    request.split_once("\r\n\r\n").is_some_and(|(head, body)| {
        let length = head
            .split_once("content-length: ")
            .map_or("0", |(_, rest)| {
                rest.split("\r\n").next().unwrap_or_default()
            });
        body.len() >= length.parse().unwrap()
    })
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
        assert!(!headers.contains("secret-refresh"), "{headers}");
    }
    let request = asked_cloud.recv_timeout(WAIT).unwrap();
    assert!(request.starts_with("POST /api/auth/oauth2/token "));
    let resource = "resource=https%3A%2F%2Frelay.viiiv.inurun.work";
    assert!(request.ends_with(resource), "{request}");
    assert!(request.contains("refresh_token=secret-refresh-token&"));
    assert!(
        asked_cloud.try_recv().is_err(),
        "a token was not used again"
    );
    let failed = host.until_link(|link| matches!(link, Link::Failed(_)));
    assert_eq!(failed, Link::Failed(texts::too_many()));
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
    assert_eq!(failed, Link::Failed(texts::too_often()));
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
    let first = host.hear_a(&phone, "account");
    let account = json!({
        "plan": "pro",
        "email": "person@example.com",
        "isSigningIn": false,
        "problem": null,
    });
    assert_eq!(first, json!({ "type": "account", "account": account }));

    host.tell(&phone, &manage(1, &json!({ "type": "signOut" })));
    let account = host.hear_a(&phone, "account")["account"].clone();
    assert_eq!(account["plan"], "none");
    assert_eq!(host.hear_a(&phone, "managed")["error"], Value::Null);
    host.tell(
        &phone,
        &manage(2, &json!({ "type": "startSignInOnDevice" })),
    );
    let account = host.hear_a(&phone, "account")["account"].clone();
    assert_eq!(account["isSigningIn"], true);
    let managed = host.hear_a(&phone, "managed");
    let page = managed["page"].as_str().unwrap();
    assert!(page.contains("client_id=viiiv-mobile&redirect_uri=work.inurun.viiiv%3A%2Foauth"));
    let url = "work.inurun.viiiv:/oauth/callback?code=a&state=b";
    let finish = json!({ "type": "finishSignIn", "url": url });
    host.tell(&phone, &manage(3, &finish));
    assert_eq!(host.hear_a(&phone, "managed")["error"], "wrong_return");
}

const PLAIN: &str = "viiiv.plain-speaker";

fn guest(scope: Scope) -> Grant {
    Grant {
        role: Role::Guest,
        scope,
    }
}

/// `project` with the default script and one that is called `other`, both with one row.
struct Shelves {
    project: ProjectId,
    default: ScriptKey,
    other: ScriptKey,
}

impl Shelves {
    fn fill(host: &Host) -> Self {
        let project = host.desk.create_project("shared").unwrap();
        let name = "other".to_owned().try_into().unwrap();
        let other = host.desk.create_script(project.clone(), name).unwrap();
        let default = ScriptKey {
            project: project.clone(),
            ..ScriptKey::default()
        };
        for key in [&default, &other] {
            let insert = |session: &mut viiiv_host::Session| {
                session.insert(&desktop(), None, Kind::Line, "secret line")
            };
            let seat = host.desk.seat(key).unwrap();
            seat.edit(&desktop(), insert).unwrap();
        }
        Self {
            project,
            default,
            other,
        }
    }
}

/// Suggests to put `b` in place of the first letter of each row, and returns the id of the first suggestion.
fn suggest(seat: &viiiv_host::Seat, rows: &[u64]) -> u64 {
    let write = |session: &mut viiiv_host::Session| {
        let notes = rows.iter().map(|row| RowNotes {
            row: RowId(*row),
            text: session.row(RowId(*row)).unwrap().text,
            category: Text::Plain("Typos".to_owned()),
            notes: vec![Note {
                start: 0,
                end: 1,
                message: Text::Plain("why".to_owned()),
                replacement: Some("b".to_owned()),
            }],
        });
        let notes = notes.collect();
        session.write_notes(&PLAIN.to_owned().try_into().unwrap(), notes)?;
        Ok::<_, Text>(session.row(RowId(rows[0])).unwrap().notes[0].id)
    };
    seat.edit(&desktop(), write).unwrap()
}

/// Everything that a person can do with the suggestion.
fn reviews(row: u64, id: u64) -> [Value; 4] {
    let one = json!({ "type": "one", "row": row, "id": id });
    let all = json!({ "type": "all", "kind": "suggestion", "last": id });
    [
        json!({ "type": "accept", "chosen": one }),
        json!({ "type": "accept", "chosen": all }),
        json!({ "type": "dismiss", "chosen": one }),
        json!({ "type": "stopCheck", "plugin": PLAIN }),
    ]
}

fn text_in(host: &Host, key: &ScriptKey) -> String {
    let seat = host.desk.seat(key).unwrap();
    let row = seat.with(|session| session.row(RowId(1))).unwrap();
    row.unwrap().text.into()
}

fn at(key: &ScriptKey) -> Value {
    json!({ "at": key, "ver": 9 })
}

impl Host {
    /// Tries everything that needs the script, and returns why each was refused.
    fn refusals(&mut self, phone: &Phone, key: &ScriptKey) -> Vec<String> {
        self.tell(phone, &show(key, Some(1)));
        let closed = self.hear_a(phone, "closed");
        assert_eq!(closed["at"], json!(key));
        self.tell(phone, &set_text(&at(key), 1, 1, "not allowed"));
        let edited = self.hear_a(phone, "reply");
        self.tell(phone, &assign(&at(key), 1, 1));
        let acted = self.hear_a(phone, "reply");
        let artifact = json!({
            "type": "artifact", "id": 1, "at": key, "plugin": PLAIN, "path": "a.wav", "offset": 0,
        });
        self.tell(phone, &artifact);
        let failed = self.hear_a(phone, "artifactFailed");
        let action = json!({ "type": "move", "rows": [1], "after": null });
        self.tell(phone, &request(&at(key), 2, &action));
        let moved = self.hear_a(phone, "reply");
        for (seq, action) in (3..).zip(reviews(1, 1)) {
            self.tell(phone, &request(&at(key), seq, &action));
            assert_eq!(self.hear_a(phone, "reply")["error"], moved["error"]);
        }
        let replace = json!({ "type": "replace", "query": "line", "replacement": "" });
        self.tell(phone, &request(&at(key), 7, &replace));
        assert_eq!(self.hear_a(phone, "reply")["error"], moved["error"]);
        let apply = json!({ "type": "applyText", "text": "" });
        self.tell(phone, &request(&at(key), 8, &apply));
        assert_eq!(self.hear_a(phone, "reply")["error"], moved["error"]);
        for about in [script_text(key), preview_text(key, "", u64::MAX)] {
            let refused = self.answer(phone, &about);
            assert_eq!(refused["error"], moved["error"]);
            assert_eq!(refused["answer"], Value::Null);
        }
        let find = json!({ "type": "find", "id": 1, "at": key, "query": "line" });
        self.tell(phone, &find);
        let found = self.hear_a(phone, "found");
        assert_eq!(found["error"], moved["error"]);
        assert_eq!(found["matches"], json!([]));
        let reasons = [
            &closed["reason"],
            &edited["error"],
            &acted["error"],
            &failed["error"],
            &moved["error"],
        ];
        let reasons = reasons.map(|reason| reason["en"].as_str().expect("refused").to_owned());
        reasons.into()
    }

    fn create_script(&mut self, phone: &Phone, project: &Value, script: &str) -> Value {
        let create = json!({
            "type": "createScript", "id": 7, "project": project, "script": script,
        });
        self.tell(phone, &create);
        self.hear_a(phone, "created")
    }

    fn create_project(&mut self, phone: &Phone) -> Value {
        let create = json!({ "type": "createProject", "id": 8, "name": "new" });
        self.tell(phone, &create);
        self.hear_a(phone, "created")
    }

    fn id_of(&self, at: usize) -> String {
        self.remote.view().devices[at].id.clone()
    }
}

#[test]
fn a_guest_manages_nothing_and_never_sees_the_store_or_the_account() {
    let dir = tempfile::tempdir().unwrap();
    sign_in(&dir);
    let mut host = Host::open(dir, 1);
    let phone = host.pair(&guest(Scope::AllProjects));
    let access = host.hear_a(&phone, "access");
    assert_eq!(access["role"], "guest");
    assert_eq!(access["canCreateProjects"], false);
    host.tell(&phone, &json!({ "type": "watchStore" }));
    let store = serde_json::to_value(host.desk.store().unwrap()).unwrap();
    let offer = find_offer(&store);
    let actions = [
        json!({ "type": "refresh" }),
        json!({ "type": "enable", "plugin": PLAIN, "isEnabled": false }),
        json!({ "type": "remove", "plugin": PLAIN }),
        json!({ "type": "approve", "plugin": PLAIN, "shown": [] }),
        json!({ "type": "reload", "plugin": PLAIN }),
        json!({ "type": "install", "plugin": offer["id"], "sha256": offer["sha256"] }),
        json!({ "type": "sideload", "from": "/etc/passwd" }),
        json!({ "type": "revoke", "plugin": PLAIN }),
        json!({ "type": "setOrigin", "plugin": PLAIN, "endpoint": "engine", "origin": null }),
        json!({ "type": "setProgram", "plugin": PLAIN, "program": "voicepeak", "path": "/bin/ls" }),
        json!({ "type": "setProgram", "plugin": "viiiv.aivoice2", "program": "viiiv-aivoice2", "path": "/bin/ls" }),
        json!({ "type": "approve", "plugin": "viiiv.aivoice2", "shown": [] }),
        json!({ "type": "setLogin", "plugin": PLAIN, "endpoint": "engine", "login": null }),
        json!({ "type": "updateApp", "version": "1.0.0" }),
        json!({ "type": "startSignIn" }),
        json!({ "type": "startSignInOnDevice" }),
        json!({ "type": "finishSignIn", "url": "work.inurun.viiiv:/oauth/callback" }),
        json!({ "type": "signOut" }),
    ];
    for (id, action) in (1..).zip(&actions) {
        host.tell(&phone, &manage(id, action));
        // Nothing else comes before it, such as the store.
        let refused = json!({ "type": "managed", "id": id, "error": texts::not_allowed() });
        assert_eq!(host.hear(&phone).0, refused, "{action}");
    }
    let store = serde_json::to_value(host.desk.store().unwrap()).unwrap();
    assert_eq!(store["plugins"][0]["isEnabled"], true);
    assert_eq!(find_offer(&store), offer, "nothing was installed");
    assert_eq!(
        serde_json::to_value(host.account.view()).unwrap()["plan"],
        "pro"
    );

    let created = host.create_project(&phone);
    assert!(created["error"]["en"].is_string());
    assert_eq!(created["at"], Value::Null);
    assert_eq!(host.desk.projects().unwrap().len(), 1);
}

#[test]
fn a_device_reaches_only_the_projects_or_scripts_that_are_shared_with_it() {
    let mut host = Host::start(1);
    let Shelves {
        project,
        default,
        other,
    } = Shelves::fill(&host);
    let missing = ScriptKey {
        script: "missing".to_owned().try_into().unwrap(),
        ..default.clone()
    };

    let phone = host.pair(&guest(Scope::Scripts([other.clone()].into())));
    let shared = json!([{
        "id": project, "name": "shared", "canCreateScripts": false, "canOrganize": false,
        "isMissing": false, "scripts": ["other"],
    }]);
    assert_eq!(host.hear_a(&phone, "access")["projects"], shared);
    host.tell(&phone, &show(&other, None));
    assert_eq!(host.hear_a(&phone, "rows")["total"], 1);
    let unknown = host.refusals(&phone, &missing);
    for key in [&default, &ScriptKey::default()] {
        let refused = host.refusals(&phone, key);
        assert_eq!(refused, unknown, "it must not tell what exists");
        assert_eq!(refused[0], no_script().get("en"));
    }
    assert!(host.create_script(&phone, &json!(project), "new")["error"]["en"].is_string());
    host.tell(&phone, &show(&other, None));
    let rows = host.hear_a(&phone, "rows");
    host.tell(&phone, &set_text(&rows, 1, 1, "allowed"));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);

    let phone = host.pair(&guest(Scope::Projects([project.clone()].into())));
    let access = host.hear_a(&phone, "access");
    assert_eq!(
        access["projects"][0]["scripts"],
        json!(["default", "other"])
    );
    assert_eq!(access["projects"].as_array().unwrap().len(), 1);
    host.refusals(&phone, &ScriptKey::default());
    let created = host.create_script(&phone, &json!(project), "第3話");
    assert_eq!(
        created["at"],
        json!({ "projectId": project, "scriptId": "第3話" })
    );
    assert!(host.create_script(&phone, &json!(project), "第3話")["error"]["en"].is_string());
    assert!(host.create_script(&phone, &json!("default"), "new")["error"]["en"].is_string());
    host.tell(
        &phone,
        &json!({ "type": "show", "at": created["at"], "start": 0, "count": 9, "client": "client", "row": null, "views": [] }),
    );
    assert_eq!(host.hear_a(&phone, "rows")["total"], 0);

    assert_eq!(text_in(&host, &other), "allowed");
    assert_eq!(text_in(&host, &default), "secret line");
    assert_eq!(host.text(1), text_of(0));
    let scripts = host.desk.projects().unwrap();
    assert_eq!(scripts[0].scripts.len() + scripts[1].scripts.len(), 4);
}

#[test]
fn a_shared_script_stays_shared_under_a_new_name_but_not_a_later_one_of_the_same_name() {
    let mut host = Host::start(1);
    let Shelves { project, other, .. } = Shelves::fill(&host);
    let phone = host.pair(&guest(Scope::Scripts([other.clone()].into())));
    host.tell(&phone, &show(&other, None));
    host.hear_a(&phone, "rows");
    let offered = guest(Scope::Scripts([other.clone()].into()));
    host.remote.offer(offered).unwrap();

    let renamed = "renamed".to_owned().try_into().unwrap();
    let renamed = host.remote.rename_script(&other, renamed).unwrap();
    assert!(
        host.remote.view().offer.is_none(),
        "it named the old script"
    );
    assert_eq!(host.hear_a(&phone, "closed")["at"], json!(other));
    let is_shared = |access: &Value| access["projects"][0]["scripts"] == json!(["renamed"]);
    while !is_shared(&host.hear_a(&phone, "access")) {}
    host.tell(&phone, &show(&renamed, None));
    assert_eq!(host.hear_a(&phone, "rows")["total"], 1);
    let desk = Arc::clone(&host.desk);
    let create = |key: &ScriptKey| desk.create_script(project.clone(), key.script.clone());
    create(&other).unwrap();
    let taken = host.remote.rename_script(&renamed, other.script.clone());
    assert!(taken.is_err());
    let scope = |host: &Host| host.remote.view().devices[0].grant.scope.clone();
    assert_eq!(scope(&host), Scope::Scripts([renamed.clone()].into()));

    // The device is allowed a script that was removed without the app. Another one takes its name.
    let gone = ScriptKey {
        script: "gone".to_owned().try_into().unwrap(),
        ..other.clone()
    };
    let id = host.remote.view().devices[0].id.clone();
    let both = guest(Scope::Scripts([renamed.clone(), gone.clone()].into()));
    host.remote.set_grant(&id, &both).unwrap();
    host.remote.offer(both.clone()).unwrap();
    let taken = host.remote.rename_script(&other, renamed.script.clone());
    assert!(taken.is_err());
    assert_eq!(scope(&host), both.scope, "refused, so nothing changed");
    assert!(host.remote.view().offer.is_some());

    // The new name cannot be taken from the device, so the script keeps its name and its device.
    host.remote.refuse_after(1);
    let taken = host.remote.rename_script(&renamed, gone.script.clone());
    assert!(taken.is_err());
    assert_eq!(scope(&host), both.scope);
    assert_eq!(host.hear_a(&phone, "closed")["at"], json!(renamed));
    host.remote.offer(both.clone()).unwrap();
    host.remote
        .rename_script(&other, gone.script.clone())
        .unwrap();
    assert_eq!(scope(&host), Scope::Scripts([renamed.clone()].into()));
    assert!(host.remote.view().offer.is_none());
    host.refusals(&phone, &gone);

    host.remote.delete_script(&renamed).unwrap();
    create(&renamed).unwrap();
    assert_eq!(scope(&host), Scope::Scripts([].into()));
    host.refusals(&phone, &renamed);
    host.refusals(&phone, &other);
}

#[test]
fn a_path_instead_of_an_id_ends_the_connection() {
    let mut host = Host::start(1);
    let outside = host.dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let bad = [
        "../../../outside",
        "..",
        "",
        "a/b",
        "a\\b",
        outside.to_str().unwrap(),
        "C:\\a",
        "a\u{0}",
    ];
    for bad in bad {
        for message in [
            json!({ "type": "ask", "id": 1, "about": {
                "type": "renameScript", "to": "new",
                "at": { "projectId": "default", "scriptId": bad },
            } }),
            json!({ "type": "ask", "id": 1, "about": {
                "type": "renameScript", "to": "new",
                "at": { "projectId": bad, "scriptId": "default" },
            } }),
            json!({ "type": "createScript", "id": 1, "project": bad, "script": "new" }),
            json!({
                "type": "show", "at": { "projectId": "default", "scriptId": bad },
                "start": 0, "count": 1, "client": "client", "row": null, "views": [],
            }),
            json!({
                "type": "show", "at": { "projectId": bad, "scriptId": "default" },
                "start": 0, "count": 1, "client": "client", "row": null, "views": [],
            }),
            set_text(
                &json!({ "at": { "projectId": "default", "scriptId": bad }, "ver": 1 }),
                1,
                1,
                "x",
            ),
        ] {
            let phone = host.pair(&Grant::everything());
            let answer = host.tell(&phone, &message);
            assert_eq!(answer[0][0], CLOSED, "{message}");
        }
    }
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    assert_eq!(host.desk.projects().unwrap()[0].scripts.len(), 1);
}

#[test]
fn a_name_that_cannot_be_used_is_refused_and_the_connection_stays() {
    let mut host = Host::start(1);
    let phone = host.pair(&Grant::everything());
    let at = ScriptKey::default();
    let long = "a".repeat(1_000);
    for bad in ["", "a/b", "a:b", "..", "a\u{0}", &long] {
        let reason = json!(ScriptId::try_from(bad.to_owned()).unwrap_err());
        let rename = json!({ "type": "renameScript", "at": at, "to": bad });
        assert_eq!(host.answer(&phone, &rename)["error"], reason, "{bad:?}");
        let created = host.create_script(&phone, &json!("default"), bad);
        assert_eq!(created["error"], reason, "{bad:?}");
    }
    let rename = json!({ "type": "renameScript", "at": at, "to": "new" });
    assert_eq!(host.answer(&phone, &rename)["answer"]["scriptId"], "new");
}

#[test]
fn a_device_gets_only_artifacts_that_its_panels_have_named() {
    let mut host = Host::start(1);
    let folder = host
        .dir
        .path()
        .join("projects/default/artifacts")
        .join(PLAIN);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.wav"), "of another script").unwrap();
    let phone = host.pair(&guest(Scope::AllProjects));
    host.show(&phone, Some(1));
    host.hear_a(&phone, "panel");
    let artifact = json!({
        "type": "artifact", "id": 1, "at": ScriptKey::default(),
        "plugin": PLAIN, "path": "a.wav", "offset": 0,
    });
    let plugin = PLAIN.to_owned().try_into().unwrap();
    assert!(host.seat.artifact(&plugin, "a.wav").is_ok());
    host.tell(&phone, &artifact);
    assert!(host.hear_a(&phone, "artifactFailed")["error"]["en"].is_string());
}

#[test]
fn a_device_that_loses_its_grant_is_cut_off_from_the_script_at_once() {
    let mut host = Host::start(1);
    let Shelves { project, other, .. } = Shelves::fill(&host);
    let device = KeyPair::random().unwrap();
    let all = guest(Scope::Projects([project, ProjectId::default()].into()));
    let code = host.invite(&all);
    let phone = host.connect(&device, Some(&code)).unwrap();
    let rows = host.show(&phone, Some(1));

    let (id, remote, seat) = (host.id_of(0), host.remote.clone(), host.seat.clone());
    let less = guest(Scope::Scripts([other.clone()].into()));
    seat.with(|_| {
        // These wait for the script, and the grant is gone before they get it.
        for seq in 1..=5 {
            host.tell(&phone, &set_text(&rows, seq, 1, "too late"));
        }
        remote.set_grant(&id, &less).unwrap();
    })
    .unwrap();
    let (mut closed, mut replies) = (0, 0);
    while (closed, replies) != (1, 5) {
        let (message, _) = host.hear(&phone);
        match message["type"].as_str().unwrap() {
            "closed" => closed += 1,
            "reply" => {
                assert!(message["error"]["en"].is_string());
                replies += 1;
            }
            _ => {}
        }
    }
    assert_eq!(host.text(1), text_of(0));

    // Nothing of the script comes anymore, though the connection is still there.
    let change = |session: &mut viiiv_host::Session| {
        session.set_text(&desktop(), RowId(1), "news", u64::MAX)
    };
    host.seat.edit(&desktop(), change).unwrap();
    host.tell(&phone, &show(&other, None));
    let (next, _) = host.hear(&phone);
    assert_eq!(
        (&next["type"], &next["at"]),
        (&json!("rows"), &json!(other))
    );

    // The code still works for this device, but does not bring the old grant back.
    let again = host.connect(&device, Some(&code)).unwrap();
    let access = host.hear_a(&again, "access");
    assert_eq!(access["projects"].as_array().unwrap().len(), 1);
    host.refusals(&again, &ScriptKey::default());

    remote
        .set_grant(&id, &guest(Scope::Projects([].into())))
        .unwrap();
    assert_eq!(host.hear_a(&again, "access")["projects"], json!([]));
    assert!(
        remote.offer(guest(Scope::Scripts([].into()))).is_err(),
        "nothing to share"
    );
}

#[test]
fn rows_that_waited_for_the_script_are_not_sent_after_the_grant_is_gone() {
    let mut host = Host::start(1);
    let Shelves { other, .. } = Shelves::fill(&host);
    let phone = host.pair(&guest(Scope::AllProjects));
    host.show(&phone, None);
    let (id, remote, seat) = (host.id_of(0), host.remote.clone(), host.seat.clone());
    seat.with(|_| {
        host.tell(&phone, &show(&ScriptKey::default(), None));
        // Long enough for the worker to wait for the script.
        std::thread::sleep(Duration::from_millis(100));
        let less = guest(Scope::Scripts([other].into()));
        remote.set_grant(&id, &less).unwrap();
    })
    .unwrap();
    loop {
        let (message, _) = host.hear(&phone);
        assert_ne!(message["type"], "rows");
        if message["type"] == "closed" {
            break;
        }
    }
}

#[test]
fn a_job_of_a_device_commits_nothing_after_the_grant_is_gone() {
    let (asked, requests) = std::sync::mpsc::channel();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let (engine, _heard) = answering(move |_| {
        asked.send(()).unwrap();
        let _ = gate.recv();
        let moras = json!([{ "text": "ア", "pitch": 5.0 }]);
        let body = json!({ "accent_phrases": [{ "moras": moras }], "speedScale": 1.0 });
        let body = body.to_string();
        let length = body.len();
        format!("200 OK\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{body}")
    });
    let mut host = Host::start(1);
    let Shelves { other, .. } = Shelves::fill(&host);
    let store = serde_json::to_value(host.desk.store().unwrap()).unwrap();
    let offer = find_offer(&store);
    let plugin: PluginId = serde_json::from_value(offer["id"].clone()).unwrap();
    let sha256 = serde_json::from_value(offer["sha256"].clone()).unwrap();
    host.desk.install_plugin(&plugin, sha256, || true).unwrap();
    let store = serde_json::to_value(host.desk.store().unwrap()).unwrap();
    let pending = find_plugin(&store, &offer["id"])["pending"].clone();
    let shown = serde_json::from_value(pending).unwrap();
    host.desk
        .decide(&plugin, |settings, manifest| {
            settings.approve(manifest, &shown)?;
            let origin = Origin::try_from(format!("http://{engine}"))?;
            settings.set_origin(manifest, "engine", Some(origin))
        })
        .unwrap();

    let phone = host.pair(&guest(Scope::AllProjects));
    let rows = host.show(&phone, Some(1));
    let style = json!({
        "type": "setSlot", "plugin": plugin, "view": inspector(1), "slot": "style", "value": "3",
    });
    host.tell(&phone, &request(&rows, 1, &style));
    requests.recv_timeout(WAIT).unwrap();
    let ver = |host: &Host| host.seat.with(|session| session.window(0, 0).ver).unwrap();
    let before = ver(&host);
    let less = guest(Scope::Scripts([other].into()));
    host.remote.set_grant(&host.id_of(0), &less).unwrap();
    release.send(()).unwrap();
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        let panel = serde_json::to_value(host.seat.panel(RowId(1)).unwrap()).unwrap();
        if panel["plugins"][1]["isBusy"] == false {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "still busy");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(ver(&host), before);
}

#[test]
fn an_owner_that_becomes_a_guest_loses_the_store_and_cannot_manage() {
    let mut host = Host::start(1);
    let phone = host.pair(&Grant::everything());
    host.tell(&phone, &json!({ "type": "watchStore" }));
    host.hear_a(&phone, "store");
    let id = host.id_of(0);
    let less = guest(Scope::AllProjects);
    host.remote.set_grant(&id, &less).unwrap();
    assert_eq!(host.hear_a(&phone, "access")["role"], "guest");
    let enable = json!({ "type": "enable", "plugin": PLAIN, "isEnabled": false });
    host.tell(&phone, &manage(1, &enable));
    assert!(host.hear_a(&phone, "managed")["error"]["en"].is_string());
    let id = PLAIN.to_owned().try_into().unwrap();
    let decided = host.desk.decide(&id, |settings, manifest| {
        settings.set_enabled(manifest, false)
    });
    decided.unwrap();
    host.tell(&phone, &manage(2, &enable));
    loop {
        let (message, _) = host.hear(&phone);
        assert!(!["store", "account"].contains(&message["type"].as_str().unwrap()));
        if message["type"] == "managed" {
            break;
        }
    }
}

#[test]
fn a_device_gets_every_view_that_it_asks_for_and_only_what_is_new_of_it() {
    let mut host = Host::start(2);
    let phone = host.pair(&guest(Scope::AllProjects));
    let form = |row: u64| json!({ "surface": "line-form", "row": row });
    let timeline = json!({ "surface": "bottom-panel", "row": 1 });
    let rows = host.show(&phone, Some(1));
    let mut current = Value::Null;
    let mut ask = |views: &[Value], action: &Value, seq: u64| {
        let mut show = show(&ScriptKey::default(), Some(1));
        show["views"] = json!(views);
        host.tell(&phone, &show);
        host.tell(&phone, &request(&rows, seq, action));
        let mut heard = Vec::new();
        loop {
            let (message, _) = host.hear(&phone);
            match message["type"].as_str().unwrap() {
                "panel" => heard.push(message["view"].clone()),
                "current" => current = message["ver"].clone(),
                "reply" if message["error"].is_null() => return heard,
                "reply" => panic!("{message}"),
                _ => {}
            }
        }
    };
    let assign = |row: u64, speaker: &str| {
        json!({
            "type": "setSlot", "plugin": PLAIN, "view": form(row),
            "slot": "speaker", "value": [speaker],
        })
    };
    let (one, two) = (form(1), form(2));
    let all = [one.clone(), timeline.clone(), two.clone(), one.clone()];
    let first = ask(&all, &assign(1, "a"), 1);
    for view in &all {
        assert!(first.contains(view), "{view}");
    }
    let second = ask(&all, &assign(2, "a"), 2);
    assert_eq!(second, slice::from_ref(&two), "nothing else changed");
    ask(slice::from_ref(&timeline), &assign(2, "b"), 3);
    let back = ask(&[one.clone(), timeline], &assign(2, "a"), 4);
    assert_eq!(back, [one], "the device has forgotten it");
    let ver = host.seat.with(|session| session.window(0, 0).ver).unwrap();
    assert_eq!(current, ver, "the timeline is the same");
}

#[test]
fn a_device_sets_times_and_changes_many_rows_at_once() {
    let mut host = Host::start(2);
    let phone = host.pair(&guest(Scope::AllProjects));
    let rows = host.show(&phone, None);
    let mut seq = 0;
    let mut ask = |action: Value| {
        seq += 1;
        host.tell(&phone, &request(&rows, seq, &action));
        host.hear_a(&phone, "reply")["error"]["en"].clone()
    };
    let time = |time: Value| json!({ "type": "setTime", "row": 1, "time": time });
    assert_eq!(ask(time(json!({ "startMs": 1, "endMs": 2 }))), Value::Null);
    let texts = json!({ "type": "insert", "after": 1, "kind": "line", "texts": ["a", "b"] });
    assert_eq!(ask(texts), Value::Null);
    assert_eq!(
        ask(json!({ "type": "delete", "rows": [2, 4] })),
        Value::Null
    );
    assert_eq!(ask(json!({ "type": "undo" })), Value::Null);
    let window = host.seat.with(|session| session.window(0, 9)).unwrap();
    let ids: Vec<_> = window.rows.iter().map(|row| row.id.0).collect();
    assert_eq!(ids, [1, 3, 4, 2], "undo brings all of them back");
    let time = window.rows[0].time;
    assert_eq!((time.start_ms(), time.end_ms()), (Some(1), Some(2)));
}

#[test]
fn a_device_sees_what_another_program_writes_and_hears_of_conflicts() {
    let mut host = Host::start(2);
    let phone = host.pair(&guest(Scope::AllProjects));
    let rows = host.show(&phone, None);
    assert_eq!(rows["notices"], json!([]));
    let change = |session: &mut viiiv_host::Session| {
        session.flush().unwrap();
        let file = session.dir().join("script.jsonl");
        let changed = std::fs::read_to_string(&file).unwrap();
        let text = session.row(RowId(1)).unwrap().text;
        std::fs::write(file, changed.replace(&*text, "theirs")).unwrap();
    };
    host.seat.with(change).unwrap();
    let rows = host.hear_a(&phone, "rows");
    assert_eq!(rows["rows"][0]["text"], "theirs");
    assert_eq!(rows["notices"], json!([]));

    let change = |session: &mut viiiv_host::Session| {
        session.flush().unwrap();
        let file = session.dir().join("script.jsonl");
        let changed = std::fs::read_to_string(&file).unwrap();
        let mine = session.set_text(&desktop(), RowId(1), "mine", Ver::MAX);
        mine.unwrap();
        std::fs::write(file, changed.replace("theirs", "theirs again")).unwrap();
    };
    host.seat.with(change).unwrap();
    let rows = host.hear_a(&phone, "rows");
    assert_eq!(rows["rows"][0]["text"], "mine");
    let told = rows["notices"][0]["text"]["en"].as_str().unwrap();
    assert!(told.contains("conflicts/script-"), "{told}");
}

#[test]
fn a_device_copies_and_merges_rows_and_sets_a_slot_of_several() {
    let mut host = Host::start(2);
    let phone = host.pair(&guest(Scope::AllProjects));
    let rows = host.show(&phone, None);
    let mut seq = 0;
    let mut ask = |action: Value| {
        seq += 1;
        host.tell(&phone, &request(&rows, seq, &action));
        host.hear_a(&phone, "reply")["error"]["en"].clone()
    };
    let set = json!({
        "type": "setSlots", "plugin": "viiiv.plain-speaker", "surface": "line-form",
        "rows": [1, 2], "slot": "speaker", "value": ["a"],
    });
    assert_eq!(ask(set), Value::Null);
    let insert = json!({
        "type": "insert", "after": 0, "kind": "line", "texts": ["top"], "like": 1,
    });
    assert_eq!(ask(insert), Value::Null);
    assert_eq!(
        ask(json!({ "type": "duplicate", "rows": [1] })),
        Value::Null
    );
    assert_eq!(ask(json!({ "type": "merge", "rows": [1, 2] })), Value::Null);
    // It asks for what cannot be, and its next request still has the next number.
    let refused = ask(json!({ "type": "merge", "rows": [1] }));
    assert_eq!(refused, "only two or more lines can be merged");
    let mut set = |rows: Vec<u64>, value: &str| {
        ask(json!({
            "type": "setSlots", "plugin": "viiiv.plain-speaker", "surface": "line-form",
            "rows": rows, "slot": "speaker", "value": [value],
        }))
    };
    let refused = set((1..=100_000).collect(), "a");
    assert_eq!(refused, "no more than 1000 rows can change at once");
    assert_eq!(set(vec![1, 1], "a"), "a row is there twice");
    let refused = set((1..=1_000).collect(), &"x".repeat(100_000));
    assert_eq!(refused, "this is too much to set for so many rows at once");
    assert_eq!(ask(json!({ "type": "undo" })), Value::Null);

    let speakers = host.seat.speaker_namespaces().unwrap();
    let (ids, assigned) = host
        .seat
        .with(|session| {
            let window = session.window(0, 9);
            let ids: Vec<_> = window.rows.iter().map(|row| row.id.0).collect();
            let has = |row: &u64| {
                let ext = session.script().ext(RowId(*row), &speakers[0]).unwrap();
                ext.is_some()
            };
            let assigned: Vec<_> = ids.iter().map(has).collect();
            (ids, assigned)
        })
        .unwrap();
    assert_eq!(ids, [3, 1, 4, 2]);
    assert_eq!(
        assigned, [true; 4],
        "a new row has the speaker of its model"
    );
}

#[test]
fn a_device_moves_rows_and_hears_whether_it_can_undo_or_redo() {
    let mut host = Host::start(4);
    let device = KeyPair::random().unwrap();
    let code = host.code();
    let phone = host.connect(&device, Some(&code)).unwrap();
    let rows = host.show(&phone, None);
    let offered = |rows: &Value| [&rows["canUndo"], &rows["canRedo"]].map(|is| is == &json!(true));
    assert_eq!(offered(&rows), [false, false], "others wrote these rows");
    let mut seq = 0;
    let mut ask = |action: Value| {
        seq += 1;
        host.tell(&phone, &request(&rows, seq, &action));
        let shown = host.hear_a(&phone, "rows");
        assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
        shown
    };
    let shown = ask(json!({ "type": "move", "rows": [4, 2], "after": 0 }));
    assert_eq!(shown["ids"], json!([2, 4, 1, 3]));
    assert_eq!(shown["rows"], json!([]), "only the order is new");
    assert_eq!(offered(&shown), [true, false]);
    let shown = ask(json!({ "type": "undo" }));
    assert_eq!(shown["ids"], json!([1, 2, 3, 4]));
    assert_eq!(offered(&shown), [false, true]);
    host.tell(&phone, &request(&rows, 3, &json!({ "type": "redo" })));
    assert_eq!(offered(&host.hear_a(&phone, "rows")), [true, false]);
    host.hear_a(&phone, "reply");

    let phone = host.connect(&device, None).unwrap();
    assert_eq!(offered(&host.show(&phone, None)), [true, false]);
    let action = json!({ "type": "move", "rows": [2], "after": 0 });
    host.tell(&phone, &request(&rows, 4, &action));
    let refused = host.hear_a(&phone, "reply")["error"]["en"].clone();
    assert_eq!(refused, "these rows are there already");
}

#[test]
fn a_device_hears_which_of_the_rows_that_it_refers_to_are_gone() {
    let mut host = Host::start(4);
    let phone = host.pair(&guest(Scope::AllProjects));
    let mut show = show(&ScriptKey::default(), None);
    (show["count"], show["held"]) = (json!(1), json!([4, 2]));
    host.tell(&phone, &show);
    let rows = host.hear_a(&phone, "rows");
    assert_eq!(rows["gone"], json!([]), "they are only not loaded");
    let texts = json!({ "type": "insert", "after": 1, "kind": "line", "texts": ["a", "b"] });
    host.tell(&phone, &request(&rows, 1, &texts));
    assert_eq!(host.hear_a(&phone, "reply")["inserted"], 6);
    let delete = json!({ "type": "delete", "rows": [3, 4] });
    host.tell(&phone, &request(&rows, 2, &delete));
    let update = host.hear_a(&phone, "rows");
    assert_eq!(update["gone"], json!([4]));
    assert_eq!(host.hear_a(&phone, "reply").get("inserted"), None);
}

#[test]
fn a_guest_uses_no_surface_that_shows_more_than_the_script() {
    let mut host = Host::start(1);
    let settings = json!({ "surface": "settings-page", "row": null });
    let mut ask = |grant: &Grant| {
        let phone = host.pair(grant);
        let rows = host.show(&phone, None);
        let mut show = show(&ScriptKey::default(), None);
        show["views"] = json!([settings]);
        host.tell(&phone, &show);
        let action = json!({
            "type": "act", "plugin": "viiiv.templates", "view": settings, "action": "x",
        });
        host.tell(&phone, &request(&rows, 1, &action));
        let mut panels = 0;
        loop {
            let (message, _) = host.hear(&phone);
            match message["type"].as_str().unwrap() {
                "panel" => panels += 1,
                "reply" => return (panels, message["error"]["en"].as_str().unwrap().to_owned()),
                _ => {}
            }
        }
    };
    let (panels, refused) = ask(&guest(Scope::AllProjects));
    assert_eq!(panels, 0);
    let (panels, unknown) = ask(&Grant::everything());
    assert_eq!(panels, 1);
    assert_ne!(refused, unknown, "the plugin itself refused only the owner");
}

#[test]
fn an_owner_gets_into_the_projects_that_it_makes_and_sees_no_path() {
    let mut host = Host::start(1);
    let outside = tempfile::tempdir().unwrap();
    let registered = host
        .desk
        .register_project(outside.path().to_str().unwrap(), true);
    let mut projects = [registered.unwrap(), ProjectId::default()];
    projects.sort();
    let phone = host.pair(&Grant {
        role: Role::Owner,
        scope: Scope::Projects(projects.into()),
    });
    let access = host.hear_a(&phone, "access");
    assert_eq!(access["canCreateProjects"], true);
    let parent = outside.path().parent().unwrap().to_str().unwrap();
    assert!(!access.to_string().contains(parent), "{access}");
    let created = host.create_project(&phone);
    let key: ScriptKey = serde_json::from_value(created["at"].clone()).unwrap();
    host.tell(&phone, &show(&key, None));
    assert_eq!(host.hear_a(&phone, "rows")["total"], 0);
    let Scope::Projects(scope) = host.remote.view().devices[0].grant.scope.clone() else {
        panic!("another kind of scope");
    };
    assert!(scope.contains(&key.project));

    let single = host.pair(&Grant {
        role: Role::Owner,
        scope: Scope::Scripts([key].into()),
    });
    assert!(host.create_project(&single)["error"]["en"].is_string());
}

#[test]
fn devices_at_different_scripts_work_apart_and_at_the_same_one_see_each_other() {
    let mut host = Host::start(1);
    let Shelves { other, .. } = Shelves::fill(&host);
    let first = host.pair(&Grant::everything());
    let second = host.pair(&guest(Scope::AllProjects));
    let rows = host.show(&first, Some(1));
    assert_eq!(host.hear_a(&first, "people")["people"], json!([]));
    host.tell(&second, &show(&other, None));
    let elsewhere = host.hear_a(&second, "rows");
    host.tell(&first, &set_text(&rows, 1, 1, "first"));
    host.tell(&second, &set_text(&elsewhere, 1, 1, "second"));
    for phone in [&first, &second] {
        assert_eq!(host.hear_a(phone, "reply")["error"], Value::Null);
    }
    assert_eq!(
        (host.text(1), text_in(&host, &other)),
        ("first".into(), "second".into())
    );

    // An edit that comes after the device went on still reaches the script that it was made for.
    let rows = host.show(&second, Some(1));
    assert_eq!(rows["at"], json!(ScriptKey::default()));
    host.tell(&second, &set_text(&elsewhere, 2, 1, "late"));
    assert_eq!(host.hear_a(&second, "reply")["error"], Value::Null);
    assert_eq!(
        (host.text(1), text_in(&host, &other)),
        ("first".into(), "late".into())
    );

    let seen = loop {
        let people = host.hear_a(&first, "people");
        if people["people"][0]["row"] == 1 {
            break people["people"].clone();
        }
    };
    assert_eq!(seen.as_array().unwrap().len(), 1);
    assert_eq!(
        (&seen[0]["name"], &seen[0]["role"]),
        (&json!("phone"), &json!("guest"))
    );
    host.tell(&second, &set_text(&rows, 1, 1, "together"));
    loop {
        let news = host.hear_a(&first, "rows");
        if news["rows"][0]["text"] == "together" {
            break;
        }
    }
    host.send(second.connection, CLOSED, &[]);
    while host.hear_a(&first, "people")["people"] != json!([]) {}
}

#[test]
fn a_device_hears_only_of_shortcuts_that_it_may_run() {
    let mut host = Host::start(1);
    let ids = |message: &Value| -> Vec<String> {
        let plugins = message["plugins"].as_array().unwrap().iter();
        plugins
            .map(|plugin| plugin["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let phone = host.pair(&guest(Scope::AllProjects));
    host.tell(&phone, &json!({ "type": "watchShortcuts" }));
    // The other plugins with shortcuts wait for an approval or are not installed.
    let shortcuts = host.hear_a(&phone, "shortcuts");
    assert_eq!(ids(&shortcuts), ["viiiv.subtitle", "viiiv.timeline"]);
    assert_eq!(shortcuts["plugins"][0]["shortcuts"][0]["name"], "export");

    let id: PluginId = "viiiv.subtitle".to_owned().try_into().unwrap();
    let disabled = host.desk.decide(&id, |settings, manifest| {
        settings.set_enabled(manifest, false)
    });
    disabled.unwrap();
    let shortcuts = host.hear_a(&phone, "shortcuts");
    assert_eq!(ids(&shortcuts), ["viiiv.timeline"]);

    // A device that runs one anyway is refused.
    let rows = host.show(&phone, None);
    let view = json!({ "surface": "export-target", "row": null });
    let action = json!({
        "type": "act", "plugin": "viiiv.subtitle", "view": view, "action": "export",
    });
    host.tell(&phone, &request(&rows, 1, &action));
    let error = host.hear_a(&phone, "reply")["error"].clone();
    assert!(
        error["en"].as_str().unwrap().contains("not enabled"),
        "{error}"
    );
    assert!(error["ja"].as_str().unwrap().contains("無効"), "{error}");
}

#[test]
fn a_guest_accepts_suggestions_once_and_only_where_the_script_is_shared() {
    let mut host = Host::start(0);
    let Shelves { default, other, .. } = Shelves::fill(&host);
    let phone = host.pair(&guest(Scope::Scripts([other.clone()].into())));
    let hidden = host.desk.seat(&default).unwrap();
    let id = suggest(&hidden, &[1]);
    for (seq, action) in (1..).zip(reviews(1, id)) {
        host.tell(&phone, &request(&at(&default), seq, &action));
        assert_eq!(host.hear_a(&phone, "reply")["error"], json!(no_script()));
    }
    assert_eq!(text_in(&host, &default), "secret line");
    let kept = hidden.with(|session| session.row(RowId(1)).unwrap().notes.len());
    assert_eq!(kept, Ok(1));

    let seat = host.desk.seat(&other).unwrap();
    let add = |session: &mut viiiv_host::Session| {
        session.insert(&desktop(), None, Kind::Line, "another line")
    };
    let second = seat.edit(&desktop(), add).unwrap().0;
    let first = suggest(&seat, &[1, second]);
    let mut listing = show(&other, Some(1));
    listing["notes"] = json!({ "kind": "suggestion", "start": 0, "count": 9 });
    host.tell(&phone, &listing);
    let notes = host.hear_a(&phone, "notes");
    assert_eq!(notes["page"]["total"], 2);
    assert_eq!(notes["page"]["notes"][1]["row"], second);
    let rows = host.hear_a(&phone, "rows");
    assert_eq!(rows["review"]["suggestions"], 2);

    let set = |session: &mut viiiv_host::Session| {
        session.set_text(&desktop(), RowId(1), "typed", Ver::MAX)
    };
    seat.edit(&desktop(), set).unwrap();
    let one = json!({ "type": "one", "row": 1, "id": first });
    let accept = json!({ "type": "accept", "chosen": one });
    host.tell(&phone, &request(&rows, 1, &accept));
    assert!(host.hear_a(&phone, "reply")["error"]["en"].is_string());
    assert_eq!(text_in(&host, &other), "typed");

    let all = json!({ "type": "all", "kind": "suggestion", "last": notes["page"]["last"] });
    let accept = request(&rows, 2, &json!({ "type": "accept", "chosen": all }));
    for _ in 0..2 {
        host.tell(&phone, &accept);
        assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    }
    let text = |seat: &viiiv_host::Seat| {
        let row = seat.with(|session| session.row(RowId(second)));
        row.unwrap().unwrap().text
    };
    assert_eq!(text(&seat), "bnother line".into());
    host.tell(&phone, &request(&rows, 3, &json!({ "type": "undo" })));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    assert_eq!(text(&seat), "another line".into());

    let one = json!({ "type": "one", "row": second, "id": first + 1 });
    let dismiss = json!({ "type": "dismiss", "chosen": one });
    host.tell(&phone, &request(&rows, 4, &dismiss));
    assert_eq!(host.hear_a(&phone, "notes")["page"]["total"], 0);
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
}

#[test]
fn a_device_finds_and_replaces_text_in_rows_that_it_has_not_loaded() {
    let mut host = Host::start(300);
    let phone = host.pair(&guest(Scope::AllProjects));
    let rows = host.show(&phone, Some(1));
    let find = |query: &str| json!({ "type": "find", "id": 5, "at": rows["at"], "query": query });
    host.tell(&phone, &find("line 299"));
    let found = host.hear_a(&phone, "found");
    let expected = json!([{ "index": 299, "id": 300, "text": "secret line 299" }]);
    assert_eq!(found["matches"], expected);
    assert_eq!((&found["id"], &found["error"]), (&json!(5), &Value::Null));

    let replace = |query: &str| json!({ "type": "replace", "query": query, "replacement": "open" });
    let request_1 = request(&rows, 1, &replace("secret"));
    for _ in 0..2 {
        host.tell(&phone, &request_1);
        assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    }
    assert_eq!(host.text(300), "open line 299");
    host.tell(&phone, &request(&rows, 2, &replace("secret")));
    assert_eq!(host.hear_a(&phone, "reply")["error"]["en"], "nothing found");
    host.tell(&phone, &request(&rows, 3, &json!({ "type": "undo" })));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    assert_eq!((host.text(1), host.text(300)), (text_of(0), text_of(299)));
}

#[test]
fn a_device_replaces_a_text_that_somebody_changed_after_it_loaded_its_rows() {
    let mut host = Host::start(300);
    let phone = host.pair(&guest(Scope::AllProjects));
    let mut rows = host.show(&phone, Some(1));
    let change = |session: &mut viiiv_host::Session| {
        session.set_text(&desktop(), RowId(300), "secret news", u64::MAX)
    };
    host.seat.edit(&desktop(), change).unwrap();
    let replace = json!({ "type": "replace", "query": "secret", "replacement": "open" });
    host.tell(&phone, &request(&rows, 1, &replace));
    let refused = host.hear_a(&phone, "reply");
    assert_eq!(refused["error"]["en"], "another device changed this first");

    let find = json!({ "type": "find", "id": 5, "at": rows["at"], "query": "news" });
    host.tell(&phone, &find);
    rows["ver"] = host.hear_a(&phone, "found")["ver"].clone();
    host.tell(&phone, &request(&rows, 2, &replace));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    assert_eq!(host.text(300), "open news");
}

fn ask(id: u32, about: &Value) -> Value {
    json!({ "type": "ask", "id": id, "about": about })
}

impl Host {
    fn answer(&mut self, phone: &Phone, about: &Value) -> Value {
        self.tell(phone, &ask(3, about));
        let answer = self.hear_a(phone, "answer");
        assert_eq!(answer["id"], 3);
        answer
    }
}

fn script_text(at: &ScriptKey) -> Value {
    json!({ "type": "scriptText", "at": at })
}

fn preview_text(at: &ScriptKey, text: &str, base: u64) -> Value {
    json!({ "type": "previewText", "at": at, "text": text, "base": base })
}

#[test]
fn a_guest_rewrites_a_shared_script_as_one_text() {
    let mut host = Host::start(1);
    let Shelves { other, .. } = Shelves::fill(&host);
    let phone = host.pair(&guest(Scope::Scripts([other.clone()].into())));
    host.tell(&phone, &show(&other, None));
    let rows = host.hear_a(&phone, "rows");
    let shown = host.answer(&phone, &script_text(&other))["answer"].clone();
    assert_eq!(shown["text"], "secret line");
    let base = shown["ver"].as_u64().unwrap();
    let apply = |host: &mut Host, seq: u64, text: &str, base: u64| {
        let mut request = request(&rows, seq, &json!({ "type": "applyText", "text": text }));
        request["base"] = json!(base);
        host.tell(&phone, &request);
        host.hear_a(&phone, "reply")["error"]["en"].clone()
    };
    let all = |host: &Host| -> Vec<String> {
        let seat = host.desk.seat(&other).unwrap();
        let rows = seat.with(|session| session.window(0, 9).rows).unwrap();
        rows.iter().map(|row| row.text.to_string()).collect()
    };

    let wrong = "secret line!\n#wrong";
    let preview = host.answer(&phone, &preview_text(&other, wrong, base));
    assert_eq!(preview["answer"]["plan"], Value::Null);
    assert_eq!(preview["answer"]["errors"][0]["line"], 2);
    let refused = apply(&mut host, 1, wrong, base);
    assert!(refused.as_str().unwrap().contains('2'), "{refused}");
    assert_eq!(all(&host), ["secret line"]);

    let text = "# secret start\nsecret line!";
    let preview = host.answer(&phone, &preview_text(&other, text, base));
    let plan = &preview["answer"]["plan"];
    assert_eq!((&plan["added"], &plan["changed"]), (&json!(1), &json!(1)));
    assert_eq!(all(&host), ["secret line"]);
    for _ in 0..2 {
        assert_eq!(apply(&mut host, 2, text, base), Value::Null);
        assert_eq!(all(&host), ["secret start", "secret line!"]);
    }
    let refused = apply(&mut host, 3, "", base);
    assert_eq!(refused, "another device changed this first");
    let refused = host.answer(&phone, &preview_text(&other, "", base));
    assert_eq!(refused["error"]["en"], "another device changed this first");
    assert_eq!(all(&host).len(), 2);

    host.tell(&phone, &request(&rows, 4, &json!({ "type": "undo" })));
    assert_eq!(host.hear_a(&phone, "reply")["error"], Value::Null);
    assert_eq!(all(&host), ["secret line"]);
    assert_eq!(host.text(1), text_of(0), "the script that is not shared");
}

#[test]
fn a_text_that_waited_for_the_script_is_not_applied_after_the_grant_is_gone() {
    let mut host = Host::start(1);
    let Shelves { other, .. } = Shelves::fill(&host);
    let phone = host.pair(&guest(Scope::AllProjects));
    let rows = host.show(&phone, None);
    let (id, remote, seat) = (host.id_of(0), host.remote.clone(), host.seat.clone());
    let action = json!({ "type": "applyText", "text": "" });
    seat.with(|_| {
        host.tell(&phone, &request(&rows, 1, &action));
        let less = guest(Scope::Scripts([other].into()));
        remote.set_grant(&id, &less).unwrap();
    })
    .unwrap();
    assert!(host.hear_a(&phone, "reply")["error"]["en"].is_string());
    assert_eq!(host.text(1), text_of(0));
}

#[test]
fn a_device_hears_a_script_and_loads_only_the_voices_that_are_heard() {
    let mut host = Host::start(3);
    let Shelves { default, .. } = Shelves::fill(&host);
    host.seat
        .edit(&desktop(), |session| {
            session.set_text(&desktop(), RowId(2), "# not a line", Ver::MAX)?;
            session.insert(&desktop(), None, Kind::Section, "secret line of a section")
        })
        .unwrap();
    let phone = host.pair(&guest(Scope::Scripts([ScriptKey::default()].into())));
    let at = ScriptKey::default();
    let heard = json!({ "type": "heard", "at": at, "row": null, "ms": 0 });
    let refused = host.answer(&phone, &heard);
    assert_eq!(refused["error"], json!(no_script()), "it is not shown");

    let rows = host.show(&phone, None);
    let time = json!({ "type": "setTime", "row": 2, "time": { "startMs": 500, "endMs": 900 } });
    host.tell(&phone, &request(&rows, 1, &time));
    let line = host.answer(&phone, &heard)["answer"]["line"].clone();
    let expected = json!({ "row": 2, "index": 1, "startMs": 500, "endMs": 900, "voice": null });
    assert_eq!(line, expected);
    let mut hearing = show(&at, None);
    hearing["hears"] = json!(true);
    for _ in 0..2 {
        host.tell(&phone, &hearing);
        let voices = host.hear_a(&phone, "voices");
        assert_eq!(voices["voices"]["lengthMs"], 900);
        assert_eq!(voices["voices"]["missing"], 0);
        // A device that stops and starts again has forgotten what it had.
        host.tell(&phone, &show(&at, None));
    }
    for about in [
        json!({ "type": "updateVoices", "at": at, "client": "client" }),
        json!({ "type": "stopVoices", "at": at }),
    ] {
        assert_eq!(host.answer(&phone, &about)["error"], Value::Null, "{about}");
    }

    let outline = host.answer(&phone, &json!({ "type": "outline", "at": at }));
    let section = json!([{ "index": 3, "id": 4, "text": "secret line of a section" }]);
    assert_eq!(outline["answer"], section);
    let texts = host.answer(
        &phone,
        &json!({ "type": "texts", "at": at, "rows": [3, 1] }),
    );
    assert_eq!(texts["answer"], json!([text_of(0), text_of(2)]));

    for about in [
        json!({ "type": "outline", "at": default }),
        json!({ "type": "texts", "at": default, "rows": [1] }),
        json!({ "type": "heard", "at": default, "row": null, "ms": 0 }),
        json!({ "type": "updateVoices", "at": default, "client": "client" }),
        json!({ "type": "stopVoices", "at": default }),
    ] {
        let refused = host.answer(&phone, &about);
        assert_eq!(refused["error"], json!(no_script()), "{about}");
        assert_eq!(refused["answer"], Value::Null);
    }
}

#[test]
fn only_an_owner_of_the_whole_project_organizes_it_and_sees_its_files() {
    let mut host = Host::start(1);
    let Shelves {
        project,
        default,
        other,
    } = Shelves::fill(&host);
    let folder = host.desk.project_folder(&project).unwrap();
    std::fs::write(folder.join("bgm.wav"), "sound").unwrap();
    let asset = |path: &str| json!({ "type": "asset", "id": 9, "project": project, "path": path, "offset": 0 });
    let organize = |at: &ScriptKey| {
        [
            json!({ "type": "renameScript", "at": at, "to": "renamed" }),
            json!({ "type": "deleteScript", "at": at }),
            json!({ "type": "renameProject", "project": at.project, "name": "mine" }),
            json!({ "type": "assets", "project": at.project }),
        ]
    };
    let scripts = json!({ "type": "scripts", "project": project, "query": "SECRET" });

    let single = Scope::Scripts([other.clone()].into());
    for grant in [
        guest(Scope::Projects([project.clone()].into())),
        Grant {
            role: Role::Owner,
            scope: single.clone(),
        },
    ] {
        let phone = host.pair(&grant);
        for about in organize(&other) {
            let refused = host.answer(&phone, &about);
            assert_eq!(refused["error"], json!(texts::not_allowed()), "{about}");
        }
        host.tell(&phone, &asset("bgm.wav"));
        let failed = host.hear_a(&phone, "artifactFailed");
        assert_eq!(failed["error"], json!(texts::not_allowed()));
        let hidden = host.answer(&phone, &organize(&ScriptKey::default())[1]);
        assert_eq!(hidden["error"], json!(viiiv_host::no_project()));
    }
    let phone = host.pair(&guest(single));
    let views = host.answer(&phone, &scripts)["answer"].clone();
    assert_eq!(views.as_array().unwrap().len(), 1);
    assert_eq!(
        (&views[0]["id"], &views[0]["found"]),
        (&json!("other"), &json!("secret line"))
    );

    let phone = host.pair(&Grant {
        role: Role::Owner,
        scope: Scope::Projects([project.clone()].into()),
    });
    assert_eq!(
        host.answer(&phone, &scripts)["answer"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let assets = host.answer(&phone, &json!({ "type": "assets", "project": project }));
    assert_eq!(assets["answer"]["files"][0]["path"], "bgm.wav");
    assert!(!assets.to_string().contains(folder.to_str().unwrap()));
    for path in ["../projects.json", "scripts/other/script.jsonl"] {
        host.tell(&phone, &asset(path));
        assert!(host.hear_a(&phone, "artifactFailed")["error"]["en"].is_string());
    }
    let renamed = host.answer(&phone, &organize(&other)[0]);
    assert_eq!(
        renamed["answer"],
        json!({ "projectId": project, "scriptId": "renamed" })
    );
    for about in &organize(&default)[1..3] {
        assert_eq!(host.answer(&phone, about)["error"], Value::Null, "{about}");
    }
    let projects = serde_json::to_value(host.desk.projects().unwrap()).unwrap();
    let mut projects = projects.as_array().unwrap().iter();
    let found = projects
        .find(|found| found["id"] == json!(project))
        .unwrap();
    assert_eq!(
        (&found["name"], &found["scripts"]),
        (&json!("mine"), &json!(["renamed"]))
    );
}
