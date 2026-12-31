use std::io::Read;
use std::str::FromStr;

use serde_json::Value;
use viiiv_core::{ExtValue, Kind, Namespace, RowId};
use viiiv_host::{Command, MAX_TEXT_BYTES, NoteKind, Work};
use viiiv_plugin_host::{PluginId, Surface, View};

use crate::args::{Args, Misuse, Result, Spec};

/// Stands for the standard input where a text is expected.
const STDIN: &str = "-";

/// For every command that works on the data of the app.
pub(crate) const COMMON: &[&str] = &["--json", "--data=", "--project="];

pub(crate) const COMMANDS: &[Spec] = &[
    Spec {
        name: "projects",
        arguments: "",
        options: &[],
        about: "List the projects",
    },
    Spec {
        name: "create-project",
        arguments: "<name>",
        options: &[],
        about: "Make a project in the folder of the app",
    },
    Spec {
        name: "add-project",
        arguments: "<folder>",
        options: &["--new"],
        about: "Add a folder. --new makes it a project first",
    },
    Spec {
        name: "scripts",
        arguments: "",
        options: &["--search="],
        about: "List the scripts of the project",
    },
    Spec {
        name: "create",
        arguments: "<script>",
        options: &[],
        about: "Make a script",
    },
    Spec {
        name: "rows",
        arguments: "<script>",
        options: &[
            "--row=",
            "--from=",
            "--count=",
            "--search=",
            "--kind=",
            "--ext",
        ],
        about: "Read rows. --search tells upper from lower case. --ext adds what plugins know",
    },
    Spec {
        name: "add",
        arguments: "<script> <text|->...",
        options: &["--after=", "--section", "--like="],
        about: "Add a row for each text. --like takes over the speaker of a row",
    },
    Spec {
        name: "edit",
        arguments: "<script> <row> <text|->",
        options: &["--base="],
        about: "Change the text of a row",
    },
    Spec {
        name: "time",
        arguments: "<script> <row>",
        options: &["--start=", "--end=", "--base="],
        about: "Set when a line is heard, in milliseconds. What is left out is removed",
    },
    Spec {
        name: "delete",
        arguments: "<script> <row>...",
        options: &["--base="],
        about: "Delete rows",
    },
    Spec {
        name: "move",
        arguments: "<script> <row>...",
        options: &["--after=", "--base="],
        about: "Move rows, to the end without --after",
    },
    Spec {
        name: "duplicate",
        arguments: "<script> <row>...",
        options: &["--base="],
        about: "Copy rows below the last of them",
    },
    Spec {
        name: "merge",
        arguments: "<script> <row>...",
        options: &["--base="],
        about: "Join lines into the first of them",
    },
    Spec {
        name: "replace",
        arguments: "<script> <text> <replacement>",
        options: &["--base="],
        about: "Replace a text in all rows",
    },
    Spec {
        name: "text",
        arguments: "<script>",
        options: &[],
        about: "Print the whole script as one text, which apply takes back",
    },
    Spec {
        name: "apply",
        arguments: "<script> <file|->",
        options: &["--dry-run", "--allow-empty", "--base="],
        about: "Change the script into what a text says, all of it or nothing. --dry-run only tells what would change. A text without rows needs --allow-empty, since it deletes them all",
    },
    Spec {
        name: "ext",
        arguments: "<script> <row> <namespace> [json|-]",
        options: &["--base="],
        about: "Set what a plugin knows about a row, or remove it. Row 0 is the script itself",
    },
    Spec {
        name: "speakers",
        arguments: "<script>",
        options: &["--add="],
        about: "List the speakers, after adding some",
    },
    Spec {
        name: "speaker",
        arguments: "<script> <speaker|-> <row>...",
        options: &["--base="],
        about: "Choose who speaks lines. - is nobody",
    },
    Spec {
        name: "plugins",
        arguments: "",
        options: &[],
        about: "List the installed plugins, their surfaces and their actions",
    },
    Spec {
        name: "panel",
        arguments: "<script> <surface>",
        options: &["--row="],
        about: "Show what plugins offer at a surface",
    },
    Spec {
        name: "act",
        arguments: "<script> <plugin> <surface> <action>",
        options: &["--row=", "--base="],
        about: "Press a button of a plugin and wait for what it does",
    },
    Spec {
        name: "set",
        arguments: "<script> <plugin> <surface> <slot> <value|->",
        options: &["--row=", "--parse", "--base="],
        about: "Set a slot of a plugin to a text. --parse reads the value as JSON",
    },
    Spec {
        name: "check",
        arguments: "<script> [plugin] [action]",
        options: &["--accept", "--base="],
        about: "Run a check and list what it finds. --accept takes over all suggestions",
    },
    Spec {
        name: "notes",
        arguments: "<script> <issues|suggestions>",
        options: &[],
        about: "List what checks have found while the app has the script open",
    },
    Spec {
        name: "accept",
        arguments: "<script> <row> <note>",
        options: &[],
        about: "Put a suggestion into the script",
    },
    Spec {
        name: "dismiss",
        arguments: "<script> <row> <note>",
        options: &[],
        about: "Remove an issue or a suggestion",
    },
    Spec {
        name: "voices",
        arguments: "<script>",
        options: &["--make"],
        about: "Count the lines without a voice, after making them",
    },
    Spec {
        name: "export",
        arguments: "<script> [plugin] [action]",
        options: &["--base="],
        about: "Export and tell where the file is",
    },
];

