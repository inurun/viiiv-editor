use viiiv_plugin::Text;

use crate::MAX_MESSAGE_CHARS;

viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn check_typos() = ["Check typos", "誤字をチェック"];
    pub(crate) fn check_readings() = ["Check readings", "読みをチェック"];
    pub(crate) fn check_typos_line() = ["Check typos in this line", "この行の誤字をチェック"];
    pub(crate) fn check_reading_line() = [
        "Check the reading of this line",
        "この行の読みをチェック",
    ];
    pub(crate) fn typos() = ["Typos", "誤字"];
    pub(crate) fn readings() = ["Readings", "読み"];
    pub(crate) fn checking_typos() = ["Checking typos", "誤字のチェック"];
    pub(crate) fn checking_readings() = ["Checking readings", "読みのチェック"];

    pub(crate) fn too_long() = ["longer than 500 characters", "500 文字を超えています"];
    pub(crate) fn reading_too_long() = [
        "reading longer than 1,500 characters",
        "読みが 1,500 文字を超えています",
    ];
    pub(crate) fn no_reading() = [
        "no reading from VOICEVOX yet",
        "VOICEVOX の読みがまだありません",
    ];
    pub(crate) fn not_answered() = [
        "not answered by the viiiv Cloud",
        "viiiv Cloud から結果が返りませんでした",
    ];

    pub(crate) fn choose_line() = ["Choose a line first", "先に行を選んでください"];
    pub(crate) fn empty_line() = ["This line is empty", "この行は空です"];
    pub(crate) fn get_reading() = [
        "This line has no reading yet. Get it from VOICEVOX first",
        "この行にはまだ読みがありません。先に VOICEVOX から取得してください",
    ];
    pub(crate) fn cannot_check(reason: &Text) = [
        format!("This line can’t be checked: {}", reason.get("en")),
        format!("この行はチェックできません：{}", reason.get("ja")),
    ];
    pub(crate) fn unknown_check() = ["This check is not known", "不明なチェックです"];

    pub(crate) fn may_have_typo() = [
        "This line may have a typo",
        "この行に誤字があるかもしれません",
    ];
    pub(crate) fn may_be_misread() = [
        "This line may be misread",
        "この行は読み間違えられるかもしれません",
    ];
    pub(crate) fn read_as(reading: &str) = [
        format!("Read as {reading}"),
        format!("「{reading}」と読みます"),
    ];
    pub(crate) fn possible_typo() = ["Possible typo", "誤字の可能性"];
    pub(crate) fn may_be(original: &str, suggestion: &str) = [
        format!("“{original}” may be “{suggestion}”"),
        format!("「{original}」は「{suggestion}」かもしれません"),
    ];
    pub(crate) fn with_reason(what: &Text, reason: &str) = [
        cut(&format!("{}: {reason}", what.get("en"))),
        cut(&format!("{}：{reason}", what.get("ja"))),
    ];

    pub(crate) fn sign_in() = [
        "Sign in to viiiv to use this check",
        "このチェックを使うには viiiv にログインしてください",
    ];
    pub(crate) fn needs_pro() = [
        "This check needs the Pro plan",
        "このチェックには Pro プランが必要です",
    ];
    pub(crate) fn limit_reached() = [
        "This account has reached its limit. Try again later",
        "このアカウントの利用上限に達しました。時間をおいてもう一度お試しください",
    ];
    pub(crate) fn offline() = [
        "Can’t reach the viiiv Cloud. Check your connection, then try again",
        "viiiv Cloud に接続できません。通信環境を確認して、もう一度お試しください",
    ];
    pub(crate) fn unavailable() = [
        "The viiiv Cloud can’t check texts right now. Try again later",
        "viiiv Cloud は今チェックを利用できません。時間をおいてもう一度お試しください",
    ];
    pub(crate) fn failed(code: &str) = [
        format!("The viiiv Cloud could not check this ({code}). Try again later"),
        format!("viiiv Cloud でチェックできませんでした（{code}）。時間をおいてもう一度お試しください"),
    ];
}

fn cut(message: &str) -> String {
    message.chars().take(MAX_MESSAGE_CHARS).collect()
}
