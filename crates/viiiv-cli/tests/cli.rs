use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;
use viiiv_core::{Durability, RowId, Script, Ver};
use viiiv_host::{Change, Claim, Desk, Role, ScriptKey, Session, take_commands};

const WAIT: Duration = Duration::from_secs(20);

struct Cli {
    dir: TempDir,
}

impl Cli {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self { dir }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_viiiv"));
        command.args(args).env("VIIIV_DATA_DIR", self.dir.path());
        command.env("LC_ALL", "C").stdin(Stdio::null());
        command
    }

    fn json(&self, args: &[&str]) -> Output {
        let args = [&["--json"], args].concat();
        self.command(&args).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        let output = self.json(args);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{args:?}: {error}");
        assert_eq!(error, "", "{args:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// The exit code and what is told on the standard error.
    fn fail(&self, args: &[&str]) -> (i32, Value) {
        let output = self.json(args);
        assert_eq!(output.stdout, b"", "{args:?}");
        let told = serde_json::from_slice(&output.stderr).unwrap();
        (output.status.code().unwrap(), told)
    }

    fn code(&self, args: &[&str]) -> i32 {
        self.fail(args).0
    }

    /// As `<id> <text>`.
    fn rows(&self, args: &[&str]) -> Vec<String> {
        let answer = self.ok(&[&["rows", "default"], args].concat());
        let rows = answer["rows"].as_array().unwrap().iter();
        rows.map(|row| format!("{} {}", row["id"], row["text"].as_str().unwrap()))
            .collect()
    }

    fn row(&self, id: &str) -> Value {
        self.ok(&["rows", "default", "--row", id, "--ext"])["rows"][0].clone()
    }

    fn script(&self) -> PathBuf {
        self.dir.path().join("projects/default/scripts/default")
    }

    /// The app without its windows.
    fn app(&self) -> Arc<Desk> {
        let claim = Claim::wait(self.dir.path());
        let desk = Arc::new(Desk::new(self.dir.path().to_owned()));
        take_commands(&desk, self.dir.path().to_owned(), claim);
        let deadline = Instant::now() + WAIT;
        while !self.dir.path().join("host.json").exists() {
            assert!(Instant::now() < deadline, "no command is taken");
            std::thread::sleep(Duration::from_millis(10));
        }
        desk
    }
}

#[test]
fn projects_and_scripts_are_made_and_listed() {
    let cli = Cli::new();
    assert_eq!(cli.ok(&["projects"])[0]["id"], "default");
    let made = cli.ok(&["create-project", "Radio"]);
    let id = made["id"].as_str().unwrap();
    let at = cli.ok(&["create", "one", "--project", "Radio"]);
    assert_eq!(at, json!({ "projectId": id, "scriptId": "one" }));
    cli.ok(&["add", "one", "Hello", "--project", id]);
    let scripts = cli.ok(&["scripts", "--project", id, "--search", "ell"]);
    let mut scripts = scripts.as_array().unwrap().iter();
    let one = scripts.find(|script| script["id"] == "one").unwrap();
    assert_eq!((&one["lines"], &one["found"]), (&json!(1), &json!("Hello")));

    assert_eq!(cli.code(&["scripts", "--project", "none"]), 3);
    assert_eq!(cli.code(&["create", "one", "--project", id]), 1, "taken");
    cli.ok(&["create-project", "Radio"]);
    assert_eq!(cli.code(&["scripts", "--project", "Radio"]), 1, "two of it");

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_str().unwrap();
    assert_eq!(cli.code(&["add-project", path]), 1, "not a project yet");
    let added = cli.ok(&["add-project", path, "--new"]);
    cli.ok(&["create", "two", "--project", added["id"].as_str().unwrap()]);
    assert!(folder.path().join("scripts/two").is_dir());
}

#[test]
fn rows_are_read_and_changed() {
    let cli = Cli::new();
    let added = cli.ok(&["add", "default", "one", "two", "three"]);
    assert_eq!(added["rows"], json!([1, 2, 3]));
    let section = ["add", "default", "Opening", "--section", "--after", "start"];
    cli.ok(&section);
    cli.ok(&["add", "default", "--after", "1", "--", "--dashes"]);
    let all = ["4 Opening", "1 one", "5 --dashes", "2 two", "3 three"];
    assert_eq!(cli.rows(&[]), all);
    assert_eq!(cli.rows(&["--from", "1", "--count", "2"]), all[1..3]);
    assert_eq!(cli.rows(&["--search", "t"]), all[3..]);
    assert_eq!(cli.rows(&["--kind", "section"]), all[..1]);
    assert_eq!(cli.rows(&["--row", "2", "--row", "1"]), ["1 one", "2 two"]);
    let found = cli.ok(&["rows", "default", "--search", "t", "--count", "1"]);
    assert_eq!(found["total"], 2);
    assert_eq!(found["rows"][0]["index"], 3);

    cli.ok(&["edit", "default", "1", "ONE"]);
    cli.ok(&["move", "default", "1", "4", "--after", "2"]);
    let moved = ["5 --dashes", "2 two", "4 Opening", "1 ONE", "3 three"];
    assert_eq!(cli.rows(&[]), moved, "they keep their order");
    cli.ok(&["move", "default", "5"]);
    cli.ok(&["duplicate", "default", "2"]);
    cli.ok(&["delete", "default", "4", "5"]);
    assert_eq!(cli.rows(&[]), ["2 two", "6 two", "1 ONE", "3 three"]);
    assert_eq!(cli.ok(&["replace", "default", "two", "2"])["count"], 2);
    cli.ok(&["merge", "default", "6", "2"]);
    assert_eq!(cli.rows(&[]), ["2 2 2", "1 ONE", "3 three"]);

    let time = ["time", "default", "1", "--start"];
    cli.ok(&[&time[..], &["500", "--end", "900"]].concat());
    assert_eq!(
        cli.row("1")["time"],
        json!({ "startMs": 500, "endMs": 900 })
    );
    assert_eq!(cli.code(&[&time[..], &["5", "--end", "1"]].concat()), 1);
    cli.ok(&["time", "default", "1"]);
    assert_eq!(cli.row("1").get("time"), None);

    cli.ok(&["ext", "default", "1", "note", r#"{"a": null}"#]);
    assert_eq!(cli.row("1")["ext"], json!({ "note": { "a": null } }));
    cli.ok(&["ext", "default", "1", "note"]);
    assert_eq!(cli.row("1")["ext"], json!({}));
}

#[test]
fn texts_come_from_the_standard_input_and_a_person_can_read_the_answer() {
    let cli = Cli::new();
    let pipe = |args: &[&str], text: &str| {
        let mut command = cli.command(args);
        let command = command.stdin(Stdio::piped()).stdout(Stdio::null());
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(text.as_bytes()).unwrap();
        drop(stdin);
        assert!(child.wait().unwrap().success());
    };
    pipe(&["add", "default", "-"], "一\n\n二\r\n");
    pipe(&["edit", "default", "2", "-"], "二\n行\n");
    assert_eq!(cli.rows(&[]), ["1 一", "2 二\n行"]);
    let show = |args: &[&str], language: &str| {
        let output = cli.command(args).env("LC_ALL", language).output().unwrap();
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
    };
    assert_eq!(show(&["rows", "default", "--row", "1"], "C"), "1\t一\n");
    assert!(show(&["projects"], "C").contains("name: Default Project"));
    assert!(show(&["projects"], "ja_JP.UTF-8").contains("name: 最初のプロジェクト"));
    let missing = show(&["edit", "default", "9", "x"], "ja_JP.UTF-8");
    assert_eq!(missing, "viiiv: この行はありません\n");
}

#[test]
fn a_whole_script_is_written_as_one_text() {
    let cli = Cli::new();
    cli.ok(&["add", "default", "one", "a: b  "]);
    cli.ok(&["speaker", "default", "a", "1"]);
    cli.ok(&["time", "default", "1", "--start", "5"]);
    let file = cli.dir.path().join("script.txt");
    let path = file.to_str().unwrap();
    let print = |language: &str| {
        let mut command = cli.command(&["text", "default"]);
        let output = command.env("LC_ALL", language).output().unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(print("C"), "Speaker A: one\n: a: b  \n");
    let apply = |text: &str, options: &[&str]| {
        fs::write(&file, text).unwrap();
        cli.ok(&[&["apply", "default", path], options].concat())
    };
    let shown = cli.ok(&["text", "default"]);
    let counts = |plan: &Value| {
        ["added", "changed", "removed", "moved"].map(|name| plan[name].as_u64().unwrap())
    };
    for language in ["C", "ja_JP.UTF-8"] {
        let plan = apply(&print(language), &[]);
        assert_eq!(counts(&plan), [0; 4], "{language}");
        assert_eq!(plan["ver"], shown["ver"]);
    }

    let text = "# Start\nSpeaker B: one\n| more\nlast";
    let plan = apply(text, &["--dry-run"]);
    assert_eq!(counts(&plan), [1, 2, 0, 0]);
    let changed = &plan["differences"][1];
    assert_eq!((&changed["line"], &changed["row"]), (&json!(2), &json!(1)));
    assert_eq!(cli.rows(&[]), ["1 one", "2 a: b  "], "nothing is done yet");
    let base = shown["ver"].to_string();
    apply(text, &["--base", &base]);
    assert_eq!(cli.rows(&[]), ["3 Start", "1 one\nmore", "2 last"]);
    assert_eq!(cli.row("1")["time"]["startMs"], 5);

    let again = ["apply", "default", path, "--base", &base];
    let (code, told) = cli.fail(&again);
    assert_eq!((code, &told["error"]), (4, &json!("conflict")));
    fs::write(&file, "last\nNobody: x\n#y").unwrap();
    for options in [&["--dry-run"][..], &[]] {
        let (code, told) = cli.fail(&[&again[..3], options].concat());
        assert_eq!((code, &told["error"]), (1, &json!("failed")));
        assert_eq!(told["lines"][0]["line"], 2);
        assert_eq!(told["lines"][1]["line"], 3);
    }
    assert_eq!(cli.rows(&[]).len(), 3);
    assert_eq!(cli.code(&["apply", "default", "/nowhere"]), 2);

    let mut command = cli.command(&["apply", "default", "-", "--json"]);
    let command = command.stdin(Stdio::piped()).stdout(Stdio::null());
    let mut child = command.spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"last\r\n").unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(cli.rows(&[]), ["2 last"]);

    for empty in ["", "\u{feff}\r\n \n"] {
        fs::write(&file, empty).unwrap();
        for options in [&["--dry-run"][..], &[]] {
            let (code, told) = cli.fail(&[&again[..3], options].concat());
            assert_eq!((code, &told["error"]), (2, &json!("usage")));
        }
    }
    // Nothing comes through the pipe.
    assert_eq!(cli.code(&["apply", "default", "-"]), 2);
    assert_eq!(cli.rows(&[]), ["2 last"]);
    cli.ok(&["apply", "default", path, "--allow-empty"]);
    assert!(cli.rows(&[]).is_empty());
}

#[test]
fn a_program_can_tell_failures_apart() {
    let cli = Cli::new();
    cli.ok(&["add", "default", "one"]);
    let (code, told) = cli.fail(&["edit", "default", "9", "x"]);
    assert_eq!((code, &told["error"]), (3, &json!("notFound")));
    assert_eq!(told["reason"]["en"], "this row does not exist");
    assert_eq!(cli.code(&["rows", "none"]), 3);
    assert_eq!(cli.code(&["delete", "default", "1", "9"]), 3);
    assert_eq!(cli.rows(&[]), ["1 one"], "none of them is deleted");
    let misuses: [&[&str]; 8] = [
        &["rows"],
        &["rows", "default", "--after", "1"],
        &["rows", "default", "more"],
        &["edit", "default", "x", "y"],
        &["panel", "default", "nowhere"],
        &["ext", "default", "1", "note", "{"],
        &["nothing"],
        &[],
    ];
    for misuse in misuses {
        let (code, told) = cli.fail(misuse);
        assert_eq!((code, &told["error"]), (2, &json!("usage")), "{misuse:?}");
    }
    assert!(cli.command(&["help"]).output().unwrap().status.success());

    let _open = Script::open(&cli.script(), Durability::ProcessCrash).unwrap();
    let (code, told) = cli.fail(&["add", "default", "two"]);
    assert_eq!((code, &told["error"]), (5, &json!("inUse")));
}

#[test]
fn plugins_are_listed_asked_and_export() {
    let cli = Cli::new();
    let plugins = cli.ok(&["plugins"]);
    let mut plugins = plugins.as_array().unwrap().iter();
    assert!(plugins.any(|plugin| plugin["id"] == "viiiv.subtitle"));

    cli.ok(&["add", "default", "Hello", "World"]);
    let speakers = cli.ok(&["speakers", "default", "--add", "Alice"]);
    let speakers = speakers["speakers"].as_array().unwrap();
    let alice = speakers.last().unwrap();
    assert_eq!(alice["name"], "Alice");
    let id = alice["id"].as_str().unwrap();
    cli.ok(&["speaker", "default", "Alice", "1", "2"]);
    cli.ok(&["add", "default", "Again", "--like", "1"]);
    for row in ["1", "2", "3"] {
        assert!(cli.row(row)["ext"].to_string().contains(id), "{row}");
    }
    cli.ok(&["speaker", "default", "-", "2"]);
    assert!(!cli.row("2")["ext"].to_string().contains(id));
    assert_eq!(cli.code(&["speaker", "default", "Bob", "1"]), 1);

    let timeline = ["default", "viiiv.timeline", "bottom-panel"];
    let position = ["position", "1500", "--parse"];
    cli.ok(&[&["set"], &timeline[..], &position].concat());
    cli.ok(&[&["act"], &timeline[..], &["start-here:2"]].concat());
    assert_eq!(cli.row("2")["time"]["startMs"], 1_500);
    let panel = cli.ok(&["panel", "default", "bottom-panel"]);
    assert_eq!(panel["plugins"][0]["plugin"], "viiiv.timeline");

    let subtitle = ["export", "default", "viiiv.subtitle"];
    assert_eq!(cli.code(&subtitle), 1, "rows have no time");
    for row in ["1", "2", "3"] {
        cli.ok(&["time", "default", row, "--start", "0", "--end", "900"]);
    }
    let exported = cli.ok(&subtitle);
    let file = fs::read_to_string(exported["file"].as_str().unwrap()).unwrap();
    assert!(file.contains("World"), "{file}");
    let audio = ["export", "default", "viiiv.audio-export"];
    assert_eq!(cli.code(&audio), 1, "a person has to approve it first");
    assert_eq!(cli.code(&["check", "default"]), 1, "no plugin checks");
    assert_eq!(cli.ok(&["voices", "default", "--make"])["missing"], 0);
    assert_eq!(cli.ok(&["notes", "default", "issues"])["notes"], json!([]));
    assert_eq!(cli.code(&["accept", "default", "1", "1"]), 4);
    assert_eq!(cli.code(&["dismiss", "default", "1", "1"]), 4);
}

#[test]
fn the_app_does_the_work_while_it_runs() {
    let cli = Cli::new();
    cli.ok(&["add", "default", "before"]);
    let desk = cli.app();
    let seat = desk.seat(&ScriptKey::default()).unwrap();
    let (sender, changes) = mpsc::channel();
    let _place = seat.join("window", 0, "test", Role::Owner, move |change| {
        if matches!(change, Change::Content { by: Some(_) }) {
            let _ = sender.send(());
        }
    });
    let ver = cli.ok(&["rows", "default"])["ver"].to_string();
    cli.ok(&["edit", "default", "1", "by a command"]);
    changes.recv_timeout(WAIT).unwrap();
    let shown = seat.with(|session| session.row(RowId(1))).unwrap();
    assert_eq!(&*shown.unwrap().text, "by a command");

    let person = "window".to_owned().into();
    let edit = |session: &mut Session| session.set_text(&person, RowId(1), "by hand", Ver::MAX);
    seat.edit(&person, edit).unwrap();
    let (code, told) = cli.fail(&["edit", "default", "1", "again", "--base", &ver]);
    assert_eq!((code, &told["error"]), (4, &json!("conflict")));
    assert_eq!(cli.rows(&[]), ["1 by hand"]);
}

#[test]
fn only_who_can_read_the_folder_of_the_app_may_command_it() {
    let cli = Cli::new();
    let _desk = cli.app();
    let file = cli.dir.path().join("host.json");
    let address: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let port = address["port"].as_u64().unwrap().try_into().unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    stream.write_all(b"wrong\n\"projects\"\n").unwrap();
    let mut answer = Vec::new();
    // It may be closed before everything was read.
    let _ = stream.read_to_end(&mut answer);
    assert_eq!(answer, b"");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }
}

#[test]
fn commands_at_the_same_time_wait_for_each_other() {
    let cli = Cli::new();
    cli.ok(&["projects"]);
    // What an app that was killed leaves behind.
    let left = r#"{"port":1,"token":"old"}"#;
    fs::write(cli.dir.path().join("host.json"), left).unwrap();
    let mut children = Vec::new();
    for text in ["a", "b", "c", "d"] {
        let mut command = cli.command(&["add", "default", text]);
        children.push(command.stdout(Stdio::null()).spawn().unwrap());
    }
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    assert_eq!(cli.rows(&[]).len(), 4);
    let file = fs::read_to_string(cli.script().join("script.jsonl")).unwrap();
    assert_eq!(file.lines().count(), 5, "others can read it at once");
}
