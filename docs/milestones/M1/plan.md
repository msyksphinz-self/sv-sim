# M1「Verilog コア」詳細計画 (M1-P)

- 作成: 計画エージェント (planner)、2026-12-04
- 対象: `docs/PLAN.md` §1, §2, §5, §8, §10, §10.4, §11 の M1 (M1a/M1b)
- 前提: M0 完了 (2026-11-27)。`docs/STATUS.md` の決定事項ログと「M1 に持ち越す作業」、`docs/milestones/M0/plan.md` §11 (V-1〜V-18)、`test-plan.md` 付録 A
- 状態: **v2.1** (再レビュー M1-R2「条件付き承認」の条件 N-1〜N-5 と minor N-6〜N-20 を反映。マネージャが修正案と照合する)

## 改訂履歴
| 版 | 日付 | 内容 |
|---|---|---|
| v1 | 2026-12-04 | 初版 |
| v2 | 2026-12-04 | M1-R の反映 (M1-P2)。**B-1**: 実行の単位を「スレッド」にし、一時値・automatic 変数・再開位置を呼び出しごとのフレーム (空きリストの `FrameArena`) に移した。fork の子は親のフレームを参照する (§5.2, §5.4, §6.2, §6.3)。**B-2**: `wait`/`@(expr)` を MIR のループに下ろし、`$strobe`/`$monitor` は合成関数 (`FuncId`) + `Backend::run_func` で評価する (§5.2, §6.2, §6.4)。`RtCtx` と `Backend` の API 一覧を §6.2 に書いた。**R-1**: コーパスの段階判定 (§8.2) と P-2/S-1 の書き直し (§10.2)。**R-3**: 本体は特殊化ごとに 1 つ、信号はインスタンスごとの信号表 `inst_slots` で引く (§5.1)。**R-4**: `VType`・`FormatSpec`・システムタスクの表を svsim-mir に置き (Q-3)、ELAB → MIR を新 crate `svsim-mirgen` に分けて依存の循環を解消、`T14a` を `T13` より前の波に (§2.1, §13)。R-7 の帰結として**関数呼び出しも終端命令**にした (§5.2)。R-2, R-5, R-6, R-8〜R-11 と minor R-12〜R-33 (§15 の対応表)。Q-1〜Q-4 の回答と U-1〜U-9 の決定 (§14.1)。ivtest は取得・計測のみ、`verilator-diff` は M1 から外した (Q-4)。ローカルの Icarus は使わず CI だけ (U-2) |
| v2.1 | 2026-12-04 | M1-R2 (条件付き承認) の反映 (M1-P3)。**N-1**: 待ち合わせの世代をスレッド ID の枠に持たせ `u64` で単調増加 (§6.3)。**N-2** (Q2-1): automatic 変数をイベント式・`wait` の条件で参照するものは sema で `UN` (M3/M7 で対応。§4.4, §5.2, §9.2)。**N-3**: `TExpr.effects` に副作用のあるシステム関数を含め、システム関数の表に `has_side_effects` (§4.3, §5.2, T14a)。**N-4**: 逆順モードは「挿入は通常順、取り出しだけ LIFO」(§6.5 規則 7, B-4)。**N-5**: 式の木の深さの上限 `max_expr_depth`、フロントエンド〜mirgen を大きなスタックのスレッドで実行、上限ちょうどの式を全段に通すテスト (§3.5, §7.1, S-7)。**N-7/N-9**: §6.2 の API (`schedule_nba`/`trigger` も `Result`、`run_func` は `FuncOutcome` を返す、Postponed の `SubrStatic` への書き込みは起こさない、systask のスタブは T13 が確定)。N-8: S-1 の分母の見込み (158 件) と段階判定の行の優先順位。minor N-6, N-10〜N-20 (§15 に追記) |
| v2.2 | 2026-12-04 | マネージャ修正: §4.3 手順 3 の拡張の符号を「伝わってきた型の符号」に訂正 (§11.8.2、M1-TP Q-5)。§6.6 の `run_func` の戻り値を §6.2 (N-7) に合わせた。M1-TP の質問への回答は STATUS の決定事項ログ |
| v2.3 | 2026-12-04 | マネージャ修正: §1.3 の M1 システムタスクに `$sformat`/`$swrite*` を追加 (§11.1 の VCS テスト集の前提と矛盾していたため。M1-T8 の指摘) |

> **条番号について**: M0 と同じく、規格本文は計画作成時に参照できなかった。条番号は 1800-2017 の章立てを元にしている。
> - **sv-tests のファイル名・タグで番号を確認できたもの**: 5.6.4, 5.7.1, 5.7.2, 9.4.2, 9.4.5, 11.3.6, 11.5.1, 20.8, 20.15, 21.2, 21.3, 22.3〜22.12 (22.4, 22.5.1〜22.5.3, 22.6, 22.7, 22.8, 22.9, 22.10, 22.11, 22.12)。
> - **それ以外** (§3.12.1, §3.14, §4.4〜§4.9, §5.12, §6.x, §7.4, §9.2〜§9.6, §10.x, §11.4.7, §11.4.11, §11.4.12.1, §11.6〜§11.8, §11.11, §12.x, §13.x, §15.5, §20.2〜§20.4, §21.4, §21.6, §21.7, §22.13, §22.14, §23.x, Annex A/B/N) は**未検証**。v2 で追加した規則のうちレビュアの記憶に基づくもの (M1-R の根拠 (d)) は、本文に「(記憶)」と書いた。
>
> M0 と同じく、コードとテストのコメントには条番号だけを書き、表番号は書かない。規格が処理系依存としているもの、
> 規格の記述を確認できなかったもの、実装間で挙動が分かれるものは **[要VCS確認 V-n]** と書き、§12 の VCS 確認リストに入れる。

### v2 レビュー対応表 (再レビュー用)
| 指摘 | 対応 | 主な節 |
|---|---|---|
| B-1 一時値・再開位置の静的配置 | スレッド (`ThreadId`) と活性化 (`Activation`) を導入。一時値・automatic 変数はすべてフレーム (プロセス本体も)。`FrameArena` は空きリスト (サイズ別、LIFO) で決定的。fork の子は `ProcKind::ForkChild` の本体を新しいスレッドで起動し、親のフレームを `env` として参照 (`AutoPlace.up`)。フレームは参照数を持つ (M7 の join_none のため) | §5.2, §5.4, §6.2, §6.3, §6.6 |
| B-2 式を評価する入口 | `@(expr)` の一般形と `wait` は MIR のループ (`WaitEvent` だけで表す)。`WaitCond` を削除。`$strobe`/`$monitor` は呼び出し箇所ごとに合成した `FuncKind::SysArgs` の関数を `Backend::run_func` で Postponed に評価 | §5.2, §6.2, §6.4 |
| R-1 段階判定 | `stage_verdict` の表を §8.2 に。P-2/S-1 を段階判定で書き直し、`summary.json` に段階別の集計 | §8.2, §10.2 |
| R-2 待ち合わせの伸び | 起きたスレッドの登録を「死んだ」と数え、`dead*2 > len` で順序を保って詰める。長さ ≤ 2·有効数 + 8 を保証 | §6.3, B-4 |
| R-3 コードの共有 | 本体は特殊化ごと、`LocalSigId` → `inst_slots` で実体へ | §5.1, §5.6 |
| R-4 循環・API・波 | `VType`/`FormatSpec`/`SysTaskId` を svsim-mir に。lowering は `svsim-mirgen`。`RtCtx`/`Backend` の API 一覧。波 3 に T14a、波 4 に T13 | §2.1, §6.2, §13 |
| R-5 前方参照 | 名前解決を 2 パスに。サブルーチン名・モジュール名・階層名は前方参照可 | §4.1 |
| R-6 構文の抜け | 属性、min:typ:max、インスタンスの配列、`specparam` を §1.3 と S-2 に | §1.3, §3.5, §10.2 |
| R-7 Rust のスタック | interp は Rust の再帰を使わない (関数呼び出しも終端命令、明示的な活性化のスタック)。パーサの入れ子の深さと定数関数の呼び出しの深さに上限 | §3.5, §4.2, §5.2, §5.4, §6.6 |
| R-8 `?:` と `&&`/`\|\|` の X | `Branch` に `unknown` 枝を追加し、下ろし方を規定 | §5.2 |
| R-9 `` `include`` の探索順 | カレントディレクトリ → includer のディレクトリ → `+incdir+`。V-36。`--trace-includes` | §3.2, §12 |
| R-10 設計集の作成ループと競合 | `workflow_dispatch` の `icarus-designs` ジョブ、成果物は `gh api` (REST)。`--sched-order=reverse` で全設計の出力一致を検査 | §6.5, §9, §10 |
| R-11 クリティカルパス | T10 の依存を T6a/T6b に、T6 を 3 分割、T15 を 2 分割、波を明示 | §13 |
| R-12〜R-33 (minor) | §15 の対応表 | §15 |
| Q-1〜Q-4 | §14.1 に回答を記録 (マネージャ決定 2026-12-04) | §3.1, §5.4, §2.1, §8.5 |
| N-1〜N-20 (再レビュー M1-R2、v2.1) | §15.2 の対応表 | §15.2 |
---

## 1. 目的とスコープ

### 1.1 目的
Verilog-2005 相当の設計とテストベンチを、ソースから読み込んで実行できるようにする。
同時に、後続のマイルストーン (M2 ネット、M3 SV、M4 波形レスデバッグ、M5 JIT、M6 並列) が作り直しなしに乗れるように、
フロントエンドから実行系までの骨格 (crate 境界、中間表現、状態の置き場所、スケジューラ) をここで固める。

### 1.2 分割: M1a と M1b (ユーザ決定 U-1、2026-12-04)
M1 は 1 マイルストーンとしては大きすぎる (新 crate 11 個、推定 2 万行規模)。次の 2 つに分け、それぞれに受け入れ基準を置く。

| 区分 | 内容 | 完了の目安 |
|---|---|---|
| **M1a フロントエンド** | プリプロセッサ、字句解析、パーサ (ロスレス CST)、診断の拡張、コーパスの Preprocess/Parse 段階の計測、M0 の持ち越し作業 (コーパス・common)、**VCS 確認用 SV テスト集**、Icarus 差分テストの基盤 (設計集・期待出力・CI ジョブ) | sv-tests の Preprocess/Parse の**段階判定** (§8.2) の合格率が目標に達する。VCS 確認用テスト集をユーザに渡せる |
| **M1b 実行系** | sema (名前解決・型・幅・定数評価)、エラボレーション、MIR と MIR 生成、ランタイム (層別イベントキュー、スレッド、フレーム)、インタプリタ、システムタスク、VCD、CLI、差分テスト、コーパスの Elaborate/Simulate 段階、ivtest の計測 | 差分テスト用の設計 (30 本以上) が Icarus の期待出力と一致し、通常順と逆順 (`--sched-order=reverse`) で出力が同じ |

- M1a を先に完了させる理由: (1) VCS 確認用テスト集を早くユーザに渡し、VCS の結果待ちの時間を M1b の実装と重ねられる。
  (2) パーサは sv-tests で独立に計測でき、M1b の前に品質を固められる。
- `docs/PLAN.md` §11 は M1a/M1b に更新済み (STATUS 決定事項ログ 2026-12-04)。
- M1b の実行系の前半 (MIR の定義、ランタイム、インタプリタ、システムタスク) は M1a の後半と並行して進める (§13.2)。M1a の受け入れは M1a のタスクがそろった時点で行い、M1b のタスクが進行中でもよい。

### 1.3 M1 で扱う言語機能

区分の意味:
- **実行**: パースし、sema/エラボを通して実行できる (M1b)。
- **読んで無視**: パースして CST に残すが、意味は持たせない (診断なし)。
- **構文のみ**: パースして CST にするが、sema で「未対応 (後のマイルストーン)」の診断 (`UN` コード、§2.7) を出す。
- **未対応**: パーサが「未対応」の診断を出し、同期点まで読み飛ばして回復する。

| 分類 | 機能 (IEEE 1800-2023) | M1 | 回す先 |
|---|---|---|---|
| プリプロセッサ (§22) | `` `define``/`` `undef``/`` `undefineall`` (§22.5)、引数付きマクロと既定値 (§22.5.1)、`` `" `` `` `\`" `` `` ` ` `` (§22.5.1)、`` `ifdef``/`` `ifndef``/`` `elsif``/`` `else``/`` `endif`` (§22.6)、`` `include`` (§22.4)、`` `timescale`` (§22.7)、`` `resetall`` (§22.3)、`` `default_nettype`` (§22.8)、`` `unconnected_drive``/`` `nounconnected_drive`` (§22.9)、`` `celldefine``/`` `endcelldefine`` (§22.10)、`` `pragma`` (§22.11)、`` `line`` (§22.12)、`` `__FILE__``/`` `__LINE__`` (§22.13)、`` `begin_keywords``/`` `end_keywords`` (§22.14)、マクロ本体の中の指令 (展開結果の中で処理する) | 全部 (SV 由来の機能も含む。sv-tests の chapter-22 が対象にするため) | — |
| プリプロセッサ (§22.6、1800-2023 で追加) | `` `ifdef``/`` `ifndef``/`` `elsif`` の括弧付きの式 (`` `ifdef (A && B)``、記憶) | 構文のみ (パースして `UN` 診断。R-15) | M3 |
| 字句 (§5) | 1800-2023 の全トークン (演算子、識別子、エスケープ識別子、システム名、数値、実数、時間リテラル、文字列)。`\r\n` の改行、先頭の UTF-8 BOM | 全部 (SV のトークンも切り出す) | — |
| キーワード表 (§22.14, Annex B) | 1364-1995/2001/2001-noconfig/2005、1800-2005/2009/2012/2017/2023 | 全部 | — |
| 属性 (§5.12) | `(* full_case, parallel_case *)` 等。どの位置に書けるかは Annex A に従う | 読んで無視 (R-6) | — |
| 設計単位 (§23.2) | `module`/`macromodule`、ANSI・非 ANSI ポート、`parameter`/`localparam` (ヘッダの `#(...)` と本体) | 実行 | — |
| データ (§6) | `wire` (`tri` は同義)、`reg`、`integer`、`time`、`real`、`realtime`、`event`、`signed`、packed 範囲 `[m:l]`、unpacked 配列 (多次元可) | 実行 | — |
| ネット (§6.6) | `wand`/`wor`/`tri0`/`tri1`/`trireg`/`supply0`/`supply1`/`triand`/`trior`/`uwire`、強度、ネット遅延、多重ドライバ | 構文のみ | M2 |
| 連続代入 (§10.3) | `assign` (遅延なし)、ネット宣言の代入 `wire a = b;` (§10.3.1) | 実行 | 遅延付きは M2 |
| インスタンス (§23.3) | 名前付き・位置指定のポート接続、`.*` は SV (未対応)、パラメータの上書き `#(...)` (§23.10.2) | 実行 | — |
| インスタンスの配列 (§23.3.3.5、Verilog-2001) | `foo u[3:0] (...)` | 構文のみ (R-6) | M2 |
| `defparam` (§23.10.1)、generate (§27)、`genvar` | | 構文のみ | M2 |
| 手続き (§9.2) | `initial`、`always` | 実行 | `always_*` は M3 |
| ブロック (§9.3) | `begin`/`end` (名前付き、局所宣言)、`fork`/`join` (§9.3.2。automatic のサブルーチンの中の fork を含む) | 実行 | `join_any`/`join_none` は M7 |
| タイミング (§9.4) | `#delay` (§9.4.1、実行時に 0 になる遅延を含む)、`@(...)` と `posedge`/`negedge`/`or`/`,` (§9.4.2)、イベント式の一般の式 (`@(a + b)`、`@(posedge a[i])`)、`@*`/`@(*)` (§9.4.2.2)、`wait (expr)` (§9.4.3)、代入内の遅延 `a = #d b;` `a <= #d b;` (§9.4.5)、名前付きイベント `->ev` / `@ev` (§15.5) | 実行。`repeat` なしの代入内イベント制御は、ブロッキング (`a = @(posedge clk) b;`) は実行、ノンブロッキング (`a <= @(posedge clk) b;`) は `UN` (N-11) | `repeat (n) @(...)` 形式の代入内イベント制御と、ノンブロッキングの代入内イベント制御は M2 |
| 代入 (§10.4) | ブロッキング `=`、ノンブロッキング `<=` | 実行 | — |
| 手続き的連続代入 (§10.6) | `assign`/`deassign`/`force`/`release` | 構文のみ | M2 |
| `disable` (§9.6.2) | | 構文のみ | M2 |
| 制御 (§12) | `if`/`else` (§12.4)、`case`/`casez`/`casex` (§12.5)、`for`/`while`/`repeat`/`forever` (§12.7) | 実行 | — |
| サブルーチン (§13) | `function` (範囲・符号付きの戻り値、`automatic` による再帰)、`task` (input/output/inout、時間を消費してよい、`automatic`)、下向きの階層名での呼び出し (`tb.dut.drive(...)`) | 実行 | — |
| 式 (§11) | Verilog-2005 の全演算子 (§11.4)、`?:`、連結・複製、ビット選択・部分選択・`+:`/`-:` (§11.5.1)、配列要素 (§11.5.2)、関数呼び出し、システム関数呼び出し、実数演算、min:typ:max 式 (§11.11。既定は typ、V-38) | 実行 | SV の演算子 (`==?`, `inside`, `++`, 代入演算子 等) は M3 |
| 階層名 (§23.6) | 下向きの階層参照 (`tb.dut.cnt`) の読み書き | 実行 | 上向き参照は M2 |
| ゲート (§28)、UDP (§29)、`specify` (§30)、`specparam`、`config` (§33) | | ゲートは構文のみ (M2)。`specify` と `specparam` (モジュール項目のものも) は構文を読み飛ばして無視 (PLAN の非目標)。UDP・`config` は未対応 | ゲートは M2 |
| SystemVerilog の構文 | `logic`/`bit`/`int` 等の型、`always_ff` 等、`typedef`、`struct`、`package`、`interface`、`class`、SVA 等 | 未対応 (`UN` 診断と回復) | M3 以降 |

システムタスク・関数 (M1b で実行):

| 分類 | 対象 | 条 |
|---|---|---|
| 表示 | `$display`/`$write` (と `b`/`o`/`h` 版)、`$strobe` (同)、`$monitor` (同)、`$monitoron`/`$monitoroff` | §21.2 |
| 文字列への書式化 | `$sformat`、`$swrite` (と `b`/`o`/`h` 版) (v2.3 で追加。VCS 確認用テスト集 `vcs_check_v.v` と V-23 が使う) | §21.3.3 |
| 書式 | `%b %o %h %x %d %s %c %t %m %e %f %g %%`、幅指定 (`%0d`, `%5d`, `%05d`, `%10.3f`)、エスケープ (`\n \t \\ \" \ddd`) | §21.2.1 |
| 制御 | `$finish`、`$stop` (引数 0/1/2) | §20.2 |
| 時間 | `$time`、`$stime`、`$realtime`、`$timeformat`、`$printtimescale` | §20.3, §20.4 |
| 変換・数学 | `$signed`/`$unsigned` (§11.7)、`$rtoi`/`$itor`/`$realtobits`/`$bitstoreal` (§20.5)、`$clog2` (§20.8.1) | |
| 乱数 | `$random` (seed 引数あり・なし) | §20.15.1, Annex N |
| メモリ | `$readmemh`/`$readmemb` | §21.4 |
| 引数 | `$test$plusargs`/`$value$plusargs` | §21.6 |
| VCD | `$dumpfile`/`$dumpvars`/`$dumpon`/`$dumpoff`/`$dumpall`/`$dumpflush`/`$dumplimit` | §21.7 |
| VCS/Verdi 固有 | `$fsdbDumpfile`/`$fsdbDumpvars`/`$fsdbDumpon`/`$fsdbDumpoff`/`$vcdpluson`/`$vcdplusoff` | 無害な no-op + 1 回だけ注記 (PLAN §10.4) |

上記以外のシステムタスクは、sema で `UN` 診断 (未対応) にする。ファイル I/O (`$fopen`/`$fdisplay` 等、§21.3) は M2 に回す。

### 1.4 M1 でやらないこと
| 項目 | 回す先 | 備考 |
|---|---|---|
| ネットの強度、多重ドライバの解決、`inout` の双方向、`tran` | M2 | M1 はドライバ情報を**保持**するが、ドライバが 2 つ以上あるネットは `UN` 診断 (§5.6) |
| generate、`defparam`、ゲート、インスタンスの配列、上向き階層参照、`disable`、`force`/`release` | M2 | 構文は M1 で読める |
| ファイル I/O (`$fopen` 等) | M2 | |
| ivtest のゴールド照合 (コーパスの Compare 段階) と合格率の目標 | M2 | M1 は取得と Preprocess〜Simulate の計測だけ (Q-4、§8.5) |
| Verilator との差分の CI ジョブ | M3 以降 (必要になった時点) | Q-4。`meta.toml` の `verilator` 欄は予約だけしておく |
| SystemVerilog の型・構文 | M3 | パーサは `UN` 診断で回復する。トークンとキーワード表は M1 で全部入れる |
| チェックポイントの本実装、VCD の書き出し状態のスナップショット | M4 | M1 は「スナップショット → 復元 → 再実行で標準出力が同じ」の確認だけ行う (§6.2、受け入れ基準 B-9、R-25) |
| JIT、静的スケジューリング、2 値推論、unpacked 配列の密な詰め方、インスタンスごとのコードの特殊化 | M5 | §5.1 の `inst_slots`、§5.3 の配置を抽象化しておく |
| パーティション並列 | M6 | §6.5 の順序規則を守る |
| `join_any`/`join_none`、export task | M7 | スレッドとフレームの参照数 (§5.4, §6.3) の上に作る |
| `svsim vcs` (2 段階フロー、`simv` 出力) | M10 (一部は M3) | M1 の CLI は VCS と同じ綴りのオプションを一部受ける (§7.1) |
| 対話デバッグ、`$stop` での対話モード | M4 | M1 の `$stop` はバッチでの扱い (§6.4、V-24) |
| 増分コンパイル、パース結果のキャッシュ、宣言前の変数参照を許す寛容モード (`--compat=vcs`) | M10 | |

### 1.5 完了条件 (要約。詳細は §10)
- **M1a**: sv-tests の **Preprocess の段階判定** (§8.2) で、UVM 以外の 924 件の 97% 以上 (897 件以上) が `AsExpected`。**Parse の段階判定**で、M1 部分集合 (§8.3) のうち `target` が Parse 以降のケースの 90% 以上が `AsExpected`。全 1028 件で panic と時間切れが 0。VCS 確認用テスト集をユーザに渡せる状態にある。設計集 30 本以上と `icarus-golden` ジョブが緑。
- **M1b**: 設計集の全設計の出力が Icarus の期待出力 (正規化後) と一致し、`--sched-order=reverse` でも同じ出力になる。既知の差は VCS 確認リストの ID 付きで記録されたものだけ。B-1 の設計 (automatic の再帰、automatic タスクの並行呼び出し、タスクの中の fork/join) を含む。

---

## 2. crate 構成と全体の流れ

### 2.1 crate 一覧と依存 (v2: R-4、Q-3 で改訂)
```
svsim-common   (M0) ソースマップ、診断、インターン、IndexVec、WordArena
svsim-logic    (M0) 4 値 / 2 値の値と演算 (依存ゼロ)
svsim-syntax   [M1a] トークン、字句解析、キーワード表、CST、パーサ                 → common
svsim-preproc  [M1a] プリプロセッサ (字句解析器を駆動し、トークン列を出す)         → common, syntax
svsim-mir      [M1b] MIR の「定義」だけ: VType、ID 型、命令、Body、配置 (ArrayLayout, FrameLayout)、
                     書式 (FormatSpec と書式文字列の解析)、システムタスク・関数の表 (SysTaskId/SysFuncId)、
                     検証器、テキスト表示                                         → common, logic
svsim-sema     [M1b] HIR、名前解決、型検査 (TExpr)、幅・符号、定数評価              → common, logic, syntax, mir
svsim-elab     [M1b] エラボレーション (インスタンス木、パラメータ確定、ポート、階層名) → common, logic, sema, mir
svsim-mirgen   [M1b] ELAB → MIR (配置、inst_slots、CFG、感度、ポートコラプス、初期化) → common, logic, sema, elab, mir
svsim-runtime  [M1b] スケジューラ、スレッド、フレーム、待ち合わせ、NBA、システムタスクの実行、表示、VCD → common, logic, mir
svsim-interp   [M1b] MIR のインタプリタ (Backend の実装)                          → common, logic, mir, runtime
svsim-driver   [M1a/b] 入力 (filelist/オプション) から実行までのパイプライン (lib)  → 上の全部
svsim-cli      [M1a/b] `svsim` コマンド (bin)                                    → driver
svsim-corpus   (M0) コーパスマネージャ。M1 で StageRunner を実装                  → driver (追加)
svsim-difftest [M1a] 差分テストの補助 (設計集の列挙、外部ツール実行、正規化、比較) → sv-sim の crate には依存しない (publish = false)
```
- **循環を作らない**: syntax はプリプロセッサに依存しない。パーサはトークン列 (`TokenStream`、syntax が定義) を受け取るだけ。プリプロセッサが syntax の字句解析器を駆動する。
- **svsim-mir は定義だけ** (Q-3、R-4): `VType`、`FormatSpec`、`SysTaskId`/`SysFuncId` を sema も使うので、mir は sema より下に置き、sema・elab・runtime・interp・(M5 の) jit が mir に依存する。ELAB → MIR の変換は sema と elab を必要とするので、別 crate `svsim-mirgen` にする。これで runtime・interp・jit は sema にも elab にも依存しない。
- **runtime と interp**: runtime は MIR の命令の意味を知らない。`Backend` トレイト (§6.2) を定義し、interp がそれを実装する。M5 の JIT は同じトレイトを実装する別 crate (`svsim-jit`、依存は mir と runtime だけ) になる。
- **driver**: cli とコーパスの両方から同じパイプラインを呼ぶための lib。cli は薄い bin にする。
- **外部依存の追加は無し** (M1 全体)。workspace に既にある外部 crate (`clap`、`serde`、`serde_json`、`toml`、`walkdir`、`tempfile` 等) は使ってよい (R-29。`Cargo.lock` の外部 crate の集合は変わらない)。並列パースは `std::thread::scope`。追加が必要になったら報告し、マネージャが判断する (M0 と同じ規則)。
- 全 crate に `#![forbid(unsafe_code)]`。M1 で `unsafe` は使わない。

### 2.2 パイプライン
```
 filelist / オプション (driver::Options)
   │
 [preproc] ファイルを順に処理 (逐次。マクロはファイルをまたいで有効、§22.5.1、§3.12.1)
   │   出力: ファイルごとの TokenStream + 展開表 + 指令の状態表 (timescale 等)
 [syntax]  ファイルごとにパース (ファイル単位で並列可。M1 は --jobs で std::thread::scope)
   │   出力: ファイルごとの SyntaxTree (ロスレス CST)
 [sema]    モジュールごとに HIR へ変換 (宣言を集める → 参照を解決する 2 パス。幅はまだ決めない)
 [elab]    段階 1: インスタンス木とパラメータを確定 (パラメータ・範囲の式だけ typeck)
   │       段階 2: 全特殊化 (モジュール × パラメータ値) の本体を typeck (§11.6/§11.8 の幅・符号はここで決まる)
 [mirgen]  特殊化ごとに本体を MIR に (CFG、中断点、感度)。インスタンスごとに信号の配置と inst_slots を作る
 [runtime + interp]  層別イベントキュー (§4) でスレッドを実行
```

### 2.3 横断的な設計原則の実現方法
| 原則 (PLAN §1) | M1 での実現 |
|---|---|
| 全状態をアリーナに | 信号値とサブルーチンの static 変数は `WordArena`。一時値・automatic 変数・プロセス本体の作業領域は `FrameArena` (伸びるワード列、§5.4)。スレッド・活性化 (再開位置)・キュー・待ち合わせ (`SchedState`、§6.3) はアリーナ外だが、**ポインタを持たず添字とワード列だけ**の `Clone` できるデータにする。M1 でスナップショット → 復元 → 再実行の一致を確認する (B-9) |
| 決定性 | 実行順の規則を §6.5 で固定する。スレッド ID とフレームの割り当ても決定的 (空きの LIFO 再利用)。`HashMap` の反復順を出力や実行順に使わない (`Symbol` の番号順も使わない。M0 の規則)。時間切れは壁時計ではなく手順数 (fuel) で決める |
| ソース位置 | トークン → CST → HIR → TExpr → MIR の命令まで `Span` (または `SpanId`) を持つ。マクロ展開は展開表で追える (§3.3) |
| ドライバ情報 | エラボで「信号 → ドライバ (連続代入、ポート接続、手続きの書き込み元のプロセス)」の表を作り、MIR に `DriverId` として残す (§5.6)。M2 の解決関数と M4 の `why` が使う |
| 再開可能な状態機械 | 本体は MIR で基本ブロックの CFG になり、中断点 (`#`, `@`, `wait`, fork の join、時間を消費するタスク呼び出し) は終端命令。スレッドの状態は「活性化の列 (コード、インスタンス、フレーム、再開ブロック)」だけで、中断をまたいで生きる値はすべてアリーナかフレームにある (§5.4, §6.3) |

### 2.4 M0 の成果の使い方
| M0 の成果 | M1 での使い方 |
|---|---|
| `svsim-logic` 層 1 (`L64`、`_l64` 関数) | インタプリタの幅 ≤ 64 の高速パス。M5 の JIT の仕様でもある |
| `svsim-logic` 層 2 (スライスカーネル) | 幅 > 64 の演算。アリーナ上で `LogicRef::from_planar`/`LogicMut::from_planar` のビューを作って in-place で呼ぶ。作業領域は `Scratch` (プロセス実行器が 1 個持つ) |
| `svsim-logic` 層 3 (`LogicVec`/`BitVec`) | 定数評価 (sema)、定数プール、テスト |
| `literal.rs` | 数値リテラルの値 (sema)。`truncated` → 警告 (V-18)、幅 > `MAX_WIDTH` → エラー (持ち越し作業) |
| `fmt.rs`、`real.rs`、`string.rs` | `$display` の数値部分、実数変換、文字列リテラル |
| `ops::edge` | `posedge`/`negedge` の判定 (§9.4.2、多ビットは LSB) |
| `ops::compare::casez_match`/`casex_match` | `casez`/`casex` |
| `ops::select::Index` | 範囲外・X のインデックスの扱い (§11.5.1) |
| `WordArena`、`ArenaLayoutBuilder` | 信号・一時値・プロセス状態の置き場所。`content_hash` を決定性テストに使う |
| `SourceMap`、`FileOrigin::{Include, MacroExpansion}` | include とマクロ展開の位置 (§3.3) |
| `Diagnostic`、`DiagSink::into_sorted`、`render_json` | 全段階の診断。コード体系は §2.7 |
| `Interner`/`Symbol` | sema 以降の識別子。トークンは文字列を持たず `Span` だけ持つ (並列パースでインターンを共有しないため) |
| `IndexVec`/`define_index!` | CST、HIR、MIR の全ての表 |

