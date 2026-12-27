use viiiv_plugin::{
    Button, Direction, Event, ExtWrite, Guest, Manifest, Request, Row, Tier, UiKind, UiNode,
};

const NAMESPACE: &str = "my-plugin";
const TOGGLE: &str = "toggle";

struct MyPlugin;

impl Guest for MyPlugin {
    fn describe() -> Manifest {
        Manifest {
            id: "com.example.my-plugin".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::ThirdParty,
            namespace: NAMESPACE.into(),
            capabilities: Vec::new(),
        }
    }

    fn render(row: Row, _data: Option<String>) -> Vec<UiNode> {
        let label = if is_marked(&row) { "★" } else { "☆" };
        vec![
            UiNode {
                id: "root".into(),
                parent: None,
                kind: UiKind::Stack(Direction::Row),
            },
            UiNode {
                id: "toggle".into(),
                parent: Some("root".into()),
                kind: UiKind::Button(Button {
                    label: label.into(),
                    action: TOGGLE.into(),
                }),
            },
        ]
    }

    fn update(event: Event, _data: Option<String>) -> Result<Vec<Request>, String> {
        let row = match event {
            Event::Action(event) if event.action == TOGGLE => event.row,
            _ => return Ok(Vec::new()),
        };
        Ok(vec![Request::WriteExt(ExtWrite {
            row: row.id,
            value: (!is_marked(&row)).then(|| "true".into()),
        })])
    }
}

fn is_marked(row: &Row) -> bool {
    let mut ext = row.ext.iter();
    ext.any(|ext| ext.namespace == NAMESPACE && ext.value == "true")
}

viiiv_plugin::export!(MyPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use viiiv_plugin::{Action, Ext, RowKind};

    fn row(ext: Vec<Ext>) -> Row {
        Row {
            id: 1,
            kind: RowKind::Line,
            text: "こんにちは".into(),
            ext,
        }
    }

    #[test]
    fn a_marked_row_is_shown_and_unmarked() {
        let marked = row(vec![Ext {
            namespace: NAMESPACE.into(),
            auto: false,
            value: "true".into(),
        }]);

        let nodes = MyPlugin::render(marked.clone(), None);
        assert!(matches!(&nodes[1].kind, UiKind::Button(button) if button.label == "★"));

        let event = Event::Action(Action {
            row: marked,
            action: TOGGLE.into(),
        });
        let requests = MyPlugin::update(event, None).unwrap();
        assert!(matches!(
            requests.as_slice(),
            [Request::WriteExt(ExtWrite {
                row: 1,
                value: None
            })]
        ));
    }
}
