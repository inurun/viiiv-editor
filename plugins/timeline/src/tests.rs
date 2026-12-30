use super::*;

fn row(id: u64, kind: RowKind, start_ms: Option<u32>, end_ms: Option<u32>) -> Row {
    Row {
        id,
        kind,
        text: "とても長い台詞なので途中までしか一覧には出しません".into(),
        time: Time { start_ms, end_ms },
        ext: Vec::new(),
    }
}

fn view() -> View {
    View {
        surface: Surface::BottomPanel,
        subject: Subject::Script(Script {
            id: "script-1".into(),
            name: "main".into(),
            total: 9,
            rows: vec![
                row(1, RowKind::Section, None, None),
                row(2, RowKind::Line, Some(1_000), Some(2_000)),
                row(3, RowKind::Line, None, None),
            ],
            selected: Some(3),
        }),
    }
}

fn context(data: Option<&str>) -> Context {
    Context {
        data: data.map(Into::into),
        settings: Vec::new(),
    }
}

fn change(slot: &str, value: SlotValue) -> Result<Vec<Request>, Text> {
    let slot = slot.into();
    let event = Event::SlotChanged(SlotChange {
        view: view(),
        slot,
        value,
    });
    Timeline::update(event, context(None))
}

fn text(slot: &str, value: &str) -> Result<Vec<Request>, Text> {
    change(slot, SlotValue::Text(value.into()))
}

fn press(action: &str, data: Option<&str>) -> Result<Vec<Request>, Text> {
    let action = action.into();
    let event = Event::Action(Action {
        view: view(),
        action,
    });
    Timeline::update(event, context(data))
}

fn time(requests: Result<Vec<Request>, Text>) -> (u64, Option<u32>, Option<u32>) {
    match &requests.unwrap()[..] {
        [Request::WriteTime(TimeWrite { row, time })] => (*row, time.start_ms, time.end_ms),
        other => panic!("{other:?}"),
    }
}

#[test]
fn lines_show_their_time_and_the_position() {
    let nodes = Timeline::render(view(), context(Some(r#"{"positions":{"script-1":1500}}"#)));
    let find = |id: &str| nodes.iter().find(|node| node.id == id).map(|n| &n.kind);
    assert!(
        matches!(find("start:2"), Some(UiKind::TextField(f)) if f.value.get("en") == "0:01.000")
    );
    assert!(matches!(find("end:3"), Some(UiKind::TextField(f)) if f.value.get("en").is_empty()));
    assert!(find("start:1").is_none(), "a section has no time");
    assert!(
        matches!(find("text:2"), Some(UiKind::Text(t)) if t.get("en").starts_with('▶') && t.get("en").ends_with('…'))
    );
    assert!(matches!(find("text:3"), Some(UiKind::Text(t)) if !t.get("en").starts_with('▶')));
    assert!(matches!(find("position"), Some(UiKind::Slider(s)) if s.value == 1_500.0));
    assert!(find("rest").is_some());
}

#[test]
fn a_time_can_be_typed_cleared_and_taken_from_the_position() {
    assert_eq!(time(text("start:2", "0.5")), (2, Some(500), Some(2_000)));
    assert_eq!(time(text("end:2", " ")), (2, Some(1_000), None));
    let data = Some(r#"{"positions":{"script-1":1500}}"#);
    assert_eq!(time(press("start-here:3", data)), (3, Some(1_500), None));
    assert_eq!(
        time(press("end-here:2", data)),
        (2, Some(1_000), Some(1_500))
    );
}

#[test]
fn what_makes_no_sense_is_refused() {
    assert!(text("start:2", "0:03").is_err(), "it would end first");
    assert!(text("end:2", "0:00.999").is_err());
    assert!(text("start:2", "soon").is_err());
    assert!(text("start:1", "1").is_err(), "a section");
    assert!(text("start:7", "1").is_err(), "a row out of sight");
    assert!(press("start-here:", None).is_err());
}

#[test]
fn the_position_of_each_script_is_kept_apart() {
    let data = |requests: Vec<Request>| match requests.into_iter().next() {
        Some(Request::WriteData(Some(data))) => data,
        other => panic!("{other:?}"),
    };
    let moved = data(change(POSITION, SlotValue::Number(1_234.4)).unwrap());
    assert_eq!(moved, r#"{"positions":{"script-1":1234}}"#);
    for value in [f64::NAN, -1.0] {
        let moved = data(change(POSITION, SlotValue::Number(value)).unwrap());
        assert_eq!(moved, r#"{"positions":{"script-1":0}}"#);
    }
}

#[test]
fn a_shortcut_sets_the_time_of_the_selected_line_only() {
    let data = Some(r#"{"positions":{"script-1":1500}}"#);
    for name in Timeline::describe().shortcuts.iter().map(|s| &s.action) {
        let expected = match name.as_str() {
            "start-here" => (3, Some(1_500), None),
            _ => (3, None, Some(1_500)),
        };
        assert_eq!(time(press(name, data)), expected);
        for selected in [None, Some(1), Some(99)] {
            let mut view = view();
            if let Subject::Script(script) = &mut view.subject {
                script.selected = selected;
            }
            let action = name.clone();
            let event = Event::Action(Action { view, action });
            assert!(Timeline::update(event, context(data)).is_err());
        }
    }
}
