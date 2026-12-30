viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn start_line() = ["Start line at position", "再生位置を行の開始にする"];
    pub(crate) fn end_line() = ["End line at position", "再生位置を行の終了にする"];
    pub(crate) fn uses_position() = [
        "Uses the position of the Timeline",
        "タイムラインの再生位置を使います",
    ];
    pub(crate) fn position() = ["Position", "再生位置"];
    pub(crate) fn start() = ["Start", "開始"];
    pub(crate) fn end() = ["End", "終了"];
    pub(crate) fn start_here() = ["Start here", "ここから開始"];
    pub(crate) fn end_here() = ["End here", "ここで終了"];
    pub(crate) fn part(shown: usize, total: u32) = [
        format!("{shown} of {total} lines, around the selected one"),
        format!("全 {total} 行のうち、選択中の行の前後 {shown} 行"),
    ];
    pub(crate) fn enter_time() = [
        "Enter a time like 1:23.456",
        "1:23.456 の形で時刻を入力してください",
    ];
    pub(crate) fn open_script() = ["Open a script first", "先に台本を開いてください"];
    pub(crate) fn ends_first(start: &str, end: &str) = [
        format!("The end ({end}) would come before the start ({start})"),
        format!("終了（{end}）が開始（{start}）より前になります"),
    ];
    pub(crate) fn bad_position() = [
        "This position is not valid",
        "この再生位置は使えません",
    ];
}
