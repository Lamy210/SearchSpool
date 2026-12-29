# Smart Filesystem（読み取り専用）
要件 R03 / 依存: workspace・チャンク・根拠参照。

既存Read/Filesystemを全面置換しない。既知ファイルの直接読み出しは通常Readが速い可能性があり、探索タスク全体の性能で評価する。新規MCPツールの増加を抑え search, find_related, read_context のモードで表現。
read_context(ref, mode, offset, token_budget, ranges?) の mode は snippet/lines/symbol/outline/diff/multi/related。refは認可済み元ソースとrevisionに限定し、任意パスやURL・シェルを受け付けない。ディレクトリ図は outline で登録rootの許可済み相対名のみ。diffは比較元revisionを明示し両方を認可。multiは最大16参照、既定1000推定トークン/全応答、行範囲とoffset上限を検証、予算は総量に適用。ページ・表・シート等は同様にsource coordinatesを返す。
返却に source_id/revision/hash/line-start/end、切り詰め、次offset、partialを含める。並び順を安定させ、復元不能な「要約」を原文として提示しない。構造要約は抽出した宣言・見出し・シグネチャのみ。検索後にファイルが変化した場合は一致する索引snapshotまたは STALE_REFERENCE、別内容を旧行番号とともに返さない。削除・権限取消はスナップショットも拒否。セッションで旧情報を保持していると明示された時だけ重複省略やdeltaを使う。force_fullで再取得可能、コンテキスト圧縮後の復元を妨げない。
MCPはファイル編集、任意パス探索、ファイル削除・任意コマンド実行を公開しない。根拠・参照管理は読み取り経路に限定し、評価書込は別権限。

## 受入
同じrefで正確な内容、変更/削除/取消/ワークスペース越境の拒否、UTF-8範囲・巨大出力・複数ページ・予算境界をテスト。比較はFilesystem MCP・ripgrep+readと同一質問、正解範囲の再現率、タスク時間、呼出数、入力トークンを測る。
