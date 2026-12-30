# 同一ホスト・複数インスタンスの協調契約（設計、未実装）

## 1. 要求と所有境界

P0a は operator がプロファイルごとの MCP インスタンスを選択する。しかしプロセス別に予算、grant、失効を保持すると、上限の重複付与や旧権限による結果公開が起き得る。[合成・制限](composition-and-limits.md) と [接続契約](integration-sequences.md) の共有上限を、同一 OS 利用者・同一ホスト上のすべての**拡張有効インスタンス**で強制する。既存 Web4 tools のスキーマ/実行時依存・default build は変更しない。既存 Web の global/provider 上限と衝突しないよう、既存予算機構との接続を事前レビューし、共有できない枠は operator が排他的に分割し総量を超えないと証明できるまで該当拡張を無効化する。別ユーザー、別ホスト、別状態ディレクトリを使う独立アプリ間の強制は保証しない。悪意ある同一 OS principal と管理者からの隔離も保証しない。

| 方式 | 運用・コスト | 信頼性・性能 | 採否 |
|---|---|---|---|
| 個別ファイル/メモリ | 容易 | multi-process reservation/revoke を原子的に共有できない | 単一 instance PoC に限る |
| Core 所有のローカル transactional store | 既存 SQLite を再利用できる候補、専用 daemon 不要 | 書き込み競合・fsync/回復検証が必要 | P0a 推奨候補 |
| 常駐 coordinator + IPC | 追加 service/監視 | 単一 failure point、IPC overhead | 同一ホスト PoC で前案不成立なら別 ADR |
| remote DB/queue | VPS/認可伝播、追加費用 | ネットワーク分断・信頼境界増加 | P2 別審査 |

SQLite の WAL は同一ホストの local FS 前提、同時 writer は1つ（公式資料参照）。現行 rusqlite/DB/feature の適合、SQLite 版・修正含むセキュリティ状況、lock/backup/failure を PoC で確認する。WAL は別ホストや NFS に拡張する解ではない。既存 Evidence/Index の正本は増やさず、操作状態の論理テーブルを所有境界に従い同一 store 又は専用 metadata store として配置を決める。DB path を作者や worker に渡さない。default telemetry/external coordinator なし。

## 2. 論理レコード（Core 内部、永続 schema/SDK ではない）

| レコード | キー・内容 | 不変条件 |
|---|---|---|
| HostState | local store UUID、schema_version、policy_epoch、registry_generation、revocation_watermark、budget_epoch | epoch/generation は単調増加、operator 承認なしの初期化/復元不可 |
| InstalledLock / EffectiveGrant | 既存 package id/version/digest、scope、source、expiry、policy revision、state | immutable generation と grant の正本。秘密値なし |
| InstanceLease | instance_id、process identity（PID に加え起動固有 ID・OS 生命確認）、profile digest、boot identity、lease epoch、last_seen | 固定 store に登録。期限切れを process 死亡と同一視しない |
| BudgetWindow | bucket_id (host/provider/source 等)、policy revision、window_id、hard_limit、spent、reserved、state | spent + reserved は上限内。単位別（件・byte・時間・通貨の整数最小単位等）で管理 |
| Reservation | op_id、instance/lease epoch、request_id、bucket refs、reserved vector、state、deadline、observed usage、dispatch state | 一意・冪等、全必要 bucket を一つの原子的更新で割当。利用量の自己申告で減額不可 |
| Revocation / Tombstone | grant/source/package/asset ref、policy epoch、reason class、effective_at、scope | 履歴の巻戻し・誤復元禁止。機密本文なし |
| AuditEvent | operation id、event kind、epoch、lock digest、redacted outcome、time | 本文/秘密/query を記録しない。保守的な監査 |

store の filesystem permission/owner と schema 版を startup で確認、破損・不一致・local FS 未確認なら拡張を使用不可にして診断する。独立 instance が別ストアを自動生成して共有予算を迂回しない。複数バージョンの Core が同一 store を開く場合は承認された schema/lock protocol compatibility の交差が必須。migration は停止/排他が必要（後述）。author/worker は store の API/credential を持たない。

## 3. 状態遷移と並行操作

