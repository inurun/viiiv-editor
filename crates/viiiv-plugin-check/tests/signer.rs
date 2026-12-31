mod common;

use std::fs;

use common::*;
use serde_json::json;
use viiiv_plugin_check::Signer;
use viiiv_plugin_host::WasmHash;

#[test]
fn a_release_is_signed_only_if_an_app_would_take_every_plugin() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let wasm = fs::read(f.hostile("verified")).unwrap();
    fs::write(dir.path().join("a.wasm"), &wasm).unwrap();
    let publish = |version: &str, sha256: String| {
        let plugin = json!({
            "id": "com.example.hostile", "version": version, "tier": "verified",
            "name": "Test", "description": "", "url": "a.wasm", "sha256": sha256,
        });
        let catalog = json!({ "format": 1, "plugins": [plugin] }).to_string();
        fs::write(dir.path().join("plugins.json"), catalog).unwrap();
    };
    let signer = Signer::generate().unwrap();
    let key = signer.public().unwrap();
    let signature = dir.path().join("plugins.json.sig");
    let sha256 = WasmHash::of(&wasm).to_string();
    for (version, sha256) in [("0.1.0", "ab".repeat(32)), ("0.2.0", sha256.clone())] {
        publish(version, sha256);
        assert!(signer.release(dir.path(), &key).is_err());
    }
    publish("0.1.0", sha256);
    let other = Signer::generate().unwrap().public().unwrap();
    assert!(signer.release(dir.path(), &other).is_err(), "another key");
    assert!(!signature.exists());
    assert_eq!(signer.release(dir.path(), &key).unwrap(), 1);
    assert!(signature.exists());
}
