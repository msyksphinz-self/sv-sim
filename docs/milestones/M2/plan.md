# M2「ネットと inout」詳細計画 (M2-P)

- 作成: 計画エージェント (planner)、2026-12-15
- 対象: `docs/PLAN.md` §0 (目標の「値」「inout」)、§1 (設計原則)、§4 (ネット・強度・inout)、§5、§9.1 (2 つの実行モード)、§10、§11 の M2 行
  (「多重ドライバ、強度、全ネット種別、`tran`、generate、parameter、function/task」/ 完了条件「open-drain バス等の inout テストに合格、ivtest の該当部分に合格」)
- 前提: M1 完了 (2026-12-15、受け入れ基準 29/29)。`docs/STATUS.md` の決定事項ログ、`docs/milestones/M1/plan.md` (以下「M1 plan」)、
  `docs/milestones/M1/test-report.md`、`docs/milestones/M1/ivtest-triage.md`、既存コード (下の §1.4 の棚卸しはコードの `codes.rs` と `"M2"` の grep による)
- 状態: **v1** (計画レビュー前)

> **条番号について**: 規格の本文は計画作成時にも参照できなかった。ただし今回は IEEE 1800-2017 (= IEC 62530:2021) の
> **目次・図表一覧** (第 2 階層までの条の題名と、表・図の題名と頁) を確認できた。
> - **目次で確認したもの (1800-2017 の番号)**: §4.4〜§4.7、§6.5 Nets and variables、§6.6 Net types (Table 6-2 wire/tri、6-3 wand/triand、6-4 wor/trior、6-5 tri0、6-6 tri1、Figure 6-1〜6-3 trireg)、§6.7 Net declarations、§6.9 Vector declarations、§9.4 (Table 9-3 代入内のタイミング制御、Figure 9-1 代入内の repeat)、§9.6 Process control、§10.3 Continuous assignments、§10.6 Procedural continuous assignments、§10.11 Net aliasing、§11.11 min:typ:max、§21.2 (Table 21-4 強度の書式の値、21-5 強度の略記、21-6 強度の書式の説明)、§21.3 File I/O、§21.5 Writing memory、§22.9 `unconnected_drive`、§23.3 Module instances、§23.6 Hierarchical names、§23.7 Member selects and hierarchical names、§23.8 Upwards name referencing (Figure 23-2)、§23.9 Scope rules、§23.10 Overriding module parameters、§27.1〜§27.6 (§27.4 Loop generate、§27.5 Conditional generate、§27.6 External names for unnamed generate blocks)、§28.1〜§28.16 (§28.3 Gate and switch declaration syntax、§28.4 and/nand/…、§28.5 buf/not、§28.6 bufif/notif、§28.7 MOS switches、§28.8 Bidirectional pass switches、§28.9 CMOS switches、§28.10 pullup/pulldown、§28.11 Logic strength modeling、§28.12 Strengths and values of combined signals (Figure 28-2〜28-25)、§28.13 Strength reduction by nonresistive devices、§28.14 Strength reduction by resistive devices (Table 28-8)、§28.15 Strengths of net types、§28.16 Gate and net delays (Table 28-9、Figure 28-26 trireg))、§29 UDP、Annex E。
> - **第 3 階層の番号** (§6.6.4、§9.6.2、§10.6.1、§23.3.3.x、§23.10.1、§28.3.5、§28.16.2 等) は**未検証**。目次の頁から推定したものには「(推定)」と書いた。
> - 1800-2023 で番号がずれている可能性がある。M1 と同じく、コードとテストのコメントには条番号だけを書き、確度の低い規則には「(記憶)」と書く。
>   規格で決まらない挙動・実装で分かれる挙動・記憶に頼った規則は **[要VCS確認 V-n]** と書き、§11 の VCS 確認リストに入れる。
> - マネージャの依頼文の条番号の訂正: trireg の電荷保持と減衰は §28.13 ではなく **§6.6.4 (推定) と §28.15.2/§28.16.2 (推定)**
>   (§28.13 は「非抵抗素子による強度の減衰」)。ゲートの配列は §28.3.5 (範囲) と §28.3.6 (接続の並び、Figure 28-1) (推定)。

---

## 1. 目的とスコープ

### 1.1 目的
Verilog-2005 の設計のうち、M1 で `UN` (M2) にした「ネット・強度・双方向・ゲート・階層の残り」を全部実行できるようにする。
特に **open-drain のバス、トライステートの双方向バス、`inout` ポートを通る階層、`tran` のスイッチ網** を、
強度と解決関数まで規格どおりに動かす (PLAN §0「inout」の行)。あわせて generate・defparam・インスタンスの配列・上向きの階層参照を入れ、
ivtest のゴールド照合 (Compare 段階) を始める。

同時に、後続 (M3 SV、M4 チェックポイント、M5 JIT、M6 並列、M11 高速モード) の妨げにならないよう、
**ネットの解決を MIR の宣言的な表 (§4) とランタイムのサービスに閉じ込め、命令の意味 (Backend) は変えない**。

### 1.2 分割: M2a と M2b (**要ユーザ確認 U-1**)
推定規模は約 2 万行 (テストを除く。§13.1 の合計) で、M1 (約 2 万行、M1a/M1b に分割) と同程度。M1 と同じく 2 つに分けることを提案する。

| 区分 | 内容 | 完了の目安 |
|---|---|---|
| **M2a ネット・強度・inout** | 強度付きの値と解決関数、全ネット種別、多重ドライバ、`inout` ポート、`pullup`/`pulldown`、`unconnected_drive`、ゲートプリミティブ (インスタンスの配列を除く)、`tran` 系スイッチ網、`trireg`、ネット・ゲート・連続代入の遅延と min:typ:max の選択、`force`/`release`/`assign`/`deassign`、`%v`、ivtest の Compare 段階 (照合の仕組みと基準の計測) | open-drain・双方向バス・tran・強度の設計集が Icarus と一致。ivtest の M2a 部分の目標 (§9.2) |
| **M2b 階層と手続きの残り** | generate (ループ・条件・case、genvar、名前、階層名)、インスタンスの配列 (モジュールとゲート)、`defparam`、上向き・別トップの階層参照、階層名のパラメータ参照、階層名の途中の選択 `u[1].x`、`disable`、代入内イベント制御 (ノンブロッキング、`repeat`)、ファイル I/O・数学関数・`$writemem` | generate 等の設計集が Icarus と一致。ivtest の M2 部分全体の目標 (§9.2) |

- 分ける理由: (1) PLAN の M2 の完了条件の前半 (inout テスト) は M2a だけで判定でき、早く「使えるもの」を出せる。(2) ネットの解決 (runtime の新しい部分系) と
  階層の展開 (elab の作り直し) は変更範囲がほぼ重ならず、それぞれで受け入れられる。
- 逆の順 (M2b を先) も可能。generate は M3 の対象 (ibex/picorv32) で多用されるので、M3 を急ぐなら M2b を先にする理由がある。**順序もユーザ確認** (U-1)。
- 分けない場合も、タスク・波 (§13) は同じものを続けて実行する。

### 1.3 M2 で扱う機能

区分の意味は M1 plan §1.3 と同じ (実行 / 読んで無視 / 構文のみ (`UN`) / 未対応)。「M1」の欄は今の診断。

