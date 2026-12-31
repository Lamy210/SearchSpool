# 明示的評価によるランキング改善
要件 R09 / 依存: 検索のprovenance、評価基盤。

検索履歴・会話を自動学習しない。MCP submit_feedback は任意かつ管理者が有効にした feedback:write スコープのみ、読み取り権限から分離（CLIでも可）。入力は query_id/evidence_ref、relevance(0–3)、reason_code、optional_comment、idempotency_key。参照の認可・期限・revisionを再検証。コメントは既定非保存、明示許可時のみサイズ制限・秘密検査を適用。拒否/削除要求・保存期間を管理CLIで設定（既定90日案）。外部送信なし。
保存は workspace/scope/query_hash/モデル・rankerの版/relevance/source_ref/evaluator provenance/time。再評価は履歴を保持し重複票を統合、spam/偏りを検出する。明示的な負例をhard negativeとして評価用に使う。評価ラベルを検索結果の事実根拠と混同しない。
最初は非負・総和1に正規化したRRF重み、定義boost/MMR等を範囲制約付きグリッド探索で最適化。LLM学習・fine-tuneは対象外。十分なラベル蓄積後のみLTR（LambdaMART候補）を比較。リポジトリ単位でtrain/dev/testを分け、固定held-out、日英・意図別にnDCG/Recall/精度・失敗率を比較。変更は shadow評価→レポート→管理者承認→version付き設定publish、即時rollback。自動昇格しない。主指標改善かつ重要スライスの回帰なしを条件とし、サンプル不足は保留。

## 受入
無許可評価拒否、重複票・削除・期限・不正ref検証、評価がない状態では固定重み、悪意ある評価だけで自動更新されない。再現可能な探索seed/config、旧設定rollback、漏洩なし。
