# SearchSpool（日本語版）

[English](README.md)

Rust製の高速・軽量・ローカルファーストなWeb検索/取得MCPサーバー（単一静的バイナリ、Node/Pythonランタイム不要、有料API必須なし）。

コーディングエージェント向けに、生HTMLダンプではなくトークン予算付きのコンパクトな検索結果と、クエリ関連箇所だけを返します。並列エージェントの同一リクエストを集約（singleflight）し、検索・本文をローカルにキャッシュします（SQLite WAL + FTS5、zstd圧縮）。

- ツール: `web_search` / `batch_search` / `web_fetch` / `cache_stats`（ツール定義は合計約2.5k文字と最小限）
- バックエンド（交換可能・出典保持）: 自前運用の **SearXNG** → **Brave Search API**（任意キー）→ 実験的なDuckDuckGo HTMLフォールバック（**明示オプトインのみ**、ToS上グレーでブロックも多い。2026-12-10の実測でもブロックされた）
- ランキング: RRF融合＋権威/バージョン/言語シグナル＋SimHash/Jaccard近重複排除＋MMR多様化
- 本文抽出: Readability系カスケード（dom_smoothie＋セマンティック候補＋JSON-LD救済）、コード・表を保持しトークン予算で関連箇所を選択

実測（macOS ARM64, release）: バイナリ11MB / アイドルRSS約10MB / ローカルキャッシュ検索P95 <0.01ms / ベンチfixtureで生HTML比トークン約97%削減。詳細は `docs/benchmark.md`（英語）。

## ビルドと設定

```sh
cargo build --release
SEARCHSPOOL_SEARXNG_URL=http://127.0.0.1:8888   # 自前のSearXNG（JSON有効化が必要）
# または SEARCHSPOOL_BRAVE_API_KEY=... / SEARCHSPOOL_ALLOW_UNOFFICIAL_SCRAPE=1
```

MCPクライアント設定例（OpenCode v2形式）:

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": { "servers": { "searchspool": {
    "type": "local",
    "command": ["searchspool"],
    "environment": { "SEARCHSPOOL_SEARXNG_URL": "http://127.0.0.1:8888" }
  } } }
}
```

検証済みのツール対応・実測値・失敗時挙動は [`docs/mcp-integration.md`](docs/mcp-integration.md) を参照。

CLI: `searchspool search <query>` / `fetch <url> --query ...` / `bench` / `cache-stats`

安全性の既定値（SSRF対策、robots.txt、プロンプトインジェクション対策ラベリング、テレメトリ無効）は `docs/security.md` と `SECURITY.md` を参照。

ライセンス: MIT OR Apache-2.0。設計ドキュメントは主に英語、設計/OpenSpecは日本語でも可（`docs/` 参照）。
