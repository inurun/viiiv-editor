mod common;

use common::*;
use viiiv_plugin_check::check;
use viiiv_plugin_host::{Text, Tier, UiKind, View};

#[test]
fn shipped_plugins_conform() {
    let f = Fixture::new();
    for (wasm, tier) in [
        (f.shipped("aivoice2"), Tier::Official),
        (f.shipped("audio_export"), Tier::BuiltIn),
        (f.shipped("cloud_check"), Tier::Official),
        (f.shipped("cloud_prosody"), Tier::Official),
        (f.shipped("plain_speaker"), Tier::BuiltIn),
        (f.shipped("subtitle"), Tier::BuiltIn),
        (f.shipped("templates"), Tier::BuiltIn),
        (f.shipped("timeline"), Tier::BuiltIn),
        (f.shipped("coeiroink"), Tier::Official),
        (f.shipped("voicepeak"), Tier::Official),
        (f.shipped("voicevox"), Tier::Official),
        (f.shipped("voisona"), Tier::Official),
        (f.shipped("my_plugin"), Tier::ThirdParty),
        (f.hostile("none"), Tier::ThirdParty),
    ] {
        let report = check(&wasm, tier).unwrap();
        let violations: Vec<_> = report.violations.iter().map(ToString::to_string).collect();
        assert_eq!(violations, [""; 0], "{}", wasm.display());
        assert!(report.calls > 40);
    }
}

/// Names of products and formats, which every language writes like this.
const NAMES: [&str; 4] = ["VOICEVOX", "WAV", "SRT", "VTT"];

/// The script of the fixture has no Latin letters, so a plain text with some was written by the plugin.
fn is_in_every_language(text: &Text) -> bool {
    match text {
        Text::Plain(text) => {
            let left = NAMES
                .iter()
                .fold(text.clone(), |text, name| text.replace(name, ""));
            !left.contains(|c: char| c.is_ascii_alphabetic())
        }
        Text::Translated(texts) => ["en", "ja"].iter().all(|it| texts.contains_key(*it)),
    }
}

#[test]
fn shipped_plugins_speak_every_language() {
    let f = Fixture::new();
    for (name, tier) in [
        ("aivoice2", Tier::Official),
        ("audio_export", Tier::BuiltIn),
        ("cloud_check", Tier::Official),
        ("cloud_prosody", Tier::Official),
        ("plain_speaker", Tier::BuiltIn),
        ("subtitle", Tier::BuiltIn),
        ("templates", Tier::BuiltIn),
        ("timeline", Tier::BuiltIn),
        ("coeiroink", Tier::Official),
        ("voicepeak", Tier::Official),
        ("voicevox", Tier::Official),
        ("voisona", Tier::Official),
    ] {
        let plugin = f.load(&f.shipped(name), tier);
        let manifest = plugin.manifest();
        let shortcuts = manifest.shortcuts.iter();
        let mut texts: Vec<Text> = shortcuts
            .flat_map(|it| [Some(it.title.clone()), it.description.clone()])
            .flatten()
            .collect();
        for surface in manifest.surfaces.clone() {
            for row in [None, Some(FIRST)] {
                let Ok(answer) = plugin.render(&f.script, View { surface, row }) else {
                    continue;
                };
                for node in answer.recv().unwrap().unwrap().nodes() {
                    match node.kind.clone() {
                        UiKind::Text { text } => texts.push(text),
                        UiKind::Button { label, .. } => texts.push(label),
                        UiKind::Switch(switch) => texts.push(switch.label),
                        UiKind::Audio(audio) => texts.push(audio.label),
                        UiKind::TextField(field) => {
                            texts.extend([field.label, field.placeholder]);
                        }
                        UiKind::Select(select) => {
                            texts.extend(select.options.into_iter().map(|it| it.label));
                        }
                        UiKind::ToggleGroup(group) => {
                            texts.push(group.label);
                            texts.extend(group.options.into_iter().map(|it| it.label));
                        }
                        _ => {}
                    }
                }
            }
        }
        assert!(
            texts.iter().any(|it| it.get("en") != it.get("ja")),
            "{name}"
        );
        for text in texts {
            assert!(is_in_every_language(&text), "{name}: {text:?}");
        }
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
        ("no-english", "Text"),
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
