use viiiv_plugin::{
    Button, Context, Direction, Event, ExtWrite, Guest, Manifest, Request, Row, Shortcut, Subject,
    Surface, Text, Tier, UiKind, UiNode, View, When,
};

const NAMESPACE: &str = "my-plugin";
const TOGGLE: &str = "toggle";

viiiv_plugin::texts! {
    ["en", "ja"];

    fn mark_the_line() = ["Mark the line", "行に印を付ける"];
}

struct MyPlugin;

impl Guest for MyPlugin {
    fn describe() -> Manifest {
        Manifest {
            id: "com.example.my-plugin".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::ThirdParty,
            namespace: NAMESPACE.into(),
            surfaces: vec![Surface::Inspector],
            capabilities: Vec::new(),
            shortcuts: vec![Shortcut {
                name: TOGGLE.into(),
                title: mark_the_line(),
                description: None,
                keys: Some("Mod+Shift+M".into()),
                when: When::Row,
                surface: Surface::Inspector,
                action: TOGGLE.into(),
            }],
        }
    }

    fn render(view: View, _context: Context) -> Vec<UiNode> {
        let is_marked = matches!(&view.subject, Subject::Row(row) if is_marked(row));
        let label = if is_marked { "★" } else { "☆" };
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
                    label: Text::plain(label),
                    action: TOGGLE.into(),
                }),
            },
        ]
    }

    fn update(event: Event, _context: Context) -> Result<Vec<Request>, Text> {
        let Event::Action(event) = event else {
            return Ok(Vec::new());
        };
        let Subject::Row(row) = event.view.subject else {
            return Ok(Vec::new());
        };
        if event.action != TOGGLE {
            return Ok(Vec::new());
        }
        Ok(vec![Request::WriteExt(ExtWrite {
            row: Some(row.id),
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
    use viiiv_plugin::{Action, Ext, RowKind, Time};

    fn view(ext: Vec<Ext>) -> View {
        let row = Row {
            id: 1,
            kind: RowKind::Line,
            text: "こんにちは".into(),
            time: Time::UNSET,
            ext,
        };
        View {
            surface: Surface::Inspector,
            subject: Subject::Row(row),
        }
    }

    #[test]
    fn a_marked_row_is_shown_and_unmarked() {
        let context = || Context {
            data: None,
            settings: Vec::new(),
        };
        let marked = view(vec![Ext {
            namespace: NAMESPACE.into(),
            auto: false,
            value: "true".into(),
        }]);

        let nodes = MyPlugin::render(marked.clone(), context());
        assert!(matches!(&nodes[1].kind, UiKind::Button(button) if button.label.get("en") == "★"));

        let event = Event::Action(Action {
            view: marked,
            action: TOGGLE.into(),
        });
        let requests = MyPlugin::update(event, context()).unwrap();
        assert!(matches!(
            requests.as_slice(),
            [Request::WriteExt(ExtWrite {
                row: Some(1),
                value: None
            })]
        ));
    }
}
