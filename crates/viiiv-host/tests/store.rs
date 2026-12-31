use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;
use tracing_subscriber::fmt::MakeWriter;
use viiiv_core::{ClientId, Kind, RowId, Ver};
use viiiv_host::{Desk, Permit, ScriptKey, Seat, Session, default_script};
use viiiv_plugin_check::Signer;
use viiiv_plugin_host::{Event, PluginId, SlotValue, Text, WasmHash};

const PLUGIN: &str = "com.example.hostile";
const SECRET: &str = "秘密の台詞";

/// A release of the test plugin. See `release` in its source.
fn wasm(release: &str) -> Vec<u8> {
    static MODULE: OnceLock<Vec<u8>> = OnceLock::new();
    let module = MODULE.get_or_init(|| {
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).parent().unwrap();
        let status = Command::new(env!("CARGO"))
            .args(["build", "--locked", "--profile", "plugin"])
            .args(["--target", "wasm32-unknown-unknown", "-p", "hostile-plugin"])
            .arg("--target-dir")
            .arg(target)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status();
        assert!(status.unwrap().success());
        fs::read(target.join("wasm32-unknown-unknown/plugin/hostile_plugin.wasm")).unwrap()
    });
    let mut module = module.clone();
    let mut windows = module.windows(9);
    let at = windows.position(|bytes| bytes == b"flaw=none").unwrap();
    let flaw = format!("flaw={release:19}");
    module[at..at + flaw.len()].copy_from_slice(flaw.as_bytes());
    viiiv_plugin_check::pack(&module).unwrap()
}

fn entry(id: &str, tier: &str, version: &str, wasm: &[u8]) -> Value {
    json!({
        "id": id,
        "version": version,
        "tier": tier,
        "name": "Test",
        "description": "For tests",
        "url": format!("{version}.wasm"),
        "sha256": WasmHash::of(wasm).to_string(),
    })
}

fn is_wasm(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "wasm")
}

type Files = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

/// Stands in for the releases on GitHub.
struct Server {
    origin: String,
    files: Files,
    signer: Signer,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let files = Files::default();
        let served = files.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let request = lines.next().unwrap_or_default();
                lines.take_while(|line| !line.is_empty()).for_each(drop);
                let path = request.split(' ').nth(1).unwrap_or_default();
                let body = served.lock().unwrap().get(path).cloned();
                let status = if body.is_some() {
                    "200 OK"
                } else {
                    "404 Not Found"
                };
                let body = body.unwrap_or_default();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                // The Host hangs up on a body that is too large.
                let _ = stream.write_all(&[head.as_bytes(), &body].concat());
            }
        });
        let signer = Signer::generate().unwrap();
        Self {
            origin,
            files,
            signer,
        }
    }

    fn put(&self, path: &str, body: Vec<u8>) {
        self.files.lock().unwrap().insert(path.to_owned(), body);
    }

    fn publish(&self, entry: &Value) {
        let catalog = json!({ "format": 1, "plugins": [entry] });
        let catalog = catalog.to_string().into_bytes();
        self.put("/plugins.json.sig", self.sign(&catalog));
        self.put("/plugins.json", catalog);
    }

    fn sign(&self, catalog: &[u8]) -> Vec<u8> {
        self.signer.sign(catalog).unwrap().into_bytes()
    }

    fn body(&self, path: &str) -> Vec<u8> {
        self.files.lock().unwrap()[path].clone()
    }

    /// Offers one release of the test plugin.
    fn release(&self, release: &str, tier: &str, version: &str) {
        let wasm = wasm(release);
        self.publish(&entry(PLUGIN, tier, version, &wasm));
        self.put(&format!("/{version}.wasm"), wasm);
    }
}

struct Host {
    dir: TempDir,
    server: Server,
    desk: Arc<Desk>,
    seat: Seat,
}

fn author() -> ClientId {
    "desktop".to_owned().into()
}

fn id(id: &str) -> PluginId {
    id.to_owned().try_into().unwrap()
}

fn open(dir: &Path, server: &Server) -> Arc<Desk> {
    let catalog = format!("{}/plugins.json", server.origin);
    Arc::new(Desk::new(dir.to_owned()).with_catalog(catalog, server.signer.public().unwrap()))
}

