# Extension Host Contract 詳細設計

## 1. 責務と境界
Coreが契約の正本、manifest parser、許可、予算、通信、索引/DB、根拠、監査、停止を保持する。SearchSpool-Extensionsは公式のサンプル・カタログ・作者向け資料・conformance fixtureを保持する。第三者は別リポジトリから独立配布可能。カタログ掲載と利用権限を分離し、任意の第三者はCoreの内部Rust型・DB・transportに直接アクセスできない。

| 選択肢 | 運用 | セキュリティ | 信頼性/性能 | コスト | 判断 |
|---|---|---|---|---|---|
| 宣言的source/profile | 軽い | 任意コードなし、制限付き設定 | 既存adapterの範囲 | 低 | P0 |
| 外部worker (IPC) | OS別隔離が必要 | 実効隔離必須 | 起動/IPC負荷要測定 | 中 | P1 PoC |
| WASM/WASI | ランタイム運用 | import権限・隔離の検証必須 | portable候補、実測なし | 中 | P2比較 |
| native dylib/Rust ABI | ABI/再ビルド | Coreと同権限 | 障害分離なし | 高 | 不採用 |
| remote worker/VPS | 認可伝播/運用 | 単一ホスト境界を超える | ネットワーク依存 | 未知 | 別ADR/Change |

P0は任意feature候補 extensions（現状未実装）で、default=[]、生成LLM/GPU/有料API、外部デーモン、marketplaceを必須化しない。P1の実装はR08と同じisolated worker抽象を採用できる場合に限る。Linux/macOSで隔離が実証できない環境ではworkerを有効にせず設定型のみ用いる。R08の重量ML用workerに公開APIを誤って開放しない。既存ADR-0012の型付きSearchBackendはapproved adapterの候補であり、検索API表面を第三者が直接呼べることを意味しない。ADR-0013のCoreリリース由来・SBOMは維持し、第三者bundle検証の代替としない。

## 2. データフローと統合
MCP/CLI → Core認可 → 明示的operator起動プロファイル → 許可済みsource選択 → 既存transport/adapterまたは隔離worker → 検証済みEvidence → 既存RRF/再ランキング・索引/根拠 → MCP応答。
- R01: 自律計画は許可済みsource/予算内のみ。拡張は候補やヒントを返すだけ。
- R02/R03/R06/R07: workspaceの読み取り/自動索引/根拠共有は既存境界内。拡張にroot、絶対パス、DBハンドル、他のworkspaceは渡さない。データのwrite/execは提供しない。
- R04/R05/R08/R09: モデル・rankの所有権はCore。拡張スコアは比較可能な根拠付きhintのみ、評価・承認なしの自動昇格なし。
- R10/R11/R12: 出典・トランスポート・取得/保持/開示ポリシー・評価attestationをCoreで付与/照合。workerの自己申告を信用しない。
- R13–R18: 既存索引、版、根拠、コンテキスト制限、Web互換性を再利用。拡張ごとの重複DBを必須にしない。
- 既存Web4ツールは一切変更しない。local-search無効/未登録workspace時の新規5ツール非公開規則も維持。拡張はMCPツール名・説明・スキーマ・プロンプトを注入できない。管理CLIはMCPから実行不可。
- P0はoperatorが拡張を明示起動したインスタンスの既存統合 search（R01/R18、利用可能時）のみに適用。profile切替はoperatorによる再構成/再起動、インフライト検索は固定snapshot。Web-onlyインスタンスへprofile指定を強制しない。個別queryの選択フィールド追加は別契約審査。

## 3. 登録・許可・ライフサイクル
discovered → staged → validated → installed-disabled → approved → enabled → disabled/revoked/quarantined → removed。インストールは実行・通信許可を意味しない。
- IDは publisher.name、版はSemVer; namespaceは信頼済みpublisher identityと結合。同名異署名・異digestは衝突として拒否。
- payloadは固定版・digestでlock、manifestと全ファイルを署名対象のindexで束ねる。bundle取り込みはローカルで、サイズ/深さ/パス/entry数を先に制限し、symlink・実行hook・native loadは拒否。
- 必要権限をrequest時に限定し、operator承認を package id + version + digest + source + capability + scope + expiry に束縛。実効権限は Core policy ∩ operator grant ∩ manifest/negotiation ∩ profile ∩ request budget。未確認は拒否、optionalが未承認なら当該機能不使用を明示。
- 新版は再検証・再承認、権限の自動継承なし。activateは原子的、失敗時は旧snapshot維持。ただし失効した版への戻し不可。失効・無効化はin-flightキャンセルと資格消去、索引/ref/cache policy fingerprint更新・アクセス遮断。物理削除は保持契約と監査の制約を満たす。
- P0は手動のローカルbundle、カタログはmetadata-onlyで任意。署名方式の詳細はPoCで固定し、検証できないbundleは使用不可。将来更新基盤はrollback/freeze対策を別途審査。カタログ一覧表示だけで第三者へ通信しない。

