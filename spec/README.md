# spec

保存と同期の状態遷移仕様の正本（[Quint](https://quint.sh/)）。

| ファイル | 内容 |
| --- | --- |
| `storage.qnt` | 保存、書き戻し、Pack の掃除、Undo・Redo、異常終了からの復旧 |
| `sync.qnt` | 楽観的 UI、版番号、切断と再接続、自動処理の書き込み |

```sh
npm ci
npm run check
```

| コマンド | 内容 |
| --- | --- |
| `npm run typecheck` | 型検査 |
| `npm test` | 規則ごとのシナリオ（`run …Test`） |
| `npm run explore` | 無作為探索で不変条件（`invariant`）を検査する |
| `npm run check` | 上のすべて |