impl Host {
    fn open(dir: TempDir, server: Server) -> Self {
        let desk = open(dir.path(), &server);
        let seat = desk.seat(&ScriptKey::default()).unwrap();
        Self {
            dir,
            server,
            desk,
            seat,
        }
    }

    fn start() -> Self {
        // Builds the plugin first: a process that starts holds the lock of a script open for a moment.
        wasm("none");
        let dir = tempfile::tempdir().unwrap();
        let server = Server::start();
        Self::open(dir, server)
    }

    fn restart(self) -> Self {
        let Self {
            dir,
            server,
            desk,
            seat,
        } = self;
        drop(seat);
        drop(Arc::into_inner(desk).expect("no job runs"));
        Self::open(dir, server)
    }

    fn store(&self) -> Value {
        serde_json::to_value(self.desk.store().unwrap()).unwrap()
    }

    fn find(&self, list: &str, id: &str) -> Value {
        let store = self.store();
        let mut found = store[list].as_array().unwrap().iter();
        let found = found.find(|item| item["id"] == id);
        found.cloned().unwrap_or_default()
    }

    fn plugin(&self) -> Value {
        self.find("plugins", PLUGIN)
    }

    /// The update or the plugin that the store offers after asking for the catalog.
    fn offer(&self) -> Value {
        self.desk.refresh_store().unwrap();
        match &self.plugin()["update"] {
            Value::Null => self.find("offers", PLUGIN),
            update => update.clone(),
        }
    }

    fn install(&self, offer: &Value) -> Result<(), Text> {
        let plugin = id(offer["id"].as_str().expect("an offer"));
        let sha256 = serde_json::from_value(offer["sha256"].clone()).unwrap();
        self.desk.install_plugin(&plugin, sha256, || true)
    }

    fn approve(&self) {
        let shown = serde_json::from_value(self.pending()).unwrap();
        let approved = self.desk.decide(&id(PLUGIN), |settings, manifest| {
            settings.approve(manifest, &shown)
        });
        approved.unwrap();
    }

    fn pending(&self) -> Value {
        self.plugin()["pending"].clone()
    }

    fn pending_count(&self) -> usize {
        self.pending().as_array().unwrap().len()
    }

    fn insert(&self, text: &str) -> RowId {
        let author = author();
        let insert = |session: &mut Session| session.insert(&author, None, Kind::Line, text);
        self.seat.edit(&author, insert).unwrap()
    }

    /// Makes the plugin write to the row after `row`.
    fn write(&self, row: RowId) -> Result<(), Text> {
        let slot = "slider".to_owned();
        let value = SlotValue::Number(0.5);
        let event = Event::SlotChanged {
            view: row.into(),
            slot,
            value,
        };
        self.seat.send(
            &author(),
            Ver::MAX,
            &id(PLUGIN),
            row.into(),
            event,
            Permit::always(),
        )
    }

    /// The Persisted files of the script after everything is written back.
    fn persisted(&self) -> BTreeMap<PathBuf, String> {
        self.seat.with(Session::flush).unwrap().unwrap();
        let files = fs::read_dir(default_script(self.dir.path())).unwrap();
        let files = files.map(|file| file.unwrap().path());
        let files = files.filter(|path| path.extension().is_some_and(|e| e == "jsonl"));
        files
            .map(|path| (path.clone(), fs::read_to_string(&path).unwrap()))
            .collect()
    }

    fn packages(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(self.dir.path().join("plugins/packages")).unwrap();
        let files = files.map(|file| file.unwrap().path());
        files.filter(|path| is_wasm(path)).collect()
    }
}

