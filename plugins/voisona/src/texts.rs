use viiiv_plugin::Text;

viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn speed(value: f64) = [format!("Speed: {value}"), format!("話速：{value}")];
    pub(crate) fn pitch(value: f64) = [
        format!("Pitch: {value} cents"),
        format!("音高：{value} セント"),
    ];
    pub(crate) fn intonation(value: f64) = [
        format!("Intonation: {value}"),
        format!("抑揚：{value}"),
    ];
    pub(crate) fn volume(value: f64) = [
        format!("Volume: {value} dB"),
        format!("音量：{value} dB"),
    ];
    pub(crate) fn alp(value: f64) = [
        format!("Age of the voice: {value}"),
        format!("声の年齢感：{value}"),
    ];
    pub(crate) fn huskiness(value: f64) = [
        format!("Huskiness: {value}"),
        format!("ハスキーさ：{value}"),
    ];
    pub(crate) fn style(name: &str, value: f64) = [
        format!("Style {name}: {value}"),
        format!("スタイル {name}：{value}"),
    ];
    pub(crate) fn styles_of(voice: &Text) = [
        format!("Styles of {}", voice.get("en")),
        format!("{} のスタイル", voice.get("ja")),
    ];
    pub(crate) fn style_of_script() = ["The style of the script", "台本の設定のスタイル"];
    pub(crate) fn follow_script() = ["Use the script settings", "台本の設定に戻す"];
    pub(crate) fn reset_script() = ["Reset to the usual values", "標準の値に戻す"];

    pub(crate) fn get_reading() = ["Get reading", "読みを取得"];
    pub(crate) fn make_voice() = ["Make voice", "音声を作る"];
    pub(crate) fn reset_accent() = ["Reset accent", "アクセントを元に戻す"];
    pub(crate) fn load_voices() = ["Load voices", "声の一覧を読み込む"];
    pub(crate) fn refresh_voices() = ["Refresh voices", "声の一覧を更新"];
    pub(crate) fn load_styles() = ["Load styles", "スタイルを読み込む"];
    pub(crate) fn play() = ["Play", "再生"];
    pub(crate) fn unknown_voice() = ["Unknown voice", "不明な声"];
    pub(crate) fn cut(shown: usize) = [
        format!("Showing only the first {shown} moras"),
        format!("最初の {shown} モーラだけを表示しています"),
    ];
    pub(crate) fn outdated() = [
        "The text has changed. Get the reading again to change its accent",
        "台詞が変わりました。アクセントを変えるには、読みを取得し直してください",
    ];
    pub(crate) fn no_accents() = [
        "The accent of this line can’t be changed here",
        "この行のアクセントは、ここでは変えられません",
    ];

    pub(crate) fn not_read() = ["Get the reading first", "先に読みを取得してください"];
    pub(crate) fn choose_voice() = ["Choose a voice", "声を選んでください"];
    pub(crate) fn write_text() = ["Write a text", "台詞を入力してください"];
    pub(crate) fn select_line() = ["Select a line first", "先に行を選んでください"];
    pub(crate) fn bad_voice() = ["This voice is not valid", "この声は使えません"];
    pub(crate) fn bad_accent() = [
        "The accent does not fit the reading",
        "アクセントが読みに合いません",
    ];
    pub(crate) fn no_styles() = ["Load the styles first", "先にスタイルを読み込んでください"];
    pub(crate) fn silent_style() = [
        "At least one style has to be more than 0",
        "スタイルのどれか 1 つは 0 より大きくしてください",
    ];
    pub(crate) fn too_long(most: usize) = [
        format!("VoiSona Talk takes at most {most} characters. Split the line"),
        format!("VoiSona Talk で読めるのは {most} 文字までです。行を分けてください"),
    ];
    pub(crate) fn failed(reason: &Text) = [
        format!(
            "No answer from VoiSona Talk. Check that it is running and that its API is on: {}",
            reason.get("en")
        ),
        format!(
            "VoiSona Talk から応答がありません。起動していて、API が有効であることを確認してください：{}",
            reason.get("ja")
        ),
    ];
    pub(crate) fn not_made() = [
        "VoiSona Talk could not read this line. Change the text or the reading",
        "VoiSona Talk はこの行を読めませんでした。台詞か読みを変えてください",
    ];
    pub(crate) fn other_voice(name: &str) = [
        format!("VoiSona Talk does not have the voice “{name}”. Install it there or choose another"),
        format!("VoiSona Talk に声「{name}」がありません。VoiSona Talk に追加するか、別の声を選んでください"),
    ];
    pub(crate) fn bad_answer() = [
        "Can’t read the answer of VoiSona Talk",
        "VoiSona Talk の応答を読み取れません",
    ];
}