### 2.5 後続のマイルストーンとの関係の確認
| 後続 | M1 で守ること |
|---|---|
| M2 ネット・強度・inout | ネットは「ドライバの集合 + 解決後の値」の形で持つ (M1 はドライバ 1 個に限る)。ポート接続はポートコラプス (子の `LocalSigId` が親の `SignalId` を指す、§5.6) を基本にし、統合できない場合だけ連続代入にする。ゲート・generate・`defparam`・インスタンスの配列は構文を M1 で読める。generate のブロックは「特殊化の中の追加のスコープ」として `LocalSigId` の番号付けに乗る |
| M3 SV | トークン・キーワード表は 1800-2023 まで全部。CST の `SyntaxKind` は SV の構文を後から足せる (列挙子の追加だけ)。型は `VType` (§4.3) に 2 値 (`four_state: false`) を最初から持つ。unpacked 配列の配置は `ArrayLayout` で抽象化 (§5.3) |
| M4 チェックポイント・再実行 | 状態 = `WordArena` + `FrameArena` + `SchedState` (添字だけ、`Clone`)。出力 (stdout) と VCD の書き出し状態は状態に含めない (VCD は M4 で扱う)。乱数の seed は変数としてアリーナにある。B-9 で M1 のうちに確認する |
| M5 JIT | MIR の全演算に幅・符号・2/4 値が明示されている (実行系は幅を決めない)。本体は特殊化ごとに 1 つ (§5.1)。スレッドは (活性化の列、再開ブロック) で再開する状態機械。関数呼び出しは終端命令 (JIT はインライン化してよい)。JIT は `Backend` の `run_proc`/`run_func` (§6.2) を実装し、ランタイムのサービスは `RtCtx` の少数のメソッドに集約して `extern "C"` の薄い包みで呼ぶ。`inst_slots` の間接参照は JIT がインスタンスごとの特殊化で消してよい |
| M6 並列 | 実行順の規則 (§6.5) をキー (時刻、領域、通し番号) で定義し、通し番号を後でパーティション単位に分けられるようにする。スレッドとフレームの割り当てをパーティションごとに分けられるよう、割り当ては `SchedState`/`FrameArena` のメソッドに閉じ込める。`$display` の出力は `OutputSink` 経由にし、M6 でパーティションごとのバッファに替えられるようにする。`--sched-order=reverse` (§6.5) は M6 の決定性テストの土台 |
| M3/M7 DPI | 関数呼び出しは MIR の `Call` (関数 ID)。2 値の引数はアリーナの配置のまま渡せる (M0 D-1)。時間を消費する export task (M7) と `join_none` (M7) は、スレッドの生成 (`RtCtx::spawn`) とフレームの参照数 (§5.4) の上に作る |
| M4 デバッグ API | 信号ごとに階層名、宣言の位置、配置、ドライバを `MirDesign` に持つ。VCD (M1) はこの表から作る |

### 2.6 性能について
M1 は正しさを優先する。ただし、作り直しが要る形は避ける。
- パーサとプリプロセッサは、生成した 10 万行のファイルを release で 3 秒以内に処理する (受け入れ基準 S-6。3 回の中央値)。
- インタプリタは、100 万サイクルのカウンタの実行が release で **10 秒以内** (B-11。R-12: 病的な遅さを検出するための上限。実測値を test-report に記録する)。
- 実行時の確保をしない: 命令の中の `Vec` (引数の列など) は MIR を作るときに確保済みのものを読むだけ。実行時に確保してよいのは、フレーム (§5.4)、キュー・待ち合わせのリストの伸長、スレッドの活性化の列 (`Thread.stack`) と登録の列 (`Thread.registered`) の伸長 (容量は使い回す) だけ (N-12)。
- 「待っているスレッドが無く、静的な感度も無い信号」への書き込みは、旧値との比較を省く (`waits[sig]` と `static_sens` を先に見る)。

### 2.7 診断コードの体系 (M0 で「M1 で決める」とした件)
| 接頭辞 | 段階 | crate |
|---|---|---|
| `PP` | プリプロセッサ | svsim-preproc |
| `LX` | 字句解析 | svsim-syntax |
| `SY` | 構文解析 | svsim-syntax |
| `SM` | sema (名前解決、型、定数評価) | svsim-sema |
| `EL` | エラボレーション | svsim-elab |
| `RT` | 実行時 | svsim-runtime / svsim-interp |
| `UN` | 未対応の機能 (どの段階でも)。メッセージに回す先のマイルストーンを書く | 全部 |
| `DR` | ドライバ (オプション、ファイルの読み込み) | svsim-driver |

- 形式は `<接頭辞><4 桁>` (例: `SY0003`)。各 crate の `src/codes.rs` に `pub const SY0003: DiagCode = DiagCode("SY0003");` と doc コメント (意味と条番号) を並べる。
- 一意性は svsim-driver の単体テストで全 crate の表を集めて検査する。
- コーパスの失敗の分類 (`StageOutcome::Fail::category`) には、最初のエラー診断のコードを使う。

---

## 3. フロントエンド (M1a)

### 3.1 トークンと字句解析 (`svsim-syntax::token`, `lexer`, `keywords`)
```rust
/// トークンの種類。キーワードは Kw(..)。
pub enum TokenKind {
    Ident, EscapedIdent, SystemIdent,          // §5.6, §5.6.1, §5.6.3
    Kw(Keyword),                               // Annex B。版ごとの表は keywords.rs
    IntSize,  IntBase, IntDigits, UnbasedUnsized, // §5.7.1: `4 'b 1010` は空白を挟んでよいので 3 トークンに分ける
    UnsizedDecimal, RealLit, TimeLit, StringLit,  // §5.7.2, §5.8, §5.9
    Punct(Punct),                              // §5.5 の全演算子・区切り (SV のものを含む)
    Directive,                                 // `name (プリプロセッサが消費する)
    MacroUsage,                                // `NAME (プリプロセッサが消費する)
    Unknown, Eof,
}
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,          // 綴りがある場所 (実ファイル、またはマクロ展開の仮想ファイル)
    pub expn: ExpnId,        // マクロ展開の中なら展開 ID。ExpnId::NONE = 展開外
    pub leading: TriviaRange,// 先行するトリビア (TokenStream の trivia 配列の範囲)
    pub flags: TokenFlags,   // 行頭か、前に空白があったか、include 由来か 等
}
pub enum TriviaKind { Whitespace, Newline, LineComment, BlockComment,
                      Directive, MacroUsage, DisabledText, SkippedTokens }
pub enum KeywordVersion { V1364_1995, V1364_2001, V1364_2001NoConfig, V1364_2005,
                          V1800_2005, V1800_2009, V1800_2012, V1800_2017, V1800_2023 } // §22.14
/// 逐次の字句解析器。プリプロセッサが 1 トークンずつ取り出す。
pub struct Lexer<'s> { /* text: &'s [u8], file: FileId, pos: u32 */ }
impl<'s> Lexer<'s> {
    pub fn new(text: &'s [u8], file: FileId) -> Self;
    /// キーワードかどうかは決めない (識別子として返す)。キーワード化はプリプロセッサの出口で行う (下記)。
    pub fn next_raw(&mut self, diags: &mut DiagSink) -> RawToken;
}
pub fn keyword(word: &[u8], ver: KeywordVersion) -> Option<Keyword>;
```
- **入力はバイト列** (M0 §4.1)。識別子は ASCII (§5.6)。文字列や注釈の中の非 ASCII バイトはそのまま通す。
- **改行と BOM** (R-15): `\r\n` は改行 1 つ (行番号を 1 進める)、単独の `\r` は空白として扱う。ファイル先頭の UTF-8 BOM (`EF BB BF`) は空白のトリビアとして残す (ロスレス。診断の列番号には数えない)。
- **キーワード化の時期** (Q-1 マネージャ決定 2026-12-04、slang 方式): 字句解析器は単語を識別子として返し、キーワードにするのはプリプロセッサである。
  - ファイルの本文のトークンは、プリプロセッサが出力するときに、**その位置で有効なキーワード表** (`` `begin_keywords`` の入れ子、§22.14) でキーワードにする。
  - **マクロ本体のトークンは定義時**に、定義の位置で有効な表で種別を決めて保存し、展開しても種別を変えない。
  - トークンの連結 (` `` `) で新しくできた綴りだけは、**使用位置**の表で字句解析とキーワード化をやり直す。
  - どちらが規格どおりかは確認できていないので [要VCS確認 V-37] とし、sv-tests の 22.14 系で区別できるケースがあれば T3 が報告する。