#[test]
fn a_plugin_is_installed_updated_approved_again_and_removed_without_losing_persisted_data() {
    let host = Host::start();
    host.desk.refresh_store().unwrap();
    let state = &host.store()["catalog"]["state"];
    assert_eq!(state, "failed", "nothing is released yet");
    let built_in = host.find("plugins", "viiiv.plain-speaker");
    assert_eq!(built_in["tier"], "built-in");
    assert_eq!(host.find("offers", "viiiv.voicevox")["tier"], "official");

    host.server.release("verified", "verified", "0.1.0");
    let offer = host.offer();
    assert_eq!([&offer["tier"], &offer["version"]], ["verified", "0.1.0"]);
    assert_eq!(host.store()["catalog"]["state"], "read");
    host.install(&offer).unwrap();
    assert_eq!(host.find("offers", PLUGIN), Value::Null);
    assert_eq!(host.plugin()["approved"], json!([]));
    assert_eq!(host.pending_count(), 3);
    host.approve();

    let row = host.insert("a");
    host.insert("b");
    host.write(row).unwrap();
    let written = host.persisted();

    let host = host.restart();
    assert_eq!(host.pending(), json!([]));
    host.server.release("verified-v2", "verified", "0.2.0");
    let update = host.offer();
    assert_eq!(update["version"], "0.2.0");
    let version = &host.plugin()["version"];
    assert_eq!(version, "0.1.0", "nothing is updated by itself");
    host.install(&update).unwrap();
    assert_eq!(host.plugin()["version"], "0.2.0");
    let added = json!([{ "read-ext": "speed" }]);
    assert_eq!(host.pending(), added, "only the new one is asked");
    assert_eq!(host.packages().len(), 1);
    assert_eq!(host.persisted(), written);
    host.approve();

    host.server.release("verified-v3", "verified", "0.3.0");
    host.install(&host.offer()).unwrap();
    let pending = host.pending();
    assert_eq!(host.pending_count(), 1, "{pending}");
    let route = &pending[0]["connect-http"]["routes"][0];
    assert_eq!(route["path"], "/changed");
    let host = host.restart();
    assert_eq!(host.pending(), pending);
    host.write(row).unwrap();
    let written = host.persisted();
    let has_ext = |(_, body): &(&PathBuf, &String)| body.contains("[1,2]");
    let (ext_file, ext) = written.iter().find(has_ext).expect("the plugin wrote");

    host.desk.remove_plugin(&id(PLUGIN)).unwrap();
    assert!(host.write(row).is_err());
    assert_eq!(host.plugin(), Value::Null);
    assert!(host.packages().is_empty());
    assert_eq!(host.persisted(), written);
    host.insert("c");
    let host = host.restart();
    let kept = host.persisted();
    assert!(kept.keys().eq(written.keys()));
    assert_eq!(&kept[ext_file], ext, "nobody needs the plugin to keep it");

    host.install(&host.offer()).unwrap();
    assert_eq!(host.pending_count(), 3, "a removed plugin is asked anew");
}

#[test]
fn a_changed_or_mislabelled_file_is_refused_and_leaves_the_old_version() {
    let host = Host::start();
    host.server.release("verified", "verified", "0.1.0");
    host.install(&host.offer()).unwrap();
    host.approve();
    let before = host.plugin();

    let update = wasm("verified-v2");
    host.server.release("verified-v2", "verified", "0.2.0");
    let offer = host.offer();
    let changed = [&update[..], &[0]].concat();
    host.server.put("/0.2.0.wasm", changed);
    assert!(
        host.install(&offer)
            .unwrap_err()
            .get("en")
            .contains("SHA-256")
    );
    host.server.put("/0.2.0.wasm", vec![0; (16 << 20) + 1]);
    assert!(
        host.install(&offer)
            .unwrap_err()
            .get("en")
            .contains("too large")
    );
    let mut fewer = entry(PLUGIN, "verified", "0.2.0", &update);
    fewer["surfaces"] = json!(["inspector"]);
    host.server.publish(&fewer);
    host.server.put("/0.2.0.wasm", update.clone());
    host.desk.refresh_store().unwrap();
    let told = host.plugin()["update"].clone();
    assert_eq!(told["surfaces"], json!(["inspector"]));
    assert!(host.install(&told).is_err(), "it shows more than was told");

    let other = "com.example.other";
    for (id, tier, version, wasm) in [
        (PLUGIN, "verified", "0.2.0", wasm("verified")),
        (other, "verified", "0.2.0", update.clone()),
        (other, "third-party", "0.1.0", wasm("same-namespace")),
        (PLUGIN, "third-party", "0.2.0", update),
        ("viiiv.extra", "official", "0.1.0", wasm("none-v2")),
        ("viiiv.extra", "official", "0.1.0", wasm("claims-built-in")),
    ] {
        host.server.publish(&entry(id, tier, version, &wasm));
        host.server.put(&format!("/{version}.wasm"), wasm);
        host.desk.refresh_store().unwrap();
        assert_eq!(host.store()["catalog"]["state"], "read");
        let update = host.find("plugins", id)["update"].clone();
        let offers = [host.find("offers", id), update];
        for offer in offers.iter().filter(|offer| !offer.is_null()) {
            assert!(host.install(offer).is_err(), "{id} {tier}");
        }
    }
    // The catalog lists the plugin no more, and only it knows these two.
    let mut after = host.plugin();
    for key in ["name", "description", "category"] {
        after[key] = before[key].clone();
    }
    assert_eq!(after, before);
    assert_eq!(host.packages().len(), 1);
    assert_eq!(host.restart().plugin()["version"], "0.1.0");
}

