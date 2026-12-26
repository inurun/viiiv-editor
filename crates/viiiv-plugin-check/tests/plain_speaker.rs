mod common;

use std::collections::BTreeSet;

use common::*;
use viiiv_core::{Body, ClientMessage, Connection, Edit, FieldEdit, Host, HostMessage, Request};
use viiiv_plugin_host::{Error, Event, Plugin, Tier, UiKind};

fn shown(host: &Host, plugin: &Plugin) -> (String, Vec<String>) {
    let tree = plugin.render(host.script(), FIRST).unwrap().recv().unwrap();
    let mut name = String::new();
    let mut actions = Vec::new();
    for node in tree.unwrap().nodes() {
        match &node.kind {
            UiKind::Text { text } => name.clone_from(text),
            UiKind::Button { action, .. } => actions.push(action.clone()),
            _ => {}
        }
    }
    (name, actions)
}

fn press(host: &mut Host, plugin: &Plugin, connection: &Connection, seq: u64, action: &str) {
    let event = Event::Action {
        row: FIRST,
        action: action.into(),
    };
    let answer = plugin.update(host.script(), event).unwrap();
    let writes = answer.recv().unwrap().unwrap().writes.into_iter();
    let request = Request {
        seq,
        settled: seq - 1,
        base: host.script().ver(),
        body: Body::Edit(writes.map(|w| Edit::Field(FieldEdit::from(w))).collect()),
    };
    let received = host.receive(connection, ClientMessage::Request(request));
    let messages = received.unwrap().messages;
    assert!(matches!(messages[0].1, HostMessage::Committed { .. }));
}

#[test]
fn choosing_a_speaker_reaches_the_script() {
    let f = Fixture::new();
    let plugin = f.load(&f.plain_speaker(), Tier::BuiltIn);
    let mut host = Host::new(f.script);
    let connection = host.connect(author(), BTreeSet::from([ns("speaker")]));
    let (name, actions) = shown(&host, &plugin);
    assert_eq!(name, "話者なし");
    assert_eq!(actions.len(), 4);

    press(&mut host, &plugin, &connection, 1, &actions[0]);
    let ext = host.script().ext(FIRST, &ns("speaker")).unwrap().unwrap();
    assert_eq!(ext.value.as_json(), r#"{"speaker":"narrator"}"#);
    assert!(!ext.auto);
    let (name, actions) = shown(&host, &plugin);
    assert_eq!(name, "ナレーション");
    assert_eq!(actions.last().unwrap(), "clear");

    press(&mut host, &plugin, &connection, 2, "clear");
    assert_eq!(host.script().ext(FIRST, &ns("speaker")).unwrap(), None);
}

#[test]
fn an_unknown_speaker_is_shown_and_kept() {
    let mut f = Fixture::new();
    f.set_ext("speaker", r#"{"speaker":"guest"}"#);
    let plugin = f.load(&f.plain_speaker(), Tier::BuiltIn);
    let event = Event::Action {
        row: FIRST,
        action: "assign:missing".into(),
    };
    let answer = plugin.update(&f.script, event).unwrap();
    assert!(matches!(answer.recv().unwrap(), Err(Error::Refused(_))));
    let host = Host::new(f.script);
    assert_eq!(shown(&host, &plugin).0, "guest");
}
