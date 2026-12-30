mod texts;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use viiiv_plugin::{
    Choice, Context, Direction, Event, Ext, ExtWrite, Guest, Manifest, Request, Row, RowKind,
    SlotChange, SlotValue, Subject, Surface, Text, TextField, Tier, ToggleGroup, UiKind, UiNode,
    View, button, ext_of, node, unknown_action, unreadable,
};

const NAMESPACE: &str = "speaker";
const SPEAKER: &str = "speaker";
const ADD: &str = "add";
const REMOVE: &str = "remove:";
const NAME: &str = "name:";

/// The picker shows three nodes for each within the limit of a tree.
const MAX_SPEAKERS: usize = 100;
const MAX_ID_BYTES: usize = 64;

#[derive(Clone, Serialize, Deserialize)]
struct Speaker {
    id: String,
    /// In all languages until a person chooses another.
    name: Text,
    /// By the plugin that has the voice.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    voices: BTreeMap<String, String>,
}

/// The speakers of a script.
#[derive(Serialize, Deserialize)]
struct Cast {
    speakers: Vec<Speaker>,
    /// Lines may still name a speaker that was removed, so no id is used again.
    #[serde(default)]
    next: u32,
}

#[derive(Serialize, Deserialize)]
struct Assignment {
    speaker: String,
}

impl Cast {
    fn of(settings: &[Ext]) -> Self {
        let ext = ext_of(settings, NAMESPACE);
        let mut cast = ext
            .and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or_else(|| Self {
                speakers: usual().into(),
                next: 0,
            });
        let mut known = std::collections::HashSet::new();
        cast.speakers.retain(|s| known.insert(s.id.clone()));
        cast.speakers.truncate(MAX_SPEAKERS);
        cast
    }

    fn find(&self, id: &str) -> Option<&Speaker> {
        self.speakers.iter().find(|speaker| speaker.id == id)
    }

    fn rename(&mut self, id: &str, name: &str) -> Result<(), Text> {
        let name = name.trim();
        if name.is_empty() {
            return Err(texts::enter_name());
        }
        let mut speakers = self.speakers.iter_mut();
        let speaker = speakers.find(|speaker| speaker.id == id);
        speaker.ok_or_else(texts::gone)?.name = Text::plain(name);
        Ok(())
    }

    fn add(&mut self, mut speaker: Speaker) -> Result<(), Text> {
        if self.speakers.len() == MAX_SPEAKERS {
            return Err(texts::too_many(MAX_SPEAKERS));
        }
        if let Text::Plain(name) = &mut speaker.name {
            *name = name.trim().into();
        }
        if speaker.name.get("en").is_empty() {
            return Err(texts::enter_name());
        }
        if !(1..=MAX_ID_BYTES).contains(&speaker.id.len()) || self.find(&speaker.id).is_some() {
            return Err(texts::there_already());
        }
        self.speakers.push(speaker);
        Ok(())
    }

    fn add_unnamed(&mut self) -> Result<(), Text> {
        let is_used = |number: &u32| self.find(&format!("s{number}")).is_some();
        let number = { self.next.. }.find(|number| !is_used(number));
        let number = number.ok_or_else(|| texts::too_many(MAX_SPEAKERS))?;
        self.next = number.saturating_add(1);
        let name = texts::speaker_number(self.speakers.len() + 1);
        self.add(Speaker::new(&format!("s{number}"), name))
    }
}

fn usual() -> [Speaker; 4] {
    [
        Speaker::new("narrator", texts::narration()),
        Speaker::new("a", texts::speaker_letter('A')),
        Speaker::new("b", texts::speaker_letter('B')),
        Speaker::new("c", texts::speaker_letter('C')),
    ]
}

impl Speaker {
    fn new(id: &str, name: Text) -> Self {
        Self {
            id: id.into(),
            name,
            voices: BTreeMap::new(),
        }
    }
}

impl From<&Speaker> for Choice {
    fn from(Speaker { id, name, .. }: &Speaker) -> Self {
        Self {
            value: id.clone(),
            label: name.clone(),
        }
    }
}

struct PlainSpeaker;

