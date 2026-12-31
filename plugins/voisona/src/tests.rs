use viiiv_plugin::{Action, Script, Time};

use super::*;

const TEXT: &str = "今日は";
const HANA: &str = "ja_JP:hana_ja_JP";
const CAST: &str = r#"{"speakers":[{"id":"h","name":"H","voices":{"viiiv.voisona":"ja_JP:hana_ja_JP"}},
    {"id":"v","name":"V","voices":{"viiiv.coeiroink":"u:1"}},{"id":"n","name":"N"}]}"#;
const LISTED: &str = r#"{"items":[
    {"voice_name":"hana_ja_JP","voice_version":"1.0.0","languages":["ja_JP"],"display_names":[]},
    {"voice_name":"tom_en_US","voice_version":"1.0.0","languages":["en_US"],
     "display_names":[{"language":"en_US","name":"Tom"}]},
    {"voice_name":"hana_ja_JP","voice_version":"2.0.0","languages":["en_US","ja_JP"],
     "display_names":[{"language":"ja_JP","name":"花"},{"language":"en_US","name":"Hana"}]}]}"#;
const DETAIL: &str = r#"{"voice_name":"hana_ja_JP","voice_version":"2.0.0","languages":["ja_JP"],
    "style_names":["Calm","Happy","Sad"],"default_style_weights":[1.0,0.0,0.0]}"#;
const TSML: &str = r#"<tsml><word hl="lhh" pronunciation="キョーワ">今日は</word></tsml>"#;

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

fn data() -> String {
    let mut libraries = libraries::list(LISTED, Vec::new()).unwrap();
    libraries::detail(DETAIL, &mut libraries).unwrap();
    serde_json::to_string(&libraries).unwrap()
}

