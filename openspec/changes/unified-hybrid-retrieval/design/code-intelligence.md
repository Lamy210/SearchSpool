# コードインテリジェンス
要件 R02 / 依存: 構造チャンク、ワーカープロトコル、索引世代。

## 能力レベル
L1 Tree-sitter（構文・宣言・範囲・エラー回復）、L2 SCIP/LSP import（定義・参照）、L3 言語固有の型解決、L4 CFG/データフロー/変更影響。L1はTS/JS、Rust、Python、Dart。L2～L4はTS/JSを最初の検証対象、Rust・Dartを後続。全言語のL4完備を一括リリース条件としない。言語別に resolved/heuristic/unsupported と理由を返す。解析深度を誤認させない。
第一候補: TypeScript Compiler API の TypeChecker（公式wikiで型とSymbol API確認）。独自の制限付き def-use/CFG構築は別途必要。Rustはrust-analyzer/SCIP候補、Dartはanalyzer API（公式の静的解析資料を確認）、PythonはPyright候補。他言語はPoC後。SCIPが任意の型・データフローを表現できるとは仮定しない。ASTパターンはast-grepを参考にし書き換え機能を公開しない。

## データ契約
symbol_id = workspace + language + revision + qualified_identity + disambiguator。別途 declaration span（UTF-8 byte, 1始まり行、言語固有offsetを変換）、kind, type_repr, signature, scope, analyzer/version/config hash を保持。edges: from/to, kind(DEFINES, REFERENCES, CALLS, IMPORTS, IMPLEMENTS, TYPE_OF, FLOWS_TO, TESTS, DOCUMENTS, MODIFIED_BY), evidence span, confidence(resolved/inferred/unknown), direction, generation。メソッド名の一致だけでCALLSをresolvedにしない。
型・データフローは関数内の定義→使用・代入・分岐・引数/戻り値を先行。関数間は解決済み呼び出しと要約を使用し、再帰・別名・動的ディスパッチ・マクロ・外部ライブラリの未解決点を記録。推定辺は別に保存、UI/MCP出力でも明確に区別。実行可能性や完全な影響集合を保証しない。
find_related は関係の種類、方向、max_depth(初期2, 最大5)、max_nodes(初期20, 最大100)、revisionを指定。幅優先、visited、辺種類フィルター、同一世代スナップショットで探索。影響範囲は逆方向依存→呼出元→テスト/仕様への候補を提示。出典のないエッジを返さない。削除・型設定変更で関係を再計算。

## 受入
小型fixtureで型、定義/参照、継承、分岐、別名、循環、動的呼出し、未解決import、改名を検証。L4は解決可能なfixtureの辺precision/recallとfalse-negativeを報告。Rust build script・proc macro、TS plugin等を無条件実行しない。ワーカーなしでL1検索継続。
