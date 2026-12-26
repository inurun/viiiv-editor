#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod session;

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Manager, State};
use viiiv_core::{ExtValue, Kind, Namespace, RowId};

use session::{Match, RowView, Session, Summary, Window};

#[derive(Default)]
struct Open(Mutex<Option<Session>>);

type Reply<T> = Result<T, String>;

fn with<T>(open: &Open, run: impl FnOnce(&mut Session) -> viiiv_core::Result<T>) -> Reply<T> {
    let mut session = open.0.lock().map_err(|error| error.to_string())?;
    let session = session.as_mut().ok_or("no script is open")?;
    run(session).map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn open_script(app: AppHandle, open: State<Open>, dir: String) -> Reply<Summary> {
    let dir = if dir.is_empty() {
        let data = app
            .path()
            .app_data_dir()
            .map_err(|error| error.to_string())?;
        data.join("scripts").join("default")
    } else {
        PathBuf::from(dir)
    };
    let mut session = open.0.lock().map_err(|error| error.to_string())?;
    // Reopening the same directory needs the old lock released first.
    *session = None;
    let opened = Session::open(&dir).map_err(|error| error.to_string())?;
    Ok(session.insert(opened).summary())
}

#[tauri::command(async)]
fn summary(open: State<Open>) -> Reply<Summary> {
    with(&open, |session| Ok(session.summary()))
}

#[tauri::command(async)]
fn window(open: State<Open>, start: usize, count: usize) -> Reply<Window> {
    with(&open, |session| session.window(start, count))
}

#[tauri::command(async)]
fn row(open: State<Open>, id: RowId) -> Reply<Option<RowView>> {
    with(&open, |session| session.row(id))
}

#[tauri::command(async)]
fn search(open: State<Open>, query: String) -> Reply<Vec<Match>> {
    with(&open, |session| Ok(session.search(&query)))
}

#[tauri::command(async)]
fn insert_row(open: State<Open>, after: Option<RowId>, kind: Kind, text: String) -> Reply<RowId> {
    with(&open, |session| session.insert(after, kind, &text))
}

#[tauri::command(async)]
fn delete_row(open: State<Open>, id: RowId) -> Reply<()> {
    with(&open, |session| session.delete(id))
}

#[tauri::command(async)]
fn set_text(open: State<Open>, id: RowId, text: String) -> Reply<()> {
    with(&open, |session| session.set_text(id, &text))
}

#[tauri::command(async)]
fn set_ext(open: State<Open>, id: RowId, ns: Namespace, value: serde_json::Value) -> Reply<()> {
    let value = ExtValue::parse(value.to_string()).map_err(|error| error.to_string())?;
    with(&open, |session| session.set_ext(id, ns, value))
}

#[tauri::command(async)]
fn undo(open: State<Open>) -> Reply<()> {
    with(&open, Session::undo)
}

#[tauri::command(async)]
fn redo(open: State<Open>) -> Reply<()> {
    with(&open, Session::redo)
}

#[tauri::command(async)]
fn flush(open: State<Open>) -> Reply<()> {
    with(&open, Session::flush)
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .manage(Open::default())
        .invoke_handler(tauri::generate_handler![
            open_script,
            summary,
            window,
            row,
            search,
            insert_row,
            delete_row,
            set_text,
            set_ext,
            undo,
            redo,
            flush
        ])
        .run(tauri::generate_context!())
}
