use std::fmt::Write;

use serde::{Deserialize, Serialize};

const MS_PER_SECOND: u64 = 1_000;
const SECONDS_PER_MINUTE: u64 = 60;
const MINUTES_PER_HOUR: u64 = 60;
const ARROW: &str = "-->";
const VTT_HEADER: &str = "WEBVTT";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Format {
    Srt,
    Vtt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cue {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) text: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Parsed {
    pub(crate) cues: Vec<Cue>,
    /// Blocks with a time that cannot be read, or with none, such as what stands after an empty line in a cue.
    pub(crate) unread: usize,
}

impl Format {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Vtt => "vtt",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Srt => "SRT",
            Self::Vtt => "VTT",
        }
    }

    /// Stands before the first cue.
    pub(crate) fn header(self) -> &'static str {
        match self {
            Self::Srt => "",
            Self::Vtt => "WEBVTT\n\n",
        }
    }

    pub(crate) fn write(self, to: &mut String, number: u64, cue: &Cue) {
        let (start, end) = (self.time(cue.start), self.time(cue.end));
        // Fails never, since the target is a string.
        let _ = writeln!(to, "{number}\n{start} {ARROW} {end}");
        // An empty line would end the cue.
        for line in cue.text.lines().filter(|line| !line.trim().is_empty()) {
            match self {
                Self::Srt => to.push_str(line),
                Self::Vtt => to.push_str(&escape(line)),
            }
            to.push('\n');
        }
        to.push('\n');
    }

    fn time(self, ms: u32) -> String {
        let ms = u64::from(ms);
        let (seconds, ms) = (ms / MS_PER_SECOND, ms % MS_PER_SECOND);
        let (minutes, seconds) = (seconds / SECONDS_PER_MINUTE, seconds % SECONDS_PER_MINUTE);
        let (hours, minutes) = (minutes / MINUTES_PER_HOUR, minutes % MINUTES_PER_HOUR);
        let mark = match self {
            Self::Srt => ',',
            Self::Vtt => '.',
        };
        format!("{hours:02}:{minutes:02}:{seconds:02}{mark}{ms:03}")
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Reads SRT and VTT. Numbers, names, and the notes and styles of VTT are left out.
pub(crate) fn parse(text: &str) -> Parsed {
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let is_vtt = text.starts_with(VTT_HEADER);
    let mut parsed = Parsed::default();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        let is_comment = is_vtt && line.split_whitespace().next() == Some("NOTE");
        // The time is on the first line of a block, or on the second after a number or a name.
        let has_name = !line.contains(ARROW);
        let time = if is_comment {
            None
        } else if has_name {
            lines.next_if(|line| line.contains(ARROW))
        } else {
            Some(line)
        };
        let mut text = Vec::new();
        while let Some(line) = lines.next_if(|line| !line.trim().is_empty()) {
            text.push(line.trim());
        }
        let Some(time) = time else {
            parsed.unread += usize::from(!(is_vtt && is_apart(line)));
            continue;
        };
        match read_times(time) {
            Some((start, end)) => {
                let text = plain(&text.join("\n"), is_vtt);
                if !text.is_empty() {
                    parsed.cues.push(Cue { start, end, text });
                }
            }
            None => parsed.unread += 1,
        }
    }
    parsed
}

/// Whether a block of VTT without a time is no lost text.
fn is_apart(line: &str) -> bool {
    let word = line.split_whitespace().next().unwrap_or_default();
    word == "NOTE" || word.starts_with(VTT_HEADER) || matches!(line.trim(), "STYLE" | "REGION")
}

fn read_times(line: &str) -> Option<(u32, u32)> {
    let (start, end) = line.split_once(ARROW)?;
    // Settings of the place on the screen may follow.
    let end = end.split_whitespace().next()?;
    let (start, end) = (read_time(start.trim())?, read_time(end)?);
    (start <= end).then_some((start, end))
}

fn read_time(text: &str) -> Option<u32> {
    let is_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let (whole, ms) = text.split_once([',', '.'])?;
    let parts: Vec<_> = whole.split(':').collect();
    let is_time = matches!(parts.len(), 2 | 3) && parts.iter().all(|part| is_digits(part));
    if !is_time || !is_digits(ms) || ms.len() > 3 {
        return None;
    }
    let mut seconds: u64 = 0;
    for (at, part) in parts.iter().enumerate() {
        let part: u64 = part.parse().ok()?;
        if at > 0 && part >= SECONDS_PER_MINUTE {
            return None;
        }
        seconds = seconds.checked_mul(SECONDS_PER_MINUTE)?.checked_add(part)?;
    }
    let ms: u64 = format!("{ms:0<3}").parse().ok()?;
    let ms = seconds.checked_mul(MS_PER_SECOND)?.checked_add(ms)?;
    u32::try_from(ms).ok()
}

