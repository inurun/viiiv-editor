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
