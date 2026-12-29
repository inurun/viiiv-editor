use serde::{Deserialize, Serialize};
use viiiv_plugin::{
    Context, Direction, Event, Ext, ExtWrite, Guest, Manifest, Request, Row, RowKind, SlotChange,
    SlotValue, Subject, Surface, TextField, Tier, UiKind, UiNode, View, button, ext_of, node,
};

const NAMESPACE: &str = "speaker";
const ASSIGN: &str = "assign:";
const CLEAR: &str = "clear";
const ADD: &str = "add";
const REMOVE: &str = "remove:";
const NAME: &str = "name:";

const DEFAULTS: [(&str, &str); 4] = [
    ("narrator", "ナレーション"),
    ("a", "話者 A"),
    ("b", "話者 B"),
    ("c", "話者 C"),
];
/// The picker shows three nodes for each within the limit of a tree.
const MAX_SPEAKERS: usize = 100;

#[derive(Clone, Serialize, Deserialize)]
struct Speaker {
    id: String,
    name: String,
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
                speakers: DEFAULTS.map(Speaker::from).into(),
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

    fn rename(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("名前を入力してください".into());
        }
        let mut speakers = self.speakers.iter_mut();
        let speaker = speakers.find(|speaker| speaker.id == id);
        speaker.ok_or("この話者はもうありません")?.name = name.into();
        Ok(())
    }

    fn add(&mut self) -> Result<(), String> {
        if self.speakers.len() == MAX_SPEAKERS {
            return Err(format!("話者は {MAX_SPEAKERS} 人までです"));
        }
        let is_used = |number: &u32| self.find(&format!("s{number}")).is_some();
        let number = { self.next.. }.find(|number| !is_used(number));
        let number = number.ok_or("話者をこれ以上追加できません")?;
        self.next = number.saturating_add(1);
        self.speakers.push(Speaker {
            id: format!("s{number}"),
            name: format!("話者 {}", self.speakers.len() + 1),
        });
        Ok(())
    }
}

impl From<(&str, &str)> for Speaker {
    fn from((id, name): (&str, &str)) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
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
                Surface::Inspector,
            ],
            capabilities: Vec::new(),
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let cast = Cast::of(&context.settings);
        match view.subject {
            Subject::Row(row) => assign(&row, &cast),
            Subject::Script(_) => pick(&cast),
            Subject::None => vec![node("root", None, UiKind::Stack(Direction::Row))],
        }
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, String> {
        let mut cast = Cast::of(&context.settings);
        match event {
            Event::Action(event) => match event.view.subject {
                Subject::Row(row) => {
                    let value = if event.action == CLEAR {
                        None
                    } else {
                        let id = event.action.strip_prefix(ASSIGN);
                        let speaker = id.and_then(|id| cast.find(id));
                        let speaker = speaker.ok_or_else(|| unknown(&event.action))?;
                        Some(Assignment {
                            speaker: speaker.id.clone(),
                        })
                    };
                    write(Some(row.id), value.as_ref())
                }
                Subject::Script(_) | Subject::None => {
                    if event.action == ADD {
                        cast.add()?;
                    } else {
                        let id = event.action.strip_prefix(REMOVE);
                        let id = id.ok_or_else(|| unknown(&event.action))?;
                        cast.speakers.retain(|speaker| speaker.id != id);
                    }
                    write(None, Some(&cast))
                }
            },
            Event::SlotChanged(SlotChange { slot, value, .. }) => {
                let (Some(id), SlotValue::Text(name)) = (slot.strip_prefix(NAME), value) else {
                    return Err(unknown(&slot));
                };
                cast.rename(id, &name)?;
                write(None, Some(&cast))
            }
            Event::Rows(_) | Event::JobFinished(_) | Event::Export(_) => Ok(Vec::new()),
        }
    }
}

fn assign(row: &Row, cast: &Cast) -> Vec<UiNode> {
    let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Row))];
    if row.kind == RowKind::Section {
        return nodes;
    }
    let assigned = assigned(row);
    let name = match &assigned {
        Some(id) => cast.find(id).map_or(id, |speaker| &speaker.name),
        None => "話者なし",
    };
    nodes.push(node("assigned", Some("root"), UiKind::Text(name.into())));
    let speakers = cast.speakers.iter();
    let others = speakers.filter(|speaker| assigned.as_ref() != Some(&speaker.id));
    nodes.extend(others.map(|speaker| {
        let action = format!("{ASSIGN}{}", speaker.id);
        button(&action, "root", &speaker.name)
    }));
    if assigned.is_some() {
        nodes.push(button(CLEAR, "root", "解除"));
    }
    nodes
}

