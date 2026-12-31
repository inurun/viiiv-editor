//! The rows of a script as one text. The README describes it under "Script text".

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

use serde::{Deserialize, Serialize};
use viiiv_core::Kind;
use viiiv_plugin_host::{FALLBACK, Text};

use crate::desk::Reported;
use crate::session::MAX_ADDED_BYTES;
use crate::texts;

pub const MAX_TEXT_BYTES: usize = MAX_ADDED_BYTES;
/// A short text may have very many rows, which take far more memory than it does.
const MAX_TEXT_ROWS: usize = 100_000;
const MAX_ERRORS: usize = 100;
const MAX_LABEL_CHARS: usize = 50;
const COLONS: [char; 2] = [':', '：'];
const ID: char = '@';

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineError {
    /// Of the text, from 1.
    pub line: usize,
    pub reason: Text,
}

/// Why nothing of a text was applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Whole(Text),
    /// At least one.
    Lines(Vec<LineError>),
}

impl From<Text> for Refusal {
    fn from(reason: Text) -> Self {
        Self::Whole(reason)
    }
}

impl From<Refusal> for Text {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Whole(reason) => reason,
            Refusal::Lines(errors) => texts::wrong_lines(&errors),
        }
    }
}

/// What the text tells about a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item<'a> {
    pub(crate) kind: Kind,
    /// The ID.
    pub(crate) speaker: Option<&'a str>,
    /// Its only line breaks are `\n`.
    pub(crate) text: Cow<'a, str>,
}

#[derive(Debug)]
pub(crate) struct Written<'a> {
    pub(crate) line: usize,
    pub(crate) item: Item<'a>,
}

/// Any line break counts as `\n`, since an editor may write another one.
pub(crate) fn normalized(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        text.into()
    }
}

fn names_of(name: &Text) -> impl Iterator<Item = &str> {
    let (plain, translated) = match name {
        Text::Plain(name) => (Some(name), None),
        Text::Translated(names) => (None, Some(names.values())),
    };
    let translated = translated.into_iter().flatten();
    plain.into_iter().chain(translated).map(String::as_str)
}

/// Who can speak, as the text calls them.
pub(crate) struct Names<'a> {
    names: HashMap<&'a str, &'a Text>,
    /// In any language. Nothing for one that several have.
    by_name: HashMap<&'a str, Option<&'a str>>,
    ids: HashSet<&'a str>,
}

impl<'a> Names<'a> {
    /// `used` are the IDs that lines have, also of speakers that are gone.
    pub(crate) fn new(
        speakers: impl Iterator<Item = (&'a str, &'a Text)>,
        used: impl Iterator<Item = &'a str>,
    ) -> Self {
        let names: HashMap<_, _> = speakers.collect();
        let mut by_name = HashMap::new();
        for (id, name) in &names {
            for name in names_of(name) {
                let known = by_name.entry(name).or_insert(Some(*id));
                *known = known.filter(|known| known == id);
            }
        }
        let ids = names.keys().copied().chain(used).collect();
        Self {
            names,
            by_name,
            ids,
        }
    }

    pub(crate) fn name(&self, id: &str) -> Text {
        let name = self.names.get(id).map(|name| (*name).clone());
        name.unwrap_or_else(|| Text::Plain(id.to_owned()))
    }

    /// Those of all names that lines use.
    fn locales(&self, rows: &[Item]) -> BTreeSet<&'a str> {
        let used: HashSet<_> = rows.iter().filter_map(|row| row.speaker).collect();
        let used = used.into_iter().filter_map(|id| self.names.get(id));
        used.flat_map(|name| match name {
            Text::Plain(_) => None,
            Text::Translated(names) => Some(names.keys().map(String::as_str)),
        })
        .flatten()
        .collect()
    }

    fn label(&self, id: &str, locale: &str) -> String {
        let name = self.names.get(id).map(|name| name.get(locale));
        let is_its = |name: &&str| self.by_name.get(name).is_some_and(Option::is_some);
        if let Some(name) = name.filter(is_its)
            && is_plain_label(name)
            && !name.starts_with(['#', '|', ID, '\u{feff}'])
        {
            return name.to_owned();
        }
        if is_plain_label(id) && !id.starts_with('"') {
            return format!("{ID}{id}");
        }
        format!("{ID}{}", serde_json::Value::from(id))
    }

    fn find(&self, label: &str) -> Reported<&'a str> {
        let shown = || label.chars().take(MAX_LABEL_CHARS).collect::<String>();
        let id = if let Some(quoted) = label.strip_prefix("@\"") {
            let id = serde_json::from_str::<String>(&format!("\"{quoted}"));
            let id = id.map_err(|_| texts::wrong_id())?;
            self.ids.get(&*id)
        } else if let Some(id) = label.strip_prefix(ID) {
            self.ids.get(id.trim_start())
        } else {
            match self.by_name.get(label) {
                Some(None) => return Err(texts::several_speakers(&shown())),
                Some(Some(id)) => Some(id),
                None => None,
            }
        };
        id.copied()
            .ok_or_else(|| texts::not_a_speaker_here(&shown()))
    }
}

