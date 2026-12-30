viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn narration() = ["Narration", "ナレーション"];
    pub(crate) fn speaker_letter(letter: char) = [
        format!("Speaker {letter}"),
        format!("話者 {letter}"),
    ];
    pub(crate) fn speaker_number(number: usize) = [
        format!("Speaker {number}"),
        format!("話者 {number}"),
    ];
    pub(crate) fn speaker() = ["Speaker", "話者"];
    pub(crate) fn speaker_name() = ["Speaker name", "話者名"];
    pub(crate) fn name() = ["Name", "名前"];
    pub(crate) fn add() = ["Add speaker", "話者を追加"];
    pub(crate) fn remove() = ["Remove", "削除"];
    pub(crate) fn enter_name() = ["Enter a name", "名前を入力してください"];
    pub(crate) fn gone() = ["This speaker is gone", "この話者はもういません"];
    pub(crate) fn there_already() = ["This speaker is there already", "この話者はすでにいます"];
    pub(crate) fn too_many(max: usize) = [
        format!("No more than {max} speakers"),
        format!("話者は {max} 人までです"),
    ];
}