impl Guest for PlainSpeaker {
    fn describe() -> Manifest {
        Manifest {
            id: "viiiv.plain-speaker".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::BuiltIn,
            namespace: NAMESPACE.into(),
            surfaces: vec![
                Surface::SpeakerPicker,
                Surface::LineForm,
                Surface::LineRow,
                Surface::Inspector,
            ],
            capabilities: Vec::new(),
            shortcuts: Vec::new(),
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let cast = Cast::of(&context.settings);
        match view.subject {
            Subject::Row(row) if view.surface == Surface::LineRow => mark(&row, &cast),
            Subject::Row(row) => assign(&row, &cast),
            Subject::Script(_) => pick(&cast),
            Subject::None => vec![node("root", None, UiKind::Stack(Direction::Row))],
        }
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, Text> {
        let mut cast = Cast::of(&context.settings);
        match event {
            Event::Action(event) => {
                if event.action == ADD {
                    cast.add_unnamed()?;
                } else {
                    let id = event.action.strip_prefix(REMOVE);
                    let id = id.ok_or_else(|| unknown_action(&event.action))?;
                    cast.speakers.retain(|speaker| speaker.id != id);
                }
                write(None, Some(&cast))
            }
            Event::SlotChanged(SlotChange { view, slot, value }) => {
                if let Subject::Row(row) = view.subject {
                    let speaker = match value {
                        _ if slot != SPEAKER => return Err(unknown_action(&slot)),
                        SlotValue::Unset => None,
                        SlotValue::Texts(ids) => match &ids[..] {
                            [id] if cast.find(id).is_some() => Some(id.clone()),
                            _ => return Err(texts::gone()),
                        },
                        _ => return Err(unknown_action(&slot)),
                    };
                    let assignment = speaker.map(|speaker| Assignment { speaker });
                    return write(Some(row.id), assignment.as_ref());
                }
                if let (ADD, SlotValue::Texts(added)) = (slot.as_str(), &value) {
                    for speaker in added {
                        let speaker = serde_json::from_str(speaker);
                        cast.add(speaker.map_err(unreadable)?)?;
                    }
                    return write(None, Some(&cast));
                }
                let (Some(id), SlotValue::Text(name)) = (slot.strip_prefix(NAME), value) else {
                    return Err(unknown_action(&slot));
                };
                cast.rename(id, &name)?;
                write(None, Some(&cast))
            }
            Event::Rows(_)
            | Event::JobFinished(_)
            | Event::Export(_)
            | Event::Check(_)
            | Event::Checked(_) => Ok(Vec::new()),
        }
    }
}

fn mark(row: &Row, cast: &Cast) -> Vec<UiNode> {
    let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Row))];
    if row.kind == RowKind::Line
        && let Some(id) = assigned(row)
    {
        nodes.push(name_of(&id, cast));
    }
    nodes
}

fn name_of(id: &str, cast: &Cast) -> UiNode {
    let speaker = cast.find(id);
    let name = speaker.map_or_else(|| Text::plain(id), |speaker| speaker.name.clone());
    node("assigned", Some("root"), UiKind::Text(name))
}

fn assign(row: &Row, cast: &Cast) -> Vec<UiNode> {
    let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Row))];
    if row.kind == RowKind::Section {
        return nodes;
    }
    let assigned = assigned(row);
    let (known, removed): (Vec<_>, Vec<_>) =
        assigned.into_iter().partition(|id| cast.find(id).is_some());
    nodes.extend(removed.iter().map(|id| name_of(id, cast)));
    let speakers = UiKind::ToggleGroup(ToggleGroup {
        slot: SPEAKER.into(),
        label: texts::speaker(),
        values: known,
        options: cast.speakers.iter().map(Choice::from).collect(),
        is_multiple: false,
    });
    nodes.push(node(SPEAKER, Some("root"), speakers));
    nodes
}

fn pick(cast: &Cast) -> Vec<UiNode> {
    let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
    for Speaker { id, name, .. } in &cast.speakers {
        let line = format!("speaker:{id}");
        nodes.push(node(&line, Some("root"), UiKind::Stack(Direction::Row)));
        let slot = format!("{NAME}{id}");
        let field = UiKind::TextField(TextField {
            slot: slot.clone(),
            label: texts::speaker_name(),
            value: name.clone(),
            placeholder: texts::name(),
            is_multiline: false,
        });
        nodes.push(node(&slot, Some(&line), field));
        nodes.push(button(&format!("{REMOVE}{id}"), &line, texts::remove()));
    }
    nodes.push(button(ADD, "root", texts::add()));
    nodes
}

fn assigned(row: &Row) -> Option<String> {
    let assignment: Assignment = serde_json::from_str(ext_of(&row.ext, NAMESPACE)?).ok()?;
    Some(assignment.speaker)
}

fn write(row: Option<u64>, value: Option<&impl Serialize>) -> Result<Vec<Request>, Text> {
    let value = value.map(serde_json::to_string).transpose();
    let value = value.map_err(unreadable)?;
    Ok(vec![Request::WriteExt(ExtWrite { row, value })])
}

