# 専門検索の独立入口（P0b 検討案、別 Change 承認前）

## 背景
現状 P0a の profile は既存統合 search と local-search/登録 workspace 公開条件に従う。公開公式資料などの独立検索に workspace を必須とするのは不便。HC-16・R18 を変えず、通常の Web-only build/instance のツール一覧を変更しない選択肢を追加検討する。

| 方式 | 利点/欠点 | 結論 |
|---|---|---|
| profile ごとの統合 search instance (P0a) | schema 差分0、workspace 必要、再構成運用 | 既存設計を継続 |
| 固定の汎用 profile_search (P0b候補) | local workspace を必要としない公開資料検索、1 tool の定義/互換評価が必要 | 推奨の別 Change 候補。実装/公開は未承認 |
| profile/extension 毎の独自 MCP tool | 見つけやすいが大量 schema、名前衝突、任意入力/権限経路 | 不採用 |

## 外部 IF 論理型の候補（利用可能な tool ではない）
operator 明示 feature + instance 設定 + P0a の Host 授権が揃い、別契約承認を得た専用 public-profile instance にだけ Core 固定 tool を公開。default/Web-only は従来通り固定4 tool。既存5統合 tools の公開条件は変更しない。profile 単位で tool を生やさず、認可済み ID の静的リスト/診断は operator 管理面に残す。runtime に無認可 tool を追加しない。

| request | 型と制限 |
|---|---|
| profile_id | 必須、operator allowlist の完全修飾 ID、長さ上限の設計は次 Change |
| query | 必須、公開/非機密情報のみ、文字数/token 上限は Core policy |
| filters | 任意、language/freshness/allowlisted source subset の絞込のみ |
| limit / budget | 任意、positive bounded count/更なる低い上限のみ |
| 拒否する入力 | 任意 URL、新 provider/transport、workspace/path、credential/API key、任意 command、profile 定義、権限/保持/検索範囲の拡大 |

応答候補: contract_version、request_id、profile_id、status (complete/partial/unavailable)、bounded Evidence-backed items、bounded redacted warnings、usage (Core measured)、policy revision/generation の公開可否評価。正常0件は complete + empty; 未許可 profile は generic DENIED (他 profile の存在や内容を漏らさない)、稼働不能は unavailable。query が機密を含む場合送信しない。P0b は許可された公開/許諾済みの非機密 source のみ、workspace/機密 index/他 profile ref を読めず、任意ネットワーク、Onion 自動探索、agent 任意 source 選択、更新操作を解禁しない。既存 Evidence/Rank/Cache を再利用するが scope/fingerprint を隔離。

MCP protocol version/rmcp との一致、入力/出力 schema、tool discovery、supported client (OpenCode/Claude Code 等)、error 表現、token overhead を検証。別 feature off/on、workspace なし、未許可/失効、外部送信なし、既存 tool list/schema/build 差分0（off時）を受入条件。専用 instance は同一ホスト/OS利用者境界、remote/マルチテナントは別 ADR。Core で新 OpenSpec を承認してから実装する。P0a, original R01–R18, HC-16 は一切変更しない。
