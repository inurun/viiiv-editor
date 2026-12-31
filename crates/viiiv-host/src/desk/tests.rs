use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use serde_json::{Value, json};
use viiiv_core::{ClientId, FieldEdit, Kind, RowId, Time, Ver};
use viiiv_plugin_host::{Capability, Event, Origin, SlotValue, Surface, View};

use super::*;
use crate::people::{Place, Role};
use crate::permit::Permit;
use crate::projects::default_script;
use crate::seat::SlotsChange;
use crate::session::Session;

#[cfg(unix)]
mod aivoice2;
mod built_in;
mod checks;
mod commands;
mod engines;
mod outside;
mod prosody;
mod rewrite;
#[cfg(unix)]
mod voicepeak;

const WAIT: Duration = Duration::from_secs(20);
const WAV_HEAD_BYTES: usize = 44;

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
        "/mora_data" if request.contains("speaker=3") => {
            let mut phrases: Value = serde_json::from_slice(&body).unwrap();
            for phrase in phrases.as_array_mut().unwrap() {
                for mora in phrase["moras"].as_array_mut().unwrap() {
                    mora["vowel_length"] = json!(0.1);
                    mora["pitch"] = json!(5.5);
                }
            }
            ("200 OK", phrases.to_string().into_bytes())
        }
        "/synthesis" => ("200 OK", wav(&body)),
        _ => ("422 Unprocessable Entity", b"no such style".to_vec()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(&body).unwrap();
}

