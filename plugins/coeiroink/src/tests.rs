use serde_json::{Value, json};
use viiiv_plugin::{Action, Script, Time};

use super::*;

const TEXT: &str = "はい、え？";
const SPEAKERS_JSON: &str = r#"[
    {"speakerName":"A","speakerUuid":"u-a","version":"1","pathPortrait":"p","styles":[
        {"styleName":"x","styleId":1,"pathIcon":"i"},{"styleName":"y","styleId":2}]},
    {"speakerName":"B","speakerUuid":"u-b","styles":[{"styleName":"z","styleId":3}]}]"#;
const CAST: &str = r#"{"speakers":[{"id":"a","name":"A","voices":{"viiiv.coeiroink":"u-a:1"}},
    {"id":"v","name":"V","voices":{"viiiv.voicevox":"3"}},{"id":"n","name":"N"}]}"#;

fn ext(namespace: &str, value: &str) -> Ext {
    Ext {
        namespace: namespace.into(),
        auto: false,
        value: value.into(),
    }
}

fn line(text: &str, speaker: &str, own: Option<&str>) -> Row {
    let mut exts = vec![ext("speaker", &json!({ "speaker": speaker }).to_string())];
    exts.extend(own.map(|own| ext(NAMESPACE, own)));
    Row {
        id: 1,
        kind: RowKind::Line,
        text: text.into(),
        time: Time::UNSET,
        ext: exts,
    }
}

fn context(setup: Option<&str>) -> Context {
    let mut settings = vec![ext("speaker", CAST)];
    settings.extend(setup.map(|setup| ext(NAMESPACE, setup)));
    Context {
        data: Some(SPEAKERS_JSON.into()),
        settings,
    }
}

fn view(surface: Surface, row: &Row) -> View {
    View {
        surface,
        subject: Subject::Row(row.clone()),
    }
}

fn script() -> View {
    View {
        surface: Surface::SpeakerPicker,
        subject: Subject::Script(Script {
            id: "script-1".into(),
            name: "main".into(),
            total: 0,
            rows: Vec::new(),
            selected: None,
        }),
    }
}

fn press(row: &Row, action: &str, setup: Option<&str>) -> Result<Vec<Request>, Text> {
    let event = Event::Action(Action {
        view: view(Surface::Inspector, row),
        action: action.into(),
    });
    Coeiroink::update(event, context(setup))
}

fn set(view: View, slot: &str, value: SlotValue) -> Result<Vec<Request>, Text> {
    let slot = slot.into();
    let event = Event::SlotChanged(SlotChange { view, slot, value });
    Coeiroink::update(event, context(None))
}

fn finished(id: &str, row: Option<Row>, output: Result<&str, &str>) -> Result<Vec<Request>, Text> {
    let output = output.map(Into::into).map_err(Text::plain);
    let id = id.into();
    let event = Event::JobFinished(JobResult { id, row, output });
    Coeiroink::update(event, context(None))
}

fn call_of(requests: &[Request]) -> &HttpCall {
    match requests {
        [
            Request::StartJob(Job {
                task: Task::SendHttp(call),
                ..
            }),
        ] => call,
        other => panic!("{other:?}"),
    }
}

fn body(row: &Row, setup: Option<&str>) -> Value {
    let requests = press(row, SYNTHESIZE, setup).unwrap();
    serde_json::from_str(call_of(&requests).body.as_deref().unwrap()).unwrap()
}

fn written(requests: Vec<Request>) -> Option<String> {
    match requests.into_iter().next() {
        Some(Request::WriteExt(ExtWrite { value, .. })) => value,
        other => panic!("{other:?}"),
    }
}

fn artifact(row: &Row, setup: Option<&str>) -> Option<String> {
    let nodes = Coeiroink::render(view(Surface::LineRow, row), context(setup));
    nodes.into_iter().find_map(|node| match node.kind {
        UiKind::Audio(audio) => Some(audio.artifact),
        _ => None,
    })
}

fn kind(surface: Surface, row: &Row, id: &str) -> Option<UiKind> {
    let mut nodes = Coeiroink::render(view(surface, row), context(None)).into_iter();
    nodes.find(|node| node.id == id).map(|node| node.kind)
}

fn prosody() -> String {
    json!({"plain": [], "detail": [
        [{"phoneme": "h-a", "hira": "は", "accent": 1}, {"phoneme": "i", "hira": "い", "accent": 0}],
        [{"phoneme": "_", "hira": "、", "accent": 0}],
        [{"phoneme": "e", "hira": "え", "accent": 1}, {"phoneme": "?", "hira": "？", "accent": 0}],
    ]})
    .to_string()
}