#[test]
fn a_catalog_that_is_changed_unsigned_or_signed_by_somebody_else_is_refused() {
    let host = Host::start();
    let server = &host.server;
    let stranger = Signer::generate().unwrap();
    server.release("verified", "verified", "0.1.0");
    let (catalog, signature) = (
        server.body("/plugins.json"),
        server.body("/plugins.json.sig"),
    );
    let other = wasm("verified-same");
    let changed = json!({ "format": 1, "plugins": [entry(PLUGIN, "verified", "0.1.0", &other)] });
    let changed = changed.to_string().into_bytes();
    let refused = |catalog: &[u8], signature: Option<Vec<u8>>, reason: &str| {
        server.put("/plugins.json", catalog.to_vec());
        match signature {
            Some(signature) => server.put("/plugins.json.sig", signature),
            None => drop(server.files.lock().unwrap().remove("/plugins.json.sig")),
        }
        host.desk.refresh_store().unwrap();
        let state = host.store()["catalog"].clone();
        assert_eq!(state["state"], "failed", "{reason}");
        let told = state["reason"]["en"].as_str().unwrap();
        assert!(told.contains("no valid signature"), "{reason}: {told}");
    };
    let attacks = || {
        refused(&catalog, None, "no signature");
        refused(&changed, Some(signature.clone()), "another hash");
        refused(&catalog, Some(b"bm9uZQ==".to_vec()), "no such format");
        refused(&catalog, Some(Vec::new()), "empty");
        let by_stranger = stranger.sign(&catalog).unwrap().into_bytes();
        refused(&catalog, Some(by_stranger), "another key");
        let one_more = [&catalog[..], b" "].concat();
        refused(&one_more, Some(signature.clone()), "one more byte");
    };
    attacks();
    assert_eq!(host.find("offers", PLUGIN), Value::Null);

    server.put("/plugins.json", catalog.clone());
    server.put("/plugins.json.sig", signature.clone());
    let offer = host.offer();
    assert_eq!(host.store()["catalog"]["state"], "read");
    attacks();
    assert_eq!(host.find("offers", PLUGIN), offer, "the last one stays");
    server.put("/0.1.0.wasm", other);
    let error = host.install(&offer).unwrap_err();
    assert!(error.get("en").contains("SHA-256"), "{error}");
    assert_eq!(host.plugin(), Value::Null);
}

#[test]
fn a_build_without_a_key_asks_for_no_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/plugins.json", listener.local_addr().unwrap());
    let desk = Desk::new(dir.path().to_owned()).with_catalog(url, String::new());
    desk.refresh_store().unwrap();
    let store = serde_json::to_value(desk.store().unwrap()).unwrap();
    assert_eq!(store["catalog"], json!({ "state": "unconfigured" }));
    assert!(!store["offers"].as_array().unwrap().is_empty());
    let asked = listener.accept().unwrap_err();
    assert_eq!(asked.kind(), std::io::ErrorKind::WouldBlock);
}

