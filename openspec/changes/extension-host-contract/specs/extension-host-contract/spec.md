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
