use viiiv_plugin::{Ext, Script, Subject};

use super::*;

fn view(surface: Surface) -> View {
    let subject = match surface {
        Surface::SettingsPage => Subject::Script(Script {
            id: "script-1".into(),
            name: "main".into(),
            total: 0,
            rows: Vec::new(),
            selected: None,
        }),
        _ => Subject::None,
    };
    View { surface, subject }
}

fn context(data: Option<&str>, settings: &[(&str, &str)]) -> Context {
    let ext = |(namespace, value): &(&str, &str)| Ext {
        namespace: (*namespace).into(),
        auto: false,
        value: (*value).into(),
    };
    Context {
        data: data.map(Into::into),
        settings: settings.iter().map(ext).collect(),
    }
}

fn save(name: &str, context: Context) -> Result<Vec<Request>, String> {
    let event = Event::SlotChanged(SlotChange {
        view: view(Surface::SettingsPage),
        slot: SAVE.into(),
        value: SlotValue::Text(name.into()),
    });
    Templates::update(event, context)
}

fn press(action: &str, data: &str) -> Result<Vec<Request>, String> {
    let action = action.into();
    let view = view(Surface::SettingsPage);
    let event = Event::Action(Action { view, action });
    let settings = [("voicevox", "1"), (NAMESPACE, "1")];
    Templates::update(event, context(Some(data), &settings))
}

fn data(requests: Result<Vec<Request>, String>) -> String {
    match requests.unwrap().pop() {
        Some(Request::WriteData(Some(data))) => data,
        other => panic!("{other:?}"),
    }
}

fn actions(surface: Surface, data: &str) -> Vec<String> {
    let nodes = Templates::render(view(surface), context(Some(data), &[]));
    let kinds = nodes.into_iter().map(|node| node.kind);
    kinds
        .filter_map(|kind| match kind {
            UiKind::Button(button) => Some(button.action),
            _ => None,
        })
        .collect()
}

const CAST: &str = r#"{"speakers":[]}"#;

#[test]
fn settings_are_saved_listed_applied_and_removed() {
    let saved = data(save(
        " 解説 ",
        context(
            None,
            &[("speaker", CAST), (NAMESPACE, "1"), ("subtitle", "{}")],
        ),
    ));
    assert_eq!(actions(Surface::SettingsPage, &saved), ["apply:解説"]);
    assert_eq!(actions(Surface::PluginPage, &saved), ["remove:解説"]);

    let applied = press("apply:解説", &saved).unwrap();
    let [Request::WriteSettings(settings)] = &applied[..] else {
        panic!("{applied:?}");
    };
    let settings = settings.iter();
    let settings: Vec<_> = settings
        .map(|setting| (&*setting.namespace, setting.value.as_deref()))
        .collect();
    assert_eq!(
        settings,
        [
            ("speaker", Some(CAST)),
            ("subtitle", Some("{}")),
            ("voicevox", None)
        ]
    );

    assert!(press("confirm:解説", &saved).is_err(), "not asked yet");
    let asked = data(press("remove:解説", &saved));
    assert_eq!(
        actions(Surface::PluginPage, &asked),
        ["confirm:解説", "keep"]
    );
    assert_eq!(actions(Surface::SettingsPage, &asked), ["apply:解説"]);
    assert_eq!(data(press("keep", &asked)), saved);
    let removed = data(press("confirm:解説", &asked));
    assert!(actions(Surface::PluginPage, &removed).is_empty());
    assert!(press("apply:解説", &removed).is_err());
}

#[test]
fn the_same_name_replaces_the_template() {
    let first = data(save("a", context(None, &[("speaker", "1")])));
    let second = data(save("a", context(Some(&first), &[("speaker", "2")])));
    assert_eq!(second, r#"{"templates":{"a":{"speaker":"2"}}}"#);
}

#[test]
fn a_template_needs_a_name_and_the_approval() {
    assert!(
        save(" ", context(None, &[("speaker", "1")]))
            .unwrap()
            .is_empty()
    );
    let long = "a".repeat(MAX_NAME_CHARS + 1);
    assert!(save(&long, context(None, &[("speaker", "1")])).is_err());
    let asked = save("a", context(None, &[])).unwrap();
    assert!(matches!(&asked[0], Request::WriteSettings(settings) if settings.is_empty()));
}