#[test]
fn an_update_keeps_the_data_and_every_decision_and_asks_nothing_if_it_needs_no_more() {
    let host = Host::start();
    host.server.release("verified", "verified", "0.1.0");
    host.install(&host.offer()).unwrap();
    host.approve();
    let origin = "http://127.0.0.1:10";
    let decided = host.desk.decide(&id(PLUGIN), |settings, manifest| {
        let origin = origin.to_owned().try_into()?;
        settings.set_origin(manifest, "server", Some(origin))?;
        settings.set_enabled(manifest, false)
    });
    decided.unwrap();
    let data = host.dir.path().join("plugins/data").join(PLUGIN);
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("kept"), "a").unwrap();
    let before = host.plugin();

    host.server.release("verified-same", "verified", "0.2.0");
    host.install(&host.offer()).unwrap();
    let host = host.restart();
    let mut after = host.plugin();
    assert_eq!(after["version"], "0.2.0");
    assert_eq!(after["endpoints"][0]["origin"], origin);
    assert_eq!(fs::read_to_string(data.join("kept")).unwrap(), "a");
    // The catalog is not read yet after the start, and only it knows these.
    for key in ["version", "name", "description", "category"] {
        after[key] = before[key].clone();
    }
    assert_eq!(after, before);
}

#[test]
fn an_update_that_cannot_be_saved_leaves_the_old_version_and_what_it_may_do() {
    let host = Host::start();
    host.server.release("verified", "verified", "0.1.0");
    host.install(&host.offer()).unwrap();
    host.approve();
    let row = host.insert("a");
    host.insert("b");
    // This one changes what it connects to, so the old approval does not fit it.
    host.server.release("verified-v3", "verified", "0.3.0");
    let update = host.offer();
    let before = host.plugin();
    // Nothing can replace a folder with a file.
    let index = host.dir.path().join("plugins/packages/installed.json");
    let saved = fs::read(&index).unwrap();
    fs::remove_file(&index).unwrap();
    fs::create_dir(&index).unwrap();
    assert!(host.install(&update).is_err());
    assert_eq!(host.plugin(), before);
    assert_eq!(host.packages().len(), 1);
    host.write(row).unwrap();

    fs::remove_dir(&index).unwrap();
    fs::write(&index, saved).unwrap();
    let host = host.restart();
    assert_eq!(host.plugin()["version"], "0.1.0");
    assert_eq!(host.pending(), json!([]));
    host.install(&host.offer()).unwrap();
    assert_eq!(host.plugin()["version"], "0.3.0");
}

#[test]
fn an_official_name_needs_an_official_source() {
    let host = Host::start();
    for release in ["official-id", "extra", "claims-built-in", "verified"] {
        let path = host.dir.path().join(release).with_added_extension("wasm");
        fs::write(&path, wasm(release)).unwrap();
        let url = format!("/{release}.wasm");
        host.server.put(&url, wasm(release));
        let url = format!("{}{url}", host.server.origin);
        for from in [path.to_str().unwrap(), &url] {
            assert!(host.desk.sideload_plugin(from, || true).is_err(), "{from}");
        }
    }
    let extra = wasm("extra");
    for (id, tier) in [
        ("viiiv.extra", "verified"),
        ("viiiv.extra", "third-party"),
        (PLUGIN, "official"),
    ] {
        host.server.publish(&entry(id, tier, "0.1.0", &extra));
        host.desk.refresh_store().unwrap();
        assert_eq!(host.store()["catalog"]["state"], "failed");
    }
    let unknown = entry("viiiv.unknown", "built-in", "0.1.0", &extra);
    host.server.publish(&unknown);
    host.desk.refresh_store().unwrap();
    assert_eq!(host.find("offers", "viiiv.unknown"), Value::Null);

    let official = entry("viiiv.extra", "official", "0.1.0", &extra);
    host.server.publish(&official);
    host.server.put("/0.1.0.wasm", extra);
    host.desk.refresh_store().unwrap();
    host.install(&host.find("offers", "viiiv.extra")).unwrap();
    assert_eq!(host.packages().len(), 1);
    let built_in = id("viiiv.plain-speaker");
    assert!(host.desk.remove_plugin(&built_in).is_err());
}

