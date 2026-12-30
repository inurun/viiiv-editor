mod common;

use common::*;
use viiiv_plugin_check::check;
use viiiv_plugin_host::Tier;

#[test]
fn shipped_plugins_conform() {
    let f = Fixture::new();
    for (wasm, tier) in [
        (f.shipped("audio_export"), Tier::BuiltIn),
        (f.shipped("cloud_check"), Tier::Official),
        (f.shipped("cloud_prosody"), Tier::Official),
        (f.shipped("plain_speaker"), Tier::BuiltIn),
        (f.shipped("subtitle"), Tier::BuiltIn),
        (f.shipped("templates"), Tier::BuiltIn),
        (f.shipped("timeline"), Tier::BuiltIn),
        (f.shipped("voicevox"), Tier::Official),
        (f.shipped("my_plugin"), Tier::ThirdParty),
        (f.hostile("none"), Tier::ThirdParty),
    ] {
        let report = check(&wasm, tier).unwrap();
        let violations: Vec<_> = report.violations.iter().map(ToString::to_string).collect();
        assert_eq!(violations, [""; 0], "{}", wasm.display());
        assert!(report.calls > 40);
    }
}

#[test]
fn every_flaw_is_reported() {
    let f = Fixture::new();
    for (flaw, expected) in [
        ("loop", "time limit"),
        ("trap", "crashed"),
        ("memory", "memory limit"),
        ("huge", "too much"),
        ("orphan", "Orphan"),
        ("cycle", "Cycle"),
        ("crowd", "Size"),
        ("undeclared", "not declared"),
        ("bad-json", "invalid request"),
        ("missing-row", "did not come with"),
        ("foreign-job", "did not come with"),
        ("bad-choice", "arguments of command"),
        ("escape", "arguments of command"),
        ("other-server", "not declared"),
        ("other-route", "not declared"),
        ("much-data", "too much data"),
        ("bars", "Items"),
        ("bad-artifact", "Artifact"),
        ("many-writes", "too many writes"),
        ("many-reads", "too many rows"),
        ("all-rows", "too many rows"),
        ("many-rows", "too many new rows"),
        ("backwards", "cannot end"),
        ("foreign-place", "did not come with"),
        ("settings", "not declared"),
        ("stray-part", "one part"),
        ("no-part", "one part"),
        ("two-parts", "one part"),
        ("early-head", "head before"),
        ("foreign-voice", "voice of row"),
        ("stray-skip", "only a check"),
        ("stray-write", "a check takes"),
        ("script-write", "a check takes"),
        ("foreign-write", "did not come with"),
        ("foreign-note", "did not come with"),
        ("far-note", "range 0 to"),
        ("hidden-note", "category"),
        ("many-notes", "too many notes"),
        ("row-check", "did not come with"),
        ("empty-check", "no lines"),
        ("other-cloud", "not declared"),
        ("export-row", "export of"),
        ("export-escape", "export of"),
    ] {
        let report = check(&f.hostile(flaw), Tier::ThirdParty).unwrap();
        let violations: Vec<_> = report.violations.iter().map(ToString::to_string).collect();
        assert!(!violations.is_empty(), "{flaw}");
        for violation in violations {
            assert!(violation.contains(expected), "{flaw}: {violation}");
        }
    }
    for flaw in [
        "describe-loop",
        "claims-built-in",
        "official-id",
        "foreign-server",
        "cloud",
        "shell",
        "foreign-shortcut",
    ] {
        assert!(check(&f.hostile(flaw), Tier::ThirdParty).is_err(), "{flaw}");
    }
}