/// At 1,000 samples a second, so each millisecond has two bytes.
fn wav(sound: &[u8]) -> Vec<u8> {
    let mut sound = sound.to_vec();
    if sound.len() % 2 == 1 {
        sound.push(b' ');
    }
    let length = sound.len() as u32;
    let mut wav = Vec::from(b"RIFF");
    wav.extend((length + 36).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(1_000_u32.to_le_bytes());
    wav.extend(2_000_u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(length.to_le_bytes());
    assert_eq!(wav.len(), WAV_HEAD_BYTES);
    wav.extend(sound);
    wav
}

fn author() -> ClientId {
    "desktop".to_owned().into()
}

fn key(script: &str) -> ScriptKey {
    ScriptKey {
        project: ProjectId::default(),
        script: script.to_owned().try_into().unwrap(),
    }
}

struct Client {
    desk: Arc<Desk>,
    seat: Seat,
    _place: Place,
    changes: Receiver<()>,
    plugin: PluginId,
}

impl Client {
    /// One start of the app.
    fn start(dir: &Path) -> Self {
        Self::at(&Arc::new(Desk::new(dir.to_owned())), &ScriptKey::default())
    }

    fn at(desk: &Arc<Desk>, key: &ScriptKey) -> Self {
        let (sender, changes): (Sender<()>, _) = mpsc::channel();
        let seat = desk.seat(key).unwrap();
        let who = desk.next_number().to_string();
        let place = seat.join(&who, 0, "test", Role::Owner, move |change| {
            if matches!(change, Change::Content { by: None }) {
                sender.send(()).unwrap_or_default();
            }
        });
        Self {
            desk: desk.clone(),
            seat,
            _place: place,
            changes,
            plugin: "viiiv.voicevox".to_owned().try_into().unwrap(),
        }
    }

    /// A row, the plugin with everything approved, and the engine at its address.
    fn ready(dir: &Path, engine: &Engine) -> (Self, RowId) {
        let client = Self::start(dir);
        let row = client.insert("明日");
        client.install();
        client.approve();
        client.set_origin(&engine.origin).unwrap();
        (client, row)
    }

    fn insert(&self, text: &str) -> RowId {
        let insert = |session: &mut Session| session.insert(&author(), None, Kind::Line, text);
        self.seat.with(insert).unwrap().unwrap()
    }

    fn set_text(&self, row: RowId, text: &str) {
        let set = |session: &mut Session| session.set_text(&author(), row, text, Ver::MAX);
        self.seat.with(set).unwrap().unwrap();
    }

    fn view(&self) -> Value {
        self.find("plugins")
    }

    fn find(&self, list: &str) -> Value {
        let store = serde_json::to_value(self.desk.store().unwrap()).unwrap();
        let mut views = store[list].as_array().unwrap().iter();
        let view = views.find(|view| view["id"] == self.plugin.as_str());
        view.cloned().unwrap_or_default()
    }

    fn install(&self) {
        let sha256 = self.find("offers")["sha256"].clone();
        let sha256 = serde_json::from_value(sha256).unwrap();
        self.desk
            .install_plugin(&self.plugin, sha256, || true)
            .unwrap();
    }

    fn set_enabled(&self, is_enabled: bool) {
        self.desk
            .decide(&self.plugin, |settings, manifest| {
                settings.set_enabled(manifest, is_enabled)
            })
            .unwrap();
    }

    fn approve(&self) {
        let shown = serde_json::from_value(self.view()["pending"].clone()).unwrap();
        let shown: BTreeSet<Capability> = shown;
        let approve =
            |settings: &mut Settings, manifest: &Manifest| settings.approve(manifest, &shown);
        self.desk.decide(&self.plugin, approve).unwrap();
    }

    fn set_origin(&self, origin: &str) -> Reported<()> {
        self.desk.decide(&self.plugin, |settings, manifest| {
            let origin = Origin::try_from(origin.to_owned())?;
            settings.set_origin(manifest, "engine", Some(origin))
        })
    }

    fn press(&self, view: impl Into<View>, action: &str) -> Reported<()> {
        let (view, action) = (view.into(), action.to_owned());
        self.send(view, Event::Action { view, action })
    }

    fn set(&self, view: impl Into<View>, slot: &str, value: SlotValue) -> Reported<()> {
        let (view, slot) = (view.into(), slot.to_owned());
        self.send(view, Event::SlotChanged { view, slot, value })
    }

    fn send(&self, view: View, event: Event) -> Reported<()> {
        self.seat.send(
            &author(),
            Ver::MAX,
            &self.plugin,
            view,
            event,
            Permit::always(),
        )
    }

    fn choose_style(&self, row: RowId, style: &str) {
        let style = SlotValue::Text(style.to_owned());
        self.set(row, "style", style).unwrap();
    }

    fn panel(&self, view: impl Into<View>) -> Value {
        let panel = serde_json::to_value(self.seat.panel(view).unwrap()).unwrap();
        let mut plugins = panel["plugins"].as_array().unwrap().iter();
        let found = plugins.find(|panel| panel["plugin"] == self.plugin.as_str());
        found.unwrap().clone()
    }

    fn node(&self, view: impl Into<View>, kind: &str) -> Value {
        let panel = self.panel(view);
        let mut nodes = panel["tree"].as_array().unwrap().iter();
        let node = nodes.find(|node| node["kind"] == kind);
        node.cloned().unwrap_or_default()
    }

    /// Waits until no job of the view runs.
    fn settle(&self, view: impl Into<View>) {
        let view = view.into();
        while self.panel(view)["isBusy"] == true {
            self.changes.recv_timeout(WAIT).unwrap();
        }
    }

    /// The thread of a job lets go of the script only after it has told that the job is done.
    fn quit(self) {
        let Self { desk, seat, .. } = self;
        drop((seat, self._place));
        let deadline = std::time::Instant::now() + WAIT;
        while Arc::strong_count(&desk) > 1 {
            assert!(std::time::Instant::now() < deadline, "still in use");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn sound(&self, row: RowId) -> Vec<u8> {
        let artifact = self.node(row, "audio")["artifact"].clone();
        let sound = self.seat.artifact(&self.plugin, artifact.as_str().unwrap());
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
        json!([{ "value": "3", "label": "ずんだもん (ノーマル)" }])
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
            .seat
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
    let query: Value = serde_json::from_slice(&sound[WAV_HEAD_BYTES..]).unwrap();
    let moras = &query["accent_phrases"][0]["moras"];
    assert_eq!([&moras[0]["pitch"], &moras[1]["pitch"]], [6.0, 0.0]);

    client.press(row, "synthesize").unwrap();
    client.settle(row);
    assert_eq!(engine.count("/synthesis"), 1, "the artifact is reused");
    client.quit();

    let client = Client::start(dir.path());
    let view = client.view();
    assert_eq!(view["pending"], json!([]));
    assert_eq!(view["endpoints"][0]["origin"], engine.origin);
    assert_eq!(client.node(row, "canvas")["values"], json!([6.0, 3.0]));
    assert_eq!(client.node(row, "select")["options"][1], options[0]);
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
    let client = Client::start(dir.path());
    let row = client.insert("明日");
    assert_eq!(client.view(), Value::Null);
    assert!(client.press(row, "speakers").is_err());
    assert!(client.set_origin(&engine.origin).is_err());

    client.install();
    client.set_origin(&engine.origin).unwrap();
    let error = client.press(row, "speakers").unwrap_err();
    assert!(error.get("en").contains("not approved"), "{error}");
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
    client.desk.decide(&client.plugin, revoke).unwrap();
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
    client.seat.with(delete).unwrap().unwrap();
    drop(gate);
    client.changes.recv_timeout(WAIT).unwrap();
    assert!(client.seat.panel(row).unwrap().is_none());
}

#[test]
fn a_result_never_reaches_another_script_or_a_disabled_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, row) = Client::ready(dir.path(), &engine);
    let desk = client.desk.clone();
    let other = desk.create_script(ProjectId::default(), key("other").script);
    let other = Client::at(&desk, &other.unwrap());

    let gate = engine.gate.lock().unwrap();
    client.choose_style(row, "3");
    assert_eq!(other.insert("明日"), row);
    drop(gate);
    client.settle(row);
    assert_ne!(client.node(row, "canvas"), Value::Null);
    assert_eq!(other.node(row, "canvas"), Value::Null);
    drop(other);

    client.set_text(row, "昨日");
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
    let error = client.panel(row)["error"]["en"].clone();
    assert!(error.as_str().unwrap().contains("no such style"), "{error}");
    client.choose_style(row, "3");
    client.settle(row);
    assert_eq!(client.panel(row)["error"], Value::Null);

    client.set_origin("http://127.0.0.1:1").unwrap();
    client.press(row, "speakers").unwrap();
    client.settle(row);
    assert!(client.panel(row)["error"]["en"].is_string());
}

#[test]
fn a_plugin_commits_and_starts_nothing_for_somebody_who_is_not_allowed_anymore() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, row) = Client::ready(dir.path(), &engine);
    client.choose_style(row, "3");
    client.settle(row);
    client.set_text(row, "昨日");
    let ver = || {
        client
            .seat
            .with(|session| session.window(0, 0).ver)
            .unwrap()
    };
    let is_allowed = Arc::new(AtomicBool::new(true));
    let guard = is_allowed.clone();
    let permit = Permit::new(move |run| {
        if guard.load(Ordering::Relaxed) {
            run();
        }
    });
    let press = |action: &str| {
        let action = action.to_owned();
        let event = Event::Action {
            view: row.into(),
            action,
        };
        let (id, permit) = (&client.plugin, permit.clone());
        client
            .seat
            .send(&author(), Ver::MAX, id, row.into(), event, permit)
    };

    let (asked, before) = (engine.count("/audio_query"), ver());
    let gate = engine.gate.lock().unwrap();
    press("read").unwrap();
    engine.wait_for("/audio_query", asked + 1);
    is_allowed.store(false, Ordering::Relaxed);
    drop(gate);
    client.settle(row);
    assert_eq!(ver(), before);
    assert_eq!(client.panel(row)["error"], Value::Null);
    assert!(press("read").is_err());
    assert_eq!(engine.count("/audio_query"), asked + 1);
    assert_eq!(client.panel(row)["isBusy"], false);

    is_allowed.store(true, Ordering::Relaxed);
    press("read").unwrap();
    client.settle(row);
    assert!(ver() > before);
}

/// Waits for the thread that closes scripts.
fn until(is_done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !is_done() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn insert(seat: &Seat, text: &str) -> RowId {
    let insert = |session: &mut Session| session.insert(&author(), None, Kind::Line, text);
    seat.edit(&author(), insert).unwrap()
}

fn total(seat: &Seat) -> usize {
    seat.with(|session| session.window(0, 0).total).unwrap()
}

#[test]
fn clients_of_one_script_share_it_and_other_scripts_stay_apart() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let made = desk.create_script(ProjectId::default(), key("other").script);
    let project = desk.create_project("another").unwrap();
    let elsewhere = ScriptKey {
        project,
        ..ScriptKey::default()
    };
    let (first, second) = (
        Client::at(&desk, &key("default")),
        desk.seat(&key("default")),
    );
    let (other, elsewhere) = (desk.seat(&made.unwrap()), desk.seat(&elsewhere));
    let (second, other, elsewhere) = (second.unwrap(), other.unwrap(), elsewhere.unwrap());
    let row = first.insert("a");
    insert(&other, "b");
    insert(&other, "c");
    let counts = [&first.seat, &second, &other, &elsewhere].map(total);
    assert_eq!(counts, [1, 1, 2, 0]);
    assert_eq!(desk.open_scripts().len(), 3);

    let plain: PluginId = "viiiv.plain-speaker".to_owned().try_into().unwrap();
    let event = Event::SlotChanged {
        view: row.into(),
        slot: "speaker".to_owned(),
        value: SlotValue::Texts(vec!["ナレーター".to_owned()]),
    };
    let _ = second.send(
        &author(),
        Ver::MAX,
        &plain,
        row.into(),
        event,
        Permit::always(),
    );
    let panels = [&first.seat, &second].map(|seat| {
        let panel = seat.panel(row).unwrap().unwrap();
        serde_json::to_value(panel).unwrap()
    });
    assert_eq!(panels[0], panels[1]);
    assert!(
        second
            .edit(&author(), |session| session.undo(&author()))
            .is_ok()
    );
}

#[test]
fn what_a_plugin_learned_for_one_script_is_known_in_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, row) = Client::ready(dir.path(), &engine);
    let desk = client.desk.clone();
    let other = desk.create_script(ProjectId::default(), key("other").script);
    let other = Client::at(&desk, &other.unwrap());
    let there = other.insert("明日");
    assert_eq!(other.node(there, "select"), Value::Null);
    client.press(row, "speakers").unwrap();
    client.settle(row);
    let options = client.node(row, "select")["options"].clone();
    assert_ne!(options, Value::Null);
    assert_eq!(other.node(there, "select")["options"], options);
}

