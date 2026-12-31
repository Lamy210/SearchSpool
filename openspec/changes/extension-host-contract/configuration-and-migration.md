# 設定・上書き・移行契約（設計、未実装）

## 1. 設定の種類と強制順序
区別: (A) author data 0.1.0（immutable schema の manifest/source/profile）、(B) operator の local config/grant、(C) Core が解決した runtime snapshot、(D) 将来の point-specific config。P0a では (A) の schema/fixtures/digest を変えず、(D) の config_schema_ref、任意 field、実行型設定は受け入れない。旧 [IF](interface-contract.md) の広い型表および package layout の config/ は後段候補であり、現時点の author config schema サポートとは区別する。

| 種類 | 作者 | operator / caller | 解決 |
|---|---|---|---|
| authority/transport/retention/permission | 提案のみ | operator が Core 規則内で明示承認、caller は拡大不可 | Core hard policy ∩ effective grant/source |
| source selection | 自分の package 内のみ宣言 | 固定 lock を選択/合成、caller は allowlist 内の絞込 | 完全集合照合・明示順、暗黙の追加なし |
| language/freshness/limit | bounded 既定を宣言 | 許可内の明示選択/絞込 | 共通部分・厳しい上限 |
| rank preset | approved ID の候補 | operator が一つ選択、caller は勝手に変更不可 | explicit selection、競合拒否 |
| tuning knobs (将来 point config) | 型/範囲/単位/default 提案 | operator が承認済み schema 内で変更 | 明示 merge strategy、Core revalidation |
| secret | 宣言可能な参照種別（将来） | 既存 Core 管理面の opaque ref のみ | worker/author/profile/query/diagnostics に値を渡さない |

下位層は上位層の権限を広げない。legacy Core Config、env、CLI、profile data の既存優先順位は現行コードを再確認して移行を承認。新設定で既存設定を暗黙に変更しない。P0a に必要な operator 設定は Core-only draft IDL として扱い、作者 data へ混入しない。

## 2. 具体的な解決規則
1. UTF-8・重複 key・unknown field・最大 bytes/depth の事前検査。versioned closed schema の検証、remote refs 不可。曖昧な YAML/環境変数展開、任意式評価・network fetch を設定に含めない。
2. Core が approved, versioned field descriptor から既定値を**明示的に** materialize。JSON Schema default は annotation であり validator が設定を注入すると想定しない。missing と null と empty は区別。null は明示 nullable のみ、missing required は default 規約がない限り error。空 source や未承認必須項目を「全て選択」と解釈しない。
3. 各 field の merge class: scalar-choice は operator 明示選択、set は intersection（複数 package の選択自体は明示 union 後、policy intersection）、limit は min、ordered list は operator 順序を保存して重複拒否/既存規則の dedup、security setting は非置換。一般的な deep merge/last-wins/自由な JSON patch による override は不可。
4. semantic/trust/permission/既存 grant の突合、実効設定を最終 schema で再検証。default-/schema-changing update を別 generation として差分表示。unknown mandatory incompatibility、optional は inactive + reason（対応版のみ）。
5. deterministic snapshot: Core が field 別の resolved value と origin (Core/operator/author default/caller narrowed) を internal record に保存。secret 値や識別しやすい秘密の hash は digest/plan/export に含めず、承認済み opaque config revision を使う。

## 3. IF 論理型（次段階候補）
| record | fields |
|---|---|
| ConfigFieldDescriptor | key（識別子、Host registry）、schema_digest、type、unit、required/nullable、default_policy、merge_class、min/max/enum、mutable_scope、secret_ref_kind、restart_required、introduced/deprecated |
| OperatorConfigDraft | schema_version、profile ID、fixed lock refs、selected sources、approved preset、bounded tuning、expected_generation |
| ResolvedConfig | config_version、generation、effective_fields、origin map、policy_epoch、config_digest、incompatibility diagnostics |
| ConfigDiff | old/new generation/digest、changed keys、permission delta、resource delta、required restart/reindex/reapproval、redacted values |
| MigrationPlan | source/target schema、transform ID、expected source digest/generation、target preview、data compatibility、reversibility、approval、test fixture refs |

設定の fingerprint は deterministic normalized snapshot の hash。候補として RFC 8785 JCS + domain separator + format version を使う（I-JSON、number range/finite、Unicode scalar、順序規則を固定、他言語 golden vector 要測定）。artifact bytes/signature/旧 0.1.0 fixture digest は既存方式のまま。新 hash に置き換えない。正規化前の意味的同値性（set のソート、ordered list の保持、単位の明示）を仕様化し、RFC だけで同値と見なさない。大整数は exact bounded integer 又は規約化文字列。旧 key を変更する場合 cache generation を切替、透明な互換を仮定しない。

## 4. 更新・migration
operator の検証 → redacted diff/影響 (permission/予算/再起動/索引) → 明示承認 → expected generation 再照合 → atomic commit。dry-run は書き込み/通信/worker 実行なし、commit で改めて検証。旧版の author bundle は不変、migration は新 version と新署名。operator store/config の変換は Core 提供の有限 deterministic transform を使い、任意作者 script/hook は不採用。破損/未対応旧版/複数 instance 稼働時の schema 変更は停止と保護された snapshot、互換検証を要する。rollback は current policy/失効/使用済み予算を維持して新 generation を作り、古い状態全体を巻き戻さない。非可逆 migration や reindex は事前に対象とコスト、停止時間を提示、未承認なら変更なし。

## 5. 受入ケース
missing/null/0/empty、default change、未知 field・深い入力、ID/配列競合、単位違い/overflow、秘密の混入、下位設定による権限拡大を拒否。順序同値・digest vector を複数言語で検証。dry-run 後の generation 変更で stale apply を拒否。source 変更による旧 cache/evidence の公開停止、migration 中 crash・disk full、古い backup の失効維持。作者 schema 0.1.0 形状と digest/既存 tool schema は不変。

一次情報 (2026-12-31): [JSON Schema annotations](https://json-schema.org/understanding-json-schema/reference/annotations)、[RFC 8785](https://www.rfc-editor.org/rfc/rfc8785.html)。JCS/validator/CLI 導入と MSRV/対応言語/実測は未確認。
