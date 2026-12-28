use std::hint::black_box;

use viiiv_plugin::{
    Argument, Audio, Button, Canvas, Capability, Command, CommandCall, Direction, Endpoint, Event,
    ExtWrite, Folder, Guest, HttpCall, Job, Manifest, Method, Request, Route, Row, RowRange,
    Slider, Task, Tier, UiKind, UiNode,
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
                Capability::ConnectHttp(Endpoint {
                    name: "server".into(),
                    origin: "http://127.0.0.1:9".into(),
                    routes: vec![Route {
                        method: Method::Get,
                        path: "/open".into(),
                    }],
                }),
            ],
        };
        match flaw() {
            "describe-loop" => spin(),
            "claims-built-in" => manifest.tier = Tier::BuiltIn,
            "official-id" => manifest.id = "viiiv.plain-speaker".into(),
            "same-namespace" => manifest.id = "com.example.other".into(),
            "foreign-server" => manifest
                .capabilities
                .push(Capability::ConnectHttp(Endpoint {
                    name: "foreign".into(),
                    origin: "http://192.0.2.1:80".into(),
                    routes: vec![Route {
                        method: Method::Get,
                        path: "/".into(),
                    }],
                })),
            "shell" => manifest.capabilities.push(Capability::RunCommand(Command {
                name: "shell".into(),
                program: "sh".into(),
                args: Vec::new(),
                folder: Folder::Artifacts,
            })),
            "interpreter" => manifest.capabilities.push(Capability::RunCommand(Command {
                name: "interpreter".into(),
                program: "python3".into(),
                args: vec![Argument::Path],
                folder: Folder::Artifacts,
            })),
            "hidden-text" => manifest.capabilities.push(Capability::RunCommand(Command {
                name: "hidden-text".into(),
                program: "rustc".into(),
                args: vec![Argument::Literal("\u{202e}".into())],
                folder: Folder::Artifacts,
            })),
            honest => release(&mut manifest, honest),
        }
        manifest
    }

    fn render(row: Row, data: Option<String>) -> Vec<UiNode> {
        let mut nodes = vec![
            node("root", None, UiKind::Stack(Direction::Column)),
            text("text", "root", row.text),
        ];
        nodes.extend(row.ext.into_iter().map(|ext| {
            let id = format!("ext:{}", ext.namespace);
            text(&id, "root", ext.value)
        }));
        nodes.extend(data.map(|data| text("data", "root", data)));
        match flaw() {
            "loop" => spin(),
            "trap" => panic!(),
            "memory" => {
                black_box(Vec::<u8>::with_capacity(64 << 20));
            }
            "huge" => nodes.push(text("huge", "root", "x".repeat(5 << 20))),
            "crowd" => {
                nodes.extend((0..1_000).map(|n| text(&n.to_string(), "root", String::new())));
            }
            "bars" => {
                let kind = UiKind::Canvas(Canvas {
                    slot: "bars".into(),
                    values: vec![0.0; 2_001],
                    fallback: vec![0.0; 2_001],
                    labels: vec![String::new(); 2_001],
                    min: 0.0,
                    max: 1.0,
                });
                nodes.push(node("bars", Some("root"), kind));
            }
            "bad-artifact" => {
                let kind = UiKind::Audio(Audio {
                    label: String::new(),
                    artifact: "../script/script.jsonl".into(),
                    action: "run".into(),
                });
                nodes.push(node("audio", Some("root"), kind));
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

    fn update(event: Event, _data: Option<String>) -> Result<Vec<Request>, String> {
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
                row: Some(row),
                task: Task::RunCommand(CommandCall {
                    command: command.into(),
                    values: values.iter().map(|value| (*value).into()).collect(),
                }),
            })
        };
        let http = |endpoint: &str, path: &str| {
            Request::StartJob(Job {
                id: "job".into(),
                row: Some(row),
                task: Task::SendHttp(HttpCall {
                    endpoint: endpoint.into(),
                    route: Route {
                        method: Method::Get,
                        path: path.into(),
                    },
                    query: Vec::new(),
                    body: None,
                    save_as: None,
                }),
            })
        };
        let bad = match flaw() {
            "undeclared" => job("other", &[]),
            "other-server" => http("other", "/open"),
            "other-route" => http("server", "/admin"),
            "foreign-job" => Request::StartJob(Job {
                row: Some(u64::MAX),
                id: "job".into(),
                task: Task::RunCommand(CommandCall {
                    command: "crate-name".into(),
                    values: vec!["crate-name".into(), "voice.rs".into()],
                }),
            }),
            "much-data" => Request::WriteData(Some(format!("\"{}\"", "x".repeat(1 << 20)))),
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

/// Names such as `verified-v2` are releases of a plugin that follows the contract.
fn release(manifest: &mut Manifest, name: &str) {
    if name.starts_with("verified") {
        manifest.tier = Tier::Verified;
    }
    if name.starts_with("extra") {
        manifest.tier = Tier::Official;
        manifest.id = "viiiv.extra".into();
        manifest.namespace = "extra".into();
    }
    if name.ends_with("-v2") {
        manifest.version = "0.2.0".into();
        manifest
            .capabilities
            .push(Capability::ReadExt("speed".into()));
    }
    if name.ends_with("-v3") {
        manifest.version = "0.3.0".into();
        for capability in &mut manifest.capabilities {
            if let Capability::ConnectHttp(endpoint) = capability {
                endpoint.routes[0].path = "/changed".into();
            }
        }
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
