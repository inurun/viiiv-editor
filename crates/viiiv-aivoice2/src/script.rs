use std::path::Path;
use std::time::Duration;

use viiiv_aivoice2::{Character, Failure, MAX_CHARACTERS};

use crate::app::{App, Result, Role, Screen};
use crate::wav;

const NEW_PROJECT: [&str; 2] = ["ファイル", "新規プロジェクト"];
const EXPORT_ALL: [&str; 2] = ["テキスト", "一括書き出し (すべて)"];
const NEW_TITLE: &str = "(新規プロジェクト)";
/// At the end of the title while there are changes that are not saved.
const UNSAVED: char = '*';
const DISCARD: &str = "破棄";
const CANCEL: &str = "キャンセル";
const EFFECTS: &str = "音声効果";
/// In the order of their fields, before the styles of the character.
const DIALS: [&str; 4] = ["音量", "話速", "高さ", "抑揚"];
const FOLDER: &str = "保存先フォルダ";
const EXPORT: &str = "書き出しを実行";

const POLL: Duration = Duration::from_millis(100);
/// The app opens a dialog within this time, or it opens none.
const DIALOG: Duration = Duration::from_millis(800);
const SCREEN: Duration = Duration::from_secs(5);
/// Polls without what is waited for, after which the app may be showing an old screen.
const POLLS_UNTIL_RENEWAL: usize = 10;
const FOCUS: Duration = Duration::from_millis(250);
const FOCUS_ATTEMPTS: usize = 8;
const TYPE_ATTEMPTS: usize = 2;
const TYPED: Duration = Duration::from_millis(1_500);
const SETTLE: Duration = Duration::from_millis(300);
const QUIET: Duration = Duration::from_secs(1);
const WORK_LIMIT: Duration = Duration::from_secs(110);
const CLEAN_LIMIT: Duration = Duration::from_secs(10);

/// A line to speak. What is not given stays as the character has it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Line {
    pub(crate) text: String,
    pub(crate) character: String,
    /// From 1. Where the character was when it was listed.
    pub(crate) position: Option<usize>,
    pub(crate) dials: [Option<f64>; DIALS.len()],
    pub(crate) styles: Vec<(String, f64)>,
}

/// The one block of a new project.
struct Block {
    character: String,
    field: usize,
}

pub(crate) fn list(app: &mut dyn App) -> Result<Vec<Character>> {
    in_new_project(app, |app| {
        let mut characters: Vec<Character> = Vec::new();
        let mut shown = block(&app.screen()?).ok_or(Failure::UnknownScreen)?;
        for position in 1..=MAX_CHARACTERS {
            if !assign(app, position)? {
                break;
            }
            let has_changed = |screen: &Screen| {
                let block = block(screen)?;
                (block.character != shown.character).then_some(())
            };
            let changed = until(app, DIALOG, has_changed)?;
            // A new project may have the first one already. Later, only a position without a character changes nothing.
            if changed.is_none() && position > 1 {
                break;
            }
            app.wait(SETTLE)?;
            let screen = app.screen()?;
            shown = block(&screen).ok_or(Failure::UnknownScreen)?;
            // Only the first of the same name can be asked for.
            if characters.iter().all(|it| it.name != shown.character) {
                characters.push(Character {
                    name: shown.character.clone(),
                    styles: styles(&screen).ok_or(Failure::UnknownScreen)?,
                });
            }
        }
        if characters.is_empty() {
            return Err(Failure::NoCharacter);
        }
        Ok(characters)
    })
}

/// Returns the sound. The app is told to write it into `folder`, which has to be empty.
pub(crate) fn speak(app: &mut dyn App, line: &Line, folder: &Path) -> Result<Vec<u8>> {
    let path = folder.to_str().ok_or(Failure::File)?;
    in_new_project(app, |app| {
        assign_named(app, line)?;
        type_into(app, &line.text, |screen| Some(block(screen)?.field))?;
        set_effects(app, line)?;
        export(app, path)?;
        loop {
            if wav::sound(folder)?.is_some() {
                // The app writes one file after another, so a second one may still follow.
                app.wait(QUIET)?;
                return wav::sound(folder)?.ok_or(Failure::NoSound);
            }
            app.wait(POLL)?;
        }
    })
}

/// Leaves the app with a new project again, so that the next run finds nothing unsaved.
fn in_new_project<T>(app: &mut dyn App, work: impl FnOnce(&mut dyn App) -> Result<T>) -> Result<T> {
    app.allow(WORK_LIMIT);
    start(app)?;
    let result = work(app);
    app.allow(CLEAN_LIMIT);
    let cleaned = clean(app);
    let made = result?;
    cleaned?;
    Ok(made)
}

