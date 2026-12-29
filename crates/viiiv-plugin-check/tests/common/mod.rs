#![allow(
    dead_code,
    unreachable_pub,
    reason = "each test binary uses a different part"
)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use tempfile::TempDir;
use viiiv_core::{
    ClientId, Durability, Edit, ExtValue, FieldEdit, Kind, Namespace, NewRow, RowId, Script, Time,
};
use viiiv_plugin_host::{Capability, Folders, Grant, Installed, Limits, Plugin, Runtime, Tier};

pub const FIRST: RowId = RowId(1);

fn module(name: &str) -> Vec<u8> {
    static TARGET: OnceLock<PathBuf> = OnceLock::new();
    let target = TARGET.get_or_init(|| {
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).parent().unwrap();
        let status = Command::new(env!("CARGO"))
            .args(["build", "--locked", "--profile", "plugin"])
            .args(["--target", "wasm32-unknown-unknown"])
            .args([
                "-p",
                "plain-speaker",
                "-p",
                "voicevox",
                "-p",
                "hostile-plugin",
                "-p",
                "my-plugin",
            ])
            .arg("--target-dir")
            .arg(target)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status();
        assert!(status.unwrap().success());
        target.join("wasm32-unknown-unknown/plugin")
    });
    std::fs::read(target.join(name).with_extension("wasm")).unwrap()
}

pub struct Fixture {
    pub dir: TempDir,
    pub runtime: Runtime,
    pub script: Script,
}

impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut script =
            Script::create(&dir.path().join("script"), Durability::ProcessCrash).unwrap();
        let row = |text: &str| NewRow {
            kind: Kind::Line,
            text: text.into(),
            time: Time::default(),
            ext: Vec::new(),
        };
        let rows = ["一", "二", "三", "四"].map(row).into();
        let edit = Edit::Insert { after: None, rows };
        script.edit(&author(), vec![edit]).unwrap();
        Self {
            runtime: open(dir.path()),
            script,
            dir,
        }
    }

    pub fn plain_speaker(&self) -> PathBuf {
        self.pack("plain_speaker", &module("plain_speaker"))
    }

    pub fn voicevox(&self) -> PathBuf {
        self.pack("voicevox", &module("voicevox"))
    }

    pub fn template(&self) -> PathBuf {
        self.pack("my_plugin", &module("my_plugin"))
    }

    pub fn hostile(&self, flaw: &str) -> PathBuf {
        let mut module = module("hostile_plugin");
        let marker = b"flaw=none";
        let mut windows = module.windows(marker.len());
        let at = windows.position(|bytes| bytes == marker).unwrap();
        let flaw = format!("flaw={flaw:19}");
        module[at..at + flaw.len()].copy_from_slice(flaw.as_bytes());
        self.pack(flaw.trim_end(), &module)
    }

    fn pack(&self, name: &str, module: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name).with_added_extension("wasm");
        std::fs::write(&path, viiiv_plugin_check::pack(module).unwrap()).unwrap();
        path
    }

    /// Adds definitions to a plugin that is valid without them.
    pub fn extended(&self, definitions: &str) -> PathBuf {
        let path = self.hostile("none");
        let text = wasmprinter::print_file(&path).unwrap();
        let body = text.trim_end().strip_suffix(')').unwrap();
        let bytes = wat::parse_str(format!("{body}\n{definitions})")).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    pub fn load(&self, wasm: &Path, source: Tier) -> Plugin {
        let installed = self.runtime.inspect(wasm, source).unwrap();
        self.load_approved(&installed, &BTreeSet::new())
    }

    pub fn load_hostile(&self, flaw: &str) -> Plugin {
        self.load(&self.hostile(flaw), Tier::ThirdParty)
    }

    pub fn load_approved(&self, installed: &Installed, approved: &BTreeSet<Capability>) -> Plugin {
        let folders = Folders {
            project: self.dir.path().to_owned(),
            plugin_data: self.dir.path().join("data"),
            work: self.dir.path().join("work"),
        };
        let grant = Grant {
            approved: approved.clone(),
            ..Grant::default()
        };
        self.runtime.load(installed, grant, folders).unwrap()
    }

    pub fn set_ext(&mut self, name: &str, json: &str) {
        let edit = FieldEdit::SetExt {
            id: FIRST,
            ns: ns(name),
            value: ExtValue::parse(json.to_owned()).unwrap(),
        };
        self.script
            .edit(&author(), vec![Edit::Field(edit)])
            .unwrap();
    }
}

pub fn open(dir: &Path) -> Runtime {
    Runtime::open(&dir.join("cache"), Limits::default()).unwrap()
}

pub fn author() -> ClientId {
    "test".to_owned().into()
}

pub fn ns(name: &str) -> Namespace {
    Namespace::try_from(name.to_owned()).unwrap()
}
