/// The Unicode category `Cf` and the property `Default_Ignorable_Code_Point`, which are invisible or
/// change the order of others, and the blank Braille pattern.
const HIDDEN: [(char, char); 26] = [
    ('\u{ad}', '\u{ad}'),
    ('\u{34f}', '\u{34f}'),
    ('\u{600}', '\u{605}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{6dd}', '\u{6dd}'),
    ('\u{70f}', '\u{70f}'),
    ('\u{890}', '\u{891}'),
    ('\u{8e2}', '\u{8e2}'),
    ('\u{115f}', '\u{1160}'),
    ('\u{17b4}', '\u{17b5}'),
    ('\u{180b}', '\u{180f}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2060}', '\u{206f}'),
    ('\u{2800}', '\u{2800}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{fe00}', '\u{fe0f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{ffa0}', '\u{ffa0}'),
    ('\u{fff0}', '\u{fffb}'),
    ('\u{110bd}', '\u{110bd}'),
    ('\u{110cd}', '\u{110cd}'),
    ('\u{13430}', '\u{1343f}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0000}', '\u{e0fff}'),
];

/// Whether a person who decides about the text sees all of it, as it is.
pub(crate) fn is_shown(text: &str, max_chars: usize) -> bool {
    let is_line_break = |c: char| matches!(c, '\u{2028}' | '\u{2029}');
    let is_in_table = |c: char| {
        let mut ranges = HIDDEN.iter();
        ranges.any(|(first, last)| (*first..=*last).contains(&c))
    };
    let is_hidden = |c: char| c.is_control() || is_line_break(c) || is_in_table(c);
    text.chars().count() <= max_chars && !text.contains(is_hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_that_nobody_sees_are_found() {
        for c in "\u{34f}\u{115f}\u{1160}\u{202e}\u{2800}\u{3164}\u{fe0f}\u{ffa0}\u{e0100}".chars()
        {
            assert!(!is_shown(&format!("a{c}b"), 9), "{c:?}");
        }
        assert!(is_shown("한글 ｶﾞ　が🎤", 9));
    }
}
