#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod log;
mod update;

use std::collections::BTreeSet;
use std::fs;
use std::sync::{Arc, LazyLock};

use tauri::async_runtime::spawn_blocking;
use tauri::ipc::{Channel, Response};
use tauri::{Manager, State};
use viiiv_core::{ClientId, Kind, RowId, Ver};
use viiiv_host::{
    Account, AccountView, App, Desk, Match, OFFICIAL_CLOUD, Panel, Reported, Store, Window,
};
use viiiv_plugin_host::{Capability, Event, Origin, PluginId, SlotValue, WasmHash};
use viiiv_remote::{OFFICIAL_RELAY, Remote, RemoteView};

type Managed<'a> = State<'a, Arc<Desk>>;
type Connected<'a> = State<'a, Arc<Remote>>;
type SignedIn<'a> = State<'a, Arc<Account>>;

/// The window of this app among the clients of the Host.
static WINDOW: LazyLock<ClientId> = LazyLock::new(|| "desktop".to_owned().into());

#[tauri::command(async)]
fn open_script(desk: Managed, dir: String) -> Reported<()> {
    desk.open(&WINDOW, &dir)
}

#[tauri::command(async)]
fn window(desk: Managed, start: usize, count: usize) -> Reported<Window> {
    desk.with(|session| session.window(start, count))
}

#[tauri::command(async)]
fn search(desk: Managed, query: String) -> Reported<Vec<Match>> {
    desk.with(|session| session.search(&query))
}

#[tauri::command(async)]
fn insert_row(desk: Managed, after: Option<RowId>, kind: Kind, text: String) -> Reported<RowId> {
    desk.edit(&WINDOW, |session| {
        session.insert(&WINDOW, after, kind, &text)
    })
}

#[tauri::command(async)]
fn delete_row(desk: Managed, id: RowId, base: Ver) -> Reported<()> {
    desk.edit(&WINDOW, |session| session.delete(&WINDOW, id, base))
}

#[tauri::command(async)]
fn set_text(desk: Managed, id: RowId, text: String, base: Ver) -> Reported<()> {
    desk.edit(&WINDOW, |session| {
        session.set_text(&WINDOW, id, &text, base)
    })
}

#[tauri::command(async)]
fn undo(desk: Managed) -> Reported<()> {
    desk.edit(&WINDOW, |session| session.undo(&WINDOW))
}

#[tauri::command(async)]
fn redo(desk: Managed) -> Reported<()> {
    desk.edit(&WINDOW, |session| session.redo(&WINDOW))
}

#[tauri::command(async)]
fn flush(desk: Managed) -> Reported<()> {
    desk.with(|session| session.flush())?
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn panel(desk: Managed, row: RowId) -> Reported<Option<Panel>> {
    desk.panel(row)
}

#[tauri::command(async)]
fn plugin_action(
    desk: Managed,
    plugin: PluginId,
    row: RowId,
    action: String,
    base: Ver,
) -> Reported<()> {
    let event = Event::Action { row, action };
    desk.send(&WINDOW, base, &plugin, row, event)
}

#[tauri::command(async)]
fn plugin_slot(
    desk: Managed,
    plugin: PluginId,
    row: RowId,
    slot: String,
    value: SlotValue,
    base: Ver,
) -> Reported<()> {
    let event = Event::SlotChanged { row, slot, value };
    desk.send(&WINDOW, base, &plugin, row, event)
}

#[tauri::command(async)]
fn artifact(desk: Managed, plugin: PluginId, path: String) -> Reported<Response> {
    let artifact = fs::read(desk.artifact(&plugin, &path)?);
    artifact
        .map(Response::new)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn store(desk: Managed) -> Reported<Store> {
    desk.store()
}

#[tauri::command(async)]
fn watch_store(desk: Managed, changed: Channel<()>) {
    desk.watch_store("window", move || {
        let _ = changed.send(());
    });
}

/// Downloads must not take the threads that answer the other commands.
async fn run(
    desk: Managed<'_>,
    run: impl FnOnce(&Desk) -> Reported<()> + Send + 'static,
) -> Reported<()> {
    let desk = desk.inner().clone();
    let done = spawn_blocking(move || run(&desk)).await;
    done.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn refresh_store(desk: Managed<'_>) -> Reported<()> {
    run(desk, Desk::refresh_store).await
}

#[tauri::command]
async fn install_plugin(desk: Managed<'_>, plugin: PluginId, sha256: WasmHash) -> Reported<()> {
    run(desk, move |desk| {
        desk.install_plugin(&plugin, sha256, || true)
    })
    .await
}

#[tauri::command]
async fn sideload_plugin(desk: Managed<'_>, from: String) -> Reported<()> {
    run(desk, move |desk| desk.sideload_plugin(&from, || true)).await
}

#[tauri::command]
async fn update_app(desk: Managed<'_>, version: String) -> Reported<()> {
    run(desk, move |desk| desk.update_app(&version)).await
}

#[tauri::command(async)]
fn remove_plugin(desk: Managed, plugin: PluginId) -> Reported<()> {
    desk.remove_plugin(&plugin)
}

#[tauri::command(async)]
fn enable_plugin(desk: Managed, plugin: PluginId, is_enabled: bool) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| {
        settings.set_enabled(manifest, is_enabled)
    })
}

#[tauri::command(async)]
fn approve_plugin(desk: Managed, plugin: PluginId, shown: BTreeSet<Capability>) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| {
        settings.approve(manifest, &shown)
    })
}

