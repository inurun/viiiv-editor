viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn export_subtitles() = ["Export subtitles", "字幕を書き出す"];
    pub(crate) fn last_options() = [
        "With the options of the last time",
        "前回と同じ設定で書き出します",
    ];
    pub(crate) fn format() = ["Format", "形式"];
    pub(crate) fn skip() = ["Skip lines without a time", "時刻のない行を飛ばす"];
    pub(crate) fn export(format: &str) = [
        format!("Export {format}"),
        format!("{format} を書き出す"),
    ];
    pub(crate) fn import() = ["Import SRT / VTT", "SRT / VTT を読み込む"];
    pub(crate) fn paste_here() = [
        "Paste the contents of a subtitle file",
        "字幕ファイルの内容を貼り付けてください",
    ];
    pub(crate) fn paste_first() = ["Paste subtitles first", "先に字幕を貼り付けてください"];
    pub(crate) fn add() = ["Add to the end of the script", "台本の末尾に追加"];
    pub(crate) fn cancel() = ["Cancel", "キャンセル"];
    pub(crate) fn importable(count: u64, unread: u64) = [
        match unread {
            0 => format!("{} can be imported", lines(count)),
            _ => format!(
                "{} can be imported. Skipped {unread} without a readable time",
                lines(count)
            ),
        },
        match unread {
            0 => format!("{count} 行を読み込めます"),
            _ => format!("{count} 行を読み込めます。時刻を読み取れない {unread} 行は飛ばします"),
        },
    ];
    pub(crate) fn too_large() = [
        "The subtitles are too large. Split them into parts smaller than 1 MB",
        "字幕が大きすぎます。1 MB より小さく分けてください",
    ];
    pub(crate) fn choose_format() = ["Choose SRT or VTT", "SRT か VTT を選んでください"];
    pub(crate) fn open_script() = ["Open a script first", "先に台本を開いてください"];
    pub(crate) fn nothing_found() = [
        "No SRT or VTT subtitles found",
        "SRT または VTT の字幕が見つかりません",
    ];
    pub(crate) fn too_many(count: usize, max: usize) = [
        format!("{count} lines are too many. Paste at most {max} at once"),
        format!("{count} 行は多すぎます。一度に貼り付けられるのは {max} 行までです"),
    ];
    pub(crate) fn untimed(count: u64, first: &str) = [
        format!(
            "No start or end time: {}, first “{first}”. Set the times or skip these lines",
            lines(count)
        ),
        format!("開始か終了の時刻がない行が {count} 行あります（最初は「{first}」）。時刻を設定するか、これらの行を飛ばしてください"),
    ];
    pub(crate) fn no_lines() = [
        "No lines to export. Add text and times to them",
        "書き出せる行がありません。行に台詞と時刻を設定してください",
    ];
    pub(crate) fn bad_result() = ["Can’t read the result", "結果を読み取れません"];
    pub(crate) fn exported(file: &str, written: u64, untimed: u64, unordered: u64) = [
        in_english(file, written, untimed, unordered),
        in_japanese(file, written, untimed, unordered),
    ];
}

fn in_english(file: &str, written: u64, untimed: u64, unordered: u64) -> String {
    let mut text = format!("Exported {} to exports/{file}", lines(written));
    if untimed > 0 {
        text.push_str(&format!(". {} skipped without a time", lines(untimed)));
    }
    if unordered > 0 {
        text.push_str(&format!(
            ". {} starting before the line above",
            lines(unordered)
        ));
    }
    text
}

fn in_japanese(file: &str, written: u64, untimed: u64, unordered: u64) -> String {
    let mut text = format!("{written} 行を exports/{file} に書き出しました");
    if untimed > 0 {
        text.push_str(&format!("。時刻のない {untimed} 行は飛ばしました"));
    }
    if unordered > 0 {
        text.push_str(&format!("。{unordered} 行は上の行より前に始まります"));
    }
    text
}

fn lines(count: u64) -> String {
    format!("{count} {}", if count == 1 { "line" } else { "lines" })
}
