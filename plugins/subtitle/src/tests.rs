use viiiv_plugin::{ExportRow, Ext, Row, Voice};

use super::*;

fn view() -> View {
    View {
        surface: Surface::ExportTarget,
        subject: Subject::Script(Script {
            id: "script-1".into(),
            name: "main".into(),
            total: 0,
            rows: Vec::new(),
            selected: None,
        }),
    }
}

fn context(data: Option<&str>, options: Option<&str>) -> Context {
    let ext = |value: &str| Ext {
        namespace: NAMESPACE.into(),
        auto: false,
        value: value.into(),
    };
    Context {
        data: data.map(Into::into),
        settings: options.map(ext).into_iter().collect(),
    }
}

fn row(kind: RowKind, text: &str, time: Option<(u32, u32)>) -> ExportRow {
    let time = time.map_or(Time::UNSET, |(start, end)| Time {
        start_ms: Some(start),
        end_ms: Some(end),
    });
    let text = text.into();
    ExportRow {
        row: Row {
            id: 1,
            kind,
            text,
            time,
            ext: Vec::new(),
        },
        voice: Voice::None,
    }
}

fn line(text: &str, time: Option<(u32, u32)>) -> ExportRow {
    row(RowKind::Line, text, time)
}

/// The whole file and the last state.
fn exported(
    format: Format,
    skip: bool,
    steps: Vec<Vec<ExportRow>>,
) -> Result<(String, String), Text> {
    let script = "main".into();
    let options = Options { format, skip };
    let options = serde_json::to_string(&ExportOptions { script, options }).unwrap();
    let (mut file, mut state) = (String::new(), None);
    let last = steps.len() - 1;
    for (at, rows) in steps.into_iter().enumerate() {
        let part = export(ExportRows {
            options: options.clone(),
            state,
            rows,
            is_last: at == last,
        })?;
        for piece in part.pieces {
            match piece {
                Piece::Text(text) => file.push_str(&text),
                other => panic!("{other:?}"),
            }
        }
        state = part.state;
    }
    Ok((file, state.unwrap()))
}

fn data(requests: Vec<Request>) -> String {
    match requests.into_iter().last() {
        Some(Request::WriteData(Some(data))) => data,
        other => panic!("{other:?}"),
    }
}

fn change(slot: &str, value: SlotValue) -> Result<Vec<Request>, Text> {
    let slot = slot.into();
    let event = Event::SlotChanged(SlotChange {
        view: view(),
        slot,
        value,
    });
    Subtitle::update(event, context(None, None))
}

fn press(action: &str, context: Context) -> Result<Vec<Request>, Text> {
    let action = action.into();
    let event = Event::Action(Action {
        view: view(),
        action,
    });
    Subtitle::update(event, context)
}

#[test]
fn numbers_go_on_over_the_parts_of_an_export() {
    let steps = || {
        vec![
            vec![
                row(RowKind::Section, "第一章", None),
                line("一", Some((0, 1_000))),
            ],
            vec![line(" ", None), line("二 & 三", Some((1_000, 2_500)))],
        ]
    };
    let (srt, _) = exported(Format::Srt, false, steps()).unwrap();
    assert_eq!(
        srt,
        "1\n00:00:00,000 --> 00:00:01,000\n一\n\n2\n00:00:01,000 --> 00:00:02,500\n二 & 三\n\n"
    );
    let (vtt, _) = exported(Format::Vtt, false, steps()).unwrap();
    assert_eq!(
        vtt,
        "WEBVTT\n\n1\n00:00:00.000 --> 00:00:01.000\n一\n\n2\n00:00:01.000 --> 00:00:02.500\n二 &amp; 三\n\n"
    );
}

#[test]
fn lines_without_a_time_stop_the_export_or_are_skipped() {
    let steps = || {
        let timed = line("二", Some((5, 6)));
        vec![
            vec![line("一", None)],
            vec![timed, line("三", Some((1, 2)))],
        ]
    };
    let error = exported(Format::Srt, false, steps()).unwrap_err();
    let error = error.get("en");
    assert!(
        error.contains("1 line") && error.contains("“一”"),
        "{error}"
    );
    let (_, state) = exported(Format::Srt, true, steps()).unwrap();
    let result = JobResult {
        id: "main.srt".into(),
        row: None,
        output: Ok(state),
    };
    let requests = Subtitle::update(Event::JobFinished(result), context(None, None));
    let data = data(requests.unwrap());
    for part in [
        "2 lines to exports/main.srt",
        "1 line skipped",
        "1 line starting",
    ] {
        assert!(data.contains(part), "{data}");
    }
    assert!(exported(Format::Srt, true, vec![vec![line("一", None)]]).is_err());
    assert!(exported(Format::Srt, false, vec![Vec::new()]).is_err());
}

#[test]
fn a_pasted_file_is_imported_after_a_confirmation() {
    let srt = "1\n00:00:01,000 --> 00:00:02,000\n一\n\n2\n00:00:09,000 --> 00:00:03,000\n二\n";
    let draft = data(change(PASTE, SlotValue::Text(srt.into())).unwrap());
    let nodes = Subtitle::render(view(), context(Some(&draft), None));
    let is_noted = |node: &UiNode| matches!(&node.kind, UiKind::Text(text) if text.get("en").starts_with("1 line") && text.get("ja").contains("1 行は飛ばします"));
    assert!(nodes.iter().any(is_noted));
    assert!(nodes.iter().all(|node| node.id != PASTE));

    let requests = press(IMPORT, context(Some(&draft), None)).unwrap();
    let [Request::InsertRows(RowInsert { after: None, rows }), _] = &requests[..] else {
        panic!("{requests:?}");
    };
    let [NewRow { text, time, .. }] = &rows[..] else {
        panic!("{rows:?}");
    };
    assert_eq!(text, "一");
    assert_eq!((time.start_ms, time.end_ms), (Some(1_000), Some(2_000)));
    let rest = data(requests);
    assert!(press(IMPORT, context(Some(&rest), None)).is_err());

    let discarded = data(press(DISCARD, context(Some(&draft), None)).unwrap());
    assert_eq!(discarded, rest);
    assert!(change(PASTE, SlotValue::Text("台詞".into())).is_err());
    let large = format!("{srt}\n{}", "あ".repeat(MAX_DATA_BYTES / 3));
    assert!(change(PASTE, SlotValue::Text(large)).is_err());
    let many = "00:01.0 --> 00:02.0\na\n\n".repeat(MAX_CUES + 1);
    let error = change(PASTE, SlotValue::Text(many)).unwrap_err();
    assert!(error.get("en").contains("10001 lines"), "{error}");
    assert!(error.get("ja").contains("10001 行"), "{error}");
}

#[test]
fn the_options_belong_to_the_script_and_choose_the_file() {
    let written = |requests: Vec<Request>| match requests.into_iter().next() {
        Some(Request::WriteExt(ExtWrite { row: None, value })) => value.unwrap(),
        other => panic!("{other:?}"),
    };
    let options = written(change(FORMAT, SlotValue::Texts(vec!["vtt".into()])).unwrap());
    assert_eq!(options, r#"{"format":"vtt","skip":false}"#);
    let requests = press(EXPORT, context(None, Some(&options))).unwrap();
    assert!(matches!(
        &requests[..],
        [Request::StartJob(Job { task: Task::Export(call), row: None, .. })]
            if call.file == "main.vtt"
    ));
    assert!(change(FORMAT, SlotValue::Texts(vec!["ass".into()])).is_err());
}
