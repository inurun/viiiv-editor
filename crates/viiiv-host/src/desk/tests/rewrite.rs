use viiiv_core::{Edit, ExtValue, Namespace, NewRow, Row};

use super::*;
use crate::notation::Refusal;
use crate::rewrite::Plan;

const KEPT: [&str; 2] = ["speaker", "note"];

fn ns(name: &str) -> Namespace {
    name.to_owned().try_into().unwrap()
}

fn ext(json: &str) -> ExtValue {
    ExtValue::parse(json.to_owned()).unwrap()
}

/// Every row with its time and its ext.
type State = Vec<(Row, Vec<Option<String>>)>;

impl Client {
    /// Each row has a time and an ext of its own. `a|text` is spoken by `a`, and `#text` is a section.
    fn written(dir: &Path, rows: &[&str]) -> Self {
        let client = Self::start(dir);
        client.fill(rows);
        client
    }

    fn fill(&self, rows: &[&str]) {
        let rows = rows.iter().enumerate().map(|(at, row)| {
            let own = (ns("note"), ext(&format!("{{\"at\":{at}}}")));
            if let Some(text) = row.strip_prefix('#') {
                return NewRow {
                    kind: Kind::Section,
                    text: text.into(),
                    time: Time::default(),
                    ext: vec![own],
                };
            }
            let (speaker, text) = row.split_once('|').unwrap_or(("", row));
            let speaker = format!(r#"{{"pan":1e2,"speaker":"{speaker}"}}"#);
            let speaker = (!row.starts_with(text)).then(|| (ns("speaker"), ext(&speaker)));
            NewRow {
                kind: Kind::Line,
                text: text.into(),
                time: Time::new(Some(at as u32), None).unwrap(),
                ext: std::iter::once(own).chain(speaker).collect(),
            }
        });
        let rows = rows.collect();
        let edit = Edit::Insert { after: None, rows };
        self.commit(vec![edit]).unwrap();
    }

    fn commit(&self, edits: Vec<Edit>) -> Reported<()> {
        let person = ClientId::from("somebody".to_owned());
        let commit = |session: &mut Session| session.commit(&person, edits, Ver::MAX);
        self.seat.with(commit).unwrap()
    }

    fn state(&self) -> State {
        let state = |session: &mut Session| {
            let script = session.script();
            let ext = |id| {
                let ext = KEPT.map(|name| script.ext(id, &ns(name)).unwrap());
                ext.map(|ext| ext.map(|ext| ext.value.as_json().to_owned()))
            };
            let rows = script.rows().iter();
            rows.map(|row| (row.clone(), ext(row.id).to_vec()))
                .collect()
        };
        self.seat.with(state).unwrap()
    }

    fn ver(&self) -> Ver {
        self.seat.with(|session| session.script().ver()).unwrap()
    }

    fn shown(&self) -> String {
        self.seat.text().unwrap().text.get("en").to_owned()
    }

    fn apply(&self, text: &str) -> Result<Plan, Refusal> {
        let permit = &Permit::always();
        self.seat.apply_text(&author(), text, Ver::MAX, permit)
    }
}

fn counts(plan: &Plan) -> [usize; 4] {
    [plan.added, plan.changed, plan.removed, plan.moved]
}

/// The ID, the time and what another plugin knows, which no text shows.
fn hidden(state: &State) -> Vec<(u64, Time, Option<String>)> {
    let hidden = state
        .iter()
        .map(|(row, ext)| (row.id.0, row.time, ext[1].clone()));
    hidden.collect()
}

#[test]
fn a_text_that_nobody_changed_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let rows = [
        "#Opening",
        "a|yes",
        "b|a\r\nb",
        "yes",
        "10:30",
        "",
        "gone|x\n\n#",
        "a|yes",
    ];
    let client = Client::written(dir.path(), &rows);
    let shown = client.seat.text().unwrap();
    let expected = "# Opening\nSpeaker A: yes\nSpeaker B: a\n| b\nyes\n: 10:30\n:\n@gone: x\n|\n| #\nSpeaker A: yes";
    assert_eq!(shown.text.get("en"), expected);
    assert!(shown.text.get("ja").contains("話者 A: yes"));
    let (state, ver) = (client.state(), client.ver());
    for locale in ["en", "ja"] {
        let text = shown.text.get(locale);
        for text in [text.to_owned(), text.replace('\n', "\r\n") + "\r\n\r\n"] {
            assert_eq!(counts(&client.apply(&text).unwrap()), [0; 4]);
        }
    }
    assert_eq!((client.state(), client.ver()), (state, ver));
    let can_undo = |session: &mut Session| session.script().can_undo(&author());
    assert!(!client.seat.with(can_undo).unwrap());
}

