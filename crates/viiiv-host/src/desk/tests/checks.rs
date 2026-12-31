use std::collections::HashSet;

use viiiv_core::ExtValue;

use super::*;
use crate::account::tests::{Fixture, api_refusal};
use crate::notes::{CheckState, CheckView, Chosen, NoteFilter, NoteKind, NotesPage, NotesQuery};

pub(super) const REVIEW: View = View {
    surface: Surface::ReviewPanel,
    row: None,
};

impl Client {
    /// With one line for each of `texts`.
    pub(super) fn checking(dir: &Path, cloud: &Fixture, texts: &[&str]) -> (Self, Vec<RowId>) {
        Self::in_cloud(dir, cloud, "viiiv.cloud-check", texts)
    }

    pub(super) fn in_cloud(
        dir: &Path,
        cloud: &Fixture,
        plugin: &str,
        texts: &[&str],
    ) -> (Self, Vec<RowId>) {
        let mut client = Self::start(dir);
        client.desk.use_account(cloud.account.clone());
        client.plugin = plugin.to_owned().try_into().unwrap();
        client.install();
        client.approve();
        let texts = texts.iter().map(|text| (*text).into()).collect();
        let insert = |session: &mut Session| session.insert_all(&author(), None, Kind::Line, texts);
        client.seat.with(insert).unwrap().unwrap();
        let rows = client.seat.with(|session| session.order()).unwrap();
        (client, rows.to_vec())
    }

    pub(super) fn check(&self, action: &str) -> CheckView {
        self.press(REVIEW, action).unwrap();
        self.wait_for_check()
    }

    pub(super) fn last_check(&self) -> Option<CheckView> {
        let review = self.seat.with(|session| session.window(0, 0).review);
        review.unwrap().checks.pop()
    }

    pub(super) fn wait_for_check(&self) -> CheckView {
        loop {
            let last = self.last_check();
            if let Some(check) = last.filter(|check| check.state != CheckState::Running) {
                return check;
            }
            self.changes.recv_timeout(WAIT).unwrap();
        }
    }

    pub(super) fn counts(&self) -> (usize, usize) {
        let review = self.seat.with(|session| session.window(0, 0).review);
        let review = review.unwrap();
        (review.issues, review.suggestions)
    }

    pub(super) fn list(&self, kind: NoteKind, start: usize, count: usize) -> NotesPage {
        let filter = NoteFilter {
            kind,
            category: None,
        };
        let query = NotesQuery {
            filter,
            start,
            count,
        };
        self.seat.notes(&query).unwrap()
    }

    fn accept(&self, chosen: &Chosen) -> Reported<()> {
        let accept = |session: &mut Session| session.accept(&author(), chosen);
        self.seat.edit(&author(), accept)
    }

    pub(super) fn undo(&self) {
        let undo = |session: &mut Session| session.undo(&author());
        self.seat.with(undo).unwrap().unwrap();
    }

    fn text(&self, row: RowId) -> String {
        let row = self.seat.with(|session| session.row(row)).unwrap();
        row.unwrap().text.into()
    }
}

/// Finds `teh`, and has doubts about `???`.
pub(super) fn typos(_: &str, body: &Value) -> (u16, Value) {
    let items = body["items"].as_array().unwrap().iter();
    let items: Vec<_> = items
        .map(|item| {
            let text = item["text"].as_str().unwrap();
            let suggestions = if text.contains("teh") {
                json!([{ "original": "teh", "suggestion": "the", "reason": "order" }])
            } else {
                json!([])
            };
            let level = if text == "???" { "notice" } else { "none" };
            json!({ "id": item["id"], "status": "ok", "level": level, "suggestions": suggestions })
        })
        .collect();
    (200, json!({ "protocol_version": 1, "items": items }))
}

fn one(page: &NotesPage, at: usize) -> Chosen {
    Chosen::One {
        row: page.notes[at].row,
        id: page.notes[at].note.id,
    }
}

fn all(page: &NotesPage, kind: NoteKind) -> Chosen {
    Chosen::All {
        filter: NoteFilter {
            kind,
            category: None,
        },
        last: page.last,
    }
}

