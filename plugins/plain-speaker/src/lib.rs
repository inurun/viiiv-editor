use serde::{Deserialize, Serialize};
use viiiv_plugin::{
    Button, Direction, Event, ExtWrite, Guest, Manifest, Request, Row, RowKind, Tier, UiKind,
    UiNode,
};

const NAMESPACE: &str = "speaker";
const ASSIGN: &str = "assign:";
const CLEAR: &str = "clear";

struct Speaker {
    id: &'static str,
    name: &'static str,
}

const SPEAKERS: [Speaker; 4] = [
    Speaker {
        id: "narrator",
        name: "ナレーション",
    },
    Speaker {
        id: "a",
        name: "話者 A",
    },
    Speaker {
        id: "b",
        name: "話者 B",
    },
    Speaker {
        id: "c",
        name: "話者 C",
    },
];

#[derive(Serialize, Deserialize)]
struct Assignment {
    speaker: String,
}

struct PlainSpeaker;

impl Guest for PlainSpeaker {
    fn describe() -> Manifest {
        Manifest {
            id: "viiiv.plain-speaker".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::BuiltIn,
            namespace: NAMESPACE.into(),
            capabilities: Vec::new(),
        }
    }

    fn render(row: Row, _data: Option<String>) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Row))];
        if row.kind == RowKind::Section {
            return nodes;
        }
        let assigned = assigned(&row);
        let name = match &assigned {
            Some(id) => SPEAKERS
                .iter()
                .find(|speaker| speaker.id == id)
                .map_or(id.as_str(), |speaker| speaker.name),
            None => "話者なし",
        };
        nodes.push(node("assigned", Some("root"), UiKind::Text(name.into())));
        let others = SPEAKERS
            .iter()
            .filter(|speaker| assigned.as_deref() != Some(speaker.id));
        nodes.extend(others.map(|speaker| {
            let action = format!("{ASSIGN}{}", speaker.id);
            button(&action, speaker.name)
        }));
        if assigned.is_some() {
            nodes.push(button(CLEAR, "解除"));
        }
        nodes
    }

    fn update(event: Event, _data: Option<String>) -> Result<Vec<Request>, String> {
        let Event::Action(event) = event else {
            return Ok(Vec::new());
        };
        let value = if event.action == CLEAR {
            None
        } else {
            let speaker = event
                .action
                .strip_prefix(ASSIGN)
                .and_then(|id| SPEAKERS.iter().find(|speaker| speaker.id == id))
                .ok_or_else(|| format!("不明な操作です：{}", event.action))?;
            let assignment = Assignment {
                speaker: speaker.id.into(),
            };
            Some(serde_json::to_string(&assignment).map_err(|error| error.to_string())?)
        };
        Ok(vec![Request::WriteExt(ExtWrite {
            row: event.row.id,
            value,
        })])
    }
}

fn assigned(row: &Row) -> Option<String> {
    let ext = row.ext.iter().find(|ext| ext.namespace == NAMESPACE)?;
    let assignment: Assignment = serde_json::from_str(&ext.value).ok()?;
    Some(assignment.speaker)
}

fn node(id: &str, parent: Option<&str>, kind: UiKind) -> UiNode {
    UiNode {
        id: id.into(),
        parent: parent.map(Into::into),
        kind,
    }
}

fn button(action: &str, label: &str) -> UiNode {
    let kind = UiKind::Button(Button {
        label: label.into(),
        action: action.into(),
    });
    node(action, Some("root"), kind)
}

viiiv_plugin::export!(PlainSpeaker);

#[cfg(test)]
mod tests {
    use super::*;
    use viiiv_plugin::{Action, Ext};

    fn row(kind: RowKind, ext: Option<&str>) -> Row {
        let ext = ext.map(|value| Ext {
            namespace: NAMESPACE.into(),
            auto: false,
            value: value.into(),
        });
        Row {
            id: 1,
            kind,
            text: String::new(),
            ext: ext.into_iter().collect(),
        }
    }

    fn press(action: &str) -> Result<Vec<Request>, String> {
        let event = Event::Action(Action {
            row: row(RowKind::Line, None),
            action: action.into(),
        });
        PlainSpeaker::update(event, None)
    }

    fn shown(row: Row) -> (String, Vec<String>) {
        let mut name = String::new();
        let mut actions = Vec::new();
        for node in PlainSpeaker::render(row, None) {
            match node.kind {
                UiKind::Text(text) => name = text,
                UiKind::Button(button) => actions.push(button.action),
                _ => {}
            }
        }
        (name, actions)
    }

    #[test]
    fn the_assigned_speaker_is_named_and_can_be_cleared() {
        let (name, actions) = shown(row(RowKind::Line, Some(r#"{"speaker":"a"}"#)));
        assert_eq!(name, "話者 A");
        assert_eq!(
            actions,
            ["assign:narrator", "assign:b", "assign:c", "clear"]
        );
    }

    #[test]
    fn a_broken_ext_counts_as_no_speaker() {
        for ext in ["", "null", "[]", r#"{"speaker":1}"#, "{"] {
            let (name, actions) = shown(row(RowKind::Line, Some(ext)));
            assert_eq!(name, "話者なし", "{ext}");
            assert_eq!(actions.len(), SPEAKERS.len(), "{ext}");
        }
    }

    #[test]
    fn a_section_has_no_speaker() {
        assert_eq!(
            PlainSpeaker::render(row(RowKind::Section, None), None).len(),
            1
        );
    }

    #[test]
    fn an_action_writes_or_removes_the_speaker() {
        let requests = press("assign:b").unwrap();
        assert!(matches!(
            requests.as_slice(),
            [Request::WriteExt(ExtWrite { row: 1, value: Some(value) })]
                if value == r#"{"speaker":"b"}"#
        ));
        let requests = press(CLEAR).unwrap();
        assert!(matches!(
            requests.as_slice(),
            [Request::WriteExt(ExtWrite {
                row: 1,
                value: None
            })]
        ));
        assert!(press("assign:missing").is_err());
        assert!(press("").is_err());
    }
}