| 分類 | 機能 (条) | M1 | M2 | 区分 |
|---|---|---|---|---|
| ネット種別 | `wire`/`tri` (§6.6、Table 6-2)、`wand`/`triand` (Table 6-3)、`wor`/`trior` (Table 6-4)、`tri0` (Table 6-5)、`tri1` (Table 6-6)、`trireg` (§6.6.4 推定、Figure 6-1〜6-3)、`supply0`/`supply1` (§6.6.6 推定、§28.15)、`uwire` (§6.6.2 推定) | `wire`/`tri` のみ実行、他は `UN0201` | 全部実行。`` `default_nettype`` にも使える (§22.8) | M2a |
| 多重ドライバ | 同じネットの複数のドライバの解決 (§6.6、§28.12)。変数の多重の連続ドライバは誤り (§6.5) | `UN0302` | 実行。変数は `EL` エラー | M2a |
| 強度 | 駆動強度 (§28.11、§28.3.2 推定、Table 28-2)、電荷強度 (`trireg (small)`)、曖昧な強度 (§28.12、Figure 28-5〜28-25)、ネット種別の強度 (§28.15) | `UN0202` | 実行 | M2a |
| 遅延 | 連続代入の遅延 (§10.3.3 推定)、ネットの遅延 (§6.7)、ゲートの遅延 (§28.16、Table 28-9)、trireg の減衰時間 (§28.16.2 推定)、min:typ:max の選択 (§11.11、§28.16.1 推定) | `UN0203`、選択は typ 固定 (V-38) | 実行。選択はオプション (§4.11) | M2a |
| `inout` ポート | 双方向の接続 (§23.3.3)、ネット型の違うポート接続 (§23.3.3.7 推定) | `UN0211` | 実行 (§4.5) | M2a |
| `pullup`/`pulldown` | §28.10 | ゲート扱いで `UN0207` | 実行 | M2a |
| `` `unconnected_drive`` | §22.9 の pull | `UN0401` | 実行 | M2a |
| ゲート | `and`…`xnor` (§28.4、Table 28-3)、`buf`/`not` (§28.5、Table 28-4)、`bufif0/1`・`notif0/1` (§28.6、Table 28-5)、`nmos`/`pmos`/`rnmos`/`rpmos` (§28.7、Table 28-6)、`cmos`/`rcmos` (§28.9) | `UN0207` | 実行 (§4.10) | M2a (配列は M2b) |
| スイッチ | `tran`/`rtran`/`tranif0/1`/`rtranif0/1` (§28.8、§28.13、§28.14) | `UN0207` | 実行 (§4.9) | M2a |
| 手続き的連続代入 | `assign`/`deassign`、`force`/`release` (§10.6) | `UN0208` | 実行 (§5.1) | M2a |
| `%v` | 強度の表示 (§21.2.1 推定、Table 21-4〜21-6) | `UN0218` の一部 | 実行 | M2a |
| `vectored`/`scalared` | §6.9 (推定 §6.9.2) | `UN` (sema) | 読んで無視 (意味を持たない) | M2a |
| generate | ループ・条件・case (§27.3〜§27.5)、`genvar` (§27.4)、名前の無いブロックの名前 (§27.6)、generate ブロックの中の項目への階層名 | `UN0206` | 実行 (§6.1) | M2b |
| インスタンスの配列 | モジュール (§23.3.3.5 推定)、ゲート (§28.3.5〜§28.3.6 推定、Figure 28-1) | `UN0204` | 実行 (§6.2) | M2b |
| `defparam` | §23.10.1 (推定) | `UN0205` | 実行 (§6.3) | M2b |
| 階層参照 | 上向き・別トップ (§23.8)、パラメータの階層名参照 (§23.6)、途中の選択 `gen[1].x`・`u[2].q` (§23.6、§23.7) | `UN0301`、`UN0303`、`UN0215` (パーサ) | 実行 (§6.4、§6.5) | M2b |
| `disable` | 名前付きブロック・タスク (§9.6.2 推定) | `UN0209` | 実行 (§5.2) | M2b |
| 代入内のイベント制御 | `a <= @(posedge c) b;`、`a = repeat (n) @(...) b;`、`a <= repeat (n) @(...) b;` (§9.4.5、Table 9-3、Figure 9-1) | `UN0210` | 実行 (§5.3) | M2b |
| function/task | 本体の機能は M1 で完了。残りは階層・`disable`・generate との組み合わせ (§6.6) | — | 実行 | M2b |
| parameter | 値の決定は M1 で完了。残りは `defparam`、階層名の参照、generate の中の `localparam`/`parameter`、genvar | — | 実行 | M2b |
| システムタスク | ファイル I/O (`$fopen`/`$fclose`/`$fdisplay*`/`$fwrite*`/`$fstrobe`/`$fmonitor`/`$fflush`/`$fgetc`/`$feof`、§21.3)、`$writememh/b` (§21.5)、`$ln`/`$log10`/`$exp`/`$sqrt`/`$pow` (§20.8) | `UN0213` (表の `support: M2`) | 実行 (§7) | M2b (**マネージャ確認 D-1**: M1 plan §1.4 で M2 としたもの。依頼文の一覧には無い) |
| UDP | §29 | パーサの `UN0001` (未対応) | **変えない案** (PLAN §0 の非目標)。**要ユーザ確認 U-3** | — |
| `specify`/`specparam` | §30 | 読み飛ばして無視 / `UN0220` | 変えない (PLAN §0) | — |
| Annex E の指令 (`` `default_trireg_strength`` 等) | Annex E (informative) | 受理して無視 | 変えない (記録だけ) | — |

### 1.4 M1 の `UN` (M2) の棚卸し
`crates/*/src/codes.rs` と `"M2"` の grep (2026-12-15 の HEAD) で見つけたもの。M2 の完了時に、下の「M2 の後」の欄のとおりになっていること (受け入れ基準 UN-1)。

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
| `UN0218` | sema | `%v %u %z %l %p` 等 | `%v` は出さない。`%u %z %l %p` は M3 のまま |
| (sema) `vectored`/`scalared` | sema | `parser/types.rs` の doc に「sema が UN、M2」 | 診断なしで受理 |
| `UN0301` | elab | 上向き・別トップの階層参照 | 出さない (M2b) |
| `UN0302` | elab | 多重ドライバ | 出さない (ネットは解決、変数は新しい `EL` エラー) |
| `UN0303` | elab | パラメータの階層名参照 | 出さない (M2b)。定数式の中の階層名は `SM`/`EL` エラー (§6.3 の注) |
| `UN0401` | mirgen | `unconnected_drive` の pull | 出さない |
| (mirgen) `PortAction::Skip` (`inout`) | mirgen | 接続を作らない | 廃止 (§4.5) |
| (mir) `systask.rs` の `$ln` 等・ファイル I/O の `M2` | mir | 表 | `EXEC` (M2b) |

M2 でも残る `UN` (回す先を書き換える): `UN0212` (automatic 変数の変化待ち、M3/M7)、`UN0214`・`UN0216`・`UN0217`・`UN0219` (M3)、`UN0220` (specparam、非目標)、`UN0405`〜`UN0407` (M3)、`UN0100`・`UN0101`、`UN0001` (SV、UDP、`config`)。
M2 で新しく作る `UN` (M2 の制限。§2.5 の範囲から採番): 例えば、非定数のゲート遅延、`inout` の実引数が名前・選択・連結以外の式、スイッチ網の上限超過の構成 (§4.9) など。

### 1.5 M2 でやらないこと
| 項目 | 回す先 | 備考 |
|---|---|---|
| UDP の評価 | 非目標 (PLAN §0) | **U-3**。構文の扱いは §1.3 |
| `specify`、SDF、パス遅延、タイミングチェック | 非目標 (PLAN §0) | ivtest の `-gspecify` は Skipped のまま |
| 利用者定義の `nettype` (§6.6.7 推定)、`interconnect` (§6.6.8 推定)、`alias` (§10.11) | M3 | MIR の解決単位 (§4.1) は `alias` を「静的な別名」として表せるように作る |
| 拡張 VCD (強度付き、§21.7.4 推定) | 後続 (必要になれば) | VCD は 4 値のまま |
| VPI の `force`/`release`、UCLI の `force` | M9 / M10 | M2 の上書き (§5.1) は静的な対象だけ。動的な対象は §8 の注 |
| 高速モードの変換 (トライステート → mux) | M11 | MIR の表をその変換に使える形にする (§8) |
| `disable fork` (§9.6.3)、`join_any`/`join_none` | M7 | M2 の「切り離したスレッド」(§5.3) の上に作る |
| `.v` を 1364 の規則で厳しく検査する | VCS 確認後 (STATUS 2026-12-14 (3)) | 変えない |
| `@(式)` のグリッチ (V-42)、関数の中の NBA (`UN0217`) | M3 | 変えない |
| `-v`/`-y` のライブラリが入力のマクロを引き継ぐ (V-58) | 後続 | 変えない |
| ファイルハンドルのスナップショット | M4 | §7 の注 |

### 1.6 完了条件 (要約。詳細は §10)
- **M2a**: 強度・ネット種別・多重ドライバ・`inout`・ゲート・スイッチ・`trireg`・遅延・`force` 系の設計集 (open-drain バス、双方向バス、tran 網を含む 15 本以上) が Icarus の期待出力と一致し、
  `fifo`/`reverse`/`shuffle` で出力が同じ。強度の組み合わせ表が参照モデルと全件一致。ivtest の Compare 段階が動き、M2a 部分の目標 (§9.2) を満たす。
- **M2b**: generate・インスタンスの配列・`defparam`・上向きの参照・`disable`・代入内イベント制御・ファイル I/O の設計集 (15 本以上) が一致。ivtest の M2 部分全体の目標 (§9.2) を満たす。
  §1.4 の `UN` が全部なくなっている。

---

## 2. 全体設計

### 2.1 crate ごとの変更
新しい crate は作らない。外部依存も足さない (M1 と同じ規則。必要になったらマネージャに報告)。`#![forbid(unsafe_code)]` も維持する。

| crate | M2 で足すもの | 主な節 |
|---|---|---|
| `svsim-logic` | `strength` (強度付きの値、組み合わせ、減衰、ゲートの真理値)、`ops::resolve` (4 値の解決関数のワード並列カーネル)、`%v` の書式化 | §3 |
| `svsim-logic-ref` | 強度の参照モデル (集合の定義どおりの総当たり) | §3.8 |
| `svsim-syntax` | 階層名の途中の定数の選択 (`gen[1].x`) のパース。それ以外の M2 の構文は M1 で読める | §6.5 |
| `svsim-sema` | HIR: ネット種別・強度・遅延・ゲート・スイッチ・`inout`・手続き的連続代入・`disable`・代入内イベント・generate・インスタンスの配列・`defparam`・階層名の選択。型検査: 強度の指定の検査、遅延の式、genvar、`force`/`assign` の左辺の規則、min:typ:max の選択 | §4〜§6 |
| `svsim-elab` | ドライバ表 v2 (強度・遅延・`inout`・ゲート・pull)、`uwire`/変数の多重ドライバの検査、ネット型の違うポート、generate の展開と generate ブロックの特殊化、インスタンスの配列、`defparam` の反復、上向き・別トップ・パラメータの階層参照、選択付きの階層名 | §4.5〜§4.8、§6 |
| `svsim-mir` | ネットの表 `NetTable` (解決単位、ドライバの枠、ゲート、スイッチ網、上書きの位置)、新しい命令・終端・プロセスの種類、`InstKind`、`ScopeKind::GenBlock`、検証器 | §4.1、§5、§6.1 |
| `svsim-mirgen` | 解決単位の判定と構築、局所番号の規則 (5) (駆動の位置)、`inout` の静的な別名、ゲート・スイッチの表、上書きの本体、`disable` の領域、代入内イベントの子、generate ブロックの特殊化の番号付け | §4、§5、§6 |
| `svsim-runtime` | `net` (解決、ドライバの枠への書き込み、遅延の予約と慣性、ゲートの評価、スイッチ網の解法、trireg)、Active の要素の一般化 (`ActiveItem`)、上書き (`force` 等)、スレッドの強制終了 (`disable`)、切り離したスレッド、`%v`、ファイル I/O | §4、§5、§7 |
| `svsim-interp` | 新しい命令 (`DriveDelayed`、`Force` 系、`Spawn`) と終端 (`Disable`) | §5 |
| `svsim-driver` / `svsim-cli` | 遅延の選択のオプション (`--delays=min|typ|max`、VCS 互換の `+mindelays`/`+typdelays`/`+maxdelays`)、ファイル I/O の作業ディレクトリ | §4.11、§7 |
| `svsim-corpus` | ivtest の Compare 段階 (ゴールド、`diff=`、出力の判定)、M2 の部分集合 `ivtest-m2` | §9.2 |
| `svsim-difftest` / `tests/designs` | 設計集の追加 (30 本以上) | §9.1 |
| `tests/vcs-check` | V-79 以降 | §11 |

**変えないもの**: `Backend` トレイト (M1 plan §6.2) のシグネチャ。ネットの解決・ゲート・スイッチは runtime のサービスで、命令の意味ではない (PLAN §1 の runtime の役割「ネット解決、スイッチネットワーク」)。
`RtCtx` にはメソッドを足すだけ (§4.4、§5)。

### 2.2 パイプラインの変化
```
 [sema]    HIR に generate の構成 (GenConstruct/GenBlockDef) と項目の持ち主 (Owner)、ゲート、defparam を足す
 [elab]    段階 1: 木とパラメータ + generate の展開 + インスタンスの配列 (+ defparam の反復、§6.3)
           段階 1.5 (新): 上向き・別トップの参照の解決と、それによる特殊化の分割 (§6.4)
           段階 2: 全特殊化 (モジュール、generate ブロック) の本体の型検査
           段階 3: ドライバ表 v2、uwire・変数の多重ドライバの検査
 [mirgen]  解決単位・ドライバの枠・ゲート・スイッチ網・上書きの表 (NetTable) を作る (インスタンス側)。本体側は駆動の位置へ Store
 [runtime] store がドライバの枠を書いたら解決単位を解く。ゲート・スイッチ網・遅延の事象は Active の要素 (ActiveItem)
```

### 2.3 横断的な設計原則 (PLAN §1) の実現
| 原則 | M2 での実現 |
|---|---|
| 全状態はアリーナに | ドライバの枠 (`SignalKind::DriverSlot` の信号)、強度の面 (解決単位ごとのバイト列)、trireg の電荷 (メンバの値そのもの) はすべて `WordArena`。遅延の予約、上書きの状態、スイッチ網の「要再計算」、ゲートの `queued` は `SchedState` (添字とワード列だけ、`Clone`)。ファイルハンドルだけはアリーナ外 (§7、M4 で扱う) |
| 決定性 | 解決はドライバの順 (`DrvSlotId` 順) の畳み込みで、順序に依らないことを単体テストで確かめる (§3.2)。ゲート・スイッチ網・遅延の事象は Active の要素として §6.5 の規則 (拡張は §4.4) で並ぶ。スイッチ網の反復は節点の番号順 (§4.9)。`HashMap` の反復順を使わない |
| デバッグ情報・ドライバ情報 | ドライバの枠は `DriverId` を持ち、ネットの値を作ったドライバを M4 の `why` がたどれる (PLAN §4.6 の「X の原因はどのドライバの衝突か」)。ゲート・上書き・スイッチにもソースの位置を持たせる |
| 縮退 (PLAN §4.2) | ドライバが 1 つで強度が既定のネット (ほとんどのネット) は M1 と同じく直接書く。解決単位を作るのは §4.2 の条件のときだけ。単位の中でも、強度が絡まないものは 4 値のワード並列の解決 (`Res4`) にする |

### 2.4 後続のマイルストーンとの関係
| 後続 | M2 で守ること |
|---|---|
| M3 SV | `logic` の変数への連続代入 (§6.5 の 1 ドライバ規則) は M2 の「変数の多重ドライバの検査」(§4.8) をそのまま使う。利用者定義の `nettype` は `ResKind` に「利用者の解決関数 (`FuncId`)」を足して表す (MIR の形は変えない)。`alias` (§10.11) は §4.5 の静的な別名で表す |
| M4 チェックポイント・再実行 | 新しい状態はすべてアリーナか `SchedState` (§2.3)。遅延の予約・上書き・スイッチ網の状態を含めたスナップショット → 復元 → 再実行の一致を M2 で確かめる (受け入れ基準 DET-2)。ファイル I/O の出力は M4 で記録/再生の対象にする (§7) |
| M5 JIT | 命令は増えるが、ネットの解決は runtime の関数呼び出し 1 回 (`RtCtx::store` の中)。JIT は `SignalInfo.store` (§4.1 の `StoreKind`) が `Plain` の信号だけをインラインで書き、それ以外は runtime を呼ぶ。ゲートは表なので、JIT が後で翻訳してもよい (MIR は変えない) |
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
| M2-T17 (mirgen M2b) | `EL0430`〜`EL0449`、`UN0420`〜`UN0429` |
| M2-T10/T11 (runtime net) | `RT0010`〜`RT0029` |
| M2-T12 (runtime 上書き・interp) | `RT0030`〜`RT0039`、`RT1002`〜`RT1009` |
| M2-T15 (runtime disable・切り離し) | `RT0040`〜`RT0049`、`RT1010`〜`RT1019` |
| M2-T13 (systask) | `RT0109`〜`RT0129` |
| M2-T18 (driver) | `DR0014`〜`DR0019` |
- 範囲が足りなければ実装の前にマネージャに報告する。一意性は既存の driver の単体テスト (`codes::tests`) で検査される。

---

## 3. 強度付きの値 (`svsim-logic::strength`、M2-T1)

### 3.1 強度の尺度と 1 ビットの表現
強度は 8 段階 (§28.11、Table 28-7 推定): `supply`(7) `strong`(6) `pull`(5) `large`(4) `weak`(3) `medium`(2) `small`(1) `highz`(0)。
`large`/`medium`/`small` は電荷強度 (trireg)、`supply`/`strong`/`pull`/`weak`/`highz` は駆動強度。

強度の尺度 (Figure 28-2「Scale of strengths」) を 15 個の位置で表す:
```
位置:   0    1    2    3    4    5    6    7    8    9    10   11   12   13   14
       Su0  St0  Pu0  La0  We0  Me0  Sm0  HiZ  Sm1  Me1  We1  La1  Pu1  St1  Su1
```
**1 ビットの値は、この尺度の上の連続した範囲 `[lo, hi]` (`lo ≤ hi`)** とする (§28.12 の「曖昧な強度は強度の範囲で表す」(記憶) の形)。
`HiZ` は 0 側・1 側の区別をしない 1 つの位置にする (Z は「どちらの値も駆動していない」ので、範囲の端としては 1 つで足りる)。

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

### 3.2 組み合わせ (§28.12) の定義
規格の規則 (§28.12.1 曖昧でない強度の組み合わせ、§28.12.2〜§28.12.3 曖昧な強度、§28.12.4 配線論理、いずれも推定の番号) を、
**「曖昧な値 = 取りうる曖昧でない値の集合」とみなした定義**で実装する。規則の文面を確認できないので、この定義を sv-sim の仕様とし、
規格の図 (Figure 28-3〜28-25) の例と Icarus・VCS の結果で確かめる [要VCS確認 V-81、V-82]。

1. **点** (尺度の 1 位置) どうしの組み合わせ `comb_point(a, b)` (配線の種類 `k` ごと):
   - どちらかが HiZ なら他方。
   - 強度が違えば強い方 (§28.12.1、Figure 28-3「Combining unequal strengths」)。
   - 強度が同じで値も同じならそれ。
   - 強度が同じで値が逆: `wire`/`tri`/`tri0`/`tri1`/`trireg`/`supply*`/`uwire` は「その強度の X」= `[s の 0, s の 1]` (Figure 28-4)。
     `wand`/`triand` は 0 側の点、`wor`/`trior` は 1 側の点 (§28.12.4 配線論理、Figure 28-24。記憶)。
2. **範囲** どうし: `comb(A, B) = hull { comb_point(x, y) | x ∈ A, y ∈ B }` (`hull` は位置の最小〜最大)。範囲 `[lo, hi]` の要素は lo..=hi の全位置。
3. **N 個のドライバ**: `DrvSlotId` の順の左畳み込み `comb(comb(d1, d2), d3) …`。
   **単体テストで、120 通りの全 3 つ組について結合則と交換則が成り立つことを確かめる** (M2-T1/T2)。成り立たない組が見つかったら、
   畳み込みではなく N 個の集合の定義 (`hull { comb_point(x1, …, xn) }`) で計算する形に切り替え、マネージャに報告する (決定性は順序の固定で保たれるが、正しさのため)。
4. 表: `comb` は配線の種類 (`Wire`, `Wand`, `Wor`) ごとに 120×120 の `u8` の表 (計 43 KB) を、`const fn` か初回の `OnceLock` で作る。
   層 1 (1 ビット) の関数と、層 2 (ビット列) のカーネル (`resolve_strength(kind, slots: &[&[SVal]], out: &mut [SVal])`) を持つ。

```rust
pub enum WiredKind { Wire, Wand, Wor }
pub fn comb(k: WiredKind, a: SVal, b: SVal) -> SVal;                 // 層 1
pub fn resolve_strength(k: WiredKind, drivers: &[&[SVal]], out: &mut [SVal]); // 層 2 (幅 = out.len())
```

### 3.3 ネット種別ごとの解決 (§6.6、§28.15)
| 種別 | 解決 | 条 |
|---|---|---|
| `wire`、`tri` | `comb(Wire, …)` | §6.6 Table 6-2 |
| `wand`、`triand` | `comb(Wand, …)` | Table 6-3、§28.12.4 |
| `wor`、`trior` | `comb(Wor, …)` | Table 6-4 |
| `tri0` / `tri1` | 暗黙のドライバ `Pu0` / `Pu1` を足して `comb(Wire, …)` (§28.15.1 推定)。4 値で見れば全ドライバが Z のとき 0 / 1 | Table 6-5/6-6 |
| `supply0` / `supply1` | 暗黙のドライバ `Su0` / `Su1` を足して `comb(Wire, …)` (§28.15.3 推定) [要VCS確認 V-111] | §6.6.6 推定 |
| `trireg` | ドライバ (暗黙のものは無い) を `comb(Wire, …)`。結果が HiZ なら**電荷保持の状態**で、直前の値 (0/1/X) を電荷強度 (既定 `medium`、`trireg (small)` 等) で保つ。減衰時間があれば、保持に入ってからその時間後に X (§4.7) | §6.6.4 推定、§28.15.2/§28.16.2 推定 |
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
- `trireg` の `Res4` は「結果が z のビットは前の値を保つ」(単独の trireg で、全ドライバが強さ ≥ 電荷強度でない場合も、ドライバがあれば駆動の状態なので結果は同じ)。
- **等価性**: 条件を満たす入力で、`Res4` の結果と「`from_logic` → `resolve_strength` → `to_logic`」の結果が一致することをプロパティテストで確かめる (幅 1/63/64/65/128/1000)。

### 3.5 強度の減衰 (§28.13、§28.14)
```rust
pub fn reduce_nonresistive(v: SVal) -> SVal; // supply → strong、他はそのまま (§28.13。記憶)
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

### 3.7 `%v` の書式 (§21.2.1 推定、Table 21-4〜21-6)
```rust
/// 1 ビットの %v の 3 文字 (例 "St1"、"Pu0"、"HiZ"、"StX"、"StL"、範囲の両端が違う曖昧な値は数字 2 つ + 値 (例 "65X")。記憶)。
pub fn format_strength(v: SVal, out: &mut String);
```
- ベクタの `%v` は各ビットを MSB から空白区切りで出す (記憶) [要VCS確認 V-80]。厳密な書式は Table 21-4〜21-6 を実装時に確かめ、確かめられない点は VCS 確認に回す。

### 3.8 参照モデル (`svsim-logic-ref`、M2-T2、別個体)
- 本計画 §3.1〜§3.6 の**文章の定義だけ**から書く (svsim-logic の実装を読まない。M0 と同じ考え方)。
  `comb` は集合の定義 (§3.2 の 2) を総当たりで計算する (表を使わない)。
- 差分テスト (svsim-logic の `tests/diff_strength.rs`): `comb` の 3 種 × 120×120 の全件、`from_logic` の 4 × 25 (駆動強度の組) の全件、
  `reduce_*` の 120 全件、`gate_*` の全入力、`resolve_strength` と `resolve4` の幅を変えたランダム入力、結合則・交換則の全 3 つ組 (§3.2 の 3)。

---

## 4. ネットの解決 (MIR の表 + runtime)

### 4.1 解決単位 (NetUnit) とドライバの枠 (driver slot)
**方針**: 多重ドライバや特殊な種別のネットは「解決単位」にまとめ、各ドライバは自分専用の**ドライバの枠** (ネットと同じ形の隠れた信号) に書く。
ドライバの枠が変わったら runtime が単位を解き、結果を単位のメンバ (ネットの格納) に書く。読む側は M1 と同じくネットの格納を 4 値で読む。

```rust
// svsim-mir (M2-T3)。すべて MirDesign.nets に置く。インスタンスごと (ゲートも) の実体の表。
define_index!(pub struct UnitId;); define_index!(pub struct DrvSlotId;); define_index!(pub struct GateId;);
define_index!(pub struct CompId;); define_index!(pub struct OverrideSiteId;); define_index!(pub struct RegionId;);

pub enum SignalKind { Var, Net, Event, SubrStatic, /* M2 */ DriverSlot, Hidden /* ゲートの入力の式などの合成ネット */ }

