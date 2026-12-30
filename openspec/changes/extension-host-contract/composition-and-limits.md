# 合成・資源制約・障害契約（設計候補）

[既存接続契約](integration-sequences.md) の ResolvedProfile と 0.1.0 author data を維持し、次版 SPI に必要な具体的な合成規則を示す。P0a は既存の profile/source/preset 解決だけを行い、作者 schema に pipeline を追加しない。

## 1. 構成モデルと解決

Host が所有する型付き DAG を operator が許容された slot 内で構成する。operator は contribution の選択・必須/任意・順序/予算の絞込を指定できる。第三者 bundle 間の依存自動取得、任意コード、実行時の DAG 自己変更は禁止。固定の policy gate、Evidence 発行、index write、disclosure、監査は DAG 外の非置換処理。

```mermaid
flowchart LR
 C[Client] --> A[Core: authorization and budget]
 A --> P[resolve and plan]
 P --> R[approved provider fan-out]
 R --> E[Host evidence gate]
 E --> X[optional typed transform / enrichment]
 X --> F[Core policy and filtering]
 F --> K[Core rank + approved hints]
 K --> D[Core disclosure and budget]
 D --> O[Result]
```

次版論理型: OperatorPlan = id、fixed contribution refs、stage nodes (node_id, point_id, selected contributions, required, input_from, order, budget_cap)、single rank selection、policy revision。ResolvedPlan = generation、normalized plan digest、package/contract/config/grant/schema digests、effective source sets/limits、ordered stages、diagnostics。author data と operator plan は別型・別権限。

解決順序: schema/identity → lock 解決 (P0a dependencies は空) → capability/feature/版交差 → stage 型と edge の整合 → 非循環/上限 → required/optional 検査 → operator dry-run → atomic activation。暗黙の最新版・priority 競争・重複 ID の last-wins 禁止。単一 slot に複数選択、欠けた必須 node、無効 edge、cycle、未知 schema、無効 grant は activate 不可。optional の未成立は欠落理由を固定し partial の候補として扱う。

同じ plan の順序は stage の固定順、operator の明示順、完全修飾 id の lexical order で tie-break（独立並列枝のみ）。合成は canonical source/content hash/revision による既存重複排除、出典・由来を失わない。異なる score 空間を直接足さず Core RRF/評価済み preset で処理する。同名 metadata は namespace で隔離し、同一 namespace の衝突は拒否、filter は既存許可集合からのみ除外。エラーで許可外 provider を自動代替しない。

## 2. limit の定義と調整範囲

実効上限は hard ceiling、operator/host、grant/source、profile/contribution、caller のうち最も厳しい値。request 全体・user/host 全体の共有 reservation を Host が原子的に管理し、複数 worker/agent/profile への fan-out で予算を複製しない。CPU/メモリ/ネットワーク実測を worker 自己申告で代替しない。cache hit も認可と表示量を制限。単位とカウント対象は明示し、上限緩和は operator の別審査のみ。

| 軸 | 初期の設計仮値（実測/承認前） | 制限・超過 |
|---|---|---|
| source/profile/package | 既存 draft の schema ceiling 内（source 定義最大64、bundle file index最大256）、解決後有効 source は request 最大8候補 | author 形状 ceiling と runtime limit を分離。operator が削減。source 許諾の厳しい方 |
| stage/contribution | 次版 optional node 最大8、選択 contribution 最大16、fan-out 最大4/段 | DAG 事前拒否、runtime は shared reservation |
| wall time / IPC message | 既存 P1 IF の30秒、1 MiB/message を上限候補。request deadline は既存操作または operator のより短い期限 | monotonic; 受信前/中の bytes、待ち時間、取消も計測 |
| per worker concurrency | 既存 1 active request、optional stage 全体同時2候補/host（30 client 並列時は queue/skip） | 有限 queue (32候補)、deadline 超過で拒否、P0 既存性能を優先 |
| result/response | P1 1応答50 items 候補。request 新規候補200、最終結果50を越えない候補（既存 response cap が優先） | bytes/token/snippet 既存予算を同時適用。重複/不正/拒否候補も処理量に算入 |
| disk/index/cache | 既存 R06 capacity/eviction 内、拡張用 quota を明示。初期自動保存なし、保持許可時のみ | 一時 staging も計上、full なら拒否/atomic rollback |
| CPU/RSS/network/rate/cost | worker 毎・host 合算の計測可能な上限値を OS PoC で確定。P0 mandatory API ¥0、worker 未測定 | no direct network、source policy/予算で broker を制限、cost unknown は有料処理不可 |

仮値は schema の既存上限や SLO の変更ではない。ゼロは optional の明示無効、負数/NaN/overflow/無制限は拒否。権限上限や利用許諾は tunable parameter ではない。1 request の budget reservation は同時呼出しを含めて上限以下、実績精算後未使用枠を返却、取消/途中障害で reservation を回収。Core は次の段階を起動前に再評価し、期限/費用/不可逆な利用制約に触れる処理は起動しない。

## 3. 例外と観測

| 事象 | Core 判断 | 利用者への表現 |
|---|---|---|
| 未対応必須/競合/cycle | plan activation 拒否 | incompatibility diagnostics |
| optional stage timeout/crash/limit | stop/cancel; 非依存の許可済み枝のみ継続 | partial + stage reason |
| required stage失敗 | 依存枝/plan 停止、無関係な既存検索を壊さない | unavailable (当該 plan) |
| 全 source 失敗 | fail-closed | unavailable、検索成功0件と区別 |
| 正常完了・全件0件 | policy checked success | complete with empty items |
| revoke/permission change | 古い plan の ref/cache/結果を即遮断、再解決 | revoked/cancelled。旧結果を返さない |

エラー code は既存 IF の enum を使い stage_id と redacted reason を付加できる次版を別審査。返却前にも evidence、policy revision、deadline、result caps を確認。ログに raw query/ref本文/credential を載せない。extension/point/plan digest、queue wait/duration、outcome、budget used、cancel latency、cache miss/deny、RSS と network deny、復旧時一致率を集計。Observer は本文や識別可能な元 data を受け取らない。バックアップは lock/operator plan version と approved policy を対象、復元時再承認/失効照合、index 正本を増やさない。

## 4. 評価と採否
- permutation/duplicate/cycle/unknown type/mandatory optional 不成立/版不一致の synthetic fixture、同じ input/lock で同じ resolved plan digest。
- fan-out/30 client/queue saturation・24h soak、取消後 stale output、quota 回収、disk full/rollback、断線、worker 欠落、malformed output、cross-profile/ref leak を測る。
- 既存 default deps/4 Web tool schema 差分0、無許可 I/O・漏洩0、既存品質≥95% を維持。p95/CPU/RSS/disk/追加費用は既存 AGENTS baseline と stage 無し/ありを同じ環境で比較し承認。既存 R12 golden set + 独立公開 synthetic の quality、nDCG@10、evidence correctness、citations、partial 率を ablation。P1 未達の stage を除いて P0 を利用できる。SLO/上限仮値は実測で変わり得る。

## 5. 複数 Core process の実効予算
[共有状態・協調契約](shared-state-and-coordination.md) の transactional reservation/revocation watermark を共有する。プロセスローカルのカウンターだけを合算上限の保証と見なさない。通信の発生が不明な予約は保守的に精算、lease timeout のみで concurrency を解放しない。既存 Web 側の budget 接続/分割が成立しない場合は該当拡張を無効化。