pub(crate) fn command(name: &str, mut args: Args) -> Result<Command> {
    let project = args.option("--project").unwrap_or("default").to_owned();
    let command = match name {
        "projects" => Command::Projects,
        "create-project" => Command::CreateProject {
            name: args.next("the name")?,
        },
        "add-project" => {
            let folder = args.next("the folder")?;
            let folder = std::path::absolute(&folder)
                .map_err(|error| Misuse(format!("{folder}: {error}")))?;
            let path = folder.into_os_string().into_string();
            Command::AddProject {
                path: path.map_err(|_| Misuse("the folder is not in UTF-8".to_owned()))?,
                can_make: args.has("--new"),
            }
        }
        "scripts" => Command::Scripts {
            project,
            query: args.option("--search").unwrap_or_default().to_owned(),
        },
        "create" => Command::CreateScript {
            project,
            script: args.next("the script")?,
        },
        "plugins" => Command::Plugins,
        _ => Command::In {
            project,
            script: args.next("the script")?,
            base: number(&args, "--base")?,
            work: work(name, &mut args)?,
        },
    };
    args.end()?;
    Ok(command)
}

fn work(name: &str, args: &mut Args) -> Result<Work> {
    Ok(match name {
        "rows" => Work::Rows {
            rows: chosen(args)?,
            query: args.option("--search").unwrap_or_default().to_owned(),
            only: match args.option("--kind") {
                None => None,
                Some("line") => Some(Kind::Line),
                Some("section") => Some(Kind::Section),
                Some(_) => return Err(Misuse("--kind is line or section".to_owned())),
            },
            start: number(args, "--from")?.unwrap_or(0),
            count: number(args, "--count")?,
            has_ext: args.has("--ext"),
        },
        "add" => Work::Insert {
            after: place(args)?,
            kind: if args.has("--section") {
                Kind::Section
            } else {
                Kind::Line
            },
            texts: {
                let mut texts = Vec::new();
                for text in args.rest("the text")? {
                    if text == STDIN {
                        let lines = read_stdin()?;
                        let lines = lines.lines().filter(|line| !line.trim().is_empty());
                        texts.extend(lines.map(Box::from));
                    } else {
                        texts.push(text.into());
                    }
                }
                texts
            },
            like: args.option("--like").map(row).transpose()?,
        },
        "edit" => Work::SetText {
            row: row(&args.next("the row")?)?,
            text: text(args.next("the text")?)?.into(),
        },
        "time" => Work::SetTime {
            row: row(&args.next("the row")?)?,
            start_ms: number(args, "--start")?,
            end_ms: number(args, "--end")?,
        },
        "delete" => Work::Delete { rows: rows(args)? },
        "move" => Work::Move {
            after: place(args)?,
            rows: rows(args)?,
        },
        "duplicate" => Work::Duplicate { rows: rows(args)? },
        "merge" => Work::Merge { rows: rows(args)? },
        "replace" => Work::Replace {
            query: args.next("the text")?,
            replacement: args.next("the replacement")?,
        },
        "text" => Work::Text,
        "apply" => Work::ApplyText {
            text: read_text(&args.next("the file")?, args.has("--allow-empty"))?,
            is_dry_run: args.has("--dry-run"),
        },
        "ext" => {
            let row = row(&args.next("the row")?)?;
            let ns = Namespace::try_from(args.next("the namespace")?)
                .map_err(|error| Misuse(error.to_string()))?;
            match args.next_if_any() {
                Some(json) => Work::SetExt {
                    row,
                    ns,
                    value: ExtValue::parse(text(json)?).map_err(not_json)?,
                },
                None => Work::UnsetExt { row, ns },
            }
        }
        "speakers" => {
            let names: Vec<_> = args.all("--add").map(str::to_owned).collect();
            if names.is_empty() {
                Work::Speakers
            } else {
                Work::AddSpeakers { names }
            }
        }
        "speaker" => Work::SetSpeaker {
            speaker: Some(args.next("the speaker")?).filter(|name| name != STDIN),
            rows: rows(args)?,
        },
        "panel" => Work::Panel { view: view(args)? },
        "act" => Work::Act {
            plugin: plugin(args.next("the plugin")?)?,
            view: view(args)?,
            action: args.next("the action")?,
        },
        "set" => Work::SetSlot {
            plugin: plugin(args.next("the plugin")?)?,
            surface: surface(&args.next("the surface")?)?,
            rows: chosen(args)?,
            slot: args.next("the slot")?,
            value: {
                let value = text(args.next("the value")?)?;
                if args.has("--parse") {
                    serde_json::from_str(&value).map_err(not_json)?
                } else {
                    Value::String(value)
                }
            },
        },
        "check" => Work::Check {
            plugin: args.next_if_any().map(plugin).transpose()?,
            action: args.next_if_any(),
            accepts: args.has("--accept"),
        },
        "notes" => Work::Notes {
            kind: match &*args.next("issues or suggestions")? {
                "issues" => NoteKind::Issue,
                "suggestions" => NoteKind::Suggestion,
                _ => return Err(Misuse("choose issues or suggestions".to_owned())),
            },
        },
        "accept" => Work::Accept {
            row: row(&args.next("the row")?)?,
            note: parse("the note", &args.next("the note")?)?,
        },
        "dismiss" => Work::Dismiss {
            row: row(&args.next("the row")?)?,
            note: parse("the note", &args.next("the note")?)?,
        },
        "voices" => Work::Voices {
            makes: args.has("--make"),
        },
        "export" => Work::Export {
            plugin: args.next_if_any().map(plugin).transpose()?,
            action: args.next_if_any(),
        },
        _ => return Err(Misuse(format!("unknown command {name}"))),
    })
}

