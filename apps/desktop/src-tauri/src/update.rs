use std::fmt::Display;
use std::future::Future;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tauri::async_runtime::block_on;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};
use viiiv_host::{Release, Reported, Updates};
use viiiv_plugin_host::Text;

use crate::texts;

const CHECK_LIMIT: Duration = Duration::from_secs(20);
const DOWNLOAD_LIMIT: Duration = Duration::from_mins(30);

/// Updates this app from the endpoints in `tauri.conf.json`.
struct AppUpdates<R: Runtime> {
    app: AppHandle<R>,
    source: Source,
    found: Mutex<Option<Update>>,
}

/// What a development build uses instead of the configuration.
#[derive(Default)]
struct Source {
    url: Option<String>,
    key: Option<String>,
}

/// Nothing without a public key, since no update could be verified.
pub(crate) fn updates<R: Runtime>(app: &AppHandle<R>) -> Option<Box<dyn Updates>> {
    let source = if cfg!(debug_assertions) {
        let read = |name| std::env::var(name).ok();
        Source {
            url: read("VIIIV_UPDATE_URL"),
            key: read("VIIIV_UPDATE_PUBKEY"),
        }
    } else {
        Source::default()
    };
    from(app, source).map(|updates| Box::new(updates) as Box<dyn Updates>)
}

fn from<R: Runtime>(app: &AppHandle<R>, source: Source) -> Option<AppUpdates<R>> {
    let configured = app.config().plugins.0.get("updater");
    let configured = configured.and_then(|updater| updater["pubkey"].as_str());
    let key = source.key.as_deref().or(configured);
    key.filter(|key| !key.is_empty())?;
    Some(AppUpdates {
        app: app.clone(),
        source,
        found: Mutex::default(),
    })
}

impl<R: Runtime> Updates for AppUpdates<R> {
    fn find(&self) -> Reported<Option<Release>> {
        let mut updater = self.app.updater_builder().timeout(CHECK_LIMIT);
        if let Some(url) = &self.source.url {
            let url = url.parse().map_err(report)?;
            updater = updater.endpoints(vec![url]).map_err(report)?;
        }
        if let Some(key) = &self.source.key {
            updater = updater.pubkey(key);
        }
        let updater = updater.build().map_err(report)?;
        let update = wait(updater.check()).map_err(report)?;
        let release = update.as_ref().map(|update| Release {
            version: update.version.clone(),
            notes: update.body.clone().unwrap_or_default(),
        });
        *self.found.lock().unwrap_or_else(PoisonError::into_inner) = update;
        Ok(release)
    }

    fn install(&self, loaded: &(dyn Fn(u8) + Sync)) -> Reported<()> {
        let found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        let mut update = found.clone().ok_or_else(texts::no_update)?;
        drop(found);
        update.timeout = Some(DOWNLOAD_LIMIT);
        let mut received = 0;
        let count = |length: usize, total: Option<u64>| {
            received += length as u64;
            if let Some(total) = total.filter(|total| *total > 0) {
                loaded(u8::try_from(received * 100 / total).unwrap_or(100));
            }
        };
        wait(update.download_and_install(count, || {})).map_err(report)?;
        self.app.request_restart();
        Ok(())
    }
}

/// Commands run inside the async runtime, where waiting for a future is not allowed.
fn wait<T: Send>(future: impl Future<Output = T> + Send) -> T {
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| block_on(future));
        waiting
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

fn report(error: impl Display) -> Text {
    texts::update_failed(&error.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Mutex, PoisonError};

    use serde_json::{Value, json};
    use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
    use viiiv_host::{App, Desk};

    use super::*;

    /// A public key whose private key was thrown away. It verifies nothing that exists.
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDAwMDAwMDAwMDAwMDAwMDAKUldRQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQQo=";

    fn app(key: &str) -> tauri::App<MockRuntime> {
        let mut context = mock_context(noop_assets());
        context.config_mut().version = Some("1.0.0".to_owned());
        context.package_info_mut().version = "1.0.0".parse().unwrap();
        let updater = json!({ "pubkey": key, "endpoints": ["http://127.0.0.1:1"] });
        let plugins = &mut context.config_mut().plugins.0;
        plugins.insert("updater".to_owned(), updater);
        mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap()
    }

    /// Answers every request with the manifest of `version`, whose files are here as well.
    fn serve(version: &str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let platform = json!({ "url": format!("{url}/app"), "signature": "bm9uZQ==" });
        let targets = ["darwin", "linux", "windows"]
            .into_iter()
            .flat_map(|os| ["aarch64", "x86_64"].map(|arch| format!("{os}-{arch}")));
        let platforms: serde_json::Map<_, _> = targets.map(|t| (t, platform.clone())).collect();
        let manifest = json!({ "version": version, "notes": "news", "platforms": platforms });
        let body = manifest.to_string();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let length = body.len();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(format!("{head}{body}").as_bytes());
            }
        });
        url
    }

    fn desk(app: &tauri::App<MockRuntime>, url: Option<String>) -> (tempfile::TempDir, Desk) {
        let dir = tempfile::tempdir().unwrap();
        let source = Source { url, key: None };
        let updates = from(app.handle(), source).map(|u| Box::new(u) as Box<dyn Updates>);
        let desk = Desk::new(dir.path().to_owned())
            .with_catalog("http://127.0.0.1:1/plugins.json".to_owned(), String::new())
            .with_app(App::new("1.0.0", updates));
        (dir, desk)
    }

    /// The first call for a desk compiles its plugins, which can starve a plugin of another test until it times out.
    fn shown(desk: &Desk) -> Value {
        static ALONE: Mutex<()> = Mutex::new(());
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        desk.refresh_store().unwrap();
        serde_json::to_value(desk.store().unwrap()).unwrap()["app"].clone()
    }

    #[test]
    fn a_build_without_a_key_is_not_configured() {
        let app = app("");
        let (_dir, desk) = desk(&app, None);
        let expected = json!({ "version": "1.0.0", "state": "unconfigured" });
        assert_eq!(shown(&desk), expected);
    }

    #[test]
    fn a_newer_manifest_is_shown_and_an_unsigned_file_is_not_installed() {
        let app = app(KEY);
        let (_dir, desk) = desk(&app, Some(serve("1.1.0")));
        let release = json!({ "version": "1.1.0", "notes": "news" });
        let expected = json!({ "version": "1.0.0", "state": "available", "release": release });
        assert_eq!(shown(&desk), expected);
        assert!(desk.update_app("1.2.0").is_err(), "not the shown version");
        assert!(desk.update_app("1.1.0").is_err(), "not signed");
        assert_eq!(shown(&desk), expected);
    }

    #[test]
    fn the_same_version_and_a_missing_server_change_nothing() {
        let app = app(KEY);
        let (_dir, latest) = desk(&app, Some(serve("1.0.0")));
        assert_eq!(shown(&latest)["state"], "latest");
        let (_dir, offline) = desk(&app, None);
        assert_eq!(shown(&offline)["state"], "failed");
    }

    #[test]
    fn the_app_ships_without_a_private_key_and_asks_only_over_https() {
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &config["plugins"]["updater"];
        assert!(updater["pubkey"].is_string());
        assert_eq!(updater["requireSignedVersion"], true);
        let endpoints = updater["endpoints"].as_array().unwrap();
        let mut endpoints = endpoints.iter().map(|url| url.as_str().unwrap());
        assert!(endpoints.all(|url| url.starts_with("https://")));
    }
}
