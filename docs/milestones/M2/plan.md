# M2「ネットと inout」詳細計画 (M2-P)

- 作成: 計画エージェント (planner)、2026-12-15
- 対象: `docs/PLAN.md` §0 (目標の「値」「inout」)、§1 (設計原則)、§4 (ネット・強度・inout)、§5、§9.1 (2 つの実行モード)、§10、§11 の M2 行
  (「多重ドライバ、強度、全ネット種別、`tran`、generate、parameter、function/task」/ 完了条件「open-drain バス等の inout テストに合格、ivtest の該当部分に合格」)
- 前提: M1 完了 (2026-12-15、受け入れ基準 29/29)。`docs/STATUS.md` の決定事項ログ、`docs/milestones/M1/plan.md` (以下「M1 plan」)、
  `docs/milestones/M1/test-report.md`、`docs/milestones/M1/ivtest-triage.md`、既存コード (下の §1.4 の棚卸しはコードの `codes.rs` と `"M2"` の grep による)
- 状態: **v1.10** (v1.1 に §4.5・§4.7・§4.11 の訂正、§4.9 のスイッチ網の作り直し)、もとの v1.1 は (計画レビュー M2-R「条件付き承認」の major R-1〜R-9、minor m-1〜m-23、質問 Q-1〜Q-3 とマネージャ判断を反映。マネージャが修正案と照合する。再レビューは不要)

## 改訂履歴
| 版 | 日付 | 内容 |
|---|---|---|
| v1 | 2026-12-15 | 初版 (M2-P) |
| v1.1 | 2026-12-15 | M2-R の反映 (M2-P2)。**R-1**: 慣性遅延の「予約中と同じ値なら何もしない」規則、遅延の選び方をスカラ (Table 28-9) とベクタの連続代入 (§10.3.3) に分けた (§4.11)。**R-2**: 強度だけの変化の検出と、MOS のデータ入力・スイッチ網・`%v` への通知。`@`/`$monitor` は起こさない (暫定、Q-2) (§4.4)。**R-3**: `%v` の引数の MIR の形 `SysArg::StrengthOf` (§3.7、§7)。**R-4**: 変数を含むコラプスと単位の判定の順序 (§4.5)。**R-5**: 部分選択・連結の入力・出力ポートの扱いの 2 案と影響 (U-5、§4.5)。**R-6**: スイッチ網をドライバ源ごとの伝搬で解く (§4.9)、参照モデルの網の総当たり。**R-7**: 解く範囲を書いたビットに限る、配列のネットは要素ごとの単位 (§4.2〜§4.4)。**R-8**: `OverrideSite`・`Region` を特殊化ごとの表に (§4.1、§5.1)。**R-9**: generate の節点のドライバ・単位・ゲートの担当を T9/T17 に (§6.1、§13)。minor m-1〜m-23 (§15.1)。T3 を T3a/T3b に分割。マネージャ判断 D-1〜D-4、Q-2、VCS 確認の番号 V-79〜V-118 の確定 (§14)。条番号の修正 (`%v` §21.2.1.5、拡張 VCD §21.7.3) |
| v1.2 | 2026-12-22 | マネージャ修正: §4.7 の曖昧な駆動の `trireg` を `comb(Wire, d, c)` に訂正 (旧 `hull(d の HiZ 以外の点, c)` は電荷より弱い点が残り、§3.2 の定義と矛盾していた。4 値は同じで `%v` だけ変わる。M2-T7-fix の指摘) |
| v1.3 | 2026-12-22 | M2-T3a のレビューの反映: `trireg` は常に `Strength` 形式 (§4.7)。ネットの遅延の選択と予約は単位ごとで、スカラかベクタかはメンバの信号の宣言の幅で決める (§4.11、V-99 に含める) |
| v1.4 | 2026-12-22 | M2-T8 のレビューの反映 (§4.5): 別名の単位は T14a で作る、幅の違う入力・出力の接続は VCS の結果 (V-89) が出るまで連続代入、同じ型のネットの遅延は内側の宣言も使う (V-122) |
| v1.5 | 2026-12-22 | §4.7 の曖昧な駆動の `trireg` を再訂正: 駆動の両端と電荷の hull (M2-T10 の指摘。`comb` では `trireg (large)` を weak で曖昧に駆動したときの値が変わる) |
| v1.6 | 2026-12-22 | M2-T10 のレビューの反映: 曖昧な駆動の `trireg` をべき等にする (§4.7)、遅延のある単位で `force` の対象・`tri0`/`tri1` は `Strength` 必須 (T14a、検証器) |
| v1.7 | 2026-12-22 | §4.9 のスイッチ網: 制御 x/z のスイッチのオン/オフの組ごとに伝搬して hull を取る (M2-T11 の差分テストの結果)。組の数に上限を置き、超えたら源ごとの伝搬 (値を含む側の近似) |
| v1.8 | 2026-12-22 | §4.9: 総当たりの単位と上限 (部分ごとに 8 個)、上限を超えたときの保証の訂正、電荷のある網は 1 回の `solve` の中で収束させる (M2-T10-fix の結果) |
| v1.9 | 2026-12-22 | **§4.9 のスイッチ網の作り直し** (T11 のコードレビュー B-1・M-1・M-2・m-2)。節点の値を性質 (P1)〜(P3) で定義し直し、「負けた値は通らない」にした。計算は下端・上端の 2 回で、制御 x/z の総当たりは `wand`/`wor` のある部分だけ (作業量で上限)。supply を境界にして網を切る (`SwitchTerm::Rail`)。網の中の `force` の規則 (V-125)。電荷を新しい定義の上で書き直し、単独の trireg の `release` 後の電荷を「直前の値」に統一。参照モデルを性質から作り直す (§3.8)。V-125〜V-131、タスク M2-T11b-ref・M2-T11b・M2-T11c・M2-T20b を追加。v1.7・v1.8 の §4.9 の決定のうち、残るのは電荷の収束だけ |
| v1.10 | 2026-12-22 | v1.9 のレビュー (R9-1〜R9-5、m9-1〜m9-8、Q9-1・Q9-2) の反映。対応表は §15.2。網の中を**部分ごとに、制御を読み直しながら**順に解く (§4.9.5)。定義に上書きの値 x の世界・鎖の始点・空でない側を追加 (§4.9.1)。`Rail` は値が `Su0`/`Su1` に確定する電源だけにし、`rail_sens` をやめる (§4.9.4)。疑似コードの訂正 (§4.9.3)。ドライバの枠を「駆動するビットの範囲」に (§4.1、T14a-slot)。CI の Icarus との照合 M2-T11b-icarus、T14a-slot → T11b の直列、test-plan の W-31〜W-42 (§13) |
| v1.10.1 | 2026-12-22 | マネージャ: V-132 の追加、V-84・V-87・V-89・V-124・V-125 の暫定の追記、VC-2 の範囲を V-132 までに (M2-T20b) |
| v1.10.2 | 2026-12-22 | マネージャ: §4.9.5 にゲートを通る帰還の扱い (`COMP_FRONT_AFTER`) と総当たりの費用の数え方を追記 (M2-T11b のレビューと修正) |
| v1.10.3 | 2026-12-22 | マネージャ: §4.1・§4.4 の感度の表を (信号, ビット) 単位に (M2-T11c)。連続代入の同じ問題は M2-T11d (M2b の最初) |
| v1.10.4 | 2026-12-22 | マネージャ: §4.4 に連続代入の感度の範囲 (M2-T11d)、V-133 の追加 |

### v1.1 レビュー対応表 (照合用)
| 指摘 | 対応 | 主な節 | 時期の条件 (タスクの依存に入れた) |
|---|---|---|---|
| R-1 慣性遅延・遅延の選び方 | 修正案どおり。「新しい値が予約中の値と同じなら何もしない」(V-115)、`select_delay_scalar` (Table 28-9) と `select_delay_vector` (§10.3.3、x へは rise、V-99 に追加) | §4.11、§10.2 N-2 | T10 の前 |
| R-2 強度だけの変化 | 修正案どおり。単位の書き込みで強度の面の変化も検出し、`GatePin.reads_strength` の MOS/cmos のデータ入力と網を起こす。`@`/`$monitor` は起こさない (暫定、Q-2 マネージャ判断、V-116) | §4.4、§4.10、§3.7 | T10 の前 |
| R-3 `%v` の引数の形 | 修正案どおり。`SysArg::StrengthOf { place }`、`SysArgSlot::StrengthOf`、検証器で `%v` の位置だけ | §3.7、§7、§13.1 T3a | T3a の前 |
| R-4 変数を含むコラプス | 修正案どおり。コラプスの判定を T8 (ドライバ表 v2) の後に置き、構成員に変数を含むコラプスは、まとめた実体が単位の条件を満たさないときだけ行う | §4.5、§13.3 T8/T14a/T14b | T8 の前 |
| R-5 入力・出力ポートの部分選択 | 2 案 (a)/(b) と影響範囲を書き、ユーザ確認 U-5 (未回答)。回答までは (b) (v1 のまま) を既定として作業でき、(a) に決まった場合の差分を T14b の範囲に書いた | §4.5、§14.1 | T14b の前 (U-5 の回答) |
| R-6 スイッチ網の解き方 | 修正案の 1 つ目 (ドライバ源ごとの伝搬) を採用。参照モデル (T2) に網の総当たりを足し、T11 と差分テスト。**(v1.9 で置き換え。この案の定義が B-1 の原因)** | §4.9、§3.8、§10.2 N-1 | T2・T11 の前 |
| R-7 単位の粒度 | 修正案どおり。解く範囲を書き込まれたビットの範囲と、それが属する単位に限る。単位は信号のビット範囲 (`SigSeg`) ごと、配列のネットは要素ごと。規則 (5) の局所番号は要素を指す。PERF-3 に計測を足した | §4.2〜§4.4、§10.1 | 単位の粒度は T3a の前、解く範囲は T10 の前 |
| R-8 `OverrideSite` の置き場所 | 修正案どおり。`OverrideSite` は `SpecInfo.overrides` (特殊化ごと)、runtime の状態の鍵は `(InstId, OverrideSiteId)`。`Region` も `Body.regions` で特殊化ごと。`NetTable` の doc に「インスタンスごとの表は units/members/taps/slots/sig_segs/gates/comps だけ」 | §4.1、§5.1、§5.2 | T3a の前 |
| R-9 generate の中のドライバ | 修正案どおり。T9 にドライバのひな形 (`SiteKey::Outer` の書き込み)、T17 に規則 (5)・ゲート・pull・単位の表の構築。H-1 にゴールド。T8/T14a に申し送り | §6.1、§13.1、§13.3、§10.3 H-1 | T8 の前 (申し送り) |
| m-1〜m-23 | §15.1 の表 | — | m-5・m-11・m-12・m-15・m-16 は T3a/T10 の前 |
| Q-1 | U-5 としてユーザ確認 (未回答) | §14.1 | — |
| Q-2 | マネージャ判断: 強度だけの変化では `@(n)`・`$monitor` を起こさない (暫定)。V-116 | §4.4、§14.2 | — |
| Q-3 | U-2 の確認の文面に「分母と数値は基準の計測の後に見直す」を入れる | §9.2、§14.1 | — |

> **条番号について**: 規格の本文は計画作成時にも参照できなかった。ただし IEEE 1800-2017 (= IEC 62530:2021) の
> **目次・図表一覧** (第 2 階層までの条の題名と、表・図の題名と頁) を確認できた。
> - **目次で確認したもの (1800-2017 の番号)**: §4.4〜§4.7、§6.5 Nets and variables、§6.6 Net types (Table 6-2 wire/tri、6-3 wand/triand、6-4 wor/trior、6-5 tri0、6-6 tri1、Figure 6-1〜6-3 trireg)、§6.7 Net declarations、§6.9 Vector declarations、§9.4 (Table 9-3 代入内のタイミング制御、Figure 9-1 代入内の repeat)、§9.6 Process control、§10.3 Continuous assignments、§10.6 Procedural continuous assignments、§10.11 Net aliasing、§11.11 min:typ:max、§21.2 (Table 21-4 強度の書式の値、21-5 強度の略記、21-6 強度の書式の説明)、§21.3 File I/O、§21.5 Writing memory、§21.7 VCD、§22.9 `unconnected_drive`、§23.3 Module instances、§23.6 Hierarchical names、§23.7 Member selects and hierarchical names、§23.8 Upwards name referencing (Figure 23-2)、§23.9 Scope rules、§23.10 Overriding module parameters、§27.1〜§27.6、§28.1〜§28.16 (§28.3 Gate and switch declaration syntax、§28.4〜§28.10 の各ゲート・スイッチ、§28.11 Logic strength modeling、§28.12 Strengths and values of combined signals (Figure 28-2〜28-25)、§28.13 Strength reduction by nonresistive devices、§28.14 Strength reduction by resistive devices (Table 28-8)、§28.15 Strengths of net types、§28.16 Gate and net delays (Table 28-9、Figure 28-26 trireg))、§29 UDP、Annex E。
> - **第 3 階層の番号** は未検証。レビュー (M2-R、記憶) で次のものは一致とされた: §6.6.2 uwire、§6.6.4 trireg、§6.6.5 tri0/tri1、§6.6.6 supply、§6.6.7 nettype、§6.6.8 interconnect、§9.6.2 disable、§10.3.3 遅延、§10.6.1/§10.6.2、§23.3.3.5、§23.3.3.7、§23.10.1、§28.3.2/§28.3.5/§28.3.6、§28.12.1〜§28.12.4、§28.15.1〜§28.15.3、§28.16.1/§28.16.2。**`%v` は §21.2.1.5** (コードの `svsim-mir/src/fmt.rs` と同じ)、**拡張 VCD は §21.7.3** (v1 の誤りを修正、m-6)。本文ではこれらを「(推定)」付きで書く。
> - 1800-2023 で番号がずれている可能性がある。M1 と同じく、コードとテストのコメントには条番号だけを書き、確度の低い規則には「(記憶)」と書く。
>   規格で決まらない挙動・実装で分かれる挙動・記憶に頼った規則は **[要VCS確認 V-n]** と書き、§11 の VCS 確認リストに入れる。
> - マネージャの依頼文の条番号の訂正: trireg の電荷保持と減衰は §28.13 ではなく **§6.6.4 と §28.15.2/§28.16.2 (推定)** (§28.13 は「非抵抗素子による強度の減衰」)。
>   ゲートの配列は §28.3.5 (範囲) と §28.3.6 (接続の並び、Figure 28-1) (推定)。

---

## 1. 目的とスコープ

### 1.1 目的
Verilog-2005 の設計のうち、M1 で `UN` (M2) にした「ネット・強度・双方向・ゲート・階層の残り」を全部実行できるようにする。
特に **open-drain のバス、トライステートの双方向バス、`inout` ポートを通る階層、`tran` のスイッチ網** を、
強度と解決関数まで規格どおりに動かす (PLAN §0「inout」の行)。あわせて generate・defparam・インスタンスの配列・上向きの階層参照を入れ、
ivtest のゴールド照合 (Compare 段階) を始める。

同時に、後続 (M3 SV、M4 チェックポイント、M5 JIT、M6 並列、M11 高速モード) の妨げにならないよう、
**ネットの解決を MIR の宣言的な表 (§4) とランタイムのサービスに閉じ込め、命令の意味 (Backend) は変えない**。

### 1.2 分割: M2a と M2b (**要ユーザ確認 U-1、未回答**)
推定規模は約 2 万行 (テストを除く。§13.1 の合計) で、M1 (約 2 万行、M1a/M1b に分割) と同程度。M1 と同じく 2 つに分けることを提案する。

| 区分 | 内容 | 完了の目安 |
|---|---|---|
| **M2a ネット・強度・inout** | 強度付きの値と解決関数、全ネット種別、多重ドライバ、`inout` ポート、`pullup`/`pulldown`、`unconnected_drive`、ゲートプリミティブ (インスタンスの配列を除く)、`tran` 系スイッチ網、`trireg`、ネット・ゲート・連続代入の遅延と min:typ:max の選択、`force`/`release`/`assign`/`deassign`、`%v`、ivtest の Compare 段階 (照合の仕組みと基準の計測) | open-drain・双方向バス・tran・強度の設計集が Icarus と一致。ivtest の M2a 部分の目標 (§9.2) |
| **M2b 階層と手続きの残り** | generate (ループ・条件・case、genvar、名前、階層名)、インスタンスの配列 (モジュールとゲート)、`defparam`、上向き・別トップの階層参照、階層名のパラメータ参照、階層名の途中の選択 `u[1].x`、`disable`、代入内イベント制御 (ノンブロッキング、`repeat`)、ファイル I/O・数学関数・`$writemem` (D-1)、UDP の定義の構文 (U-3 が案 (b) の場合) | generate 等の設計集が Icarus と一致。ivtest の M2 部分全体の目標 (§9.2) |

- 分ける理由: (1) PLAN の M2 の完了条件の前半 (inout テスト) は M2a だけで判定でき、早く「使えるもの」を出せる。(2) ネットの解決 (runtime の新しい部分系) と
  階層の展開 (elab の作り直し) は変更範囲がほぼ重ならず、それぞれで受け入れられる。(3) M2a のランタイムの変更 (`ActiveItem`、世代付きの予約、`kill_thread`) を
  M2b の `disable`・切り離したスレッドが使うので、依存の向きも M2a が先 (M2-R の意見)。
- **回答による違い**:
  - 「分ける・M2a が先」(推奨): §13.2 の波のとおり。
  - 「分ける・M2b が先」: T12 の `kill_thread` と T10 の世代付きの予約・`ActiveItem` を M2b の最初に移し、M2b の波を先に実行する。M2b の受け入れ基準のうち、
    generate の中のドライバ・ゲート (H-1 の R-9 の部分) は M2a の後に回す。M3 (ibex/picorv32) は SV の構文が主なので、generate を先にしても M3 がすぐ始められるわけではない点をユーザに伝える。
  - 「分けない」: タスク・波は同じものを続けて実行し、受け入れを最後に 1 回 (§10.2 と §10.3 を合わせて判定)。
- 回答が来るまでは、どの案でも最初に必要な波 1〜2 (T1、T4、T5、T2、T3a、T7) を進めてよい。

### 1.3 M2 で扱う機能

区分の意味は M1 plan §1.3 と同じ (実行 / 読んで無視 / 構文のみ (`UN`) / 未対応)。「M1」の欄は今の診断。