pub struct SignalInfo { /* M1 の欄 */ ..., pub store: StoreKind, pub net: Option<NetSigInfo> }
/// 書き込みの扱い (M5 の JIT がインラインで書けるのは Plain だけ)。
pub enum StoreKind { Plain, DriverSlot(DrvSlotId), Overridable /* force/assign の対象 (§5.1) */ }
pub struct NetSigInfo { pub kind: NetKind /* §3.3 の種別 */, pub segs: Range<u32> /* NetTable.sig_segs の範囲 */ }

pub struct NetTable {
    pub units: IndexVec<UnitId, NetUnit>,
    pub members: Vec<UnitMember>,          // NetUnit.members が範囲を指す
    pub taps: Vec<UnitTap>,                // NetUnit.taps が範囲を指す
    pub slots: IndexVec<DrvSlotId, DriverSlot>,
    pub sig_segs: Vec<SigSeg>,             // 信号 → (単位, ビット範囲)。信号の全ビットを覆う
    pub gates: IndexVec<GateId, GateInfo>, pub gate_pins: Vec<GatePin>,
    pub gate_sens: CsrTable<SignalId, GateId>,      // 入力の信号 → ゲート (GateId 順)
    pub comps: IndexVec<CompId, Component>, pub switches: Vec<SwitchInfo>, pub comp_nodes: Vec<CompNode>,
    pub comp_sens: CsrTable<SignalId, CompId>,      // スイッチの制御の信号 → 網
    pub overrides: IndexVec<OverrideSiteId, OverrideSite>,   // §5.1
}
pub struct NetUnit {
    pub kind: ResKind,            // Wire | Wand | Wor | Tri0 | Tri1 | Trireg { charge: Strength } | Supply0 | Supply1
    pub mode: ResMode,            // Res4 { s: Strength } | Strength
    pub width: u32,
    pub members: Range<u32>,      // 単位のビット [0, width) = 各メンバの信号のビット [bit_lo, bit_lo + width)
    pub taps: Range<u32>,         // 寄与するドライバの枠 (DrvSlotId 順)
    pub strength_off: Option<WordOffset>, // ResMode::Strength の強度の面 (アリーナ、width バイト)
    pub delay: Option<DelaySpec>, // ネットの遅延 (§4.11)
    pub decay: Option<u64>,       // trireg の減衰時間 (刻み)
    pub comp: Option<CompId>,     // スイッチ網に入っていれば
    pub span: Span,
}
pub struct UnitMember { pub sig: SignalId, pub bit_lo: u32 }
pub struct UnitTap { pub slot: DrvSlotId, pub slot_bit_lo: u32 } // 枠のビット [slot_bit_lo, +width) が寄与する
pub struct SigSeg { pub unit: UnitId, pub sig_bit_lo: u32, pub unit_bit_lo: u32, pub width: u32 }
pub struct DriverSlot {
    pub sig: SignalId,            // 格納 (SignalKind::DriverSlot。対象のネットと同じ型・配列の形)
    pub target: SignalId,         // 駆動するネット
    pub format: SlotFormat,       // Value4 (4 値 + 静的な強度 strength) | Strength (1 ビット 1 バイトの SVal。ゲート・pull)
    pub strength: DriveStrength,
    pub driver: Option<DriverId>, // 由来 (M4 の why 用)
    pub constant: Option<ConstRef>, // pullup 等の定数のドライバ
}
```
- **ドライバの枠は対象のネット全体の影** (同じ型、同じ配列の形)。初期値は X (プロセスのドライバ、§4.12) で、ドライバが書かないビットは Z を書いておく
  (例 `assign w[3:0] = a;` の枠のビット [7:4] は常に Z)。こうすると、本体の `Store` の `SigPlace` (選択を含む) を M1 と同じ意味で使える。
- **単位とメンバ**: ポートコラプスで格納を共有したネット (M1) は、単位のメンバ 1 個。`inout` の部分選択の接続 (§4.5) では、
  別々の格納の信号のビット範囲が同じ単位のメンバになる (解いた値を全メンバに書く)。
- **単位の値の格納**: メンバの格納そのもの (4 値)。`ResMode::Strength` なら強度の面も単位ごとに持つ (`strength_off`)。

### 4.2 解決単位が要る条件 (縮退。PLAN §4.2)
ネット (コラプスの後の実体) が次の**どれか**を満たすときだけ、そのネットの全ビットを単位で管理する。満たさなければ M1 と同じく、ドライバが直接ネットに書く。

1. 同じビットを駆動するドライバが 2 つ以上 (M1 の重なりの判定と同じ。ビットが重ならない部分代入どうしは直接書いてよい)。
2. 種別が `wire`/`tri`/`wand`/`wor`/`triand`/`trior`/`uwire` 以外 (`tri0`/`tri1`/`supply*`/`trireg`)。
3. 既定 (`strong0, strong1`) でない駆動強度のドライバがある、または曖昧な出力を持つゲート (bufif/notif/MOS/cmos) か pull が駆動する。
4. ネットの遅延がある。
5. スイッチ (`tran` 系) の端子になっている、または `inout` の部分接続 (§4.5) のメンバ。
6. `force` の対象 (§5.1。解放したときにドライバの値に戻すため、ドライバの値を枠に残す)。

`ResMode` は `Res4 { s }` (§3.4 の条件を満たすとき) か `Strength`。決めるのは mirgen (M2-T14a)。

### 4.3 局所番号の規則 (5): 駆動の位置
本体は特殊化ごとに 1 つ (M1 plan §5.1) なので、「このドライバの書き込み先がネットそのものか、ドライバの枠か」はインスタンスごとに違いうる。
そこで、**継続的なドライバの書き込み位置ごとに局所番号を 1 つ**振る (M1 plan §5.1 の規則 (1)〜(4) の後):

- (5) 連続代入の左辺の葉 (連結の要素ごと)、ネット宣言の代入、コラプスしないポート接続の書き込み側 (出力ポートは親の左辺値の葉、入力ポートは子のポートの宣言)、
  を、特殊化の中の出現順に。各インスタンスの `inst_slots` には、そのインスタンスで対象のネットが単位で管理されていればその位置のドライバの枠の信号を、
  されていなければネットそのものを入れる。
- 本体 (`ContAssign`/`PortConn`) の `Store` の `dst` は規則 (5) の局所番号にする。**読む側** (右辺に同じネットが出る場合) は規則 (1) の局所番号のまま (解決後の値を読む)。
- `Inst::Store.driver` は引き続き `None` (ドライバの枠の `DriverSlot.driver` に由来を持たせる)。

### 4.4 解決の時期と実行順 (§4.4〜§4.7 の領域の中の扱い)
1. **ドライバの枠への `store`**: `RtCtx::store` は `StoreKind::DriverSlot(k)` の信号への書き込みで、枠の値を書いた後、変化があれば**その場で**単位を解き
   (`net::resolve_unit`)、メンバに書いて (変化の検出つき)、メンバの読み手を起こす (M1 の `notify_change`)。M1 の連続代入がネットを書いた直後に読み手を起こすのと同じ時期。
   単位がスイッチ網に入っている (`comp: Some`) か、ネットの遅延がある場合は、その場で解かず §4.9 / §4.11 の事象にする。
   解いた結果を書くのはネットの格納だけで、他のドライバの枠には書かないので、`store` は再帰しない。
2. **Active の要素の一般化**: M1 の `active: VecDeque<ThreadId>` を `VecDeque<ActiveItem>` にする。
   ```rust
   pub enum ActiveItem { Thread(ThreadId), Gate(GateId), Comp(CompId), Pending(PendingId) }
   ```
   - `Gate`: ゲートの入力が変わった (§4.10)。`Comp`: スイッチ網の再計算 (§4.9)。`Pending`: 遅延の事象 (§4.11)。
   - 各種類に `queued` の旗を持ち、同じ要素を二重に入れない。`--sched-order=reverse`/`shuffle` は要素の種類によらず同じ規則で取り出す (M1 plan §6.5 規則 7)。
   - 「Active 領域の中の再実行の上限」(M1-T28) をゲートと網にも数える (0 遅延のゲートの発振で止まらない設計を `RT0002` にする)。
3. **§6.5 規則 2 の拡張** (1 回の書き込みで起きるもの): 静的な感度のプロセス (`ProcInstId` 順) → ゲート (`GateId` 順) → スイッチ網 (`CompId` 順) → 動的な待ち合わせ (登録順)。
4. **§6.5 規則 1 の拡張** (時刻 0): (a) 連続代入・ポート接続、(a') 全ゲート (`GateId` 順。入力が変わらなくても 1 回評価する [要VCS確認 V-102])、(a'') 全スイッチ網、(b) `initial`/`always`。
5. 規格は同じ領域の中の順序を決めない (§4.7) ので、これは sv-sim の決定的な選択。

### 4.5 `inout` とポート (§23.3.3)
- **入力・出力ポート**: M1 のポートコラプスの規則 (M1 plan §5.6) のまま。コラプスしない接続は連続代入 (`PortConn`) で、対象のネットのドライバの 1 つになる
  (ネットが多重ドライバなら規則 (5) でドライバの枠に書く)。コラプスしない接続を通った値の強度は strong になる (連続代入なので) [要VCS確認 V-89]。
- **`inout` ポート** (双方向):
  1. 親の側が**単純な名前**で、子のポートが単純なポートで、幅・2/4 値・配列の形が同じ → **コラプス** (格納を共有。M1 と同じ形)。両側のドライバは 1 つの単位に集まる。
  2. 親の側が**名前の定数の選択・連結** (`.sda(bus[0])`、`.d({a, b[3:0]})`)、または幅が違う → **静的な別名**: 子のポートのネットと親の側の各ビットを同じ単位のメンバにする
     (ビットごとの素集合で、同じ単位に入るビットをまとめ、連続するビットを 1 つのメンバ (`bit_lo`, 幅) にする)。格納は共有しない (解いた値を全メンバに書く)。
     幅が違う場合は、§23.3.3 の代入の規則で揃う下位のビットだけをつなぎ、余りのビットは接続しない (記憶。[要VCS確認 V-88])。
  3. 親の側がそれ以外の式 (演算・関数呼び出し・変数) → `SM`/`EL` エラー (`inout` に接続できるのはネットの左辺値。§23.3.3 推定)。変数を `inout` に接続するのも誤り (記憶)。
- **ネット型の違う接続** (§23.3.3.7 推定「dissimilar net types」): コラプス・別名でできた単位の種別は、構成員の種別から規格の規則で決める。
  M2 で扱う組み合わせ: 同じ種別、片方が `wire`/`tri` (もう片方の種別にする。記憶)。それ以外の組み合わせは規則の本文を確かめるまで `UN` (M2 の制限) にし、
  [要VCS確認 V-88] の結果で広げる。**推測で表を作らない**。
- `tran` で表すことはしない (`tran` は supply を strong に下げる (§28.13) ので、ポートの意味と違う可能性がある。別名の方が速い)。
- VCD・`%m`・階層名: コラプスは M1 と同じく別名 (`SignalAlias`)。静的な別名のメンバはそれぞれ自分の信号として出る (値は同じ)。

### 4.6 pull と定数のドライバ (`pullup`/`pulldown`、`` `unconnected_drive``、`tri0`/`tri1`、`supply*`)
- `pullup (w)`/`pulldown (w)` (§28.10): 定数のドライバの枠 (`SlotFormat::Strength`、値 `Pu1`/`Pu0` か指定の強度) を単位に足す。プロセスもゲートも作らない。
- `` `unconnected_drive pull1/pull0`` (§22.9): その指令の下のモジュールのインスタンスで、**未接続の入力ポート**のネットに `Pu1`/`Pu0` の定数のドライバを足す
  (記憶: 入力ポートだけ。出力・`inout` は対象外) [要VCS確認 V-109]。M1 の `UN0401` の位置 (`design.rs`) を置き換える。
- `tri0`/`tri1`/`supply0`/`supply1`: 単位の種別の暗黙のドライバ (§3.3)。枠は作らない。

### 4.7 `trireg` (§6.6.4 推定、§28.15.2 推定、§28.16.2 推定)
- 駆動の状態: ドライバの解決が HiZ でない → その値。電荷の値 = その値の 0/1/X。
- 電荷保持の状態: 解決が HiZ → メンバの直前の値を電荷強度で保つ (強度の面は `[電荷強度の 0/1]` か X の範囲)。
- 減衰 (`trireg #(rise, fall, decay) t;`): 保持の状態に入った時刻 + 減衰時間に「X にする」事象 (`Pending`、§4.11) を予約し、その前に駆動されたら取り消す。
  減衰の値と時刻の細部 (減衰中の X の強度、保持に入ったのが X の場合) は [要VCS確認 V-84]。
