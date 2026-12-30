use viiiv_plugin::Text;

viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn prosody() = ["Prosody", "韻律"];
    pub(crate) fn extract() = ["Extract prosody", "韻律を抽出"];
    pub(crate) fn extract_line() = ["Extract prosody of this line", "この行の韻律を抽出"];
    pub(crate) fn extract_again() = ["Extract again", "もう一度抽出"];
    pub(crate) fn extracting() = ["Extracting prosody", "韻律の抽出"];
    pub(crate) fn clear() = ["Clear prosody", "韻律を消去"];
    pub(crate) fn use_for_voice() = ["Use for the voice", "音声に使う"];

    pub(crate) fn no_prosody() = ["No prosody yet", "韻律はまだありません"];
    pub(crate) fn prosody_off() = ["The prosody is turned off", "韻律はオフになっています"];
    pub(crate) fn up_to_date() = ["The prosody is up to date", "韻律は最新です"];
    pub(crate) fn text_changed() = [
        "The text has changed, so the prosody is not used. Extract it again",
        "台詞が変わったため、韻律は使われません。もう一度抽出してください",
    ];
    pub(crate) fn style_changed() = [
        "The style or the dictionary has changed. Extract the prosody again to hear it",
        "スタイルか辞書が変わりました。反映するには韻律をもう一度抽出してください",
    ];

    pub(crate) fn style() = ["Style", "スタイル"];
    pub(crate) fn usual_style(style: &Text) = [
        format!("Without a style of its own: {}", style.get("en")),
        format!("行のスタイルがないときは「{}」", style.get("ja")),
    ];
    pub(crate) fn plain() = ["Plain", "標準"];
    pub(crate) fn happy() = ["Happy", "喜び"];
    pub(crate) fn angry() = ["Angry", "怒り"];
    pub(crate) fn sad() = ["Sad", "悲しみ"];
    pub(crate) fn surprised() = ["Surprised", "驚き"];
    pub(crate) fn whispering() = ["Whispering", "ささやき"];
    pub(crate) fn sleepy() = ["Sleepy", "眠たげ"];
    pub(crate) fn own_words() = ["Own words", "自由記述"];
    pub(crate) fn style_in_own_words() = ["Style in own words", "スタイルを文章で指定"];
    pub(crate) fn own_example() = ["Calm and slow, in Japanese", "落ち着いて、ゆっくりと"];
    pub(crate) fn unknown_style() = ["This style is not known", "不明なスタイルです"];

    pub(crate) fn dictionary() = [
        "Dictionary. The accent is the mora after which the pitch falls, or 0 if it stays",
        "辞書。アクセントには、直後で音が下がるモーラの番号を入れます。下がらない語は 0 です",
    ];
    pub(crate) fn word() = ["Word", "単語"];
    pub(crate) fn as_in_text() = ["As in the text", "台詞での表記"];
    pub(crate) fn reading() = ["Reading", "読み"];
    pub(crate) fn in_kana() = ["In kana", "かな"];
    pub(crate) fn accent() = ["Accent", "アクセント"];
    pub(crate) fn automatic() = ["Automatic", "自動"];
    pub(crate) fn add_word() = ["Add word", "単語を追加"];
    pub(crate) fn remove() = ["Remove", "削除"];
    pub(crate) fn too_many_characters(max: usize) = [
        format!("No more than {max} characters"),
        format!("{max} 文字以内にしてください"),
    ];
    pub(crate) fn too_many_words(max: usize) = [
        format!("No more than {max} words"),
        format!("単語は {max} 個までです"),
    ];
    pub(crate) fn word_gone() = ["This word is gone", "この単語はもうありません"];
    pub(crate) fn write_kana() = [
        "Write the reading in kana",
        "読みはひらがなかカタカナで入力してください",
    ];
    pub(crate) fn write_accent(max: u32) = [
        format!("Write a number from 0 to {max}, or nothing"),
        format!("0 から {max} までの数字を入力するか、空にしてください"),
    ];

    pub(crate) fn too_long() = ["longer than 200 characters", "200 文字を超えています"];
    pub(crate) fn is_off() = ["prosody is turned off", "韻律がオフです"];
    pub(crate) fn is_unreadable() = [
        "the viiiv Cloud can’t read these lines",
        "viiiv Cloud が読めない行です",
    ];
    pub(crate) fn is_fresh() = ["prosody is up to date", "韻律が最新です"];

    pub(crate) fn write_text() = ["Write a text first", "先に台詞を入力してください"];
    pub(crate) fn cannot_extract(reason: &Text) = [
        format!("The prosody of this line can’t be extracted: {}", reason.get("en")),
        format!("この行の韻律は抽出できません：{}", reason.get("ja")),
    ];
    pub(crate) fn unknown_options() = ["These options are not known", "不明な設定です"];
    pub(crate) fn cannot_read() = [
        "The viiiv Cloud can’t read this line. Change the text or add its words to the dictionary",
        "viiiv Cloud はこの行を読めません。台詞を変えるか、単語を辞書に追加してください",
    ];
    pub(crate) fn not_answered() = [
        "The viiiv Cloud did not answer for this line. Extract it again",
        "この行の結果が viiiv Cloud から返りませんでした。もう一度抽出してください",
    ];
    pub(crate) fn bad_answer() = [
        "Can’t read the answer of the viiiv Cloud for this line",
        "この行についての viiiv Cloud の応答を読み取れません",
    ];
    pub(crate) fn line_failed(code: &str) = [
        format!("The viiiv Cloud could not extract the prosody of this line ({code}). Try again, or change the text"),
        format!("viiiv Cloud でこの行の韻律を抽出できませんでした（{code}）。もう一度試すか、台詞を変えてください"),
    ];

    pub(crate) fn sign_in() = [
        "Sign in to viiiv to extract prosody",
        "韻律を抽出するには viiiv にログインしてください",
    ];
    pub(crate) fn needs_pro() = [
        "Extracting prosody needs the Pro plan",
        "韻律の抽出には Pro プランが必要です",
    ];
    pub(crate) fn limit_reached() = [
        "This account has reached its limit. Try again later. Lines that are done stay",
        "このアカウントの利用上限に達しました。時間をおいてもう一度お試しください。済んだ行の結果は残ります",
    ];
    pub(crate) fn offline() = [
        "Can’t reach the viiiv Cloud. Check your connection, then try again",
        "viiiv Cloud に接続できません。通信環境を確認して、もう一度お試しください",
    ];
    pub(crate) fn is_busy() = [
        "The viiiv Cloud is busy. Try again in a minute",
        "viiiv Cloud が混み合っています。1 分ほど待ってからもう一度お試しください",
    ];
    pub(crate) fn failed(code: &str) = [
        format!("The viiiv Cloud could not extract prosody ({code}). Try again later"),
        format!("viiiv Cloud で韻律を抽出できませんでした（{code}）。時間をおいてもう一度お試しください"),
    ];
}
