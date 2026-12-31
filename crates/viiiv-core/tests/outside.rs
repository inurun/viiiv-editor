mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use common::*;
use serde_json::{Value, json};
use viiiv_core::{
    Durability, Edit, Error, Kind, Outside, RowId, Script, Time, Trouble, TroubleKind,
};

struct Fixture {
    dir: TempDir,
    script: Script,
}

impl Fixture {
    /// Rows `1`, `2` and `3`, each with ext in `a`, all written.
    fn new() -> Self {
        let dir = TempDir::new();
        let mut script = Script::create(dir.path(), Durability::ProcessCrash).unwrap();
        let rows = (1..=3).map(|i| new_row(&i.to_string(), vec![(ns("a"), light(i))]));
        let rows = rows.collect();
        let insert = Edit::Insert { after: None, rows };
        script.edit(&client("me"), vec![insert]).unwrap();
        script.flush().unwrap();
        script.load(&ns("a")).unwrap();
        Self { dir, script }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    /// Writes like a program that knows nothing but JSON.
    fn change(&self, name: &str, change: impl FnOnce(&mut Vec<Value>)) {
        self.write(name, &self.read(name), change);
    }

    fn write(&self, name: &str, text: &str, change: impl FnOnce(&mut Vec<Value>)) {
        let mut lines = values(text);
        change(&mut lines);
        let lines: Vec<_> = lines.iter().map(Value::to_string).collect();
        fs::write(self.path(name), lines.join("\n")).unwrap();
    }

    fn edit(&mut self, edit: Edit) {
        self.script.edit(&client("me"), vec![edit]).unwrap();
    }

    fn take_in(&mut self) -> Outside {
        self.script.take_in(true).unwrap();
        assert!(self.script.changed_files().unwrap().is_empty());
        self.check();
        self.script.take_outside()
    }

    /// What is on the disk is always enough to go on after a crash.
    fn check(&self) {
        let copy = TempDir::copy_of(self.dir.path());
        let recovered = Script::open(copy.path(), Durability::ProcessCrash).unwrap();
        assert_eq!(rows(&recovered), rows(&self.script));
        for name in ["a", "b"] {
            assert_eq!(
                recovered.all_ext(&ns(name)).unwrap(),
                self.script.all_ext(&ns(name)).unwrap()
            );
        }
        assert_eq!(recovered.ver(), self.script.ver());
    }

    fn rows(&self) -> Vec<(u64, String)> {
        let rows = self.script.rows().iter();
        rows.map(|row| (row.id.0, row.text.to_string())).collect()
    }

    fn ext(&self, name: &str) -> BTreeMap<u64, String> {
        let all = self.script.all_ext(&ns(name)).unwrap().into_iter();
        all.map(|(id, ext)| (id.0, ext.value.as_json().to_owned()))
            .collect()
    }
}

fn values(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn rows(script: &Script) -> Vec<(RowId, Kind, String, Time)> {
    let rows = script.rows().iter();
    rows.map(|row| (row.id, row.kind, row.text.to_string(), row.time))
        .collect()
}

fn text(id: u64, text: &str) -> Edit {
    Edit::Field(set_text(RowId(id), text))
}

fn line(id: u64, text: &str) -> Value {
    json!({ "id": id, "kind": "line", "text": text })
}

fn named(rows: &[(u64, &str)]) -> Vec<(u64, String)> {
    rows.iter()
        .map(|(id, text)| (*id, (*text).to_owned()))
        .collect()
}

fn kinds(outside: &Outside) -> Vec<&TroubleKind> {
    outside.troubles.iter().map(|it| &it.kind).collect()
}

#[test]
fn a_file_that_was_only_touched_changes_nothing() {
    let mut f = Fixture::new();
    let (ver, before) = (f.script.ver(), f.read("script.jsonl"));
    fs::write(f.path("script.jsonl"), &before).unwrap();
    assert!(!f.script.changed_files().unwrap().is_empty());
    let outside = f.take_in();
    assert!(outside.commits.is_empty() && outside.troubles.is_empty());
    assert_eq!((f.script.ver(), f.read("script.jsonl")), (ver, before));
}

#[test]
fn every_kind_of_change_is_merged_with_unwritten_edits() {
    let mut f = Fixture::new();
    f.edit(text(1, "mine"));
    f.edit(insert(Some(RowId(1)), "new"));
    f.change("script.jsonl", |rows| {
        rows[2]["text"] = json!("theirs");
        rows[1]["time"] = json!({ "startMs": 5 });
        rows.remove(3);
        rows.push(json!({ "id": 9, "kind": "section", "text": "added" }));
    });
    f.change("a.jsonl", |cells| {
        cells[2]["value"] = json!([2, 2]);
        cells.push(json!({ "id": 0, "value": "settings" }));
    });
    let outside = f.take_in();
    assert_eq!(kinds(&outside), Vec::<&TroubleKind>::new());
    assert_eq!(outside.commits.len(), 2, "one for each file");
    let expected = [(1, "mine"), (4, "new"), (2, "theirs"), (5, "added")];
    assert_eq!(f.rows(), named(&expected));
    let row = f.script.rows().get(RowId(1)).unwrap();
    assert_eq!(row.time.start_ms(), Some(5));
    let ext = [(0, "\"settings\""), (1, "1"), (2, "[2,2]")];
    assert_eq!(f.ext("a"), ext.map(|(id, v)| (id, v.to_owned())).into());

    f.script.flush().unwrap();
    f.check();
    assert_eq!(values(&f.read("script.jsonl")).len(), 5);
    let ids: Vec<_> = values(&f.read("a.jsonl"))[1..]
        .iter()
        .map(|cell| cell["id"].as_u64().unwrap())
        .collect();
    assert!(ids.is_sorted());
}

#[test]
fn write_back_never_replaces_what_something_else_wrote() {
    let mut f = Fixture::new();
    f.edit(text(1, "mine"));
    f.edit(Edit::Field(set_ext(RowId(1), "a", light(9))));
    assert!(f.script.begin_write_back());
    f.change("script.jsonl", |rows| rows[2]["text"] = json!("theirs"));
    f.change("a.jsonl", |cells| cells[2]["value"] = json!(8));
    let result = loop {
        match f.script.step() {
            Ok(true) => {}
            result => break result,
        }
    };
    assert!(matches!(result, Err(Error::Changed(_))), "{result:?}");
    assert!(f.read("a.jsonl").contains(r#""value":8"#));
    f.script.flush().unwrap();
    f.check();
    assert_eq!(f.rows(), named(&[(1, "mine"), (2, "theirs"), (3, "3")]));
    assert_eq!(f.ext("a")[&1], "9");
    assert_eq!(f.ext("a")[&2], "8");
    assert!(f.read("script.jsonl").contains("theirs"));
}

#[test]
fn a_conflict_keeps_the_value_here_and_a_copy_of_the_other() {
    let mut f = Fixture::new();
    f.edit(text(1, "mine"));
    f.edit(Edit::Field(set_ext(RowId(1), "a", light(9))));
    f.edit(Edit::Delete { id: RowId(3) });
    f.change("script.jsonl", |rows| {
        rows[1]["text"] = json!("theirs");
        rows[2]["text"] = json!("free");
        rows[3]["text"] = json!("too late");
    });
    f.change("a.jsonl", |cells| cells[1]["value"] = json!(8));
    let theirs = [f.read("script.jsonl"), f.read("a.jsonl")];
    let outside = f.take_in();
    assert_eq!(f.rows(), named(&[(1, "mine"), (2, "free")]));
    assert_eq!(f.ext("a")[&1], "9");
    assert_eq!(kinds(&outside), [&TroubleKind::Conflict; 2]);
    for (trouble, theirs) in outside.troubles.iter().zip(theirs) {
        assert_eq!(f.read(trouble.copy.as_ref().unwrap()), theirs);
    }
    f.script.flush().unwrap();
    f.check();
}

#[test]
fn a_row_that_changed_here_is_not_deleted_from_outside() {
    let mut f = Fixture::new();
    f.edit(text(1, "mine"));
    f.edit(Edit::Field(set_ext(RowId(2), "a", light(9))));
    f.change("script.jsonl", |rows| rows.truncate(1));
    let outside = f.take_in();
    assert_eq!(f.rows(), named(&[(1, "mine"), (2, "2")]));
    assert_eq!(kinds(&outside), [&TroubleKind::Conflict]);
}

#[test]
fn an_older_copy_is_merged_with_what_was_written_meanwhile() {
    let mut f = Fixture::new();
    let (old, old_ext) = (f.read("script.jsonl"), f.read("a.jsonl"));
    f.edit(text(1, "mine"));
    f.edit(Edit::Field(set_ext(RowId(1), "a", light(9))));
    f.edit(Edit::Delete { id: RowId(3) });
    f.script.flush().unwrap();
    f.edit(insert(Some(RowId(1)), "new"));
    f.script.flush().unwrap();
    f.edit(text(1, "mine again"));

    let add = |rows: &mut Vec<Value>| {
        rows[2]["text"] = json!("theirs");
        rows.push(line(4, "same id"));
    };
    f.write("script.jsonl", &old, add);
    f.write("a.jsonl", &old_ext, |cells| {
        cells[2]["value"] = json!(8);
        cells.push(json!({ "id": 4, "value": "of the added row" }));
    });
    let outside = f.take_in();
    assert_eq!(kinds(&outside), Vec::<&TroubleKind>::new());
    let expected = [(1, "mine again"), (4, "new"), (2, "theirs"), (5, "same id")];
    assert_eq!(f.rows(), named(&expected));
    let ext = f.ext("a");
    assert_eq!((&*ext[&1], &*ext[&2]), ("9", "8"));
    assert_eq!(ext[&5], "\"of the added row\"");
    assert!(!ext.contains_key(&4));

    // The same program goes on with the copy that it has.
    f.write("script.jsonl", &old, |rows| {
        add(rows);
        rows[2]["text"] = json!("theirs again");
        rows[4]["text"] = json!("changed");
    });
    let outside = f.take_in();
    assert_eq!(kinds(&outside), Vec::<&TroubleKind>::new());
    let expected = [
        (1, "mine again"),
        (4, "new"),
        (2, "theirs again"),
        (5, "changed"),
    ];
    assert_eq!(f.rows(), named(&expected));
}

#[test]
fn a_file_of_an_unknown_version_is_set_aside() {
    let mut f = Fixture::new();
    let old = f.read("script.jsonl");
    f.script.flush().unwrap();
    f.edit(text(1, "mine"));
    f.script.flush().unwrap();
    let dir = f.dir;
    drop(f.script);
    let script = Script::open(dir.path(), Durability::ProcessCrash).unwrap();
    let mut f = Fixture { dir, script };
    fs::write(f.path("script.jsonl"), &old).unwrap();
    let outside = f.take_in();
    assert_eq!(f.rows()[0].1, "mine");
    assert_eq!(kinds(&outside), [&TroubleKind::Outdated]);
    assert_eq!(f.read(outside.troubles[0].copy.as_ref().unwrap()), old);
    assert!(f.read("script.jsonl").contains("mine"));
}

#[test]
fn a_damaged_file_waits_and_is_then_replaced_from_memory() {
    let mut f = Fixture::new();
    f.edit(text(1, "mine"));
    for name in ["script.jsonl", "a.jsonl"] {
        let whole = f.read(name);
        let half = &whole[..whole.len() - 5];
        fs::write(f.path(name), half).unwrap();
        f.script.take_in(false).unwrap();
        assert_eq!(f.read(name), half, "somebody may be writing it");
        assert!(f.script.take_outside().troubles.is_empty());

        f.script.take_in(true).unwrap();
        let outside = f.script.take_outside();
        let [trouble] = outside.troubles.as_slice() else {
            panic!("{outside:?}");
        };
        assert!(
            matches!(&trouble.kind, TroubleKind::Unreadable(reason) if reason.contains("line 4")),
            "{trouble:?}"
        );
        assert_eq!(f.read(trouble.copy.as_ref().unwrap()), half);
        f.script.flush().unwrap();
        f.check();
        assert_eq!(f.rows(), named(&[(1, "mine"), (2, "2"), (3, "3")]));
        assert_eq!(f.ext("a").len(), 3);
    }
    for name in ["script.jsonl", "a.jsonl"] {
        fs::remove_file(f.path(name)).unwrap();
        f.script.take_in(false).unwrap();
        assert!(!f.path(name).exists());
        f.script.flush().unwrap();
        assert_eq!(kinds(&f.script.take_outside()), [&TroubleKind::Missing]);
        f.check();
    }
}

#[test]
fn damage_that_nobody_can_repair_is_left_alone_and_loses_no_edit() {
    let mut f = Fixture::new();
    f.script.unload(&ns("a"));
    let whole = f.read("a.jsonl");
    f.edit(Edit::Field(set_ext(RowId(2), "a", light(7))));
    fs::write(f.path("a.jsonl"), "{").unwrap();
    f.edit(text(1, "mine"));
    f.edit(Edit::Field(set_ext(RowId(1), "b", light(1))));
    f.script.flush().unwrap();
    let outside = f.script.take_outside();
    assert_eq!(outside.troubles.len(), 1);
    assert_eq!(outside.troubles[0].copy, None);
    assert_eq!(f.read("a.jsonl"), "{");
    assert!(f.read("script.jsonl").contains("mine"));

    let dir = f.dir;
    drop(f.script);
    let mut script = Script::open(dir.path(), Durability::ProcessCrash).unwrap();
    assert_eq!(script.take_outside().troubles.len(), 1);
    assert!(script.load(&ns("a")).is_err());
    let edit = Edit::Field(set_ext(RowId(1), "a", light(8)));
    assert!(script.edit(&client("me"), vec![edit]).is_err());
    script.flush().unwrap();
    drop(script);
    let mut script = Script::open(dir.path(), Durability::ProcessCrash).unwrap();
    fs::write(dir.path().join("a.jsonl"), whole).unwrap();
    script.flush().unwrap();
    let f = Fixture { dir, script };
    let ext = f.ext("a");
    assert_eq!((&*ext[&1], &*ext[&2], &*ext[&3]), ("1", "7", "3"));
    f.check();
}

#[test]
fn an_unloaded_namespace_and_a_new_one_are_taken_in() {
    let mut f = Fixture::new();
    f.edit(Edit::Field(set_ext(RowId(1), "a", light(9))));
    f.script.unload(&ns("a"));
    f.change("a.jsonl", |cells| {
        cells.swap(1, 2);
        cells[1]["value"] = json!(8);
        cells.push(json!({ "id": 0, "value": 0 }));
    });
    let format = json!({ "format": 1, "ver": 0, "gen": 0 });
    fs::write(
        f.path("b.jsonl"),
        format!(
            "\u{feff}{format}\r\n{}\r\n\r\n",
            json!({ "id": 2, "value": "b" })
        ),
    )
    .unwrap();
    let two = f.script.ext(RowId(2), &ns("a")).unwrap().unwrap();
    assert_eq!(
        two.value.as_json(),
        "8",
        "found although it is not in order"
    );
    let outside = f.take_in();
    assert_eq!(kinds(&outside), Vec::<&TroubleKind>::new());
    f.script.flush().unwrap();
    f.check();
    let ext = f.ext("a");
    assert_eq!(ext.values().collect::<Vec<_>>(), ["0", "9", "8", "3"]);
    assert_eq!(f.ext("b")[&2], "\"b\"");
}

#[test]
fn an_old_file_of_an_unloaded_namespace_is_told_and_keeps_the_last_edits() {
    let mut f = Fixture::new();
    let old = f.read("a.jsonl");
    f.edit(Edit::Field(set_ext(RowId(1), "a", light(9))));
    f.script.flush().unwrap();
    let dir = f.dir;
    drop(f.script);
    let script = Script::open(dir.path(), Durability::ProcessCrash).unwrap();
    let mut f = Fixture { dir, script };
    f.edit(Edit::Field(set_ext(RowId(2), "a", light(8))));
    f.script.flush().unwrap();
    f.edit(Edit::Field(set_ext(RowId(3), "a", light(7))));
    assert!(!f.script.is_loaded(&ns("a")));
    fs::write(f.path("a.jsonl"), &old).unwrap();
    // It does not become what the script knows.
    f.script.load(&ns("a")).unwrap();
    assert!(!f.script.is_loaded(&ns("a")));
    let outside = f.take_in();
    assert_eq!(kinds(&outside), [&TroubleKind::Outdated]);
    assert_eq!(f.read(outside.troubles[0].copy.as_ref().unwrap()), old);
    let ext = f.ext("a");
    assert_eq!((&*ext[&2], &*ext[&3]), ("8", "7"));
}

#[test]
fn an_old_file_does_not_replace_a_loaded_namespace() {
    let mut f = Fixture::new();
    let old = f.read("a.jsonl");
    f.edit(Edit::Field(set_ext(RowId(1), "a", light(9))));
    f.script.flush().unwrap();
    let dir = f.dir;
    drop(f.script);
    let mut script = Script::open(dir.path(), Durability::ProcessCrash).unwrap();
    script.load(&ns("a")).unwrap();
    let mut f = Fixture { dir, script };
    fs::write(f.path("a.jsonl"), &old).unwrap();
    assert_eq!(kinds(&f.take_in()), [&TroubleKind::Outdated]);
    assert_eq!(f.ext("a")[&1], "9");
}

#[test]
fn a_write_back_that_failed_begins_again() {
    for name in ["a.jsonl", "script.jsonl", "journal.jsonl"] {
        let mut f = Fixture::new();
        f.edit(text(1, "mine"));
        f.edit(Edit::Field(set_ext(RowId(1), "a", light(9))));
        // A folder where the new file would be written.
        let block = f.path(&format!("{name}.tmp"));
        fs::create_dir(&block).unwrap();
        assert!(f.script.begin_write_back());
        while f.script.step().is_ok_and(|is_running| is_running) {}
        assert!(f.script.begin_write_back(), "{name}");
        let failed = std::iter::repeat_with(|| f.script.step())
            .take(9)
            .find(Result::is_err);
        assert!(matches!(failed, Some(Err(Error::Io(_)))), "{name}");
        fs::remove_dir(&block).unwrap();

        f.change("script.jsonl", |rows| rows[2]["text"] = json!("theirs"));
        let outside = f.take_in();
        assert_eq!(kinds(&outside), Vec::<&TroubleKind>::new());
        assert_eq!(f.rows(), named(&[(1, "mine"), (2, "theirs"), (3, "3")]));
        f.script.begin_write_back();
        while f.script.step().unwrap() {}
        assert!(!f.script.is_unwritten());
        assert!(f.read("script.jsonl").contains("mine"));
        assert!(f.read("a.jsonl").contains(r#""value":9"#));
        f.check();
    }
}

#[test]
fn what_could_not_be_taken_in_is_taken_in_later() {
    let mut f = Fixture::new();
    f.edit(Edit::Field(set_ext(RowId(1), "a", light(9))));
    f.change("a.jsonl", |cells| {
        cells[1]["value"] = json!(8);
        cells[2]["value"] = json!(8);
    });
    let theirs = f.read("a.jsonl");
    // Nowhere to put the copy.
    fs::write(f.path("conflicts"), "").unwrap();
    assert!(f.script.take_in(true).is_err());
    assert!(!f.script.changed_files().unwrap().is_empty());
    assert!(f.script.take_outside().troubles.is_empty());
    assert_eq!(f.read("a.jsonl"), theirs);

    fs::remove_file(f.path("conflicts")).unwrap();
    let outside = f.take_in();
    assert_eq!(kinds(&outside), [&TroubleKind::Conflict]);
    assert_eq!(f.read(outside.troubles[0].copy.as_ref().unwrap()), theirs);
    let ext = f.ext("a");
    assert_eq!((&*ext[&1], &*ext[&2]), ("9", "8"));
}

#[test]
fn heavy_values_stay_packed_and_a_wrong_pack_is_refused() {
    let mut f = Fixture::new();
    f.edit(Edit::Field(set_ext(RowId(1), "a", heavy(1))));
    f.script.flush().unwrap();
    f.change("a.jsonl", |cells| {
        let pack = cells[1]["pack"].clone();
        cells[2] = json!({ "id": 2, "pack": pack });
        cells[3]["value"] = json!("x".repeat(2_000));
    });
    assert_eq!(kinds(&f.take_in()), Vec::<&TroubleKind>::new());
    f.script.flush().unwrap();
    f.check();
    assert_eq!(f.ext("a")[&2], heavy(1).as_json());
    assert!(f.read("a.jsonl").len() < 1_000);
    f.change("a.jsonl", |cells| {
        cells[1]["pack"] = json!({ "offset": 99_999, "len": 5 });
    });
    let outside = f.take_in();
    assert!(matches!(
        outside.troubles[0].kind,
        TroubleKind::Unreadable(_)
    ));
    f.script.flush().unwrap();
    assert_eq!(f.ext("a")[&1], heavy(1).as_json());
    f.check();
}

#[test]
fn moves_from_both_sides_are_merged() {
    let mut f = Fixture::new();
    f.edit(insert(None, "4"));
    f.edit(insert(Some(RowId(3)), "5"));
    f.script.flush().unwrap();
    let order = |f: &Fixture| f.rows().iter().map(|row| row.0).collect::<Vec<_>>();
    assert_eq!(order(&f), [4, 1, 2, 3, 5]);
    f.edit(Edit::Move {
        ids: vec![RowId(4)],
        after: Some(RowId(5)),
    });
    f.change("script.jsonl", |rows| {
        let row = rows.remove(4);
        rows.insert(2, row);
    });
    let outside = f.take_in();
    assert_eq!(kinds(&outside), Vec::<&TroubleKind>::new());
    assert_eq!(order(&f), [3, 1, 2, 5, 4]);
    f.change("script.jsonl", |rows| rows[1..].reverse());
    f.take_in();
    assert_eq!(order(&f), [4, 5, 2, 1, 3]);
}

#[test]
fn the_kind_of_a_row_can_change_from_outside_only() {
    let mut f = Fixture::new();
    f.edit(Edit::Field(set_time(RowId(2), time(5))));
    f.change("script.jsonl", |rows| rows[2]["kind"] = json!("section"));
    f.take_in();
    let row = f.script.rows().get(RowId(2)).unwrap();
    assert_eq!((row.kind, row.time), (Kind::Section, Time::default()));
    assert_eq!(f.rows(), named(&[(1, "1"), (2, "2"), (3, "3")]));
}

#[test]
fn undo_leaves_what_came_from_outside() {
    let mut f = Fixture::new();
    f.edit(text(1, "mine"));
    f.edit(text(2, "mine too"));
    f.script.flush().unwrap();
    f.change("script.jsonl", |rows| rows[2]["text"] = json!("theirs"));
    f.take_in();
    assert!(f.script.undo(&client("me")).unwrap().is_none());
    assert!(f.script.undo(&client("me")).unwrap().is_some());
    assert_eq!(f.rows(), named(&[(1, "1"), (2, "theirs"), (3, "3")]));
}

#[test]
fn a_change_between_a_crash_and_the_next_start_is_kept_apart() {
    let mut f = Fixture::new();
    f.edit(insert(None, "mine"));
    f.edit(text(1, "mine"));
    f.edit(Edit::Field(set_ext(RowId(4), "a", light(4))));
    f.change("script.jsonl", |rows| {
        rows[1]["text"] = json!("theirs");
        rows[2]["text"] = json!("theirs");
        rows.push(line(4, "theirs"));
    });
    f.change("a.jsonl", |cells| cells[2]["value"] = json!(8));
    let theirs = f.read("script.jsonl");
    let dir = f.dir;
    drop(f.script);
    let script = Script::open(dir.path(), Durability::ProcessCrash).unwrap();
    let mut f = Fixture { dir, script };
    let outside = f.script.take_outside();
    assert_eq!(kinds(&outside), [&TroubleKind::Conflict; 2]);
    let copies: Vec<Trouble> = outside.troubles;
    let copy = copies.iter().find(|it| it.file == "script.jsonl").unwrap();
    assert_eq!(f.read(copy.copy.as_ref().unwrap()), theirs);
    f.script.flush().unwrap();
    f.check();
    let expected = [
        (4, "mine"),
        (1, "mine"),
        (2, "theirs"),
        (3, "3"),
        (5, "theirs"),
    ];
    assert_eq!(f.rows(), named(&expected));
    assert_eq!(f.ext("a")[&2], "8");
}

#[test]
fn nothing_is_told_about_the_own_files_after_a_crash() {
    let mut f = Fixture::new();
    for step in 0..6 {
        f.edit(text(1, &step.to_string()));
        f.edit(Edit::Field(set_ext(RowId(1), "a", heavy(step))));
        f.script.begin_write_back();
        for _ in 0..step {
            let _ = f.script.step().unwrap();
        }
        f.edit(text(1, &format!("{step} again")));
        let dir = f.dir;
        drop(f.script);
        let script = Script::open(dir.path(), Durability::ProcessCrash).unwrap();
        f = Fixture { dir, script };
        assert!(f.script.changed_files().unwrap().is_empty());
        let outside = f.script.take_outside();
        assert!(outside.troubles.is_empty(), "{outside:?}");
    }
}

/// People and a program edit different rows. The program may write a copy that it read some writes ago.
#[test]
fn no_edit_is_lost_while_both_write_different_rows() {
    explore(200, |seed| {
        let mut random = Random::new(seed);
        let mut f = Fixture::new();
        let mut expected: BTreeMap<u64, String> = f.rows().into_iter().collect();
        let mut copy = (f.read("script.jsonl"), f.read("a.jsonl"));
        let mut cells = f.ext("a");
        let mut added = Vec::new();
        for step in 0..30 {
            let value = format!("{seed} {step}");
            match random.below(7) {
                // Odd rows belong to people and even ones to the program.
                0 => {
                    f.edit(text(1, &value));
                    expected.insert(1, value);
                }
                1 => {
                    f.edit(Edit::Field(set_ext(RowId(3), "a", light(step))));
                    cells.insert(3, step.to_string());
                }
                2 => {
                    f.edit(insert(Some(RowId(1)), &value));
                    added.push(value);
                }
                3 => f.script.flush().unwrap(),
                4 => copy = (f.read("script.jsonl"), f.read("a.jsonl")),
                _ => {
                    let is_adding = random.chance(3);
                    f.write("script.jsonl", &copy.0, |rows| {
                        let own = rows.iter_mut().find(|row| row["id"] == 2);
                        own.unwrap()["text"] = json!(value);
                        if is_adding {
                            let id = rows[0]["nextId"].clone();
                            let text = format!("added {value}");
                            rows.push(json!({ "id": id, "kind": "line", "text": text }));
                            added.push(text);
                        }
                    });
                    f.write("a.jsonl", &copy.1, |cells| {
                        let own = cells.iter_mut().find(|cell| cell["id"] == 2);
                        own.unwrap()["value"] = json!(step);
                    });
                    expected.insert(2, value);
                    cells.insert(2, step.to_string());
                    f.script.take_in(true).unwrap();
                    copy = (f.read("script.jsonl"), f.read("a.jsonl"));
                    if random.chance(2) {
                        f.script.flush().unwrap();
                        copy = (f.read("script.jsonl"), f.read("a.jsonl"));
                    }
                }
            }
            f.check();
        }
        f.script.flush().unwrap();
        f.check();
        let outside = f.script.take_outside();
        assert!(outside.troubles.is_empty(), "{seed}: {outside:?}");
        let mut found: Vec<_> = f.rows();
        found.sort_unstable();
        let (first, rest) = found.split_at(3);
        let first: BTreeMap<_, _> = first.iter().cloned().collect();
        assert_eq!(first, expected, "{seed}");
        let mut rest: Vec<_> = rest.iter().map(|row| row.1.clone()).collect();
        rest.sort_unstable();
        added.sort_unstable();
        assert_eq!(rest, added, "{seed}");
        assert_eq!(f.ext("a"), cells, "{seed}");
    });
}
