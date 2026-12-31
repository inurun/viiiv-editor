mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use common::*;
use viiiv_core::{Edit, ExtValue, FieldEdit, RowId};
use viiiv_plugin_host::{
    Error, Event, Failure, Grant, Registry, Reply, SlotValue, Text, Tier, UiKind,
};

fn run_event() -> Event {
    Event::Action {
        view: FIRST.into(),
        action: "run".into(),
    }
}

fn update(f: &Fixture, flaw: &str) -> Result<Reply, Error> {
    let plugin = f.load_hostile(flaw);
    plugin
        .update(&f.script, run_event())
        .unwrap()
        .recv()
        .unwrap()
}

#[test]
fn a_failure_stops_only_the_plugin_until_it_is_loaded_again() {
    let f = Fixture::new();
    let healthy = f.load_hostile("none");
    for (flaw, expected) in [
        ("loop", Failure::Timeout),
        ("trap", Failure::Trap),
        ("memory", Failure::OutOfMemory),
        ("huge", Failure::InvalidResult),
    ] {
        let plugin = f.load_hostile(flaw);
        for _ in 0..2 {
            let answer = plugin.render(&f.script, FIRST).unwrap().recv().unwrap();
            assert!(
                matches!(answer, Err(Error::Failed(failure)) if failure == expected),
                "{flaw}: {answer:?}"
            );
        }
        let answer = f.load_hostile(flaw).update(&f.script, run_event()).unwrap();
        assert!(matches!(answer.recv().unwrap(), Err(Error::Unapproved(_))));
        let answer = healthy.render(&f.script, FIRST).unwrap();
        assert!(answer.recv().unwrap().is_ok());
    }
}

#[test]
fn a_plugin_that_cannot_be_trusted_is_not_installed() {
    let f = Fixture::new();
    let inspect = |flaw| f.runtime.inspect(&f.hostile(flaw), Tier::ThirdParty);
    assert!(inspect("none").is_ok());
    assert!(matches!(
        inspect("describe-loop"),
        Err(Error::Failed(Failure::Timeout))
    ));
    for flaw in [
        "claims-built-in",
        "official-id",
        "foreign-server",
        "shell",
        "interpreter",
        "hidden-text",
    ] {
        assert!(matches!(inspect(flaw), Err(Error::InvalidManifest(_))));
    }
}

#[test]
fn no_two_plugins_share_an_id_or_a_namespace() {
    let f = Fixture::new();
    let mut registry = Registry::default();
    let mut add = |flaw| {
        let installed = f.runtime.inspect(&f.hostile(flaw), Tier::ThirdParty);
        registry.add(installed.unwrap())
    };
    add("none").unwrap();
    assert!(matches!(add("trap"), Err(Error::Taken(id)) if id == "com.example.hostile"));
    assert!(matches!(add("same-namespace"), Err(Error::Taken(ns)) if ns == "hostile"));
    assert_eq!(registry.iter().count(), 1);
}

#[test]
fn an_answer_is_current_only_while_the_row_is_as_the_plugin_saw_it() {
    let mut f = Fixture::new();
    f.set_ext("hostile", "1");
    let plugin = f.load_hostile("none");
    let seen = plugin.see(&f.script, Some(FIRST)).unwrap();
    f.set_ext("pitch", "1");
    assert!(plugin.is_current(&f.script, &seen));
    f.set_ext("hostile", "2");
    assert!(!plugin.is_current(&f.script, &seen));
    f.set_ext("hostile", "1");
    assert!(plugin.is_current(&f.script, &seen));
    let edit = viiiv_core::Edit::Delete { id: FIRST };
    f.script.edit(&author(), vec![edit]).unwrap();
    assert!(!plugin.is_current(&f.script, &seen));
}

#[test]
fn plugin_data_survives_a_reload_and_damage() {
    let f = Fixture::new();
    let shown = || {
        let plugin = f.load_hostile("none");
        let tree = plugin.render(&f.script, FIRST).unwrap().recv().unwrap();
        let tree = tree.unwrap();
        let data = tree.nodes().iter().find(|node| node.id == "data");
        data.map(|node| node.kind.clone())
    };
    assert_eq!(shown(), None);
    let data = ExtValue::parse("[1]".to_owned()).unwrap();
    f.load_hostile("none").write_data(Some(data)).unwrap();
    assert_eq!(
        shown(),
        Some(UiKind::Text {
            text: Text::Plain("[1]".into())
        })
    );
    fs::write(f.dir.path().join("data/data.json"), "[1").unwrap();
    assert_eq!(shown(), None);
}

