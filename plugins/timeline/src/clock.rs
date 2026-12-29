const MS_PER_SECOND: u64 = 1_000;
const SECONDS_PER_MINUTE: u64 = 60;
const MINUTES_PER_HOUR: u64 = 60;

/// Such as `1:02.345`, or `1:02:03.456` from an hour on.
pub(crate) fn format(ms: u32) -> String {
    let ms = u64::from(ms);
    let (seconds, ms) = (ms / MS_PER_SECOND, ms % MS_PER_SECOND);
    let (minutes, seconds) = (seconds / SECONDS_PER_MINUTE, seconds % SECONDS_PER_MINUTE);
    let (hours, minutes) = (minutes / MINUTES_PER_HOUR, minutes % MINUTES_PER_HOUR);
    if hours == 0 {
        format!("{minutes}:{seconds:02}.{ms:03}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}.{ms:03}")
    }
}

/// Takes what `format` makes, and seconds alone such as `62.3`.
pub(crate) fn parse(text: &str) -> Option<u32> {
    let is_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let (whole, fraction) = match text.trim().split_once('.') {
        Some((whole, fraction)) if is_digits(fraction) && fraction.len() <= 3 => (whole, fraction),
        Some(_) => return None,
        None => (text.trim(), ""),
    };
    let parts: Vec<_> = whole.split(':').collect();
    if parts.len() > 3 || !parts.iter().all(|part| is_digits(part)) {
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
    let ms: u64 = format!("{fraction:0<3}").parse().ok()?;
    let ms = seconds.checked_mul(MS_PER_SECOND)?.checked_add(ms)?;
    u32::try_from(ms).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_shown_can_be_typed_in_again() {
        for (ms, text) in [
            (0, "0:00.000"),
            (62_345, "1:02.345"),
            (3_723_456, "1:02:03.456"),
        ] {
            assert_eq!(format(ms), text);
            assert_eq!(parse(text), Some(ms));
        }
        assert_eq!(parse(&format(u32::MAX)), Some(u32::MAX));
        for (text, ms) in [("62.3", 62_300), (" 90 ", 90_000), ("1:05", 65_000)] {
            assert_eq!(parse(text), Some(ms));
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            ".",
            "1.",
            ".5",
            "1:",
            "-1",
            "+1",
            "1:60",
            "1.2345",
            "1:2:3:4",
            "a",
            "１",
            "99999:00:00",
            "99999999999999999999999",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
