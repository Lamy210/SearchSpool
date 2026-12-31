# セキュリティ・障害設計
要件 R11 / 全フェーズのリリースゲート。
資産: 原文、埋め込み、索引、Git履歴、モデル、根拠ref、評価、資格情報。信頼境界: OSユーザー、登録workspace、共有agent scope、IPC、外部Web、モデル取得。既存[ADR-0006 transports security](../../../../docs/adr/0006-transports-security-posture.md)/[ADR-0009 fetch identity](../../../../docs/adr/0009-fetch-identity-policy-budget.md)/[ADR-0010 policy propagation](../../../../docs/adr/0010-policy-propagation-robots-rfc304.md)/[ADR-0011 single-user trust boundary](../../../../docs/adr/0011-daemon-runtime-observability.md)/[ADR-0015 Tor transport](../../../../docs/adr/0015-tor-transport.md)を維持。マルチテナント隔離は非目標。認証できないscopeでは拒否し、監査ログは個人情報や本文を記録しない。
| 脅威 | 防止 | 試験 |
|---|---|---|
| root越境・TOCTOU | open時descriptor相対/リンク非追跡、認可再検証、未対応は安全側拒否 | symlink入替、..、case差、hardlink方針 |
| 秘密索引化 | deny既定、明示root、除外・削除、履歴にも適用 | .env/key/認可取消 |
| 文書・Git・worker実行 | sandbox、macro/hooks/plugin/build script禁止、archive上限、タイムアウト | zip bomb、悪性fixture、子プロセス |
| injection・索引汚染 | 全取得データをuntrusted表示、命令実行しない、出典とスコアを分離 | 悪性コメント/文書 |
| scope漏洩 | policy fingerprint、scope separation、返却直前認可、ref期限 | 交差workspace/古い世代/推測ref |
| 供給網 | digest/署名/固定version、SBOM、audit、model remote code禁止 | 不正hash・downgrade |
| 外部送信 | default local-only、明示公開クエリ、既存SSRF/robots/Tor fail-closed | DNS/redirect、機密canary、offline |
| DoS・中断 | 予約、bounded queue、disk/CPU/RAM、期限・取消、部分結果 | disk full、worker crash、30並列 |
格納権限はowner-onlyを基本、OS暗号化の利用を推奨（独自暗号を作らない）。物理消去と論理失効を区別。新しい権限が適用されるまで検索を停止するfail closed。hardlink含むroot内の機密混入は完全に自動検出できないため信頼済みroot限定とdenyルール、人間確認。バックアップはcatalog/policy/評価/必要bundle、索引再構築。復元時に現在の認可とTTLを再確認。Webキャッシュ保持条件を継承。
監視: stage latency, error_class, queue, RSS/disk, hit/degraded, worker restart, policy denial, budget exhaustion の低cardinality集計。文字列query、token、本文、絶対path、URLをmetricsへ出さない。24h soak、欠損/破損復元、kill/cancel、旧世代掃除を試す。重大な認可違反・直接通信漏れ・予算超過はリリースブロッカー。
