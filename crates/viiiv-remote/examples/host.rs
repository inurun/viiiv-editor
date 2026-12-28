//! A Host without a window, for trying and testing the relay and the phone app.
//!
//! `cargo run -p viiiv-remote --example host -- <relay> <data-dir> [rows]`
//!
//! Every line on stdin is a command that is answered with one line of JSON.

use std::error::Error;
use std::io::{ErrorKind, Write, stdin, stdout};
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use viiiv_core::{ClientId, Durability, Edit, Kind, NewRow, RowId, Script, Ver};
use viiiv_host::{Account, Desk, OFFICIAL_CLOUD, default_script};
use viiiv_plugin_host::{Origin, PluginId};
use viiiv_remote::{OFFICIAL_RELAY, Remote};

const HELP: &str = "\
offer                 make a pairing code
view                  show the link and the devices
revoke                end every pairing
relay [url]           change the relay, or turn the link off
open [dir]            open another script
rows <start> <count>  show rows
text <row> <text>     change a row as the desktop does
store                 show the plugins and the offers
voicevox [origin]     install and approve the VOICEVOX plugin
account               show the account
email <address>       ask for a code to sign in
code <code>           sign in with the code
refresh               ask for the current plan
sign-out              forget the account
sign-out-all          end the sessions of the account on every device

The relay may be `official`, which needs an account.
VIIIV_CATALOG_URL names another catalog than the one of the last release.
VIIIV_API_URL and VIIIV_RELAY_URL name another cloud and official relay.";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn desktop() -> ClientId {
    "desktop".to_owned().into()
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (relay, dir, rows) = match args.as_slice() {
        [relay, dir] => (relay, Path::new(dir), 0),
        [relay, dir, rows] => (relay, Path::new(dir), rows.parse()?),
        _ => return Err("usage: host <relay> <data-dir> [rows]".into()),
    };
    fill(&default_script(dir), rows)?;
    let mut desk = Desk::new(dir.to_owned());
    if let Ok(catalog) = std::env::var("VIIIV_CATALOG_URL") {
        desk = desk.with_catalog(catalog);
    }
    let desk = Arc::new(desk);
    desk.open(&desktop(), "")?;
    let named = |name, official: &str| std::env::var(name).unwrap_or(official.to_owned());
    let cloud = named("VIIIV_API_URL", OFFICIAL_CLOUD);
    let no_browser = |_: &str| Err(ErrorKind::Unsupported.into());
    let account = Account::open(dir, &cloud, Box::new(no_browser))?;
    let official = named("VIIIV_RELAY_URL", OFFICIAL_RELAY);
    let remote = Remote::start(desk.clone(), account.clone(), &official, dir)?;
    remote.set_relay(Some(relay.clone()))?;
    for line in stdin().lines() {
        let answer = run(&desk, &account, &remote, line?.trim());
        let answer = answer.unwrap_or_else(|error| json!({ "error": error.to_string() }));
        writeln!(stdout(), "{answer}")?;
    }
    Ok(())
}

/// Makes all rows with one commit, unless the script is already there.
fn fill(dir: &Path, rows: usize) -> Result<()> {
    if rows == 0 || dir.join("script.jsonl").try_exists()? {
        return Ok(());
    }
    let rows = (1..=rows).map(|at| NewRow {
        kind: Kind::Line,
        text: format!("これは{at}行目の台詞です。").into(),
        ext: Vec::new(),
    });
    let rows = rows.collect();
    let mut script = Script::create(dir, Durability::PowerLoss)?;
    script.edit(&desktop(), vec![Edit::Insert { after: None, rows }])?;
    script.flush()?;
    Ok(())
}

fn run(desk: &Desk, account: &Account, remote: &Remote, line: &str) -> Result<Value> {
    let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
    match command {
        "offer" => remote.offer()?,
        "view" => {}
        "revoke" => {
            for device in remote.view().devices {
                remote.revoke(&device.id)?;
            }
        }
        "relay" => remote.set_relay((!rest.is_empty()).then(|| rest.to_owned()))?,
        "open" => desk.open(&desktop(), rest)?,
        "rows" => {
            let (start, count) = rest.split_once(' ').ok_or(HELP)?;
            let (start, count) = (start.parse()?, count.parse()?);
            let window = desk.with(|session| session.window(start, count))?;
            return Ok(serde_json::to_value(window)?);
        }
        "text" => {
            let (row, text) = rest.split_once(' ').ok_or(HELP)?;
            let row = RowId(row.parse()?);
            desk.edit(&desktop(), |session| {
                session.set_text(&desktop(), row, text, Ver::MAX)
            })?;
        }
        "account" => return Ok(serde_json::to_value(account.view())?),
        "email" => account.start_email(rest)?,
        "code" => account.verify_email(rest)?,
        "refresh" => account.refresh()?,
        "sign-out" => account.sign_out()?,
        "sign-out-all" => account.sign_out_everywhere()?,
        "store" => return Ok(serde_json::to_value(desk.store()?)?),
        "voicevox" => {
            let id = PluginId::try_from("viiiv.voicevox".to_owned())?;
            let store = serde_json::to_value(desk.store()?)?;
            let mut offers = store["offers"].as_array().into_iter().flatten();
            if let Some(offer) = offers.find(|offer| offer["id"] == id.as_str()) {
                let sha256 = serde_json::from_value(offer["sha256"].clone())?;
                desk.install_plugin(&id, sha256, || true)?;
            }
            desk.decide(&id, |settings, manifest| {
                settings.approve(manifest, &manifest.capabilities)
            })?;
            if !rest.is_empty() {
                let origin = Origin::try_from(rest.to_owned())?;
                desk.decide(&id, |settings, manifest| {
                    settings.set_origin(manifest, "engine", Some(origin))
                })?;
            }
        }
        _ => return Err(HELP.into()),
    }
    Ok(serde_json::to_value(remote.view())?)
}
