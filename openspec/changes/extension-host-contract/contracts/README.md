# P0 Author data contracts (draft 0.1.0)

[Schema](p0-draft.schema.json) は設計時の構造検証用であり、Coreの実行validator、インストールできるbundle、SDKではない。正式版の確定はH0.2/H0.4のレビュー後。Coreのみが公開IFの正本。Extensionsは固定commit/schema digest/fixtureの組を参照し独自変更しない。

## 両段階の検証
| Gate | 対象 | 結果の意味 |
|---|---|---|
| A JSON parsing | UTF-8、重複キー拒否、byte/深さ制限、遠隔ref禁止 | parser安全性。JSON Schemaで証明できない |
| B structural | schema $defs manifest/fileIndex/source/profile、閉じたobject、型、enum、配列上限 | 形が合うだけ |
| C semantic | ID所有権/重複、完全なSemVer parseとCore exact pre-release版、必須/任意grant整合、source参照、adapter/policy registry、正規化path、symlink、保持/開示・route適合 | fail closed (unknown/不一致は拒否) |
| D trust | identity/署名/全payload index (manifest/index/signature自己参照なし)、digest/trust root/revocation、配布版 | 安全性/実行権限の保証ではない |
| E operator | offline planと版/digest/scope/source/expiry/budgetを承認、有効化後も毎回照合 | Core内でのみ実効権限導出 |

P0 exact contract/schema_version 0.1.0、Core範囲は暫定的にexact (先頭=、完全なSemVer parseはsemantic)。安定版のrange交差は後段。authorに必須なのはmanifestの版情報で、他のdocumentsはbundleのschema版を継承。P0はworker fields/platforms/dependencies/config_schema_ref/未知extension fieldsを受け入れない。Source.permission_statusはauthorがunknownと宣言するだけ、取得許可や実効policy revisionはCore operatorが別レコードで保持。Profileは同一package/sourceのみ; runtimeのResolvedProfile/lock/GrantはCore生成で外部入力不可。rank presetのIDもCore allowlist。source terms_refはメタデータであり自動fetchしない。

構造上の仮上限は50結果、1MiB、30s、最大64source、256file entries（各1MiB）。bundle総サイズ/展開後総量、JSON parser depth、正規化パス、署名、完全SemVer、権限交差、source許諾、transport、保持/開示の組み合わせはPoC/semantic gateで決定する。上限が現行Coreより大きくてもoperator権限を上げない。fileIndex fixturesの危険パスは検査の必要性を表す架空値で、展開しない。

## 検証状況
[19件の架空fixture](p0-fixtures.json) のschema自体をPython jsonschema Draft202012Validator.check_schemaで検証、各$defsとroot oneOfの妥当性を照合した。8形状valid・11形状invalid、全19件が期待と一致。うち4件は構造合格でもsemantic拒否となるべきfixtureであり、**semantic gateは未実装/未試験**。signature/digestは架空、fixture.invalidとfixture-local-docsは実source/adapterではない。ネットワークやbundleの実行・展開は行っていない。Rust/MSRV/CLI/本番validator/性能/OpenSpec strictは未検証。
