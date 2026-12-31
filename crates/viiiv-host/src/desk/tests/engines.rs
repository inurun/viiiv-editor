use viiiv_plugin_host::Login;

use super::*;

pub(super) const VOICEVOX: &str = "viiiv.voicevox";
pub(super) const COEIROINK: &str = "viiiv.coeiroink";
const VOISONA: &str = "viiiv.voisona";
/// `me:secret`
const AUTHORIZATION: &str = "Basic bWU6c2VjcmV0";
const HANA: &str = "hana_ja_JP";

struct Asked {
    /// Such as `GET /speakers`, without the query.
    route: String,
    query: String,
    body: Value,
    authorization: Option<String>,
}

type Answer = (u16, Vec<u8>);

/// A server on this PC that answers with `answer` and remembers what it was asked.
pub(super) struct Mock {
    origin: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Mock {
    fn start(answer: impl Fn(&Asked) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let asked: Arc<Mutex<Vec<Asked>>> = Arc::default();
        let (log, answer) = (asked.clone(), Arc::new(answer));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (log, answer) = (log.clone(), answer.clone());
                std::thread::spawn(move || {
                    let mut stream = stream.unwrap();
                    let asked = read(&stream);
                    let (status, body) = answer(&asked);
                    log.lock().unwrap().push(asked);
                    let length = body.len();
                    let head = format!(
                        "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n"
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(&body).unwrap();
                });
            }
        });
        Self { origin, asked }
    }

    fn count(&self, route: &str) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|asked| asked.route == route).count()
    }

    /// The last body for the route.
    fn body(&self, route: &str) -> Value {
        let asked = self.asked.lock().unwrap();
        let mut asked = asked.iter().rev();
        asked
            .find(|asked| asked.route == route)
            .unwrap()
            .body
            .clone()
    }
}

fn read(stream: &TcpStream) -> Asked {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut parts = line.split(' ');
    let (method, target) = (parts.next().unwrap(), parts.next().unwrap());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (mut length, mut authorization) = (0, None);
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        let Some((name, value)) = header.trim().split_once(": ") else {
            break;
        };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().unwrap(),
            "authorization" => authorization = Some(value.to_owned()),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    Asked {
        route: format!("{method} {path}"),
        query: query.to_owned(),
        body: serde_json::from_slice(&body).unwrap_or_default(),
        authorization,
    }
}

fn ok(body: &Value) -> Answer {
    (200, body.to_string().into_bytes())
}

/// 100 ms at `rate`, always at the same level.
pub(super) fn sound(rate: u32, level: i16) -> Vec<u8> {
    let samples = (0..rate / 10).flat_map(|_| level.to_le_bytes());
    let mut wav = wav(&samples.collect::<Vec<_>>());
    wav[24..28].copy_from_slice(&rate.to_le_bytes());
    wav[28..32].copy_from_slice(&(rate * 2).to_le_bytes());
    wav
}

pub(super) fn voicevox() -> Mock {
    Mock::start(|asked| match asked.route.as_str() {
        "POST /audio_query" => ok(&json!({
            "accent_phrases": [{ "moras": [{ "text": "ア", "pitch": 5.0 }] }],
            "asked": asked.query,
        })),
        "POST /synthesis" => (200, sound(24_000, 1_000)),
        _ => (404, Vec::new()),
    })
}

/// Fails for a text with `読めない`, as the app does for what it cannot read.
pub(super) fn coeiroink() -> Mock {
    Mock::start(|asked| match asked.route.as_str() {
        "GET /v1/speakers_path_variant" => ok(&json!([{
            "speakerName": "つくよみ", "speakerUuid": "u", "version": "1", "pathPortrait": "",
            "styles": [{ "styleName": "れいせい", "styleId": 0 }, { "styleName": "げんき", "styleId": 1 }],
        }])),
        "POST /v1/estimate_prosody" => ok(&json!({ "plain": [], "detail": [[
            { "phoneme": "a", "hira": "あ", "accent": 0 }, { "phoneme": "i", "hira": "い", "accent": 1 },
        ]] })),
        "POST /v1/synthesis" if asked.body["text"].as_str().unwrap().contains("読めない") => {
            (500, b"Internal Server Error".to_vec())
        }
        "POST /v1/synthesis" => (200, sound(44_100, 2_000)),
        _ => (404, Vec::new()),
    })
}

/// Keeps only a few finished requests, and speaks with another voice if it does not have the one that is asked for.
#[derive(Default)]
struct Queue {
    next: usize,
    /// How often each was looked at, or nothing once it was done, from the oldest.
    requests: Vec<(String, usize)>,
}

const MAX_KEPT: usize = 20;
/// So many others overtake it that the app would forget it.
const SLOW: &str = "id-7";

