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
