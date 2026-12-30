# ADR-0017: 設定型優先の外部拡張契約
Status: proposed. Date: 2026-12-30.

## Context
[ADR-0016](0016-optional-native-retrieval-workers.md) の任意ローカルworkerと軽量デフォルトを維持しながら、用途固有の情報源・プロファイルを独立したパッケージとして配布したい。既存[ADR-0012](0012-registry-backends-golden.md) のSearchBackend/公式registry/評価、[ADR-0013](0013-release-provenance.md) のCoreリリース由来と別に、第三者bundleの信頼性・権限契約が必要。

## Proposed decision
- Coreが公開IF、認可・通信・予算、索引・Evidenceを所有する。Extensionsは公式サンプルと任意カタログを保持する。非公式のローカルbundleにも同じ検証を適用する。
- 宣言型を先行。任意Cargo feature候補としdefault=[]を維持。MCP Web4ツール/新規統合検索の公開条件は変更せず、管理はoperator CLIへ分離。profileが権限を付与することはない。
- 版付きJSON Schema、固定digest、署名identity、権限再承認、失効/復旧条件を定義する。署名/validatorの依存・MSRV・OS互換はPoCで選定し、署名方式は現行Coreのrelease provenanceとは別途検証する。
- worker IPCはR08との共有が成立する場合に限定、実効OS隔離のPoCが必須。native dynamic load、任意script、MCP tool注入は採用しない。WASM/remote/update基盤は別審査。
- [Tor ADR-0015](0015-tor-transport.md) と既存単一OS利用者/単一ホスト境界を維持する。自動Onion検索は非目標。

## Alternatives
Coreへの静的追加は簡単だが第三者独立配布・依存増に不利。native pluginはCoreと同権限になり障害/ABIの問題。WASMやremoteの初期必須化は依存、実効隔離、通信、コストを拡大するため見送る。

## Consequences
Coreの契約維持、trust root、失効とindex/ref遮断、テスト・移行支援が保守コストとなる。P0の適合試験、既存回帰、独立レビューに合格できない場合は導入しない。P1未採用でもP0は成立。既存仕様は変更せず、実装承認前の提案に留める。

詳細: [extension-host-contract](../../openspec/changes/extension-host-contract/proposal.md) / [IF](../../openspec/changes/extension-host-contract/interface-contract.md)。

## Proposed refinement (追加提案)
[公開 SPI と拡張ポイント](../../openspec/changes/extension-host-contract/extension-spi.md)、[制約付き合成/予算](../../openspec/changes/extension-host-contract/composition-and-limits.md) により、既存 Core Port と公開 wire 契約を分離し、operator の型付き composition と Host policy gate を固定する。0.1.0 fixed schema を上書きしない。workspace 非依存の専門検索入口は [P0b 候補](../../openspec/changes/extension-host-contract/profile-search-option.md) として独立審査、default/Web-only の surface と R01–R18 は維持する。

## Proposed refinement (2026-12-31)
[共有状態](../../openspec/changes/extension-host-contract/shared-state-and-coordination.md) では同一ホストの local transactional store (既存 SQLite 再利用候補) を優先し、multi-process の budget/grant/revocation に正本と generation fence を設ける。実際の安全性・性能・既存 budget 接続が成立しない場合は該当 multi-instance 拡張を無効とし、coordinator に変更するなら別 ADR。default daemon/remote/別 DB 正本追加を要求しない。また [設定移行](../../openspec/changes/extension-host-contract/configuration-and-migration.md)、[根拠ライフサイクル](../../openspec/changes/extension-host-contract/evidence-lifecycle-and-quality.md)、[SDK/供給網](../../openspec/changes/extension-host-contract/sdk-and-release-contract.md) の内部契約を分離。0.1.0 author schema は固定、全候補が未実装。
