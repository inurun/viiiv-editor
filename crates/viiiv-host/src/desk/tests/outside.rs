use viiiv_core::{Edit, ExtValue, Namespace};

use super::*;

fn file(client: &Client, name: &str) -> PathBuf {
    let dir = |session: &mut Session| session.dir().to_owned();
    client.seat.with(dir).unwrap().join(name)
}

fn read(client: &Client, name: &str) -> String {
    fs::read_to_string(file(client, name)).unwrap_or_default()
}

fn texts(client: &Client) -> Vec<String> {
    let window = client.seat.with(|session| session.window(0, 10)).unwrap();
    window.rows.iter().map(|row| row.text.to_string()).collect()
}

fn notices(client: &Client) -> Vec<String> {
    let notices = client.seat.with(|session| session.notices().to_vec());
    let notices = notices.unwrap();
    assert!(notices.is_sorted_by(|a, b| a.number < b.number));
    let notices = notices.iter();
    notices.map(|notice| notice.text.to_string()).collect()
}

fn wait_until(is_done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !is_done() {
        assert!(Instant::now() < deadline, "nothing happened");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn others_read_the_edits_and_their_changes_are_shown() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let row = client.insert("mine");
    client.insert("second");
    wait_until(|| read(&client, "script.jsonl").contains("second"));

    client.set_text(row, "mine again");
    while client.changes.try_recv().is_ok() {}
    let changed = read(&client, "script.jsonl").replace("second", "theirs");
    fs::write(file(&client, "script.jsonl"), changed).unwrap();
    client.changes.recv_timeout(WAIT).unwrap();
    assert_eq!(texts(&client), ["mine again", "theirs"]);
    assert!(notices(&client).is_empty());

    let undo = |session: &mut Session| session.undo(&author());
    client.seat.with(undo).unwrap().unwrap();
    assert_eq!(texts(&client), ["mine", "theirs"]);
    client.quit();
    let client = Client::start(dir.path());
    assert_eq!(texts(&client), ["mine", "theirs"]);
}

#[test]
fn a_conflict_and_a_damaged_file_are_told() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let row = client.insert("first");
    wait_until(|| read(&client, "script.jsonl").contains("first"));
    let changed = read(&client, "script.jsonl").replace("first", "theirs");
    // At once, so that no look comes in between.
    let edit = |session: &mut Session| {
        session.set_text(&author(), row, "mine", Ver::MAX).unwrap();
        fs::write(session.dir().join("script.jsonl"), &changed).unwrap();
    };
    client.seat.with(edit).unwrap();
    wait_until(|| notices(&client).len() == 1);
    assert_eq!(texts(&client), ["mine"]);
    let copy = notices(&client)[0].clone();
    let copy = copy.split_whitespace().last().unwrap().to_owned();
    assert_eq!(read(&client, &copy), changed);

    fs::write(file(&client, "script.jsonl"), "{\"format\":1,").unwrap();
    wait_until(|| notices(&client).len() == 2);
    assert!(read(&client, "script.jsonl").contains("mine"));
    assert_eq!(texts(&client), ["mine"]);
}

#[test]
fn changes_from_outside_do_not_wait_for_a_pause_in_the_edits() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let row = client.insert("mine");
    client.insert("second");
    wait_until(|| read(&client, "script.jsonl").contains("second"));
    let changed = read(&client, "script.jsonl").replace("second", "theirs");
    fs::write(file(&client, "script.jsonl"), changed).unwrap();
    let edits = std::cell::Cell::new(0);
    wait_until(|| {
        edits.set(edits.get() + 1);
        client.set_text(row, &edits.get().to_string());
        texts(&client)[1] == "theirs"
    });
    assert!(notices(&client).is_empty());
}

#[test]
fn files_are_written_and_taken_in_again_after_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    client.insert("first");
    // A folder where the new file would be written.
    let block = file(&client, "script.jsonl.tmp");
    fs::create_dir(&block).unwrap();
    // Longer than the quiet time before the files are written.
    std::thread::sleep(Duration::from_millis(1_200));
    assert!(!read(&client, "script.jsonl").contains("first"));
    fs::remove_dir(&block).unwrap();
    wait_until(|| read(&client, "script.jsonl").contains("first"));
    let changed = read(&client, "script.jsonl").replace("first", "theirs");
    fs::write(file(&client, "script.jsonl"), changed).unwrap();
    wait_until(|| texts(&client) == ["theirs"]);
}

/// No plugin has asked for the ext of this namespace.
#[test]
fn an_old_file_of_an_unused_plugin_does_not_replace_its_ext() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let row = client.insert("first");
    let ns: Namespace = "other-plugin".to_owned().try_into().unwrap();
    let set = |value: &str| {
        let value = ExtValue::parse(value.to_owned()).unwrap();
        let ns = ns.clone();
        let edit = Edit::Field(FieldEdit::SetExt { id: row, ns, value });
        let commit = |session: &mut Session| session.commit(&author(), vec![edit], Ver::MAX);
        client.seat.with(commit).unwrap().unwrap();
        client.seat.with(Session::flush).unwrap().unwrap();
    };
    set("1");
    let old = read(&client, "other-plugin.jsonl");
    set("2");
    client.quit();

    let client = Client::start(dir.path());
    client.seat.with(|_| ()).unwrap();
    fs::write(file(&client, "other-plugin.jsonl"), old).unwrap();
    wait_until(|| notices(&client).len() == 1);
    let ext = client.seat.with(|session| session.script().ext(row, &ns));
    let ext = ext.unwrap().unwrap().unwrap();
    assert_eq!(ext.value.as_json(), "2");
    assert!(read(&client, "other-plugin.jsonl").contains(r#""value":2"#));
}
