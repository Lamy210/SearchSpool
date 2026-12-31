## ADDED Requirements

### Requirement: HC-01 契約・互換性
Coreは（SHALL）版付きmanifestを厳格検証し、未対応・未宣言能力・未知必須フィールドを拒否する。
#### Scenario: 未知契約
- **WHEN** manifestまたはhandshakeの契約が未対応
- **THEN** 有効化せず理由を返しCoreを継続する。

### Requirement: HC-02 パッケージ検証
Coreは（SHALL）発行者identity、固定版、digest、署名、全ファイル・取り込み上限を検証する。
#### Scenario: 改ざん・衝突
- **WHEN** 同じid/versionに異なるdigest、署名不一致または危険パスがある
- **THEN** stagingを破棄し既存lockを保持する。

### Requirement: HC-03 権限の交差
Coreは（SHALL）grantを版・digest・scope・source・期限に束縛し、実効権限の交差を全操作と結果公開に適用する。
#### Scenario: profileによる昇格
- **WHEN** profileまたはworkerが未許可権限を要求する
- **THEN** 送信・処理・根拠公開を拒否しredacted監査を記録する。

### Requirement: HC-04 宣言的Profile
Coreは（SHALL）設定拡張を先行し、既存approved adapterと許可されたranking設定に限定する。
#### Scenario: 任意実行
- **WHEN** manifestがscriptや任意URL・shellを要求する
- **THEN** 拒否し何も実行しない。

### Requirement: HC-05 検索・根拠連携
Coreは（SHALL）既存検索計画・索引・rank・根拠・予算を再利用し、拡張出力は未信頼として検証する。
#### Scenario: 偽根拠
- **WHEN** Candidateが未承認source又は欠落/偽造provenanceを返す
- **THEN** 許可されない候補・refを公開せずpartialを示す。

### Requirement: HC-06 導入・更新・復旧
Coreは（SHALL）ローカルoperator管理によるdry-run、明示導入、enable/disable、原子的update、承認済み版へのrollbackを提供する。
#### Scenario: 更新失敗
- **WHEN** 新bundleが不正・未承認またはstaging失敗
- **THEN** 有効な旧世代を維持し新権限を付与しない。

### Requirement: HC-07 失効と停止
Coreは（SHALL）失効時にin-flightを停止し許可されないキャッシュ/索引/refのアクセスを遮断する。
#### Scenario: 検索中の失効
- **WHEN** grantが検索中に失効する
- **THEN** 遅延結果を廃棄し旧refを返さない。

### Requirement: HC-08 任意隔離Worker
P1採用時Coreは（SHALL）能力交渉、型付きIPC、OS隔離、deadline/cancel、message/CPU/RAM/disk/queue制限を強制する。
#### Scenario: 隔離不能・異常終了
- **WHEN** 必要隔離が成立しない又はworkerがtimeout/crashする
- **THEN** workerを拒否又は終了し既存検索を維持する。

### Requirement: HC-09 通信とデータ保持
Coreは（SHALL）既存Tor/SSRF/robots/許諾/保持/開示制約を維持し、直接通信や機密外部送信を許可しない。
#### Scenario: Tor又は許諾不備
- **WHEN** Tor必須経路が停止又はsource許諾がunknown
- **THEN** 取得を拒否し直結や別IPに切り替えず、非目標の自動Onion検索は有効化しない。

### Requirement: HC-10 既存MCP互換
Coreは（SHALL）拡張なし・Web専用時のMCP/デフォルト依存/検索契約を維持し、拡張による任意tool登録を禁止する。
#### Scenario: 第三者ツール注入
- **WHEN** 拡張がMCP toolやpromptを独自登録しようとする
- **THEN** 公開せず既存tools/list/schemaを保つ。

### Requirement: HC-11 評価・配布ゲート
Coreは（SHALL）固定fixture、全失敗計測、セキュリティ・品質・資源回帰と独立レビューをリリース前に要求する。
#### Scenario: 評価未達
- **WHEN** セキュリティ漏洩または既存品質回帰がある
- **THEN** リリース/ランキング昇格を保留する。