fn is_plain_label(label: &str) -> bool {
    let is_separator = |c: char| COLONS.contains(&c) || c == '\n' || c == '\r';
    !label.is_empty() && label.trim() == label && !label.contains(is_separator)
}

/// In every language that the speakers have names in, since people with different ones may ask for it.
pub(crate) fn render(rows: &[Item], names: &Names) -> Reported<Text> {
    let mut left = MAX_TEXT_BYTES;
    let mut locales = names.locales(rows);
    if locales.is_empty() {
        return render_in(FALLBACK, rows, names, &mut left).map(Text::Plain);
    }
    locales.insert(FALLBACK);
    let texts = locales.into_iter().map(|locale| {
        let text = render_in(locale, rows, names, &mut left)?;
        Ok((locale.to_owned(), text))
    });
    texts.collect::<Reported<_>>().map(Text::Translated)
}

/// `left` counts the bytes before any memory is taken for them.
fn render_in(locale: &str, rows: &[Item], names: &Names, left: &mut usize) -> Reported<String> {
    let mut labels: HashMap<&str, String> = HashMap::new();
    let mut out = String::new();
    for row in rows {
        let mark = match (row.kind, row.speaker) {
            (Kind::Section, _) => "#",
            (Kind::Line, None) if is_bare(&row.text) => "",
            (Kind::Line, None) => ":",
            (Kind::Line, Some(id)) => {
                let label = || format!("{}:", names.label(id, locale));
                labels.entry(id).or_insert_with(label)
            }
        };
        let breaks = row.text.matches('\n').count();
        // Two line breaks and a space around it, and a mark and a space for each of its own.
        let bytes = mark.len() + row.text.len() + breaks * 2 + 3;
        *left = left
            .checked_sub(bytes)
            .ok_or_else(texts::script_too_large)?;
        if !out.is_empty() {
            out.push('\n');
            if row.kind == Kind::Section {
                out.push('\n');
            }
        }
        for (at, line) in row.text.split('\n').enumerate() {
            let mark = if at == 0 { mark } else { "\n|" };
            out.push_str(mark);
            if !mark.is_empty() && !line.is_empty() {
                out.push(' ');
            }
            out.push_str(line);
        }
    }
    Ok(out)
}

/// Whether the text means itself without a mark in front of it.
fn is_bare(text: &str) -> bool {
    let first = text.split('\n').next().unwrap_or_default();
    !first.trim().is_empty()
        && !first.starts_with(['#', '|', '\u{feff}'])
        && !first.trim_start().starts_with("@\"")
        && !first.contains(COLONS)
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    let lines = text.split('\n');
    lines.flat_map(|line| line.strip_suffix('\r').unwrap_or(line).split('\r'))
}

/// Without the one space that may follow a mark. An IME writes a wide one.
fn after_mark(rest: &str) -> &str {
    rest.strip_prefix([' ', '\u{3000}', '\t']).unwrap_or(rest)
}

/// Where the first colon that ends a speaker is.
fn colon(line: &str) -> Reported<Option<Range<usize>>> {
    let start = line.len() - line.trim_start().len();
    let from = if line[start..].starts_with("@\"") {
        let mut values = serde_json::Deserializer::from_str(&line[start + 1..]).into_iter();
        let id: Option<Result<String, _>> = values.next();
        id.and_then(Result::ok).ok_or_else(texts::wrong_id)?;
        start + 1 + values.byte_offset()
    } else {
        0
    };
    let found = line[from..]
        .char_indices()
        .find(|(_, c)| COLONS.contains(c));
    let found = found.map(|(at, colon)| from + at..from + at + colon.len_utf8());
    if from > 0 && found.is_none() {
        return Err(texts::wrong_id());
    }
    Ok(found)
}