#[test]
fn a_plugin_from_another_source_inherits_no_approval() {
    let host = Host::start();
    let path = host.dir.path().join("plugin.wasm");
    let sideload = |host: &Host, release: &str| {
        fs::write(&path, wasm(release)).unwrap();
        host.desk.sideload_plugin(path.to_str().unwrap(), || true)
    };
    sideload(&host, "none").unwrap();
    let plugin = host.plugin();
    assert_eq!(plugin["tier"], "third-party");
    assert_eq!(plugin["isSideloaded"], true);
    host.approve();
    assert_eq!(host.pending_count(), 0);
    sideload(&host, "none").unwrap();
    assert_eq!(host.pending_count(), 3, "it may be of somebody else");
    host.approve();

    host.server.release("none-v2", "third-party", "0.2.0");
    host.install(&host.offer()).unwrap();
    assert_eq!(host.plugin()["isSideloaded"], false);
    assert_eq!(host.pending_count(), 4);
    host.approve();

    host.server.release("verified-v3", "verified", "0.3.0");
    assert_eq!(host.offer(), Value::Null, "another tier is no update");
    assert_eq!(host.plugin()["movedTo"], "verified", "but it is told");
    host.desk.remove_plugin(&id(PLUGIN)).unwrap();
    host.install(&host.offer()).unwrap();
    assert_eq!(host.plugin()["tier"], "verified");
    assert_eq!(host.plugin()["movedTo"], Value::Null);
    assert_eq!(host.plugin()["approved"], json!([]));
    for release in ["none", "same-namespace"] {
        let error = sideload(&host, release).unwrap_err();
        assert!(error.get("en").contains("already used"), "{error}");
    }
}

#[test]
fn only_files_and_addresses_that_are_safe_to_ask_are_sideloaded() {
    let host = Host::start();
    let folder = host.dir.path().join("folder.wasm");
    fs::create_dir(&folder).unwrap();
    let text = host.dir.path().join("a.txt");
    fs::write(&text, wasm("none")).unwrap();
    for from in [
        "",
        "plugin.wasm",
        "../plugin.wasm",
        "http://192.0.2.1/plugin.wasm",
        "file:///plugin.wasm",
        "https://user:password@example.com/plugin.wasm",
        folder.to_str().unwrap(),
        text.to_str().unwrap(),
    ] {
        assert!(host.desk.sideload_plugin(from, || true).is_err(), "{from}");
    }
    for from in [
        "//server/share/plugin.wasm",
        r"\\server\share\plugin.wasm",
        r"/\server\share\plugin.wasm",
        r"\/server\share\plugin.wasm",
        r"\\?\UNC\server\share\plugin.wasm",
    ] {
        let error = host.desk.sideload_plugin(from, || true).unwrap_err();
        assert!(
            error.get("en").contains("not an https URL or"),
            "{from}: {error}"
        );
    }
    let plugins = host.store()["plugins"].clone();
    let mut plugins = plugins.as_array().unwrap().iter();
    assert!(plugins.all(|plugin| plugin["source"] == "built-in" || plugin["tier"] == "built-in"));
}

#[test]
fn nothing_on_this_pc_is_asked_unless_the_catalog_is_there_too() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Desk::new(dir.path().to_owned());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    for address in ["http://127.0.0.1", "https://127.0.0.1", "https://localhost"] {
        let from = format!("{address}:{port}/delete-all?x=1");
        let error = desk.sideload_plugin(&from, || true).unwrap_err();
        assert!(error.get("en").contains("refused: "), "{from}: {error}");
    }
    let asked = listener.accept().unwrap_err();
    assert_eq!(asked.kind(), std::io::ErrorKind::WouldBlock);
}

#[test]
fn a_plugin_that_is_not_wanted_after_the_download_is_not_installed() {
    let host = Host::start();
    host.server.release("none", "third-party", "0.1.0");
    let sha256 = serde_json::from_value(host.offer()["sha256"].clone()).unwrap();
    let is_asked = Cell::new(false);
    let gone = || {
        is_asked.set(true);
        false
    };
    assert!(host.desk.install_plugin(&id(PLUGIN), sha256, gone).is_err());
    assert!(is_asked.take());
    let from = format!("{}/0.1.0.wasm", host.server.origin);
    assert!(host.desk.sideload_plugin(&from, gone).is_err());
    assert!(is_asked.take());
    assert_eq!(host.plugin(), Value::Null);
    assert!(host.packages().is_empty());
}