- スイッチ網の中の trireg (容量の共有、Figure 6-2/6-3) は §4.9 の 2 段の計算。
- 初期値: X (保持の状態で始まる。記憶)。

### 4.8 `uwire` と変数の多重ドライバ (elab、M2-T8)
- `uwire` (§6.6.2 推定): コラプス・別名をした後で、同じビットのドライバが 2 つ以上なら `EL` エラー [要VCS確認 V-112]。
- 変数 (§6.5): 連続のドライバ (出力ポートの接続を含む) が 2 つ以上、または連続のドライバと手続きの書き込みの両方がある → `EL` エラー (M1 の `UN0302` の変数の場合を置き換える)。
- ネット: `UN0302` を出さない (解決する)。

### 4.9 スイッチ網 (`tran`、`rtran`、`tranif0/1`、`rtranif0/1`、§28.8、§28.13、§28.14)
**網の構築** (mirgen、M2-T14b): 節点 = 単位のビット `(UnitId, bit)`、辺 = スイッチ 1 個 (スカラの端子 2 つ。`tranif` は制御の信号とビット)。
辺でつながった節点の連結成分を 1 つの網 (`Component`) にする。網に入った単位は `comp: Some` で、`ResMode::Strength`。

**再計算の時期**: 網の中の単位のドライバの枠が変わった、または網のスイッチの制御 (`comp_sens`) が変わった → `ActiveItem::Comp(c)` を 1 回だけ入れる。

**解き方** (`net::switch::solve`、決定的):
1. 各節点の「自分のドライバの値」`own[n]` = その単位のビットのドライバの枠と暗黙のドライバの `comb` (trireg の電荷は入れない)。
2. **駆動の固定点**: `v[n] := own[n]` から始め、作業リスト (節点の番号順) で
   `v[n] = comb(kind(n), own[n], ⊕_{辺 e = (n, m)} pass(e, v[m]))` を変化が無くなるまで繰り返す。
   - `pass(e, x)`: スイッチがオン → 非抵抗なら `reduce_nonresistive(x)`、抵抗 (`r` 付き) なら `reduce_resistive(x)`。オフ → HiZ。
     制御が x/z → `hull(オンのときの値, HiZ)` (§28.8、記憶) [要VCS確認 V-87]。`tran`/`rtran` は常にオン。
   - `comb` は強度の尺度の上で単調 (入力が「広がる・強くなる」と出力も) なので、最小の固定点に収束する。
     反復の上限は `節点数 × 32` (尺度の高さ 15 の 2 倍強) とし、超えたら `RT` エラー (`net::switch` の誤りを検出するため。正しい実装では起きない)。
3. **電荷の共有** (trireg): 2 の結果が HiZ の trireg の節点どうしを、オンのスイッチでつながった範囲で、電荷の値 (直前の値 × 電荷強度) を `own` にして 2 と同じ固定点を求める
   (強い電荷 (大きい容量) が勝つ。Figure 6-3 の考え方、記憶) [要VCS確認 V-85]。
4. 各節点の値を単位の強度の面とメンバに書き (変化の検出つき)、trireg の電荷の状態を更新する (§4.7)。
- 費用: 網の大きさに比例。tran 網は RTL ではまれ (パッドモデル、I2C のモデル) なので、M2 は正しさを優先する。大きな網の性能は M5 以降。
- 網が無い単位 (ほぼ全部) はこの処理を通らない。

### 4.10 ゲート (§28.3〜§28.7、§28.9、§28.10)
- **表で持つ**: ゲートはインスタンスごとの実体 `GateInfo` (MIR の本体を作らない)。runtime の `net::gate` が評価する。
  ```rust
  pub struct GateInfo { pub kind: GateKind, pub pins: Range<u32> /* gate_pins: 出力 → 入力の順 */, pub strength: DriveStrength,
                        pub delay: Option<DelaySpec>, pub inst: InstId, pub span: Span }
  pub enum GateKind { Nary(GateFn), Buf { inv: bool }, Bufif { inv: bool, ctl_high: bool },
                      Mos { ctl_high: bool, resistive: bool }, Cmos { resistive: bool } }
  pub struct GatePin { pub sig: SignalId, pub bit: u32, pub out: Option<GateOut> }
  pub enum GateOut { Direct /* ネットに直接書く (§4.2 を満たさない出力) */, Slot(DrvSlotId) }
  ```
  `pullup`/`pulldown` は定数のドライバ (§4.6)、`tran` 系は網の辺 (§4.9) なので `GateInfo` にしない。
- **端子**: 出力はネットの左辺値 (スカラのネットかビット選択)。入力が式 (信号のビット以外) なら、mirgen が隠れたネット (`SignalKind::Hidden`) と、
  それを駆動する連続代入を作ってつなぐ (ゲートの評価は信号のビットだけを読む)。
- **評価**: 入力 (`gate_sens`) が変わる → `ActiveItem::Gate(g)` → 入力を読み (MOS のデータは強度付き: 単位の強度の面、なければ「4 値 + strong」)、
  §3.6 の関数で出力を求め、出力 (直接か枠) に書く。遅延があれば §4.11 の予約。
- 出力の 4 値が z/L/H になりうるゲート (bufif/notif/MOS/cmos) の出力のネットは、§4.2 の 3 により単位 (`Strength`) になる。
  `and` 等で既定の強度・1 ドライバなら直接書く (ゲートの多い設計でも単位を作らない)。
- 強度の指定 (Table 28-2「Valid gate types for strength specifications」) とゲートの種類の組み合わせの検査は sema (M2-T5)。
- **ゲートの配列** (§28.3.5〜§28.3.6 推定、Figure 28-1) は M2b (§6.2 と同じ分配の規則)。

### 4.11 遅延 (§10.3.3 推定、§6.7、§28.16、Table 28-9)
- **遅延の形**: `#d`、`#(rise, fall)`、`#(rise, fall, turnoff)` (各値は min:typ:max 可)。
  ```rust
  pub struct DelaySpec { pub rise: u64, pub fall: u64, pub turnoff: Option<u64> }  // 刻み (全体の精度) に変換済み
  /// Table 28-9 (記憶): 新しい値が 0 → fall、1 → rise、z → turnoff (無ければ min(rise, fall))、x → min(rise, fall, turnoff)。
  /// ベクタの値の変化は、新しい値の (LSB でなく) 全体で: 全ビット 0 なら fall … (記憶) [要VCS確認 V-99]
  pub fn select_delay(d: &DelaySpec, old: ValueRef, new: ValueRef) -> u64;
  ```
- **慣性遅延** (§10.3.3、§28.16 の記憶): ドライバ (連続代入の葉・ゲートの出力・単位のネットの遅延) ごとに「予約中の更新」を 1 つだけ持つ。
  新しい値を評価したら、予約中のものを取り消し、新しい値が今の値と違えば `now + select_delay` に予約し直す (遅延より短いパルスは消える) [要VCS確認 V-99]。
  予約は `SchedState` の表 (`PendingId` → (対象, 世代, 値のワード列)) と未来のスロットの `ActiveItem::Pending` で、取り消しは世代の不一致で表す (M1 の待ち合わせの世代と同じ方式)。
  予約の鍵: 連続代入は `ResolvedPlace` (同じネットの別々の部分代入を区別する)、ゲートは `GateId`、ネットの遅延は `UnitId`、減衰は `UnitId`。表は `BTreeMap` (反復順を使わない)。
- **連続代入の遅延** `assign #5 w = a;`: 本体が `Inst::DriveDelayed { dst, src, delay }` (§5.4) を実行する。遅延の式は定数でなくてよい (本体の中で評価する)。
- **ネットの遅延** `wire #5 w;`: 単位の解決の結果を、ネットの遅延で予約してからメンバに書く (§4.2 の 4 で単位になる)。連続代入の遅延と足し合わさる [要VCS確認 V-100]。
- **ゲートの遅延**: `GateInfo.delay` (定数。非定数は `UN`、M2 の制限)。
- **min:typ:max の選択** (§11.11、§28.16.1 推定): `--delays=min|typ|max` (既定 typ) と VCS 互換の `+mindelays`/`+typdelays`/`+maxdelays` を driver が受け、
  `TyOptions` に渡して sema の型検査が `MinTypMax { chosen }` を選ぶ (M1 の V-38 の決定の拡張)。手続きの遅延 `#(1:2:3)` にも効く [要VCS確認 V-107]。
  ivtest の `-Tmin`/`-Tmax` はこのオプションに写す (M2-T4)。

### 4.12 時刻 0 の初期化 (M1 plan §5.5 の拡張)
1. 全信号の既定の初期値 (M1)。**ドライバの枠**: プロセス・ゲートのドライバは X、定数のドライバは定数。単位のメンバ: X (ドライバがあれば) か Z (無ければ)、trireg は X。
2. 変数宣言の初期化子 (M1)。
3. **全単位を初期化モードで解く** (変化事象なし。`tri0`/`supply*`/`pullup` の値がプロセスの開始前に入る)。スイッチ網も同様。
4. プロセスの起動 (M1) とゲート・網の時刻 0 の評価 (§4.4 の 4)。

---

## 5. 手続きの機能

### 5.1 `force`/`release`、`assign`/`deassign` (§10.6)
**意味** (記憶。[要VCS確認 V-90〜V-93]):
- `assign v = e;` (変数のみ。§10.6.1 推定): 解除 (`deassign`) まで `v` は常に `e` の値で、手続きの代入は効かない。`deassign` の後は値を保ち、次の手続きの代入で変わる。
- `force x = e;` (変数またはネット、ネットの定数のビット・部分選択、それらの連結。§10.6.2 推定): `release` まで `x` は `e` の値。`assign` より優先。
  ネットの `release`: すぐにドライバの解決の値に戻る。変数の `release`: 値を保つ (次の代入で変わる)。ただし `assign` が有効なら `assign` の値に戻る。