## 4. セキュリティ・運用
プロファイルは選択のみ、許可追加/URL・secretの任意生成・TLS/robots/SSRF緩和不可。Core transportの許可外アクセスは拒否。workerへOS環境変数、credential、汎用ファイルアクセス、直接net、shell、MCP sibling toolへのアクセスを渡さない。入力・出力はすべて未信頼。機密を外部送信しない。高リスク資料の取得は現行規約を満たす公開/許諾済み情報に限定、Onion自動検索は非目標のまま。リモートVPSやTor新機能は独立審査。
監視: extension_id/version/digest、request_id、policy decision、error class、duration、CPU/RSS、queue、bytes、cache hit、証拠不備と隔離失敗件数。本文・秘密・query全文は既定で記録しない。stdio MCP stdoutには従来どおりプロトコルのみ。
故障: 不正schema/identityは拒否、expired grantはキャンセル、timeout/crashはbounded retryなしを初期値、disk fullはstaging中断、worker overloadはdegraded/circuit breaker、Core検索は継続。全失敗を測定に含む。online catalog unavailableは既存承認済みlockで動作（オンラインでの再確認が必須な期限付きポリシーはfail-closed）。設定とlockの原子的snapshotをバックアップ、秘密は別管理。復元時も全grant/失効/署名再検証、旧索引を誤って公開しない。災害復旧時間・RPOはPoCで測定。

## 5. 初期評価とコスト（仮説/承認待ち）
P0 mandatory API費用 ¥0、既存ホスト内で追加VPS不要という設計目標。追加RSS/ストレージ/初期起動時間の実測なし。P1隔離workerのCPU/RAM、起動、パッケージサイズ、保守時間を測定。既存AGENTSの暫定目標（idle RSS≤80MB、working≤256MB、cache hit P95≤20ms、fast P95≤2s、既存品質≥95%、30並列/24h）を同条件で比較し、追加機能の許容差は独立ベースラインで承認。default buildの依存差分0、MCP schema diff0、無許可通信/越境/漏洩0件を必須。負荷・失敗・停止・復旧・検索品質・token数の未実測値を合格扱いしない。

## 6. 一次情報と採否条件 (2026-12-30確認)
- [JSON Schema Draft 2020-12](https://json-schema.org/draft/2020-12): manifest/schema候補。validator/Rust MSRV、offline reference、サイズは未検証。
- [SemVer 2.0.0](https://semver.org/lang/ja/): 配布版・公開契約版を独立管理。
- [JSON-RPC 2.0](https://www.jsonrpc.org/specification): request/response/errorの候補。framing/取消/権限は本仕様で定義、実装依存未選定。
- [MCP tools](https://modelcontextprotocol.io/specification/2025-11-25/server/tools): toolのschema/公開契約。現行rmcpとの仕様対応は未検証。
- [VS Code manifest](https://code.visualstudio.com/api/references/extension-manifest): publisher/name/engine制約を参考にする（実行・信頼モデルは流用しない）。
- [Sigstore verify](https://docs.sigstore.dev/cosign/verifying/verify/): 署名とidentity検証候補。オフライン、trust root、鍵運用、依存/MSRVはPoC。
- [TUF security](https://theupdateframework.io/docs/security/): rollback/freeze対策の将来候補。
- [Wasmtime security](https://docs.wasmtime.dev/security.html): WASM隔離候補。import制限・DoS・OS実効隔離は実測要。デフォルト依存として採用しない。
検索戦略: 公式仕様を優先しJSON Schema、SemVer、JSON-RPC、MCP、更新、署名、WASM、manifestを探索。重複版を除外し公式本文を照合済み。Coverageは契約と配布の8領域、Recallは候補網羅ではなく代表的方式、Precisionは出典と設計推論を区別、FeasibilityはPoC未実施。価格/性能/対応環境はunknown。

## 7. 具体的なintegration契約
[接続・運用契約](integration-sequences.md) は実コードの接点、複数profileの決定的解決、完全な権限交差、cache/SingleFlight/ref隔離と既存MCP公開条件を定義する。[P0 schema草案](contracts/README.md) は構造のみ。schema合格を署名・取得許諾・Core実装の合格と見なさない。

## 8. 拡張性と安全な組合せ
- [拡張ポイント/SPI](extension-spi.md): Ports & Adapters、Strategy、Registry、型付き constrained DAG、非置換 Policy Gate、Snapshot を選定。既存 0.1.0 と新候補を分離する。
- [合成と制限](composition-and-limits.md): 型/版/依存解決、競合時処理、共有 reservation、定量上限候補、障害/監視/評価。
- [専門検索入口候補](profile-search-option.md): P0a の既存 MCP 公開条件を維持。公開資料に限定した workspace 非依存 P0b の固定 tool は独立 Change 審査とし、default/Web-only の従来 surface を維持する。
外部 telemetry 送信は行わず既存の opt-in/ローカル監視方針に従う。追加機能を P0 のリリース必須条件にしない。

## 9. 運用・開発者体験・根拠
- [共有状態と協調](shared-state-and-coordination.md): 同一ホストの transactional store 候補、予約/精算/失効/整合、crash/backup/clock failure、予算と既存 Web の接続審査。
- [設定と移行](configuration-and-migration.md): author data と operator/internal の分離、field 別 merge/default、generation CAS、digest、reapproval/rollback。
- [根拠ライフサイクル](evidence-lifecycle-and-quality.md): source permission/revision、transform provenance、tombstone と cleanup、評価・防御提案。既存 R06/R07/索引を再利用。
- [SDK/配布](sdk-and-release-contract.md): schema/fixture/diagnostics、synthetic simulation、support matrix、第三者 release と trust、optional thin wrapper。既存 default deps 追加0、mandatory API ¥0（設計目標）と採用前の PoC/分離した gate。
全レコード/CLI 名称/採用候補は設計案。既存 0.1.0 author schema/digest と公開 MCP には追加しない。
