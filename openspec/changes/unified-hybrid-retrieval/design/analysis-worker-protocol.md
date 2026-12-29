# 任意解析ワーカー・配布
要件 R08 / 依存: workspace、資源・セキュリティ制御。

CoreはRust/既存MCPのまま、解析/重い推論/高度な文書抽出を別プロセスに分離。ワーカーは管理CLIの明示登録・固定バージョン・ハッシュ・署名/配布元確認。自動インストール、未知plugin、任意コマンド指定、ネットワーク常時接続は禁止。TS Compiler API, Rust analyzer, Dart analyzer, Docling等を候補にするが、Python/Node/SDKはその任意機能だけに必要でコアの必須依存としない。既存roadmapの重量MLコア除外を維持。
IPC候補はstdio JSON Lines（専用子プロセス、stdoutはプロトコルのみ・stderrログ）またはローカル認証ソケット。v1 handshake(protocol_major/minor, worker_kind, version, languages, capabilities, limits); request(id, op, workspace_handle, snapshot_manifest, deadline_remaining_ms, settings_digest); response(id, status, provenance, results, partial, diagnostics_codes)。op allowlist analyze_symbols/analyze_flow/extract_doc/embed/rerank/cancel/health、入力・出力スキーマ厳格検証、1メッセージ8MiB、最大応答件数・総量上限、未知major拒否。stdoutに秘密を残さず、期限超過時cancel→grace→プロセスツリー停止。異常終了はbackoff、2回連続失敗で停止する暫定値。
OS境界: 認可snapshotのみread-only mount、専用temp/data、環境変数allowlist、ネットワーク拒否、CPU/RSS/FD/disk/子プロセス上限。LinuxはOS isolation/コンテナ、macOSは実効的isolatorをPoCで選定。単なる子プロセスをsandboxとみなさない。隔離保証ができない環境では未信頼repoの高権限解析を無効にする。TS plugin、package scripts、cargo build.rs/proc-macro、外部リンク・Office macroを自動実行しない。依存解決不足はunknown。応答は出典span/manifestと照合し、未解析の型を捏造しない。
配布: coreと独立したworker manifest/SBOM、OS/arch別artifact、明示インストール/アンインストール/rollback。プロトコル互換性テスト、依存ライセンス・MSRV・audit。モデル推論の場合remote code無効。

## 受入
worker未導入でWeb/lexical正常、互換major違い、巨大/不正JSON、期限超過、crash、CPU/メモリ枯渇、外部通信・root越境拒否、子プロセス停止を確認。