- 右辺が変われば追従する (連続代入と同じ)。`force`/`assign` の左辺に変数のビット選択・配列の要素は書けない (記憶。sema のエラー)。

**MIR** (M2-T3):
```rust
pub struct OverrideSite { pub kind: OverrideKind /* Force | Assign */, pub targets: Vec<SigPlace> /* 定数の選択だけ */,
                          pub body: ProcId /* ProcKind::Override の本体 */, pub sens: SensId, pub span: Span }
Inst::Force { site: OverrideSiteId, src: Operand }        // 右辺はこの場で評価済み。すぐに効く
Inst::Release { site: OverrideSiteId }
Inst::ProcAssign { site: OverrideSiteId, src: Operand }
Inst::Deassign { site: OverrideSiteId }
Inst::OverrideWrite { site: OverrideSiteId, src: Operand } // ProcKind::Override の本体の中だけ (検証器が確かめる)
ProcKind::Override { site: OverrideSiteId }               // entry: WaitEvent(sens) → 右辺を評価 → OverrideWrite → entry へ
```
**runtime** (`svsim-runtime::override`、M2-T12):
- 上書きの状態は `SchedState` の `BTreeMap<SignalId, OverrideState>` (ビットごとの持ち主 (上書きの位置とインスタンス、種類)、追従のスレッド)。
- `force`: 対象のビットの今の上書きを置き換え、値を書き (変化事象あり)、追従のスレッド (`ProcKind::Override`) を切り離して起動する (前のスレッドは強制終了、§5.2 の仕組み)。
  **すぐに効く**ので、同じプロセスの次の文で値が見える (右辺は `Inst::Force` の前に評価してある)。
- 上書き中のビットへの `store` (手続きの代入、NBA の反映、ドライバの解決の結果) は、そのビットを書かない (`StoreKind::Overridable` の信号だけ確かめる)。
- ネットの `release`: 単位を解き直す (§4.2 の 6 によりドライバの値が枠に残っている)。単位でないネット (force の対象は必ず単位なので無い) は考えなくてよい。
- 対象は静的に分かる (`force` 文の左辺。テストベンチからの階層名 `force tb.dut.x = 1;` も elab で解決済み) ので、`StoreKind::Overridable` は mirgen が付ける。
  コラプスしたポートの名前に `force` すると、共有した格納 (= 接続したネット全体) が上書きされる [要VCS確認 V-90]。

### 5.2 `disable` (§9.6.2 推定)
**意味** (記憶): `disable blk;` は名前付きブロック `blk` を実行中のすべての活性化を終わらせ、各々はブロックの次の文から続ける。`disable t;` はタスク `t` の
すべての実行中の呼び出しを終わらせ、呼び出し側は呼び出しの次から続ける (output/inout の書き戻しの有無は [要VCS確認 V-94])。
ブロックの中で起動した fork の子も終わる。

**下ろし方** (mirgen、M2-T16):
1. **自分を囲むブロックの disable** (よくある「break/continue」の使い方): 対象が同じ本体の中で `disable` を囲む名前付きブロックで、間に fork の子の境界が無い →
   `Terminator::Jump(ブロックの出口)`。runtime を通らない。
2. **それ以外** (他のプロセスから、タスク、階層名 `disable top.u.blk;`): `Terminator::Disable { target, next }`。
```rust
pub enum DisableTarget { Scope { inst: InstTarget, scope: MirScopeId }, Task { inst: InstTarget, func: FuncId } }
pub struct Region { pub scope: MirScopeId, pub blocks: Vec<BlockId> /* 昇順 */, pub exit: BlockId, pub children: Vec<ProcId> }
// Body.regions: IndexVec<RegionId, Region>。ScopeInfo.region: Option<(CodeRef, RegionId)>
```
**runtime** (M2-T15): `RtCtx::disable(th, inst, target)`:
- 全スレッドを `ThreadId` 順に見て、活性化の列の中で「(コード, インスタンス) が対象の領域を持ち、再開位置 (最上位なら `resume`、それ以外は `call_block`) が領域の中」の
  最も外側の活性化を探す。見つかれば、その上の活性化を降ろし (フレームを返す)、その活性化の `resume` を出口にし、待ち合わせ・遅延の予約を無効にし (世代)、
  領域の中で起動した fork の子を強制終了し、Active の末尾に入れる。タスクの場合は、タスクの活性化を降ろして呼び出し側の `next` に。
- **強制終了** (`kill_thread`): 待ち合わせの登録を無効に (世代を上げる)、未来のスロット・Inactive の中の要素を世代で無効に (M1 の遅延の予約に世代を足す)、
  子を再帰的でなく作業リストで終了、フレームを返す、親の `join_pending` を減らす。§5.1 の追従スレッドの終了と §5.3 にも使う。
- 自分自身が対象の中にいた場合、interp は `Disable` の後でスレッドの最上位の活性化から続ける (runtime が `resume` を出口に書き換えてある)。
- 決定性: 見る順は `ThreadId` 順、起こす順もその順。

### 5.3 代入内のイベント制御 (§9.4.5、Table 9-3、Figure 9-1)
- **ブロッキング + `repeat`** `a = repeat (n) @(posedge c) b;`: 「`t = b` → 回数 `k = n` → `k` 回のイベント制御のループ → `Store a = t`」(M1 の代入内イベント制御の下ろし方の拡張)。
  回数が 0 以下・X/Z の扱いは [要VCS確認 V-97] (暫定: 待たずにすぐ代入。記憶)。
- **ノンブロッキング** `a <= @(posedge c) b;`、`a <= repeat (n) @(...) b;`: 右辺の値と左辺の動的な添字をこの場で評価し、**切り離したスレッド**を起動する。
  子は値をフレームに持ち、イベントを (n 回) 待ってから `ScheduleNba` する。起動した側は待たずに次の文へ進む。
```rust
ProcKind::Detached { parent: CodeRef }                 // 親のフレームを参照しない (値は引数でコピー)
Inst::Spawn { proc: ProcId, args: ArgRange }           // args を子の autos の先頭にコピーして Active の末尾に入れる
// RtCtx::spawn_detached(&mut self, inst: InstId, proc: ProcId, init: &[ValueRef<'_>]) -> Result<ThreadId, RuntimeError>
```
- 子のスレッドは `Halt` で終わる。親が先に終わってもよい (M1 のフレームの参照数の上に作る。`join_none` (M7) の土台)。

### 5.4 遅延付きの駆動 (§4.11 の命令)
```rust
Inst::DriveDelayed { dst: SigPlace /* 規則 (5) の局所番号 */, src: Operand, delay: [Option<Operand>; 3] /* rise, fall, turnoff */ }
// RtCtx::drive_delayed(&mut self, dst: ResolvedPlace, src: ValueRef<'_>, delays: &[u64]) -> Result<(), RuntimeError>
```

---

## 6. 階層 (M2b)

### 6.1 generate (§27)
**方針**: **generate ブロックの実体 1 個を、インスタンス木の節点 1 個として扱う** (`InstKind::GenBlock`)。各節点は自分の特殊化を持ち、
generate ブロックの中の宣言・手続き・連続代入・インスタンス・ゲート・サブルーチンはその特殊化のものになる。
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

**mirgen** (M2-T17): generate ブロックの特殊化の局所番号は、自分の持ち物の宣言 (規則 (1)) と、外側の宣言の参照 (規則 (3) と同じ。elab が `SiteKey::Outer(DeclId)` の位置を足す)。
外側のサブルーチンの呼び出しは `InstTarget::Hier` で祖先の節点。`ScopeKind::GenBlock`、`InstInfo.kind` を VCD (`$scope` の種類、暫定 `begin` [要VCS確認 V-103]) と `%m` が使う。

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
  (3) 祖先のインスタンスの**インスタンス名またはモジュール名**を下から順に (§23.8、Figure 23-2。記憶)、(4) トップのモジュール名、で探す。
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

## 7. システムタスク (M2b、M2-T13)
- **ファイル I/O** (§21.3): `$fopen` (モードなし → MCD、モードあり → fd。記憶)、`$fclose`、`$fdisplay*`/`$fwrite*`/`$fstrobe`/`$fmonitor`、`$fflush`、`$fgetc`、`$feof`。
  MCD 1 は標準出力 (`OutputSink`)。値の割り当ては [要VCS確認 V-108]。`$fstrobe`/`$fmonitor` は M1 の Postponed の仕組み (合成関数) を使う。
  - ファイルの表は `Simulation` の中でアリーナの外 (ファイルハンドル)。**M4 でチェックポイント・再実行の対象に入れる** (再実行で書き直さない、PLAN §8.1 の DPI と同じ考え)。
  - ファイル名はカレントディレクトリ基準。コーパスの runner はケースごとの一時ディレクトリで実行する (M2-T4/T18)。
  - 表に無い I/O 関数 (`$fgets`、`$fscanf`、`$sscanf`、`$ungetc`、`$fseek` 等) を足すかは、M2-T4 の計測 (`UN0213` の名前別の件数) を見てマネージャが決める (**D-2**)。
- **`$writememh`/`$writememb`** (§21.5)。
- **数学関数** (§20.8、Table 20-4 推定): `$ln`/`$log10`/`$exp`/`$sqrt`/`$pow` (C の数学関数と同じ値)。定数関数の中でも使える (表の `constant: true`)。
- **`%v`** (M2a、M2-T16a): §3.7 の書式を `systask/format.rs` に。値はネットの強度の面 (`RtCtx::strength_of(sig, bit)`)、単位でないネットは「4 値 + strong」(Z は HiZ)、変数も同じ。

---

## 8. 2 つの実行モードと後続への配慮 (PLAN §9.1)
- **MIR は両モードで共有**: ネットの解決・ゲート・スイッチ網・上書きは `NetTable` の**宣言的な表**で、厳密モードの runtime がそれを解く。
  高速モード (M11) は同じ表を読んで、(a) `Res4` の `Wire` の単位で、全ドライバが「`en ? d : 'bz`」の形の連続代入か `bufif` なら mux に変換、
  (b) 強度・スイッチ網・trireg・`force` を含む単位はそのモジュールを厳密エンジンに回す、という判定ができる (PLAN §9.1 の表の「強度・inout」)。
- **遅延**: `DriveDelayed`・`GateInfo.delay`・`NetUnit.delay` は値として持つだけなので、高速モードは無視できる (DUT 内の遅延無視)。
- **厳密モードの正しさを優先**: M2 は厳密モードのみ。表に高速モード用の欄は足さない (M11 で必要なら足す)。
- **JIT (M5)**: §2.4。`StoreKind::Plain` の信号はインラインで書ける。ドライバの枠・上書き対象は runtime 呼び出し。ゲートは表のまま (翻訳は任意)。
- **並列 (M6)**: §2.4。`ActiveItem` の順序はキー (時刻、領域、通し番号) で定義されているので、パーティションの番号を含むキーに一般化できる。

---

## 9. テスト

### 9.1 設計集の追加 (`tests/designs/`、別個体、Icarus の期待出力は CI)
M1-T9b と同じく、sv-sim の実装を読まない別の実装エージェントが書く (M2-T7 が M2a、M2-T21 が M2b)。期待出力は CI の `icarus-designs`/`icarus-golden` で作り、
マネージャがログから取り込む (STATUS 2026-12-04 の手順)。**プッシュはユーザが手元で行う** (2026-12-14 (2)) ので、往復の回数を減らすため設計はまとめて渡す。

