mod args;
mod bench;
mod commands;
mod show;

use std::error::Error;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use serde_json::json;
use viiiv_core::{ClientId, Durability, Namespace, Script};
use viiiv_host::{
    Account, Desk, Failure, FailureKind, LineError, Reported, Servers, describe, perform,
};
use viiiv_plugin_check::Signer;
use viiiv_plugin_host::{OFFICIAL_CATALOG_KEY, Text, Tier};

use args::{Args, Misuse};
use commands::{COMMANDS, COMMON};

/// The folder of the app in the place where the system keeps the data of apps.
const APP: &str = "work.inurun.viiiv";

const MAINTENANCE: &str = "\
Files, while no app has them open:
  flush <script-dir>
  gc <script-dir>
  bench <new-script-dir> <rows>
  plugin pack <module.wasm> <plugin.wasm>
  plugin check <plugin.wasm> [built-in|official|verified|third-party]
  plugin sign <folder>
      Sign the plugins.json of a release after a look at every plugin that it names.
      VIIIV_CATALOG_PRIVATE_KEY and VIIIV_CATALOG_PRIVATE_KEY_PASSWORD are from `tauri signer generate`.
      VIIIV_CATALOG_PUBKEY names another public key than the one of the app";

const NOTES: &str = "\
Options of every command on scripts:
  --project <id|name>  The project of the script. Without it, the one that is always there
  --json               Answer with one line of JSON, also on the standard error
  --data <dir>         The data of the app. Also from VIIIV_DATA_DIR

--after start is before the first row. --base <ver> refuses the change if somebody
changed the same since that version, which `rows --json` and `text --json` tell. - reads the standard input.
If the app runs, it does the work, and everybody at the script sees it at once.

Exit codes: 0 done, 1 failed, 2 wrong arguments, 3 not found, 4 conflict, 5 in use";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let is_json = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--json");
    let Refused(code, reason, lines) = match run(args) {
        Ok(()) => return ExitCode::SUCCESS,
        Err(error) => explain(&*error),
    };
    if is_json {
        let mut told = json!({ "error": code.name(), "reason": reason });
        if !lines.is_empty() {
            told["lines"] = json!(lines);
        }
        eprintln!("{told}");
    } else {
        eprintln!("viiiv: {}", reason.get(language()));
    }
    ExitCode::from(code as u8)
}

#[derive(Clone, Copy)]
enum Code {
    Failed = 1,
    Usage = 2,
    NotFound = 3,
    Conflict = 4,
    InUse = 5,
}

impl Code {
    fn name(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Usage => "usage",
            Self::NotFound => "notFound",
            Self::Conflict => "conflict",
            Self::InUse => "inUse",
        }
    }
}

impl From<FailureKind> for Code {
    fn from(kind: FailureKind) -> Self {
        match kind {
            FailureKind::Failed => Self::Failed,
            FailureKind::NotFound => Self::NotFound,
            FailureKind::Conflict => Self::Conflict,
            FailureKind::InUse => Self::InUse,
        }
    }
}

/// The failures that a program has to tell apart.
#[derive(Debug)]
struct Refused(Code, Text, Vec<LineError>);

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.1.fmt(f)
    }
}

impl Error for Refused {}

impl From<Failure> for Refused {
    fn from(failure: Failure) -> Self {
        Self(failure.kind.into(), failure.reason, failure.lines)
    }
}

impl From<Misuse> for Refused {
    fn from(Misuse(reason): Misuse) -> Self {
        let reason = format!("{reason}. See viiiv help");
        Self(Code::Usage, Text::Plain(reason), Vec::new())
    }
}

fn explain(error: &(dyn Error + 'static)) -> Refused {
    if let Some(Refused(code, reason, lines)) = error.downcast_ref() {
        return Refused(*code, reason.clone(), lines.clone());
    }
    let (code, reason) = match error.downcast_ref::<viiiv_core::Error>() {
        Some(error @ viiiv_core::Error::InUse(_)) => (Code::InUse, describe(error)),
        Some(error) => (Code::Failed, error.into()),
        None => (Code::Failed, Text::Plain(error.to_string())),
    };
    Refused(code, reason, Vec::new())
}

/// The one that the system is set to, if the Host has it.
fn language() -> &'static str {
    let names = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter();
    let mut set = names.filter_map(|name| std::env::var(name).ok());
    match set.find(|value| !value.is_empty()) {
        Some(language) if language.starts_with("ja") => "ja",
        _ => "en",
    }
}

fn run(args: Vec<String>) -> Result<()> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["help" | "--help" | "-h", ..] => print(&usage()),
        ["flush", dir] => Ok(open(dir)?.flush()?),
        ["gc", dir] => Ok(open(dir)?.compact()?),
        ["bench", dir, rows] => bench::run(Path::new(dir), rows.parse()?),
        ["plugin", "pack", module, plugin] => {
            let component = viiiv_plugin_check::pack(&std::fs::read(module)?)?;
            Ok(std::fs::write(plugin, component)?)
        }
        ["plugin", "check", plugin] => check_plugin(plugin, Tier::ThirdParty),
        ["plugin", "check", plugin, "built-in"] => check_plugin(plugin, Tier::BuiltIn),
        ["plugin", "check", plugin, "official"] => check_plugin(plugin, Tier::Official),
        ["plugin", "check", plugin, "verified"] => check_plugin(plugin, Tier::Verified),
        ["plugin", "check", plugin, "third-party"] => check_plugin(plugin, Tier::ThirdParty),
        ["plugin", "sign", folder] => sign_catalog(Path::new(folder)),
        _ => run_command(args),
    }
}

