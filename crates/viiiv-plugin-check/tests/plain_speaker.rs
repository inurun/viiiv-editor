mod common;

use std::collections::BTreeSet;

use common::*;
use viiiv_core::{Body, ClientMessage, Connection, Host, HostMessage, Request};
use viiiv_plugin_host::{Error, Event, Plugin, SlotValue, Tier, UiKind};

const SPEAKER: &str = "speaker";

/// The name of a speaker who was removed, what is chosen and what there is to choose from.
fn shown(host: &Host, plugin: &Plugin) -> (String, Vec<String>, Vec<String>) {
    let tree = plugin.render(host.script(), FIRST).unwrap().recv().unwrap();
    let mut name = String::new();
    let (mut chosen, mut speakers) = (Vec::new(), Vec::new());
    for node in tree.unwrap().nodes() {
        match &node.kind {
            UiKind::Text { text } => name = text.to_string(),
            UiKind::ToggleGroup(group) => {
                chosen.clone_from(&group.values);
                speakers.extend(group.options.iter().map(|choice| choice.value.clone()));
            }
            _ => {}
        }
    }
    (name, chosen, speakers)
}

fn choose(value: SlotValue) -> Event {
    Event::SlotChanged {
        view: FIRST.into(),
        slot: SPEAKER.into(),
        value,
    }
}

fn send(host: &mut Host, plugin: &Plugin, connection: &Connection, seq: u64, value: SlotValue) {
    let answer = plugin.update(host.script(), choose(value)).unwrap();
    let edits = answer.recv().unwrap().unwrap().edits;
    let request = Request {
        seq,
        settled: seq - 1,
        base: host.script().ver(),
        body: Body::Edit(edits),
    };
    let received = host.receive(connection, ClientMessage::Request(request));
    let messages = received.unwrap().messages;
    assert!(matches!(messages[0].1, HostMessage::Committed { .. }));
}

#[test]
fn choosing_a_speaker_reaches_the_script() {
    let f = Fixture::new();
    let plugin = f.load(&f.shipped("plain_speaker"), Tier::BuiltIn);
    let mut host = Host::new(f.script);
    let connection = host.connect(author(), BTreeSet::from([ns("speaker")]));
    let (_, chosen, speakers) = shown(&host, &plugin);
    assert!(chosen.is_empty());
    assert_eq!(speakers.len(), 4);

    let first = SlotValue::Texts(vec![speakers[0].clone()]);
    send(&mut host, &plugin, &connection, 1, first);
    let ext = host.script().ext(FIRST, &ns("speaker")).unwrap().unwrap();
    assert_eq!(ext.value.as_json(), r#"{"speaker":"narrator"}"#);
    assert!(!ext.auto);
    assert_eq!(shown(&host, &plugin).1, ["narrator"]);

    send(&mut host, &plugin, &connection, 2, SlotValue::Unset);
    assert_eq!(host.script().ext(FIRST, &ns("speaker")).unwrap(), None);
}

#[test]
fn an_unknown_speaker_is_shown_and_kept() {
    let mut f = Fixture::new();
    f.set_ext("speaker", r#"{"speaker":"guest"}"#);
    let plugin = f.load(&f.shipped("plain_speaker"), Tier::BuiltIn);
    let missing = choose(SlotValue::Texts(vec!["missing".into()]));
    let answer = plugin.update(&f.script, missing).unwrap();
    assert!(matches!(answer.recv().unwrap(), Err(Error::Refused(_))));
    let host = Host::new(f.script);
    assert_eq!(shown(&host, &plugin).0, "guest");
}
