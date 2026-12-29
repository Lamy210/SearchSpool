# エージェント間根拠共有
要件 R07 / 依存: 認可、索引世代、参照管理。

既存[ADR-0011 single-user trust boundary](../../../../docs/adr/0011-daemon-runtime-observability.md)の単一ユーザー信頼境界を維持。複数エージェントは同一OS利用者・明示共有グループ・同一認可workspace間のみ。マルチテナントSaaSは対象外。agent_id/session_idをクライアント自己申告だけで認可に使わない。ローカル管理者が発行するスコープ付き資格情報を検証、別ユーザーへの共有なし。HTTPの既存TLS/Origin/Host/token制約を維持。既存の共通 bearer 単独では細粒度の別主体認可を保証しないため、実装前に設計レビューを通す。
SQLite正本: evidence(id, workspace, source_id, revision, generation, span, content_hash, policy_revision, expires_at, transport); bundle(id, owner_scope, label, created_at, ttl); bundle_member(bundle_id,evidence_id,order); grants(group_id,workspace,permission,policy_revision)。refは256bit乱数等の不透明識別子、所有・scope・期限・現在の認可を毎回検証。元データ同等の機密度で保存し、refだけで権限昇格しない。
同じ検索のsingleflight/キャッシュキーにworkspace、revision、policy、モデル、transport、予算・検索条件を含める。共有bundleは明示操作とし、デフォルトで全会話/調査履歴を共有しない。原文・抽出根拠だけ共有し思考過程や認証情報は保存しない。初期TTLは参照24h、bundle7日（設定可能、供給元の保持制約が短ければそれを優先）。期限切れ/取消/削除を検索結果・索引・原文から除外、物理消去はGC。復元時に古い認可を復活させない。
CLIでbundle create/list/share/revoke/export（原文exportは明示許可）。既存 read_context/context_search で参照・検索。明示的な共有や評価は読み取りMCPと別管理権限。セッション内既読はクライアントのackを根拠にし、force_fullを保証。

## 受入
二つの認可エージェントが同じ根拠を再利用、別scope・取消・期限・Tor/direct混在・推測ref・同時更新の拒否。共有による外部呼出数/トークン削減を計測。