#[test]
fn a_script_that_nobody_uses_is_closed_after_a_while_and_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let limit = Duration::from_millis(300);
    let desk = Arc::new(Desk::new(dir.path().to_owned()).with_idle_limit(limit));
    let key = ScriptKey::default();
    let seat = desk.seat(&key).unwrap();
    insert(&seat, "kept");
    let shared = seat.clone();
    drop(seat);
    std::thread::sleep(limit * 2);
    assert_eq!(
        desk.open_scripts(),
        std::slice::from_ref(&key),
        "somebody is still there"
    );

    let left = Instant::now();
    drop(shared);
    assert_eq!(
        desk.open_scripts(),
        std::slice::from_ref(&key),
        "it waits for a while"
    );
    until(|| desk.open_scripts().is_empty());
    assert!(left.elapsed() >= limit);
    let folder = default_script(dir.path());
    let written = fs::read_to_string(folder.join("script.jsonl")).unwrap();
    assert!(written.contains("kept"), "{written}");
    assert_eq!(total(&desk.seat(&key).unwrap()), 1);
}

#[test]
fn only_so_many_scripts_are_open_and_the_one_unused_for_longest_makes_room() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let keys: Vec<_> = (0..MAX_OPEN_SCRIPTS + 2)
        .map(|at| {
            let script = key(&format!("s{at}")).script;
            desk.create_script(ProjectId::default(), script).unwrap()
        })
        .collect();
    let mut seats: Vec<_> = keys[..MAX_OPEN_SCRIPTS]
        .iter()
        .map(|key| desk.seat(key).unwrap())
        .collect();
    let extra = &keys[MAX_OPEN_SCRIPTS];
    assert_eq!(desk.seat(extra).err().unwrap(), texts::too_many_scripts());
    assert!(desk.seat(&keys[0]).is_ok(), "it is open already");

    insert(&seats[3], "kept");
    drop(seats.remove(3));
    std::thread::sleep(Duration::from_millis(5));
    drop(seats.remove(0));
    assert!(desk.seat(&key("missing")).is_err());
    assert_eq!(
        desk.open_scripts().len(),
        MAX_OPEN_SCRIPTS,
        "nothing was closed for it"
    );
    let _extra = desk.seat(extra).unwrap();
    let open = desk.open_scripts();
    assert_eq!(open.len(), MAX_OPEN_SCRIPTS);
    assert!(open.contains(&keys[0]) && !open.contains(&keys[3]));
    assert_eq!(total(&desk.seat(&keys[3]).unwrap()), 1);
    assert!(!desk.open_scripts().contains(&keys[0]));
}