#[test]
fn a_removal_that_fails_halfway_leaves_no_running_plugin_with_old_approvals() {
    let host = Host::start();
    host.server.release("verified", "verified", "0.1.0");
    host.install(&host.offer()).unwrap();
    host.approve();
    let row = host.insert("a");
    host.insert("b");
    host.write(row).unwrap();
    // A file in the place of the folder cannot be deleted as one.
    let data = host.dir.path().join("plugins/data").join(PLUGIN);
    let _ = fs::remove_dir_all(&data);
    fs::create_dir_all(data.parent().unwrap()).unwrap();
    fs::write(&data, "").unwrap();
    assert!(host.desk.remove_plugin(&id(PLUGIN)).is_err());
    assert_eq!(host.plugin()["approved"], json!([]));
    assert!(host.write(row).is_err());

    fs::remove_file(&data).unwrap();
    host.desk.remove_plugin(&id(PLUGIN)).unwrap();
    assert_eq!(host.plugin(), Value::Null);
}

#[test]
fn removed_plugins_leave_nothing_in_the_cache() {
    let host = Host::start();
    let cache = || {
        let files = fs::read_dir(host.dir.path().join("plugins/cache")).unwrap();
        files
            .map(|file| file.unwrap().path())
            .collect::<BTreeSet<_>>()
    };
    host.store();
    let before = cache();
    assert!(!before.is_empty(), "the bundled plugins stay");
    host.server.release("verified", "verified", "0.1.0");
    host.install(&host.offer()).unwrap();
    assert!(cache().len() > before.len());
    host.desk.remove_plugin(&id(PLUGIN)).unwrap();
    assert_eq!(cache(), before);
}

#[test]
fn a_file_that_changed_on_the_disk_is_not_run_and_the_others_still_are() {
    let host = Host::start();
    host.server.release("verified", "verified", "0.1.0");
    host.install(&host.offer()).unwrap();
    fs::write(&host.packages()[0], wasm("verified-v2")).unwrap();
    let host = host.restart();
    assert_eq!(host.plugin(), Value::Null);
    let built_in = host.find("plugins", "viiiv.plain-speaker");
    assert_eq!(built_in["isEnabled"], true);
    host.install(&host.offer()).unwrap();
    assert_eq!(host.plugin()["version"], "0.1.0");
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Log {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}

#[test]
fn the_log_names_what_happened_but_no_text_of_a_script() {
    let log = Log::default();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(log.clone());
    // Jobs have their own threads, so only the subscriber of the whole process hears them.
    tracing::subscriber::set_global_default(subscriber.finish()).unwrap();

    let host = Host::start();
    host.server.release("verified", "verified", "0.1.0");
    host.install(&host.offer()).unwrap();
    host.approve();
    let row = host.insert(SECRET);
    host.insert(SECRET);
    host.write(row).unwrap();
    let action = "run".to_owned();
    let event = Event::Action {
        view: row.into(),
        action,
    };
    let plugin = id(PLUGIN);
    host.seat
        .send(
            &author(),
            Ver::MAX,
            &plugin,
            row.into(),
            event,
            Permit::always(),
        )
        .unwrap();
    let is_busy = || {
        let panel = serde_json::to_string(&host.seat.panel(row).unwrap());
        panel.unwrap().contains(r#""isBusy":true"#)
    };
    while is_busy() {
        std::thread::sleep(Duration::from_millis(5));
    }
    host.desk.remove_plugin(&plugin).unwrap();

    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    for event in [
        "script opened",
        "catalog read",
        "plugin installed",
        "plugin decided",
        "plugin loaded",
        "job started",
        "job finished",
        "plugin removed",
    ] {
        assert!(log.contains(event), "{event}");
    }
    for line in log.lines() {
        assert!(serde_json::from_str::<Value>(line).is_ok(), "{line}");
    }
    let dir = host.dir.path().to_str().unwrap();
    for private in [SECRET, "秘密", dir] {
        assert!(!log.contains(private), "{private}");
    }
}
