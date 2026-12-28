use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};

use serde_json::{Value, json};
use viiiv_core::Kind;
use viiiv_plugin_host::{Origin, SlotValue};

use super::*;

const WAIT: Duration = Duration::from_secs(20);

/// Answers like VOICEVOX Engine. The WAV holds the request, so different requests sound different.
struct Engine {
    origin: String,
    requests: Arc<Mutex<Vec<String>>>,
    /// While locked, no request is answered.
    gate: Arc<Mutex<()>>,
}

impl Engine {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let engine = Self {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            requests: Arc::default(),
            gate: Arc::default(),
        };
        let (requests, gate) = (engine.requests.clone(), engine.gate.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (requests, gate) = (requests.clone(), gate.clone());
                std::thread::spawn(move || answer(&stream.unwrap(), &requests, &gate));
            }
        });
        engine
    }

    fn count(&self, path: &str) -> usize {
        let requests = self.requests.lock().unwrap();
        requests.iter().filter(|r| r.contains(path)).count()
    }

    fn wait_for(&self, path: &str, count: usize) {
        let deadline = std::time::Instant::now() + WAIT;
        while self.count(path) < count {
            assert!(std::time::Instant::now() < deadline, "no request {path}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn answer(mut stream: &TcpStream, requests: &Mutex<Vec<String>>, gate: &Mutex<()>) {
    let mut reader = BufReader::new(stream);
    let mut request = String::new();
    reader.read_line(&mut request).unwrap();
    let mut length = 0;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        let header = header.trim().to_ascii_lowercase();
        if let Some(value) = header.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        } else if header.is_empty() {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    requests.lock().unwrap().push(request.trim().to_owned());
    drop(gate.lock().unwrap());

    let mora = |text: &str, pitch: f64| json!({ "text": text, "pitch": pitch });
    let (status, body) = match request.split(['?', ' ']).nth(1).unwrap() {
        "/speakers" => {
            let styles = json!([{ "name": "ノーマル", "id": 3, "type": "talk" }]);
            let speakers = json!([{ "name": "ずんだもん", "styles": styles }]);
            ("200 OK", speakers.to_string().into_bytes())
        }
        "/audio_query" if request.contains("speaker=3") => {
            let moras = [mora("ア", 5.0), mora("ス", 0.0)];
            let query = json!({ "accent_phrases": [{ "moras": moras }], "speedScale": 1.0 });
            ("200 OK", query.to_string().into_bytes())
        }
        "/synthesis" => ("200 OK", [b"RIFF", &body[..]].concat()),
        _ => ("422 Unprocessable Entity", b"no such style".to_vec()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(&body).unwrap();
}

fn author() -> ClientId {
    "desktop".to_owned().into()
}

struct Client {
    desk: Arc<Desk>,
    changes: Receiver<()>,
    voicevox: PluginId,
}

impl Client {
    /// One start of the app.
    fn start(dir: &Path, script: &str) -> Self {
        let desk = Arc::new(Desk::new(dir.to_owned()));
        let (sender, changes): (Sender<()>, _) = mpsc::channel();
        desk.watch("test", move |by| {
            if by.is_none() {
                sender.send(()).unwrap_or_default();
            }
        });
        desk.open(&author(), script).unwrap();
        Self {
            desk,
            changes,
            voicevox: "viiiv.voicevox".to_owned().try_into().unwrap(),
        }
    }

    /// A row, the plugin with everything approved, and the engine at its address.
    fn ready(dir: &Path, engine: &Engine) -> (Self, RowId) {
        let client = Self::start(dir, "");
        let row = client.insert("明日");
        client.install();
        client.approve();
        client.set_origin(&engine.origin).unwrap();
        (client, row)
    }

    fn insert(&self, text: &str) -> RowId {
        let insert = |session: &mut Session| session.insert(&author(), None, Kind::Line, text);
        self.desk.with(insert).unwrap().unwrap()
    }

    fn set_text(&self, row: RowId, text: &str) {
        let set = |session: &mut Session| session.set_text(&author(), row, text, Ver::MAX);
        self.desk.with(set).unwrap().unwrap();
    }

    fn view(&self) -> Value {
        self.find("plugins")
    }

    fn find(&self, list: &str) -> Value {
        let store = serde_json::to_value(self.desk.store().unwrap()).unwrap();
        let mut views = store[list].as_array().unwrap().iter();
        let view = views.find(|view| view["id"] == self.voicevox.as_str());
        view.cloned().unwrap_or_default()
    }

    fn install(&self) {
        let sha256 = self.find("offers")["sha256"].clone();
        let sha256 = serde_json::from_value(sha256).unwrap();
        self.desk
            .install_plugin(&self.voicevox, sha256, || true)
            .unwrap();
    }

    fn set_enabled(&self, is_enabled: bool) {
        self.desk
            .decide(&self.voicevox, |settings, manifest| {
                settings.set_enabled(manifest, is_enabled)
            })
            .unwrap();
    }

    fn approve(&self) {
        let shown = serde_json::from_value(self.view()["pending"].clone()).unwrap();
        let shown: BTreeSet<Capability> = shown;
        let approve =
            |settings: &mut Settings, manifest: &Manifest| settings.approve(manifest, &shown);
        self.desk.decide(&self.voicevox, approve).unwrap();
    }

    fn set_origin(&self, origin: &str) -> Reported<()> {
        self.desk.decide(&self.voicevox, |settings, manifest| {
            let origin = Origin::try_from(origin.to_owned())?;
            settings.set_origin(manifest, "engine", Some(origin))
        })
    }

    fn press(&self, row: RowId, action: &str) -> Reported<()> {
        let action = action.to_owned();
        self.send(row, Event::Action { row, action })
    }

    fn set(&self, row: RowId, slot: &str, value: SlotValue) -> Reported<()> {
        let slot = slot.to_owned();
        let event = Event::SlotChanged { row, slot, value };
        self.send(row, event)
    }

    fn send(&self, row: RowId, event: Event) -> Reported<()> {
        self.desk
            .send(&author(), Ver::MAX, &self.voicevox, row, event)
    }

    fn choose_style(&self, row: RowId, style: &str) {
        let style = SlotValue::Text(style.to_owned());
        self.set(row, "style", style).unwrap();
    }

    fn panel(&self, row: RowId) -> Value {
        let panel = serde_json::to_value(self.desk.panel(row).unwrap()).unwrap();
        let mut plugins = panel["plugins"].as_array().unwrap().iter();
        let found = plugins.find(|panel| panel["plugin"] == self.voicevox.as_str());
        found.unwrap().clone()
    }

    fn node(&self, row: RowId, kind: &str) -> Value {
        let panel = self.panel(row);
        let mut nodes = panel["tree"].as_array().unwrap().iter();
        let node = nodes.find(|node| node["kind"] == kind);
        node.cloned().unwrap_or_default()
    }

    /// Waits until no job of the row runs.
    fn settle(&self, row: RowId) {
        while self.panel(row)["isBusy"] == true {
            self.changes.recv_timeout(WAIT).unwrap();
        }
    }

    /// The thread of a job lets go of the script only after it has told that the job is done.
    fn quit(self) {
        let deadline = std::time::Instant::now() + WAIT;
        while Arc::strong_count(&self.desk) > 1 {
            assert!(std::time::Instant::now() < deadline, "still in use");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn sound(&self, row: RowId) -> Vec<u8> {
        let artifact = self.node(row, "audio")["artifact"].clone();
        let sound = self
            .desk
            .artifact(&self.voicevox, artifact.as_str().unwrap());
        fs::read(sound.unwrap()).unwrap()
    }
}

#[test]
fn a_line_becomes_sound_and_everything_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, row) = Client::ready(dir.path(), &engine);

    client.press(row, "speakers").unwrap();
    client.settle(row);
    let options = client.node(row, "select")["options"].clone();
    assert_eq!(
        options,
        json!([{ "value": "3", "label": "ずんだもん（ノーマル）" }])
    );

    client.choose_style(row, "3");
    client.settle(row);
    let canvas = client.node(row, "canvas");
    assert_eq!(canvas["labels"], json!(["ア", "ス"]));
    assert_eq!(canvas["values"], json!([5.0, 3.0]));

    let edited = SlotValue::Numbers(vec![6.0, 3.0]);
    client.set(row, "pitch", edited).unwrap();
    for (replay, pitch) in [
        (Session::undo as fn(&mut Session, &ClientId) -> _, 5.0),
        (Session::redo, 6.0),
    ] {
        let replayed: viiiv_core::Result<()> = client
            .desk
            .with(|session| replay(session, &author()))
            .unwrap();
        replayed.unwrap();
        let values = &client.node(row, "canvas")["values"];
        assert_eq!(*values, json!([pitch, 3.0]));
    }
    assert_eq!(client.node(row, "audio")["isReady"], false);
    client.press(row, "synthesize").unwrap();
    client.settle(row);
    assert_eq!(client.node(row, "audio")["isReady"], true);
    let sound = client.sound(row);
    let query: Value = serde_json::from_slice(sound.strip_prefix(b"RIFF").unwrap()).unwrap();
    let moras = &query["accent_phrases"][0]["moras"];
    assert_eq!([&moras[0]["pitch"], &moras[1]["pitch"]], [6.0, 0.0]);

    client.press(row, "synthesize").unwrap();
    client.settle(row);
    assert_eq!(engine.count("/synthesis"), 1, "the artifact is reused");
    client.quit();

    let client = Client::start(dir.path(), "");
    let view = client.view();
    assert_eq!(view["pending"], json!([]));
    assert_eq!(view["endpoints"][0]["origin"], engine.origin);
    assert_eq!(client.node(row, "canvas")["values"], json!([6.0, 3.0]));
    assert_eq!(client.node(row, "select")["options"], options);
    assert_eq!(client.sound(row), sound);

    fs::remove_dir_all(dir.path().join("projects/default/artifacts")).unwrap();
    assert_eq!(client.node(row, "audio")["isReady"], false);
    client.press(row, "synthesize").unwrap();
    client.settle(row);
    assert_eq!(client.sound(row), sound, "the artifact can be made again");
}

#[test]
fn sounds_and_speakers_of_one_engine_are_not_used_for_another() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (Engine::start(), Engine::start());
    let (client, row) = Client::ready(dir.path(), &first);
    client.press(row, "speakers").unwrap();
    client.choose_style(row, "3");
    client.settle(row);
    client.press(row, "synthesize").unwrap();
    client.settle(row);
    let options = client.node(row, "select")["options"].clone();

    client.set_origin(&second.origin).unwrap();
    assert_eq!(client.node(row, "audio")["isReady"], false);
    assert_ne!(client.node(row, "select")["options"], options);
    client.press(row, "synthesize").unwrap();
    client.settle(row);
    assert_eq!(client.node(row, "audio")["isReady"], true);
    assert_eq!(second.count("/synthesis"), 1);

    client.set_origin(&first.origin).unwrap();
    assert_eq!(client.node(row, "audio")["isReady"], true);
    assert_eq!(client.node(row, "select")["options"], options);
    assert_eq!(first.count("/synthesis"), 1);
}

#[test]
fn nothing_is_sent_without_approval_or_to_an_invalid_origin() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let client = Client::start(dir.path(), "");
    let row = client.insert("明日");
    assert_eq!(client.view(), Value::Null);
    assert!(client.press(row, "speakers").is_err());
    assert!(client.set_origin(&engine.origin).is_err());

    client.install();
    client.set_origin(&engine.origin).unwrap();
    let error = client.press(row, "speakers").unwrap_err();
    assert!(error.contains("not approved"), "{error}");
    for origin in [
        "https://127.0.0.1:1",
        "file:///etc/passwd",
        "http://a@b:1",
        "http://a",
    ] {
        assert!(client.set_origin(origin).is_err(), "{origin}");
    }
    assert_eq!(engine.count(""), 0);

    client.approve();
    client.press(row, "speakers").unwrap();
    client.settle(row);
    assert_eq!(engine.count("/speakers"), 1);

    let revoke = |settings: &mut Settings, manifest: &Manifest| settings.revoke(manifest);
    client.desk.decide(&client.voicevox, revoke).unwrap();
    assert!(client.press(row, "speakers").is_err());
    assert_eq!(engine.count("/speakers"), 1);
}

#[test]
fn a_result_never_reaches_a_row_that_changed_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, row) = Client::ready(dir.path(), &engine);

    let gate = engine.gate.lock().unwrap();
    client.choose_style(row, "3");
    engine.wait_for("/audio_query", 1);
    assert_eq!(client.panel(row)["isBusy"], true);
    client.set_text(row, "明後日");
    client.press(row, "read").unwrap();
    engine.wait_for("/audio_query", 2);
    drop(gate);
    client.settle(row);
    assert_eq!(client.node(row, "canvas")["values"], json!([5.0, 3.0]));
    assert_eq!(client.panel(row)["error"], Value::Null);

    let gate = engine.gate.lock().unwrap();
    client.set_text(row, "昨日");
    client.press(row, "read").unwrap();
    client.set_text(row, "今日");
    drop(gate);
    client.settle(row);
    assert_eq!(client.node(row, "canvas"), Value::Null);

    let gate = engine.gate.lock().unwrap();
    client.press(row, "read").unwrap();
    let delete = |session: &mut Session| session.delete(&author(), row, Ver::MAX);
    client.desk.with(delete).unwrap().unwrap();
    drop(gate);
    client.changes.recv_timeout(WAIT).unwrap();
    assert!(client.desk.panel(row).unwrap().is_none());
}

