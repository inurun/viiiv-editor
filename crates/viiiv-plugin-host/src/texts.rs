use std::io::{self, ErrorKind};

use crate::error::{Error, Failure};
use crate::text::Text;

crate::texts! {
    ["en", "ja"];

    fn not_found(error: &str) = [error, "ファイルまたはフォルダーが見つかりません"];
    fn no_permission(error: &str) = [error, "ファイルまたはフォルダーへのアクセスが許可されていません"];
    fn disk_full(error: &str) = [error, "ディスクの空き容量がありません"];
    fn read_only(error: &str) = [error, "書き込みできない場所です"];
    fn file_too_large(error: &str) = [error, "ファイルが 4 GiB を超えてしまいます"];
    fn io_failed(error: &str) = [error, format!("ファイルを読み書きできませんでした（{error}）")];

    fn corrupt(error: &str, path: &str, reason: &str) = [
        error,
        format!("ファイルが壊れています：{path}（{reason}）"),
    ];
    fn in_use(error: &str, path: &str) = [
        error,
        format!("ほかのプロセスが使っています：{path}"),
    ];
    fn invalid_time(error: &str) = [error, "終了を開始より前にはできません"];
    fn not_a_line(error: &str) = [error, "区切りには時刻がありません"];
    fn missing_row(error: &str) = [error, "この行はもうありません"];
    fn nothing_to_commit(error: &str) = [error, "変更がありません"];
    fn invalid_namespace(error: &str, name: &str) = [
        error,
        format!("名前空間が正しくありません：{name:?}"),
    ];

    fn invalid_component(reason: &str) = [
        format!("invalid component: {reason}"),
        format!("プラグインのファイルとして読み込めません（{reason}）"),
    ];
    fn invalid_manifest(reason: &str) = [
        format!("invalid manifest: {reason}"),
        format!("プラグインのマニフェストが正しくありません（{reason}）"),
    ];
    fn taken(name: &str) = [
        format!("already used by another plugin: {name}"),
        format!("ほかのプラグインが使っています：{name}"),
    ];
    fn invalid_origin(origin: &str) = [
        format!("not of the form http://<host>:<port>: {origin:?}"),
        format!("http://<ホスト>:<ポート> の形で入力してください：{origin:?}"),
    ];
    fn invalid_catalog(reason: &str) = [
        format!("invalid catalog: {reason}"),
        format!("ストアのプラグイン一覧が正しくありません（{reason}）"),
    ];
    fn unsigned() = [
        "the list of plugins has no valid signature of viiiv",
        "プラグイン一覧に viiiv の正しい署名がありません",
    ];
    fn download_failed(reason: &Text) = [
        format!("download failed: {reason}"),
        format!("ダウンロードできませんでした（{}）", reason.get("ja")),
    ];
    fn changed() = [
        "the file does not match its SHA-256",
        "ファイルの SHA-256 が一致しません",
    ];
    fn invalid_ui(reason: &str) = [
        format!("invalid UI tree: {reason}"),
        format!("プラグインの画面を表示できません（{reason}）"),
    ];
    fn invalid_request(reason: &str) = [
        format!("invalid request: {reason}"),
        format!("プラグインの要求が正しくありません（{reason}）"),
    ];
    fn no_view() = [
        "plugin shows nothing here",
        "このプラグインがここに表示するものはありません",
    ];
    fn unapproved(name: &str) = [
        format!("capability not approved: {name}"),
        format!("許可されていません：{name}"),
    ];
    fn plugin_timeout() = [
        "plugin exceeded the time limit",
        "プラグインの処理が制限時間を超えました",
    ];
    fn plugin_out_of_memory() = [
        "plugin exceeded the memory limit",
        "プラグインのメモリ使用量が上限を超えました",
    ];
    fn plugin_invalid_result() = [
        "plugin returned too much or malformed data",
        "プラグインが返したデータが大きすぎるか、正しくありません",
    ];
    fn plugin_crashed() = ["plugin crashed", "プラグインが異常終了しました"];
    fn input_too_large() = [
        "rows are too large for a plugin",
        "プラグインに一度に渡せる行の大きさを超えました",
    ];
    fn busy() = [
        "plugin has too many calls waiting",
        "このプラグインは処理待ちが多すぎます",
    ];

    pub(crate) fn on_this_pc() = ["refused: on this PC", "この PC のアドレスは使えません"];
    pub(crate) fn not_https() = ["refused: not https", "https の URL ではありません"];
    pub(crate) fn unsafe_address() = [
        "refused: contains a user name, a password or a fragment",
        "ユーザー名、パスワード、フラグメントを含む URL は使えません",
    ];
    pub(crate) fn download_too_large() = ["refused: too large", "ファイルが大きすぎます"];
    pub(crate) fn too_many_redirects() = ["refused: too many redirects", "リダイレクトが多すぎます"];
    pub(crate) fn not_published() = ["not published", "まだ公開されていません"];

    pub(crate) fn no_location() = ["refused: no location", "リダイレクト先が正しくありません"];
    pub(crate) fn not_a_url() = ["refused: not a URL", "URL の形になっていません"];
    pub(crate) fn no_endpoint(name: &str) = [
        format!("endpoint {name:?} is not declared"),
        format!("接続先 {name:?} はこのプラグインにありません"),
    ];
    pub(crate) fn invalid_login() = [
        "enter a user name without a colon and a password",
        "コロンを含まないユーザー名と、パスワードを入力してください",
    ];
    pub(crate) fn no_login(name: &str) = [
        format!("endpoint {name:?} takes no login"),
        format!("接続先 {name:?} にログイン情報は要りません"),
    ];
    pub(crate) fn login_missing() = [
        "the server needs a user name and a password. Set them in Plugins",
        "サーバーにユーザー名とパスワードが必要です。プラグインの画面で設定してください",
    ];
    pub(crate) fn login_refused() = [
        "the server refused the user name or the password. Check them in Plugins",
        "ユーザー名かパスワードが違います。プラグインの画面で確認してください",
    ];
    pub(crate) fn not_enabled(id: &str) = [
        format!("{id} is not enabled"),
        format!("{id} は無効になっています"),
    ];

    pub(crate) fn needs_the_host() = ["this needs the Host", "この処理にはホストが必要です"];
    pub(crate) fn empty_response() = ["the response is empty", "サーバーの応答が空です"];
    pub(crate) fn timed_out() = ["timed out", "制限時間内に終わりませんでした"];
    pub(crate) fn no_output() = ["no output", "出力がありません"];
    pub(crate) fn too_much_output() = ["returned too much output", "出力が大きすぎます"];
    pub(crate) fn not_utf8(error: &str) = [error, "UTF-8 として読み取れないデータです"];
    pub(crate) fn no_program(name: &str) = [
        format!("“{name}” is not on this PC. Install it, or choose where it is in Plugins"),
        format!("この PC に「{name}」が見つかりません。インストールするか、プラグインの画面で場所を設定してください"),
    ];
    pub(crate) fn unknown_program(name: &str) = [
        format!("program {name:?} is not declared"),
        format!("プログラム {name:?} はこのプラグインにありません"),
    ];
    pub(crate) fn not_a_program_path() = [
        "enter the full path of a program on this PC",
        "この PC にあるプログラムの絶対パスを入力してください",
    ];
    pub(crate) fn program_refused() = [
        "refused: this program could run any other",
        "ほかのプログラムを何でも実行できてしまうため、このプログラムは使えません",
    ];
    pub(crate) fn not_wanted() = ["this is not needed anymore", "この処理は不要になりました"];
    pub(crate) fn no_file_made() = ["the program made no file", "プログラムがファイルを作りませんでした"];
    pub(crate) fn command_failed(status: &str) = [
        status,
        format!("コマンドが失敗しました（{status}）"),
    ];
    fn changed_outside() = [
        "another program keeps changing the files of this Script. Try again",
        "ほかのプログラムが台本のファイルを変更し続けています。もう一度お試しください",
    ];
    fn not_connected(error: &str) = [error, "サーバーに接続できません"];
    fn not_answered_in_time(error: &str) = [error, "サーバーが制限時間内に応答しませんでした"];
    fn not_answered(error: &str) = [
        error,
        format!("サーバーとの通信に失敗しました（{error}）"),
    ];
}

