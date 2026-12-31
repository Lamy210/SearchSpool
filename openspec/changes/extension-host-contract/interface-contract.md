# Extension Host IF (draft 0.1.0)

これは設計用の値・メソッド名であり利用可能なAPI/CLIではない。Core所有の正本を起点にExtensions側のSDK/fixtureを生成する。MCPの外部契約とは独立。

## 1. パッケージおよび型
UTF-8 JSON Schema Draft 2020-12候補、重複キー/未知のフィールド（明示extension namespace以外）・未知enum/範囲外・remote $ref禁止。manifestは厳密に版別検証し、拡張データも既知schemaで検証する。初期契約は 0.1.0、stable 1.xまではexact match、Core version rangeのpre-releaseは明示指定。stable後はmajor不一致拒否、交差するminor/capabilityだけ選択、patch互換、未知必須機能拒否。プロトコルと package version と schema version は別管理。版の非互換は移行手順/fixture/互換表と並行サポートを別途承認する。

| record | 必須フィールド（型/制約案） |
|---|---|
| Manifest | id (publisher.name lowercase ASCII)、version (SemVer)、schema_version、contract_version (supported exact/range)、core_range、license (SPDX又は明示license file)、entry_kind (declarative/worker)、capabilities[]、required_grants[]、optional_grants[]、source_policy_ids[]、files_index_digest、publisher_identity、platforms[] (workerのみ)、config_schema_ref (任意・bundle内)、dependencies[] (P0は空のみ) |
| FileIndex | path (bundle相対・正規化)、size_bytes、sha256 (64 hex)；manifestとpayloadの全バイトをdetached signed envelopeで束ねる。自己参照digestを排除するためmanifestのfiles_index_digestはmanifest自身を除くpayload indexのhash、署名はmanifest bytes + index digestを拘束。 |
| InstalledLock | id/version/contract_version、artifact_digest (bundle bytes SHA-256)、verified_identity、trust_status、policy_revision、grant_id references、installed_at、enabled、generation；Coreのみ書込 |
| Source | source_id（publisher.name:local_id）、category、canonical_authority、approved_adapter_id、allowed_data_class、permission_status、policy_ref、license/terms_ref、retrieval/retention/disclosure、freshness、max_limits、transport_policy。operator policyが正本、拡張提案は権限ではない。 |
| Profile | id、extension_ids (locked)、source_ids、ranking_preset_id、budget_class、language/filters、policy_revision。設定は入力の絞込みのみ。 |
| Grant | grant_id、package_id/version/digest、capability、source_id、scope、expires_at、policy_revision、limits、approver、status；Core内部レコード、秘密値やgrantの捏造を許さない |
| QueryContext | request_id、generation、profile_id、bounded_query（分類済み、必要最小限）、source_ids、language、filters (allowlisted)、limit、remaining_budget、deadline_ms (Core monotonicからの残時間)、cancel_token (opaque) |
| Candidate | candidate_id (local opaque)、source_id、locator (許可済み参照)、title、snippet (上限あり)、source_revision (unknown可)、observed_at、score_hint (finite 0..1可)、proposed_metadata、content_class。勝手なURL fetchは不可。 |
| Evidence | evidence_ref (Core発行)、source_id、revision/content_hash、location/transport/fetched_at、expiry/retention/disclosure、verification_state/confidence、origin_extension/version/digest、policy_revision、untrusted=true、citation_status。欠落はunknown/partial、ポリシー不明なら利用不可。 |
| Analysis | input_evidence_refs、kind（承認済みenum）、bounded_text/structured_findings、confidence/limitations、source_refs。提案された防御チェック等は未検証とラベル、実行指示なし。 |
| Result | request_id、status (complete/partial/unavailable)、items[] (typed)、warnings[]、usage (Core measured)、contract_version。権限拒否/不正出力はitemとせずerror/degraded。 |

内部参照はworker/extension namespaceに束縛、別request/workspace/sourceのrefをコピーしても使えない。期限・revocation照合を結果合成時にも実施。manifestのconfig_schema_refは入力UI生成の将来候補であり、ファイルやsecretの取得権限は与えない。

## 2. Capability（初期閉じたレジストリ）
| capability | 入力→出力 | P0/P1 | 強制条件 |
|---|---|---|---|
| profile.select | profile → bounded plan hint | P0 | operator選択済みsourceのみ |
| source.declare | source metadata → proposed catalog record | P0 | source許諾はCore別管理 |
| provider.search | QueryContext → Candidate[] | P0: Core内approved adapter、P1: worker候補 | 認可済み公開/許諾済み情報源のみ、機密送信なし、Core broker |
| extractor.transform | bounded document text/opaque read ref → chunks | P1 | 非実行、input cap、content class、許可済み形式 |
| analyzer.annotate | Evidence[] → Analysis[] | P1 | read-only、ref・根拠必須 |
| evaluator.score | 固定評価fixture → score report | P1 offline | 実運用ランキングは別承認 |
| rank.preset | 許容パラメータ → rank hint | P0 | Core bounds, evaluation gate |

config-onlyでは任意HTTPテンプレート・script/regexの任意実行・任意endpoint/認証ヘッダ/シェル・install hooksは禁止。既存の審査済みadapterと引数allowlistへの参照に限る。新しいプロトコル/能力はCoreのChangeが必要。P1外部workerは候補で、必須権限が隔離で満たせない場合fail-closed。