/// Drops marks for the look, such as `<i>` and `{\an8}`. Other angle brackets belong to the text.
fn plain(text: &str, is_vtt: bool) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['<', '{']) {
        plain.push_str(&rest[..at]);
        rest = &rest[at..];
        let (open, close) = if rest.starts_with('<') {
            ('<', '>')
        } else {
            ('{', '}')
        };
        // Stops at the next mark, so that many open ones do not each read all the rest.
        let end = rest[1..].find([open, close]).map(|end| end + 1);
        let end = end.filter(|end| rest[*end..].starts_with(close));
        let mark = end.map(|end| &rest[1..end]);
        let mark = mark.filter(|mark| match close {
            '}' => mark.starts_with('\\'),
            _ => is_tag(mark, is_vtt),
        });
        let taken = mark.map_or(0, |mark| mark.len() + 2);
        if taken == 0 {
            plain.push_str(&rest[..1]);
        }
        rest = &rest[taken.max(1)..];
    }
    plain.push_str(rest);
    if is_vtt {
        plain = plain
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&nbsp;", "\u{a0}")
            .replace("&amp;", "&");
    }
    plain.trim().to_owned()
}

fn is_tag(mark: &str, is_vtt: bool) -> bool {
    let name = mark.trim_start_matches('/');
    let name = name.split([' ', '.', '=']).next().unwrap_or_default();
    let is_look = ["b", "i", "u", "s", "font"].contains(&name.to_ascii_lowercase().as_str());
    let is_time = || read_time(mark).is_some();
    is_look || is_vtt && (["c", "v", "lang", "ruby", "rt"].contains(&name) || is_time())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start: u32, end: u32, text: &str) -> Cue {
        let text = text.into();
        Cue { start, end, text }
    }

    #[test]
    fn srt_is_read_with_its_usual_blemishes() {
        let srt = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>一行目</i>\r\n二行目\r\n\r\n\r\n\
                   2\r\n01:00:00,5 --> 01:00:01,000 X1:0\r\n{\\an8}a < b & c\r\n\r\n\
                   00:00:03,000 --> 00:00:04,000\r\n番号なし";
        let expected = [
            cue(1_000, 2_500, "一行目\n二行目"),
            cue(3_600_500, 3_601_000, "a < b & c"),
            cue(3_000, 4_000, "番号なし"),
        ];
        let parsed = parse(srt);
        assert_eq!(parsed.cues, expected);
        assert_eq!(parsed.unread, 0);
    }

    #[test]
    fn vtt_is_read_without_notes_styles_and_marks() {
        let vtt = "WEBVTT - title\nKind: captions\n\nNOTE\n00:01.000 --> 00:02.000\nnot a cue\n\n\
                   STYLE\n::cue { color: red }\n\nintro\n00:01.000 --> 00:02.000 align:start\n\
                   <v 太郎>1 &lt; 2 &amp;amp;</v>\n<00:01.500><c.big>x</c>\n";
        assert_eq!(parse(vtt).cues, [cue(1_000, 2_000, "1 < 2 &amp;\nx")]);
    }

    #[test]
    fn unreadable_times_are_counted() {
        for time in [
            "00:00:02,000 --> 00:00:01,000",
            "00:99:00,000 --> 01:00:00,000",
            "9999999:00:00,000 --> 9999999:00:01,000",
            "a --> b",
            "-->",
        ] {
            let text = format!("1\n{time}\n台詞\n");
            assert_eq!(parse(&text).unread, 1, "{time}");
            assert!(parse(&text).cues.is_empty(), "{time}");
        }
        for text in ["", "\n \n", "WEBVTT", "WEBVTT\n\nREGION\nid:a\n\nNOTE a\n"] {
            assert_eq!(parse(text), Parsed::default(), "{text}");
        }
    }

    #[test]
    fn blocks_without_a_time_are_counted() {
        let cue_with_gap = "1\n00:00:01,000 --> 00:00:02,000\n一\n\n二\n三\n\n四";
        for (text, cues, unread) in [
            (cue_with_gap.to_owned(), 1, 2),
            (format!("WEBVTT\n\nSTYLE\na\n\n{cue_with_gap}"), 1, 2),
            ("ただの文章\n\n二段落目".to_owned(), 0, 2),
            ("NOTE\n\n<".to_owned(), 0, 2),
        ] {
            let parsed = parse(&text);
            assert_eq!((parsed.cues.len(), parsed.unread), (cues, unread), "{text}");
        }
    }

    #[test]
    fn many_open_marks_take_no_longer_than_other_text() {
        for (open, close) in [("<", ""), ("<", ">"), ("{", "}"), ("<{", ">}")] {
            let text = open.repeat(300_000 / open.len()) + close;
            let start = std::time::Instant::now();
            assert!(plain(&text, true) == text);
            assert!(start.elapsed().as_secs() < 1, "{open}{close}");
        }
        assert_eq!(plain("<<i>a</i>{{\\an8}b", false), "<a{b");
    }

    #[test]
    fn what_is_written_reads_the_same() {
        let cues = [
            cue(0, 1, "a\nb"),
            cue(3_723_004, u32::MAX, "1 --> 2 <b> & &lt;"),
        ];
        for format in [Format::Srt, Format::Vtt] {
            let mut text = format.header().to_owned();
            for (cue, number) in cues.iter().zip(1..) {
                format.write(&mut text, number, cue);
            }
            let parsed = parse(&text).cues;
            assert_eq!(parsed[0], cues[0]);
            if format == Format::Vtt {
                assert_eq!(parsed[1], cues[1]);
            }
            assert!(text.contains("\n\n2\n01:02:03"), "{text}");
        }
        let mut text = String::new();
        Format::Srt.write(&mut text, 1, &cue(0, 61_001, "a\n\n \nb"));
        assert_eq!(text, "1\n00:00:00,000 --> 00:01:01,001\na\nb\n\n");
    }
}
