use std::fs;

use super::*;
use crate::app::Element;
use crate::wav;

const CHARACTERS: [(&str, &[&str]); 2] = [("琴葉 葵", &["煽る", "慰め"]), ("琴葉 茜", &["ドヤる"])];

#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    Discard,
    Export,
    Sheet,
}

/// Behaves like the editor of A.I.VOICE2 2.15.1.
struct Fake {
    title: String,
    character: usize,
    names: Vec<usize>,
    text: String,
    effects: Option<Vec<String>>,
    dialog: Option<Dialog>,
    folder: String,
    focused: Option<usize>,
    /// Ignores the next attempts to focus.
    deaf: usize,
    /// Changes what is typed.
    is_garbling: bool,
    uses_naming_rule: bool,
    is_silent: bool,
    is_splitting: bool,
    /// How many more screens are seen before somebody opens another project.
    opens_in: Option<usize>,
    left: Duration,
    exported: Option<(String, String, Vec<String>)>,
}

impl Fake {
    fn new() -> Self {
        Self {
            title: NEW_TITLE.into(),
            character: 1,
            names: vec![0, 1],
            text: String::new(),
            effects: None,
            dialog: None,
            folder: "/kept".into(),
            focused: None,
            deaf: 1,
            is_garbling: false,
            uses_naming_rule: true,
            is_silent: false,
            is_splitting: false,
            opens_in: None,
            left: Duration::ZERO,
            exported: None,
        }
    }

    fn open_another(&mut self) {
        self.renew_project();
        self.title = MINE.into();
        self.text = "mine".into();
        self.focused = None;
    }

    fn assert_own(&self) {
        assert_ne!(self.title, MINE, "the project of somebody is changed");
    }

    fn change(&mut self) {
        if !self.title.ends_with(UNSAVED) {
            self.title.push(UNSAVED);
        }
    }

    fn renew_project(&mut self) {
        self.title = NEW_TITLE.into();
        self.text.clear();
        self.effects = None;
        self.dialog = None;
    }

    fn elements(&self) -> Vec<Element> {
        let mut elements = Vec::new();
        let mut add = |role, depth, label: &str, value: &str| {
            let is_focused = self.focused == Some(elements.len());
            let value = if is_focused { value } else { "" };
            elements.push(Element {
                role,
                depth,
                label: label.into(),
                value: value.into(),
                is_focused,
            });
        };
        add(None, 0, "", "");
        match self.dialog {
            Some(Dialog::Discard) => {
                for label in ["保存", DISCARD, CANCEL] {
                    add(Some(Role::Button), 1, label, "");
                }
                return elements;
            }
            Some(Dialog::Export) => {
                add(Some(Role::Text), 1, FOLDER, "");
                add(Some(Role::Field), 1, "", &self.folder);
                add(Some(Role::Button), 1, EXPORT, "");
                add(Some(Role::Button), 1, CANCEL, "");
                return elements;
            }
            Some(Dialog::Sheet) => {
                add(Some(Role::Sheet), 1, "", "");
                add(Some(Role::Button), 2, CANCEL, "");
            }
            None => {}
        }
        let (name, styles) = CHARACTERS[self.character];
        add(Some(Role::Field), 1, "", "search");
        add(Some(Role::Image), 1, "", "");
        add(Some(Role::Image), 1, name, "");
        add(Some(Role::Field), 2, "", &self.text);
        add(Some(Role::Button), 1, EFFECTS, "");
        add(None, 1, "", "");
        for label in DIALS.iter().chain(styles) {
            add(Some(Role::Button), 2, label, "");
        }
        for value in self.effects.iter().flatten() {
            add(None, 1, "", "");
            add(Some(Role::Field), 2, "", value);
        }
        add(Some(Role::Button), 0, "", "");
        elements
    }
}

impl App for Fake {
    fn screen(&mut self) -> Result<Screen> {
        match &mut self.opens_in {
            Some(0) => {
                self.opens_in = None;
                self.open_another();
            }
            Some(left) => *left -= 1,
            None => {}
        }
        Ok(Screen {
            title: self.title.clone(),
            elements: self.elements(),
        })
    }