| 区分 | 必須の設計 (本数) |
|---|---|
| M2a (15 本以上) | (1) **open-drain バス**: I2C 風、`assign (strong0, highz1)` 3 つ以上 + `pullup`、衝突と解放 (2) **双方向バス**: `inout` を 2 段の階層で通し、`assign bus = oe ? d : 'bz` と `bufif1` の両方、読み戻し (3) `wand`/`wor`/`triand`/`trior` (4) `tri0`/`tri1` と未駆動 (5) `supply0`/`supply1` (6) `trireg` の電荷保持 (減衰なし) (7) 強度の表示 `%v` (pull と strong の衝突、bufif の制御 X) (8) **tran 網**: `tran`、`tranif1`、`rtran` の連鎖 (9) MOS スイッチ (`nmos`/`pmos`/`cmos`) (10) 全 n 入力ゲートと `buf`/`not` の複数出力 (11) ゲートの遅延 (rise/fall/turnoff) (12) 連続代入の遅延の慣性 (短いパルス) とネットの遅延 (13) `force`/`release` (ネット・変数・階層名) (14) `assign`/`deassign` (15) `` `unconnected_drive pull1`` (16) `inout` の部分選択の接続 (`.sda(bus[0])`) |
| M2b (15 本以上) | (1) generate のループ (カウンタの配列) (2) 条件・case の generate (パラメータで構成を切り替え) (3) 入れ子の generate と名前の無いブロック、`%m` (4) generate ブロックの中の項目への階層名 (`gen[1].r`) (5) インスタンスの配列とポートの分配 (6) ゲートの配列 (7) `defparam` (8) 上向きの階層参照とタスク呼び出し (9) パラメータの階層名参照 (10) `disable` (break の形、他のプロセスから、タスク) (11) `a <= @(posedge clk) b` と `repeat` (12) ファイル I/O (`$fopen`/`$fdisplay`/`$fclose`、書いたものを `$fgetc` で読み戻して表示) (13) `$writememh` → `$readmemh` (14) 数学関数 (15) generate + `inout` (パッドの配列) |

- 規則は M1 と同じ (競合なし、6 つの実行順で同じ出力、`known_diff` は ID と理由付き)。VCD を比べる設計を各区分で 3 本以上。
- **Icarus の既知の弱点** (記憶): trireg の減衰、強度の細部 (`%v` の書式) は Icarus と VCS で違う可能性がある。違えば `known_diff` (`ICARUS:<種類>` か `V-<n>`) にし、VCS 確認に回す。

### 9.2 ivtest の Compare 段階と目標
- **Compare の実装** (M2-T4): ivtest のドライバ (`vvp_reg.pl` 等、GPL) の**挙動を読んで** (コードは写さない。M1-T20 と同じ)、ゴールド (`gold=`)、
  順序を問わない比較 (`unordered=`)、出力ファイルの比較 (`diff=`)、ゴールドの無い `normal` のケースの判定 (出力の文字列の規則) を `svsim-corpus` に実装する。
  正規化は `svsim-difftest` の Icarus の行の規則を共有する (corpus から difftest に依存してよい。difftest は sv-sim の crate に依存しないので循環しない)。
  `-Tmin`/`-Tmax` は §4.11 のオプションに写す。
- **基準の計測** (M2-T4、M2 の最初): M1 の HEAD で Compare 込みの全段を測り、`docs/milestones/M2/ivtest-baseline.md` に記録する。
- **M2 の部分集合 `corpus/subsets/ivtest-m2.txt`** (M2-T4 が基準の計測から作り、以後固定): 基準の計測で、最初のエラーが §1.4 の M2 の `UN` コード
  (`UN0201`〜`UN0211`、M2 の `UN0213`、選択の `UN0215`、`UN0301`〜`UN0303`、`UN0401`) のケース。UDP (`UN0001`) と SV は入れない。M2a/M2b の機能で 2 つに分けて記録する。
- **目標** (**要ユーザ確認 U-2**。数値は M2-T4 の計測後に見直す前提の案):
  - M2a の受け入れ: `ivtest-m2` のうち M2a の機能のケースの **70% 以上**が最終判定 `AsExpected` (Compare 込み)。
  - M2b の受け入れ: `ivtest-m2` 全体の **80% 以上**が `AsExpected`。
  - 両方で: 全件 panic 0・時間切れ 0。基準の計測で `AsExpected` だったケースが `AsExpected` でなくなったら、すべて理由を test-report に書く (回帰の禁止)。
  - `AsExpected` でないものは段階・原因の種類で分類して test-report に記録する (M1-T29 の形)。

### 9.3 sv-tests
- 回帰の禁止: Preprocess の段階判定 918/924 以上、S-1 129/137 以上、全段で `Unexpected` 0、panic 0・時間切れ 0 (M1 の値)。
- Elaborate/Simulate の段階判定の増加を記録する (目標なし。chapter-6.6、10.6、23、27、28 の件数を別に出す)。

### 9.4 VCS 確認用テスト集 (V-79 以降)
- §11 の項目を `tests/vcs-check/` に足す (M2-T20、M1-T32 と同じ形: `vcs_check_v.v` の行、1 実行 1 項目の `vcs_check_ce.v`、必要なら新しいファイル)。
  `provisional.txt` に sv-sim の暫定を書き、CI の `icarus-vcs-check` で Icarus でも流す。ユーザが業務環境の VCS で実行できる状態にしてマネージャが渡す (**U-4**)。

---

## 10. 受け入れ基準

### 10.1 共通 (M2a と M2b の両方で確認)
- **A-1** rustc 1.97.0 で `cargo build/test --workspace --locked`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、
  `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`、`cargo deny check licenses bans sources` が通る。
- **A-2** GitHub Actions の CI (既存のジョブ全部) が緑。`corpus-parse` (定期) と `icarus-designs` の最新の実行が緑。
- **A-3** 全 crate に `#![forbid(unsafe_code)]`、`unsafe` なし、外部 crate の集合が M1 と同じ。
- **A-4** 診断コードが一意、全コードに doc コメント。§2.5 の範囲に収まっている。
- **DET-1** 決定性: 全設計 (M1 + M2) を 2 回実行して出力と終了時の `content_hash` が同じ。`fifo`/`reverse`/`shuffle` (M1 と同じ 6 順) で出力が同じ (`order_dependent` の例外は M1 と同じ規則)。
- **MIR-1** MIR の検証器が、設計集とコーパスで mirgen が作った全 MIR でエラー 0 (新しい表・命令の検査を含む)。
- **SV-1** sv-tests の回帰の禁止 (§9.3)。
- **PERF-1** M1 の B-11 (100 万サイクルのカウンタ) が、同じマシンの M1 の HEAD の計測の 1.2 倍以内 (縮退 (§4.2) が効いていることの確認)。

### 10.2 M2a
- **N-1** 強度 (§3): 参照モデルとの差分テストが全件一致 (§3.8 の全項目)。結合則・交換則の全 3 つ組の検査が通る (通らなければ §3.2 の 3 の切り替えが済んでいる)。
  `Res4` と強度の解決の等価性のプロパティテスト (§3.4)。
- **N-2** runtime の単体テスト (手で組んだ MIR とモックの Backend): ネット種別ごとの解決、ドライバの順に依らないこと、部分代入の枠、遅延の慣性 (パルスが消える・消えない)、
  ネットの遅延と連続代入の遅延、trireg の保持と減衰と取り消し、tran 網 (`rtran` の連鎖の減衰、`tranif` の制御 x、電荷の共有、反復の上限の検出)、
  ゲートの全種類の真理値 (強度付き)、0 遅延のゲートの発振が `RT0002`、時刻 0 の評価の順 (§4.4 の 4)。
- **N-3** 上書き (§5.1): `force`/`release` (ネット・変数・部分選択・階層名・連結)、`assign`/`deassign`、優先 (`force` > `assign` > 手続き)、右辺の追従、すぐに効くこと、
  `release` 後のネット (ドライバの値) と変数 (値を保つ / `assign` に戻る) の値。
- **N-4** elab/mirgen: `inout` のコラプスと静的な別名 (部分選択・連結・幅の違い)、ネット型の違う接続の扱い (§4.5)、`uwire`・変数の多重ドライバのエラー、
  `unconnected_drive`、§4.2 の条件ごとに単位を作る/作らないことのゴールド (単位を作らないネットが M1 と同じ形であること)。
- **DT-2** M2a の設計集 (§9.1、15 本以上、必須 16 項目) が期待出力と一致。VCD を比べる設計 3 本以上で VCD も一致。
- **IV-1** ivtest の Compare 段階が動き、基準の計測と `ivtest-m2` が記録されている。M2a の目標 (§9.2) を満たす。
- **DET-2** スナップショット: 予約中の遅延の事象・有効な `force`・trireg の保持を含む設計 3 本で、途中の時刻 T でスナップショット → 最後まで実行の出力と、復元して T から再実行した出力が一致。
- **PERF-2** 32 ビットのバスに 8 個のトライステートのドライバ (`Res4`) で 100 万回のドライバの変化が release で 5 秒以内、
  `pullup` + open-drain 4 個 (`Strength`) で 100 万回が 10 秒以内 (病的な遅さの検出用。実測値を記録)。
- **VC-2** V-79 以降の M2a の項目がテスト集にあり、Icarus で流れ (差は記録だけ)、sv-sim の実行で全行 `MATCH`。

### 10.3 M2b
- **H-1** generate: ループ・条件・case・入れ子・名前の無いブロックの名前・直接の入れ子、genvar の重複のエラー、generate ブロックの中の項目への階層名、
  特殊化の共有 (同じ genvar の値・パラメータの節点が同じ特殊化) のゴールド。
- **H-2** インスタンスの配列 (モジュール・ゲート) の分配、`defparam` (generate の中を含む、収束しない場合のエラー、優先)、上向き・別トップの参照と特殊化の分割、パラメータの階層名参照。
- **H-3** `disable` (自分のブロック、他のプロセス、タスクの全活性化、fork の子の終了、待ち合わせ・遅延の取り消し、`ThreadId` 順) と、代入内のイベント制御 (ノンブロッキング、`repeat`、回数 0/X)。
- **H-4** ファイル I/O・`$writemem`・数学関数の単体テスト。
- **DT-3** M2b の設計集 (§9.1、15 本以上) が一致。VCD を比べる設計 3 本以上。
- **IV-2** ivtest の M2b の目標 (§9.2) を満たす。
- **UN-1** §1.4 の「M2 の後」の欄のとおり (M2 の `UN` を出す箇所が無い。各コードに「出さないこと」のテスト)。
- **VC-3** V-79 以降の M2b の項目がテスト集にあり、全行 `MATCH`。

---

## 11. VCS 確認リスト (追加分 V-79〜)
M1 plan §12 の V-1〜V-78 はそのまま有効。番号はマネージャが確定する (実装中に増えたものは M1 と同じく決定事項ログから拾う)。

