use std::num::NonZeroUsize;
use std::ops::Range;

use viiiv_core::{ExtValue, RowId};

use crate::bindings::exports::viiiv::plugin::api;
use crate::error::{Error, Result};
use crate::text::{Text, is_shown};

const MAX_CATEGORY_CHARS: usize = 40;
const MAX_MESSAGE_CHARS: usize = 500;
const MAX_REPLACEMENT_CHARS: usize = 2_000;
const MAX_REASON_CHARS: usize = 100;
const MAX_TITLE_CHARS: usize = 60;

/// What a plugin says about a part of the text of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// In UTF-16.
    pub start: u32,
    pub end: u32,
    pub message: Text,
    /// A suggestion has one and an issue has none.
    pub replacement: Option<String>,
}

/// Everything that a plugin says about a row in one category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowNotes {
    pub row: RowId,
    /// The text that the notes are about.
    pub text: Box<str>,
    pub category: Text,
    pub notes: Vec<Note>,
}

impl RowNotes {
    pub(crate) fn new(row: &api::Row, category: Text, notes: Vec<api::Note>) -> Result<Self> {
        if !category.is_shown(MAX_CATEGORY_CHARS) {
            return Err(Error::InvalidRequest(format!("category {category:?}")));
        }
        let text = row.text.as_str();
        let mut found = Vec::with_capacity(notes.len());
        for note in notes {
            let api::Note {
                start,
                end,
                message,
                replacement,
            } = note;
            let Some(range) = byte_range(text, start, end) else {
                let reason = format!("range {start} to {end} of row {}", row.id);
                return Err(Error::InvalidRequest(reason));
            };
            let is_wanted = replacement
                .as_ref()
                .is_none_or(|new| *new != text[range] && is_shown(new, MAX_REPLACEMENT_CHARS));
            let message = Text::try_from(message)?;
            if is_wanted && message.is_shown(MAX_MESSAGE_CHARS) {
                found.push(Note {
                    start,
                    end,
                    message,
                    replacement,
                });
            }
        }
        Ok(Self {
            row: RowId(row.id),
            text: text.into(),
            category,
            notes: found,
        })
    }
}

/// Lines that a check has left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub count: usize,
    pub reason: Text,
}

impl Skipped {
    pub(crate) fn new(api::Skipped { count, reason }: api::Skipped) -> Result<Self> {
        let reason = Text::try_from(reason)?;
        if !reason.is_shown(MAX_REASON_CHARS) {
            return Err(Error::InvalidRequest(format!("reason {reason:?}")));
        }
        let count = count as usize;
        Ok(Self { count, reason })
    }
}

/// Where a range in UTF-16 is in `text`. Nothing if it ends before it starts, is outside or cuts a character.
pub fn byte_range(text: &str, start: u32, end: u32) -> Option<Range<usize>> {
    if start > end {
        return None;
    }
    let mut units = 0;
    let mut first = None;
    let ends = std::iter::once((text.len(), '\0'));
    for (at, c) in text.char_indices().chain(ends) {
        if units == start {
            first = Some(at);
        }
        if units == end {
            return Some(first?..at);
        }
        if units > end {
            break;
        }
        units += c.len_utf16() as u32;
    }
    None
}

/// Asks the plugin about many lines, a few at a time, and a server about what it answers.
#[derive(Debug)]
pub struct Check {
    pub title: Text,
    pub(crate) options: String,
    /// Nothing for every line.
    pub rows: Vec<RowId>,
    /// Of one step, if the plugin has a limit.
    pub max_rows: Option<NonZeroUsize>,
}

impl Check {
    pub(crate) fn new(
        title: Text,
        options: String,
        rows: Vec<RowId>,
        max_rows: Option<u32>,
    ) -> Result<Self> {
        if !title.is_shown(MAX_TITLE_CHARS) {
            return Err(Error::InvalidRequest(format!("title {title:?}")));
        }
        let max_rows = max_rows.map(|max| {
            let max = NonZeroUsize::new(max as usize);
            max.ok_or_else(|| Error::InvalidRequest("a check of no lines".to_owned()))
        });
        let max_rows = max_rows.transpose()?;
        let options = ExtValue::parse(options);
        let options = options.map_err(|error| Error::InvalidRequest(error.to_string()))?;
        Ok(Self {
            title,
            options: options.as_json().to_owned(),
            rows,
            max_rows,
        })
    }

    pub fn step(&self, rows: Vec<RowId>) -> CheckStep {
        CheckStep {
            options: self.options.clone(),
            rows,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckStep {
    pub options: String,
    pub rows: Vec<RowId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(text: &str, start: u32, end: u32, replacement: Option<&str>) -> Result<Vec<Note>> {
        let row = api::Row {
            id: 1,
            kind: api::RowKind::Line,
            text: text.into(),
            time: api::Time {
                start_ms: None,
                end_ms: None,
            },
            ext: Vec::new(),
        };
        let note = api::Note {
            start,
            end,
            message: api::Text::Plain("why".into()),
            replacement: replacement.map(Into::into),
        };
        RowNotes::new(&row, Text::Plain("Typos".into()), vec![note]).map(|found| found.notes)
    }

    #[test]
    fn a_range_never_cuts_a_character() {
        let text = "あ🎤b";
        assert_eq!(byte_range(text, 0, 1), Some(0..3));
        assert_eq!(byte_range(text, 1, 3), Some(3..7));
        assert_eq!(byte_range(text, 3, 4), Some(7..8));
        assert_eq!(byte_range(text, 4, 4), Some(8..8));
        assert_eq!(byte_range("", 0, 0), Some(0..0));
        for (start, end) in [(1, 2), (2, 3), (3, 1), (0, 5), (5, 5), (0, u32::MAX)] {
            assert_eq!(byte_range(text, start, end), None, "{start} to {end}");
            assert!(notes(text, start, end, None).is_err());
        }
    }

    #[test]
    fn a_suggestion_that_changes_nothing_or_hides_something_is_left_out() {
        assert_eq!(notes("abc", 1, 2, Some("x")).unwrap().len(), 1);
        assert_eq!(notes("abc", 1, 2, Some("")).unwrap().len(), 1);
        assert_eq!(notes("abc", 1, 2, None).unwrap().len(), 1);
        for replacement in ["b", "x\u{202e}", "x\ny"] {
            assert_eq!(notes("abc", 1, 2, Some(replacement)).unwrap(), []);
        }
    }
}