### Requirement: HC-12 第三者相互運用
Coreは（SHALL）公式・第三者同一IF/検証を適用し、独立配布・管理とcapability制約を保証する。
#### Scenario: 非公式拡張
- **WHEN** 第三者の有効署名・互換bundleをローカルoperatorが選ぶ
- **THEN** 公式と同一検証・承認を経た場合のみ利用でき、Core再ビルドを要求しない。

### Requirement: HC-13 構造と意味の分離
Coreは（SHALL）版別閉じたauthor schemaに加え、意味・trust・operator審査を独立して実施し、shape合格で実効権限を付与してはならない。
#### Scenario: 形状合格でも不許可
- **WHEN** schema合格のsourceに未登録adapter又は他package参照が含まれる
- **THEN** semantic gateで拒否し通信も権限付与も行わない。

#### Scenario: 重複キー
- **WHEN** JSONに重複キー又は制限を超える深さ・総量が存在する
- **THEN** 構造検証前に拒否する。

### Requirement: HC-14 再現可能なprofile解決
Coreは（SHALL）作者profileの自己package境界、operatorのみの複数lock合成、完全修飾ID、明示rank選択、予算上限を決定的に解決する。
#### Scenario: 競合するpreset
- **WHEN** operator合成profileに異なるrank presetが暗黙指定される
- **THEN** activateを拒否して選択を求める。

#### Scenario: 未承認任意source
- **WHEN** 任意sourceだけが許可不足で必須条件が成立する
- **THEN** 許可済みsourceのみで実行しpartialと理由を明示する。

### Requirement: HC-15 世代・キャッシュ隔離
Coreは（SHALL）profile fingerprintとauthoritative policy revision・generationによって検索cache/SingleFlight/ref/索引境界を分離し、revocation後の応答を公開しない。
#### Scenario: 同一query異profile
- **WHEN** 2つのprofileが同じqueryで異なるsource policyを持つ
- **THEN** 異なるfingerprintで共用・誤返却を拒否する。

#### Scenario: 期限切れcache
- **WHEN** source権限が失効した旧cacheをreadする
- **THEN** 旧内容を返さず既存policy判定を再実施する。

### Requirement: HC-16 運用時の明示選択
Coreは（SHALL）operatorが利用可能なprofile plan/拒否理由/有効版をdry-runで確認し、MCP外で起動profileを選べるようにする。未対応の専門検索を黙って別経路へ変更しない。
#### Scenario: Web専用profile
- **WHEN** Web専用instanceに専門profileが明示指定される
- **THEN** 使用不能を診断し既存Web検索を専門検索の代用にしない。

#### Scenario: 全source停止
- **WHEN** 選択profileの全sourceが不許可又は利用不可になる
- **THEN** unavailableを通知し正常0件と区別する。

### Requirement: HC-17 型付き拡張ポイント
Core は（SHALL）Host 所有の版付き point registry と公開 SPI を内部 API/ABI/MCP から分離し、承認済み型・段階・capability・cardinality・合成法・限界のみを露出する。固定 policy gate の置換を許してはならない。
#### Scenario: 任意拡張点
- **WHEN** 作者が未登録 point または Host gate の置換を宣言する
- **THEN** 新しい point を自動登録せず拒否し通信や実行を行わない。

#### Scenario: 旧版契約維持
- **WHEN** 新 SPI 候補が設計又は承認される
- **THEN** 0.1.0 schema/fixture digest を上書きせず旧版を独立判定し、未対応必須 point を拒否する。

### Requirement: HC-18 決定的な合成
Core は（SHALL）operator の明示 plan を型、版、固定 lock、必須/任意、edge、cardinality、上限で検証し、同一入力から決定的 ResolvedPlan を生成する。これは追加 SPI 実装時の要求であり P0a author data を変えない。
#### Scenario: 無効な合成
- **WHEN** cycle、型不整合、単一 slot 競合、必須 point 欠落のいずれかがある
- **THEN** activate を拒否し旧有効 snapshot を保持する。

