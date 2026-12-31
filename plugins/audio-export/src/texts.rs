use crate::Progress;

viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn export_audio() = ["Export audio", "音声を書き出す"];
    pub(crate) fn last_options() = [
        "With the options of the last time",
        "前回と同じ設定で書き出します",
    ];
    pub(crate) fn gap() = [
        "Seconds of silence before a line without a time",
        "時刻のない行の前に入れる無音（秒）",
    ];
    pub(crate) fn rate() = ["Sampling rate", "サンプリングレート"];
    pub(crate) fn same_rate() = ["Same as the first audio", "最初の音声と同じ"];
    pub(crate) fn hertz(rate: u32) = [
        format!("{},{:03} Hz", rate / 1_000, rate % 1_000),
        format!("{},{:03} Hz", rate / 1_000, rate % 1_000),
    ];
    pub(crate) fn skip() = ["Skip lines without audio", "音声のない行を飛ばす"];
    pub(crate) fn export() = ["Export WAV", "WAV を書き出す"];
    pub(crate) fn too_long() = [
        "More than 4 GB does not fit into a WAV",
        "WAV には 4 GB を超える音声を書き出せません",
    ];
    pub(crate) fn not_wav(line: &str) = [
        format!("The audio of “{line}” is not a WAV that can be joined"),
        format!("「{line}」の音声は、つなげられる WAV ではありません"),
    ];
    pub(crate) fn other_format(line: &str) = [
        format!("The audio of “{line}” cannot be brought into the format of the others"),
        format!("「{line}」の音声は、ほかの行の形式に変換できません"),
    ];
    pub(crate) fn missing(count: u64, first: &str) = [
        format!(
            "No audio yet: {}, first “{first}”. Make the audio or skip these lines",
            lines(count)
        ),
        format!("音声のない行が {count} 行あります（最初は「{first}」）。音声を作るか、これらの行を飛ばしてください"),
    ];
    pub(crate) fn no_audio() = [
        "No audio to export. Make the audio of the lines first",
        "書き出せる音声がありません。先に行の音声を作ってください",
    ];
    pub(crate) fn bad_result() = ["Can’t read the result", "結果を読み取れません"];
    pub(crate) fn exported(progress: &Progress, file: &str) = [
        in_english(progress, file),
        in_japanese(progress, file),
    ];
}

fn in_english(progress: &Progress, file: &str) -> String {
    let mut text = format!("Exported {} to exports/{file}", lines(progress.written));
    for (count, note) in [
        (
            progress.voiceless,
            "left out, since the speaker has no voice",
        ),
        (progress.missing, "skipped without audio"),
        (progress.shifted, "moved behind the audio before"),
    ] {
        if count > 0 {
            text.push_str(&format!(". {} {note}", lines(count)));
        }
    }
    text
}

fn in_japanese(progress: &Progress, file: &str) -> String {
    let mut text = format!("{} 行を exports/{file} に書き出しました", progress.written);
    for (count, note) in [
        (progress.voiceless, "は話者に声がないため除きました"),
        (progress.missing, "は音声がないため飛ばしました"),
        (progress.shifted, "は前の音声の後ろにずらしました"),
    ] {
        if count > 0 {
            text.push_str(&format!("。{count} 行{note}"));
        }
    }
    text
}

fn lines(count: u64) -> String {
    format!("{count} {}", if count == 1 { "line" } else { "lines" })
}
