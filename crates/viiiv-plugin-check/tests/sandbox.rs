mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use common::*;
use viiiv_core::RowId;
use viiiv_plugin_host::{Error, Event, Failure, Reply, SlotValue, Tier, UiKind};

fn run_event() -> Event {
    Event::Action {
        row: FIRST,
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
    for flaw in ["claims-built-in", "shell"] {
        assert!(matches!(inspect(flaw), Err(Error::InvalidManifest(_))));
    }

    let importing = f.dir.path().join("importing.wasm");
    let component = br#"(component (import "read-file" (func)))"#;
    fs::write(&importing, component).unwrap();
    let error = f.runtime.inspect(&importing, Tier::ThirdParty);
    assert!(matches!(error, Err(Error::InvalidComponent(_))));
}

#[test]
fn a_reply_is_taken_entirely_or_not_at_all() {
    let f = Fixture::new();
    for flaw in ["undeclared", "bad-json"] {
        assert!(matches!(update(&f, flaw), Err(Error::InvalidRequest(_))));
    }
    assert!(matches!(update(&f, "none"), Err(Error::Unapproved(_))));
}

#[test]
fn an_approved_command_runs_only_as_declared() {
    let f = Fixture::new();
    fs::write(f.dir.path().join("voice.rs"), "").unwrap();
    let run = |flaw: &str| {
        let installed = f.runtime.inspect(&f.hostile(flaw), Tier::ThirdParty);
        let installed = installed.unwrap();
        let approved = &installed.manifest().capabilities;
        let plugin = f.load_approved(&installed, approved);
        let answer = plugin.update(&f.script, run_event()).unwrap();
        answer.recv().unwrap()
    };
    for flaw in ["escape", "bad-choice"] {
        assert!(matches!(run(flaw), Err(Error::InvalidRequest(_))));
    }
    let reply = run("none").unwrap();
    let output = reply.jobs[0].run(Duration::from_secs(30)).unwrap();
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
        row: RowId(2),
        slot: "slider".into(),
        value: SlotValue::Unset,
    };
    let answer = plugin.update(&f.script, event).unwrap();
    let reads = answer.recv().unwrap().unwrap().reads;
    let answer = plugin.update(&f.script, Event::Rows(reads[0])).unwrap();
    let writes = answer.recv().unwrap().unwrap().writes;
    assert_eq!(writes[0].value.as_ref().unwrap().as_json(), "[1,2,3]");
}

#[test]
fn an_unused_plugin_costs_only_its_manifest() {
    let f = Fixture::new();
    let wasm = f.plain_speaker();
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
    let wasm = f.plain_speaker();
    let installed = f.runtime.inspect(&wasm, Tier::BuiltIn).unwrap();
    let code = cached_code(&f);
    let intact = fs::read(&code).unwrap();
    let mut flipped = intact.clone();
    flipped[intact.len() / 2] ^= 1;
    for damaged in [&flipped[..], &intact[..intact.len() / 2], b""] {
        fs::write(&code, damaged).unwrap();
        let plugin = f.load_approved(&installed, &BTreeSet::new());
        let tree = plugin.render(&f.script, FIRST).unwrap().recv().unwrap();
        assert!(matches!(tree.unwrap().nodes()[1].kind, UiKind::Text { .. }));
        assert_ne!(fs::read(&code).unwrap(), damaged);
    }

    fs::remove_file(&code).unwrap();
    fs::write(&wasm, "replaced").unwrap();
    let folders = viiiv_plugin_host::Folders {
        project: f.dir.path().to_owned(),
        plugin_data: f.dir.path().to_owned(),
    };
    let error = f.runtime.load(&installed, &BTreeSet::new(), folders);
    assert!(matches!(error, Err(Error::InvalidComponent(_))));
}

fn cached_code(f: &Fixture) -> PathBuf {
    let entries = fs::read_dir(f.dir.path().join("cache")).unwrap();
    let mut paths = entries.map(|entry| entry.unwrap().path());
    let is_code = |path: &PathBuf| path.extension().is_some_and(|e| e == "cwasm");
    paths.find(is_code).unwrap()
}