#[test]
fn an_import_is_the_only_reason_to_refuse_an_otherwise_valid_plugin() {
    let f = Fixture::new();
    let inspect = |definitions| {
        let wasm = f.extended(definitions);
        f.runtime.inspect(&wasm, Tier::ThirdParty)
    };
    assert!(inspect("").is_ok());
    let Err(Error::InvalidComponent(reason)) = inspect(r#"(import "read-file" (func))"#) else {
        panic!("an import was accepted");
    };
    assert!(reason.contains("read-file"), "{reason}");
}

#[test]
fn a_plugin_cannot_multiply_instances_tables_or_memories() {
    let f = Fixture::new();
    let inspect = |module: &str, count| {
        let instance = "(core instance (instantiate $extra))".repeat(count);
        let wasm = f.extended(&format!("(core module $extra {module}) {instance}"));
        f.runtime.inspect(&wasm, Tier::ThirdParty)
    };
    assert!(inspect("", 1).is_ok());
    for (module, count) in [("", 8), ("(table 0 funcref)", 4), ("(memory 0)", 1)] {
        let result = inspect(module, count);
        assert!(
            matches!(result, Err(Error::Failed(Failure::OutOfMemory))),
            "{module}: {result:?}"
        );
    }
}

#[test]
fn a_reply_is_taken_entirely_or_not_at_all() {
    let f = Fixture::new();
    for flaw in ["undeclared", "bad-json", "many-writes", "many-reads"] {
        assert!(matches!(update(&f, flaw), Err(Error::InvalidRequest(_))));
    }
    assert!(matches!(update(&f, "none"), Err(Error::Unapproved(_))));
}

#[test]
fn an_approved_command_runs_only_as_declared() {
    let f = Fixture::new();
    let artifacts = f.dir.path().join("artifacts/com.example.hostile");
    fs::create_dir_all(&artifacts).unwrap();
    fs::write(artifacts.join("voice.rs"), "").unwrap();
    let run = |flaw: &str| {
        let installed = f.runtime.inspect(&f.hostile(flaw), Tier::ThirdParty);
        let installed = installed.unwrap();
        let approved = &installed.manifest().capabilities;
        let plugin = f.load_approved(&installed, approved);
        let answer = plugin.update(&f.script, run_event()).unwrap();
        answer.recv().unwrap()
    };
    for flaw in ["escape", "persisted", "bad-choice", "many-jobs"] {
        assert!(matches!(run(flaw), Err(Error::InvalidRequest(_))));
    }
    let reply = run("none").unwrap();
    let output = reply.jobs[0].run(Duration::from_secs(30), || true).unwrap();
    assert_eq!(output.trim(), "voice");
}

#[test]
fn an_approval_does_not_cover_a_changed_declaration() {
    let f = Fixture::new();
    let installed = f.runtime.inspect(&f.hostile("none"), Tier::ThirdParty);
    let installed = installed.unwrap();
    let mut approved = BTreeSet::new();
    for capability in &installed.manifest().capabilities {
        let mut capability = capability.clone();
        if let viiiv_plugin_host::Capability::RunCommand(command) = &mut capability {
            command.args.pop();
        }
        approved.insert(capability);
    }
    let plugin = f.load_approved(&installed, &approved);
    let answer = plugin.update(&f.script, run_event()).unwrap();
    assert!(matches!(answer.recv().unwrap(), Err(Error::Unapproved(_))));
}

#[test]
fn foreign_ext_is_visible_only_after_approval() {
    let mut f = Fixture::new();
    f.set_ext("hostile", "1");
    f.set_ext("pitch", "2");
    f.set_ext("secret", "3");
    let installed = f.runtime.inspect(&f.hostile("none"), Tier::ThirdParty);
    let installed = installed.unwrap();
    let seen = |approved: &BTreeSet<_>| {
        let plugin = f.load_approved(&installed, approved);
        let answer = plugin.render(&f.script, FIRST).unwrap().recv().unwrap();
        let tree = answer.unwrap();
        let ids = tree.nodes().iter().map(|node| node.id.clone());
        ids.filter(|id| id.starts_with("ext:")).collect::<Vec<_>>()
    };
    assert_eq!(seen(&BTreeSet::new()), ["ext:hostile"]);
    let all = &installed.manifest().capabilities;
    assert_eq!(seen(all), ["ext:hostile", "ext:pitch"]);
}

#[test]
fn requested_rows_arrive_in_script_order() {
    let f = Fixture::new();
    let plugin = f.load_hostile("none");
    let event = Event::SlotChanged {
        view: RowId(2).into(),
        slot: "slider".into(),
        value: SlotValue::Unset,
    };
    let answer = plugin.update(&f.script, event).unwrap();
    let reads = answer.recv().unwrap().unwrap().reads;
    let answer = plugin.update(&f.script, Event::Rows(reads[0])).unwrap();
    let edits = answer.recv().unwrap().unwrap().edits;
    let [Edit::Field(FieldEdit::SetExt { value, .. })] = &edits[..] else {
        panic!("{edits:?}");
    };
    assert_eq!(value.as_json(), "[1,2,3]");
}