fn sign_catalog(folder: &Path) -> Result<()> {
    let read = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let secret = read("VIIIV_CATALOG_PRIVATE_KEY").ok_or("VIIIV_CATALOG_PRIVATE_KEY is not set")?;
    let password = read("VIIIV_CATALOG_PRIVATE_KEY_PASSWORD").unwrap_or_default();
    let key = read("VIIIV_CATALOG_PUBKEY").unwrap_or(OFFICIAL_CATALOG_KEY.to_owned());
    if key.is_empty() {
        return Err("the app has no public key yet, so it would refuse the catalog".into());
    }
    let count = Signer::open(&secret, &password)?.release(folder, &key)?;
    print(&format!("signed {count} plugins"))
}

fn run_command(args: Vec<String>) -> Result<()> {
    let all = COMMANDS.iter().flat_map(|spec| spec.options);
    let all: Vec<_> = all.chain(COMMON).copied().collect();
    // Options may come before the name, which decides about them.
    let mut parsed = Args::parse(args.clone(), &all).map_err(Refused::from)?;
    let name = parsed.next("the command").map_err(Refused::from)?;
    let Some(spec) = COMMANDS.iter().find(|spec| spec.name == name) else {
        return Err(Refused::from(Misuse(format!("unknown command {name}"))).into());
    };
    let known: Vec<_> = spec.options.iter().chain(COMMON).copied().collect();
    let mut args = Args::parse(args, &known).map_err(Refused::from)?;
    let _ = args.next_if_any();
    let dir = match args.option("--data") {
        Some(dir) => PathBuf::from(dir),
        None => data_dir().ok_or("the folder of the app is not known. Set VIIIV_DATA_DIR")?,
    };
    let is_json = args.has("--json");
    let command = commands::command(spec.name, args).map_err(Refused::from)?;
    let answer = perform(&dir, || desk(&dir), command).map_err(Refused::from)?;
    if is_json {
        print(&answer.to_string())
    } else if let Some(text) = show::script_text(&answer, language()) {
        print(&text)
    } else {
        print(show::show(&answer, language()).trim_end())
    }
}

fn desk(dir: &Path) -> Reported<Arc<Desk>> {
    let desk = Arc::new(Desk::new(dir.to_owned()));
    // Signing in needs the app.
    let browser = Box::new(|_: &str| Err(io::ErrorKind::Unsupported.into()));
    desk.use_account(Account::open(dir, Servers::OFFICIAL, browser)?);
    Ok(desk)
}

/// Where the app keeps its data, unless somebody has chosen another place.
fn data_dir() -> Option<PathBuf> {
    let from = |name: &str| {
        std::env::var_os(name)
            .filter(|it| !it.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = from("VIIIV_DATA_DIR") {
        return Some(dir);
    }
    let home = || from("HOME");
    let base = if cfg!(windows) {
        from("APPDATA")
    } else if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library/Application Support"))
    } else {
        from("XDG_DATA_HOME").or_else(|| Some(home()?.join(".local/share")))
    };
    Some(base?.join(APP))
}

fn usage() -> String {
    let mut usage = "usage: viiiv <command>\n\nScripts:\n".to_owned();
    for spec in COMMANDS {
        let options = spec.options.iter().map(|option| {
            let value = option.strip_suffix('=').map(|name| format!(" [{name} …]"));
            value.unwrap_or_else(|| format!(" [{option}]"))
        });
        let options: String = options.collect();
        let arguments = format!("{} {}", spec.name, spec.arguments);
        usage += &format!(
            "  {}{options}\n      {}\n",
            arguments.trim_end(),
            spec.about
        );
    }
    format!("{usage}\n{NOTES}\n\n{MAINTENANCE}")
}

fn print(text: &str) -> Result<()> {
    let printed = writeln!(io::stdout().lock(), "{text}");
    match printed {
        // Whoever reads has enough, such as `head`.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        printed => Ok(printed?),
    }
}

fn open(dir: &str) -> Result<Script> {
    Ok(Script::open(Path::new(dir), Durability::PowerLoss)?)
}

fn author() -> ClientId {
    "cli".to_owned().into()
}

fn namespace(name: &str) -> Result<Namespace> {
    Ok(Namespace::try_from(name.to_owned())?)
}

fn check_plugin(plugin: &str, source: Tier) -> Result<()> {
    let report = viiiv_plugin_check::check(Path::new(plugin), source)?;
    let manifest = &report.manifest;
    println!(
        "{} {} ({:?}), namespace {}",
        manifest.id.as_str(),
        manifest.version,
        manifest.tier,
        manifest.namespace.as_str()
    );
    for capability in &manifest.capabilities {
        println!("needs approval: {capability}");
    }
    for violation in &report.violations {
        println!("violation: {violation}");
    }
    println!("{} calls", report.calls);
    if report.violations.is_empty() {
        Ok(())
    } else {
        Err("the plugin violates the contract".into())
    }
}
