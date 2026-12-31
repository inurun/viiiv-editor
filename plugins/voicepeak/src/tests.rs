use serde_json::{Value, json};
use viiiv_plugin::{Action, Script, Time};

use super::*;

const TEXT: &str = "今日は";
const FEMALE: &str = "Japanese Female 1";
const TETO: &str = "Kasane Teto";
const CAST: &str = r#"{"speakers":[{"id":"f","name":"F","voices":{"viiiv.voicepeak":"Japanese Female 1"}},
    {"id":"v","name":"V","voices":{"viiiv.coeiroink":"u:1"}},{"id":"n","name":"N"},
    {"id":"g","name":"G","voices":{"viiiv.voicepeak":"Gone"}}]}"#;
const DATA: &str = r#"[{"name":"Kasane Teto"},
    {"name":"Japanese Female 1","emotions":["happy","fun","angry","sad"]},{"name":"Plain","emotions":[]}]"#;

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
        data: Some(DATA.into()),
        settings,
    }
}

fn view(surface: Surface, row: &Row) -> View {
    View {
        surface,
        subject: Subject::Row(row.clone()),
    }
}

fn script(surface: Surface) -> View {
    View {
        surface,
        subject: Subject::Script(Script {
            id: "script-1".into(),
            name: "main".into(),
            total: 0,
            rows: Vec::new(),
            selected: None,
        }),
    }
}

fn press_in(row: &Row, action: &str, context: Context) -> Result<Vec<Request>, Text> {
    let event = Event::Action(Action {
        view: view(Surface::Inspector, row),
        action: action.into(),
    });
    Voicepeak::update(event, context)
}

fn set_in(view: View, slot: &str, value: SlotValue, setup: Option<&str>) -> Result<Value, Text> {
    let slot = slot.into();
    let event = Event::SlotChanged(SlotChange { view, slot, value });
    let requests = Voicepeak::update(event, context(setup))?;
    match requests.into_iter().next() {
        Some(Request::WriteExt(ExtWrite { value, .. })) => {
            Ok(value.map_or(Value::Null, |it| serde_json::from_str(&it).unwrap()))
        }
        other => panic!("{other:?}"),
    }
}

fn set(row: &Row, slot: &str, value: SlotValue) -> Result<Value, Text> {
    set_in(view(Surface::Inspector, row), slot, value, None)
}

fn finished(
    id: &str,
    output: Result<&str, &str>,
    data: Option<&str>,
) -> Result<Vec<Request>, Text> {
    let output = output.map(Into::into).map_err(Text::plain);
    let result = JobResult {
        id: id.into(),
        row: None,
        output,
    };
    let context = Context {
        data: data.map(Into::into),
        ..context(None)
    };
    Voicepeak::update(Event::JobFinished(result), context)
}

fn job(requests: &[Request]) -> (&str, &CommandCall) {
    match requests.last() {
        Some(Request::StartJob(Job {
            id,
            task: Task::RunCommand(call),
            ..
        })) => (id, call),
        other => panic!("{other:?}"),
    }
}

fn stored(requests: &[Request]) -> Value {
    match requests.first() {
        Some(Request::WriteData(Some(data))) => serde_json::from_str(data).unwrap(),
        other => panic!("{other:?}"),
    }
}

fn values(row: &Row, setup: Option<&str>) -> Vec<String> {
    let requests = press_in(row, SYNTHESIZE, context(setup)).unwrap();
    let (id, call) = job(&requests);
    assert_eq!((id, &*call.command), (SYNTHESIZE, SYNTHESIZE));
    call.values.clone()
}

fn error(row: &Row, setup: Option<&str>) -> Text {
    press_in(row, SYNTHESIZE, context(setup)).unwrap_err()
}

fn nodes(view: View, setup: Option<&str>) -> Vec<UiNode> {
    Voicepeak::render(view, context(setup))
}

fn kind(view: View, setup: Option<&str>, id: &str) -> Option<UiKind> {
    let mut nodes = nodes(view, setup).into_iter();
    nodes.find(|node| node.id == id).map(|node| node.kind)
}

