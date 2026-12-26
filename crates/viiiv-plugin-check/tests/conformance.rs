mod common;

use common::*;
use viiiv_plugin_check::check;
use viiiv_plugin_host::Tier;

#[test]
fn shipped_plugins_conform() {
    let f = Fixture::new();
    for (wasm, tier) in [
        (f.plain_speaker(), Tier::BuiltIn),
        (f.template(), Tier::ThirdParty),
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
        ("missing-row", "does not exist"),
        ("many-writes", "too many writes"),
        ("many-reads", "too many rows"),
        ("all-rows", "too many rows"),
    ] {
        let report = check(&f.hostile(flaw), Tier::ThirdParty).unwrap();
        let violations: Vec<_> = report.violations.iter().map(ToString::to_string).collect();
        assert!(!violations.is_empty(), "{flaw}");
        for violation in violations {
            assert!(violation.contains(expected), "{flaw}: {violation}");
        }
    }
    for flaw in ["describe-loop", "claims-built-in", "shell"] {
        assert!(check(&f.hostile(flaw), Tier::ThirdParty).is_err(), "{flaw}");
    }
}
