use std::hint::black_box;

use viiiv_plugin::{
    Argument, Audio, Button, Canvas, Capability, CheckCall, CloudCall, Command, CommandCall,
    Context, Direction, Endpoint, Event, ExportCall, ExportPart, ExportRows, ExtWrite, Folder,
    Guest, HttpCall, Job, Manifest, Method, NewRow, Note, Piece, Request, Route, Row, RowInsert,
    RowKind, RowNotes, RowRange, Setting, Shortcut, Skipped, Slider, Subject, Surface, Task, Text,
    Tier, Time, TimeWrite, Translation, UiKind, UiNode, View, VoiceSlice, When,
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
            surfaces: vec![Surface::Inspector, Surface::ExportTarget],
            capabilities: vec![
                Capability::ReadExt("pitch".into()),
                Capability::RunCommand(Command {
                    name: "crate-name".into(),
                    program: "rustc".into(),
                    places: Vec::new(),
                    args: vec![
                        Argument::Literal("--print".into()),
                        Argument::Choice(vec!["crate-name".into(), "file-names".into()]),
                        Argument::Path,
                    ],
                    folder: Folder::Artifacts,
                    turns: None,
                }),
                Capability::ConnectHttp(Endpoint {
                    name: "server".into(),
                    origin: "http://127.0.0.1:9".into(),
                    routes: vec![Route {
                        method: Method::Get,
                        path: "/open".into(),
                    }],
                    has_login: false,
                }),
            ],
            shortcuts: vec![Shortcut {
                name: "act".into(),
                title: Text::plain("Act"),
                description: None,
                keys: Some("Mod+Shift+H".into()),
                when: When::Row,
                surface: Surface::Inspector,
                action: "shortcut".into(),
            }],
        };
        match flaw() {
            "describe-loop" => spin(),
            "claims-built-in" => manifest.tier = Tier::BuiltIn,
            "official-id" => manifest.id = "viiiv.plain-speaker".into(),
            "foreign-shortcut" => manifest.shortcuts[0].surface = Surface::Drawer,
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
                    has_login: false,
                })),
            "cloud" => manifest
                .capabilities
                .push(Capability::CallCloud(vec!["/v1/typo/check".into()])),
            "shell" => manifest.capabilities.push(Capability::RunCommand(Command {
                name: "shell".into(),
                program: "sh".into(),
                places: Vec::new(),
                args: Vec::new(),
                folder: Folder::Artifacts,
                turns: None,
            })),
            "interpreter" => manifest.capabilities.push(Capability::RunCommand(Command {
                name: "interpreter".into(),
                program: "python3".into(),
                places: Vec::new(),
                args: vec![Argument::Path],
                folder: Folder::Artifacts,
                turns: None,
            })),
            "hidden-text" => manifest.capabilities.push(Capability::RunCommand(Command {
                name: "hidden-text".into(),
                program: "rustc".into(),
                places: Vec::new(),
                args: vec![Argument::Literal("\u{202e}".into())],
                folder: Folder::Artifacts,
                turns: None,
            })),
            honest => release(&mut manifest, honest),
        }
        manifest
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let (label, ext) = match view.subject {
            Subject::Row(row) => (row.text, row.ext),
            Subject::Script(script) => (script.name, context.settings),
            Subject::None => Default::default(),
        };
        let mut nodes = vec![
            node("root", None, UiKind::Stack(Direction::Column)),
            text("text", "root", label),
        ];
        nodes.extend(ext.into_iter().map(|ext| {
            let id = format!("ext:{}", ext.namespace);
            text(&id, "root", ext.value)
        }));
        nodes.extend(context.data.map(|data| text("data", "root", data)));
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
                    label: Text::plain(""),
                    artifact: "../script/script.jsonl".into(),
                    action: "run".into(),
                });
                nodes.push(node("audio", Some("root"), kind));
            }
            "orphan" => nodes.push(text("orphan", "missing", String::new())),
            "no-english" => {
                let text = Text::Translated(vec![Translation {
                    locale: "ja".into(),
                    text: "日本語だけ".into(),
                }]);
                nodes.push(node("ja", Some("root"), UiKind::Text(text)));
            }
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
                    label: Text::plain("Run"),
                    action: "run".into(),
                });
                nodes.push(node("run", Some("root"), kind));
            }
        }
        nodes
    }

    fn update(event: Event, _context: Context) -> Result<Vec<Request>, Text> {
        let id_of = |view: View| match view.subject {
            Subject::Row(row) => Some(row.id),
            Subject::Script(script) => script.rows.first().map(|row| row.id),
            Subject::None => None,
        };
        let row = match event {
            Event::Action(event) => id_of(event.view).unwrap_or(u64::MAX),
            Event::SlotChanged(event) => {
                return Ok(vec![Request::ReadRows(RowRange {
                    around: id_of(event.view).unwrap_or(u64::MAX),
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
            Event::Export(step) => return Ok(export(step)),
            Event::Check(_) | Event::Checked(_) if flaw() == "stray-write" => {
                return Ok(vec![write(1, None)]);
            }
            Event::Checked(_) if flaw() == "script-write" => {
                return Ok(vec![Request::WriteExt(ExtWrite {
                    row: None,
                    value: None,
                })]);
            }
            Event::Checked(_) if flaw() == "foreign-write" => {
                return Ok(vec![write(u64::MAX, None)]);
            }
            Event::Check(_) | Event::Checked(_) => return Ok(Vec::new()),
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
                    values: Vec::new(),
                    query: Vec::new(),
                    body: None,
                    wait: None,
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
            "export-row" => Request::StartJob(Job {
                id: "job".into(),
                row: Some(row),
                task: Task::Export(ExportCall {
                    file: "a.txt".into(),
                    options: "{}".into(),
                }),
            }),
            "export-escape" => Request::StartJob(Job {
                id: "job".into(),
                row: None,
                task: Task::Export(ExportCall {
                    file: "../script/script.jsonl".into(),
                    options: "{}".into(),
                }),
            }),
            "settings" => Request::WriteSettings(vec![Setting {
                namespace: "speaker".into(),
                value: None,
            }]),
            "backwards" => Request::WriteTime(TimeWrite {
                row,
                time: Time {
                    start_ms: Some(2),
                    end_ms: Some(1),
                },
            }),
            "foreign-place" => Request::InsertRows(RowInsert {
                after: Some(u64::MAX),
                rows: Vec::new(),
            }),
            "many-rows" => {
                let row = || NewRow {
                    kind: RowKind::Line,
                    text: String::new(),
                    time: Time::UNSET,
                };
                return Ok(vec![Request::InsertRows(RowInsert {
                    after: None,
                    rows: (0..10_001).map(|_| row()).collect(),
                })]);
            }
            "stray-skip" => Request::Skip(Skipped {
                count: 1,
                reason: Text::plain("no reason"),
            }),
            "foreign-note" => note(u64::MAX, 0, "Typos"),
            "far-note" => note(row, u32::MAX, "Typos"),
            "hidden-note" => note(row, 0, "\u{202e}"),
            "many-notes" => {
                let Request::WriteNotes(mut notes) = note(row, 0, "Typos") else {
                    return Ok(Vec::new());
                };
                notes.notes = vec![notes.notes[0].clone(); 4_001];
                Request::WriteNotes(notes)
            }
            "row-check" => Request::StartJob(Job {
                id: "job".into(),
                row: None,
                task: Task::Check(CheckCall {
                    title: Text::plain("Check"),
                    options: "{}".into(),
                    rows: vec![u64::MAX],
                    max_rows: None,
                }),
            }),
            "empty-check" => Request::StartJob(Job {
                id: "job".into(),
                row: None,
                task: Task::Check(CheckCall {
                    title: Text::plain("Check"),
                    options: "{}".into(),
                    rows: Vec::new(),
                    max_rows: Some(0),
                }),
            }),
            "other-cloud" => Request::StartJob(Job {
                id: "job".into(),
                row: None,
                task: Task::SendCloud(CloudCall {
                    path: "/v1/anything".into(),
                    body: "{}".into(),
                }),
            }),
            "stray-part" => Request::ExportPart(part(Vec::new())),
            "missing-row" => write(u64::MAX, None),
            "bad-json" => write(row, Some("{".into())),
            _ => job("crate-name", &["crate-name", "voice.rs"]),
        };
        Ok(vec![write(row, Some("1".into())), bad])
    }
}

fn note(row: u64, end: u32, category: &str) -> Request {
    Request::WriteNotes(RowNotes {
        row,
        category: Text::plain(category),
        notes: vec![Note {
            start: 0,
            end,
            message: Text::plain("why"),
            replacement: None,
        }],
    })
}

fn part(pieces: Vec<Piece>) -> ExportPart {
    ExportPart {
        pieces,
        state: None,
        head: Vec::new(),
    }
}

fn export(step: ExportRows) -> Vec<Request> {
    let row = step.rows.first().map_or(u64::MAX, |row| row.row.id);
    let mut answer = part(vec![Piece::Text("text".into())]);
    match flaw() {
        "foreign-voice" => answer.pieces.push(Piece::Voice(VoiceSlice {
            row,
            offset: 0,
            length: u64::MAX,
            convert: None,
        })),
        "early-head" => answer.head = vec![0],
        "two-parts" => {
            return vec![
                Request::ExportPart(answer.clone()),
                Request::ExportPart(answer),
            ];
        }
        "no-part" => return Vec::new(),
        _ => {}
    }
    vec![Request::ExportPart(answer)]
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
    if name.ends_with("-same") {
        manifest.version = "0.2.0".into();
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
    Request::WriteExt(ExtWrite {
        row: Some(row),
        value,
    })
}

fn node(id: &str, parent: Option<&str>, kind: UiKind) -> UiNode {
    UiNode {
        id: id.into(),
        parent: parent.map(Into::into),
        kind,
    }
}

fn text(id: &str, parent: &str, text: String) -> UiNode {
    node(id, Some(parent), UiKind::Text(Text::plain(text)))
}

viiiv_plugin::export!(Hostile);