#[tauri::command(async)]
fn revoke_plugin(desk: Managed, plugin: PluginId) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| settings.revoke(manifest))
}

#[tauri::command(async)]
fn set_origin(
    desk: Managed,
    plugin: PluginId,
    endpoint: String,
    origin: Option<String>,
) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| {
        let origin = origin.map(Origin::try_from).transpose()?;
        settings.set_origin(manifest, &endpoint, origin)
    })
}

#[tauri::command(async)]
fn reload_plugin(desk: Managed, plugin: PluginId) -> Reported<()> {
    desk.decide(&plugin, |_, _| Ok(()))
}

#[tauri::command(async)]
fn watch(desk: Managed, changed: Channel<()>) {
    desk.watch("window", move |by| {
        // The window already knows what it did. Sending fails only while it closes.
        if by != Some(&WINDOW) {
            let _ = changed.send(());
        }
    });
}

#[tauri::command(async)]
fn remote(remote: Connected) -> RemoteView {
    remote.view()
}

#[tauri::command(async)]
fn watch_remote(remote: Connected, changed: Channel<()>) {
    remote.watch(move || {
        let _ = changed.send(());
    });
}

#[tauri::command(async)]
fn set_relay(remote: Connected, relay: Option<String>) -> Reported<()> {
    remote.set_relay(relay)
}

#[tauri::command(async)]
fn offer_pairing(remote: Connected) -> Reported<()> {
    remote.offer()
}

#[tauri::command(async)]
fn cancel_pairing(remote: Connected) {
    remote.cancel_offer();
}

#[tauri::command(async)]
fn revoke_device(remote: Connected, id: String) -> Reported<()> {
    remote.revoke(&id)
}

#[tauri::command(async)]
fn account(account: SignedIn) -> AccountView {
    account.view()
}

#[tauri::command(async)]
fn watch_account(account: SignedIn, changed: Channel<()>) {
    account.watch("window", move || {
        let _ = changed.send(());
    });
}

/// The cloud must not take the threads that answer the other commands.
async fn ask(
    account: SignedIn<'_>,
    ask: impl FnOnce(&Arc<Account>) -> Reported<()> + Send + 'static,
) -> Reported<()> {
    let account = account.inner().clone();
    let done = spawn_blocking(move || ask(&account)).await;
    done.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn start_email(account: SignedIn<'_>, email: String) -> Reported<()> {
    ask(account, move |account| account.start_email(&email)).await
}

#[tauri::command]
async fn verify_email(account: SignedIn<'_>, code: String) -> Reported<()> {
    ask(account, move |account| account.verify_email(&code)).await
}

#[tauri::command]
async fn start_google(account: SignedIn<'_>) -> Reported<()> {
    ask(account, Account::start_google).await
}

#[tauri::command(async)]
fn cancel_sign_in(account: SignedIn) {
    account.cancel_sign_in();
}

#[tauri::command]
async fn refresh_account(account: SignedIn<'_>) -> Reported<()> {
    ask(account, |account| account.refresh()).await
}

#[tauri::command]
async fn sign_out(account: SignedIn<'_>) -> Reported<()> {
    ask(account, |account| account.sign_out()).await
}

/// A release asks only the official servers, because they get the tokens of the account.
fn server(name: &str, official: &str) -> String {
    let other = cfg!(debug_assertions).then(|| std::env::var(name).ok());
    other.flatten().unwrap_or_else(|| official.to_owned())
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let logging = log::start(&app.path().app_log_dir()?);
            if let Err(error) = logging {
                eprintln!("no log: {error}");
            }
            let version = app.package_info().version.to_string();
            tracing::info!(version, "app started");
            let dir = app.path().app_data_dir()?;
            let updates = update::updates(app.handle());
            let mut desk = Desk::new(dir.clone()).with_app(App::new(&version, updates));
            // A release must not follow it, because a catalog can make any plugin look official.
            if cfg!(debug_assertions)
                && let Ok(catalog) = std::env::var("VIIIV_CATALOG_URL")
            {
                desk = desk.with_catalog(catalog);
            }
            let desk = Arc::new(desk);
            let cloud = server("VIIIV_API_URL", OFFICIAL_CLOUD);
            let account = Account::open(&dir, &cloud, Box::new(browser::open))?;
            let relay = server("VIIIV_RELAY_URL", OFFICIAL_RELAY);
            app.manage(Remote::start(desk.clone(), account.clone(), &relay, &dir)?);
            app.manage(account);
            app.manage(desk);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_script,
            window,
            search,
            insert_row,
            delete_row,
            set_text,
            undo,
            redo,
            flush,
            panel,
            plugin_action,
            plugin_slot,
            artifact,
            store,
            watch_store,
            refresh_store,
            install_plugin,
            sideload_plugin,
            remove_plugin,
            update_app,
            enable_plugin,
            approve_plugin,
            revoke_plugin,
            set_origin,
            reload_plugin,
            watch,
            remote,
            watch_remote,
            set_relay,
            offer_pairing,
            cancel_pairing,
            revoke_device,
            account,
            watch_account,
            start_email,
            verify_email,
            start_google,
            cancel_sign_in,
            refresh_account,
            sign_out
        ])
        .run(tauri::generate_context!())
}
