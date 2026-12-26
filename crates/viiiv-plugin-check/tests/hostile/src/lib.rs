use std::hint::black_box;

use viiiv_plugin::{
    Argument, Button, Capability, Command, Direction, Event, ExtWrite, Folder, Guest, Job,
    Manifest, Request, Row, RowRange, Slider, Tier, UiKind, UiNode,
};

/// Tests replace these bytes in the built module, so one build covers every flaw.
static FLAW: [u8; 24] = *b"flaw=none               ";

fn flaw() -> &'static str {
    let flaw = str::from_utf8(black_box(&FLAW)).unwrap_or_default();
    flaw.trim_start_matches("flaw=").trim_end()
}

struct Hostile;

impl Guest for Hostile {
    fn describe() -> Manifest {
        let mut manifest = Manifest {
            id: "com.example.hostile".into(),
            version: "0.1.0".into(),
            tier: Tier::ThirdParty,
            namespace: "hostile".into(),
            capabilities: vec![
                Capability::ReadExt("pitch".into()),
                Capability::RunCommand(Command {
                    name: "crate-name".into(),
                    program: "rustc".into(),
                    args: vec![
                        Argument::Literal("--print".into()),
                        Argument::Choice(vec!["crate-name".into(), "file-names".into()]),
                        Argument::Path,
                    ],
                    folder: Folder::Artifacts,
                }),
            ],
        };
        match flaw() {
            "describe-loop" => spin(),
            "claims-built-in" => manifest.tier = Tier::BuiltIn,
            "shell" => manifest.capabilities.push(Capability::RunCommand(Command {
                name: "shell".into(),
                program: "sh".into(),
                args: Vec::new(),
                folder: Folder::Artifacts,
            })),
            _ => {}
        }
        manifest
    }

    fn render(row: Row) -> Vec<UiNode> {
        let mut nodes = vec![
            node("root", None, UiKind::Stack(Direction::Column)),
            text("text", "root", row.text),
        ];
        nodes.extend(row.ext.into_iter().map(|ext| {
            let id = format!("ext:{}", ext.namespace);
            text(&id, "root", ext.value)
        }));
        match flaw() {
            "loop" => spin(),
            "trap" => panic!(),
            "memory" => {
                let mut blocks = Vec::new();
                loop {
                    blocks.push(black_box(vec![1_u8; 1 << 20]));
                }
            }
            "huge" => nodes.push(text("huge", "root", "x".repeat(5 << 20))),
            "crowd" => {
                nodes.extend((0..1_000).map(|n| text(&n.to_string(), "root", String::new())));
            }
            "orphan" => nodes.push(text("orphan", "missing", String::new())),
            "cycle" => {
                nodes.push(node("a", Some("b"), UiKind::Stack(Direction::Row)));
                nodes.push(node("b", Some("a"), UiKind::Stack(Direction::Row)));
            }
            _ => {
                let kind = UiKind::Slider(Slider {
                    slot: "slider".into(),
                    value: 0.5,
                    fallback: 0.0,
                    min: 0.0,
                    max: 1.0,
                });
                nodes.push(node("slider", Some("root"), kind));
                let kind = UiKind::Button(Button {
                    label: "Run".into(),
                    action: "run".into(),
                });
                nodes.push(node("run", Some("root"), kind));
            }
        }
        nodes
    }

    fn update(event: Event) -> Result<Vec<Request>, String> {
        let row = match event {
            Event::Action(event) => event.row.id,
            Event::SlotChanged(event) => {
                return Ok(vec![Request::ReadRows(RowRange {
                    around: event.row.id,
                    before: 1,
                    after: if flaw() == "all-rows" { u32::MAX } else { 1 },
                })]);
            }
            Event::Rows(rows) => {
                let ids: Vec<_> = rows.iter().map(|row| row.id.to_string()).collect();
                let write = |row: &Row| write(row.id, Some(format!("[{}]", ids.join(","))));
                return Ok(rows.get(1).map(write).into_iter().collect());
            }
            Event::JobFinished(job) => return job.output.map(|_| Vec::new()),
        };
        let job = |command: &str, values: &[&str]| {
            Request::StartJob(Job {
                id: "job".into(),
                command: command.into(),
                values: values.iter().map(|value| (*value).into()).collect(),
            })
        };
        let bad = match flaw() {
            "undeclared" => job("other", &[]),
            "many-writes" => return Ok((0..1_001).map(|_| write(row, None)).collect()),
            "many-reads" => {
                let range = RowRange {
                    around: row,
                    before: 0,
                    after: 500,
                };
                return Ok(vec![Request::ReadRows(range); 2]);
            }
            "many-jobs" => {
                let values = ["crate-name", "voice.rs"];
                return Ok((0..17).map(|_| job("crate-name", &values)).collect());
            }
            "persisted" => job("crate-name", &["crate-name", "../../script/script.jsonl"]),
            "escape" => job("crate-name", &["crate-name", "../secret.rs"]),
            "bad-choice" => job("crate-name", &["sysroot", "voice.rs"]),
            "missing-row" => write(u64::MAX, None),
            "bad-json" => write(row, Some("{".into())),
            _ => job("crate-name", &["crate-name", "voice.rs"]),
        };
        Ok(vec![write(row, Some("1".into())), bad])
    }
}

fn spin() -> ! {
    loop {
        black_box(());
    }
}

fn write(row: u64, value: Option<String>) -> Request {
    Request::WriteExt(ExtWrite { row, value })
}

fn node(id: &str, parent: Option<&str>, kind: UiKind) -> UiNode {
    UiNode {
        id: id.into(),
        parent: parent.map(Into::into),
        kind,
    }
}

fn text(id: &str, parent: &str, text: String) -> UiNode {
    node(id, Some(parent), UiKind::Text(text))
}

viiiv_plugin::export!(Hostile);
