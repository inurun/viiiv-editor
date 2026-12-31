use viiiv_plugin::Text;

viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn speed(value: f64) = [format!("Speed: {value}"), format!("話速：{value}")];
    pub(crate) fn pitch(value: f64) = [format!("Pitch: {value}"), format!("音高：{value}")];
    pub(crate) fn intonation(value: f64) = [
        format!("Intonation: {value}"),
        format!("抑揚：{value}"),
    ];
    pub(crate) fn volume(value: f64) = [format!("Volume: {value}"), format!("音量：{value}")];
    pub(crate) fn pre_silence(value: f64) = [
        format!("Silence before: {value} s"),
        format!("前の無音：{value} 秒"),
    ];
    pub(crate) fn post_silence(value: f64) = [
        format!("Silence after: {value} s"),
        format!("後の無音：{value} 秒"),
    ];
    pub(crate) fn follow_script() = ["Use the script settings", "台本の設定に戻す"];
    pub(crate) fn reset_script() = ["Reset to the usual values", "標準の値に戻す"];

    pub(crate) fn get_reading() = ["Get reading", "読みを取得"];
    pub(crate) fn make_voice() = ["Make voice", "音声を作る"];
    pub(crate) fn reset_accent() = ["Reset accent", "アクセントを元に戻す"];
    pub(crate) fn load_voices() = ["Load voices", "声の一覧を読み込む"];
    pub(crate) fn refresh_voices() = ["Refresh voices", "声の一覧を更新"];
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

    pub(crate) fn not_read() = ["Get the reading first", "先に読みを取得してください"];
    pub(crate) fn choose_voice() = ["Choose a voice", "声を選んでください"];
    pub(crate) fn write_text() = ["Write a text", "台詞を入力してください"];
    pub(crate) fn select_line() = ["Select a line first", "先に行を選んでください"];
    pub(crate) fn bad_voice() = ["This voice is not valid", "この声は使えません"];
    pub(crate) fn bad_accent() = [
        "The accent does not fit the reading",
        "アクセントが読みに合いません",
    ];
    pub(crate) fn failed(reason: &Text) = [
        format!("No answer from COEIROINK. Check that it is running: {}", reason.get("en")),
        format!("COEIROINK から応答がありません。起動しているか確認してください：{}", reason.get("ja")),
    ];
    pub(crate) fn not_made(reason: &Text) = [
        format!(
            "COEIROINK did not make the voice. Check that it is running, has this voice and can read the text: {}",
            reason.get("en")
        ),
        format!(
            "COEIROINK で音声を作れませんでした。起動していること、この声があること、読める台詞であることを確認してください：{}",
            reason.get("ja")
        ),
    ];
    pub(crate) fn bad_answer() = [
        "Can’t read the answer of COEIROINK",
        "COEIROINK の応答を読み取れません",
    ];
}