    fn renew(&mut self) -> Result<()> {
        Ok(())
    }

    fn press(&mut self, index: usize) -> Result<()> {
        self.assert_own();
        self.focused = None;
        match &*self.elements()[index].label {
            EFFECTS => {
                let count = DIALS.len() + CHARACTERS[self.character].1.len();
                self.effects = Some(vec!["1.00".into(); count]);
            }
            DISCARD => self.renew_project(),
            CANCEL => self.dialog = None,
            EXPORT => {
                self.dialog = None;
                let effects = self.effects.clone().unwrap_or_default();
                let name = CHARACTERS[self.character].0.to_owned();
                self.exported = Some((name, self.text.clone(), effects));
                if !self.is_silent {
                    let sound = wav::tests::wav(1, 16, &[1, 0]);
                    fs::write(Path::new(&self.folder).join("001_a.wav"), &sound).unwrap();
                    if self.is_splitting {
                        fs::write(Path::new(&self.folder).join("002_b.wav"), sound).unwrap();
                    }
                }
            }
            other => panic!("{other}"),
        }
        Ok(())
    }

    fn focus(&mut self, index: usize) -> Result<()> {
        self.assert_own();
        if self.deaf > 0 {
            self.deaf -= 1;
        } else {
            self.focused = Some(index);
        }
        Ok(())
    }

    fn replace_text(&mut self, text: &str) -> Result<()> {
        self.assert_own();
        let Some(at) = self.focused else {
            return Ok(());
        };
        let text = if self.is_garbling { "?" } else { text }.to_owned();
        if self.dialog == Some(Dialog::Export) {
            self.folder = text;
            return Ok(());
        }
        let fields = self.elements().into_iter().take(at);
        match fields.filter(|it| it.role == Some(Role::Field)).count() {
            0 => panic!("the search field"),
            1 => self.text = text,
            effect => self.effects.as_mut().unwrap()[effect - 2] = text,
        }
        self.deaf = 1;
        self.change();
        Ok(())
    }

    fn press_return(&mut self) -> Result<()> {
        self.assert_own();
        self.focused = None;
        Ok(())
    }

    fn choose(&mut self, path: &[&str]) -> Result<bool> {
        self.assert_own();
        if self.dialog.is_some() {
            return Ok(false);
        }
        self.focused = None;
        if path == NEW_PROJECT {
            if self.title.ends_with(UNSAVED) {
                self.dialog = Some(Dialog::Discard);
            } else {
                self.renew_project();
            }
        } else if path == EXPORT_ALL {
            self.dialog = Some(if self.uses_naming_rule {
                Dialog::Export
            } else {
                Dialog::Sheet
            });
        } else {
            let position = path[2].strip_suffix("番目のキャラクター").unwrap();
            let position: usize = position.parse().unwrap();
            if let Some(character) = self.names.get(position - 1) {
                self.character = *character;
                self.change();
            }
        }
        Ok(true)
    }

    fn wait(&mut self, time: Duration) -> Result<()> {
        self.left = self.left.checked_sub(time).ok_or(Failure::TimedOut)?;
        Ok(())
    }

    fn allow(&mut self, time: Duration) {
        self.left = time;
    }
}

const MINE: &str = "/mine.aieprojx";

type Change = fn(&mut Fake);

fn line() -> Line {
    Line {
        text: "今日は。元気？".into(),
        character: "琴葉 葵".into(),
        position: Some(1),
        ..Line::default()
    }
}

/// Speaks into a new folder and tells how the app was left.
fn spoken(app: &mut Fake, line: &Line) -> Result<Vec<u8>> {
    let dir = tempfile::tempdir().unwrap();
    speak(app, line, dir.path())
}

