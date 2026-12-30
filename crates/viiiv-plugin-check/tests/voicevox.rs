mod common;

use common::*;
use viiiv_core::{Edit, FieldEdit};
use viiiv_plugin_host::{
    Canvas, Error, Event, Plugin, Reply, Result, Select, SlotValue, Tier, UiKind,
};

const SPEAKERS: &str = r#"[
    {"name": "四国めたん", "speaker_uuid": "x", "styles": [{"name": "ノーマル", "id": 2, "type": "talk"}], "version": "1"},
    {"name": "ずんだもん", "styles": [{"name": "ノーマル", "id": 3}, {"name": "あまあま", "id": 1}]}
]"#;
const QUERY: &str = r#"{"accent_phrases": [
    {"moras": [{"text": "イ", "pitch": 5.0}, {"text": "チ", "pitch": 0.0}], "accent": 1},
    {"moras": [{"text": "ニ", "pitch": 5.5}], "accent": 1, "pause_mora": null}
], "speedScale": 1.0, "unknown": [1]}"#;

struct Desk {
    f: Fixture,
    plugin: Plugin,
}

impl Desk {
    fn new() -> Self {
        let f = Fixture::new();
        let installed = f
            .runtime
            .inspect(&f.shipped("voicevox"), Tier::Official)
            .unwrap();
        let plugin = f.load_approved(&installed, &installed.manifest().capabilities);
        Self { f, plugin }
    }

    fn send(&mut self, event: Event) -> Result<Reply> {
        let answer = self.plugin.update(&self.f.script, event)?;
        let reply = answer.recv().unwrap()?;
        if !reply.edits.is_empty() {
            let edits = reply.edits.clone();
            self.f.script.edit(&author(), edits).unwrap();
        }
        if let Some(data) = &reply.data {
            self.plugin.write_data(data.clone()).unwrap();
        }
        Ok(reply)
    }

    fn press(&mut self, action: &str) -> Result<Reply> {
        let action = action.to_owned();
        self.send(Event::Action {
            view: FIRST.into(),
            action,
        })
    }

    fn set(&mut self, slot: &str, value: SlotValue) -> Result<Reply> {
        let slot = slot.to_owned();
        self.send(Event::SlotChanged {
            view: FIRST.into(),
            slot,
            value,
        })
    }

    fn finish(&mut self, reply: &Reply, output: &str) -> Result<Reply> {
        let [job] = &reply.jobs[..] else {
            panic!("{reply:?}");
        };
        self.send(Event::JobFinished {
            id: job.id().to_owned(),
            row: job.row(),
            output: Ok(output.to_owned()),
        })
    }

    fn choose(&mut self, style: &str) {
        let reply = self.set("style", SlotValue::Text(style.into())).unwrap();
        self.finish(&reply, QUERY).unwrap();
    }

    fn set_text(&mut self, text: &str) {
        let text = text.into();
        let edit = Edit::Field(FieldEdit::SetText { id: FIRST, text });
        self.f.script.edit(&author(), vec![edit]).unwrap();
    }

    fn kinds(&self) -> Vec<UiKind> {
        let answer = self.plugin.render(&self.f.script, FIRST).unwrap();
        let tree = answer.recv().unwrap().unwrap();
        tree.nodes().iter().map(|node| node.kind.clone()).collect()
    }

    fn select(&self) -> Option<Select> {
        self.kinds().into_iter().find_map(|kind| match kind {
            UiKind::Select(select) => Some(select),
            _ => None,
        })
    }

    fn canvas(&self) -> Option<Canvas> {
        self.kinds().into_iter().find_map(|kind| match kind {
            UiKind::Canvas(canvas) => Some(canvas),
            _ => None,
        })
    }

    fn artifact(&self) -> Option<String> {
        self.kinds().into_iter().find_map(|kind| match kind {
            UiKind::Audio(audio) => Some(audio.artifact),
            _ => None,
        })
    }
}

