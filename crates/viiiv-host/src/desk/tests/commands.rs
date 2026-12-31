use super::checks::typos;
use super::*;
use crate::account::tests::Fixture;
use crate::command::{Command, Failure, Work, run};
use crate::notes::NoteKind;

impl Client {
    fn work(&self, work: Work) -> Result<Value, Failure> {
        let command = Command::In {
            project: "default".to_owned(),
            script: "default".to_owned(),
            base: None,
            work,
        };
        // It goes to the app like this.
        let sent = serde_json::to_string(&command).unwrap();
        run(&self.desk, &author(), serde_json::from_str(&sent).unwrap())
    }
}

#[test]
fn a_command_waits_for_the_voices_that_it_makes() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let (client, row) = Client::ready(dir.path(), &engine);
    client.press(row, "speakers").unwrap();
    client.settle(row);
    let style = Work::SetSlot {
        plugin: client.plugin.clone(),
        surface: Surface::Inspector,
        rows: vec![row],
        slot: "style".to_owned(),
        value: json!("3"),
    };
    client.work(style).unwrap();
    assert_eq!(
        client.work(Work::Voices { makes: false }).unwrap()["missing"],
        1
    );
    let made = client.work(Work::Voices { makes: true }).unwrap();
    assert_eq!(
        (&made["missing"], &made["making"]),
        (&json!(0), &Value::Null)
    );
    assert!(!client.sound(row).is_empty());

    let unknown = Work::SetSlot {
        plugin: client.plugin.clone(),
        surface: Surface::Inspector,
        rows: vec![row],
        slot: "style".to_owned(),
        value: json!("99"),
    };
    let failed = client.work(unknown);
    let failed = failed.and_then(|_| client.work(Work::Voices { makes: true }));
    assert!(failed.is_err(), "the engine does not know it");
}

#[test]
fn a_command_checks_and_accepts() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    cloud.check_with(typos);
    let (client, _) = Client::checking(dir.path(), &cloud, &["teh a", "???", "teh b"]);
    let check = |action: Option<&str>, accepts| Work::Check {
        plugin: None,
        action: action.map(str::to_owned),
        accepts,
    };
    let several = client.work(check(None, false)).unwrap_err();
    assert!(several.reason.to_string().contains("check-typos"));

    let found = client.work(check(Some("check-typos"), false)).unwrap();
    assert_eq!(found["check"]["state"], "done");
    let count = |list: &Value| list.as_array().unwrap().len();
    assert_eq!(
        (count(&found["issues"]), count(&found["suggestions"])),
        (1, 2)
    );
    let first = &found["suggestions"][0];
    let accept = Work::Accept {
        row: RowId(first["row"].as_u64().unwrap()),
        note: first["note"]["id"].as_u64().unwrap(),
    };
    client.work(accept).unwrap();
    let texts = || {
        let window = client.seat.with(|session| session.window(0, 9)).unwrap();
        let rows = window.rows.iter().map(|row| row.text.to_string());
        rows.collect::<Vec<_>>()
    };
    assert_eq!(texts(), ["the a", "???", "teh b"]);
    let kind = NoteKind::Issue;
    let issues = client.work(Work::Notes { kind }).unwrap();
    let dismiss = Work::Dismiss {
        row: RowId(2),
        note: issues["notes"][0]["note"]["id"].as_u64().unwrap(),
    };
    client.work(dismiss).unwrap();
    assert_eq!(client.counts(), (0, 1));
    client.work(check(Some("check-typos"), true)).unwrap();
    assert_eq!(texts(), ["the a", "???", "the b"]);
}