viiiv_plugin::export!(PlainSpeaker);

#[cfg(test)]
mod tests {
    use super::*;
    use viiiv_plugin::{Action, Script, Time};

    fn ext(value: &str) -> Vec<Ext> {
        vec![Ext {
            namespace: NAMESPACE.into(),
            auto: false,
            value: value.into(),
        }]
    }

    fn line(kind: RowKind, value: Option<&str>) -> View {
        let row = Row {
            id: 1,
            kind,
            text: String::new(),
            time: Time::UNSET,
            ext: value.map(ext).unwrap_or_default(),
        };
        View {
            surface: Surface::Inspector,
            subject: Subject::Row(row),
        }
    }

    fn script() -> View {
        View {
            surface: Surface::SpeakerPicker,
            subject: Subject::Script(Script {
                id: "script-1".into(),
                name: "main".into(),
                total: 0,
                rows: Vec::new(),
                selected: None,
            }),
        }
    }

    fn context(cast: Option<&str>) -> Context {
        Context {
            data: None,
            settings: cast.map(ext).unwrap_or_default(),
        }
    }

    fn press(view: View, action: &str, cast: Option<&str>) -> Result<Option<String>, Text> {
        let action = action.into();
        let event = Event::Action(Action { view, action });
        written(PlainSpeaker::update(event, context(cast))?)
    }

    fn written(requests: Vec<Request>) -> Result<Option<String>, Text> {
        match &requests[..] {
            [Request::WriteExt(ExtWrite { value, .. })] => Ok(value.clone()),
            other => panic!("{other:?}"),
        }
    }

    fn shown_in(locale: &str, view: View, cast: Option<&str>) -> (Vec<String>, Vec<String>) {
        let read = |text: Text| text.get(locale).to_owned();
        let (mut names, mut actions) = (Vec::new(), Vec::new());
        for node in PlainSpeaker::render(view, context(cast)) {
            match node.kind {
                UiKind::Text(text) => names.push(read(text)),
                UiKind::TextField(field) => names.push(read(field.value)),
                UiKind::Button(button) => actions.push(button.action),
                UiKind::ToggleGroup(group) => {
                    names.extend(group.values);
                    actions.extend(group.options.into_iter().map(|choice| read(choice.label)));
                }
                _ => {}
            }
        }
        (names, actions)
    }

    fn shown(view: View, cast: Option<&str>) -> (Vec<String>, Vec<String>) {
        shown_in("en", view, cast)
    }

    #[test]
    fn the_usual_speakers_have_a_name_in_each_language_until_a_person_changes_it() {
        let cast = press(script(), ADD, None).unwrap().unwrap();
        let names = |locale, cast: &str| shown_in(locale, script(), Some(cast)).0;
        let japanese = ["ナレーション", "話者 A", "話者 B", "話者 C", "話者 5"];
        assert_eq!(names("ja", &cast), japanese);
        assert_eq!(names("fr", &cast)[4], "Speaker 5");
        let event = Event::SlotChanged(SlotChange {
            view: script(),
            slot: "name:a".into(),
            value: SlotValue::Text("ずんだ".into()),
        });
        let renamed = PlainSpeaker::update(event, context(Some(&cast))).unwrap();
        let cast = written(renamed).unwrap().unwrap();
        for locale in ["en", "ja"] {
            assert_eq!(names(locale, &cast)[1], "ずんだ");
        }
    }