#[test]
fn a_line_is_spoken_and_leaves_a_new_project() {
    let mut app = Fake::new();
    let sound = spoken(&mut app, &line()).unwrap();
    assert_eq!(sound, wav::tests::wav(1, 16, &[1, 0]));
    let exported = app.exported.take().unwrap();
    assert_eq!(exported, ("琴葉 葵".into(), line().text, Vec::new()));
    assert_eq!(app.title, NEW_TITLE);
    assert!(app.dialog.is_none() && app.text.is_empty());

    let tuned = Line {
        dials: [None, Some(1.5), None, Some(0.0)],
        styles: vec![("慰め".into(), 0.25)],
        ..line()
    };
    spoken(&mut app, &tuned).unwrap();
    let (_, _, effects) = app.exported.unwrap();
    assert_eq!(effects, ["1.00", "1.5", "1.00", "0", "1.00", "0.25"]);
}

#[test]
fn a_character_is_found_where_it_is_now() {
    let mut app = Fake::new();
    app.names = vec![1, 0];
    spoken(&mut app, &line()).unwrap();
    assert_eq!(app.exported.take().unwrap().0, "琴葉 葵");

    app.names = vec![1];
    assert_eq!(spoken(&mut app, &line()), Err(Failure::NoCharacter));
    assert!(app.exported.is_none(), "nobody else speaks instead");
    assert_eq!(app.title, NEW_TITLE);
}

#[test]
fn characters_are_listed_with_their_styles() {
    let mut app = Fake::new();
    let known = CHARACTERS.map(|(name, styles)| Character {
        name: name.into(),
        styles: styles.iter().map(|&it| it.to_owned()).collect(),
    });
    assert_eq!(list(&mut app).unwrap(), known);
    // The block of a new project has the first one already.
    app.character = 0;
    assert_eq!(list(&mut app).unwrap(), known);
    app.names = vec![0, 1, 0];
    assert_eq!(list(&mut app).unwrap(), known);
    assert_eq!(app.title, NEW_TITLE);
}

#[test]
fn a_project_of_the_user_is_never_discarded() {
    let mut app = Fake::new();
    app.title = "/mine.aieprojx*".into();
    app.text = "mine".into();
    assert_eq!(spoken(&mut app, &line()), Err(Failure::Unsaved));
    assert_eq!((&*app.title, &*app.text), ("/mine.aieprojx*", "mine"));

    app.title = NEW_TITLE.into();
    app.dialog = Some(Dialog::Discard);
    assert_eq!(list(&mut app), Err(Failure::Busy));
    assert_eq!(app.text, "mine");
}

#[test]
fn a_project_that_is_opened_meanwhile_is_never_changed() {
    let tuned = Line {
        dials: [None, Some(1.5), None, None],
        ..line()
    };
    let mut failures = Vec::new();
    // The first screen is of before the new project, which a saved one may give way to.
    for screens in 1.. {
        let mut app = Fake::new();
        app.opens_in = Some(screens);
        let result = spoken(&mut app, &tuned);
        if app.opens_in.is_some() {
            assert!(result.is_ok());
            break;
        }
        assert_eq!((&*app.title, &*app.text), (MINE, "mine"), "{screens}");
        failures.extend(result.err());
    }
    assert!(failures.contains(&Failure::OtherProject));
}

#[test]
fn each_failure_has_its_reason_and_leaves_a_new_project() {
    let unknown = Line {
        styles: vec![("無い".into(), 1.0)],
        ..line()
    };
    let cases: [(Change, Line, Failure); 6] = [
        (|_| {}, unknown, Failure::NoStyle),
        (
            |it| it.uses_naming_rule = false,
            line(),
            Failure::NamingRule,
        ),
        (|it| it.is_garbling = true, line(), Failure::NotTyped),
        (|it| it.deaf = usize::MAX, line(), Failure::NotTyped),
        (|it| it.is_silent = true, line(), Failure::TimedOut),
        (|it| it.is_splitting = true, line(), Failure::SeveralSounds),
    ];
    for (change, line, failure) in cases {
        let mut app = Fake::new();
        change(&mut app);
        assert_eq!(spoken(&mut app, &line), Err(failure));
        assert_eq!(app.title, NEW_TITLE, "{failure:?}");
        assert!(app.dialog.is_none(), "{failure:?}");
    }
}
