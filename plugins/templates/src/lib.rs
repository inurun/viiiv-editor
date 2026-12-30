use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use viiiv_plugin::{
    Action, Capability, Context, Direction, Event, Guest, Manifest, Request, Setting, SlotChange,
    SlotValue, Surface, TextField, Tier, UiKind, UiNode, View, button, node,
};

const NAMESPACE: &str = "templates";
const SAVE: &str = "save";
const APPLY: &str = "apply:";
const REMOVE: &str = "remove:";
const CONFIRM: &str = "confirm:";
const KEEP: &str = "keep";
const MAX_TEMPLATES: usize = 100;
const MAX_NAME_CHARS: usize = 100;

/// Copies of settings, by name and then by namespace. Each script keeps its own, so nothing depends on these.
#[derive(Default, Serialize, Deserialize)]
struct Data {
    templates: BTreeMap<String, BTreeMap<String, String>>,
    /// The template whose removal waits for a confirmation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    removing: Option<String>,
}

impl Data {
    fn of(context: &Context) -> Self {
        let data = context.data.as_deref();
        data.and_then(|data| serde_json::from_str(data).ok())
            .unwrap_or_default()
    }

    fn write(&self) -> Result<Request, String> {
        let data = serde_json::to_string(self).map_err(|error| error.to_string())?;
        Ok(Request::WriteData(Some(data)))
    }
}

struct Templates;

impl Guest for Templates {
    fn describe() -> Manifest {
        Manifest {
            id: "viiiv.templates".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::BuiltIn,
            namespace: NAMESPACE.into(),
            surfaces: vec![Surface::SettingsPage, Surface::PluginPage],
            capabilities: vec![Capability::ManageSettings],
            shortcuts: Vec::new(),
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
        let data = Data::of(&context);
        let (action, label) = if view.surface == Surface::SettingsPage {
            (APPLY, "Use in this script")
        } else {
            (REMOVE, "Delete")
        };
        if data.templates.is_empty() {
            let note = UiKind::Text("No templates yet".into());
            nodes.push(node("empty", Some("root"), note));
        }
        for (name, settings) in &data.templates {
            let line = format!("template:{name}");
            let namespaces: Vec<_> = settings.keys().map(String::as_str).collect();
            let content = if namespaces.is_empty() {
                "Default".to_owned()
            } else {
                namespaces.join(", ")
            };
            let text = format!("{name} ({content})");
            nodes.push(node(&line, Some("root"), UiKind::Stack(Direction::Row)));
            nodes.push(node(
                &format!("name:{name}"),
                Some(&line),
                UiKind::Text(text),
            ));
            if action == REMOVE && data.removing.as_ref() == Some(name) {
                nodes.push(button(&format!("{CONFIRM}{name}"), &line, "Delete"));
                nodes.push(button(KEEP, &line, "Cancel"));
            } else {
                nodes.push(button(&format!("{action}{name}"), &line, label));
            }
        }
        if view.surface == Surface::SettingsPage {
            let field = UiKind::TextField(TextField {
                slot: SAVE.into(),
                label: "Save as template".into(),
                value: String::new(),
                placeholder: "Template name".into(),
                is_multiline: false,
            });
            nodes.push(node(SAVE, Some("root"), field));
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, String> {
        let mut data = Data::of(&context);
        match event {
            Event::Action(Action { action, .. }) => {
                let gone = "This template is gone";
                if let Some(name) = action.strip_prefix(APPLY) {
                    let template = data.templates.remove(name).ok_or(gone)?;
                    return Ok(vec![apply(template, context)]);
                }
                if let Some(name) = action.strip_prefix(REMOVE) {
                    if !data.templates.contains_key(name) {
                        return Err(gone.into());
                    }
                    data.removing = Some(name.into());
                    return Ok(vec![data.write()?]);
                }
                if let Some(name) = action.strip_prefix(CONFIRM) {
                    if data.removing.take().as_deref() != Some(name) {
                        return Err("Choose the template to delete again".into());
                    }
                    data.templates.remove(name).ok_or(gone)?;
                    return Ok(vec![data.write()?]);
                }
                if action == KEEP {
                    data.removing = None;
                    return Ok(vec![data.write()?]);
                }
                Err(format!("unknown action: {action}"))
            }
            Event::SlotChanged(SlotChange { slot, value, .. }) => match (slot.as_str(), value) {
                (SAVE, SlotValue::Text(name)) if name.trim().is_empty() => Ok(Vec::new()),
                (SAVE, SlotValue::Text(name)) => save(data, name.trim(), context),
                _ => Err(format!("unknown input: {slot}")),
            },
            Event::Rows(_)
            | Event::JobFinished(_)
            | Event::Export(_)
            | Event::Check(_)
            | Event::Checked(_) => Ok(Vec::new()),
        }
    }
}

/// Leaves the script with exactly the settings of the template. What it does not have goes back to the defaults.
fn apply(template: BTreeMap<String, String>, context: Context) -> Request {
    let old = context.settings.into_iter().map(|ext| ext.namespace);
    let other = old.filter(|ns| ns != NAMESPACE && !template.contains_key(ns));
    let removed: Vec<_> = other
        .map(|namespace| Setting {
            namespace,
            value: None,
        })
        .collect();
    let settings = template.into_iter().map(|(namespace, value)| Setting {
        namespace,
        value: Some(value),
    });
    Request::WriteSettings(settings.chain(removed).collect())
}

/// Replaces the template of the same name.
fn save(mut data: Data, name: &str, context: Context) -> Result<Vec<Request>, String> {
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("A name has at most {MAX_NAME_CHARS} characters"));
    }
    if data.templates.len() >= MAX_TEMPLATES && !data.templates.contains_key(name) {
        return Err(format!("No more than {MAX_TEMPLATES} templates"));
    }
    let settings = context.settings.into_iter();
    let settings = settings.filter(|ext| ext.namespace != NAMESPACE);
    let settings: BTreeMap<_, _> = settings.map(|ext| (ext.namespace, ext.value)).collect();
    // Without the approval most settings are missing. This makes the Host ask for it.
    let approval = Request::WriteSettings(Vec::new());
    data.templates.insert(name.into(), settings);
    data.removing = None;
    Ok(vec![approval, data.write()?])
}

viiiv_plugin::export!(Templates);

#[cfg(test)]
mod tests;