#### Scenario: 順序再現
- **WHEN** 等価な plan を異なる順序で列挙し明示順が等しい
- **THEN** 同じ normalized plan digest と合成順を解決する。

### Requirement: HC-19 共有資源制限
Core は（SHALL）request/profile/source/host の実効権限・limit を交差し、共有 budget reservation と deadline/cancel で全枝を制御する。worker 自己申告で実績を上書きしない。
#### Scenario: 複数拡張の予算超過
- **WHEN** 並列 stage が残予算総量を超える処理を要求する
- **THEN** 上限を越える枝を開始せず、取消や障害で reservation を回収する。

#### Scenario: 任意 stage 停止
- **WHEN** optional stage が timeout または crash する
- **THEN** 対象を停止して許可済み独立枝のみ partial と理由付きで返し、必須 stage の失敗と区別する。

### Requirement: HC-20 提案と正本の分離
Core は（SHALL）拡張が返す metadata、query/rank/filter/format hint を未信頼提案として再検証し、権限、正本 Evidence、出典、必須 filter を変更させない。新 hint 種別の実装は point 個別レビューを条件とする。
#### Scenario: 正本上書き
- **WHEN** stage が別 request ref、出典の上書き、範囲外スコア又は許可外 source を提案する
- **THEN** その提案を破棄し、Core 正本と許可集合を維持する。

### Requirement: HC-21 独立した入口の審査
Core は（SHALL）workspace 非依存の profile 専用入口を実装する場合に独立 Change、明示 feature/instance opt-in、固定 Host tool schema と公開 source 限定認可を要求する。P0a、HC-16、R18 の現行公開規則は変えない。
#### Scenario: P0b 未承認又は無効
- **WHEN** P0b が未承認又は feature が無効、又は従来 Web-only build である
- **THEN** 新 tool を公開せず HC-16 および既存 tools/list/schema を維持する。

#### Scenario: P0b 承認後の範囲外要求
- **WHEN** 将来の承認済み P0b instance に allowlist 外 profile 又は workspace/任意 URL/権限拡大入力を送る
- **THEN** 拒否して未承認経路や既存検索へ黙って fallback しない。

### Requirement: HC-22 段階別の評価と無効化
Core は（SHALL）追加 SPI point と合成契約の互換性・正負 fixture・性能/品質/権限評価を独立した採用ゲートにし、新 point を既定無効として提供する。
#### Scenario: point 評価未達
- **WHEN** 追加 point の安全性/互換性/評価が不成立である
- **THEN** 当該 point を提供せず P0a/元の unified-retrieval を利用可能に保つ。

### Requirement: HC-23 同一ホスト協調状態
Core は（SHALL）拡張有効インスタンス間で共有する state/generation、grant/失効、実効予算の正本を決め、独立プロセスごとの上限重複を禁止する。既存 Web budget との接続又は安全な分割が検証できない場合は該当拡張を無効化する。
#### Scenario: 並行インスタンス
- **WHEN** 二つの Core process が同じ共有 budget を予約する
- **THEN** 全対象 bucket の合計予約/実績が上限を超えず、失敗側は明示診断を返す。

#### Scenario: 状態正本の破損
- **WHEN** store が破損又は schema/lease protocol 非互換である
- **THEN** 新しい独立 store で権限/予算を復活させず該当拡張を停止する。

### Requirement: HC-24 予約・精算・失効の一貫性
Core は（SHALL）operation ID/lease/epoch に基づく原子的 reservation と精算、dispatch/公開決定前の最新認可確認を強制し、crash/通信不明時に予算を不正に返却しない。
#### Scenario: 通信後の crash
- **WHEN** dispatch の発生有無を確定できない process が終了する
- **THEN** 予約を保守的に精算又は留保し、未確認の外部操作を自動再試行しない。

#### Scenario: 別インスタンスによる失効
- **WHEN** operator が grant を失効し共有 epoch を commit した後に別 Core が新規 dispatch 又は公開を決定する
- **THEN** その決定を拒否し旧結果を新たに公開しない。既に送信済み bytes を撤回可能と主張しない。