impl From<&io::Error> for Text {
    fn from(error: &io::Error) -> Self {
        let reason = error.to_string();
        match error.kind() {
            ErrorKind::NotFound => not_found(&reason),
            ErrorKind::PermissionDenied => no_permission(&reason),
            ErrorKind::StorageFull => disk_full(&reason),
            ErrorKind::ReadOnlyFilesystem => read_only(&reason),
            ErrorKind::FileTooLarge => file_too_large(&reason),
            _ => io_failed(&reason),
        }
    }
}

impl From<&ureq::Error> for Text {
    fn from(error: &ureq::Error) -> Self {
        use ureq::Error;
        let reason = error.to_string();
        match error {
            Error::HostNotFound | Error::ConnectionFailed => not_connected(&reason),
            Error::Io(error) if error.kind() == ErrorKind::ConnectionRefused => {
                not_connected(&reason)
            }
            Error::Timeout(_) => not_answered_in_time(&reason),
            _ => not_answered(&reason),
        }
    }
}

impl From<&viiiv_core::Error> for Text {
    fn from(error: &viiiv_core::Error) -> Self {
        use viiiv_core::Error;
        let english = error.to_string();
        match error {
            Error::Io(error) => error.into(),
            Error::Corrupt { path, reason } => {
                corrupt(&english, &path.display().to_string(), reason)
            }
            Error::Changed(_) => changed_outside(),
            Error::InUse(path) => in_use(&english, &path.display().to_string()),
            Error::InvalidNamespace(name) => invalid_namespace(&english, name),
            Error::InvalidTime { .. } => invalid_time(&english),
            Error::NotALine(_) => not_a_line(&english),
            Error::MissingRow(_) => missing_row(&english),
            Error::NothingToCommit => nothing_to_commit(&english),
        }
    }
}

