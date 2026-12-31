# 自律調査エンジン
要件 R01 / 依存: ハイブリッド検索・モデルルーティング・根拠ストア。生成LLMは使用しない。

## 契約
入力は query, workspace_ids, kinds, revision, strategy(single/research), output_token_budget, deadline_ms, max_steps, max_external_calls, network_policy。既存 web_search の mode は変更しない。初期既定は5ステップ、15秒、3000推定トークン、外部検索0（明示許可時2）、候補合計250件。上限は管理者設定を超えられず、要求全体の単調時計による期限を子処理へ伝播する。識別子の完全一致では余計な展開をしない。

## 状態遷移
Plan → Retrieve → Assess → Expand または Finish。Cancel/Deadline/Quota/Failure からも Finish（部分結果）へ遷移。既存 planner.rs の意図・正確性・版・日英同義語検出を再利用し、元クエリを必ず保持する。検索スロットは definition, references, type, flow, tests, requirements, history, docs 等の列挙型（意図ごとに必要なスロットのみ）。条件分岐はルール・索引ヒット・構造辺・埋め込み・再ランキング順位に基づく。スロットの不足は追加検索の候補とするが、存在しない証拠を推測して生成しない。
各ステップは未充足スロット、候補の出典・revision・信頼性、重複度を評価する。クエリ拡張は識別子の分割、承認済み同義語、実在するシンボルから生成。PRF は既存014のオプトイン境界を維持し、元検索を置換しない。循環を防ぐため (query, filters, revision, source, strategy) を visited に登録。結果の根拠数が増えない連続2ステップで終了。閾値は検証セットで調整し、スコアを正答確率と扱わない。
外部経路は別途許可された公開用の元クエリのみを使用。ローカル断片・内部識別子から作った展開を外部へ流さない。局所調査は local-only を既定とし、通信経路の変更はしない。同じ期限内で予算予約、失敗も消費として記録。429/403/CAPTCHAは制限・拒否を尊重し、他インスタンスによる回避をしない。
出力は evidence_refs, covered_slots, missing_slots, stop_reason, partial, degradation, steps_used, external_calls, policy_revision。短い実行トレースは処理名・結果数に限定し、思考過程・機密を含めない。

## 受入
完全一致が一意なら1段階、循環・ゼロヒットで有限終了、期限超過・取消後の新規I/Oなし、並列でも予約上限を超えない。根拠のない場合は unknown。単発比の Recall/タスク成功率とコストを測定。
