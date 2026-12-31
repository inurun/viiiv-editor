use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use super::engines::{COEIROINK, PICKER, SETTINGS, VOICEVOX, coeiroink, sound, voicevox};
use super::*;

const AIVOICE2: &str = "viiiv.aivoice2";
const AOI: &str = "琴葉 葵";
/// Fails with the exit status in `fails`, or else answers like the real one.
const HELPER: &str = r#"#!/bin/sh
here=${0%/*}
mkdir "$here/running" || { echo twice >> "$here/log"; exit 1; }
trap 'rmdir "$here/running"' EXIT
for arg in "$@"; do echo "$arg" >> "$here/log"; done
[ -e "$here/fails" ] && exit "$(cat "$here/fails")"
if [ "$1" = list ]; then
  echo '[{"name":"琴葉 茜","styles":["ドヤる"]},{"name":"琴葉 葵","styles":["煽る","慰め"]}]'
  exit
fi
for out in "$@"; do :; done
cp "$here/sound.wav" "$out"
"#;

/// The helper, without the app that it operates.
struct Helper {
    dir: tempfile::TempDir,
}

impl Helper {
    fn new() -> Self {
        let helper = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::write(helper.path(), HELPER).unwrap();
        fs::set_permissions(helper.path(), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(helper.dir.path().join("sound.wav"), sound(48_000, 4_000)).unwrap();
        helper
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("viiiv-aivoice2")
    }

    fn fail(&self, code: u8) {
        fs::write(self.dir.path().join("fails"), code.to_string()).unwrap();
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.path().join("log")).unwrap_or_default()
    }

    /// How often it was asked for a sound.
    fn spoken(&self) -> usize {
        self.log().matches("--text=").count()
    }
}

impl Client {
    fn with_aivoice2(&self, helper: &Helper) -> Self {
        let client = self.using(AIVOICE2);
        client.install();
        client.approve();
        let choose = |settings: &mut Settings, manifest: &Manifest| {
            settings.set_program(manifest, "viiiv-aivoice2", helper.path().to_str())
        };
        client.desk.decide(&client.plugin, choose).unwrap();
        client.press(PICKER, "speakers").unwrap();
        client.settle(PICKER);
        client.add_speaker("i", &json!({ AIVOICE2: AOI }));
        client
    }
}

#[test]
fn aivoice2_lists_its_characters_and_speaks_with_what_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let helper = Helper::new();
    let client = Client::start(dir.path()).with_aivoice2(&helper);
    assert_eq!(client.node(PICKER, "text")["id"], "voice:琴葉 茜");

    let row = client.line_of("i", "--out=/x; $(id)");
    let comfort = SlotValue::Number(0.4);
    client.set(row, "style:慰め", comfort).unwrap();
    let speed = SlotValue::Number(1.5);
    client.set(SETTINGS, "speed", speed).unwrap();
    client.press(row, "synthesize").unwrap();
    client.settle(row);
    assert_eq!(client.panel(row)["error"], Value::Null);
    assert_eq!(client.sound(row), sound(48_000, 4_000));
    let run = format!(
        "speak\n--text=--out=/x; $(id)\n--character={AOI}\n--speed=1.5\n--styles={{\"慰め\":0.4}}\n--position=2\n--out\n"
    );
    let log = helper.log();
    assert!(log.contains(&run), "{log}");

    client.press(row, "synthesize").unwrap();
    client.settle(row);
    assert_eq!(helper.spoken(), 1, "it is there already");
}

#[test]
fn a_person_reads_why_aivoice2_cannot_be_operated() {
    let dir = tempfile::tempdir().unwrap();
    let helper = Helper::new();
    let client = Client::start(dir.path()).with_aivoice2(&helper);
    let row = client.line_of("i", "花");
    for (code, en, ja) in [
        (10, "only on a Mac", "Mac でだけ"),
        (11, "not running", "起動していません"),
        (12, "Accessibility", "アクセシビリティ"),
        (13, "locked", "ロックされています"),
        (14, "another desktop", "別のデスクトップ"),
        (15, "unsaved", "保存していない"),
        (18, "naming rule", "ファイル命名規則"),
        (99, "exit status: 99", "exit status: 99"),
    ] {
        helper.fail(code);
        for (view, action) in [(View::from(row), "synthesize"), (PICKER, "speakers")] {
            client.press(view, action).unwrap();
            client.settle(view);
            let error = client.panel(view)["error"].clone();
            let has = |language: &str, part: &str| error[language].as_str().unwrap().contains(part);
            assert!(has("en", en) && has("ja", ja), "{code} {error}");
        }
    }
    let voices = client.make_all();
    assert_eq!(voices["failed"]["count"], 1);
    let voice = client.node(PICKER, "text")["id"].clone();
    assert_eq!(voice, "voice:琴葉 茜", "the known characters stay");
    fs::remove_file(helper.path()).unwrap();
    client.press(row, "synthesize").unwrap();
    client.settle(row);
    let error = client.panel(row)["error"]["en"].clone();
    assert!(
        error.as_str().unwrap().contains("not on this PC"),
        "{error}"
    );
}

#[test]
fn lines_of_aivoice2_are_made_one_by_one_and_exported_with_other_engines() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::start(dir.path());
    let engines = [voicevox(), coeiroink()];
    client.with_engine(VOICEVOX, "engine", &engines[0]);
    client.with_engine(COEIROINK, "engine", &engines[1]);
    let helper = Helper::new();
    let aoi = client.with_aivoice2(&helper);
    client.add_speaker("z", &json!({ VOICEVOX: "3" }));
    client.add_speaker("t", &json!({ COEIROINK: "u:0" }));
    let lines = [
        ("i", "ボイス"),
        ("z", "ずんだ"),
        ("t", "つくよみ"),
        ("i", "もう一度"),
    ];
    let rows = lines.map(|(speaker, text)| client.line_of(speaker, text));
    let voices = client.make_all();
    assert_eq!(
        (&voices["missing"], &voices["failed"]),
        (&json!(0), &Value::Null)
    );
    assert_eq!(helper.spoken(), 2);
    assert!(!helper.log().contains("twice"));
    let heard = client.seat.heard(Some(rows[0]), 0).unwrap().line.unwrap();
    assert_eq!(heard.voice.unwrap().plugin, aoi.plugin);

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
    // The middle of each sound of 100 ms, with gaps of 300 ms.
    for (ms, level) in [(50, 4_000), (450, 1_000), (850, 2_000), (1_250, 4_000)] {
        let at = WAV_HEAD_BYTES + ms * 48 * 2;
        let sample = i16::from_le_bytes([file[at], file[at + 1]]);
        assert!((sample - level).abs() <= 1, "{ms} {sample}");
    }
}
