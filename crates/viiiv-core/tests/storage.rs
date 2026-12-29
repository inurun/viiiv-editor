mod common;

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;

use common::*;
use viiiv_core::{
    ClientId, Durability, Edit, Error, Ext, ExtValue, FieldEdit, Kind, Namespace, RowId, Script,
    Time,
};

const FIRST: RowId = RowId(1);
const SECOND: RowId = RowId(2);
const THIRD: RowId = RowId(3);

struct Fixture {
    dir: TempDir,
    script: Option<Script>,
}

impl Fixture {
    fn new() -> Self {
        let dir = TempDir::new();
        let mut script = Script::create(dir.path(), Durability::ProcessCrash).unwrap();
        let row = new_row("1", vec![(ns("a"), heavy(2)), (ns("b"), heavy(2))]);
        script
            .edit(
                &client("me"),
                vec![Edit::Insert {
                    after: None,
                    rows: vec![row],
                }],
            )
            .unwrap();
        script.flush().unwrap();
        let mut fixture = Self {
            dir,
            script: Some(script),
        };
        fixture.crash();
        fixture
    }

    fn with_garbage() -> Self {
        let mut fixture = Self::new();
        fixture.ext("other", FIRST, "a", heavy(3));
        fixture.script().flush().unwrap();
        fixture.crash();
        fixture
    }

    fn script(&mut self) -> &mut Script {
        self.script.as_mut().unwrap()
    }

    fn crash(&mut self) {
        self.script = None;
        let mut script = Script::open(self.dir.path(), Durability::ProcessCrash).unwrap();
        script.load(&ns("a")).unwrap();
        self.script = Some(script);
    }

    fn edit(&mut self, author: &str, edit: Edit) {
        self.script().edit(&client(author), vec![edit]).unwrap();
        self.check();
    }

    fn text(&mut self, author: &str, text: &str) {
        self.edit(author, Edit::Field(set_text(FIRST, text)));
    }

    fn ext(&mut self, author: &str, id: RowId, name: &str, value: ExtValue) {
        self.edit(author, Edit::Field(set_ext(id, name, value)));
    }

    fn undo(&mut self) -> bool {
        let is_undone = self.script().undo(&client("me")).unwrap().is_some();
        self.check();
        is_undone
    }

    fn redo(&mut self) -> bool {
        let is_redone = self.script().redo(&client("me")).unwrap().is_some();
        self.check();
        is_redone
    }

    fn step(&mut self) -> bool {
        let is_running = self.script().step().unwrap();
        self.check();
        is_running
    }

    fn compact(&mut self, name: &str) {
        assert!(self.script().begin_compaction(&ns(name)).unwrap());
        while self.step() {}
    }

    fn check(&mut self) {
        let copy = TempDir::copy_of(self.dir.path());
        let recovered = Script::open(copy.path(), Durability::ProcessCrash).unwrap();
        let script = self.script();
        assert_eq!(content(&recovered), content(script));
        assert_eq!(recovered.ver(), script.ver());
    }

    fn row_text(&mut self) -> String {
        self.script().rows().get(FIRST).unwrap().text.to_string()
    }

    fn ids_with(&mut self, name: &str) -> Vec<RowId> {
        self.script()
            .all_ext(&ns(name))
            .unwrap()
            .into_keys()
            .collect()
    }

    fn files(&self) -> Vec<String> {
        let entries = fs::read_dir(self.dir.path()).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir.path().join(name)).unwrap()
    }
}

#[derive(Debug, PartialEq)]
struct Content {
    rows: Vec<(RowId, String, Time)>,
    ext: BTreeMap<(Namespace, RowId), Ext>,
}

fn content(script: &Script) -> Content {
    let rows = script
        .rows()
        .iter()
        .map(|row| (row.id, row.text.to_string(), row.time))
        .collect();
    let cells = |ns: &Namespace| {
        let ns = ns.clone();
        script
            .all_ext(&ns)
            .unwrap()
            .into_iter()
            .map(move |(id, ext)| ((ns.clone(), id), ext))
    };
    Content {
        rows,
        ext: script.namespaces().flat_map(cells).collect(),
    }
}

#[test]
fn write_back_covers_unloaded_namespace() {
    let mut f = Fixture::new();
    f.edit("me", Edit::Duplicate { id: FIRST });
    assert!(!f.script().is_loaded(&ns("b")));
    f.script().flush().unwrap();
    assert_eq!(f.read("journal.jsonl").lines().count(), 1);
    f.crash();
    f.script().load(&ns("b")).unwrap();
    assert_eq!(f.ids_with("b"), [FIRST, SECOND]);
}

#[test]
fn duplicate_of_unwritten_duplicate_keeps_unloaded_ext() {
    let mut f = Fixture::new();
    f.edit("me", Edit::Duplicate { id: FIRST });
    f.edit("me", Edit::Duplicate { id: SECOND });
    f.script().load(&ns("b")).unwrap();
    assert_eq!(f.ids_with("b"), [FIRST, SECOND, THIRD]);
}

#[test]
fn undo_delete_restores_ext_of_later_loaded_namespace() {
    let mut f = Fixture::new();
    f.edit("me", Edit::Delete { id: FIRST });
    f.script().load(&ns("b")).unwrap();
    assert_eq!(f.ids_with("b"), []);
    assert!(f.undo());
    assert_eq!(f.ids_with("b"), [FIRST]);
}

