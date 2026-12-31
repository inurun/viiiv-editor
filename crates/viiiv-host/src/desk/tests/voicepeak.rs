use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use super::engines::{COEIROINK, PICKER, SETTINGS, VOICEVOX, coeiroink, sound, voicevox};
use super::*;

const VOICEPEAK: &str = "viiiv.voicepeak";
const FEMALE: &str = "Japanese Female 1";
/// Refuses to run twice at once and crashes on what it does not know, like the app.
/// It also crashes the first time that it reads `落ちる`, and always for `壊れる`.
const CLI: &str = r#"#!/bin/sh
here=${0%/*}
mkdir "$here/running" || { echo twice >> "$here/log"; exit 1; }
trap 'rmdir "$here/running"' EXIT
crash() { rmdir "$here/running"; kill -SEGV $$; }
for arg in "$@"; do echo "$arg" >> "$here/log"; done
case $1 in
--list-narrator) echo 'Japanese Female 1'; echo 'Kasane Teto'; exit;;
'--list-emotion=Japanese Female 1') echo happy; echo sad; exit;;
'--list-emotion=Kasane Teto') echo teto-sweet; exit;;
esac
for out in "$@"; do :; done
case "$*" in
*落ちる*) [ -e "$here/crashed" ] || { touch "$here/crashed"; echo half > "$out"; crash; };;
*壊れる*) echo half > "$out"; crash;;
esac
cp "$here/sound.wav" "$out"
"#;

/// The app of the PC, as far as the plugin can tell.
struct Cli {
    dir: tempfile::TempDir,
}

impl Cli {
    fn new() -> Self {
        let cli = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::write(cli.path(), CLI).unwrap();
        fs::set_permissions(cli.path(), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(cli.dir.path().join("sound.wav"), sound(48_000, 4_000)).unwrap();
        cli
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("voicepeak")
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.path().join("log")).unwrap_or_default()
    }

    /// How often it was asked for a sound.
    fn spoken(&self) -> usize {
        self.log().matches("--say=").count()
    }
}

impl Client {
    fn with_voicepeak(&self, cli: &Cli) -> Self {
        let client = self.using(VOICEPEAK);
        client.install();
        client.approve();
        client.choose_program(cli.path().to_str()).unwrap();
        client.press(PICKER, "speakers").unwrap();
        client.settle(PICKER);
        client.add_speaker("f", &json!({ VOICEPEAK: FEMALE }));
        client
    }

    fn choose_program(&self, path: Option<&str>) -> Reported<()> {
        self.desk.decide(&self.plugin, |settings, manifest| {
            settings.set_program(manifest, "voicepeak", path)
        })
    }

    /// Why the last job of the row failed.
    fn failure(&self, row: RowId) -> String {
        self.press(row, "synthesize").unwrap();
        self.settle(row);
        let error = self.panel(row)["error"]["en"].clone();
        error.as_str().unwrap().to_owned()
    }
}

fn count(folder: PathBuf) -> usize {
    fs::read_dir(folder).map_or(0, Iterator::count)
}

#[test]
fn voicepeak_lists_its_voices_and_speaks_after_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Cli::new();
    let client = Client::start(dir.path()).with_voicepeak(&cli);
    let voice = client.node(PICKER, "text");
    assert_eq!(voice["id"], format!("voice:{FEMALE}"));

    let text = "-o /tmp/x; $(id) \"落ちる\"";
    let row = client.line_of("f", text);
    let sad = SlotValue::Number(40.0);
    client.set(row, "emotion:sad", sad).unwrap();
    let speed = SlotValue::Number(120.0);
    client.set(SETTINGS, "speed", speed).unwrap();
    client.press(row, "synthesize").unwrap();
    client.settle(row);
    assert_eq!(client.panel(row)["error"], Value::Null);
    assert_eq!(client.sound(row), sound(48_000, 4_000));
    let log = cli.log();
    let run = format!(
        "--say={text}\n--narrator={FEMALE}\n--emotion=sad=40\n--speed=120\n--pitch=0\n--out\n"
    );
    assert_eq!(log.matches(&run).count(), 2, "{log}");
    let work = dir.path().join("plugins/work");
    assert!(log.contains(&*work.to_string_lossy()), "{log}");
    assert_eq!(count(work), 0);

    client.press(row, "synthesize").unwrap();
    client.settle(row);
    assert_eq!(cli.spoken(), 2, "it is there already");
}

#[test]
fn what_voicepeak_cannot_say_fails_with_a_reason_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Cli::new();
    let client = Client::start(dir.path()).with_voicepeak(&cli);
    let artifacts = || {
        dir.path()
            .join("projects/default/artifacts")
            .join(VOICEPEAK)
    };
    let refused = |row: RowId| {
        let refused = client.press(row, "synthesize").unwrap_err();
        refused.get("en").to_owned()
    };
    let long = client.line_of("f", &"あ".repeat(141));
    assert!(refused(long).contains("140 characters"));
    client.add_speaker("g", &json!({ VOICEPEAK: "Gone" }));
    let gone = client.line_of("g", "花");
    assert!(refused(gone).contains("“Gone”"));
    assert_eq!(cli.spoken(), 0, "it would crash");

    let broken = client.line_of("f", "壊れる");
    let reason = client.failure(broken);
    assert!(reason.contains("signal"), "{reason}");
    assert_eq!(cli.spoken(), 3);
    assert_eq!(count(dir.path().join("plugins/work")), 0);
    let made = count_files(&artifacts());
    assert_eq!(made, 0, "half of a sound is none");
}

fn count_files(folder: &Path) -> usize {
    let parent = fs::read_dir(folder.parent().unwrap()).into_iter().flatten();
    // Those of a chosen program are next to those of the declared one.
    parent.map(|folder| count(folder.unwrap().path())).sum()
}

#[test]
fn voicepeak_runs_only_once_approved_and_only_as_a_program_that_a_person_chose() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Cli::new();
    let client = Client::start(dir.path()).with_voicepeak(&cli);
    let row = client.line_of("f", "花");
    let chosen = || client.view()["programs"][0]["chosen"].clone();
    assert_eq!(chosen(), json!(cli.path()));
    for bad in ["/bin/sh", "/usr/bin/env", "voicepeak", "/missing/voicepeak"] {
        assert!(client.choose_program(Some(bad)).is_err(), "{bad}");
    }
    assert_eq!(chosen(), json!(cli.path()));

    let revoke = |settings: &mut Settings, manifest: &Manifest| settings.revoke(manifest);
    client.desk.decide(&client.plugin, revoke).unwrap();
    assert!(client.press(row, "synthesize").is_err());
    assert_eq!(cli.spoken(), 0);
    client.approve();

    fs::remove_file(cli.path()).unwrap();
    let reason = client.failure(row);
    assert!(reason.contains("not on this PC"), "{reason}");
}

#[test]
fn lines_that_wait_for_voicepeak_are_not_spoken_once_access_is_revoked() {
    let dir = tempfile::tempdir().unwrap();
    let cli = Cli::new();
    let client = Client::start(dir.path()).with_voicepeak(&cli);
    // The first one is tried again, so the others wait for longer than this test takes to revoke.
    for text in ["壊れる", "二", "三"] {
        let row = client.line_of("f", text);
        client.press(row, "synthesize").unwrap();
    }
    while cli.spoken() == 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
    let revoke = |settings: &mut Settings, manifest: &Manifest| settings.revoke(manifest);
    client.desk.decide(&client.plugin, revoke).unwrap();
    std::thread::sleep(Duration::from_millis(2_500));
    assert_eq!(cli.spoken(), 1);
}

#[test]
fn lines_of_voicepeak_are_made_one_by_one_and_exported_with_other_engines() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let engines = [voicevox(), coeiroink()];
    client.with_engine(VOICEVOX, "engine", &engines[0]);
    client.with_engine(COEIROINK, "engine", &engines[1]);
    let cli = Cli::new();
    let female = client.with_voicepeak(&cli);
    client.add_speaker("z", &json!({ VOICEVOX: "3" }));
    client.add_speaker("t", &json!({ COEIROINK: "u:0" }));
    let lines = [
        ("f", "ピーク"),
        ("z", "ずんだ"),
        ("t", "つくよみ"),
        ("f", "もう一度"),
    ];
    let rows = lines.map(|(speaker, text)| client.line_of(speaker, text));
    let voices = client.make_all();
    assert_eq!(
        (&voices["missing"], &voices["failed"]),
        (&json!(0), &Value::Null)
    );
    assert_eq!(cli.spoken(), 2);
    assert!(!cli.log().contains("twice"));
    let heard = client.seat.heard(Some(rows[0]), 0).unwrap().line.unwrap();
    assert_eq!(heard.voice.unwrap().plugin, female.plugin);

    let export = client.using("viiiv.audio-export");
    export.approve();
    let target = View {
        surface: Surface::ExportTarget,
        row: None,
    };
    let rate = SlotValue::Text("48000".to_owned());
    export.set(target, "rate", rate).unwrap();
    export.press(target, "export").unwrap();
    export.settle(target);
    assert_eq!(export.panel(target)["error"], Value::Null);
    let file = fs::read(dir.path().join("projects/default/exports/default.wav")).unwrap();
    let samples = file[WAV_HEAD_BYTES..].chunks_exact(2);
    let samples: Vec<_> = samples
        .map(|it| i16::from_le_bytes([it[0], it[1]]))
        .collect();
    // The middle of each sound of 100 ms, with gaps of 300 ms.
    for (ms, level) in [(50, 4_000), (450, 1_000), (850, 2_000), (1_250, 4_000)] {
        let sample = samples[ms * 48];
        assert!((sample - level).abs() <= 1, "{ms} {sample}");
    }
}

/// Needs VOICEPEAK with a voice on this PC, so it runs only when asked for.
#[test]
#[ignore = "needs VOICEPEAK"]
fn the_real_voicepeak_lists_its_voices_and_speaks() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path()).using(VOICEPEAK);
    client.install();
    client.approve();
    client.press(PICKER, "speakers").unwrap();
    client.settle(PICKER);
    assert_eq!(client.panel(PICKER)["error"], Value::Null);
    let voice = client.node(PICKER, "text")["id"].clone();
    let narrator = voice.as_str().unwrap().strip_prefix("voice:").unwrap();
    client.add_speaker("p", &json!({ VOICEPEAK: narrator }));
    for text in ["--help と言いました。", "二つ目の行です。"] {
        client.line_of("p", text);
    }
    let voices = client.make_all();
    assert_eq!(voices["failed"], Value::Null);
    assert!(voices["lengthMs"].as_u64().unwrap() > 1_000, "{voices}");
}