- **既定のキーワード表** (`` `begin_keywords`` が無い場合。U-3 マネージャ決定): `-sverilog` 指定時、または拡張子 `.sv`/`.svh` のファイルは 1800-2023、それ以外 (`.v` 等) は 1364-2005。VCS が `.sv` を拡張子だけで SV として扱うか (`-sverilog` か `+systemverilogext+` が要るか) は [要VCS確認 V-25] (R-33)。
- **数値リテラル**: 字句解析ではサイズ・基数・数字を別トークンに切り、値は sema が `svsim_logic::literal` で求める。`'0 '1 'x 'z` (SV) は `UnbasedUnsized` として切り出す (パーサは `UN` 診断)。
- エラー (閉じていない注釈・文字列、不正な文字) は `LX` 診断を出して `Unknown` トークンで続ける。

### 3.2 プリプロセッサ (`svsim-preproc`)
```rust
pub struct PreprocOptions {
    pub cwd: PathBuf,                             // `include "f" の探索の (1) (§3.2、R-9)
    pub incdirs: Vec<PathBuf>,                    // +incdir+ の順に探す (§22.4)
    pub trace_includes: bool,                     // --trace-includes (候補と選んだファイルを記録)
    pub defines: Vec<(String, Option<String>)>,   // +define+NAME=VAL (コマンドラインの定義は仮想ファイル)
    pub default_keywords: fn(&Path) -> KeywordVersion, // §3.1 の既定
    pub max_include_depth: u32,                   // 既定 200。超えたら PP 診断 (再帰 include の検出)
    pub max_expansion_depth: u32,                 // 既定 1000。再帰マクロの検出。展開は明示的なスタックで行い Rust の再帰を使わない (R-7)
    pub fuel: u64,                                // 出力トークン数の上限 (コーパスの時間切れの判定)
}
pub struct Preprocessor<'a> { /* sm, diags, macros, cond stack, keyword stack, directive state */ }
impl<'a> Preprocessor<'a> {
    pub fn new(opts: PreprocOptions, sm: &'a mut SourceMap, diags: &'a mut DiagSink) -> Self;
    /// コマンドラインの 1 ファイルを処理する。マクロや指令の状態は次のファイルに引き継ぐ (§22.5.1, §3.12.1)。
    pub fn process_file(&mut self, path: &Path) -> Result<PreprocessedFile, PreprocError>;
    pub fn finish(self) -> PreprocState;   // 定義済みマクロ一覧など (デバッグ・テスト用)
}
pub struct PreprocessedFile {
    pub file: FileId,
    pub tokens: TokenStream,                      // svsim-syntax の型。include の中身を含む
    pub expansions: IndexVec<ExpnId, Expansion>,  // 展開表 (下記)
    pub directive_state: DirectiveStateTable,     // トークン位置 → timescale/default_nettype/celldefine/unconnected_drive
}
pub struct Expansion { pub macro_name: Span /* 定義の名前の位置 */, pub call_site: Span,
                       pub def_site: Span, pub parent: ExpnId }
```
- **トークン単位のプリプロセッサ**。マクロ本体は定義時にトークン列 (キーワードの種別を含む、§3.1) として保存し、使うときに引数を代入する。
  - `` ` ` `` (トークンの連結) と `` `" `` (文字列化) で新しくできる綴りは、`FileOrigin::MacroExpansion { call_site, def_site }` の仮想ファイルに書いて `Span` を与え、字句解析をやり直す。**仮想ファイルは最上位の展開 1 回につき 1 つ**とし、その展開の中の連結・文字列化の結果はすべて同じ仮想ファイルに追記する (R-16。マクロの多い入力で `SourceMap` のファイル数が爆発しないように)。
  - それ以外の展開後のトークンは、綴りの場所 (マクロ本体の定義位置、または実引数の位置) の `Span` をそのまま持ち、`expn` で展開表を指す。
  - **マクロ本体の中の指令** (`` `define A `ifdef X ... `endif`` のような本体、R-15): 本体はトークン列として保存し、展開した結果に現れた指令をその場で処理する。細部は sv-tests の 22.5.1 系で確認し、規格の記述と食い違う点は T3 がマネージャに報告する。
- **ロスレス**: 指令 (`` `define ... `` の行全体、`` `ifdef`` 等) と、偽の条件の中のテキスト (`DisabledText`)、マクロの使用 (`` `FOO(a, b) `` の綴り全体) はトリビアとして次のトークンに付ける。
  展開されたトークンには `TokenFlags::FROM_EXPANSION` を付ける。
  **ファイル F の再構成** = TokenStream を先頭から見て、「F 由来で展開外のトークン」のトリビアと綴りを並べたもの。これが F の元のバイト列と一致する (受け入れ基準 S-3)。include されたファイルも同じ規則で再構成できる。
- **`` `include``** (§22.4、R-9): `"file"` は (1) **カレントディレクトリ** (プロセスの作業ディレクトリ)、(2) include している側のファイルのディレクトリ、(3) `+incdir+` の指定順、の順に探す。規格は「カレントディレクトリ、次に利用者指定の場所」(記憶)、Icarus は既定で (2) を探さない (`-grelative-include` のときだけ)。(2) の順位は [要VCS確認 V-36]。`<file>` は `+incdir+` だけ (§22.4 の `<>` は処理系定義の場所。M1 は incdir と同じに扱う)。絶対パスはそのまま。マクロで作ったファイル名 (`` `include `FOO``) も受ける (sv-tests 22.4--include_via_define)。ファイルは `FileOrigin::Include { path, from }` で `SourceMap` に登録する。`svsim preprocess --trace-includes` で、各 include について試した候補と選んだファイルを出す (デバッグ用)。
- **`` `line``** (§22.12): 行番号とファイル名の付け替えを `SourceMap` に登録する (`SourceMap::add_line_directive` を T22 で追加)。診断の表示に使う。
- **`` `timescale``** (§22.7): 値を検査 (1/10/100 と s/ms/us/ns/ps/fs、精度 ≤ 単位) し、`DirectiveStateTable` に記録する。どのモジュールに効くかは sema がモジュールの `module` キーワードの位置で引く。
- **`` `resetall``** (§22.3): `` `timescale``、`` `default_nettype``、`` `celldefine``、`` `unconnected_drive`` 等を既定に戻す。マクロ定義は消さない。
- **`` `pragma``** (§22.11): 構文を検査して記録するだけ。`protect` (IEEE 1735) は M1 では `UN` 診断 (暗号化 IP の扱いは後のマイルストーン、PLAN §10.3)。
- **`` `ifdef (式)``** (1800-2023、R-15): 括弧付きの式を構文として読み (識別子、`!`、`&&`、`||`、`->`、`<->`、括弧。記憶)、`UN` 診断を出したうえで偽として扱う。
- **未定義のマクロ**の使用、引数の数の誤り、`` `endif`` の不足などは `PP` のエラー診断。同じ未定義マクロの診断は 1 ファイルにつき最初の 1 回だけ出し、残りは件数を注記にまとめる (R-31。連鎖の抑制)。
- 出力のテキスト表示 (`svsim preprocess`、§7.1) を用意する。デバッグと、sv-tests の preprocessing テストの確認に使う。

### 3.3 位置の追跡と診断の表示
- 診断の主ラベルは**綴りの位置**に付ける。展開の中なら、注記として「`FOO` の展開の中 (使用位置 file:line:col、定義位置 file:line:col)」を展開の入れ子の数だけ付ける (最大 8 段、それ以上は省略)。
- `render_human` の拡張 (T22): 複数行にまたがる span、マクロ展開の注記、`` `line`` による付け替え、全角文字の表示幅 (持ち越し作業)。色は付けない (M0 の判断のまま)。

### 3.4 CST (`svsim-syntax::cst`)
```rust
define_index!(pub struct NodeId;);
define_index!(pub struct TokenId;);
pub struct SyntaxTree {
    pub file: FileId,
    tokens: IndexVec<TokenId, Token>, trivia: Vec<Trivia>,
    nodes: IndexVec<NodeId, Node>, children: Vec<Element>, root: NodeId,
}
pub struct Node { pub kind: SyntaxKind, children: (u32, u32) /* children 配列の範囲 */ }
pub enum Element { Node(NodeId), Token(TokenId) }
#[repr(u16)] pub enum SyntaxKind { SourceText, ModuleDecl, PortList, AnsiPortDecl, ..., BinaryExpr, ..., Error }
impl SyntaxTree {
    pub fn root(&self) -> NodeRef<'_>;
    pub fn text_of(&self, n: NodeId, sm: &SourceMap) -> Vec<u8>;   // ロスレスの再構成
}
/// 型付きのビュー (rust-analyzer 風)。手書きの accessor を SyntaxKind ごとに置く。
pub struct ModuleDecl<'t>(NodeRef<'t>);
impl<'t> ModuleDecl<'t> { pub fn name(&self) -> Option<TokenRef<'t>>; pub fn items(&self) -> impl Iterator<Item = ModuleItem<'t>>; ... }
```
- **木はファイルごとのフラットな表**。ポインタを持たないので `Send` で、ファイル単位の並列パースとキャッシュ (M10) に向く。
- **構築はイベント方式** (Start(kind) / Token / Finish と、Pratt 用の「前に遡って包む」マーカ)。パーサは木を直接作らない。
- エラーで読み飛ばしたトークンは `Error` ノードの子にして、木に必ず残す (ロスレス)。
- `SyntaxKind` は Annex A の生成規則に沿って名前を付ける。SV の構文は M3 で列挙子を足す (`#[non_exhaustive]` にはしない。workspace 内で網羅的な match をしたいので)。

### 3.5 パーサ (`svsim-syntax::parser`)
```rust
pub struct ParseOptions {
    pub fuel: u64,
    /// 入れ子の深さの上限 (括弧、式、文、ブロック、generate の入れ子を合わせて数える)。既定 512 (R-7)。
    pub max_nesting: u32,
    /// 式の木の深さの上限 (括弧の入れ子に加え、2 項演算の左結合の連鎖 `a+b+c+…` の長さも数える)。既定 2048 (N-5)。
    pub max_expr_depth: u32,
    /// 1 ファイルの構文エラーの上限。既定 100。
    pub max_errors_per_file: u32,
}
pub fn parse_file(input: PreprocessedTokens<'_>, opts: &ParseOptions, diags: &mut DiagSink) -> SyntaxTree;
```
- **手書きの再帰下降 + 式は Pratt**。優先順位と結合性は §11.3.2 の演算子の優先順位 (未検証) に従う。
  - 単項 `+ - ! ~ & ~& | ~| ^ ~^ ^~` > `**` > `* / %` > `+ -` > `<< >> <<< >>>` > `< <= > >=` > `== != === !==` > `&` > `^ ^~ ~^` > `|` > `&&` > `||` > `?:` (右結合)。`**` は左結合 (1364-2005/1800 とも。記憶、M1-R §1 で確認済みの記憶。T5 で sv-tests の 11.x で再確認する)。
  - `<=` は文の位置ではノンブロッキング代入、式の中では比較 (文法の位置で区別する)。
- **属性** `(* ... *)` (§5.12、R-6): 字句解析では `(` `*` のまま切り、パーサが属性の位置 (Annex A で属性を書ける位置: モジュール項目、文、ポート接続、演算子の後 等) で `(*` を見たら属性として読み、`Attribute` ノードにする (意味は無視)。`@(*)`・`@( * )`・`@*` はイベント制御の位置で先に判定するので衝突しない (`@` の直後の `(` `*` `)` は `@*` と同じ)。
- **min:typ:max 式** (§11.11、R-6): 括弧の中と遅延の位置で `a:b:c` を `MinTypMax` ノードにする。sema は既定で typ を使う ([要VCS確認 V-38])。
- **入れ子の深さ** (R-7): 再帰下降の入口ごとに深さを数え、`max_nesting` を超えたら `SY` 診断を 1 件出して、その構文を `Error` ノードにして閉じ記号まで読み飛ばす。Rust のスタックを溢れさせない (溢れはプロセスの abort で `catch_unwind` では捕まらない)。既定値 512 は、2 MiB のスタックのスレッド (cargo test の既定) で上限ちょうどの入力が通ることをテストで確かめて決める (通らなければ下げる。T4)。
- **式の木の深さ** (N-5): `max_nesting` はパーサの再帰の深さで、Pratt のループで作る左結合の連鎖 (`a + b + c + …`) の**木の深さ**を制限しない。HIR への変換・名前解決・typeck・consteval・mirgen は式の木を再帰でたどるので、パーサは式のノードを作るたびに木の深さ (= 子の深さの最大 + 1) を数え、`max_expr_depth` (既定 2048) を超えたら `SY` 診断を出してその式を `Error` ノードにする (連鎖をフラットな n 項ノードにする案は `TExpr` の設計が変わるので採らない)。sema 以降の再帰の深さは、この上限と `max_nesting` で抑えられる。driver はフロントエンド〜mirgen を大きなスタックのスレッドで実行する (§7.1)。
- **ファイル構成** (並列実装のための分割): `parser/mod.rs` (カーソル、期待、回復、イベント、深さ)、`parser/expr.rs` (式、範囲、リテラル、連結、呼び出し、min:typ:max)、`parser/types.rs` (データ型、ネット型、宣言、パラメータ)、`parser/stmt.rs` (文、タイミング制御)、`parser/module.rs` (モジュール、ポート、インスタンスとその配列、generate、ゲート、specify/specparam の読み飛ばし、関数・タスク)、`parser/attr.rs` (属性)。型付きのビューは `ast/{expr,stmt,module}.rs` に分ける。
- **エラー回復**:
  1. 期待したトークンが無い場合、それが `;` `)` `end` 等の閉じ記号なら「挿入したことにして」続ける (fix-it 付きの診断)。
  2. それ以外は、その構文の**同期集合** (文なら `;` `end` `endmodule` と文の先頭のキーワード、モジュール項目なら `;` `endmodule` と項目の先頭のキーワード、最上位なら `module` 等) まで読み飛ばし、`Error` ノードにまとめる。
  3. 連鎖する誤りを減らすため、回復した後は、トークンを 1 つ正常に消費するまで新しい構文エラーを出さない。
  4. 1 ファイルの構文エラーが `max_errors_per_file` (100) を超えたら打ち切る (診断を 1 件出す)。全体の上限 `--max-errors` (既定 1000、§7.1) は driver が全段階の診断を数えて適用する (R-31)。
- **SV の構文の扱い**: SV のキーワード (`logic`、`always_ff`、`typedef`、`class` 等) や SV の演算子 (`++`、`+=`、`'{` 等) に出会ったら、`UN0001` (「SystemVerilog の構文 X は M3 で対応」) を出して回復する。コーパスではこれを「未対応」として数える (§8.2)。
- **`specify`/`endspecify`** と **`specparam`**: 中身を読み飛ばし、`SpecifyBlock`/`Specparam` ノードにする (PLAN の非目標「specify は無視」)。
- **燃料 (fuel)**: パーサのループ 1 回ごとに減らし、0 で打ち切る。無限ループの保険と、コーパスの時間切れ判定に使う (壁時計を使わない)。

### 3.6 M1a の driver と CLI
- `svsim-driver` (M1a 部分): `Options` (§7.1) の解釈、ファイルの読み込み、プリプロセス、パース、診断の出力。
- `svsim-cli` (M1a 部分): `svsim preprocess <files>`、`svsim parse <files> [--dump-cst]`。終了コードは §7.2。

---

## 4. sema と幅・符号 (M1b)

### 4.1 HIR (`svsim-sema::hir`)
モジュールごとに CST から作る、パラメータ値に依存しない意味表現。
```rust
define_index!(pub struct ModuleId;); define_index!(pub struct DeclId;); define_index!(pub struct ExprId;);
define_index!(pub struct StmtId;);   define_index!(pub struct ScopeId;); define_index!(pub struct SubrId;);
pub struct Hir { pub modules: IndexVec<ModuleId, ModuleDef>, pub by_name: BTreeMap<Symbol, ModuleId> }
pub struct ModuleDef {
    pub name: Symbol, pub span: Span, pub file: FileId,
    pub timescale: Option<Timescale>, pub default_nettype: NetTypeOrNone, pub celldefine: bool,
    pub params: Vec<DeclId>, pub ports: Vec<PortDef>,
    pub decls: IndexVec<DeclId, Decl>, pub scopes: IndexVec<ScopeId, Scope>,
    pub exprs: IndexVec<ExprId, Expr>, pub stmts: IndexVec<StmtId, Stmt>,
    pub procs: Vec<ProcDef>, pub cont_assigns: Vec<ContAssign>, pub instances: Vec<InstanceDef>,
    pub subrs: IndexVec<SubrId, SubrDef>,
}
pub struct Decl { pub name: Symbol, pub span: Span, pub scope: ScopeId, pub kind: DeclKind, pub ty: HirType, pub init: Option<ExprId> }
pub enum DeclKind { Param { local: bool }, Var, Net(NetKind), Event, Genvar /* M2 */, PortAlias(u32) }
pub struct HirType { pub base: BaseType /* Reg, Integer, Time, Real, Realtime, Wire, … */, pub signed: bool,
                     pub packed: Option<(ExprId, ExprId)>, pub unpacked: Vec<(ExprId, ExprId)> }
pub enum Expr { Lit(LitRef), RealLit(f64), Str(Span), Name(NameRef), HierName(Vec<Symbol>),
                Unary { op, arg }, Binary { op, lhs, rhs }, Cond { c, t, e },
                Concat(Vec<ExprId>), Repl { count, items }, Index { base, idx },
                Slice { base, kind: SliceKind /* Fixed | PlusIdx | MinusIdx */, a, b },
                Call { subr: NameRef, args }, SysCall { name: Symbol, args } }
pub enum NameRef { Decl(DeclId), Unresolved(Symbol) /* 暗黙のネット候補・階層名・エラー */ }
```
- **名前解決は 2 パス** (R-5): (1) モジュール・ブロック・サブルーチンの宣言を全部集めてスコープを作る、(2) 参照を解決する。ブロックのスコープ (§9.3.4 の名前付きブロック、関数・タスク) を入れ子で解決する。モジュール外の名前 (下向きの階層名) はエラボで解決する。
- **前方参照** (R-5、記憶): **サブルーチン名** (モジュールの末尾で定義した関数を上の `always` から呼ぶ)、**モジュール名**、**階層名**は宣言より前で参照してよい。**変数・ネット・パラメータ**は宣言より前の参照を `SM` エラーにする (Verilog の規則)。宣言前の変数参照を許す寛容モード (`--compat=vcs`) は後のマイルストーン (§1.4)。
- **暗黙のネット** (§6.10、`` `default_nettype``、§22.8): ポート接続や連続代入の左辺に未宣言の識別子があれば、パス (2) のその位置で `default_nettype` の型の 1 ビットのネットを宣言する。`none` なら `SM` エラー。暗黙に宣言した後で同じ名前を明示的に宣言したら、再宣言の `SM` エラーにする。
- HIR では**幅を決めない** (範囲の式はパラメータに依存しうるため)。

### 4.2 定数評価 (`svsim-sema::consteval`)
```rust
pub enum ConstValue { Int { v: LogicVec, signed: bool }, Real(f64), Str(Vec<u8>) }
pub fn eval_const(cx: &TyCx<'_>, e: TExprId) -> Result<ConstValue, ConstError>;
```
- 型検査済みの式 (`TExpr`、§4.3) を `svsim-logic` の層 3 で評価する。幅・符号は型検査が決めた通り。
- 定数関数 (§13.4.3、Verilog-2005 の constant function) は M1 で対応する (パラメータの計算でよく使う。`$clog2` の代わりに使う古いコードが多い)。燃料付き。**呼び出しの深さの上限** (既定 256) を超えたら `SM` 診断 (R-7。Rust の再帰で評価するので、2 MiB のスレッドで上限ちょうどの再帰が通ることをテストで確かめる)。
- X/Z を含む値を範囲やループ回数に使ったら `SM` エラー。`$clog2` の X/Z は V-10。

### 4.3 型検査と幅・符号の決定 (`svsim-sema::typeck`) — 本計画の要点
**どこで決めるか**: §11.6 (ビット長) と §11.8 (符号・評価の手順) は、`svsim-sema::typeck` で**特殊化ごと** (モジュール × パラメータ値) に適用する。
エラボ (§4.5) がパラメータを確定させたあと、特殊化ごとに `typeck` を呼ぶ。結果は**型付きの式木 `TExpr`** で、
- すべてのノードに `VType` (幅、符号、2/4 値、実数) が付き、
- 文脈で決まる拡張・切り詰め・実数変換は **明示的な変換ノード** (`Conv`) として挿入されている。

したがって、MIR・インタプリタ・JIT は幅も符号も決めない。M0 の「`svsim-logic` は幅を決めない」(M0 plan §3.6) は、ここで呼び出し側の責務として果たされる。

```rust
// VType は svsim-mir に定義し (Q-3)、sema はそれを使う。
pub use svsim_mir::VType; // enum VType { Int { width: u32, signed: bool, four_state: bool }, Real, Event, Void }
pub struct TExpr { pub kind: TExprKind, pub ty: VType, pub span: Span,
                   /// 部分木に、利用者の関数呼び出し、または副作用を持つシステム関数 ($random、$value$plusargs 等。
                   /// svsim-mir のシステム関数の表の SysFuncInfo.has_side_effects) を含むか。?: と &&/|| の下ろし方に使う (R-8、N-3)
                   pub effects: bool }
pub enum TExprKind {
    Const(ConstId), Signal(SigRef), Unary { op, arg }, Binary { op, lhs, rhs },
    Shift { op, value, amount /* 自己決定 */ }, Pow { base, exp /* 自己決定 */ },
    Compare { op, lhs, rhs, signed: bool /* 比較の中で決めた符号 */ },
    Logical { op, lhs, rhs }, Reduce { op, arg }, Cond { c, t, e },
    Concat(Vec<TExprId>), Repl { count: u32, items }, Select { base, idx: SelectKind },
    MinTypMax { chosen: TExprId /* 既定は typ。V-38 */ },
    Call { subr, args }, SysCall { id: SysFuncId /* svsim-mir の表 */, args },
    /// 変換ノード: 拡張 (from の符号で)、切り詰め、2/4 値の変換、整数⇔実数
    Conv { arg: TExprId, kind: ConvKind },
}
pub enum ConvKind { Extend { signed: bool }, Truncate, ToReal { signed: bool }, RealToInt /* §6.12.1: 四捨五入 */,
                    ToFourState, ToTwoState /* §6.11.2: X/Z → 0 */ }
pub enum Ctx { SelfDetermined, Assign { lhs: VType }, Condition, Index }
pub fn typeck_expr(cx: &mut TyCx<'_>, e: ExprId, ctx: Ctx) -> TExprId;
```
アルゴリズム (§11.8.2 の手順。M0 の svsim-logic crate ドキュメントの表と同じ):
1. **下から上**: 各ノードの自己決定の (幅、符号、実数か) を求める。表は M0 plan §3.6 (= `svsim-logic` の crate ドキュメント)。
2. **式全体の型を決める**: 代入なら左辺の幅も文脈に入る (`max(右辺, 左辺)`、§11.6.1)。符号は文脈決定のオペランドがすべて符号付きのときだけ符号付き (§11.8.1)。
3. **上から下**: 文脈決定のオペランドに、決まった幅と符号を伝える。葉 (またはそれ以上伝わらない自己決定の境界) で `Conv::Extend { signed: 伝わってきた型 (式全体) の符号 }` を挿入する (§11.8.2: 拡張は伝わってきた型が符号付きのときだけ符号拡張。式が符号なしなら符号付きのオペランドも 0 拡張。例 `reg signed [3:0] s=-1; reg [7:0] u=0; r = s + u;` → 15。v2.2 で修正、M1-TP Q-5)。
4. **実数** (§11.8.1 の実数の規則): オペランドのどれかが実数なら、その演算は実数。整数のオペランドは `ToReal` で変換する。**例外** (§11.8.2、R-13、記憶): 実数の演算子の非実数の文脈決定オペランドは、**自己決定として (それ自身の部分木の中だけで幅・符号を決めて) 評価してから**実数に変換する。例: `(i/j) + 2.0` の `i/j` は整数除算、`a + b*2.0` (a, b が 8 ビット) では `a` は 8 ビットのまま評価してから実数へ。実数の結果を整数の文脈で使うときは `RealToInt`。
5. **代入の最後**: 左辺の幅に `Truncate` (または `Extend`)。左辺が 2 値なら `ToTwoState`。
6. **比較**: オペランドを max(L(i), L(j)) に拡張するのは比較の中だけ。両方が符号付きのときだけ符号付きで比べる。結果は 1 ビット符号なし。
7. **混在** (M0 plan §3.5.1): 自己決定の 4 値オペランドがあれば、その演算は 4 値で評価する (`four_state: true`)。
8. **複製の回数** (§11.4.12.1、R-32): 回数は非負の定数。回数 0 (`{0{a}}`) は、正の幅の要素を他に含む連結の中でだけ許し (その要素は幅 0 として無視)、それ以外 (単独、または連結全体が幅 0) は `SM` エラー。回数が負・X/Z も `SM` エラー。

- ユニットテストは、§11.6/§11.8 の規則ごとに「式 → 各ノードの (幅、符号)」の表で書く (受け入れ基準 B-2)。手順 4 の例外と手順 8 を含む。
- 診断: 幅の不一致の警告 (代入での切り詰め、ポート幅の不一致、§23.3.3)、サイズ付きリテラルの切り詰め (`truncated`、V-18)、サイズなしリテラルが 32 ビットを超える (V-11、警告)、幅 > `MAX_WIDTH` (エラー。持ち越し作業)。

### 4.4 文の検査
- `if` の条件、`while` の条件、`?:` の条件は自己決定で評価し、真理値 (§12.4: X/Z は偽) にする。ただし `?:` の条件が X/Z のときは偽ではなく両方の枝の合成 (§11.4.11、§5.2 の下ろし方)。
- `case` (§12.5): 式と全ての項目の幅を、それらの最大に揃える (§12.5 の規則、未検証)。符号は全部が符号付きのときだけ符号付き。比較は `===` 相当、`casez`/`casex` は M0 のカーネル。
- `repeat (n)` の回数が X/Z なら 0 回 (§12.7.2、未検証)。
- 関数の中のタイミング制御、関数からのタスク呼び出しは `SM` エラー (§13.4)。
- 手続きの中のネットへの代入、連続代入の左辺の変数は `SM` エラー (§10.3, §10.4)。
- **automatic 変数の参照の制限** (R-17、記憶。条番号未検証): automatic 変数は、ノンブロッキング代入の左辺、手続き的連続代入 (M1 は構文のみ)、`$strobe`/`$monitor` の引数で参照できない。違反は `SM` エラー。この制限により、`$strobe`/`$monitor` の合成関数 (§5.2) はフレームの外の値 (信号) だけを読む。
- **automatic 変数の変化待ち** (N-2、Q2-1 マネージャ決定): イベント式 (`@(...)`)、`wait` の条件、`@*` の対象に automatic 変数 (フレーム上の値: automatic のサブルーチンの引数・局所変数、fork の子から見た親の automatic 変数) が現れたら、M1 では `UN` 診断 (「automatic 変数の変化待ちは M3/M7 で対応」) にする。一時値・automatic 変数の書き込みは `RtCtx::store` を通らず変化事象を起こさないので、そのまま実行すると診断なしに永久に待つため。規格はこれを禁止していない (記憶) ので、M3 (クラスのメンバ) と M7 (join_none) の設計と合わせて、フレームの位置への待ち合わせを M3/M7 で実装する。`@*` の対象にだけ現れる場合も同じ扱い。

### 4.5 エラボレーション (`svsim-elab`)
```rust
// InstId は svsim-mir に定義する (MIR でも同じ番号を使うため、§5.1)。SpecId は elab 内部。
use svsim_mir::InstId;
define_index!(pub struct SpecId;);
pub struct ElabOptions { pub tops: Vec<String>, pub default_timescale: Option<Timescale>, pub fuel: u64 }
pub struct ElabDesign {
    pub hir: Arc<Hir>,
    pub specs: IndexVec<SpecId, Specialization>,      // (ModuleId, パラメータ値) ごとに 1 つ
    pub insts: IndexVec<InstId, Instance>,            // 前順 (DFS) で番号を振る。決定的
    pub tops: Vec<InstId>,
    pub time_precision: TimeExp,                      // 全モジュールの精度の最小 (§3.14)
    pub drivers: DriverTable,                         // §5.6
}
pub struct Specialization { pub module: ModuleId, pub params: Vec<ConstValue>, pub typed: TypedModule /* TExpr, TStmt, 宣言の VType */ }
pub struct Instance { pub name: Symbol, pub spec: SpecId, pub parent: Option<InstId>, pub children: Vec<InstId>,
                      pub port_conns: Vec<PortConn>, pub hier_refs: Vec<HierTarget> /* 特殊化の階層参照ごとの解決先 */,
                      pub hier_name: String, pub span: Span }
pub fn elaborate(hir: Arc<Hir>, opts: &ElabOptions, diags: &mut DiagSink) -> Option<ElabDesign>;
```
- **2 段階** (R-23):
  - **段階 1 (木とパラメータ)**: トップから前順にインスタンス木を作り、パラメータの式と範囲の式だけを typeck・定数評価して特殊化を決める。`-y`/`-v` で遅れて読むモジュールの解決もこの段階で行う (未解決のモジュール名が出たら driver のフックで探して HIR に足す)。
  - **段階 2 (本体)**: 全特殊化の本体 (文・式・宣言の型) を typeck する。下向きの階層参照の先の型が要るので、木とパラメータが全部確定してから行う。階層参照の解決先はインスタンスごとに `Instance.hier_refs` に入れる (§5.1 の `inst_slots` の元)。
- **トップ** (§23.3.1): `--top` が無ければ、どこからもインスタンス化されないモジュールをすべてトップにする (名前のバイト順)。
- **パラメータ** (§23.10.2, §6.20.2): 親の文脈で上書きの式を評価し、子の既定値の式を (上書き後の値を使って) 宣言順に評価する。`localparam` は上書き不可。型 (範囲・符号) の規則は §6.20.2 (未検証)。
- **特殊化の共有**: パラメータ値の列が同じインスタンスは同じ `SpecId` を使う (型検査と MIR の本体を 1 回で済ませる、§5.1)。
- **階層名** (§23.6): 下向きの参照を、そのインスタンスからたどって信号 (またはサブルーチン) に解決する。
- **`HierTarget` の種類** (M1-T24 からの申し送り。T10/T12): `hier_refs` の解決先は、信号 (`tb.dut.cnt` の読み書き) とサブルーチン (`tb.dut.drive(...)`) に加えて、**インスタンスとその中のスコープ** (`$dumpvars(1, top.u1)`、`$dumpvars(1, top.u1.blk)`、`$printtimescale(top.u1)`、`$display(top.u1)`) と、**システムタスクの引数としての信号そのもの** (`$dumpvars(1, top.u1.q)`。値として読まない) を指せるようにする。形の案: `enum HierTarget { Signal { inst, decl }, Subr { inst, subr }, Scope { inst, scope /* None はモジュール自身 */ } }` (信号の引数は `Signal` を使い、MIR で値の参照にするか引数の参照にするかは mirgen が使う場所で決める)。
  - **sema** (T10/T11) は、表の `ArgKind::ScopeOrSignal` の位置 (`$dumpvars` の 2 番目以降、`$printtimescale`) の名前を値として型検査せず (`NameCtx::ScopeArg`)、名前のまま elab に渡す。
  - **elab** (T12) は、その名前を呼び出したインスタンスからたどってインスタンス (+ スコープ/信号) に解決し、インスタンスごとに `hier_refs` に入れる (mirgen はこれを `inst_refs` にする。§5.1)。
  - **M1 の範囲**: 解決するのは下向きの階層参照だけ (§1.3 の表: 上向き参照は M2)。呼び出したモジュール自身の名前で始まる名前 (top の中の `$dumpvars(1, top)`、`$dumpvars(1, top.u1)`) は自分のインスタンスから始まる参照として扱う (自分自身は MIR の `InstTarget::Same`)。それ以外の上向き・他のトップからの参照は M1 では `UN` (M2)。
- **再帰的なインスタンス化**の検出、深さの上限 (燃料) を設ける。
- **timescale** (§3.14, §22.7): モジュールに `` `timescale`` が無ければ `--timescale` の値、それも無ければ既定値 (暫定 1s/1s、[要VCS確認 V-19])。一部のモジュールにだけ `` `timescale`` がある場合は警告 (VCS はエラーにするかもしれない、V-19)。

---

## 5. MIR (M1b、定義は `svsim-mir`、生成は `svsim-mirgen`)

### 5.1 全体と、コードの共有 (R-3 で決定)
**方針**: プロセス・関数・タスクの本体 (`Body`) は**特殊化 (モジュール × パラメータ値) ごとに 1 つ**作る。命令の中の信号の参照は**特殊化の中の局所番号** (`LocalSigId`) で書き、実行時に**インスタンスごとの信号表** `inst_slots` を引いて実体 (`SignalId` と配置) に変える。
- 理由: インスタンスごとに本体を複製すると、同じモジュールが 1 万個あればコードも 1 万倍になり、M5 の JIT のコンパイル時間・コードサイズと M10 の大規模設計のメモリに直結する。後から変えると MIR・interp・JIT の全部が変わる。
- 代償: M1 の interp は信号の参照ごとに 1 段の間接参照をする。M5 の JIT は、インスタンスごとの特殊化 (オフセットの定数化) やインライン化でこれを消してよい (MIR は変えない)。

```rust
// 以下はすべて svsim-mir に定義する (Q-3、R-4)。
define_index!(pub struct SignalId;);   // 実体の信号 (設計全体で一意。ポートコラプスの後)
define_index!(pub struct LocalSigId;); // 特殊化の中の信号の番号 (下記の番号付け規則)
define_index!(pub struct InstId;);     // インスタンス。ELAB の前順の番号と同じ (elab もこの型を使う)
define_index!(pub struct MirSpecId;);  // 特殊化
define_index!(pub struct ProcId;);     // プロセスの本体 (特殊化ごと)
define_index!(pub struct ProcInstId;); // プロセスの実体 = (ProcId, InstId)。時刻 0 に起動する単位
define_index!(pub struct FuncId;);     // 関数・タスク・合成関数の本体 (特殊化ごと)
define_index!(pub struct InstRefId;);  // 特殊化の中の「別のインスタンスへの参照」(下向き階層のサブルーチン呼び出しと、
                                       // システムタスクのスコープ・信号の引数。M1-T24。下の「下向き階層の…」を参照)
define_index!(pub struct BlockId;); define_index!(pub struct TempId;); define_index!(pub struct AutoId;);
define_index!(pub struct SensId;);  define_index!(pub struct DriverId;); define_index!(pub struct MirScopeId;);
define_index!(pub struct FmtId;);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VType { Int { width: u32, signed: bool, four_state: bool }, Real, Event, Void } // §4.3

pub struct MirDesign {
    pub layout: ArenaLayout,                          // 信号とサブルーチンの static 変数の WordArena の配置
    pub signals: IndexVec<SignalId, SignalInfo>,
    pub specs: IndexVec<MirSpecId, SpecInfo>,
    pub insts: IndexVec<InstId, InstInfo>,
    pub inst_slots: Vec<SlotEntry>,                   // InstInfo.slots が範囲を指す: (inst, LocalSigId) → 実体
    pub inst_refs: Vec<InstId>,                       // InstInfo.refs が範囲を指す: (inst, InstRefId) → 相手のインスタンス
    pub procs: IndexVec<ProcId, Proc>,
    pub proc_insts: IndexVec<ProcInstId, ProcInst>,   // §6.5 規則 1 の順に並べる
    pub funcs: IndexVec<FuncId, Func>,
    pub sens: IndexVec<SensId, SensList>,             // LocalSigId で書く (特殊化ごと)
    pub static_sens: StaticSensTable,                 // SignalId → [ProcInstId] (連続代入・ポート接続)。ProcInstId 順
    pub consts: ConstPool,
    pub formats: IndexVec<FmtId, FormatSpec>,         // FormatSpec も svsim-mir (R-4)
    pub scopes: IndexVec<MirScopeId, ScopeInfo>,      // 特殊化の中の相対スコープ (ブロック、サブルーチン)
    pub drivers: IndexVec<DriverId, DriverInfo>,
    pub init: Vec<InitAction>,                        // 時刻 0 の前の初期化 (§5.5)
    pub time_precision: TimeExp,
    pub debug: DebugInfo,                             // 命令 → Span の表
}
pub struct SpecInfo { pub name: Symbol, pub n_slots: u32, pub n_refs: u32, pub procs: Vec<ProcId>, pub funcs: Vec<FuncId>, pub timescale: Timescale }
pub struct InstInfo { pub spec: MirSpecId, pub parent: Option<InstId>, pub hier_name: Symbol, pub slots: Range<u32>, pub refs: Range<u32> }
pub struct SlotEntry { pub sig: SignalId, pub off: WordOffset }  // off は signals[sig].storage.off の写し (引く回数を 1 回にする)
pub struct ProcInst { pub proc: ProcId, pub inst: InstId }
pub struct SignalInfo { pub name: Symbol, pub inst: InstId, pub scope: MirScopeId,
                        pub kind: SignalKind /* Var | Net | Event | SubrStatic */, pub ty: VType, pub storage: Storage,
                        pub span: Span, pub aliases: Vec<SignalAlias> /* ポートコラプスで統合した名前 */, pub drivers: Vec<DriverId>,
                        pub decl: Option<VarDecl> /* VCD の $var の種類と範囲 (M1-T24)。None は推測 */ }
pub struct SignalAlias { pub inst: InstId, pub name: Symbol, pub decl: Option<VarDecl> /* 子の宣言 */ }
pub struct VarDecl { pub var_type: VcdVarType /* §21.7.2.1 の var_type: Reg, Wire, Integer, Time, Real, Realtime, Event, … */,
                     pub range: Option<(i64, i64)> /* 宣言の [msb:lsb]。スカラ・実数・イベントは None */ }
pub struct Storage { pub off: WordOffset, pub array: Option<ArrayLayout> }
```
- **引き方**: `inst_slots[insts[inst].slots.start + slot]`。interp はスレッドの活性化 (§6.3) が持つ `inst` で引く。
- **`LocalSigId` の番号付け規則** (mirgen が決める。決定的): (1) モジュールの信号の宣言 (変数、ネット、event、ポート) を HIR の宣言順、(2) static なサブルーチンの引数・戻り値・局所変数を `SubrId` 順 × 宣言順、(3) 下向きの階層参照: elab の `Specialization::hier_sites` の順 (`SiteKey` の順) で、`SiteKind::Value`/`SiteKind::Memory` の位置だけに局所番号を 1 つずつ振る。同じ解決先を複数の位置が参照する場合も位置ごとに 1 つ (重複を許す) (M1-T12-fix で改訂)。 (4) コラプスしないポート接続 (`ProcKind::PortConn`) の本体は親の特殊化のコードなので、子のポートの式に現れる子の宣言に、親の特殊化の局所番号を振る (子の定義順 × ポート順 × 出現順、規則 (3) の後。M1-T14b で追加)。
- **下向きの階層参照** (`tb.dut.cnt`) も `LocalSigId` を 1 つ使い、インスタンスごとに参照先の実体を `inst_slots` に入れる (ELAB の `Instance.hier_refs` から)。**ポートコラプス**で統合した信号は、子の `LocalSigId` が親の `SignalId` を指すだけで表せる (§5.6)。
- **下向き階層のサブルーチン呼び出し** (`tb.dut.drive(...)`) は `InstRefId` を `inst_refs` で相手のインスタンスに変え、相手の特殊化の `FuncId` を呼ぶ。システムタスクのスコープ・信号の引数 (`$dumpvars(1, top.u1)`、`$printtimescale(top.u1)`) も同じ `InstRefId` で相手のインスタンスを指す (`InstTarget`。M1-T24。§5.2)。**信号の引数** (`$dumpvars(1, top.u1.q)`) は「その名前を持つインスタンスへの `InstTarget` + その特殊化での局所番号」(`SigRef`) で作り、規則 (3) の階層参照用のスロットは使わない (VCD は相手のインスタンスでの名前で出すため。検証器は、解決先の信号が相手のインスタンスで名前 (宣言か別名) を持つことを確かめる)。MIR の表現は任意の `InstId` を許すが、M1 の elab が作るのは下向きだけ (§4.5)。
- **規模**: 表の大きさは Σ(インスタンスごとの信号数) 個の `SlotEntry` (8 バイト)。信号 1000 万の設計で約 80 MB。コードは特殊化の数だけ。
- **`%m` とスコープ**: `ScopeInfo` は特殊化の中の相対スコープ (名前付きブロック、サブルーチン)。`%m` の表示は `insts[inst].hier_name` + 相対スコープの名前 (§6.4)。

### 5.2 本体と命令 (v2: B-1, B-2, R-7, R-8, R-14, R-27 を反映)
```rust
pub struct Proc { pub kind: ProcKind, pub spec: MirSpecId, pub scope: MirScopeId, pub body: Body, pub span: Span }
pub enum ProcKind {
    Initial, Always,
    ContAssign { sens: SensId },   // 静的な感度 (§6.3)。本体は右辺を評価して Store し WaitStatic に達する
    PortConn { sens: SensId },     // ポートコラプスできない接続 (§5.6)
    ForkChild { parent: CodeRef }, // fork の子 (§9.3.2)。親のフレームを env として参照する (Q-2)
}
#[derive(Clone, Copy)] pub enum CodeRef { Proc(ProcId), Func(FuncId) }
pub struct Func {
    pub kind: FuncKind, pub spec: MirSpecId, pub scope: MirScopeId, pub body: Body,
    pub lifetime: Lifetime,           // Static | Automatic (§13.3.1, §13.4.2)
    pub params: Vec<ParamInfo>,       // 方向 (input/output/inout) と置き場所: static は LocalSigId、automatic は AutoId
    pub ret: Option<(VType, ParamPlace)>, pub span: Span,
}
pub enum FuncKind {
    Function, Task,
    /// $strobe/$monitor の呼び出し箇所ごとに合成する、引数を評価するだけの関数 (B-2)。
    /// 本体は引数を評価して temps に置き Return する。runtime が Postponed に run_func で呼ぶ。
    /// args の compare は $monitor の比較に含めるか ($time/$stime/$realtime の引数は false。mirgen が決める。N-20)。
    /// fmt は必ず Some (検証器が確かめる。M1-T23)。
    SysArgs { sys: SysTaskId, fmt: Option<FmtId>, args: Vec<SysArgSlot> },
}
/// M1-T23: 値の引数は一時値に評価し、文字列リテラル・スコープ・空の引数は合成関数の情報として持つ。
pub enum SysArgSlot { Val { temp: TempId, ty: VType, compare: bool }, Str(StrRange), Scope(ScopeRef), Empty }
pub struct Body {
    pub blocks: IndexVec<BlockId, Block>, pub entry: BlockId,
    pub temps: IndexVec<TempId, TempInfo>,   // フレームの中のオフセットと型
    pub autos: IndexVec<AutoId, AutoInfo>,   // automatic 変数 (フレームの中のオフセット、型、初期値)
    pub frame: FrameLayout,                  // ヘッダ + autos + temps のワード数 (§5.4)
    pub args: Vec<Operand>,                  // Op・Call・添字の引数の列 (命令は範囲で指す。実行時に確保しない)
    pub sys_args: Vec<SysArg>,               // SysTask・SysFunc の引数の列 (SysArgRange で指す。M1-T23)
    pub strs: Vec<u8>,                       // 文字列リテラル (エスケープ処理済み。StrRange で指す。M1-T23)
}
/// システムタスク・関数の引数 (M1-T23)。位置ごとの種類はシステムタスクの表 (ArgRule::dir_of → ArgDir::{In, Out, Mem, Ref})
/// で決まり、検証器が確かめる (Out は書き戻しの位置にだけ、Mem はメモリの位置にだけ、その位置には必ずそれ。
/// Mem の信号は unpacked 配列。Ref (スコープまたは信号の引数: $dumpvars の 2 番目以降、$printtimescale。M1-T24) の
/// 位置には Scope か Sig、Sig はその位置だけ。配列全体の Val は no-op のタスクだけ)。
pub enum SysArg {
    Val(Operand),          // 式の値
    Str(StrRange),         // 文字列リテラル (Body.strs)
    Scope(ScopeRef),       // スコープ ($printtimescale(top.u)、$dumpvars(1, top.u) 等。インスタンスの参照付き。M1-T24)
    Sig(SigRef),           // 信号そのもの ($dumpvars(1, top.clk)。値を読まない。M1-T24)
    Empty,                 // 空の引数 ($display(a,,b))
    Out(Place),            // 書き戻し: $swrite/$sformat の出力先、$random(seed) の seed (inout)、$value$plusargs の変数
    Mem(LocalSigId),       // メモリ全体: $readmemh/b の第 2 引数 (runtime が要素を store で書く)
}
/// M1-T24: インスタンスの参照は実行しているインスタンスからの相対 (CallTarget と共通。type CallTarget = InstTarget)。
pub enum InstTarget { Same, Hier(InstRefId) }       // Hier は inst_refs を引く (MirDesign::resolve_inst)
pub struct ScopeRef { pub inst: InstTarget, pub scope: MirScopeId }  // scope は相手の特殊化のスコープ
pub struct SigRef { pub inst: InstTarget, pub slot: LocalSigId }     // slot は相手の特殊化の局所番号 (選択なし)
pub struct Block { pub insts: Vec<Inst>, pub term: Terminator }
pub enum Operand { Const(ConstRef), Sig(SigPlace), Temp(TempId), Auto(AutoPlace) }
pub enum Place { Sig(SigPlace), Temp(TempId), Auto(AutoPlace) }
pub struct SigPlace { pub slot: LocalSigId, pub sel: Sel }   // Sel: 全体 | 静的なビット範囲 | 動的な添字 (TempId) | 配列要素
pub struct AutoPlace { pub up: u8 /* env をたどる段数。0 = 自分のフレーム */, pub id: AutoId, pub sel: Sel }
pub enum Inst {
    /// 演算。全オペランドの幅・符号・2/4 値は TExpr から写したもので、実行系は判断しない。
    Op { dst: Place, op: MirOp, args: SmallArgs, ty: VType },
    /// 信号への書き込み (変化の検出と待ち合わせの起動を伴う)。
    Store { dst: SigPlace, src: Operand, driver: Option<DriverId> },
    /// ノンブロッキング代入の予約。値と dst の動的な添字はこの時点で評価済み (§10.4.2、R-27)。delay: 代入内遅延 (§9.4.5)。
    ScheduleNba { dst: SigPlace, src: Operand, delay: Option<Operand> },
    /// 名前付きイベントの起動 (§15.5.1)。
    Trigger { ev: LocalSigId },
    /// $display 等、その場で完結するシステムタスク (§6.4)。書式付きの引数を取るタスクでは fmt は必ず Some
    /// (例外: 書式が文字列リテラルでない $sformat は None で、runtime が実行時に解析する。M1-T23)。
    SysTask { id: SysTaskId, fmt: Option<FmtId>, args: SysArgRange },
    /// システム関数 ($time, $random 等)。
    SysFunc { id: SysFuncId, dst: Place, args: SysArgRange },
    /// $strobe: 合成関数を今のスロットの Postponed に予約する。$monitor: 有効な $monitor を置き換える (B-2)。
    Strobe { func: FuncId }, Monitor { func: FuncId },
}
pub enum Terminator {
    Jump(BlockId),
    /// cond は 1 ビット。unknown が None なら X/Z は else (§12.4 の真理値)。
    /// Some(b) なら X/Z のとき b へ (?: と &&/|| の X の扱い、R-8)。
    Branch { cond: Operand, then_: BlockId, else_: BlockId, unknown: Option<BlockId> },
    Switch { kind: CaseKind, sel: Operand, arms: Vec<(Vec<Operand>, BlockId)>, default: BlockId },
    /// 関数・タスクの呼び出し (R-7: Rust の再帰を使わないため、関数呼び出しも終端命令にする)。
    /// 戻ったら ret/outs に値を書き、next から続ける。タスクなら呼び出し先の中で中断しうる。
    Call { func: FuncId, target: CallTarget /* Same | Hier(InstRefId) */, args: ArgRange,
           ret: Option<Place>, outs: Vec<(u32 /* params の番号 */, Place)>, next: BlockId },
    Return,
    // ---- 中断点 (状態機械の境界) ----
    /// R-14: 領域は終端に持たず、実行時の値で決める (0 なら Inactive、それ以外は未来のスロットの Active)。
    Delay { amount: Operand, resume: BlockId },
    /// sens のどれかの信号が (edge の条件を満たして) 変化したら起きる。
    WaitEvent { sens: SensId, resume: BlockId },
    /// 連続代入・ポート接続の終わり。静的な感度で起こされ、entry から再実行する。
    WaitStatic,
    /// §9.3.2。子 (ProcKind::ForkChild) を全部起動して中断し、全部終わったら join から続ける。
    Fork { children: Vec<ProcId>, join: BlockId },
    /// プロセス (initial)・fork の子の終わり。
    Halt,
}
pub struct SensList { pub items: Vec<SensItem> }
pub struct SensItem { pub slot: LocalSigId, pub edge: EdgeFilter /* Any | Pos | Neg */ }
```
- **中断点は終端命令だけ** (`Delay`、`WaitEvent`、`WaitStatic`、`Fork`、タスクの `Call` の中での中断、`Halt`)。基本ブロックの途中では中断しない。スレッドの状態は「活性化の列 (コード、インスタンス、フレーム、再開ブロック)」とアリーナ・フレームの値だけで決まる (§6.3)。
- **一時値と automatic 変数は活性化ごとのフレーム** (B-1、§5.4)。プロセス本体の一時値もフレームに置く (本体は特殊化ごとで、同じ本体のプロセスがインスタンスの数だけ動くため)。中断をまたいで生きる一時値 (`repeat` の回数、代入内遅延の右辺の値) もフレームにあるので、同じタスクを複数のスレッドが同時に実行しても衝突しない。M5 の JIT は、中断をまたがない一時値をレジスタに置いてよい (MIR に生存区間の情報を足す)。
- **関数呼び出しも終端命令** (R-7): 式の中の関数呼び出しの位置でブロックを分ける。interp は `Call` で活性化を積んで呼び出し先の entry に移り、`Return` で降ろして `next` に戻る (§6.6)。関数は中断しないので、スレッドは中断せずに続く。検証器は、関数 (`FuncKind::Function`) と `SysArgs` の本体に中断点 (`Delay`/`WaitEvent`/`Fork`/タスクの `Call`) が無いことを確かめる。
- **イベント制御 `@(...)` の下ろし方** (§9.4.2、B-2):
  1. **すべての項目が信号全体の直接参照**のとき (`@(posedge clk or negedge rst_n)`、`@(a or b)`、`@ev`): `WaitEvent` 1 つ。edge の判定は runtime が書き込みのときに行う (多ビットは LSB の遷移、§9.4.2。M0 の `ops::edge`)。
  2. **それ以外** (`@(a + b)`、`@(posedge a[i])`、項目の一部だけが式の場合も含む) は MIR のループにする:
     ```
     B0: o_k = e_k  (項目 k ごとの式の値を一時値に)            ; Jump L
     L:  WaitEvent(sens = e_k に現れる全信号 (添字の式の信号を含む), edge = Any, resume = W)
     W:  n_k = e_k ; hit = OR_k match(edge_k, o_k, n_k) ; o_k = n_k
         Branch hit → 次の文, else → L
     ```
     `match` は、edge なしなら「値が変わった」(`!==`、§9.4.2)、`posedge`/`negedge` なら LSB の遷移 (M0 `ops::edge`)。`o_k` は一時値なのでフレームにある (B-1)。
  - `o_k` の評価と `WaitEvent` の登録は同じ実行の中 (間に中断が無い) なので、その間の変化を取りこぼさない。
- **`wait (c)`** (§9.4.3、B-2): `L: t = c; Branch t → 次の文, else → W (unknown: None なので X/Z は偽); W: WaitEvent(sens(c), Any) → L`。v1 の `WaitCond` は削除した。runtime は「信号が (edge の条件を満たして) 変化したらスレッドを起こす」ことだけを知る。
- **待てるのは信号だけ** (N-2): `SensItem` は `LocalSigId` しか持たない。automatic 変数を参照するイベント式・`wait` の条件は sema が `UN` にする (§4.4) ので mirgen には来ない。`sens` が空になる `WaitEvent` (定数の `wait (0)`、`@(1)` 等) は mirgen が警告を出す (検証器ではエラーにしない)。
- **`@(posedge a[i])` で `i` だけが変わった場合** (N-17): 形 2 の定義どおり、式の値の LSB が 0→1 になれば posedge として起きる。実装で分かれうるので [要VCS確認 V-41] (設計集には入れない)。
- **`@*`** (§9.4.2.2): 文の中で読まれる信号 (関数の引数の式を含み、関数の本体の中は含まない、未検証) と、**左辺の添字・部分選択の式で読む信号** (`a[i] = …` の `i`。R-27、記憶) を `SensList` にする。全部が信号の直接参照なので形 1 になる。
- **名前付きイベント** (§15.5): event は値を持たない信号で、`Trigger` は「変化」として扱い (アリーナの世代カウンタを 1 増やす)、`@ev` の待ちを起こす。
- **`effects`** は利用者関数と、副作用を持つシステム関数 (`$random`、`$value$plusargs`、M2 以降のファイル I/O) を含む (N-3)。`data = en ? $random : 0;` で選ばれない枝の `$random` を呼ばない (seed が進まない)。
- **`?:`** (§11.4.11、R-8): 両方の枝の `TExpr.effects` が偽なら、両方を評価して M0 の選択カーネル (条件 X ならビットごとの合成)。どちらかが真なら `Branch { unknown: Some(Bx) }` にし、0/1 なら片方の枝だけ、X/Z なら両方を評価して合成カーネルで合わせる。
- **`&&`/`||`** (§11.4.7、R-8): 右の `effects` が偽なら、両方を評価して M0 の論理カーネル (`0 && X = 0` 等)。真なら `Branch { unknown: Some(..) }` で、左が確定 0 (`&&`)/確定 1 (`||`) のときだけ右を評価せずに短絡し、1/0 のときと X/Z のときは右も評価して論理カーネルで合わせる。
- **output/inout の書き戻し先の動的な添字** (`t(mem[i])`、N-16): 添字は**呼び出し時**に評価して一時値に置き、戻るときはその添字で書く (時間を消費するタスクでは、その間に `i` が変わっても呼び出し時の添字)。[要VCS確認 V-40]
- **代入内遅延** (§9.4.5): `a = #d b;` は「`t = b` (フレームの一時値) → `Delay d` → `Store a = t`」。`a <= #d b;` は `ScheduleNba { delay: Some(d) }` (右辺と左辺の添字はその場で評価)。ブロッキングの代入内イベント制御 `a = @(posedge clk) b;` は「`t = b` → イベント制御 (形 1/形 2) → `Store a = t`」。ノンブロッキングの代入内イベント制御は `UN` (M2。隠れたスレッドが要るため、N-11)。
- **連続代入** (§10.3) は `ProcKind::ContAssign` の小さな本体 (右辺を評価して `Store`、`WaitStatic`)。時刻 0 に 1 回評価する (§10.3、未検証)。**ネット宣言の代入** (`wire a = b;`) も連続代入 (§10.3.1、R-26)。
- **命令の中の `Vec`** は MIR を作るときに確保したものを読むだけで、interp は実行時に確保しない (引数は `Body.args` の範囲で指す)。

### 5.3 信号の配置 (アリーナ)
- packed の値 1 個は M0 の配置の契約どおり (4 値は `2·nw` ワード、2 値は `nw` ワード)。
- **実数** (`real`/`realtime`) は 1 ワード (`f64` のビット列)。`time` は 64 ビット 4 値 (2 ワード)、`integer` は 32 ビット符号付き 4 値。
- サブルーチンの static 変数 (引数、戻り値、局所変数) は `SignalKind::SubrStatic` の信号としてインスタンスごとに `WordArena` に置く (Verilog の意味論で呼び出しの間で共有される)。
- **unpacked 配列** (M0 で「M1 で決める」とした件。U-5、M1-R で条件付き承認): 要素ごとに packed の配置をそのまま並べる (要素の間隔 = 要素のワード数)。
  ```rust
  pub struct ArrayLayout { pub dims: Vec<(i64, i64)> /* 宣言の範囲 */, pub elem_words: u32, pub packing: ElemPacking }
  pub enum ElemPacking { Words /* M1 */, /* M5 候補: Dense8, Dense16, Dense32 */ }
  impl ArrayLayout {
      /// 添字 (宣言の範囲の値) → 要素のワードオフセット。範囲外・X なら None (§11.5.1, §7.4.6)。
      pub fn elem_offset(&self, base: WordOffset, idx: &[i64]) -> Option<WordOffset>;
      pub fn total_words(&self) -> Result<u32, LayoutError>;
  }
  ```
  理由: (1) 要素のビューが `from_planar` でそのまま作れ、カーネルを直接使える。(2) M1 は正しさ優先。
  **承認の条件** (M1-R): 添字の計算は `ArrayLayout` のメソッドだけに閉じ込め、interp・mirgen に `elem_words * idx` を直書きしない (M5 で `ElemPacking` を足すため)。配置が `WordOffset` (u32 ワード) を溢れたら `EL` 診断にする (R-24、panic しない)。
  欠点 (記録): `reg [7:0] mem [N]` は必要量の 16 倍 (4 値)、1 ビット要素の配列 (`reg m [0:N]`) は 128 倍になる。
- **初期値**: 4 値の変数は X、2 値は 0 (M3)、実数は 0.0、ネットはドライバが無ければ Z (§6.8、§6.6、未検証)。`WordArena` は 0 で初期化されるので、MIR の `init` が `fill(X)` する (M0 plan §4.4 の約束)。
- **配列のアドレス計算** (§11.5.2): 範囲外・X の添字の読み出しは X (4 値)、書き込みは無視 (§11.5.1, §7.4.6、未検証)。

### 5.4 関数・タスクとフレーム (v2: B-1、R-7、Q-2)
**フレーム**は活性化 (プロセス本体、fork の子、サブルーチンの呼び出し 1 回) ごとのワード列で、`FrameArena` (`WordArena` とは別の、伸びるワード列) に置く。
```rust
// svsim-runtime::frame
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub struct FrameRef(u32);   // FrameArena のワードオフセット。NONE = u32::MAX
#[derive(Clone)]
pub struct FrameArena {
    words: Vec<u64>,
    free: Vec<Vec<FrameRef>>,  // 空きリスト。区分 = FrameLayout.class (mirgen が本体ごとに振る番号。同じワード数の本体は同じ区分)。O(1)、LIFO で再利用 (決定的。N-12)
    live_words: u64, limit_words: u64,
}
impl FrameArena {
    /// ヘッダ (env, refs, size) を書き、autos を初期値 (4 値は X、2 値と実数は 0) に、temps を 0 で埋める
    /// (再利用したフレームの古い値が content_hash に入らず、書き込み漏れの不具合も隠れない。N-6)。
    pub fn alloc(&mut self, layout: &FrameLayout, env: FrameRef) -> Result<FrameRef, FrameError>; // 上限超過は Err
    pub fn retain(&mut self, f: FrameRef);    // refs += 1 (fork の子が親のフレームを参照するとき)
    pub fn release(&mut self, f: FrameRef);   // refs -= 1。0 になったら空きリストへ (env の参照も 1 つ返す)
    pub fn env(&self, f: FrameRef, up: u8) -> FrameRef;  // env を up 段たどる
    pub fn words(&self, f: FrameRef, off: u32, len: u32) -> &[u64];
    pub fn words_mut(&mut self, f: FrameRef, off: u32, len: u32) -> &mut [u64];
    pub fn content_hash(&self) -> u64;
}
pub struct FrameLayout { pub words: u32 /* ヘッダ 2 ワードを含む */, pub class: u32 /* 空きリストの区分 */ }  // svsim-mir に定義
```
- **フレームの中身**: ヘッダ 2 ワード (`env: FrameRef`、`refs: u32`、`size: u32`)、automatic 変数 (automatic のサブルーチンの引数・戻り値・局所変数、その中の名前付きブロックの局所変数)、一時値 (すべての本体)。
- **割り当ては決定的**: 空きリストはサイズ別で LIFO、空きが無ければ末尾に伸ばす。スレッドの実行順が決定的なので `FrameRef` の値も決定的で、`content_hash` を決定性テスト (B-5) に使える。呼び出しはスレッドをまたいで入れ子にならないので、スタックではなく空きリストにする (M1-R B-1)。
- **プロセス本体** (`initial`/`always`/連続代入/ポート接続): 時刻 0 に `proc_insts` の順でフレームを確保し、スレッドが終わる (`initial` の `Halt`) まで持つ。
- **サブルーチンの呼び出し** (`Call`): (1) 呼び出し先のフレームを確保 (`env = NONE`。サブルーチンは呼び出し側の automatic 変数を見ない)、(2) 入力・inout の引数を引数の置き場所に書く (static のサブルーチンは `SubrStatic` の信号に `store`、automatic はフレームに)、(3) 活性化を積んで entry へ。`Return` で、戻り値と output/inout の引数を呼び出し側の `ret`/`outs` に書き (§13.3 の戻るときの書き戻し、未検証)、フレームを返して活性化を降ろす。
- **static のサブルーチン**: 引数・戻り値・局所変数はインスタンスごとに共有 (`SubrStatic`、§5.3)。一時値は呼び出しごとのフレームなので、`repeat` の回数や代入内遅延の値は呼び出しごとに別になる (M1-R B-1 の 2)。static の関数を再帰させた場合は、引数が共有される Verilog の意味論のまま動く (落ちない)。
- **automatic のサブルーチン** (§13.4.2, §13.3.1): 引数・局所変数もフレームに置き、呼び出しのたびに初期値にする (§6.21、未検証)。再帰でも並行呼び出しでも衝突しない。
- **fork の子** (§9.3.2、Q-2 マネージャ決定): 子の本体は `ProcKind::ForkChild` の別の `Proc`。起動時に子のフレーム (子の一時値。`initial` や static のタスクの中の fork の子の名前付きブロックの変数は static で、信号として置く。N-15) を `env = 親のフレーム` で確保し、親のフレームを `retain` する。子は親 (とさらに外側) の automatic 変数を `AutoPlace { up: 1.. }` で読み書きできる。子の終了で `release` する。M1 は `join` だけなので親は子より長く生きるが、参照数は `join_none` (M7) で親が先に終わる場合のために最初から持つ。
  **automatic の文脈の子の局所変数の置き場所** (M1-T14c で実装に合わせて改訂): automatic のサブルーチンの中の fork の子の begin-end の局所変数は、子のフレームではなく**サブルーチンの本体のフレーム**に置き (サブルーチンの他の局所変数と同じ `AutoId` の並び)、子は `AutoPlace { up: 段数 }` でたどる。初期化子はブロックに入るたびに実行する (§6.21)。M1 の fork は `join` だけなので、同じ活性化の中で同じ子のブロックが同時に 2 つ動くことは無く、子のフレームに置いた場合と結果は同じ。`join_none`/`join_any` (M7) では親の同じ fork を繰り返し実行して子が重なりうるので、子のフレームに置く形に**M7 で見直す**。
- **上限** (R-7): スレッドごとの呼び出しの深さ (`--max-call-depth`、既定 10000) と、`FrameArena` の合計 (`--max-frame-words`、既定 2^26 ワード = 512 MiB) を超えたら `RT` エラー (終了コード 3)。interp は Rust の再帰を使わない (§6.6) ので、深い再帰でもプロセスが落ちない。
- 関数呼び出しもタスク呼び出しも `Terminator::Call` (§5.2)。違いは、タスクの本体には中断点がありうることだけ。

### 5.5 時刻 0 の初期化の順序
1. 全信号の初期値 (§5.3)。
2. 変数宣言の初期化子 (`reg a = 1;`) を、インスタンスの前順、モジュール内の宣言順に実行する。1800 では、変数宣言の初期化はどのプロセスよりも前に行う (§6.8、未検証)。**初期化子の書き込みは変化事象を起こさない** (`always @(a)` は時刻 0 に初期化子では起きない。R-26、記憶)。Verilog-2005 ではこれが `initial` と同じ扱いで競合があった。[要VCS確認 V-27]
   **ネット宣言の代入** (`wire a = b;`) は初期化子ではなく連続代入 (§10.3.1) で、手順 3 のプロセスになる (R-26)。
3. `proc_insts` の順に、各プロセスのフレームとスレッドを作り、Active に入れる (§6.5 規則 1)。

### 5.6 ドライバとポート (M2 への準備)
```rust
pub struct DriverInfo { pub target: SignalId, pub kind: DriverKind /* ContAssign | PortConn | Proc */,
                        pub proc: Option<ProcInstId>, pub span: Span }
```
- エラボで、各ネットのドライバ (連続代入、出力ポート・入力ポートの接続) を集める。変数については、書き込むプロセスの集合を記録する。
- **ネットのドライバが 2 つ以上**あれば、M1 では `UN` 診断 (多重ドライバの解決は M2)。
- **ポート接続** (§23.3.3):
  - **ポートコラプス**: 実引数が単純な名前 (選択・連結・階層名でない親の変数・ネット) で、子のポートが単純なポートで、**入力ポートなら子のポートがネット (親の側はネットでも変数でもよい)、出力ポートなら親の側がネット (子のポートはネットでも `output reg` の変数でもよい)**、かつ**幅、2/4 値、配置 (配列の形) が同じ**とき、子のポートの `LocalSigId` が親の `SignalId` を指すように `inst_slots` を作る (別の信号を作らない)。`SignalInfo.aliases` に子の名前を残す (階層名での参照と VCD で使う)。**符号**は両側で違ってよい: 命令は型を持つので、各側の本体は自分の宣言の型で読む (R-22)。統合した信号の種類と初期値 (M1-T14b-fix): 構成員に変数があれば変数 (初期値 X)。そうでなければネットで、コラプスした接続そのもの以外のドライバが構成員のどれかにあれば X、無ければ Z (§6.6、§5.5)。
  - それ以外 (式、幅の違い) は `ProcKind::PortConn` の連続代入を挿入する (入力ポートは親 → 子、出力ポートは子 → 親)。幅の違いは §23.3.3 に従って拡張・切り詰め (警告)。
  - `inout` は M1 では `UN` 診断 (M2)。

### 5.7 MIR の検証器 (`svsim-mir::verify`)
mirgen が作ったすべての MIR に対してテストで走らせる (T14c)。検査項目: 命令の型と幅の整合、ブロック・一時値・automatic・スロットの参照の範囲、関数と `SysArgs` の本体に中断点が無い (§5.2)、`SysArgs` の本体に `Store` (`SubrStatic` 以外の信号へ)・`ScheduleNba`・`Trigger`・`Strobe`・`Monitor` が無い (B-2)、`AutoPlace.up` が env の段数を超えない、`Call` の引数の数と型が `Func.params` と合う。`WaitStatic` は `ContAssign`/`PortConn` の本体だけ、`Return` は `Func` の本体だけ、`Halt` は `Proc` の本体だけ、`Fork.children` の各 `Proc` が `ForkChild` でその `parent` が自分 (N-13)。

---

## 6. ランタイムとインタプリタ (M1b)

### 6.1 時刻と領域
```rust
/// 全体の精度 (全モジュールの精度の最小) を 1 とした時刻。
pub type SimTime = u64;
/// IEEE 1800 §4.4 の領域。M1 で使うのは Active, Inactive, Nba, Postponed。
pub enum Region { Preponed, Active, Inactive, Nba, Observed, Reactive, ReInactive, ReNba, Postponed }
```
- 遅延の値は、そのスコープの timescale の単位で解釈し、精度に丸めてから全体の精度の刻みに変換する (§3.14、§22.7)。丸めは四捨五入 (未検証。[要VCS確認 V-31])。X/Z の遅延は 0 (未検証、V-31)。負の遅延は (符号なしとして解釈するので) 大きな値になる (§9.4.1、未検証)。
- PLI 用の領域 (Pre-Active 等) は M9 (VPI) で足す。列挙子は §4.4 の全部を用意し、M1 で使わないものは空のまま回る。

### 6.2 スケジューラのアルゴリズムと API (§4.5 の参照アルゴリズムに沿う。v2: B-1, B-2, R-4)
```
execute_simulation:
  初期化 (§5.5)
  while 未来の時刻スロットがある、または現在のスロットに事象がある:
    now = 最も早い時刻スロットの時刻。そのスロットの Active・NBA を移す
    Preponed (M1 では空)
    loop:
      while Active・Inactive・NBA のどれかが空でない:
        if Active が空でない:   スレッドを 1 つ取り出し (§6.5)、backend.run_proc で次の中断点まで進め、Suspend を処理する
        elif Inactive が空でない: Inactive を全部 Active に移す
        elif NBA が空でない:     NBA の更新を予約順に全部反映する (書き込みと、起きたスレッドを Active の末尾へ)
      Observed, Reactive, Re-Inactive, Re-NBA (M1 では空。M7/M8 で使う)
      if Active..Re-NBA がすべて空: break
    Postponed (ctx は Postponed モード):
      (1) このスロットで予約された $strobe を予約順に: フレームを確保し backend.run_func(f, inst, frame) で引数を評価、
          FormatSpec で書式化して出力、フレームを返す (§21.2.2)
      (2) $monitor が有効なら同様に評価し、前回の値 ($time/$stime/$realtime を除く) と違えば出力 (§21.2.3)
    now のスロットを捨てる
  $finish が呼ばれたら、その時点で (現在のスロットの残りと Postponed を実行せずに) 終える [要VCS確認 V-22]
```
- **NBA の反映は一括** (v2 で明確化): NBA の更新は予約順にすべて反映してから、起きたスレッドを実行する。v1 の「更新事象として Active に移す」と結果は同じ (Active は空の状態で更新だけが並ぶので、FIFO なら全部の更新が先に処理される) だが、§6.5 の逆順モードでも NBA の順序 (§4.6) を保つためにこう定義する。

```rust
/// 実行の手段。interp (M1) と JIT (M5) が実装する。runtime は MIR の命令の意味を知らない。
pub trait Backend {
    /// スレッド th を、最上位の活性化 (§6.3) の resume から次の中断点まで実行する。
    /// 呼び出し・戻り (Call/Return) は cx.push_call/pop_call で活性化の列を操作しながら backend の中で続ける。
    /// 中断するときは cx.set_resume で再開ブロックを書いてから Suspend を返す。
    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend;
    /// 中断しない関数 (M1 では FuncKind::SysArgs) を、確保済みのフレーム frame の上で最後まで実行する (B-2)。
    /// runtime は Postponed からこれを呼び、結果の一時値 (FuncKind::SysArgs の args) を書式化する。
    /// 呼び出し先の利用者関数の活性化は backend 内部のスタックで扱う (中断しないのでスナップショットに入らない)。
    /// 利用者関数の中の $finish/$stop は FuncOutcome で返す (N-7)。
    fn run_func(&mut self, f: FuncId, inst: InstId, frame: FrameRef, cx: &mut RtCtx<'_>) -> Result<FuncOutcome, RuntimeError>;
}
pub enum FuncOutcome { Done, Finish { verbosity: u8 }, Stop }
pub enum Suspend {
    Delay { ticks: u64 },     // R-14: 0 なら Inactive、>0 なら now+ticks のスロットの Active
    Wait { sens: SensId },    // 動的な待ち合わせ。SensList はスレッドの最上位の活性化の inst で実体に変える
    WaitStatic,               // 連続代入・ポート接続: 静的な感度で起こされるまで眠る (resume は entry)
    Join,                     // Fork: 子は cx.spawn で起動済み。join_pending が 0 になったら Active へ。
                              // 返した時点で 0 (子が 0 個の fork) なら runtime は即座に Active の末尾へ入れる (N-6)
    Done,                     // Halt。fork の子なら親の join_pending を 1 減らす。スレッドとフレームを返す
    Finish { verbosity: u8 }, // $finish(n) (§20.2)
    Stop,                     // $stop (バッチ、§6.4)
    Error(RuntimeError),
}
pub struct RtCtx<'a> {
    design: &'a MirDesign, arena: &'a mut WordArena, frames: &'a mut FrameArena,
    sched: &'a mut SchedState, out: &'a mut dyn OutputSink, mode: CtxMode /* Normal | Postponed */,
}
/// 信号の書き込み先を実体で表したもの。interp が SigPlace (スロット + 選択) を評価して作る。
pub struct ResolvedPlace { pub sig: SignalId, pub off: WordOffset, pub bit_lo: u32, pub width: u32 }
impl RtCtx<'_> {
    // ---- 参照 ----
    pub fn design(&self) -> &MirDesign;
    pub fn now(&self) -> SimTime;
    pub fn slot(&self, inst: InstId, s: LocalSigId) -> SlotEntry;
    pub fn inst_ref(&self, inst: InstId, r: InstRefId) -> InstId;
    pub fn arena(&self) -> &WordArena;                    // 信号の読み出し (書き込みは store/trigger 経由だけ)
    pub fn frames(&self) -> &FrameArena;
    pub fn frames_mut(&mut self) -> &mut FrameArena;      // 一時値・automatic 変数は直接読み書きしてよい (変化事象が無い)
    // ---- 信号 ----
    /// 値が変われば、静的な感度 (ProcInstId 順) → 動的な待ち合わせ (登録順) の順にスレッドを起こす (§6.5 規則 2)。
    /// Postponed モードでは SubrStatic 以外の信号への書き込みを RT エラーにする (書かない)。
    /// SubrStatic への書き込みは値を書くだけで、待ち合わせも静的な感度も起こさない (N-7)。
    pub fn store(&mut self, dst: ResolvedPlace, src: ValueRef<'_>) -> Result<(), RuntimeError>;
    /// delay = 0 なら今のスロットの NBA、> 0 なら now+delay のスロットの NBA に予約する。
    /// Postponed モードでは RT エラー (予約しない)。now+delay が SimTime を溢れたら予約せず RT 警告を 1 回 (N-7, N-14)。
    pub fn schedule_nba(&mut self, dst: ResolvedPlace, src: ValueRef<'_>, delay: u64) -> Result<(), RuntimeError>;
    /// Postponed モードでは RT エラー (起こさない。N-7)。
    pub fn trigger(&mut self, ev: SignalId) -> Result<(), RuntimeError>;
    // ---- スレッドと活性化 (B-1) ----
    pub fn current(&self) -> ThreadId;
    pub fn top(&self, th: ThreadId) -> &Activation;
    pub fn set_resume(&mut self, th: ThreadId, b: BlockId);
    /// 呼び出し: 活性化を積む。深さの上限 (--max-call-depth) を超えたら Err。
    pub fn push_call(&mut self, th: ThreadId, act: Activation) -> Result<(), RuntimeError>;
    /// 戻り: 活性化を降ろして返す (呼び出し側の Call を持つブロックは act.call_block)。
    pub fn pop_call(&mut self, th: ThreadId) -> Activation;
    pub fn alloc_frame(&mut self, layout: &FrameLayout, env: FrameRef) -> Result<FrameRef, RuntimeError>;
    pub fn release_frame(&mut self, f: FrameRef);
    /// fork の子を起動する: env = 親のフレーム (retain)、フレームとスレッドを確保し Active の末尾に入れ、
    /// parent.join_pending += 1。子の順は呼んだ順 (= ソースの順)。
    pub fn spawn(&mut self, parent: ThreadId, child: ProcId, inst: InstId, env: FrameRef) -> Result<ThreadId, RuntimeError>;
    // ---- システムタスク (M1-T23 で outs を追加) ----
    pub fn sys_task(&mut self, id: SysTaskId, inst: InstId, scope: MirScopeId, loc: InstLoc, fmt: Option<FmtId>,
                    args: &[SysArgValue<'_>], outs: &mut [SysOut<'_>]) -> SysOutcome;
    pub fn sys_func(&mut self, id: SysFuncId, inst: InstId, args: &[SysArgValue<'_>], outs: &mut [SysOut<'_>],
                    dst: ValueMut<'_>) -> Result<(), RuntimeError>;
    pub fn names(&self) -> Option<&'a Interner>;        // %m、$printtimescale の名前 (Simulation::set_interner)
    pub fn sources(&self) -> Option<&'a SourceMap>;     // $finish/$stop の位置 (Simulation::set_source_map)
    pub fn strobe(&mut self, f: FuncId, inst: InstId);    // 今のスロットの Postponed に予約
    pub fn monitor(&mut self, f: FuncId, inst: InstId);   // 有効な $monitor を置き換える (§6.4)
    // ---- 資源 ----
    pub fn consume_fuel(&mut self, n: u64) -> Result<(), RuntimeError>;
}
pub struct Simulation<B: Backend> { /* design, arena, frames, sched, backend, out, opts */ }
impl<B: Backend> Simulation<B> {
    pub fn new(design: Arc<MirDesign>, backend: B, opts: SimOptions, out: Box<dyn OutputSink>) -> Self;
    pub fn run(&mut self) -> SimResult;                 // 終了理由、終了時刻、終了コード
    pub fn run_until(&mut self, t: SimTime) -> SimResult;
    pub fn snapshot(&self) -> SimSnapshot;              // WordArena + FrameArena + SchedState の複製
    pub fn restore(&mut self, s: &SimSnapshot);
}
pub struct SimOptions { pub sched_order: SchedOrder /* Fifo | Reverse、§6.5 */, pub fuel: u64, pub max_delta: u64,
                        pub max_call_depth: u32, pub max_frame_words: u64, pub max_time: Option<SimTime> }
```
- **`max_delta` の 2 つの用途** (M1-T28): (1) 同じ時刻のデルタの回数 (N-14、§6.6) と、(2) 1 つのスレッドが同じ Active 領域の区切りの中で再実行される回数 (§6.3「Active 領域の中の再実行」) の両方の上限。どちらも上限ちょうどまで許し、+1 で `RT0002` (Q-7)。(2) は `RuntimeError::ActiveLimit { time, limit }` (コードは (1) の `DeltaLimit` と同じ `RT0002`、文言だけ違う)。
- **値の型** (N-19。中身は T13 が決めて §6.2 の API とともに固定する): `ValueRef<'a> { ty: VType, words: &'a [u64] }`、`ValueMut<'a> { ty: VType, words: &'a mut [u64] }` は M0 のプレーン分離の配置のまま (4 値は aval/bval の 2 プレーン、2 値は 1 プレーン、実数は 1 ワード)。アリーナ上かフレーム上かは区別しない (呼ぶ側がスライスを渡す)。`SysArgValue<'a>` は `Value(ValueRef)` / `Str(&[u8])` (文字列リテラル) / `Scope { inst: InstId, scope: MirScopeId }` (スコープの引数。backend がインスタンスの参照を解決する。M1-T24) / `Sig { inst: InstId, sig: SignalId }` (信号の引数。`inst` は名前を引くインスタンス。M1-T24) / `Empty` (`$display(a,,b)` の空の引数) / `Out(usize)` (書き戻しの引数。`outs` の番号) / `Mem(SignalId)` (メモリ全体)。**書き戻しの引数** (M1-T23): backend は書き込み先の今の値を作業領域に読み、`SysOut { value: ValueMut, written: bool }` にして `outs` で渡す。runtime は書いたら `written = true` にし、backend は呼び出しの後で `written` のものだけを書き込み先に書き戻す (信号なら `store` と同じ意味。結果の `dst` より先)。メモリの引数は runtime が `store` で要素を書く。**名前とソースの表** (M1-T23): `Simulation::set_interner(Arc<Interner>)`/`set_source_map(Arc<SourceMap>)` で与える (表示にだけ使い、スナップショット・内容ハッシュに入らない)。与えなければ `sym#<番号>`、`file#<番号>@<バイト位置>`。`SysOutcome` は `Continue` / `Finish { verbosity }` / `Stop` / `Error(RuntimeError)`。
- **Postponed での利用者関数の副作用** (N-7): 合成関数 (`SysArgs`) の本体の禁止事項は検証器 (§5.7) が見るが、そこから呼んだ利用者関数の中の NBA・`->ev` は実行時に到達しうる。上記のとおり `schedule_nba`/`trigger` は Postponed で `RT` エラーを返し、`$finish`/`$stop` は `FuncOutcome` で runtime に伝わる (runtime はそのスロットの残りの Postponed の処理をせずに終える。V-22 と同じ扱い)。
- **システムタスクの委譲先** (N-9): `RtCtx::sys_task`/`sys_func`/`strobe`/`monitor` と Postponed の手順は、`svsim-runtime::systask` (T16 の担当) の関数に委譲する。委譲先のシグネチャ (`systask::run_postponed` 等) は `RtCtx`・`MirDesign` の型が決まった後でないと書けないので、T1 ではなく **T13 が `systask/mod.rs` にスタブとして確定**させ、T16 が中身を書く。
- **VCD のフック** (N-10): `store` と NBA の反映で変化した信号を記録する dirty リスト (VCD が有効なときだけ記録し、無効なら費用 0) と、Postponed の最後に VCD を呼ぶフックは T13 が作る。T17 はそれを使うだけ。`$dumpvars` 等 (T16) は `vcd.rs` (T1 のスタブ、T17 の中身) の関数を呼ぶ。
**責任の分担** (R-4 の 3):
| 持ち物 | runtime (`SchedState`/`FrameArena`) | backend (interp/JIT) |
|---|---|---|
| スレッドの生成・終了、ID の割り当て | ○ (`spawn`、`Done` の処理) | `Fork` で `spawn` を呼ぶ |
| 活性化の列 (再開位置) | ○ (データを持つ) | `Call`/`Return` で `push_call`/`pop_call` を呼ぶ |
| フレームの確保・解放・参照数 | ○ | 呼び出し・戻りで `alloc_frame`/`release_frame` を呼ぶ |
| join のカウンタ | ○ (`spawn` で増やし、子の `Done` で減らす) | — |
| 待ち合わせの登録・起動 | ○ (`Suspend::Wait` を受けて登録、`store` で起動) | `WaitEvent` で `Suspend::Wait` を返す |
| 命令の意味、引数の受け渡し、`ResolvedPlace` の計算 | — | ○ |
| `$strobe`/`$monitor` の引数の評価 | 時期を決めて `run_func` を呼ぶ、書式化 | `run_func` で合成関数を実行 |

### 6.3 スケジューラの状態 (`SchedState`。v2: B-1、R-2)
```rust
define_index!(pub struct ThreadId;);
#[derive(Clone)]
pub struct Activation {
    pub code: CodeRef, pub inst: InstId, pub frame: FrameRef,
    pub resume: BlockId,
    pub call_block: Option<BlockId>,   // 呼び出し側の Call 終端を持つブロック (戻るときに ret/outs/next を引く)
}
#[derive(Clone)]
pub struct Thread {
    pub stack: Vec<Activation>,        // [0] はプロセス本体か fork の子。以降はサブルーチンの呼び出し
    pub parent: Option<ThreadId>,      // fork の子なら親
    pub join_pending: u32,             // Fork で起動して、まだ終わっていない子の数
    pub registered: Vec<SignalId>,     // 今の待ち合わせで登録した信号 (R-2)。世代は Thread ではなく ID の枠 (gens) に持つ (N-1)
    pub permanent: bool,               // プロセス本体のスレッド (initial 以外は終わらない)
}
#[derive(Clone)]
pub struct SchedState {
    now: SimTime, seq: u64, order: SchedOrder,
    active: VecDeque<ThreadId>, inactive: Vec<ThreadId>,
    nba: Vec<NbaUpdate>, nba_values: Vec<u64>,          // 値はワード列にコピー (ポインタを持たない)
    future: BTreeMap<SimTime, TimeSlot>,                 // TimeSlot { active: Vec<ThreadId>, nba: Vec<NbaUpdate>, values } (M1。時間ホイールは M5)
    threads: IndexVec<ThreadId, Option<Thread>>, free_threads: Vec<ThreadId>,  // 空きの ID は LIFO で再利用 (決定的)
    gens: IndexVec<ThreadId, u64>,   // 待ち合わせの世代。ID の枠ごとに持ち、ID を再利用しても戻さない。単調増加の u64 (N-1)
    proc_threads: IndexVec<ProcInstId, Option<ThreadId>>, // 終わったスレッド (initial) は None (N-6)
    waits: IndexVec<SignalId, WaitList>,
    queued: Vec<bool>,                                   // ThreadId ごと: 同じスレッドを Active に二重に入れない
    postponed: Vec<(FuncId, InstId)>,                    // このスロットの $strobe (予約順)
    monitor: Option<MonitorState>,                       // (FuncId, InstId)、前回の値のワード列、on/off
    delta: u64,
    phase: u64,                                          // Active 領域の区切りの番号 (スロットの開始とデルタごとに +1。M1-T28)
    reruns: IndexVec<ThreadId, (u64, u64)>,              // (最後に実行した区切りの番号, その区切りの中の再実行の回数) (M1-T28)
}
#[derive(Clone)] pub struct WaitList { entries: Vec<WaitEntry>, dead: u32 }
#[derive(Clone)] pub struct WaitEntry { th: ThreadId, gen: u64, edge: EdgeFilter }
```
- **スレッド**: プロセス本体のスレッドは時刻 0 に `proc_insts` の順に作る。fork の子は `spawn` で作り、`Done` で ID とフレームを返す。`initial` のスレッドが終わったら `proc_threads` を `None` にする (静的な感度で起こすのは終わらない連続代入・ポート接続のスレッドだけ。N-6)。待ち合わせ・キューの要素はすべて `ThreadId` (B-1)。
- **待ち合わせ** (R-2): `Suspend::Wait { sens }` を受けたら、`SensList` の各項目を最上位の活性化の `inst` で実体の信号に変えて、その信号の `WaitList` の末尾に `(th, gens[th], edge)` を足し、`registered` に記録する。信号が (edge の条件を満たして) 変化したら、世代が一致する登録のスレッドを登録順に起こし、`gens[th]` を 1 増やし、`registered` の各信号の `dead` を 1 増やして `registered` を空にする (他の信号の登録は世代の不一致で無効になる)。
  - **世代は ID の枠に持つ** (N-1): `gens` は `threads` と別の表で、スレッドが `Done` になって ID を返しても値を戻さず、同じ ID で作り直したスレッドは続きの値から使う。`Done` のときも `gens[th]` を 1 増やし、`registered` の各信号の `dead` を増やす。これで、終わったスレッドの古い登録が同じ ID の新しいスレッドを起こすことはない。`u64` なので一周しない (毎ナノ秒 1 回起きても 500 年以上)。v2 の `Thread.wait_gen: u32` は削除した。B-4 に「`@(a or b)` で `a` で起きて終わった fork の子の ID を再利用したスレッドが、`b` の変化で起きない」を入れる。
  - **詰め直し**: 登録を足すとき、または走査するときに `dead * 2 > entries.len()` かつ `entries.len() >= 8` なら、無効な登録を順序を保って取り除く (`retain`。`swap_remove` は使わない)。これで各リストの長さは「有効な登録の 2 倍 + 8」以下に保たれる。決定的。B-4 に「`always @(a or b)` で `a` だけが 10^5 回変化しても `b` のリストの長さが一定以下」を入れる。
- **静的な感度**: `static_sens[sig]` の `ProcInstId` のスレッドを、まだ入っていなければ Active に入れる (`queued`)。起きたら `entry` から再実行する。
- **Active 領域の中の再実行の上限** (M1-T28): 2 つの `always @*` が共有する変数 (ループ変数等) を書き合うと、互いを Active 領域の中で起こし続け、Inactive・NBA を経ないのでデルタ (N-14) が増えず `--max-delta` で止まらない (ivtest br1000。規格どおりなら止まらない設計で、§9.4.2.2 により `@*` は読んだ変数を全部含む)。これを次の数え方で止める。
  - **区切り**: スロットの開始、または直前のデルタ (Inactive を移した・NBA を反映した) から次のデルタまでの Active 領域。`phase` はスロットの開始とデルタごとに 1 増える。
  - **再実行**: Active から取り出したスレッドを `run_proc` に渡す前に、`reruns[th].0 == phase` (同じ区切りで既に実行した) なら `reruns[th].1` を 1 増やし、違えば `(phase, 0)` にする。`reruns[th].1 > max_delta` なら `RT0002` (`RuntimeError::ActiveLimit`)。ID を再利用したスレッドは `(0, 0)` から数える。
  - **上限は `--max-delta` と同じ値** (既定 10^6)。根拠: (a) 「同じ時刻の中の 0 遅延の繰り返し」という同じ種類の暴走を 1 つのつまみで制御する。デルタの上限と同じく上限ちょうどまで許し +1 でエラー (Q-7)。(b) 正しい設計で 1 つのスレッドが 1 つの区切りの中で再実行されるのは、組み合わせ回路の伝搬の段数 (グリッチ) や 0 遅延のハンドシェイク・fork-join の回数ぶんで、10^6 よりずっと小さい。(c) 回数はスレッドごとなので、プロセスの数が多い設計 (ゲートレベル等) で 1 つの区切りの実行の合計が 10^6 を超えても誤検出しない。(d) br1000 の形 (1 回の実行が数十命令) は燃料 (コーパスの `SIM_FUEL` 10^8) より先にこの上限で止まる (リリースビルドで約 7 秒、2×10^6 回の実行)。
  - **決定的**: 数えるのはスレッドの ID と区切りの番号だけで、時刻・取り出し方 (§6.5 規則 7) が同じなら同じ箇所で止まる。費用は実行 1 回ごとに表の 1 要素の比較と加算だけで、時刻・デルタごとに表を消さない (区切りの番号で古い値を無効にする)。スナップショットに含まれる。
  - 1 つのスレッドが中断せずに回り続けるループ (`always begin x = ~x; end`) は再実行ではないので、従来どおり燃料で止まる。
- **代入内遅延の NBA** (`a <= #d b`) は `future[now+d].nba` に入れ、そのスロットの NBA 領域で反映する。
- **`$random` の seed** (引数が無い場合の内部 seed) はアリーナの隠し変数。`$monitor` の状態は `MonitorState` (ワード列) に持つ。
- **すべて添字とワード列だけ**で、`Clone` を実装する。M4 はこれを `FrameArena`、`WordArena` と合わせて直列化してディスクに保存できる。

### 6.4 システムタスク (`svsim-runtime::systask`)
- **書式は MIR を作る時点で解析する** (書式文字列が定数の場合)。`FormatSpec` (文字列片と変換指定 `%5d` 等の列) と書式文字列の解析関数 `parse_format` は **svsim-mir** に置く (R-4。sema が引数の数・種類の誤りを `SM` 診断にするためにも使う)。runtime は書式化 (値 → バイト列) だけを実装する。定数でない書式 (変数に入れた書式) は実行時に `svsim_mir::fmt::parse_format` で解析する。
- 数値の書式は `svsim_logic::fmt::format_int` (M0 §3.9 の規則)。`%e %f %g` は C の `printf` と同じ結果を出す自前の実装 (Rust の `format!` は `%g` と指数の表記が C と違うため)。`%t` は `$timeformat` の設定 (§20.4.2: 既定は単位 = 全体の精度、小数 0 桁、接尾辞なし、最小幅 20、未検証。[要VCS確認 V-20])。`%m` はスコープの階層名 (§21.2.1.6。インスタンスの階層名 + 特殊化の中の相対スコープ、§5.1)。`%s` は 8 ビットずつの文字 (先頭の 0 のバイトの扱いは [要VCS確認 V-34])。`%v` (強度) は M2、`%u %z` は M3。
- 書式なしの引数 (`$display(a, b)`) は、`$display` なら 10 進、`$displayb` なら 2 進 …… で自動幅 (§21.2.1、未検証。[要VCS確認 V-23])。
- **`$strobe`** (§21.2.2、B-2): mirgen が呼び出し箇所ごとに `FuncKind::SysArgs` の関数を合成し、実行時の `Inst::Strobe` が `(FuncId, inst)` を今のスロットの Postponed に予約する。Postponed で `run_func` が引数を評価し、その値で表示する (呼んだ時点ではなく Postponed の値。`$strobe("%d", a+b)` も)。
- **`$monitor`** (§21.2.3、B-2): 有効なものは 1 つだけ (後の呼び出しが置き換える)。毎スロットの Postponed で合成関数を `run_func` で評価し、引数の値 (`$time`、`$stime`、`$realtime` を除く) が前回の表示から変わっていれば表示する。最初の表示は呼んだ時刻のスロット。`$monitoroff`/`$monitoron` は on/off を切り替える ([要VCS確認 V-28])。
- **Postponed での書き込みの禁止** (§4.4.2.9、記憶): Postponed モードの `RtCtx::store` は、合成関数から呼んだ利用者関数の static 変数 (`SubrStatic`) への書き込みだけを許し、それ以外の信号への書き込みは `RT` エラー (書かない) にする。`ScheduleNba`・`Trigger` は検証器 (§5.7) が合成関数の本体で禁止する。
- **`$finish(n)`** (§20.2): n = 0 は何も表示しない、1 (既定) は時刻と位置を表示、2 はさらに統計 (M1 は 1 と同じ)。表示の形式は sv-sim 独自 (`$finish called at <time> (<file>:<line>)`)。差分テストではツール固有の行として除外する (§9.3)。
- **`$stop`** (§20.2): バッチ実行では「停止した」旨を表示して終了する (終了コード 0)。対話モードは M4。[要VCS確認 V-24] (U-4 マネージャ決定)
- **`$random`** (§20.15.1): Annex N の C のコードと同じアルゴリズムを、規格の記述から自前で実装する。**Icarus (GPL) や Verilator (LGPL) のソースを写さない** (ライセンス)。seed 引数は inout の変数で、呼ぶたびに更新する。[要VCS確認 V-21]
- **`$readmemh`/`$readmemb`** (§21.4): 空白・注釈・`@アドレス`・`_`・x/z の数字。開始・終了アドレスの引数。データが範囲より少ない、アドレスが範囲外の場合は警告 ([要VCS確認 V-35])。ファイルが無ければ `RT` エラー (シミュレーションは続ける)。
- **出力** (`OutputSink`): 標準出力 (と `-l` のログファイル)。M6 でパーティション別のバッファに替えられるよう、出力はすべてこのトレイトを通す。

### 6.5 実行順の規則 (決定性)
規格は同じ領域の中の事象の順序を規定しない (§4.7)。決まっているのは §4.6 の 2 点 (begin-end 内の文は順に実行、同じプロセスの NBA は実行した順に反映) だけである。sv-sim は次の規則で**完全に決定的**にする。
1. 時刻 0 に開始するプロセス: (a) 連続代入とポート接続、(b) `initial` と `always` の順で、それぞれインスタンスの前順 (DFS) × モジュール内のソース順 (= `proc_insts` の順)。
2. Active は FIFO。1 回の書き込みで起きるスレッドは、**静的な感度 (連続代入・ポート接続) を `ProcInstId` 順に先**、**動的な待ち合わせを登録順に後**で、末尾に入れる (R-21)。
3. Inactive (`#0` と、実行時に 0 になった `#d`)、未来の時刻スロットの中も、予約した順 (`seq`)。
4. NBA は予約した順に一括で反映する (§4.6 の要求を含む。§6.2)。
5. Postponed は `$strobe` を予約順、その後に `$monitor`。
6. fork の子は `spawn` の順 (ソースの順) で Active の末尾に入る。親は `Join` で中断し、子が全部 `Done` になったら Active の末尾に入る。
7. **逆順モード** `--sched-order=reverse` (R-10、N-4): 競合 (race) の検出用。**挿入は通常順と同じ** (規則 2・3・6 の並びのまま Active の末尾に入れる) で、**Active からの取り出しだけを末尾から (LIFO)** にする。並びを逆にしてから LIFO で取り出すと打ち消し合って通常順に戻る (v2 の誤り) ので、並びは逆にしない。これで、1 回の書き込みで起きたスレッドどうしも、Inactive から移したスレッドどうしも、通常順と逆の順で実行される (実装は `SchedState` の取り出し 1 か所)。**NBA の反映順 (規則 4) と begin-end の中の順は変えない** (§4.6 は守る)。§4.7 の範囲の別の決定的な順序なので、競合の無い設計なら出力は通常順と同じになる。差分テストは全設計を両方の順で実行し、出力が同じことを確かめる (§9.3、B-5)。`--sched-order=shuffle:<seed>` (同じ領域の中を決定的な乱数で並べ替える) は任意 (余裕があれば T13)。

この順序は Icarus と一致するとは限らない。差分テストの設計は**競合のないもの**にし (§9.2)、逆順モードで機械的に検査する。M6 では、この規則をパーティションの番号を含むキーに一般化し、シングルスレッドでも同じキーで実行する。

### 6.6 インタプリタ (`svsim-interp`)
```rust
pub struct Interp { scratch: Scratch, func_stack: Vec<Activation> /* run_func 用。容量は使い回す */ }
impl Backend for Interp {
    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend;
    fn run_func(&mut self, f: FuncId, inst: InstId, frame: FrameRef, cx: &mut RtCtx<'_>) -> Result<FuncOutcome, RuntimeError>; // §6.2 と同じ (N-7)
}
```
- MIR のブロックを順に実行する (MIR 自体が線形の命令列なので、別のバイトコードには変換しない)。
- **Rust の再帰を使わない** (R-7): 実行はスレッドの最上位の活性化を見るループで、`Call` は「引数を評価 → フレームを確保 → 引数を書く → `push_call` → 呼び出し先の entry へ」、`Return` は「戻り値・output を `call_block` の `Call` の `ret`/`outs` に書く → `release_frame` → `pop_call` → `next` へ」。最下段の活性化の `Halt` で `Suspend::Done`。`run_func` では活性化を `func_stack` に積む (中断しないので `SchedState` に置かない)。
- 幅 ≤ 64 は層 1 (`L64` と `_l64` 関数)、幅 > 64 は層 2 のスライスカーネルを、アリーナまたはフレーム上のビューで呼ぶ (`WordArena::disjoint_mut` で dst と src を同時に取る。フレームどうし・アリーナとフレームの組も同様の補助を `FrameArena` に用意する)。
- 燃料 (命令数) を持ち、0 になったら `Suspend::Error(Fuel)` を返す。**同じ時刻のデルタの回数の上限** (`--max-delta`、既定 10^6) も設け、0 遅延の無限ループを `RT` エラーにする (Icarus はこの場合止まらない)。デルタ 1 回 = 同じ時刻のスロットで Inactive または NBA を Active に移した (反映した) 1 回 (N-14。数えるのは runtime)。`now + ticks` が `SimTime` を溢れる遅延 (負の遅延を符号なしとして解釈した場合等、V-31) は、未来のスロットに入れず (その事象は起きない) `RT` 警告を 1 回出す (N-14)。
- インタプリタは状態を持たない (`Scratch` と `func_stack` は作業領域だけ)。スレッドの状態はすべてアリーナ・フレーム・`SchedState` にある。
- 実行時に確保しない (§2.6)。

### 6.7 VCD (`svsim-runtime::vcd`、§21.7)
- `$dumpfile`、`$dumpvars(levels, scope_or_signal...)` (引数なしは全部)、`$dumpon`/`$dumpoff` (オフの間は x を出す、§21.7.1、未検証)、`$dumpall`、`$dumpflush`、`$dumplimit`。
- ヘッダ: `$date` (決定性のため固定文字列か省略。`--vcd-date` で現在時刻)、`$version sv-sim <版>`、`$timescale` (全体の精度)、`$scope module` / `$var` (`wire`/`reg`/`integer`/`real`/`event`/`time`、識別子コードは信号の番号から決定的に作る)、`$upscope`、`$enddefinitions`、`$dumpvars` の初期値。ポートコラプスで統合した信号は、各インスタンスのスコープに別名の `$var` として (同じ識別子コードで) 出す。
- `$var` の種類と範囲 (M1-T24): `SignalInfo.decl` (`VarDecl`) の種類と宣言の範囲で出す (`$var reg 8 ! q [7:0] $end`)。別名は `SignalAlias.decl` (子の宣言。Icarus と同じ)。`decl: None` (手組みの MIR) は推測 (4 値・符号付き 32 ビットの変数は `integer`、他の変数は `reg`、ネットは `wire`、範囲なし)。
- **型から `VarDecl` への写し方** (mirgen が作る。T14b/T14c。M1-T24 レビュー M-2)。Icarus の観察 (設計集の期待 VCD と、観察していないものは Icarus の記憶。下の「要確認」) に合わせ、VCS との違いは [要VCS確認 V-49]:

  | 宣言 | `var_type` | `range` (宣言どおりの `(msb, lsb)`) |
  |---|---|---|
  | `reg [m:l]` / `reg` | `Reg` | `Some((m, l))` / `None` |
  | `wire [m:l]` / `wire`、ネット宣言の代入 (`wire a = b;`) | `Wire` | 同上 |
  | `tri`/`triand`/`trior`/`tri0`/`tri1`/`trireg`/`wand`/`wor`/`supply0`/`supply1` (M1 は多くが `UN`、M2) | 同名の種類 | 同上 |
  | `uwire` (M2) | `Wire` (暫定) | 同上 |
  | `integer` | `Integer` | `Some((31, 0))` (要 Icarus 確認) |
  | `time` | `Time` | `Some((63, 0))` (要 Icarus 確認) |
  | `real` / `realtime` | `Real` / `Realtime` | `None` |
  | `event` | `Event` | `None` |
  | ポート: `input`/`output`/`inout` の暗黙のネット、`output reg` | 子の宣言どおり (`Wire`/`Reg`) | 子の宣言の範囲 |
  | **M3 で使う暫定** (M1 では SV の型は `UN`): `logic`/`bit` | `Reg` | 宣言の範囲 (無ければ `None`) |
  | 同 `byte`/`shortint`/`int`/`longint` | `Integer` | `Some((w-1, 0))` |
  | 同 `enum` | 基底の型の写し方 | 同左 |
  | 同 packed struct/union、packed の多次元 (`[3:0][7:0]`) | `Reg` | 平らにして `Some((W-1, 0))` (W は全体の幅) |
  - **範囲の出し方** (`$var` の側で決める。`VarDecl::range` は宣言どおりの値を持つ): 幅が 2 以上か、左端 (msb) が 0 でないときだけ `[msb:lsb]` を出す。`reg [0:0]` は出さず、`reg [1:1]` は出す (Icarus の観察どおり。[要VCS確認 V-49])。実装は `vcd.rs` の `shown_range`。
  - **ポートコラプスの別名**: `SignalAlias.decl` は子の側の宣言 (例: 親の `wire [7:0] q` と子の `output reg [7:0] q` なら、親のスコープは `wire`、子のスコープは `reg`)。
  - パラメータ (`parameter`) は M1 では信号にしないので `$var parameter` は出さない (Icarus が出すかは要確認)。
  - 写し方の本当の確認は、mirgen ができた後に設計集の VCD の差分テスト (ヘッダを含む) で行う (T14b/T18 の受け入れ)。
- `$dumpvars` の引数 (M1-T24): スコープは `SysArg::Scope(ScopeRef)`、信号は `SysArg::Sig(SigRef)` で、backend が実行しているインスタンスから相手のインスタンスを解決し (`inst_refs`)、`VcdState::dumpvars(design, names, levels, &[DumpTarget])` (`DumpTarget::Scope { inst, scope }` / `Signal { inst, sig }`) を呼ぶ。信号の引数はそのインスタンスでの名前 (宣言または別名) の変数だけを、`levels` に関係なく出す。
- 値: 1 ビットは `0!`、ベクタは `b1010 !` (先頭の 0 は省略してよい、§21.7.2、未検証)、実数は `r1.5 !`。
- **記録の時期**: 各時刻スロットの Postponed で、そのスロットで変化した信号の最終値だけを出す (同じスロット内のグリッチは出さない)。比較は「信号ごとの (時刻、最終値) の列」で行う (§9.3)。
- CLI の `--vcd <file>` は、設計に `$dumpvars` が無くても全信号を出す (デバッグ用)。
- VCD の書き出し状態 (前回値、`$dumpon/off`、ファイルの位置) はスナップショットに入れない。B-9 は標準出力だけを比べる。VCD を含む再実行は M4 で扱う (R-25)。

---

## 7. CLI と driver (M1b で完成)

### 7.1 コマンド
```
svsim run [オプション] <ファイル>... [+plusarg ...]     コンパイルして実行する
svsim preprocess [オプション] <ファイル>... [--trace-includes]   プリプロセスの結果を出す (M1a)
svsim parse [オプション] <ファイル>... [--dump-cst]       構文の検査 (M1a)
svsim elab [オプション] <ファイル>... [--dump-hier]       エラボまで
svsim mir [オプション] <ファイル>... [--dump]             MIR の表示 (テスト・デバッグ用)
オプション (VCS と同じ綴りのもの):
  -f <file> / -F <file>       ファイルリスト (-F はリストのディレクトリからの相対)。入れ子可
  +incdir+<dir>[+<dir>...]    +define+<N>[=<v>][+...]
  -v <file> / -y <dir> / +libext+<ext>[+...]   ライブラリ (未定義のモジュールを探す)
  -top <name> (--top)         -timescale=<u>/<p>     -sverilog (.v も 1800 のキーワード)
  -l <logfile>
独自のオプション:
  --vcd <file>  --vcd-date  --max-delta <n>  --fuel <n>  --frontend-fuel <n>  --diag-format human|json  --jobs <n>
  --max-errors <n> (既定 1000)  --max-call-depth <n> (既定 10000)  --max-frame-words <n> (既定 2^26)
  --sched-order fifo|reverse|shuffle:<seed> (既定 fifo。§6.5 規則 7)  --lint
```
- **燃料** (M1-T18-fix M-3): `--fuel` は `run`/`elab`/`mir` では実行の燃料 (命令数) だけに使う。プリプロセッサ・パーサの燃料は `--frontend-fuel` (無指定はそれぞれの既定値)。`preprocess`/`parse` では、`--frontend-fuel` が無ければ従来どおり `--fuel` もフロントエンドの燃料にする。
- `-v`/`-y`/`+libext+` (VCS のライブラリの探索) は業務の filelist でよく使われるので M1 で入れる。未解決のモジュールの名前から、`-v` のファイル (指定順) の中、次に `-y` のディレクトリの `<名前><libext>` を探す (§4.5 の段階 1。`-v` を常に先に探す [要VCS確認 V-59])。HIR に足すのは要求された名前のモジュール (とそれがさらに要求するもの) だけで、入力ファイルで定義済みの名前はライブラリから取らない (入力が優先。M1-T18-fix M-2)。ライブラリのファイルは入力ファイルの `` `timescale``・マクロを引き継がない (`-timescale=` で単位を与える。[要VCS確認 V-58])。
- **filelist の書き方** (R-18): 行注釈 `//` とブロック注釈 `/* */`、環境変数 `$VAR`・`${VAR}` の展開 (未定義はエラー `DR`)、空白・改行区切り。`#` で始まる行の扱い (暫定: 行注釈) と、`-f` の中の相対パス (ファイル名と `+incdir+`) の基準 (暫定: `-f` はカレントディレクトリ、`-F` は filelist のディレクトリ) は [要VCS確認 V-39]。
- 意味のない VCS のオプション (`-full64`、`-debug_access+all`、`-kdb`、`-lca` 等) は警告して無視する (PLAN §10.4)。それ以外の未知のオプションはエラー (終了コード 2)。
- `+` で始まり上のどれでもない引数は plusarg として `$test$plusargs`/`$value$plusargs` に渡す。
- **フロントエンドのスタック** (N-5): driver はプリプロセス〜パース〜sema〜エラボ〜mirgen を、大きなスタックのスレッド (`std::thread::Builder::stack_size`、既定 256 MiB。仮想メモリの予約なので安い) で実行する。並列パースのワーカーも同じ大きさにする。コーパスの runner も driver の同じ関数を通すので同じ。上限ちょうどの式が debug ビルドで全段を 8 倍以上の余裕で通る大きさを T7 が測って決める。
- **大きな入力** (R-24): driver はファイルを読む前に大きさを確かめ、`SourceFile` の上限 (4 GiB) を超えるものは `DR` 診断にする (panic させない)。
- **診断の総数** (R-31): 全段階のエラー診断が `--max-errors` に達したら、その段階の終わりで打ち切り、件数を 1 行で報告する。

### 7.2 終了コード
| コード | 意味 |
|---|---|
| 0 | 正常終了 (`$finish`、事象が無くなった、バッチの `$stop`) |
| 1 | コンパイルエラー (プリプロセス〜エラボのエラー診断) |
| 2 | 使い方の誤り (オプション、ファイルが無い) |
| 3 | 実行時エラー (燃料切れ、デルタの上限、再帰の上限 等) |
`$finish(n)` の n は表示の詳しさで、終了コードには使わない (§20.2)。

---

## 8. コーパスとの連携

### 8.1 StageRunner の実装 (svsim-corpus → svsim-driver)
| 段階 | runner | 合格の判定 | タスク |
|---|---|---|---|
| Preprocess | driver のプリプロセスを全ファイルに対して実行 | エラー診断が 0 件 | M1-T7 |
| Parse | プリプロセス + パース | エラー診断が 0 件 | M1-T7 |
| Elaborate | + sema、エラボ、MIR 生成 | エラー診断が 0 件 | M1-T18 |
| Simulate | + 実行 (燃料と最大シミュレーション時刻の上限付き) | 実行時エラーが無く、出力の `:assert:` がすべて真 (sv-tests の規約、§8.4) | M1-T18 |
| Compare | (M1 では runner なし = `NotImplemented`) | ivtest のゴールド照合は M2 (Q-4) | — |

- runner は `catch_unwind` で panic を捕まえ、`Fail { category: "panic", .. }` にする (受け入れ基準は panic 0 件)。スタック溢れは `catch_unwind` で捕まらないので、入れ子と再帰の上限 (§3.5, §4.2, §5.4) で起こさないようにする (R-7)。
- 時間切れは燃料で判定し (壁時計を使わない)、`Timeout` にする。結果が実行環境の速さに依存しないので、決定的になる。
- **新しい結果の種類** `StageOutcome::Unsupported { feature: String }`: 最初のエラー診断が `UN` コードのとき。M0 の `NotImplemented` (runner が無い) と区別する。

### 8.2 判定規則: 段階判定と最終判定 (v2: R-1、持ち越し作業)
M0 の `judge` は `target` までの全段階で 1 つの判定を出すので、M1a の時点 (Elaborate の runner が無い) では `target` が Elaborate 以降のケース (sv-tests の大半。`:type:` の既定は `parsing elaboration`) がすべて `Undetermined` になり、Preprocess/Parse の品質を測れない (M1-R R-1)。そこで**段階ごとの判定**を足す。

**段階判定** `stage_verdict(case, s)` (`s` は段階。`target` はケースの最終段階):
| ケース | 段階 s の結果 | 判定 |
|---|---|---|
| `s > target` | — | **対象外** (その段階の分母に入れない) |
| UVM (`Skipped`) | — | 対象外 |
| どれでも | `Unsupported` / `NotImplemented` / `Skipped` / `Timeout`、または前の段階で止まって s を実行していない | `Undetermined` (分母に入る) |
| `should_fail` でない | `Pass` | `AsExpected` |
| `should_fail` でない | `Fail` | `Unexpected` |
| `should_fail`、`s == target` | `Fail` | `AsExpected` |
| `should_fail`、`s == target` | `Pass` | `Unexpected` |
| `should_fail`、`s < target` | `Pass` | `AsExpected` (後の段階で落ちるのが正しい) |
| `should_fail`、`s < target` | `Fail` | **`EarlyFail`** (早すぎる失敗。`AsExpected` に数えない。ケース ID と最初の診断をログに残す) |

- **行の優先順位** (N-8): 表は**上から順に、最初に一致した行**で判定する。したがって UVM の `Skipped` は「対象外」、それ以外の `Skipped` は `Undetermined` (分母に入る)。
- 段階 s の**合格率** = `AsExpected` の件数 / 対象 (`s ≤ target`、UVM 以外) の件数。
- `Verdict` に `EarlyFail` を足す (段階判定だけで使う)。
- `summary.json` に段階別の集計 (`stage_verdicts: { "preprocess": { "as_expected": n, "unexpected": n, "early_fail": n, "undetermined": n, "excluded": n }, "parse": {...}, ... }`) と、ケースごとの段階判定を足す。test-planner が独立に検算できるよう、規則はこの表だけで決まる。

**最終判定** (ケース全体、M0 の `judge` を置き換える):
- `should_fail` のケース: `target` 以前の段階で `Fail` (`UN` 以外のエラー) が出たら `AsExpected`。`Unsupported` で止まったら `Undetermined` (未対応の機能のせいで「正しく失敗した」と数えない)。`target` まで全部 `Pass` なら `Unexpected`。
- `should_fail` でないケース: `target` まで全部 `Pass` なら `AsExpected`、`Fail` なら `Unexpected`、`Unsupported`/`NotImplemented`/`Skipped`/`Timeout` なら `Undetermined`。
- UVM のケース (タグに `uvm` を含む 104 件): UVM のライブラリを取得していないので、Preprocess の前に `Skipped { reason: "uvm library not available" }`。
- `summary.json` に `Unsupported` の機能別の件数を足す (どの未実装機能が多いかを見るため、PLAN §10.1)。
- 受け入れ基準 P-2・S-1 は段階判定で、B-6 は最終判定と段階判定の両方を記録する。

### 8.3 M1 部分集合 (Parse の合格率の分母)
sv-tests は大半が SV の機能のテストで、M1 のパーサの範囲 (Verilog-2005) では読めない。合格率の目標は次の規則で決める部分集合に対して置く。
- **規則** (M1-T31 で (d) を追加。ユーザ決定「S-1 案 A」、2026-12-14): 次の (a)〜(d) のどれにも当たらず、`uvm` タグでないケース。
  - **字句の規則** (a)〜(c): ファイルを 1800-2023 のキーワード表で字句解析し、(a) 1364-2005 に無いキーワード、(b) SV にしか無い演算子・区切り (`++ -- += -= *= /= %= &= |= ^= <<= >>= <<<= >>>= :: '{ ' ( (キャスト) ->> ==? !=? ##` 等)、(c) `'0 '1 'x 'z` のどれかを含む。
  - **構文の規則** (d): (a)〜(c) に当たらないケースを、Parse の runner と同じ設定 (ファイル・incdir・define、§8.1) でプリプロセス + パースし、**最初のエラー (発行順) が SV の構文の `UN0001`** である。「SV の構文の `UN0001`」は、パーサが `SystemVerilog <構文> is not supported yet (...)` の形で出すもの (svsim-syntax の `unsupported_diag(p, "SystemVerilog ...")` 等の呼び出し)。字句だけでは見分けられない 1800 の構文 (名前の無いブロックの中の宣言、終わりのラベル、文のラベル、`@(edge x)`、ストリーミング連結、コンパイル単位の宣言 等) を外すため。
  - (d) で**外さない**もの: 最初のエラーが `PP`/`SY` 等 (Q-1 の chapter-22 の 6 件、Q-2 の 2 件を含む)、`Timeout`、`UN0001` 以外の `UN` (M2 以降の意味の未対応等)、**1364-2005 にある構文の `UN0001`** (UDP、`config`、ライブラリの対応表、選択の付いた階層名。メッセージが `SystemVerilog` で始まらない)。最初のエラーが 1364 の構文の `UN0001` で、後ろに SV の構文があるケースも外さない (発行順で最初のものだけを見る)。
  - (d) は sv-sim 自身のパーサの判定を使う (規則が sv-sim の未対応の範囲と自動で一致する)。循環にならないよう、外したケースは必ず一覧にして、それぞれが 1364-2005 の文法に無い構文であることを下の表で示す。表に無い種類の構文で外れるケースが増えたら (パーサの変更等)、表に行を足し、1364-2005 に無いことを確かめてから一覧をコミットする。
- svsim-corpus に `svsim-corpus subset sv-tests --rule m1 > corpus/subsets/sv-tests-m1.txt` を足し、結果 (ケース ID の一覧。ソースの内容は含まない) をコミットする。`--explain` を付けると、外したケースを `<ID>\t<理由>` の形で出す (理由は `uvm`、`kw:<キーワード>`、`op:<演算子>`、`unbased`、`syntax:<構文>`。M1-T31)。
- **件数** (固定コミット `7274242b…`、M1-T31): 字句の規則だけなら **239 件** (S-1 の分母 154)。構文の規則 (d) で **17 件**を外して **222 件** (`target` の内訳: Preprocess 85、Parse 12、Elaborate 78、Simulate 47)。**S-1 の分母は 137 件 (うち `should_fail` 14 件)、90% は 124 件**。外れた 17 件はすべて `target ≥ Parse` (Elaborate 6、Simulate 11) で、M1-TR で S-1 の分母の中の `Undetermined` (パーサの `UN0001`) だったものと一致する。
- **構文の規則で外れたケースと、1364-2005 に無いことの根拠** (`subset --explain` の `syntax:` の行。1364-2005 の文法は Annex A):

  | 理由 (`syntax:` の後ろ) | 件数 | ケース | 構文 (1800-2023) | 1364-2005 に無い根拠 |
  |---|---|---|---|---|
  | `SystemVerilog declaration in an unnamed block` | 8 | `chapter-20/20.15--dist_{chi_square,erlang,exponential,normal,poisson,t,uniform}`、`chapter-20/20.9--isunknown` | 名前の無い `begin ... end` の中の宣言 (`integer seed = 1234;`、`parameter ...`)。§9.3.1、A.6.3 `seq_block ::= begin [ : block_identifier ] { block_item_declaration } { statement_or_null } end` | A.6.3 `seq_block ::= begin [ : block_identifier { block_item_declaration } ] { statement } end`: 宣言は名前付きのブロックの中だけ |
  | `` SystemVerilog end label `: name` `` | 2 | `chapter-13/13.3--task-label` (`endtask : mytask`)、`chapter-23/23.2--module-label` (`endmodule : top`) | 終わりのラベル。§13.3 (A.2.7 `endtask [ : task_identifier ]`)、§23.2.1 (A.1.2 `endmodule [ : module_identifier ]`) | A.2.7 `task_declaration` は `endtask` で終わる、A.1.2 `module_declaration` は `endmodule` で終わる (ラベルなし) |
  | `SystemVerilog block end label` | 2 | `chapter-9/9.3.4--block_names_par` (`fork: name ... join: name`)、`9.3.4--block_names_seq` (`begin: name ... end: name`) | ブロックの終わりのラベル。§9.3.4、A.6.3 `end [ : block_identifier ]`、`join_keyword [ : block_identifier ]` | A.6.3 `seq_block`/`par_block` は `end`/`join` で終わる (ラベルなし) |
  | `SystemVerilog statement label` | 2 | `chapter-9/9.3.5--statement_labels_par` (`name: fork`)、`9.3.5--statement_labels_seq` (`name: begin`) | 文のラベル。§9.3.5、A.6.4 `statement ::= [ block_identifier : ] { attribute_instance } statement_item` | A.6.4 `statement ::= { attribute_instance } ...` (ラベルなし) |
  | `` SystemVerilog `edge` event `` | 1 | `chapter-9/9.4.2--event_control_edge` (`@(edge clk)`) | 事象の式の `edge`。§9.4.2、A.7.4 `edge_identifier ::= posedge \| negedge \| edge`、A.6.5 `event_expression ::= [ edge_identifier ] expression [ iff expression ] ...` | A.6.5 `event_expression ::= expression \| posedge expression \| negedge expression \| ...`。`edge` は specify のタイミング検査 (A.7.5.3 `edge_control_specifier`) だけ |
  | `SystemVerilog streaming concatenation` | 1 | `chapter-11/simple/11.4.14.3--simple_unpack_stream-sim` (`{<<2 {a, b, c}}`) | ストリーミング連結。§11.4.14、A.8.1 `streaming_concatenation` | A.8.1 `concatenation ::= { expression { , expression } }`、`multiple_concatenation ::= { constant_expression concatenation }`。`{` の直後に `<<` は書けない |
  | `SystemVerilog compilation-unit declaration` | 1 | `generic/number/number_test_0` (モジュールの外の `parameter foo = 0;`) | コンパイル単位の宣言。§3.12.1、A.1.2 `description ::= ... \| package_item` | A.1.2 `description ::= module_declaration \| udp_declaration \| config_declaration` (モジュールの外に宣言は書けない) |

- 履歴: 計画時の簡易な方法で約 235 件、M1-R のレビュアの独立スクリプトで 239 件、再レビュー (M1-R2) の簡易スクリプトで 244 件 (うち `target` = Preprocess 86 件)、S-1 の分母の見込み約 158 件 (90% は 143 件) だった。M1-T7 の `subset` (字句の規則) は 239 件・分母 154 件で、M1-TR で S-1 が 129/154 = 83.8% (分母の中に (d) の 17 件が `Undetermined` で残っていた) になったため、M1-T31 で (d) を足した。
- S-1 の分母は、この部分集合のうち `target ≥ Parse` のケース (§8.2 の「対象」)。chapter-22 の大半は `target` が Preprocess なので S-1 の分母から外れ、P-2 で測られる。
- テスト計画エージェントは、この一覧を独立に検算する: 字句の規則は独立のスクリプトで、構文の規則は `subset --explain` の `syntax:` の行と上の表 (パーサの SV の構文の `UN0001` の一覧、外れたファイルの構文の目視) で (test-plan.md 付録 B)。

### 8.4 sv-tests の `:assert:` 規約
sv-tests の Simulate の判定は、出力の行の `:assert: (<式>)` を Python の `eval` で評価する (sv-tests の `tools/logparser.py`)。sv-sim は **`eval` を使わず**、小さな評価器で次だけを受け付ける (意味は Python と同じ。M1-T18-fix M-1 で実数と文字列を追加):
- 値: `True`/`False`、10 進の整数 (i128 の範囲)、実数のリテラル (`20.0`、`1.`、`.5`、`1e3`。f64)、文字列 (`'...'`、`"..."`。隣り合う文字列は連結)。
- 演算: `== != < <= > >=` (連鎖できる)、`and`/`or`/`not`、単項の `+`/`-`、括弧。
- 比較: 整数と実数は数として比べる (`20 == 20.0` は真)。文字列どうしは `== !=` と辞書順の大小。文字列と数の `==` は偽、`!=` は真、大小比較は評価できない (Python の TypeError)。
- 評価できないもの: 名前・呼び出し・算術、整数の `_` 区切り (`1_000`)、基数付きの整数 (`0x10`)、i128 を超える整数、先頭が 0 の整数。

それ以外の形は `Fail { category: "assert-unparsable" }`。偽は `Fail { category: "assert-failed" }`。出力に `:assert:` の行が 1 つも無いケースは、実行時エラーが無ければ `Pass`。

### 8.5 ivtest (Icarus のテストスイート) の取得と計測 (M1-T20、Q-4: 計測のみ)
- マニフェストに `ivtest` を追加する: `git = "https://github.com/steveicarus/iverilog"`、`rev` は v13_0 のコミット `dfeee909ed9f20b4870dd93423156c0170c0e1ff` (計画時に `git ls-remote` で確認)、`sparse = ["ivtest/"]`。ライセンスは GPL (取得するだけでリポジトリに取り込まないので CLAUDE.md §3 に反しない。U-8 マネージャ決定。T20 で `ivtest/COPYING` を確認して記入する)。
- アダプタ `kind = "ivtest"`: `regress-vlg.list` を読む。行の形は `<名前> <種類>[,<iverilog の追加引数>] <ディレクトリ> [<ゴールド>]`。種類は `normal` (`target = Simulate`)、`CE` (コンパイルエラーが期待: `should_fail`、`target = Elaborate`)、`CO` (コンパイルだけ: `target = Elaborate`)、`RE` (実行時エラーが期待: `should_fail`、`target = Simulate`)。固定コミットでは `normal` 1456 件、`CE` 218 件 (計画時の集計)。
- `-g2005-sv` 等の追加引数を持つケースは SV のテストなので、M1 では `Skipped`。
- **M1 は取得と、Preprocess〜Simulate の計測だけ**。Simulate の合格は「実行時エラーが無い」だけで判定し、ゴールドとの照合 (Compare 段階) と `PASSED` の検査は M2 で入れる (Q-4)。合格率の目標も M2 (PLAN §11)。

### 8.6 持ち越し作業の扱い
| 項目 (STATUS) | M1 での扱い | タスク |
|---|---|---|
| パス検査を OS 非依存に (`\` と `:` を常に拒否、Windows 形式のテスト 4 件)、空白だけの `:files:` に警告、結合パスの正規化 | やる | M1-T21 |
| runner でファイルを開くときのシンボリックリンクの検査 | やる (driver のファイル読み込みに「チェックアウトの外に出ない」検査のフックを付け、コーパスから有効にする) | M1-T21 (検査関数)、M1-T7 (適用) |
| discover の厳格モード (解析エラーで終了コード 1、CI で 1028 件を検査) | やる | M1-T21 |
| `should_fail` の判定規則 | §8.2 の規則に変える | M1-T7 |
| Interner の文字列の二重保持、`u32::MAX` の予約を index と揃える | やる | M1-T22 |
| アリーナのスナップショットに layout 識別子 | M4 に回す (M1 の B-9 は同じ設計の中での復元だけ) | — |
| shift の one_pass テストに 2 値版 | やる | M1-T22 |
| VCS 確認用 SV テスト集 | やる (§11) | M1-T8 |
| `FileOrigin::Include` の見直し、全角文字の表示幅 | やる。`Include { path, from }` は現状のままで足りる (include の連鎖は `from` のファイルをたどる) ことを確認し、doc を直す。表示幅は East Asian Width の簡易表 (自前、依存を足さない) | M1-T22 |
| リテラル幅 > `MAX_WIDTH` の診断 | エラーにする (`SM`) | M1-T11 |
| (M0) `--jobs N` の並列実行、`summary.md`、`--filter` | `--jobs N` と `--filter` をやる (パースが入って全件の実行時間が伸びるため)。`summary.md` は後回し | M1-T21 |

---

## 9. 差分テスト (Icarus)

### 9.1 環境の制約と方針 (U-2 ユーザ決定: ローカルの Icarus は使わない)
- この開発環境には iverilog も verilator も無く、**入れない** (ユーザ決定 2026-12-04)。差分比較は CI (GitHub Actions の ubuntu に apt で iverilog 12.0) だけで行う。
- そこで、**Icarus が手元に無くても回る形**にする。

| 方式 | 内容 | 採否 |
|---|---|---|
| **A. 期待出力をコミットし、CI で Icarus と照合** | 設計集 (`tests/designs/`、自作の小さな設計) の Icarus の出力を `expected.icarus.txt` としてコミットする。sv-sim の差分テストは期待出力と比べるだけなので、Icarus は要らない。CI の `icarus-golden` ジョブが全設計の期待出力を作り直して、コミットされたものと一致することを検査する | **採用 (基本)** |
| **A'. 設計集の作成用の手動ジョブ** (R-10) | `workflow_dispatch` の `icarus-designs` ジョブ: 入力 (ブランチ、設計名の絞り込み) を受け、指定の設計を Icarus で実行して、出力・ログ・`iverilog` のエラーを成果物にする。CI を落とさない。設計集を書く間に何度でも回す | **採用** |
| B. ivtest のゴールド (§8.5) | 取得するだけで、Icarus の出力が数百件手に入る | M1 は取得・計測のみ。照合は M2 (Q-4) |
| C. 手元に Icarus を置く | — | **不採用** (U-2) |
| D. Verilator の CI ジョブ | — | **M1 では外す** (Q-4)。`meta.toml` の `verilator` 欄は予約だけ |

**作成ループの運用** (R-10、U-9 マネージャ決定):
1. 設計集を書くエージェント (T9b) が設計を書き、報告する (エージェントは git 操作をしない)。
2. マネージャが作業ブランチにコミット・プッシュし、`gh api` の REST (`POST repos/{owner}/{repo}/actions/workflows/ci.yml/dispatches`) で `icarus-designs` を起動する。成果物は `GET .../actions/runs/{run_id}/artifacts` と `.../artifacts/{id}/zip` で取得する (この環境では gh の GraphQL 系サブコマンドが使えないので REST を使う。手順は T9a が `scripts/difftest/README.md` に書き、マネージャが 1 回試して確認する)。
3. 構文の誤り・Icarus の非対応・出力の誤りを T9b のエージェントに返して直す。期待出力 (`expected.icarus.txt`) は成果物からマネージャがコミットする。
4. M1b で sv-sim が動くようになったら、全設計を通常順と逆順 (`--sched-order=reverse`) で実行し、出力が違う設計は競合があるとみなして T9b の担当 (または同じ条件の別個体) に直させる (§6.5 規則 7)。

### 9.2 設計集 (`tests/designs/`)
```
tests/designs/<name>/
  top.v (と他の .v)         自作の設計とテストベンチ (Verilog-2005 の範囲。競合なし)
  meta.toml                 top、引数、known_diff = ["V-8"] 等 (verilator は予約欄。known_diff の ID の形は §9.3)
  expected.icarus.txt       Icarus 12.0 の出力 (CI の成果物から取り込む)
  expected.vcd.icarus       (VCD を比べる設計だけ)
  expected.svsim.txt        (known_diff がある場合だけ。sv-sim の期待出力。差の理由は meta.toml の known_diff_reason)
  README.md (tests/designs 直下)  known_diff・order_dependent・終了コードの規則と、登録済みの既知の差の一覧
```
- 最低 30 本 (受け入れ基準 DT-1/B-1)。カバーする内容: カウンタ (同期・非同期リセット、ロード付き)、同期 FIFO (メモリ配列、full/empty)、シフトレジスタ、LFSR、ALU (`case`)、優先エンコーダ (`casez`/`casex`)、FSM、`$readmemh` のメモリ、タスクでバスを駆動するテストベンチ、ブロッキングとノンブロッキングの使い分け (スワップ)、`#0`、実行時に 0 になる `#d` (R-14)、代入内遅延、名前付きイベント、`wait`、`@(a + b)` と `@(posedge a[i])` (B-2)、`fork`/`join`、`$monitor`/`$strobe` (引数が式のもの)、全表示書式と幅指定、実数演算と `%f %e %g` と `(i/j)+2.0` (R-13)、timescale の組み合わせと `%t`/`$timeformat`、パラメータの上書きと位置・名前のポート接続、ポート幅の不一致、下向きの階層参照と階層名でのタスク呼び出し、X の伝搬 (未初期化、`if`/`case` の X、`?:` の条件 X)、符号付き演算、シフト、範囲外の部分選択、0 除算、`repeat` の X、`@*` の組合せ回路 (左辺に変数の添字があるもの、R-27)、NBA の左辺の動的な添字 (R-27)、`$random(seed)`、`?:` の選ばれない枝と `&&` の短絡される右辺にある `$random` (N-3)、plusargs、属性付きの RTL (R-6)。
- **B-1 の設計** (M1-R B-1、R-8。必須): (1) `return a + f(n-1);` 形の automatic の再帰関数、(2) 同じ automatic タスク (`repeat (n) @(posedge clk)` と代入内遅延を含む) を 2 つのプロセスから同時に呼ぶ、(3) static のタスクの中の `repeat` の回数と代入内遅延が呼び出しごとに別であること (2 プロセスから時刻をずらして呼ぶ)、(4) automatic タスクの中の `fork`/`join` を 2 プロセスから呼び、子が親の automatic 変数を読み書きする (Q-2。子どうしの同期は信号か名前付きイベントで行い、automatic 変数を `wait`/`@` で待たない: N-2 で M1 は `UN`)、(5) `?:` の条件が X で両方の枝に関数呼び出しがある。
- **設計集は、sv-sim の実装を読まない別の実装エージェントが書く** (M0 の参照モデルと同じ考え方。M1-T9b)。
- **競合の禁止**: 同じ時刻に、同じ変数を複数のプロセスが読み書きする設計を入れない (§6.5)。テストベンチの刺激はクロックの反対のエッジ、または NBA で与える。M1b で逆順モードによって機械的に検査する。

### 9.3 比較と正規化 (`svsim-difftest`)
- 標準出力を行ごとに比べる。比べる前に次の行を除く: Icarus の `VCD info: dumpfile ... opened for output.`、`<file>:<line>: $finish called at <t> (<unit>)`、`... $stop called at ...`、sv-sim の `$finish`/`$stop` の行。
- 終了コードは比べない (Icarus の `vvp -n` と sv-sim で意味が違うため)。
- VCD は、両方を解析して「信号の階層名 → (時刻、その時刻の最終値) の列」にして比べる (識別子コード、ヘッダ、`$dumpvars` の書き方の違いは無視)。
- `known_diff` に ID があれば、`expected.svsim.txt` と比べる (M1-T26 のマネージャ決定)。ID は次のどれかの形に限る (`svsim-difftest` の `meta.rs` が検査する):
  - `V-<番号>`: VCS 確認リスト (§12) の項目 (例 V-7、V-8、V-57)。表は固定せず、`V-` + 1 以上の 10 進数の形なら受ける。
  - `PLAN:<節>`: 計画の決定による差 (例 `PLAN:5.4`)。
  - `ICARUS:<種類>`: Icarus 側の未対応・誤り (例 `ICARUS:SORRY`)。
  `known_diff_reason` (差の理由) は必須。`expected.svsim.txt` は release ビルドの `svsim run ... --sched-order=fifo` の標準出力そのもの (標準エラーは含めない) で、作るときに `expected.icarus.txt` との差が理由で説明できる差だけであることを人が確かめる。sv-sim の出力が `expected.icarus.txt` と一致するようになったら差分テストを失敗にして、`known_diff` を消させる。
- 終了コード: `known_diff` の設計で `meta.toml` に `svsim_exit_code` を書いた場合だけ、fifo の実行の sv-sim の終了コードを比べる (実行時エラーで終わり、出力だけでは検査が弱い設計用)。
- 実行順の依存: 設計側の競合と切り分け済みの設計は、`meta.toml` に `order_dependent = true` と `order_dependent_reason` を書いて、実行順の間の違いを許す (`known_diff` も必須)。その場合も各実行順の出力は `expected.svsim.txt` か `expected.icarus.txt` のどちらかと一致しなければならず、全順序で同じになったら失敗にする。規則の詳細と登録済みの一覧は `tests/designs/README.md`。
- **逆順の検査**: 各設計を `--sched-order=fifo` と `--sched-order=reverse` で実行し、正規化した出力 (と VCD を比べる設計では VCD) が互いに同じであることを確かめる (R-10)。
- 差分テストは `cargo test -p svsim-cli --test diff_designs` で走る (Icarus 不要)。

### 9.4 CI に足すジョブ
| ジョブ | 起動 | 内容 | 失敗時 |
|---|---|---|---|
| `icarus-golden` | push / pull_request | `apt install iverilog` → `scripts/difftest/gen-icarus.sh` で全設計の期待出力を作る → `git diff --exit-code tests/designs` → 成果物として期待出力を上げる。VCS 確認用テスト集 (§11) の V 版も Icarus で実行し、ログを成果物にする (差は落とさない) | CI を落とす |
| `icarus-designs` | `workflow_dispatch` (入力: 設計名の絞り込み) | 指定の設計を Icarus で実行し、出力・ログ・コンパイルエラーを成果物にする (R-10) | 落とさない |
| `corpus-parse` | 定期 + 手動 | sv-tests (と ivtest) を取得し、Preprocess/Parse (M1b 以降は全段階) を実行、`summary.json` を成果物にし、§10 の合格率の下限を検査する。変異テスト (S-5) の 1 万件版もここで回す | 落とす |
- action は M0 と同じくコミット SHA で固定する。apt の版は記録する (`iverilog -V` をログに出す)。
- `verilator-diff` は M1 では作らない (Q-4)。

---

## 10. 受け入れ基準

### 10.1 共通 (M1a と M1b の両方で確認)
- A-1 rustc 1.97.0 で `cargo build/test --workspace --locked`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`、`cargo deny check licenses bans sources` が通る。
- A-2 GitHub Actions の CI (既存ジョブ + §9.4 の `icarus-golden`) が緑。`corpus-parse` の最新の実行が緑。
- A-3 全 crate のルートに `#![forbid(unsafe_code)]`。M1 で追加したコードに `unsafe` が無い。外部依存の追加が無い (`Cargo.lock` の外部 crate の集合が M0 と同じ。workspace の既存の外部 crate を新しい crate が使うのはよい)。
- A-4 診断コードが一意 (§2.7。driver の単体テスト)。全コードに doc コメントがある。

### 10.2 M1a
- **P-1** プリプロセッサの単体テストが §22.3〜§22.14 の各指令にあり (条番号付き)、マクロの引数・既定値・`` ` ` ``・`` `" ``・入れ子・再帰の検出、マクロ本体の中の指令、include の探索順 (§3.2 の 3 段。V-36)・再帰の検出、`` `line``、`` `begin_keywords`` の入れ子、マクロ本体のキーワード化が定義時の表であること (連結の結果だけ使用位置。Q-1、V-37)、`` `ifdef (式)`` の `UN`、`\r\n` と BOM、連結の仮想ファイルが最上位の展開ごとに 1 つであること (R-16) を含む。
- **P-2** sv-tests の Preprocess 段階: 全 1028 件で panic 0、時間切れ 0。UVM の 104 件は `Skipped`。残り 924 件の **Preprocess の段階判定** (§8.2) で `AsExpected` が **97% 以上 (897 件以上)**。chapter-22 の 75 件は、段階判定で `AsExpected` でないものが 3 件以下で、それぞれに理由が test-report に書かれている (`should_fail` で `target` が Elaborate 以降のもの (22.7、22.9 の 5 件) は、Preprocess が `Pass` なら `AsExpected`)。
- **S-1** sv-tests の Parse 段階: 全件で panic 0、時間切れ 0。M1 部分集合 (§8.3) のうち `target ≥ Parse` のケース (M1-T31 の規則 (a)〜(d) で 137 件、うち `should_fail` 14 件。計画時の見込みは約 158 件) の **Parse の段階判定で 90% 以上** (137 件なら 124 件以上) が `AsExpected`。分母の件数、`EarlyFail` の一覧、全体の段階判定の合格率、`Unsupported` の機能別の件数を test-report に記録する (全体には目標なし)。
- **S-2** 構文の単体テスト: §1.3 の「実行」「読んで無視」「構文のみ」の全構文 (属性、min:typ:max、インスタンスの配列、`specparam` を含む。R-6) に、パースの成功例と CST の形 (ノードの種類の木を文字列にしたもの) のゴールドがある。`@(*)`・`@( * )`・`@*` が属性と衝突しないテストがある。
- **S-3** ロスレス: sv-tests の全ファイル (と include されたファイル) で、§3.2 の規則による再構成が元のバイト列と一致する。パースに成功したファイルでは、CST からの再構成も一致する。
- **S-4** エラー回復: 壊れた入力のテスト集 (`;` の欠落、`end` の欠落、不正なトークン、途中で終わるファイル 等、20 件以上) で、診断の位置とコードがゴールドと一致し、回復の後の正しい部分が CST に残る。
- **S-5** 頑健性: sv-tests のファイルを変異させた入力 (トークンの削除・重複・入れ替え、決定的な乱数) で、プリプロセッサとパーサが panic しない (燃料で必ず止まる)。push の CI では 1000 件、`corpus-parse` (定期) では 1 万件以上。
- **S-6** 性能: 生成した 10 万行の Verilog (モジュール 1000 個) のプリプロセス + パースが release で **3 回の中央値 3 秒以内** (CI の ubuntu-latest で計測。実測値を記録する。R-30)。
- **S-7** 深い入れ子 (R-7): 括弧の入れ子 10 万段、`begin` の入れ子 10 万段の入力で、パーサが `SY` 診断を出して正常に終わる (プロセスが落ちない)。`max_nesting` ちょうどの入れ子が 2 MiB のスタックのスレッドで通る。**式の木の深さ** (N-5): 上限 `max_expr_depth` ちょうどの式 (括弧の入れ子と、左結合の連鎖 `a+b+…` の 2 種) を、debug ビルドで driver の API (§7.1 の大きなスタックのスレッド) から `svsim elab`/`mir` 相当の全段に通して正常に終わる。上限を超える連鎖 (10 万項) が `SY` 診断になる。
- **K-1** §8.6 の持ち越し作業 (M1-T21, T22 の範囲) が済んでいる。`svsim-corpus discover sv-tests --strict` が 1028 件で終了コード 0。
- **VC-1** VCS 確認用テスト集 (§11) がそろい、`icarus-golden` ジョブで V 版が Icarus で実行できる (Icarus との差は記録するだけ)。README に VCS での実行手順がある (`$stop` の対話待ちを避ける方法を含む。R-19)。マネージャがユーザに渡せる状態。
- **DT-1** 設計集の基盤: `tests/designs/` に 30 本以上 (§9.2 の B-1 の設計 5 本を含む)、`icarus-golden` ジョブが緑 (期待出力がコミット済みで、作り直したものと一致)。比較器 (`svsim-difftest`) の単体テスト (正規化、VCD の比較) がある。`icarus-designs` ジョブを `gh api` (REST) で起動して成果物を取得する手順が README にあり、マネージャが 1 回成功させている。

### 10.3 M1b
- **B-1** 差分テスト: `tests/designs/` の全設計 (30 本以上) で、sv-sim の出力が期待出力と一致する (`known_diff` は §9.3 の形 (`V-<番号>`・`PLAN:<節>`・`ICARUS:<種類>`) の ID と理由付きのものだけ。M1-T26 で改訂)。VCD を比べる設計 (5 本以上) で、VCD の比較も一致する。§9.2 の B-1 の設計 5 本を含む。
- **B-2** 幅・符号の単体テスト: §11.6.1 の表の全行、§11.8.1 の符号の規則、代入文脈、比較の中の拡張、混在 (M0 §3.5.1)、実数の混在 (§11.8.2 の例外: `(i/j)+2.0`、`a + b*2.0` で a, b が 8 ビット。R-13)、複製の回数 0 (R-32) について、「式 → 各ノードの (幅、符号、2/4 値)」と挿入された変換ノードのゴールドがある。
- **B-3** 定数評価: パラメータ、範囲、定数関数 (呼び出しの深さの上限を含む)、`$clog2` を、`svsim-logic` の結果と比べるテストがある。
- **B-4** スケジューラの単体テスト (モックの Backend、MIR は手で組む): 領域の順序 (Active → Inactive → NBA → Postponed、NBA から Active への戻り)、`#0` と実行時に 0 になる遅延が Inactive に入ること (R-14)、同じ時刻の複数の NBA の順序 (§4.6)、`$monitor`/`$strobe` の時期と Postponed での `run_func` の呼び出し、`$finish` での停止、§6.5 の各規則 (静的 → 動的の順、R-21)、逆順モードで NBA の順序が変わらないこと、待ち合わせのリストの長さの上限 (片方の信号だけが 10^5 回変化、R-2)、`spawn`/`Join`/`Done` による join のカウント、フレームの割り当てが決定的で再利用されること、Postponed での信号への書き込み・NBA・`->ev` が `RT` エラーになること (N-7)、**`@(a or b)` で `a` で起きて終わった fork の子の ID を再利用したスレッドが `b` の変化で起きないこと** (N-1)、**1 回の書き込みで起きる 3 つのスレッドの実行順が fifo と reverse で互いに逆になること** (N-4)、子が 0 個の fork で親が止まらないこと (N-6)、デルタの数え方と `--max-delta` (N-14)、溢れる遅延の事象が起きないこと (N-14)。
- **B-5** 決定性: 全設計を 2 回実行して出力が同じ。終了時の `WordArena`・`FrameArena` の `content_hash` も同じ。`--jobs 1` と `--jobs 4` (並列パース) で出力が同じ。**全設計で `--sched-order=fifo` と `reverse` の出力が同じ** (R-10)。ただし `order_dependent = true` (理由付き、§9.3) の設計は、各順序の出力が `expected.svsim.txt` か `expected.icarus.txt` のどちらかと一致すればよい (設計側の競合を記録する仕組み。M1-T26 で改訂)。
- **B-6** コーパス: sv-tests の Elaborate と Simulate を全件で実行し、panic 0。最終判定と段階判定の合格率、`Unsupported` の機能別の件数を記録する (目標なし。M2 以降で目標を置く)。ivtest の計測結果 (§8.5、Compare なし) も記録する。
- **B-7** 未対応の構文 (§1.3 の「構文のみ」) が、sema/エラボで `UN` 診断になる (panic しない)。各構文に 1 件以上のテスト。
- **B-8** CLI: §7.1 のオプション (`-f`/`-F` の入れ子、filelist の注釈と環境変数 (R-18)、`+incdir+`、`+define+`、`-y`/`-v`/`+libext+`、`-top`、`-timescale=`、`--max-errors`、`--sched-order`、plusargs) と §7.2 の終了コードのテスト。
- **B-9** スナップショット: 設計集のうち 5 本 (fork/join と automatic タスクを含むもの 2 本以上) で、途中の時刻 T でスナップショットを取り、最後まで実行した**標準出力**と、復元して T から再実行した標準出力 (T 以降の部分) が一致する (VCD は比べない。R-25)。
- **B-10** VCS 確認用テスト集の V 版 (§11) を sv-sim で実行し、全行が `MATCH` (sv-sim の暫定の挙動と一致)。
- **B-11** 性能の上限: 100 万サイクルのカウンタ (幅 32) の実行が release で **10 秒以内** (R-12)。実測値を test-report に記録する。可能なら `icarus-designs` で同じ設計の Icarus の実行時間も記録し、比を残す (任意)。
- **B-12** 頑健性 (R-7, R-24): 深さ 10000 を超える automatic の再帰が `RT` エラー (終了コード 3) で終わり、プロセスが落ちない。深さ 9000 の再帰は正常に終わる。`--max-frame-words` を超える確保が `RT` エラーになる。`WordOffset` を溢れる巨大な配列の宣言が `EL` 診断になる。読み込み前の大きさの検査 (4 GiB 超) が `DR` 診断を返す (検査関数の単体テスト)。
- **B-13** MIR の検証器 (§5.7) が、設計集とコーパスで mirgen が作ったすべての MIR に対してエラー 0。

---

## 11. VCS 確認用 SV テスト集 (M1-T8)

### 11.1 目的と形式
決定 U-7 (M0): 規格で決まっていない挙動・実装で分かれる挙動を、ユーザが業務環境の VCS で実行して確認する。M0 の V-1〜V-18 (付録 A の A-1〜A-18) に、M1 で見つかった項目 (§12 の V-19〜V-41) を加える。M1-T32 で、M1 の作業中に決定事項ログ等に増えた V-42〜V-60 と番号の無かった候補 (V-61〜V-78) を加えた (§12)。

```
tests/vcs-check/
  README.md               目的、VCS での実行手順、返してほしいもの
  vcs_check_v.v           Verilog-2005 の範囲の項目 (sv-sim の M1 でも実行できる)
  vcs_check_sv.sv         SV が要る項目 (string, bit, int, ==?, logic 等。sv-sim では M3 から)
  vcs_check_warn.v        コンパイル時の警告を見る項目 (A-18、V-11 の警告)
  vcs_check_stop.v        $stop のバッチでの挙動 (V-24。単独で実行する必要がある)
  vcs_check_nots_a.v / vcs_check_nots_b.v   timescale の有無の混在 (V-19)
  vcs_check_inc/          include の探索順 (V-36) 用の同名ヘッダを置いたディレクトリ
  vcs_check_kw.v / vcs_check_kw.sv   マクロ本体のキーワード化 (V-37) と .sv の扱い (V-25)
  vcs_check_filelist/     filelist の書き方 (V-39) の確認用 filelist
  vcs_check_ce.v          1 実行 1 項目 (+define+VCSCHK_CE<case>)。コンパイルの可否を見る項目など (M1-T32、V-43〜V-78)
  vcs_check_vcd.v         VCD の $var の範囲・名前の無いスコープ (M1-T32、V-49、V-76)
  vcs_check_lib/          -v/-y の探索とマクロ・timescale の引き継ぎ (M1-T32、V-58、V-59)
  provisional.txt         sv-sim の暫定の結果 (機械可読。テスト集の各行の svsim= と同じ)
```
- **自己記述の行形式**: 1 項目 1 行。
  ```
  VCSCHK <項目ID> <V-ID> | got=<実際の表示> | svsim=<sv-sim の暫定> | MATCH または DIFF
  ```
  `got` は `$sformat` (Verilog-2001 から使える) で文字列の変数に書き、`svsim` の文字列と比べて `MATCH`/`DIFF` を同じ行に出す (SV 版は `string` と `$sformatf`)。値そのものも行に残すので、`DIFF` のときに何が違うかがログだけで分かる。
  **`got` の表示** (R-20): 文字列の変数を `%s` で出すと、先頭の 0 のバイトの表示 (V-34 自体が確認項目) に依存する。そこで `got` はテスト集の中の小さなタスクで、先頭の 0 のバイトを飛ばしながら 1 バイトずつ `%c` で出す (長さも `len=<n>` として出す)。`MATCH/DIFF` の判定は文字列の変数どうしの比較のままでよい。
- 先頭に `VCSCHK-BEGIN file=<名前> version=1`、末尾に `VCSCHK-END total=<n> diff=<n>` を出す。
- 時刻が要る項目 (エッジ、`$strobe`、`$monitor`、`%t`) は、項目ごとに 100 単位ずつずらした時刻で実行する (互いに干渉しない)。
- 1 項目は 1 つの `task` (または `initial` の区間) にまとめ、項目 ID のコメントに条番号と M0/M1 の計画の箇所を書く。
- 警告の項目 (`vcs_check_warn.v`) は実行結果ではなくコンパイルのログを見る。README に「どの行に警告が出たか」を返してもらう手順を書く。
- **README の実行手順** (案。ユーザの普段のオプションに合わせて直す、**要ユーザ確認 U-7**):
  ```
  vcs -full64 vcs_check_v.v -R -l v.log                 (Verilog モード)
  vcs -full64 -sverilog vcs_check_sv.sv -R -l sv.log
  vcs -full64 -sverilog vcs_check_v.v -R -l v_sv.log    (同じファイルを SV モードでも)
  vcs -full64 vcs_check_kw.v -R -l kw.log ; vcs -full64 vcs_check_kw.sv -R -l kw_sv.log   (V-25, V-37。.sv を -sverilog なしで)
  vcs -full64 +incdir+vcs_check_inc/inc vcs_check_inc/sub/top_inc.v -R -l inc.log      (V-36)
  vcs -full64 -f vcs_check_filelist/list.f -R -l fl.log                                (V-39)
  vcs -full64 +lint=all vcs_check_warn.v -l warn.log
  vcs -full64 vcs_check_stop.v -R -l stop.log </dev/null ; echo "exit=$?"
  vcs -full64 vcs_check_nots_a.v vcs_check_nots_b.v -R -l nots.log
  ```
  **`$stop` の項目** (R-19、記憶): バッチ (`-R`) で `$stop` に達すると VCS が対話プロンプト (UCLI) で入力を待つことがある。標準入力を `</dev/null` にする方法と、`-ucli -do` で `quit` を与えるスクリプト (README に同梱の `stop.tcl` に `run; quit` 相当を書く) の 2 通りを README に書き、どちらで実行したかも返してもらう。
  返してほしいもの: 各ログの `VCSCHK` の行、`warn.log` の警告の行、`stop.log` の終わりの数行と終了コード、`nots.log`・`inc.log`・`fl.log` のエラー/警告。VCS の版 (`vcs -ID` の版の行だけ)。業務の情報は含めない。
- sv-sim の側: V 版を M1b で、SV 版を M3 で実行し、`provisional.txt` と一致すること (B-10)。VCS の結果が届いたら、`DIFF` の項目ごとにマネージャが「暫定を VCS に合わせるか、`--compat=vcs` に回すか」を判断する (M0 の方針)。

### 11.2 項目の割り振り
| ファイル | 項目 |
|---|---|
| `vcs_check_v.v` | A-1 (V-1。`reg signed` で書き直す)、A-3 (V-3)、A-4 の `$rtoi` 部分 (V-4)、A-7 (V-7、`%-5d` を含む)、A-8 (V-8)、A-10 (V-10。`localparam` と実行時)、A-11 (V-11。`$bits` は SV なので幅は別の方法で見る: 連結に入れて `%b` で表示)、A-12 (V-12)、A-13 (V-13)、A-14 (V-14)、A-15 (V-15)、A-17 (V-17)、V-20〜V-23、V-26〜V-35、V-38 |
| `vcs_check_sv.sv` | A-2 (V-2。`int`)、A-4 の `int` 部分、A-5 (V-5。`string`)、A-6 (V-6。`atoi` 系)、A-9 (V-9。`bit`/`logic`)、A-16 (V-16。`==?`)、A-1/A-3 の `logic` 版 (Verilog 版と同じ結果になるかの確認) |
| `vcs_check_warn.v` | A-18 (V-18)、V-11 の警告、V-25 (`.v` で SV のキーワードを識別子に使う) |
| `vcs_check_kw.v` / `vcs_check_kw.sv` | V-25 (`.sv` を `-sverilog` なしで渡したとき。R-33)、V-37 |
| `vcs_check_inc/` | V-36 |
| `vcs_check_filelist/` | V-39 |
| `vcs_check_stop.v` | V-24 |
| `vcs_check_nots_*.v` | V-19 |
| `vcs_check_v.v` (M1-T32 で追加) | V-11 の v11d、V-20 の v20d、V-42、V-44、V-46 (`t(x, x)`)、V-56、V-57、V-63、V-75 |
| `vcs_check_sv.sv` (M1-T32 で追加) | V-46 (関数の output 引数、s46a) |
| `vcs_check_ce.v` (M1-T32) | V-43、V-45、V-47、V-48、V-50〜V-55、V-60〜V-62、V-64〜V-74、V-77、V-78 (1 実行 1 項目。実行名 `ce<case>`) |
| `vcs_check_vcd.v` (M1-T32) | V-49、V-76 (VCD のヘッダを provisional.txt の種類 `VCD` で照合) |
| `vcs_check_lib/` (M1-T32) | V-58、V-59 (`run_vcs.sh` に `-v`/`-y`/`+libext+` の実行を追加) |

---

## 12. VCS 確認リスト (追加分 V-19〜V-78)
M0 の V-1〜V-18 (M0 plan §11) はそのまま有効。M1 で次を追加する。V-42 以降は M1 の作業中に決定事項ログ (`docs/STATUS.md`)・ivtest の調査 (`ivtest-triage.md` §4)・コードの `[要VCS確認]` から拾ったもの (M1-T32)。番号の無かった候補には V-61〜V-78 を振った。V-42 以降の行の最後の欄は「条番号 (記憶による) / 出典 / テスト集の項目」。暫定の挙動で実装し、テストに `[要VCS確認 V-n]` を付ける。

| ID | 確認する挙動 | 暫定の挙動 (sv-sim) | 他実装の情報 | 本計画の箇所 (V-42 以降は条番号 / 出典 / テスト集の項目) |
|---|---|---|---|---|
| V-19 | `` `timescale`` が無いときの既定の単位・精度。一部のモジュールにだけ `` `timescale`` がある場合 (エラーか警告か) | 1s/1s。混在は警告 | Icarus の既定は 1s/1s | §4.5 |
| V-20 | `$timeformat` を呼ばないときの `%t` の表示 (単位、小数の桁、幅 20)。`%0t` | §6.4 (単位 = 全体の精度、小数 0、幅 20) | — | §6.4 |
| V-21 | `$random(seed)` の系列 (seed = 0, 1, -1 から 5 個)、seed なしの `$random` の最初の 5 個 | Annex N のアルゴリズム | Icarus は規格のアルゴリズムと一致するとされる (未確認) | §6.4 |
| V-22 | `$finish` を呼んだ時刻のスロットで、予約済みの `$strobe`/`$monitor` が表示されるか | 表示しない (すぐ終える) | — | §6.2 |
| V-23 | 書式なしの引数の表示 (`$display(a, " ", b)`、`$display(5)`、`$display('bx)`、`$displayh(a)`) の幅 | 10 進の自動幅 (M0 §3.9 規則 3) | — | §6.4 |
| V-24 | バッチ (`-ucli` なし) での `$stop` の挙動と終了コード | 表示して終了、終了コード 0 | Icarus (`vvp -n`) は終了 | §6.4 |
| V-25 | `-sverilog` なしで `.v` の SV キーワード (`reg logic;`) を識別子に使えるか、`-sverilog` ありの場合。**`-sverilog` なしで `.sv` のファイルを渡したとき SV として扱うか** (`+systemverilogext+` が要るか。R-33) | §3.1 (`.v` は 1364-2005: 使える。`-sverilog` または `.sv`/`.svh`: 1800-2023) | — | §3.1 |
| V-26 | 実数の表示: `%f %e %g` (1e20, 0.1, -0.0, 1.0/3, 1e-7)、`%10.3f`、`%-10.3f`、書式なしの実数の表示、`%d` に実数を渡した場合 | C の printf と同じ。書式なしは `%g` 相当、`%d` は整数に丸める | — | §6.4 |
| V-27 | 変数宣言の初期化子と `initial` の順序 (`reg a = 1; initial $display(a);`) | 初期化子が先 (§6.8) | — | §5.5 |
| V-28 | `$monitor`: 同じ時刻に複数回変化した場合 (1 回だけ表示)、`$monitoroff`/`$monitoron` の直後の表示、`$monitor` を 2 回呼んだ場合 | §6.4。`$monitoron` は値が変わっていなくても、呼んだスロットの Postponed で 1 回表示する (M1-T28: §21.2.3 の「`$monitoron` の呼び出しは、値の変化の有無にかかわらず、呼んだ直後に表示を出す (監視の開始時の値を示すため)」に合わせて暫定を確定。tests/vcs-check の v28a は `mon1 t=405 m=4` を含む) | — | §6.4 |
| V-29 | `case` の式と項目の幅が違う場合の拡張 (符号付きと符号なしの混在)、`case` の項目に X を含む場合 | §4.4 | — | §4.4 |
| V-30 | ポート幅の不一致 (入力・出力ポートで実引数が広い/狭い) の拡張・切り詰めと警告、符号付きのポート | §5.6 (§23.3.3 に従う) | — | §5.6 |
| V-31 | 遅延の丸め (`` `timescale 1ns/100ps`` で `#1.55`)、X/Z の遅延、負の遅延 (`#(-1)`) | 四捨五入、X/Z は 0、負は符号なしとして解釈 | — | §6.1 |
| V-32 | `$time` の丸め (単位 1ns、精度 100ps で 1.6ns のとき) と `$realtime` | `$time` は四捨五入 (§20.3.1、未検証) | — | §6.4 |
| V-33 | `%m` の表示 (名前付きブロック、関数、タスクの中、`generate` は M2) | 階層名を `.` で連結 (`top.u1.blk`) | — | §6.4 |
| V-34 | `%s` の表示: 先頭の 0 のバイト (`reg [8*4:1] s = "ab";` → 空白 2 個か)、X/Z を含むバイト、`%c` に多ビットの値 | 先頭の 0 のバイトは空白、X/Z は 0 とみなす | — | §6.4 |
| V-35 | `$readmemh`: データが範囲より少ない、アドレスが範囲外、x/z の数字、開始 > 終了の範囲 | 足りない分はそのまま (警告)、範囲外は警告して無視、x/z はそのまま | — | §6.4 |
| V-36 | `` `include "f"`` の探索順: カレントディレクトリ、include している側のファイルのディレクトリ、`+incdir+` の順位 (同名のヘッダを 3 か所に置いて、どれが選ばれるか) | (1) カレント (2) includer のディレクトリ (3) `+incdir+` | Icarus は既定で (2) を探さない (`-grelative-include` のときだけ)。規格は「カレント、次に利用者指定」(記憶) | §3.2 |
| V-37 | マクロ本体のトークンのキーワード化: `` `begin_keywords "1364-2005"`` の中で定義したマクロを 1800 の区間で使った場合 (とその逆)。連結で作った綴りの場合 | 定義時の表 (連結の結果だけ使用位置の表)。Q-1 | slang は定義時の字句種別を使う (連結の結果だけ現在の版) | §3.1 |
| V-38 | min:typ:max 式 (`#(1:2:3)`、`(a:b:c)`) の既定の選択。`+mindelays`/`+maxdelays` は M1 では扱わない | typ | — | §3.5, §4.3 |
| V-40 | タスクの output/inout の実引数に動的な添字がある場合 (`t(mem[i])`) の書き戻し先: 呼び出し時の添字か、戻るときの添字か (タスクの中で時間を消費し、その間に `i` が変わる場合) | 呼び出し時の添字 (N-16) | — | §5.2 |
| V-41 | `@(posedge a[i])` で `a` は変わらず `i` だけが変わり、式の値の LSB が 0→1 になった場合に起きるか | 起きる (式の値の変化として扱う。N-17) | — | §5.2 |
| V-39 | filelist: `#` で始まる行 (注釈か)、`-f` の中の相対パス (ファイル名と `+incdir+`) の基準 (カレントか filelist のディレクトリか)、`-F` との違い、環境変数の展開 | `//` と `/* */` は注釈、`#` の行は暫定で注釈、`-f` はカレント基準、`-F` は filelist のディレクトリ基準、`$VAR`/`${VAR}` を展開 | — | §7.1 |
| V-42 | `@(式)` (形 2) で、同じ時刻の中で式の値が変わってすぐ戻った場合 (グリッチ、`a + b` が 1 → 0 → 1) に起きるか | 起きない (既知の差。正しい実装は M3) | — | §9.4.2 / M1-TP Q-10 (2026-12-04) / v42a |
| V-43 | §20.14 の定義済みマクロ `SV_COV_*` があるか (`-sverilog` の有無で)・値、`` `undef``/`` `define`` で変えられるか | どちらのモードでも定義。値は §20.14 の一覧 (記憶)。普通のマクロと同じく変えられる | — | §20.14、§22.5 / M1-T3、M1-T3b (2026-12-04) / e43a、e43b |
| V-44 | `**` の結合 (`2 ** 3 ** 2`)、単項と `**` の強さ (`-2 ** 2`) | 左結合 (64)、単項が強い (4) | — | §11.3.2 (Table 11-2) / M1-T5 (2026-12-04) / v44a |
| V-45 | 内側の波かっこの無い入れ子の複製 `{2{3{a}}}` | 構文エラー (文法は `{2{{3{a}}}}`) | — | §11.4.12.1 / M1-T5 (2026-12-04) / e45a、c45a |
| V-46 | 同じ変数を指す output 引数の書き戻しの順 (`t(x, x)`)、関数の output と戻り値 (`x = f(x, x)`) | 仮引数の順に書き戻し、その後に戻り値 (2、15) | — | §13.3、§13.4 / 2026-12-07 (call.rs) / v46a、s46a |
| V-47 | タスク・関数の本体からモジュールの後で宣言される変数を使う、連続代入で暗黙のネットになる名前をその前で使う | エラー (`SM0002`、R-5 の文言どおり) | VCS/Icarus は通す可能性 | §23.9、§6.10 / 2026-12-07 / e47a、e47b |
| V-48 | `.v` (`-sverilog` なし) のモジュール項目の空の `;` | 警告 (`SY0007`) して受理 | — | 1364-2005 A.1.4、1800 A.1.4 / M1-T6d (2026-12-09) / e48a、c48a |
| V-49 | VCD の `$var` に範囲を出す条件 (`reg [0:0]`、`reg [1:1]`、`integer`、`time`、`real`)、パラメータを出すか | 幅 > 1 か左端 ≠ 0 のときだけ範囲を出す。パラメータは出さない | Icarus の観察に合わせた。Icarus はパラメータを出す (br_gh156) | §21.7.2 / T24 レビュー (2026-12-09) / d49a |
| V-50 | マクロ本体の行コメントが `\` で終わるとき、次の行もマクロ本体になるか | ならない (マクロはコメントの行で終わる) | Icarus は継続する (br_gh435) | §22.5.1 / 2026-12-10、ivtest-triage P-b / e50a |
| V-51 | 2 項の `~&`・`~\|` (`a ~& b`) | 構文エラー | Icarus は受理 | §11.4.8 / 2026-12-10 / e51a、c51a |
| V-52 | 文としての `#4'd5 ;` (括弧の無いサイズ付きの遅延) | 構文エラー (`SY0001`) | — | §9.4.1 (delay_value) / 2026-12-10 / e52a、c52a |
| V-53 | 書式の誤り (引数の不足、知らない変換 `%q`) のコンパイル時の扱いと実行時の表示 | 警告 (`SM0113`) して実行。不足は何も出さず、`%q` はそのまま出して引数を既定の書式で後ろに出す | — | §21.2.1 / 2026-12-10 (診断の既定) / e53a、e53b、c53a、c53b |
| V-54 | 連結の中のサイズなし定数 `{1, a}` | エラー (`SM0117`) | — | §11.4.12 / 2026-12-10 / e54a、c54a |
| V-55 | 幅の違うポート接続 (4 ビットの出力を 8 ビットのネットへ) と親の側の部分への代入の多重ドライバ | ポート接続は接続先全体を駆動する連続代入なので多重ドライバ (M1 は `UN0302`、M2 の解決なら上位は x)。値は NOEXP | — | §23.3.3 / T12 レビュー (2026-12-10) / e55a、c55a |
| V-56 | パラメータの上書きの式の幅 (`#(.P(8'hFF + 8'h01))`、範囲のあるパラメータと型の無いパラメータ) | 範囲があればその型への代入として評価 (256)、無ければ自己決定 (0) | — | §6.20.2、§10.8 / T12 レビュー (2026-12-10) / v56a |
| V-57 | 時刻 0 に連続代入を評価するか、`initial` との順 (関数の呼び出しを記録) | 評価する。既定の順 (fifo) では `initial` より先 (X で 1 回、値が入ってもう 1 回)。時刻 0 の競合なので順に依存 | — | §10.3、§4.? (時刻 0 の順) / T14c (2026-12-11)、M1-TR DT-1 / v57a |
| V-58 | `-v`/`-y` のライブラリのファイルが、先に読んだ入力ファイルのマクロ・`` `timescale`` を引き継ぐか | 引き継がない (`+define+` は効く) | VCS は引き継ぐ (記憶) | §22.5、§22.7 / T18 レビュー (2026-12-11) / l58a、l58b、c58a |
| V-59 | 同じモジュールが `-v` のファイルと `-y` のディレクトリの両方にあるとき、どちらを使うか (コマンドラインの順の影響) | 常に `-v` を先に探す | VCS はコマンドラインの順を混ぜて探す (記憶) | §7.1 (ツールの仕様。規格外) / T18 レビュー (2026-12-11) / l59a、l59b |
| V-60 | 非 ANSI のポート・引数で片方の宣言だけに範囲がある (`input n; wire [7:0] n;`) | 受理して範囲のある側に合わせる | Icarus は既定でエラー (ivtest の `*_vec_fail2/3`) | §23.2.2.1、§13.3 / T27/T28 (2026-12-12) / e60a、c60a |
| V-61 | 単項演算子のすぐ後の単項の縮約 (`~ \|a`、`~ &a`、`~ ^a`) | 受理 (`~(\|a)`) | Icarus はエラー (pr2794144) | §11.4.9、A.8.3 / ivtest-triage S-b / e61a |
| V-62 | 文字列の中の知らないエスケープ (`"\q"`) | `\` を捨てて `q` | — | §5.9.1 / M1-T14a (2026-12-04) / e62a |
| V-63 | 表示系のタスクの空の引数 (`$swrite(s, "a", , "b")`) | 空白 1 つ | — | §21.2.1.1 / M1-T14a (2026-12-04) / v63a |
| V-64 | generate 領域の直下の名前の無い `begin`〜`end` | 受理 (1364-2001 互換。sv-sim の generate は M2 なので sv-sim の照合からは外す) | — | §27.? / 2026-12-06 / e64a、c64a |
| V-65 | 関数の中の非ブロッキング代入、`->` (`-sverilog`) | M1 は未対応 (`UN0217`、M3) | 1364-2005 §10.4.4 は禁止 | §13.4 / 2026-12-07 / e65a、e65b、c65a、c65b |
| V-66 | モジュールの中の `` `timescale`` | 受理し、次のモジュールから効く | Icarus はエラー (no_timescale_in_module) | §22.7 / ivtest-triage P-d / e66a、c66a |
| V-67 | `wire real` (`-sverilog`) | エラー (`SM0023`) | Icarus は受理 (br_gh156) | §6.7.1 / ivtest-triage §4 の候補 / e67a、c67a |
| V-68 | `$itor` に実数を渡す | エラー (`SM0101`) | Icarus は受理 (itor_rtoi) | §20.5 / ivtest-triage M-e / e68a、c68a |
| V-69 | ポートの並びの無いモジュールの中のポート宣言 (`output reg a;`) | エラー (`SM0010`) | Icarus は受理 (module_output_port_var2) | §23.2.2 / ivtest-triage M-g / e69a、c69a |
| V-70 | Annex E の指令 (`` `delay_mode_*`` 等)、Verilog-XL の指令 (`` `suppress_faults`` 等)、`` `protect``/`` `endprotect`` | Annex E は受理して無視。XL の指令と `` `protect`` は未定義のマクロ (`PP0001`) | Icarus は受理 (pr1467825、pr478) | Annex E、§22.5 / ivtest-triage P-c / e70a〜e70c、c70b、c70c |
| V-71 | ポート接続の式の中の宣言されていない名前 (`.r(!r)`) | エラー (`SM0001`。暗黙のネットにしない) | Icarus は受理 (pr1705027) | §6.10 / ivtest-triage M-f / e71a、c71a |
| V-72 | モジュールのインスタンスの括弧の無い `#値` (`m #3 u();`) | エラー (`SM0011`) | Icarus は受理 (z1、z2) | §23.3.2 / ivtest-triage E-a / e72a、c72a |
| V-73 | 関数の引数がモジュールのパラメータと同じ名前で、その範囲にパラメータを使う (`input [w-1:0] w`) | 受理。範囲は外側のパラメータ (参照より後の宣言は無いものとして探す) | Icarus は受理 (br961) | §23.9 / M1-T30 (M-b) / e73a |
| V-74 | `$value$plusargs` の `%h` に `0x` の前置 (`+v74=0xff`) | 受け付けず、`x` で止まって 0 → **M2-T11e で変更**: `x` は `%h` の桁なので `1 00000xff`。変換できない文字があれば変数は `'bx` | — | §21.6 / plusargs.rs (M1) / e74a |
| V-75 | `$printtimescale` が出すスコープの名前 (引数あり・なし) | 階層名。引数なしは `%m` と同じ (呼んだスコープ) | — | §20.4.1 / M1-T24 (systask/mod.rs) / v75a |
| V-76 | SV の名前の無い `begin` の中の変数を VCD のどのスコープに出すか | 名前のある外側のスコープ (SV のこの宣言は M3 なので sv-sim の照合からは外す) | — | §21.7.2 / T17 レビュー (2026-12-07) / d76a |
| V-77 | `.v` を `-sverilog` なしで渡したときの 1800 だけの構文 (方向の無いタスクの引数、出力ポートに変数、`parameter` の無いパラメータのポート、入力ポートの既定値) | すべて受理 (`.v` も 1800 の文法で読む) | Icarus は 1364 のモードでエラー (B-ver の 11 件) | §13.3、§23.3.3.2、A.1.3、§23.2.2.4 / ユーザ判断 (2026-12-14 (3))、ivtest-triage Q-1 / e77a〜e77d |
| V-78 | 暗号化の範囲の外の `` `pragma protect`` (`encoding` だけ、`author`) | 警告 (`PP0029`) して無視 | — | §22.11、§34 / M1-T3、M1-T3b (2026-12-04) / e78a、c78a |

既存の項目への追加 (M1-T32): **V-11** に v11d (32 ビットを超えるサイズなしの符号付きリテラルの幅と符号。M1-T25、2026-12-10)、**V-20** に v20d (`%t` の丸めは 0 から遠い方へ。2026-12-06) を足した。番号を振らなかった候補: 「always にタイミング制御が無い」ときの警告 (ivtest-triage §4) は、`-R` で流すと終わらないので入れていない。M1-T3 のプリプロセッサの推測点 (実引数の展開時期、連結と文字列化の順 等) は具体的な形が決まっていないので入れていない。

既知の Icarus と規格の違い (差分テストの `known_diff`): **V-8** (`?:` の z/z。Icarus は z、sv-sim は規格どおり X。M0 の決定 R-10)。M1 の実装中に見つかったものは、マネージャがこの表に追加する。

---

## 13. タスク分解 (v2: R-4、R-10、R-11 で組み直し)

### 13.1 一覧
規模: S = 〜500 行、M = 500〜1200 行、L = 1200〜2000 行 (テストを除く目安)。「別個体」は sv-sim の該当コードを読まない独立のエージェント。

**M1a**
| ID | 内容 | 変更範囲 | 依存 | 規模 |
|---|---|---|---|---|
| **M1-T1** | workspace の骨組み。新 crate 11 個 (§2.1: syntax, preproc, mir, sema, elab, mirgen, runtime, interp, driver, cli, difftest) の `Cargo.toml` (`[lints] workspace = true`、依存は §2.1 の矢印どおり。workspace の既存の外部 crate は使ってよい、R-29) と `//!` 付きのスタブ。各 crate のモジュールのスタブ (§13.1 の変更範囲の列に出てくるファイルを全部、空の中身で。R-28)。各 crate の `codes.rs` の空の表。**svsim-mir の ID 型 (§5.1 の `define_index!` 全部) と `VType` は実際に定義する** (多くのタスクが先に使うため)。`svsim-runtime` の `systask::run_postponed` 等、波をまたいで呼ばれる関数はシグネチャだけのスタブ。`Cargo.lock` の確定 | ルートの `Cargo.toml` (`workspace.dependencies` に path の行を足すだけ)、`crates/svsim-{syntax,preproc,mir,sema,elab,mirgen,runtime,interp,driver,cli,difftest}/**` (スタブのみ) | なし | S |
| **M1-T2** | 字句解析: `TokenKind`/`Token`/`Trivia`、`Lexer`、キーワード表 (§22.14 の 9 版、Annex B)、数値・文字列・時間リテラル・エスケープ識別子・注釈、`\r\n` と BOM (R-15)。単体テスト (§5 の各条、条番号付き)、ロスレスの往復テスト | `svsim-syntax/src/{token,lexer,keywords,trivia}.rs`、`codes.rs` (LX)、`tests/lexer_*.rs` | T1 | M |
| **M1-T8** (別個体) | VCS 確認用テスト集 (§11)。Verilog/SV のテストファイル、README (R-19 の `$stop` の手順を含む)、`provisional.txt`。M0 付録 A と §12 の全項目 (V-36〜V-39 を含む)。`got` の表示は R-20 の方法。**sv-sim のコードは読まない・書かない** | `tests/vcs-check/**` | T1 (なしでも可) | M |
| **M1-T21** | コーパスの持ち越し作業 (§8.6: パス検査の OS 非依存化と Windows 形式のテスト、シンボリックリンクの検査関数、空白だけの `:files:` の警告、`discover --strict`、`run --jobs N`/`--filter`、`subset` サブコマンドの枠) と CI (`discover --strict` の件数検査) | `crates/svsim-corpus/**`、`.github/workflows/ci.yml` (ステップの追加のみ) | T1 | M |
| **M1-T22** | common の持ち越し作業: Interner の二重保持の解消と `u32::MAX` の予約、`SourceMap::add_line_directive` と `` `line`` を反映した位置の表示、`render_human` の拡張 (複数行の span、マクロ展開の注記、全角の表示幅)、`FileOrigin::Include` の doc、仮想ファイルへの追記 API (R-16: 最上位の展開ごとに 1 つの仮想ファイルへ追記し、行の表を伸ばす)。logic: shift の one_pass テストに 2 値版 | `crates/svsim-common/**`、`crates/svsim-logic/tests/diff_struct.rs` (または該当テスト) | T1 | M |
| **M1-T3** | プリプロセッサ (§3.2): 全指令、マクロ (引数、既定値、連結、文字列化、入れ子、再帰の検出、本体の中の指令)、include (§3.2 の探索順、再帰の検出、`FileOrigin::Include`、`--trace-includes`)、条件 (`` `ifdef (式)`` の `UN`)、キーワード化 (Q-1: 定義時の表、連結の結果だけ使用位置)、`DirectiveStateTable`、展開表、仮想ファイル (R-16)、未定義マクロの診断の抑制 (R-31)、燃料。`svsim preprocess` の出力形式の関数。単体テスト (§22 の条ごと) | `crates/svsim-preproc/**` | T2, T22 | L |
| **M1-T4** | CST とパーサの基盤: `SyntaxTree`、`SyntaxKind` (M1 の全種類を列挙。`Attribute`・`MinTypMax`・`Specparam`・インスタンスの配列を含む)、イベント方式の構築、カーソル・期待・回復・燃料・**入れ子の深さ** (R-7。既定値を 2 MiB スレッドのテストで決める)・ファイルごとのエラーの上限、ロスレスの再構成、CST のゴールド用の木の文字列化。`parser/{expr,types,stmt,module,attr}.rs` と `ast/{expr,stmt,module}.rs` に関数のシグネチャだけのスタブ | `svsim-syntax/src/{cst,syntax_kind,parser/mod}.rs`、`parser/*.rs`・`ast/*.rs` (スタブ)、`tests/cst_*.rs` | T2 | M |
| **M1-T9a** | 差分テストの基盤: `svsim-difftest` (設計集の列挙、`meta.toml`、外部ツールの実行、正規化、VCD の解析と比較、fifo/reverse の比較)、`scripts/difftest/gen-icarus.sh`、CI の `icarus-golden`・`icarus-designs` (`workflow_dispatch`) ジョブ、`scripts/difftest/README.md` (`gh api` REST での起動・成果物の取得手順。R-10)、見本の設計 3 本 | `crates/svsim-difftest/**`、`scripts/difftest/**`、`.github/workflows/ci.yml` (ジョブの追加のみ)、`tests/designs/` (見本 3 本) | T1 | M |
| **M1-T5** | 式・データ型・宣言のパース (Pratt、範囲、連結、呼び出し、リテラルの組み立て、min:typ:max、属性 (`parser/attr.rs`)、`parameter`/`localparam`、ネット・変数の宣言、SV の型キーワードの `UN` 回復)、型付きビュー `ast/expr.rs` | `svsim-syntax/src/parser/{expr,types,attr}.rs`、`src/ast/expr.rs`、`tests/parse_expr*.rs`、`tests/parse_decl*.rs`、`tests/parse_attr*.rs` | T4 | L |
| **M1-T9b** (別個体) | 設計集 30 本以上 (§9.2。B-1 の設計 5 本を含む)。§1.3 の「実行」の範囲だけ、競合なし。マネージャの `icarus-designs` の往復 (§9.1) で直す。**sv-sim のフロントエンド以降のコードは読まない** | `tests/designs/**` (T9a の見本を除く) | T9a | L |
| **M1-T6a** | 文のパース (文、タイミング制御 (`@*`/`@(*)` と属性の区別)、`case`、ループ、`fork`/`join`、代入内遅延)、型付きビュー `ast/stmt.rs` | `svsim-syntax/src/parser/stmt.rs`、`src/ast/stmt.rs`、`tests/parse_stmt*.rs` | T5 | M |
| **M1-T6b** | モジュールのパース (モジュール・ポート (ANSI/非 ANSI)、インスタンスとその配列、関数・タスク、`generate`/ゲート/`defparam` (構文のみ)、`specify`/`specparam` の読み飛ばし、UDP/`config` の `UN` 回復)、型付きビュー `ast/module.rs`。モジュール項目の中の文は `parser/stmt.rs` の公開関数を呼ぶ (T6a と並列のときはスタブ) | `svsim-syntax/src/parser/module.rs`、`src/ast/module.rs`、`tests/parse_module*.rs` | T5 | M |
| **M1-T6c** | エラー回復のゴールド (S-4、20 件以上)、深い入れ子のテスト (S-7)、T6a/T6b の結合後のパースの統合テストと、そこで見つかった不具合の修正 | `svsim-syntax/tests/recovery*.rs`、`tests/nesting*.rs`、`src/parser/**` (修正のみ) | T6a, T6b | S |
| **M1-T7** | driver (M1a 部分: オプション、filelist (R-18)、ファイル読み込みと大きさの検査 (R-24)、プリプロセス、並列パース、診断の出力と `--max-errors` (R-31))、cli (`preprocess`/`parse`)、コーパスの Preprocess/Parse の runner、`Unsupported` の結果、**段階判定と最終判定** (§8.2、R-1。`summary.json` の段階別の集計)、UVM の `Skipped`、`subset --rule m1` と `corpus/subsets/sv-tests-m1.txt`、S-5 の変異テスト (1000 件版と 1 万件版)、S-6 の性能テスト | `crates/svsim-driver/**`、`crates/svsim-cli/**`、`crates/svsim-corpus/src/{stage,report,main}.rs` と新しい `runners.rs`、`corpus/subsets/**` | T3, T6c, T21 | M |

**M1b**
| ID | 内容 | 変更範囲 | 依存 | 規模 |
|---|---|---|---|---|
| **M1-T14a** | MIR の定義 (§5.1〜§5.4 の型: `MirDesign`、`SpecInfo`/`InstInfo`/`SlotEntry`、`Proc`/`Func`/`Body`/`Inst`/`Terminator`、`SensList`、`FrameLayout`)、配置の補助 (`ArrayLayout` のメソッド、`ConstPool`)、**`FormatSpec` と `parse_format`** (R-4)、**システムタスク・関数の表** (`SysTaskId`/`SysFuncId`、名前、引数の規則)、MIR の検証器 (§5.7) とテキスト表示 | `crates/svsim-mir/src/{ir,layout,fmt,systask,verify,print}.rs`、`tests/*.rs` | T1 | L |
| **M1-T13** | ランタイムの核: `SimTime`、領域、`SchedState` (§6.3: スレッド、活性化、待ち合わせの詰め直し (R-2)、静的な感度)、`FrameArena` (§5.4)、`Backend`/`Suspend`/`RtCtx` (§6.2 の API 一覧の全部)/`Simulation`、Postponed の手順 (`systask::run_postponed` を呼ぶ)、スナップショット、§6.5 の順序と逆順モード、デルタの上限、`OutputSink`。モックの Backend によるテスト (B-4) | `crates/svsim-runtime/src/{sched,thread,frame,wait,ctx,sim,output,snapshot}.rs`、`systask/mod.rs` (委譲先のスタブのシグネチャのみ。N-9)、`tests/sched_*.rs` | T14a | L |
| **M1-T15a** | インタプリタ (1): 命令と演算 (層 1/層 2 の呼び分け)、`SigPlace`/`AutoPlace` の評価と `ResolvedPlace`、選択・配列 (`ArrayLayout` 経由)、`Branch` (unknown 枝)/`Switch`/`Delay`/`WaitEvent`/`WaitStatic`/`Halt`、`SysTask`/`SysFunc` の引数の受け渡し、燃料。手で組んだ MIR でのテスト (幅 65/128/1000 を含む) | `crates/svsim-interp/src/{exec,ops,place}.rs`、`tests/exec_*.rs` | T13, T14a | L |
| **M1-T16** | システムタスク: 書式化 (`%e %f %g %t %m %s %c` 等。解析は T14a)、`$display` 系、`$strobe`/`$monitor` の Postponed の処理 (`run_postponed`: フレームの確保、`run_func`、書式化、`$monitor` の比較)、`$finish`/`$stop`、時間、`$timeformat`/`$printtimescale`、`$random` (Annex N)、`$readmemh/b`、plusargs、VCS 固有タスクの no-op | `crates/svsim-runtime/src/systask/**`、`tests/systask_*.rs` | T13, T14a | L |
| **M1-T10** | HIR の定義と CST → HIR (宣言、スコープ、**2 パスの名前解決と前方参照の規則** (R-5)、暗黙のネットと再宣言のエラー、`UN` 診断 (B-7)、automatic 変数の参照の制限 (R-17)) | `crates/svsim-sema/src/{hir,lower,resolve,codes}.rs`、`tests/lower_*.rs` | T3, T6a, T6b (R-11、N-18) | L |
| **M1-T15b** | インタプリタ (2): `Call`/`Return` (活性化の列、フレームの確保・解放、引数の受け渡しと書き戻し、static/automatic)、`Fork` (`spawn`、`AutoPlace.up` で親のフレーム)、`run_func` (`func_stack`)、呼び出しの深さ・フレームの上限 (R-7)。手で組んだ MIR で B-1 の 5 つの状況と深さ 10000 の再帰をテストする | `crates/svsim-interp/src/{call,fork,func}.rs`、`tests/call_*.rs` | T15a | M |
| **M1-T17** | VCD の出力 (§6.7。コラプスした信号の別名を含む) | `crates/svsim-runtime/src/vcd.rs`、`tests/vcd_*.rs` | T13, T14a | S |
| **M1-T11** | 型検査 (§4.3、§4.4。R-13 の例外、R-32 の複製、`TExpr.effects`) と定数評価 (§4.2。呼び出しの深さの上限)。リテラルの診断 (V-11、V-18、`MAX_WIDTH`)。B-2、B-3 のテスト | `crates/svsim-sema/src/{typeck,consteval,types}.rs`、`tests/typeck_*.rs`、`tests/consteval_*.rs` | T10, T14a | L |
| **M1-T20** | ivtest のマニフェストとアダプタ (§8.5。種類 → `target`/`should_fail`、SV のケースの `Skipped`)、Preprocess/Parse の計測。Elaborate/Simulate の計測は T19 と test-runner が T18 の後に行う (Q-4) | `corpus/manifest.toml`、`crates/svsim-corpus/src/{discover,manifest}.rs` と新しい `ivtest.rs` | T7 | S |
| **M1-T12** | エラボレーション (§4.5): 段階 1 (木とパラメータ、`-y`/`-v` 用のモジュール解決のフック)・段階 2 (全特殊化の typeck) (R-23)、ポート、階層名 (`hier_refs`)、timescale、ドライバ表 | `crates/svsim-elab/**` | T11 | L |
| **M1-T14b** | MIR 生成 (1、インスタンス側): `LocalSigId` の番号付け (§5.1)、信号の配置 (`ArrayLayout`、溢れは `EL`。R-24)、`inst_slots`/`inst_refs`、ポートコラプス (R-22) と `PortConn` の判定、`proc_insts`・`static_sens`、初期化 (§5.5。R-26)、スコープ、ドライバ、デバッグ情報 | `crates/svsim-mirgen/src/{design,layout,slots,ports,init}.rs`、`tests/design_*.rs` | T12, T14a | M |
| **M1-T14c** | MIR 生成 (2、本体側): 式・文の CFG、`Call` 終端での分割、`?:`/`&&`/`\|\|` の下ろし方 (R-8)、`@(...)` と `wait` のループ (B-2)、`@*` (R-27)、代入内遅延、NBA、fork の子の本体、`SysArgs` の合成 (B-2)、書式の事前解析、フレームの配置 (`temps`/`autos`)。生成した全 MIR に検証器 (§5.7) を走らせる (B-13) | `crates/svsim-mirgen/src/{body,expr,stmt,event,sens,subr}.rs`、`tests/body_*.rs` | T14b | L |
| **M1-T18** | driver の完成 (エラボ〜実行、`-y`/`-v`/`+libext+`、plusargs、`--sched-order` 等のオプション、終了コード)、cli の `run`/`elab`/`mir`、コーパスの Elaborate/Simulate の runner と `:assert:` の評価器、B-8 のテスト | `crates/svsim-driver/**`、`crates/svsim-cli/**`、`crates/svsim-corpus/src/runners.rs` | T14c, T15b, T16, T17, T7 | M |
| **M1-T19** | 差分テストの接続: `svsim-cli/tests/diff_designs.rs` (設計集を fifo/reverse で実行して期待出力と比べる)、B-5 (決定性)、B-9 (スナップショット)、B-10 (VCS 確認用 V 版)、B-11 (性能)、B-12 (頑健性)、コーパスの全段階と ivtest の計測。不一致・逆順での差の調査結果をマネージャに報告 (直すのは各担当) | `crates/svsim-cli/tests/**` | T18, T20 | M |

### 13.2 波 (並列実行の順序)
M0 と同じ運用 (最大 4 本、波ごとにマネージャがレビュー・コミットしてから次の波を起動、`isolation: worktree`、`target/` は worktree ごと、依存の追加なし)。
```
 波 1:  T1
 波 2:  T2    T8*   T21   T22                    (* 別個体)
 波 3:  T3    T4    T9a   T14a
 波 4:  T5    T13   T9b*                         (T9b はマネージャの icarus-designs の往復を波 5 以降も続ける)
 波 5:  T6a   T6b   T15a  T16
 波 6:  T6c   T10   T15b  T17
 波 7:  T7    T11                                → M1a の受け入れ (T7, T8, T9b がそろった時点で test-runner)
 波 8:  T12   T20
 波 9:  T14b
 波 10: T14c
 波 11: T18
 波 12: T19                                      → M1b の受け入れ
```
- クリティカルパス (12 段): T1 → T2 → T4 → T5 → T6a/T6b → T10 → T11 → T12 → T14b → T14c → T18 → T19。T10 の依存を T7 から T6a/T6b に変えて T7 を経路から外した (R-11) が、mirgen を T14b/T14c に分けたので段数は v1 と同じ。経路上の L は 5 個 (v1 は 6 個) で、M1a の後半 (波 5〜7) は 1 本ずつではなく並列になった。
- **R-4 の解消**: T14a (MIR の定義、`FormatSpec`、システムタスクの表) を波 3 に置き、T13 (ランタイム) は波 4、T15a/T16 は波 5。T1 では ID 型と `VType` だけを定義する。T14c は T16 に依存しない (`FormatSpec` は T14a)。
- **T6 の分割** (R-11): T6a (文) と T6b (モジュール) は T5 の後で並列。T6b はモジュール項目の中の文に `parser/stmt.rs` の公開関数を呼ぶ (T4 のスタブのシグネチャ。T6a の完成前はスタブのままテストを書く)。回復のゴールドと統合は T6c。
- **T15 の分割** (M1-R §4): T15a (命令と演算) → T15b (呼び出し・フレーム・fork・`run_func`)。
- **mirgen の分割**: T14b (インスタンス側、`LocalSigId` の番号付けを決める) → T14c (本体側、番号付けを使う)。
- **変更範囲の重なり**: `ci.yml` は T21 (波 2) と T9a (波 3) が触る (波が違う)。`svsim-corpus` は T21 (波 2)、T7 (波 7)、T20 (波 8)、T18 (波 11) が触る (波が違う。T20 は `runners.rs` を触らない)。`svsim-runtime` は T13 (波 4)、T16 と T17 (波 5・6) が別ファイルを担当し、`lib.rs` のモジュール宣言は T1 が済ませる。`svsim-syntax` は T5 (波 4)、T6a/T6b (波 5、ファイルが別)、T6c (波 6) が触る。`tests/designs/` は T9a (見本 3 本、波 3) と T9b (波 4 以降) で、ディレクトリが別。
- M1a の受け入れは波 7 の T7 の完了後。そのとき M1b の T11 が実行中でもよい (変更範囲が重ならない)。

### 13.3 各タスクの補足 (minor の指摘のうちタスクへの指示に回したものを含む。§15 の対応表)
- **T1**: 各 crate の `lib.rs` に、後続タスクが使う全モジュールを宣言しておく (M0 の T3a と同じ)。後続タスクは担当ファイルだけを編集する。スタブには `//!` の 1 行説明を付ける。ファイルの一覧は §13.1 の変更範囲の列 (R-28)。`svsim-difftest` は sv-sim の crate に依存させない。
- **T2**: キーワード表は Annex B と §22.14 の版の対応から作る。表の出典 (どの版でどのキーワードが追加されたか) をコメントに書く。Verilator や slang の表を写さない (ライセンスと独立性のため。必要なら照合だけ行う)。
- **T3**: マクロの細部 (引数の中の括弧・文字列・`{}` の扱い、既定値の空、`` `" `` の中の `` `\`" ``、本体の中の指令) は sv-tests の 22.5.1 系の 26 件を手がかりにする。規格の記述が確認できない点は推測で決めず、マネージャに質問する。キーワード化 (Q-1) で sv-tests の 22.14 系に区別できるケースがあれば報告する。
- **T4**: `max_expr_depth` (既定 2048) の数え方 (式のノードごとに子の深さの最大 + 1) も T4 のパーサの基盤に入れ、T5 の Pratt のループで左結合の連鎖ごとに数える (N-5)。`max_nesting` の既定値 (案 512) は、上限ちょうどの入れ子 (括弧、`begin`、`if` の連鎖の 3 種) を `std::thread::Builder::stack_size(2 << 20)` のスレッドでパースするテストで決める。通らなければ下げて報告する (R-7)。
- **T5**: `**` の結合性と、単項演算子と `**` の優先順位は、sv-tests の chapter-11 と ivtest のゴールドで確認し、決めたことを報告に書く。属性 (`(*`) と `@(*)` の区別のテストを書く (R-6)。
- **T7**: 段階判定 (§8.2) は `stage.rs` に純関数 `stage_verdict` として置き、§8.2 の表の全行に単体テストを付ける。M0 の `judge` のテスト (TC77 等) は最終判定の規則に合わせて更新し、変えた行を報告する。filelist の `#` の扱いと相対パスの基準は V-39 の暫定 (§12) に従う。
- **T8**: M0 付録 A の SV 断片は要旨なので、完全なテストに書き起こす。SV 版の項目を Verilog 版にも入れられるものは両方に入れる (A-1, A-3)。`provisional.txt` の値は M0 plan §11 と本計画 §12 の暫定から写す。曖昧な点はマネージャに質問する。`got` の表示は R-20 の方法、`$stop` の手順は R-19。
- **T9a**: `icarus-designs` の起動と成果物の取得を `gh api` の REST だけで行う手順を README に書く (GraphQL を使うサブコマンドは使わない)。`icarus-golden` は、`expected.icarus.txt` の無い設計を「未作成」として成果物だけ作って通す初回モードを持つ。
- **T9b**: 設計集は §1.3 の「実行」の範囲だけを使う。競合を避ける (§9.2)。§9.2 の B-1 の設計 5 本は必須。期待出力は `icarus-designs` の成果物からマネージャが取り込む。手元に Icarus は無い (U-2) ので、構文は Verilog-2005 の範囲で慎重に書き、往復の回数を減らす。
- **T10/T11**: automatic 変数をイベント式・`wait` の条件・`@*` の対象で参照するものを `UN` にする (N-2、T10 の名前解決の段階で検出してよい)。T11 は `effects` にシステム関数の副作用属性を含める (N-3)。sema のテストは CST を作るところから行ってよい (`svsim_preproc` と `svsim_syntax::parse_file` を直接呼ぶ小さな補助をテストの中に置く。driver には依存しない、R-11)。HIR の形を T10 で固め、T11 は HIR を変えない (必要なら報告)。
- **T10/T11 (M1-T24 からの申し送り)**: `$dumpvars` の 2 番目以降と `$printtimescale` の引数 (表の `ArgKind::ScopeOrSignal`) は値として型検査せず、名前のまま (インスタンス・スコープ・信号の階層名として) elab に渡す (§4.5 の `HierTarget`)。`$printtimescale` の引数はスコープだけ (信号は MIR の検証器がエラーにする)。
- **T12 (M1-T24 からの申し送り)**: `HierTarget` にインスタンス (+ スコープ・信号) を指す種類を足し、システムタスクのスコープ・信号の引数を呼び出したインスタンスから解決して `hier_refs` に入れる。M1 は下向きだけ (呼び出したモジュール自身の名前で始まる名前は自分から。それ以外の上向き・他のトップは `UN`)。§4.5。
- **T14b/T14c (M1-T24 からの申し送り)**:
  1. **スコープの引数** (`$dumpvars(n, top.u1)`、`$printtimescale(top.u1.blk)`、`$display(u1)`): 自分のインスタンスなら `ScopeRef::same(scope)` (モジュールそのものは `specs[spec].root_scope`)。他のインスタンスなら、階層パスごとに `InstRefId` を 1 つ割り当てて `n_refs` に数え、elab の解決結果 (`hier_refs`) をインスタンスごとに `inst_refs` に入れ、`ScopeRef { inst: InstTarget::Hier(r), scope: 相手の特殊化のスコープ }`。同じ `r` は、呼び出し元の特殊化のどのインスタンスから見ても同じ特殊化を指すこと (検証器が確かめる)。
  2. **信号の引数** (`$dumpvars` の 2 番目以降で名前が信号): `SigRef { inst, slot }` の `slot` は**相手の特殊化の局所番号** (§5.1 規則 (3) の階層参照用スロットは使わない)。解決先の信号は相手のインスタンスで名前 (宣言か別名) を持つこと (検証器)。メモリを指してもよい (runtime が `RT0106` で警告して無視)。`$dumpvars`/`$printtimescale` のその位置には `Val` を置かない。`$printtimescale` には `Sig` を置かない。
  3. **`SignalInfo.decl`**: §6.7 の写し方の表どおりに作る (`reg`→`Reg`、`wire`→`Wire`、`integer`→`Integer` + `[31:0]`、`time`→`Time` + `[63:0]`、`real`→`Real`、`realtime`→`Realtime`、`event`→`Event`。範囲は宣言の packed 範囲そのまま、スカラは `None`)。
  4. **ポートコラプスの別名**: `SignalAlias { inst: 子, name: 子のポート名, decl: Some(子のポート宣言) }`。
- **T13**: `SchedState` に `HashMap` を使わない (反復順が決定的でないため)。`BTreeMap` と `Vec` で書く。再レビューの指摘のうち T13 に関わるもの: N-1 (世代を ID の枠に `u64`)、N-4 (取り出しだけ LIFO)、N-6 (`proc_threads` の無効化、子 0 個の fork、temps の 0 埋め)、N-7 (`schedule_nba`/`trigger` の `Result`、`FuncOutcome`、Postponed の `SubrStatic`)、N-9 (`systask/mod.rs` の委譲先のシグネチャを確定)、N-10 (変化した信号の記録と VCD のフック)、N-12 (空きリストの区分、容量の使い回し)、N-14 (デルタの定義、溢れる遅延)、N-19 (`ValueRef` 等の型を §6.2 の方針で確定)、N-20 (`SysArgSlot.compare` を `$monitor` の比較に使う)。§6.2 の API 一覧から外れる変更が必要なら、実装の前にマネージャに報告する (T15a/T15b/T16 が同じ API に依存するため)。
- **T14a**: `FormatSpec` は、sema の引数検査 (`SM` 診断) と runtime の書式化の両方から使える形にする。システムタスクの表には、M1 で実行するもの (§1.3) と、`UN` にするもの (ファイル I/O 等) の区別を持たせる。システム関数の表には副作用の属性 `SysFuncInfo.has_side_effects` (`$random`、`$value$plusargs` 等で真。N-3) を持たせ、sema の `TExpr.effects` が使う。検証器に N-13 の検査を入れる。`FrameLayout.class` (N-12) も定義する。
- **T14c**: MIR の検証器 (T14a) を、生成したすべての MIR に対してテストで走らせる。`?:`/`&&`/`||` の下ろし方は `TExpr.effects` で分ける (R-8。`effects` は副作用のあるシステム関数を含む、N-3)。ノンブロッキングの代入内イベント制御は `UN`、ブロッキングのものは下ろす (N-11)。output/inout の書き戻し先の添字は呼び出し時に評価 (N-16)。`sens` が空の `WaitEvent` は警告 (N-2)。`SysArgSlot.compare` を決める (N-20)。
- **T15a**: 幅 > 64 の経路を必ずテストする (幅 65、128、1000 の信号を使う MIR)。層 1 と層 2 で同じ結果になることを、同じ演算を幅だけ変えて確かめる。添字の計算は `ArrayLayout` のメソッドだけを使う (U-5 の条件)。
- **T15b**: Rust の再帰を使わないこと (R-7)。深さ 10000 の再帰を cargo test の既定のスレッドで実行するテストを置く。
- **T16**: `%e %f %g` は C の `printf` と比べるゴールドを用意する (ゴールドの値はテストの中に書く。C を呼ばない)。`$random` は規格の Annex N の記述から実装し、Icarus のソースを見ない。
- **T7**: (追記) フロントエンドを大きなスタックのスレッドで実行する仕組み (§7.1、N-5) を driver に入れ、並列パースのワーカーも同じにする。スタックの大きさは、上限ちょうどの式を debug ビルドでパースする測定から決める。
- **T18**: S-7 の全段のテスト (上限ちょうどの式を driver の API から elab/mir まで通す、N-5) を置く。
- **T16**: `$dumpvars` 等は `vcd.rs` の関数を呼ぶだけにする (VCD のフックと変化の記録は T13、N-10)。`$monitor` の比較は `SysArgSlot.compare` が真の引数だけ (N-20)。
- **T19**: 不一致が出たら、原因の段階 (sema/elab/mirgen/interp/systask) を特定してマネージャに報告する。T19 自身は他の crate を直さない。逆順で出力が変わる設計は、設計側の競合か sv-sim の誤りかを切り分けて報告する。
- **T20**: `ivtest/COPYING` を確認してマニフェストにライセンスを記入する。Compare 段階は作らない (Q-4)。

---

## 14. リスクと未決事項

### 14.1 判断事項 (v2 で決定を記録)
| ID | 事項 | 決定 | 状態 |
|---|---|---|---|
| U-1 | M1 を M1a/M1b に分け、PLAN §11 を更新 | 分ける (§1.2) | **ユーザ決定 (2026-12-04)** |
| U-2 | 手元 (この開発環境) で Icarus/Verilator を使うか | 使わない。CI だけ。設計集の作成用に `workflow_dispatch` の `icarus-designs` を用意 (§9.1、R-10) | **ユーザ決定 (2026-12-04)** |
| U-3 | 既定のキーワード表 | `.v` は 1364-2005、`.sv`/`.svh` と `-sverilog` は 1800-2023 (§3.1)。VCS の挙動は V-25 (R-33 の `.sv` を含む) で確認し、違えば合わせる | マネージャ決定 (暫定。V-25) |
| U-4 | バッチでの `$stop`、終了コードの割り当て | `$stop` は表示して終了コード 0。終了コードは §7.2 のとおり。sv-tests・設計集の判定は終了コードに依存しない (§9.3) ので、VCS の結果 (V-24) で変えても影響は CLI のテストだけ | マネージャ決定 (暫定。V-24) |
| U-5 | unpacked 配列の要素の配置 | M1 はワード単位、密な詰め方は M5。M1-R の条件 (添字計算は `ArrayLayout` のメソッドだけ、溢れは `EL` 診断) を付けて承認 (§5.3) | 計画レビューで条件付き承認 |
| U-6 | 合格率の目標 | Preprocess の段階判定 97% (924 件中 897 件以上)、Parse の段階判定は M1 部分集合 (target ≥ Parse) の 90%、Elaborate/Simulate と ivtest は計測のみ (§10)。M1-R が実ファイルで現実的と評価した | マネージャ決定 |
| **U-7** | VCS 確認用テスト集の実行方法: ユーザが普段使う VCS のオプション (`-sverilog` の有無、`+v2k`、`-timescale` 等) と VCS の版、結果のログの受け渡し方法、`$stop` の実行方法 (R-19) | README (§11.1) の案を、ユーザのオプションに合わせて直す | **要ユーザ確認 (未回答)** |
| U-8 | ivtest (GPL) をコーパスとして取得して実行すること | sv-tests と同じ扱い (取得のみ、リポジトリに取り込まない)。M1 は計測のみ (Q-4) | マネージャ決定 |
| U-9 | 差分テストの期待出力を CI の成果物から取り込む運用 | マネージャが `gh api` (REST) で `icarus-designs` を起動し、成果物を取得してコミットする (§9.1) | マネージャ決定 |
| Q-1 | マクロ本体のキーワード化 | slang 方式 (定義時の字句種別。連結の結果だけ使用位置の版)。V-37 | マネージャ決定 (2026-12-04) |
| Q-2 | fork の子から親フレームの automatic 変数を参照できるか | できる (§9.3.2)。`AutoPlace.up` と `env` で実装 (§5.4) | マネージャ決定 (2026-12-04) |
| Q-3 | `VType` の置き場所 | svsim-mir。lowering は svsim-mirgen に分離 (§2.1) | マネージャ決定 (2026-12-04) |
| Q2-1 | automatic 変数の変化待ち (N-2) | M1 では sema で検出して `UN` (M3/M7 で対応)。設計集はこの形を使わない | マネージャ決定 (2026-12-04) |
| Q-4 | ivtest と `verilator-diff` | ivtest は取得・計測のみ (ゴールド照合は M2)。`verilator-diff` は M1 から外す | マネージャ決定 (2026-12-04) |

### 14.2 リスク
| リスク | 影響 | 対策 |
|---|---|---|
| M1 の規模 (新 crate 11 個) | 期間が延びる | M1a/M1b に分けて、それぞれで受け入れる。実行系の前半 (T14a, T13, T15a/b, T16, T17) をフロントエンドと並行に進める (§13.2) |
| 規格本文を参照できない | 条番号・細部の規則の誤り | M0 と同じく確度を明記し、sv-tests・Icarus の期待出力・VCS 確認で補う。推測で決めた点は VCS 確認リストに入れる |
| §6.2 の `RtCtx`/`Backend` の API が実装中に変わる | T13・T15a/b・T16 の噛み合わせの手戻り | API 一覧を計画に固定し (§6.2)、変更は実装前にマネージャに報告する規則 (§13.3 T13)。T13 のモックの Backend のテストで API を先に使ってみる |
| `inst_slots` の間接参照とフレームの確保による interp の遅さ | B-11 の上限 | M1 の上限 (10 秒) は間接参照込みで十分な余裕がある見込み。プロセス本体のフレームは時刻 0 に確保するだけで、呼び出しのないループでは確保が起きない。足りなければ T19 で計測して報告 |
| 関数呼び出しごとにブロックを分けること | MIR のブロック数の増加 | 線形の命令列のままなので interp の速度への影響は小さい。M5 の JIT はインライン化してよい |
| Icarus との実行順の違い (§4.7 の非決定性) | 競合のある設計で出力が違う | 設計集を競合なしにし (§9.2)、逆順モードで機械的に検査する (§6.5 規則 7) |
| 設計集の作成ループが CI の往復に依存 (U-2) | T9b が遅れる | `icarus-designs` の手動ジョブで往復を短くする。T9b は波 4 に始め、M1a の受け入れ (波 7) まで 3 波分の余裕を持たせた |
| Icarus 自身の規格との違い・版の違い (CI は apt の 12.0) | 誤った期待出力 | `known_diff` と V-ID で管理する |
| GPL/LGPL のコードの混入 (Icarus、Verilator) | ライセンス違反 | 実装エージェントにソースを写さないよう明示する (T2, T16)。照合は挙動 (出力) で行う |
| パーサの SV への拡張で作り直し | M3 の遅れ | CST の種類は列挙子の追加で済む形、トークンとキーワードは M1 で全部 (§3.4, §3.1) |
| 状態がアリーナ外 (`SchedState`) にある | M4 のスナップショットの設計の手戻り | 添字だけの `Clone` できるデータに限定し、B-9 で再実行の一致を M1 のうちに確認する |
| `%e %f %g` の C との一致 | 差分テストの不一致 | 自前実装 + C の printf の結果を書いたゴールド。最悪の場合、M1 の設計集は `%f` の固定桁だけにして、残りは V-26 の結果を待つ |
| ワード単位の配列の配置でメモリを多く使う | 大きなメモリモデルで遅い・重い | M1 の対象 (小さな設計) では問題ない。`ElemPacking` で M5 に密な配置を足す |
| CI の時間 (コーパスの全段階 + 差分テスト + 変異テスト) | CI が遅くなる | コーパスと変異テストの 1 万件版は定期 + 手動のジョブにし、push の CI は設計集の差分テストと変異テストの 1000 件版だけにする |
| スタック溢れ (パーサ、定数評価、sema 以降の式の木の再帰) | コーパスの runner がプロセスごと落ちる | 式の木の深さの上限 (§3.5、N-5) と大きなスタックのスレッド (§7.1)。入れ子と呼び出しの深さに上限 (§3.5, §4.2)、interp は再帰なし (§6.6)。S-7・B-12 で確認 |

---

## 15. レビュー指摘の対応表

### 15.1 初回レビュー (M1-R) の minor 指摘 R-12〜R-33
「v2 で反映」は本文を直したもの、「タスク指示」は §13.3 の該当タスクへの指示として明記したもの。

| ID | 指摘の要旨 | 対応 | 箇所 |
|---|---|---|---|
| R-12 | B-11 の 60 秒は緩すぎる | v2 で反映: 10 秒、実測を記録、Icarus との比は任意 | §2.6, B-11 |
| R-13 | §11.8.2 の実数の例外 | v2 で反映: 手順 4 に例外と例。B-2 と設計集に追加 | §4.3, B-2, §9.2 |
| R-14 | 実行時に 0 になる遅延 | v2 で反映: `DelayRegion` を削り、`Suspend::Delay { ticks }` で実行時に決める | §5.2, §6.2, B-4 |
| R-15 | `` `ifdef`` の式、本体の中の指令、`\r\n`、BOM | v2 で反映 | §1.3, §3.1, §3.2, P-1 |
| R-16 | 連結ごとの仮想ファイル | v2 で反映 (最上位の展開ごとに 1 つ) + タスク指示 (T22 の API、T3) | §3.2, §13.1 |
| R-17 | automatic 変数の参照の制限 | v2 で反映 (sema の検査) + タスク指示 (T10) | §4.4, §13.1 |
| R-18 | filelist の環境変数・注釈・相対パス | v2 で反映 (V-39 を追加) + タスク指示 (T7) | §7.1, §12, B-8 |
| R-19 | `$stop` の対話待ち | v2 で反映 (README の手順) + タスク指示 (T8) | §11.1 |
| R-20 | `got=` の `%s` 依存 | v2 で反映 + タスク指示 (T8) | §11.1 |
| R-21 | 静的・動的の起動順 | v2 で反映 (静的が先) | §6.5 規則 2, B-4 |
| R-22 | コラプスした信号の符号 | v2 で反映 (条件は幅・2/4 値・配置、符号は各側の型) | §5.6 |
| R-23 | エラボの 2 段階 | v2 で反映 | §2.2, §4.5 |
| R-24 | 巨大な入力・配置の溢れ | v2 で反映 (`DR`/`EL` 診断) + B-12 | §5.3, §7.1, B-12 |
| R-25 | VCD の状態がスナップショットに入らない | v2 で反映 (B-9 は標準出力だけ、VCD は M4) | §1.4, §6.7, B-9 |
| R-26 | ネット宣言の代入、初期化子が事象を起こさない | v2 で反映 | §5.2, §5.5 |
| R-27 | `@*` の左辺の添字、NBA の動的な添字 | v2 で反映 + 設計集の項目 | §5.2, §9.2 |
| R-28 | 存在しない「§13.3 のファイル一覧」 | v2 で反映 (§13.1 の変更範囲の列を参照) | §13.1 T1 |
| R-29 | T1 の「依存は workspace 内だけ」 | v2 で反映 (既存の外部 crate は可) | §2.1, §13.1 T1 |
| R-30 | S-6 の壁時計の揺れ | v2 で反映 (3 回の中央値、実測を記録) | §2.6, S-6 |
| R-31 | 診断の総数の上限、未定義マクロの連鎖 | v2 で反映 (`--max-errors`、未定義マクロの抑制) + タスク指示 (T3, T4, T7) | §3.2, §3.5, §7.1 |
| R-32 | 複製の回数 0 | v2 で反映 (typeck の手順 8) | §4.3, B-2 |
| R-33 | `.sv` を `-sverilog` なしで渡したときの VCS の挙動 | v2 で反映 (V-25 に追加、`vcs_check_kw`) | §3.1, §11, §12 |

### 15.2 再レビュー (M1-R2) の指摘 N-1〜N-20 の対応表 (v2.1)
| ID | 指摘の要旨 | 対応 | 箇所 |
|---|---|---|---|
| N-1 | スレッド ID の再利用で古い登録が新しいスレッドを起こす、`u32` の世代の一周 | v2.1 で反映: 世代を ID の枠 (`gens: IndexVec<ThreadId, u64>`) に持ち単調増加、`Done` でも世代を進める。`Thread.wait_gen` を削除。B-4 にテスト | §6.3, B-4, §13.3 T13 |
| N-2 | automatic 変数の変化を待てない | v2.1 で反映 (Q2-1): sema で `UN`、M3/M7 で対応。空の `sens` は mirgen が警告。設計集はこの形を使わない | §4.4, §5.2, §9.2, §14.1, §13.3 T10/T14c |
| N-3 | `effects` に副作用のあるシステム関数が無い | v2.1 で反映: `effects` に含め、`SysFuncInfo.has_side_effects` を svsim-mir の表に。設計集に項目 | §4.3, §5.2, §9.2, §13.3 T14a/T11 |
| N-4 | 逆順モードの自己打ち消し | v2.1 で反映: 挿入は通常順、取り出しだけ LIFO。B-4 にテスト。shuffle は任意 | §6.5 規則 7, B-4 |
| N-5 | `max_nesting` は木の深さを制限しない | v2.1 で反映: `max_expr_depth` (既定 2048)、フロントエンド〜mirgen を大きなスタックのスレッド (既定 256 MiB) で実行、上限ちょうどの式を全段に通すテスト | §3.5, §7.1, S-7, §13.3 T4/T7/T18 |
| N-6 | `proc_threads` の古い値、子 0 個の fork、temps の不定値 | v2.1 で反映 (`Option`、即座に Active、0 埋め) + タスク指示 (T13) | §5.4, §6.2, §6.3, B-4 |
| N-7 | Postponed での利用者関数の副作用 | v2.1 で反映 (§6.2 の API: `schedule_nba`/`trigger` の `Result`、`FuncOutcome`、`SubrStatic` は起こさない) | §6.2 |
| N-8 | 段階判定の行の優先順位、S-1 の分母 | v2.1 で反映 (上から最初に一致、分母の見込み 158 件・90% は 143 件) | §8.2, §8.3, §10.2 S-1 |
| N-9 | systask のスタブのシグネチャの持ち主 | v2.1 で反映 (T13 が `systask/mod.rs` で確定) | §6.2, §13.1 T13 |
| N-10 | VCD のフックの担当 | v2.1 で反映 (変化の記録とフックは T13、T17 は使うだけ、`$dumpvars` は T16) | §6.2, §13.3 T13/T16 |
| N-11 | 代入内イベント制御 (`repeat` なし) の分類 | v2.1 で反映 (ブロッキングは実行、ノンブロッキングは `UN`) + タスク指示 (T14c) | §1.3, §5.2 |
| N-12 | 空きリストの探索、活性化の列の伸長 | v2.1 で反映 (区分 `FrameLayout.class` の `Vec` で O(1)、§2.6 の許可リスト) | §2.6, §5.4 |
| N-13 | 検証器の検査項目の不足 | v2.1 で反映 + タスク指示 (T14a) | §5.7 |
| N-14 | 時刻の溢れ、デルタの定義 | v2.1 で反映 | §6.2, §6.6, B-4 |
| N-15 | fork の子の局所変数の置き場所 | v2.1 で反映 (automatic の文脈のときだけフレーム) | §5.4 |
| N-16 | output の書き戻し先の添字の評価時期 | v2.1 で反映 (呼び出し時、V-40) | §5.2, §12 |
| N-17 | `@(posedge a[i])` で `i` だけが変わった場合 | v2.1 で反映 (V-41、設計集には入れない) | §5.2, §12 |
| N-18 | T10 の依存に T3 | v2.1 で反映 | §13.1 T10 |
| N-19 | `ValueRef` 等の型の中身 | v2.1 で反映 (方針を 1 行、確定は T13) | §6.2 |
| N-20 | `$monitor` の比較から除く引数の印 | v2.1 で反映 (`SysArgSlot.compare`) | §5.2, §13.3 T14c/T16 |