fn artifact(row: &Row, setup: Option<&str>) -> Option<String> {
    match kind(view(Surface::LineRow, row), setup, "audio")? {
        UiKind::Audio(audio) => Some(audio.artifact),
        other => panic!("{other:?}"),
    }
}

fn level(view: View, setup: Option<&str>, slot: &str) -> Option<(f64, f64)> {
    match kind(view, setup, slot)? {
        UiKind::Slider(slider) => Some((slider.value, slider.fallback)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_line_is_spoken_with_what_it_and_the_script_say() {
    let plain = line("-n 他人\r\n\t今日は ", "f", None);
    let made = values(&plain, None);
    assert_eq!(made[..5], ["-n 他人  今日は", FEMALE, "", "100", "0"]);
    assert_eq!(artifact(&plain, None).as_ref(), made.last());

    let setup = r#"{"dials":{"speed":120.4,"pitch":-30},
        "emotions":{"Japanese Female 1":{"happy":40,"sad":20},"Kasane Teto":{"x":1}}}"#;
    let own = r#"{"dials":{"speed":999},"emotions":{"voice":"Japanese Female 1","levels":{"sad":0,"fun":70.6}}}"#;
    let row = line(TEXT, "f", Some(own));
    let made = values(&row, Some(setup));
    assert_eq!(made[..5], [TEXT, FEMALE, "fun=71,happy=40", "200", "-30"]);

    let elsewhere = own.replace(FEMALE, TETO);
    let row = line(TEXT, "f", Some(&elsewhere));
    assert_eq!(values(&row, Some(setup))[2], "happy=40,sad=20");
}

#[test]
fn a_sound_is_named_after_all_that_changes_it() {
    let usual = line(TEXT, "f", None);
    let name = artifact(&usual, None).unwrap();
    let same = line(
        TEXT,
        "f",
        Some(r#"{"dials":{"pitch":0},"voice":"Japanese Female 1"}"#),
    );
    assert_eq!(artifact(&same, None).as_ref(), Some(&name));
    let zero = r#"{"emotions":{"Japanese Female 1":{"happy":0}}}"#;
    assert_eq!(artifact(&usual, Some(zero)).as_ref(), Some(&name));
    let mut names = vec![name];
    for (row, setup) in [
        (line("今日", "f", None), None),
        (line(TEXT, "f", Some(r#"{"voice":"Kasane Teto"}"#)), None),
        (line(TEXT, "f", Some(r#"{"dials":{"speed":101}}"#)), None),
        (line(TEXT, "f", None), Some(r#"{"dials":{"pitch":1}}"#)),
        (
            line(TEXT, "f", None),
            Some(r#"{"emotions":{"Japanese Female 1":{"happy":1}}}"#),
        ),
    ] {
        let name = artifact(&row, setup).unwrap();
        assert!(!names.contains(&name), "{}", row.text);
        names.push(name);
    }
}

#[test]
fn what_the_app_would_crash_on_is_told_before() {
    let long = "あ".repeat(MAX_CHARS);
    assert_eq!(values(&line(&long, "f", None), None)[0], long);
    let longer = line(&format!("{long}😀"), "f", None);
    assert_eq!(error(&longer, None), texts::too_long(140));
    let note = kind(view(Surface::Inspector, &longer), None, "too-long");
    assert_eq!(note, Some(UiKind::Text(texts::too_long(140))));

    assert_eq!(error(&line("……", "f", None), None), texts::write_text());
    assert_eq!(artifact(&line("……", "f", None), None), None);
    assert_eq!(error(&line(TEXT, "n", None), None), texts::choose_voice());
    let elsewhere = line(TEXT, "v", Some(r#"{"voice":"Kasane Teto"}"#));
    assert_eq!(error(&elsewhere, None), texts::choose_voice());
    assert_eq!(artifact(&elsewhere, None), None);
    assert_eq!(nodes(view(Surface::Inspector, &elsewhere), None).len(), 1);

    let gone = error(&line(TEXT, "g", None), None);
    assert!(gone.get("ja").contains("「Gone」"), "{gone:?}");
    let own = r#"{"emotions":{"voice":"Japanese Female 1","levels":{"shy":50}}}"#;
    let unknown = error(&line(TEXT, "f", Some(own)), None);
    assert_eq!(unknown, texts::no_such_emotion(FEMALE, "shy"));
    let own = r#"{"voice":"Kasane Teto","emotions":{"voice":"Kasane Teto","levels":{"shy":50}}}"#;
    let unread = error(&line(TEXT, "f", Some(own)), None);
    assert_eq!(unread, texts::emotions_first(TETO));
    let empty = Context {
        data: None,
        ..context(None)
    };
    let unread = press_in(&line(TEXT, "f", None), SYNTHESIZE, empty);
    assert_eq!(unread, Err(texts::voices_first()));
}

#[test]
fn narrators_and_their_emotions_are_listed_one_after_the_other() {
    let printed = "Kasane Teto\r\nPlain\n\nJapanese Female 1\nKasane Teto\n";
    let requests = finished(LIST_NARRATORS, Ok(printed), None).unwrap();
    let names = json!([{"name":TETO},{"name":"Plain"},{"name":FEMALE}]);
    assert_eq!(stored(&requests), names);
    let (id, call) = job(&requests);
    assert_eq!(call.command, LIST_EMOTIONS);
    assert_eq!(call.values, [FEMALE], "the script uses it");

    let data = names.to_string();
    let requests = finished(id, Ok("happy\nsad\n"), Some(&data)).unwrap();
    let data = stored(&requests);
    assert_eq!(data[2]["emotions"], json!(["happy", "sad"]));
    let (id, call) = job(&requests);
    assert_eq!(call.values, [TETO]);
    let requests = finished(id, Ok(""), Some(&data.to_string())).unwrap();
    let (id, call) = job(&requests);
    assert_eq!(call.values, ["Plain"]);
    let requests = finished(id, Ok(""), Some(&data.to_string())).unwrap();
    assert_eq!(requests.len(), 1, "nobody is left");

    let requests = finished(LIST_NARRATORS, Ok("Japanese Female 1\nNew"), Some(DATA)).unwrap();
    let known = json!(["happy", "fun", "angry", "sad"]);
    assert_eq!(stored(&requests)[0]["emotions"], known);
    let many: String = (0..20).map(|it| format!("N{it}\n")).collect();
    let requests = finished(LIST_NARRATORS, Ok(&many), None).unwrap();
    let asked = job(&requests).0.lines().skip(1).count();
    assert_eq!(asked, EMOTIONS_AFTER_LIST);

    let none = finished(LIST_NARRATORS, Ok("\n"), Some(DATA));
    assert_eq!(none, Err(texts::no_narrators()));
    let failed = finished(LIST_NARRATORS, Err("signal: 11"), None).unwrap_err();
    assert!(failed.get("ja").contains("signal: 11"));
    assert_eq!(finished(SYNTHESIZE, Ok(""), None), Ok(Vec::new()));
}

#[test]
fn emotions_belong_to_a_narrator_and_go_back_to_the_script() {
    let setup = r#"{"emotions":{"Japanese Female 1":{"happy":40}}}"#;
    let row = line(TEXT, "f", None);
    let inspector = |row: &Row| view(Surface::Inspector, row);
    let happy = level(inspector(&row), Some(setup), "emotion:happy");
    assert_eq!(happy, Some((40.0, 40.0)));

    let set_level = |value| set(&row, "emotion:sad", SlotValue::Number(value)).unwrap();
    let own = set_level(150.0);
    let expected = json!({"emotions": {"voice": FEMALE, "levels": {"sad": 100.0}}});
    assert_eq!(own, expected);
    let row = line(TEXT, "f", Some(&own.to_string()));
    let sad = level(inspector(&row), Some(setup), "emotion:sad");
    assert_eq!(sad, Some((100.0, 0.0)));
    assert!(kind(inspector(&row), None, RESET).is_some());
    assert_eq!(set(&row, "emotion:sad", SlotValue::Unset), Ok(Value::Null));
    let requests = press_in(&row, RESET, context(None)).unwrap();
    assert!(matches!(&requests[..], [Request::WriteExt(it)] if it.value.is_none()));

    for (slot, value) in [
        ("emotion:shy", SlotValue::Number(1.0)),
        ("emotion:sad", SlotValue::Boolean(true)),
        ("emotion", SlotValue::Text("emotion:shy".into())),
        ("other", SlotValue::Number(1.0)),
    ] {
        assert!(set(&row, slot, value).is_err(), "{slot}");
    }
    let script = || script(Surface::SettingsPage);
    let slot = "emotion:sad:Japanese Female 1";
    assert_eq!(level(script(), Some(setup), slot), Some((0.0, 0.0)));
    let written = set_in(script(), slot, SlotValue::Number(9.6), Some(setup)).unwrap();
    let both = json!({"emotions": {FEMALE: {"happy": 40.0, "sad": 10.0}}});
    assert_eq!(written, both);
    let slot = "emotion:happy:Japanese Female 1";
    let written = set_in(script(), slot, SlotValue::Unset, Some(setup));
    assert_eq!(written, Ok(Value::Null));
    let speed = set_in(script(), "speed", SlotValue::Number(120.4), None);
    assert_eq!(speed, Ok(json!({"dials": {"speed": 120.0}})));
}

#[test]
fn one_emotion_is_chosen_while_writing() {
    let setup = r#"{"emotions":{"Japanese Female 1":{"happy":40}}}"#;
    let form = |row: &Row| match kind(view(Surface::LineForm, row), Some(setup), EMOTION) {
        Some(UiKind::Select(select)) => Some((select.value, select.options.len())),
        _ => None,
    };
    let row = line(TEXT, "f", None);
    assert_eq!(form(&row), Some((Some(OF_SCRIPT.into()), 6)));
    for (chosen, emotions) in [("emotion:sad", "sad=100"), (NEUTRAL, "")] {
        let own = set(&row, EMOTION, SlotValue::Text(chosen.into())).unwrap();
        let row = line(TEXT, "f", Some(&own.to_string()));
        assert_eq!(values(&row, Some(setup))[2], emotions);
        assert_eq!(form(&row).unwrap().0.as_deref(), Some(chosen));
        let back = set(&row, EMOTION, SlotValue::Text(OF_SCRIPT.into()));
        assert_eq!(back, Ok(Value::Null));
    }
    let mix = r#"{"emotions":{"voice":"Japanese Female 1","levels":{"sad":5}}}"#;
    assert_eq!(form(&line(TEXT, "f", Some(mix))).unwrap().0, None);
    for voice in [TETO, "Plain"] {
        let own = json!({ "voice": voice }).to_string();
        assert_eq!(form(&line(TEXT, "f", Some(&own))), None);
    }
}

#[test]
fn a_voice_is_chosen_from_the_list_and_given_up_again() {
    let picker = nodes(script(Surface::SpeakerPicker), None);
    let ids: Vec<_> = picker.iter().map(|node| &*node.id).collect();
    let voices = [
        "voice:Kasane Teto",
        "voice:Japanese Female 1",
        "voice:Plain",
    ];
    assert_eq!(ids[1..4], voices);
    let row = line(TEXT, "f", None);
    let choose = |row: &Row, name: &str| set(row, NARRATOR, SlotValue::Text(name.into()));
    let own = choose(&row, TETO).unwrap();
    assert_eq!(own, json!({ "voice": TETO }));
    let row = line(TEXT, "f", Some(&own.to_string()));
    for of_speaker in [FEMALE, OF_SPEAKER] {
        assert_eq!(choose(&row, of_speaker), Ok(Value::Null));
    }
    assert!(choose(&row, "Nobody").is_err());
    let load = kind(view(Surface::Inspector, &row), None, LIST_EMOTIONS);
    assert!(load.is_some());
    let requests = press_in(&row, LIST_EMOTIONS, context(None)).unwrap();
    assert_eq!(job(&requests).1.values, [TETO]);
}