#[test]
fn a_check_changes_nothing_until_a_person_accepts_and_one_undo_takes_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    cloud.check_with(move |path, body| {
        let count = body["items"].as_array().unwrap().len();
        seen.lock().unwrap().push((path.to_owned(), count));
        typos(path, body)
    });
    let mut texts = vec!["fine"; 250];
    for at in [3, 240] {
        texts[at] = "🎤 teh end";
    }
    texts[100] = "???";
    texts[101] = " ";
    let (client, rows) = Client::checking(dir.path(), &cloud, &texts);
    let check = client.check("check-typos");
    assert_eq!(
        (check.state, check.done, check.total),
        (CheckState::Done, 250, 250)
    );
    let path = "/v1/typo/check".to_owned();
    assert_eq!(*asked.lock().unwrap(), [(path.clone(), 200), (path, 49)]);
    assert_eq!(client.counts(), (1, 2));
    assert_eq!(client.text(rows[3]), "🎤 teh end");

    let page = client.list(NoteKind::Suggestion, 0, 10);
    let places: Vec<_> = page.notes.iter().map(|listed| listed.index).collect();
    assert_eq!((places, page.total), (vec![3, 240], 2));
    assert_eq!(page.categories.len(), 1);
    assert_eq!(page.categories[0].get("en"), "Typos");
    assert_eq!(page.categories[0].get("ja"), "誤字");
    assert_eq!(client.list(NoteKind::Suggestion, 1, 10).notes[0].index, 240);
    let window = client.seat.with(|session| session.window(3, 1)).unwrap();
    assert_eq!(
        (window.rows[0].notes[0].start, window.rows[0].notes[0].end),
        (3, 6)
    );

    client.accept(&all(&page, NoteKind::Suggestion)).unwrap();
    assert_eq!(client.text(rows[3]), "🎤 the end");
    assert_eq!(client.text(rows[240]), "🎤 the end");
    assert_eq!(client.counts(), (1, 0));
    assert!(client.accept(&one(&page, 0)).is_err(), "it is done already");
    client.undo();
    assert_eq!(client.text(rows[3]), "🎤 teh end");
    assert_eq!(client.text(rows[240]), "🎤 teh end");
    assert_eq!(client.counts(), (1, 2), "they are about these texts again");

    let dismiss = |chosen| {
        client
            .seat
            .with(|session| session.dismiss(&chosen))
            .unwrap()
    };
    dismiss(one(&page, 0)).unwrap();
    assert_eq!(client.counts(), (1, 1));
    let issues = client.list(NoteKind::Issue, 0, 10);
    dismiss(all(&issues, NoteKind::Issue)).unwrap();
    assert_eq!(client.counts(), (0, 1));
    client.check("check-typos");
    assert_eq!(client.counts(), (1, 2), "a new check says it again, once");
}

#[test]
fn a_suggestion_never_overwrites_what_somebody_typed_since() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    cloud.check_with(typos);
    let (client, rows) = Client::checking(dir.path(), &cloud, &["teh a", "teh b", "teh c"]);
    client.check("check-typos");
    let page = client.list(NoteKind::Suggestion, 0, 10);
    client.set_text(rows[0], "typed");
    let delete = |session: &mut Session| session.delete(&author(), rows[1], Ver::MAX);
    client.seat.with(delete).unwrap().unwrap();
    assert_eq!(client.counts(), (0, 1));
    for at in 0..2 {
        assert!(client.accept(&one(&page, at)).is_err());
    }
    client.accept(&all(&page, NoteKind::Suggestion)).unwrap();
    assert_eq!(client.text(rows[0]), "typed");
    assert_eq!(client.text(rows[2]), "the c");
    assert!(client.accept(&all(&page, NoteKind::Suggestion)).is_err());
}