impl From<&Error> for Text {
    fn from(error: &Error) -> Self {
        match error {
            Error::Io(error) => error.into(),
            Error::Core(error) => error.into(),
            Error::InvalidComponent(reason) => invalid_component(reason),
            Error::InvalidManifest(reason) => invalid_manifest(reason),
            Error::Taken(name) => taken(name),
            Error::InvalidOrigin(origin) => invalid_origin(origin),
            Error::InvalidCatalog(reason) => invalid_catalog(reason),
            Error::Unsigned => unsigned(),
            Error::Download(reason) => download_failed(reason),
            Error::Changed => changed(),
            Error::InvalidUi { flaw, node } => invalid_ui(&format!("{flaw:?} at {node:?}")),
            Error::InvalidRequest(reason) => invalid_request(reason),
            Error::NoView => no_view(),
            Error::Unapproved(name) => unapproved(name),
            Error::Denied(reason) | Error::Refused(reason) => reason.clone(),
            Error::Failed(Failure::Timeout) => plugin_timeout(),
            Error::Failed(Failure::OutOfMemory) => plugin_out_of_memory(),
            Error::Failed(Failure::InvalidResult) => plugin_invalid_result(),
            Error::Failed(Failure::Trap) => plugin_crashed(),
            Error::InputTooLarge => input_too_large(),
            Error::Busy => busy(),
        }
    }
}

macro_rules! owned {
    ($($error:ty),+) => {
        $(impl From<$error> for Text {
            fn from(error: $error) -> Self {
                (&error).into()
            }
        })+
    };
}

owned!(io::Error, ureq::Error, viiiv_core::Error, Error);
