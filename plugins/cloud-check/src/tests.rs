use viiiv_plugin::{Ext, Time};

use super::*;

fn row(id: u64, text: &str) -> Row {
    Row {
        id,
        kind: RowKind::Line,
        text: text.into(),
        time: Time::UNSET,
        ext: Vec::new(),
    }
}

fn read(id: u64, text: &str, read_text: &str, moras: &[&str]) -> Row {
    let moras: Vec<_> = moras.iter().map(|mora| json!({ "text": mora })).collect();
    let phrase = json!({ "moras": moras, "pause_mora": { "text": "、" } });
    let query = json!({ "accent_phrases": [phrase, { "moras": [], "pause_mora": null }] });
    let voice = json!({ "style": 3, "reading": { "text": read_text, "style": 3, "query": query } });
    let mut row = row(id, text);
    row.ext.push(Ext {
        namespace: VOICEVOX.into(),
        auto: true,
        value: voice.to_string(),
    });
    row
}

fn ask_about(options: &str, rows: Vec<Row>) -> (Option<serde_json::Value>, Vec<Skipped>) {
    let options = options.to_owned();
    let mut body = None;
    let mut skipped = Vec::new();
    for request in ask(&CheckRows { options, rows }).unwrap() {
        match request {
            Request::StartJob(Job {
                task: Task::SendCloud(call),
                row: None,
                ..
            }) => body = Some(serde_json::from_str(&call.body).unwrap()),
            Request::Skip(skip) => skipped.push(skip),
            _ => panic!("another request"),
        }
    }
    (body, skipped)
}

fn answer(kind: &str, rows: Vec<Row>, output: Result<serde_json::Value, &str>) -> Vec<Note> {
    let requests = keep(CheckedRows {
        options: kind.to_owned(),
        rows,
        output: output.map(|json| json.to_string()).map_err(Text::plain),
    });
    let notes = requests.unwrap().into_iter().filter_map(|it| match it {
        Request::WriteNotes(row) => Some(row.notes),
        _ => None,
    });
    notes.flatten().collect()
}

fn ok(id: &str, level: &str, suggestions: serde_json::Value) -> serde_json::Value {
    json!({ "items": [{ "id": id, "status": "ok", "level": level, "suggestions": suggestions }] })
}

#[test]
fn only_what_the_cloud_can_check_is_sent() {
    let long = "長".repeat(MAX_TEXT_UNITS + 1);
    let (body, skipped) = ask_about("\"typos\"", vec![row(1, "あ"), row(2, &long)]);
    let items = json!([{ "id": "1", "text": "あ" }]);
    assert_eq!(
        body.unwrap(),
        json!({ "protocol_version": 1, "items": items })
    );
    assert_eq!(
        (skipped[0].count, &skipped[0].reason),
        (1, &texts::too_long())
    );

    let rows = vec![
        read(1, "人気", "人気", &["ニ", "ン", "キ"]),
        read(2, "新しい", "古い", &["フ"]),
        read(3, "…", "…", &[]),
        row(4, "あ"),
    ];
    let (body, skipped) = ask_about("\"readings\"", rows);
    let items = json!([{ "id": "1", "text": "人気", "reading": "ニンキ、" }]);
    assert_eq!(body.unwrap()["items"], items);
    assert_eq!(
        (skipped[0].count, &skipped[0].reason),
        (3, &texts::no_reading())
    );
    assert!(ask_about("\"readings\"", vec![row(4, "あ")]).0.is_none());

    let long = "ア".repeat(MAX_READING_UNITS + 1);
    let (_, skipped) = ask_about("\"readings\"", vec![read(1, "あ", "あ", &[&long])]);
    assert_eq!(skipped[0].reason, texts::reading_too_long());
}

#[test]
fn a_typo_becomes_a_suggestion_only_where_its_place_is_clear() {
    let suggestions = json!([{ "original": "を", "suggestion": "に", "reason": "助詞\nの誤り" }]);
    let find = |text: &str| {
        let output = Ok(ok("1", "typo", suggestions.clone()));
        answer("\"typos\"", vec![row(1, text)], output)
    };
    let notes = find("🎤買い物を行く");
    assert_eq!((notes[0].start, notes[0].end), (5, 6));
    assert_eq!(notes[0].replacement.as_deref(), Some("に"));
    assert_eq!(notes[0].message.get("en"), "Possible typo: 助詞 の誤り");
    assert_eq!(notes[0].message.get("ja"), "誤字の可能性：助詞 の誤り");
    let notes = find("水を店を");
    assert_eq!(notes[0].replacement, None);
    assert_eq!(notes[0].message.get("en"), "“を” may be “に”: 助詞 の誤り");
}

#[test]
fn a_misreading_and_a_notice_are_told_apart() {
    let text = "人気の店の裏は、人気のない路地だった。";
    let line = || vec![read(2, text, text, &["ニ"])];
    let suggestions = json!([{ "surface": "人気", "start": 8, "end": 10, "reading": "ヒトケ" }]);
    let notes = answer("\"readings\"", line(), Ok(ok("2", "misread", suggestions)));
    assert_eq!((notes[0].start, notes[0].end), (8, 10));
    assert_eq!(notes[0].replacement.as_deref(), Some("ヒトケ"));
    let notes = answer("\"readings\"", line(), Ok(ok("2", "notice", json!([]))));
    assert_eq!(notes[0].message.get("en"), "This line may be misread");
    let moved = json!([{ "surface": "人気", "start": 7, "end": 9, "reading": "ヒトケ" }]);
    let notes = answer("\"readings\"", line(), Ok(ok("2", "misread", moved)));
    assert_eq!(notes[0].replacement, None);
}

#[test]
fn a_line_without_an_answer_keeps_what_is_known_about_it() {
    let failed = json!({ "id": "1", "status": "error", "error": { "code": "timeout" } });
    let requests = keep(CheckedRows {
        options: "\"typos\"".into(),
        rows: vec![row(1, "あ"), row(2, "い")],
        output: Ok(json!({ "items": [failed] }).to_string()),
    });
    assert!(matches!(
        requests.unwrap().as_slice(),
        [Request::Skip(Skipped { count: 2, .. })]
    ));
}

#[test]
fn every_failure_says_what_to_do() {
    for (code, words) in [
        ("signed_out", "Sign in"),
        ("subscription_required", "Pro plan"),
        ("rate_limit_exceeded", "reached its limit"),
        ("rate_limited", "reached its limit"),
        ("offline", "connection"),
        ("ai_not_configured", "Try again later"),
        ("internal", "(internal)"),
    ] {
        let error = keep(CheckedRows {
            options: "\"typos\"".into(),
            rows: Vec::new(),
            output: Err(Text::plain(code)),
        });
        assert!(error.unwrap_err().get("en").contains(words), "{code}");
    }
}
