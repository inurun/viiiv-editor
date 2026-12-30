use super::checks::REVIEW;
use super::*;
use crate::account::tests::{Fixture, api_refusal};
use crate::notes::{CheckState, NoteKind};

const PLUGIN: &str = "viiiv.cloud-prosody";
const MAX_ITEMS: usize = 32;

/// Reads every line as two moras, and cannot read `???`.
fn prosody(path: &str, body: &Value) -> (u16, Value) {
    assert_eq!(path, "/v1/prosody/extract");
    let items = body["items"].as_array().unwrap().iter().map(|item| {
        if item["text"] == "???" {
            let error = json!({ "code": "reading_failed" });
            return json!({ "id": item["id"], "status": "error", "error": error });
        }
        let measured = [
            json!({ "text": "ア", "start": 0.0, "end": 0.25, "log_f0": 5.0 }),
            json!({ "text": "ス", "start": 0.25, "end": 0.4, "log_f0": 5.2 }),
        ];
        let moras = json!([{ "text": "ア", "vowel": "a" }, { "text": "ス", "vowel": "u" }]);
        json!({
            "id": item["id"],
            "status": "ok",
            "prosody": { "moras": measured, "pauses": [] },
            "accent_phrases": [{ "moras": moras, "accent": 1 }],
            "locked_phrase_indices": [],
        })
    });
    let items: Vec<_> = items.collect();
    (200, json!({ "protocol_version": 1, "items": items }))
}

fn is_kept(client: &Client, row: RowId) -> bool {
    client.texts(row.into()).contains("up to date")
}

#[test]
fn all_lines_are_extracted_in_small_parts_and_only_once() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    cloud.check_with(move |path, body| {
        seen.lock()
            .unwrap()
            .push(body["items"].as_array().unwrap().len());
        prosody(path, body)
    });
    let mut texts = vec!["明日"; 80];
    texts[40] = "???";
    let (client, rows) = Client::in_cloud(dir.path(), &cloud, PLUGIN, &texts);
    let check = client.check("extract-all");
    assert_eq!(
        (check.state, check.done, check.total),
        (CheckState::Done, 80, 80)
    );
    assert_eq!(*asked.lock().unwrap(), [MAX_ITEMS, MAX_ITEMS, 16]);
    assert!(is_kept(&client, rows[0]) && is_kept(&client, rows[79]));
    assert!(!is_kept(&client, rows[40]));
    let failed = client.list(NoteKind::Issue, 0, 10);
    assert_eq!((failed.total, failed.notes[0].index), (1, 40));
    assert_eq!(failed.notes[0].note.category.get("en"), "Prosody");

    asked.lock().unwrap().clear();
    client.set_text(rows[3], "今日");
    let check = client.check("extract-all");
    assert_eq!(asked.lock().unwrap().iter().sum::<usize>(), 1);
    let left_out: Vec<_> = check.skipped.iter().map(|it| it.count).collect();
    assert_eq!(left_out, [78, 1], "the one that cannot be read is not sent");
    assert!(is_kept(&client, rows[3]));

    client.undo();
    assert!(
        client
            .texts(rows[3].into())
            .contains("The text has changed")
    );
    assert!(is_kept(&client, rows[4]), "one undo is one part");
}

#[test]
fn a_limit_in_the_middle_keeps_what_is_done_and_the_rest_can_follow() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    let calls = Arc::new(Mutex::new(0));
    let count = calls.clone();
    cloud.check_with(move |path, body| {
        let mut count = count.lock().unwrap();
        *count += 1;
        if *count == 2 {
            return api_refusal(429, "rate_limit_exceeded");
        }
        prosody(path, body)
    });
    let (client, rows) = Client::in_cloud(dir.path(), &cloud, PLUGIN, &["明日"; 70]);
    let check = client.check("extract-all");
    assert_eq!(check.state, CheckState::Failed);
    assert!(check.error.unwrap().get("en").contains("reached its limit"));
    assert!(is_kept(&client, rows[MAX_ITEMS - 1]));
    assert!(!is_kept(&client, rows[MAX_ITEMS]));

    let check = client.check("extract-all");
    assert_eq!(check.state, CheckState::Done);
    assert_eq!(check.skipped[0].count, MAX_ITEMS);
    assert!(rows.iter().all(|row| is_kept(&client, *row)));
}

