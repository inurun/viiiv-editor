use serde_json::{Value, json};
use viiiv_plugin::{Ext, Script, Time};

use super::*;
use crate::prosody::{IS_FRESH, IS_OFF, IS_UNREADABLE, TOO_LONG};

const TEXT: &str = "箸を、持つ";

fn ext(value: &str) -> Vec<Ext> {
    vec![Ext {
        namespace: NAMESPACE.into(),
        auto: false,
        value: value.into(),
    }]
}

fn row(id: u64, text: &str) -> Row {
    Row {
        id,
        kind: RowKind::Line,
        text: text.into(),
        time: Time::UNSET,
        ext: Vec::new(),
    }
}

fn with(mut row: Row, value: &Value) -> Row {
    row.ext = ext(&value.to_string());
    row
}

fn context(settings: &Value) -> Context {
    Context {
        data: None,
        settings: ext(&settings.to_string()),
    }
}

fn view(row: &Row) -> View {
    View {
        surface: Surface::Inspector,
        subject: Subject::Row(row.clone()),
    }
}

fn settings_view() -> View {
    View {
        surface: Surface::SettingsPage,
        subject: Subject::Script(Script {
            id: "script".into(),
            name: "a".into(),
            total: 0,
            rows: Vec::new(),
            selected: None,
        }),
    }
}

fn press(view: View, action: &str, settings: &Value) -> Result<Vec<Request>, String> {
    let action = action.into();
    CloudProsody::update(Event::Action(Action { view, action }), context(settings))
}

fn set(view: View, slot: &str, value: &str, settings: &Value) -> Result<Vec<Request>, String> {
    let slot = slot.into();
    let value = SlotValue::Text(value.into());
    let change = SlotChange { view, slot, value };
    CloudProsody::update(Event::SlotChanged(change), context(settings))
}

fn finished(row: &Row, output: Result<Value, &str>) -> Result<Vec<Request>, String> {
    let result = JobResult {
        id: EXTRACT.into(),
        row: Some(row.clone()),
        output: output.map(|json| json.to_string()).map_err(Into::into),
    };
    CloudProsody::update(Event::JobFinished(result), context(&json!({})))
}

fn sent(requests: &[Request]) -> Value {
    let body = requests.iter().find_map(|request| match request {
        Request::StartJob(Job {
            task: Task::SendCloud(call),
            ..
        }) => Some(&call.body),
        _ => None,
    });
    serde_json::from_str(body.expect("nothing was sent")).unwrap()
}

fn written(requests: &[Request]) -> Option<Value> {
    let value = requests.iter().find_map(|request| match request {
        Request::WriteExt(ExtWrite { value, .. }) => Some(value),
        _ => None,
    });
    let value = value.expect("nothing was written").as_ref()?;
    Some(serde_json::from_str(value).unwrap())
}

