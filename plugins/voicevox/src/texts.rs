use viiiv_plugin::Text;

viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn get_reading() = ["Get reading", "読みを取得"];
    pub(crate) fn make_voice() = ["Make voice", "音声を作る"];
    pub(crate) fn reset_intonation() = ["Reset intonation", "抑揚を元に戻す"];
    pub(crate) fn load_voices() = ["Load voices", "声の一覧を読み込む"];
    pub(crate) fn refresh_voices() = ["Refresh voices", "声の一覧を更新"];
    pub(crate) fn play() = ["Play", "再生"];
    pub(crate) fn unknown_voice(style: u32) = [
        format!("Unknown voice ({style})"),
        format!("不明な声（{style}）"),
    ];
    pub(crate) fn cut(shown: usize) = [
        format!("Showing only the first {shown} moras"),
        format!("最初の {shown} モーラだけを表示しています"),
    ];
    pub(crate) fn outdated() = [
        "The text or the voice has changed. Get the reading again",
        "台詞か声が変わりました。読みを取得し直してください",
    ];
    pub(crate) fn use_prosody() = [
        "Use the prosody from the viiiv Cloud",
        "viiiv Cloud の韻律を使う",
    ];
    pub(crate) fn prosody_off() = [
        "The prosody from the viiiv Cloud is turned off in the script settings",
        "viiiv Cloud の韻律は、台本の設定でオフになっています",
    ];
    pub(crate) fn prosody_on() = [
        "Speaks with the prosody from the viiiv Cloud. The script settings can turn it off",
        "viiiv Cloud の韻律で話します。台本の設定でオフにできます",
    ];
    pub(crate) fn prosody_missing() = [
        "The prosody from the viiiv Cloud is not in the voice yet",
        "viiiv Cloud の韻律は、まだ音声に反映されていません",
    ];

    pub(crate) fn not_read() = ["Get the reading first", "先に読みを取得してください"];
    pub(crate) fn not_guided() = [
        "The answer of VOICEVOX Engine does not fit the prosody. Extract the prosody again, or turn it off",
        "VOICEVOX Engine の応答が韻律に合いません。韻律を抽出し直すか、オフにしてください",
    ];
    pub(crate) fn choose_voice() = ["Choose a voice", "声を選んでください"];
    pub(crate) fn write_text() = ["Write a text", "台詞を入力してください"];
    pub(crate) fn select_line() = ["Select a line first", "先に行を選んでください"];
    pub(crate) fn bad_voice() = ["This voice is not valid", "この声は使えません"];
    pub(crate) fn bad_intonation() = [
        "The intonation does not fit the reading",
        "抑揚が読みに合いません",
    ];
    pub(crate) fn not_connected(reason: &Text) = [
        format!("Can’t connect to VOICEVOX Engine: {}", reason.get("en")),
        format!("VOICEVOX Engine に接続できません：{}", reason.get("ja")),
    ];
    pub(crate) fn bad_answer() = [
        "Can’t read the answer of VOICEVOX Engine",
        "VOICEVOX Engine の応答を読み取れません",
    ];
}
