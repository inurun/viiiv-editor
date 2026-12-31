# spec

状態遷移仕様の正本（[Quint](https://quint.sh/)）。

- `storage.qnt`: 保存、書き戻し、Pack の掃除、Undo・Redo、異常終了からの復旧
- `outside.qnt`: JSONL を直接書き換えるほかのプログラムとの共存
- `sync.qnt`: 楽観的 UI、版番号、切断と再接続、自動処理の書き込み

## Scripts

- `npm run check`: 以下すべて
- `npm run typecheck`: 型検査
- `npm test`: 規則ごとのシナリオ（`run …Test`）
- `npm run explore`: 無作為探索で不変条件（`invariant`）を検査する