fn read() -> Row {
    let row = line(TEXT, "a", None);
    let read = finished(READ, Some(row), Ok(&prosody())).unwrap();
    line(TEXT, "a", Some(&written(read).unwrap()))
}

#[test]
fn a_line_is_synthesized_with_one_request() {
    let row = line(TEXT, "a", None);
    let requests = press(&row, SYNTHESIZE, None).unwrap();
    let call = call_of(&requests);
    assert_eq!(call.route, route(Method::Post, SYNTHESIS));
    assert_eq!(call.save_as, artifact(&row, None));
    assert_eq!(
        body(&row, None),
        json!({
            "speakerUuid": "u-a", "styleId": 1, "text": TEXT, "speedScale": 1.0,
            "pitchScale": 0.0, "intonationScale": 1.0, "volumeScale": 1.0,
            "prePhonemeLength": 0.1, "postPhonemeLength": 0.1, "outputSamplingRate": 44_100,
        })
    );
}

#[test]
fn the_settings_of_the_script_hold_until_a_line_has_its_own() {
    let setup = Some(r#"{"dials":{"speed":1.5,"volume":0.5}}"#);
    let plain = line(TEXT, "a", None);
    let own = line(TEXT, "a", Some(r#"{"dials":{"speed":0.8}}"#));
    assert_eq!(body(&plain, setup)["speedScale"], 1.5);
    assert_eq!(body(&own, setup)["speedScale"], 0.8);
    assert_eq!(body(&own, setup)["volumeScale"], 0.5);
    // Only what the setting changes is out of date.
    assert_ne!(artifact(&plain, None), artifact(&plain, setup));
    let louder = Some(r#"{"dials":{"speed":1.5}}"#);
    let full = line(TEXT, "a", Some(r#"{"dials":{"speed":1,"volume":1}}"#));
    assert_eq!(artifact(&full, louder), artifact(&full, setup));

    let change = |view| written(set(view, "speed", SlotValue::Number(1.2)).unwrap());
    let expected = Some(r#"{"dials":{"speed":1.2}}"#.to_owned());
    assert_eq!(change(view(Surface::Inspector, &plain)), expected);
    assert_eq!(change(script()), expected);
    assert_eq!(written(press(&own, RESET_DIALS, None).unwrap()), None);
}

#[test]
fn only_lines_of_this_engine_are_spoken() {
    let own = Some(r#"{"style":"u-b:3"}"#);
    for (row, is_spoken) in [
        (line(TEXT, "a", None), true),
        (line(TEXT, "a", own), true),
        (line(TEXT, "n", own), true),
        (line(TEXT, "n", None), false),
        (line(TEXT, "v", None), false),
        (line(TEXT, "v", own), false),
        (line("……", "a", None), false),
    ] {
        assert_eq!(artifact(&row, None).is_some(), is_spoken, "{row:?}");
        assert_eq!(press(&row, SYNTHESIZE, None).is_ok(), is_spoken);
    }
    let elsewhere = line(TEXT, "v", own);
    for surface in [Surface::Inspector, Surface::LineForm] {
        let nodes = Coeiroink::render(view(surface, &elsewhere), context(None));
        assert_eq!(nodes.len(), 1);
    }
}

#[test]
fn a_line_can_be_spoken_in_another_style_of_its_speaker() {
    let row = line(TEXT, "a", None);
    let Some(UiKind::Select(select)) = kind(Surface::LineForm, &row, STYLE) else {
        panic!("no select");
    };
    let options = select
        .options
        .iter()
        .map(|it| (&*it.value, it.label.get("en")));
    assert_eq!(
        options.collect::<Vec<_>>(),
        [("u-a:1", "x"), ("u-a:2", "y")]
    );
    assert_eq!(select.value.as_deref(), Some("u-a:1"));

    let choose = |row: &Row, style: &str| {
        let value = SlotValue::Text(style.into());
        set(view(Surface::LineForm, row), STYLE, value)
    };
    let own = written(choose(&row, "u-a:2").unwrap()).unwrap();
    assert_eq!(own, r#"{"style":"u-a:2"}"#);
    let own = line(TEXT, "a", Some(&own));
    assert_eq!(body(&own, None)["styleId"], 2);
    for style in ["u-a:1", OF_SPEAKER] {
        assert_eq!(written(choose(&own, style).unwrap()), None, "{style}");
    }
    for style in ["", "u-a", ":1", "u-a:x"] {
        assert!(choose(&row, style).is_err(), "{style}");
    }
    let alone = line(TEXT, "a", Some(r#"{"style":"u-b:3"}"#));
    assert!(kind(Surface::LineForm, &alone, STYLE).is_none());
}

#[test]
fn a_changed_accent_is_sent_and_returns_with_it() {
    let row = read();
    let Some(UiKind::Canvas(canvas)) = kind(Surface::Inspector, &row, ACCENT) else {
        panic!("no canvas");
    };
    assert_eq!(canvas.labels, ["は", "い", "え"]);
    assert_eq!(canvas.values, [1.0, 0.0, 1.0]);
    // A reading alone changes nothing that is heard.
    assert_eq!(artifact(&row, None), artifact(&line(TEXT, "a", None), None));

    let paint = |values: &[f64]| {
        let value = SlotValue::Numbers(values.into());
        set(view(Surface::Inspector, &row), ACCENT, value)
    };
    let edited = written(paint(&[0.2, 0.7, 1.0]).unwrap()).unwrap();
    let edited = line(TEXT, "a", Some(&edited));
    assert_ne!(artifact(&edited, None), artifact(&row, None));
    let detail = &body(&edited, None)["prosodyDetail"];
    let accents = detail.as_array().unwrap().iter().flat_map(|phrase| {
        let moras = phrase.as_array().unwrap().iter();
        moras.map(|mora| mora["accent"].as_u64().unwrap())
    });
    assert_eq!(accents.collect::<Vec<_>>(), [0, 1, 0, 1, 0]);

    let again = finished(READ, Some(edited.clone()), Ok(&prosody())).unwrap();
    let again = line(TEXT, "a", written(again).as_deref());
    assert_eq!(artifact(&again, None), artifact(&edited, None));
    let reset = written(press(&edited, RESET_ACCENT, None).unwrap());
    let reset = line(TEXT, "a", reset.as_deref());
    assert_eq!(artifact(&reset, None), artifact(&row, None));
    for values in [&[][..], &[1.0; 4]] {
        assert!(paint(values).is_err());
    }

    let ext = edited.ext[1].value.clone();
    let other = line("いや", "a", Some(&ext));
    assert!(kind(Surface::Inspector, &other, "outdated").is_some());
    assert!(body(&other, None).get("prosodyDetail").is_none());
}

#[test]
fn an_older_app_is_asked_for_the_list_with_pictures() {
    let listed = finished(LIST_SPEAKERS, None, Ok(SPEAKERS_JSON)).unwrap();
    let [Request::WriteData(Some(data))] = &listed[..] else {
        panic!("{listed:?}");
    };
    assert!(!data.contains("path"), "{data}");
    let requests = finished(LIST_SPEAKERS, None, Err("404 Not Found")).unwrap();
    assert_eq!(call_of(&requests).route.path, SPEAKERS);
    let old = SPEAKERS_JSON.replace("pathPortrait", "base64Portrait");
    let listed = finished(LIST_WITH_PICTURES, None, Ok(&old)).unwrap();
    assert!(matches!(&listed[..], [Request::WriteData(Some(it))] if it == data));
    assert!(finished(LIST_SPEAKERS, None, Err("refused")).is_err());

    let nodes = Coeiroink::render(script(), context(None)).into_iter();
    let voices = nodes.filter_map(|node| match node.kind {
        UiKind::Text(name) => Some((node.id, name)),
        _ => None,
    });
    let voice = |id: &str, name: &str| (id.to_owned(), Text::plain(name));
    assert_eq!(
        voices.collect::<Vec<_>>(),
        [
            voice("voice:u-a:1", "A"),
            voice("voice:u-a:2", "A (y)"),
            voice("voice:u-b:3", "B")
        ]
    );
}

#[test]
fn broken_answers_and_ext_do_not_panic() {
    for answer in [
        "",
        "{}",
        r#"{"detail":[{}]}"#,
        r#"{"detail":[[{"hira":1}]]}"#,
    ] {
        let row = line(TEXT, "a", None);
        assert!(finished(READ, Some(row), Ok(answer)).is_err(), "{answer}");
    }
    assert!(finished(LIST_SPEAKERS, None, Ok("{}")).is_err());
    let error = finished(SYNTHESIZE, None, Err("500 Internal Server Error"));
    assert!(error.unwrap_err().get("ja").contains("500"));
    for own in [
        "null",
        "{",
        r#"{"style":"x"}"#,
        r#"{"dials":{"speed":1e999}}"#,
        r#"{"reading":{"text":"はい、え？","detail":[],"accents":[7,7]}}"#,
    ] {
        let row = line(TEXT, "a", Some(own));
        for surface in [Surface::Inspector, Surface::LineForm, Surface::LineRow] {
            assert!(!Coeiroink::render(view(surface, &row), context(Some(own))).is_empty());
        }
        for action in [READ, SYNTHESIZE, RESET_ACCENT, RESET_DIALS] {
            press(&row, action, Some(own)).unwrap();
        }
    }
}
