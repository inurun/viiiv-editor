use serde_json::json;
use viiiv_plugin::{Action, Script, Time};

use super::*;

const TEXT: &str = "あっ";

fn row(text: &str, ext: Option<String>) -> Row {
    let ext = ext.map(|value| Ext {
        namespace: NAMESPACE.into(),
        auto: false,
        value,
    });
    Row {
        id: 1,
        kind: RowKind::Line,
        text: text.into(),
        time: Time::UNSET,
        ext: ext.into_iter().collect(),
    }
}

fn view(row: Row) -> View {
    View {
        surface: Surface::Inspector,
        subject: Subject::Row(row),
    }
}

fn context(data: Option<&str>) -> Context {
    Context {
        data: data.map(Into::into),
        settings: Vec::new(),
    }
}

fn query() -> Value {
    json!({"accent_phrases": [{"moras": [
        {"text": "ア", "pitch": 5.0},
        {"text": "ッ", "pitch": 0.0},
    ]}]})
}

fn assigned(style: u32) -> String {
    json!({"style": style}).to_string()
}

fn answered(row: Row, output: &str) -> Result<Vec<Request>, Text> {
    let result = JobResult {
        id: READ.into(),
        row: Some(row),
        output: Ok(output.into()),
    };
    Voicevox::update(Event::JobFinished(result), context(None))
}

fn written(requests: Vec<Request>) -> String {
    match requests.into_iter().next() {
        Some(Request::WriteExt(ExtWrite {
            value: Some(value), ..
        })) => value,
        request => panic!("{request:?}"),
    }
}

fn read_row() -> Row {
    let requests = answered(row(TEXT, Some(assigned(3))), &query().to_string());
    row(TEXT, Some(written(requests.unwrap())))
}

fn press(row: Row, action: &str) -> Result<Vec<Request>, Text> {
    let action = action.into();
    let view = view(row);
    Voicevox::update(Event::Action(Action { view, action }), context(None))
}

fn change(row: Row, slot: &str, value: SlotValue) -> Result<Vec<Request>, Text> {
    let slot = slot.into();
    let view = view(row);
    let change = SlotChange { view, slot, value };
    Voicevox::update(Event::SlotChanged(change), context(None))
}

fn kind(row: Row, data: Option<&str>, id: &str) -> Option<UiKind> {
    let nodes = Voicevox::render(view(row), context(data));
    nodes.into_iter().find(|node| node.id == id).map(|n| n.kind)
}

#[test]
fn a_broken_ext_or_an_empty_line_does_not_panic() {
    let exts = [
        "",
        "null",
        "{",
        r#"{"style":-1}"#,
        r#"{"style":1,"reading":{"text":"","style":1,"query":7,"pitch":[1.0]}}"#,
    ];
    for ext in exts {
        for text in ["", "  ", TEXT] {
            let row = row(text, Some(ext.into()));
            assert!(!Voicevox::render(view(row.clone()), context(Some("{"))).is_empty());
            for action in [READ, SYNTHESIZE, RESET] {
                let _ = press(row.clone(), action);
            }
            let _ = change(row, PITCH, SlotValue::Numbers(vec![f64::NAN]));
        }
    }
    assert!(kind(row("", Some(assigned(3))), None, READ).is_none());
}

#[test]
fn the_speaker_is_chosen_from_the_list() {
    let data = r#"[{"name":"A","styles":[{"name":"x","id":1},{"name":"y","id":1}]}]"#;
    let Some(UiKind::Select(select)) = kind(row(TEXT, Some(assigned(9))), Some(data), STYLE) else {
        panic!("no select");
    };
    assert_eq!(select.value.as_deref(), Some("9"));
    let values: Vec<_> = select.options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(values, [OF_SPEAKER, "1", "9"]);
    let own = row(TEXT, Some(assigned(9)));
    let follows = change(own, STYLE, SlotValue::Text(OF_SPEAKER.into())).unwrap();
    assert_eq!(written(follows), "{}");
    assert!(kind(row(TEXT, None), None, STYLE).is_none());

    let requests = change(row(TEXT, None), STYLE, SlotValue::Text("1".into())).unwrap();
    assert!(matches!(
        requests.as_slice(),
        [Request::WriteExt(_), Request::StartJob(job)] if job.id == READ
    ));
    let requests = change(row(" ", None), STYLE, SlotValue::Text("1".into())).unwrap();
    assert!(matches!(requests.as_slice(), [Request::WriteExt(_)]));
    assert!(change(row(TEXT, None), STYLE, SlotValue::Text("x".into())).is_err());
}

