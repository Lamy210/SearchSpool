# P0 具体的な接続・運用契約（設計）

## 現行コードの確認と接続先
確認基準: SearchSpool PR #45 head e29f3a9855723775727ff9decf5c6319de6456bf。以下は現状・将来の接点を区別する。実装は一切変更しない。

| 現行のファイル / 型 | 確認した事実 | 今後の接点（提案） |
|---|---|---|
| [src/backend/mod.rs](../../../src/backend/mod.rs) SearchBackend | name / serialized / search(query,count,lang) → SearchResult/BackendError | Core内approved adapter registryを別の型付きfacadeで包む。既存traitを第三者のRust ABIにはしない |
| [src/engine.rs](../../../src/engine.rs) Engine::web_search / cache_key | planner→backend、policy_fp/backend_fingerprint等をkeyに含む | profile選択は統合検索時だけ追加。policy/lock/generation fingerprintを拡張結果・SingleFlightにも付加 |
| [src/config.rs](../../../src/config.rs) Config | SearXNG・API key・予算・Tor等はoperator設定。TorはSSRF guarded fetcherのみ、backend APIは対象外 | parserは拡張manifestからConfigやenvを直接書き換えない。通信経路をsource policyとadapter capabilityで独立評価 |
| [src/mcp.rs](../../../src/mcp.rs) SearchSpoolServer | web_search/batch_search/web_fetch/cache_stats、既存WebSearchParams | 4ツールにprofile argument/category追加をしない。新規統合searchはR01–R18の公開条件を満たす時のみ |
| [src/main.rs](../../../src/main.rs) Cmd / Setup | serve, serve-http, search, fetch, setup（OpenCode/Claude設定用）等 | 将来operator管理 subcommandとprofile起動設定。Setupは別名instance設定案を出すだけで承認・有効化しない |
| [src/local_docs.rs](../../../src/local_docs.rs) LocalDoc / ingest / search | ローカル索引アクセス | R06/R07/R10の正本側APIを利用、拡張にはDB/root/secretを渡さない |

現行backendの例は arxiv/openalex/github/crates/npm/pypi/osv/searxng等。ただしファイルの存在は「拡張で利用可能」「許諾済み」を意味しない。Core adapter allowlistは別審査し各operationのquery/parameter/endpoint/経路/保持を固定する。AS-ISの実装は検索時の一般BackendErrorを返すが、Host契約の型付きerror/reportを既存Webの結果文字列に混ぜない。

## 選択肢と判断
| 利用モデル | 操作 | 互換 / 影響 | 採否 |
|---|---|---|---|
| 1. profileごとにCoreインスタンスを選択 | 明示CLI/operator構成 | tools/list・既存schema同一。クライアントは接続先を選ぶ | P0 |
| 2. 既存searchへprofile引数を追加 | 毎回clientがprofile指定 | 統合検索の入力契約を変更、誤選択リスク | 後続Changeで比較 |
| 3. 拡張ごとに新MCP tool生成 | モデルが任意toolを選択 | schema/token膨張・権限誤認 | 初期不採用 |
| 4. 独立した明示opt-in profile search入口 | local-searchなしの専門Web検索に対応し得る | 追加tool又はCLI契約、R18やweb-only仕様の再審査が必要 | 将来候補、今回未承認 |

P0の制約: local-search featureおよびworkspaceなど、R18の統合search公開条件を満たすことが必要。従来Web専用ツールは拡張を使用しない。専門検索だけをWeb-onlyで利用したい要望は選択肢4のレビューに回し、未承認の入口を自動追加しない。

## 設定の解決・複数拡張の合成
1. operator指定のinstance profileが存在しない場合は従来Core。指定されているのに未知・非互換・必須権限未承認なら、そのinstanceのprofile利用を失敗として報告し、別sourceへ黙ってフォールバックしない。
2. P0作者profileは自分のpackage IDと自分が宣言したsourceのみ参照できる。operator独自合成profileのみ、複数 installed-disabled/approved/enabled packageから選ぶ（enabledでgrant有効のものに限定）。依存自動解決やinstallは行わない。
3. 完全修飾profile/source IDを正規化（小文字ASCII）、manifestをfixed package lockへ解決。同じsource IDで異なるpackage/version/digestへの曖昧な解決は拒否。sourceの適用順はoperatorの順序で固定、同一sourceは一度だけ候補に入れる。
4. 解決値はauthor profile ∩ operator grants/source policy ∩ Core hard bounds。検索時に入力は更に絞込可能、言語指定はapproved adapterのlanguage allowlist、結果数/鮮度/予算は厳しい側を採用。必須capability/scope非成立ならactivateしない。任意sourceが利用不可ならskip + redacted warning。全候補不可ならunavailable（0件ヒットと区別）。
5. rank preset IDはCore registryの承認済み値に限り、複数presetを暗黙合成しない。operatorの明示選択がない競合は拒否。既存RRF/モデル/rank評価を別実装しない。
6. Core内部ResolvedProfileは id、順序付きlocked_extensions(id/version/digest)、authorized_source_operations、effective_limits、rank_revision、policy_revision、generation、profile_fingerprint を持つ。秘密は持たず、authorが指定できない値はCoreで導出。