fn texts(view: View, settings: &Value) -> String {
    let nodes = CloudProsody::render(view, context(settings));
    let texts = nodes.into_iter().filter_map(|node| match node.kind {
        UiKind::Text(text) => Some(text),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}

fn item(id: u64) -> Value {
    json!({
        "id": id.to_string(),
        "status": "ok",
        "prosody": {
            "moras": [
                { "text": "ハ", "start": 0.1, "end": 0.25, "log_f0": 5.5 },
                { "text": "シ", "start": 0.25, "end": 0.37, "log_f0": null },
                { "text": "モ", "start": 0.8, "end": 0.9, "log_f0": 5.7 },
            ],
            "pauses": [{ "after_mora": 1, "sec": 0.43 }],
        },
        "accent_phrases": [
            {
                "moras": [
                    { "text": "ハ", "consonant": "h", "vowel": "a" },
                    { "text": "シ", "consonant": "sh", "vowel": "I" },
                ],
                "accent": 1,
                "pause_mora": { "text": "、" },
                "is_interrogative": false,
            },
            {
                "moras": [{ "text": "モ", "consonant": "m", "vowel": "o" }],
                "accent": 1,
                "pause_mora": null,
                "is_interrogative": true,
            },
        ],
        "locked_phrase_indices": [0],
    })
}

fn answer(items: &[Value]) -> Value {
    json!({ "protocol_version": 1, "items": items })
}

fn extracted(row: Row) -> Row {
    let requests = finished(&row, Ok(answer(&[item(row.id)]))).unwrap();
    let value = written(&requests).unwrap();
    with(row, &value)
}

fn checked(rows: Vec<Row>, output: Result<Value, &str>) -> Result<Vec<Request>, String> {
    keep(CheckedRows {
        options: "{}".into(),
        rows,
        output: output.map(|json| json.to_string()).map_err(Into::into),
    })
}

fn failures(requests: &[Request]) -> Vec<(u64, Vec<&str>)> {
    let notes = requests.iter().filter_map(|request| match request {
        Request::WriteNotes(RowNotes { row, notes, .. }) => Some((row, notes)),
        _ => None,
    });
    let notes = notes.map(|(row, notes)| {
        let messages = notes.iter().map(|note| note.message.as_str());
        (*row, messages.collect())
    });
    notes.collect()
}

#[test]
fn a_line_is_sent_with_its_style_and_the_dictionary() {
    let words = json!({
        "1": { "surface": "箸", "reading": "ハシ", "accent_nucleus": 1 },
        "2": { "surface": "橋", "reading": "" },
    });
    let settings = json!({ "style": "sad", "words": words });
    let body = sent(&press(view(&row(7, TEXT)), EXTRACT, &settings).unwrap());
    let sad = Style::Sad.caption().unwrap();
    assert_eq!(
        body,
        json!({
            "protocol_version": 1,
            "items": [{ "id": "7", "text": TEXT, "caption": sad }],
            "dictionary": [{ "surface": "箸", "reading": "ハシ", "accent_nucleus": 1 }],
        })
    );

    let own = with(row(7, TEXT), &json!({ "style": { "own": "ゆっくり" } }));
    let body = sent(&press(view(&own), EXTRACT, &settings).unwrap());
    assert_eq!(body["items"][0]["caption"], "ゆっくり");
    let plain = with(row(7, TEXT), &json!({ "style": "plain" }));
    let body = sent(&press(view(&plain), EXTRACT, &settings).unwrap());
    assert_eq!(body["items"][0], json!({ "id": "7", "text": TEXT }));
    let body = sent(&press(view(&row(7, TEXT)), EXTRACT, &json!({})).unwrap());
    assert!(body.get("dictionary").is_none());
}

#[test]
fn a_line_that_the_cloud_does_not_take_is_not_sent() {
    assert!(press(view(&row(1, " ")), EXTRACT, &json!({})).is_err());
    let longest = "あ".repeat(200);
    assert!(press(view(&row(1, &longest)), EXTRACT, &json!({})).is_ok());
    let error = press(view(&row(1, &(longest + "あ"))), EXTRACT, &json!({})).unwrap_err();
    assert!(error.contains(TOO_LONG), "{error}");
}

#[test]
fn an_answer_is_kept_with_what_it_was_made_from() {
    let requests = finished(&row(1, TEXT), Ok(answer(&[item(1)]))).unwrap();
    let mut kept = written(&requests).unwrap();
    let id = kept["prosody"].as_object_mut().unwrap().remove("id");
    assert_eq!(id.unwrap().as_str().unwrap().len(), 32);
    let phrases = json!([
        {
            "moras": [
                { "text": "ハ", "consonant": "h", "vowel": "a", "length": 0.15, "log_f0": 5.5 },
                { "text": "シ", "consonant": "sh", "vowel": "I", "length": 0.12 },
            ],
            "accent": 1,
            "is_locked": true,
            "is_paused": true,
            "pause": 0.43,
        },
        {
            "moras": [
                { "text": "モ", "consonant": "m", "vowel": "o", "length": 0.1, "log_f0": 5.7 },
            ],
            "accent": 1,
            "is_question": true,
        },
    ]);
    let expected = json!({ "prosody": { "text": TEXT, "phrases": phrases } });
    assert_eq!(kept, expected);
    assert_eq!(failures(&requests), [(1, vec![])]);

    let sad = with(row(1, TEXT), &json!({ "style": "sad" }));
    let kept = written(&finished(&sad, Ok(answer(&[item(1)]))).unwrap()).unwrap();
    assert!(kept["prosody"]["level"].is_number());
    assert_eq!(kept["style"], "sad");
}

#[test]
fn an_answer_that_does_not_fit_is_not_kept() {
    let change = |pointer: &str, value: Value| {
        let mut item = item(1);
        *item.pointer_mut(pointer).unwrap() = value;
        finished(&row(1, TEXT), Ok(answer(&[item]))).unwrap_err()
    };
    change("/prosody/moras", json!([]));
    change("/accent_phrases", json!([]));
    change("/accent_phrases/1/moras", json!([]));
    change("/prosody/moras/0/start", json!("0"));
    change("/status", json!("later"));
    let error = finished(&row(1, TEXT), Ok(answer(&[item(2)]))).unwrap_err();
    assert!(error.contains("did not answer"), "{error}");
    assert!(finished(&row(1, TEXT), Ok(json!([]))).is_err());
}

#[test]
fn a_line_says_whether_its_prosody_is_still_right() {
    let none = json!({});
    assert!(texts(view(&row(1, TEXT)), &none).contains("No prosody yet"));
    let line = extracted(row(1, TEXT));
    assert!(texts(view(&line), &none).contains("up to date"));

    let mut changed = line.clone();
    changed.text = "箸を置く".into();
    assert!(texts(view(&changed), &none).contains("The text has changed"));
    let happy = json!({ "style": "happy" });
    assert!(texts(view(&line), &happy).contains("The style or the dictionary has changed"));
    let word = |surface: &str| {
        let word = json!({ "surface": surface, "reading": "ハシ" });
        json!({ "words": { "1": word } })
    };
    assert!(texts(view(&line), &word("箸")).contains("dictionary has changed"));
    assert!(texts(view(&line), &word("橋")).contains("up to date"));
}

#[test]
fn a_prosody_can_be_turned_off_and_cleared() {
    let line = extracted(row(1, TEXT));
    let turn = |line: &Row, is_on| {
        let change = SlotChange {
            view: view(line),
            slot: USE.into(),
            value: SlotValue::Boolean(is_on),
        };
        let event = Event::SlotChanged(change);
        let requests = CloudProsody::update(event, context(&json!({}))).unwrap();
        with(row(1, TEXT), &written(&requests).unwrap())
    };
    let off = turn(&line, false);
    assert!(texts(view(&off), &json!({})).contains("turned off"));
    assert_eq!(turn(&off, true).ext[0].value, line.ext[0].value);
    let cleared = press(view(&off), CLEAR, &json!({})).unwrap();
    assert_eq!(written(&cleared), None);

    let mut styled: Value = serde_json::from_str(&line.ext[0].value).unwrap();
    styled["style"] = json!("happy");
    let cleared = press(view(&with(row(1, TEXT), &styled)), CLEAR, &json!({})).unwrap();
    assert_eq!(written(&cleared), Some(json!({ "style": "happy" })));
}

#[test]
fn a_check_sends_only_lines_that_need_it() {
    let mut off: Value = serde_json::from_str(&extracted(row(3, TEXT)).ext[0].value).unwrap();
    off["is_off"] = true.into();
    let mut changed = extracted(row(5, TEXT));
    changed.text = "別の文".into();
    let rows = vec![
        row(1, TEXT),
        extracted(row(2, TEXT)),
        with(row(3, TEXT), &off),
        row(4, &"あ".repeat(201)),
        changed,
    ];
    let options = "{}".into();
    let requests = ask(&CheckRows { options, rows }).unwrap();
    let items = json!([{ "id": "1", "text": TEXT }, { "id": "5", "text": "別の文" }]);
    assert_eq!(sent(&requests)["items"], items);
    let skipped = requests.iter().filter_map(|request| match request {
        Request::Skip(Skipped { count, reason }) => Some((*count, reason.as_str())),
        _ => None,
    });
    let skipped: Vec<_> = skipped.collect();
    assert_eq!(skipped, [(1, IS_FRESH), (1, IS_OFF), (1, TOO_LONG)]);

    let options = "{}".into();
    let rows = vec![extracted(row(2, TEXT))];
    let requests = ask(&CheckRows { options, rows }).unwrap();
    assert!(matches!(requests.as_slice(), [Request::Skip(_)]));
}

#[test]
fn a_check_takes_the_setup_along_and_few_lines_at_once() {
    let settings = json!({ "style": "happy" });
    let requests = press(settings_view(), EXTRACT_ALL, &settings).unwrap();
    let [
        Request::StartJob(Job {
            task: Task::Check(check),
            ..
        }),
    ] = requests.as_slice()
    else {
        panic!("no check");
    };
    assert_eq!(check.max_rows, Some(MAX_ITEMS));
    let requests = ask(&CheckRows {
        options: check.options.clone(),
        rows: vec![row(1, TEXT)],
    });
    let happy = Style::Happy.caption().unwrap();
    assert_eq!(
        sent(&requests.unwrap())["items"][0]["caption"],
        json!(happy)
    );
}

#[test]
fn a_line_that_fails_does_not_stop_the_others() {
    let failed = json!({ "id": "2", "status": "error", "error": { "code": "alignment_failed" } });
    let rows = vec![row(1, TEXT), row(2, TEXT), row(3, TEXT)];
    let requests = checked(rows, Ok(answer(&[failed, item(1)]))).unwrap();
    let writes = requests.iter().filter_map(|request| match request {
        Request::WriteExt(ExtWrite { row, .. }) => *row,
        _ => None,
    });
    assert_eq!(writes.collect::<Vec<_>>(), [1]);
    let failures = failures(&requests);
    assert_eq!(failures[0], (1, vec![]));
    assert!(failures[1].1[0].contains("(alignment_failed)"));
    assert!(failures[2].1[0].contains("did not answer"));
}

#[test]
fn every_failure_says_what_to_do() {
    for (code, words) in [
        ("signed_out", "Sign in"),
        ("session_ended", "Sign in"),
        ("subscription_required", "Pro plan"),
        ("rate_limit_exceeded", "reached its limit"),
        ("offline", "connection"),
        ("upstream_timeout", "busy"),
        ("internal", "(internal)"),
    ] {
        let alone = finished(&row(1, TEXT), Err(code)).unwrap_err();
        let all = checked(vec![row(1, TEXT)], Err(code)).err().unwrap();
        assert!(alone.contains(words), "{code}");
        assert_eq!(alone, all);
        assert!(alone.is_ascii() || alone.contains('’'), "{alone}");
    }
}

#[test]
fn a_style_is_a_preset_or_own_words() {
    let none = json!({});
    let line = row(1, TEXT);
    let happy = written(&set(view(&line), STYLE, "happy", &none).unwrap());
    assert_eq!(happy, Some(json!({ "style": "happy" })));
    let happy = with(row(1, TEXT), &happy.unwrap());
    let kept = written(&set(view(&happy), OWN_STYLE, " ", &none).unwrap());
    assert_eq!(kept, Some(json!({ "style": "happy" })));
    let own = written(&set(view(&happy), OWN_STYLE, " 静かに ", &none).unwrap());
    assert_eq!(own, Some(json!({ "style": { "own": "静かに" } })));
    let own = with(row(1, TEXT), &own.unwrap());
    assert_eq!(
        written(&set(view(&own), OWN_STYLE, "", &none).unwrap()),
        None
    );
    assert!(set(view(&line), STYLE, "other", &none).is_err());
    assert!(set(view(&line), OWN_STYLE, &"あ".repeat(301), &none).is_err());
}

#[test]
fn the_dictionary_takes_only_what_the_cloud_takes() {
    let added = written(&press(settings_view(), ADD_WORD, &json!({})).unwrap()).unwrap();
    let edit = |slot: &str, value: &str| set(settings_view(), slot, value, &added);
    let read = written(&edit("reading:1", "はし").unwrap()).unwrap();
    assert_eq!(read["words"]["1"]["reading"], "ハシ");
    assert!(edit("reading:1", "箸").is_err());
    assert!(edit("reading:1", &"ア".repeat(65)).is_err());
    assert!(edit("surface:1", &"箸".repeat(33)).is_err());
    assert!(edit("accent:1", "64").is_ok());
    for wrong in ["65", "-1", "x"] {
        assert!(edit("accent:1", wrong).is_err(), "{wrong}");
    }
    assert!(edit("surface:9", "箸").is_err());
    let removed = written(&press(settings_view(), "remove-word:1", &added).unwrap());
    assert_eq!(removed, Some(json!({})));

    let mut words = serde_json::Map::new();
    for id in 0..100 {
        words.insert(id.to_string(), json!({ "surface": "", "reading": "" }));
    }
    assert!(press(settings_view(), ADD_WORD, &json!({ "words": words })).is_err());
}

#[test]
fn a_broken_ext_does_not_panic() {
    for value in ["", "null", "{", r#"{"prosody":7}"#, r#"{"style":"x"}"#] {
        let mut line = row(1, TEXT);
        line.ext = ext(value);
        let context = || Context {
            data: None,
            settings: ext(value),
        };
        assert!(!CloudProsody::render(view(&line), context()).is_empty());
        assert!(!CloudProsody::render(settings_view(), context()).is_empty());
        assert!(press(view(&line), EXTRACT, &json!({})).is_ok());
    }
}

#[test]
fn the_page_is_in_english() {
    let is_japanese = |c: char| matches!(c, '\u{3000}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}');
    let line = extracted(row(1, "hashi"));
    let words = json!({ "1": { "surface": "a", "reading": "" } });
    let settings = json!({ "style": "happy", "words": words });
    for view in [view(&line), settings_view()] {
        for node in CloudProsody::render(view, context(&settings)) {
            assert!(!format!("{node:?}").contains(is_japanese), "{node:?}");
        }
    }
}

#[test]
fn a_line_that_cannot_be_read_is_asked_again_only_by_a_person_or_after_a_change() {
    let unreadable = |id: u64| json!({ "id": id.to_string(), "status": "error", "error": { "code": "reading_failed" } });
    let alone = finished(&row(1, "…"), Ok(answer(&[unreadable(1)]))).unwrap();
    let all = checked(vec![row(1, "…")], Ok(answer(&[unreadable(1)]))).unwrap();
    assert_eq!(written(&alone), written(&all));
    assert!(failures(&all)[0].1[0].contains("dictionary"));
    let line = with(row(1, "…"), &written(&all).unwrap());
    assert!(texts(view(&line), &json!({})).contains("can’t read this line"));

    let is_sent = |line: &Row, options: Value| {
        let options = options.to_string();
        let rows = vec![line.clone()];
        let requests = ask(&CheckRows { options, rows }).unwrap();
        match requests.as_slice() {
            [Request::StartJob(_)] => true,
            [Request::Skip(Skipped { count: 1, reason })] if reason == IS_UNREADABLE => false,
            requests => panic!("{requests:?}"),
        }
    };
    assert!(!is_sent(&line, json!({})));
    assert!(!is_sent(&line, json!({ "style": "happy" })));
    let word = |surface: &str| json!({ "words": { "1": { "surface": surface, "reading": "ア" } } });
    assert!(!is_sent(&line, word("箸")));
    assert!(is_sent(&line, word("…")), "the message asks for this");
    let mut changed = line.clone();
    changed.text = TEXT.into();
    assert!(is_sent(&changed, json!({})));
    assert!(press(view(&line), EXTRACT, &json!({})).is_ok());

    let kept = written(&finished(&line, Ok(answer(&[item(1)]))).unwrap()).unwrap();
    assert!(kept.get("unreadable").is_none());
    assert!(kept["prosody"].is_object());
}

#[test]
fn another_failure_is_not_remembered() {
    let failed = json!({ "id": "1", "status": "error", "error": { "code": "synthesis_failed" } });
    assert!(finished(&row(1, TEXT), Ok(answer(std::slice::from_ref(&failed)))).is_err());
    let requests = checked(vec![row(1, TEXT)], Ok(answer(&[failed]))).unwrap();
    assert!(matches!(requests.as_slice(), [Request::WriteNotes(_)]));
}
