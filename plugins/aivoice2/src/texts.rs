use viiiv_aivoice2::Failure;
use viiiv_plugin::Text;

/// What a person can do about it.
pub(crate) fn failure(failure: Failure) -> Text {
    match failure {
        Failure::Usage => other_helper(),
        Failure::Unsupported => unsupported(),
        Failure::NotRunning => not_running(),
        Failure::NotTrusted => not_trusted(),
        Failure::Locked => locked(),
        Failure::OutOfSight => out_of_sight(),
        Failure::Unsaved => unsaved(),
        Failure::Busy => busy(),
        Failure::NoCharacter => no_such_character(),
        Failure::NamingRule => naming_rule(),
        Failure::UnknownScreen => unknown_screen(),
        Failure::NotTyped => not_typed(),
        Failure::NoStyle => style_gone(),
        Failure::NoSound => no_sound(),
        Failure::TimedOut => timed_out(),
        Failure::File => no_file(),
        Failure::OtherProject => other_project(),
        Failure::SeveralSounds => several_sounds(),
    }
}

viiiv_plugin::texts! {
    ["en", "ja"];

    pub(crate) fn volume(value: f64) = [format!("Volume: {value:.2}"), format!("音量：{value:.2}")];
    pub(crate) fn speed(value: f64) = [format!("Speed: {value:.2}"), format!("話速：{value:.2}")];
    pub(crate) fn pitch(value: f64) = [format!("Pitch: {value:.2}"), format!("高さ：{value:.2}")];
    pub(crate) fn range(value: f64) = [
        format!("Intonation: {value:.2}"),
        format!("抑揚：{value:.2}"),
    ];
    pub(crate) fn style_level(name: &str, value: f64) = [
        format!("Style {name}: {value:.2}"),
        format!("スタイル {name}：{value:.2}"),
    ];
    pub(crate) fn styles_of(character: &str) = [
        format!("Styles of {character}"),
        format!("{character} のスタイル"),
    ];
    pub(crate) fn style_of_script() = ["The style of the script", "台本の設定のスタイル"];
    pub(crate) fn no_style() = ["No style", "スタイルなし"];
    pub(crate) fn follow_script() = ["Use the script settings", "台本の設定に戻す"];
    pub(crate) fn reset_script() = ["Go back to the settings in A.I.VOICE2", "A.I.VOICE2 側の設定に戻す"];
    pub(crate) fn setup_note() = [
        "Before you start: in the application settings of A.I.VOICE2, set how files are named to the naming rule (ファイル命名規則で指定). Keep A.I.VOICE2 open on the current desktop, with your project saved. What you do not change here stays as set for the character in A.I.VOICE2. A.I.VOICE2 remembers the last folder it wrote to, so check the folder when you export there by hand",
        "はじめに：A.I.VOICE2 のアプリケーション設定で、「ファイル名の指定方法」を「ファイル命名規則で指定」にしてください。A.I.VOICE2 は、プロジェクトを保存した状態で、今のデスクトップに開いておきます。ここで変えていない項目は、A.I.VOICE2 のキャラクター設定に従います。A.I.VOICE2 には最後の保存先が残るので、手で書き出すときは保存先を確かめてください",
    ];

    pub(crate) fn make_voice() = ["Make voice", "音声を作る"];
    pub(crate) fn load_characters() = ["Load characters", "キャラクターの一覧を読み込む"];
    pub(crate) fn refresh_characters() = ["Refresh characters", "キャラクターの一覧を更新"];
    pub(crate) fn play() = ["Play", "再生"];
    pub(crate) fn unknown_character() = ["Unknown character", "不明なキャラクター"];

    pub(crate) fn choose_character() = ["Choose a character", "キャラクターを選んでください"];
    pub(crate) fn write_text() = ["Write a text", "台詞を入力してください"];
    pub(crate) fn select_line() = ["Select a line first", "先に行を選んでください"];
    pub(crate) fn bad_character() = ["This character is not valid", "このキャラクターは使えません"];
    pub(crate) fn characters_first() = [
        "Load the characters first",
        "先にキャラクターの一覧を読み込んでください",
    ];
    pub(crate) fn no_character(name: &str) = [
        format!("“{name}” is not among the first 10 characters of A.I.VOICE2. Move it up there and refresh the characters, or choose another"),
        format!("A.I.VOICE2 の上から 10 番目までに「{name}」がいません。A.I.VOICE2 で上に移して一覧を更新するか、別のキャラクターを選んでください"),
    ];
    pub(crate) fn no_such_style(character: &str, name: &str) = [
        format!("{character} does not have the style “{name}”. Go back to the settings of the script or of A.I.VOICE2"),
        format!("{character} にスタイル「{name}」がありません。台本か A.I.VOICE2 の設定に戻してください"),
    ];
    pub(crate) fn too_long(most: usize) = [
        format!("At most {most} characters can be spoken at once. Split the line"),
        format!("一度に読めるのは {most} 文字までです。行を分けてください"),
    ];
    pub(crate) fn failed(reason: &Text) = [
        format!("A.I.VOICE2 failed: {}", reason.get("en")),
        format!("A.I.VOICE2 の処理に失敗しました：{}", reason.get("ja")),
    ];

    fn other_helper() = [
        "The helper for A.I.VOICE2 is of another version. Choose the one that came with viiiv in Plugins",
        "A.I.VOICE2 用ヘルパーの版が合いません。プラグインの画面で、viiiv に付属のものを選んでください",
    ];
    fn unsupported() = [
        "A.I.VOICE2 can be used only on a Mac for now",
        "A.I.VOICE2 との連携は、今のところ Mac でだけ使えます",
    ];
    fn not_running() = [
        "A.I.VOICE2 is not running. Start it on this PC",
        "A.I.VOICE2 が起動していません。この PC で起動してください",
    ];
    fn not_trusted() = [
        "viiiv may not operate A.I.VOICE2. Allow it in System Settings > Privacy & Security > Accessibility, then try again",
        "viiiv に A.I.VOICE2 を操作する権限がありません。「システム設定 > プライバシーとセキュリティ > アクセシビリティ」で許可してから、もう一度お試しください",
    ];
    fn locked() = [
        "The screen of the PC is locked. Unlock it, since A.I.VOICE2 cannot be operated meanwhile",
        "PC の画面がロックされています。ロック中は A.I.VOICE2 を操作できないので、解除してください",
    ];
    fn out_of_sight() = [
        "The window of A.I.VOICE2 is on another desktop, hidden or minimized. Bring it to the desktop in use",
        "A.I.VOICE2 のウィンドウが別のデスクトップ（スペース）にあるか、隠れているか、しまわれています。今使っているデスクトップに出してください",
    ];
    fn unsaved() = [
        "The project in A.I.VOICE2 has unsaved changes. Save or discard them there, since a new project is needed",
        "A.I.VOICE2 のプロジェクトに保存していない変更があります。新しいプロジェクトを使うので、先に保存するか破棄してください",
    ];
    fn busy() = [
        "A.I.VOICE2 shows a dialog or its settings. Close it there",
        "A.I.VOICE2 で別の画面（ダイアログや設定）が開いています。閉じてからお試しください",
    ];
    fn no_such_character() = [
        "The character is not among the first 10 of A.I.VOICE2. Move it up there and refresh the characters",
        "このキャラクターが A.I.VOICE2 の上から 10 番目までにいません。A.I.VOICE2 で上に移して、一覧を更新してください",
    ];
    fn naming_rule() = [
        "In the application settings of A.I.VOICE2, set how files are named to the naming rule (ファイル命名規則で指定)",
        "A.I.VOICE2 のアプリケーション設定で、「ファイル名の指定方法」を「ファイル命名規則で指定」にしてください",
    ];
    fn unknown_screen() = [
        "The screen of A.I.VOICE2 is not as expected. Set its language to Japanese. It works with version 2.15.1",
        "A.I.VOICE2 の画面が想定と違います。表示言語を日本語にしてください。対応している版は 2.15.1 です",
    ];
    fn not_typed() = [
        "A.I.VOICE2 did not take the text. Try again without using A.I.VOICE2 meanwhile",
        "A.I.VOICE2 に文字を入力できませんでした。処理中は A.I.VOICE2 を操作せずに、もう一度お試しください",
    ];
    fn style_gone() = [
        "The character no longer has this style. Refresh the characters",
        "このスタイルがキャラクターにありません。一覧を更新してください",
    ];
    fn no_sound() = [
        "In the application settings of A.I.VOICE2, choose a WAVE format with 16 bits",
        "A.I.VOICE2 のアプリケーション設定で、音声フォーマットを 16bit の WAVE にしてください",
    ];
    fn timed_out() = [
        "A.I.VOICE2 took too long. Check that no message is open there, then try again",
        "A.I.VOICE2 の処理が時間内に終わりませんでした。メッセージが出ていないか確認して、もう一度お試しください",
    ];
    fn other_project() = [
        "Another project was opened in A.I.VOICE2 meanwhile, so this stopped. Try again without using A.I.VOICE2 meanwhile",
        "処理中に A.I.VOICE2 で別のプロジェクトが開かれたため、中止しました。処理中は A.I.VOICE2 を操作せずに、もう一度お試しください",
    ];
    fn several_sounds() = [
        "A.I.VOICE2 split the line into several files. In its application settings, turn off what splits a file on export",
        "A.I.VOICE2 が 1 行の音声を複数のファイルに分けました。A.I.VOICE2 のアプリケーション設定で、書き出しの分割をオフにしてください",
    ];
    fn no_file() = ["The sound cannot be written on this PC", "この PC に音声を書き込めませんでした"];
}