#[test]
fn a_line_has_the_voice_of_its_speaker_unless_it_has_its_own() {
    let ext = |namespace: &str, value: &str| Ext {
        namespace: namespace.into(),
        auto: false,
        value: value.into(),
    };
    let cast = r#"{"speakers":[{"id":"z","name":"ずんだ","voices":{"viiiv.voicevox":"7"}},
        {"id":"n","name":"語り"},
        {"id":"c","name":"他","voices":{"viiiv.coeiroink":"x:1","viiiv.voicevox":"7"}}]}"#;
    let context = || Context {
        data: None,
        settings: vec![ext("speaker", cast)],
    };
    let line = |speaker: &str, own: Option<String>| {
        let mut row = row(TEXT, own);
        let speaker = json!({ "speaker": speaker }).to_string();
        row.ext.push(ext("speaker", &speaker));
        row
    };
    let style = |row: Row| {
        let nodes = Voicevox::render(view(row), context()).into_iter();
        let mut kinds = nodes.map(|node| node.kind);
        kinds.find_map(|kind| match kind {
            UiKind::Select(select) => select.value,
            _ => None,
        })
    };
    assert_eq!(style(line("z", None)).as_deref(), Some("7"));
    assert_eq!(style(line("z", Some(assigned(3)))).as_deref(), Some("3"));
    assert_eq!(style(line("n", None)), None);
    assert_eq!(style(line("n", Some(assigned(3)))).as_deref(), Some("3"));
    // Another engine speaks it, whatever is left here.
    assert_eq!(style(line("c", Some(assigned(3)))), None);
    assert_eq!(style(line("gone", None)), None);

    let result = JobResult {
        id: READ.into(),
        row: Some(line("z", None)),
        output: Ok(query().to_string()),
    };
    let read = Voicevox::update(Event::JobFinished(result), context()).unwrap();
    let read = line("z", Some(written(read)));
    let change = SlotChange {
        view: view(read),
        slot: PITCH.into(),
        value: SlotValue::Numbers(vec![4.0, 3.0]),
    };
    let edited = Voicevox::update(Event::SlotChanged(change), context()).unwrap();
    let edited = written(edited);
    assert!(!edited.starts_with(r#"{"style""#), "it still follows");
    let other = line("n", Some(edited));
    assert_eq!(style(other), None);
}

#[test]
fn the_voices_can_be_given_to_speakers() {
    let data = r#"[{"name":"A","styles":[{"name":"x","id":1},{"name":"y","id":2}]}]"#;
    let script = || View {
        surface: Surface::SpeakerPicker,
        subject: Subject::Script(Script {
            id: "script-1".into(),
            name: "main".into(),
            total: 0,
            rows: Vec::new(),
            selected: None,
        }),
    };
    let nodes = Voicevox::render(script(), context(Some(data)));
    let voices = nodes.into_iter().filter_map(|node| match node.kind {
        UiKind::Text(name) => Some((node.id, name)),
        _ => None,
    });
    let voice = |id: &str, name: &str| (id.to_owned(), Text::plain(name));
    let expected = [voice("voice:1", "A"), voice("voice:2", "A (y)")];
    assert_eq!(voices.collect::<Vec<_>>(), expected);
    let action = LIST_SPEAKERS.into();
    let event = Event::Action(Action {
        view: script(),
        action,
    });
    let requests = Voicevox::update(event, context(None)).unwrap();
    assert!(matches!(requests.as_slice(), [Request::StartJob(_)]));
}

#[test]
fn an_answer_becomes_the_reading() {
    assert!(matches!(
        kind(read_row(), None, PITCH),
        Some(UiKind::Canvas(_))
    ));
    for output in ["", "{}", r#"{"accent_phrases":[{"moras":[1]}]}"#] {
        assert!(
            answered(row(TEXT, Some(assigned(3))), output).is_err(),
            "{output}"
        );
    }
    assert!(answered(row(TEXT, None), &query().to_string()).is_err());
}

#[test]
fn a_changed_line_or_speaker_asks_for_a_new_reading() {
    let ext = read_row().ext.remove(0).value;
    assert!(kind(read_row(), None, "outdated").is_none());

    let edited = row("いっ", Some(ext.clone()));
    assert!(kind(edited.clone(), None, "outdated").is_some());
    assert!(kind(edited.clone(), None, READ).is_some());
    // One press is enough for a voice that is out of date.
    let requests = press(edited.clone(), SYNTHESIZE).unwrap();
    assert!(matches!(&requests[..], [Request::StartJob(job)] if job.id == READ_TO_SYNTHESIZE));
    let output = Ok(query().to_string());
    let result = JobResult {
        id: READ_TO_SYNTHESIZE.into(),
        row: Some(edited),
        output,
    };
    let requests = Voicevox::update(Event::JobFinished(result), context(None)).unwrap();
    assert!(matches!(
        &requests[..],
        [Request::WriteExt(_), Request::StartJob(job)] if job.id == SYNTHESIZE
    ));
    assert!(press(row(" ", Some(ext)), SYNTHESIZE).is_err());

    let reassigned = change(read_row(), STYLE, SlotValue::Text("4".into())).unwrap();
    let reassigned = row(TEXT, Some(written(reassigned)));
    assert!(kind(reassigned, None, "outdated").is_some());
}

#[test]
fn an_edited_pitch_can_be_reset() {
    let values = SlotValue::Numbers(vec![9.0, 4.0]);
    let edited = row(
        TEXT,
        Some(written(change(read_row(), PITCH, values).unwrap())),
    );
    let Some(UiKind::Canvas(canvas)) = kind(edited.clone(), None, PITCH) else {
        panic!("no canvas");
    };
    assert_eq!(canvas.values, [MAX_PITCH, MIN_PITCH]);
    assert!(kind(edited.clone(), None, RESET).is_some());

    for reset in [
        press(edited.clone(), RESET),
        change(edited.clone(), PITCH, SlotValue::Unset),
    ] {
        let reset = row(TEXT, Some(written(reset.unwrap())));
        assert!(kind(reset, None, RESET).is_none());
    }
    assert!(change(edited, PITCH, SlotValue::Numbers(vec![4.0])).is_err());
}

#[test]
fn the_voice_of_a_line_is_missing_until_it_is_read() {
    let marked = |row| {
        let view = View {
            surface: Surface::LineRow,
            subject: Subject::Row(row),
        };
        let nodes = Voicevox::render(view, context(None)).into_iter();
        let mut kinds = nodes.map(|node| node.kind);
        kinds.find_map(|kind| match kind {
            UiKind::Audio(audio) => Some((audio.artifact, audio.action)),
            _ => None,
        })
    };
    assert!(marked(row(TEXT, None)).is_none());
    assert!(marked(row(" ", Some(assigned(3)))).is_none());
    let unread = marked(row(TEXT, Some(assigned(3)))).unwrap();
    assert_eq!(unread, (UNREAD.to_owned(), SYNTHESIZE.to_owned()));
    let (artifact, action) = marked(read_row()).unwrap();
    assert!(artifact.ends_with(".wav"));
    assert_eq!(action, SYNTHESIZE);
}

mod guided;