fn pick(cast: &Cast) -> Vec<UiNode> {
    let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
    for Speaker { id, name } in &cast.speakers {
        let line = format!("speaker:{id}");
        nodes.push(node(&line, Some("root"), UiKind::Stack(Direction::Row)));
        let slot = format!("{NAME}{id}");
        let field = UiKind::TextField(TextField {
            slot: slot.clone(),
            label: "話者の名前".into(),
            value: name.clone(),
            placeholder: "名前".into(),
            is_multiline: false,
        });
        nodes.push(node(&slot, Some(&line), field));
        nodes.push(button(&format!("{REMOVE}{id}"), &line, "外す"));
    }
    nodes.push(button(ADD, "root", "話者を追加"));
    nodes
}

fn assigned(row: &Row) -> Option<String> {
    let assignment: Assignment = serde_json::from_str(ext_of(&row.ext, NAMESPACE)?).ok()?;
    Some(assignment.speaker)
}

fn write(row: Option<u64>, value: Option<&impl Serialize>) -> Result<Vec<Request>, String> {
    let value = value.map(serde_json::to_string).transpose();
    let value = value.map_err(|error| error.to_string())?;
    Ok(vec![Request::WriteExt(ExtWrite { row, value })])
}

fn unknown(name: &str) -> String {
    format!("不明な操作です：{name}")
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
            }),
        }
    }

    fn context(cast: Option<&str>) -> Context {
        Context {
            data: None,
            settings: cast.map(ext).unwrap_or_default(),
        }
    }

    fn press(view: View, action: &str, cast: Option<&str>) -> Result<Option<String>, String> {
        let action = action.into();
        let event = Event::Action(Action { view, action });
        written(PlainSpeaker::update(event, context(cast))?)
    }

    fn written(requests: Vec<Request>) -> Result<Option<String>, String> {
        match &requests[..] {
            [Request::WriteExt(ExtWrite { value, .. })] => Ok(value.clone()),
            other => panic!("{other:?}"),
        }
    }

    fn shown(view: View, cast: Option<&str>) -> (Vec<String>, Vec<String>) {
        let (mut names, mut actions) = (Vec::new(), Vec::new());
        for node in PlainSpeaker::render(view, context(cast)) {
            match node.kind {
                UiKind::Text(text) => names.push(text),
                UiKind::TextField(field) => names.push(field.value),
                UiKind::Button(button) => actions.push(button.action),
                _ => {}
            }
        }
        (names, actions)
    }

    #[test]
    fn the_assigned_speaker_is_named_and_can_be_cleared() {
        let (names, actions) = shown(line(RowKind::Line, Some(r#"{"speaker":"a"}"#)), None);
        assert_eq!(names, ["話者 A"]);
        assert_eq!(
            actions,
            ["assign:narrator", "assign:b", "assign:c", "clear"]
        );
    }

    #[test]
    fn a_broken_ext_counts_as_no_speaker_and_the_usual_cast() {
        for ext in ["", "null", "[]", r#"{"speaker":1}"#, "{"] {
            let (names, actions) = shown(line(RowKind::Line, Some(ext)), Some(ext));
            assert_eq!(names, ["話者なし"], "{ext}");
            assert_eq!(actions.len(), DEFAULTS.len(), "{ext}");
        }
    }

    #[test]
    fn a_section_has_no_speaker() {
        let nodes = PlainSpeaker::render(line(RowKind::Section, None), context(None));
        assert_eq!(nodes.len(), 1);
    }

    #[test]
    fn an_action_writes_or_removes_the_speaker() {
        let press = |action| press(line(RowKind::Line, None), action, None);
        assert_eq!(press("assign:b").unwrap().unwrap(), r#"{"speaker":"b"}"#);
        assert_eq!(press(CLEAR).unwrap(), None);
        assert!(press("assign:missing").is_err());
        assert!(press("").is_err());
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
        assert_eq!(names, ["話者 A", "話者 B", "話者 C", "ずんだ"]);
        let (names, actions) = shown(
            line(RowKind::Line, Some(r#"{"speaker":"s0"}"#)),
            cast.as_deref(),
        );
        assert_eq!(names, ["ずんだ"]);
        assert_eq!(actions, ["assign:a", "assign:b", "assign:c", "clear"]);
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
