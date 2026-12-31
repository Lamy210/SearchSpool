# SDK・開発者体験・適合性・供給網の契約（設計、未実装）

## 1. 開発体験の段階
Core は公開 IDL/schema/fixtures/error semantics/compatibility matrix を正本として固定し、Extensions は作者ガイド・template・language wrapper 候補・fixture/report を持つ。Core を再ビルドせず第三者が宣言型 bundle を作成できる目標を維持する。SDK は権限付与機構ではない。

| 方式 | 運用 | 互換/性能 | 採否 |
|---|---|---|---|
| schema + fixture + operator CLI のみ | 低依存、言語不問 | 学習/手書き負担 | P0a 最小成果物 |
| schema から生成する型・thin wrapper（Rust/TS/Python） | generator と版固定が必要 | 同一契約の検査、wrapper は任意 | 需要と検証に応じ採用 |
| 独自 framework／Core 内部 Rust trait・native ABI | 強い結合/OS ABI/依存 | 外部コードの障害分離不可 | 不採用 |
| WIT/WASI 等 component SDK | 別 runtime/隔離評価 | portable 候補、実測なし | P2 別審査 |

P0a は固定 0.1.0 shape（現行19 fixture + semantic 未実施4）を保つ。IDL のない worker、追加 point、config schema、P0b は「未対応」を宣言する。Rust/TS/Python の support tier は実際に runtime/validator/generator を固定して conformance が合格したものだけ。language-specific codegen/formatter/packager/署名実装の OSS は MSRV/ライセンス/size/audit/供給網の PoC 比較後に決定。最初から全言語 wrapper や全 OS を必須にしない。

## 2. 開発ツールと成果物（名称案のみ）
| artifact/operation | 入力→出力/条件 |
|---|---|
| contract export / version matrix | exact Core/contract/schema/point version + digest → immutable contract reference, known fields/errors、feature/OS 対応、deprecation |
| scaffold | 選択済み P0a point/source/profile kind → non-executable skeleton・架空 fixture・README/licence/requirements。自動 download/execute なし |
| validate | local data + fixed schema digest → parsing/shape/semantic/trust 各 check result、bounded redacted diagnostics |
| simulate/plan | synthetic source/response + proposed operator context → reservation/evidence status の expected trace、実通信/実行/付与/保存なし。simulation は runtime/security の証明ではない |
| package / inspect | immutable file index/digest、local bundle → manifest/権限差分/サイズ/許可必要事項。install/enable なし |
| conformance/report | contract/core/build OS/feature + fixed fixture IDs → pass/fail/skipped/unknown、test digest、evaluator version、環境/実測値、未実施理由 |
| doctor | local redacted state + package/profile ID → compatibility/lock/permissions/limits/cleanup/policy、解決案。raw query/token/body はなし |

Proof-of-conformance の独立性: shape validator の通過だけで semantic/trust/policy/runtime を pass にしない。fixture には schema/host-owned expectations を固定し、作者が expected failure を success に書換えて release 合格にしない。独立 Core CI が same artifact + known fixture digest を照合。Core/SDK/contract/fixture/point ごとに version と digest を分離。生成 wrapper は手修正せず generator version/input digest を記録し再生成差分を check。旧版 schema/fixture/digest を変更しない。SDK support matrix の status は supported/experimental/unsupported/unknown、unsupported は silent fallback しない。

## 3. Error と診断
既存 IF error data.kind を正本とし、次版向けに Diagnostic = code、stage/gate、scope-safe identifier、severity、retryable（Core 判定）、config path（secret なし）、safe remediation key、request correlation、contract_version、redacted summary を提案。validation は bounded list + truncated count、利用者の問い合わせに種別/対応版/再現 fixture を返せる。詳細な権限の存在や内部参照を無認可 caller へ漏らさない。公開 MCP への追加 field は別審査。stdout は MCP protocol のみ。ログ/trace は local opt-in、allowlist のみ、query/body/credentials/再識別可能な raw identifier を含めない。hash のみでは匿名化と保証しない。

## 4. Release と更新（P0 manual、P1 optional code、P2 catalog 更新）
- 作者の公開情報: fixed artifact/manifest/payload index digests、publisher identity/署名・trust root、source/data/license、compatibility matrix、conformance report、CHANGELOG、security contact/withdrawal、生成元(commit/build pipeline)。実行物を含む P1 は SBOM/依存と provenance、target/OS/隔離検証を別 gate で要求。SBOM/provenance/署名は安全性・許諾の証明の代替ではない。
- Core は signer identity + reviewed expectations + artifact digest を検証し、operator の scoped grants/expiry を別操作で承認。SLSA provenance は来歴の候補、適合レベルは検証前に主張しない。鍵ローテーション、撤回期限、失効 ledger の保持・offline 利用時の新規承認/再照合を定義してから正式配布。
- P0a は明示手動 local bundle (review/installation disabled)。オンライン更新・依存の自動取得・任意 post-install script は不可。将来 P2 catalog は metadata discovery と install/enable の分離、TUF 等の trusted update metadata、rollback/freeze/expiry/namespace/maintainer transfer を独立 ADR/運用 owner/費用審査。署名方式の選定以前に catalog 基盤を実装しない。
- compat lifecycle: stage/point ごとの experimental/stable/deprecated 度、互換性表と migration notes、公表する support window は実測・保守体制を確認後に決める。unknown を supported と表示しない。旧版を上書きせず固定 artifact に対して revocation/rollback rule を適用。

## 5. 評価・コスト
初期 P0a: Core-owned schema/fixtures + manual operator 操作で独立作者が synthetic bundle を作成し、失敗理由と修正を確認できること。開発開始から shape 合格までの所要時間、診断の理解可能性、fixture再現率、Core/SDK version 回帰、全失敗、build dependency/size/RSS を測定。P1 は malformed IPC/worker isolation/timeout/secrets 漏洩 0 など既存 gate、独立作者の golden test。P0 mandatory API ¥0、追加 SDK CI/署名/保守時間、artifact bytes、support matrix 倍増コストは未測定。wrapper は保守人力の実測で追加判断。

一次情報 (2026-12-31): [SLSA Build Provenance](https://slsa.dev/spec/v1.2/build-provenance)、[SLSA Verifying Artifacts](https://slsa.dev/spec/v1.2/verifying-artifacts)、[TUF Security](https://theupdateframework.io/docs/security/)、[OpenTelemetry sensitive data](https://opentelemetry.io/docs/security/handling-sensitive-data/)。外部 service/runtime や OTel SDK を必須導入する提案ではない。調査戦略は日英の SQLite/WAL/transaction/backup、JSON Schema defaults、RFC canonicalization、provenance、SLSA/TUF/telemetry の公式クエリから探索し不足領域を個別照合、重複を除去。Coverage は state/config/evidence/supply chain/diagnostics、Recall は代表公式規格で全 OSS 網羅ではない、Precision は仕様事実と設計仮説を分離、Feasibility は code/runtime/費用未検証。
