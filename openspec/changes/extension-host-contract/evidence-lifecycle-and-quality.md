# データ・根拠ライフサイクルと評価（設計、未実装）

## 1. 正本・対象範囲
R06 自動索引/容量、R07 根拠共有、R10–R12 統合/安全/評価、R14–R17 revision/根拠/文脈を再利用する。拡張は取得を提案し変換を返せるが、取得・保持・表示・削除の認可は Core の正本、独自 DB・独自 crawler・任意 source discovery/endpoint を追加しない。公開かつ取得/利用許諾が確認できる資料と許諾済み local fixture のみ。高リスク情報源、Onion の自動検索、外部 VPS は現行 ADR の非目標のまま。分析結果は未信頼・防御目的の根拠付き提案。

| レコード（Core 論理型） | 内容 |
|---|---|
| SourcePolicyRevision | source ID、authority/approved adapter operation、terms/license evidence ref、permission status/scope、retrieval/retention/disclosure、freshness/recheck、rate/limit、policy_epoch、reviewed_at/expiry |
| RetrievalObservation | approved source/operation、retrieved_at、observed revision、response digest、route class、policy revision、status。本文なしでも記録可能 |
| EvidenceAsset | asset_id、source provenance、revision/hash、allowed content class、scope、expiry、storage/index ref、verification/disclosure state、generation |
| DerivationRecord | output evidence ref、parent refs、transformation point/contract/version/digest、config/plan digest、created_at、limitations、verification state |
| EvidenceProjection | client 可視 ref/出典/引用 locator、freshness、confidence/uncertainty/contradiction、disclosure scope。安全な bounded view だけ |
| Recheck / CleanupRecord | source/grant/asset scope、policy epoch、reason、affected index/cache/ref/derivative refs、state、retry/deadline、deletion verification |

SourcePolicyRevision の正本は operator/Core の独立審査。author の terms URL 等は proposal metadata、機械取得を自動許可しない。DerivationRecord は W3C PROV の entity/activity/agent の考え方を参考にした最小 record で、RDF/グラフ DB を採用する意味ではない。Content digest は等価性の材料であって引用の真偽/権利の証明ではない。同一内容でも source/license/scope が異なれば独立した provenance と disclosure を保持。

## 2. ライフサイクル
```mermaid
flowchart LR
 P[Permission verified] --> R[Approved retrieval]
 R --> Q[Validation and classification]
 Q --> S[Authorized retention or transient view]
 S --> X[Core index and cited evidence]
 X --> V[Recheck or expiry]
 V -->|still authorized| X
 V -->|revoked or expired| T[Access tombstone]
 T --> D[Delete or authorized retention only]
```
- 取得前・公開前に許諾/expiry/route/分類を再評価。不明は停止。freshness と permission expiry は別: stale でも閲覧許可が明示された場合だけラベル付き表示、許諾失効は stale cache で代用不可。401/403/429 等で別経路へ自動変更しない。
- staging は一時領域/byte cap/保持許可の範囲内。未対応/実行型 content/secret/不許可個人情報の検出結果は拒否・必要に応じ破棄、本文の隔離保存を当然の既定にしない。許可のある text/metadata を既存抽出器で bounded transform。許可にない raw payload の保持、worker への送信、index 化は不可。
- 既存 R06 scheduler の候補として、承認済み source の freshness/recheck を有限予算内で制御 (初期は明示検索/手動検証、定期取得は別承認)。source 提案、任意 URL 探索、rate 回避、権限外の情報収集をスケジュールに追加しない。negative result/timeout/permission denied/unsupported は distinct 状態、検索0件と混同しない。
- revocation/expiry の論理遮断（tombstone, policy epoch）を物理 cleanup より先に確定。Core は cache/index/references/export/derivative/replay/backup restore の開示時に parent provenance と current policy を検査。派生データは全 parent の許諾の交差、revoke された parent が必要なら公開停止・再生成。別の許諾済みソースが存在しても citation を置換して履歴を偽装しない。独立出典から新証拠を作るなら明示再評価。
- 物理 cleanup を idempotent job として既存 R06/R07 の index/cache/ref/一時領域で実施。参照が残る共有 blob は authorized scope がある場合だけ保持し、失効した scope からの access は必ず遮断。保持不可なら全複製/派生を対応範囲で削除、バックアップは保存期限/隔離/再検査。既に client が取得した内容や外部媒体・過去バックアップの完全消去を保証しない。cleanup の pending/complete/blocked reason を明示し、物理削除完了前に「削除済み」と表示しない。

## 3. 評価の自由度と一貫性
独立 evaluator は offline の許諾済み固定 fixture、学習/dev/test 分離、結果・版・根拠・比較条件を報告し、runtime policy/rank を変更不可。重複/従属出典を独立 corroboration として二重カウントしない。confidence は出典の種別、直接証拠、版適合、鮮度、訂正/矛盾の各軸を別に保持し、自動で真偽や安全性を決定しない。専門 search における仮説・未確認を明示。公開 advisory などの版範囲は ecosystem の規則に従い、未対応を unknown とする。

| 評価軸 | 受入候補・評価方法 |
|---|---|
| 既存検索 | R12 baseline と同条件、nDCG@10 ≥95%（既存仮目標）、全失敗を含む latency |
| 専門 profile | 既存80 query候補から用途別 held-out test に分離、hit@k/nDCG、根拠一致・版適合・出典多様性・誤断定率、スタイル/言語ごとの偏り |
| evidence integrity | synthetic chain の各 transform/ref/hash/version を照合、偽出典・別 scope・期限切れ根拠の採用0 |
| Revocation/retention | 論理遮断後の新規公開決定0、派生/cache/restore 遮断、cleanup 期限未達を記録（期限は source policy/PoC） |
| 防御研究 | 根拠・適用条件・修正方針・安全な回帰テスト案・unknown の一致。誤った適用版、未検証の自動編集・実行は不可 |
| stage/extension | off/on ablation、予算/latency/RSS/保存量・fault/partial、権限制約を含む同条件比較 |
未測定を合格扱いしない。品質基準値/評価 corpus/ラベリング手引きを実装前に承認。取得/表示/保存の制限を緩めることで品質指標を改善しない。

一次情報 (2026-12-31): [W3C PROV-O](https://www.w3.org/TR/prov-o/)、[OSV schema](https://ossf.github.io/osv-schema/)、[STIX 2.1](https://docs.oasis-open.org/cti/stix/v2.1/stix-v2.1.html)（後二者は前回調査の公開規格、適用・変換の実装/ライセンス未検証）。採用は必要な型だけに限定。