fn voisona() -> Mock {
    let queue = Mutex::new(Queue::default());
    Mock::start(move |asked| {
        if asked.authorization.as_deref() != Some(AUTHORIZATION) {
            return (401, Vec::new());
        }
        let (method, path) = asked.route.split_once(" /api/talk/v1/").unwrap();
        if path == format!("speech-syntheses/{SLOW}/wav") {
            std::thread::sleep(Duration::from_secs(2));
        }
        let mut queue = queue.lock().unwrap();
        let parts: Vec<_> = path.split('/').collect();
        match (method, &parts[..]) {
            ("GET", ["voices"]) => ok(&json!({ "items": [{
                "voice_name": HANA, "voice_version": "2.0.0", "languages": ["ja_JP"],
                "display_names": [{ "language": "ja_JP", "name": "花" }],
            }] })),
            ("GET", ["voices", HANA, "2.0.0"]) => ok(&json!({
                "voice_name": HANA, "voice_version": "2.0.0", "languages": ["ja_JP"],
                "style_names": ["Calm", "Happy"], "default_style_weights": [1.0, 0.0],
            })),
            ("POST", [_]) => {
                if queue.requests.len() >= MAX_KEPT {
                    let done = queue.requests.iter().position(|(_, looks)| *looks > 1);
                    let Some(done) = done else {
                        return (409, Vec::new());
                    };
                    queue.requests.remove(done);
                }
                queue.next += 1;
                let uuid = format!("id-{}", queue.next);
                queue.requests.push((uuid.clone(), 0));
                (201, json!({ "uuid": uuid }).to_string().into_bytes())
            }
            ("GET", [_, uuid]) => {
                let mut requests = queue.requests.iter_mut();
                let Some((_, looks)) = requests.find(|(id, _)| id == uuid) else {
                    return (404, Vec::new());
                };
                *looks += 1;
                let state = ["queued", "succeeded"][usize::from(*looks > 1)];
                ok(&json!({ "uuid": uuid, "state": state, "voice_name": HANA,
                    "analyzed_text": r#"<word hl="lh" pronunciation="アイ">"# }))
            }
            ("DELETE", [_, uuid]) => {
                queue.requests.retain(|(id, _)| id != uuid);
                ok(&json!({}))
            }
            ("GET", [_, uuid, "wav"]) => {
                if queue.requests.iter().any(|(id, _)| id == uuid) {
                    return (200, sound(48_000, 3_000));
                }
                (404, Vec::new())
            }
            _ => (404, Vec::new()),
        }
    })
}

pub(super) const PICKER: View = View {
    surface: Surface::SpeakerPicker,
    row: None,
};
pub(super) const SETTINGS: View = View {
    surface: Surface::SettingsPage,
    row: None,
};

impl Client {
    /// The same script for another plugin that is installed, approved and at its server.
    pub(super) fn with_engine(&self, plugin: &str, endpoint: &str, server: &Mock) -> Self {
        let client = self.using(plugin);
        client.install();
        client.approve();
        let origin = Origin::try_from(server.origin.clone()).unwrap();
        let set = |settings: &mut Settings, manifest: &Manifest| {
            settings.set_origin(manifest, endpoint, Some(origin))
        };
        client.desk.decide(&client.plugin, set).unwrap();
        client
    }

    fn log_in(&self, password: &str) {
        let login = Login {
            user: "me".into(),
            password: password.into(),
        };
        let set = |settings: &mut Settings, manifest: &Manifest| {
            settings.set_login(manifest, "app", Some(login))
        };
        self.desk.decide(&self.plugin, set).unwrap();
    }

    pub(super) fn add_speaker(&self, id: &str, voices: &Value) {
        let speaker = json!({ "id": id, "name": id, "voices": voices }).to_string();
        let speakers = self.using("viiiv.plain-speaker");
        let added = SlotValue::Texts(vec![speaker]);
        speakers.set(PICKER, "add", added).unwrap();
    }

    pub(super) fn line_of(&self, speaker: &str, text: &str) -> RowId {
        let row = self.append(text);
        let speakers = self.using("viiiv.plain-speaker");
        let chosen = SlotValue::Texts(vec![speaker.to_owned()]);
        speakers.set(row, "speaker", chosen).unwrap();
        row
    }

    pub(super) fn make_all(&self) -> Value {
        self.update_voices();
        self.wait_for_voices()
    }
}

#[test]
fn lines_of_three_engines_are_made_together_and_become_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let engines = [voicevox(), coeiroink(), voisona()];
    let zundamon = client.with_engine(VOICEVOX, "engine", &engines[0]);
    let tsukuyomi = client.with_engine(COEIROINK, "engine", &engines[1]);
    let hana = client.with_engine(VOISONA, "app", &engines[2]);
    hana.log_in("secret");
    client.add_speaker("z", &json!({ VOICEVOX: "3" }));
    client.add_speaker("t", &json!({ COEIROINK: "u:0" }));
    client.add_speaker("h", &json!({ VOISONA: format!("ja_JP:{HANA}") }));
    let first = client.line_of("z", "ずんだ");
    let second = client.line_of("t", "つくよみ");
    let third = client.line_of("h", "花");
    client.line_of("h", "……");

    assert_eq!(client.voices()["missing"], 3);
    let voices = client.make_all();
    assert_eq!(
        (&voices["missing"], &voices["failed"]),
        (&json!(0), &Value::Null)
    );
    // Three sounds of 100 ms and two gaps.
    assert_eq!(voices["lengthMs"], 900);
    let synthesis = [
        "POST /synthesis",
        "POST /v1/synthesis",
        "POST /api/talk/v1/speech-syntheses",
    ];
    let counts = || [0, 1, 2].map(|at| engines[at].count(synthesis[at]));
    assert_eq!(counts(), [1, 1, 1]);
    for (engine, row) in [(&zundamon, first), (&tsukuyomi, second), (&hana, third)] {
        let line = client.seat.heard(Some(row), 0).unwrap().line.unwrap();
        assert_eq!(line.voice.unwrap().plugin, engine.plugin);
    }
    let kept = client.seat.speaker_namespaces().unwrap();
    assert_eq!(kept.len(), 1, "only one plugin says who speaks");

    let export = client.using("viiiv.audio-export");
    export.approve();
    let target = View {
        surface: Surface::ExportTarget,
        row: None,
    };
    let export_at = |rate: &str| {
        let rate = SlotValue::Text(rate.to_owned());
        export.set(target, "rate", rate).unwrap();
        export.press(target, "export").unwrap();
        export.settle(target);
        assert_eq!(export.panel(target)["error"], Value::Null);
        fs::read(dir.path().join("projects/default/exports/default.wav")).unwrap()
    };
    for (choice, rate) in [("same", 24_000_u32), ("48000", 48_000)] {
        let file = export_at(choice);
        assert_eq!(file[24..28], rate.to_le_bytes());
        let samples = file[WAV_HEAD_BYTES..].chunks_exact(2);
        let samples: Vec<_> = samples
            .map(|it| i16::from_le_bytes([it[0], it[1]]))
            .collect();
        assert_eq!(samples.len(), rate as usize * 9 / 10);
        // The middle of each sound, and of the silence between them.
        let at = |ms: usize| samples[ms * rate as usize / 1_000];
        for (ms, level) in [(50, 1_000), (250, 0), (450, 2_000), (650, 0), (850, 3_000)] {
            assert!((at(ms) - level).abs() <= 1, "{choice} {ms} {}", at(ms));
        }
    }

    client.set_text(second, "つくよみ！");
    assert_eq!(client.voices()["missing"], 1);
    client.make_all();
    assert_eq!(
        counts(),
        [1, 2, 1],
        "only the changed line is asked for again"
    );
    let louder = SlotValue::Number(1.5);
    tsukuyomi.set(SETTINGS, "volume", louder).unwrap();
    assert_eq!(client.voices()["missing"], 1);
    client.make_all();
    assert_eq!(
        counts(),
        [1, 3, 1],
        "a setting of one engine leaves the others alone"
    );
    client.set_text(second, "つくよみ");
    tsukuyomi.set(SETTINGS, "volume", SlotValue::Unset).unwrap();
    assert_eq!(
        client.voices()["missing"],
        0,
        "what was made before is still there"
    );
}

#[test]
fn a_speaker_that_moves_to_another_engine_takes_the_line_along() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let engines = [voicevox(), coeiroink()];
    let zundamon = client.with_engine(VOICEVOX, "engine", &engines[0]);
    client.with_engine(COEIROINK, "engine", &engines[1]);
    client.add_speaker("t", &json!({ COEIROINK: "u:0" }));
    let row = client.append("台詞");
    zundamon.choose_style(row, "3");
    zundamon.settle(row);
    client.make_all();
    let speaks = || {
        let line = client.seat.heard(Some(row), 0).unwrap().line;
        line.and_then(|line| line.voice).map(|voice| voice.plugin)
    };
    assert_eq!(speaks(), Some(zundamon.plugin.clone()));

    let speakers = client.using("viiiv.plain-speaker");
    let chosen = SlotValue::Texts(vec!["t".to_owned()]);
    speakers.set(row, "speaker", chosen).unwrap();
    assert_eq!(speaks(), None);
    client.make_all();
    assert_eq!(speaks().unwrap().as_str(), COEIROINK);
}

#[test]
fn coeiroink_reads_speaks_fails_and_is_asked_again() {
    let dir = tempfile::tempdir().unwrap();
    let app = coeiroink();
    let client = Client::start(dir.path()).with_engine(COEIROINK, "engine", &app);
    client.press(PICKER, "speakers").unwrap();
    client.settle(PICKER);
    let voice = client.node(PICKER, "text");
    assert_eq!(
        (&voice["id"], &voice["text"]),
        (&json!("voice:u:0"), &json!("つくよみ"))
    );
    client.add_speaker("t", &json!({ COEIROINK: "u:0" }));
    let row = client.line_of("t", "読めない");

    let failed = client.make_all();
    assert_eq!(failed["failed"]["count"], 1);
    let reason = failed["failed"]["reason"]["en"].as_str().unwrap();
    assert!(reason.contains("500"), "{reason}");
    client.set_text(row, "読める");
    let made = client.make_all();
    assert_eq!(
        (&made["missing"], &made["failed"]),
        (&json!(0), &Value::Null)
    );

    let form = View {
        surface: Surface::LineForm,
        row: Some(row),
    };
    client
        .set(form, "style", SlotValue::Text("u:1".into()))
        .unwrap();
    client.set(row, "speed", SlotValue::Number(1.25)).unwrap();
    client.press(row, "read").unwrap();
    client.settle(row);
    let accents = SlotValue::Numbers(vec![1.0, 0.0]);
    client.set(row, "accent", accents).unwrap();
    client.make_all();
    let body = app.body("POST /v1/synthesis");
    assert_eq!(
        (&body["styleId"], &body["speedScale"]),
        (&json!(1), &json!(1.25))
    );
    assert_eq!(body["prosodyDetail"][0][0]["accent"], 1);
    assert_eq!(client.sound(row), sound(44_100, 2_000));
}

#[test]
fn voisona_needs_a_login_that_nobody_can_read() {
    let dir = tempfile::tempdir().unwrap();
    let app = voisona();
    let client = Client::start(dir.path()).with_engine(VOISONA, "app", &app);
    let error = || {
        client.press(PICKER, "speakers").unwrap();
        client.settle(PICKER);
        client.panel(PICKER)["error"]["en"].clone()
    };
    let login = || client.view()["endpoints"][0]["login"].clone();
    assert_eq!(login(), json!({ "user": null }));
    assert!(error().as_str().unwrap().contains("needs a user name"));
    client.log_in("wrong");
    assert!(error().as_str().unwrap().contains("refused"));
    client.log_in("secret");
    assert_eq!(error(), Value::Null);
    assert_eq!(login(), json!({ "user": "me" }));
    let store = serde_json::to_string(&client.desk.store().unwrap()).unwrap();
    assert!(!store.contains("secret"));

    let voice = client.node(PICKER, "text");
    assert_eq!(voice["id"], format!("voice:ja_JP:{HANA}"));
    client.add_speaker("h", &json!({ VOISONA: format!("ja_JP:{HANA}") }));
    let row = client.line_of("h", "花");
    let form = View {
        surface: Surface::LineForm,
        row: Some(row),
    };
    let happy = SlotValue::Text("1".into());
    client.set(form, "style", happy).unwrap();
    client.press(row, "read").unwrap();
    client.settle(row);
    let accents = SlotValue::Numbers(vec![1.0, 0.0]);
    client.set(row, "accent", accents).unwrap();
    client.make_all();
    let body = app.body("POST /api/talk/v1/speech-syntheses");
    let weights = &body["global_parameters"]["style_weights"];
    assert_eq!(*weights, json!([0.0, 1.0]));
    assert_eq!(
        body["analyzed_text"],
        r#"<word hl="hl" pronunciation="アイ">"#
    );
    assert_eq!(client.sound(row), sound(48_000, 3_000));

    let gone = SlotValue::Text("ja_JP:gone".into());
    client.set(row, "voice", gone).unwrap();
    let failed = client.make_all();
    let reason = failed["failed"]["reason"]["en"].as_str().unwrap();
    assert!(reason.contains("“gone”"), "{reason}");
}

#[test]
fn many_lines_are_fetched_before_voisona_forgets_them() {
    let dir = tempfile::tempdir().unwrap();
    let app = voisona();
    let client = Client::start(dir.path()).with_engine(VOISONA, "app", &app);
    client.log_in("secret");
    client.add_speaker("h", &json!({ VOISONA: format!("ja_JP:{HANA}") }));
    let lines = MAX_KEPT * 3;
    for at in 0..lines {
        client.line_of("h", &format!("花 {at}"));
    }
    let voices = client.make_all();
    assert_eq!(
        (&voices["missing"], &voices["failed"]),
        (&json!(0), &Value::Null)
    );
    assert_eq!(app.count("POST /api/talk/v1/speech-syntheses"), lines);
}
