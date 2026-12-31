# 提案: 外部拡張 Host Contract

## Why
検索用途や情報源ごとにCoreをfork・再ビルドするのではなく、外部の作者が独立して拡張を配布できるようにする。軽量・単一バイナリ・local-firstおよび既存の認可境界を維持する。

## What
- Coreが所有するパッケージ契約、capability registry、検証・権限・ライフサイクルを定義する。
- 既存の検索・抽出・ランキング・索引・根拠の型と連携する。まず宣言的な構成を導入、実行型は後段にする。
- ローカルファイル/公式カタログ/第三者リポジトリからの明示導入、互換性、独立した利用者の権限承認、無効化・失効・ロールバックを規定する。
- 検索クライアントには従来のMCP検索契約を提供し、拡張の管理はローカルoperator CLIに分離する。

## Scope / 非目標
これはPR #45に同梱する**独立した後続Changeの設計提案**。unified-hybrid-retrievalのR01–R18を変更せず、その実装・リリースの必須条件にしない。本Changeの実装、依存追加、ツールスキーマ変更、第三者コードの実行、クロスホスト／マルチテナント、Onion自動検索、公開marketplaceの運営は対象外。Tor ADR-0015の既存制約を維持する。

## Related
- [既存拡張の境界](../unified-hybrid-retrieval/design/extension-boundary.md)
- [Extensions PR #1](https://github.com/Lamy210/SearchSpool-Extensions/pull/1) は配布・拡張作者側の契約。Coreの安全制約を変更しない。
- [提案ADR-0017](../../../docs/adr/0017-extension-host-boundary.md)。
- [設計](design.md)、[IF契約](interface-contract.md)、[タスク](tasks.md)。

## 追加詳細化
現行CLI/MCP/SearchBackend/cacheの接点と実際の利用を [integration-sequences.md](integration-sequences.md) に規定する。P0の構造用 [draft schema / fixtures](contracts/README.md) を提示し、semantic/trust/operator gateと分離する。独立MCP入口・workerは今回の対象外のまま。

## 拡張性の追加設計
[拡張ポイント/SPI](extension-spi.md)、[合成と制限](composition-and-limits.md) に Core の拡張可能な Port、論理型、非置換の policy gate、決定的 pipeline、共有予算を定義する。既存 0.1.0 schema/digest は固定。新しい point/型/worker は個別審査。workspace を要しない [P0b 固定入口候補](profile-search-option.md) は新 Change 承認の検討事項のみであり P0a の条件ではない。本 PR では公開 IF・実装・依存を変更しない。

## 運用・開発・データ契約の詳細化
[共有状態・複数インスタンス](shared-state-and-coordination.md)、[設定管理と移行](configuration-and-migration.md)、[根拠ライフサイクル・評価](evidence-lifecycle-and-quality.md)、[SDK・適合性・配布](sdk-and-release-contract.md) を追加する。P0a は同一ホスト/OS利用者内の共有予算と失効、operator-only 設定、既存索引正本、language-neutral schema/fixture + 手動配布を最小条件とする。新 worker/SDK wrapper/市場・remote/P0b は個別承認、既存 0.1.0 と R01–R18、Tor ADR、既定ビルドの挙動は変えない。