| 分類 | 機能 (条) | M1 | M2 | 区分 |
|---|---|---|---|---|
| ネット種別 | `wire`/`tri` (§6.6、Table 6-2)、`wand`/`triand` (Table 6-3)、`wor`/`trior` (Table 6-4)、`tri0` (Table 6-5)、`tri1` (Table 6-6)、`trireg` (§6.6.4 推定、Figure 6-1〜6-3)、`supply0`/`supply1` (§6.6.6 推定、§28.15)、`uwire` (§6.6.2 推定) | `wire`/`tri` のみ実行、他は `UN0201` | 全部実行。`` `default_nettype`` にも使える (§22.8) | M2a |
| 多重ドライバ | 同じネットの複数のドライバの解決 (§6.6、§28.12)。変数の多重の連続ドライバは誤り (§6.5) | `UN0302` | 実行。変数は `EL` エラー | M2a |
| 強度 | 駆動強度 (§28.11、§28.3.2 推定、Table 28-2)、電荷強度 (`trireg (small)`)、曖昧な強度 (§28.12、Figure 28-5〜28-25)、ネット種別の強度 (§28.15) | `UN0202` | 実行 | M2a |
| 遅延 | 連続代入の遅延 (§10.3.3 推定)、ネットの遅延 (§6.7)、ゲートの遅延 (§28.16、Table 28-9)、trireg の減衰時間 (§28.16.2 推定)、min:typ:max の選択 (§11.11、§28.16.1 推定) | `UN0203`、選択は typ 固定 (V-38) | 実行。選択はオプション (§4.11)。**`tranif`/`rtranif` の遅延** (制御のオン・オフの遅延、§28.16 記憶) は M2 の制限の `UN` (まれなため。m-7) | M2a |
| `inout` ポート | 双方向の接続 (§23.3.3)、ネット型の違うポート接続 (§23.3.3.7 推定) | `UN0211` | 実行 (§4.5) | M2a |
| `pullup`/`pulldown` | §28.10 | ゲート扱いで `UN0207` | 実行 | M2a |
| `` `unconnected_drive`` | §22.9 の pull | `UN0401` | 実行 | M2a |
| ゲート | `and`…`xnor` (§28.4、Table 28-3)、`buf`/`not` (§28.5、Table 28-4)、`bufif0/1`・`notif0/1` (§28.6、Table 28-5)、`nmos`/`pmos`/`rnmos`/`rpmos` (§28.7、Table 28-6)、`cmos`/`rcmos` (§28.9) | `UN0207` | 実行 (§4.10) | M2a (配列は M2b) |
| スイッチ | `tran`/`rtran`/`tranif0/1`/`rtranif0/1` (§28.8、§28.13、§28.14) | `UN0207` | 実行 (§4.9) | M2a |
| 手続き的連続代入 | `assign`/`deassign`、`force`/`release` (§10.6) | `UN0208` | 実行 (§5.1) | M2a |
| `%v` | 強度の表示 (§21.2.1.5 推定、Table 21-4〜21-6) | `UN0218` の一部 | 実行 | M2a |
| `vectored`/`scalared` | §6.9 | `UN` (sema) | 読んで無視 (意味を持たない) | M2a |
| generate | ループ・条件・case (§27.3〜§27.5)、`genvar` (§27.4)、名前の無いブロックの名前 (§27.6)、generate ブロックの中の項目への階層名 | `UN0206` | 実行 (§6.1) | M2b |
| インスタンスの配列 | モジュール (§23.3.3.5 推定)、ゲート (§28.3.5〜§28.3.6 推定、Figure 28-1) | `UN0204` | 実行 (§6.2) | M2b |
| `defparam` | §23.10.1 (推定) | `UN0205` | 実行 (§6.3) | M2b |
| 階層参照 | 上向き・別トップ (§23.8)、パラメータの階層名参照 (§23.6)、途中の選択 `gen[1].x`・`u[2].q` (§23.6、§23.7) | `UN0301`、`UN0303`、`UN0215` (パーサ) | 実行 (§6.4、§6.5) | M2b |
| `disable` | 名前付きブロック・タスク (§9.6.2 推定) | `UN0209` | 実行 (§5.2) | M2b |
| 代入内のイベント制御 | `a <= @(posedge c) b;`、`a = repeat (n) @(...) b;`、`a <= repeat (n) @(...) b;` (§9.4.5、Table 9-3、Figure 9-1) | `UN0210` | 実行 (§5.3) | M2b |
| function/task | 本体の機能は M1 で完了。残りは階層・`disable`・generate との組み合わせ (§6.6) | — | 実行 | M2b |
| parameter | 値の決定は M1 で完了。残りは `defparam`、階層名の参照、generate の中の `localparam`/`parameter`、genvar | — | 実行 | M2b |
| システムタスク | ファイル I/O (`$fopen`/`$fclose`/`$fdisplay*`/`$fwrite*`/`$fstrobe`/`$fmonitor`/`$fflush`/`$fgetc`/`$feof`、§21.3)、`$writememh/b` (§21.5)、`$ln`/`$log10`/`$exp`/`$sqrt`/`$pow` (§20.8) | `UN0213` (表の `support: M2`) | 実行 (§7)。表に無い I/O 関数は D-2 | M2b (D-1 決定) |
| UDP | §29 | パーサの `UN0001` (未対応) | **要ユーザ確認 U-3 (未回答)**。推奨は案 (b): 定義 (`primitive`〜`endprimitive`、`table` の字句を含む) を構文だけ読み、インスタンス化したときだけ `UN`。評価はしない (PLAN §0 の非目標) | M2b (案 (b) の場合) |
| `specify`/`specparam` | §30 | 読み飛ばして無視 / `UN0220` | 変えない (PLAN §0) | — |
| Annex E の指令 (`` `default_trireg_strength`` 等) | Annex E (informative) | 受理して無視 | 変えない (記録だけ) | — |

### 1.4 M1 の `UN` (M2) の棚卸し
`crates/*/src/codes.rs` と `"M2"` の grep (2026-12-15 の HEAD) で見つけたもの (M2-R でコードと照らして漏れなし)。M2 の完了時に、下の「M2 の後」の欄のとおりになっていること (受け入れ基準 UN-1)。

| コード | 段階 | 内容 | M2 の後 |
|---|---|---|---|
| `UN0201` | sema | M2 のネット型 (と `` `default_nettype`` の M2 の型) | 出さない (欠番として定義は残す。M1 の `UN6001` と同じ扱い) |
| `UN0202` | sema | 強度 | 出さない |
| `UN0203` | sema | ネットの遅延、遅延付きの連続代入 | 出さない |
| `UN0204` | sema | インスタンスの配列 | 出さない (M2b) |
| `UN0205` | sema | `defparam` | 出さない (M2b) |
| `UN0206` | sema | generate・`genvar` | 出さない (M2b) |
| `UN0207` | sema | ゲートのインスタンス | 出さない |
| `UN0208` | sema | `assign`/`deassign`/`force`/`release` | 出さない |
| `UN0209` | sema | `disable` | 出さない (M2b)。`disable fork` (§9.6.3、SV) は M7 のまま `UN0001` |
| `UN0210` | sema | 代入内の NBA のイベント制御、`repeat` | 出さない (M2b) |
| `UN0211` | sema | `inout` ポート | 出さない |
| `UN0213` | sema | 表で未対応のシステムタスク | `support: M2` の行を `EXEC` にする (M2b)。M3 の行は残す |
| `UN0215` | sema / パーサ (`parser/expr.rs` の "hierarchical name with a select")| 階層名の途中の選択 | 定数の添字の選択 (`gen[1].x`、`u[2].q`) は出さない (M2b)。メンバの選択 (SV の構造体) は M3 のまま |
| `UN0218` | sema | `%v %u %z %l %p` 等 | `%v` は出さない。**doc とメッセージから `%v` を外す** (今の doc は「… M3」。m-23)。`%u %z %l %p` は M3 のまま |
| (sema) `vectored`/`scalared` | sema | `parser/types.rs` の doc に「sema が UN、M2」 | 診断なしで受理 |
| `UN0301` | elab | 上向き・別トップの階層参照 | 出さない (M2b) |
| `UN0302` | elab | 多重ドライバ | 出さない (ネットは解決、変数は新しい `EL` エラー) |
| `UN0303` | elab | パラメータの階層名参照 | 出さない (M2b)。定数式の中の階層名は `SM`/`EL` エラー (§6.4) |
| `UN0401` | mirgen | `unconnected_drive` の pull | 出さない |
| (mirgen) `PortAction::Skip` (`inout`) | mirgen | 接続を作らない | 廃止 (§4.5) |
| (mir) `systask.rs` の `$ln` 等・ファイル I/O の `M2` | mir | 表 | `EXEC` (M2b) |

M2 でも残る `UN` (回す先を書き換える): `UN0212` (automatic 変数の変化待ち、M3/M7)、`UN0214`・`UN0216`・`UN0217`・`UN0219` (M3)、`UN0220` (specparam、非目標)、`UN0405`〜`UN0407` (M3)、`UN0100`・`UN0101`、`UN0001` (SV、`config`、U-3 が (a) なら UDP の定義も)。
M2 で新しく作る `UN` (M2 の制限。§2.5 の範囲から採番): 非定数のゲート・ネットの遅延 (`UN0222`)、`tranif`/`rtranif` の遅延 (m-7、`UN0221`)、`inout` の実引数の定数でない選択 (`.io(bus[i])`、`UN0223`)、
関数の中から囲むブロック以外への `disable` (m-10)、UDP のインスタンス (U-3 が (b) の場合)。
`inout` の実引数のそれ以外の誤りは `UN` にせず `SM` エラー (M2-T5 の実装): 名前・選択・連結以外の式 (演算・定数・呼び出し) は従来の `SM0018`、変数 (とその選択・連結) は `SM0125` (§23.3.3)。

### 1.5 M2 でやらないこと
| 項目 | 回す先 | 備考 |
|---|---|---|
| UDP の評価 | 非目標 (PLAN §0) | U-3。構文の扱いは §1.3 |
| `specify`、SDF、パス遅延、タイミングチェック | 非目標 (PLAN §0) | ivtest の `-gspecify` は Skipped のまま |
| 利用者定義の `nettype` (§6.6.7 推定)、`interconnect` (§6.6.8 推定)、`alias` (§10.11) | M3 | MIR の解決単位 (§4.1) は `alias` を「静的な別名」として表せるように作る |
| 拡張 VCD (強度付き、§21.7.3 推定) | 後続 (必要になれば) | VCD は 4 値のまま |
| VPI の `force`/`release`、UCLI の `force` | M9 / M10 | M2 の上書き (§5.1) は静的な対象だけ。動的な対象は §2.4 の M9 |
| 高速モードの変換 (トライステート → mux) | M11 | MIR の表をその変換に使える形にする (§8) |
| `disable fork` (§9.6.3)、`join_any`/`join_none` | M7 | M2 の「切り離したスレッド」(§5.3) の上に作る |
| `tranif`/`rtranif` の遅延 | 後続 (件数を見て) | M2 の制限の `UN` (m-7) |
| `.v` を 1364 の規則で厳しく検査する | VCS 確認後 (STATUS 2026-12-14 (3)) | 変えない |
| `@(式)` のグリッチ (V-42)、関数の中の NBA (`UN0217`) | M3 | 変えない |
| `-v`/`-y` のライブラリが入力のマクロを引き継ぐ (V-58) | 後続 | 変えない |
| ファイルハンドルのスナップショット | M4 | §7 の注 |

### 1.6 完了条件 (要約。詳細は §10)
- **M2a**: 強度・ネット種別・多重ドライバ・`inout`・ゲート・スイッチ・`trireg`・遅延・`force` 系の設計集 (§9.1 の必須 16 項目を含む 15 本以上) が Icarus の期待出力と一致し、
  `fifo`/`reverse`/`shuffle` で出力が同じ。強度の組み合わせ表とスイッチ網の解法が参照モデルと一致。ivtest の Compare 段階が動き、M2a 部分の目標 (§9.2) を満たす。
- **M2b**: generate・インスタンスの配列・`defparam`・上向きの参照・`disable`・代入内イベント制御・ファイル I/O の設計集 (必須 15 項目を含む 15 本以上) が一致。ivtest の M2 部分全体の目標 (§9.2) を満たす。
  §1.4 の `UN` が全部なくなっている。

---

## 2. 全体設計

### 2.1 crate ごとの変更
新しい crate は作らない。外部依存も足さない (M1 と同じ規則。必要になったらマネージャに報告)。`#![forbid(unsafe_code)]` も維持する。

| crate | M2 で足すもの | 主な節 |
|---|---|---|
| `svsim-logic` | `strength` (強度付きの値、組み合わせ、減衰、ゲートの真理値)、`ops::resolve` (4 値の解決関数のワード並列カーネル)、`%v` の書式化 | §3 |
| `svsim-logic-ref` | 強度の参照モデル (集合の定義どおりの総当たり) と、スイッチ網の性質 (§4.9.1〜§4.9.2) からの参照モデル | §3.8 |
| `svsim-syntax` | 階層名の途中の定数の選択 (`gen[1].x`) のパース。UDP の定義の構文 (U-3 が (b) の場合、`table` の字句を含む)。それ以外の M2 の構文は M1 で読める | §6.5、§1.3 |
| `svsim-sema` | HIR: ネット種別・強度・遅延・ゲート・スイッチ・`inout`・手続き的連続代入・`disable`・代入内イベント・generate・インスタンスの配列・`defparam`・階層名の選択。型検査: 強度の指定の検査、遅延の式、genvar、`force`/`assign` の左辺と右辺の規則、min:typ:max の選択、ゲートの端子の暗黙のネット | §4〜§6 |
| `svsim-elab` | ドライバ表 v2 (強度・遅延・`inout`・ゲート・pull)、`uwire`/変数の多重ドライバの検査、ネット型の違うポート (§23.3.3.7)、generate の展開と generate ブロックの特殊化、generate の節点からのドライバ、インスタンスの配列、`defparam` の反復、上向き・別トップ・パラメータの階層参照、選択付きの階層名 | §4.5〜§4.8、§6 |
| `svsim-mir` | ネットの表 `NetTable` (解決単位、ドライバの枠、ゲート、スイッチ網)、特殊化ごとの上書きの位置 (`SpecInfo.overrides`)、新しい命令・終端・プロセスの種類、`SysArg::StrengthOf`、`InstKind`、`ScopeKind::GenBlock`、検証器 | §4.1、§5、§6.1、§7 |
| `svsim-mirgen` | 解決単位の判定と構築、局所番号の規則 (5) (駆動の位置)、`inout` の静的な別名、ゲート・スイッチの表、上書きの本体、`disable` の領域、代入内イベントの子、generate ブロックの特殊化の番号付けと、その中の単位・ゲートの表 | §4、§5、§6 |
| `svsim-runtime` | `net` (解決、ドライバの枠への書き込み、遅延の予約と慣性、ゲートの評価、スイッチ網の解法、trireg)、Active の要素の一般化 (`ActiveItem`、世代付き)、上書き (`force` 等)、スレッドの強制終了 (`disable`)、切り離したスレッド、`%v`、ファイル I/O | §4、§5、§7 |
| `svsim-interp` | 新しい命令 (`DriveDelayed`、`Force` 系、`Spawn`) と終端 (`Disable`)、`StrengthOf` の引数 | §5、§7 |
| `svsim-driver` / `svsim-cli` | 遅延の選択のオプション (`--delays=min|typ|max`、VCS 互換の `+mindelays`/`+typdelays`/`+maxdelays`)、ファイル I/O の作業ディレクトリ | §4.11、§7 |
| `svsim-corpus` | ivtest の Compare 段階 (ゴールド、`diff=`、出力の判定)、M2 の部分集合 `ivtest-m2` | §9.2 |
| `svsim-difftest` / `tests/designs` | 設計集の追加 (30 本以上) | §9.1 |
| `tests/vcs-check` | V-79〜V-118 | §11 |

**変えないもの**: `Backend` トレイト (M1 plan §6.2) のシグネチャ。ネットの解決・ゲート・スイッチは runtime のサービスで、命令の意味ではない (PLAN §1 の runtime の役割「ネット解決、スイッチネットワーク」)。
`RtCtx` にはメソッドを足すだけ (§4.4、§5)。

### 2.2 パイプラインの変化
```
 [sema]    HIR に generate の構成 (GenConstruct/GenBlockDef) と項目の持ち主 (Owner)、ゲート、defparam を足す
 [elab]    段階 1: 木とパラメータ + generate の展開 + インスタンスの配列 (+ defparam の反復、§6.3)
           段階 1.5 (新): 上向き・別トップの参照の解決と、それによる特殊化の分割 (§6.4)
           段階 2: 全特殊化 (モジュール、generate ブロック) の本体の型検査
           段階 3: ドライバ表 v2 (generate の節点のドライバを含む)、uwire・変数の多重ドライバの検査
 [mirgen]  (1) ドライバ表 v2 から単位の条件 (§4.2) を判定 → (2) ポートコラプスを決める (変数を含むものは単位と両立するときだけ、R-4)
           → (3) 解決単位・ドライバの枠・ゲート・スイッチ網の表 (NetTable) を作る。本体側は駆動の位置へ Store
 [runtime] store がドライバの枠を書いたら、書いたビットの単位を解く。ゲート・スイッチ網・遅延の事象は Active の要素 (ActiveItem)
```

### 2.3 横断的な設計原則 (PLAN §1) の実現
| 原則 | M2 での実現 |
|---|---|
| 全状態はアリーナに | ドライバの枠 (`SignalKind::DriverSlot` の信号)、強度の面 (解決単位ごとのバイト列)、trireg の電荷 (メンバの値そのもの) はすべて `WordArena`。遅延の予約、上書きの状態、スイッチ網の「要再計算」、ゲートの `queued`、`ActiveItem` の世代は `SchedState` (添字とワード列だけ、`Clone`)。ファイルハンドルだけはアリーナ外 (§7、M4 で扱う) |
| 決定性 | 解決はドライバの順 (`DrvSlotId` 順) の畳み込みで、順序に依らないことを単体テストで確かめる (§3.2)。ゲート・スイッチ網・遅延の事象は Active の要素として §6.5 の規則 (拡張は §4.4) で並ぶ。スイッチ網の伝搬は源の番号順・強さの順 (§4.9)。`HashMap` の反復順を使わない |
| デバッグ情報・ドライバ情報 | ドライバの枠は `DriverId` を持ち、ネットの値を作ったドライバを M4 の `why` がたどれる (PLAN §4.6 の「X の原因はどのドライバの衝突か」)。ゲート・上書き・スイッチにもソースの位置を持たせる |
| 縮退 (PLAN §4.2) | ドライバが 1 つで強度が既定のネット (ほとんどのネット) は M1 と同じく直接書く。解決単位を作るのは §4.2 の条件を満たすビット範囲・要素だけ。単位の中でも、強度が絡まないものは 4 値のワード並列の解決 (`Res4`) にする。`store` で解くのは書いたビットの単位だけ (§4.4) |

### 2.4 後続のマイルストーンとの関係
| 後続 | M2 で守ること |
|---|---|
| M3 SV | `logic` の変数への連続代入 (§6.5 の 1 ドライバ規則) は M2 の「変数の多重ドライバの検査」(§4.8) をそのまま使う。連続のドライバを持つ変数の `force`/`release` は §5.1 (m-21)。利用者定義の `nettype` は `ResKind` に「利用者の解決関数 (`FuncId`)」を足して表す (MIR の形は変えない)。`alias` (§10.11) は §4.5 の静的な別名で表す |
| M4 チェックポイント・再実行 | 新しい状態はすべてアリーナか `SchedState` (§2.3)。遅延の予約・上書き・スイッチ網の状態を含めたスナップショット → 復元 → 再実行の一致を M2 で確かめる (受け入れ基準 DET-2)。`content_hashes` に `SchedState` の決定的な要約を足す (m-17、DET-1)。ファイル I/O の出力は M4 で記録/再生の対象にする (§7) |
| M5 JIT | 命令は増えるが、ネットの解決は runtime の関数呼び出し 1 回 (`RtCtx::store` の中)。JIT は `SignalInfo.store` (§4.1 の `StoreKind`) が `Plain` の信号だけをインラインで書き、それ以外は runtime を呼ぶ。ゲート・網の感度の表は `has_watchers` の判定に含め、`store` の共通の道に費用を足さない (m-12)。ゲートは表なので、JIT が後で翻訳してもよい (MIR は変えない) |
| M6 並列 | 解決単位・スイッチ網はパーティションをまたがないよう、M6 の分割器が「単位の全メンバとドライバを同じパーティションに置く」制約を使える (表から読める)。またぐ場合は単位を 1 つのパーティションに置き、他のパーティションのドライバの枠を境界信号にする (M6 で設計) |
| M7 | `disable fork`、`join_none` は M2 のスレッドの強制終了 (§5.2) と切り離したスレッド (§5.3) の上に作る |
| M9 VPI | VPI の `vpi_put_value` の force 系は §5.1 の上書きの仕組みを動的な対象に広げる (`StoreKind::Overridable` を全信号に付ける実行時のフラグに変える) |
| M11 高速モード | §8 |

### 2.5 診断コードの割り当て (M1 の運用: T14b/T14c でコードが衝突したため、タスクごとに範囲を先に決める)
| タスク | 範囲 |
|---|---|
| M2-T5 (sema M2a) | `SM0025`〜`SM0049`、`SM0125`〜`SM0149`、`UN0221`〜`UN0229` |
| M2-T6 (syntax/sema M2b) | `SY0008`〜`SY0012`、`SM0050`〜`SM0069`、`SM0150`〜`SM0169`、`UN0230`〜`UN0239` |
| M2-T8 (elab M2a) | `EL0013`〜`EL0029`、`UN0304`〜`UN0309` |
| M2-T9 (elab M2b) | `EL0030`〜`EL0059`、`UN0310`〜`UN0319` |
| M2-T14a/T14b (mirgen M2a) | `EL0406`〜`EL0429`、`UN0408`〜`UN0419` |
| M2-T16 (mirgen 本体側 M2b) | `EL0450`〜`EL0459`、`UN0430`〜`UN0434` |
| M2-T17 (mirgen インスタンス側 M2b) | `EL0430`〜`EL0449`、`UN0420`〜`UN0429` |
| M2-T10 (runtime net の核) | `RT0010`〜`RT0019` |
| M2-T11 (runtime ゲート・網) | `RT0020`〜`RT0029` |
| M2-T12 (runtime 上書き・interp) | `RT0030`〜`RT0039`、`RT1002`〜`RT1009` |
| M2-T15 (runtime disable・切り離し) | `RT0040`〜`RT0049`、`RT1010`〜`RT1019` |
| M2-T13 (systask) | `RT0109`〜`RT0129` |
| M2-T16a (`%v`、driver のオプション) | `DR0014`〜`DR0016` |
| M2-T18 (driver) | `DR0017`〜`DR0019` |
- 範囲が足りなければ実装の前にマネージャに報告する。一意性は既存の driver の単体テスト (`codes::tests`) で検査される。T1・T2・T3a・T3b・T4・T7・T20〜T22 は診断コードを作らない (作る必要が出たら報告)。

---

## 3. 強度付きの値 (`svsim-logic::strength`、M2-T1)

### 3.1 強度の尺度と 1 ビットの表現
強度は 8 段階 (§28.11、Table 28-7 推定): `supply`(7) `strong`(6) `pull`(5) `large`(4) `weak`(3) `medium`(2) `small`(1) `highz`(0)。
`large`/`medium`/`small` は電荷強度 (trireg)、`supply`/`strong`/`pull`/`weak`/`highz` は駆動強度。(順序は M2-R で二次資料 (米国特許 US7219316 の Verilog の説明) と一致を確認。)

強度の尺度を 15 個の位置で表す:
```
位置:   0    1    2    3    4    5    6    7    8    9    10   11   12   13   14
       Su0  St0  Pu0  La0  We0  Me0  Sm0  HiZ  Sm1  Me1  We1  La1  Pu1  St1  Su1
```
**1 ビットの値は、この尺度の上の連続した範囲 `[lo, hi]` (`lo ≤ hi`)** とする (§28.12 の「曖昧な強度は強度の範囲で表す」(記憶) の形)。

- **規格の図との違い** (m-1): Figure 28-2「Scale of strengths」は `HiZ0`・`HiZ1` を分けた 16 位置 (記憶)。sv-sim は HiZ を 1 位置にする。
  理由: HiZ は「どちらの値も駆動していない」ので、(1) 値の分類 (Table 21-4 の 0/1/X/Z/L/H) は「範囲が 0 側・HiZ・1 側のどこに掛かるか」だけで決まり、
  HiZ0 と HiZ1 の区別は結果を変えない。(2) 組み合わせ (§3.2) で HiZ はどの値にも負けるので、HiZ0 と HiZ1 のどちらにしても結果の範囲は同じ。
  (3) `%v` の表示 (§3.7) も HiZ は 1 種類 (`HiZ`)。T1 のテストで、`value_kind` の全 120 通りと、16 位置で表した場合との対応を確かめる。

```rust
/// 強度 (§28.11)。数値は規格の強度の番号 (記憶)。
#[repr(u8)] #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Strength { HighZ = 0, Small = 1, Medium = 2, Weak = 3, Large = 4, Pull = 5, Strong = 6, Supply = 7 }

/// 駆動強度の組 (0 を駆動するときの強度, 1 を駆動するときの強度)。既定は (Strong, Strong) (§28.3.2 推定)。
/// (HighZ, HighZ) は不正 (sema が SM エラー。§28.3.2 推定)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DriveStrength { pub s0: Strength, pub s1: Strength }

/// 1 ビットの強度付きの値。下位 4 ビット = lo、上位 4 ビット = hi (尺度の位置、0..=14、lo <= hi)。値は 120 通り。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SVal(u8);
impl SVal {
    pub const HIZ: SVal;                                   // [7, 7]
    pub const fn new(lo: u8, hi: u8) -> SVal;              // lo <= hi <= 14 (debug_assert)
    pub const fn point(v: bool /* 1 なら 1 側 */, s: Strength) -> SVal;  // s == HighZ なら HIZ
    /// 4 値 + 駆動強度 → 強度付きの値 (§28.11): 0 → 点 (s0 の 0)、1 → 点 (s1 の 1)、Z → HiZ、
    /// X → 0 と 1 の結果の包 (hull)。(strong0, highz1) の 1 は HiZ、X は [St0, HiZ] (= StL) になる。
    pub fn from_logic(v: Logic, d: DriveStrength) -> SVal;
    /// 値の成分 (Table 21-4): hi < 7 → 0、lo > 7 → 1、[7,7] → Z、lo < 7 = hi → L、lo = 7 < hi → H、lo < 7 < hi → X。
    pub fn value_kind(self) -> SValue;                     // enum SValue { L0, L1, X, Z, L, H }
    /// 式で読むときの 4 値。L と H は X として読む [要VCS確認 V-79] (記憶: 4 値しか持たない式の世界では
    /// 「0 か z」は x)。
    pub fn to_logic(self) -> Logic;
    pub fn lo(self) -> u8; pub fn hi(self) -> u8;
}
```
- 配置: ネットの強度の面は**1 ビット 1 バイト** (`SVal` の並び) をワード列に詰める (8 ビット/ワード)。強度が要る単位にだけ持つ (§4.2)。
  4 値の値の面 (aval/bval) は別に常に持ち、読む側 (interp/JIT) は今までどおり 4 値だけを読む。
- 理由: (1) 範囲の両端で、規格の曖昧な強度 (Figure 28-7〜28-23 の範囲) をすべて表せる。(2) 120 通りなので組み合わせを表 (120×120) で引ける。
  (3) 4 値の面と分けるので、強度の無い読み出し (ほぼ全部) の費用が増えない。

### 3.2 組み合わせ (§28.12) の定義 (**D-4 マネージャ決定: この定義を sv-sim の仕様とする**)
規格の規則 (§28.12.1 曖昧でない強度の組み合わせ、§28.12.2〜§28.12.3 曖昧な強度、§28.12.4 配線論理、推定の番号) を、
**「曖昧な値 = 取りうる曖昧でない値の集合」とみなした定義**で実装する。M2-R が規格の記憶と照らし、曖昧でないものどうし・曖昧でないものと曖昧なもの
(「隙間の規則」)・HiZ を含む範囲どうしで規格の文章と同じ結果になることを確かめた。食い違いうる 2 か所 (D4-a、D4-b、下の付録の表) は VCS 確認に回す (V-113、V-114)。

1. **点** (尺度の 1 位置) どうしの組み合わせ `comb_point(a, b)` (配線の種類 `k` ごと):
   - どちらかが HiZ なら他方。
   - 強度が違えば強い方 (§28.12.1、Figure 28-3「Combining unequal strengths」)。
   - 強度が同じで値も同じならそれ。
   - 強度が同じで値が逆: `wire`/`tri`/`tri0`/`tri1`/`trireg`/`supply*`/`uwire` は「その強度の X」= `[s の 0, s の 1]` (Figure 28-4)。
     `wand`/`triand` は 0 側の点、`wor`/`trior` は 1 側の点 (§28.12.4 配線論理、Figure 28-24。記憶)。
2. **範囲** どうし: `comb(A, B) = hull { comb_point(x, y) | x ∈ A, y ∈ B }` (`hull` は位置の最小〜最大)。範囲 `[lo, hi]` の要素は lo..=hi の全位置。
3. **N 個のドライバ**: `DrvSlotId` の順の左畳み込み `comb(comb(d1, d2), d3) …`。
   **単体テストで、120 通りの全 3 つ組について結合則と交換則が成り立つことを確かめる** (M2-T1/T2)。成り立たない組が見つかったら、
   畳み込みではなく N 個の集合の定義 (`hull { comb_point(x1, …, xn) }`) で計算する形に切り替え、マネージャに報告する。
   切り替え先は総当たり (15^N) にしない (m-2): `wire` の点の N 個の組み合わせは「0 側の最強の点と 1 側の最強の点」だけで決まる (同じ強さなら X、違えば強い方) ので、
   各ドライバの範囲から「0 側の最強・最弱、1 側の最強・最弱、HiZ を含むか」を取り出し、結果の範囲の両端をドライバ数 N に比例する計算で求める (`wand`/`wor` も場合分けで同様)。
   その計算は参照モデル (T2) の小さな N (N ≤ 4) の総当たりと差分テストする。
4. 表: `comb` は配線の種類 (`Wire`, `Wand`, `Wor`) ごとに 120×120 の `u8` の表 (計 43 KB) を、`const fn` か初回の `OnceLock` で作る。
   層 1 (1 ビット) の関数と、層 2 (ビット列) のカーネル (`resolve_strength(kind, slots: &[&[SVal]], out: &mut [SVal])`) を持つ。

```rust
pub enum WiredKind { Wire, Wand, Wor }
pub fn comb(k: WiredKind, a: SVal, b: SVal) -> SVal;                 // 層 1
pub fn resolve_strength(k: WiredKind, drivers: &[&[SVal]], out: &mut [SVal]); // 層 2 (幅 = out.len())
```

**付録 A: 固定の例** (規格の図の代わり。T1 の単体テストと T2 の差分テストに必ず入れる。M2-R §2.2 の照合の表):
| # | 入力 (`wire`) | 集合の定義の結果 | 規格の文章 (記憶) との関係 |
|---|---|---|---|
| A-1 | StX + Pu1 | [St0, St1] = StX | 一致 |
| A-2 | StL ([St0, HiZ]) + Pu1 | [St0, Pu1] | 一致 (隙間の規則は hull と同じ) |
| A-3 | StL + StH | [St0, St1] | 一致 |
| A-4 | PuL ([Pu0, HiZ]) + WeH ([HiZ, We1]) | [Pu0, We1] | 一致 |
| A-5 | `wand`: St0 + StX | St0 | 一致 (Table 6-3 と同じ) |
| A-6 (D4-a) | PuL ([Pu0, HiZ]) + Pu1 | [Pu0, Pu1] = PuX | 規格の文章を「同じ強さで逆の値も消える」と読むと Pu1。**[要VCS確認 V-113]** |
| A-7 (D4-b) | [St0, Pu0] + WeH | [St0, Pu0] (値 0) | 規格の文章を字面どおり読むと [St0, We1] (値 X)。字面どおりだと畳み込みの順で結果が変わる。**[要VCS確認 V-114]** |

### 3.3 ネット種別ごとの解決 (§6.6、§28.15)
| 種別 | 解決 | 条 |
|---|---|---|
| `wire`、`tri` | `comb(Wire, …)` | §6.6 Table 6-2 |
| `wand`、`triand` | `comb(Wand, …)` | Table 6-3、§28.12.4 |
| `wor`、`trior` | `comb(Wor, …)` | Table 6-4 |
| `tri0` / `tri1` | 暗黙のドライバ `Pu0` / `Pu1` を足して `comb(Wire, …)` (§28.15.1 推定)。4 値で見れば全ドライバが Z のとき 0 / 1 | Table 6-5/6-6 |
| `supply0` / `supply1` | 暗黙のドライバ `Su0` / `Su1` を足して `comb(Wire, …)` (§28.15.3 推定) [要VCS確認 V-111]。単位は常に `ResMode::Strength` (m-5) | §6.6.6 推定 |
| `trireg` | §4.7 (駆動の状態と電荷保持の状態。曖昧な駆動は集合の定義に合わせる、m-3) | §6.6.4 推定、§28.15.2/§28.16.2 推定 |
| `uwire` | ドライバは 1 つだけ (2 つ以上は elab のエラー、§4.8)。解決しない | §6.6.2 推定 |

### 3.4 4 値の高速な解決 (`ops::resolve`、`Res4`)
単位の全ドライバの駆動強度が同じ `(s, s)` で、曖昧な出力 (bufif・MOS) を持つドライバが無く、スイッチ網に入っていないとき、
強度の比較は値を変えないので、**4 値のワード並列**で解ける (Table 6-2〜6-6 の真理値表そのもの)。

```rust
// svsim-logic::ops::resolve。層 1 (L64) と層 2 (LogicRef/LogicMut)。アロケーションしない。
pub fn wire_l64(a: L64, b: L64) -> L64;    // a==b → a、a=z → b、b=z → a、他は x (Table 6-2)
pub fn wand_l64(a: L64, b: L64) -> L64;    // どちらかが 0 → 0、z は無視、1&1 → 1、他は x (Table 6-3)
pub fn wor_l64(a: L64, b: L64) -> L64;     // Table 6-4
pub fn pull_z_l64(v: L64, to: bool) -> L64; // tri0/tri1: z → 0/1 (Table 6-5/6-6)
pub fn resolve4(k: WiredKind, drivers: &[LogicRef<'_>], out: LogicMut<'_>);
```
- `tri0`/`tri1` を `Res4` にしてよいのは `s ≥ strong` のときだけ (`weak` のドライバの 1 は `Pu0` に負けるので、「z → 0」の規則では誤る)。
- `supply0`/`supply1` は `Res4` にしない (常に `Strength`。m-5 の (b))。
- `trireg` の `Res4` は「結果が z のビットは前の値を保つ」(単独の trireg で、全ドライバが同じ強さ `s` のとき)。
- **`Res4 { s }` の強度** (m-5 の (a)): `Res4` の単位のビットの強度は「4 値 + s」(`from_logic(v, (s, s))`。`tri0`/`tri1` の z → 0/1 になったビットは `Pu0`/`Pu1`)。
  `strength_of`・MOS の入力・`%v` はこれを使う。
- **等価性**: 条件を満たす入力で、`Res4` の結果と「`from_logic` → `resolve_strength` → `to_logic`」の結果が一致することをプロパティテストで確かめる (幅 1/63/64/65/128/1000)。

### 3.5 強度の減衰 (§28.13、§28.14)
```rust
pub fn reduce_nonresistive(v: SVal) -> SVal; // supply → strong、他はそのまま (§28.13。記憶。tran も同じ)
pub fn reduce_resistive(v: SVal) -> SVal;    // Table 28-8: supply→pull, strong→pull, pull→weak, large→medium, weak→medium,
                                             // medium→small, small→small, highz→highz (記憶。範囲の両端に適用)
```

### 3.6 ゲートの真理値 (層 1、1 ビット)
```rust
pub enum GateFn { And, Nand, Or, Nor, Xor, Xnor }       // §28.4 Table 28-3。入力の z は x とみなす
pub fn gate_nary(f: GateFn, inputs: &[Logic]) -> Logic; // 出力は 0/1/x
pub fn gate_buf(inv: bool, a: Logic) -> Logic;           // §28.5 Table 28-4 (buf/not)
/// §28.6 Table 28-5: bufif1 (ctl_high = true) / bufif0、notif は inv。
/// 制御が有効 → from_logic(data (z は x), d)、無効 → HiZ、x/z → hull(有効の結果, HiZ) (= L/H/X)。
pub fn gate_bufif(inv: bool, ctl_high: bool, data: Logic, ctl: Logic, d: DriveStrength) -> SVal;
/// §28.7 Table 28-6: nmos (ctl_high = true) / pmos。data は強度付き (入力のネットの値)。resistive なら reduce_resistive、
/// でなければ reduce_nonresistive。制御 x/z → hull(通した値, HiZ)。
pub fn gate_mos(ctl_high: bool, resistive: bool, data: SVal, ctl: Logic) -> SVal;
/// §28.9: cmos = comb(Wire, nmos(data, nctl), pmos(data, pctl))。
pub fn gate_cmos(resistive: bool, data: SVal, nctl: Logic, pctl: Logic) -> SVal;
```
- n 入力ゲート・buf/not の出力の強度は `from_logic(出力, 駆動強度)` (§28.3.2 推定)。
- `pullup`/`pulldown` (§28.10) は定数のドライバ (`Pu1`/`Pu0`、強度の指定があればそれ)。

### 3.7 `%v` の書式 (§21.2.1.5 推定、Table 21-4〜21-6)
```rust
/// 1 ビットの %v の 3 文字 (例 "St1"、"Pu0"、"HiZ"、"StX"、"StL"、範囲の両端が違う曖昧な値は数字 2 つ + 値 (例 "65X")。記憶)。
pub fn format_strength(v: SVal, out: &mut String);
```
- ベクタの `%v` は各ビットを MSB から空白区切りで出す (記憶) [要VCS確認 V-80]。厳密な書式は Table 21-4〜21-6 を実装時に確かめ、確かめられない点は VCS 確認に回す。
- **引数の形** (R-3): `%v` に対応する引数は、MIR で「強度付きで読む場所」として渡す (§7 の `SysArg::StrengthOf`)。それ以外の式の引数は「4 値 + strong」(z は HiZ)。

### 3.8 参照モデル (`svsim-logic-ref`、M2-T2、別個体)
- 本計画 §3.1〜§3.6 と §4.9.1〜§4.9.2 の**文章の定義だけ**から書く (svsim-logic・runtime の実装を読まない。M0 と同じ考え方)。
  `comb` は集合の定義 (§3.2 の 2) を総当たりで計算する (表を使わない)。
- **強度の差分テスト** (svsim-logic の `tests/diff_strength.rs`): `comb` の 3 種 × 120×120 の全件、`from_logic` の 4 × 25 (駆動強度の組) の全件、
  `reduce_*` の 120 全件、`gate_*` の全入力、`resolve_strength` と `resolve4` の幅を変えたランダム入力、結合則・交換則の全 3 つ組 (§3.2 の 3)、付録 A の 7 例。
  §3.2 の 3 の切り替えが起きた場合は、N 個の計算と N ≤ 4 の総当たりの差分。
- **スイッチ網の参照モデル** (v1.9 で作り直し。M2-T11b-ref、別個体): **§4.9.1 と §4.9.2 の性質だけ**から書く。§4.9.3 (計算法)・§4.9.4・runtime・v1.8 までの `solve_network_bruteforce` の考え方を使わない。
  前の参照モデルは実装と同じ「源ごとの伝搬」を定義として写したため、定義の誤り (B-1) を差分テストで見つけられなかった。そこで次の 2 つを別々に作り、参照モデルの中でも照合する。
  1. **性質の総当たり** `check_all_solutions` (節点 ≤ 3): 確定した網について、`(S, D)` の全割り当て (S は 0〜7、D は {0}/{1}/{0,1}) を作り、(P1)(P2) を式のまま調べ、(P3) は「源から段数を付けられるか」で調べて、解を全部集める。
     伝搬・優先度付きの探索・強さの順の処理を使わない。
  2. **世界の列挙** `solve_network_worlds` (節点 ≤ 6、スイッチ ≤ 7): own の点 (両端と HiZ) × 制御 x/z のオン/オフ × 電荷の端の全組を列挙する。世界ごとに**単純な経路 (同じ節点を 2 度通らない) を全部列挙**し、`S(n)` = 経路の強さの最大、
     `D(n)` = 「途中の全節点で強さが S に等しく、`wand`/`wor` の節点で止められない」経路の側。`wand`/`wor` の節点の `D` は {0}/{1} を**仮定して全部試し**、(P2) と合うものだけを解とする。解の hull を取り、§4.9.2 の 2〜3 で電荷と合わせる。
  - 節点 ≤ 3 の網で 1 と 2 の解の集合が一致することを、参照モデルの単体テストにする。§4.9.7 の表の全部の値も固定のテストにする。
  3. **縮めたネットとの一致** (定義に依らない基準、v1.10): `tran`/`tranif` だけ・supply なし・1 種類のネット (`wire`/`wand`/`wor`) の乱数の網は、オンのスイッチでつながった節点を 1 本のネットに縮め、全ドライバを §3.2 の `comb` で
     解いた値と同じになる (制御 x/z はオン/オフの全組の hull)。1・2 とは別に書いて、参照モデルの単体テストにする。定義そのものの誤りを見つけるための検査なので、合わなければ参照モデルを直さずに報告する。
  - supply は**境界にせず、ふつうの節点** (own が `Su0`/`Su1` を含む) として解く。runtime の境界 (§4.9.4) の正しさも差分テストで確かめられるようにするため。
  - 大きい網 (節点 〜200、`wire` 系だけ、制御は確定) のために、**答えの検査器** `verify_solution(網, 値) -> bool` を作る: 与えられた値から (P1)(P2) を式で確かめ、(P3) を源からの段数で確かめる。`wire` 系では解が一意なので、合格すれば正しい。
  ```rust
  pub struct RefNetNode { pub kind: RefWired, pub own: RefSVal, pub charge: Option<(/* 容量 1, 2, 4 */ i8, RefLogic)>, pub forced: Option<RefLogic> }
  /// 与えた電荷での 1 回分の解 (§4.9.2 の 1〜3)。
  pub fn solve_network_worlds(nodes: &[RefNetNode], switches: &[RefSwitch]) -> Vec<RefSVal>;
  /// 電荷が落ち着くまで繰り返した解 (§4.9.2 の「収束」)。
  pub fn settle_network(nodes: &[RefNetNode], switches: &[RefSwitch]) -> Vec<RefSVal>;
  ```
- **runtime との差分テスト** (T11b が svsim-runtime の側に置く): 全スイッチの種類 × 制御 0/1/x/z、`wire`/`wand`/`wor`/`tri0`/`tri1`/`supply*`/`trireg`、`force` を含む乱数の網で `settle_network` と**全件一致**。
  作業量の上限を 0 にして総当たりを止めた `wand`/`wor` + 制御 x の網では、「範囲が参照モデルの範囲を含み、4 値は同じか x」を確かめる。

---

## 4. ネットの解決 (MIR の表 + runtime)

### 4.1 解決単位 (NetUnit) とドライバの枠 (driver slot)
**方針**: 多重ドライバや特殊な種別のネット (のビット範囲・要素) は「解決単位」にまとめ、各ドライバは自分専用の**ドライバの枠** (ネットと同じ形の隠れた信号) に書く。
ドライバの枠が変わったら runtime が書かれたビットの単位を解き、結果を単位のメンバ (ネットの格納) に書く。読む側は M1 と同じくネットの格納を 4 値で読む。

```rust
// svsim-mir (M2-T3a)。
define_index!(pub struct UnitId;); define_index!(pub struct DrvSlotId;); define_index!(pub struct GateId;);
define_index!(pub struct CompId;); define_index!(pub struct OverrideSiteId;); define_index!(pub struct RegionId;);

pub enum SignalKind { Var, Net, Event, SubrStatic, /* M2 */ DriverSlot, Hidden /* ゲートの入力の式などの合成ネット */ }

pub struct SignalInfo { /* M1 の欄 */ ..., pub store: StoreKind, pub net: Option<NetSigInfo> }
/// 書き込みの扱い (M5 の JIT がインラインで書けるのは Plain だけ)。信号ごと (= インスタンスごと)。
pub enum StoreKind { Plain, DriverSlot(DrvSlotId), Unit /* 単位のメンバ (書くのは runtime の解決だけ) */, Overridable /* force/assign の対象 (§5.1) */ }
pub struct NetSigInfo { pub kind: NetKind /* §3.3 の種別 */, pub segs: Range<u32> /* NetTable.sig_segs の範囲 (無ければ空) */ }

/// ネットの表。**インスタンスごとの実体の表は units / members / taps / slots / sig_segs / gates / gate_pins / comps / switches / comp_nodes だけ** (R-8)。
/// 特殊化で共有する本体の命令から指す表 (上書きの位置、disable の領域) はここに置かない (SpecInfo.overrides、Body.regions)。
pub struct NetTable {
    pub units: IndexVec<UnitId, NetUnit>,
    pub members: Vec<UnitMember>,          // NetUnit.members が範囲を指す
    pub taps: Vec<UnitTap>,                // NetUnit.taps が範囲を指す
    pub slots: IndexVec<DrvSlotId, DriverSlot>,
    pub sig_segs: Vec<SigSeg>,             // 信号 → (単位, ビット範囲・要素)。単位で管理する範囲だけ (§4.2)
    pub gates: IndexVec<GateId, GateInfo>, pub gate_pins: Vec<GatePin>,
    pub gate_sens: BitSensTable<GateId>,             // 入力の信号 → ゲート (GateId 順)
    pub gate_strength_sens: BitSensTable<GateId>, // 強度を読む入力 (MOS/cmos のデータ) の信号 → ゲート (R-2)
    pub comps: IndexVec<CompId, Component>, pub switches: Vec<SwitchInfo>, pub comp_nodes: Vec<CompNode>,
    pub comp_sens: BitSensTable<CompId>,             // スイッチの制御の信号 → 網
}
pub struct NetUnit {
    pub kind: ResKind,            // Wire | Wand | Wor | Tri0 | Tri1 | Trireg { charge: Strength } | Supply0 | Supply1
    pub mode: ResMode,            // Res4 { s: Strength } | Strength
    pub width: u32,               // 単位のビット数 (配列のネットなら要素の幅以下)
    pub members: Range<u32>,      // 単位のビット [0, width) = 各メンバの (信号, 要素, ビット [bit_lo, bit_lo + width))
    pub taps: Range<u32>,         // 寄与するドライバの枠 (DrvSlotId 順)
    pub strength_off: Option<WordOffset>, // ResMode::Strength の強度の面 (アリーナ、width バイト)
    pub delay: Option<DelaySpec>, // ネットの遅延 (§4.11)
    pub decay: Option<u64>,       // trireg の減衰時間 (刻み)
    pub comp: Option<CompId>,     // スイッチ網に入っていれば (Rail にした supply の単位は None。§4.9.4)
    pub span: Span,
}
pub struct UnitMember { pub sig: SignalId, pub elem: Option<u64> /* 配列の要素の通し番号 */, pub bit_lo: u32 }
pub struct UnitTap { pub slot: DrvSlotId, pub slot_bit_lo: u32, pub unit_bit_lo: u32, pub width: u32 } // 枠のビット [slot_bit_lo, +width) が単位のビット [unit_bit_lo, +width) に寄与する (v1.10)
pub struct SigSeg { pub unit: UnitId, pub elem: Option<u64>, pub sig_bit_lo: u32, pub unit_bit_lo: u32, pub width: u32 }
pub struct DriverSlot {
    pub sig: SignalId,            // 格納 (SignalKind::DriverSlot。幅 = このドライバが駆動するビット数。v1.10)
    pub bit_lo: u32,              // 枠のビット 0 に当たる、対象 (配列なら要素) のビット (v1.10)
    pub target: SignalId,         // 駆動するネット
    pub elem: Option<u64>,        // 配列のネットなら、駆動する要素の通し番号 (R-7)
    pub format: SlotFormat,       // Value4 (4 値 + 静的な強度 strength) | Strength (1 ビット 1 バイトの SVal。ゲート・pull)
    pub strength: DriveStrength,
    pub driver: Option<DriverId>, // 由来 (M4 の why 用)
    pub constant: Option<ConstRef>, // pullup 等の定数のドライバ
}
```
- **ドライバの枠は、そのドライバが駆動するビットの範囲だけを持つ** (v1.10、M2-T14a-slot。v1.9 までの「対象のネットの影」= 全幅は、1 本のバスを N 個のドライバが分けて駆動すると O(N²) のメモリになるのでやめた)。
  - 枠のビット `b` は、対象 (配列のネットなら要素 1 個) のビット `bit_lo + b` の駆動。ドライバ 1 個は左辺の葉 1 個かゲートの出力 1 個なので、範囲は必ず 1 つにつながっている。初期値は X (プロセスのドライバ、§4.12)。
  - 単位への寄与はタップが表す (枠のビットの範囲 → 単位のビットの範囲)。タップの無い単位のビットへの寄与は z (前の「ドライバが書かないビットは Z を書いておく」は要らない)。
  - 本体は特殊化で共有し、書き込み先の先頭のビットはインスタンスごとに違う (枠なら 0、直接ならネットの中の位置)。このずれは**部分選択の駆動の位置だけ**が別の表で引き、ふつうの読み書きには費用を足さない。
  - 検証器: タップの範囲が枠と単位の幅に収まる、対象のビット `slots[k].bit_lo + slot_bit_lo` が単位のビット `unit_bit_lo` のメンバである、`bit_lo + 枠の幅` が対象に収まる。
  - 型の名前と欄は T14a-slot の取り込み時の `net.rs` を正とする (この節は実装中の形に合わせた)。
  - **枠はタップを通してだけ読む** (T11b を含む)。`CompNode.bit`・`Rail.bit` は**単位のビット**で、枠の幅にも信号の中の位置にも依らない。
- **単位とメンバ**: ポートコラプスで格納を共有したネット (M1) は、単位のメンバ 1 個。`inout` の部分選択の接続 (§4.5) では、
  別々の格納の信号のビット範囲が同じ単位のメンバになる (解いた値を全メンバに書く)。
- **単位の値の格納**: メンバの格納そのもの (4 値)。`ResMode::Strength` なら強度の面も単位ごとに持つ (`strength_off`)。

### 4.2 解決単位が要る条件と単位の粒度 (縮退。PLAN §4.2、R-7)
**粒度**: 判定はネット (コラプスの後の実体) の**ビット範囲ごと** (スカラ・packed のネット)、配列 (unpacked) のネットは**要素ごと** (要素の中はさらにビット範囲ごと)。
次の条件の**どれか**を満たすビット範囲・要素だけを単位で管理し (`SigSeg`)、それ以外は M1 と同じく、ドライバが直接ネットに書く。

1. 同じビットを駆動するドライバが 2 つ以上 (M1 の重なりの判定と同じ。ビットが重ならない部分代入どうしは直接書いてよい)。
2. 種別が `wire`/`tri`/`wand`/`wor`/`triand`/`trior`/`uwire` 以外 (`tri0`/`tri1`/`supply*`/`trireg`)。この条件はネット全体 (全要素) に掛かる。
3. 既定 (`strong0, strong1`) でない駆動強度のドライバがある、または曖昧な出力を持つゲート (bufif/notif/MOS/cmos) か pull が駆動する。
4. ネットの遅延がある (ネット全体)。
5. スイッチ (`tran` 系) の端子になっている、または `inout` の部分接続・静的な別名 (§4.5) のメンバ。
6. `force` の対象 (§5.1。解放したときにドライバの値に戻すため、ドライバの値を枠に残す)。

- **1 つのドライバが単位の範囲と直接の範囲の両方に掛かる場合** (例 `assign bus = …` の 8 ビットのうち [3:0] だけが別のドライバと重なる): そのドライバは枠に書き、
  枠の [7:4] は「タップ 1 つだけの単位」(解決 = 写すだけ) として扱う。つまり**ネットのうち単位で管理するのは、条件を満たす範囲と、そこに書くドライバが触る範囲の和**で、
  それ以外の範囲は直接のまま。`SigSeg` はこの範囲を表す (v1 の「全ビットを単位で管理」との食い違いを直した、R-7 (c))。
- **ドライバの枠を作るのは、単位の範囲に書くドライバだけ** (配列のネットなら、単位の要素に書くドライバだけ。R-7 (2))。
  例: `wire [7:0] m [0:4095]` を generate で要素ごとに 1 個の `assign` で駆動し、要素 5 だけに 2 個目のドライバがある → 単位は要素 5 だけ、枠は 2 個 (要素 1 個分の大きさ)。
- `ResMode` は `Res4 { s }` (§3.4 の条件を満たすとき) か `Strength`。決めるのは mirgen (M2-T14a)。

### 4.3 局所番号の規則 (5): 駆動の位置
本体は特殊化ごとに 1 つ (M1 plan §5.1) なので、「このドライバの書き込み先がネットそのものか、ドライバの枠か」はインスタンスごとに違いうる。
そこで、**継続的なドライバの書き込み位置ごとに局所番号を 1 つ**振る (M1 plan §5.1 の規則 (1)〜(4) の後):

- (5) 連続代入の左辺の葉 (連結の要素ごと)、ネット宣言の代入、コラプスしないポート接続の書き込み側 (出力ポートは親の左辺値の葉、入力ポートは子のポートの宣言)、
  を、特殊化の中の出現順に。各インスタンスの `inst_slots` には、そのインスタンスで書き込み先が単位で管理されていればその位置のドライバの枠の信号を、
  されていなければネットそのものを入れる。
- **配列のネットの要素** (R-7): 連続代入の左辺の配列の添字は定数 (§10.3、M1 と同じ) なので、規則 (5) の局所番号は**その要素**を指す
  (`SlotEntry.off` を要素の先頭のワードにし、本体の `SigPlace` の選択は要素の中のビットだけ)。直接のときは `SlotEntry { sig: ネット, off: 要素の先頭 }`、
  単位のときは `SlotEntry { sig: 駆動するビットの範囲の枠 (§4.1、v1.10), off: 枠の先頭 }`。検証器は規則 (5) の局所番号の `Sel` に配列の要素の選択が無いことを確かめる。
- 本体 (`ContAssign`/`PortConn`) の `Store` の `dst` は規則 (5) の局所番号にする。**読む側** (右辺に同じネットが出る場合) は規則 (1) の局所番号のまま (解決後の値を読む)。
- `Inst::Store.driver` は引き続き `None` (ドライバの枠の `DriverSlot.driver` に由来を持たせる)。
- **generate の節点から外側のネットを駆動する場合** (R-9): 規則 (5) の局所番号は generate ブロックの特殊化の中に振り、`inst_slots` は外側のネット (またはその枠) を指す (M2-T17)。

### 4.4 解決の時期と実行順 (§4.4〜§4.7 の領域の中の扱い)
1. **ドライバの枠への `store`**: `RtCtx::store` は `StoreKind::DriverSlot(k)` の信号への書き込みで、枠の値を書いた後、変化があれば**その場で**、
   **書き込まれたビットの範囲 (`ResolvedPlace` の `[bit_lo, bit_lo+width)`) が属する単位の、その範囲だけ**を解き (`net::resolve_unit_range`。R-7 (1))、
   メンバに書いて (変化の検出つき)、メンバの読み手を起こす (M1 の `notify_change`)。M1 の連続代入がネットを書いた直後に読み手を起こすのと同じ時期。
   単位がスイッチ網に入っている (`comp: Some`) か、ネットの遅延がある場合は、その場で解かず §4.9 / §4.11 の事象にする。
   解いた結果を書くのはネットの格納だけで、他のドライバの枠には書かないので、`store` は再帰しない。
2. **強度だけの変化** (R-2): 単位の解決結果を書くとき、4 値の面と強度の面の両方の変化を検出する。
   - 4 値が変わった → M1 の `notify_change` (静的な感度、ゲート、網、動的な待ち合わせ)。
   - 強度の面だけが変わった (4 値は同じ。例 St1 → We1) → **`gate_strength_sens` のゲート** (MOS/cmos のデータ入力) と、そのビットを端子に持つ網 (`Comp`) だけを起こす。
     `@(n)`・`wait`・`$monitor` の比較・静的な感度のプロセス (4 値だけを読む) は起こさない (**Q-2 マネージャ判断、暫定。[要VCS確認 V-116]**)。
   - `%v` の表示の値は常に今の強度の面を読むので、強度の変化を反映する (`$strobe("%v")` 等)。
3. **Active の要素の一般化**: M1 の `active: VecDeque<ThreadId>` を `VecDeque<ActiveItem>` にする。
   ```rust
   pub enum ActiveItem { Thread { th: ThreadId, gen: u64 }, Gate(GateId), Comp(CompId), Pending(PendingId) }
   ```
   - `Gate`: ゲートの入力が変わった (§4.10)。`Comp`: スイッチ網の再計算 (§4.9)。`Pending`: 遅延の事象 (§4.11)。
   - **`Thread` は世代を持つ** (m-11): 取り出したとき `gen` がスレッドの ID の枠の世代 (M1 の `gens`、強制終了でも増やす) と違えば捨てる
     (強制終了したスレッドの古い要素が、ID を再利用した新しいスレッドを早く走らせないため)。未来のスロット・Inactive の要素も同じ方式。
   - 各種類に `queued` の旗を持ち、同じ要素を二重に入れない。`--sched-order=reverse`/`shuffle` は要素の種類によらず同じ規則で取り出す (M1 plan §6.5 規則 7)。
   - 「Active 領域の中の再実行の上限」(M1-T28) をゲートと網にも数える (0 遅延のゲートの発振で止まらない設計を `RT0002` にする)。
   - (v1.10.3、M2-T11c) 表は信号ごとに `(位置, 読み手)` の昇順の列 (`BitSensTable`、位置 = `要素 << 32 | ビット`)。書き込みの前後を比べ、**実際に変わったビットの読み手だけ**を起こす。1 つの変化で起きる順 (GateId 順・CompId 順) は同じ。
     関係の無いビットの変化で早めに列に入ることが無くなったので、0 遅延の競合のグリッチの回数は v1.10.2 までと違うことがある (§4.7 が順を決めない範囲。決定性は保つ)。
   - (v1.10.4、M2-T11d) 連続代入・ポート接続の静的な感度 (`StaticSensTable`) も、本体が読む定数の選択の範囲 `[lo, hi)` を持ち、変わったビットに重なる実体だけを起こす (区間の木)。
     動的な選択、信号全体の読み、関数の呼び出し・値が引数だけで決まらないシステム関数を含む本体は信号全体とみなす。Active の要素の数が変わるので `shuffle` が選ぶ順は前の版と違うことがある。
4. **感度の表を引く費用** (m-12): ゲート・網の感度 (`gate_sens`、`gate_strength_sens`、`comp_sens`) は M1 の `has_watchers` (信号ごとの「見ているものがあるか」) の判定に含め、
   ゲート・網の無い信号では表を引かない (ゲートの無い設計の `store` に費用を足さない。PERF-1)。
5. **§6.5 規則 2 の拡張** (1 回の書き込みで起きるもの): 静的な感度のプロセス (`ProcInstId` 順) → ゲート (`GateId` 順) → スイッチ網 (`CompId` 順) → 動的な待ち合わせ (登録順)。
6. **§6.5 規則 1 の拡張** (時刻 0): (a) 連続代入・ポート接続、(a') 全ゲート (`GateId` 順。入力が変わらなくても 1 回評価する [要VCS確認 V-102])、(a'') 全スイッチ網、(b) `initial`/`always`。
7. 規格は同じ領域の中の順序を決めない (§4.7) ので、これは sv-sim の決定的な選択。

### 4.5 `inout` とポート (§23.3.3)
**判定の順序** (R-4): (1) elab (T8) がドライバ表 v2 を作る → (2) mirgen (T14a) が、ポートコラプスをしない仮定で §4.2 の単位の条件を判定する →
(3) mirgen (T14a の判定、T14b の `inout`) がポートコラプスを決める。**構成員に変数を含むコラプス** (M1 の (i) 入力ポートで親が変数・子がネット、(ii) 出力ポートで子が `output reg`・親がネット) は、
**まとめた実体が §4.2 の条件を満たさないときだけ**行い、満たすなら M1 の `Conn` (連続代入) にする。
例: 子の中に `pullup (in)` があり、親が変数 `r` を入力ポート `in` につないだ場合、コラプスすると変数に連続のドライバがあることになり §4.8 の誤った `EL` エラーになるので、`Conn` にする
(規格では子のポートは別のネットで、親の変数からの連続代入を受けるだけ)。

- **入力・出力ポート**: M1 のポートコラプスの規則 (M1 plan §5.6) のまま (上の変数の例外を除く)。コラプスしない接続の扱いは **U-5 (未回答)**:
  - **案 (a) (M2-R の推奨) VCS に合わせて別名にする**: 両側がネットで、親の側がネットの左辺値 (名前・定数の選択・連結) なら、下の `inout` の 2 (静的な別名) と同じ扱いにする
    (方向の違いは無視する)。親の側が式・変数なら M1 の `PortConn` のまま。
    - 影響: 子の中の `pullup` が出力ポート `.p(bus[0])` を通っても強度が保たれる (他のドライバの St0 と組み合わせて 0。正しい結果、記憶)。
      **ポートの強制** (port coercion、§23.3.3 記憶): 子の中で入力ポートのネットを駆動すると親にも見える (M1 の挙動が変わる。M1 の設計集にこの形は無いが、ivtest には有りうる)。
      幅の違う接続の余りのビットは接続しない (未接続のビットはそれぞれのネットのドライバだけで決まる)。
    - 作業: T14b に「入力・出力の別名」を足す (S 規模)。T8 は「親の側がネットの左辺値か」をドライバ表 v2 の組の候補として記録する (どちらの案でも同じ)。
      M1 の `PortConn` の生成 (`ports.rs`) はこの形では使わなくなる。
  - **案 (b) 規格の連続代入の読みのまま (v1 の計画)**: コラプスしない接続は連続代入 (`PortConn`) で、対象のネットのドライバの 1 つになる (ネットが多重ドライバなら規則 (5) でドライバの枠に書く)。
    - 影響: 部分選択でつないだ入力・出力ポートを通った値の強度は strong になる (子の `pullup` が親で St1 になり、他の St0 と衝突して x。VCS とは違う可能性、記憶)。
      ポートの強制は起きない (M1 と同じ)。
    - 作業: 追加なし。
  - **回答までの扱い**: (b) を既定として T8・T14a を進めてよい (どちらの案でも T8・T14a の作業は同じ)。T14b の着手までに回答が無ければ (b) で実装し、
    (a) は後から T14b の範囲の追加 (S) で入れられる形にする (別名の構築 (下の 2) は `inout` で必ず作るので、適用する接続の種類を広げるだけ)。[要VCS確認 V-89、V-117]
- **案 (a) の実装の既定** (v1.4、ユーザ回答 U-5 = 案 (a)):
  - 別名でつながるネット (メンバ 2 個以上の `NetClass`) は、ポートの向きによらず T14a が 1 つの複数メンバの単位にし、`PortLinkKind::Alias` の接続には `PortConn` を作らない。
  - **幅の違う入力・出力の接続は連続代入 (`Conn`) のまま** (M1 と同じゼロ拡張・符号拡張・切り捨て)。余りのビットを z にするかは VCS の結果 (V-89、`ce89`) で決める。
  - 型が同じネットをつなぎ、外側に遅延・電荷強度の指定が無く内側にあれば、内側の指定を使う [要VCS確認 V-122]。
- **`inout` ポート** (双方向):
  1. 親の側が**単純な名前**で、子のポートが単純なポートで、幅・2/4 値・配列の形が同じ → **コラプス** (格納を共有。M1 と同じ形)。両側のドライバは 1 つの単位に集まる。
  2. 親の側が**名前の定数の選択・連結** (`.sda(bus[0])`、`.d({a, b[3:0]})`)、**子の側のポートが式** (`module m(.p({a, b}))` のポート式、§23.2.2.1。m-19)、または幅が違う →
     **静的な別名**: 子の側の各ビットと親の側の各ビットを同じ単位のメンバにする
     (ビットごとの素集合で、同じ単位に入るビットをまとめ、連続するビットを 1 つのメンバ (`bit_lo`, 幅) にする)。格納は共有しない (解いた値を全メンバに書く)。
     幅が違う場合は、§23.3.3 の代入の規則で揃う下位のビットだけをつなぎ、余りのビットは接続しない (記憶。[要VCS確認 V-88])。
  3. 親の側がそれ以外の式 (演算・関数呼び出し・変数) → `SM`/`EL` エラー (`inout` に接続できるのはネットの左辺値。§23.3.3 推定)。変数を `inout` に接続するのも誤り (記憶)。
- **ネット型の違う接続** (§23.3.3.7 推定「Port connections with dissimilar net types (net and port collapsing)」、**D-3 マネージャ決定**):
  コラプス・別名でできた単位の種別は、構成員の種別から次の規則で決める (記憶。M2-R の記憶と一致):
  1. **支配する型 (dominating) があればその型**: `wire`/`tri` は他のすべての型に従う (相手の型になる)。`supply0`/`supply1` は他の型を従える。
  2. **支配関係が無ければ外側 (親) のネットの型を使い、警告** (`EL` の警告。§2.5 の T8 の範囲)。
  3. 規則 1 の支配関係の表の細部 (wand と wor、tri0 と tri1、trireg と wire 以外の型、supply と wand 等) は記憶なので、
     **組ごとに VCS で確かめる** (V-88 を組ごとに分けた。§11)。結果が違えば表を直す。推測で決めた組は報告に列挙する。`UN` にはしない。
- `tran` で表すことはしない (`tran` は supply を strong に下げる (§28.13) ので、ポートの意味と違う可能性がある。別名の方が速い)。
- VCD・`%m`・階層名: コラプスは M1 と同じく別名 (`SignalAlias`)。静的な別名のメンバはそれぞれ自分の信号として出る (値は同じ)。

### 4.6 pull と定数のドライバ (`pullup`/`pulldown`、`` `unconnected_drive``、`tri0`/`tri1`、`supply*`)
- `pullup (w)`/`pulldown (w)` (§28.10): 定数のドライバの枠 (`SlotFormat::Strength`、値 `Pu1`/`Pu0` か指定の強度) を単位に足す。プロセスもゲートも作らない。
- `` `unconnected_drive pull1/pull0`` (§22.9): その指令の下のモジュールのインスタンスで、**未接続の入力ポート**のネットに `Pu1`/`Pu0` の定数のドライバを足す
  (記憶: 入力ポートだけ。出力・`inout` は対象外) [要VCS確認 V-109]。M1 の `UN0401` の位置 (`design.rs`) を置き換える。
- `tri0`/`tri1`/`supply0`/`supply1`: 単位の種別の暗黙のドライバ (§3.3)。枠は作らない。

### 4.7 `trireg` (§6.6.4 推定、§28.15.2 推定、§28.16.2 推定)
- **格納の形式**: `trireg` の単位は常に `Strength` 形式 (`supply*` と同じ。§3.4 の `Res4` の条件を満たしても使わない)。`Res4` では駆動の `St1` と保持の `Me1` が区別できず、減衰の開始・強度の通知・`strength_of` に解き直しが要るため (v1.3、M2-T3a のレビュー 3a-5)。
- 駆動の解決 `d` (ドライバと暗黙のドライバの `comb`。電荷は入れない) と電荷の値 `c` (直前の値 0/1/X を電荷強度で表した `SVal`) から、集合の定義に合わせて (m-3):
  - `d` が HiZ を含まない → 駆動の状態。値は `d`。
  - `d` = HiZ → 電荷保持の状態。値は `c`。
  - `d` が HiZ を含む曖昧な範囲 (L/H/X で HiZ を含むもの。bufif の制御 x で駆動した場合) → **`d` の両端 (HiZ を除く) と `c` を含む最小の範囲**。曖昧な駆動が取りうるのは「端の強さで駆動」か「切断 (電荷が見える)」で、駆動されていれば電荷の強さによらず駆動の値になるため (§6.6.4)。さらに、その結果 `r` に、`r` の 4 値を電荷強度で表した値をもう一度合わせる (v1.6。同じ駆動のまま解き直しても強度が変わらないようにするため)。例: 電荷 Me1 を StH で駆動 → `[Me1, St1]`、電荷 La1 を WeX で駆動 → `[La0, La1]` (x)。v1.5 で訂正 (v1.2 の `comb(Wire, d, c)` は、電荷より弱い駆動の値を消してしまう)。
    このとき電荷の値は、その結果の 4 値 (0/1/X) で更新する [要VCS確認 V-84]。
- 減衰 (`trireg #(rise, fall, decay) t;`): 保持の状態に入った時刻 + 減衰時間に「X にする」事象 (`Pending`、§4.11) を予約し、その前に駆動されたら取り消す。
  減衰の値と時刻の細部 (減衰中の X の強度、保持に入ったのが X の場合) は [要VCS確認 V-84]。
