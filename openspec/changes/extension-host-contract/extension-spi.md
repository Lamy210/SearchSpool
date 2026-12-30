# 拡張ポイントと SPI の設計（候補、未実装）

## 目的と非目標

拡張の追加による Core の改修を最小化し、第三者が独立配布できる範囲を段階的に増やす。検索・情報源・解析・ランキングの交換可能性と、認可/通信/根拠/予算の不変性を両立する。ここで SPI (Service Provider Interface) は Host が作者に提示する公開契約、API は利用者/クライアントの契約、Port は Core 内部の抽象境界を指す。Rust trait/struct、DB schema、MCP tool、プロセス ABI は SPI と同一ではない。名前は設計上の仮称。

- P0a = 既存 P0（設定のみ、0.1.0 exact）。既存 schema/fixture/digest を変更しない。
- P0b = 後続独立審査候補の public-profile 専用入口。P0a の導入条件にしない。
- P1 = 隔離 worker。R08 と共通の監督/隔離を再利用できる場合のみ、能力ごとに PoC と個別 opt-in。
- P2 = WASI/remote/追加配布基盤。別 ADR。既存の Tor ADR-0015、単一 OS 利用者/ホスト、情報取得・利用許諾、既存 R01–R18 を維持。

## 1. 採用パターンと適用箇所

| パターン | 役割 | 具体的な契約・不採用条件 |
|---|---|---|
| Ports & Adapters / Dependency Inversion | Core が検索・変換などの Port を所有、外部 SPI を adapter で接続 | 内部型/DB/transport を公開 SDK にしない。Core 内の既存 SearchBackend を再利用し、任意 trait 動的ロードは行わない |
| Strategy | provider、rank preset、変換方式を選択 | 既存 RRF/評価を既定とし、一つの選択結果を固定。未承認 scoring function は実行しない |
| Contribution Registry / Factory | 宣言から既知の adapter/worker 種別を解決 | 明示登録、遅延生成、署名/固定 lock/隔離検証後のみ。任意クラス名や executable path の解決は不可 |
| Pipes & Filters / constrained DAG | 検索結果を型付き段階へ流す | 組合せを operator が指定。host-owned edge と型、fan-out/予算を検証。拡張が並び/逆向き通信を生成しない |
| Decorator / Policy Enforcement Point | 入口・各ステージ・出力で固定認可と根拠検証 | 置換/skip/並び替え不可。拡張の内部で実施するチェックは追加の絞り込みのみ |
| Immutable Snapshot / Value Object | 版/設定/権限/plan を固定し再現・監査・復旧 | in-flight の動的上書き不可。失効は例外として即取消 |
| Observer | redacted 集計とヘルスイベントの観測 | P1+候補。非同期・読み取り専用。イベントを起点に検索/ツール/取得を自動発火しない |

比較: (A) Core へ静的追加＝単純・低運用費、独立配布の自由度が低い。(B) 宣言型 + host-mediated SPI＝推奨、版管理と型付き組合せが必要だが分離/障害制御できる。(C) 任意コード/plugin ABI＝柔軟だが Core 同権限/ABI/互換性・DoS のリスクから不採用。(D) WASI component/隔離 process＝実測後の P1/P2 候補。C に戻さず、必要な能力だけを追加する。

## 2. 拡張ポイントカタログ

現行 0.1.0 の capability をそのまま利用する行を「既存」、追加 SPI 案を「候補」とする。追加 capability は公開済みという意味ではなく、個別 HC Change・IDL/schema/fixture・レビューが必要。作者が任意 capability を登録することはできない。型も stage も Host が管理。

| stage / extension point | 入力 → 出力 | 数/合成と失敗 | 段階 |
|---|---|---|---|
| resolve / source.declare | SourceProposal → registry record (Host 検証) | 複数、完全修飾 ID。競合停止 | P0a 既存 |
| resolve / profile.select | operator profile → PlanHint | 一つの ResolvedProfile、必須/任意出典を明示 | P0a 既存 |
| plan / query.suggest | minimal QueryContext → BoundedHint[] | 候補のみ、Host が許可内で採否。任意 query 送信・自律ループ不可 | P1 候補 |
| retrieve / provider.search | QueryContext → Candidate[] | provider ごと分担/集約、承認済み adapter/broker を介す | P0a 既存 adapter / P1 候補 worker |
| extract / extractor.transform | bounded Document → Chunk[] | 許可形式に適合する一つを選択、malformed は drop | P1 既存 IF 候補 |
| enrich / analyzer.annotate | EvidenceView[] → Analysis[] | 複数、namespace 別の提案のみ | P1 既存 IF 候補 |
| enrich / metadata.enrich | EvidenceView → MetadataPatchSuggestion | 複数、外部由来を明示し同名 field は衝突。正本不可 | P1 候補 |
| filter / candidate.filter | EvidenceView[] → ExclusionHint[] | AND で絞込のみ。Host の必須 policy gate は常に先に適用 | P1 候補 |
| rank / rank.preset | 許容 parameter → rank hint | 明示一つ、RRF/評価は Core | P0a 既存 |
| rank / rank.suggest | EvidenceView[] → finite ScoreHint[] | 一つの任意追加 hint、評価前に本番昇格しない。失敗は既定 rank と partial | P1 候補、R04/R09 再利用 |
| rank / model.adapter | approved model input → embedding/rerank hint | R04/R05/R08 のモデル registry/worker と共通、固定版・評価 | 別審査候補 |
| render / result.format | DisclosureCheckedView → FormatSuggestion | 一つ、Host 再検証。新しい field/tool/prompt や外部通信不可 | P1 候補 |
| offline / evaluator.score | 固定 synthetic/許諾済み corpus → ScoreReport | 独立評価。runtime DAG 外、自動昇格不可 | P1 既存 IF 候補 |
| observe / telemetry.observe | redacted aggregate → acknowledgement | 複数、bounded async。本文・ref・query・secret なし | P2 候補 |