#[test]
fn a_running_job_keeps_its_script_open() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, row) = Client::ready(dir.path(), &engine);
    let gate = engine.gate.lock().unwrap();
    client.choose_style(row, "3");
    let desk = client.desk.clone();
    drop(client);
    let uses = || desk.scripts().entries[&ScriptKey::default()].uses;
    assert_eq!(uses(), 1);
    drop(gate);
    until(|| uses() == 0);
    assert_ne!(
        Client::at(&desk, &ScriptKey::default()).node(row, "canvas"),
        Value::Null
    );
}

#[test]
fn people_see_each_other_but_not_themselves() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let seat = desk.seat(&ScriptKey::default()).unwrap();
    let (sender, changes) = mpsc::channel();
    let first = seat.join("1", 0, "PC", Role::Owner, move |change| {
        if matches!(change, Change::People) {
            sender.send(()).unwrap_or_default();
        }
    });
    let second = seat.join("2", 1, "phone", Role::Guest, |_| ());
    second.select(Some(RowId(4)));
    let seen = |place: &Place| serde_json::to_value(place.others()).unwrap();
    let phone = json!([{ "id": second_id(&first), "name": "phone", "role": "guest", "row": 4 }]);
    assert_eq!(seen(&first), phone);
    assert_eq!(seen(&second)[0]["name"], "PC");
    while changes.try_recv().is_ok() {}
    second.select(Some(RowId(4)));
    assert!(changes.try_recv().is_err(), "nothing changed");

    // The connection before may end only after the new one has begun.
    let again = seat.join("2", 2, "phone", Role::Guest, |_| ());
    drop(second);
    assert_eq!(first.others().len(), 1);
    assert_eq!(again.others().len(), 1);
    // It may even take its place later than the new one.
    let shown = second_id(&first);
    let late = seat.join("2", 1, "phone", Role::Guest, |_| ());
    late.select(Some(RowId(9)));
    assert_eq!(second_id(&first), shown);
    drop(late);
    assert_eq!(second_id(&first), shown);
    drop(again);
    assert!(first.others().is_empty());
}

