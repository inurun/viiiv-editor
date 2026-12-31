//! Operates the editor of A.I.VOICE2 through Accessibility for one job and ends.

mod app;
#[cfg(target_os = "macos")]
mod mac;
mod script;
mod wav;

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use viiiv_aivoice2::Failure;

use app::{App, Result};
use script::Line;

#[derive(Debug, PartialEq)]
enum Task {
    Probe,
    List,
    Speak { line: Line, out: PathBuf },
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(target_os = "macos")]
    if let Some((pid, was_on)) = mac::guarded(&args) {
        mac::guard(pid, was_on);
        return ExitCode::SUCCESS;
    }
    match parse(&args).and_then(run) {
        Ok(printed) => {
            println!("{printed}");
            ExitCode::SUCCESS
        }
        Err(failure) => {
            eprintln!("{}", failure.reason());
            failure.code().into()
        }
    }
}

#[cfg(target_os = "macos")]
fn open() -> Result<Box<dyn App>> {
    Ok(Box::new(mac::Mac::open()?))
}

#[cfg(not(target_os = "macos"))]
fn open() -> Result<Box<dyn App>> {
    Err(Failure::Unsupported)
}

fn run(task: Task) -> Result<String> {
    let mut app = open()?;
    match task {
        Task::Probe => {
            let screen = app.screen()?;
            Ok(format!(
                "{}: {} elements",
                screen.title,
                screen.elements.len()
            ))
        }
        Task::List => {
            let characters = script::list(&mut *app)?;
            serde_json::to_string(&characters).map_err(|_| Failure::UnknownScreen)
        }
        Task::Speak { line, out } => {
            let folder = out.with_extension("export");
            fs::create_dir(&folder).map_err(|_| Failure::File)?;
            let sound = script::speak(&mut *app, &line, &folder);
            let _ = fs::remove_dir_all(&folder);
            let sound = sound?;
            // The Host ends a program that goes on for long after it has made its file.
            drop(app);
            fs::write(out, sound).map_err(|_| Failure::File)?;
            Ok(String::new())
        }
    }
}

fn parse(args: &[String]) -> Result<Task> {
    let (task, args) = args.split_first().ok_or(Failure::Usage)?;
    match (&**task, args) {
        ("probe", []) => Ok(Task::Probe),
        ("list", []) => Ok(Task::List),
        ("speak", args) => parse_line(args),
        _ => Err(Failure::Usage),
    }
}

fn parse_line(args: &[String]) -> Result<Task> {
    let mut line = Line::default();
    let mut out = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--out" {
            out = args.next().map(PathBuf::from);
            continue;
        }
        let (name, value) = arg.split_once('=').ok_or(Failure::Usage)?;
        match name {
            "--text" => value.clone_into(&mut line.text),
            "--character" => value.clone_into(&mut line.character),
            "--position" => line.position = Some(value.parse().map_err(|_| Failure::Usage)?),
            "--volume" => line.dials[0] = Some(number(value)?),
            "--speed" => line.dials[1] = Some(number(value)?),
            "--pitch" => line.dials[2] = Some(number(value)?),
            "--range" => line.dials[3] = Some(number(value)?),
            "--styles" => {
                let styles: serde_json::Map<_, _> =
                    serde_json::from_str(value).map_err(|_| Failure::Usage)?;
                for (name, value) in styles {
                    let value = value.as_f64().ok_or(Failure::Usage)?;
                    line.styles.push((name, value));
                }
            }
            _ => return Err(Failure::Usage),
        }
    }
    let out = out.filter(|out| out.is_absolute());
    match out {
        Some(out) if !line.text.is_empty() && !line.character.is_empty() => {
            Ok(Task::Speak { line, out })
        }
        _ => Err(Failure::Usage),
    }
}

fn number(value: &str) -> Result<f64> {
    let number = value.parse().ok().filter(|it: &f64| it.is_finite());
    number.ok_or(Failure::Usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Task> {
        let args: Vec<_> = args.iter().map(|&it| it.to_owned()).collect();
        parse(&args)
    }

    #[test]
    fn a_line_is_read_from_the_arguments() {
        let out = std::env::temp_dir().join("a.wav");
        let args = [
            "speak",
            "--text=--out=x 話",
            "--character=葵",
            "--position=2",
            "--speed=1.5",
            r#"--styles={"慰め":0.5}"#,
            "--out",
            out.to_str().unwrap(),
        ];
        let line = Line {
            text: "--out=x 話".into(),
            character: "葵".into(),
            position: Some(2),
            dials: [None, Some(1.5), None, None],
            styles: vec![("慰め".into(), 0.5)],
        };
        assert_eq!(
            parsed(&args),
            Ok(Task::Speak {
                line,
                out: out.clone()
            })
        );
        assert_eq!(parsed(&["probe"]), Ok(Task::Probe));
        for wrong in [
            &[][..],
            &["other"],
            &["list", "more"],
            &args[..7],
            &[
                "speak",
                "--text=a",
                "--character=b",
                "--out",
                "relative.wav",
            ],
            &["speak", "--speed=NaN"],
            &["speak", "--unknown=1"],
        ] {
            assert_eq!(parsed(wrong), Err(Failure::Usage), "{wrong:?}");
        }
    }
}
