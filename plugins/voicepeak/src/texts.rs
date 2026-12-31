use viiiv_plugin::Text;

/// The names of the emotions that most narrators have, as the app shows them.
fn in_japanese(emotion: &str) -> &str {
    match emotion {
        "happy" => "幸せ",
        "fun" => "楽しみ",
        "angry" => "怒り",
        "sad" => "悲しみ",
        other => other,
    }
}

viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn speed(value: f64) = [
        format!("Speed: {}%", value.round()),
        format!("話速：{}%", value.round()),
    ];
    pub(crate) fn pitch(value: f64) = [
        format!("Pitch: {}", value.round()),
        format!("音高：{}", value.round()),
    ];
    pub(crate) fn emotion(name: &str) = [name, in_japanese(name)];
    pub(crate) fn emotion_level(name: &str, value: f64) = [
        format!("Emotion {name}: {value}"),
        format!("感情 {}：{value}", in_japanese(name)),
    ];
    pub(crate) fn emotions_of(narrator: &str) = [
        format!("Emotions of {narrator}"),
        format!("{narrator} の感情"),
    ];
    pub(crate) fn emotion_of_script() = ["The emotion of the script", "台本の設定の感情"];
    pub(crate) fn no_emotion() = ["No emotion", "感情なし"];
    pub(crate) fn follow_script() = ["Use the script settings", "台本の設定に戻す"];
    pub(crate) fn reset_script() = ["Reset to the usual values", "標準の値に戻す"];

    pub(crate) fn make_voice() = ["Make voice", "音声を作る"];
    pub(crate) fn load_voices() = ["Load voices", "声の一覧を読み込む"];
    pub(crate) fn refresh_voices() = ["Refresh voices", "声の一覧を更新"];
    pub(crate) fn load_emotions() = ["Load emotions", "感情を読み込む"];
    pub(crate) fn play() = ["Play", "再生"];
    pub(crate) fn unknown_voice() = ["Unknown voice", "不明な声"];

    pub(crate) fn choose_voice() = ["Choose a voice", "声を選んでください"];
    pub(crate) fn write_text() = ["Write a text", "台詞を入力してください"];
    pub(crate) fn select_line() = ["Select a line first", "先に行を選んでください"];
    pub(crate) fn bad_voice() = ["This voice is not valid", "この声は使えません"];
    pub(crate) fn voices_first() = ["Load the voices first", "先に声の一覧を読み込んでください"];
    pub(crate) fn emotions_first(narrator: &str) = [
        format!("Load the emotions of {narrator} first"),
        format!("先に {narrator} の感情を読み込んでください"),
    ];
    pub(crate) fn no_narrator(name: &str) = [
        format!("VOICEPEAK does not have the voice “{name}”. Install it there and refresh the voices, or choose another"),
        format!("VOICEPEAK に声「{name}」がありません。VOICEPEAK に追加して声の一覧を更新するか、別の声を選んでください"),
    ];
    pub(crate) fn no_such_emotion(narrator: &str, name: &str) = [
        format!("{narrator} does not have the emotion “{name}”. Go back to the settings of the script or the usual values"),
        format!("{narrator} に感情「{name}」がありません。台本の設定か標準の値に戻してください"),
    ];
    pub(crate) fn no_narrators() = [
        "VOICEPEAK has no voices. Install one there",
        "VOICEPEAK に声がありません。VOICEPEAK に声を追加してください",
    ];
    pub(crate) fn too_long(most: usize) = [
        format!("VOICEPEAK takes at most {most} characters. Split the line"),
        format!("VOICEPEAK で読めるのは {most} 文字までです。行を分けてください"),
    ];
    pub(crate) fn failed(reason: &Text) = [
        format!(
            "VOICEPEAK failed. If this goes on, check that it works by itself: {}",
            reason.get("en")
        ),
        format!(
            "VOICEPEAK の処理に失敗しました。続く場合は、VOICEPEAK 単体で動くか確認してください：{}",
            reason.get("ja")
        ),
    ];
}