#[test]
fn the_list_of_scripts_tells_what_is_in_them() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let project = ProjectId::default();
    let views = |query: &str| {
        let views = desk.script_views(&project, query).unwrap();
        serde_json::to_value(views).unwrap()
    };
    assert_eq!(views("")[0]["lines"], 0);
    let seat = desk.seat(&ScriptKey::default()).unwrap();
    let row = insert(&seat, "Hello there");
    insert(&seat, "and goodbye");
    let time = Time::new(Some(0), Some(1_500)).unwrap();
    let edits = vec![FieldEdit::SetTime { id: row, time }];
    seat.edit(&author(), |session| {
        session.set_fields(&author(), edits, Ver::MAX)
    })
    .unwrap();
    let is_right = |found: &Value| {
        assert_eq!(found["preview"], "Hello there");
        assert_eq!(
            (&found["lines"], &found["lengthMs"]),
            (&json!(2), &json!(1_500))
        );
        assert_eq!(found["found"], "and goodbye");
        assert!(found["editedMs"].is_number());
    };
    is_right(&views("GOOD")[0]);
    seat.with(|session| session.flush()).unwrap().unwrap();
    drop(seat);
    // The files tell the same as the script that was open.
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    is_right(&serde_json::to_value(desk.script_views(&project, "GOOD").unwrap()).unwrap()[0]);
    assert_eq!(views("missing")[0]["found"], Value::Null);
}

#[test]
fn one_action_changes_several_rows_and_is_undone_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let seat = desk.seat(&ScriptKey::default()).unwrap();
    let rows = ["a", "b"].map(|text| insert(&seat, text));
    let plain: PluginId = "viiiv.plain-speaker".to_owned().try_into().unwrap();
    let speakers = seat.speaker_namespaces().unwrap();
    let assigned = |row: RowId| {
        let ext = seat.with(|session| session.script().ext(row, &speakers[0]).unwrap());
        ext.unwrap().is_some()
    };
    let value = SlotValue::Texts(vec!["a".to_owned()]);
    let change = slots(&rows, "speaker", value);
    let sent = seat.send_slots(&author(), Ver::MAX, &plain, change, Permit::always());
    sent.unwrap();
    assert_eq!(rows.map(assigned), [true, true]);
    seat.edit(&author(), |session| session.undo(&author()))
        .unwrap();
    assert_eq!(rows.map(assigned), [false, false]);
}

