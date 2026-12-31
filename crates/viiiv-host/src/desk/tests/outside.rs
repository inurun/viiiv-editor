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