#[test]
fn a_line_that_changes_meanwhile_gets_nothing_and_a_person_can_stop() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    let gate = Arc::new(Mutex::new(()));
    let (asking, asked) = mpsc::channel();
    let door = gate.clone();
    cloud.check_with(move |path, body| {
        asking.send(()).unwrap_or_default();
        drop(door.lock().unwrap());
        prosody(path, body)
    });
    let (client, rows) = Client::in_cloud(dir.path(), &cloud, PLUGIN, &["明日"; 40]);
    let held = gate.lock().unwrap();
    client.press(REVIEW, "extract-all").unwrap();
    asked.recv_timeout(WAIT).unwrap();
    client.set_text(rows[0], "今日");
    drop(held);
    client.wait_for_check();
    assert!(client.texts(rows[0].into()).contains("No prosody yet"));
    assert!(is_kept(&client, rows[1]));

    asked.try_iter().for_each(drop);
    let held = gate.lock().unwrap();
    client.press(REVIEW, "extract-all").unwrap();
    asked.recv_timeout(WAIT).unwrap();
    client.seat.stop_check(&client.plugin).unwrap();
    drop(held);
    let row = rows[0];
    assert_eq!(client.last_check().unwrap().state, CheckState::Stopped);
    assert!(client.texts(row.into()).contains("No prosody yet"));
}

#[test]
fn one_line_says_why_it_failed_and_the_script_stays() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    let (client, rows) = Client::in_cloud(dir.path(), &cloud, PLUGIN, &["明日"]);
    let row = rows[0];
    let extract = || {
        client.press(row, "extract").unwrap();
        client.settle(row);
        client.panel(row)["error"]["en"].clone()
    };
    for (status, code, expected) in [
        (403, "subscription_required", "Pro plan"),
        (429, "rate_limit_exceeded", "reached its limit"),
        (503, "upstream_unavailable", "busy"),
    ] {
        cloud.check_with(move |_, _| api_refusal(status, code));
        let error = extract();
        assert!(error.as_str().unwrap().contains(expected), "{error}");
        assert!(!error.as_str().unwrap().contains("secret"), "{error}");
    }
    cloud.check_with(prosody);
    assert_eq!(extract(), Value::Null);
    assert!(is_kept(&client, row));
    cloud.account.sign_out().unwrap();
    let error = extract();
    assert!(error.as_str().unwrap().contains("Sign in"), "{error}");
    assert!(is_kept(&client, row), "the earlier one stays");
}

#[test]
fn a_voice_follows_the_prosody_of_its_line() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start();
    let cloud = Fixture::signed_in();
    cloud.check_with(prosody);
    let (voicevox, row) = Client::ready(dir.path(), &engine);
    voicevox.desk.use_account(cloud.account.clone());
    voicevox.press(row, "speakers").unwrap();
    voicevox.settle(row);
    voicevox.choose_style(row, "3");
    voicevox.settle(row);
    let update = || {
        voicevox.update_voices();
        voicevox.wait_for_voices();
        assert_eq!(voicevox.voices()["missing"], 0);
        let sound = voicevox.sound(row);
        let query: Value = serde_json::from_slice(&sound[WAV_HEAD_BYTES..]).unwrap();
        query["accent_phrases"][0]["moras"].clone()
    };
    let own = update();
    assert_eq!(engine.count("/mora_data"), 0);

    let cloud_prosody = voicevox.using(PLUGIN);
    cloud_prosody.install();
    cloud_prosody.approve();
    cloud_prosody.press(row, "extract").unwrap();
    cloud_prosody.settle(row);
    assert_eq!(voicevox.voices()["missing"], 1);
    let guided = update();
    assert_eq!(guided[0]["vowel_length"], 0.25);
    assert_eq!([&guided[0]["pitch"], &guided[1]["pitch"]], [5.4, 5.6]);
    assert!(
        voicevox
            .texts(row.into())
            .contains("Speaks with the prosody")
    );

    let made = engine.count("/synthesis");
    let switch = |is_on| cloud_prosody.set(row, "use", SlotValue::Boolean(is_on));
    switch(false).unwrap();
    assert_eq!(update(), own);
    switch(true).unwrap();
    assert_eq!(update(), guided);
    assert_eq!(engine.count("/synthesis"), made, "both sounds are there");

    cloud_prosody.set_enabled(false);
    assert_eq!(update(), guided);
    let settings = View {
        surface: Surface::SettingsPage,
        row: None,
    };
    let switch = |is_on| voicevox.set(settings, "use-prosody", SlotValue::Boolean(is_on));
    switch(false).unwrap();
    assert_eq!(update(), own, "without the plugin that made it");
    switch(true).unwrap();
    assert_eq!(update(), guided);

    voicevox.set_text(row, "今日");
    assert_eq!(update(), own, "the prosody is about another text");
}
