# viiiv editor 用語集

- 「台本」「行」「台詞」「区切り」は、ふつうの日本語として自然な文では使ってよい
- 文章中では表の表記に従う（`slot` 以外は頭文字を大文字にする）
- コード上の識別子は各言語の慣習に従い、ファイル内の値は実物どおり書く
- 複数形の `s` は付けない

## 構造・ファイル


| 用語                     | 定義                                             |
| ---------------------- | ---------------------------------------------- |
| **Project**            | 設定・Plugin・Script をまとめた 1 フォルダ                  |
| **Script**             | 1 本の台本（`scripts/<台本>/`）                        |
| **Line** / **Section** | Script を構成するフラットな行。台詞行（`line`）と区切り行（`section`） |
| **Journal**            | JSONL へ反映する前の Commit 済み Op と、再送に返す結果のログ      |
| **Pack**               | 重い Persisted を追記するファイル（`<名前空間>.pack.<世代>`）      |
| **Index**              | Host がメモリ上に持つ、行の並びと行 ID の索引。いつでも再構築できる      |


## データ・状態


| 用語                      | 定義                                                  |
| ----------------------- | --------------------------------------------------- |
| **Ext**（Extension Data） | Line・Script・Project にぶら下がる名前空間付きデータ                 |
| **Shared Schema**       | 複数の Plugin で共有するデータの型定義（話者・読み・音声・尺など）               |
| **時刻** | Line の始まりと終わり。Script の先頭からのミリ秒 |
| **Script の設定** | Script に付く Ext。話者構成や Plugin の既定値 |
| **テンプレート** | Script の設定の写し。ほかの Script に適用できる。本文は含めない |
| **Persisted**           | Project に保存する正本データ                                  |
| **Artifact**            | 入力から Plugin が生成する、再計算可能な成果物・キャッシュ（合成音声、チェック結果、提案など） |
| **Input Hash**          | Artifact の新旧判定に使う入力のハッシュ                            |
| **Accept**              | Artifact の提案や生成物を Persisted（台本や `assets/`）へ確定させる操作  |
| **チェック** | Plugin が行をまとめて調べ、Issue と Suggestion を返すか、調べた行の Ext に結果を書く処理。Host が行を小分けにして渡す |
| **韻律（Prosody）** | 行をどう話すかを表す、モーラの長さと高さ・休止・アクセント句。もとの本文と一緒に行の Ext に残し、本文が変わると使われない |
| **Issue** | 行の本文の一部か全体への指摘。人が直すか Dismiss する |
| **Suggestion** | 行の本文の一部を置き換える提案。人が Accept するまで本文は変わらない |
| **Dismiss** | Issue や Suggestion を、本文を変えずに消す操作 |
| **Op**                  | 編集操作                                                |
| **Commit**              | Op を Journal へ確定すること                                |
| **Undo**                | Commit した編集の取り消し                                    |


## Plugin・通信・UI


| 用語                   | 定義                                                                                                                 |
| -------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **Core**             | `Plugin` と対になる中心層。データ構造・不変条件・契約（`Op`、`Shared Schema`、`Declarative UI` 等）を定め、最小限の責務だけを担保する（常駐ランタイムである `Host` と区別する） |
| **Plugin**           | Wasm Component として動く拡張モジュール                                                                                        |
| **Built-in Plugin**  | 公式が保守し、最初から自動で入る Plugin（`Core` の一部ではない）                                                                       |
| **Official Plugin**  | 公式が保守し、任意で入れる Plugin                                                                                                      |
| **Verified Plugin**  | 第三者が保守し、公式がチェックした Plugin                                                                                              |
| **Third-party Plugin** | 上記以外の第三者製 Plugin                                                                                                              |
| **Plugin ストア**    | アプリ内で Plugin をインストールする UI                                                                                                |
| **Catalog**          | Plugin ストアが読む、入れられる Plugin の一覧（`plugins.json`） |
| **カテゴリ** | Plugin ストアで探すための分類（`Speakers`・`Visuals`・`Writing`・`Export`・`Other`）。Catalog が決め、信頼を表す区分とは別 |
| **ストア外**           | Catalog を通さず、URL かファイルから Plugin を入れること。区分はいつも Third-party |
| **Manifest**         | Plugin が自分の識別子・区分・名前空間・Surface・Capability・ショートカットを申告する宣言。Host が保存し、使っていない Plugin はこれだけを持つ |
| **Surface**          | Plugin が UI を表示する場所（`inspector`、`bottom-panel`、`export-target` など 14 種） |
| **Capability**       | Host が Plugin に許可制で貸し出す外部アクセス手段                                                                                    |
| **コマンド** | キーで始められる操作。ID は、本体が `core.` か `editor.` で始まる名前、Plugin が `<Plugin の ID>.<名前>` |
| **ショートカット** | Plugin が Manifest で宣言するコマンド。どの Surface のどのアクションかと、使える場所、候補のキーを持つ |
| **キー割り当て** | コマンドとキーの対応（Keybinding）。人が選んだものは PC ごとに Host が持つ |
| **Plugin Data**      | Plugin・PC・接続先ごとに Host が持つ、取り直せるデータ（話者一覧など）。Project には含めない                                                          |
| **全体の再生** | Script の先頭か選んだ行から、行の音声を順に鳴らすこと。今の場所は**再生位置**と呼び、Script の先頭からのミリ秒で表す |
| **Conformance Test** | Plugin が契約を満たすかを検証するテスト／チェッカー                                                                                      |
| **Job**              | Plugin が頼み、Host が実行する非同期タスク（外部プログラムの実行、HTTP 通信、書き出し）                                                                                                 |
| **Host**             | PC で常駐するランタイム本体                                                                                                    |
| **Client**           | Host に対等に接続する PC・モバイル・CLI の画面                                                                                      |
| **Relay**            | Host と Client の間で暗号化通信を中継するサーバー                                                                                    |
| **公式 Relay**         | viiiv が用意する Relay。アカウントが必要で、自前の Relay には不要 |
| **アカウント**            | 公式のクラウドを使う人の登録。Host がログインし、PC ごとに 1 つだけ持つ |
| **プラン**              | アカウントの区分。未ログイン・無料・サブスクの 3 段階 |
| **トークン**             | アカウントの代わりに使える秘密の文字列。Host の外には、公式のクラウドと公式 Relay 以外に渡さない |
| **Pairing**          | QR コードなどによる端末の暗号鍵交換・登録                                                                                             |
| **Pairing コード**      | Pairing に使う使い捨ての文字列。QR コードと貼り付けのどちらでも渡せる                                                                       |
| **Role**             | Pairing した端末の役割。Owner（所有者）か Guest（ゲスト） |
| **Scope**            | 端末に共有する範囲。すべての Project、選んだ Project、選んだ Script のどれか |
| **Presence**         | 同じ Script を開いている人の名前・Role・選択中の行 |
| **参加**               | ほかの PC の Host に、PC から Pairing して接続すること |
| **Declarative UI**   | 両環境（PC・モバイル）での可用性を `Core` が担保する標準部品 UI                                                                             |
| **Custom UI**        | 両環境での可用性を Plugin 側が担保する独自 UI                                                                                       |
| **UI ツリー**           | Plugin が返し、Client が描画する抽象的な画面の構造                                                                                   |
| **slot**             | Client が手元に持つ UI の値                                                                                                |
