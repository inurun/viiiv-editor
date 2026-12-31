use std::ops::Range;

/// Letters that belong to the mora before them.
const SMALL: &str = "ァィゥェォャュョヮ";
/// Follows a mora whose vowel has no voice.
const VOICELESS: char = '’';
const LOW: char = 'l';
const HIGH: char = 'h';

/// The moras of an analyzed text and whether each is high.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Accents {
    pub(crate) labels: Vec<String>,
    pub(crate) highs: Vec<bool>,
    /// Where the `hl` of each word is.
    places: Vec<Range<usize>>,
}

impl Accents {
    /// Nothing if the moras cannot be told apart in the way of the app.
    pub(crate) fn of(tsml: &str) -> Option<Self> {
        let mut accents = Self::default();
        let mut rest = 0;
        while let Some(start) = tsml[rest..].find('<') {
            let tag = Tag::read(tsml, rest + start + 1)?;
            rest = tag.end;
            if tag.name != "word" {
                continue;
            }
            let labels = moras(tag.value(tsml, "pronunciation"));
            let Some(place) = tag.place("hl") else {
                if labels.is_empty() {
                    continue;
                }
                return None;
            };
            let highs = tsml[place.clone()].chars().map(|c| match c {
                HIGH => Some(true),
                LOW => Some(false),
                _ => None,
            });
            let highs = highs.collect::<Option<Vec<_>>>()?;
            if labels.len() != highs.len() {
                return None;
            }
            accents.labels.extend(labels);
            accents.highs.extend(highs);
            accents.places.push(place);
        }
        Some(accents)
    }

    /// `tsml` is what this was read from.
    pub(crate) fn write(&self, tsml: &str) -> String {
        let mut highs = self.highs.iter();
        let mut written = String::with_capacity(tsml.len());
        let mut from = 0;
        for place in &self.places {
            written.push_str(&tsml[from..place.start]);
            let marks = highs.by_ref().take(place.len());
            written.extend(marks.map(|high| if *high { HIGH } else { LOW }));
            from = place.end;
        }
        written.push_str(&tsml[from..]);
        written
    }
}

struct Tag<'a> {
    name: &'a str,
    attributes: Vec<(&'a str, Range<usize>)>,
    end: usize,
}

impl<'a> Tag<'a> {
    /// `at` is behind the `<`. A value may contain a `>`.
    fn read(tsml: &'a str, at: usize) -> Option<Self> {
        let is_end = |c: char| c.is_whitespace() || matches!(c, '>' | '/' | '=');
        let word = |at: usize| {
            let end = tsml[at..].find(is_end).map_or(tsml.len(), |end| at + end);
            (&tsml[at..end], end)
        };
        let closing = usize::from(tsml[at..].starts_with('/'));
        let (name, mut at) = word(at + closing);
        let mut attributes = Vec::new();
        loop {
            let next = tsml[at..].chars().next()?;
            if next == '>' {
                let end = at + 1;
                return Some(Self {
                    name: if closing == 0 { name } else { "" },
                    attributes,
                    end,
                });
            }
            if is_end(next) {
                at += next.len_utf8();
                continue;
            }
            let (name, end) = word(at);
            let quoted = tsml[end..].trim_start().strip_prefix('=')?.trim_start();
            let quote = quoted.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let start = tsml.len() - quoted.len() + 1;
            let end = start + tsml[start..].find(quote)?;
            attributes.push((name, start..end));
            at = end + 1;
        }
    }

    fn place(&self, name: &str) -> Option<Range<usize>> {
        let mut attributes = self.attributes.iter();
        let found = attributes.find(|(other, _)| *other == name)?;
        Some(found.1.clone())
    }

    fn value(&self, tsml: &'a str, name: &str) -> &'a str {
        self.place(name).map_or("", |place| &tsml[place])
    }
}

/// Signs such as a comma are no moras.
fn moras(pronunciation: &str) -> Vec<String> {
    let mut moras: Vec<String> = Vec::new();
    for c in pronunciation.chars() {
        match moras.last_mut() {
            Some(last) if SMALL.contains(c) => last.push(c),
            _ if c != VOICELESS && c.is_alphanumeric() => moras.push(c.into()),
            _ => {}
        }
    }
    moras
}

#[cfg(test)]
mod tests {
    use super::*;

    const TSML: &str = r#"<tsml><acoustic_phrase><word chain="0" hl="lhh" original="a>b" pronunciation="キョ’ーワ">今日は</word><word hl="" pronunciation="、">、</word></acoustic_phrase><acoustic_phrase><word pronunciation='ネッ' hl = 'hl'/></acoustic_phrase></tsml>"#;

    #[test]
    fn accents_are_read_and_written_in_their_places() {
        let mut accents = Accents::of(TSML).unwrap();
        assert_eq!(accents.labels, ["キョ", "ー", "ワ", "ネ", "ッ"]);
        assert_eq!(accents.highs, [false, true, true, true, false]);
        assert_eq!(accents.write(TSML), TSML);
        accents.highs = vec![true, false, false, false, true];
        let written = accents.write(TSML);
        let expected = TSML.replace("\"lhh\"", "\"hll\"").replace("'hl'", "'lh'");
        assert_eq!(written, expected);
    }

    #[test]
    fn a_word_without_moras_needs_no_accents() {
        let tsml = r#"<word hl="lh" pronunciation="アイ"><word pronunciation="、"><word><word hl="h" pronunciation="ウ">"#;
        let mut accents = Accents::of(tsml).unwrap();
        assert_eq!(accents.labels, ["ア", "イ", "ウ"]);
        assert_eq!(accents.write(tsml), tsml);
        accents.highs = vec![true, false, false];
        let expected = tsml.replace("\"lh\"", "\"hl\"").replace("\"h\"", "\"l\"");
        assert_eq!(accents.write(tsml), expected);
    }

    #[test]
    fn what_does_not_fit_together_has_no_accents() {
        for tsml in [
            r#"<word hl="lh" pronunciation="ア">"#,
            r#"<word pronunciation="ア">"#,
            r#"<word hl="x" pronunciation="ア">"#,
            r#"<word hl="l" pronunciation="ア"#,
            r#"<word hl=l>"#,
            "<",
            "<word",
        ] {
            assert_eq!(Accents::of(tsml), None, "{tsml}");
        }
        assert_eq!(Accents::of("text"), Some(Accents::default()));
    }
}