## キャッシュ・失効・並行利用
既存cache_keyはbackend/policy fingerprint込み。拡張有効時は新しいprofile fingerprint（決定的な正規化されたlock・順序・effective policy revision・grant epoch・rank revision・範囲・route class）を加える。normalization方法とserializerはPoCで固定する。profile間、workspace間、通信経路/許諾条件間の結果/SingleFlight/ref/索引の共有を禁止し、共通の未信頼入力データは既存保持・認可ルールで許可される場合だけCore内再利用する。grant expiryの時刻を読み返し・公開前にも検証し、clock rollbackはfail closedを検証。拡張なしの既存keyは不変。disable/revokeはgeneration切替、旧キャッシュヒットや遅延応答を公開しない。rank presetの更新も版を固定して世代を切り替える。

## Operator sequence（操作名はすべて未実装）
- 作者/第三者: パッケージ情報と固定版bundleを公開する。利用者が手動取得する。
- operator: inspect → verify → install (disabled) → grant (source permissionと条件を別途確認) → enable。
- profiles validate: 全source、拒否理由、rank preset、予算、profile fingerprint/lock versionのredacted planを出す。通信せずに妥当性検査。
- 起動時: profile指定付き（仮称 serve --profile <id>）。既存Coreの公開条件では統合searchを利用。Web専用で指定されたprofileが使用不能なら明示診断し、自動的にweb_searchを代替経路にしない。
- MCP client: 通常と専門用途のinstanceを別名で設定、明示選択。MCP経由でgrant/enable/disableを行わない。既存Setupを将来拡張する場合はconfig diffをoperatorに提示し、秘密値を書き出さない。HTTP時もLoopback/既存認可を維持。
- operator: list/doctorで有効版・profile・拒否理由・時刻/資源・degradedを確認。disable/revoke/rollback/removeの後は次generationで再検証。

## 予算、監視、DRと検証
既存上限より緩い値を拡張で設定不可。profile sourceごとの見積予算を検査し、実行時Core計測を優先。同じqueryを複数profileで検索してもglobal/provider limitは別個に増やさない。ログはaudit id、profile id、extension digest、policy revision、statusのみ（query全文、body、secretなし）。metrics/traceはrequest_idとdecisionで対応、telemetry既定無効。障害: 不正profile→指定instance拒否、全source停止→unavailable+明示、部分失敗→partial、disk full→旧lock保護、期限→cancel、復旧→新たな検証/承認。backupはlock/policy/manifest/fixtureと不可逆な失効情報、秘密は別保存。RPO/RTO・P95、RSSは未実測。既存ホストで追加必須API¥0を目標。署名/検証・更新保守・storage・CIコスト、専用worker資源はunknown。新たなVPS必須化なし。

## 一次情報（2026-12-30確認）
- [JSON Schema object](https://json-schema.org/understanding-json-schema/reference/object): requiredと閉じたobject構造、形の検証と運用側判定を分離。
- [JSON-RPC 2.0](https://www.jsonrpc.org/specification): request id/notification、内部IPCはMCPと別契約。
- [MCP 2025-11-25 tools](https://modelcontextprotocol.io/specification/2025-11-25/server/tools) / [2026-07-28 changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog): revision間でcapability/session挙動が変化。現行rmcp実装を基準に変更なし、クライアント互換は別PoC。拡張解決はMCPセッションに依存しない。
- [VS Code manifest](https://code.visualstudio.com/api/references/extension-manifest): publisher/id/version/engine互換の参考に留める。外部コードの権限モデルは採用しない。
検索戦略: JSON Schema required/additionalProperties、format assertion、SemVer互換、MCP tools list、JSON-RPC notification、拡張manifestを公式サイトで照合（英語クエリ6件、日本語SemVer含む）。Coverage: schema/版/IPC/MCP/manifest領域、Recall: 代表規格の確認に限定、Precision: 公式と実コードで裏付け、Feasibility: schema構造試験以外は未検証。

## 追加: 状態を跨ぐ操作
[共有状態](shared-state-and-coordination.md) と [設定・移行](configuration-and-migration.md) を operator の dry-run/commit/複数 instance の契約とする。各 Core の最新 epoch/grant/lease を dispatch/evidence 公開決定前に検査する。既存 code の DB/CLI/予算接点の設計 PoC が必要、実動作は未検証。