fn slots(rows: &[RowId], slot: &str, value: SlotValue) -> SlotsChange {
    SlotsChange {
        surface: Surface::Inspector,
        rows: rows.to_vec(),
        slot: slot.to_owned(),
        value,
    }
}

#[test]
fn many_lines_get_a_voice_at_once_and_only_so_many_jobs_run_together() {
    const LINES: usize = 40;
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, first) = Client::ready(dir.path(), &engine);
    let mut rows = vec![first];
    rows.extend((1..LINES).map(|at| client.insert(&format!("line {at}"))));
    let ver = || client.seat.with(|session| session.script().ver()).unwrap();
    let choose = |style: &str| {
        let change = slots(&rows, "style", SlotValue::Text(style.to_owned()));
        let (id, permit) = (&client.plugin, Permit::always());
        client
            .seat
            .send_slots(&author(), Ver::MAX, id, change, permit)
            .unwrap();
    };

    let gate = engine.gate.lock().unwrap();
    let before = ver();
    // The jobs that still wait for the first choice give way to those of the second.
    for style in ["4", "3"] {
        choose(style);
    }
    assert_eq!(ver(), before + 2, "one commit for each choice");
    engine.wait_for("/audio_query", 16);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(engine.count("/audio_query"), 16);
    assert!(rows.iter().all(|row| client.panel(*row)["isBusy"] == true));
    client.set_text(rows[LINES - 1], "changed while its job waits");
    drop(gate);
    for row in &rows {
        client.settle(*row);
    }
    assert_eq!(engine.count("/audio_query"), 16 + LINES - 1);
    for row in &rows[..LINES - 1] {
        assert_ne!(client.node(*row, "canvas"), Value::Null);
    }
    assert_eq!(client.node(rows[LINES - 1], "select")["value"], "3");
    client.quit();
}

#[test]
fn jobs_that_wait_do_not_start_for_somebody_who_is_not_allowed_anymore() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, first) = Client::ready(dir.path(), &engine);
    let mut rows = vec![first];
    rows.extend((1..20).map(|_| client.insert("line")));
    let is_allowed = Arc::new(AtomicBool::new(true));
    let guard = is_allowed.clone();
    let permit = Permit::new(move |run| {
        if guard.load(Ordering::Relaxed) {
            run();
        }
    });
    let gate = engine.gate.lock().unwrap();
    let change = slots(&rows, "style", SlotValue::Text("3".to_owned()));
    let sent = client
        .seat
        .send_slots(&author(), Ver::MAX, &client.plugin, change, permit);
    sent.unwrap();
    engine.wait_for("/audio_query", 16);
    is_allowed.store(false, Ordering::Relaxed);
    drop(gate);
    for row in &rows {
        client.settle(*row);
        assert_eq!(client.node(*row, "canvas"), Value::Null);
    }
    assert_eq!(engine.count("/audio_query"), 16);
}

#[test]
fn a_change_of_too_many_rows_or_of_too_much_is_refused() {
    let rows = |count: u64| (1..=count).map(RowId).collect::<Vec<_>>();
    let text = |bytes: usize| SlotValue::Text("x".repeat(bytes));
    let check = |rows: &[RowId], value| slots(rows, "slot", value).check();
    check(&rows(1_000), text(1_000)).unwrap();
    check(&rows(1), text(1 << 20)).unwrap();
    assert!(check(&rows(1_001), text(1)).is_err());
    assert!(check(&[RowId(1), RowId(1)], text(1)).is_err());
    assert!(check(&rows(1_000), text(5_000)).is_err());
    let names = SlotValue::Texts(vec![String::new(); 1_000]);
    assert!(check(&rows(1_000), names).is_err());
}

