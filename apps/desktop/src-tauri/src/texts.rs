viiiv_plugin_host::texts! {
    ["en", "ja"];

    pub(crate) fn unknown_host() = [
        "this PC does not know that Host",
        "この PC はそのホストを知りません",
    ];
    pub(crate) fn not_a_host_id() = ["not the ID of a Host", "ホストの ID ではありません"];
    pub(crate) fn no_joined_host() = [
        "this window does not show the Host of another PC",
        "このウィンドウは別の PC のホストを表示していません",
    ];
    pub(crate) fn no_own_project() = [
        "this window does not show a Project of this PC",
        "このウィンドウはこの PC のプロジェクトを表示していません",
    ];
    pub(crate) fn not_for_window() = [
        "this window may not do that",
        "このウィンドウからはこの操作ができません",
    ];
    pub(crate) fn no_project_folder() = [
        "the folder of this Project is not there",
        "このプロジェクトのフォルダーがありません",
    ];
    pub(crate) fn no_export() = [
        "there is no exported file in this Project",
        "このプロジェクトに書き出したファイルはまだありません",
    ];
    pub(crate) fn no_project() = [
        "the Project does not exist",
        "このプロジェクトはありません",
    ];
    pub(crate) fn no_update() = ["no update was found", "更新が見つかりません"];
    pub(crate) fn update_failed(error: &str) = [
        error,
        format!("更新を確認またはインストールできませんでした（{error}）"),
    ];
    pub(crate) fn failed(error: &str) = [
        error,
        format!("操作を完了できませんでした（{error}）"),
    ];
}