fn parse<T: FromStr>(what: &str, value: &str) -> Result<T> {
    let wrong = |_| Misuse(format!("{what} is not a number that fits: {value:?}"));
    value.parse().map_err(wrong)
}

fn number<T: FromStr>(args: &Args, option: &str) -> Result<Option<T>> {
    let value = args.option(option);
    value.map(|value| parse(option, value)).transpose()
}

fn row(id: &str) -> Result<RowId> {
    parse("the row", id).map(RowId)
}

fn rows(args: &mut Args) -> Result<Vec<RowId>> {
    args.rest("the row")?.iter().map(|id| row(id)).collect()
}

fn chosen(args: &Args) -> Result<Vec<RowId>> {
    args.all("--row").map(row).collect()
}

/// `start` is before the first row.
fn place(args: &Args) -> Result<Option<RowId>> {
    match args.option("--after") {
        Some("start") => Ok(Some(RowId::SCRIPT)),
        after => after.map(row).transpose(),
    }
}

fn plugin(id: String) -> Result<PluginId> {
    PluginId::try_from(id).map_err(|error| Misuse(error.to_string()))
}

fn surface(name: &str) -> Result<Surface> {
    serde_json::from_value(name.into()).map_err(|_| {
        let all = Surface::ALL.map(|surface| serde_json::to_value(surface).unwrap_or_default());
        let all: Vec<_> = all.iter().filter_map(Value::as_str).collect();
        Misuse(format!("the surface is one of {}", all.join(", ")))
    })
}

fn view(args: &mut Args) -> Result<View> {
    Ok(View {
        surface: surface(&args.next("the surface")?)?,
        row: args.option("--row").map(row).transpose()?,
    })
}

fn text(given: String) -> Result<String> {
    if given != STDIN {
        return Ok(given);
    }
    let mut text = read_stdin()?;
    let end = text.trim_end_matches(['\r', '\n']).len();
    text.truncate(end);
    Ok(text)
}

/// One byte more than the Host takes is enough for it to refuse the text.
fn read_text(file: &str, can_be_empty: bool) -> Result<String> {
    let wrong = |error| Misuse(format!("{file}: {error}"));
    let mut text = String::new();
    let max = MAX_TEXT_BYTES as u64 + 1;
    if file == STDIN {
        std::io::stdin().take(max).read_to_string(&mut text)
    } else {
        let opened = std::fs::File::open(file).map_err(wrong)?;
        opened.take(max).read_to_string(&mut text)
    }
    .map_err(wrong)?;
    // Such as from a program that failed in front of a pipe.
    if !can_be_empty && text.trim_start_matches('\u{feff}').trim().is_empty() {
        let reason = "the text has no rows. Add --allow-empty to delete all rows of the script";
        return Err(Misuse(reason.to_owned()));
    }
    Ok(text)
}

fn read_stdin() -> Result<String> {
    let mut text = String::new();
    let read = std::io::stdin().read_to_string(&mut text);
    read.map_err(|error| Misuse(format!("the standard input: {error}")))?;
    Ok(text)
}

fn not_json(error: impl std::fmt::Display) -> Misuse {
    Misuse(format!("not JSON: {error}"))
}