#[test]
fn rows_keep_what_the_text_does_not_show_and_one_undo_takes_all_back() {
    let dir = tempfile::tempdir().unwrap();
    let rows = [
        "#Start",
        "a|yes",
        "b|hello there",
        "a|yes",
        "no",
        "a|good bye",
        "#End",
    ];
    let client = Client::written(dir.path(), &rows);
    let before = client.state();
    let text = "# Start\n\
                Speaker A: good bye\n\
                Speaker B: hello, there\n\
                Speaker C: new\n\
                yes\n\
                Speaker A: no\n\
                # The end\n\
                last\n\
                | of all";
    let planned = client.seat.plan_text(text, client.ver()).unwrap();
    assert_eq!(client.state(), before, "a plan changes nothing");
    let plan = client.apply(text).unwrap();
    assert_eq!(plan.ver, planned.ver + 1, "it is one commit");
    assert_eq!(plan.differences, planned.differences);
    assert_eq!(counts(&plan), [2, 4, 1, 1]);

    let after = client.state();
    assert_eq!(client.shown(), text.replace("\n# The", "\n\n# The"));
    let old = hidden(&before);
    let own = |at: usize| old[at].clone();
    let new = |at: usize| (hidden(&after)[at].0, Time::default(), None);
    let expected = [
        own(0),
        own(5),
        own(2),
        new(3),
        own(3),
        own(4),
        own(6),
        new(7),
    ];
    assert_eq!(hidden(&after), expected);
    let speaker = |at: usize| after[at].1[0].as_deref();
    assert_eq!(speaker(3), Some(r#"{"speaker":"c"}"#));
    assert_eq!(speaker(1), before[5].1[0].as_deref());
    assert_eq!(speaker(4), Some(r#"{"pan":1e2}"#), "only the speaker goes");
    assert_eq!(speaker(5), Some(r#"{"speaker":"a"}"#));

    let gone = plan.differences.iter().find(|it| it.after.is_none());
    assert_eq!(gone.unwrap().row, Some(before[1].0.id));
    let lines: Vec<_> = plan.differences.iter().filter_map(|it| it.line).collect();
    assert_eq!(lines, [2, 3, 4, 5, 6, 7, 8]);

    client.undo();
    assert_eq!(client.state(), before);
    let redo = |session: &mut Session| session.redo(&author());
    client.seat.with(redo).unwrap().unwrap();
    assert_eq!(client.state(), after);
}

#[test]
fn nothing_is_applied_if_anything_is_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::written(dir.path(), &["a|one", "two"]);
    let (state, base) = (client.state(), client.ver());
    let apply = |text: &str, base, permit: &Permit| {
        let applied = client.seat.apply_text(&author(), text, base, permit);
        assert_eq!((client.state(), client.ver()), (state.clone(), base));
        applied.unwrap_err()
    };
    let always = &Permit::always();
    let Refusal::Lines(errors) = apply("new\nNobody: one\n#two", base, always) else {
        panic!("no line is named");
    };
    assert_eq!(errors.iter().map(|it| it.line).collect::<Vec<_>>(), [2, 3]);
    let preview = client.seat.preview_text("Nobody: one", base).unwrap();
    assert_eq!((preview.plan, preview.errors[0].line), (None, 1));

    let too_large = "x".repeat((16 << 20) + 1);
    assert!(matches!(apply(&too_large, base, always), Refusal::Whole(_)));
    let too_many = ":\n".repeat(100_001);
    assert!(matches!(apply(&too_many, base, always), Refusal::Whole(_)));
    let never = &Permit::new(|_| {});
    let refused = Text::from(apply("new", base, never));
    assert_eq!(refused, texts::not_allowed());
}

#[test]
fn a_text_that_does_not_know_a_change_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::written(dir.path(), &["a|one", "two", "three"]);
    let ids: Vec<_> = client.state().iter().map(|it| it.0.id).collect();
    let set = |edit| vec![Edit::Field(edit)];
    let text = "one".into();
    let time = Time::new(Some(7), None).unwrap();
    let row = |ext| NewRow {
        kind: Kind::Line,
        text: "x".into(),
        time: Time::default(),
        ext,
    };
    let rows = vec![row(Vec::new())];
    let cast = r#"{"speakers":[{"id":"a","name":"Alice"}]}"#;
    let ext_of = |id, name, value| {
        let (ns, value) = (ns(name), ext(value));
        set(FieldEdit::SetExt { id, ns, value })
    };
    let seen = [
        set(FieldEdit::SetText { id: ids[1], text }),
        vec![Edit::Delete { id: ids[2] }],
        vec![Edit::Insert { after: None, rows }],
        vec![Edit::Move {
            ids: vec![ids[0]],
            after: Some(ids[1]),
        }],
        ext_of(ids[1], "speaker", r#"{"speaker":"b"}"#),
        ext_of(RowId::SCRIPT, "speaker", cast),
    ];
    let try_after = |edits| {
        let shown = client.seat.text().unwrap();
        client.commit(edits).unwrap();
        let text = shown.text.get("en").to_owned() + "\nnew";
        let (state, permit) = (client.state(), &Permit::always());
        let applied = (client.seat).apply_text(&author(), &text, shown.ver, permit);
        assert_eq!(client.state() == state, applied.is_err());
        applied.map_err(Text::from)
    };
    for edits in seen {
        assert_eq!(try_after(edits).unwrap_err(), texts::conflict());
    }
    let unseen = [
        set(FieldEdit::SetTime { id: ids[1], time }),
        ext_of(ids[1], "note", "7"),
    ];
    for edits in unseen {
        assert_eq!(try_after(edits).unwrap().added, 1);
    }
    assert_eq!(client.state()[0].0.time, time, "it is still there");
}

#[test]
fn any_text_is_applied_as_it_is_and_taken_back_as_a_whole() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let mut seed = 11_u32;
    let mut random = |max: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as usize % max
    };
    let rows = [
        "a|yes",
        "yes",
        "b|yes",
        "#yes",
        "a|yes sir",
        "no",
        "",
        "a|x\ny",
    ];
    let start: Vec<_> = (0..12).map(|_| rows[random(rows.len())]).collect();
    client.fill(&start);
    for _ in 0..200 {
        let mut lines: Vec<String> = Vec::new();
        for line in client.shown().lines().filter(|line| !line.is_empty()) {
            match lines.last_mut().filter(|_| line.starts_with('|')) {
                Some(last) => *last += &format!("\n{line}"),
                None => lines.push(line.to_owned()),
            }
        }
        for _ in 0..=random(4) {
            let at = random(lines.len() + 1);
            match random(4) {
                0 => lines.insert(at, "Speaker B: yes".to_owned()),
                1 if at < lines.len() => drop(lines.remove(at)),
                2 if at < lines.len() => {
                    let line = lines.remove(at);
                    lines.insert(random(lines.len() + 1), line);
                }
                3 if lines.get(at).is_some_and(|line| line != ":") => lines[at] += "!",
                _ => {}
            }
        }
        let text = lines.join("\n");
        let before = client.state();
        let plan = client.apply(&text).unwrap();
        let after = client.state();
        assert_eq!(client.shown().replace("\n\n", "\n"), text);
        let known: BTreeSet<_> = hidden(&before).into_iter().map(|it| it.0).collect();
        let kept = hidden(&after)
            .into_iter()
            .filter(|it| known.contains(&it.0));
        let kept: Vec<_> = kept.collect();
        assert_eq!(kept.len(), after.len() - plan.added);
        assert!(kept.iter().all(|row| hidden(&before).contains(row)));
        if counts(&plan) != [0; 4] {
            client.undo();
            assert_eq!(client.state(), before);
            client.apply(&text).unwrap();
        }
        let order = |session: &mut Session| session.window(0, 1_000).rows;
        let order = client.seat.with(order).unwrap();
        let order: Vec<_> = order.iter().map(|row| row.id.0).collect();
        let ids: Vec<_> = hidden(&client.state()).iter().map(|it| it.0).collect();
        assert_eq!(order, ids, "the index follows");
    }
}

#[test]
fn a_large_script_is_rewritten_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let rows: Vec<_> = (0..10_000).map(|at| format!("a|line {at}")).collect();
    client.fill(&rows.iter().map(String::as_str).collect::<Vec<_>>());
    let before = client.state();
    let text = client.shown().replace("line", "row") + "\nlast";
    let start = std::time::Instant::now();
    assert_eq!(counts(&client.apply(&text).unwrap()), [1, 10_000, 0, 0]);
    assert_eq!(hidden(&client.state())[..10_000], hidden(&before));
    client.undo();
    assert_eq!(client.state(), before);
    client.apply("").unwrap();
    assert!(client.state().is_empty());
    client.undo();
    assert_eq!(client.state(), before);
    assert!(start.elapsed() < WAIT, "{:?}", start.elapsed());
}

#[test]
fn a_script_without_its_speakers_is_not_shown_as_if_nobody_spoke() {
    let dir = tempfile::tempdir().unwrap();
    let mut client = Client::written(dir.path(), &["a|one"]);
    client.plugin = "viiiv.plain-speaker".to_owned().try_into().unwrap();
    client.set_enabled(false);
    let before = client.state();
    assert_eq!(client.shown(), "one");
    assert!(matches!(
        client.apply("Speaker A: one"),
        Err(Refusal::Lines(_))
    ));
    client.apply("one!").unwrap();
    assert_eq!(client.state()[0].1, before[0].1, "the hidden speaker stays");
}