検索、抽出、根拠化、ランキング等の内部順序は既存 unified-retrieval に従う。任意拡張が検索計画やハードポリシーを置換すること、ユーザー指定の URL/任意 endpoint や raw network/filesystem/shell/DB を新しく解禁すること、ツールや prompt を追加することは禁止。provider は承認済み公開/許諾済みの情報源に限る（Onion 自動探索は含めない）。

## 3. 次版 SPI の論理型（0.1.0 とは別の設計案）

| record | 必須と制約（候補、実装前に versioned IDL を承認） |
|---|---|
| ExtensionPointDescriptor (Core) | point_id (閉じた enum), point_version, phase, input_type/output_type + schema digest, cardinality, required Core features, permitted grant classes, execution_kind, merge_strategy, hard limits, status (experimental/stable/deprecated) |
| ContributionDescriptor (作者提案) | contribution_id = package_id:local_id, point_id/point_version, compatible contract/core range, package lock ref, config schema ref (bundle内), required/optional capability/grant refs, declared resource bounds, required feature, entry_kind; 自己許諾・host bound の変更不可 |
| ResolvedContribution (Core) | descriptor ref + artifact digest、effective capabilities/grants/limits、config digest、policy revision、generation、input/output schema digest、enable/diagnostic state |
| StageInvocation (Core→adapter/worker) | request_id、stage_id、contribution_id、contract/point version、generation、input typed payload、effective remaining budget、deadline、opaque cancel ref。必要最小情報のみ |
| StageResult (adapter/worker→Core) | request_id、stage_id、point_version、typed payload、bounded warnings、status; consumption は Core 計測、出典/権限を返り値で確定しない |
| EvidenceView (Core) | request-scoped opaque ref、許可済み最小本文/metadata、content hash、revision、classification、expiry。Core の根拠/出典正本と区別 |
| MetadataPatchSuggestion / ExclusionHint / ScoreHint | evidence_ref、namespaced key/allowed dimension、value (型/有限値/上限)、reason/source、confidence/limitations。未知 key や別 request ref は拒否 |

ID は ASCII 下位 namespace、package identity は署名済み publisher と拘束。point_id は Host 登録のみ。全数値有限、全文字列/配列に上限、unknown/duplicate fields・remote schema ref を拒否。次版で追加 metadata が必要なら明示 namespace と個別固定 schema を新契約で定義し、0.1.0 の閉じた入力の緩和にしない。公開 SDK は language-neutral schema/fixture と互換表を正本から生成（wrapper は任意）。

### 版交渉
Core version、package version、contract version、point version、schema digest を区別。P0a は現在の exact match。安定化前は採用する新 draft を双方明示し、互換を推測しない。安定化後は承認済み major/minor/capability 範囲の交差、unknown mandatory は不成立、unknown optional は inactive + 理由。新機能は default off。旧版サポート終了と移行は別承認、過去の固定 schema を上書きしない。旧 Core が新版を受け入れなくても、既存版の正常運用を壊さない。

## 4. 一次資料・設計への適用 (2026-12-30)
- [Cockburn, Hexagonal Architecture](https://alistair.cockburn.us/hexagonal-architecture): technology 非依存の Port。内部型を維持し wire SPI と分離する根拠。
- [VS Code Extension Anatomy](https://code.visualstudio.com/api/get-started/extension-anatomy) / [Contribution Points](https://code.visualstudio.com/api/references/contribution-points): 宣言と activation/API を分離する設計を参考。実行/信頼モデルは流用しない。
- [Eclipse runtime plug-in model](https://help.eclipse.org/latest/topic/org.eclipse.platform.doc.isv/guide/runtime_model.htm): 明示拡張ポイント・manifest と遅延活性の参考。
- [OSGi Resolver](https://docs.osgi.org/specification/osgi.core/7.0.0/service.resolver.html): requirement/capability 解決と mandatory/optional の参考。Java runtime/汎用 resolver は導入しない。
- [JSON Schema object](https://json-schema.org/understanding-json-schema/reference/object): 未知 property 制限、組み合わせ時の closed schema の注意。個別 validator の対応は未確認。
- [MCP 2026-07-28 changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog): 版により tool list/session 契約が変わる。実際の rmcp 対応版は未検証。P0b は固定 tool surface と明示 ID、別審査。
- [WASI](https://wasi.dev/): 能力ベース sandbox を P2 比較候補に保持。実効隔離・MSRV・性能・依存は未検証。

調査戦略: 日本語/英語の拡張ポイント・manifest・resolver・MCP tools・closed schema・sandbox・ports/adapters を公式ドメインで探索、重複を除き代表仕様を照合。Coverage は宣言/接続/解決/互換/実行隔離、Recall は代表方式（全 SDK/OSS 網羅でない）、Precision は事実と推奨の区別、Feasibility は現行コード接点の既存調査のみで実機未確認。検索結果の不足領域は Eclipse/OSGi/MCP を個別クエリで追加確認。新 runtime/ライブラリ選定はしない。