- lifecycle operation は expected generation を伴う compare-and-set。inspect/dry-run 結果を確認後、commit の transaction で署名、grant、版、revocation、expected generation を再照合。不一致は再度 dry-run。commit は lock/active pointer/policy epoch/audit を原子的に切替。staged artifact は immutable digest で入手、参照されなければ安全に GC。
- 検索開始時: lease/active snapshot と revocation を最新の短い読み取りで照合し、予約対象 bucket を決定。単一 transaction で全 bucket の available を確認し予約。ネットワーク/worker 呼出しや重い処理中は transaction を保持しない。SQLITE_BUSY 等は deadline 内の有限待ち・typed unavailable、fail-open や別 DB fallback なし。
- outbound dispatch: Core broker/adapter の実行直前にも policy/lease/reservation を確認。送信可能状態を永続化し、送信後は実績を精算。通信未開始を証明できる場合だけ全量返却。開始したか不明な操作は conservative に予約量（または上限）を消費扱い、安易な再試行なし。再試行は Core の retry policy と同一 budget、外部の二重課金/副作用不明時は不可。concurrency slot は別に計測し、停止を確認できるまでは解放しない。
- op_id は idempotent bookkeeping 用であって、外部 provider が exactly-once を保証するものではない。状態例: reserved → dispatch-authorized → settled / uncertain → reconciled。取消済みでも実際に発生した通信費・件数は消えない。
- grant/lease revocation: epoch/tombstone 更新を先に commit。各 Core が次の dispatch/キャッシュ read/公開決定前に**新しい** transaction で照合。通知/watch/poll は迅速な停止の補助で正本ではない。旧 epoch の結果を受け入れない。公開の線形化点は Host が最新認可を確認して応答を確定する時点と定義し、更新と同順序で評価する設計を PoC で検証。既に公開/送信決定済みの bytes は撤回できないため、以後の送信停止を可能な限り速く行い、strict な外部送信原子性は主張しない。長期 stream を採用する場合は別 Change。
- crash/lease timeout: stale instance の新規 dispatch は拒否。heartbeat 不在のみで in-flight worker 死亡、未送信、費用未発生を断定しない。OS 確認で生存/停止が判明しない場合は slot/予算を保守的に留保し operator 診断。fencing token と Core 側 broker により旧プロセスの追加利用を阻止。PID 再利用、suspend/resume、同一 host reboot も fixture 対象。
- monotonic deadline は process 内の待ち時間、永続 expiry/window は wall time と検出済み clock epoch を利用。時刻逆行・不確定な再起動では新 window/lease/grant を自動復活させず fail-closed、operator が状態を照合。日次/月次の予算 window のタイムゾーン、更新時刻と精算の跨ぎ方を採用前に固定する。

## 4. 管理 IF（既存 CLI 仮称の拡張、MCP 非公開）

| operation | typed input（候補） | output / error |
|---|---|---|
| inspect_state | scoped view | store generation、instances/health、effective budget、redacted diagnostics |
| validate_plan | immutable locks、proposal、expected generation | plan_digest、permitted/denied、quota impact、expiry |
| apply_plan | plan_digest、expected generation、明示承認 | new generation / CONFLICT, DENIED, INCOMPATIBLE |
| reserve / settle（Core 内部のみ） | op_id、lease epoch、quota vector、expected policy epoch | reservation ref / LIMIT_EXCEEDED, DEADLINE, UNAVAILABLE |
| revoke / disable | exact scope、expected generation、reason | epoch、affected instances/refs、cleanup state |
| recover / migrate | validated backup ref、schema version、revocation watermark、承認 | readonly validate/dry-run、success または fail-closed |

新アプリ error code の wire 採用は IDL 承認後。既存 IF の DENIED/POLICY_REVOKED 等との mapping を確定し、既存 MCP schema を変更しない。operator 向け診断は secret/本文を表示しない。

## 5. 復旧・監視・検証
バックアップは SQLite の対応済み consistent snapshot 方式を候補とし、artifact lock + store schema + watermark + policy revision の対応を検証する。単独の DB ファイルを WAL 稼働中にコピーして完全と見なさない。復元は停止/隔離状態で検証し、現行 revocation watermark・署名・grants・実績を確認できない場合は拡張 disabled/新規明示承認。復元によって旧 grant や使用済み予算を復活させない。秘密は別管理。RPO/RTO、full disk、writer lock、長時間 read/WAL 成長を実測。

受入: 2 Core process の同時予約で合計上限超過0、同一 op_id 二重精算0、revocation commit 後の新しい公開決定/dispatch 0、kill/timeout/crash/lock contention/clock rollback/stale backup/別 schema/破損を明示状態にする。既存 30並列/24h、default deps/schema 差分0、既存 p95/RSS/品質に対する差を計測。追加 DB 容量、I/O、lock wait、uncertain reservations、revoke propagation、復旧時間をローカル集計。新規 API 費用¥0目標、追加 disk/運用費未測定。

一次情報 (2026-12-31): [SQLite WAL](https://www.sqlite.org/wal.html)、[Transaction](https://www.sqlite.org/lang_transaction.html)、[Backup API](https://www.sqlite.org/backup.html)。公式の性質を参考にした候補であり、現在の SearchSpool 実装での動作は未確認。
