# my-plugin

行に印を付けるだけの、最小の Plugin。

## 作る

1. リポジトリの外へコピーしたら、`Cargo.toml` の `viiiv-plugin` を `{ git = "<このリポジトリの URL>" }` に変える
2. `Cargo.toml` の `name` と、`src/lib.rs` の `id`・`NAMESPACE` を変える
3. `render` と `update` を書く。型と制約の正本は [`wit/plugin.wit`](../../wit/plugin.wit)

## 確かめる

```sh
cargo test
rustup target add wasm32-unknown-unknown
cargo build --release
viiiv plugin pack <target>/wasm32-unknown-unknown/release/my_plugin.wasm my-plugin.wasm
viiiv plugin check my-plugin.wasm
```

アプリでは、Plugin ストアの「Install from file or URL」に `my-plugin.wasm` のフルパスを渡して試す。ストア外から入れるときは、`tier` を `ThirdParty` にしておく。

## 守ること

- 表示する場所は `surfaces` に宣言する。宣言していない Surface では呼ばれない
- 人が読む文字は `Text` で返す。言葉は `texts!` に言語ごとに書き、英語（`en`）は必ず入れる。名前や記号のように全言語で同じものは `Text::plain` にする。どの言語で見るかは端末ごとに違うので、Plugin には届かない
- キーで始められる操作は `shortcuts` に宣言する。`surface` のボタンを押したときと同じ `action` が届く。`keys` は候補で、人が選んだキー、本体の既定のキー、信頼の高い区分の Plugin が先になる
- 行の状態は行の Ext に、Script 全体の設定は Script の Ext（`row` が none の `write-ext`）に置く。取り直せる一覧などは Plugin Data（`write-data`）に置く。Host はいつでもインスタンスを作り直す
- どんな `text` と Ext でも panic しない。自分の Ext も外部で書き換えられる
- 外部プログラムに渡せるパスは、Plugin 専用のフォルダの中だけ。台本のファイルは指せない
- 1 回の呼び出しは 50 ミリ秒、メモリは 64 MB、戻り値は 4 MB まで
- ファイル・時刻・乱数は使えない。外部プログラムと HTTP 通信は `capabilities` に宣言し、`start-job` で Host に頼む
- 宣言できる接続先はこの PC の中だけ。ほかの PC へは利用者だけが変えられる
- `id` の先頭の `viiiv.` は公式の Plugin だけが使える
