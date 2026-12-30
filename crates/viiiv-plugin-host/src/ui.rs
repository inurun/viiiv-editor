use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::bindings::exports::viiiv::plugin::api;
use crate::error::{Error, Result};
use crate::folder::is_inner_path;
use crate::text::Text;

const MAX_NODES: usize = 1_000;
const MAX_DEPTH: usize = 16;
const MAX_ITEMS: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Row,
    Column,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slider {
    pub slot: String,
    pub value: f64,
    pub fallback: f64,
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    pub slot: String,
    pub values: Vec<f64>,
    pub fallback: Vec<f64>,
    pub labels: Vec<String>,
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Select {
    pub slot: String,
    pub value: Option<String>,
    pub options: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: Text,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Switch {
    pub slot: String,
    pub label: Text,
    pub value: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToggleGroup {
    pub slot: String,
    pub label: Text,
    pub values: Vec<String>,
    pub options: Vec<Choice>,
    pub is_multiple: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextField {
    pub slot: String,
    pub label: Text,
    pub value: Text,
    pub placeholder: Text,
    pub is_multiline: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Audio {
    pub label: Text,
    pub artifact: String,
    pub action: String,
    /// Whether the Host has the artifact.
    pub is_ready: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum UiKind {
    Stack { direction: Direction },
    Text { text: Text },
    Button { label: Text, action: String },
    Slider(Slider),
    Select(Select),
    Canvas(Canvas),
    Audio(Audio),
    Switch(Switch),
    ToggleGroup(ToggleGroup),
    TextField(TextField),
}

/// Serializes to the `UiNode` of `packages/ui-tree`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiNode {
    pub id: String,
    pub parent: Option<String>,
    #[serde(flatten)]
    pub kind: UiKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Flaw {
    Size,
    Duplicate,
    Root,
    Orphan,
    LeafParent,
    Cycle,
    Depth,
    Slot,
    Range,
    Length,
    Choice,
    Items,
    Artifact,
    Text,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct UiTree(Vec<UiNode>);

impl UiTree {
    pub fn nodes(&self) -> &[UiNode] {
        &self.0
    }
}

impl UiTree {
    /// `has` answers whether the Host has an artifact.
    pub(crate) fn mark_ready(mut self, has: impl Fn(&str) -> bool) -> Result<Self> {
        for UiNode { id, kind, .. } in &mut self.0 {
            let UiKind::Audio(audio) = kind else {
                continue;
            };
            if !is_inner_path(&audio.artifact) {
                return Err(Error::InvalidUi {
                    flaw: Flaw::Artifact,
                    node: id.clone(),
                });
            }
            audio.is_ready = has(&audio.artifact);
        }
        Ok(self)
    }
}

impl TryFrom<Vec<UiNode>> for UiTree {
    type Error = Error;

    fn try_from(nodes: Vec<UiNode>) -> Result<Self> {
        match find_flaw(&nodes) {
            None => Ok(Self(nodes)),
            Some((flaw, node)) => Err(Error::InvalidUi {
                flaw,
                node: node.to_owned(),
            }),
        }
    }
}

fn find_flaw(nodes: &[UiNode]) -> Option<(Flaw, &str)> {
    if let Some(extra) = nodes.get(MAX_NODES) {
        return Some((Flaw::Size, &extra.id));
    }
    let mut by_id = HashMap::new();
    let mut slots = HashSet::new();
    let mut items = 0;
    for node in nodes {
        let id = node.id.as_str();
        if by_id.insert(id, node).is_some() {
            return Some((Flaw::Duplicate, id));
        }
        let (slot, min, max, values) = match &node.kind {
            UiKind::Stack { .. }
            | UiKind::Text { .. }
            | UiKind::Button { .. }
            | UiKind::Audio(_) => continue,
            UiKind::Select(select) => {
                items += select.options.len();
                if items > MAX_ITEMS {
                    return Some((Flaw::Items, id));
                }
                if !slots.insert(&select.slot) {
                    return Some((Flaw::Slot, id));
                }
                if !are_valid_choices(&select.options, select.value.iter()) {
                    return Some((Flaw::Choice, id));
                }
                continue;
            }
            UiKind::ToggleGroup(group) => {
                items += group.options.len();
                if items > MAX_ITEMS {
                    return Some((Flaw::Items, id));
                }
                if !slots.insert(&group.slot) {
                    return Some((Flaw::Slot, id));
                }
                let is_too_many = !group.is_multiple && group.values.len() > 1;
                if is_too_many || !are_valid_choices(&group.options, group.values.iter()) {
                    return Some((Flaw::Choice, id));
                }
                continue;
            }
            UiKind::Switch(Switch { slot, .. }) | UiKind::TextField(TextField { slot, .. }) => {
                if !slots.insert(slot) {
                    return Some((Flaw::Slot, id));
                }
                continue;
            }
            UiKind::Slider(slider) => {
                let values = vec![slider.value, slider.fallback];
                (&slider.slot, slider.min, slider.max, values)
            }
            UiKind::Canvas(canvas) => {
                items += canvas.labels.len().max(canvas.values.len());
                if items > MAX_ITEMS {
                    return Some((Flaw::Items, id));
                }
                let values = [&canvas.values[..], &canvas.fallback].concat();
                (&canvas.slot, canvas.min, canvas.max, values)
            }
        };
        if !slots.insert(slot) {
            return Some((Flaw::Slot, id));
        }
        // JSON cannot carry NaN and infinity to the clients.
        let is_finite = [min, max].iter().chain(&values).all(|v| v.is_finite());
        if min >= max || !is_finite {
            return Some((Flaw::Range, id));
        }
        if let UiKind::Canvas(canvas) = &node.kind
            && [canvas.values.len(), canvas.fallback.len()] != [canvas.labels.len(); 2]
        {
            return Some((Flaw::Length, id));
        }
    }

    let mut roots = Vec::new();
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for node in nodes {
        let id = node.id.as_str();
        let Some(parent) = node.parent.as_deref() else {
            roots.push(id);
            continue;
        };
        match by_id.get(parent) {
            None => return Some((Flaw::Orphan, id)),
            Some(UiNode {
                kind: UiKind::Stack { .. },
                ..
            }) => children.entry(parent).or_default().push(id),
            Some(_) => return Some((Flaw::LeafParent, id)),
        }
    }
    let [root] = roots[..] else {
        return Some((Flaw::Root, roots.get(1).unwrap_or(&"missing")));
    };

    let mut depths = HashMap::from([(root, 1)]);
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        let depth = depths[id] + 1;
        for child in children.remove(id).unwrap_or_default() {
            depths.insert(child, depth);
            pending.push(child);
        }
    }
    let find = |flaw, is_flawed: &dyn Fn(Option<&usize>) -> bool| {
        let node = nodes.iter().find(|node| is_flawed(depths.get(&*node.id)))?;
        Some((flaw, node.id.as_str()))
    };
    find(Flaw::Cycle, &|depth| depth.is_none())
        .or_else(|| find(Flaw::Depth, &|depth| depth.is_some_and(|d| *d > MAX_DEPTH)))
}

/// Every option may be chosen once.
fn are_valid_choices<'a>(options: &[Choice], chosen: impl Iterator<Item = &'a String>) -> bool {
    let mut left = HashSet::new();
    let mut options = options.iter().map(|option| option.value.as_str());
    options.all(|value| !value.is_empty() && left.insert(value)) && { chosen }
        .all(|value| left.remove(value.as_str()))
}

fn choices(options: Vec<api::Choice>) -> Result<Vec<Choice>> {
    let options = options.into_iter();
    options
        .map(|api::Choice { value, label }| {
            let label = label.try_into()?;
            Ok(Choice { value, label })
        })
        .collect()
}

impl TryFrom<api::UiNode> for UiNode {
    type Error = Error;

    fn try_from(api::UiNode { id, parent, kind }: api::UiNode) -> Result<Self> {
        match UiKind::try_from(kind) {
            Ok(kind) => Ok(Self { id, parent, kind }),
            Err(_) => Err(Error::InvalidUi {
                flaw: Flaw::Text,
                node: id,
            }),
        }
    }
}

impl TryFrom<api::UiKind> for UiKind {
    type Error = Error;

    fn try_from(kind: api::UiKind) -> Result<Self> {
        Ok(match kind {
            api::UiKind::Stack(direction) => UiKind::Stack {
                direction: match direction {
                    api::Direction::Row => Direction::Row,
                    api::Direction::Column => Direction::Column,
                },
            },
            api::UiKind::Text(text) => UiKind::Text {
                text: text.try_into()?,
            },
            api::UiKind::Button(api::Button { label, action }) => UiKind::Button {
                label: label.try_into()?,
                action,
            },
            api::UiKind::Slider(slider) => UiKind::Slider(Slider {
                slot: slider.slot,
                value: slider.value,
                fallback: slider.fallback,
                min: slider.min,
                max: slider.max,
            }),
            api::UiKind::Select(select) => UiKind::Select(Select {
                slot: select.slot,
                value: select.value,
                options: choices(select.options)?,
            }),
            api::UiKind::Switch(switch) => UiKind::Switch(Switch {
                slot: switch.slot,
                label: switch.label.try_into()?,
                value: switch.value,
            }),
            api::UiKind::ToggleGroup(group) => UiKind::ToggleGroup(ToggleGroup {
                slot: group.slot,
                label: group.label.try_into()?,
                values: group.values,
                options: choices(group.options)?,
                is_multiple: group.is_multiple,
            }),
            api::UiKind::TextField(field) => UiKind::TextField(TextField {
                slot: field.slot,
                label: field.label.try_into()?,
                value: field.value.try_into()?,
                placeholder: field.placeholder.try_into()?,
                is_multiline: field.is_multiline,
            }),
            api::UiKind::Audio(audio) => UiKind::Audio(Audio {
                label: audio.label.try_into()?,
                artifact: audio.artifact,
                action: audio.action,
                is_ready: false,
            }),
            api::UiKind::Canvas(canvas) => UiKind::Canvas(Canvas {
                slot: canvas.slot,
                values: canvas.values,
                fallback: canvas.fallback,
                labels: canvas.labels,
                min: canvas.min,
                max: canvas.max,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Case {
        name: String,
        nodes: Vec<UiNode>,
        flaw: Option<Flaw>,
    }

    #[test]
    fn agrees_with_the_clients_on_every_shared_tree() {
        let json = include_str!("../../../packages/ui-tree/test/trees.json");
        let cases: Vec<Case> = serde_json::from_str(json).unwrap();
        let originals: Vec<serde_json::Value> = serde_json::from_str(json).unwrap();
        for (case, original) in cases.into_iter().zip(originals) {
            let serialized = serde_json::to_value(&case.nodes).unwrap();
            assert_eq!(serialized, original["nodes"], "{}", case.name);
            let flaw = find_flaw(&case.nodes).map(|(flaw, _)| flaw);
            assert_eq!(flaw, case.flaw, "{}", case.name);
        }
    }

    #[test]
    fn rejects_too_many_nodes() {
        let node = |index: usize| UiNode {
            id: index.to_string(),
            parent: (index > 0).then(|| "0".to_owned()),
            kind: UiKind::Stack {
                direction: Direction::Row,
            },
        };
        let nodes: Vec<_> = (0..=MAX_NODES).map(node).collect();
        assert_eq!(find_flaw(&nodes[..MAX_NODES]), None);
        assert_eq!(find_flaw(&nodes), Some((Flaw::Size, "1000")));
    }

    #[test]
    fn rejects_too_many_bars_and_options_in_total() {
        let canvas = |id: &str, count| UiNode {
            id: id.into(),
            parent: (id != "0").then(|| "root".to_owned()),
            kind: UiKind::Canvas(Canvas {
                slot: id.into(),
                values: vec![0.0; count],
                fallback: vec![0.0; count],
                labels: vec![String::new(); count],
                min: 0.0,
                max: 1.0,
            }),
        };
        assert_eq!(find_flaw(&[canvas("0", MAX_ITEMS)]), None);
        let nodes = [canvas("0", MAX_ITEMS), canvas("1", 1)];
        assert_eq!(find_flaw(&nodes), Some((Flaw::Items, "1")));
    }

    #[test]
    fn rejects_numbers_that_json_cannot_carry() {
        let slider = |value, max| {
            let kind = UiKind::Slider(Slider {
                slot: "s".into(),
                value,
                fallback: 0.0,
                min: 0.0,
                max,
            });
            [UiNode {
                id: "a".into(),
                parent: None,
                kind,
            }]
        };
        assert_eq!(find_flaw(&slider(0.0, 1.0)), None);
        for nodes in [
            slider(f64::NAN, 1.0),
            slider(0.0, f64::NAN),
            slider(0.0, f64::INFINITY),
        ] {
            assert_eq!(find_flaw(&nodes), Some((Flaw::Range, "a")));
        }
    }
}
