use crate::notation::LineError;

viiiv_plugin_host::texts! {
    ["en", "ja"];

    pub(crate) fn too_many_scripts() = [
        "too many Scripts are in use. Close one on some device first",
        "開いている台本が多すぎます。先にどれかの端末で台本を 1 つ閉じてください",
    ];
    pub(crate) fn not_allowed() = [
        "this is not allowed anymore",
        "この操作はもう許可されていません",
    ];

    pub(crate) fn signed_in_page() = [
        "Go back to viiiv. You can close this tab.",
        "viiiv に戻ってください。このタブは閉じてかまいません。",
    ];
    pub(crate) fn unusable_page() = [
        "This page can’t be used. Sign in again from viiiv.",
        "このページは使えません。viiiv からもう一度ログインしてください。",
    ];

    pub(crate) fn default_project() = ["Default Project", "最初のプロジェクト"];
    pub(crate) fn not_a_project_id() = [
        "not the ID of a Project",
        "プロジェクトの ID ではありません",
    ];
    pub(crate) fn script_name(max: usize) = [
        format!("a Script needs a name that can be a folder, of up to {max} characters"),
        format!("台本の名前は、フォルダー名に使える {max} 文字以内にしてください"),
    ];
    pub(crate) fn project_name(max: usize) = [
        format!("a Project needs a name of up to {max} characters"),
        format!("プロジェクトの名前は 1〜{max} 文字にしてください"),
    ];
    pub(crate) fn name_taken() = [
        "there is a Script of this name already",
        "同じ名前の台本がすでにあります",
    ];
    /// The app knows it by the English text, and asks whether to make one there.
    pub(crate) fn not_a_project() = [
        "this folder is not a Project yet",
        "このフォルダーはまだプロジェクトではありません",
    ];
    pub fn no_project() = [
        "this Project does not exist",
        "このプロジェクトはありません",
    ];
    pub(crate) fn no_row() = ["this row does not exist", "この行はありません"];
    pub(crate) fn no_speaker(name: &str) = [
        format!("no speaker is called {name}"),
        format!("「{name}」という話者はいません"),
    ];
    pub(crate) fn several(name: &str) = [
        format!("{name} names more than one. Use the ID"),
        format!("「{name}」は複数あります。ID で指定してください"),
    ];
    pub(crate) fn no_plugin() = [
        "no plugin does this here. It may be disabled",
        "これを行うプラグインがありません。無効になっている可能性があります",
    ];
    pub(crate) fn which_action(names: &str) = [
        format!("choose a plugin and an action: {names}"),
        format!("プラグインとアクションを選んでください：{names}"),
    ];
    pub(crate) fn not_a_value() = [
        "a slot does not take a value of this kind",
        "この形の値はスロットに設定できません",
    ];
    pub(crate) fn check_stopped() = ["the check was stopped", "チェックが止められました"];
    pub(crate) fn nothing_exported() = [
        "the export was stopped",
        "書き出しが止められました",
    ];
    /// Another program that uses the data of the app, such as a command that still runs.
    pub(crate) fn host_in_use() = [
        "another process is using the data of viiiv",
        "ほかのプロセスが viiiv のデータを使っています",
    ];
    pub(crate) fn app_gone() = [
        "the app stopped before it answered. The command may have been done",
        "応答の前にアプリが終了しました。コマンドは実行済みの可能性があります",
    ];
    pub(crate) fn not_understood() = [
        "the app does not know this command. Use the same version of both",
        "アプリがこのコマンドに対応していません。両方のバージョンをそろえてください",
    ];
    /// Also the answer to a device that may not know that the script exists.
    pub fn no_script() = ["this Script does not exist", "この台本はありません"];
    pub(crate) fn another_project() = [
        "this folder is another Project already",
        "このフォルダーはすでに別のプロジェクトになっています",
    ];
    pub(crate) fn not_registered_to_move() = [
        "only a registered folder can be somewhere else",
        "場所を変えられるのは、追加したフォルダーだけです",
    ];
    pub(crate) fn not_registered_to_remove() = [
        "only a registered folder can be taken off the list",
        "一覧から外せるのは、追加したフォルダーだけです",
    ];
    pub(crate) fn not_a_full_path() = [
        "a Project needs the full path of its folder",
        "プロジェクトのフォルダーは絶対パスで指定してください",
    ];
    pub(crate) fn not_a_folder() = ["this is not a folder", "フォルダーではありません"];
    pub(crate) fn a_script_folder() = [
        "this is a Script. Choose the Project above `scripts`",
        "これは台本のフォルダーです。`scripts` の上にあるプロジェクトのフォルダーを選んでください",
    ];
    pub(crate) fn own_folder() = [
        "this folder belongs to viiiv itself",
        "viiiv 自身が使っているフォルダーは選べません",
    ];
    pub(crate) fn too_many_projects() = [
        "there are too many Projects",
        "プロジェクトが多すぎます",
    ];
    pub(crate) fn too_many_scripts_in_project() = [
        "there are too many Scripts in this Project",
        "このプロジェクトには台本が多すぎます",
    ];

    pub(crate) fn no_asset() = ["this file does not exist", "このファイルはありません"];
    pub(crate) fn asset_too_large() = [
        "this file is too large to show here",
        "ファイルが大きすぎるため、ここには表示できません",
    ];

    pub(crate) fn not_a_command(command: &str) = [
        format!("not a command: {command:?}"),
        format!("コマンドではありません：{command:?}"),
    ];
    pub(crate) fn too_many_keys() = [
        "too many commands have keys of their own",
        "キー割り当てを変えたコマンドが多すぎます",
    ];

    pub(crate) fn no_update() = [
        "this update is not available",
        "この更新はインストールできません",
    ];
    pub(crate) fn updates_not_configured() = [
        "updates are not configured",
        "このビルドでは更新を利用できません",
    ];

    pub(crate) fn not_offered() = [
        "the store does not offer this anymore",
        "このプラグインはもうストアにありません",
    ];
    pub(crate) fn no_catalog() = [
        "no catalog",
        "ストアのプラグイン一覧をまだ読み込んでいません",
    ];
    pub(crate) fn already_installed() = [
        "this version or a newer one is installed",
        "同じか、より新しいバージョンがすでに入っています",
    ];
    pub(crate) fn built_in() = [
        "a built-in plugin can only be disabled",
        "標準のプラグインは無効にできますが、削除はできません",
    ];
    pub(crate) fn not_enabled(id: &str) = [
        format!("{id} is not enabled"),
        format!("{id} は無効になっています"),
    ];
    pub(crate) fn not_installed(id: &str) = [
        format!("{id} is not installed"),
        format!("{id} はインストールされていません"),
    ];
    pub(crate) fn another_plugin() = ["another plugin", "別のプラグインです"];
    pub(crate) fn not_a_plugin_file() = [
        "not an https URL or the full path of a .wasm file",
        "https の URL か、.wasm ファイルの絶対パスを指定してください",
    ];
    pub(crate) fn device_gone() = [
        "the device that asked is gone",
        "操作した端末との接続が切れました",
    ];

    pub(crate) fn plain_speaker() = ["Plain Speaker", "話者の割り当て"];
    pub(crate) fn plain_speaker_does() = [
        "Name who speaks each line",
        "それぞれの行を誰が話すかを決めます",
    ];
    pub(crate) fn timeline() = ["Timeline", "タイムライン"];
    pub(crate) fn timeline_does() = [
        "Set when each line starts and ends",
        "それぞれの行の開始と終了の時刻を決めます",
    ];
    pub(crate) fn templates() = ["Templates", "テンプレート"];
    pub(crate) fn templates_does() = [
        "Reuse script settings in other scripts",
        "台本の設定をほかの台本でも使えるようにします",
    ];
    pub(crate) fn audio_export() = ["Audio Export", "音声の書き出し"];
    pub(crate) fn audio_export_does() = [
        "Join the audio of all lines into one WAV",
        "すべての行の音声を 1 つの WAV にまとめます",
    ];
    pub(crate) fn subtitles() = ["Subtitles", "字幕"];
    pub(crate) fn subtitles_does() = [
        "Export and import SRT / VTT",
        "SRT / VTT を書き出し、読み込みます",
    ];
    pub(crate) fn voicevox_does() = [
        "Readings, intonation and voices from VOICEVOX Engine",
        "VOICEVOX Engine で読みと抑揚を付け、音声を作ります",
    ];
    pub(crate) fn coeiroink_does() = [
        "Voices, accents and styles from COEIROINK on this PC",
        "この PC の COEIROINK で、アクセントとスタイルを決めて音声を作ります",
    ];
    pub(crate) fn voisona_does() = [
        "Voices, accents and emotions from VoiSona Talk on this PC",
        "この PC の VoiSona Talk で、アクセントと感情を決めて音声を作ります",
    ];
    pub(crate) fn voicepeak_does() = [
        "Voices and emotions from VOICEPEAK on this PC",
        "この PC の VOICEPEAK で、感情を決めて音声を作ります",
    ];
    pub(crate) fn aivoice2_does() = [
        "Voices and styles from A.I.VOICE2 on this PC (Mac only)",
        "この PC の A.I.VOICE2 で、スタイルを決めて音声を作ります（Mac のみ）",
    ];
    pub(crate) fn cloud_check() = ["Typo & Reading Check", "誤字と読みのチェック"];
    pub(crate) fn cloud_check_does() = [
        "Find typos and misreadings with the viiiv Cloud",
        "viiiv Cloud で誤字と読み間違いを見つけます",
    ];
    pub(crate) fn cloud_prosody() = ["Cloud Prosody", "クラウド韻律"];
    pub(crate) fn cloud_prosody_does() = [
        "Expressive intonation and timing from the viiiv Cloud, for voices from VOICEVOX",
        "viiiv Cloud で VOICEVOX の声に表情豊かな抑揚と間を付けます",
    ];

    pub(crate) fn too_many_notes() = [
        "there are too many issues and suggestions. Accept or dismiss some of them first",
        "指摘と提案が多すぎます。先にいくつか採用するか却下してください",
    ];
    /// Shown to the person whose edit is refused. The app knows it by the English text.
    pub fn conflict() = [
        "another device changed this first",
        "先に別の端末で変更されました",
    ];
    pub(crate) fn corrupt(file: &str, reason: &str) = [
        format!("{file}: {reason}"),
        format!("ファイルが壊れています：{file}（{reason}）"),
    ];
    pub(crate) fn script_in_use() = [
        "this Script is in use by another process",
        "この台本はほかのプロセスが使っています",
    ];
    pub(crate) fn conflict_outside(file: &str, copy: &str) = [
        format!(
            "another program changed {file} in the same places as you. Your changes were kept, and the other file is in {copy}"
        ),
        format!(
            "ほかのプログラムも {file} の同じ箇所を変更していました。viiiv での変更を残し、相手のファイルは {copy} に保存しました"
        ),
    ];
    pub(crate) fn outdated_outside(file: &str, copy: &str) = [
        format!(
            "another program wrote an old {file}, so it was not taken in. That file is in {copy}"
        ),
        format!(
            "ほかのプログラムが書いた {file} は古い内容だったため、取り込みませんでした。そのファイルは {copy} に保存しました"
        ),
    ];
    pub(crate) fn damaged_outside(file: &str, reason: &str, copy: &str) = [
        format!(
            "another program damaged {file} ({reason}). It was restored, and the damaged file is in {copy}"
        ),
        format!(
            "ほかのプログラムが書いた {file} は壊れていたため、元に戻しました（{reason}）。壊れたファイルは {copy} に保存しました"
        ),
    ];
    pub(crate) fn unreadable(file: &str, reason: &str) = [
        format!(
            "{file} is damaged ({reason}). What it holds is not shown until the file is repaired"
        ),
        format!(
            "{file} が壊れています（{reason}）。ファイルが直るまで、その内容は表示されません"
        ),
    ];
    pub(crate) fn deleted_outside(file: &str) = [
        format!("another program deleted {file}. It was restored"),
        format!("ほかのプログラムが {file} を削除したため、元に戻しました"),
    ];
    pub(crate) fn too_much_to_add() = [
        "this is too much to add at once",
        "一度に追加できる量を超えています",
    ];
    pub(crate) fn nothing_to_search() = [
        "nothing to search for",
        "検索する文字を入力してください",
    ];
    pub(crate) fn nothing_to_insert() = ["nothing to insert", "追加する内容がありません"];
    pub(crate) fn too_many_to_duplicate(max: usize) = [
        format!("no more than {max} rows can be duplicated at once"),
        format!("一度に複製できるのは {max} 行までです"),
    ];
    pub(crate) fn too_many_to_move(max: usize) = [
        format!("no more than {max} rows can be moved at once"),
        format!("一度に移動できるのは {max} 行までです"),
    ];
    pub(crate) fn already_there() = [
        "these rows are there already",
        "選んだ行はすでにその位置にあります",
    ];
    pub(crate) fn nothing_to_merge() = ["nothing to merge", "結合する行がありません"];
    pub(crate) fn not_mergeable() = [
        "only two or more lines can be merged",
        "結合できるのは 2 行以上の台詞だけです",
    ];

    pub(crate) fn script_closed() = ["the script was closed", "台本が閉じられました"];
    pub(crate) fn no_open_script() = ["no script is open", "開いている台本がありません"];
    pub(crate) fn too_many_to_change(max: usize) = [
        format!("no more than {max} rows can change at once"),
        format!("一度に変更できるのは {max} 行までです"),
    ];
    pub(crate) fn row_twice() = ["a row is there twice", "同じ行が重複しています"];
    pub(crate) fn too_much_to_set() = [
        "this is too much to set for so many rows at once",
        "一度に多くの行へ設定するには大きすぎます",
    ];
    pub(crate) fn too_much_to_change() = [
        "this changes too much at once",
        "一度に変更できる量を超えています",
    ];
    pub(crate) fn row_kept_changing() = [
        "the row kept changing",
        "処理中に行が変更され続けたため、中止しました",
    ];
    pub(crate) fn script_kept_changing() = [
        "the script kept changing",
        "処理中に台本が変更され続けたため、中止しました",
    ];
    pub(crate) fn too_many_jobs() = [
        "too many jobs in a row",
        "プラグインの処理が続きすぎたため、止めました",
    ];
    pub(crate) fn plugin_reloaded() = [
        "the plugin was loaded again",
        "プラグインが読み込み直されました。もう一度お試しください",
    ];
    pub fn no_artifact(path: &str) = [
        format!("{path} does not exist"),
        format!("{path} がありません"),
    ];
    pub(crate) fn no_line() = ["the line is gone", "この行はもうありません"];

    pub(crate) fn wrong_lines(errors: &[LineError]) = [
        list(errors, "en", |line| format!("line {line}: ")),
        list(errors, "ja", |line| format!("{line} 行目：")),
    ];
    pub(crate) fn not_a_speaker_here(name: &str) = [
        format!("no speaker is called {name}. A line without a speaker starts with a colon and a space if it has a colon"),
        format!("「{name}」という話者はいません。話者のいない行にコロンを含めるときは、行の先頭にコロンと空白を付けてください"),
    ];
    pub(crate) fn several_speakers(name: &str) = [
        format!("several speakers are called {name}. Write @ and the ID of one instead"),
        format!("「{name}」という話者は複数います。名前の代わりに @ と ID を書いてください"),
    ];
    pub(crate) fn wrong_id() = [
        "an ID in quotes has to be a JSON string with a colon after it",
        "引用符で囲んだ ID は JSON の文字列で書き、後ろにコロンを付けてください",
    ];
    pub(crate) fn heading_needs_space() = [
        "a section needs a space after #. A line that starts with # is written with a colon and a space in front",
        "区切りは # の後に空白を入れてください。# で始まる台詞は、先頭にコロンと空白を付けてください",
    ];
    pub(crate) fn nothing_to_continue() = [
        "| continues the row right above, and there is none",
        "| は直前の行の続きに使いますが、続ける行がありません",
    ];
    pub(crate) fn text_too_large(max: usize) = [
        format!("the text is larger than {max} MiB"),
        format!("テキストが {max} MiB を超えています"),
    ];
    pub(crate) fn too_many_rows(max: usize) = [
        format!("a text can have no more than {max} rows"),
        format!("テキストに書けるのは {max} 行までです"),
    ];
    pub(crate) fn script_too_large() = [
        "this Script is too large to edit as one text",
        "この台本は大きすぎるため、1 つのテキストとして編集できません",
    ];
}

/// What a person reads at once. The rest shows up once these are gone.
const MAX_LISTED: usize = 10;

fn list(errors: &[LineError], locale: &str, at: impl Fn(usize) -> String) -> String {
    let errors = errors.iter().take(MAX_LISTED);
    let errors = errors.map(|error| at(error.line) + error.reason.get(locale));
    errors.collect::<Vec<_>>().join("\n")
}
