# viiiv editor 用語集

ユビキタス言語の正本。文書・コード・会話で、同じ概念には同じ語を使う。

## 表記ルール

- 概念・契約・ファイル・操作の名前として指すときは、下の英語表記を使う（例：「Artifact を Accept する」）。
- 「台本」「行」「台詞」「区切り」は、ふつうの日本語として自然な文では使ってよい。
- 文章中では頭文字を大文字にする。コード上の識別子は各言語の慣習に従い、ファイル内の値は実物どおり書く（`line`、`section`、`kind`、`journal/`、`script.jsonl`）。
- 複数形の `s` は付けない。

## 構造・ファイル

| 用語 | 定義 |
| --- | --- |
| **Project** | 設定・Plugin・Script をまとめた 1 フォルダ |
| **Script** | 1 本の台本（`scripts/<台本>/`） |
| **Line** / **Section** | Script を構成するフラットな行。台詞行（`line`）と区切り行（`section`） |
| **Journal** | JSONL へ反映する前の、Commit 済み Op のログ |
| **Pack** | 重い Persisted を追記するファイル（`<名前空間>.pack`） |
| **Index** | Host がメモリ上に持つ、行 ID の索引。いつでも再構築できる |

## データ・状態

| 用語 | 定義 |
| --- | --- |
| **Ext**（Extension Data） | Line・Script・Project にぶら下がる名前空間付きデータ |
| **Shared Schema** | 複数の Plugin で共有するデータの型定義（話者・読み・音声・尺など） |
| **Persisted** | Project に保存する正本データ |
| **Artifact** | 入力から Plugin が生成する、再計算可能な成果物・キャッシュ（合成音声、チェック結果、提案など） |
| **Input Hash** | Artifact の新旧判定に使う入力のハッシュ |
| **Accept** | Artifact の提案や生成物を Persisted（台本や `assets/`）へ確定させる操作 |
| **Op** | 編集操作 |
| **Commit** | Op を Journal へ確定すること |
| **Undo** | Commit した編集の取り消し |

## Plugin・通信・UI

| 用語 | 定義 |
| --- | --- |
| **Core** | `Plugin` と対になる中心層。データ構造・不変条件・契約（`Op`、`Shared Schema`、`Declarative UI` 等）を定め、最小限の責務だけを担保する（常駐ランタイムである `Host` と区別する） |
| **Plugin** | Wasm Component として動く拡張モジュール |
| **Manifest** | Plugin の権限・依存・UI 定義などを書く宣言ファイル |
| **Capability** | Host が Plugin に許可制で貸し出す外部アクセス手段 |
| **Conformance Test** | Plugin が契約を満たすかを検証するテスト／チェッカー |
| **Job** | Plugin が実行する非同期タスク |
| **Host** | PC で常駐するランタイム本体 |
| **Client** | Host に対等に接続する PC・モバイル・CLI の画面 |
| **Relay** | Host と Client の間で暗号化通信を中継するサーバー |
| **Pairing** | QR コードなどによる端末の暗号鍵交換・登録 |
| **Declarative UI** | 両環境（PC・モバイル）での可用性を `Core` が担保する標準部品 UI |
| **Custom UI** | 両環境での可用性を Plugin 側が担保する独自 UI |
| **UI ツリー** | Plugin が返し、Client が描画する抽象的な画面の構造 |
| **slot** | Client が手元に持つ UI の値 |

## 避ける旧訳

| 使わない | 使う |
| --- | --- |
| コア | Core |
| 標準語彙 | Shared Schema |
| 永続データ | Persisted |
| 派生データ | Artifact |
| 入力の識別子 | Input Hash |
| 採用 | Accept |
| 拡張データ | Ext |
| 操作の記録 | Journal |
| 索引 | Index |
| 確定（編集の） | Commit |
| 取り消し（編集の） | Undo |
| 宣言書 | Manifest |
| 契約チェッカー | Conformance Test |
| ジョブ、プラグイン | Job、Plugin |
| ホスト、クライアント、中継 | Host、Client、Relay |
| 端末の登録 | Pairing |
| 宣言的 UI・標準部品の画面、独自 UI | Declarative UI、Custom UI |

次は Undo とは別の概念なので、言い分ける。Job の中止は「キャンセル」、Pairing を無効にするのは「解除」、外部への作用は「元に戻せない」。