| ID | 確認する挙動 | 暫定の挙動 (sv-sim) | 本計画の箇所 |
|---|---|---|---|
| V-79 | 曖昧な強度 L/H のネットを式で読んだ値・`%b` の表示 | x | §3.1 |
| V-80 | `%v` の書式 (スカラ、ベクタの区切り、曖昧な範囲 (両端の強度が違う)、HiZ、変数) | §3.7 | §3.7 |
| V-81 | 曖昧な強度どうし・曖昧と曖昧でないものの組み合わせ (bufif の制御 x 2 つ + pull、StL + We1) | §3.2 の集合の定義 | §3.2 |
| V-82 | `wand`/`wor` の強度の違うドライバ (weak0 と strong1)、同じ強度の逆の値 | 強い方 / 同じ強度は AND・OR | §3.2 |
| V-83 | `tri0`/`tri1` に weak のドライバ | pull が勝つ | §3.3 |
| V-84 | trireg の保持の値・`%v` (medium)、減衰で X になる時刻と強度、保持に入ったのが X の場合 | §4.7 | §4.7 |
| V-85 | tran でつないだ容量の違う 2 つの trireg の電荷の共有 | 大きい容量が勝つ | §4.9 |
| V-86 | `rtran` の連鎖での強度の減衰 (Table 28-8 の各段) | §3.5 | §3.5 |
| V-87 | `tranif` の制御が x/z のときの両側の値 | 範囲 (HiZ まで) | §4.9 |
| V-88 | `inout` のネット型の違う接続 (`wire`+`wand`、`tri0`+`wire` 等) の結合後の種別、幅の違う `inout` の接続 | §4.5 (同じ種別か wire 側を従える、余りは未接続) | §4.5 |
| V-89 | コラプスしない入力ポート (幅の違い) を通った pull の値の強度 | strong | §4.5 |
| V-90 | コラプスしたポートの子の名前への `force` が親から見えるか | 見える (共有) | §5.1 |
| V-91 | 変数の `force` → `release` 後の値、`assign` 中の `force` → `release` | 値を保つ / `assign` の値に戻る | §5.1 |
| V-92 | ネットの部分 `force` (`force w[3:0]`) と `release` | §5.1 | §5.1 |
| V-93 | `force a = b;` の後の `b` の変化への追従、同じ時刻の次の文で値が見えるか | 追従する / 見える | §5.1 |
| V-94 | `disable` したタスクの output/inout の書き戻し | 書き戻さない | §5.2 |
| V-95 | 2 つのプロセスが呼んでいる同じタスクの `disable` | 両方止まる | §5.2 |
| V-96 | 他のプロセスが実行中の名前付きブロックの `disable` | 止まる | §5.2 |
| V-97 | 代入内の `repeat` の回数が 0・負・X | 待たずに代入 | §5.3 |
| V-98 | `a <= @(posedge c) b;` の右辺の評価時期と代入の領域 | 文の実行時に評価、イベントの時刻の NBA | §5.3 |
| V-99 | 連続代入の遅延の慣性 (遅延より短いパルス)、ベクタの遅延の選び方 (rise/fall/turnoff) | 消える / §4.11 | §4.11 |
| V-100 | ネットの遅延と連続代入の遅延の和 | 足す | §4.11 |
| V-101 | ゲートの x への遷移の遅延 (Table 28-9)、z の入力 | min / x とみなす | §4.11、§3.6 |
| V-102 | 時刻 0 で入力が変わらないゲートの出力 (評価されるか) | 時刻 0 に 1 回評価 | §4.4 |
| V-103 | 名前の無い generate ブロックの名前 (`genblk<n>`、衝突時)、`%m`、VCD の `$scope` の種類と名前 (`gen[0]`) | §6.1 (`begin`) | §6.1 |
| V-104 | インスタンスの配列の `%m`・VCD の名前 (`u[3]`)、ポートの分配の順 | §6.2 | §6.2 |
| V-105 | `defparam` と `#(...)` の優先、同じパラメータへの 2 つの `defparam` | `defparam` が勝つ / 後のもの | §6.3 |
| V-106 | 上向きの単純名のタスク呼び出し、モジュール名とインスタンス名の両方での上向き参照 | §6.4 | §6.4 |
| V-107 | `+mindelays`/`+maxdelays` がゲート・ネット・手続きの `#(1:2:3)` に効くか | 全部に効く | §4.11 |
| V-108 | `$fopen` の MCD・fd の値、`$fdisplay(1, …)` | §7 | §7 |
| V-109 | `` `unconnected_drive pull1`` の未接続の入力の値と `%v`、出力・`inout` | Pu1 / 対象外 | §4.6 |
| V-110 | 2 つの `bufif` の衝突、`pullup` とバスの衝突の値と `%v` | §3.2 | §3.2 |
| V-111 | `supply0` のネットに連続代入した値 | supply が勝つ | §3.3 |
| V-112 | `uwire` に 2 つのドライバ (エラーになる段階) | elab のエラー | §4.8 |

---

## 12. M1 の決定・コードの改訂の一覧 (実装タスクへの申し送り)
| M1 の決定・コード | M2 での変更 | タスク |
|---|---|---|
| M1 plan §5.6「ネットのドライバが 2 つ以上なら `UN`」、`drivers.rs` の `check_multi_drivers` | ネットは解決、変数・`uwire` はエラー (§4.8)。素集合とビットの重なりの判定は §4.2 の 1 に使い回す | T8 |
| M1 plan §5.6「`inout` は `UN`」、`ports.rs` の `PortAction::Skip` | §4.5 | T8、T14b |
| `init.rs` の `fill_of`「ドライバのあるネットは X」 | 単位のメンバは §4.12 の 3 の解決の結果 | T14a |
| `Inst::Store.driver` は `None` | そのまま。由来は `DriverSlot.driver` | T14a |
| M1 plan §5.1 の局所番号の規則 (1)〜(4) | 規則 (5) を足す (§4.3)。generate ブロックの特殊化の番号付け (§6.1) | T14a、T17 |
| M1 plan §6.3 `active: VecDeque<ThreadId>`、§6.5 規則 1・2 | `ActiveItem` と規則の拡張 (§4.4) | T10 |
| M1 plan §6.3 の遅延の予約 (未来のスロットの `ThreadId`) | 世代を付けて取り消せるようにする (§5.2) | T10 (枠)、T15 (使う) |
| M1 plan §4.5「上向き・他のトップは `UN`」、`hier.rs` | §6.4 | T9 |
| 特殊化の鍵 (モジュール × パラメータ) | §6.1、§6.4 の鍵 | T9 |
| V-38「min:typ:max は typ」 | オプションで選択 (§4.11) | T5、T18 |
| `systask.rs` の `support: M2` | `EXEC` (§7) | T13 |
| `parser/expr.rs` の階層名の選択の `UN0215` | §6.5 | T6 |
| VCD の `$scope` (モジュール・ブロック・関数・タスク) | 隠れた信号 (ドライバの枠・`Hidden`) は出さない (M2a)。generate ブロック・配列の要素のスコープ (§6.1、§6.2、M2b) | T14b (隠れた信号)、T17 (スコープ) |

---

## 13. タスク分解

### 13.1 一覧
規模: S = 〜500 行、M = 500〜1200 行、L = 1200〜2000 行 (テストを除く目安)。「別個体」は sv-sim の該当コードを読まない独立のエージェント。
全タスクの完了条件 (共通): `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`、
`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` が通る (M1 の教訓: cargo doc を完了条件に含める。STATUS 2026-12-10)。報告に実際のコマンド出力を書く。

**M2a**
| ID | 内容 | 変更範囲 | 依存 | 規模 |
|---|---|---|---|---|
| **M2-T1** | 強度付きの値 (§3.1〜§3.7): `Strength`/`DriveStrength`/`SVal`、`comb` の表、`from_logic`/`to_logic`、減衰、ゲートの真理値、`resolve_strength` (層 2)、`ops::resolve` (`Res4`、層 1/2)、`format_strength`。単体テスト (結合則・交換則の全 3 つ組、`Res4` との等価性) | `crates/svsim-logic/src/{strength.rs, ops/resolve.rs, ops/mod.rs, lib.rs}`、`tests/strength_*.rs` | なし | L |
| **M2-T4** | ivtest の Compare 段階 (§9.2)、`-Tmin`/`-Tmax` の写し (オプションは T18 で配線。ここでは meta に残す)、ケースごとの作業ディレクトリ、基準の計測と `ivtest-baseline.md`、`corpus/subsets/ivtest-m2.txt` (M2a/M2b の区分付き)、`UN0213` の名前別の件数 (D-2 の材料) | `crates/svsim-corpus/**`、`corpus/subsets/**`、`docs/milestones/M2/ivtest-baseline.md` | なし | M |
| **M2-T5** | sema (M2a): HIR (ネット種別・強度・電荷強度・遅延・ゲート `GateDef`・スイッチ・`pullup`/`pulldown`・`inout` ポート・`force` 系の文・`vectored`/`scalared`) と lowering、型検査 (強度の組の検査 (Table 28-2)、遅延の式、`force`/`assign` の左辺の規則 (§10.6)、ゲートの端子、`inout` の実引数の種類、`%v`)、`TyOptions` の遅延の選択 (§4.11)。`UN0201`〜`UN0203`・`UN0207`・`UN0208`・`UN0211`・`UN0218` (`%v`) を外す | `crates/svsim-sema/src/**`、`tests/*` | なし | L |
| **M2-T2** (別個体) | 強度の参照モデル (§3.8) と差分テスト。**svsim-logic の `strength.rs` の本体は読まない** (公開 API のシグネチャと本計画 §3 だけ) | `crates/svsim-logic-ref/src/strength.rs`、`lib.rs`、`crates/svsim-logic/tests/diff_strength.rs` | T1 | M |
| **M2-T3** | MIR の定義 (§4.1、§4.10、§4.11、§5.1〜§5.4、§6.1 の MIR 側): `NetTable` と全部の表、`SignalKind`/`StoreKind`、新しい `Inst`/`Terminator`/`ProcKind`、`Body.regions`、`InstKind`、`ScopeKind::GenBlock`、`DelaySpec`。検証器 (表の範囲・整合、`OverrideWrite` は Override の本体だけ、`Spawn` の子は `Detached`、`Disable` の対象、単位のメンバのビット範囲が信号の幅に収まる、信号の全ビットが `sig_segs` で覆われる 等) とテキスト表示。M1 の MIR を使うテストが通ること | `crates/svsim-mir/src/**`、`tests/*` | T1 (型 `Strength`/`DriveStrength`/`SVal` を使う) | L |
| **M2-T7** (別個体) | M2a の設計集 (§9.1、15 本以上)。マネージャの `icarus-designs` の往復で直す。**sv-sim のコードは読まない** | `tests/designs/**` (新しい設計のディレクトリだけ) | なし (T1 以降いつでも) | L |
| **M2-T8** | elab (M2a): ドライバ表 v2 (強度・遅延・ゲートの出力・pull・`unconnected_drive`・`inout` の組 (コラプス候補と静的な別名の候補)・`force` の対象)、`uwire`・変数の多重ドライバのエラー (§4.8)、ネット型の違う接続の検査 (§4.5)、`UN0302` を外す | `crates/svsim-elab/src/{drivers.rs, nets.rs (新)}`、`lib.rs` (型の追加と `mod nets;` のみ)、`tests/*` | T5 | M |
| **M2-T10** | runtime のネットの核 (§4.1〜§4.4、§4.6、§4.7 の単独の trireg、§4.11、§4.12): `net::{mod, resolve, delay}`、`store` のドライバの枠の処理、`ActiveItem` とその取り出し (fifo/reverse/shuffle)、遅延の予約と慣性と取り消し (世代)、ネットの遅延、trireg の保持と減衰、初期化の解決、`strength_of`。ゲート・網・上書きの入口はスタブ (T11/T12 が中身)。モックの Backend と手で組んだ MIR のテスト (N-2 の該当部分) | `crates/svsim-runtime/src/{net/mod.rs, net/resolve.rs, net/delay.rs, sched.rs, ctx.rs, sim.rs, snapshot.rs}`、`net/gate.rs`・`net/switch.rs`・`override.rs` (スタブのシグネチャのみ)、`tests/net_*.rs` | T1, T3 | L |
| **M2-T20** | VCS 確認用テスト集に V-79〜 の M2a の項目 (§11)。`provisional.txt`、README、`run_vcs.sh`、CI の `icarus-vcs-check` の実行の追加 | `tests/vcs-check/**`、`.github/workflows/ci.yml` (ステップの追加のみ) | なし | M |
| **M2-T11** | runtime: ゲートの評価 (§4.10)、スイッチ網の解法 (§4.9、電荷の共有を含む)、ゲート・網の再実行の上限 | `crates/svsim-runtime/src/net/{gate.rs, switch.rs}`、`tests/net_gate*.rs`、`tests/net_switch*.rs` | T10 | L |
| **M2-T12** | runtime + interp: 上書き (§5.1: `override.rs`、`store` のマスク、`release` の解き直し)、スレッドの強制終了 `kill_thread` (§5.2 の土台)、interp の新しい命令 (`DriveDelayed`、`Force`/`Release`/`ProcAssign`/`Deassign`/`OverrideWrite`) | `crates/svsim-runtime/src/{override.rs, thread.rs, sched.rs (kill の部分)}`、`crates/svsim-interp/src/{exec.rs, place.rs}`、`tests/*` | T10 | M |
| **M2-T14a** | mirgen (M2a 1): 解決単位の判定と構築 (§4.2)、ドライバの枠の信号、局所番号の規則 (5) (§4.3)、`StoreKind`、pull・`unconnected_drive`・暗黙のドライバ、遅延の表、初期化 (§4.12)、`UN0401` を外す。本体側: 連続代入・ポート接続の `Store` を規則 (5) に、遅延付きの連続代入を `DriveDelayed` に | `crates/svsim-mirgen/src/{nets.rs (新), design.rs, init.rs, slots.rs, layout.rs, body.rs (連続代入の部分)}`、`tests/*` | T3, T8 | L |
| **M2-T14b** | mirgen (M2a 2): `inout` のコラプスと静的な別名 (§4.5)、ゲートの表 (端子の隠れたネットを含む、§4.10)、スイッチ網の構築 (§4.9)、上書きの位置と本体 (`ProcKind::Override`、`StoreKind::Overridable`、§5.1)、VCD で隠れた信号を出さない | `crates/svsim-mirgen/src/{ports.rs, gates.rs (新), switches.rs (新), overrides.rs (新), stmt.rs (force 系の文)}`、`crates/svsim-runtime/src/vcd.rs` (隠れた信号の除外のみ)、`tests/*` | T14a, T11, T12 | L |
| **M2-T16a** | `%v` の書式化 (§3.7、§7)、cli/driver の遅延の選択のオプション (`--delays`、`+mindelays` 等) と ivtest の `-Tmin`/`-Tmax` の配線、M2a の E2E テスト (`svsim run` で設計の形を流す) | `crates/svsim-runtime/src/systask/format.rs`、`crates/svsim-driver/**`、`crates/svsim-cli/**` | T14b | M |
| **M2-T19a** | M2a の差分テストの接続と受け入れの準備: 設計集の 6 順序、VCD、DET-2 (スナップショット)、PERF-1/PERF-2、ivtest の再計測と分類 (M1-T29 の形)、sv-tests の回帰の確認。不一致は原因の段階を特定してマネージャに報告 (直すのは各担当) | `crates/svsim-cli/tests/**`、`docs/milestones/M2/ivtest-triage-m2a.md` | T16a, T7, T4 | M |

**M2b**
| ID | 内容 | 変更範囲 | 依存 | 規模 |
|---|---|---|---|---|
| **M2-T6** | syntax + sema (M2b): 階層名の選択のパース (§6.5)、HIR (generate の構成・ブロック・`Owner`、genvar、インスタンスの配列、`defparam`、`disable`、代入内のイベント制御 (NBA・`repeat`))、名前解決 (generate のスコープ、`genblk<n>` の名前)、型検査 (genvar の定数、`disable` の対象)。`UN0204`〜`UN0206`・`UN0209`・`UN0210`・`UN0215` (選択) を外す | `crates/svsim-syntax/src/{parser/expr.rs, ast/expr.rs}`、`crates/svsim-sema/src/**`、`tests/*` | T5 (同じ crate を直列に) | L |
| **M2-T13** | システムタスク (§7): ファイル I/O、`$writemem`、数学関数、表の `support` の変更 | `crates/svsim-runtime/src/systask/{file.rs (新), mod.rs, readmem.rs, real.rs}`、`crates/svsim-mir/src/systask.rs`、`tests/systask_*.rs` | T16a (format.rs の後) | M |
| **M2-T15** | runtime + interp: `disable` (§5.2: 領域の探索、巻き戻し、fork の子の終了)、切り離したスレッド (`Spawn`、§5.3)、interp の `Terminator::Disable`/`Inst::Spawn` | `crates/svsim-runtime/src/{disable.rs (新), ctx.rs (メソッド追加), sched.rs}`、`crates/svsim-interp/src/{exec.rs, call.rs, fork.rs}`、`tests/*` | T12 | M |
| **M2-T21** (別個体) | M2b の設計集 (§9.1、15 本以上) | `tests/designs/**` (新しい設計のディレクトリだけ) | なし | L |
| **M2-T9** | elab (M2b): generate の展開と generate ブロックの特殊化 (§6.1)、インスタンスの配列 (モジュール・ゲート、§6.2)、`defparam` の反復 (§6.3)、上向き・別トップ・パラメータの階層参照と特殊化の分割 (§6.4)、選択付きの階層名 (§6.5)。`UN0301`・`UN0303` を外す | `crates/svsim-elab/src/{elab.rs, hier.rs, walk.rs, gen.rs (新), defparam.rs (新), lib.rs}`、`tests/*` | T6, T8 | L |
| **M2-T16** | mirgen 本体側 (M2b): `disable` の下ろし方と領域 (§5.2)、代入内のイベント制御 (§5.3、`Detached` の子)、上向きの呼び出し | `crates/svsim-mirgen/src/{stmt.rs, event.rs, body.rs, subr.rs}`、`tests/*` | T6, T15, T14b | M |
| **M2-T17** | mirgen インスタンス側 (M2b): generate ブロック・配列の要素の特殊化の番号付け (外側の参照の規則 (3))、`InstKind`、ゲートの配列、VCD の `$scope` の種類 | `crates/svsim-mirgen/src/{design.rs, slots.rs, gates.rs}`、`crates/svsim-runtime/src/vcd.rs`、`tests/*` | T9, T16 | M |
| **M2-T22** | VCS 確認用テスト集に V-79〜 の M2b の項目 | `tests/vcs-check/**` | T20 | S |
| **M2-T18** | driver/cli の仕上げ (ファイル I/O の作業ディレクトリ、M2b の E2E)、コーパスの runner の M2 の変更の確認 | `crates/svsim-driver/**`、`crates/svsim-cli/**`、`crates/svsim-corpus/src/runners.rs` | T17, T13 | S |
| **M2-T19b** | M2b の差分テストの接続と受け入れの準備 (T19a と同じ内容 + UN-1 の確認) | `crates/svsim-cli/tests/**`、`docs/milestones/M2/ivtest-triage-m2b.md` | T18, T21 | M |

合計の目安: M2a 約 1.2 万行、M2b 約 0.8 万行 (テストを除く)。

### 13.2 波 (並列実行の順序)
M1 の運用で分かったことに合わせる: **同時に動かす実装エージェントは最大 3 体** (トークンとレート制限のため)。波ごとにマネージャがレビュー・コミットしてから次の波を起動する。
```
 波 1:  T1    T4    T5
 波 2:  T2*   T3    T7*                         (* 別個体。T7 はマネージャの icarus-designs の往復を波 6 まで続ける)
 波 3:  T8    T10   T20
 波 4:  T11   T12   T14a
 波 5:  T14b
 波 6:  T16a
 波 7:  T19a                                    → M2a の受け入れ (test-runner)
 波 8:  T6    T13   T21*                        (M2b。T13 は T16a の後なので M2a の波 6 以降ならいつでも)
 波 9:  T9    T15   T22
 波 10: T16
 波 11: T17
 波 12: T18
 波 13: T19b                                    → M2b の受け入れ
```
- **クリティカルパス** (M2a): T5 → T8 → T14a → T14b → T16a → T19a (T1 → T3 → T10 → T11/T12 → T14b と合流)。経路上の L は 4 個。
  M2b: T6 → T9 → T17 → T18 → T19b (T15 → T16 → T17 と合流)。
- **変更範囲の重なり**:
  - `svsim-sema`: T5 (波 1) と T6 (波 8) で直列。
  - `svsim-elab`: T8 (波 3、`drivers.rs`・新しい `nets.rs`) と T9 (波 9、`elab.rs`・`hier.rs`・新しいファイル) で直列。`lib.rs` は T8 が型と `mod` の行を足し、T9 が続けて足す。
  - `svsim-runtime`: T10 (波 3) が `sched.rs`・`ctx.rs`・`sim.rs` と `net/` のスタブを作る。波 4 の T11 は `net/gate.rs`・`net/switch.rs` だけ、T12 は `override.rs`・`thread.rs` と
    `sched.rs` の強制終了の部分。**T11 と T12 が同じファイルを触らないよう、T10 がゲート・網・上書きの入口のシグネチャを `net/mod.rs`・`ctx.rs` に確定させる**
    (M1-T13 が `systask/mod.rs` のスタブを確定させたのと同じ。N-9 の教訓)。`vcd.rs` は T14b (波 5) と T17 (波 11) で直列。`systask/format.rs` は T16a (波 6) → T13 (波 8)。
  - `svsim-mirgen`: T14a (波 4) → T14b (波 5) → T16 (波 10) → T17 (波 11) で直列 (`design.rs` が中心のため)。
  - `svsim-interp`: T12 (波 4) → T15 (波 9)。
  - `svsim-mir`: T3 (波 2) が M2a・M2b の定義を全部入れる。T13 (波 8) が `systask.rs` の表だけを変える。
  - `tests/designs/`: T7 と T21 は新しいディレクトリだけ (名前の接頭辞を `m2a_`・`m2b_` に分ける)。
  - `ci.yml`: T20 (波 3) だけ。
- M2a の受け入れ (波 7) のとき、M2b の T6/T13 を同時に始めてよい (変更範囲が重ならない)。

### 13.3 各タスクの補足 (運用と申し送り)
**運用 (M1 の教訓。STATUS の決定事項ログ)**
- **worktree**: Agent の `isolation: worktree` は origin の HEAD から作られ、未プッシュのコミットが入らない。プッシュはユーザが手元で行うので、
  マネージャがローカルの HEAD から `.claude/worktrees/w<波>-<タスク>` を手で作って渡す (2026-12-07)。`target/` は worktree ごと。
- **タスクごとのコードレビュー**: 各タスクの完了後に code-reviewer を通し、修正 (`<ID>-fix`) を同じ実装エージェントに戻してからコミットする。
- **API の固定**: §4.1 の `NetTable`、§5 の命令、§4.4 の `ActiveItem` と `RtCtx` のメソッドは T3/T10 が確定させる。実装中に変える必要が出たら、**実装の前に**マネージャに報告する (M1-T13 の規則)。
- **完了条件に `cargo doc`** (§13.1 の冒頭)。
- **作業時間**: エージェント作業は JST 03:00〜20:00、16:00 以降は新しいエージェントを起動しない (2026-12-09 ユーザ決定)。レート制限で止まったものは定時ジョブで再開 (2026-12-11)。
  L のタスクは 1 回で終わらないことがあるので、途中の状態 (どこまで書いたか) を報告に残させる。
- **規格の本文が無い**: 記憶に頼った規則は「(記憶)」と `[要VCS確認 V-n]` を付け、推測で決めた細部は報告に列挙させる。マネージャが V 項目に集める。
- **ライセンス**: Icarus (GPL)・Verilator (LGPL) のソース (特に強度の解決・tran の実装・ivtest のドライバ) を写さない。照合は挙動 (出力) だけ (M1 と同じ)。

**タスクごとの申し送り**
- **T1**: `comb` の表は §3.2 の定義から作る (他の実装の表を写さない)。`SVal` の不正な値 (lo > hi、> 14) を作れない API にする。`Res4` の層 1 は `L64` のビット演算で分岐なしに。
  結合則が成り立たない 3 つ組が見つかったら、例を報告に書いてマネージャの判断を待つ (§3.2 の 3)。
- **T2**: 参照モデルは本計画の §3 の文章だけから書く。曖昧な点は推測せずマネージャに質問する。
- **T3**: `MirDesign` に `nets: NetTable` を足し、M1 の設計では空 (全ネットが単位なし) になること。`SignalInfo` の新しい欄の既定値 (`StoreKind::Plain`、`net: None`) で M1 の MIR を作るテストが変わらないこと。
  `CsrTable` は M1 の `StaticSensTable` と同じ形 (共通化してよい)。
- **T4**: ivtest のドライバの挙動の調べ方・書き方は M1-T20 (`ivtest.rs` の doc) と同じ。ゴールドの無い `normal` の判定規則は、挙動を読んで確かめたものだけを書き、
  分からない点はマネージャに報告する。基準の計測の HEAD を記録する。
- **T5**: 強度の指定の検査 (Table 28-2 のゲートの種類ごとの可否、`(highz0, highz1)` の誤り、電荷強度は trireg だけ) と `force`/`assign` の左辺の規則 (§10.6) は、
  規格で確かめられない細部を報告に列挙する。ゲートの端子の式は HIR に式のまま残す (隠れたネットにするのは mirgen)。
- **T7/T21**: §9.1 の必須項目を全部含める。手元に Icarus は無いので、構文は Verilog-2005 の範囲で慎重に書く。`%v` を使う設計は 1〜2 本に絞り、他は値 (`%b`) で確かめる
  (Icarus と VCS の書式の差で設計集全体が `known_diff` にならないように)。
- **T8**: M1 の `check_multi_drivers` の素集合・重なりの判定を残し、結果を「単位の候補」(§4.2 の 1) として mirgen に渡す形にする。ネット型の違う接続で M2 が扱わない組み合わせは `UN` (§2.5 の範囲)。
- **T10**: `ActiveItem` への変更で M1 の B-4 のスケジューラのテストが全部通ること (スレッドだけの設計で M1 と同じ順)。`store` の費用: 単位でない信号 (`StoreKind::Plain`) の経路に分岐を 1 つしか足さない
  (PERF-1)。遅延の予約の世代は M1 の待ち合わせの世代と別の表にしてよい。
- **T11**: スイッチ網の反復の上限 (§4.9) を超えたら `RT` エラーにし、テストで「正しい網では起きない」ことを確かめる (全種類のスイッチ × 制御の値 × 小さな網の総当たり)。
- **T12**: `force` の追従スレッドは §5.3 の切り離したスレッドと同じ起動の仕方 (T15 が使い回せるように `spawn_detached` を T12 で作ってよい)。
- **T14a**: §4.2 の条件ごとのゴールド (MIR のテキスト表示) を作る。単位を作らない設計 (M1 の設計集全部) の MIR が M1 と同じであることを確かめる (規則 (5) の局所番号は増えるが、`inst_slots` は同じ信号を指す)。
- **T14b**: 静的な別名のビットの素集合は、`inout` の接続に関わる信号のビットだけで作る (全信号のビットで作らない。大規模設計のメモリ)。
- **T16/T17**: generate の特殊化の番号付けは決定的 (前順、ソースの順)。VCD の `$scope` の種類は V-103 の暫定 (`begin`)。
- **T19a/T19b**: M1-T19 と同じく、他の crate は直さず、不一致の原因の段階を報告する。ivtest の分類は M1-T29 の記号 (A/B/X/…) を使う。

---

## 14. リスクと未決事項

### 14.1 要ユーザ確認
| ID | 事項 | 選択肢と案 |
|---|---|---|
| **U-1** | M2 を M2a/M2b に分けるか、その順序 | 案: 分ける。順序は M2a (ネット・inout) → M2b (階層)。M3 を急ぐなら M2b を先にする選択肢もある (§1.2)。分けない場合は受け入れを 1 回にする |
| **U-2** | ivtest の目標の数値 | 案: M2a 部分の 70%、M2 部分全体の 80% (Compare 込み)、回帰の禁止 (§9.2)。M2-T4 の基準の計測の後に、マネージャが実測を添えて最終確認する |
| **U-3** | UDP | 案: M2 でも評価しない (PLAN §0 の非目標)。今は UDP の定義そのものがパーサの `UN0001` なので、UDP を含むファイルは読めない。(a) 今のまま、(b) UDP の定義を構文だけ読んで、インスタンス化したときだけ `UN` (UDP を使わない RTL がライブラリと一緒に読めるようになる)、(c) UDP の評価を実装する (ivtest の 33 件、セルライブラリ)。案は (b) を M2b に足す (S 規模) |
| **U-4** | V-79 以降の VCS 確認 | M2-T20/T22 の後にテスト集をユーザに渡し、業務環境の VCS で実行してもらう (M1 の U-7 と同じ手順)。強度・`%v`・trireg は Icarus と VCS で分かれやすいので、M2a の受け入れ前に結果があると望ましい |

### 14.2 マネージャ判断 (D)
| ID | 事項 | 案 |
|---|---|---|
| D-1 | ファイル I/O・数学関数・`$writemem` を M2b に入れるか (依頼文の一覧には無いが M1 plan §1.4 で M2 としたもの) | 入れる (§7)。外すなら M3 へ |
| D-2 | 表に無いファイル I/O 関数 (`$fgets`、`$fscanf`、`$sscanf` 等) | M2-T4 の件数を見て決める |
| D-3 | `inout` のネット型の違う接続の規則 (§4.5) | 規格の本文 (§23.3.3.7 推定) を確かめられるまで、同じ種別と wire 側を従える場合だけ実装し、他は `UN`。V-88 の結果で広げる |
| D-4 | 強度の組み合わせの定義 (§3.2 の集合の定義) | 本計画の定義を sv-sim の仕様とし、計画レビューで規格の記憶と照らしてもらう。Icarus の期待出力と食い違えば個別に調べる |

### 14.3 リスク
| リスク | 影響 | 対策 |
|---|---|---|
| 規格の本文を参照できない (特に §28.12 の強度の組み合わせ、§23.3.3.7、trireg) | 細部の誤り | 定義を計画に明文化 (§3.2) し、参照モデル・Icarus・VCS 確認 (V-79〜V-112) の 3 方向で確かめる。記憶の規則は「(記憶)」と書く |
| Icarus の強度・trireg・`%v` の挙動が規格・VCS と違う | 期待出力が誤る | `known_diff` (`ICARUS:<種類>`) と VCS 確認。設計集で `%v` を使う本数を絞る (§13.3 T7) |
| 規模 (約 2 万行、22 タスク) | 期間 | M2a/M2b に分ける (U-1)。最大 3 体の並列で 13 波 |
| `ActiveItem` への変更で M1 の実行順が変わる | M1 の設計集・決定性の回帰 | T10 で M1 の B-4 のテストと設計集の 6 順序を必ず通す。スレッドだけの設計では M1 と同じ順になることを単体テストに |
| ドライバの枠・単位の判定の誤りで、M1 の設計が遅くなる・形が変わる | PERF-1、回帰 | §4.2 の縮退。T14a で「単位を作らない設計の MIR が M1 と同じ」をゴールドで確かめる |
| `force` の対象を静的に決める前提 | VPI/UCLI の force (M9/M10) で作り直し | `StoreKind::Overridable` を「実行時の旗」に変えられるよう、`store` の中の判定を 1 か所に閉じ込める (§2.4 の M9) |
| スイッチ網の反復が遅い・収束しない | 大きな網で時間がかかる | 単調性による収束 + 上限での検出 (§4.9)。性能は M5 以降。網は RTL ではまれ |
| generate の特殊化の鍵に外側の genvar の値を入れることで特殊化が増える | 大規模設計でコードが増える | 値が同じなら共有される。M10 で、本体が genvar に依存しない場合に鍵から外す最適化を検討 |
| `defparam` の反復が収束しない・遅い | elab の時間 | 上限 16 回で `EL` エラー。`defparam` の無い設計は 1 回で終わる |
| 上向きの参照による特殊化の分割 | 特殊化の数の増加 | 上向きの参照を持つ特殊化だけ分割する (§6.4) |
| ivtest の Compare で M1 の合格が減る (出力の差が初めて見える) | 見かけの回帰 | 基準の計測 (M2-T4) を最初に取り、差を分類する。M1 の判定 (Simulate まで) の合格は Compare の前の段階として別に記録する |
| 設計集の往復が CI とユーザのプッシュに依存 | T7/T21 が遅れる | 設計をまとめて渡し、`icarus-designs` の 1 回の往復で多くを確かめる。T7 は波 2 から始める |
| ファイル I/O がアリーナの外 | M4 の再実行で出力が二重になる | M4 で記録/再生の対象にする (§7)。M2 のスナップショットのテスト (DET-2) はファイル I/O を含めない |