#[test]
fn a_line_that_changes_during_its_check_gets_no_suggestion_and_a_person_can_stop() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    let gate = Arc::new(Mutex::new(()));
    let (asking, asked) = mpsc::channel();
    let door = gate.clone();
    cloud.check_with(move |path, body| {
        asking.send(()).unwrap();
        drop(door.lock().unwrap());
        typos(path, body)
    });
    let (client, rows) = Client::checking(dir.path(), &cloud, &["teh a"; 250]);
    let held = gate.lock().unwrap();
    client.press(REVIEW, "check-typos").unwrap();
    asked.recv_timeout(WAIT).unwrap();
    assert_eq!(client.last_check().unwrap().state, CheckState::Running);
    client.set_text(rows[0], "teh b");
    drop(held);
    client.wait_for_check();
    assert_eq!(client.counts(), (0, 249));

    let held = gate.lock().unwrap();
    asked.try_iter().for_each(drop);
    client.press(REVIEW, "check-typos").unwrap();
    asked.recv_timeout(WAIT).unwrap();
    client.seat.stop_check(&client.plugin).unwrap();
    assert_eq!(client.last_check().unwrap().state, CheckState::Stopped);
    drop(held);
    let plugin = client.plugin.clone();
    client.seat.stop_check(&plugin).unwrap();
    client.quit();
    assert!(asked.try_recv().is_err(), "the second part is not sent");
}

#[test]
fn the_reading_of_voicevox_is_checked_for_one_line_or_all() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    cloud.check_with(|path, body| {
        assert_eq!(path, "/v1/reading/check");
        let items = body["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["reading"], "ニンキ");
        let found = json!({ "surface": "人気", "start": 0, "end": 2, "reading": "ヒトケ" });
        let item = json!({ "id": items[0]["id"], "status": "ok", "level": "misread", "suggestions": [found] });
        (200, json!({ "items": [item] }))
    });
    let (client, rows) = Client::checking(dir.path(), &cloud, &["人気のない道", "まだ"]);
    let mora = json!({ "text": "ニンキ" });
    let query = json!({ "accent_phrases": [{ "moras": [mora] }] });
    let voice = json!({ "reading": { "text": "人気のない道", "style": 3, "query": query } });
    let edit = FieldEdit::SetExt {
        id: rows[0],
        ns: "voicevox".to_owned().try_into().unwrap(),
        value: ExtValue::parse(voice.to_string()).unwrap(),
    };
    let set = |session: &mut Session| session.set_fields(&author(), vec![edit], Ver::MAX);
    client.seat.with(set).unwrap().unwrap();

    let at = |row| View {
        row: Some(row),
        ..REVIEW
    };
    let refused = client.press(at(rows[1]), "check-readings-line");
    assert!(refused.unwrap_err().get("en").contains("no reading"));
    client.press(at(rows[0]), "check-readings-line").unwrap();
    assert_eq!(client.wait_for_check().total, 1);
    assert_eq!(client.counts(), (0, 1));
    let check = client.check("check-readings");
    assert_eq!((check.skipped.len(), check.skipped[0].count), (1, 1));
    let page = client.list(NoteKind::Suggestion, 0, 1);
    assert_eq!(page.notes[0].note.category.get("en"), "Readings");
    client.accept(&one(&page, 0)).unwrap();
    assert_eq!(client.text(rows[0]), "ヒトケのない道");
}

#[test]
fn a_check_that_fails_says_why_and_the_script_can_still_be_edited() {
    let dir = tempfile::tempdir().unwrap();
    let cloud = Fixture::signed_in();
    let (client, rows) = Client::checking(dir.path(), &cloud, &["teh a"]);
    let mut words = HashSet::new();
    for (status, code, expected) in [
        (403, "subscription_required", "Pro plan"),
        (429, "rate_limit_exceeded", "reached its limit"),
        (503, "ai_not_configured", "Try again later"),
        (500, "internal", "(internal)"),
    ] {
        cloud.check_with(move |_, _| api_refusal(status, code));
        let check = client.check("check-typos");
        assert_eq!(check.state, CheckState::Failed);
        let error = check.error.unwrap();
        assert!(error.get("en").contains(expected), "{error}");
        assert!(!error.get("en").contains("secret"), "{error}");
        words.insert(error.to_string());
        client.set_text(rows[0], &format!("teh {status}"));
    }
    assert_eq!(words.len(), 4);
    cloud.account.sign_out().unwrap();
    let error = client.check("check-typos").error.unwrap();
    assert!(error.get("en").contains("Sign in"), "{error}");
    assert_eq!(client.counts(), (0, 0));
}