### Requirement: HC-25 設定の型・優先順位
Core は（SHALL）author 0.1.0 schema と operator/internal/次版設定を分離し、field 別の default/merge/単位/権限交差・resolved config を明示し、任意 override を拒否する。
#### Scenario: 既定値と無効設定
- **WHEN** nullable でない設定に null、互換 schema 外の field、又は未知必須値がある
- **THEN** 権限や無制限値に変換せず拒否し、missing default は承認済み規則でのみ解決する。

#### Scenario: 設定競合と digest
- **WHEN** 同値設定を異なる列挙順で解決する（順序意味のある field は同一順）
- **THEN** 承認された正規化方式で同じ config/plan digest と effective values を生成する。旧 artifact digest は変更しない。

### Requirement: HC-26 更新・移行・復元の保護
Core は（SHALL）dry-run+expected generation による atomic apply、権限/予算差分と再承認、store/schema migration の保護、現在の失効情報を維持した rollback/restore を提供する。
#### Scenario: 古い dry-run 又は backup
- **WHEN** dry-run 後に generation が変わる、又は backup の revocation watermark/使用済み予算が現行と照合不能である
- **THEN** stale apply/自動復元有効化を拒否し operator の再検証を要求する。

#### Scenario: migration の失敗
- **WHEN** 非互換な migration 又は disk full が発生する
- **THEN** 未完成状態を公開せず安全な停止または失効していない旧 snapshot を再検証する。

### Requirement: HC-27 根拠の派生と保持
Core は（SHALL）情報源の取得/保持/開示許可と freshness を区別し、根拠と変換の親 ref/版/出典/設定/制約を追跡し、派生データの開示範囲を許可の交差に限定する。
#### Scenario: 派生元の失効
- **WHEN** 派生データの必要な親根拠が失効する
- **THEN** 派生/cache/index/ref を論理遮断し承認済み独立出典で再評価するまで公開しない。

#### Scenario: 鮮度と取得不可
- **WHEN** 根拠が stale だが閲覧許可は有効である、又は source 許諾が失効する
- **THEN** 前者は許可条件付き表示、後者は表示拒否として区別し別経路へ自動変更しない。

### Requirement: HC-28 削除・監視・復旧
Core は（SHALL）tombstone による即時論理遮断と冪等 cleanup を分離し、logical/physical/backup の削除状況、障害/予算/復旧の redacted diagnostics と安全なバックアップ検証を提供する。
#### Scenario: cleanup の中断
- **WHEN** index cleanup が途中で失敗する
- **THEN** 残存 bytes の開示を禁止し pending/blocked を提示、物理削除完了を偽らない。

### Requirement: HC-29 SDK・契約成果物と適合性
Core は（SHALL）固定 version/digest の language-neutral public contract・fixture・support matrix/診断を正本として提供し、第三者と公式を同一の独立判定で評価する。任意 SDK wrapper/追加 point は P0a の必須依存にしない。
#### Scenario: wrapper/fixture 版不一致
- **WHEN** 作者の wrapper 又は test report が現行の承認済み版/digest と不一致である
- **THEN** 互換性合格と認めず、対応版又は独立再試験を要求する。

#### Scenario: simulation のみ合格
- **WHEN** shape/synthetic simulation にだけ合格する
- **THEN** 実際の通信/isolated worker/trust/permission/quality は未検証と区別する。

### Requirement: HC-30 段階別配布・評価・診断
Core は（SHALL）package identity/署名/固定 artifact、互換性と独立品質評価を確認し、手動配布と将来の自動更新・実行型 SDK の採用ゲートを分離する。公開診断は秘密を含めず既存 tool/schema の互換性を維持する。
#### Scenario: 未確認の配布成果物
- **WHEN** 署名/許諾/失効/互換条件を満たさない、又は worker の provenance/隔離評価未達である
- **THEN** 対象を有効化/推薦せず P0a の独立利用を維持する。

#### Scenario: 機密診断
- **WHEN** 障害報告に raw query、secret、無認可 ref が含まれ得る
- **THEN** allowlist の redacted fields と安全な remediation のみ返し、外部 telemetry を既定有効にしない。
