/// The characters of the Unicode category `Cf`, which are invisible or change the order of others.
const FORMAT: [(char, char); 21] = [
    ('\u{ad}', '\u{ad}'),
    ('\u{600}', '\u{605}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{6dd}', '\u{6dd}'),
    ('\u{70f}', '\u{70f}'),
    ('\u{890}', '\u{891}'),
    ('\u{8e2}', '\u{8e2}'),
    ('\u{180e}', '\u{180e}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2060}', '\u{2064}'),
    ('\u{2066}', '\u{206f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{fff9}', '\u{fffb}'),
    ('\u{110bd}', '\u{110bd}'),
    ('\u{110cd}', '\u{110cd}'),
    ('\u{13430}', '\u{1343f}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0001}', '\u{e0001}'),
    ('\u{e0020}', '\u{e007f}'),
];

/// Whether a person who decides about the text sees all of it, as it is.
pub(crate) fn is_shown(text: &str, max_chars: usize) -> bool {
    let is_line_break = |c: char| matches!(c, '\u{2028}' | '\u{2029}');
    let is_format = |c: char| {
        let mut ranges = FORMAT.iter();
        ranges.any(|(first, last)| (*first..=*last).contains(&c))
    };
    let is_hidden = |c: char| c.is_control() || is_line_break(c) || is_format(c);
    text.chars().count() <= max_chars && !text.contains(is_hidden)
}
