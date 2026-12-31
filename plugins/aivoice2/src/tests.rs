use serde_json::{Value, json};
use viiiv_plugin::{Action, Script, Time};

use super::*;

const TEXT: &str = "今日は";
const AOI: &str = "琴葉 葵";
const AKANE: &str = "琴葉 茜";
const CAST: &str = r#"{"speakers":[{"id":"a","name":"A","voices":{"viiiv.aivoice2":"琴葉 葵"}},
    {"id":"v","name":"V","voices":{"viiiv.coeiroink":"u:1"}},{"id":"n","name":"N"},
    {"id":"g","name":"G","voices":{"viiiv.aivoice2":"Gone"}}]}"#;
const DATA: &str =
    r#"[{"name":"琴葉 茜","styles":["ドヤる"]},{"name":"琴葉 葵","styles":["煽る","慰め"]}]"#;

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
    Aivoice2::update(event, context)
}

fn set_in(view: View, slot: &str, value: SlotValue, setup: Option<&str>) -> Result<Value, Text> {
    let slot = slot.into();
    let event = Event::SlotChanged(SlotChange { view, slot, value });
    let requests = Aivoice2::update(event, context(setup))?;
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

fn finished(id: &str, output: Result<&str, &str>) -> Result<Vec<Request>, Text> {
    let result = JobResult {
        id: id.into(),
        row: None,
        output: output.map(Into::into).map_err(Text::plain),
    };
    Aivoice2::update(Event::JobFinished(result), context(None))
}

fn values(row: &Row, setup: Option<&str>) -> Vec<String> {
    let requests = press_in(row, SYNTHESIZE, context(setup)).unwrap();
    match requests.into_iter().next() {
        Some(Request::StartJob(Job {
            task: Task::RunCommand(call),
            ..
        })) => call.values,
        other => panic!("{other:?}"),
    }
}

fn error(row: &Row, setup: Option<&str>) -> Text {
    press_in(row, SYNTHESIZE, context(setup)).unwrap_err()
}

fn nodes(view: View, setup: Option<&str>) -> Vec<UiNode> {
    Aivoice2::render(view, context(setup))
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
fn only_what_somebody_has_set_is_told_to_the_app() {
    let plain = line("-n 他人\r\n\t今日は ", "a", None);
    let made = values(&plain, None);
    assert_eq!(made[..8], ["-n 他人  今日は", AOI, "", "", "", "", "", "2"]);
    assert_eq!(artifact(&plain, None).as_ref(), made.last());

    let setup = r#"{"dials":{"speed":1.2,"pitch":0.9},
        "styles":{"琴葉 葵":{"煽る":0.4,"慰め":0.2},"琴葉 茜":{"x":1}}}"#;
    let own =
        r#"{"dials":{"speed":99,"volume":1},"styles":{"voice":"琴葉 葵","levels":{"慰め":0}}}"#;
    let row = line(TEXT, "a", Some(own));
    let made = values(&row, Some(setup));
    let expected = ["1", "4", "0.9", "", r#"{"慰め":0.0,"煽る":0.4}"#];
    assert_eq!(made[2..7], expected);

    let elsewhere = own.replace(AOI, AKANE);
    let row = line(TEXT, "a", Some(&elsewhere));
    assert_eq!(values(&row, Some(setup))[6], r#"{"慰め":0.2,"煽る":0.4}"#);
}

#[test]
fn a_sound_is_named_after_all_that_changes_it() {
    let usual = line(TEXT, "a", None);
    let name = artifact(&usual, None).unwrap();
    let same = line(TEXT, "a", Some(r#"{"voice":"琴葉 葵"}"#));
    assert_eq!(artifact(&same, None).as_ref(), Some(&name));
    let mut names = vec![name];
    for (row, setup) in [
        (line("今日", "a", None), None),
        (line(TEXT, "a", Some(r#"{"voice":"琴葉 茜"}"#)), None),
        (line(TEXT, "a", Some(r#"{"dials":{"speed":1.01}}"#)), None),
        (line(TEXT, "a", Some(r#"{"dials":{"pitch":1.01}}"#)), None),
        (usual.clone(), Some(r#"{"dials":{"range":0}}"#)),
        // The character may have them set to something else in the app.
        (usual.clone(), Some(r#"{"dials":{"speed":1}}"#)),
        (usual, Some(r#"{"styles":{"琴葉 葵":{"煽る":0}}}"#)),
    ] {
        let name = artifact(&row, setup).unwrap();
        assert!(!names.contains(&name), "{setup:?}");
        names.push(name);
    }
}

#[test]
fn what_cannot_be_spoken_is_told_before_the_app_is_touched() {
    let long = "あ".repeat(MAX_CHARS);
    assert_eq!(values(&line(&long, "a", None), None)[0], long);
    let longer = line(&format!("{long}😀"), "a", None);
    assert_eq!(error(&longer, None), texts::too_long(MAX_CHARS));
    let note = kind(view(Surface::Inspector, &longer), None, "too-long");
    assert_eq!(note, Some(UiKind::Text(texts::too_long(MAX_CHARS))));

    assert_eq!(error(&line("……", "a", None), None), texts::write_text());
    assert_eq!(artifact(&line("……", "a", None), None), None);
    let nobody = error(&line(TEXT, "n", None), None);
    assert_eq!(nobody, texts::choose_character());
    let elsewhere = line(TEXT, "v", Some(r#"{"voice":"琴葉 茜"}"#));
    assert_eq!(error(&elsewhere, None), texts::choose_character());
    assert_eq!(nodes(view(Surface::Inspector, &elsewhere), None).len(), 1);

    let gone = error(&line(TEXT, "g", None), None);
    assert_eq!(gone, texts::no_character("Gone"));
    let own = r#"{"styles":{"voice":"琴葉 葵","levels":{"ドヤる":0.5}}}"#;
    let unknown = error(&line(TEXT, "a", Some(own)), None);
    assert_eq!(unknown, texts::no_such_style(AOI, "ドヤる"));
    let empty = Context {
        data: None,
        ..context(None)
    };
    let unread = press_in(&line(TEXT, "a", None), SYNTHESIZE, empty);
    assert_eq!(unread, Err(texts::characters_first()));
}

#[test]
fn a_failure_of_the_helper_says_what_to_do() {
    let mut reasons = Vec::new();
    for failure in Failure::ALL {
        for status in ["exit status", "exit code"] {
            let status = format!("{status}: {}", failure.code());
            let reason = finished(SYNTHESIZE, Err(&status)).unwrap_err();
            assert_eq!(reason, texts::failure(*failure));
        }
        let reason = texts::failure(*failure);
        assert!(!reasons.contains(&reason), "{failure:?}");
        reasons.push(reason);
    }
    let other = finished(LIST, Err("signal: 11")).unwrap_err();
    assert!(other.get("ja").contains("signal: 11"));

    let stored = finished(LIST, Ok(&format!("{DATA}\n"))).unwrap();
    assert_eq!(stored, [Request::WriteData(Some(DATA.into()))]);
    let foreign = finished(LIST, Ok("Japanese Female 1\n")).unwrap_err();
    assert_eq!(foreign, texts::failure(Failure::Usage));
    assert_eq!(finished(SYNTHESIZE, Ok("")), Ok(Vec::new()));
}

#[test]
fn styles_belong_to_a_character_and_go_back_to_the_script() {
    let setup = r#"{"styles":{"琴葉 葵":{"煽る":0.4}}}"#;
    let inspector = |row: &Row| view(Surface::Inspector, row);
    let row = line(TEXT, "a", None);
    let taunt = level(inspector(&row), Some(setup), "style:煽る");
    assert_eq!(taunt, Some((0.4, 0.4)));
    let own = set(&row, "style:慰め", SlotValue::Number(1.5)).unwrap();
    let expected = json!({"styles": {"voice": AOI, "levels": {"慰め": 1.0}}});
    assert_eq!(own, expected);
    let row = line(TEXT, "a", Some(&own.to_string()));
    let comfort = level(inspector(&row), Some(setup), "style:慰め");
    assert_eq!(comfort, Some((1.0, 0.0)));
    assert_eq!(set(&row, "style:慰め", SlotValue::Unset), Ok(Value::Null));
    let requests = press_in(&row, RESET, context(None)).unwrap();
    assert!(matches!(&requests[..], [Request::WriteExt(it)] if it.value.is_none()));

    for (slot, value) in [
        ("style:ドヤる", SlotValue::Number(1.0)),
        ("style:慰め", SlotValue::Boolean(true)),
        ("style", SlotValue::Text("style:ドヤる".into())),
        ("other", SlotValue::Number(1.0)),
    ] {
        assert!(set(&row, slot, value).is_err(), "{slot}");
    }
    let script = || script(Surface::SettingsPage);
    let value = SlotValue::Number(0.126);
    let written = set_in(script(), "style:慰め:琴葉 葵", value, Some(setup)).unwrap();
    assert_eq!(
        written,
        json!({"styles": {AOI: {"煽る": 0.4, "慰め": 0.13}}})
    );
    let written = set_in(
        script(),
        "style:煽る:琴葉 葵",
        SlotValue::Unset,
        Some(setup),
    );
    assert_eq!(written, Ok(Value::Null));
    assert!(kind(script(), Some(setup), RESET).is_some());
}

#[test]
fn one_style_is_chosen_while_writing() {
    let setup = r#"{"styles":{"琴葉 葵":{"煽る":0.4}}}"#;
    let form = |row: &Row| match kind(view(Surface::LineForm, row), Some(setup), STYLE) {
        Some(UiKind::Select(select)) => Some((select.value, select.options.len())),
        _ => None,
    };
    let row = line(TEXT, "a", None);
    assert_eq!(form(&row), Some((Some(OF_SCRIPT.into()), 4)));
    for (chosen, styles) in [
        ("style:慰め", r#"{"慰め":1.0,"煽る":0.0}"#),
        (NEUTRAL, r#"{"慰め":0.0,"煽る":0.0}"#),
    ] {
        let own = set(&row, STYLE, SlotValue::Text(chosen.into())).unwrap();
        let row = line(TEXT, "a", Some(&own.to_string()));
        assert_eq!(values(&row, Some(setup))[6], styles);
        assert_eq!(form(&row).unwrap().0.as_deref(), Some(chosen));
        let back = set(&row, STYLE, SlotValue::Text(OF_SCRIPT.into()));
        assert_eq!(back, Ok(Value::Null));
    }
    let mix = r#"{"styles":{"voice":"琴葉 葵","levels":{"慰め":0.5,"煽る":0.5}}}"#;
    assert_eq!(form(&line(TEXT, "a", Some(mix))).unwrap().0, None);
}

#[test]
fn a_character_is_chosen_from_the_list_and_given_up_again() {
    let picker = nodes(script(Surface::SpeakerPicker), None);
    let ids: Vec<_> = picker.iter().map(|node| &*node.id).collect();
    assert_eq!(ids[1..], ["voice:琴葉 茜", "voice:琴葉 葵", LIST]);
    let row = line(TEXT, "a", None);
    let choose = |row: &Row, name: &str| set(row, CHARACTER, SlotValue::Text(name.into()));
    let own = choose(&row, AKANE).unwrap();
    assert_eq!(own, json!({ "voice": AKANE }));
    let row = line(TEXT, "a", Some(&own.to_string()));
    assert_eq!(values(&row, None)[7], "1");
    for of_speaker in [AOI, OF_SPEAKER] {
        assert_eq!(choose(&row, of_speaker), Ok(Value::Null));
    }
    assert!(choose(&row, "Nobody").is_err());
}