    #[test]
    fn the_assigned_speaker_is_chosen_among_all() {
        let (chosen, speakers) = shown(line(RowKind::Line, Some(r#"{"speaker":"a"}"#)), None);
        assert_eq!(chosen, ["a"]);
        let usual = ["Narration", "Speaker A", "Speaker B", "Speaker C"];
        assert_eq!(speakers, usual);
        let (names, _) = shown(line(RowKind::Line, Some(r#"{"speaker":"gone"}"#)), None);
        assert_eq!(names, ["gone"]);
    }

    #[test]
    fn a_line_shows_only_the_name_of_its_speaker() {
        let row = |value| View {
            surface: Surface::LineRow,
            ..line(RowKind::Line, value)
        };
        let (names, actions) = shown(row(Some(r#"{"speaker":"a"}"#)), None);
        assert_eq!(names, ["Speaker A"]);
        assert!(actions.is_empty());
        assert!(shown(row(None), None).0.is_empty());
    }

    #[test]
    fn a_broken_ext_counts_as_no_speaker_and_the_usual_cast() {
        for ext in ["", "null", "[]", r#"{"speaker":1}"#, "{"] {
            let (names, actions) = shown(line(RowKind::Line, Some(ext)), Some(ext));
            assert!(names.is_empty(), "{ext}");
            assert_eq!(actions.len(), usual().len(), "{ext}");
        }
    }

    #[test]
    fn a_section_has_no_speaker() {
        let nodes = PlainSpeaker::render(line(RowKind::Section, None), context(None));
        assert_eq!(nodes.len(), 1);
    }

    #[test]
    fn a_choice_writes_or_removes_the_speaker() {
        let choose = |slot: &str, value| {
            let event = Event::SlotChanged(SlotChange {
                view: line(RowKind::Line, None),
                slot: slot.into(),
                value,
            });
            written(PlainSpeaker::update(event, context(None))?)
        };
        let texts = |ids: &[&str]| SlotValue::Texts(ids.iter().map(|&id| id.into()).collect());
        let chosen = choose(SPEAKER, texts(&["b"])).unwrap();
        assert_eq!(chosen.unwrap(), r#"{"speaker":"b"}"#);
        assert_eq!(choose(SPEAKER, SlotValue::Unset).unwrap(), None);
        assert!(choose(SPEAKER, texts(&["missing"])).is_err());
        assert!(choose("", SlotValue::Unset).is_err());
        assert!(press(script(), "", None).is_err());
    }

    #[test]
    fn the_cast_belongs_to_the_script() {
        let cast = press(script(), ADD, None).unwrap().unwrap();
        let cast = press(script(), "remove:narrator", Some(&cast)).unwrap();
        let change = |name: &str| SlotChange {
            view: script(),
            slot: "name:s0".into(),
            value: SlotValue::Text(name.into()),
        };
        let rename = |name| {
            let event = Event::SlotChanged(change(name));
            PlainSpeaker::update(event, context(cast.as_deref()))
        };
        assert!(rename(" ").is_err());
        let cast = written(rename(" ずんだ ").unwrap()).unwrap();
        let (names, _) = shown(script(), cast.as_deref());
        assert_eq!(names, ["Speaker A", "Speaker B", "Speaker C", "ずんだ"]);
        let (names, actions) = shown(
            line(RowKind::Line, Some(r#"{"speaker":"s0"}"#)),
            cast.as_deref(),
        );
        assert_eq!(names, ["s0"]);
        assert_eq!(actions, ["Speaker A", "Speaker B", "Speaker C", "ずんだ"]);
    }

    #[test]
    fn speakers_are_added_with_their_voices() {
        let add = |added: &[&str]| {
            let event = Event::SlotChanged(SlotChange {
                view: script(),
                slot: ADD.into(),
                value: SlotValue::Texts(added.iter().map(|&one| one.into()).collect()),
            });
            written(PlainSpeaker::update(event, context(None))?)
        };
        let voiced = r#"{"id":"x","name":"ずんだ","voices":{"viiiv.voicevox":"3"}}"#;
        let cast = add(&[voiced, r#"{"id":"y","name":" 先生 "}"#]);
        let cast = cast.unwrap().unwrap();
        assert!(cast.contains(voiced));
        let (names, _) = shown(script(), Some(&cast));
        assert_eq!(names[usual().len()..], ["ずんだ", "先生"]);
        let refused = [
            r#"{"id":"a","name":"used"}"#,
            r#"{"id":"","name":"x"}"#,
            r#"{"id":"x","name":" "}"#,
            "{",
        ];
        for one in refused {
            assert!(add(&[one]).is_err(), "{one}");
        }
        let many: Vec<_> = (0..MAX_SPEAKERS)
            .map(|at| format!(r#"{{"id":"n{at}","name":"x"}}"#))
            .collect();
        assert!(add(&many.iter().map(String::as_str).collect::<Vec<_>>()).is_err());
    }

    #[test]
    fn the_id_of_a_removed_speaker_is_not_used_again() {
        let press = |action, cast: Option<&str>| press(script(), action, cast).unwrap().unwrap();
        let added = press(ADD, None);
        let added = press(ADD, Some(&press("remove:s0", Some(&added))));
        assert!(added.contains(r#""id":"s1""#) && !added.contains(r#""id":"s0""#));
    }

    #[test]
    fn a_speaker_that_is_named_twice_is_shown_once() {
        let twice = r#"{"speakers":[{"id":"a","name":"1"},{"id":"a","name":"2"}]}"#;
        assert_eq!(shown(script(), Some(twice)).0, ["1"]);
    }
}