fn start(app: &mut dyn App) -> Result<()> {
    if app.screen()?.title.ends_with(UNSAVED) {
        return Err(Failure::Unsaved);
    }
    if !app.choose(&NEW_PROJECT)? {
        return Err(Failure::Busy);
    }
    let asks = until(app, DIALOG, |screen| screen.find(Role::Button, DISCARD))?;
    if asks.is_some() {
        press(app, CANCEL)?;
        return Err(Failure::Unsaved);
    }
    let is_new = |screen: &Screen| {
        let is_new = screen.title.ends_with(NEW_TITLE) && block(screen).is_some();
        is_new.then_some(())
    };
    until(app, SCREEN, is_new)?.ok_or(Failure::UnknownScreen)
}

fn is_own(screen: &Screen) -> bool {
    let title = screen.title.trim_end_matches(UNSAVED);
    title.ends_with(NEW_TITLE)
}

/// Somebody may open another project at any time, so this comes right before every change.
fn own(app: &mut dyn App) -> Result<Screen> {
    let screen = app.screen()?;
    if is_own(&screen) {
        Ok(screen)
    } else {
        Err(Failure::OtherProject)
    }
}

fn clean(app: &mut dyn App) -> Result<()> {
    app.renew()?;
    let screen = app.screen()?;
    if !is_own(&screen) {
        return Ok(());
    }
    if screen.find(Role::Button, CANCEL).is_some() {
        press_own(app, CANCEL)?;
        app.wait(SETTLE)?;
    }
    let screen = app.screen()?;
    if !is_own(&screen) || !screen.title.ends_with(UNSAVED) {
        return Ok(());
    }
    if !app.choose(&NEW_PROJECT)? {
        return Err(Failure::Busy);
    }
    until(app, SCREEN, |screen| screen.find(Role::Button, DISCARD))?.ok_or(Failure::Busy)?;
    press_own(app, DISCARD)?;
    let is_clean = |screen: &Screen| (!screen.title.ends_with(UNSAVED)).then_some(());
    until(app, SCREEN, is_clean)?.ok_or(Failure::Busy)
}

fn assign(app: &mut dyn App, position: usize) -> Result<bool> {
    own(app)?;
    let item = format!("{position}番目のキャラクター");
    app.choose(&["キャラクター", "テキストブロックに割り当て", &item])
}

/// The order may have changed since the characters were listed.
fn assign_named(app: &mut dyn App, line: &Line) -> Result<()> {
    let first = line.position.into_iter();
    let others = (1..=MAX_CHARACTERS).filter(|it| Some(*it) != line.position);
    for position in first.chain(others) {
        if !assign(app, position)? {
            continue;
        }
        let is_there = |screen: &Screen| {
            let block = block(screen)?;
            (block.character == line.character).then_some(())
        };
        if until(app, DIALOG, is_there)?.is_some() {
            // Whether it was assigned or was there before, it has to stay.
            app.wait(SETTLE)?;
            if is_there(&app.screen()?).is_some() {
                return Ok(());
            }
        }
    }
    Err(Failure::NoCharacter)
}

fn set_effects(app: &mut dyn App, line: &Line) -> Result<()> {
    if line.styles.is_empty() && line.dials.iter().all(Option::is_none) {
        return Ok(());
    }
    let styles = styles(&own(app)?).ok_or(Failure::UnknownScreen)?;
    let dials = line.dials.iter().enumerate();
    let mut values: Vec<_> = dials.filter_map(|(at, it)| Some((at, (*it)?))).collect();
    for (name, value) in &line.styles {
        let at = styles.iter().position(|it| it == name);
        values.push((DIALS.len() + at.ok_or(Failure::NoStyle)?, *value));
    }
    press_own(app, EFFECTS)?;
    let count = DIALS.len() + styles.len();
    let field = |screen: &Screen, at: usize| {
        let effects = screen.find(Role::Button, EFFECTS)?;
        let fields = fields_after(screen, effects);
        (fields.len() == count).then(|| fields[at])
    };
    until(app, SCREEN, |screen| field(screen, 0))?.ok_or(Failure::UnknownScreen)?;
    for (at, value) in values {
        type_into(app, &value.to_string(), |screen| field(screen, at))?;
        own(app)?;
        app.press_return()?;
        app.wait(SETTLE)?;
    }
    Ok(())
}