#[test]
fn an_unused_plugin_costs_only_its_manifest() {
    let f = Fixture::new();
    let wasm = f.shipped("plain_speaker");
    f.runtime.inspect(&wasm, Tier::BuiltIn).unwrap();
    let code = cached_code(&f);
    fs::remove_file(&code).unwrap();

    let runtime = open(f.dir.path());
    let installed = runtime.inspect(&wasm, Tier::BuiltIn).unwrap();
    assert_eq!(installed.manifest().id.as_str(), "viiiv.plain-speaker");
    assert!(!code.exists());

    f.load_approved(&installed, &BTreeSet::new());
    assert!(code.exists());
}

#[test]
fn damaged_code_is_compiled_again() {
    let f = Fixture::new();
    let wasm = f.shipped("plain_speaker");
    let installed = f.runtime.inspect(&wasm, Tier::BuiltIn).unwrap();
    let code = cached_code(&f);
    let intact = fs::read(&code).unwrap();
    let mut flipped = intact.clone();
    flipped[intact.len() / 2] ^= 1;
    for damaged in [&flipped[..], &intact[..intact.len() / 2], b""] {
        fs::write(&code, damaged).unwrap();
        let plugin = f.load_approved(&installed, &BTreeSet::new());
        let tree = plugin.render(&f.script, FIRST).unwrap().recv().unwrap();
        assert!(matches!(
            tree.unwrap().nodes()[1].kind,
            UiKind::ToggleGroup(_)
        ));
        assert_ne!(fs::read(&code).unwrap(), damaged);
    }

    fs::remove_file(&code).unwrap();
    fs::write(&wasm, "replaced").unwrap();
    let folders = viiiv_plugin_host::Folders {
        project: f.dir.path().to_owned(),
        plugin_data: f.dir.path().to_owned(),
        work: f.dir.path().to_owned(),
    };
    let error = f
        .runtime
        .load(&installed, Grant::default(), folders, "script".into());
    assert!(matches!(error, Err(Error::InvalidComponent(_))));
}

#[test]
fn a_stored_manifest_that_breaks_the_rules_is_asked_for_again() {
    let f = Fixture::new();
    let wasm = f.hostile("none");
    let inspect = || f.runtime.inspect(&wasm, Tier::ThirdParty).unwrap();
    let original = inspect().manifest().clone();
    let stored = cached(&f, "json");
    let json = fs::read_to_string(&stored).unwrap();
    fs::write(&stored, json.replace("rustc", "cmd.exe.")).unwrap();
    assert_eq!(*inspect().manifest(), original);
}

#[test]
fn a_cache_that_cannot_be_written_does_not_stop_plugins() {
    let f = Fixture::new();
    let cache = f.dir.path().join("cache");
    fs::remove_dir_all(&cache).unwrap();
    fs::write(&cache, "").unwrap();
    let plugin = f.load(&f.shipped("plain_speaker"), Tier::BuiltIn);
    let tree = plugin.render(&f.script, FIRST).unwrap().recv().unwrap();
    assert!(tree.is_ok());
}

#[test]
fn calls_beyond_the_queue_are_turned_away_before_rows_are_read() {
    let f = Fixture::new();
    let plugin = f.load_hostile("loop");
    let answers: Vec<_> = (0..64).map(|_| plugin.render(&f.script, FIRST)).collect();
    let missing = RowId(u64::MAX);
    assert!(matches!(
        plugin.render(&f.script, missing),
        Err(Error::Busy)
    ));
    for answer in answers {
        assert!(answer.unwrap().recv().unwrap().is_err());
    }
    assert!(matches!(
        plugin.render(&f.script, missing),
        Err(Error::Core(_))
    ));
}

#[test]
fn rows_too_large_for_a_plugin_are_not_copied() {
    let mut f = Fixture::new();
    let plugin = f.load_hostile("none");
    f.set_ext("hostile", &format!("\"{}\"", "x".repeat(4 << 20)));
    let answer = plugin.render(&f.script, FIRST);
    assert!(matches!(answer, Err(Error::InputTooLarge)));
    let answer = plugin.render(&f.script, RowId(2)).unwrap();
    assert!(answer.recv().unwrap().is_ok());
}

fn cached_code(f: &Fixture) -> PathBuf {
    cached(f, "cwasm")
}

fn cached(f: &Fixture, extension: &str) -> PathBuf {
    let entries = fs::read_dir(f.dir.path().join("cache")).unwrap();
    let mut paths = entries.map(|entry| entry.unwrap().path());
    let is_wanted = |path: &PathBuf| path.extension().is_some_and(|e| e == extension);
    paths.find(is_wanted).unwrap()
}