#[test]
fn edit_during_write_back_survives_crash() {
    let mut f = Fixture::new();
    f.text("me", "3");
    assert!(f.script().begin_write_back());
    f.text("me", "4");
    while f.step() {
        f.crash();
        assert_eq!(f.row_text(), "4");
        f.script().begin_write_back();
    }
    assert_eq!(f.row_text(), "4");
}

#[test]
fn edit_between_pack_and_file_is_not_lost() {
    let mut f = Fixture::new();
    f.ext("me", FIRST, "a", heavy(3));
    f.script().begin_write_back();
    f.step();
    f.ext("me", FIRST, "a", heavy(4));
    while f.step() {}
    assert_eq!(
        f.script().ext(FIRST, &ns("a")).unwrap().unwrap().value,
        heavy(4)
    );
    f.script().flush().unwrap();
    f.crash();
    assert_eq!(
        f.script().ext(FIRST, &ns("a")).unwrap().unwrap().value,
        heavy(4)
    );
}

#[test]
fn only_changed_files_are_written_back() {
    let mut f = Fixture::new();
    let before = (f.read("script.jsonl"), f.read("b.jsonl"));
    f.ext("me", FIRST, "a", light(3));
    f.script().flush().unwrap();
    assert_eq!((f.read("script.jsonl"), f.read("b.jsonl")), before);
    assert!(f.read("a.jsonl").contains(r#"{"id":1,"value":3}"#));
}

#[test]
fn crash_between_pack_and_file_swap_keeps_old_generation() {
    let mut f = Fixture::with_garbage();
    assert!(f.script().begin_compaction(&ns("a")).unwrap());
    assert!(f.step());
    assert!(f.files().contains(&"a.pack.1".to_owned()));
    f.crash();
    f.check();
    assert!(!f.files().contains(&"a.pack.1".to_owned()));
}

#[test]
fn compaction_waits_for_write_back() {
    let mut f = Fixture::new();
    f.ext("other", FIRST, "a", heavy(3));
    f.script().begin_write_back();
    f.step();
    assert!(!f.script().begin_compaction(&ns("a")).unwrap());
}

#[test]
fn unwritten_duplicate_survives_compaction() {
    let mut f = Fixture::with_garbage();
    f.edit("me", Edit::Duplicate { id: FIRST });
    f.compact("a");
    f.crash();
    assert_eq!(f.ids_with("a"), [FIRST, SECOND]);
}

#[test]
fn compaction_keeps_undone_value() {
    let mut f = Fixture::with_garbage();
    f.ext("me", FIRST, "a", heavy(3));
    f.script().flush().unwrap();
    f.ext("other", FIRST, "a", heavy(4));
    f.script().flush().unwrap();
    f.edit("me", Edit::Delete { id: FIRST });
    f.compact("a");
    assert!(f.undo());
    assert_eq!(
        f.script().ext(FIRST, &ns("a")).unwrap().unwrap().value,
        heavy(4)
    );
}

#[test]
fn undo_returns_to_a_packed_value_after_compaction() {
    let mut f = Fixture::with_garbage();
    f.ext("me", FIRST, "a", heavy(4));
    f.script().flush().unwrap();
    f.compact("a");
    assert!(f.undo());
    assert_eq!(
        f.script().ext(FIRST, &ns("a")).unwrap().unwrap().value,
        heavy(3)
    );
}

#[test]
fn compaction_keeps_a_packed_value_reachable_only_from_the_journal() {
    let mut f = Fixture::with_garbage();
    f.ext("me", FIRST, "a", heavy(4));
    f.script().flush().unwrap();
    assert!(f.undo());
    f.text("me", "clears redo");
    f.compact("a");
    assert_eq!(
        f.script().ext(FIRST, &ns("a")).unwrap().unwrap().value,
        heavy(3)
    );
}

#[test]
fn redo_after_compaction() {
    let mut f = Fixture::with_garbage();
    f.edit("me", Edit::Duplicate { id: FIRST });
    f.undo();
    f.ext("other", FIRST, "a", heavy(4));
    f.script().flush().unwrap();
    f.compact("a");
    assert!(f.redo());
    assert_eq!(
        f.script().ext(SECOND, &ns("a")).unwrap().unwrap().value,
        heavy(3)
    );
}

#[test]
fn redo_of_duplicate_undone_during_compaction() {
    let mut f = Fixture::with_garbage();
    assert!(f.script().begin_compaction(&ns("a")).unwrap());
    f.edit("me", Edit::Duplicate { id: FIRST });
    f.step();
    f.undo();
    while f.step() {}
    assert!(f.redo());
    assert_eq!(f.ids_with("a"), [FIRST, SECOND]);
}

#[test]
fn compaction_collects_only_rows_that_undo_cannot_reach() {
    let mut f = Fixture::new();
    f.edit("me", Edit::Delete { id: FIRST });
    f.script().compact().unwrap();
    assert!(f.read("a.jsonl").contains(r#""id":1"#));
    f.crash();
    f.script().compact().unwrap();
    assert!(!f.read("a.jsonl").contains(r#""id":1"#));
    assert!(!f.files().iter().any(|name| name.contains(".pack.")));
}

#[test]
fn consecutive_undo_and_redo() {
    let mut f = Fixture::new();
    f.text("me", "3");
    f.text("me", "4");
    assert!(f.undo() && f.undo());
    assert_eq!(f.row_text(), "1");
    assert!(f.redo() && f.redo());
    assert_eq!(f.row_text(), "4");
    assert!(!f.redo());
}

#[test]
fn undo_keeps_foreign_change() {
    let mut f = Fixture::new();
    f.text("me", "3");
    f.text("other", "4");
    assert!(!f.undo());
    assert_eq!(f.row_text(), "4");
}

#[test]
fn undo_of_insert_keeps_foreign_change_to_the_row() {
    let mut f = Fixture::new();
    f.edit("me", insert(None, "new"));
    f.ext("other", SECOND, "a", light(3));
    assert!(!f.undo());
    assert!(f.script().rows().contains(SECOND));
}

#[test]
fn row_id_is_not_reused_after_crash() {
    let mut f = Fixture::new();
    f.edit("me", insert(Some(FIRST), "2"));
    f.edit("me", Edit::Delete { id: SECOND });
    f.crash();
    f.edit("me", Edit::Delete { id: FIRST });
    f.script().flush().unwrap();
    f.crash();
    f.edit("me", insert(None, "3"));
    assert!(f.script().rows().iter().map(|row| row.id).eq([THIRD]));
}

#[test]
fn batch_is_applied_entirely_or_not_at_all() {
    let mut f = Fixture::new();
    let before = content(f.script());
    let edits = vec![
        insert(Some(FIRST), "2"),
        Edit::Field(set_ext(FIRST, "a", light(3))),
        Edit::Delete { id: FIRST },
        Edit::Field(set_text(FIRST, "gone")),
    ];
    let error = f.script().edit(&client("me"), edits.clone()).unwrap_err();
    assert!(matches!(error, Error::MissingRow(FIRST)));
    assert_eq!(content(f.script()), before);
    f.check();
    f.script().edit(&client("me"), edits[..3].to_vec()).unwrap();
    assert!(f.undo());
    assert_eq!(content(f.script()), before);
}

#[test]
fn torn_journal_tail_is_dropped() {
    let mut f = Fixture::new();
    f.text("me", "3");
    let path = f.dir.path().join("journal.jsonl");
    OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(br#"{"commit":{"ver":3,"ops":[{"dele"#)
        .unwrap();
    f.crash();
    assert_eq!(f.row_text(), "3");
    f.text("me", "4");
    f.crash();
    assert_eq!(f.row_text(), "4");
}

#[test]
fn partial_files_of_a_crashed_write_are_ignored() {
    let mut f = Fixture::new();
    fs::write(f.dir.path().join("script.jsonl.tmp"), "{").unwrap();
    OpenOptions::new()
        .append(true)
        .open(f.dir.path().join("a.pack.0"))
        .unwrap()
        .write_all(b"\"torn")
        .unwrap();
    f.crash();
    f.ext("me", FIRST, "a", heavy(3));
    f.script().flush().unwrap();
    f.check();
    assert_eq!(
        f.script().ext(FIRST, &ns("a")).unwrap().unwrap().value,
        heavy(3)
    );
    assert!(!f.files().contains(&"script.jsonl.tmp".to_owned()));
}

#[test]
fn damaged_file_is_reported_instead_of_dropped() {
    let mut f = Fixture::new();
    f.script = None;
    let path = f.dir.path().join("script.jsonl");
    let damaged = f.read("script.jsonl") + "{\"id\":\n";
    fs::write(&path, damaged).unwrap();
    let error = Script::open(f.dir.path(), Durability::ProcessCrash)
        .err()
        .unwrap();
    assert!(matches!(error, Error::Corrupt { .. }));
}

#[test]
fn script_has_a_single_writer() {
    let f = Fixture::new();
    let error = Script::open(f.dir.path(), Durability::ProcessCrash)
        .err()
        .unwrap();
    assert!(matches!(error, Error::InUse(_)));
}

#[test]
fn lock_held_for_a_moment_does_not_fail_the_open() {
    let mut f = Fixture::new();
    let held = f.script.take();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            drop(held);
        });
        f.script = Some(Script::open(f.dir.path(), Durability::ProcessCrash).unwrap());
    });
}

#[test]
fn namespace_cannot_escape_or_shadow_script_files() {
    let long = "a".repeat(101);
    let names = [
        "", "script", "journal", "../a", "a/b", "A", "a.pack", "con", "nul", "com1", "lpt9", &long,
    ];
    for name in names {
        assert!(Namespace::try_from(name.to_owned()).is_err(), "{name}");
    }
}

#[test]
fn longest_namespace_can_be_written_back_and_compacted() {
    let mut f = Fixture::new();
    let name = "a".repeat(100);
    f.ext("me", FIRST, &name, heavy(3));
    f.script().flush().unwrap();
    f.crash();
    f.ext("me", FIRST, &name, heavy(4));
    f.script().flush().unwrap();
    f.crash();
    f.script().compact().unwrap();
    f.check();
    assert!(f.files().contains(&format!("{name}.pack.1")));
}

#[test]
fn failed_compaction_does_not_block_write_back() {
    let mut f = Fixture::with_garbage();
    let path = f.dir.path().join("a.pack.0");
    let pack = OpenOptions::new().write(true).open(&path).unwrap();
    assert!(f.script().begin_compaction(&ns("a")).unwrap());
    pack.set_len(10).unwrap();
    assert!(matches!(f.script().step(), Err(Error::Corrupt { .. })));
    f.script()
        .edit(&client("me"), vec![Edit::Field(set_text(FIRST, "3"))])
        .unwrap();
    f.script().flush().unwrap();
    assert_eq!(f.read("journal.jsonl").lines().count(), 1);
}

#[test]
fn write_back_finishes_while_rows_keep_changing() {
    let mut f = Fixture::new();
    f.text("me", "3");
    f.script().begin_write_back();
    f.text("me", "4");
    let mut steps = 1;
    while f.step() {
        f.text("me", &steps.to_string());
        steps += 1;
        assert!(steps < 10);
    }
}

#[test]
fn pack_survives_while_its_index_file_is_missing() {
    let mut f = Fixture::new();
    let path = f.dir.path().join("a.jsonl");
    let index = f.read("a.jsonl");
    fs::remove_file(&path).unwrap();
    f.crash();
    f.script = None;
    fs::write(&path, index).unwrap();
    f.crash();
    let ext = f.script().ext(FIRST, &ns("a")).unwrap();
    assert_eq!(ext.unwrap().value, heavy(2));
}

#[test]
fn unloaded_namespace_finds_every_row() {
    let dir = TempDir::new();
    let mut script = Script::create(dir.path(), Durability::ProcessCrash).unwrap();
    let value = |id: u64| {
        let len = if id.is_multiple_of(7) { 900 } else { 10 };
        ExtValue::parse(format!("\"{id}{}\"", "x".repeat(len))).unwrap()
    };
    let ext = |id: u64| {
        let has_ext = !id.is_multiple_of(3);
        has_ext.then(|| (ns("a"), value(id))).into_iter().collect()
    };
    let rows = (1..=2000).map(|id| new_row("", ext(id))).collect();
    let insert = Edit::Insert { after: None, rows };
    script.edit(&client("me"), vec![insert]).unwrap();
    script.flush().unwrap();
    script.unload(&ns("a"));
    for id in 1..=2000 {
        let found = script.ext(RowId(id), &ns("a")).unwrap();
        let expected = (!id.is_multiple_of(3)).then(|| value(id));
        assert_eq!(found.map(|ext| ext.value), expected, "{id}");
    }
}

#[test]
fn script_can_be_created_in_a_new_folder() {
    let parent = TempDir::new();
    let dir = parent.path().join("scripts/first");
    drop(Script::create(&dir, Durability::PowerLoss).unwrap());
    Script::open(&dir, Durability::PowerLoss).unwrap();
}

#[test]
fn ext_with_line_breaks_stays_on_one_line() {
    let mut f = Fixture::new();
    f.ext(
        "me",
        FIRST,
        "a",
        ExtValue::parse("{\n  \"k\": \"a\\nb\"\r\n}".to_owned()).unwrap(),
    );
    f.script().flush().unwrap();
    f.check();
    assert_eq!(f.read("a.jsonl").lines().count(), 2);
}

#[test]
fn journal_grows_with_the_edit_and_not_with_the_script() {
    let growth = |rows: usize| {
        let dir = TempDir::new();
        let mut script = Script::create(dir.path(), Durability::ProcessCrash).unwrap();
        let rows = (0..rows).map(|_| new_row("line", Vec::new())).collect();
        script
            .edit(&client("me"), vec![Edit::Insert { after: None, rows }])
            .unwrap();
        script.flush().unwrap();
        let len = || {
            fs::metadata(dir.path().join("journal.jsonl"))
                .unwrap()
                .len()
        };
        let before = len();
        script
            .edit(&client("me"), vec![Edit::Field(set_text(FIRST, "changed"))])
            .unwrap();
        len() - before
    };
    assert_eq!(growth(10), growth(3000));
}

fn order(script: &Script) -> Vec<u64> {
    script.rows().iter().map(|row| row.id.0).collect()
}

fn move_to(ids: &[u64], after: Option<u64>) -> Vec<Edit> {
    vec![Edit::Move {
        ids: ids.iter().copied().map(RowId).collect(),
        after: after.map(RowId),
    }]
}

fn script_of(dir: &TempDir, rows: usize) -> Script {
    let mut script = Script::create(dir.path(), Durability::ProcessCrash).unwrap();
    let rows = (0..rows).map(|_| new_row("line", Vec::new())).collect();
    let insert = Edit::Insert { after: None, rows };
    script.edit(&client("me"), vec![insert]).unwrap();
    script
}

#[test]
fn moved_rows_keep_their_order_and_survive_undo_redo_and_a_restart() {
    let dir = TempDir::new();
    let mut script = script_of(&dir, 5);
    let me = client("me");
    script.edit(&me, move_to(&[4], None)).unwrap();
    assert_eq!(order(&script), [4, 1, 2, 3, 5]);
    script.edit(&me, move_to(&[4, 2], Some(5))).unwrap();
    assert_eq!(order(&script), [1, 3, 5, 4, 2]);
    script.undo(&me).unwrap().unwrap();
    assert_eq!(order(&script), [4, 1, 2, 3, 5]);
    script.undo(&me).unwrap().unwrap();
    assert_eq!(order(&script), [1, 2, 3, 4, 5]);
    script.redo(&me).unwrap().unwrap();
    script.redo(&me).unwrap().unwrap();
    assert_eq!(order(&script), [1, 3, 5, 4, 2]);
    drop(script);
    let mut script = Script::open(dir.path(), Durability::ProcessCrash).unwrap();
    assert_eq!(order(&script), [1, 3, 5, 4, 2]);
    script.flush().unwrap();
    drop(script);
    let script = Script::open(dir.path(), Durability::ProcessCrash).unwrap();
    assert_eq!(order(&script), [1, 3, 5, 4, 2]);
}

#[test]
fn move_that_changes_nothing_or_names_a_missing_row_is_refused() {
    let dir = TempDir::new();
    let mut script = script_of(&dir, 3);
    let me = client("me");
    for (ids, after) in [(&[1][..], None), (&[2, 3], Some(1)), (&[2], Some(2))] {
        let error = script.edit(&me, move_to(ids, after)).unwrap_err();
        assert!(matches!(error, Error::NothingToCommit));
    }
    for (ids, after) in [(&[3, 9][..], None), (&[1], Some(9)), (&[0], None)] {
        let error = script.edit(&me, move_to(ids, after)).unwrap_err();
        assert!(matches!(error, Error::MissingRow(_)));
    }
    assert_eq!(order(&script), [1, 2, 3]);
}

#[test]
fn undo_of_a_move_keeps_the_row_where_another_author_moved_it() {
    let dir = TempDir::new();
    let mut script = script_of(&dir, 3);
    let (me, other) = (client("me"), client("other"));
    script.edit(&me, move_to(&[2], Some(3))).unwrap();
    script.edit(&other, move_to(&[2], None)).unwrap();
    assert!(script.undo(&me).unwrap().is_none());
    assert_eq!(order(&script), [2, 1, 3]);
}

#[test]
fn row_stays_in_place_when_its_former_neighbour_is_gone_and_history_goes_on() {
    let dir = TempDir::new();
    let mut script = script_of(&dir, 1);
    let (me, other) = (client("me"), client("other"));
    script
        .edit(&me, vec![insert(Some(RowId(1)), "new")])
        .unwrap();
    script.edit(&me, move_to(&[2], None)).unwrap();
    script
        .edit(&other, vec![Edit::Delete { id: RowId(1) }])
        .unwrap();
    script.undo(&me).unwrap().unwrap();
    assert_eq!(order(&script), [2]);
    script.undo(&me).unwrap().unwrap();
    assert!(script.rows().is_empty());
    script.redo(&me).unwrap().unwrap();
    script.redo(&me).unwrap().unwrap();
    assert_eq!(order(&script), [2]);
}

#[test]
fn undo_and_redo_are_offered_only_to_the_author_who_can_use_them() {
    let dir = TempDir::new();
    let mut script = script_of(&dir, 2);
    let (me, other) = (client("me"), client("other"));
    let offered = |script: &Script| (script.can_undo(&me), script.can_redo(&me));
    assert_eq!(offered(&script), (true, false));
    assert!(!script.can_undo(&other) && !script.can_redo(&other));
    script.undo(&me).unwrap().unwrap();
    assert_eq!(offered(&script), (false, true));
    script.redo(&me).unwrap().unwrap();
    assert_eq!(offered(&script), (true, false));
    script.undo(&me).unwrap().unwrap();
    script.edit(&me, vec![insert(None, "new")]).unwrap();
    assert_eq!(offered(&script), (true, false));
}

#[test]
fn moving_rows_in_50_000_writes_only_the_moved_rows() {
    let grown_by = |rows: usize, moved: &[Edit]| {
        let dir = TempDir::new();
        let mut script = script_of(&dir, rows);
        script.flush().unwrap();
        let journal = dir.path().join("journal.jsonl");
        let before = fs::metadata(&journal).unwrap().len();
        let me = client("me");
        let commit = script.edit(&me, moved.to_vec()).unwrap();
        let grown = fs::metadata(&journal).unwrap().len() - before;
        let fastest = (0..5)
            .map(|_| {
                let start = std::time::Instant::now();
                script.undo(&me).unwrap().unwrap();
                script.redo(&me).unwrap().unwrap();
                start.elapsed()
            })
            .min()
            .unwrap();
        assert!(
            fastest < std::time::Duration::from_millis(50),
            "took {fastest:?} in {rows} rows"
        );
        (commit.ops.len(), grown)
    };
    let one = move_to(&[2], Some(999));
    let range = move_to(&(101..=200).collect::<Vec<_>>(), None);
    for (moved, ops) in [(one, 1), (range, 100)] {
        let small = grown_by(1_000, &moved);
        assert_eq!(small.0, ops);
        assert_eq!(small, grown_by(50_000, &moved));
    }
}

#[test]
fn scripts_written_before_lines_had_time_can_be_opened() {
    let mut f = Fixture::new();
    assert!(!f.read("script.jsonl").contains("time"));
    f.edit("me", Edit::Field(set_time(FIRST, time(1000))));
    f.script().flush().unwrap();
    assert!(
        f.read("script.jsonl")
            .contains(r#""time":{"startMs":1000,"endMs":1500}"#)
    );
}

#[test]
fn undo_and_redo_restore_time() {
    let mut f = Fixture::new();
    let row_time = |f: &mut Fixture| f.script().rows().get(FIRST).unwrap().time;
    f.edit("me", Edit::Field(set_time(FIRST, time(1000))));
    f.edit("me", Edit::Field(set_time(FIRST, Time::default())));
    f.undo();
    assert_eq!(row_time(&mut f), time(1000));
    f.undo();
    assert_eq!(row_time(&mut f), Time::default());
    f.redo();
    f.crash();
    assert_eq!(row_time(&mut f), time(1000));
}

#[test]
fn line_cannot_end_before_it_starts() {
    assert!(Time::new(Some(2), Some(1)).is_err());
    assert!(serde_json::from_str::<Time>(r#"{"startMs":2,"endMs":1}"#).is_err());
    assert!(Time::new(Some(2), Some(2)).is_ok());
}

#[test]
fn section_has_no_time() {
    let mut f = Fixture::new();
    let mut section = new_row("scene", Vec::new());
    section.kind = Kind::Section;
    let insert = |row| Edit::Insert {
        after: None,
        rows: vec![row],
    };
    f.edit("me", insert(section.clone()));
    let id = f.script().rows().iter().next().unwrap().id;
    section.time = time(1);
    for edit in [insert(section), Edit::Field(set_time(id, time(1)))] {
        let error = f.script().edit(&client("me"), vec![edit]).unwrap_err();
        assert!(matches!(error, Error::NotALine(_)));
        f.check();
    }
}

#[test]
fn settings_of_the_script_survive_crash_compaction_and_undo() {
    let mut f = Fixture::new();
    let set = |f: &mut Fixture, value| f.ext("me", RowId::SCRIPT, "a", heavy(value));
    for value in [5, 6] {
        set(&mut f, value);
        f.script().flush().unwrap();
    }
    f.crash();
    f.compact("a");
    f.crash();
    let value = |f: &mut Fixture| f.script().ext(RowId::SCRIPT, &ns("a")).unwrap();
    assert_eq!(value(&mut f).unwrap().value, heavy(6));
    set(&mut f, 7);
    f.undo();
    assert_eq!(value(&mut f).unwrap().value, heavy(6));
}

#[test]
fn script_itself_is_not_a_row() {
    let mut f = Fixture::new();
    for edit in [
        Edit::Field(set_text(RowId::SCRIPT, "x")),
        Edit::Field(set_time(RowId::SCRIPT, time(1))),
        Edit::Duplicate { id: RowId::SCRIPT },
        Edit::Delete { id: RowId::SCRIPT },
        insert(Some(RowId::SCRIPT), "x"),
    ] {
        let error = f.script().edit(&client("me"), vec![edit]).unwrap_err();
        assert!(matches!(error, Error::MissingRow(RowId::SCRIPT)));
    }
}

#[derive(Clone, Debug)]
enum Expected {
    Row {
        id: RowId,
        after: Option<RowId>,
        text: String,
        time: Time,
        is_insert: bool,
    },
    Place {
        id: RowId,
        before: Option<RowId>,
        after: Option<RowId>,
    },
    Text {
        id: RowId,
        before: String,
        after: String,
    },
    Time {
        id: RowId,
        before: Time,
        after: Time,
    },
    Ext {
        key: (Namespace, RowId),
        before: Option<Ext>,
        after: Option<Ext>,
    },
}

impl Expected {
    fn inverted(self) -> Self {
        match self {
            Self::Row {
                id,
                after,
                text,
                time,
                is_insert,
            } => Self::Row {
                id,
                after,
                text,
                time,
                is_insert: !is_insert,
            },
            Self::Place { id, before, after } => Self::Place {
                id,
                before: after,
                after: before,
            },
            Self::Text { id, before, after } => Self::Text {
                id,
                before: after,
                after: before,
            },
            Self::Time { id, before, after } => Self::Time {
                id,
                before: after,
                after: before,
            },
            Self::Ext { key, before, after } => Self::Ext {
                key,
                before: after,
                after: before,
            },
        }
    }

    fn row_id(&self) -> RowId {
        match self {
            Self::Row { id, .. }
            | Self::Place { id, .. }
            | Self::Text { id, .. }
            | Self::Time { id, .. } => *id,
            Self::Ext { key, .. } => key.1,
        }
    }

    fn is_touched_by(&self, other: &Self) -> bool {
        let is_same_field = match (self, other) {
            (Self::Row { .. }, _)
            | (_, Self::Row { .. })
            | (Self::Place { .. }, Self::Place { .. })
            | (Self::Text { .. }, Self::Text { .. })
            | (Self::Time { .. }, Self::Time { .. }) => true,
            (Self::Ext { key, .. }, Self::Ext { key: other, .. }) => key == other,
            _ => false,
        };
        self.row_id() == other.row_id() && is_same_field
    }
}

#[derive(Clone)]
struct ExpectedEntry {
    changes: Vec<Expected>,
    ver: u64,
}

#[derive(Default)]
struct Model {
    rows: Vec<(RowId, String, Time)>,
    ext: BTreeMap<(Namespace, RowId), Ext>,
    stacks: HashMap<ClientId, [Vec<ExpectedEntry>; 2]>,
    commits: Vec<(ClientId, ExpectedEntry)>,
}

impl Model {
    fn content(&self) -> Content {
        let exists = |id: RowId| id == RowId::SCRIPT || self.rows.iter().any(|row| row.0 == id);
        let ext = self
            .ext
            .iter()
            .filter(|((_, id), _)| exists(*id))
            .map(|(key, ext)| (key.clone(), ext.clone()));
        Content {
            rows: self.rows.clone(),
            ext: ext.collect(),
        }
    }

    fn apply(&mut self, change: &Expected) {
        match change {
            Expected::Row {
                id,
                after,
                text,
                time,
                is_insert: true,
            } => {
                let index = after.and_then(|after| self.rows.iter().position(|row| row.0 == after));
                self.rows.insert(
                    index.map_or(0, |index| index + 1),
                    (*id, text.clone(), *time),
                );
            }
            Expected::Row { id, .. } => self.rows.retain(|row| row.0 != *id),
            Expected::Place { id, after, .. } => {
                let find = |rows: &[(RowId, String, Time)], id| {
                    rows.iter().position(|row| row.0 == id).unwrap()
                };
                let row = self.rows.remove(find(&self.rows, *id));
                let index = after.map_or(0, |after| find(&self.rows, after) + 1);
                self.rows.insert(index, row);
            }
            Expected::Text { id, before, after } => {
                let row = self.rows.iter_mut().find(|row| row.0 == *id).unwrap();
                assert_eq!(&row.1, before, "replaced a text nobody has seen");
                row.1.clone_from(after);
            }
            Expected::Time { id, before, after } => {
                let row = self.rows.iter_mut().find(|row| row.0 == *id).unwrap();
                assert_eq!(&row.2, before, "replaced a time nobody has seen");
                row.2 = *after;
            }
            Expected::Ext { key, before, after } => {
                let old = match after {
                    Some(ext) => self.ext.insert(key.clone(), ext.clone()),
                    None => self.ext.remove(key),
                };
                let is_human = |ext: &Option<Ext>| ext.as_ref().is_some_and(|ext| !ext.auto);
                assert!(
                    !is_human(&old) || old == *before,
                    "replaced a human value nobody has seen"
                );
            }
        }
    }

    fn commit(&mut self, author: &ClientId, changes: Vec<Expected>, ver: u64) {
        changes.iter().for_each(|change| self.apply(change));
        let mut entry = ExpectedEntry { changes, ver };
        self.commits.push((author.clone(), entry.clone()));
        if let [
            Expected::Row {
                is_insert: true, ..
            },
            ..,
        ] = entry.changes[..]
        {
            entry.changes.truncate(1);
        }
        let stacks = self.stacks.entry(author.clone()).or_default();
        stacks[0].push(entry);
        stacks[1].clear();
    }

    fn replay(&mut self, author: &ClientId, direction: usize, ver: Option<u64>) {
        let Some(mut entry) = self.stacks.entry(author.clone()).or_default()[direction].pop()
        else {
            assert_eq!(ver, None);
            return;
        };
        let mut changes: Vec<_> = match direction {
            0 => entry
                .changes
                .iter()
                .rev()
                .cloned()
                .map(Expected::inverted)
                .collect(),
            _ => entry.changes.clone(),
        };
        if let Some(ver) = ver {
            for change in &mut changes {
                if let Expected::Place { id, before, after } = change {
                    let index = self.rows.iter().position(|row| row.0 == *id).unwrap();
                    *before = index.checked_sub(1).map(|index| self.rows[index].0);
                    if after.is_some_and(|after| self.rows.iter().all(|row| row.0 != after)) {
                        *after = *before;
                    }
                }
                self.apply(change);
            }
            entry.changes = match direction {
                0 => changes
                    .iter()
                    .rev()
                    .cloned()
                    .map(Expected::inverted)
                    .collect(),
                _ => changes.clone(),
            };
            entry.ver = ver;
            self.commits
                .push((author.clone(), ExpectedEntry { changes, ver }));
            self.stacks.get_mut(author).unwrap()[1 - direction].push(entry);
        } else {
            let is_foreign = self.commits.iter().any(|(by, commit)| {
                let touches = |change: &Expected| {
                    commit
                        .changes
                        .iter()
                        .any(|other| change.is_touched_by(other))
                };
                by != author && commit.ver > entry.ver && changes.iter().any(touches)
            });
            assert!(is_foreign, "skipped without a foreign change");
        }
    }
}

struct Explorer {
    dir: TempDir,
    script: Option<Script>,
    model: Model,
    random: Random,
    next_value: u64,
}

impl Explorer {
    fn run(seed: u64) {
        let dir = TempDir::new();
        let script = Some(Script::create(dir.path(), Durability::ProcessCrash).unwrap());
        let mut explorer = Self {
            dir,
            script,
            model: Model::default(),
            random: Random::new(seed),
            next_value: 1,
        };
        for step in 0..80 {
            explorer.step();
            explorer.check(&format!("seed {seed} step {step}"));
        }
    }

    fn step(&mut self) {
        let author = client(if self.random.chance(3) { "other" } else { "me" });
        let name = self.random.pick(&[ns("a"), ns("b")]).unwrap();
        let script = self.script.as_mut().unwrap();
        match self.random.below(20) {
            0..=8 => self.edit(&author),
            9..=11 => {
                let commit = script.undo(&author).unwrap();
                self.model
                    .replay(&author, 0, commit.map(|commit| commit.ver));
            }
            12 => {
                let commit = script.redo(&author).unwrap();
                self.model
                    .replay(&author, 1, commit.map(|commit| commit.ver));
            }
            13 => drop(script.begin_write_back()),
            14 => drop(script.begin_compaction(&name).unwrap()),
            15 | 16 => drop(script.step().unwrap()),
            17 => script.load(&name).unwrap(),
            18 => script.unload(&name),
            _ if self.random.chance(3) => {
                self.script = None;
                self.script =
                    Some(Script::open(self.dir.path(), Durability::ProcessCrash).unwrap());
                self.model.stacks.clear();
            }
            _ => {}
        }
    }

    fn edit(&mut self, author: &ClientId) {
        let row = self.random.pick(&self.model.rows);
        let after = row
            .as_ref()
            .map(|row| row.0)
            .filter(|_| !self.random.chance(5));
        let next_id = |commit: &viiiv_core::Commit| commit.first_id;
        let value = self.next_value;
        self.next_value += 1;
        let text = value.to_string();
        let script = self.script.as_mut().unwrap();
        let Some((id, old_text, old_time)) = row.filter(|_| !self.random.chance(5)) else {
            let commit = script.edit(author, vec![insert(after, &text)]).unwrap();
            let change = Expected::Row {
                id: next_id(&commit),
                after,
                text,
                time: Time::default(),
                is_insert: true,
            };
            return self.model.commit(author, vec![change], commit.ver);
        };
        match self.random.below(8) {
            7 => {
                let mut ids = vec![id];
                if let Some(other) = self.random.pick(&self.model.rows) {
                    ids.extend(Some(other.0).filter(|other| *other != id));
                }
                let mut after = self.random.pick(&self.model.rows).map(|row| row.0);
                after = after.filter(|after| !ids.contains(after) && !self.random.chance(5));
                let edit = Edit::Move {
                    ids: ids.clone(),
                    after,
                };
                let mut order: Vec<_> = self.model.rows.iter().map(|row| row.0).collect();
                let mut changes = Vec::new();
                for id in ids {
                    let index = order.iter().position(|row| *row == id).unwrap();
                    let before = index.checked_sub(1).map(|index| order[index]);
                    if before != after {
                        order.remove(index);
                        let index = order.iter().position(|row| Some(*row) == after);
                        order.insert(index.map_or(0, |index| index + 1), id);
                        changes.push(Expected::Place { id, before, after });
                    }
                    after = Some(id);
                }
                match script.edit(author, vec![edit]) {
                    Ok(commit) => self.model.commit(author, changes, commit.ver),
                    Err(Error::NothingToCommit) => assert!(changes.is_empty()),
                    Err(error) => panic!("{error}"),
                }
            }
            0 => {
                let commit = script.edit(author, vec![Edit::Duplicate { id }]).unwrap();
                let copy = next_id(&commit);
                let mut changes = vec![Expected::Row {
                    id: copy,
                    after: Some(id),
                    text: old_text,
                    time: old_time,
                    is_insert: true,
                }];
                changes.extend(self.model.ext.iter().filter(|(key, _)| key.1 == id).map(
                    |(key, ext)| Expected::Ext {
                        key: (key.0.clone(), copy),
                        before: None,
                        after: Some(ext.clone()),
                    },
                ));
                self.model.commit(author, changes, commit.ver);
            }
            1 => {
                let commit = script.edit(author, vec![Edit::Delete { id }]).unwrap();
                let index = self.model.rows.iter().position(|row| row.0 == id).unwrap();
                let after = index.checked_sub(1).map(|index| self.model.rows[index].0);
                let change = Expected::Row {
                    id,
                    after,
                    text: old_text,
                    time: old_time,
                    is_insert: false,
                };
                self.model.commit(author, vec![change], commit.ver);
            }
            2 => {
                let commit = script
                    .edit(author, vec![Edit::Field(set_text(id, &text))])
                    .unwrap();
                self.model.commit(
                    author,
                    vec![Expected::Text {
                        id,
                        before: old_text,
                        after: text,
                    }],
                    commit.ver,
                );
            }
            3 => {
                let time = time(u32::try_from(value).unwrap());
                let commit = script
                    .edit(author, vec![Edit::Field(set_time(id, time))])
                    .unwrap();
                let change = Expected::Time {
                    id,
                    before: old_time,
                    after: time,
                };
                self.model.commit(author, vec![change], commit.ver);
            }
            _ => {
                let id = if self.random.chance(4) {
                    RowId::SCRIPT
                } else {
                    id
                };
                let name = self.random.pick(&["a", "b"]).unwrap();
                let key = (ns(name), id);
                let before = self.model.ext.get(&key).cloned();
                let (edit, after) = if self.random.chance(5) {
                    (FieldEdit::UnsetExt { id, ns: ns(name) }, None)
                } else {
                    let value = if self.random.chance(3) {
                        light(value)
                    } else {
                        heavy(value)
                    };
                    (
                        set_ext(id, name, value.clone()),
                        Some(Ext { auto: false, value }),
                    )
                };
                let commit = script.edit(author, vec![Edit::Field(edit)]).unwrap();
                self.model.commit(
                    author,
                    vec![Expected::Ext { key, before, after }],
                    commit.ver,
                );
            }
        }
    }

    fn check(&self, context: &str) {
        let script = self.script.as_ref().unwrap();
        let expected = self.model.content();
        assert_eq!(content(script), expected, "memory at {context}");
        assert_eq!(
            script.rows().len(),
            expected.rows.len(),
            "row ids at {context}"
        );
        let copy = TempDir::copy_of(self.dir.path());
        let recovered = Script::open(copy.path(), Durability::ProcessCrash).unwrap();
        assert_eq!(content(&recovered), expected, "disk at {context}");
        assert_eq!(recovered.ver(), script.ver(), "version at {context}");
    }
}

#[test]
fn random_interleavings_keep_every_invariant() {
    explore(40, Explorer::run);
}
