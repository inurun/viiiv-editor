viiiv_plugin_host::texts! {
    ["en", "ja"];

    pub(crate) fn nothing_to_replay() = [
        "nothing to undo or redo",
        "取り消すことも、やり直すこともありません",
    ];
    pub(crate) fn nothing_found() = ["nothing found", "見つかりません"];
    pub(crate) fn not_allowed() = [
        "this device is not allowed to do that",
        "この端末にはこの操作が許可されていません",
    ];
    pub(crate) fn not_shared() = [
        "this Script is not shared with this device anymore",
        "この台本はもうこの端末と共有されていません",
    ];
    pub(crate) fn unknown_outcome() = [
        "the Host restarted before it could tell the outcome",
        "結果が届く前にホストが再起動しました",
    ];
    pub(crate) fn answer_too_large() = [
        "that is too much for a device at once",
        "一度に端末へ送れる量を超えています",
    ];
    pub(crate) fn nothing_shared() = [
        "choose what to share first",
        "先に共有するものを選んでください",
    ];

    pub(crate) fn invalid_relay(relay: &str) = [
        format!("not of the form wss://<host>: {relay:?}"),
        format!("wss://<ホスト> の形で入力してください：{relay:?}"),
    ];
    pub(crate) fn no_answer() = [
        "the relay does not answer",
        "リレーが応答しません",
    ];
    pub(crate) fn replaced() = [
        "another viiiv on this PC took over the relay. Set the relay again to take it back",
        "この PC で動く別の viiiv がリレーを使い始めました。こちらで使うにはリレーを設定し直してください",
    ];
    pub(crate) fn too_many() = [
        "the relay has no room left for this account",
        "このアカウントで使えるリレーの接続数を超えています",
    ];
    pub(crate) fn too_often() = [
        "the relay was asked too often from this network",
        "このネットワークからリレーへの接続が多すぎます。しばらく待ってください",
    ];
    pub(crate) fn refused() = [
        "the relay did not accept the account",
        "リレーがこのアカウントを受け付けませんでした",
    ];
    pub(crate) fn heard_nothing() = [
        "the relay heard nothing for too long",
        "通信が途絶えたため、リレーが接続を切りました",
    ];
    pub(crate) fn frame_too_large() = [
        "the relay refused a frame that is too large",
        "データが大きすぎるため、リレーに拒否されました",
    ];
    pub(crate) fn closed_with(code: u16) = [
        format!("the relay closed the connection ({code})"),
        format!("リレーが接続を切りました（{code}）"),
    ];
    pub(crate) fn closed() = [
        "the relay closed the connection",
        "リレーが接続を切りました",
    ];
    pub(crate) fn answered(status: &str) = [
        format!("the relay answered {status}"),
        format!("リレーがエラーを返しました（{status}）"),
    ];
    pub(crate) fn no_account(code: &str) = [
        format!("the account cannot be used now ({code})"),
        format!("アカウントを今は使えません（{code}）"),
    ];
    pub(crate) fn failed(error: &str) = [
        error,
        format!("リレーとの通信に失敗しました（{error}）"),
    ];
}
