# 実装計画（後続Change、全件未着手）

## 0. 設計ゲート
- [ ] H0.1 (Gate) R01–R18・Tor ADR・Extensions PR #1との契約整合と独立Change承認 (HC-01–22)。
- [ ] H0.2 (H0.1) IF draft、schema、manifest署名index/版管理/fixtureを確定 (HC-01/02/12)。
- [ ] H0.3 (H0.1) OSS/Linux/macOS/MSRV/依存/ライセンス・署名/隔離PoC計画 (HC-02/08/11)。
- [ ] H0.4 (H0.2) draft schema/fixturesのCore採否、閉じた入力のsemantic/trust/author判定、上限・version solverを確定 (HC-13)。
- [ ] H0.5 (H0.1, H0.4) SPI point catalog、版/型/cardinality、適合 matrix、非置換 gate、共有予算・障害モデルを確定 (HC-17–22)。

## 1. P0 宣言的Host
- [ ] H1.1 (H0.2, H0.3, H0.4) 安全なローカルpackage staging・検証・namespace・lock (HC-01/02/12)。
- [ ] H1.2 (H1.1) operator CLI、dry-run/grant/update/rollback/revokeの原子的状態遷移 (HC-03/06/07)。
- [ ] H1.3 (H1.2) profile/source registry・既存adapter allowlist、MCP非公開管理面 (HC-04/09/10)。
- [ ] H1.4 (H1.3, unified-hybrid-retrievalの該当機能) query planner、Evidence/Index/Rankの連携、snapshot/cancel (HC-05/07/09)。
- [ ] H1.7 (H1.3, H1.4) ResolvedProfile/競合/世代・cache/SingleFlight/ref・明示profile選択と診断のfixture (HC-14/15/16)。
- [ ] H1.5 (H1.4, H1.7) 公式・第三者bundle conformance、default dependency/schema回帰、全失敗、30並列/24h soak (HC-10/11/12)。
- [ ] H1.6 (H1.5) P0独立レビュー・承認。合格後のみ配布 (HC-11)。
## 2. P1/P2 任意Worker（P0リリースの必須条件にしない）
- [ ] H2.1 (H1.5, H0.3) R08との重複解消、独立ADR、OS別隔離実効性PoC (HC-08/09)。
- [ ] H2.2 (H2.1) IPC framing/handshake/broker.read/cancel/limitのfixtureとfuzz (HC-01/03/08)。
- [ ] H2.3 (H2.2) 未信頼出力・漏洩・悪性入力・失効・crash試験、P1採否 (HC-05/07/08/09/11)。
- [ ] H2.4 (H2.3) Wasm/remote/update基盤の別ADR判断。採用しない選択可。Onion自動検索は別Change・許諾なしに着手しない。

## 3. 拡張 SPI・追加入口（個別ゲート、P0a 非依存）
- [ ] H3.1 (H0.5, H1.5) 既存 Port/adapter の互換性確認、決定的 plan resolver の設計 fixture、旧 schema/digest 維持 (HC-17/18)。
- [ ] H3.2 (H3.1, H2.2) 次版 typed contribution/StageInvocation/Result、shared reservation/cancel、必須/任意の試験、隔離済み point の個別採否 (HC-17–20)。
- [ ] H3.3 (H3.2, H2.3) 独立評価/ablation、全失敗/資源/ログ/DR、30並列/24h、個別 point 無効化 (HC-19/20/22)。
- [ ] H3.4 (H0.5, H1.6) P0b profile_search の独立 OpenSpec/ADR 要否、workspace非依存/既存MCP互換・tool表面/情報源許諾、PoC費用を別レビュー。未承認なら実装しない (HC-21)。