- スイッチ網の中の trireg (容量の共有、Figure 6-2/6-3) は §4.9.2。
- **`force`/`release`** (v1.9、V-125): `force` 中は駆動の状態。`release` の後に駆動が無ければ、上書きの最後の 4 値 (z なら x) を電荷として保つ。減衰の起点は `release` の時刻 (§4.9.6。網の有無によらない)。
- 初期値: X (保持の状態で始まる。記憶)。

### 4.8 `uwire` と変数の多重ドライバ (elab、M2-T8)
- `uwire` (§6.6.2 推定): コラプス・別名をした後で、同じビットのドライバが 2 つ以上なら `EL` エラー [要VCS確認 V-112]。
- 変数 (§6.5): 連続のドライバ (出力ポートの接続を含む) が 2 つ以上、または連続のドライバと手続きの書き込みの両方がある → `EL` エラー (M1 の `UN0302` の変数の場合を置き換える)。
  §4.5 の判定の順序 (R-4) により、子のポートのネットのドライバを親の変数のドライバとして数えることは無い。
- ネット: `UN0302` を出さない (解決する)。

### 4.9 スイッチ網 (`tran`、`rtran`、`tranif0/1`、`rtranif0/1`、§28.8、§28.13、§28.14) (v1.9 で作り直し)
**v1.8 までの定義をやめた理由** (T11 のレビュー B-1): 「源ごとに独立に最も強い経路で届く」定義では、途中の節点で負けた値が節点を通り抜ける。
`St1 –tran– supply0 –tran– c` では、supply0 で負けた `St1` と、`tran` で Su→St に減衰した `St0` が c で並び `StX` になる (期待 `St0`)。
v1.9 は「**スイッチは端子のネットの値を通す**」(§28.8、§28.13 の考え方。記憶) を定義にする。まとめると **「負けた値は通らない。引き分けは両方通る」**。

§4.9.1〜§4.9.2 が仕様 (性質)、§4.9.3 以降が実装。**参照モデル (T11b-ref) は §4.9.3 と §4.9.4 を読まずに書く**。

#### 4.9.1 節点の値の定義 (駆動だけ)
**世界** (曖昧さを全部決めた網): 次を 1 つずつ選んだもの。
- 各節点の自分の駆動 `own[n]` (枠と暗黙のドライバの `comb`。電荷は入れない) の点: 範囲の下端・上端と、範囲が HiZ を含むなら HiZ。
- 制御が x/z のスイッチのオン/オフ (スイッチごとに独立。同じ制御信号でも相関は見ない。V-131)。`tran`/`rtran` は常にオン。
- 上書き (`force`) の値が x の節点: 強度 strong の **0 の世界と 1 の世界の 2 つ** (HiZ の世界は無い。v1.10)。x でない上書きは選ぶものが無い。
- 「範囲が HiZ を含む」は §3.1 の尺度で判断する。`StX`・`SuX` のような x も HiZ の位置を含むので、`own` が x の節点には駆動されない世界がある (§4.7 の単独の trireg と同じ扱い)。x の値の**上書きだけ**は必ず駆動。

**確定した網の解**: 節点ごとの強さ `S(n)` (0 = 届かない) と側の集合 `D(n) ⊆ {0, 1}` で、次の全部を満たすもの。`r_e` はスイッチ e の減衰 (§3.5)、辺は両向き、オフのスイッチは無いものとする。
- **(P1) 強さ**: `S(n) = max( |own(n)|, max { r_e(S(m)) | e = (m, n) がオン } )`。
- **(P2) 側**: `S(n)` に等しい強さで来るものの側の集合を `A(n)` とする。すなわち、`|own(n)| = S(n) > 0` なら own の側、`r_e(S(m)) = S(n) > 0` の各 m について `D(m)` の全部。
  `|A(n)| = 1` なら `D(n) = A(n)`。`A(n) = {0, 1}` なら、`wire` 系 (tri0/tri1/supply/trireg を含む) は `{0, 1}`、`wand` は `{0}`、`wor` は `{1}`。
