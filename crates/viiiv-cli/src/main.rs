mod bench;

use std::collections::BTreeMap;
use std::error::Error;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::process::ExitCode;

use viiiv_core::{
    ClientId, Durability, Edit, ExtValue, FieldEdit, Kind, Namespace, NewRow, RowId, Script, Time,
};
use viiiv_plugin_host::Tier;

const USAGE: &str = "\
usage:
  viiiv init <script-dir>
  viiiv list <script-dir> [query]
  viiiv add <script-dir> <line|section> <text> [after-id]
  viiiv update <script-dir> <id> <text>
  viiiv set-ext <script-dir> <id> <namespace> <json>
  viiiv unset-ext <script-dir> <id> <namespace>
  viiiv delete <script-dir> <id>
  viiiv flush <script-dir>
  viiiv gc <script-dir>
  viiiv bench <new-script-dir> <rows>
  viiiv plugin pack <module.wasm> <plugin.wasm>
  viiiv plugin check <plugin.wasm> [built-in|official|verified|third-party]";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> Result<()> {
    match args {
        ["init", dir] => {
            Script::create(Path::new(dir), Durability::PowerLoss)?;
            Ok(())
        }
        ["list", dir] => list(&open(dir)?, ""),
        ["list", dir, query] => list(&open(dir)?, query),
        ["add", dir, kind, text] => {
            let script = open(dir)?;
            let last = script.rows().last();
            add(script, kind, text, last)
        }
        ["add", dir, kind, text, after] => add(open(dir)?, kind, text, Some(row_id(after)?)),
        ["update", dir, id, text] => edit(
            dir,
            Edit::Field(FieldEdit::SetText {
                id: row_id(id)?,
                text: (*text).into(),
            }),
        ),
        ["set-ext", dir, id, ns, json] => {
            let value = ExtValue::parse((*json).to_owned())?;
            edit(
                dir,
                Edit::Field(FieldEdit::SetExt {
                    id: row_id(id)?,
                    ns: namespace(ns)?,
                    value,
                }),
            )
        }
        ["unset-ext", dir, id, ns] => edit(
            dir,
            Edit::Field(FieldEdit::UnsetExt {
                id: row_id(id)?,
                ns: namespace(ns)?,
            }),
        ),
        ["delete", dir, id] => edit(dir, Edit::Delete { id: row_id(id)? }),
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
        _ => Err(USAGE.into()),
    }
}

fn open(dir: &str) -> Result<Script> {
    Ok(Script::open(Path::new(dir), Durability::PowerLoss)?)
}

fn author() -> ClientId {
    "cli".to_owned().into()
}

fn row_id(id: &str) -> Result<RowId> {
    Ok(RowId(id.parse()?))
}

fn namespace(name: &str) -> Result<Namespace> {
    Ok(Namespace::try_from(name.to_owned())?)
}

fn edit(dir: &str, edit: Edit) -> Result<()> {
    open(dir)?.edit(&author(), vec![edit])?;
    Ok(())
}

fn add(mut script: Script, kind: &str, text: &str, after: Option<RowId>) -> Result<()> {
    let kind = match kind {
        "line" => Kind::Line,
        "section" => Kind::Section,
        _ => return Err(USAGE.into()),
    };
    let row = NewRow {
        kind,
        text: text.into(),
        time: Time::default(),
        ext: Vec::new(),
    };
    let commit = script.edit(
        &author(),
        vec![Edit::Insert {
            after,
            rows: vec![row],
        }],
    )?;
    println!("{}", commit.first_id);
    Ok(())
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

fn list(script: &Script, query: &str) -> Result<()> {
    let mut cells = Vec::new();
    for ns in script.namespaces() {
        cells.push((ns, script.all_ext(ns)?));
    }
    let mut out = BufWriter::new(io::stdout().lock());
    for row in script.rows().search(query) {
        let ext = cells
            .iter()
            .filter_map(|(ns, cells)| Some((ns.as_str(), &cells.get(&row.id)?.value)));
        let line = Listed {
            row,
            ext: ext.collect(),
        };
        serde_json::to_writer(&mut out, &line)?;
        out.write_all(b"\n")?;
    }
    Ok(out.flush()?)
}

#[derive(serde::Serialize)]
struct Listed<'a> {
    #[serde(flatten)]
    row: &'a viiiv_core::Row,
    ext: BTreeMap<&'a str, &'a ExtValue>,
}
