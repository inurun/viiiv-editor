use std::error::Error;
use std::path::Path;
use std::process::Command;
use std::{env, fs};

use wit_component::ComponentEncoder;

const ROOT: &str = "../..";
const PLUGINS: [&str; 12] = [
    "aivoice2",
    "audio-export",
    "cloud-check",
    "cloud-prosody",
    "coeiroink",
    "plain-speaker",
    "subtitle",
    "templates",
    "timeline",
    "voicepeak",
    "voicevox",
    "voisona",
];
const SOURCES: [&str; 6] = [
    "Cargo.lock",
    "Cargo.toml",
    "crates/viiiv-aivoice2",
    "crates/viiiv-plugin",
    "plugins",
    "wit",
];

/// Writes `<plugin>.wasm` to `OUT_DIR`, from where the crate includes it.
fn main() -> Result<(), Box<dyn Error>> {
    for source in SOURCES {
        println!("cargo:rerun-if-changed={ROOT}/{source}");
    }
    let out = env::var("OUT_DIR")?;
    let out = Path::new(&out);
    // The outer cargo holds the lock of its own target folder.
    let target = out.join("plugins");
    let status = Command::new(env::var("CARGO")?)
        .args(["build", "--locked", "--profile", "plugin"])
        .args(["--target", "wasm32-unknown-unknown"])
        .args(PLUGINS.iter().flat_map(|name| ["-p", name]))
        .arg("--target-dir")
        .arg(&target)
        .current_dir(ROOT)
        // Clippy and flags for the PC do not apply to the plugins.
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .status()?;
    if !status.success() {
        return Err("the plugins do not build".into());
    }
    let built = target.join("wasm32-unknown-unknown/plugin");
    for name in PLUGINS {
        let module = fs::read(built.join(name.replace('-', "_")).with_extension("wasm"))?;
        let mut encoder = ComponentEncoder::default().validate(true).module(&module)?;
        fs::write(out.join(name).with_extension("wasm"), encoder.encode()?)?;
    }
    Ok(())
}