fn export(app: &mut dyn App, folder: &str) -> Result<()> {
    own(app)?;
    if !app.choose(&EXPORT_ALL)? {
        return Err(Failure::Busy);
    }
    let field = |screen: &Screen| {
        let label = screen.find(Role::Text, FOLDER)?;
        fields_after(screen, label).first().copied()
    };
    let is_open = |screen: &Screen| {
        let sheet = screen
            .elements
            .iter()
            .any(|it| it.role == Some(Role::Sheet));
        (sheet || field(screen).is_some()).then_some(sheet)
    };
    if until(app, SCREEN, is_open)?.ok_or(Failure::UnknownScreen)? {
        return Err(Failure::NamingRule);
    }
    type_into(app, folder, field)?;
    press_own(app, EXPORT)
}

fn type_into(
    app: &mut dyn App,
    text: &str,
    field: impl Fn(&Screen) -> Option<usize>,
) -> Result<()> {
    for _ in 0..TYPE_ATTEMPTS {
        if !focus(app, &field)? {
            continue;
        }
        own(app)?;
        app.replace_text(text)?;
        let is_typed = |screen: &Screen| {
            let field = &screen.elements[field(screen)?];
            (field.is_focused && field.value == text).then_some(())
        };
        if until(app, TYPED, is_typed)?.is_some() {
            return Ok(());
        }
    }
    Err(Failure::NotTyped)
}

/// The app often ignores the first time when another field had the focus.
fn focus(app: &mut dyn App, field: impl Fn(&Screen) -> Option<usize>) -> Result<bool> {
    for _ in 0..FOCUS_ATTEMPTS {
        let index = field(&own(app)?).ok_or(Failure::UnknownScreen)?;
        app.focus(index)?;
        let has_focus = |screen: &Screen| {
            let field = &screen.elements[field(screen)?];
            field.is_focused.then_some(())
        };
        if until(app, FOCUS, has_focus)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn press(app: &mut dyn App, label: &str) -> Result<()> {
    let button = |screen: &Screen| screen.find(Role::Button, label);
    let index = until(app, SCREEN, button)?.ok_or(Failure::UnknownScreen)?;
    app.press(index)
}

fn press_own(app: &mut dyn App, label: &str) -> Result<()> {
    let button = |screen: &Screen| screen.find(Role::Button, label);
    until(app, SCREEN, button)?.ok_or(Failure::UnknownScreen)?;
    let index = button(&own(app)?).ok_or(Failure::UnknownScreen)?;
    app.press(index)
}

/// Looks until there is something or `limit` has passed. What it returns is from the last screen.
fn until<T>(
    app: &mut dyn App,
    limit: Duration,
    find: impl Fn(&Screen) -> Option<T>,
) -> Result<Option<T>> {
    let polls = usize::try_from(limit.as_millis() / POLL.as_millis()).unwrap_or(usize::MAX);
    for poll in 1..=polls {
        let found = find(&app.screen()?);
        if found.is_some() {
            return Ok(found);
        }
        if poll % POLLS_UNTIL_RENEWAL == 0 {
            app.renew()?;
        }
        app.wait(POLL)?;
    }
    Ok(find(&app.screen()?))
}

fn fields_after(screen: &Screen, index: usize) -> Vec<usize> {
    let elements = screen.elements.iter().enumerate().skip(index + 1);
    let fields = elements.filter(|(_, it)| it.role == Some(Role::Field));
    fields.map(|(index, _)| index).collect()
}

/// Nothing unless there is exactly one, as in a new project.
fn block(screen: &Screen) -> Option<Block> {
    let pairs = screen.elements.windows(2).enumerate();
    let mut blocks = pairs.filter_map(|(at, pair)| {
        let is_block = pair[0].role == Some(Role::Image)
            && !pair[0].label.is_empty()
            && pair[1].role == Some(Role::Field)
            && pair[1].depth > pair[0].depth;
        is_block.then(|| Block {
            character: pair[0].label.clone(),
            field: at + 1,
        })
    });
    blocks.next().filter(|_| blocks.next().is_none())
}

/// The names of the effects are listed even while the effects are not shown.
fn styles(screen: &Screen) -> Option<Vec<String>> {
    let effects = screen.find(Role::Button, EFFECTS)?;
    let list = screen.elements.get(effects + 1..)?;
    let first = list.iter().position(|it| it.label == DIALS[0])?;
    let depth = list[first].depth;
    let names = list[first..].iter();
    let names = names.take_while(|it| it.role == Some(Role::Button) && it.depth == depth);
    let names: Vec<_> = names.map(|it| it.label.clone()).collect();
    let (dials, styles) = names.split_at_checked(DIALS.len())?;
    (dials == DIALS).then(|| styles.to_vec())
}

#[cfg(test)]
mod tests;