## 3. P1 Worker IPC候補
JSON-RPC 2.0、stdio専用pipe、UTF-8 newline framing・1 message 1 line、stdoutはprotocol only、stderrはredacted log。batch/unsolicited request/notificationは初期禁止（Core cancel通知と、active requestに対応する後段broker.readのみ例外）。1 worker 1 active requestを初期値、message cap 1MiB、deadline 30s、結果50件、stderr cap 64KiBはPoC用仮値、Coreがより小さく設定可能。未受理bytesも予算に算入、長過ぎるlineはbounded読み取りで切断。IDLとfixtureは実装前に固定。

| method (方向) | params | result |
|---|---|---|
| initialize (Core→worker) | contract候補, id/version/digest, session_nonce, declared_grants(max bounds) | supported_contract, capabilities, nonce echo |
| search (Core→worker) | QueryContext | Result<Candidate> |
| extract (Core→worker) | QueryContext, bounded content, allowed format | Result<Chunk> |
| analyze (Core→worker) | QueryContext, minimal Evidence refs/approved data | Result<Analysis> |
| evaluate (Core→worker) | fixture id, bounded inputs | Result<ScoreReport> |
| broker.read (worker→Core, 後段のみ) | active request_id, opaque source/data ref, approved operation, bounded arguments | validated bounded data or typed error |
| cancel (Core→worker notification) | request_id | no response; Core enforces deadline/process kill |
| shutdown (Core→worker) | session_nonce | ack; timeoutで終了 |

Core-owned endpointはP1の限定read-only brokerのみ。workerから arbitrary URL、credential、MCP tool name、command、DB pathは受付不可。brokerは任意のproxyではなくapproved adapterの許可した操作だけ。spawn後のnonceはセッション相関であって署名/隔離の代替ではない。handshake failure/duplicate ids/out-of-order result/cancel後のresultを拒否。JSON-RPC standard error (-32700/-32600/-32601/-32602/-32603) とアプリerror data.kind: INCOMPATIBLE, DENIED, POLICY_REVOKED, LIMIT_EXCEEDED, DEADLINE, CANCELLED, SOURCE_UNAVAILABLE, INVALID_EVIDENCE, WORKER_FAILED, QUARANTINED。エラーdetailはredacted、retryable=trueでも同予算内でoperator policyが許可した場合のみ。

## 4. Operator CLI / MCP
仮称: extensions discover, inspect, verify, install --file, grant, enable, disable, update, rollback, remove, list, doctor; profiles list, inspect, validate; 起動時 --profile <id>。discoverは明示指定catalog/ローカル一覧、通常検索はネットでパッケージを探さない。verify/installはdry-run plan、差分権限を提示→明示承認; --yesによる権限自動昇格は禁止。全管理操作は同一OS利用者の保護された状態領域のみ、MCPから呼べない。MCPは従来の検索/読み取りtoolを呼ぶだけ、profile metadata/digestを許容される既存根拠/診断領域で表現（実際の応答schema変更が必要なら別review）。拡張無効時は既存tools/list、schema、挙動を維持する。

## 5. 互換性検証
P0入力schemaと期待値を正本fixtureへ。same digest/cross-version/duplicate id/unknown grant/permission revocation/device failureを必ず試験。P1は実装前にfuzz、framing、sandbox、cancel、IPC conformance、OS別ネットワーク遮断を検証。公開SDKはlanguage-neutral schema + fixturesから開始し、Rust/Python/TypeScriptの便利wrapperは需要に応じ任意、Core再ビルド不要。

## 6. P0 author schema / 具体的な利用契約
[contracts/README.md](contracts/README.md) に形状とsemantic/trust/operatorゲートを分離した草案、[p0-draft.schema.json](contracts/p0-draft.schema.json) にmanifest/fileIndex/source/profileを追加。P0入力ではworker用fieldsと任意extension namespaceは未対応。Sourceのpermission_statusは作者がunknownのみ提示でき、profile.policy_revisionとlocked extension digestはCore内部ResolvedProfileが導出する（author schemaには含めない）。P0 Core版はexact match、安定版range/新型は独立承認。ここまでの広い型表は概念/後段も含むため、P0のshapeは当該schema、semantic判定は本契約と[接続・運用契約](integration-sequences.md)を正とする。4件のsemantic拒否fixtureは未実行。P0 author schemaは実行可能SDKではない。

## 7. 追加 SPI の扱い
[extension-spi.md](extension-spi.md) の論理型/point catalog は次版の設計案で、0.1.0 の author schema/IPC に field や enum を追加するものではない。Host API、SPI、MCP を別版に管理し、新 point ごとに schema digest・capability・merge/bounds・適合試験を承認する。[合成規則](composition-and-limits.md) を次版の入力とする。[P0b](profile-search-option.md) は別 Change の tool 候補のみ。

## 8. 追加の運用 IF
[共有状態](shared-state-and-coordination.md) の HostState、InstanceLease、Reservation、Revocation および [設定](configuration-and-migration.md) の ConfigDiff/ResolvedConfig/MigrationPlan は Core-only 内部論理型。author schema 0.1.0/公式 IPC wire とは区別する。[根拠](evidence-lifecycle-and-quality.md) と [SDK/diagnostics](sdk-and-release-contract.md) の次版候補は個別 IDL・仕様承認まで利用不可。現行 P0a で config_schema_ref/任意 config/worker は未対応。