#[test]
fn a_result_never_reaches_another_script_or_a_disabled_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, row) = Client::ready(dir.path(), &engine);
    let other = dir.path().join("other");

    let gate = engine.gate.lock().unwrap();
    client.choose_style(row, "3");
    client
        .desk
        .open(&author(), other.to_str().unwrap())
        .unwrap();
    assert_eq!(client.insert("明日"), row);
    drop(gate);
    client.changes.recv_timeout(WAIT).unwrap();
    assert_eq!(client.node(row, "select"), Value::Null);

    let gate = engine.gate.lock().unwrap();
    client.choose_style(row, "3");
    while client.changes.try_recv().is_ok() {}
    client.set_enabled(false);
    client.changes.recv_timeout(WAIT).unwrap();
    assert!(client.press(row, "read").is_err());
    drop(gate);
    client.changes.recv_timeout(WAIT).unwrap();
    client.set_enabled(true);
    assert_eq!(client.node(row, "canvas"), Value::Null);
}

#[test]
fn a_failed_job_is_shown_until_the_next_action() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, row) = Client::ready(dir.path(), &engine);
    client.choose_style(row, "4");
    client.settle(row);
    let error = client.panel(row)["error"].clone();
    assert!(error.as_str().unwrap().contains("no such style"), "{error}");
    client.choose_style(row, "3");
    client.settle(row);
    assert_eq!(client.panel(row)["error"], Value::Null);

    client.set_origin("http://127.0.0.1:1").unwrap();
    client.press(row, "speakers").unwrap();
    client.settle(row);
    assert!(client.panel(row)["error"].is_string());
}

#[test]
fn a_failed_switch_keeps_the_open_script() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path(), "");
    let file = dir.path().join("file");
    fs::write(&file, "").unwrap();
    assert!(client.desk.open(&author(), file.to_str().unwrap()).is_err());
    let row = client.insert("a");
    client.desk.open(&author(), "").unwrap();
    assert!(client.desk.panel(row).unwrap().is_some());
}