#[test]
fn the_speaker_list_is_kept_outside_the_script() {
    let mut desk = Desk::new();
    assert_eq!(desk.select(), None);
    let reply = desk.press("speakers").unwrap();
    let reply = desk.finish(&reply, SPEAKERS).unwrap();
    assert!(reply.edits.is_empty());
    let select = desk.select().unwrap();
    assert_eq!(select.value, None);
    let options: Vec<_> = select
        .options
        .iter()
        .map(|o| (&*o.value, o.label.get("en")))
        .collect();
    assert_eq!(
        options,
        [
            ("2", "四国めたん (ノーマル)"),
            ("3", "ずんだもん (ノーマル)"),
            ("1", "ずんだもん (あまあま)")
        ]
    );
}

#[test]
fn a_changed_pitch_changes_the_artifact_and_returns_with_it() {
    let mut desk = Desk::new();
    desk.choose("3");
    let canvas = desk.canvas().unwrap();
    assert_eq!(canvas.labels, ["イ", "チ", "ニ"]);
    assert_eq!(canvas.values, [5.0, 3.0, 5.5]);
    let original = desk.artifact().unwrap();

    let edited = SlotValue::Numbers(vec![6.0, 6.0, 5.5]);
    desk.set("pitch", edited).unwrap();
    let canvas = desk.canvas().unwrap();
    assert_eq!(
        canvas.values,
        [6.0, 3.0, 5.5],
        "a mora without a voice stays"
    );
    assert_eq!(canvas.fallback, [5.0, 3.0, 5.5]);
    assert_ne!(desk.artifact().unwrap(), original);

    desk.press("reset").unwrap();
    assert_eq!(desk.canvas().unwrap().values, canvas.fallback);
    assert_eq!(desk.artifact().unwrap(), original);
    for values in [vec![], vec![5.0; 4]] {
        let result = desk.set("pitch", SlotValue::Numbers(values));
        assert!(matches!(result, Err(Error::Refused(_))));
    }
}

#[test]
fn an_edited_pitch_survives_only_the_same_moras_in_the_same_voice() {
    let mut desk = Desk::new();
    desk.choose("3");
    let edited = [6.0, 3.0, 5.5];
    desk.set("pitch", SlotValue::Numbers(edited.into()))
        .unwrap();

    desk.set_text("いちに");
    assert_eq!(desk.canvas(), None);
    // A voice cannot be made without a reading, so it comes first.
    let reply = desk.press("synthesize").unwrap();
    let reply = desk.finish(&reply, QUERY).unwrap();
    assert_eq!(reply.jobs.len(), 1);
    assert_eq!(desk.canvas().unwrap().values, edited);

    let reply = desk.press("read").unwrap();
    desk.finish(&reply, &QUERY.replace("ニ", "サ")).unwrap();
    assert_eq!(desk.canvas().unwrap().values, [5.0, 3.0, 5.5]);

    desk.set("pitch", SlotValue::Numbers(edited.into()))
        .unwrap();
    desk.choose("1");
    assert_eq!(desk.canvas().unwrap().values, [5.0, 3.0, 5.5]);
}

#[test]
fn unexpected_answers_and_damaged_ext_do_not_crash() {
    let mut desk = Desk::new();
    for answer in [
        "",
        "[]",
        "{}",
        r#"{"accent_phrases":[1]}"#,
        r#"{"accent_phrases":[{"moras":[1]}]}"#,
    ] {
        let reply = desk.set("style", SlotValue::Text("3".into())).unwrap();
        let result = desk.finish(&reply, answer);
        assert!(matches!(result, Err(Error::Refused(_))), "{answer}");
    }
    let reply = desk.press("speakers").unwrap();
    assert!(desk.finish(&reply, "{}").is_err());

    for query in [
        "1",
        "[]",
        r#"{"accent_phrases":1}"#,
        r#"{"accent_phrases":[1,{"moras":[1,{}]}]}"#,
    ] {
        for pitch in ["[]", "[-1]", "[9,9,9]"] {
            let reading = format!(r#"{{"text":"一","style":3,"query":{query},"pitch":{pitch}}}"#);
            desk.f
                .set_ext("voicevox", &format!(r#"{{"style":3,"reading":{reading}}}"#));
            assert!(desk.artifact().is_some());
            desk.press("synthesize").unwrap();
        }
    }
}