fn parse_line<'a>(line: &'a str, names: &Names<'a>) -> Reported<Item<'a>> {
    let item = |kind, speaker, text: &'a str| Item {
        kind,
        speaker,
        text: text.into(),
    };
    if let Some(heading) = line.strip_prefix('#') {
        let text = after_mark(heading);
        if !heading.is_empty() && text.len() == heading.len() {
            return Err(texts::heading_needs_space());
        }
        return Ok(item(Kind::Section, None, text));
    }
    let Some(colon) = colon(line)? else {
        return Ok(item(Kind::Line, None, line));
    };
    let label = line[..colon.start].trim();
    let speaker = if label.is_empty() {
        None
    } else {
        Some(names.find(label)?)
    };
    Ok(item(Kind::Line, speaker, after_mark(&line[colon.end..])))
}

pub(crate) fn check_size(text: &str) -> Reported<()> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(texts::text_too_large(MAX_TEXT_BYTES >> 20));
    }
    Ok(())
}

pub(crate) fn parse<'a>(text: &'a str, names: &Names<'a>) -> Result<Vec<Written<'a>>, Refusal> {
    check_size(text)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows: Vec<Written> = Vec::new();
    let mut errors = Vec::new();
    // Whether a row or something wrong is right above, which a line may continue.
    let mut is_open = false;
    for (at, content) in lines(text).enumerate() {
        let line = at + 1;
        let continued = content.strip_prefix('|');
        let is_blank = content.trim().is_empty();
        let result = match (continued, rows.last_mut()) {
            _ if is_blank => Ok(()),
            (Some(rest), Some(row)) if is_open && errors.is_empty() => {
                let text = row.item.text.to_mut();
                text.push('\n');
                text.push_str(after_mark(rest));
                Ok(())
            }
            (Some(_), _) if is_open => Ok(()),
            (Some(_), _) => Err(texts::nothing_to_continue()),
            (None, _) => parse_line(content, names).map(|item| rows.push(Written { line, item })),
        };
        is_open = !is_blank;
        if let Err(reason) = result {
            errors.push(LineError { line, reason });
        }
        if rows.len() > MAX_TEXT_ROWS {
            return Err(texts::too_many_rows(MAX_TEXT_ROWS).into());
        }
        if errors.len() == MAX_ERRORS {
            break;
        }
    }
    if errors.is_empty() {
        Ok(rows)
    } else {
        Err(Refusal::Lines(errors))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cast() -> Vec<(&'static str, Text)> {
        let plain = |name: &str| Text::Plain(name.to_owned());
        let translated =
            Text::translated(["en", "ja"], ["Narration", "ナレーション"].map(Into::into));
        vec![
            ("n", translated),
            ("z", plain("ずんだもん")),
            ("t1", plain("twin")),
            ("t2", plain("twin")),
            ("c", plain("a:b")),
            ("h", plain("#1")),
            ("x:\n\"y", plain("a：b")),
            ("e", plain("")),
        ]
    }

    fn names(cast: &[(&'static str, Text)]) -> Names<'static> {
        let cast: &'static [_] = Box::leak(cast.to_vec().into_boxed_slice());
        Names::new(
            cast.iter().map(|(id, name)| (*id, name)),
            ["gone"].into_iter(),
        )
    }

    fn line<'a>(speaker: Option<&'a str>, text: &'a str) -> Item<'a> {
        Item {
            kind: Kind::Line,
            speaker,
            text: normalized(text),
        }
    }

    fn section(text: &str) -> Item<'_> {
        Item {
            kind: Kind::Section,
            ..line(None, text)
        }
    }

    fn wrong(text: &str) -> Vec<usize> {
        match parse(text, &names(&cast())) {
            Err(Refusal::Lines(errors)) => errors.iter().map(|error| error.line).collect(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn people_can_write_it_by_hand() {
        let text = "\u{feff}# 虹\r\n\r\nずんだもん：雨のあと\nnarration\nNarration : 10:30 です\n\
                    | 二行目\n|\n|  字下げ\n: https://example.com\n#　終わり\n@gone: a\n@ t1:b\r@\"x:\\n\\\"y\" : c\n";
        let names = names(&cast());
        let rows = parse(text, &names).unwrap();
        let found: Vec<_> = rows.into_iter().map(|row| (row.line, row.item)).collect();
        let expected = [
            (1, section("虹")),
            (3, line(Some("z"), "雨のあと")),
            (4, line(None, "narration")),
            (5, line(Some("n"), "10:30 です\n二行目\n\n 字下げ")),
            (9, line(None, "https://example.com")),
            (10, section("終わり")),
            (11, line(Some("gone"), "a")),
            (12, line(Some("t1"), "b")),
            (13, line(Some("x:\n\"y"), "c")),
        ];
        assert_eq!(found, expected);
        assert_eq!(
            parse("ナレーション: x", &names).unwrap()[0].item.speaker,
            Some("n")
        );
    }

    #[test]
    fn whatever_rows_hold_comes_back_the_same() {
        let texts = [
            "a",
            "",
            " ",
            "　",
            " a ",
            "a:b",
            "a：b",
            ":",
            "#",
            "# a",
            "#a",
            "|",
            "| a",
            "@z: a",
            "@\"",
            "\"@",
            "\\",
            "\n",
            "\n\n",
            "a\n",
            "\na",
            "a\n\n# b\n| c",
            "a\r\nb",
            "a\rb\r",
            "\r\r\n",
            "\u{feff}a",
            "a\u{2028}b",
            "\t#a",
            "  @\"z",
            "\0",
            "https://a.b/c",
        ];
        let names = names(&cast());
        let speakers = ["n", "z", "t1", "t2", "c", "h", "x:\n\"y", "e", "gone"];
        let speakers = std::iter::once(None).chain(speakers.map(Some));
        let mut rows: Vec<_> = speakers
            .flat_map(|speaker| texts.map(|text| line(speaker, text)))
            .collect();
        rows.extend(texts.map(section));
        // Each may also be the first one, where a byte order mark would be cut off.
        for start in 0..rows.len() {
            let rows = &rows[start..(start + 3).min(rows.len())];
            for locale in ["en", "ja"] {
                let text = render(rows, &names).unwrap();
                let text = text.get(locale);
                let parsed = parse(text, &names).unwrap();
                let parsed: Vec<_> = parsed.into_iter().map(|row| row.item).collect();
                assert_eq!(parsed, rows, "{text:?}");
            }
        }
        let text = render(&[line(Some("n"), "x")], &names).unwrap();
        assert_eq!(
            (text.get("en"), text.get("ja")),
            ("Narration: x", "ナレーション: x")
        );
        assert_eq!(render(&[], &names), Ok(Text::Plain(String::new())));
    }

    #[test]
    fn every_line_that_is_wrong_is_told() {
        let text =
            "ずんだもん: a\n#b\nだれか: c\n| d\n\n| e\ntwin: f\n@none: g\n@\"z: h\n@\"z\" i\nok";
        assert_eq!(wrong(text), [2, 3, 6, 7, 8, 9, 10]);
        assert_eq!(wrong("| a"), [1]);
        assert_eq!(wrong(&"x:\n".repeat(500)).len(), MAX_ERRORS);
        let error = Text::from(Refusal::Lines(vec![LineError {
            line: 3,
            reason: texts::heading_needs_space(),
        }]));
        assert!(error.get("en").starts_with("line 3: "), "{error}");
        assert!(error.get("ja").starts_with("3 行目："));
    }

    #[test]
    fn a_text_that_is_too_large_is_refused_before_it_takes_memory() {
        let names = names(&cast());
        let is_refused = |text: &str| matches!(parse(text, &names), Err(Refusal::Whole(_)));
        assert!(is_refused(&"\n".repeat(MAX_TEXT_BYTES + 1)));
        assert!(!is_refused(&"\n".repeat(MAX_TEXT_BYTES)));
        assert!(!is_refused(&":\n".repeat(MAX_TEXT_ROWS)));
        assert!(is_refused(&":\n".repeat(MAX_TEXT_ROWS + 1)));
        let half = "x".repeat(MAX_TEXT_BYTES / 2);
        assert!(render(&[line(None, &half)], &names).is_ok());
        assert!(render(&[line(None, &half), line(None, &half)], &names).is_err());
        assert!(
            render(&[line(Some("n"), &half)], &names).is_err(),
            "in both languages"
        );
    }
}
