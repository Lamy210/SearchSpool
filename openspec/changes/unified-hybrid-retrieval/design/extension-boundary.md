# 拡張機構と外部パッケージの境界（後続 Change 提案）

## 目的とスコープ
本 Change の R01–R18 を変更せず、将来の用途別検索拡張に備える。実装・依存追加・新規 MCP ツール公開は本 Change の対象外。外部パッケージは [Lamy210/SearchSpool-Extensions](https://github.com/Lamy210/SearchSpool-Extensions) で管理する。設計Draft PRは [SearchSpool-Extensions #1](https://github.com/Lamy210/SearchSpool-Extensions/pull/1)。

## 責務
- Core: 検索計画、認可、予算、根拠、索引、ランキング、互換性、SDK 契約。
- Extensions: 情報源定義、検索プロファイル、Provider、Extractor、Analyzer、評価データ。初期候補は開発者、学術、セキュリティ研究（公開技術資料、許諾済み CTI・Onion 資料）。
- Transport と Policy の実効権限は Core が管理し、拡張による緩和を禁止する。既存 Tor 非目標の変更は別 Change と ADR で承認する。

## 後続設計の契約候補
宣言的 manifest（ID、版、対応 API 版、能力、必要権限、情報源許諾、hash）、型付き要求・応答、出典・取得時刻・検証状態、期限・キャンセル・容量上限、明示的有効化、互換性検査、無効化・ロールバック。設定のみの拡張を優先し、任意外部プロセスは R08 の隔離方針を再利用する。外部プロセス自体は隔離境界ではない。WASM、リモート実行、配布署名方式は別途評価する。

## セキュリティ
既定無効、権限の最小化、未知の能力は拒否、未承認通信禁止、機密 workspace の外部送信禁止、外部コンテンツを命令として扱わない。高リスク資料は許諾済みの防御研究用テキスト・メタデータに限定し、隔離ワーカーから検査済み根拠のみ返す。既存単一ホスト・単一利用者境界を維持し、リモートワーカーは別 Change で扱う。

## 後続 Change の受入条件案
- 拡張未導入時は既存ビルド・MCP・検索品質を維持する。
- 未対応 API 版、権限超過、破損パッケージを拒否する。
- プロファイルは承認済み能力のみを選択し、認可を変更しない。
- 拡張停止・タイムアウト時も既存検索を継続し、欠測を明示する。
- 取得元・許諾・保持期限・根拠を追跡できる。

## 次アクション
別リポジトリの [extension-framework](https://github.com/Lamy210/SearchSpool-Extensions/tree/docs/extension-framework-design/openspec/changes/extension-framework) で SDK、manifest、プロファイル、配布、隔離、評価を設計し、専門パッケージを管理する。R08/R10/R11/R12 との重複、ライセンス、MSRV、性能、OpenSpec strict 検証を実装承認前に確認する。本文は設計上の考慮事項であり、既存要件数・タスク数を変更しない。

## 詳細化（後続の独立OpenSpec）
Core契約の正本を [extension-host-contract](../../extension-host-contract/proposal.md) に分離した。HC-01–HC-12、[IF](../../extension-host-contract/interface-contract.md)、依存タスクを定義し、Extensions側PR #1のEX契約と対応させる。P0は設定（source/profile/approved adapter）のみ、P1の外部workerは独立ゲート。第三者独立配布、operator CLI、grant/digest、版管理・署名・失効・復旧、MCP公開範囲を追加検討する。R01–R18の既存計画やリリースをこの後続Changeに依存させない。

## 拡張ポイントの追加考慮
後続独立 Change の [SPI/パターン](../../extension-host-contract/extension-spi.md) と [合成・限界](../../extension-host-contract/composition-and-limits.md) を参照。Coreの内部 trait/型と公開 SPI は区別、既存約束の変換点でのみ接続する。新しい capability は版付きで追加し、権限/予算/根拠 gate を置換不可とする。workspace 非依存の [専門検索入口候補](../../extension-host-contract/profile-search-option.md) は別 Change に委譲する。この追加設計は本 Change の R01–R18 や 33タスクを変更しない。

## 運用と開発の追加考慮 (2026-12-31)
後続 Host 契約で [共有状態・予算/失効](../../extension-host-contract/shared-state-and-coordination.md)、[設定/移行](../../extension-host-contract/configuration-and-migration.md)、[根拠の保持/失効](../../extension-host-contract/evidence-lifecycle-and-quality.md)、[SDK/配布](../../extension-host-contract/sdk-and-release-contract.md) を独立設計。本 Change の R06/R07/R10–R12 等を再利用し、索引/認可の正本を二重にしない。既存 R01–R18 の実装・リリースを公開 SDK、multi-instance 拡張、追加 worker に依存させない。
