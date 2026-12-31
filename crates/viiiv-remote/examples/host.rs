//! A Host without a window, for trying and testing the relay and the phone app.
//!
//! `cargo run -p viiiv-remote --example host -- <relay> <data-dir> [rows]`
//!
//! Every line on stdin is a command that is answered with one line of JSON.

use std::error::Error;
use std::io::{Write, stdin, stdout};
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use viiiv_core::{ClientId, Durability, Edit, Kind, NewRow, RowId, Script, Time, Ver};
use viiiv_host::{Account, Desk, Place, Role, ScriptKey, Servers, default_script};
use viiiv_plugin_host::{Origin, PluginId};
use viiiv_remote::{Grant, OFFICIAL_RELAY, Remote};

const HELP: &str = "\
offer [grant]         make a pairing code. The grant is JSON, and everything if it is missing
grant <at> <grant>    change what a device may do, which is named by its place in the list
view                  show the link and the devices
revoke                end every pairing
relay [url]           change the relay, or turn the link off
projects              show the projects and their scripts
project <name>        make a project
register <dir>        add a folder as a project
unregister <project>  take the folder off the list
script <project> <name>  make a script
open <project> <script>  work on another script
scripts               show the scripts that are in memory
people                show who else has the script open
select <row>          select a row as the desktop does
rows <start> <count>  show rows
insert <text>         add a row as the desktop does
text <row> <text>     change a row as the desktop does
store                 show the plugins and the offers
voicevox [origin]     install and approve the VOICEVOX plugin
account               show the account
sign-in               start to sign in, and show the page that a browser has to open on this PC
return <url>          finish to sign in with the URL that the browser went back to
refresh               ask for the current plan
sign-out              forget the account

The relay may be `official`, which needs an account.
VIIIV_CATALOG_URL names another catalog than the one of the last release, and VIIIV_CATALOG_PUBKEY its key.
VIIIV_AUTH_URL, VIIIV_API_URL and VIIIV_RELAY_URL name other servers than the official ones.";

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
        let key = std::env::var("VIIIV_CATALOG_PUBKEY").unwrap_or_default();
        desk = desk.with_catalog(catalog, key);
    }
    let desk = Arc::new(desk);
    let mut place = sit(&desk, &ScriptKey::default())?;
    let named = |name, official: &str| std::env::var(name).unwrap_or(official.to_owned());
    let servers = Servers {
        auth: &named("VIIIV_AUTH_URL", Servers::OFFICIAL.auth),
        api: &named("VIIIV_API_URL", Servers::OFFICIAL.api),
    };
    let page = Arc::new(Mutex::new(String::new()));
    let shown = page.clone();
    let browser = move |url: &str| {
        url.clone_into(&mut shown.lock().expect("no thread panics"));
        Ok(())
    };
    let account = Account::open(dir, servers, Box::new(browser))?;
    desk.use_account(account.clone());
    let official = named("VIIIV_RELAY_URL", OFFICIAL_RELAY);
    let remote = Remote::start(desk.clone(), account.clone(), &official, dir)?;
    remote.set_relay(Some(relay.clone()))?;
    for line in stdin().lines() {
        let answer = run(&desk, &mut place, &account, &page, &remote, line?.trim());
        let answer = answer.unwrap_or_else(|error| json!({ "error": error.to_string() }));
        writeln!(stdout(), "{answer}")?;
    }
    Ok(())
}

fn sit(desk: &Arc<Desk>, key: &ScriptKey) -> Result<Place> {
    Ok(desk
        .seat(key)?
        .join("desktop", 0, "PC", Role::Owner, |_| ()))
}

/// Makes all rows with one commit, unless the script is already there.
fn fill(dir: &Path, rows: usize) -> Result<()> {
    if rows == 0 || dir.join("script.jsonl").try_exists()? {
        return Ok(());
    }
    let rows = (1..=rows).map(|at| NewRow {
        kind: Kind::Line,
        text: format!("これは{at}行目の台詞です。").into(),
        time: Time::default(),
        ext: Vec::new(),
    });
    let rows = rows.collect();
    let mut script = Script::create(dir, Durability::PowerLoss)?;
    script.edit(&desktop(), vec![Edit::Insert { after: None, rows }])?;
    script.flush()?;
    Ok(())
}

fn grant(json: &str) -> Result<Grant> {
    let everything = r#"{ "role": "owner", "scope": { "type": "allProjects" } }"#;
    let json = if json.is_empty() { everything } else { json };
    Ok(serde_json::from_str(json)?)
}

fn run(
    desk: &Arc<Desk>,
    place: &mut Place,
    account: &Arc<Account>,
    page: &Mutex<String>,
    remote: &Remote,
    line: &str,
) -> Result<Value> {
    let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
    match command {
        "offer" => remote.offer(grant(rest)?)?,
        "grant" => {
            let (at, json) = rest.split_once(' ').ok_or(HELP)?;
            let devices = remote.view().devices;
            let device = devices.get(at.parse::<usize>()?).ok_or(HELP)?;
            remote.set_grant(&device.id, &grant(json)?)?;
        }
        "view" => {}
        "revoke" => {
            for device in remote.view().devices {
                remote.revoke(&device.id)?;
            }
        }
        "relay" => remote.set_relay((!rest.is_empty()).then(|| rest.to_owned()))?,
        "projects" => return Ok(serde_json::to_value(desk.projects()?)?),
        "project" => return Ok(serde_json::to_value(desk.create_project(rest)?)?),
        "register" => return Ok(serde_json::to_value(desk.register_project(rest, true)?)?),
        "unregister" => desk.unregister_project(&rest.to_owned().try_into()?)?,
        "script" | "open" => {
            let (project, script) = rest.split_once(' ').ok_or(HELP)?;
            let project = project.to_owned().try_into()?;
            let script = script.to_owned().try_into()?;
            if command == "script" {
                let key = desk.create_script(project, script)?;
                return Ok(serde_json::to_value(key)?);
            }
            *place = sit(desk, &ScriptKey { project, script })?;
        }
        "scripts" => return Ok(serde_json::to_value(desk.open_scripts())?),
        "people" => return Ok(serde_json::to_value(place.others())?),
        "select" => place.select(Some(RowId(rest.parse()?))),
        "insert" => place.seat().edit(&desktop(), |session| {
            let added = session.insert(&desktop(), None, Kind::Line, rest);
            added.map(|_| ())
        })?,
        "rows" => {
            let (start, count) = rest.split_once(' ').ok_or(HELP)?;
            let (start, count) = (start.parse()?, count.parse()?);
            let window = place.seat().with(|session| session.window(start, count))?;
            return Ok(serde_json::to_value(window)?);
        }
        "text" => {
            let (row, text) = rest.split_once(' ').ok_or(HELP)?;
            let row = RowId(row.parse()?);
            place.seat().edit(&desktop(), |session| {
                session.set_text(&desktop(), row, text, Ver::MAX)
            })?;
        }
        "account" => return Ok(serde_json::to_value(account.view())?),
        "sign-in" => {
            account.start_sign_in()?;
            let page = page.lock().expect("no thread panics");
            return Ok(json!({ "page": *page }));
        }
        "return" => account.finish_sign_in(rest)?,
        "refresh" => account.refresh()?,
        "sign-out" => account.sign_out()?,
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