fn context(setup: Option<&str>) -> Context {
    let mut settings = vec![ext("speaker", CAST)];
    settings.extend(setup.map(|setup| ext(NAMESPACE, setup)));
    Context {
        data: Some(data()),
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

fn press(row: &Row, action: &str, setup: Option<&str>) -> Result<Vec<Request>, Text> {
    let event = Event::Action(Action {
        view: view(Surface::Inspector, row),
        action: action.into(),
    });
    VoiSona::update(event, context(setup))
}

fn set(view: View, slot: &str, value: SlotValue) -> Result<Option<String>, Text> {
    let slot = slot.into();
    let event = Event::SlotChanged(SlotChange { view, slot, value });
    VoiSona::update(event, context(None)).map(written)
}

fn finished(
    id: &str,
    row: Option<&Row>,
    output: Result<Value, &str>,
) -> Result<Vec<Request>, Text> {
    let output = output.map(|it| it.to_string()).map_err(Text::plain);
    let (id, row) = (id.into(), row.cloned());
    let event = Event::JobFinished(JobResult { id, row, output });
    VoiSona::update(event, context(None))
}

fn job(requests: &[Request]) -> (&str, &HttpCall) {
    match requests.last() {
        Some(Request::StartJob(Job {
            id,
            task: Task::SendHttp(call),
            ..
        })) => (id, call),
        other => panic!("{other:?}"),
    }
}

fn body(row: &Row, setup: Option<&str>) -> Value {
    let requests = press(row, SYNTHESIZE, setup).unwrap();
    serde_json::from_str(job(&requests).1.body.as_deref().unwrap()).unwrap()
}

fn written(requests: Vec<Request>) -> Option<String> {
    match requests.into_iter().next() {
        Some(Request::WriteExt(ExtWrite { value, .. })) => value,
        other => panic!("{other:?}"),
    }
}

fn artifact(row: &Row, setup: Option<&str>) -> Option<String> {
    let nodes = VoiSona::render(view(Surface::LineRow, row), context(setup));
    nodes.into_iter().find_map(|node| match node.kind {
        UiKind::Audio(audio) => Some(audio.artifact),
        _ => None,
    })
}

fn kind(view: View, setup: Option<&str>, id: &str) -> Option<UiKind> {
    let mut nodes = VoiSona::render(view, context(setup)).into_iter();
    nodes.find(|node| node.id == id).map(|node| node.kind)
}

fn is_pending(call: &HttpCall) -> bool {
    matches!(&call.wait, Some(Wait::State(it)) if it.field == "state")
}

#[test]
fn a_voice_is_asked_for_awaited_and_fetched() {
    let row = line("今日<は", "h", None);
    let requests = press(&row, SYNTHESIZE, None).unwrap();
    let (id, call) = job(&requests);
    assert_eq!(call.route, route(Method::Post, SYNTHESES));
    assert_eq!(call.wait, Some(Wait::Status(409)));
    let zero = 0.0;
    assert_eq!(
        body(&row, None),
        json!({
            "language": "ja_JP", "voice_name": "hana_ja_JP", "text": "今日＜は",
            "destination": "memory", "force_enqueue": true,
            "global_parameters": {"speed": 1.0, "pitch": zero, "intonation": 1.0,
                "volume": zero, "alp": zero, "huskiness": zero},
        })
    );
    let requests = finished(id, Some(&row), Ok(json!({"uuid": "u-1"}))).unwrap();
    let (id, call) = job(&requests);
    assert_eq!(
        (&*call.route.path, &call.values[..]),
        (SYNTHESIS, &["u-1".into()][..])
    );
    assert!(is_pending(call));

    let state =
        |state: &str, voice: &str| Ok(json!({"uuid": "u-1", "state": state, "voice_name": voice}));
    let requests = finished(id, Some(&row), state("succeeded", "hana_ja_JP")).unwrap();
    let (last, call) = job(&requests);
    assert_eq!(
        (&*call.route.path, &call.values[..]),
        (WAV, &["u-1".into()][..])
    );
    assert_eq!(call.save_as, artifact(&row, None));
    let requests = finished(last, Some(&row), Ok(Value::Null)).unwrap();
    let (last, call) = job(&requests);
    assert_eq!(call.route, route(Method::Delete, SYNTHESIS));
    assert_eq!(call.values, ["u-1"]);
    for answer in [Ok(json!({})), Err("404 Not Found")] {
        assert!(finished(last, Some(&row), answer).unwrap().is_empty());
    }

    let error = |answer| finished(id, Some(&row), answer).unwrap_err();
    let other = error(state("succeeded", "tom_en_US"));
    assert!(other.get("en").contains("hana_ja_JP"), "{other:?}");
    assert_eq!(error(state("failed", "hana_ja_JP")), texts::not_made());
    assert_eq!(error(Ok(json!({}))), texts::bad_answer());
    assert!(error(Err("refused")).get("ja").contains("refused"));
}

#[test]
fn what_the_app_cannot_say_is_not_sent() {
    for (row, is_heard) in [
        (line("……", "h", None), false),
        (line("ー", "h", None), false),
        (line(TEXT, "n", None), false),
        (
            line(TEXT, "v", Some(r#"{"voice":"ja_JP:hana_ja_JP"}"#)),
            false,
        ),
        (line(&"あ".repeat(501), "h", None), true),
    ] {
        assert_eq!(artifact(&row, None).is_some(), is_heard);
        assert!(press(&row, SYNTHESIZE, None).is_err());
        assert!(press(&row, READ, None).is_err());
    }
    assert!(press(&line(&"あ".repeat(500), "h", None), SYNTHESIZE, None).is_ok());
}

#[test]
fn a_changed_accent_is_sent_as_the_analyzed_text() {
    let row = line(TEXT, "h", None);
    let requests = press(&row, READ, None).unwrap();
    let (id, _) = job(&requests);
    let requests = finished(id, Some(&row), Ok(json!({"uuid": "u-2"}))).unwrap();
    let (id, call) = job(&requests);
    assert_eq!(call.route.path, ANALYSIS);
    assert!(is_pending(call));
    let analyzed = json!({"state": "succeeded", "analyzed_text": TSML});
    let read = written(finished(id, Some(&row), Ok(analyzed)).unwrap()).unwrap();
    let read = line(TEXT, "h", Some(&read));
    assert_eq!(artifact(&read, None), artifact(&row, None));
    let Some(UiKind::Canvas(canvas)) = kind(view(Surface::Inspector, &read), None, ACCENT) else {
        panic!("no canvas");
    };
    assert_eq!(canvas.labels, ["キョ", "ー", "ワ"]);
    assert_eq!(canvas.values, [0.0, 1.0, 1.0]);

    let paint = |values: &[f64]| {
        let value = SlotValue::Numbers(values.into());
        set(view(Surface::Inspector, &read), ACCENT, value)
    };
    let edited = paint(&[1.0, 0.1, 0.0]).unwrap();
    let edited = line(TEXT, "h", edited.as_deref());
    let sent = body(&edited, None);
    assert_eq!(sent["analyzed_text"], TSML.replace("lhh", "hll"));
    assert_eq!(sent["text"], "");
    let reset = written(press(&edited, RESET_ACCENT, None).unwrap());
    let reset = line(TEXT, "h", reset.as_deref());
    assert_eq!(artifact(&reset, None), artifact(&row, None));
    assert!(paint(&[1.0]).is_err());

    let changed = line("明日は", "h", Some(&edited.ext[1].value));
    assert!(body(&changed, None).get("analyzed_text").is_none());
    let outdated = kind(view(Surface::Inspector, &changed), None, "outdated");
    assert!(outdated.is_some());
}

#[test]
fn styles_come_from_the_line_then_the_script_then_the_voice() {
    let weights = |own: Option<&str>, setup| {
        let body = body(&line(TEXT, "h", own), setup);
        body["global_parameters"].get("style_weights").cloned()
    };
    let setup = Some(r#"{"styles":{"ja_JP:hana_ja_JP":[0,0,1]}}"#);
    let own = r#"{"styles":{"voice":"ja_JP:hana_ja_JP","weights":[0,1,0]}}"#;
    assert_eq!(weights(None, None), None);
    assert_eq!(weights(None, setup), Some(json!([0.0, 0.0, 1.0])));
    assert_eq!(weights(Some(own), setup), Some(json!([0.0, 1.0, 0.0])));
    let of_another = own.replace("hana", "taro");
    assert_eq!(weights(Some(&of_another), None), None);

    let row = line(TEXT, "h", None);
    let form = || view(Surface::LineForm, &row);
    let Some(UiKind::Select(select)) = kind(form(), None, STYLE) else {
        panic!("no select");
    };
    let values: Vec<_> = select.options.iter().map(|it| &*it.value).collect();
    assert_eq!(values, [OF_SCRIPT, "0", "1", "2"]);
    assert_eq!(select.value.as_deref(), Some(OF_SCRIPT));
    let happy = set(form(), STYLE, SlotValue::Text("1".into())).unwrap();
    let happy = happy.unwrap();
    assert_eq!(weights(Some(&happy), None), Some(json!([0.0, 1.0, 0.0])));
    assert!(set(form(), STYLE, SlotValue::Text("3".into())).is_err());

    let happy = line(TEXT, "h", Some(&happy));
    let inspector = || view(Surface::Inspector, &happy);
    let mixed = set(inspector(), "style:0", SlotValue::Number(0.5)).unwrap();
    let mixed = line(TEXT, "h", mixed.as_deref());
    assert_eq!(
        body(&mixed, None)["global_parameters"]["style_weights"],
        json!([0.5, 1.0, 0.0])
    );
    let Some(UiKind::Select(select)) = kind(view(Surface::LineForm, &mixed), None, STYLE) else {
        panic!("no select");
    };
    assert_eq!(select.value, None, "a mix is no single style");
    let silent = set(inspector(), "style:1", SlotValue::Number(0.0));
    assert_eq!(silent.unwrap_err(), texts::silent_style());
    assert_eq!(written(press(&mixed, RESET_DIALS, None).unwrap()), None);

    let slot = format!("style:2:{HANA}");
    let page = || script(Surface::SettingsPage);
    assert!(kind(page(), None, &slot).is_some());
    let set_up = set(page(), &slot, SlotValue::Number(1.0)).unwrap().unwrap();
    assert_eq!(weights(None, Some(&set_up)), Some(json!([1.0, 0.0, 1.0])));
    assert!(set(page(), "style:2:x", SlotValue::Number(1.0)).is_err());
}

#[test]
fn the_list_brings_the_styles_one_after_the_other() {
    let context = |data| Context {
        data,
        settings: vec![ext("speaker", CAST)],
    };
    let finished = |id: &str, output: &str, data| {
        let (id, output) = (id.into(), Ok(output.into()));
        let result = JobResult {
            id,
            row: None,
            output,
        };
        VoiSona::update(Event::JobFinished(result), context(data)).unwrap()
    };
    let kept = |requests: &[Request]| match requests.first() {
        Some(Request::WriteData(data)) => data.clone(),
        other => panic!("{other:?}"),
    };
    let requests = finished(LIST_VOICES, LISTED, None);
    let (id, call) = job(&requests);
    assert_eq!(id, "styles:6");
    // The voice that is in use comes first, in its last version.
    assert_eq!(call.values, ["hana_ja_JP", "2.0.0"]);
    let requests = finished(id, DETAIL, kept(&requests));
    let (id, call) = job(&requests);
    assert_eq!((id, &*call.values[0]), ("styles:5", "tom_en_US"));
    let known = kept(&requests);
    assert!(matches!(
        &finished("styles:0", DETAIL, known.clone())[..],
        [Request::WriteData(_)]
    ));
    let again = finished(LIST_VOICES, LISTED, known);
    assert_eq!(
        job(&again).1.values[0],
        "tom_en_US",
        "styles stay with their version"
    );

    let nodes = VoiSona::render(script(Surface::SpeakerPicker), super::tests::context(None));
    let voices = nodes.into_iter().filter_map(|node| match node.kind {
        UiKind::Text(name) => Some((
            node.id,
            name.get("ja").to_owned(),
            name.get("en").to_owned(),
        )),
        _ => None,
    });
    let voice = |id: &str, ja: &str, en: &str| (id.to_owned(), ja.to_owned(), en.to_owned());
    assert_eq!(
        voices.collect::<Vec<_>>(),
        [
            voice("voice:ja_JP:hana_ja_JP", "花", "Hana"),
            voice("voice:en_US:tom_en_US", "Tom", "Tom")
        ]
    );
}

#[test]
fn broken_answers_and_ext_do_not_panic() {
    let row = line(TEXT, "h", None);
    for id in [
        LIST_VOICES,
        "styles:1",
        READ,
        ANALYZED,
        "asked:a:b",
        "made:a:ja_JP:b",
    ] {
        for answer in [
            json!({}),
            json!([]),
            json!({"state": 1, "uuid": 2, "items": [1]}),
        ] {
            assert!(finished(id, Some(&row), Ok(answer)).is_err(), "{id}");
        }
    }
    let broken = json!({"state": "succeeded", "analyzed_text": "<word hl=\"x"});
    let read = written(finished(ANALYZED, Some(&row), Ok(broken)).unwrap()).unwrap();
    let read = line(TEXT, "h", Some(&read));
    assert!(kind(view(Surface::Inspector, &read), None, "no-accents").is_some());
    for own in [
        "null",
        "{",
        r#"{"voice":"x"}"#,
        r#"{"styles":{"voice":"ja_JP:hana_ja_JP","weights":[]}}"#,
        r#"{"styles":{"voice":"ja_JP:hana_ja_JP","weights":[-1,9,9,9,9]}}"#,
        r#"{"reading":{"text":"今日は","language":"ja_JP","tsml":"<","highs":[true]}}"#,
    ] {
        let row = line(TEXT, "h", Some(own));
        for surface in [Surface::Inspector, Surface::LineForm, Surface::LineRow] {
            assert!(!VoiSona::render(view(surface, &row), context(Some(own))).is_empty());
        }
        for action in [READ, SYNTHESIZE, RESET_ACCENT, RESET_DIALS] {
            press(&row, action, Some(own)).unwrap();
        }
    }
}
