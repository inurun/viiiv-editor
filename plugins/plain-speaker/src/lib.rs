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