#[test]
fn the_list_of_scripts_tells_who_speaks_in_them() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client {
        plugin: "viiiv.plain-speaker".to_owned().try_into().unwrap(),
        ..Client::start(dir.path())
    };
    let speakers = |desk: &Arc<Desk>| {
        let views = desk.script_views(&ProjectId::default(), "").unwrap();
        serde_json::to_value(views).unwrap()[0]["speakers"].clone()
    };
    assert_eq!(speakers(&client.desk), json!([]));
    let picker = View {
        surface: Surface::SpeakerPicker,
        row: None,
    };
    let name = SlotValue::Text("ずんだ".to_owned());
    client.set(picker, "name:a", name).unwrap();
    let cast = json!([
        { "en": "Narration", "ja": "ナレーション" },
        "ずんだ",
        { "en": "Speaker B", "ja": "話者 B" },
        { "en": "Speaker C", "ja": "話者 C" },
    ]);
    assert_eq!(speakers(&client.desk), cast);
    client
        .seat
        .with(|session| session.flush())
        .unwrap()
        .unwrap();
    client.quit();
    assert_eq!(speakers(&Arc::new(Desk::new(dir.path().to_owned()))), cast);
}

#[test]
fn whoever_works_on_a_script_that_is_renamed_or_deleted_sees_it_closed() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let old = desk
        .create_script(ProjectId::default(), key("old").script)
        .unwrap();
    let seat = desk.seat(&old).unwrap();
    let (tell, told) = mpsc::channel();
    let _place = seat.join("me", 0, "me", Role::Owner, move |_| tell.send(()).unwrap());
    insert(&seat, "kept");
    told.try_iter().for_each(drop);

    let new = desk.rename_script(&old, key("new").script).unwrap();
    assert!(told.try_recv().is_ok());
    assert!(seat.with(|_| ()).is_err());
    assert!(desk.seat(&old).is_err());
    let moved = desk.seat(&new).unwrap();
    assert_eq!(total(&moved), 1);

    desk.delete_script(&new).unwrap();
    assert!(moved.with(|_| ()).is_err());
    assert!(desk.delete_script(&new).is_err());
    // A new script of the same name starts with nothing.
    desk.create_script(ProjectId::default(), key("new").script)
        .unwrap();
    assert_eq!(total(&desk.seat(&new).unwrap()), 0);
}

fn second_id(place: &Place) -> Value {
    serde_json::to_value(place.others()).unwrap()[0]["id"].clone()
}

#[test]
fn a_registered_project_is_shared_until_it_is_taken_off_the_list() {
    let (dir, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let path = outside.path().to_str().unwrap();
    let project = desk.register_project(path, true).unwrap();
    let script = key("第1話").script;
    let made = desk.create_script(project.clone(), script).unwrap();
    let seat = desk.seat(&made).unwrap();
    insert(&seat, "kept");
    desk.unregister_project(&project).unwrap();
    assert!(seat.with(|_| ()).is_err());
    assert!(desk.seat(&made).is_err());

    let project = desk.register_project(path, true).unwrap();
    assert_ne!(
        project, made.project,
        "an old permission does not come back"
    );
    let again = ScriptKey { project, ..made };
    assert_eq!(total(&desk.seat(&again).unwrap()), 1);
}

#[test]
fn the_store_and_its_errors_are_in_every_language() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Desk::new(dir.path().to_owned()));
    let StoreView {
        plugins, offers, ..
    } = desk.store().unwrap().plugins;
    let shown = serde_json::to_value((plugins, offers)).unwrap();
    let views = shown.as_array().unwrap().iter();
    let views: Vec<_> = views.flat_map(|it| it.as_array().unwrap()).collect();
    assert_eq!(views.len(), 12);
    for view in views {
        for text in [&view["name"], &view["description"]] {
            let is_translated = text["en"].is_string() && text["ja"].is_string();
            let names = [
                "VOICEVOX",
                "COEIROINK",
                "VoiSona",
                "VOICEPEAK",
                "A.I.VOICE2",
            ];
            assert!(
                is_translated || names.iter().any(|name| text == name),
                "{text}"
            );
        }
    }
    let missing = ScriptKey {
        script: ScriptId::try_from("missing".to_owned()).unwrap(),
        ..ScriptKey::default()
    };
    let error = desk.seat(&missing).err().unwrap();
    assert_eq!(error.get("en"), "this Script does not exist");
    assert_eq!(error.get("ja"), "この台本はありません");
}