- **(P1') 空でない側**: `S(n) > 0` と `D(n) ≠ ∅` は同値 (v1.10。駆動の無い `tran` の輪で「強さだけある解」を除く)。
- **(P3) 支え** (エコーの禁止): `D(n)` の各側 v には、**`own` の側が v である節点か、上書きの値が v である節点**から始まり、各節点が v を `D` に持ち、各段で (P1) の等号が成り立つ有限の鎖がある。
  自分の値が輪を回って戻るだけの値は認めない (駆動の無い `tran` の輪は HiZ)。
- **上書きされた節点** (§4.9.6) は (P1)〜(P3) を課さず、上書きの値 (強度 strong) に固定する。隣にはその値を `r_e` を通して渡す。z なら何も渡さず、値も中継しない。

**節点の値** `d(n)` = 全世界・全部の解についての、解の値の hull。解の値は `S = 0` → HiZ、`{0}` → `S` の 0、`{1}` → `S` の 1、`{0,1}` → `[S の 0, S の 1]`。

**存在と一意性**
1. `S` は一意: (P1) と (P3) から、`S(n)` は「駆動から n までの経路で減衰した強さの最大値」。減衰は強さを増やさず順序も保つので、輪を回る経路は単純な経路を超えず、最大値は有限個の経路で決まる。
2. `wire` 系だけの網では `D` も一意: 「(P1) の等号が成り立つ辺だけのグラフで、源 (`|own| = S` の節点) から届く側」そのもの。
3. `wand` だけを含む網: 0 は止められないので 0 の届く範囲が先に決まり、1 は「0 の届いた `wand`」で止まるので次に決まる。一意。`wor` だけの網も対称に一意。
4. `wand` と `wor` が同じ強さで混ざる網だけ、解が 2 つ以上になりうる (例 `a=St1 –tran– wand –tran– wor –tran– b=St0`: 中の 2 つが両方 0、または両方 1)。0 側と 1 側は互いに相手を止めるだけなので、
   「0 が最も広い解」と「1 が最も広い解」が必ずある (交互に計算して収束する)。値はその hull (上の例は全部 `StX`)。規格に規則は無いと思われる (推定)。

**エコー・輪・減衰・引き分け**: 自分の値が戻ってきても `S` は増えず、側も自分が既に持つものだけなので影響しない (`wand`/`wor` では負けた側が戻らない)。
抵抗スイッチは強さを下げるだけで、下がった先で他の値に負ければそこから先に出ない。引き分けは、`wire` では負けた側が無いので両方の側が先へ伝わる。

**レビュアの試作の規則との関係**: `S` を全源まとめて求め、`r(S(m)) = S(n)` の辺だけを通す試作は、`wire` 系だけの網では (P1)〜(P3) と同じで一意。
`wand`/`wor` では、一意だが、負けた側もその節点を通す (`wand` のバスで負けた 1 が先へ出る)。B-1 と同じ種類の誤りなので (P2) に直した。

**扱いの注意** (推定、V-130): `wire` の衝突 (`St0` と `St1` が網の中で出会った節点) の先の `wand` には 0 と 1 の両方が届いたとみなし、結果は `St0`。
一方、1 つのネットの 2 つのドライバの衝突は §3.2 の範囲 `StX` (どちらか分からない値) なので、その先の `wand` は `StX` になる。
値 x の `force` の先の `wand` も `StX`。間に `tran` を 1 個はさむかどうかで値が変わるので、V-130 で両方の形を確かめて一緒に決める (Q9-1)。

#### 4.9.2 trireg と電荷 (§6.6.4 推定、Figure 6-3 の考え方、記憶)
駆動は、減衰した弱いものでも、電荷に必ず勝つ (§6.6.4 推定: 駆動されていれば駆動の値)。そこで 2 段で定義する。
1. 駆動だけの解 (§4.9.1) を求める。ある世界で `S(n) = 0` かつ上書きされていない節点を、その世界で「**駆動されていない**」と呼ぶ。
2. 世界ごとに、駆動されていない節点と、その間のオンのスイッチだけの網を作り、`own` の代わりに電荷 (trireg の直前の 4 値 0/1/x を自分の容量の強度で表したもの。x は 0 か 1 の両端を選ぶ) を置いて、
   (P1)〜(P3) で解く。`c(n)` = 「n が駆動されていない世界」全部の、この解の値の hull (そういう世界が無ければ「無し」)。
3. **値**: `c(n)` が無し → `d(n)`。`d(n) = HiZ` → `c(n)` (保持)。それ以外 (曖昧な駆動) → `d(n)` の両端 (HiZ を除く) と `c(n)` の hull。
   この 3 つ目の節点が trireg なら、さらに結果の 4 値を自分の容量の強度で表した値を合わせる (§4.7、v1.6 と同じ)。単独の trireg では §4.7 と一致する。
- **容量の違う共有** (W-11): 大きい容量が勝ち、負けた小さい電荷はその節点より先に出ない [要VCS確認 V-85、V-129]。同じ容量の逆の値は x (その強度の X)。共有で勝った値は 4 値だけを覚え、強度は自分の容量になる
  (W-11 でスイッチを切った後の t2 は `Sm1`)。trireg でない節点も、つながった trireg の電荷の値になる (V-85)。
- **保持の状態** (減衰の起点): `d(n) = HiZ`。上書き中は保持ではない。
- **収束** (v1.8 の決定を引き継ぐ): 1 回の `solve` の中で、結果の 4 値を次の電荷にして、全節点の値が変わらなくなるまで 2〜3 を解き直す (駆動の解 1 は変わらない)。
  例: t1 = `trireg (large)` 保持 1 –tran– n (own = `[Sm0, We1]`) は、1 回目 t1 `LaX`・n `14X`、解き直すと n も `LaX`。
  止まることの保証: 2 回目の解き直しからは、次の電荷を「前の電荷と新しい 4 値の hull」にする (増えるだけなので必ず止まる)。検算では追加 1 回を超えた網は無い (§4.9.7)。

#### 4.9.3 計算法 (`net::switch::solve`)
(下の計算は、§4.9.5 の「部分」1 つに対して行う。)
**下端と上端を 1 回ずつ、強さの大きい順に求める。** 制御 x/z のスイッチの組を総当たりしない (v1.7 の総当たりと「8 個まで」の上限はやめる)。
```
low(own, 辺):                       // 各節点の d(n).lo を求める。own は下端の点
  上書き・電源の値は最初から確定とし、隣へ配る
  for s in 7, 6, .., 1:
    Z = 強さ s で 0 が届く未確定の節点   (オンの辺と x/z の辺を通る。同じ s のまま進む辺で広げる)
    O = 強さ s で 1 が届く未確定の節点   (オンの辺だけを通る)
    // wor は「1 が届いていれば 0 を止める」、wand は「0 が届いていれば 1 を止める」。
    // wor があるときだけ、O = 空 から Z → O → Z … と変わらなくなるまで繰り返す (0 が最も広い解)
    値の確定: Z の節点は -s、Z に無い O の節点は +s
    隣へ配る (減衰後の強さが s より小さい隣。同じ s のまま進む隣は上の Z・O で済んでいる):
      **Z の節点からは 0** (オンの辺と x/z の辺へ)、**O の節点からは 1** (オンの辺だけへ)。
      両方に入る節点 (wire の引き分け) からは**両方**を配る  (v1.10。例 Pu1 –tran– Pu0 –rtran– wand の wand は We0)
high = 0 と 1、wand と wor を入れ替えた low
```
- **下端・上端の 2 回で足りる理由** (単調性): 尺度を 0 側から 1 側へ並べた順序で、ある節点の own の点を上げると、全節点の下端・上端は下がらない。
  (`wand` と `wor` が混ざって解が 2 つ以上のときは、「0 が最も広い解」の下端と「1 が最も広い解」の上端についての主張。)
  *証明*: 強さの大きい順の帰納法。上げた網で n に「強さ t の 0」があれば、その鎖をたどる。元の網でも源の 0 は同じかそれ以上に強く、鎖の途中で消えるのは、より強い 1 だけがそこにある場合に限る。
  その 1 は (t より大きい強さの帰納法の仮定で) 上げた網にもあるので矛盾。1 側も対称。同じ強さで `wand`/`wor` が止める場合は、0 と 1 の範囲を交互に求める各段で包含が保たれる。
  よって全源の下端の組が下端を、全源の上端の組が上端を与え、中間の点・混ざった組を調べる必要は無い。
- **制御 x/z のスイッチも 2 回で足りる理由** (`wire` 系だけの網): `low` の答え `L` に対し、x/z のスイッチのうち**両端とも `L` が 0 側のものだけをオン**にした世界を取る。
  両端が 0 側の辺は `low` でも 0 を通し、どちらかが 1 側か HiZ の辺は `low` で 0 を通しても負けたか、通していない。したがって `L` はその世界の解の下端そのもので、`L` は実際に起きる。
  逆に、どの世界の下端も `L` 以上 (0 はどのスイッチも通れ、1 は必ずあるスイッチしか通れないとしたため。上と同じ帰納法)。上端も対称 (オンにするスイッチの組は下端のときと違ってよい。値は全世界の hull なので、下端と上端が別の世界で実現すれば足りる)。**よって x/z のスイッチが何個あっても正確**。
  v1.7 の反例 (`St0 –tran– Pu1 –tranif1(x)– Pu0`) も `650` になる。
- **`wand`/`wor` と x/z のスイッチが同じ部分にある場合だけ**は、2 回では正しい範囲より広いことがある (例: `wand` (own `StX`) –tranif1(x)– b=St0。b は正しくは `St0`、2 回では `StX`)。
  - 部分 (オフでないスイッチでつながった節点の集まり) ごとに、x/z のスイッチの数 k と作業量 `2^k × (節点 + 2 × 辺)` を求め、**作業量が 65,536 以下 (かつ k ≤ 16) なら**、オン/オフの組ごとに `low`/`high` を解いて hull を取る (正確)。
  - 超えたら x/z のまま 2 回で解く。**保証: 強度の範囲は正しい範囲を必ず含む。4 値は正しい値か x** (電荷があっても同じ)。上限は 1 回の `solve` の時間を抑えるため。
    - 上限を超えた x は制御に戻って残ることがあり、網の大きさで値が変わるので、**その網で最初に超えたときに 1 回だけ注記 (note、`RT0020`) を出す** (網の節点の名前を 1 つ付ける。出したかどうかは `SchedState` に持つ。m9-4)。
- **電荷の段**: 「必ず駆動されている節点」= own が HiZ を含まない節点、値が z でない上書きの節点 (x を含む)、`Rail` から、オンの辺で届く節点 (上書きの節点は通り抜けない)。それ以外の上書きされていない節点が `c(n)` を持つ。
  その節点と間の辺だけの網で、own を電荷に替えて `low`/`high` を解く。x/z の辺はそのまま渡す (駆動の段と同じ理由で正確。`wand`/`wor` の総当たりのときは組ごとに求める)。
- **費用**: 1 回が O(節点 + 辺) (強さ 7 段のバケツ)。駆動 2 回 + 電荷 2 回 (+ 解き直し)。源の数・x/z のスイッチの数に依らない。
  例外は `wor` (`high` では `wand`) のある部分で、Z と O の計算を繰り返す分が掛かる (最悪で節点の数に比例した回数。ふつうは 2〜3 回)。上の作業量の上限はこの回数を含まない見積もりだと、コードのコメントに書く (m9-3)。
- **決定性**: 値は性質で決まり、節点・スイッチの番号の順に依らない。反映は節点の番号順。

#### 4.9.4 網の構築と電源の境界 (M-1)
節点 = 単位のビット `(UnitId, bit)`、辺 = スイッチ 1 個。**値が `Su0`/`Su1` に確定する supply の単位は節点にせず、境界 (`Rail`) にする**。`Rail` をまたいで連結成分をつながない。
```rust
/// スイッチの端子 (v1.9)。
pub enum SwitchTerm {
    /// 網の中の節点の番号 (Component.nodes.start からの相対)。
    Node(u32),
    /// 網の外の電源。値は常に、supply0 の単位なら Su0、supply1 の単位なら Su1 (§28.13)。bit は単位のビット。
    Rail { unit: UnitId, bit: u32 },
}
pub struct SwitchInfo { pub kind: SwitchKind, pub a: SwitchTerm, pub b: SwitchTerm, pub ctl: Option<SwitchCtl>, pub inst: InstId, pub span: Span }
```
- **`Rail` にできる条件** (v1.10、mirgen が判定し検証器が確かめる): 種別が `Supply0`/`Supply1` で、(a) 反対の側を supply の強さで駆動しうるタップが無い (枠の `strength` の反対の側が `Supply` でない)、
  (b) メンバの信号がどれも `Overridable` でない (`force` の対象でない)。満たさない supply は**ふつうの節点** (`comp: Some`、own に暗黙の `Su0`/`Su1` を含む) として網に入れる。
  - `Rail` の値は定数なので、読むのに強度の面は要らず、変化の通知も要らない (v1.9 の `rail_sens` はやめた)。時刻 0 の順序にも依らない。
  - 実行時に対象が決まる `force` (VPI/UCLI、M9/M10) を入れるときは、この条件の (b) を見直す (§14.3 の `force` のリスクと同じ)。
- **境界なしと同じ値になる理由** (与えられた制御の値での 1 回の解について): `Rail` の own は `Su0`/`Su1` の点で強さは 7。スイッチを通った値は最大 6 (§28.13: supply → strong) なので、(P1) と (P2) から節点の値は own だけで決まり、
  網の側から変わらない。隣には `r_e(own)` を渡すだけなので、スイッチごとに別の「値の固定された節点」に分けても他の節点の値は同じ。制御が網の値に依る場合の順序は §4.9.5。
- **V-111** (supply0 に `Su1` のドライバ): 値が `SuX` になりうるので節点にする。own は `SuX`、隣は `tran` を通して `StX`。`St1` 等のドライバは `Su0` に負けて値が変わらないので `Rail` のまま。
- **mirgen (T14b)**: 両端とも `Rail` のスイッチは何も変えないので表に入れない。連結成分は節点の間のスイッチだけで作る。別名 (§4.5) の結果の種別が supply の単位も同じ条件で判定する。
  単位の全ビットを 1 つの網に入れる規則 (ベクタの単位) は変えない (網の中は部分ごとに解く。§4.9.5)。
- **検証器**: (1) `Rail` の単位は範囲内、種別が `Supply0`/`Supply1`、`Strength`、`comp: None`、`bit` は**単位の**幅の中 (配列・別名でも信号のビットではない)、上の条件 (a)(b) を満たす。
  (2) 網に入るスイッチは少なくとも片方が `Node` で、`Node` の番号は同じ網の節点の範囲内。(3) 両端とも `Rail` のスイッチは誤り。(4) supply の単位は、節点になっているか、`comp: None` かのどちらか (既存の「全ビットが節点」の規則と同じ)。
- **切れないもの**: `wire vdd; assign vdd = 1'b1;` や `pullup` で作った電源は強さが 6 以下で、網の側から値が変わりうるので切らない (切ると値が変わる)。この形では 1 回の `solve` が設計のスイッチ数に比例する。
  遅ければ「変わった節点とつながる部分だけを解く」改善を後のタスクで行う (§13.1 の M2-T11c と一緒に判断)。

#### 4.9.5 再計算の時期・順序と反映 (v1.10)
- **時期**: 網の中の単位のドライバの枠が変わった、制御 (`comp_sens`) が変わった、網の節点が上書き・解放された、trireg の減衰が起きた → `ActiveItem::Comp(c)` を 1 回だけ入れる。
- **部分ごとに、制御を読み直して解く** (R9-1)。網の全節点を古い制御で解いて一度に書くと、互いに制御し合う節点 (たすき掛けのインバータの q と qb) が同時に反転し続けて止まらない。
  別々の網なら 1 つずつ書かれて落ち着くので、スカラで書くかベクタで書くかで動作が変わってしまう。
```
solve(c):                       // queued の旗は取り出したときに下ろしてある
  todo = 全節点;  dirty = {}
  step(n): 制御の**今の値**を読み、n からオフでないスイッチをたどって部分 P を作る (先に解いた節点を含んでよい)
           §4.9.1〜§4.9.3 で P を解き、P の節点の値を番号順に書く。todo と dirty から P を除く
           書いて 4 値が変わった節点が制御するスイッチ (この網の中) の端子のうち、todo に無いものを dirty に入れる
  while todo が空でない:  step(todo の最小の番号)
  while dirty が空でなく、延べ作業量が上限以内:  step(dirty の最小の番号)
```
  - 部分の順は節点の番号の昇順で決定的 (`--sched-order` に依らない)。順で結果が変わるのは、同時に解放したラッチのような本来の競争だけ (規格が順序を決めない範囲、§4.7)。
  - `dirty` の段の上限は、1 段目の延べ作業量 (節点 + 辺) の 2 倍。残っても落とさない: 制御が変わったので `comp_sens` が網をもう一度入れてあり、次の `Comp` で続きが解ける。その間に他の Active の要素も動ける。
  - 「節点 → それが制御するスイッチ」は、runtime が起動時に MIR から作る派生の表 (MIR には足さない。状態ではないのでスナップショットに入れない)。
  - **費用**: ベクタ 1 本で書いた N 段のインバータの鎖でも、番号が昇順・逆順・乱数のどれでも N に比例する (下の検算)。レビュー案 (昇順に 1 回だけ) では逆順が二次のまま残るので、`dirty` の段を足した。
- **ゲートや連続代入を通る帰還** (v1.10.2): 同じ区切りでの再実行が 64 回 (`COMP_FRONT_AFTER`) を超えた網だけ、`fifo` のとき Active の先頭に入れる。たすき掛けの 2 つのゲートが
  どちらも古い値を読んで同時に反転し続けるのを防ぐ (両側が同じ値から保持に入る SRAM セル)。64 の倍数の再実行では末尾に入れ、発振を止めるはずの他の要素を動かす。
- 総当たりの費用も作業量の合計に入れる (実測でふつうの 1 単位の約 1/10 の時間なので 1/8 に割り引く)。`dirty` の段の上限には入れない (v1.10.2)。
- **本当の発振** (リング、en = 1) は `RT0002` で止める (正しい動作)。大きい網で止まるまでの時間を抑えるため、網の再実行は **`1 + 延べ作業量の合計 / D` 回** (D = `max(16, ceil(4·N² / max_delta))`、N = 節点の数 + スイッチの数) と数えて上限 (`max_delta`) と比べる。4·N² は、電源が節点の発振しない鎖に約 0.42·N² の作業量が要る (T11b の実測) ため。
- 各節点の値を単位の強度の面とメンバに書き (変化の検出つき、R-2 の通知)、trireg の電荷と保持の状態を更新する (§4.7)。ネットの遅延のある単位は予約する (§4.11)。遅延は節点の表示の値に掛かり、網の中を伝わる値には掛からない。
  予約しただけの値は制御の値をまだ変えないので、`dirty` にも入れない。
- **初期化** (§4.12 の 3) でも同じ手順。変化事象は起こさず、時刻 0 の評価 (§4.4 の 6) でもう一度解く。
- 網が無い単位 (ほぼ全部) はこの処理を通らない。

#### 4.9.6 網の中のネットへの `force` (m-2) [要VCS確認 V-125]
- **`force` 中**: 上書きされたビットの節点は、上書きの 4 値を強度 strong で表した値 (`from_logic(v, STRONG)`。z は HiZ、x は `StX`) に固定する (x は §4.9.1 のとおり 0 の世界と 1 の世界)。自分のドライバも、スイッチから来る値も効かない。
  隣にはその値を渡す (`tran` なら `St`、`rtran` なら `Pu`)。**スイッチの先は上書きではなく駆動**なので、先に別のドライバがあれば普通に組み合わさる (先に `St0` があれば x)。z への `force` はその節点で網を切る。
  ベクタの一部のビットだけの `force` は、そのビットの節点だけに効く。別名の全メンバへの展開 (T12-fix の `targets()`) は先に済んでいるとする。
- **再計算**: `force`・`OverrideWrite` (右辺の追従)・`release` の対象が網の単位なら、その網を入れる。4 値が同じでも強度が変わりうるので必ず入れる。
- **強度の面**: 網の単位では、上書き中のビットにも上書きの値を書く (遅延の予約を使わない)。前に予約した遅延の値が後で来ても、上書き中のビットには書かない (メンバにも強度の面にも)。
- **`release`**: 上書きを外して、**その場で網を解き直す** (`release n;` の次の文で解決後の値が読める。§10.6.2 推定)。解放したビットは遅延を使わずに書き、予約中の値があればそのビットを新しい値に直す。他の節点の書き込みはふつうの反映。
- **trireg**: `force` 中は駆動の状態とみなす (減衰は進まず、取り消す)。`release` の後、ドライバの駆動があればその値、無ければ**上書きの最後の 4 値を電荷として保つ** (z だったら x)。減衰の起点は `release` の時刻。
  T12 の今の動作 (単独の trireg は `force` の前の電荷に戻る) とは違う。同じ trireg の動作がスイッチの有無で変わらないように、**単独の trireg も T11b でこの規則にそろえる** (直前の値を保つという §4.7 の `c` の定義どおり)。
- `force` の対象になる supply は `Rail` にしない (§4.9.4 の (b))。ふつうの節点として同じ規則に従う。

#### 4.9.7 検算の結果 (計画作成時、2026-12-22)
計画エージェントが Python で、(ア) (P1)〜(P3) を満たす `(S, D)` の全割り当ての総当たり、(イ) 単純な経路の列挙による世界ごとの解、(ウ) §4.9.3 の計算法を別々に書いて比べた。**外部のシミュレータ・規格の本文とは比べていない**。
| 比べたもの | 網の数 (乱数) | 結果 |
|---|---|---|
| (ア) と (イ)、節点 ≤ 3、確定した網 | 2,500 | 解の集合が全件一致。支え (P3) を外すと 974 個で余分な解が出る (エコー)。`wand`/`wor` の混在で解が 2 つの網が 4 個 |
| (イ) と (ウ)、`wire`、制御 x を含む、節点 ≤ 6、スイッチ ≤ 7、上書きを含む | 410,611 | 全件一致 (2 回の計算だけ、総当たりなし) |
| (イ) で範囲の全点を選ぶ形と (ウ) | 4,000 | 全件一致 (中間の点は要らない) |
| (イ) と (ウ)、`wand`/`wor`、制御は確定 | 517,347 | 全件一致 |
| (イ) と (ウ)、`wand`/`wor` と制御 x、総当たりなしの 2 回 | 203,261 | 1,774 個で広い (4 値の違い 1,362 個)。全件で正しい範囲を含む |
| (イ) と (ウ) (電荷・上書きを含む。`wand`/`wor` + 制御 x は組の総当たり) | 741,539 | 駆動・電荷とも全件一致。解き直しは追加 1 回まで |
| 同上、v1.10 の定義 (上書きの x は 0 と 1 の世界だけ、上書きは必ず駆動) | 969,216 | 駆動・電荷とも全件一致。解き直しは追加 1 回まで |
| **定義に依らない基準** (レビューの E-1): `tran`/`tranif` だけ・supply なし・1 種類のネットの網を、オンのスイッチで縮めた 1 本のネットの `comb` と比較 (制御 x は組の hull)。`wire`/`wand`/`wor` | 249,285 | 全件一致 |
| (イ) と (ウ) (電荷・上書きを含む)、`wand`/`wor` + 制御 x を総当たりなしの 2 回で | 107,566 | 600 個で広い。全件で正しい範囲を含み、4 値は正しい値か x |
| 電源・上書きの節点をスイッチごとに切り分けた網と、切らない網 | 40,000 | 全件一致 |

**固定の網の値** ((P1)〜(P3) で追った理由を右の欄に書いた。(イ)(ウ) の出力と一致)。`W-1`〜`W-12` は test-plan §7 の番号で、**値はすべて今のまま変わらない** (途中で負けた値の先に、強さの並ぶ節点が無いため)。
| ID | 網 (節点の順) | 値 | 旧定義 | 理由 |
|---|---|---|---|---|
| W-1 | St1 –tran– b –rtran– c –rtran– d –rtran– e | St1 St1 Pu1 We1 Me1 | 同じ | 源が 1 つ |
| W-2 | Su1 –tran– b –rtran– c | Su1 St1 Pu1 | 同じ | 7→6→5 |
| W-3 | St1 –tranif1(ctl)– Pu0、ctl = 0 / 1 / x | St1 Pu0 / St1 St1 / St1 56X | 同じ | x: 下端 Pu0 (オフ)、上端 St1 (オン) |
| W-4 | St0 –tran– b –tran– St1 | StX StX StX | 同じ | 全部 S = 6、引き分けが両方伝わる |
| W-5 | St0 –rtran– b –tran– St1 | St0 St1 St1 | 同じ | b では St1 > Pu0。a には Pu1 が来て負ける |
| W-6 | We0 –tranif0(x)– Pu1 | 35X Pu1 | 同じ | b には We0 が来ても負ける |
| W-7 | Su1 –rtranif1(x)– b | Su1 PuH | 同じ | オフなら HiZ、オンなら Pu1 |
| W-8 | ひし形 (a St1; a–rtran–b–rtran–d; a–tran–c–rtran–d) | St1 Pu1 St1 Pu1 | 同じ | d は max(We1, Pu1) |
| W-9 | St1 –tranif1(x)– b –tranif1(x)– We0 | St1 36X 36X | 同じ | b・c: 下端 We0、上端 St1 |
| W-10 | StL –tran– Pu1 | 65X 65X | 同じ | 下端 St0、上端は HiZ を選んで Pu1 |
| W-11 | trireg La1 –tranif1(c)– trireg Sm0、c = 0 → 1 | La1 Sm0 → La1 La1 | 同じ | 電荷 4 > 1 |
| W-12 | St0 –rtran– Pu1 | St0 PuX | 同じ | b で Pu0 と Pu1 が引き分け。a へは We |
| B-1a | St1 –tran– supply0 –tran– c | StX Su0 **St0** | c StX | supply0 の D は {0} だけ。a は St1 と、来た St0 の引き分け |
| B-1b | supply1 –tran– supply0 –tran– c | Su1 Su0 **St0** | c StX | 同上 |
| B-1c | St1 –rtran– supply0 –rtran– c | St1 Su0 Pu0 | 同じ | 旧定義でも We1 が Pu0 に負ける |
| B-1d | 共有電源の CMOS インバータ 2 個 (vdd gnd o1 o2)、入力 (0,1) / (1,1) / (x,1) / (x,0) | o1 o2 = St1 St0 / St0 St0 / StX **St0** / StX **St1** | x があると o2 も StX | 電源が値を中継しない |
| B-1e | 同じインバータの 3 段の鎖、入力 x → 0 → 1 | xxx → 101 → 010 | xxx のまま | 1 段ずつ x が消える |
| B-1f | trireg Me1 –tran– trireg Sm0 –rtran– w | Me1 Me1 **Sm1** | w SmX | Sm0 は 2 番目の節点で負ける |
| — | St1 –tran– m (`wand`) –tran– St0、m –tran– c (順に a m b c) | StX St0 **St0 St0** | b、c StX | 1 は m で負ける。a は自分の St1 と、来た St0 の引き分け |
| — | 同じ形で m が `wor` | **St1** St1 StX **St1** | a、b、c StX | 対称 |
| — | St0 –tran– `wand` –tran– `wor` –tran– St1 | **St0** St0 St1 **St1** | StX St0 St1 StX | 端の節点に負けた側が戻らない (T2 の単体テスト `wired_kind_of_node_is_used` の期待が変わる) |

**時間の進み方の検算** (v1.10、§4.9.5。Python の模型で、網を `fifo`・`reverse`・乱数 20 通りの順に取り出す。スカラ (別々のネット) とベクタ (1 本) の両方)
| 回路 | v1.9 (全節点を一度に) | v1.10 |
|---|---|---|
| たすき掛けの弱いインバータ、q = qb = 1 から解放 | ベクタで止まらない | 全部の順で落ち着く (q ≠ qb)。その後の書き込み・保持も正しい |
| トランジスタの NAND の SR ラッチ、S = R = 0 → 1 | ベクタで止まらない | 同上 |
| 等化トランジスタつきの SRAM 列 (弱いインバータ)、両側に 0 を書いて閉じる → 書き込み → プリチャージ → 等化 → 読み出し | スカラでもベクタでも止まらない | 全部の順で落ち着き、読み出しも正しい |
| 伝送ゲートのラッチ、弱いインバータの SRAM の書き込みと保持 | 正しい | 同じ値 |
| `tranif` (St) のインバータの SRAM への書き込み | x のまま | x のまま (St どうしの衝突。強度モデルの帰結) |
| リング (en = x / 0 / 1) | x / 確定 / 止まらない | 同じ (発振は正しい) |

同時に解放したときにどちらに倒れるかは、スカラの `fifo` と `reverse` でも違う (本来の競争)。ベクタでは番号順で決まる。

ベクタ 1 本の N 段の鎖で、入力を 1 回変えたときに解いた節点と辺の延べ数 (スカラは N = 16/64/256 で 48/192/768):
| 番号の順 | v1.9 (N = 16 / 64 / 256) | 昇順に 1 回だけ (レビュー案) | v1.10 (`dirty` の段つき) |
|---|---|---|---|
| 昇順 | 768 / 12,288 / 196,608 | 96 / 384 / 1,536 | 96 / 384 / 1,536 |
| 逆順 | 768 / 12,288 / 196,608 | 768 / 12,288 / 196,608 | 141 / 573 / 2,301 |
| 乱数 | 768 / 12,288 / 196,608 | 384 / 5,760 / 93,696 | 135 / 567 / 2,295 |

- 規格との整合は記憶による。VCS の確認項目は V-85〜V-87、V-125〜V-131。CI の Icarus との照合は M2-T11b-icarus (§13)。結果が違えば (P2) の表か減衰の表だけを直せばよい形にしてある。

### 4.10 ゲート (§28.3〜§28.7、§28.9、§28.10)
- **表で持つ**: ゲートはインスタンスごとの実体 `GateInfo` (MIR の本体を作らない)。runtime の `net::gate` が評価する。
  ```rust
  pub struct GateInfo { pub kind: GateKind, pub pins: Range<u32> /* gate_pins: 出力 → 入力の順 */, pub strength: DriveStrength,
                        pub delay: Option<DelaySpec>, pub inst: InstId, pub span: Span }
  pub enum GateKind { Nary(GateFn), Buf { inv: bool }, Bufif { inv: bool, ctl_high: bool },
                      Mos { ctl_high: bool, resistive: bool }, Cmos { resistive: bool } }
  pub struct GatePin { pub sig: SignalId, pub elem: Option<u64>, pub bit: u32, pub out: Option<GateOut>,
                       pub reads_strength: bool /* MOS/cmos のデータ入力 (R-2) */ }
  pub enum GateOut { Direct /* ネットに直接書く (§4.2 を満たさない出力) */, Slot(DrvSlotId) }
  ```
  `pullup`/`pulldown` は定数のドライバ (§4.6)、`tran` 系は網の辺 (§4.9) なので `GateInfo` にしない。
- **端子**: 出力はネットの左辺値 (スカラのネットかビット選択)。入力が式 (信号のビット以外) なら、mirgen が隠れたネット (`SignalKind::Hidden`) と、
  それを駆動する連続代入を作ってつなぐ (ゲートの評価は信号のビットだけを読む)。端子の未宣言の識別子は暗黙のネット (§6.10、`` `default_nettype``。m-8、T5)。
- **評価**: 入力 (`gate_sens`、強度の変化は `gate_strength_sens`) が変わる → `ActiveItem::Gate(g)` → 入力を読み
  (MOS のデータは強度付き: 単位の強度の面、`Res4` なら「4 値 + s」(§3.4)、単位でなければ「4 値 + strong」)、
  §3.6 の関数で出力を求め、出力 (直接か枠) に書く。遅延があれば §4.11 の予約。
- 出力の 4 値が z/L/H になりうるゲート (bufif/notif/MOS/cmos) の出力のネットは、§4.2 の 3 により単位 (`Strength`) になる。
  `and` 等で既定の強度・1 ドライバなら直接書く (ゲートの多い設計でも単位を作らない)。
- 強度の指定 (Table 28-2「Valid gate types for strength specifications」) とゲートの種類の組み合わせの検査は sema (M2-T5)。
- **ゲートの配列** (§28.3.5〜§28.3.6 推定、Figure 28-1) は M2b (§6.2 と同じ分配の規則)。

### 4.11 遅延 (§10.3.3 推定、§6.7、§28.16、Table 28-9)
- **ネットの遅延と単位の分割** (v1.3): 選択と予約は解決単位ごと。`select_delay_scalar`/`select_delay_vector` のどちらを使うかは、単位の幅ではなくメンバの信号の宣言の幅で決める。`inout` の部分接続や `tran` でベクタが複数の単位に分かれると、単位ごとの選択がベクタ全体の選択と違いうる [要VCS確認 V-99]。
- **遅延の形**: `#d`、`#(rise, fall)`、`#(rise, fall, turnoff)` (各値は min:typ:max 可)。
  ```rust
  pub struct DelaySpec { pub rise: u64, pub fall: u64, pub turnoff: Option<u64> }  // 刻み (全体の精度) に変換済み
  /// スカラ (ゲートの出力、スカラのネットへの連続代入、ネットの遅延のビット) の Table 28-9 (記憶):
  /// 新しい値が 0 → fall、1 → rise、z → turnoff (無ければ min(rise, fall))、x → min(rise, fall, turnoff)。
  pub fn select_delay_scalar(d: &DelaySpec, new: Logic) -> u64;
  /// ベクタの連続代入・ベクタのネットの遅延 (§10.3.3、記憶。R-1): 非 0 → 0 (全ビット 0) なら fall、全ビット z へなら turnoff、
  /// それ以外 (x を含む) は rise。ゲートの「x → 最小」をベクタに当てはめない [要VCS確認 V-99]。
  pub fn select_delay_vector(d: &DelaySpec, old: ValueRef, new: ValueRef) -> u64;
  ```
- **慣性遅延** (§10.3.3、§28.16 の記憶。R-1): ドライバ (連続代入の葉・ゲートの出力・単位のネットの遅延) ごとに「予約中の更新」を 1 つだけ持つ。新しい値を評価したら:
  1. 予約中の更新があり、**新しい値が予約中の値と同じなら何もしない** (予約の時刻を動かさない。例 `assign #5 y = a | b;` で時刻 0 に a が 1、時刻 2 に b が 1 → y は時刻 5 に 1)
     [要VCS確認 V-115]。
  2. それ以外は予約中のものを取り消し、新しい値が今の出力の値と違えば `now + 遅延` に予約し直す (遅延より短いパルスは消える) [要VCS確認 V-99]。
  予約は `SchedState` の表 (`PendingId` → (対象, 世代, 値のワード列)) と未来のスロットの `ActiveItem::Pending` で、取り消しは世代の不一致で表す (M1 の待ち合わせの世代と同じ方式)。
  予約の鍵: 連続代入は `ResolvedPlace` (同じネットの別々の部分代入を区別する)、ゲートは `GateId`、ネットの遅延は `UnitId`、減衰は `UnitId`。表は `BTreeMap` (反復順を使わない)。
- **遅延 0** (m-9 (a)): `assign #0 w = a;`、`#0` のゲート・ネットの遅延は「遅延なし」と同じに扱う (Inactive にしない) [要VCS確認 V-99]。
- **連続代入の遅延** `assign #5 w = a;`: 本体が `Inst::DriveDelayed { dst, src, delay }` (§5.4) を実行する。遅延の式は定数でなくてよい (本体の中で評価し、M1 の `Delay` と同じ換算で刻みにする。§5.4)。
- **宣言と同時の代入の遅延** `wire #5 w = a;` (M2-T14a-fix): ネットの遅延ではなくその代入の遅延 (§10.3.3 記憶)。他のドライバの遅延には足さない。判定は宣言子ごと (`wire #5 w = a, x;` の `x` はネットの遅延)。`trireg #(r, f, decay) t = a;` の 3 番目は減衰。
- **ネットの遅延** `wire #5 w;`: 単位の解決の結果を、ネットの遅延で予約してからメンバに書く (§4.2 の 4 で単位になる)。連続代入の遅延と足し合わさる [要VCS確認 V-100]。
- **ゲートの遅延**: `GateInfo.delay` (定数。非定数は `UN`、M2 の制限)。
- **`tranif`/`rtranif` の遅延**: M2 の制限の `UN` (m-7。§1.3)。`tran`/`rtran` は遅延を持てない (sema の `SM` エラー)。
- **min:typ:max の選択** (§11.11、§28.16.1 推定): `--delays=min|typ|max` (既定 typ) と VCS 互換の `+mindelays`/`+typdelays`/`+maxdelays` を driver が受け、
  `TyOptions` に渡して sema の型検査が `MinTypMax { chosen }` を選ぶ (M1 の V-38 の決定の拡張)。手続きの遅延 `#(1:2:3)` にも効く [要VCS確認 V-107]。
  ivtest の `-Tmin`/`-Tmax` はこのオプションに写す (M2-T4 が meta に残し、M2-T16a が配線)。

### 4.12 時刻 0 の初期化 (M1 plan §5.5 の拡張)
1. 全信号の既定の初期値 (M1)。**ドライバの枠**: プロセス・ゲートのドライバは X、定数のドライバは定数。単位のメンバ: X (ドライバがあれば) か Z (無ければ)、trireg は X。
2. 変数宣言の初期化子 (M1)。
3. **全単位を初期化モードで解く** (変化事象なし。`tri0`/`supply*`/`pullup` の値がプロセスの開始前に入る)。スイッチ網も同様 (§4.9.5 の手順)。
   このため `tri1`・`pullup` のネットの `always @(posedge n)` は時刻 0 に起きない (M1 の変数の初期化子と同じ扱い) [要VCS確認 V-118]。
4. プロセスの起動 (M1) とゲート・網の時刻 0 の評価 (§4.4 の 6)。

---

## 5. 手続きの機能

### 5.1 `force`/`release`、`assign`/`deassign` (§10.6)
**意味** (記憶。[要VCS確認 V-90〜V-93]):
- `assign v = e;` (変数とその連結のみ。選択は不可。§10.6.1 推定): 解除 (`deassign`) まで `v` は常に `e` の値で、手続きの代入は効かない。`deassign` の後は値を保ち、次の手続きの代入で変わる。
- `force x = e;` (変数全体またはネット、ネットの定数のビット・部分選択、それらの連結。§10.6.2 推定): `release` まで `x` は `e` の値。`assign` より優先。
  - ネットの `release`: すぐにドライバの解決の値に戻る。
  - 変数の `release`: 値を保つ (次の代入で変わる)。ただし `assign` が有効なら `assign` の値に戻る。
  - **連続のドライバを持つ変数** (SV §6.5 で合法な、連続代入・出力ポートで駆動される変数。m-21): ネットと同じ扱い。`force` 中もドライバの値を枠に残し、`release` でドライバの値に戻る
    [要VCS確認 V-91]。M2 (Verilog-2005) では出力ポートの接続で生じうる (§4.5 の R-4 の `Conn` の場合など)。
- 右辺が変われば追従する (連続代入と同じ)。右辺に automatic 変数を書けない (§6.21、記憶。sema のエラー、m-18)。
- `force`/`assign` の左辺に変数のビット選択・配列の要素は書けない (記憶。sema のエラー)。

**MIR** (M2-T3a、R-8):
```rust
/// 上書きの位置。**特殊化ごとの表** (SpecInfo.overrides: IndexVec<OverrideSiteId, OverrideSite>)。本体の命令はこの番号で指す。
pub struct OverrideSite { pub kind: OverrideKind /* Force | Assign */, pub targets: Vec<SigPlace> /* 局所番号 + 定数の選択だけ */,
                          pub body: Option<ProcId> /* ProcKind::Override の本体。右辺に信号が無ければ None (m-18) */,
                          pub sens: Option<SensId>, pub span: Span }
Inst::Force { site: OverrideSiteId, src: Operand }        // 右辺はこの場で評価済み。すぐに効く
Inst::Release { site: OverrideSiteId }
Inst::ProcAssign { site: OverrideSiteId, src: Operand }
Inst::Deassign { site: OverrideSiteId }
Inst::OverrideWrite { site: OverrideSiteId, src: Operand } // ProcKind::Override の本体の中だけ (検証器が確かめる)
ProcKind::Override { site: OverrideSiteId }               // entry: WaitEvent(sens) → 右辺を評価 → OverrideWrite → entry へ
```
- `StoreKind::Overridable` は**インスタンスごと (信号ごと)** のまま (対象の信号は `targets` の局所番号を各インスタンスで引いたもの)。

**runtime** (`svsim-runtime::override`、M2-T12):
- 上書きの状態は `SchedState` の `BTreeMap<SignalId, OverrideState>` (ビットごとの持ち主 = **`(InstId, OverrideSiteId)`** (R-8) と種類、追従のスレッド)。
- `force`: 対象のビットの今の上書きを置き換え、値を書き (変化事象あり)、追従のスレッド (`ProcKind::Override`) を切り離して起動する (前のスレッドは強制終了、§5.2 の仕組み)。
  右辺に信号が無い (`body: None`) なら追従のスレッドは作らない。**すぐに効く**ので、同じプロセスの次の文で値が見える (右辺は `Inst::Force` の前に評価してある)。
- 上書き中のビットへの `store` (手続きの代入、NBA の反映、ドライバの解決の結果) は、そのビットを書かない (`StoreKind::Overridable` の信号だけ確かめる)。
- ネット (と連続のドライバを持つ変数) の `release`: 単位を解き直す (§4.2 の 6 によりドライバの値が枠に残っている)。スイッチ網の中のネットと電源、trireg は §4.9.6 (v1.9)。
- 対象は静的に分かる (`force` 文の左辺。テストベンチからの階層名 `force tb.dut.x = 1;` も elab で解決済み) ので、`StoreKind::Overridable` は mirgen が付ける。
  コラプスしたポートの名前に `force` すると、共有した格納 (= 接続したネット全体) が上書きされる [要VCS確認 V-90]。

### 5.2 `disable` (§9.6.2 推定)
**意味** (記憶): `disable blk;` は名前付きブロック `blk` を実行中のすべての活性化を終わらせ、各々はブロックの次の文から続ける。`disable t;` はタスク `t` の
すべての実行中の呼び出しを終わらせ、呼び出し側は呼び出しの次から続ける (output/inout の書き戻しの有無は [要VCS確認 V-94])。
ブロックの中で起動した fork の子も終わる。**切り離したスレッド** (§5.3 の代入内イベントの子、§5.1 の `force` の追従) は殺さない (予約済みの NBA と同じく、文の効果として扱う。記憶。m-10 (b)) [要VCS確認 V-96]。

**下ろし方** (mirgen、M2-T16):
1. **自分を囲むブロックの disable** (よくある「break/continue」の使い方): 対象が同じ本体の中で `disable` を囲む名前付きブロックで、間に fork の子の境界が無く、
   **そのブロックがタスク・関数の本体の外にある** (m-10 (a)。タスクの中のブロックは複数のスレッドが同時に実行しうるので、他のスレッドの活性化も止める必要がある) →
   `Terminator::Jump(ブロックの出口)`。runtime を通らない。
2. **関数の中** (m-10 (c)): 関数の中の自分を囲むブロックへの `disable` は 1 の形 (Jump) で許す (関数は 1 回の呼び出しの中で完結し、`run_func` の活性化は runtime の列に無いため)。
   それ以外 (関数の中からタスク・外のブロックを disable) は M2 の制限の `UN` [要VCS確認 V-96]。
3. **それ以外** (他のプロセスから、タスク、タスクの中のブロック、階層名 `disable top.u.blk;`): `Terminator::Disable { target, next }`。
```rust
pub enum DisableTarget { Scope { inst: InstTarget, scope: MirScopeId }, Task { inst: InstTarget, func: FuncId } }
/// 特殊化ごと (Body.regions。R-8 の確認: 本体と同じく特殊化で共有し、インスタンスは InstTarget と活性化の inst で決まる)。
pub struct Region { pub scope: MirScopeId, pub blocks: Vec<BlockId> /* 昇順 */, pub exit: BlockId, pub children: Vec<ProcId> }
// Body.regions: IndexVec<RegionId, Region>。ScopeInfo.region: Option<(CodeRef, RegionId)>
```
**runtime** (M2-T15): `RtCtx::disable(th, inst, target)`:
- 全スレッドを `ThreadId` 順に見て、活性化の列の中で「(コード, インスタンス) が対象の領域を持ち、再開位置 (最上位なら `resume`、それ以外は `call_block`) が領域の中」の
  最も外側の活性化を探す。見つかれば、その上の活性化を降ろし (フレームを返す)、その活性化の `resume` を出口にし、待ち合わせ・遅延の予約を無効にし (世代)、
  領域の中で起動した fork の子 (`Region.children` の本体のスレッドで、親がこのスレッド) を強制終了し、Active の末尾に入れる。タスクの場合は、タスクの活性化を降ろして呼び出し側の `next` に。
- **強制終了** (`kill_thread`、T12 が作る): 待ち合わせの登録を無効に (世代を上げる)、Active・未来のスロット・Inactive の中の要素を世代で無効に (§4.4 の 3、m-11)、
  子を再帰でなく作業リストで終了、フレームを返す、親の `join_pending` を減らす。§5.1 の追従スレッドの終了と §5.3 にも使う。
- 自分自身が対象の中にいた場合、runtime が `resume` を出口に書き換えるので、interp は `Disable` の後で**局所の状態 (今のブロック・フレーム・活性化) を読み直して**、
  スレッドの最上位の活性化から続ける (T15 の申し送り)。
- 決定性: 見る順は `ThreadId` 順、起こす順もその順。

### 5.3 代入内のイベント制御 (§9.4.5、Table 9-3、Figure 9-1)
- **ブロッキング + `repeat`** `a = repeat (n) @(posedge c) b;`: 「`t = b` → 回数 `k = n` → `k` 回のイベント制御のループ → `Store a = t`」(M1 の代入内イベント制御の下ろし方の拡張)。
  回数が 0 以下・X/Z の扱いは [要VCS確認 V-97] (暫定: 待たずにすぐ代入。記憶)。
- **ノンブロッキング** `a <= @(posedge c) b;`、`a <= repeat (n) @(...) b;`: 右辺の値と左辺の動的な添字をこの場で評価し、**切り離したスレッド**を起動する。
  子は値をフレームに持ち、イベントを (n 回) 待ってから `ScheduleNba` する。起動した側は待たずに次の文へ進む [要VCS確認 V-98]。
```rust
ProcKind::Detached { parent: CodeRef }                 // 親のフレームを参照しない (値は引数でコピー)
Inst::Spawn { proc: ProcId, args: ArgRange }           // args を子の autos の先頭にコピーして Active の末尾に入れる
// RtCtx::spawn_detached(&mut self, inst: InstId, proc: ProcId, init: &[ValueRef<'_>]) -> Result<ThreadId, RuntimeError>
```
- 子のスレッドは `Halt` で終わる。親が先に終わってもよい (M1 のフレームの参照数の上に作る。`join_none` (M7) の土台)。`disable` では殺さない (§5.2)。

### 5.4 遅延付きの駆動 (§4.11 の命令)
```rust
Inst::DriveDelayed { dst: SigPlace /* 規則 (5) の局所番号 */, src: Operand, delay: [Option<Operand>; 3] /* rise, fall, turnoff */ }
// RtCtx::drive_delayed(&mut self, dst: ResolvedPlace, src: ValueRef<'_>, delays: &[u64]) -> Result<(), RuntimeError>
```
- 遅延の値の換算 (m-9 (b)): interp は M1 の `Terminator::Delay` と同じ換算 (そのスコープの timescale の単位 → 精度に丸め → 全体の精度の刻み。X/Z は 0、M1 plan §6.1) をしてから
  `drive_delayed` に渡す。換算の関数は M1 の `Delay` と共有する。

---

## 6. 階層 (M2b)

### 6.1 generate (§27)
**方針**: **generate ブロックの実体 1 個を、インスタンス木の節点 1 個として扱う** (`InstKind::GenBlock`)。各節点は自分の特殊化を持ち、
generate ブロックの中の宣言・手続き・連続代入・インスタンス・ゲート・サブルーチンはその特殊化のものになる (M2-R で妥当と評価)。
- 理由: (1) M1 の「本体は特殊化ごと、信号は `inst_slots` で引く」の仕組みがそのまま使える (generate のループの各回は別の節点・同じ特殊化を共有しうる)。
  (2) 外側の宣言の参照は、M1 の下向きの階層参照と同じ「位置ごとの局所番号 + インスタンスごとの解決先」(M1 plan §5.1 規則 (3)) で表せる。
  (3) `%m`・VCD のスコープ・階層名 (`top.gen[2].u.x`) がインスタンスの階層名 (`InstInfo.hier_name`) で自然に出る。
- 代案 (モジュールの特殊化の中で項目を展開し、宣言を (宣言, generate の経路) で番号付けする) は、型検査の単位 (`TypedModule` の `DeclId` 添字) と
  MIR の番号付けを全部作り直すことになるので採らない。

**HIR** (M2-T6):
```rust
define_index!(pub struct GenBlockId;); define_index!(pub struct GenConstructId;);
pub enum GenConstruct {
    Loop { genvar: DeclId, init: ExprId, cond: ExprId, step: ExprId, block: GenBlockId, span: Span }, // §27.4
    If { cond: ExprId, then_: Option<GenBlockId>, else_: Option<GenBlockId>, span: Span },          // §27.5
    Case { sel: ExprId, items: Vec<(Vec<ExprId>, Option<GenBlockId>)>, default: Option<GenBlockId>, span: Span },
}
pub struct GenBlockDef { pub label: Option<Symbol>, pub ext_name: Symbol /* label か genblk<n> (§27.6) */,
                         pub scope: ScopeId /* ScopeKind::GenBlock */, pub owner: Owner, pub constructs: Vec<GenConstructId> }
pub enum Owner { Module, Gen(GenBlockId) }   // Decl・ProcDef・ContAssign・InstanceDef・GateDef・SubrDef・DefparamDef に付ける
// ModuleDef に gen_constructs / gen_blocks / top_gens (モジュール直下の構成) を足す
```
- 名前解決は M1 と同じく 1 つの `ModuleDef` の中の字句のスコープ (generate ブロックのスコープは外側のスコープの子)。genvar の参照は定数。
- **名前の無いブロックの名前** (§27.6、記憶): スコープの中の generate の構成に 1 から番号を振り、名前の無いブロックは `genblk<n>`。明示の名前と衝突したら番号の前に `0` を足して避ける [要VCS確認 V-103]。
- **直接の入れ子** (§27.5、記憶): 条件の generate のブロックが `begin`〜`end` の無い条件の generate だけからなる場合は、別のスコープを作らない。
- 1364-2005 の `generate`〜`endgenerate` の領域は意味を持たない (§27.3)。

**elab** (M2-T9): 段階 1 で、モジュールのインスタンスを作るときに generate の構成を評価する。
- ループ: genvar の初期値・条件・更新を定数評価 (燃料あり)。同じ値が 2 回出たら `EL` エラー (§27.4、記憶)。各回の節点の名前は `<ブロック名>[<値>]`。
- 条件・case: 選ばれたブロックだけ節点を作る。
- 子の並び: モジュール (またはブロック) の中のインスタンスと generate の構成をソースの順に (前順の番号付けが決定的になる)。
- **特殊化の鍵**: `(ModuleId, 単位 = モジュール | GenBlockId, モジュールのパラメータの値, 外側の genvar の値の列, 上向きの解決の署名 (§6.4))`。
- 型検査: generate ブロックの特殊化の `TypedModule` は、外側の特殊化の宣言の型を引き継ぎ、自分の宣言を genvar の値で型付けし直す。
- **generate の節点からのドライバ** (R-9): generate ブロックの中の連続代入・ゲート・`pullup`・ポート接続が外側の宣言を書く場合
  (`SiteKey::Outer(DeclId)` の書き込み。例 `for (i…) assign bus[i] = …;`、generate で作るゲートの配列、パッドの配列の `inout`) のドライバのひな形を、ドライバ表 v2 に入れる。
  ひな形の書き込み先は節点を `InstId` で持つ形 (T8 が作る形、§13.3) なので、M2a の単位の判定 (T14a) はそのまま使える。

**mirgen** (M2-T17): generate ブロックの特殊化の局所番号は、自分の持ち物の宣言 (規則 (1)) と、外側の宣言の参照 (規則 (3) と同じ。elab が `SiteKey::Outer(DeclId)` の位置を足す)、
外側のネットへの駆動の位置 (規則 (5)、§4.3)。外側のサブルーチンの呼び出しは `InstTarget::Hier` で祖先の節点。
generate の節点のゲート・pull・単位の表の構築も T17 (M2a の T14a/T14b の関数を、generate の節点に対しても呼ぶ)。
`ScopeKind::GenBlock`、`InstInfo.kind` を VCD (`$scope` の種類、暫定 `begin` [要VCS確認 V-103]) と `%m` が使う。

### 6.2 インスタンスの配列 (§23.3.3.5 推定、ゲートは §28.3.5〜§28.3.6 推定)
- `m u[3:0] (...)` は 4 個の節点 `u[3]`…`u[0]` (範囲の左から順に作る)。
- ポートの接続の分配 (記憶): 実引数の幅 = ポートの幅 × 個数 なら、左の添字の要素に上位のビットから順に分け、= ポートの幅なら全要素に同じ式、それ以外は `EL` エラー [要VCS確認 V-104]。
- ゲートの配列も同じ規則で `GateInfo` を個数ぶん作る。
- 名前 `u[2]` は階層名・`%m`・VCD に出る [要VCS確認 V-104]。

### 6.3 `defparam` (§23.10.1 推定)
- 反復: (1) 今のパラメータで木を作る (generate の展開を含む)、(2) 全 `defparam` の右辺を、書かれたスコープで定数評価し、左辺の階層名を木で解決する、
  (3) 上書きの表 `(インスタンスの階層名, パラメータ) → 値` を更新し、変わったら (1) からやり直す。上限 (既定 16 回) で収束しなければ `EL` エラー。
- 優先 (記憶): `defparam` は `#(...)` の上書きより優先 [要VCS確認 V-105]。同じパラメータへの複数の `defparam` は [要VCS確認 V-105] (暫定: ソースの順で後のもの)。
- 制限 (記憶): generate ブロック・インスタンスの配列の中の `defparam` は、その外の階層のパラメータを変えられない → `EL` エラー。`localparam` は変えられない。

### 6.4 上向き・別トップの階層参照、階層名のパラメータ参照 (§23.6、§23.8)
- **解決** (段階 1.5、インスタンスごと): 1 つ目の名前を、M1 の (1) スコープの外側へ、(2) 自分のモジュール名、に加えて
  (3) 祖先を下から順に、各段で**そのモジュールの中のスコープの名前 (兄弟を含む子のインスタンス、名前付きブロック、generate ブロック、タスク・関数)**、次にその祖先のインスタンス名・モジュール名 (§23.8、Figure 23-2。記憶)、(4) トップのモジュール名、で探す。
  兄弟のインスタンス (`b` の中の `u1.v`、`u1` は親の子) は今は `EL0008` (見つからない) になり未対応と区別できないので、必ず設計集に入れる (M2-T14a-slot のレビューで発見)。
  単純名のタスク・関数の呼び出しで自分のモジュールに無いものも上向きに探す (§23.8、記憶) [要VCS確認 V-106]。
- **特殊化の分割**: 上向き・別トップの参照の解決先の (特殊化, 宣言) の列を特殊化の鍵に入れる (同じモジュール・同じパラメータでも、上向きの参照の先の型が違えば別の特殊化)。
  下向きだけの特殊化は M1 と同じ鍵のまま (分割しない)。
- **パラメータの階層名参照** (`u1.W`): 定数でない文脈では、解決先のパラメータの値 (定数) として読む (値を特殊化の鍵に入れる)。
  範囲・パラメータの値などの定数式の中の階層名は誤り (記憶) → `SM`/`EL` エラー。

### 6.5 階層名の途中の選択 (§23.6、§23.7)
- パーサ (`parser/expr.rs`) の `UN0215` (hierarchical name with a select) を外し、`name[定数式]` の要素を読む (M2-T6)。`HierSeg` に添字の式を足す。
- elab が、generate のループの節点 `gen[2]` とインスタンスの配列の要素 `u[2]` に解決する。添字は定数 (範囲外は `EL` エラー)。

### 6.6 function/task の残り
M1 で関数・タスクの本体の機能 (automatic、再帰、時間を消費するタスク、下向きの階層名の呼び出し) は済んでいる (M1 plan §1.3)。M2 で足すのは組み合わせだけ:
上向き・別トップの呼び出し (§6.4)、generate ブロック・配列の要素の中のサブルーチンの呼び出し (`gen[1].f()`、§6.5)、`disable` によるタスクの終了 (§5.2)、
generate の中の定数関数 (genvar を引数に)。新しい MIR の形は要らない。

---

## 7. システムタスク
- **ファイル I/O** (M2b、M2-T13、D-1 決定) (§21.3): `$fopen` (モードなし → MCD、モードあり → fd。記憶)、`$fclose`、`$fdisplay*`/`$fwrite*`/`$fstrobe`/`$fmonitor`、`$fflush`、`$fgetc`、`$feof`。
  MCD 1 は標準出力 (`OutputSink`)。値の割り当ては [要VCS確認 V-108]。`$fstrobe`/`$fmonitor` は M1 の Postponed の仕組み (合成関数) を使う。
  - ファイルの表は `Simulation` の中でアリーナの外 (ファイルハンドル)。**M4 でチェックポイント・再実行の対象に入れる** (再実行で書き直さない、PLAN §8.1 の DPI と同じ考え)。
  - ファイル名はカレントディレクトリ基準。コーパスの runner はケースごとの一時ディレクトリで実行する (M2-T4/T18)。
  - 表に無い I/O 関数 (`$fgets`、`$fscanf`、`$sscanf`、`$ungetc`、`$fseek` 等) は、M2-T4 の計測 (`UN0213` の名前別の件数) を見てマネージャが決め、足すなら T13 の範囲に S 規模で追加する (**D-2 決定**)。
- **`$writememh`/`$writememb`** (§21.5、M2b)。
- **数学関数** (§20.8、Table 20-4 推定、M2b): `$ln`/`$log10`/`$exp`/`$sqrt`/`$pow` (C の数学関数と同じ値)。定数関数の中でも使える (表の `constant: true`)。
- **`%v`** (M2a、M2-T16a): §3.7 の書式を `systask/format.rs` に。
  - **引数の MIR の形** (R-3、M2-T3a): `SysArg` と `SysArgSlot` に「強度付きで読む場所」を足す。
    ```rust
    SysArg::StrengthOf { place: SigPlace }                     // ネットの名前・定数の選択 (階層名を含む)
    SysArgSlot::StrengthOf { place: SigPlace }                 // $strobe/$monitor の合成関数の引数
    // runtime: SysArgValue::Strength { sig: SignalId, elem: Option<u64>, bit_lo: u32, width: u32 }
    ```
    mirgen (T14b) は、書式の `%v` に対応する引数が**ネットの左辺値の形** (名前・定数の選択) ならこれを使い、それ以外の式は従来の `Val` (書式化では「4 値 + strong」)。
    検証器は `StrengthOf` が `%v` の位置にだけあることを確かめる。`$monitor` の比較 (M1 の N-20) は 4 値の値だけで行い、強度だけの変化では表示しない (Q-2、V-116)。
  - 値はネットの強度の面 (`RtCtx::strength_of(sig, elem, bit)`)、`Res4` の単位は「4 値 + s」、単位でないネットと変数は「4 値 + strong」(Z は HiZ)。

---

## 8. 2 つの実行モードと後続への配慮 (PLAN §9.1)
- **MIR は両モードで共有**: ネットの解決・ゲート・スイッチ網・上書きは `NetTable` と `SpecInfo.overrides` の**宣言的な表**で、厳密モードの runtime がそれを解く。
  高速モード (M11) は同じ表を読んで次の判定ができる (PLAN §9.1 の表の「強度・inout」)。v1 の (a) は bufif を `Res4` に含めていて §4.2 の 3 と矛盾していたので直した (m-4):
  - (a) mux に変換できる単位: `Res4` の単位 (ドライバが既定の強度の連続代入のトライステート `en ? d : 'bz`) と、`Strength` の単位のうち**ドライバが bufif/notif と既定の強度の連続代入だけ**で、
    pull・強度の指定・MOS・スイッチ網・trireg を含まないもの。判定に要るドライバの種類は `DriverSlot.driver` (→ `DriverInfo.kind`) と `GateInfo.kind` から読める。
  - (b) それ以外 (強度・スイッチ網・trireg・`force` を含む単位) は、そのモジュールを厳密エンジンに回す。
- **遅延**: `DriveDelayed`・`GateInfo.delay`・`NetUnit.delay` は値として持つだけなので、高速モードは無視できる (DUT 内の遅延無視)。
- **厳密モードの正しさを優先**: M2 は厳密モードのみ。表に高速モード用の欄は足さない (M11 で必要なら足す)。
- **JIT (M5)**: §2.4。`StoreKind::Plain` の信号はインラインで書ける。ドライバの枠・単位のメンバ・上書き対象は runtime 呼び出し。ゲートは表のまま (翻訳は任意)。
- **並列 (M6)**: §2.4。`ActiveItem` の順序はキー (時刻、領域、通し番号) で定義されているので、パーティションの番号を含むキーに一般化できる。

---

## 9. テスト

### 9.1 設計集の追加 (`tests/designs/`、別個体、Icarus の期待出力は CI)
M1-T9b と同じく、sv-sim の実装を読まない別の実装エージェントが書く (M2-T7 が M2a、M2-T21 が M2b)。期待出力は CI の `icarus-designs`/`icarus-golden` で作り、
マネージャがログから取り込む (STATUS 2026-12-04 の手順)。**プッシュはユーザが手元で行う** (2026-12-14 (2)) ので、往復の回数を減らすため設計はまとめて渡す。

| 区分 | 必須の設計 (**必須項目をすべて含み、合計 15 本以上**。1 本で複数の項目を兼ねてよい) |
|---|---|
| M2a (必須 16 項目) | (1) **open-drain バス**: I2C 風、`assign (strong0, highz1)` 3 つ以上 + `pullup`、衝突と解放 (2) **双方向バス**: `inout` を 2 段の階層で通し、`assign bus = oe ? d : 'bz` と `bufif1` の両方、読み戻し (3) `wand`/`wor`/`triand`/`trior` (4) `tri0`/`tri1` と未駆動 (5) `supply0`/`supply1` (6) `trireg` の電荷保持 (減衰なし) (7) 強度の表示 `%v` (pull と strong の衝突、bufif の制御 X) (8) **tran 網**: `tran`、`tranif1`、`rtran` の連鎖 (9) MOS スイッチ (`nmos`/`pmos`/`cmos`。pull で駆動したネットをデータ入力にし、強度の変化 (R-2) を含める) (10) 全 n 入力ゲートと `buf`/`not` の複数出力 (11) ゲートの遅延 (rise/fall/turnoff) (12) 連続代入の遅延の慣性 (短いパルス、予約中と同じ値の再評価 (R-1)) とネットの遅延 (13) `force`/`release` (ネット・変数・階層名) (14) `assign`/`deassign` (15) `` `unconnected_drive pull1`` (16) `inout` の部分選択の接続 (`.sda(bus[0])`) |
| M2b (必須 15 項目) | (1) generate のループ (カウンタの配列) (2) 条件・case の generate (パラメータで構成を切り替え) (3) 入れ子の generate と名前の無いブロック、`%m` (4) generate ブロックの中の項目への階層名 (`gen[1].r`) (5) インスタンスの配列とポートの分配 (6) ゲートの配列 (7) `defparam` (8) 上向きの階層参照とタスク呼び出し (9) パラメータの階層名参照 (10) `disable` (break の形、他のプロセスから、タスク) (11) `a <= @(posedge clk) b` と `repeat` (12) ファイル I/O (`$fopen`/`$fdisplay`/`$fclose`、書いたものを `$fgetc` で読み戻して表示) (13) `$writememh` → `$readmemh` (14) 数学関数 (15) generate + `inout` (パッドの配列。generate のループで外側のバスを多重駆動する (R-9)) |

- 規則は M1 と同じ (競合なし、6 つの実行順で同じ出力、`known_diff` は ID と理由付き)。VCD を比べる設計を各区分で 3 本以上。
- **Icarus の既知の弱点** (記憶): trireg の減衰、強度の細部 (`%v` の書式) は Icarus と VCS で違う可能性がある。違えば `known_diff` (`ICARUS:<種類>` か `V-<n>`) にし、VCS 確認に回す。
- U-5 の回答で挙動が変わる形 (部分選択でつないだ入力・出力ポートを通る pull、ポートの強制) は、回答が出るまで必須の設計に入れない。

### 9.2 ivtest の Compare 段階と目標
- **Compare の実装** (M2-T4): ivtest のドライバ (`vvp_reg.pl` 等、GPL) の**挙動を読んで** (コードは写さない。M1-T20 と同じ)、ゴールド (`gold=`)、
  順序を問わない比較 (`unordered=`)、出力ファイルの比較 (`diff=`)、ゴールドの無い `normal` のケースの判定 (出力の文字列の規則) を `svsim-corpus` に実装する。
  正規化は `svsim-difftest` の Icarus の行の規則を共有する (corpus から difftest に依存してよい。difftest は sv-sim の crate に依存しないので循環しない)。
  `-Tmin`/`-Tmax` は §4.11 のオプションに写す (meta に残し、T16a が配線)。
- **`regress-fsv.list` の上書き** (m-22): 今のアダプタは `regress-vlg.list` の名前に `regress-fsv.list` の行を重ねる (M1-T30 K-b)。Compare でゴールドを使うとき、
  fsv の行のゴールドが SV の版の期待と食い違わないかを基準の計測と一緒に確かめ、どちらの行のゴールドを使うかを `ivtest-baseline.md` に書く。
- **基準の計測** (M2-T4、M2 の最初): M1 の HEAD で Compare 込みの全段を測り、`docs/milestones/M2/ivtest-baseline.md` に記録する。
- **M2 の部分集合 `corpus/subsets/ivtest-m2.txt`** (M2-T4 が基準の計測から作り、以後固定): 基準の計測で、最初のエラーが §1.4 の M2 の `UN` コード
  (`UN0201`〜`UN0211`、M2 の `UN0213`、選択の `UN0215`、`UN0301`〜`UN0303`、`UN0401`) のケース。UDP (`UN0001`) と SV は入れない。M2a/M2b の機能で 2 つに分けて記録する。
  - **分母の注意** (Q-3): 「最初のエラー」で選ぶので、M2 の機能を直しても後ろに M3 の機能 (SV の構文など) があって通らないケースが分母に入る。
    基準の計測では「M2 の `UN` を全部外したら次に出る診断」までは分からないので、M2a の途中 (T19a) で再計測し、M3 の機能で止まるケースの件数を別に記録する。
- **目標** (**要ユーザ確認 U-2、未回答**。推奨の数値は基準の計測の後に分母と合わせて見直す前提):
  - M2a の受け入れ: `ivtest-m2` のうち M2a の機能のケースの **70% 以上**が最終判定 `AsExpected` (Compare 込み)。
  - M2b の受け入れ: `ivtest-m2` 全体の **80% 以上**が `AsExpected`。
  - 数値と独立に必須 (U-2 の回答によらない): 全件 panic 0・時間切れ 0。基準の計測で `AsExpected` だったケースが `AsExpected` でなくなったら、すべて理由を test-report に書く (回帰の禁止)。
  - `AsExpected` でないものは段階・原因の種類で分類して test-report に記録する (M1-T29 の形)。
  - U-2 で「分母から M3 の機能で止まるケースを外す」と決まった場合は、M1 の S-1 (案 A) と同じく部分集合の規則を変え、外したケースを test-report に一覧する。

### 9.3 sv-tests
- 回帰の禁止: Preprocess の段階判定 918/924 以上、S-1 129/137 以上、全段で `Unexpected` 0、panic 0・時間切れ 0 (M1 の値)。
- Elaborate/Simulate の段階判定の増加を記録する (目標なし。chapter-6.6、10.6、23、27、28 の件数を別に出す)。

### 9.4 VCS 確認用テスト集 (V-79〜V-118)
- §11 の項目を `tests/vcs-check/` に足す (M2-T20 が M2a の項目、M2-T22 が M2b の項目。M1-T32 と同じ形: `vcs_check_v.v` の行、1 実行 1 項目の `vcs_check_ce.v`、必要なら新しいファイル)。
  `provisional.txt` に sv-sim の暫定を書き、CI の `icarus-vcs-check` で Icarus でも流す。ユーザが業務環境の VCS で実行できる状態にしてマネージャが渡す (**U-4、未回答**)。
- **望ましい時期** (M2-R の意見): 強度の項目 (V-81、V-82、V-110、V-113、V-114) と網 (V-85〜V-87) は **T11 の前**、他の M2a の項目は M2a の受け入れの前に VCS の結果があるとよい
  (D-4 の定義と §4.9 の解き方を確かめられる)。T20 を波 3 に置くのはそのため。

---

## 10. 受け入れ基準

### 10.1 共通 (M2a と M2b の両方で確認)
- **A-1** rustc 1.97.0 で `cargo build/test --workspace --locked`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`、`cargo deny check licenses bans sources` が通る。
- **A-2** GitHub Actions の CI (既存のジョブ全部) が緑。`corpus-parse` (定期) と `icarus-designs` の最新の実行が緑。
- **A-3** 全 crate に `#![forbid(unsafe_code)]`、`unsafe` なし、外部 crate の集合が M1 と同じ。
- **A-4** 診断コードが一意、全コードに doc コメント。§2.5 の範囲に収まっている。
- **DET-1** 決定性: 全設計 (M1 + M2) を 2 回実行して**出力が同じ** (主) で、終了時の `content_hashes` も同じ。`content_hashes` には M1 のアリーナ・フレームに加えて、
  `SchedState` の決定的な要約 (遅延の予約の表、上書きの表、切り離したスレッドの集合のハッシュ) を足す (m-17)。`fifo`/`reverse`/`shuffle` (M1 と同じ 6 順) で出力が同じ (`order_dependent` の例外は M1 と同じ規則)。
- **MIR-1** MIR の検証器が、設計集とコーパスで mirgen が作った全 MIR でエラー 0 (新しい表・命令・`StrengthOf`・規則 (5) の検査を含む)。
- **SV-1** sv-tests の回帰の禁止 (§9.3)。
- **PERF-1** M1 の B-11 (100 万サイクルのカウンタ) が、同じマシンの M1 の HEAD の計測の 1.2 倍以内 (縮退 (§4.2) と m-12 が効いていることの確認)。
- **PERF-3** (病的な遅さの検出用。実測値を記録、目標は上限だけ。R-7、m-20): (1) 1024 ビットのネットの 1 ビットだけが 2 ドライバで、他のビットを書く連続代入を 100 万回変化させる (release で 5 秒以内。解く範囲が書いたビットに限られることの確認)、
  (2) 4096 要素の配列のネットを generate で要素ごとに駆動し 1 要素だけ多重ドライバ (M2b。elab〜mirgen の時間とメモリ、実行 10 万回)、
  (3) 4096 回の generate のループ (各回に `always` 1 個) の elab〜mirgen の時間とメモリ (M2b。記録だけ)。

### 10.2 M2a
- **N-1** 強度 (§3): 参照モデルとの差分テストが全件一致 (§3.8 の全項目、付録 A の 7 例を含む)。結合則・交換則の全 3 つ組の検査が通る (通らなければ §3.2 の 3 の切り替えが済んでいる)。
  `Res4` と強度の解決の等価性のプロパティテスト (§3.4)。**スイッチ網の参照モデル (§3.8、T11b-ref) と T11b の実装の差分テスト**が全件一致
  (`wand`/`wor` と制御 x/z があって作業量の上限を超えた部分だけは、範囲を含み 4 値は同じか x。§4.9.3)。§4.9.7 の固定の網の値が両方で一致。
- **N-2** runtime の単体テスト (手で組んだ MIR とモックの Backend): ネット種別ごとの解決、ドライバの順に依らないこと、部分代入の枠、解く範囲が書いたビットに限られること (R-7)、
  配列のネットの要素ごとの単位、遅延の慣性 (パルスが消える・消えない、**予約中と同じ値の再評価で事象がずれない** (R-1))、スカラとベクタの遅延の選び方、遅延 0、
  ネットの遅延と連続代入の遅延、trireg の保持と減衰と取り消し・曖昧な駆動 (m-3)、tran 網 (`rtran` の連鎖の減衰、`tranif` の制御 x、電荷の共有)、
  ゲートの全種類の真理値 (強度付き)、**強度だけの変化で MOS のデータ入力のゲートと網が再評価され、`@(n)` は起きない** (R-2)、
  0 遅延のゲートの発振が `RT0002`、時刻 0 の評価の順 (§4.4 の 6)、強制終了したスレッドの古い Active の要素が新しいスレッドを走らせない (m-11)。
- **N-3** 上書き (§5.1): `force`/`release` (ネット・変数・部分選択・階層名・連結)、`assign`/`deassign`、優先 (`force` > `assign` > 手続き)、右辺の追従、すぐに効くこと、
  `release` 後のネット (ドライバの値) と変数 (値を保つ / `assign` に戻る / 連続のドライバがあればドライバの値 (m-21)) の値、右辺が定数なら追従スレッドを作らないこと、
  2 インスタンスの同じ `force` 文が別々の状態を持つこと (R-8)。
- **N-4** elab/mirgen: `inout` のコラプスと静的な別名 (部分選択・連結・幅の違い・子の側のポート式)、ネット型の違う接続の規則 (§4.5 の D-3。支配する型・外側の型 + 警告)、
  `uwire`・変数の多重ドライバのエラー、**変数を含むコラプスが単位の条件を満たす場合に `Conn` になる** (R-4 の (i)(ii))、`unconnected_drive`、
  §4.2 の条件ごとに単位を作る/作らないことのゴールド (単位を作らないネットが M1 と同じ形であること、ビット範囲・要素ごとの粒度)、規則 (5) の局所番号が配列の要素を指すこと。
  U-5 が (a) なら、部分選択でつないだ入力・出力ポートの別名と強度のテスト。
- **DT-2** M2a の設計集 (§9.1、必須 16 項目をすべて含む 15 本以上) が期待出力と一致。VCD を比べる設計 3 本以上で VCD も一致。
- **IV-1** ivtest の Compare 段階が動き、基準の計測と `ivtest-m2` が記録されている。M2a の目標 (§9.2、U-2 の回答の数値) を満たす。
- **DET-2** スナップショット: 予約中の遅延の事象・有効な `force`・trireg の保持を含む設計 3 本で、途中の時刻 T でスナップショット → 最後まで実行の出力と、復元して T から再実行した出力が一致。
  あわせて、復元直後の `SchedState` が取ったときと `==` (m-17)。
- **PERF-2** 32 ビットのバスに 8 個のトライステートのドライバ (`Res4`) で 100 万回のドライバの変化が release で 5 秒以内、
  `pullup` + open-drain 4 個 (`Strength`) で 100 万回が 10 秒以内 (病的な遅さの検出用。実測値を記録)。PERF-3 の (1)。
- **VC-2** V-79〜V-132 のうち M2a の項目がテスト集にあり、Icarus で流れ (差は記録だけ)、sv-sim の実行で全行 `MATCH`。

### 10.3 M2b
- **H-1** generate: ループ・条件・case・入れ子・名前の無いブロックの名前・直接の入れ子、genvar の重複のエラー、generate ブロックの中の項目への階層名、
  特殊化の共有 (同じ genvar の値・パラメータの節点が同じ特殊化) のゴールド。**generate で作った多重ドライバ・ゲート・pull・`inout` が、M2a と同じ単位・ゲートの表になる** (R-9)。
- **H-2** インスタンスの配列 (モジュール・ゲート) の分配、`defparam` (generate の中を含む、収束しない場合のエラー、優先)、上向き・別トップの参照と特殊化の分割、パラメータの階層名参照。
- **H-3** `disable` (自分のブロック、他のプロセス、タスクの全活性化、タスクの中のブロック (速い道を使わない)、関数の中の囲むブロック、fork の子の終了、
  切り離したスレッドを殺さないこと、待ち合わせ・遅延の取り消し、`ThreadId` 順) と、代入内のイベント制御 (ノンブロッキング、`repeat`、回数 0/X)。
- **H-4** ファイル I/O・`$writemem`・数学関数の単体テスト。U-3 が (b) なら、UDP の定義 (`table` を含む) のパースのゴールドと、インスタンス化したときの `UN`。
- **DT-3** M2b の設計集 (§9.1、必須 15 項目をすべて含む 15 本以上) が一致。VCD を比べる設計 3 本以上。
- **IV-2** ivtest の M2b の目標 (§9.2) を満たす。
- **UN-1** §1.4 の「M2 の後」の欄のとおり (M2 の `UN` を出す箇所が無い。各コードに「出さないこと」のテスト)。
- **PERF-3** の (2)(3)。
- **VC-3** V-79〜V-118 のうち M2b の項目がテスト集にあり、全行 `MATCH`。

---

## 11. VCS 確認リスト (V-79〜V-118 は確定。マネージャ決定 2026-12-15。V-119〜V-121 は M2-T5、V-122 は M2-T8 のレビュー、V-123 は M2-T4-fix、V-124 は M2-T12 のレビュー、V-125〜V-131 は v1.9 (M2-T11 のレビュー)、V-132 は M2-T14b-2 で追加)
M1 plan §12 の V-1〜V-78 はそのまま有効。v1 の V-79〜V-112 と M2-R の仮番号 V-113〜V-118 をこの順で確定した。実装中に増えたものは M1 と同じく決定事項ログから拾う。
「区分」は M2a/M2b (テスト集に入れるタスク: M2a は T20、M2b は T22)。

| ID | 確認する挙動 | 暫定の挙動 (sv-sim) | 本計画の箇所 | 区分 |
|---|---|---|---|---|
| V-79 | 曖昧な強度 L/H のネットを式で読んだ値・`%b` の表示 | x | §3.1 | M2a |
| V-80 | `%v` の書式 (スカラ、ベクタの区切り、曖昧な範囲 (両端の強度が違う)、HiZ、変数) | §3.7 | §3.7 | M2a |
| V-81 | 曖昧な強度どうし・曖昧と曖昧でないものの組み合わせ (bufif の制御 x 2 つ + pull、StL + We1) | §3.2 の集合の定義 | §3.2 | M2a |
| V-82 | `wand`/`wor` の強度の違うドライバ (weak0 と strong1)、同じ強度の逆の値 | 強い方 / 同じ強度は AND・OR | §3.2 | M2a |
| V-83 | `tri0`/`tri1` に weak のドライバ | pull が勝つ | §3.3 | M2a |
| V-84 | trireg の保持の値・`%v` (medium)、減衰で X になる時刻と強度、保持に入ったのが X の場合、**制御 x の bufif で駆動した trireg の `%v`** (m-3 で追加)。`trireg (large)` の `assign (weak0, weak1) t = 1'bx;` の `%v` (Q9-2。暫定は `LaX`) | §4.7。減衰の起点は駆動が切れた時刻で、電荷の共有では動かない。減衰した後に共有で戻った電荷はもう減衰しない。z の `force` → `release` は x (`ce84k`〜`ce84n`) | §4.7 | M2a |
| V-85 | tran でつないだ容量の違う 2 つの trireg の電荷の共有 | 大きい容量が勝つ | §4.9 | M2a |
| V-86 | `rtran` の連鎖での強度の減衰 (Table 28-8 の各段) | §3.5 | §3.5 | M2a |
| V-87 | `tranif` の制御が x/z のときの両側の値 | 範囲 (HiZ まで)。`St0 –tran– Pu1 –tranif1(x)– Pu0` の右端は値 0・強度 `650` (W-23。Icarus 12 は `65X`) | §4.9 | M2a |
| V-88 | `inout` のネット型の違う接続 (D-3 で組ごとに分けた): V-88a `wire`+`wand`、V-88b `wand`+`wor`、V-88c `tri0`+`tri1`、V-88d `trireg`+`wire`、V-88e `supply0`+`wand`、V-88f `tri0`+`wire`、V-88g 支配関係の無い組の警告。あわせて幅の違う `inout` の接続 | §4.5 (支配する型、無ければ外側の型 + 警告。余りのビットは未接続) | §4.5 | M2a |
| V-89 | コラプスしない入力ポート (幅の違い) を通った pull の値の強度 | U-5 の回答に合わせる ((a) 強度を保つ / (b) strong)。幅の違うポートは連続代入 (§4.5 v1.4) なので `St1`、余りは `0000`。VCS が x や `zzzz` なら別名に変える | §4.5 | M2a |
| V-90 | コラプスしたポートの子の名前への `force` が親から見えるか | 見える (共有) | §5.1 | M2a |
| V-91 | 変数の `force` → `release` 後の値、`assign` 中の `force` → `release`、**連続代入 (出力ポート) で駆動される変数の `force` → `release`** (m-21 で追加) | 値を保つ / `assign` の値に戻る / ドライバの値に戻る | §5.1 | M2a |
| V-92 | ネットの部分 `force` (`force w[3:0]`) と `release` | §5.1 | §5.1 | M2a |
| V-93 | `force a = b;` の後の `b` の変化への追従、同じ時刻の次の文で値が見えるか | 追従する / 見える | §5.1 | M2a |
| V-94 | `disable` したタスクの output/inout の書き戻し | 書き戻さない | §5.2 | M2b |
| V-95 | 2 つのプロセスが呼んでいる同じタスクの `disable` | 両方止まる | §5.2 | M2b |
| V-96 | 他のプロセスが実行中の名前付きブロックの `disable`、**`disable` で `a <= @(posedge c) b` の予約 (切り離したスレッド) が消えるか**、**関数の中から外のブロック・タスクを `disable` できるか** (m-10 で追加) | 止まる / 消えない / M2 は `UN` | §5.2 | M2b |
| V-97 | 代入内の `repeat` の回数が 0・負・X | 待たずに代入 | §5.3 | M2b |
| V-98 | `a <= @(posedge c) b;` の右辺の評価時期と代入の領域 | 文の実行時に評価、イベントの時刻の NBA | §5.3 | M2b |
| V-99 | 連続代入の遅延の慣性 (遅延より短いパルス)、ベクタの遅延の選び方 (rise/fall/turnoff)、**ベクタの連続代入の x への遷移の遅延** (R-1 で追加)、**遅延 0 の連続代入** (m-9 で追加) | 消える / §4.11 / rise / 遅延なしと同じ。遅延のある trireg・スイッチ網のネットでは、予約中にほかのビットを `force` すると予約の時刻が後ろにずれることがある (普通の wire ではずれない。M2-T11e の指摘。V-125 と一緒に決める) | §4.11 | M2a |
| V-100 | ネットの遅延と連続代入の遅延の和 | 足す | §4.11 | M2a |
| V-101 | ゲートの x への遷移の遅延 (Table 28-9)、z の入力 | min / x とみなす | §4.11、§3.6 | M2a |
| V-102 | 時刻 0 で入力が変わらないゲートの出力 (評価されるか) | 時刻 0 に 1 回評価 | §4.4 | M2a |
| V-103 | 名前の無い generate ブロックの名前 (`genblk<n>`、衝突時)、`%m`、VCD の `$scope` の種類と名前 (`gen[0]`) | §6.1 (`begin`) | §6.1 | M2b |
| V-104 | インスタンスの配列の `%m`・VCD の名前 (`u[3]`)、ポートの分配の順 | §6.2 | §6.2 | M2b |
| V-105 | `defparam` と `#(...)` の優先、同じパラメータへの 2 つの `defparam` | `defparam` が勝つ / 後のもの | §6.3 | M2b |
| V-106 | 上向きの単純名のタスク呼び出し、モジュール名とインスタンス名の両方での上向き参照 | §6.4 | §6.4 | M2b |
| V-107 | `+mindelays`/`+maxdelays` がゲート・ネット・手続きの `#(1:2:3)` に効くか | 全部に効く | §4.11 | M2a |
| V-108 | `$fopen` の MCD・fd の値、`$fdisplay(1, …)` | §7 | §7 | M2b |
| V-109 | `` `unconnected_drive pull1`` の未接続の入力の値と `%v`、出力・`inout` | Pu1 / 対象外 | §4.6 | M2a |
| V-110 | 2 つの `bufif` の衝突、`pullup` とバスの衝突の値と `%v` | §3.2 | §3.2 | M2a |
| V-111 | `supply0` のネットに連続代入した値 | supply が勝つ | §3.3 | M2a |
| V-112 | `uwire` に 2 つのドライバ (エラーになる段階) | elab のエラー | §4.8 | M2a |
| V-113 | `bufif1 (pull0, pull1) (n, 1'b0, ctl_x)` + `pullup (n)` の `%v` (D4-a、付録 A-6) | PuX (集合の定義) | §3.2 | M2a |
| V-114 | `bufif1 (n, 1'b0, ctl_x)` (StL) + `pulldown (n)` + `bufif1 (weak0, weak1) (n, 1'b1, ctl_x)` (WeH) の `%v`・`%b` (D4-b、付録 A-7) | 値 0、強度は St〜Pu の範囲 | §3.2 | M2a |
| V-115 | 慣性遅延: 予約中と同じ値を再評価したときの事象の時刻 (`assign #5 y = a \| b;`、多入力ゲート) | 予約を動かさない | §4.11 | M2a |
| V-116 | 強度だけの変化 (St1 → We1) で `@(n)`・`$monitor("%v", n)` が起きるか | 起きない (Q-2) | §4.4、§7 | M2a |
| V-117 | 部分選択でつないだ入力・出力ポートを通った pull の強度、ポートの強制 (子の中で入力ポートを駆動したとき親に見えるか) | U-5 の回答に合わせる | §4.5 | M2a |
| V-118 | 時刻 0 に `tri1`・`pullup` のネットで `@(posedge n)` が起きるか | 起きない | §4.12 | M2a |
| V-119 | ゲートの出力端子 (と `tran` 系の端子) に変数 (SV の `logic` を含む) を書いた場合 | エラー (`SM0029`) | §4.10 (M2-T5) | M2a |
| V-120 | 幅が 1 でないゲートの端子 (配列でないゲート) の扱い | 最下位のビットを使い、警告 (`SM0127`) | §4.10 (M2-T5) | M2a |
| V-121 | 関数の中の `force`/`release`/`assign`/`deassign` (1364-2005 §10.4.4 の関数の制限、1800 の関数の制限。記憶) | エラー (`SM0034`) | §5.1 (M2-T5-fix) | M2a |
| V-122 | 同じ型のネットをポートでつなぎ、内側の宣言だけに遅延 (`trireg` の電荷強度) があるとき、それが効くか (§23.3.3.7 推定) | 効く (外側にあれば外側) | §4.5 (M2-T8 のレビュー) | M2a |
| V-123 | Icarus が受け入れ、規格の文法・制限に無い書き方を VCS が受け入れるか: (a) 変数のビット・部分選択への `force`/`assign` (§10.6、記憶)、(b) 端子が 2 個以上の `pullup`/`pulldown` (§28.10 推定)、(c) 括弧の無い `foo #1 u(...)` (§23.10.2.1 推定) | いずれもエラー (`SM0030`、`SM0028`、`SM0011`) | ivtest の 11 ケース (M2-T4-fix) | M2a |
| V-124 | 右辺が対象自身を読む上書き: `force {a,b} = {b,c};` の後に c を変えたときの a・b、`force a = ~a;` (止まる・ループ・1 回だけ)、左辺に同じネットが 2 回現れる `force {a,a} = 2'b10;` | 収束するまで追従 / 再実行の上限で止まる / 右辺の最下位側のビット。左辺の重複は V-90 の `ce90d` でも見る | §5.1 (M2-T12 のレビュー) | M2a |
| V-125 | スイッチ網の中のネットへの `force`: (a) `force n = 1;` の値が `tran`・`rtran` の先に伝わるか (先にドライバが無い / `St0` がある / `pulldown` がある) と `%v`、(b) `force n = 1'bz;` で先の値、(c) `release` の直後の文での n と先の値、(d) `trireg` への `force` → `release` (ドライバなし。網の中と単独) の値と、減衰の起点。`force t = 1'bz` → `release` の値も、(e) `supply0` のネットへの `force` と `tran` の先 | (a) 強度 strong の値として伝わる (`tran` の先 `St1`、`St0` があれば x、`pulldown` があれば 1)、(b) そこで切れる、(c) すぐに解決の値、(d) 上書きの最後の値を保ち、`release` から減衰。z だったら x、(e) 上書きの値が伝わる。遅延のあるネットの `release` は、単独なら `0 3`、網の中なら `1 0` | §4.9.6 (v1.9) | M2a |
| V-126 | `St1 –tran– supply0 –tran– c` と `supply1 –tran– supply0 –tran– c` の全節点の `%b`・`%v` | c は `St0` (a は `StX`、電源は `Su0`/`Su1`) | §4.9.1 (B-1) | M2a |
| V-127 | 電源を共有する CMOS インバータ 2 個 (`tranif0` と `tranif1`) で、片方の入力が x、もう片方が 0 / 1 | 片方だけ `StX`、もう片方は `St1` / `St0` | §4.9.1、§4.9.4 | M2a |
| V-128 | V-127 のインバータの 3 段の鎖: 時刻 0 の x から、入力を 0 → 1 にしたときの各段の値 | xxx → 101 → 010 | §4.9.1 | M2a |
| V-129 | `trireg (medium)` 保持 1 –tranif1– `trireg (small)` 保持 0 –rtran– w のスイッチをオンにした後の全節点の `%v`、その後スイッチを切ったときの 2 番目の節点 | `Me1 Me1 Sm1`、切った後は `Sm1` | §4.9.2 | M2a |
| V-130 | スイッチの間の `wand`/`wor`: (a) `St1 –tran– m (wand) –tran– St0`、m –tran– c の全節点、(b) m を `wor` に、(c) `St0`・`St1` が `tran` で出会う `wire` の先の `wand`、(d) 1 本の `wire` に `St0`・`St1` の両方をつなぎ、`tran` の先に `wand` (Q9-1。(c) と一緒に決める)。電荷の衝突の先: `trireg Me1 –tran– trireg Me0 –tran– wor` | (a) `StX St0 St0`、c `St0`、(b) `St1 St1 StX`、c `St1`、(c) `St0`、(d) `StX`。電荷の衝突は `MeX MeX MeX` | §4.9.1 (P2) (推定) | M2a |
| V-131 | 同じ制御 s = x の `tranif1` と `tranif0` で、値 1 の 2 つのネットを 1 つの出力につなぐ (マルチプレクサ) | スイッチごとに独立とみなし `StH` (x) | §4.9.1 | M2a |
| V-132 | 電源を `wire vdd = 1'b1; wire gnd = 1'b0;` と書いた `tranif0`/`tranif1` の CMOS インバータの 2 段・3 段の鎖 (対照: 1 段、`pmos`/`nmos` の鎖、V-128 の `supply1`/`supply0`) | 2 段以上は入力を 0/1 にしても全段と電源のネットが x のまま。対照は反転する | §4.9.1 | M2a |
| V-133 | `always @* begin r = v[3]; $display(...); end` は、v[3] 以外のビットだけが変わったときにも起きるか (`@*` の感度が信号全体か、読んだ選択か。§9.4.2.2) | 信号全体 (起きる) | §4.4 | M2b |

---

## 12. M1 の決定・コードの改訂の一覧 (実装タスクへの申し送り)
| M1 の決定・コード | M2 での変更 | タスク |
|---|---|---|
| M1 plan §5.6「ネットのドライバが 2 つ以上なら `UN`」、`drivers.rs` の `check_multi_drivers` | ネットは解決、変数・`uwire` はエラー (§4.8)。素集合とビットの重なりの判定は §4.2 の 1 に使い回す (整列して O(n log n) に。m-13) | T8 |
| M1 plan §5.6 のポートコラプス (変数を含む (i)(ii)) | 単位の条件を満たすときは `Conn` (§4.5、R-4) | T14a |
| M1 plan §5.6「`inout` は `UN`」、`ports.rs` の `PortAction::Skip` | §4.5 | T8、T14b |
| M1 plan §5.6 のコラプスしない入力・出力の `PortConn` | U-5 の回答で、(a) なら部分選択・連結のネットどうしは別名、(b) なら変えない | T14b |
| `init.rs` の `fill_of`「ドライバのあるネットは X」 | 単位のメンバは §4.12 の 3 の解決の結果 | T14a |
| `Inst::Store.driver` は `None` | そのまま。由来は `DriverSlot.driver` | T14a |
| M1 plan §5.1 の局所番号の規則 (1)〜(4) | 規則 (5) を足す (§4.3。配列の要素を指す)。generate ブロックの特殊化の番号付け (§6.1) | T14a、T17 |
| M1 plan §6.3 `active: VecDeque<ThreadId>`、§6.5 規則 1・2 | `ActiveItem` (世代付き) と規則の拡張 (§4.4) | T10 |
| M1 plan §6.3 の遅延の予約 (未来のスロットの `ThreadId`) | 世代を付けて取り消せるようにする (§4.4、§5.2) | T10 (枠)、T12 (`kill_thread`)、T15 (使う) |
| `has_watchers` | ゲート・網の感度を含める (m-12) | T10 |
| `snapshot.rs` の `content_hashes` | `SchedState` の要約を足す (m-17) | T10 |
| `SysArg`/`SysArgSlot` | `StrengthOf` を足す (R-3) | T3a、T14b、T16a |
| M1 plan §4.5「上向き・他のトップは `UN`」、`hier.rs` | §6.4 | T9 |
| 特殊化の鍵 (モジュール × パラメータ) | §6.1、§6.4 の鍵 | T9 |
| V-38「min:typ:max は typ」 | オプションで選択 (§4.11) | T5、T16a |
| `systask.rs` の `support: M2` | `EXEC` (§7) | T13 |
| `parser/expr.rs` の階層名の選択の `UN0215` | §6.5 | T6 |
| `UN0218` の doc (「`%v` … M3」) | `%v` を外す (m-23) | T5 |
| パーサの UDP の `UN0001` | U-3 が (b) なら定義の構文を読む | T6 |
| VCD の `$scope` (モジュール・ブロック・関数・タスク) | 隠れた信号 (ドライバの枠・`Hidden`) は出さない (M2a)。generate ブロック・配列の要素のスコープ (§6.1、§6.2、M2b) | T14b (隠れた信号)、T17 (スコープ) |

---

## 13. タスク分解

### 13.1 一覧
規模: S = 〜500 行、M = 500〜1200 行、L = 1200〜2000 行 (テストを除く目安)。「別個体」は sv-sim の該当コードを読まない独立のエージェント。
全タスクの完了条件 (共通): `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`、
`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` が通る (M1 の教訓: cargo doc を完了条件に含める。STATUS 2026-12-10)。報告に実際のコマンド出力を書く。
「計画の条件」の列は、そのタスクの着手前に計画 (v1.1) に反映済みであるべきレビューの指摘 (承認の条件の時期)。v1.1 で全部反映したので、着手時にマネージャが照合するだけでよい。

**M2a**
| ID | 内容 | 変更範囲 | 依存 | 計画の条件 | 規模 |
|---|---|---|---|---|---|
| **M2-T1** | 強度付きの値 (§3.1〜§3.7): `Strength`/`DriveStrength`/`SVal`、`comb` の表、`from_logic`/`to_logic`、減衰、ゲートの真理値、`resolve_strength` (層 2)、`ops::resolve` (`Res4`、層 1/2)、`format_strength`。単体テスト (結合則・交換則の全 3 つ組、`Res4` との等価性、付録 A の 7 例、`value_kind` の 120 通り (m-1)) | `crates/svsim-logic/src/{strength.rs, ops/resolve.rs, ops/mod.rs, lib.rs}`、`tests/strength_*.rs` | なし | D-4 (済) | L |
| **M2-T4** | ivtest の Compare 段階 (§9.2)、`-Tmin`/`-Tmax` を meta に残す、ケースごとの作業ディレクトリ、`regress-fsv.list` のゴールドの扱い (m-22)、基準の計測と `ivtest-baseline.md`、`corpus/subsets/ivtest-m2.txt` (M2a/M2b の区分付き)、`UN0213` の名前別の件数 (D-2 の材料) | `crates/svsim-corpus/**`、`corpus/subsets/**`、`docs/milestones/M2/ivtest-baseline.md` | なし | — | M |
| **M2-T5** | sema (M2a): HIR (ネット種別・強度・電荷強度・遅延・ゲート `GateDef`・スイッチ・`pullup`/`pulldown`・`inout` ポート・`force` 系の文・`vectored`/`scalared`) と lowering、型検査 (強度の組の検査 (Table 28-2)、遅延の式、`tran`/`rtran` の遅延は `SM`・`tranif` の遅延は `UN` (m-7)、`force`/`assign` の左辺の規則と右辺の automatic 変数の禁止 (§10.6、m-18)、ゲートの端子と端子の暗黙のネット (§6.10、m-8)、`inout` の実引数の種類、`%v`)、`TyOptions` の遅延の選択 (§4.11)。`UN0201`〜`UN0203`・`UN0207`・`UN0208`・`UN0211`・`UN0218` (`%v`。doc とメッセージも、m-23) を外す | `crates/svsim-sema/src/**`、`tests/*` | なし | — | L |
| **M2-T2** (別個体) | 強度の参照モデル (§3.8) と差分テスト (付録 A を含む)、スイッチ網の総当たりの参照モデル `solve_network_bruteforce` (§3.8、R-6。網の差分テストは T11 が書く)。**svsim-logic の `strength.rs` の本体と runtime は読まない** (公開 API のシグネチャと本計画 §3・§4.9 だけ) | `crates/svsim-logic-ref/src/{strength.rs, switch.rs}`、`lib.rs`、`crates/svsim-logic/tests/diff_strength.rs` | T1 | R-6 (済) | M |
| **M2-T3a** | MIR の定義 (M2a 部分。§4.1、§4.3、§4.10、§4.11、§5.1、§5.4、§7): `NetTable` と全部の表 (ビット範囲・要素ごとの粒度、R-7)、`SignalKind`/`StoreKind`、`SpecInfo.overrides` (R-8)、`Inst::{DriveDelayed, Force, Release, ProcAssign, Deassign, OverrideWrite}`、`ProcKind::Override`、`SysArg`/`SysArgSlot::StrengthOf` (R-3)、`DelaySpec`、`GatePin.reads_strength` (R-2)。検証器 (表の範囲・整合、`OverrideWrite` は Override の本体だけ、単位のメンバのビット範囲・要素が信号に収まる、規則 (5) の局所番号の選択に要素の選択が無い、`StrengthOf` は `%v` の位置だけ 等) とテキスト表示。M1 の MIR を使うテストが通ること | `crates/svsim-mir/src/**`、`tests/*` | T1 (型 `Strength`/`DriveStrength`/`SVal` を使う) | R-3、R-7 (粒度)、R-8、m-5、m-16 (済) | L |
| **M2-T7** (別個体) | M2a の設計集 (§9.1、必須 16 項目を含む 15 本以上)。マネージャの `icarus-designs` の往復で直す。**sv-sim のコードは読まない** | `tests/designs/**` (新しい設計のディレクトリだけ、接頭辞 `m2a_`) | なし (いつでも) | — | L |
| **M2-T8** | elab (M2a): ドライバ表 v2 (強度・遅延・ゲートの出力・pull・`unconnected_drive`・`inout` の組 (コラプス候補と静的な別名の候補。親の側がネットの左辺値かの記録 (U-5 の材料))・`force` の対象)、`uwire`・変数の多重ドライバのエラー (§4.8)、ネット型の違う接続の規則と警告 (§4.5 の D-3)、重なりの判定を O(n log n) に (m-13)、`UN0302` を外す。**ドライバのひな形は書き込み先の節点を `InstId` で持ち、M2b で generate の節点が増えても形を変えずに済むようにする** (R-9) | `crates/svsim-elab/src/{drivers.rs, nets.rs (新)}`、`lib.rs` (型の追加と `mod nets;` のみ)、`tests/*` | T5 | R-4、R-9 (済) | M |
| **M2-T10** | runtime のネットの核 (§4.1〜§4.4、§4.6、§4.7 の単独の trireg、§4.11、§4.12): `net::{mod, resolve, delay}`、`store` のドライバの枠の処理 (書いたビットの範囲だけを解く、R-7)、強度の面の変化の検出と `gate_strength_sens`・網への通知 (R-2)、`ActiveItem` (世代付き、m-11) とその取り出し (fifo/reverse/shuffle)、`has_watchers` への感度の表の統合 (m-12)、遅延の予約と慣性 (同じ値なら何もしない、R-1) と取り消し (世代)、`select_delay_scalar`/`select_delay_vector` (R-1)、ネットの遅延、trireg の保持と減衰と曖昧な駆動 (m-3)、初期化の解決、`strength_of`、`content_hashes` の `SchedState` の要約 (m-17)。ゲート・網・上書き・強制終了の入口は**シグネチャを確定させたスタブ** (T11/T12 が中身)。モックの Backend と手で組んだ MIR のテスト (N-2 の該当部分) | `crates/svsim-runtime/src/{net/mod.rs, net/resolve.rs, net/delay.rs, sched.rs, ctx.rs, sim.rs, snapshot.rs}`、`net/gate.rs`・`net/switch.rs`・`override.rs`・`thread.rs` の kill (スタブのシグネチャのみ)、`tests/net_*.rs` | T1, T3a | R-1、R-2、R-7 (解く範囲)、m-11、m-12、m-17 (済) | L |
| **M2-T20** | VCS 確認用テスト集に V-79〜V-118 の M2a の項目 (§11)。`provisional.txt`、README、`run_vcs.sh`、CI の `icarus-vcs-check` の実行の追加 | `tests/vcs-check/**`、`.github/workflows/ci.yml` (ステップの追加のみ) | なし | — | M |
| **M2-T11** | runtime: ゲートの評価 (§4.10、強度を読む入力)、スイッチ網の解法 (§4.9 のドライバ源ごとの伝搬、電荷の共有を含む)、ゲート・網の再実行の上限、参照モデル (T2 の `solve_network_bruteforce`) との網の差分テスト。**スイッチ網の部分は T11b で作り直し** (v1.9) | `crates/svsim-runtime/src/net/{gate.rs, switch.rs}`、`tests/net_gate*.rs`、`tests/net_switch*.rs` (svsim-logic-ref を dev-dependency に) | T10, T2 | R-6 (済) | L |
| **M2-T11b-ref** (別個体) | スイッチ網の参照モデルの作り直し (§3.8): 性質の総当たり、世界の列挙 (単純な経路)、答えの検査器。§4.9.7 の表の固定のテストと、2 つの方法の照合。**§4.9.3・§4.9.4、runtime、計画エージェントの検算のコードは読まない**。古い `solve_network_bruteforce` は残す (T11 のテストが使う。T11b が消す) | `crates/svsim-logic-ref/src/switch_net.rs` (新)、`lib.rs` (`mod` の行)、`tests/*` | T2 (済)。すぐ始めてよい | v1.10 | M |
| **M2-T11b-icarus** | 定義を外部と照合する (R9-4)。旧定義と新定義で **4 値が変わる網**の設計を 1 本足し、CI の `icarus-designs` で期待出力を取り、§4.9.7 と参照モデルの値と網ごとに照合する。内容と判断の手順は §13.3 | `tests/designs/m2a_switch_networks/**` (新) | T7 (済)。T11b-ref と並列でよい。**T11b の実装の前に結果を照合する** | v1.10 | S |
| **M2-T11b** | スイッチ網の作り直し (§4.9): MIR の `SwitchTerm` と検証器・テキスト表示、`net::switch::solve` (部分ごとの順と制御の読み直し (§4.9.5)、下端・上端の 2 回、電荷の段、収束、`wand`/`wor` の総当たりと作業量の上限)、再実行の数え方、網の中と電源への `force`/`release`、単独の trireg の `release` 後の電荷 (§4.9.6)、差分テストと固定のテスト。古い `solve_network_bruteforce` とそのテストを消す | `crates/svsim-mir/src/{net.rs, verify_net.rs, print.rs}`、`crates/svsim-mir/tests/net.rs`、`crates/svsim-runtime/src/{net/switch.rs, net/resolve.rs, net/delay.rs, net/mod.rs, override.rs, sched.rs}`、`crates/svsim-runtime/tests/{net_common/mod.rs, net_switch*.rs, net_trireg.rs, override.rs}`、`crates/svsim-logic-ref/src/{switch.rs, lib.rs}` (削除だけ) | T11、T12-fix (済)、**T14a-slot**、T11b-ref、T11b-icarus (結果の照合まで) | v1.10 | L |
| **M2-T11c** (後のタスク、性能) | M-3: `gate_sens`/`gate_strength_sens`/`comp_sens` を (信号, ビット範囲) 単位にする (ベクタ 1 本の上のゲートの連鎖で、1 ビットの変化が全ゲートを起こす二次の計算量をなくす)。計測して必要なら、大きい網の 1 段目 (§4.9.5 の `todo`) を「変わった節点とつながる部分だけ」にする改善も入れる (ベクタの鎖の二次の計算量は §4.9.5 で解決済みなので、ここでは扱わない)。値は変えない | `crates/svsim-mir/src/{net.rs, verify_net.rs}`、`crates/svsim-runtime/src/{sched.rs, net/*}`、`crates/svsim-mirgen/src/**` (表の構築) | T14b。M2a の受け入れは待たせない (マネージャが時期を決める) | — | M |
| **M2-T11d** (性能) | 連続代入などの静的な感度 (`static_sens`) に、本体が読む定数の選択の範囲を持たせ、変わったビットに重なる実体だけを起こす。動的な選択・関数の中の読みは全体とみなす。検証器が本体から作り直した表と比べる | svsim-mir、svsim-mirgen (design.rs)、svsim-runtime | T11c | §4.4 | M |
| **M2-T20b** | VCS 確認用テスト集に V-122〜V-132 を足す | `tests/vcs-check/**` | T20 | v1.9 | S |
| **M2-T12** | runtime + interp: 上書き (§5.1: `override.rs`、`(InstId, OverrideSiteId)` の鍵 (R-8)、`store` のマスク、`release` の解き直し、連続のドライバを持つ変数 (m-21))、スレッドの強制終了 `kill_thread` (§5.2 の土台、Active の要素の世代 (m-11) を使う)、`spawn_detached` (§5.3。T15 が使い回す)、interp の新しい命令 (`DriveDelayed` (M1 の `Delay` と同じ換算、m-9)、`Force`/`Release`/`ProcAssign`/`Deassign`/`OverrideWrite`) | `crates/svsim-runtime/src/{override.rs, thread.rs, sched.rs (kill の部分)}`、`crates/svsim-interp/src/{exec.rs, place.rs}`、`tests/*` | T10 | R-8、m-11 (済) | M |
| **M2-T14a** | mirgen (M2a 1): 解決単位の判定と構築 (§4.2、ビット範囲・要素ごと)、変数を含むコラプスの判定 (R-4、§4.5 の判定の順序)、ドライバの枠の信号、局所番号の規則 (5) (§4.3、配列の要素を指す)、`StoreKind`、pull・`unconnected_drive`・暗黙のドライバ、遅延の表、初期化 (§4.12)、`UN0401` を外す。本体側: 連続代入・ポート接続の `Store` を規則 (5) に、遅延付きの連続代入を `DriveDelayed` に。**単位の判定と表の構築を、M2b で generate の節点 (T17) からも呼べる関数にする** (R-9) | `crates/svsim-mirgen/src/{nets.rs (新), design.rs, init.rs, slots.rs, layout.rs, body.rs (連続代入の部分)}`、`tests/*` | T3a, T8 | R-4、R-7、R-9 (済) | L |
| **M2-T14a-slot** | ドライバの枠を「駆動するビットの範囲」の幅にする (§4.1、v1.10): `DriverSlot.bit_lo`、`UnitTap` の範囲、部分選択の駆動の位置ごとのビットの表、検証器、`own_strength`・ゲートの出力・遅延の読み書き。`rule5` の不要になった条件を消す | `crates/svsim-mir/src/**`、`crates/svsim-mirgen/src/**`、`crates/svsim-runtime/src/net/**`、`crates/svsim-interp/src/{exec.rs, place.rs}`、`tests/*` | T14a、T14a-fix、T12-fix (すべて済)。T11b・T14b の前に必須 | v1.10 | L |
| **M2-T14b** | mirgen (M2a 2): `inout` のコラプスと静的な別名 (§4.5、子の側のポート式を含む、m-19)、U-5 の回答に応じた入力・出力の扱い (回答が無ければ (b))、ゲートの表 (端子の隠れたネットを含む、`reads_strength`、§4.10)、スイッチ網の構築 (§4.9)、上書きの位置と本体 (`SpecInfo.overrides`、`ProcKind::Override`、右辺の感度が空なら本体を作らない (m-18)、`StoreKind::Overridable`、§5.1)、`%v` の引数の `StrengthOf` (R-3)、VCD で隠れた信号を出さない | `crates/svsim-mirgen/src/{ports.rs, gates.rs (新), switches.rs (新), overrides.rs (新), stmt.rs (force 系の文), body.rs (`%v` の引数)}`、`crates/svsim-runtime/src/vcd.rs` (隠れた信号の除外のみ)、`tests/*` | T14a, T11, T12。**`switches.rs` だけは T11b の後** (他は先に進めてよい) | R-5 (U-5 の回答。無ければ (b)) | L |
| **M2-T16a** | `%v` の書式化 (§3.7、§7、`StrengthOf` の引数)、cli/driver の遅延の選択のオプション (`--delays`、`+mindelays` 等) と ivtest の `-Tmin`/`-Tmax` の配線、M2a の E2E テスト (`svsim run` で設計の形を流す) | `crates/svsim-runtime/src/systask/format.rs`、`crates/svsim-driver/**`、`crates/svsim-cli/**` | T14b | — | M |
| **M2-T19a** | M2a の差分テストの接続と受け入れの準備: 設計集の 6 順序、VCD、DET-2 (スナップショット)、PERF-1/PERF-2/PERF-3 (1)、ivtest の再計測と分類 (M1-T29 の形。M3 の機能で止まるケースの件数、Q-3)、sv-tests の回帰の確認。不一致は原因の段階を特定してマネージャに報告 (直すのは各担当) | `crates/svsim-cli/tests/**`、`docs/milestones/M2/ivtest-triage-m2a.md` | T16a, T7, T4 | — | M |

**M2b**
| ID | 内容 | 変更範囲 | 依存 | 計画の条件 | 規模 |
|---|---|---|---|---|---|
| **M2-T6** | syntax + sema (M2b): 階層名の選択のパース (§6.5)、U-3 が (b) なら UDP の定義 (`primitive`〜`endprimitive`、`table` の字句 `?`・`*`・`(01)`・`b`・`r`・`f` 等の読み飛ばしを含む) の構文 (CST に残し、sema は HIR に入れずインスタンス化を `UN`)、HIR (generate の構成・ブロック・`Owner`、genvar、インスタンスの配列、`defparam`、`disable`、代入内のイベント制御 (NBA・`repeat`))、名前解決 (generate のスコープ、`genblk<n>` の名前)、型検査 (genvar の定数、`disable` の対象)。`UN0204`〜`UN0206`・`UN0209`・`UN0210`・`UN0215` (選択) を外す | `crates/svsim-syntax/src/{parser/expr.rs, parser/module.rs (UDP), lexer.rs (table の字句、必要なら), ast/*}`、`crates/svsim-sema/src/**`、`tests/*` | T5 (同じ crate を直列に) | U-3 の回答 (無ければ (a): UDP の作業をしない) | L |
| **M2-T3b** | MIR の定義 (M2b 部分。§5.2、§5.3、§6.1): `Terminator::Disable`、`DisableTarget`、`Body.regions`/`Region` (特殊化ごと、R-8)、`ScopeInfo.region`、`ProcKind::Detached`、`Inst::Spawn`、`InstKind`、`ScopeKind::GenBlock`。検証器 (`Spawn` の子は `Detached`、`Disable` の対象、領域の整合) | `crates/svsim-mir/src/**`、`tests/*` | T6 (HIR の形を見てから)、T3a | m-16 (済) | M |
| **M2-T13** | システムタスク (§7): ファイル I/O、`$writemem`、数学関数、表の `support` の変更。D-2 で足すと決めた I/O 関数 | `crates/svsim-runtime/src/systask/{file.rs (新), mod.rs, readmem.rs, real.rs}`、`crates/svsim-mir/src/systask.rs`、`tests/systask_*.rs` | T16a (format.rs の後)、T4 (D-2 の件数) | — | M |
| **M2-T15** | runtime + interp: `disable` (§5.2: 領域の探索、巻き戻し、fork の子の終了、切り離したスレッドは殺さない)、切り離したスレッド (`Spawn`、§5.3。T12 の `spawn_detached` を使う)、interp の `Terminator::Disable`/`Inst::Spawn` (`Disable` の後に局所の状態を読み直す) | `crates/svsim-runtime/src/{disable.rs (新), ctx.rs (メソッド追加), sched.rs}`、`crates/svsim-interp/src/{exec.rs, call.rs, fork.rs}`、`tests/*` | T12, T3b | m-10、m-11 (済) | M |
| **M2-T21** (別個体) | M2b の設計集 (§9.1、必須 15 項目を含む 15 本以上) | `tests/designs/**` (新しい設計のディレクトリだけ、接頭辞 `m2b_`) | なし | — | L |
| **M2-T9** | elab (M2b): generate の展開と generate ブロックの特殊化 (§6.1)、**generate の節点からのドライバのひな形 (`SiteKey::Outer` の書き込み) をドライバ表 v2 に入れる** (R-9)、インスタンスの配列 (モジュール・ゲート、§6.2)、`defparam` の反復 (§6.3)、上向き・別トップ・パラメータの階層参照と特殊化の分割 (§6.4)、選択付きの階層名 (§6.5)。`UN0301`・`UN0303` を外す | `crates/svsim-elab/src/{elab.rs, hier.rs, walk.rs, gen.rs (新), defparam.rs (新), drivers.rs (generate のひな形の追加のみ), lib.rs}`、`tests/*` | T6, T8 | R-9 (済) | L |
| **M2-T16** | mirgen 本体側 (M2b): `disable` の下ろし方と領域 (§5.2。速い道の条件、関数の中の扱い、m-10)、代入内のイベント制御 (§5.3、`Detached` の子)、上向きの呼び出し | `crates/svsim-mirgen/src/{stmt.rs, event.rs, body.rs, subr.rs}`、`tests/*` | T6, T15, T14b | m-10 (済) | M |
| **M2-T17** | mirgen インスタンス側 (M2b): generate ブロック・配列の要素の特殊化の番号付け (外側の参照の規則 (3)、外側のネットへの駆動の規則 (5))、**generate の節点の単位・ゲート・pull・`inout`・スイッチの表の構築 (T14a/T14b の関数を呼ぶ)** (R-9)、`InstKind`、ゲートの配列、VCD の `$scope` の種類 | `crates/svsim-mirgen/src/{design.rs, slots.rs, gates.rs, nets.rs}`、`crates/svsim-runtime/src/vcd.rs`、`tests/*` | T9, T16 | R-9 (済) | M |
| **M2-T22** | VCS 確認用テスト集に V-79〜V-118 の M2b の項目 | `tests/vcs-check/**` | T20 | — | S |
| **M2-T18** | driver/cli の仕上げ (ファイル I/O の作業ディレクトリ、M2b の E2E)、コーパスの runner の M2 の変更の確認 | `crates/svsim-driver/**`、`crates/svsim-cli/**`、`crates/svsim-corpus/src/runners.rs` | T17, T13 | — | S |
| **M2-T19b** | M2b の差分テストの接続と受け入れの準備 (T19a と同じ内容 + UN-1 の確認、PERF-3 (2)(3)) | `crates/svsim-cli/tests/**`、`docs/milestones/M2/ivtest-triage-m2b.md` | T18, T21 | — | M |

合計の目安: M2a 約 1.2 万行、M2b 約 0.8 万行 (テストを除く)。

### 13.2 波 (並列実行の順序)
M1 の運用で分かったことに合わせる: **同時に動かす実装エージェントは最大 3 体** (トークンとレート制限のため)。波ごとにマネージャがレビュー・コミットしてから次の波を起動する。
**別個体の設計集のタスク (T7、T21) の数え方** (m-16 (b)): 設計を書いている間は 3 体に数える。書き終えて CI の往復 (ユーザのプッシュ、`icarus-designs`) を待つ間は動いていないので数えない。
往復で直すときに再開したら、その間は数える。
```
 波 1:  T1    T4    T5
 波 2:  T2*   T3a   T7*                         (* 別個体。T7 は書き終えたら往復待ち (3 体に数えない))
 波 3:  T8    T10   T20
 波 4:  T11   T12   T14a                        (T11 は T2 の後。V-81/82/85〜87/110/113/114 の VCS の結果がこの前にあると望ましい)
 波 4':  T14a-slot  T11b-ref*  T11b-icarus      (互いに変更範囲が重ならない。T20b はその次に空いた枠で。T12-fix・T14a-fix は済)
 波 4'': T11b                                   (**T14a-slot → T11b は直列** (同じ `net.rs`・`verify_net.rs`・runtime の `net/*`)。T11b-ref と、T11b-icarus の照合の後)
                                                (T14b のスイッチ網以外の部分も T14a-slot の後。mirgen だけなので T11b と並列にできる)
 波 5:  T14b                                    (U-5 の回答をこの前に。スイッチ網の構築は T11b の後)
 波 6:  T16a
 波 7:  T19a                                    → M2a の受け入れ (test-runner)
 波 8:  T6    T13   T21*                        (M2b。T13 は T16a の後なので M2a の波 6 以降ならいつでも)
 波 9:  T3b   T9    T22
 波 10: T15
 波 11: T16
 波 12: T17
 波 13: T18
 波 14: T19b                                    → M2b の受け入れ
```
- **クリティカルパス** (M2a): T5 → T8 → T14a → T14b → T16a → T19a (T1 → T3a → T10 → T11/T12 → T14b と合流)。経路上の L は 4 個 (T5、T14a、T14b と合流の T10)。
  T10 は API の固定 (ゲート・網・上書き・強制終了の入口のスタブ) も担うので、R-1・R-2・R-7 を v1.1 で反映済み (M2-R §6)。
  M2b: T6 → T3b → T15 → T16 → T17 → T18 → T19b (T6 → T9 → T17 と合流)。
- **U-1 の回答による変更**: 「M2b が先」なら、T10 の `ActiveItem`・世代付きの予約と T12 の `kill_thread`・`spawn_detached` を M2b の波の最初 (T6 と並列) に移す (§1.2)。
  「分けない」なら波 7 の受け入れを省き、波 14 で全体を受け入れる。
- **変更範囲の重なり**:
  - `svsim-mir`・`svsim-runtime` の `net/*`: T14a-slot → T11b で直列 (v1.10)。`svsim-mirgen`: T14a-slot → T14b で直列。
  - `svsim-sema`: T5 (波 1) と T6 (波 8) で直列。
  - `svsim-mir`: T3a (波 2) と T3b (波 9) で直列。T13 (波 8) は `systask.rs` の表だけ (T3b と同じ波にしない)。
  - `svsim-elab`: T8 (波 3、`drivers.rs`・新しい `nets.rs`) と T9 (波 9、`elab.rs`・`hier.rs`・新しいファイル、`drivers.rs` は generate のひな形の追加だけ) で直列。`lib.rs` は T8 が型と `mod` の行を足し、T9 が続けて足す。
  - `svsim-runtime`: T10 (波 3) が `sched.rs`・`ctx.rs`・`sim.rs`・`snapshot.rs` と `net/`・`override.rs`・kill のスタブを作る。波 4 の T11 は `net/gate.rs`・`net/switch.rs` だけ、T12 は `override.rs`・`thread.rs` と
    `sched.rs` の強制終了の部分。**T11 と T12 が同じファイルを触らないよう、T10 がゲート・網・上書き・強制終了の入口のシグネチャを `net/mod.rs`・`ctx.rs`・`sched.rs` に確定させる**
    (M1-T13 が `systask/mod.rs` のスタブを確定させたのと同じ。N-9 の教訓)。`vcd.rs` は T14b (波 5) と T17 (波 12) で直列。`systask/format.rs` は T16a (波 6) → T13 (波 8)。
  - `svsim-mirgen`: T14a (波 4) → T14b (波 5) → T16 (波 11) → T17 (波 12) で直列 (`design.rs` が中心のため)。
  - `svsim-interp`: T12 (波 4) → T15 (波 10)。
  - `tests/designs/`: T7 と T21 は新しいディレクトリだけ (名前の接頭辞を `m2a_`・`m2b_` に分ける)。
  - `ci.yml`: T20 (波 3) だけ。
- M2a の受け入れ (波 7) のとき、M2b の T6/T13 を同時に始めてよい (変更範囲が重ならない)。

### 13.3 各タスクの補足 (運用と申し送り)
**運用 (M1 の教訓。STATUS の決定事項ログ)**
- **worktree**: Agent の `isolation: worktree` は origin の HEAD から作られ、未プッシュのコミットが入らない。プッシュはユーザが手元で行うので、
  マネージャがローカルの HEAD から `.claude/worktrees/w<波>-<タスク>` を手で作って渡す (2026-12-07)。`target/` は worktree ごと。
- **タスクごとのコードレビュー**: 各タスクの完了後に code-reviewer を通し、修正 (`<ID>-fix`) を同じ実装エージェントに戻してからコミットする。
- **API の固定**: §4.1 の `NetTable`・`SpecInfo.overrides`、§5 の命令、§7 の `StrengthOf` は T3a (M2a) と T3b (M2b) が、§4.4 の `ActiveItem` と `RtCtx` のメソッドは T10 が確定させる。
  実装中に変える必要が出たら、**実装の前に**マネージャに報告する (M1-T13 の規則)。
- **承認の条件の時期** (M2-R §8): R-3・R-8・R-7 の粒度は T3a の前、R-1・R-2・R-7 の解く範囲は T10 の前、R-4・R-9 は T8 の前、R-6 は T2・T11 の前、R-5 は T14b の前 (U-5 の回答)。
  v1.1 で全部反映済み。マネージャは各タスクの着手時に、§13.1 の「計画の条件」の列と M2-R の修正案を照合する。
- **完了条件に `cargo doc`** (§13.1 の冒頭)。
- **作業時間**: エージェント作業は JST 03:00〜20:00、16:00 以降は新しいエージェントを起動しない (2026-12-09 ユーザ決定)。レート制限で止まったものは定時ジョブで再開 (2026-12-11)。
  L のタスクは 1 回で終わらないことがあるので、途中の状態 (どこまで書いたか) を報告に残させる。
- **規格の本文が無い**: 記憶に頼った規則は「(記憶)」と `[要VCS確認 V-n]` を付け、推測で決めた細部は報告に列挙させる。マネージャが V 項目に集める。
- **ライセンス**: Icarus (GPL)・Verilator (LGPL) のソース (特に強度の解決・tran の実装・ivtest のドライバ) を写さない。照合は挙動 (出力) だけ (M1 と同じ)。

**タスクごとの申し送り**
- **T1**: `comb` の表は §3.2 の定義から作る (他の実装の表を写さない)。`SVal` の不正な値 (lo > hi、> 14) を作れない API にする。`Res4` の層 1 は `L64` のビット演算で分岐なしに。
  結合則が成り立たない 3 つ組が見つかったら、例を報告に書いてマネージャの判断を待つ (§3.2 の 3。切り替え先は O(N) の計算、m-2)。付録 A の 7 例を固定のテストにする。
- **T2**: 参照モデルは本計画の §3 と §4.9 の文章だけから書く。網の総当たりは §3.8 の大きさの上限の中で。曖昧な点は推測せずマネージャに質問する。
- **T3a**: `MirDesign` に `nets: NetTable` を足し、M1 の設計では空 (全ネットが単位なし) になること。`SignalInfo` の新しい欄の既定値 (`StoreKind::Plain`、`net: None`) で M1 の MIR を作るテストが変わらないこと。
  `CsrTable` は M1 の `StaticSensTable` と同じ形 (共通化してよい)。`NetTable` の doc に「インスタンスごとの表」の一覧を書く (R-8)。
- **T3b**: T6 の HIR (`disable` の対象、generate) を見てから定義する。`Region` が特殊化ごとであることを doc に書く。
- **T4**: ivtest のドライバの挙動の調べ方・書き方は M1-T20 (`ivtest.rs` の doc) と同じ。ゴールドの無い `normal` の判定規則は、挙動を読んで確かめたものだけを書き、
  分からない点はマネージャに報告する。基準の計測の HEAD を記録する。`regress-fsv.list` のゴールドの扱いを `ivtest-baseline.md` に書く (m-22)。
- **T5**: 強度の指定の検査 (Table 28-2 のゲートの種類ごとの可否、`(highz0, highz1)` の誤り、電荷強度は trireg だけ) と `force`/`assign` の左辺・右辺の規則 (§10.6、§6.21) は、
  規格で確かめられない細部を報告に列挙する。ゲートの端子の式は HIR に式のまま残す (隠れたネットにするのは mirgen)。端子の暗黙のネットは M1 のポート接続と同じ規則 (m-8)。
- **T6**: UDP の作業 (U-3 の (b)) は、回答が (b) のときだけ。`table` の中の字句は通常の字句と衝突する (`?`、`*`、`(01)` 等) ので、パーサが `table`〜`endtable` を
  専用の字句の読み方で読み飛ばす (CST には字句として残す)。
- **T7/T21**: §9.1 の必須項目を全部含める。手元に Icarus は無いので、構文は Verilog-2005 の範囲で慎重に書く。`%v` を使う設計は 1〜2 本に絞り、他は値 (`%b`) で確かめる
  (Icarus と VCS の書式の差で設計集全体が `known_diff` にならないように)。U-5 で挙動が変わる形は回答まで入れない (§9.1)。
- **T8**: M1 の `check_multi_drivers` の素集合・重なりの判定を残し、整列してから走査する O(n log n) にし (m-13)、結果を「単位の候補」(§4.2 の 1) として mirgen に渡す形にする。
  ネット型の違う接続は §4.5 の D-3 の規則で、支配関係の無い組は警告 (`EL`)。推測で決めた組を報告に列挙する。
  **ドライバのひな形の書き込み先は節点 (`InstId`) で持つ** (R-9): M2b で generate の節点が書き込み元・書き込み先になっても、ひな形の形と `DriverTable` の型を変えずに済むようにする。
- **T10**: `ActiveItem` への変更で M1 の B-4 のスケジューラのテストが全部通ること (スレッドだけの設計で M1 と同じ順)。`store` の費用: 単位でない信号 (`StoreKind::Plain`) の経路に分岐を 1 つしか足さない
  (PERF-1)。ゲート・網の感度は `has_watchers` に含める (m-12)。遅延の予約の世代は M1 の待ち合わせの世代と別の表にしてよい。
  単位の解決は書いた範囲だけ (R-7)。強度の面の変化だけのときの通知先を限る (R-2)。T11/T12 のスタブのシグネチャ (`net::gate::eval`、`net::switch::solve`、`override::*`、`kill_thread`、`spawn_detached`) を確定させ、報告に一覧を書く。
- **T11**: スイッチ網はドライバ源ごとの伝搬 (§4.9)。参照モデル (T2) との差分テストを、全種類のスイッチ × 制御の値 × 小さな網のランダムな生成で行う。
  食い違いが出たら、どちらに合わせるかをマネージャに報告する (§4.9 の「正しさの確認」)。
  **(v1.9: スイッチ網の部分は下の T11b で置き換え)**
- **T11b-ref**: §3.8 と §4.9.1・§4.9.2・§4.9.7 の「固定の網の値」の表だけから書く。計画レビューの §B・§C の計算法の記述も読まない。表の値と合わない場合は、表に合わせず、網を最小にして報告する。完了条件: 表の全例、2 つの方法の一致 (乱数 1,000 網以上、`wand`/`wor` を含む)、
  縮めたネットとの一致 (§3.8 の 3)、W-31〜W-33、検査器がわざと 1 節点を変えた答えを拒否すること。
- **T11b**: 完了条件は次の全部 (§13.1 の共通の条件に加えて)。
  1. §4.9.7 の表の全例と下の W-13〜W-42 が、手で組んだ MIR で一致。スイッチ・節点の番号を並べ替えても、`--sched-order` の 3 種でも同じ。
  2. `settle_network` との差分テスト: 固定の種で 10 万網以上が全件一致。**同じ強さの逆の値が並ぶ網が多く出るように、強さを 1〜3 種に絞った生成を半分以上混ぜる** (一様な乱数だけでは B-1 のような引き分けが減る)。
     作業量の上限を 0 にした `wand`/`wor` + 制御 x の網で、含む側の保証。節点 〜200 の網で検査器が合格。
  3. 入力を変えずに `solve` をもう 1 回呼んでも、どの値・電荷も変わらない (電荷・上書きを含む乱数の網)。
  4. 電源: `Rail` を使った網と、同じ網の supply をふつうの節点として参照モデルで解いた値が一致。`SuX` になりうる supply と `force` の対象の supply は節点として一致 (W-42)。
  5. 検証器の (1)〜(4) (§4.9.4) の誤りを 1 つずつ入れた MIR が拒否される。
  6. 性能 (release、実測を報告): 制御 x のスイッチ 64 個と節点 1,025 個の 1 つながりの網の `solve` 1 回が 1 ms 以内。電源を共有する N 段のインバータの鎖の入力の変化 1 回が、
     **スカラ、ベクタ 1 本 (番号が昇順・逆順・乱数) のどれでも N に比例** (N = 1,024 と 256 の時間の比が 8 倍以内、解いた節点と辺の延べ数はスカラの 4 倍以内)。
  7. **互いに制御し合う回路** (R9-1): (a) たすき掛けのインバータの同時の解放、(b) トランジスタの NAND の SR ラッチの S = R = 0 → 1、(c) 等化トランジスタつきの SRAM 列に両側 0 を書いて閉じる。
     それぞれ**スカラとベクタ × `fifo`/`reverse`/`shuffle`** で止まり、q ≠ qb になり、その後の書き込みと読み出しが正しい。ベクタ 1 本で書いた 1,023 段のリングの発振が `RT0002` で 10 秒以内に止まる。
  8. T11b-icarus の結果を見て、期待と違う網を全部説明してある (マネージャの判断つき)。
  - `wor` の繰り返しと電荷の収束の回数に上限の `debug_assert` を置く。ドライバの枠・電荷・強度の面を読むのは今の `own_strength`・`charge_of` を使い回す。
- **T11b-icarus**: 前回の定義の誤りは、計画・レビュー・参照モデルが同じ思い込みを持ったために残った。この計画に依らない実装と比べるのが目的。
  - **入れる網** (どれも旧定義と新定義の比較か、制御が網の値に依る形。**`wand`/`wor` は入れない**。値は `%b` だけ): W-13、W-14、W-16 (入力 0/1/x)、W-17 (3 段の鎖、x → 0 → 1)、W-23、伝送ゲートのラッチ (W-36。共有電源)、
    弱いインバータの SRAM (W-37)。それぞれ段階ごとに `$display` し、1 行に網の ID を付ける。
  - `meta` かコメントに、網ごとの**新定義の期待値と旧定義の値**を、Icarus に流す前に書いておく (結果を見てから期待を決めない)。sv-sim での実行は T14b の後まで未対応の扱いにする。
  - **照合の手順**: 新定義と全部一致 → T11b を始める。1 つでも違えば **T11b を始めず (始めていれば止め)**、最小の網・Icarus の値・新旧の定義の値をマネージャに報告する。
  - **Icarus の結果を無条件の正解とはしない**: Icarus にはこれまでも `%v`・強度・制御 x・trireg で規格 (記憶) や VCS と違う点があった。違った網は、(1) 旧定義と同じか、どちらとも違うか、(2) 制御が 0/1 だけの網でも違うか
    (0/1 だけで違うなら定義を疑う理由が強く、x を含む網だけなら Icarus の x の扱いの可能性が高い)、(3) 回路として物理的に説明できるのはどちらか、を書き、V-126〜V-128 の VCS の結果で決める。
    Icarus の弱点と判断したものは `known_diff = ICARUS:<種類>` にする。**Icarus のソースは読まない** (ライセンス、§13.3 の運用)。
- **T12**: `force` の追従スレッドは §5.3 の切り離したスレッドと同じ起動の仕方 (`spawn_detached` を T12 で作り、T15 が使い回す)。強制終了は Active・未来のスロット・Inactive の要素を世代で無効にする (m-11)。
- **test-plan への反映** (テスト計画エージェントかマネージャが行う。W-1〜W-12 の値は変わらない): §7.1 の計算の方法を §4.9.1・§4.9.2 に、TC21 の「源ごと」「端の点の伝搬」の記述を §3.8 に直し、§7.2 に次を足す
  (値は §4.9.7 と検算の出力。節点は書いた順。W-11 と電荷の網も差分テストの対象になる)。
  | ID | 網 | 期待 | 暫定 |
  |---|---|---|---|
  | W-13 | St1 –tran– supply0 –tran– c | StX Su0 St0 | V-126 |
  | W-14 | supply1 –tran– supply0 –tran– c。両端が `Rail` のスイッチは MIR に入れられない (検証器) ので、runtime のテストでは除き、除くことは T14b のゴールドで見る (m9-1) | Su1 Su0 St0 | V-126 |
  | W-15 | St1 –rtran– supply0 –rtran– c | St1 Su0 Pu0 | V-126 |
  | W-16 | 電源を共有する CMOS インバータ 2 個、入力 (0,1) (1,1) (x,1) (x,0) | (o1 o2) St1 St0、St0 St0、StX St0、StX St1 | V-127 |
  | W-17 | インバータの 3 段の鎖、入力 x → 0 → 1 | xxx → 101 → 010 | V-128 |
  | W-18 | trireg Me1 –tranif1– trireg Sm0 –rtran– w、オンの後オフ | Me1 Me1 Sm1、オフの後 Me1 Sm1 Sm1 | V-129 |
  | W-19 | 駆動の無い `tran` 3 個の輪 / St1 –tran– We0 –rtran– c –rtran– (最初に戻る) | HiZ HiZ HiZ / St1 St1 Pu1 | |
  | W-20 | a=St1 –tran– m (`wand`) –tran– b=St0、m –tran– c (a m b c)、m が `wor` の形も | StX St0 St0 St0 / St1 St1 StX St1 | V-130 |
  | W-21 | St0 –tran– `wand` –tran– `wor` –tran– St1 / 両端を入れ替えた形 | St0 St0 St1 St1 / StX StX StX StX | V-130 |
  | W-22 | St1 –tran– m (`wire`) –tran– St0、m –tran– c (`wand`) (a m b c) / StX –tran– `wand` | StX StX StX St0 / StX StX | V-130 |
  | W-23 | St0 –tran– Pu1 –tranif1(x)– Pu0 | St0 St0 650 | V-87 |
  | W-24 | St1 –tranif(x)– y –tranif(x)– St1 (a b y) | St1 St1 StH | V-131 |
  | W-25 | supply0 に Su1 のドライバ –tran– c | SuX StX | V-111 |
  | W-26 | 上書きした節点を n* と書く: (a) St1 –tran– n*=0 –tran– c、(b) St1 –tran– n*=z –tran– Pu0、(c) Pu1 –tran– n*=x –rtran– c、(d) n*=1 –tran– St0、(e) (a) を `release` | (a) StX St0 St0、(b) St1 HiZ Pu0、(c) StX StX PuX、(d) St1 StX、(e) St1 St1 St1 | V-125 |
  | W-27 | trireg Me1 –tran– trireg Me0 / trireg La1 –rtran– trireg Me0 | MeX MeX / La1 MeX | V-85、V-86 |
  | W-28 | trireg La1 –tran– n (own `[Sm0, We1]`。解き直しが 1 回要る) | LaX LaX | V-84 |
  | W-29 | StH で駆動した trireg (Me、保持 1) –tran– trireg (Sm、保持 0) | [Me1, St1]、[Sm1, St1] | V-84 |
  | W-30 | 駆動の無い trireg への `force` 1 → `release` (単独、`tran` でつながった trireg (Sm、保持 0) あり) | 保持 1 (Me1)、相手も Me1 | V-125 |
  | W-31 | (性質、E-1) `tran`/`tranif` だけ・supply なし・1 種類のネットの乱数の網と、縮めた 1 本のネットの `resolve_strength` (制御 x は組の hull) | 全件一致 | |
  | W-32 | (E-2) Pu1 –tran– Pu0 –rtran– `wand` | PuX PuX We0 | V-130 |
  | W-33 | (E-3) n*=x –tran– `wand` (n* は上書き) | StX StX | V-125、V-130 |
  | W-34 | (E-4) supply0 に `Su1` のドライバ –rtran– b –rtran– trireg (large、保持 1) | SuX PuX LaX | V-84、V-111 |
  | W-35 | (E-5) R9-1 の 3 例。スカラとベクタ、3 つの順 | 止まる。q ≠ qb | |
  | W-36 | (E-6) 伝送ゲートのラッチ: 取り込み、閉じる、閉じたまま d を変える、開く | (n q) 10、10、10、01。3 つの順で同じ | |
  | W-37 | (E-7) SRAM (弱いインバータ、`rtranif`): x から書き込み → 保持 → プリチャージ (Pu) → **プリチャージを切る** → 読み出し → 反転の書き込み。ビット線は `trireg` (medium) | 読み出しでビット線が `Pu1`/`Pu0`、セルは壊れない。プリチャージの Pu を切らずに読むと、セルの 0 側 (Pu) と衝突して x | |
  | W-38 | (E-8) SRAM (`tranif` のインバータ) への書き込み。注記: 強度モデルの帰結で誤りではない。弱いインバータか `rtranif` が要る (m9-6) | x のまま | |
  | W-39 | (E-9) プリチャージした trireg (medium、1) と内部の trireg (small、0) の共有 → 切る → 放電 | Me1 Me1 → Me1 Sm1 → St0 St0 | V-85 |
  | W-40 | (E-10) core –tran– pad –rtran– pullup、core が z / 0 / 1 / StL | pad: We1 / St0 / St1 / x (4 値 1 / 0 / 1 / x) | |
  | W-41 | (E-11) トランジスタのリング、en = x → 0 → 1 | x、確定、`RT0002` (10 秒以内) | |
  | W-42 | (E-12) 値が変わる supply (V-111 の `Su1`、`force` 0/1/x/z と `release`)。`Rail` でなく節点になること | 参照モデルと一致 | V-111、V-125 |
  TC28 の 5「網の中の trireg の保持 (W-12)」は誤りで、W-11・W-18・W-30 に直す (m9-8)。
- **T14a**: §4.2 の条件ごとのゴールド (MIR のテキスト表示) を作る。単位を作らない設計 (M1 の設計集全部) の MIR が M1 と同じであることを確かめる (規則 (5) の局所番号は増えるが、`inst_slots` は同じ信号を指す)。
  変数を含むコラプスの判定は §4.5 の順序 (R-4)。単位の判定・表の構築の関数を、T17 が generate の節点に対しても呼べる形にする (R-9)。
- **T14b**: 静的な別名のビットの素集合は、`inout` の接続 (と U-5 が (a) なら部分選択の入力・出力) に関わる信号のビットだけで作る (全信号のビットで作らない。大規模設計のメモリ)。
  U-5 の回答が無ければ (b) で実装し、(a) を後から足せるよう、別名を適用する接続の種類を 1 か所の判定にまとめる。
- **T15**: `Disable` で自分の活性化が書き換わったら、interp は局所の状態 (今のブロック、フレーム、活性化の参照) を読み直す (M2-R §3)。
- **T16/T17**: generate の特殊化の番号付けは決定的 (前順、ソースの順)。VCD の `$scope` の種類は V-103 の暫定 (`begin`)。
- **T19a/T19b**: M1-T19 と同じく、他の crate は直さず、不一致の原因の段階を報告する。ivtest の分類は M1-T29 の記号 (A/B/X/…) を使う。

---

## 14. リスクと未決事項

### 14.1 要ユーザ確認 (**すべて未回答**。どちらに決まっても計画が成り立つように、回答による違いを各節に書いた)
| ID | 問い | 選択肢と影響 | 推奨 |
|---|---|---|---|
| **U-1** | M2 を M2a/M2b に分けるか、その順序 | (1) 分ける・M2a が先: §13.2 のとおり。open-drain・inout の完了条件を先に判定できる。(2) 分ける・M2b が先: T10 の `ActiveItem`・世代付きの予約と T12 の `kill_thread` を M2b の最初に移す (§1.2、§13.2)。generate を先にしても M3 (SV の構文が主) はすぐには始められない。(3) 分けない: 受け入れが最後に 1 回になり、問題の発見が遅れる | (1) |
| **U-2** | ivtest の目標の数値 | 推奨: M2a 部分の 70%、M2 部分全体の 80% (Compare 込み)。panic 0・時間切れ 0・回帰の禁止は数値と独立に必須。**分母は「最初のエラーが M2 の `UN`」で選ぶので、後ろに M3 の機能があって通らないケースが入る** (Q-3)。基準の計測 (M2-T4) と M2a の途中の再計測 (T19a) の後に、分母 (M3 の機能で止まるケースを外すか) と数値をマネージャが実測を添えて再確認する前提で、出発点の数値として承認してほしい | 70% / 80%、計測後に見直す |
| **U-3** | UDP | (a) 今のまま: UDP の定義を含むファイルは読めない (`UN0001`)。作業なし。(b) 定義を構文だけ読み (`table` の字句の読み飛ばしを含む)、インスタンス化したときだけ `UN`: UDP を使わない RTL がセルライブラリと一緒に読める。T6 に S 規模の追加。(c) UDP を評価する: PLAN §0 の非目標を変える。ivtest の 33 件、セルライブラリが動く。M 規模の追加 (組み合わせ・順序の UDP、§29) | (b) |
| **U-4** | V-79〜V-118 を業務環境の VCS で実行してもらう時期 | T20 (波 3) の後にテスト集を渡す。強度・網の項目 (V-81、V-82、V-85〜V-87、V-110、V-113、V-114) は **T11 (波 4) の前**、他の M2a の項目は M2a の受け入れの前に結果があると望ましい。M2b の項目 (T22、波 9) は M2b の受け入れの前。結果が間に合わなければ暫定のまま進め、届いた時点で M1 と同じく項目ごとに「暫定を VCS に合わせるか」を判断する | T20 の後すぐ |
| **U-5** (M2-R の Q-1/R-5) | 部分選択・連結・幅の違いでつないだ入力・出力ポート (両側がネット) の扱い | (a) VCS に合わせて静的な別名にする (強度を通す。ポートの強制あり = 子の中で入力ポートを駆動すると親にも見える)。M1 の挙動が変わる (M1 の設計集には該当する形が無い)。T14b に S 規模の追加。V-89・V-117 で確かめる。(b) M1 どおり連続代入 (`PortConn`) のまま (強度は strong に変わる、一方向)。追加の作業なし。どちらでも T8・T14a の作業は同じで、回答が T14b の前に無ければ (b) で実装し、(a) は後から足せる (§4.5) | (a) (M2-R の推奨。VCS の結果 V-117 を待ってから決めてもよい) |

### 14.2 マネージャ判断 (D)、決定事項 (2026-12-15)
| ID | 事項 | 決定 |
|---|---|---|
| D-1 | ファイル I/O・数学関数・`$writemem` | **M2b に入れる** (§7、T13) |
| D-2 | 表に無いファイル I/O 関数 (`$fgets`、`$fscanf`、`$sscanf` 等) | **M2-T4 の件数を見て決める**。足すなら T13 に S 規模で追加 |
| D-3 | `inout` のネット型の違う接続 | **§23.3.3.7 の「支配する型があればその型、無ければ外側の型を使い警告」の規則で実装する (`UN` にしない)**。wire/tri は他に従い、supply は他を従える (記憶)。V-88 を組ごと (V-88a〜V-88g) に分けて VCS で確かめ、結果で表を直す (§4.5) |
| D-4 | 強度の組み合わせの定義 | **「取りうる値の集合」の定義を sv-sim の仕様とする** (§3.2)。食い違いうる 2 か所 (D4-a `PuL + Pu1`、D4-b `[St0, Pu0] + WeH`) は V-113・V-114 にし、T1/T2 に固定の例 (付録 A) を入れる |
| Q-2 | 強度だけの変化 (4 値は同じ) で `@(n)`・`$monitor` を起こすか | **起こさない (暫定)**。V-116 で確かめる。ただし MOS のデータ入力・スイッチ網・`%v` の表示の値は強度の変化を反映する (§4.4 の 2、R-2) |
| V 番号 | VCS 確認項目の番号 | **v1 の V-79〜V-112 とレビューの仮番号 V-113〜V-118 をこの順で確定** (V-79〜V-118)。V-84・V-91・V-96・V-99 への追加もレビューどおり (§11) |

### 14.3 リスク
| リスク | 影響 | 対策 |
|---|---|---|
| 規格の本文を参照できない (特に §28.12 の強度の組み合わせ、§23.3.3.7、trireg) | 細部の誤り | 定義を計画に明文化 (§3.2、付録 A) し、参照モデル・Icarus・VCS 確認 (V-79〜V-118) の 3 方向で確かめる。記憶の規則は「(記憶)」と書く |
| スイッチ網の定義そのもの (§4.9.1、§4.9.2) が規格・VCS と違う (T11 では、定義の誤りを実装と参照モデルが共有した) | 網の値の誤り | 定義を性質で書き、参照モデルを性質から別の方法で作る (§3.8)。差分テストでは定義の誤りは見つからないので、期待値の分かる固定の網 (電源、インバータ) と VCS の V-85〜V-87・V-125〜V-131 で確かめる。網は RTL ではまれ |
| Icarus の強度・trireg・`%v` の挙動が規格・VCS と違う | 期待出力が誤る | `known_diff` (`ICARUS:<種類>`) と VCS 確認。設計集で `%v` を使う本数を絞る (§13.3 T7) |
| 規模 (約 2 万行、24 タスク) | 期間 | M2a/M2b に分ける (U-1)。最大 3 体の並列で 14 波 |
| U-1〜U-5 の回答が遅れる | 波の組み替え・手戻り | 各節に回答による違いを書き、既定の進め方 (U-1 (1)、U-3 (a) 相当で UDP の作業を保留、U-5 (b)) で止まらずに進められるようにした |
| `ActiveItem` への変更で M1 の実行順が変わる | M1 の設計集・決定性の回帰 | T10 で M1 の B-4 のテストと設計集の 6 順序を必ず通す。スレッドだけの設計では M1 と同じ順になることを単体テストに |
| ドライバの枠・単位の判定の誤りで、M1 の設計が遅くなる・形が変わる | PERF-1、回帰 | §4.2 の縮退 (ビット範囲・要素ごとの粒度)。T14a で「単位を作らない設計の MIR が M1 と同じ」をゴールドで確かめる |
| 広いネット・配列のネットの多重ドライバで解く費用・枠のメモリが大きい | 遅い・重い | 解く範囲を書いたビットに限る、配列は要素ごとの単位 (R-7)。PERF-3 で計測 |
| `force` の対象を静的に決める前提 | VPI/UCLI の force (M9/M10) で作り直し | `StoreKind::Overridable` を「実行時の旗」に変えられるよう、`store` の中の判定を 1 か所に閉じ込める (§2.4 の M9) |
| generate の特殊化の鍵に外側の genvar の値を入れることで特殊化が増える | 大規模設計でコードが増える | 値が同じなら共有される。PERF-3 (3) で計測。M10 で、本体が genvar に依存しない場合に鍵から外す最適化を検討 |
| `defparam` の反復が収束しない・遅い | elab の時間 | 上限 16 回で `EL` エラー。`defparam` の無い設計は 1 回で終わる |
| 上向きの参照による特殊化の分割 | 特殊化の数の増加 | 上向きの参照を持つ特殊化だけ分割する (§6.4) |
| ivtest の Compare で M1 の合格が減る (出力の差が初めて見える) | 見かけの回帰 | 基準の計測 (M2-T4) を最初に取り、差を分類する。M1 の判定 (Simulate まで) の合格は Compare の前の段階として別に記録する |
| ivtest の分母に M3 の機能で止まるケースが入る (Q-3) | 目標に届かない | U-2 の確認で「計測後に分母と数値を見直す」を合意。T19a で再計測 |
| 設計集の往復が CI とユーザのプッシュに依存 | T7/T21 が遅れる | 設計をまとめて渡し、`icarus-designs` の 1 回の往復で多くを確かめる。T7 は波 2 から始める |
| ファイル I/O がアリーナの外 | M4 の再実行で出力が二重になる | M4 で記録/再生の対象にする (§7)。M2 のスナップショットのテスト (DET-2) はファイル I/O を含めない |

---

## 15. レビュー指摘の対応表

### 15.1 M2-R の minor 指摘 m-1〜m-23
| ID | 対応 | 節 |
|---|---|---|
| m-1 | 15 位置にした理由 (値の分類・組み合わせ・`%v` が変わらない) を書き、T1 で `value_kind` の 120 通りを確かめる | §3.1、§13.3 T1 |
| m-2 | 切り替え先を O(N) の計算 (各ドライバの範囲の端の点) にし、参照モデルの N ≤ 4 の総当たりと差分テスト | §3.2 の 3、§3.8 |
| m-3 | trireg の曖昧な駆動を集合の定義に合わせた (`hull(d の HiZ 以外, c)`)。V-84 に追加 | §4.7、§11 |
| m-4 | §8 (a) を直した (bufif は `Strength` の単位。ドライバの種類で判定) | §8 |
| m-5 | `Res4 { s }` の強度は「4 値 + s」。supply の単位は常に `Strength` | §3.3、§3.4、§4.10、§7 |
| m-6 | `%v` は §21.2.1.5、拡張 VCD は §21.7.3 | 冒頭の注、§1.3、§1.5、§3.7 |
| m-7 | `tranif`/`rtranif` の遅延は M2 の制限の `UN`、`tran`/`rtran` の遅延は `SM` | §1.3、§1.4、§4.11、T5 |
| m-8 | ゲートの端子の暗黙のネットを T5 に足した | §4.10、T5 |
| m-9 | (a) 遅延 0 は遅延なしと同じ (V-99 に追加)。(b) 非定数の遅延は M1 の `Delay` と同じ換算 | §4.11、§5.4、T12 |
| m-10 | (a) 速い道はタスク・関数の本体の外のブロックに限る。(b) 切り離したスレッドは殺さない (V-96)。(c) 関数の中は囲むブロックだけ (Jump)、他は `UN` (V-96) | §5.2、T16 |
| m-11 | `ActiveItem::Thread` に世代を持たせ、取り出しで世代の不一致を捨てる。テストを N-2 に | §4.4 の 3、§5.2、T10、T12 |
| m-12 | ゲート・網の感度を `has_watchers` に含める | §4.4 の 4、T10 |
| m-13 | 重なりの判定を整列して O(n log n) に | §12、T8 |
| m-14 | V-118 を足した。暫定は計画のまま | §4.12、§11 |
| m-15 | T16a・T18・T16 に範囲を割り当て、T10 と T11 を分けた | §2.5 |
| m-16 | (a) T3 を T3a (M2a、波 2) と T3b (M2b、T6 の後・T15 の前) に分けた。(b) T7・T21 の数え方を書いた | §13.1、§13.2 |
| m-17 | DET-1 は出力の一致を主にし、`content_hashes` に `SchedState` の要約を足す。DET-2 に「復元直後の `SchedState` が `==`」 | §10.1、§10.2、T10 |
| m-18 | 右辺の automatic 変数の禁止を T5 に、右辺の感度が空なら追従の本体を作らないを T14b に | §5.1、T5、T14b |
| m-19 | 子の側のポートが式の `inout` を静的な別名 (2) に入れた | §4.5、T14b |
| m-20 | PERF-3 (3) に 4096 回の generate のループの計測を足した | §10.1 |
| m-21 | 連続のドライバを持つ変数はネットと同じ扱い (枠を残し、`release` で戻す)。V-91 に追加 | §5.1、§11、T12 |
| m-22 | `regress-fsv.list` のゴールドの扱いを T4 が基準の計測と一緒に決めて `ivtest-baseline.md` に書く | §9.2、T4 |
| m-23 | `UN0218` の doc とメッセージから `%v` を外すを T5 に | §1.4、T5、§12 |

### 15.2 v1.9 のレビューの対応 (v1.10)
| ID | 対応 | 節 |
|---|---|---|
| R9-1 | 採用。部分ごとに制御を読み直して解く。レビュー案では逆順のベクタの鎖が二次のままなので、`dirty` の段を足して逆順・乱数順も線形にした。発振の数え方に作業量を入れた | §4.9.5、§4.9.7、T11b の 6・7 |
| R9-2 | 採用。上書きの x は 0 と 1 の世界、(P3) の始点に上書き、(P1')。(c) は `SuX` になりうる電源を `Rail` にしない (マネージャ決定)。`force` の対象の supply も同じ理由で節点にし、`rail_sens` は不要になった | §4.9.1、§4.9.3、§4.9.4 |
| R9-3 | 採用。疑似コードを、引き分けの節点から両方を配る形に直した | §4.9.3、W-32 |
| R9-4 | 採用。M2-T11b-icarus。`wand`/`wor` (W-20) は入れない (マネージャ決定) | §13.1、§13.3 |
| R9-5 | 採用。T14a-slot → T11b の直列、枠とタップの説明 | §4.1、§13.1、§13.2 |
| m9-1 | 採用 | §13.3 W-14 |
| m9-2 | 採用。ただし「`Rail` の単位が `Overridable` なら `rail_sens` にある」は、`Overridable` なら `Rail` にしない規則に替えた | §4.9.4 |
| m9-3、m9-4、m9-5 | 採用 (繰り返しの費用、上限を超えたときの注記 `RT0020`、証明の 2 つの穴) | §4.9.3 |
| m9-6、m9-7、m9-8 | 採用 | W-38、V-125 (d)、§13.3 (test-plan の訂正は test-plan の担当が行う) |
| Q9-1、Q9-2 | V-130 (d)、V-84 に追加 | §11 |

### 14.x ユーザ回答 (2026-12-15)
U-1〜U-5 はすべて推奨どおり: U-1 M2a/M2b に分け M2a が先 / U-2 M2a 70%・M2 全体 80% (回帰禁止、基準計測後に見直し) / U-3 UDP は案 (b) / U-4 V-79〜V-118 は M2a の受け入れ前に VCS で実行 / U-5 案 (a) (部分選択・連結のポート接続は別名にし強度を通す。T14b で実装)。
