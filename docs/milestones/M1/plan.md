# M1「Verilog コア」詳細計画 (M1-P)

- 作成: 計画エージェント (planner)、2026-12-04
- 対象: `docs/PLAN.md` §1, §2, §5, §8, §10, §10.4, §11 の M1
- 前提: M0 完了 (2026-11-27)。`docs/STATUS.md` の決定事項ログと「M1 に持ち越す作業」、`docs/milestones/M0/plan.md` §11 (V-1〜V-18)、`test-plan.md` 付録 A
- 状態: v1 (初版。計画レビュー前)

## 改訂履歴
| 版 | 日付 | 内容 |
|---|---|---|
| v1 | 2026-12-04 | 初版 |

> **条番号について**: M0 と同じく、規格本文は計画作成時に参照できなかった。条番号は 1800-2017 の章立てを元にしている。
> - **sv-tests のファイル名・タグで番号を確認できたもの**: 5.6.4, 5.7.1, 5.7.2, 9.4.2, 9.4.5, 11.3.6, 11.5.1, 20.8, 20.15, 21.2, 21.3, 22.3〜22.12 (22.4, 22.5.1〜22.5.3, 22.6, 22.7, 22.8, 22.9, 22.10, 22.11, 22.12)。
> - **それ以外** (§3.12.1, §3.14, §4.4〜§4.9, §6.x, §7.4, §9.2〜§9.6, §10.x, §11.6〜§11.8, §12.x, §13.x, §15.5, §20.2〜§20.4, §21.4, §21.6, §21.7, §22.13, §22.14, §23.x, Annex A/B/N) は**未検証**。
>
> M0 と同じく、コードとテストのコメントには条番号だけを書き、表番号は書かない。規格が処理系依存としているもの、
> 規格の記述を確認できなかったもの、実装間で挙動が分かれるものは **[要VCS確認 V-n]** と書き、§12 の VCS 確認リストに入れる。

---

## 1. 目的とスコープ

### 1.1 目的
Verilog-2005 相当の設計とテストベンチを、ソースから読み込んで実行できるようにする。
同時に、後続のマイルストーン (M2 ネット、M3 SV、M4 波形レスデバッグ、M5 JIT、M6 並列) が作り直しなしに乗れるように、
フロントエンドから実行系までの骨格 (crate 境界、中間表現、状態の置き場所、スケジューラ) をここで固める。

### 1.2 分割: M1a と M1b
M1 は 1 マイルストーンとしては大きすぎる (新 crate 10 個、推定 2 万行規模)。次の 2 つに分け、それぞれに受け入れ基準を置く。

| 区分 | 内容 | 完了の目安 |
|---|---|---|
| **M1a フロントエンド** | プリプロセッサ、字句解析、パーサ (ロスレス CST)、診断の拡張、コーパスの Preprocess/Parse 段階の計測、M0 の持ち越し作業 (コーパス・common)、**VCS 確認用 SV テスト集**、Icarus 差分テストの基盤 (設計集・期待出力・CI ジョブ) | sv-tests の Preprocess/Parse の合格率が目標に達する。VCS 確認用テスト集をユーザに渡せる |
| **M1b 実行系** | sema (名前解決・型・幅・定数評価)、エラボレーション、MIR、ランタイム (層別イベントキュー)、インタプリタ、システムタスク、VCD、CLI、差分テスト、コーパスの Elaborate/Simulate 段階 | 差分テスト用の設計 (カウンタ、FIFO 等) が Icarus と出力一致 |

- M1a を先に完了させる理由: (1) VCS 確認用テスト集を早くユーザに渡し、VCS の結果待ちの時間を M1b の実装と重ねられる。
  (2) パーサは sv-tests で独立に計測でき、M1b の前に品質を固められる。
- マネージャは `docs/PLAN.md` §11 の M1 行を M1a/M1b に分けて更新する (**要ユーザ確認 U-1**)。

### 1.3 M1 で扱う言語機能

区分の意味:
- **実行**: パースし、sema/エラボを通して実行できる (M1b)。
- **構文のみ**: パースして CST にするが、sema で「未対応 (後のマイルストーン)」の診断 (`UN` コード、§2.7) を出す。
- **未対応**: パーサが「未対応」の診断を出し、同期点まで読み飛ばして回復する。

| 分類 | 機能 (IEEE 1800-2023) | M1 | 回す先 |
|---|---|---|---|
| プリプロセッサ (§22) | `` `define``/`` `undef``/`` `undefineall`` (§22.5)、引数付きマクロと既定値 (§22.5.1)、`` `" `` `` `\`" `` `` ` ` `` (§22.5.1)、`` `ifdef``/`` `ifndef``/`` `elsif``/`` `else``/`` `endif`` (§22.6)、`` `include`` (§22.4)、`` `timescale`` (§22.7)、`` `resetall`` (§22.3)、`` `default_nettype`` (§22.8)、`` `unconnected_drive``/`` `nounconnected_drive`` (§22.9)、`` `celldefine``/`` `endcelldefine`` (§22.10)、`` `pragma`` (§22.11)、`` `line`` (§22.12)、`` `__FILE__``/`` `__LINE__`` (§22.13)、`` `begin_keywords``/`` `end_keywords`` (§22.14) | 全部 (SV 由来の機能も含む。sv-tests の chapter-22 が対象にするため) | — |
| 字句 (§5) | 1800-2023 の全トークン (演算子、識別子、エスケープ識別子、システム名、数値、実数、時間リテラル、文字列) | 全部 (SV のトークンも切り出す) | — |
| キーワード表 (§22.14, Annex B) | 1364-1995/2001/2001-noconfig/2005、1800-2005/2009/2012/2017/2023 | 全部 | — |
| 設計単位 (§23.2) | `module`/`macromodule`、ANSI・非 ANSI ポート、`parameter`/`localparam` (ヘッダの `#(...)` と本体) | 実行 | — |
| データ (§6) | `wire` (`tri` は同義)、`reg`、`integer`、`time`、`real`、`realtime`、`event`、`signed`、packed 範囲 `[m:l]`、unpacked 配列 (多次元可) | 実行 | — |
| ネット (§6.6) | `wand`/`wor`/`tri0`/`tri1`/`trireg`/`supply0`/`supply1`/`triand`/`trior`/`uwire`、強度、ネット遅延、多重ドライバ | 構文のみ | M2 |
| 連続代入 (§10.3) | `assign` (遅延なし) | 実行 | 遅延付きは M2 |
| インスタンス (§23.3) | 名前付き・位置指定のポート接続、`.*` は SV (未対応)、パラメータの上書き `#(...)` (§23.10.2) | 実行 | — |
| `defparam` (§23.10.1)、generate (§27)、`genvar` | | 構文のみ | M2 |
| 手続き (§9.2) | `initial`、`always` | 実行 | `always_*` は M3 |
| ブロック (§9.3) | `begin`/`end` (名前付き、局所宣言)、`fork`/`join` (§9.3.2) | 実行 | `join_any`/`join_none` は M7 |
| タイミング (§9.4) | `#delay` (§9.4.1)、`@(...)` と `posedge`/`negedge`/`or`/`,` (§9.4.2)、`@*`/`@(*)` (§9.4.2.2)、`wait (expr)` (§9.4.3)、代入内の遅延 `a = #d b;` `a <= #d b;` (§9.4.5)、名前付きイベント `->ev` / `@ev` (§15.5) | 実行 | `repeat (n) @(...)` 形式の代入内イベント制御は M2 |
| 代入 (§10.4) | ブロッキング `=`、ノンブロッキング `<=` | 実行 | — |
| 手続き的連続代入 (§10.6) | `assign`/`deassign`/`force`/`release` | 構文のみ | M2 |
| `disable` (§9.6.2) | | 構文のみ | M2 |
| 制御 (§12) | `if`/`else` (§12.4)、`case`/`casez`/`casex` (§12.5)、`for`/`while`/`repeat`/`forever` (§12.7) | 実行 | — |
| サブルーチン (§13) | `function` (範囲・符号付きの戻り値、`automatic` による再帰)、`task` (input/output/inout、時間を消費してよい、`automatic`) | 実行 | — |
| 式 (§11) | Verilog-2005 の全演算子 (§11.4)、`?:`、連結・複製、ビット選択・部分選択・`+:`/`-:` (§11.5.1)、配列要素 (§11.5.2)、関数呼び出し、システム関数呼び出し、実数演算 | 実行 | SV の演算子 (`==?`, `inside`, `++`, 代入演算子 等) は M3 |
| 階層名 (§23.6) | 下向きの階層参照 (`tb.dut.cnt`) の読み書き | 実行 | 上向き参照は M2 |
| ゲート (§28)、UDP (§29)、`specify` (§30)、`config` (§33) | | ゲートは構文のみ (M2)。`specify` は構文を読み飛ばして無視 (PLAN の非目標)。UDP・`config` は未対応 | ゲートは M2 |
| SystemVerilog の構文 | `logic`/`bit`/`int` 等の型、`always_ff` 等、`typedef`、`struct`、`package`、`interface`、`class`、SVA 等 | 未対応 (`UN` 診断と回復) | M3 以降 |

システムタスク・関数 (M1b で実行):

| 分類 | 対象 | 条 |
|---|---|---|
| 表示 | `$display`/`$write` (と `b`/`o`/`h` 版)、`$strobe` (同)、`$monitor` (同)、`$monitoron`/`$monitoroff` | §21.2 |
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
| ネットの強度、多重ドライバの解決、`inout` の双方向、`tran` | M2 | M1 はドライバ情報を**保持**するが、ドライバが 2 つ以上あるネットは `UN` 診断 (§4.6) |
| generate、`defparam`、ゲート、上向き階層参照、`disable`、`force`/`release` | M2 | 構文は M1 で読める |
| ファイル I/O (`$fopen` 等) | M2 | |
| SystemVerilog の型・構文 | M3 | パーサは `UN` 診断で回復する。トークンとキーワード表は M1 で全部入れる |
| チェックポイントの本実装 | M4 | M1 は「スナップショット → 復元 → 再実行で出力が同じ」の確認だけ行う (§6.6、受け入れ基準 B-9) |
| JIT、静的スケジューリング、2 値推論、unpacked 配列の密な詰め方 | M5 | §5.3 の配置を抽象化しておく |
| パーティション並列 | M6 | §6.5 の順序規則を守る |
| `svsim vcs` (2 段階フロー、`simv` 出力) | M10 (一部は M3) | M1 の CLI は VCS と同じ綴りのオプションを一部受ける (§7.1) |
| 対話デバッグ、`$stop` での対話モード | M4 | M1 の `$stop` はバッチでの扱い (§6.4、V-24) |
| 増分コンパイル、パース結果のキャッシュ | M10 | |

### 1.5 完了条件 (要約。詳細は §10)
- **M1a**: sv-tests の Preprocess 段階で UVM 以外の 924 件の 97% 以上が期待どおり。Parse 段階で M1 部分集合 (§8.3) の 90% 以上が期待どおり。全 1028 件で panic と時間切れが 0。VCS 確認用テスト集をユーザに渡せる状態にある。
- **M1b**: 差分テスト用の設計 (30 本以上。カウンタ、FIFO 等) の出力が、Icarus の出力 (正規化後) と一致する。既知の差は VCS 確認リストの ID 付きで記録されたものだけ。

---

## 2. crate 構成と全体の流れ

### 2.1 crate 一覧と依存
```
svsim-common   (M0) ソースマップ、診断、インターン、IndexVec、WordArena
svsim-logic    (M0) 4 値 / 2 値の値と演算 (依存ゼロ)
svsim-syntax   [M1a] トークン、字句解析、キーワード表、CST、パーサ                 → common
svsim-preproc  [M1a] プリプロセッサ (字句解析器を駆動し、トークン列を出す)         → common, syntax
svsim-sema     [M1b] HIR (モジュール単位の意味表現)、名前解決、型、幅・符号、定数評価 → common, logic, syntax
svsim-elab     [M1b] エラボレーション (インスタンス木、パラメータ確定、ポート、階層名) → common, logic, sema
svsim-mir      [M1b] シミュレーション用 IR、配置 (アリーナのオフセット)、ELAB → MIR  → common, logic, sema, elab
svsim-runtime  [M1b] スケジューラ、待ち合わせ、NBA、システムタスク、表示、VCD      → common, logic, mir
svsim-interp   [M1b] MIR のインタプリタ (Backend の実装)                          → common, logic, mir, runtime
svsim-driver   [M1a/b] 入力 (filelist/オプション) から実行までのパイプライン (lib)  → 上の全部
svsim-cli      [M1a/b] `svsim` コマンド (bin)                                    → driver
svsim-corpus   (M0) コーパスマネージャ。M1 で StageRunner を実装                  → driver (追加)
svsim-difftest [M1a] 差分テストの補助 (設計集の列挙、外部ツール実行、正規化、比較) → (なし。publish = false)
```
- **循環を作らない**: syntax はプリプロセッサに依存しない。パーサはトークン列 (`TokenStream`、syntax が定義) を受け取るだけ。プリプロセッサが syntax の字句解析器を駆動する。
- **runtime と interp**: runtime は実行の手段を知らない。`Backend` トレイト (§6.2) を定義し、interp がそれを実装する。M5 の JIT は同じトレイトを実装する別 crate (`svsim-jit`) になる。
- **driver**: cli とコーパスの両方から同じパイプラインを呼ぶための lib。cli は薄い bin にする。
- **外部依存の追加は無し** (M1 全体)。並列パースは `std::thread::scope`、CLI は既存の `clap`。追加が必要になったら報告し、マネージャが判断する (M0 と同じ規則)。
- 全 crate に `#![forbid(unsafe_code)]`。M1 で `unsafe` は使わない。

### 2.2 パイプライン
```
 filelist / オプション (driver::Options)
   │
 [preproc] ファイルを順に処理 (逐次。マクロはファイルをまたいで有効、§22.5.1、§3.12.1)
   │   出力: ファイルごとの TokenStream + 展開表 + 指令の状態表 (timescale 等)
 [syntax]  ファイルごとにパース (ファイル単位で並列可。M1 は --jobs で std::thread::scope)
   │   出力: ファイルごとの SyntaxTree (ロスレス CST)
 [sema]    モジュールごとに HIR へ変換 (宣言、スコープ、局所の名前解決。幅はまだ決めない)
 [elab]    インスタンス木を作り、パラメータを確定し、特殊化 (モジュール × パラメータ値) ごとに型検査
   │       (sema::typeck を呼ぶ。§11.6/§11.8 の幅・符号はここで決まる)
 [mir]     信号の配置 (WordArena のオフセット)、プロセスの CFG (中断点で分割)、感度、ドライバ表
 [runtime + interp]  層別イベントキュー (§4) でプロセスを実行
```

### 2.3 横断的な設計原則の実現方法
| 原則 (PLAN §1) | M1 での実現 |
|---|---|
| 全状態をアリーナに | 信号値、プロセスの再開位置、プロセスの一時値、関数・タスクの static 変数、join のカウンタは `WordArena` に置く。キュー類 (`SchedState`、§6.3) はアリーナ外だが、**ポインタを持たず添字だけ**の `Clone` できるデータにする。M1 でスナップショット → 復元 → 再実行の一致を確認する (B-9) |
| 決定性 | 実行順の規則を §6.5 で固定する。`HashMap` の反復順を出力や実行順に使わない (`Symbol` の番号順も使わない。M0 の規則)。時間切れは壁時計ではなく手順数 (fuel) で決める |
| ソース位置 | トークン → CST → HIR → TExpr → MIR の命令まで `Span` (または `SpanId`) を持つ。マクロ展開は展開表で追える (§3.3) |
| ドライバ情報 | エラボで「信号 → ドライバ (連続代入、ポート接続、手続きの書き込み元のプロセス)」の表を作り、MIR に `DriverId` として残す (§5.6)。M2 の解決関数と M4 の `why` が使う |
| 再開可能な状態機械 | プロセスは MIR で基本ブロックの CFG になり、中断点 (`#`, `@`, `wait`, fork の join、時間を消費するタスク呼び出し) は終端命令。再開位置は (ブロック ID) だけで、中断をまたいで生きる値はすべてアリーナにある (§5.4) |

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
| M2 ネット・強度・inout | ネットは「ドライバの集合 + 解決後の値」の形で持つ (M1 はドライバ 1 個に限る)。ポート接続はポートコラプス (同じ信号に統合) を基本にし、統合できない場合だけ連続代入にする (§5.6)。ゲート・generate・`defparam` は構文を M1 で読める |
| M3 SV | トークン・キーワード表は 1800-2023 まで全部。CST の `SyntaxKind` は SV の構文を後から足せる (列挙子の追加だけ)。型は `VType` (§4.3) に 2 値 (`four_state: false`) を最初から持つ。unpacked 配列の配置は `ArrayLayout` で抽象化 (§5.3) |
| M4 チェックポイント・再実行 | 状態 = `WordArena` + `SchedState` (添字だけ、`Clone`)。出力 (stdout) は状態に含めない。乱数の seed は変数としてアリーナにある。B-9 で M1 のうちに確認する |
| M5 JIT | MIR の全演算に幅・符号・2/4 値が明示されている (実行系は幅を決めない)。プロセスは (ブロック ID) で再開する状態機械。ランタイムのサービス (書き込みの通知、NBA の予約、待ち合わせ、システムタスク) は `RtCtx` の少数のメソッドに集約し、JIT からは `extern "C"` の薄い包みで呼べる形にする |
| M6 並列 | 実行順の規則 (§6.5) をキー (時刻、領域、通し番号) で定義し、通し番号を後でパーティション単位に分けられるようにする。`$display` の出力は `OutputSink` 経由にし、M6 でパーティションごとのバッファに替えられるようにする |
| M3/M7 DPI | 関数呼び出しは MIR の `Call` (関数 ID)。2 値の引数はアリーナの配置のまま渡せる (M0 D-1)。時間を消費する export task (M7) は、MIR のタスク呼び出しの中断と同じ仕組み (呼び出しスタックを `SchedState` に持つ) の上に作る |
| M4 デバッグ API | 信号ごとに階層名、宣言の位置、配置、ドライバを `MirDesign` に持つ。VCD (M1) はこの表から作る |

### 2.6 性能について
M1 は正しさを優先する。ただし、作り直しが要る形は避ける。
- パーサとプリプロセッサは、生成した 10 万行のファイルを release で 3 秒以内に処理する (受け入れ基準 S-6)。
- インタプリタは、100 万サイクルのカウンタの実行が release で 60 秒以内 (B-11。病的な遅さを検出するための緩い上限)。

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
- **キーワード化の時期**: 字句解析器は単語を識別子として返し、プリプロセッサが出力するときに、**その位置で有効なキーワード表** (`` `begin_keywords`` の入れ子、§22.14) でキーワードにする。マクロ本体のトークンは使われた位置の表で解釈する (**計画上の判断**。規格の記述を確認できなかったので、sv-tests の 22.14 系のテストで確認する)。
- **既定のキーワード表** (`` `begin_keywords`` が無い場合): オプションで決める。既定は VCS に合わせて「`-sverilog` 指定時、または拡張子 `.sv`/`.svh` のファイルは 1800-2023、それ以外 (`.v`) は 1364-2005」とする (**要マネージャ確認 U-3**、[要VCS確認 V-25])。
- **数値リテラル**: 字句解析ではサイズ・基数・数字を別トークンに切り、値は sema が `svsim_logic::literal` で求める。`'0 '1 'x 'z` (SV) は `UnbasedUnsized` として切り出す (パーサは `UN` 診断)。
- エラー (閉じていない注釈・文字列、不正な文字) は `LX` 診断を出して `Unknown` トークンで続ける。

### 3.2 プリプロセッサ (`svsim-preproc`)
```rust
pub struct PreprocOptions {
    pub incdirs: Vec<PathBuf>,                    // +incdir+ の順に探す (§22.4)
    pub defines: Vec<(String, Option<String>)>,   // +define+NAME=VAL (コマンドラインの定義は仮想ファイル)
    pub default_keywords: fn(&Path) -> KeywordVersion, // §3.1 の既定
    pub max_include_depth: u32,                   // 既定 200。超えたら PP 診断 (再帰 include の検出)
    pub max_expansion_depth: u32,                 // 既定 1000。再帰マクロの検出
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
- **トークン単位のプリプロセッサ**。マクロ本体は定義時にトークン列として保存し、使うときに引数を代入する。
  - `` ` ` `` (トークンの連結) と `` `" `` (文字列化) で新しくできる綴りは、`FileOrigin::MacroExpansion { call_site, def_site }` の仮想ファイルに書いて `Span` を与え、字句解析をやり直す。
  - それ以外の展開後のトークンは、綴りの場所 (マクロ本体の定義位置、または実引数の位置) の `Span` をそのまま持ち、`expn` で展開表を指す。
- **ロスレス**: 指令 (`` `define ... `` の行全体、`` `ifdef`` 等) と、偽の条件の中のテキスト (`DisabledText`)、マクロの使用 (`` `FOO(a, b) `` の綴り全体) はトリビアとして次のトークンに付ける。
  展開されたトークンには `TokenFlags::FROM_EXPANSION` を付ける。
  **ファイル F の再構成** = TokenStream を先頭から見て、「F 由来で展開外のトークン」のトリビアと綴りを並べたもの。これが F の元のバイト列と一致する (受け入れ基準 S-3)。include されたファイルも同じ規則で再構成できる。
- **`` `include``** (§22.4): `"file"` はまず include している側のファイルのディレクトリ、次に `+incdir+` の順。`<file>` は `+incdir+` だけ (§22.4 の `<>` は処理系定義の場所。M1 は incdir と同じに扱う)。マクロで作ったファイル名 (`` `include `FOO``) も受ける (sv-tests 22.4--include_via_define)。ファイルは `FileOrigin::Include { path, from }` で `SourceMap` に登録する。
- **`` `line``** (§22.12): 行番号とファイル名の付け替えを `SourceMap` に登録する (`SourceMap::add_line_directive` を T22 で追加)。診断の表示に使う。
- **`` `timescale``** (§22.7): 値を検査 (1/10/100 と s/ms/us/ns/ps/fs、精度 ≤ 単位) し、`DirectiveStateTable` に記録する。どのモジュールに効くかは sema がモジュールの `module` キーワードの位置で引く。
- **`` `resetall``** (§22.3): `` `timescale``、`` `default_nettype``、`` `celldefine``、`` `unconnected_drive`` 等を既定に戻す。マクロ定義は消さない。
- **`` `pragma``** (§22.11): 構文を検査して記録するだけ。`protect` (IEEE 1735) は M1 では `UN` 診断 (暗号化 IP の扱いは後のマイルストーン、PLAN §10.3)。
- **未定義のマクロ**の使用、引数の数の誤り、`` `endif`` の不足などは `PP` のエラー診断。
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
pub struct ParseOptions { pub fuel: u64 }
pub fn parse_file(input: PreprocessedTokens<'_>, opts: &ParseOptions, diags: &mut DiagSink) -> SyntaxTree;
```
- **手書きの再帰下降 + 式は Pratt**。優先順位と結合性は §11.3.2 の演算子の優先順位 (未検証) に従う。
  - 単項 `+ - ! ~ & ~& | ~| ^ ~^ ^~` > `**` > `* / %` > `+ -` > `<< >> <<< >>>` > `< <= > >=` > `== != === !==` > `&` > `^ ^~ ~^` > `|` > `&&` > `||` > `?:` (右結合)。`**` の結合性は規格の表で確認する (左結合と記憶しているが未検証。T5 で sv-tests の 11.x のテストと Icarus で確認する)。
  - `<=` は文の位置ではノンブロッキング代入、式の中では比較 (文法の位置で区別する)。
- **ファイル構成** (並列実装のための分割): `parser/mod.rs` (カーソル、期待、回復、イベント)、`parser/expr.rs` (式、範囲、リテラル、連結、呼び出し)、`parser/types.rs` (データ型、ネット型、宣言、パラメータ)、`parser/stmt.rs` (文、タイミング制御)、`parser/module.rs` (モジュール、ポート、インスタンス、generate、ゲート、specify の読み飛ばし、関数・タスク)。
- **エラー回復**:
  1. 期待したトークンが無い場合、それが `;` `)` `end` 等の閉じ記号なら「挿入したことにして」続ける (fix-it 付きの診断)。
  2. それ以外は、その構文の**同期集合** (文なら `;` `end` `endmodule` と文の先頭のキーワード、モジュール項目なら `;` `endmodule` と項目の先頭のキーワード、最上位なら `module` 等) まで読み飛ばし、`Error` ノードにまとめる。
  3. 連鎖する誤りを減らすため、回復した後は、トークンを 1 つ正常に消費するまで新しい構文エラーを出さない。
  4. 1 ファイルの構文エラーが 100 件を超えたら打ち切る (診断を 1 件出す)。
- **SV の構文の扱い**: SV のキーワード (`logic`、`always_ff`、`typedef`、`class` 等) や SV の演算子 (`++`、`+=`、`'{` 等) に出会ったら、`UN0001` (「SystemVerilog の構文 X は M3 で対応」) を出して回復する。コーパスではこれを「未対応」として数える (§8.2)。
- **`specify`/`endspecify`**: 中身を読み飛ばし、`SpecifyBlock` ノードにする (PLAN の非目標「specify は無視」)。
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
- **名前解決** (モジュールの中): ブロックのスコープ (§9.3.4 の名前付きブロック、関数・タスク) を入れ子で解決する。モジュール外の名前 (下向きの階層名) はエラボで解決する。
- **暗黙のネット** (§6.10、`` `default_nettype``、§22.8): ポート接続や連続代入の左辺に未宣言の識別子があれば、`default_nettype` の型の 1 ビットのネットを宣言する。`none` なら `SM` エラー。
- **宣言の位置**: 使う前に宣言されていない変数は `SM` エラー (Verilog の規則)。寛容モード (`--compat=vcs`) は後のマイルストーンで追加。
- HIR では**幅を決めない** (範囲の式はパラメータに依存しうるため)。

### 4.2 定数評価 (`svsim-sema::consteval`)
```rust
pub enum ConstValue { Int { v: LogicVec, signed: bool }, Real(f64), Str(Vec<u8>) }
pub fn eval_const(cx: &TyCx<'_>, e: TExprId) -> Result<ConstValue, ConstError>;
```
- 型検査済みの式 (`TExpr`、§4.3) を `svsim-logic` の層 3 で評価する。幅・符号は型検査が決めた通り。
- 定数関数 (§13.4.3、Verilog-2005 の constant function) は M1 で対応する (パラメータの計算でよく使う。`$clog2` の代わりに使う古いコードが多い)。燃料付き。
- X/Z を含む値を範囲やループ回数に使ったら `SM` エラー。`$clog2` の X/Z は V-10。

### 4.3 型検査と幅・符号の決定 (`svsim-sema::typeck`) — 本計画の要点
**どこで決めるか**: §11.6 (ビット長) と §11.8 (符号・評価の手順) は、`svsim-sema::typeck` で**特殊化ごと** (モジュール × パラメータ値) に適用する。
エラボ (§4.5) がパラメータを確定させたあと、特殊化ごとに `typeck` を呼ぶ。結果は**型付きの式木 `TExpr`** で、
- すべてのノードに `VType` (幅、符号、2/4 値、実数) が付き、
- 文脈で決まる拡張・切り詰め・実数変換は **明示的な変換ノード** (`Conv`) として挿入されている。

したがって、MIR・インタプリタ・JIT は幅も符号も決めない。M0 の「`svsim-logic` は幅を決めない」(M0 plan §3.6) は、ここで呼び出し側の責務として果たされる。

```rust
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VType { Int { width: u32, signed: bool, four_state: bool }, Real, Event, Void }
pub struct TExpr { pub kind: TExprKind, pub ty: VType, pub span: Span }
pub enum TExprKind {
    Const(ConstId), Signal(SigRef), Unary { op, arg }, Binary { op, lhs, rhs },
    Shift { op, value, amount /* 自己決定 */ }, Pow { base, exp /* 自己決定 */ },
    Compare { op, lhs, rhs, signed: bool /* 比較の中で決めた符号 */ },
    Logical { op, lhs, rhs }, Reduce { op, arg }, Cond { c, t, e },
    Concat(Vec<TExprId>), Repl { count: u32, items }, Select { base, idx: SelectKind },
    Call { subr, args }, SysCall { id: SysFuncId, args },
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
3. **上から下**: 文脈決定のオペランドに、決まった幅と符号を伝える。葉 (またはそれ以上伝わらない自己決定の境界) で `Conv::Extend { signed: 元のオペランドの符号 }` を挿入する。
4. **実数** (§11.8.1 の実数の規則): オペランドのどれかが実数なら、その演算は実数。整数のオペランドは `ToReal` で変換する。実数の結果を整数の文脈で使うときは `RealToInt`。
5. **代入の最後**: 左辺の幅に `Truncate` (または `Extend`)。左辺が 2 値なら `ToTwoState`。
6. **比較**: オペランドを max(L(i), L(j)) に拡張するのは比較の中だけ。両方が符号付きのときだけ符号付きで比べる。結果は 1 ビット符号なし。
7. **混在** (M0 plan §3.5.1): 自己決定の 4 値オペランドがあれば、その演算は 4 値で評価する (`four_state: true`)。

- ユニットテストは、§11.6/§11.8 の規則ごとに「式 → 各ノードの (幅、符号)」の表で書く (受け入れ基準 B-2)。
- 診断: 幅の不一致の警告 (代入での切り詰め、ポート幅の不一致、§23.3.3)、サイズ付きリテラルの切り詰め (`truncated`、V-18)、サイズなしリテラルが 32 ビットを超える (V-11、警告)、幅 > `MAX_WIDTH` (エラー。持ち越し作業)。

### 4.4 文の検査
- `if` の条件、`while` の条件、`?:` の条件は自己決定で評価し、真理値 (§12.4: X/Z は偽) にする。
- `case` (§12.5): 式と全ての項目の幅を、それらの最大に揃える (§12.5 の規則、未検証)。符号は全部が符号付きのときだけ符号付き。比較は `===` 相当、`casez`/`casex` は M0 のカーネル。
- `repeat (n)` の回数が X/Z なら 0 回 (§12.7.2、未検証)。
- 関数の中のタイミング制御、関数からのタスク呼び出しは `SM` エラー (§13.4)。
- 手続きの中のネットへの代入、連続代入の左辺の変数は `SM` エラー (§10.3, §10.4)。

### 4.5 エラボレーション (`svsim-elab`)
```rust
define_index!(pub struct InstId;); define_index!(pub struct SpecId;);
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
                      pub port_conns: Vec<PortConn>, pub hier_name: String, pub span: Span }
pub fn elaborate(hir: Arc<Hir>, opts: &ElabOptions, diags: &mut DiagSink) -> Option<ElabDesign>;
```
- **トップ** (§23.3.1): `--top` が無ければ、どこからもインスタンス化されないモジュールをすべてトップにする (名前のバイト順)。
- **パラメータ** (§23.10.2, §6.20.2): 親の文脈で上書きの式を評価し、子の既定値の式を (上書き後の値を使って) 宣言順に評価する。`localparam` は上書き不可。型 (範囲・符号) の規則は §6.20.2 (未検証)。
- **特殊化の共有**: パラメータ値の列が同じインスタンスは同じ `SpecId` を使う (型検査を 1 回で済ませる)。
- **階層名** (§23.6): 下向きの参照を、そのプロセスのインスタンスからたどって信号に解決する。
- **再帰的なインスタンス化**の検出、深さの上限 (燃料) を設ける。
- **timescale** (§3.14, §22.7): モジュールに `` `timescale`` が無ければ `--timescale` の値、それも無ければ既定値 (暫定 1s/1s、[要VCS確認 V-19])。一部のモジュールにだけ `` `timescale`` がある場合は警告 (VCS はエラーにするかもしれない、V-19)。

---

## 5. MIR (M1b、`svsim-mir`)

### 5.1 全体
```rust
define_index!(pub struct SignalId;); define_index!(pub struct ProcId;); define_index!(pub struct FuncId;);
define_index!(pub struct BlockId;);  define_index!(pub struct TempId;); define_index!(pub struct SensId;);
define_index!(pub struct DriverId;); define_index!(pub struct MirScopeId;); define_index!(pub struct FmtId;);
pub struct MirDesign {
    pub layout: ArenaLayout,                           // M0 の WordArena の配置
    pub signals: IndexVec<SignalId, SignalInfo>,
    pub procs: IndexVec<ProcId, Proc>,
    pub funcs: IndexVec<FuncId, Func>,                 // 関数とタスク
    pub sens: IndexVec<SensId, SensList>,              // 待ち合わせの条件 (@(...) ごと)
    pub consts: ConstPool,                             // 定数のワード列
    pub formats: IndexVec<FmtId, FormatSpec>,          // 前もって解析した $display の書式 (§6.4)
    pub scopes: IndexVec<MirScopeId, ScopeInfo>,       // 階層名、種類 (インスタンス/ブロック/サブルーチン)、timescale
    pub drivers: IndexVec<DriverId, DriverInfo>,
    pub init: Vec<InitAction>,                         // 時刻 0 の前の初期化 (§5.5)
    pub time_precision: TimeExp,
    pub debug: DebugInfo,                              // 命令 → Span の表
}
pub struct SignalInfo { pub name: Symbol, pub scope: MirScopeId, pub kind: SignalKind /* Var | Net | Event */,
                        pub ty: VType, pub storage: Storage, pub span: Span, pub drivers: Vec<DriverId> }
pub struct Storage { pub off: WordOffset, pub array: Option<ArrayLayout> }
```

### 5.2 プロセスと命令
```rust
pub struct Proc { pub kind: ProcKind /* Initial | Always | ContAssign | PortConn | ForkChild */,
                  pub scope: MirScopeId, pub body: Body, pub state: WordOffset /* 再開位置などのワード */,
                  pub static_sens: Option<SensId> /* 連続代入: 永続の感度 */, pub span: Span }
pub struct Body { pub blocks: IndexVec<BlockId, Block>, pub entry: BlockId, pub temps: IndexVec<TempId, TempInfo> }
pub struct Block { pub insts: Vec<Inst>, pub term: Terminator }
pub enum Operand { Const(ConstRef), Sig(SigPlace), Temp(TempId) }
pub enum Place { Sig(SigPlace), Temp(TempId) }        // SigPlace = 信号 + (静的な) 選択、または動的な添字
pub enum Inst {
    /// 演算。全オペランドの幅・符号・2/4 値は TExpr から写したもので、実行系は判断しない。
    Op { dst: Place, op: MirOp, args: SmallArgs, ty: VType },
    /// 信号への書き込み (変化の検出と待ち合わせの起動を伴う)。
    Store { dst: SigPlace, src: Operand, driver: Option<DriverId> },
    /// ノンブロッキング代入の予約 (値はこの時点で評価済み、§10.4.2)。delay: 代入内遅延 (§9.4.5)。
    ScheduleNba { dst: SigPlace, src: Operand, delay: Option<Operand> },
    /// 名前付きイベントの起動 (§15.5.1)。
    Trigger { ev: SignalId },
    SysTask { id: SysTaskId, args: Vec<SysArg> },      // $display 等 (§6.4)
    Call { func: FuncId, args: Vec<Operand>, rets: Vec<Place> }, // 時間を消費しない関数
}
pub enum Terminator {
    Jump(BlockId),
    Branch { cond: Operand /* 1 ビット。X/Z は偽 */, then_: BlockId, else_: BlockId },
    Switch { kind: CaseKind, sel: Operand, arms: Vec<(Vec<Operand>, BlockId)>, default: BlockId },
    // ---- 中断点 (状態機械の境界) ----
    Delay { amount: Operand, region: DelayRegion /* #0 は Inactive */, resume: BlockId },
    WaitEvent { sens: SensId, resume: BlockId },
    WaitCond { cond_block: BlockId /* 条件を評価するブロック */, sens: SensId, resume: BlockId },
    Fork { children: Vec<ProcId>, join: BlockId },
    CallTask { func: FuncId, args: Vec<Operand>, rets: Vec<Place>, resume: BlockId },
    Return, Halt,
}
```
- **中断点は終端命令だけ**。基本ブロックの途中では中断しない。したがって、プロセスの状態は「再開するブロック ID」と「アリーナの値」だけで決まる。
- **一時値**はプロセスごとにアリーナに静的に確保する (`TempInfo { ty, off }`)。中断をまたいで生きる一時値があっても、アリーナにあるので再開できる。M5 の JIT は、中断をまたがない一時値をレジスタに置く最適化をしてよい (MIR に生存区間の情報を足す)。
- **`@*`** (§9.4.2.2): 文の中で読まれる信号 (関数の引数の式を含み、関数の本体の中は含まない、未検証) の集合を `SensList` にする。
- **`wait (expr)`** (§9.4.3): 条件を評価し、真なら続行、偽なら条件に現れる信号の変化で再評価する。
- **連続代入**は `ProcKind::ContAssign` の小さなプロセス (本体 = 右辺を評価して `Store`) で、`static_sens` (右辺の信号) が変化すると Active に入る。時刻 0 に 1 回評価する (§10.3、未検証)。

### 5.3 信号の配置 (アリーナ)
- packed の値 1 個は M0 の配置の契約どおり (4 値は `2·nw` ワード、2 値は `nw` ワード)。
- **実数** (`real`/`realtime`) は 1 ワード (`f64` のビット列)。`time` は 64 ビット 4 値 (2 ワード)、`integer` は 32 ビット符号付き 4 値。
- **unpacked 配列** (M0 で「M1 で決める」とした件) — **M1 の判断**: 要素ごとに packed の配置をそのまま並べる (要素の間隔 = 要素のワード数)。
  ```rust
  pub struct ArrayLayout { pub dims: Vec<(i64, i64)> /* 宣言の範囲 */, pub elem_words: u32, pub packing: ElemPacking }
  pub enum ElemPacking { Words /* M1 */, /* M5 候補: Dense8, Dense16, Dense32 */ }
  ```
  理由: (1) 要素のビューが `from_planar` でそのまま作れ、カーネルを直接使える。(2) M1 は正しさ優先。
  欠点: `reg [7:0] mem [N]` が必要量の 16 倍 (4 値) になる。M0 plan §3.2 の「狭い要素を密に詰める」方針は、`ElemPacking` の列挙子を足す形で M5 に回す (配置を使う箇所は `ArrayLayout` のメソッドだけにする)。**計画レビューでの確認を求める**。
- **初期値**: 4 値の変数は X、2 値は 0 (M3)、実数は 0.0、ネットはドライバが無ければ Z (§6.8、§6.6、未検証)。`WordArena` は 0 で初期化されるので、MIR の `init` が `fill(X)` する (M0 plan §4.4 の約束)。
- **配列のアドレス計算** (§11.5.2): 範囲外・X の添字の読み出しは X (4 値)、書き込みは無視 (§11.5.1, §7.4.6、未検証)。

### 5.4 関数・タスク
- `static` (既定) の関数・タスクの引数と局所変数はアリーナに静的に置く。複数のプロセスから同時に呼ばれたタスクは記憶域を共有する (Verilog の意味論)。
- **呼び出しの制御** (戻り先) は呼び出したプロセスのものなので、`SchedState` のプロセスごとの**呼び出しスタック** (`Vec<Frame { func, resume: BlockId, locals: Option<FrameRef> }>`) に積む。添字だけで、`Clone` できる。
- `automatic` の関数・タスク (§13.4.2, §13.3.1) は、局所変数をフレーム領域 (`FrameArena`: 伸びるワード列。スナップショットの対象) に確保する。再帰呼び出しの深さの上限 (既定 10000) を超えたら `RT` エラー。
- 時間を消費しない関数の呼び出しは `Inst::Call` (ブロックの途中)、タスクの呼び出しは中断しうるので `Terminator::CallTask`。

### 5.5 時刻 0 の初期化の順序
1. 全信号の初期値 (§5.3)。
2. 変数宣言の初期化子 (`reg a = 1;`) を、インスタンスの前順、モジュール内の宣言順に実行する。1800 では、変数宣言の初期化はどのプロセスよりも前に行う (§6.8、未検証)。Verilog-2005 ではこれが `initial` と同じ扱いで競合があった。[要VCS確認 V-27]
3. プロセスを §6.5 の順で Active に入れる。

### 5.6 ドライバとポート (M2 への準備)
```rust
pub struct DriverInfo { pub target: SignalId, pub kind: DriverKind /* ContAssign | PortConn | Proc */,
                        pub proc: Option<ProcId>, pub span: Span }
```
- エラボで、各ネットのドライバ (連続代入、出力ポート・入力ポートの接続) を集める。変数については、書き込むプロセスの集合を記録する。
- **ネットのドライバが 2 つ以上**あれば、M1 では `UN` 診断 (多重ドライバの解決は M2)。
- **ポート接続** (§23.3.3):
  - 実引数が幅と型の一致する単純なネット名 (または変数で、ポートの側がネット) のときは**ポートコラプス**: 同じ `SignalId` に統合する。`SignalInfo` には両方の名前を別名として残す (階層名での参照と VCD で使う)。
  - それ以外 (式、幅の違い) は `ProcKind::PortConn` の連続代入を挿入する (入力ポートは親 → 子、出力ポートは子 → 親)。幅の違いは §23.3.3 に従って拡張・切り詰め (警告)。
  - `inout` は M1 では `UN` 診断 (M2)。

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

### 6.2 スケジューラのアルゴリズム (§4.5 の参照アルゴリズムに沿う)
```
execute_simulation:
  初期化 (§5.5)
  while 未来の時刻スロットがある、または現在のスロットに事象がある:
    now = 最も早い時刻スロットの時刻
    Preponed (M1 では空)
    loop:
      while Active が空でない、または Inactive/NBA に移せるものがある:
        if Active が空でない:  1 件取り出して実行 (プロセスを中断点まで進める / 更新を反映する)
        elif Inactive が空でない: Inactive を全部 Active に移す
        elif NBA が空でない:      NBA を全部 Active に移す (更新事象として。予約された順)
      Observed, Reactive, Re-Inactive, Re-NBA (M1 では空。M7/M8 で使う)
      if Active..Re-NBA がすべて空: break
    Postponed: $monitor, $strobe の表示 (§21.2.2, §21.2.3)
    now のスロットを捨てる
  $finish が呼ばれたら、その時点で (現在のスロットの残りを実行せずに) 終える [要VCS確認 V-22]
```
```rust
pub trait Backend {
    /// プロセスを次の中断点まで実行する。
    fn run_proc(&mut self, pid: ProcId, cx: &mut RtCtx<'_>) -> Suspend;
}
pub enum Suspend { Delay { ticks: u64, region: DelayRegion }, Wait(SensId), Fork { children: Vec<ProcId> },
                   Done, Finish { code: i32 }, Stop, Error(RuntimeError) }
pub struct RtCtx<'a> { /* &MirDesign, &mut WordArena, &mut SchedState, &mut dyn OutputSink, &mut FrameArena */ }
impl RtCtx<'_> {
    /// 信号に書く。値が変わったら待ち合わせを起こす (エッジの判定は svsim_logic::ops::edge)。
    pub fn store(&mut self, dst: SigPlace, src: ValueRef<'_>);
    pub fn schedule_nba(&mut self, dst: SigPlace, src: ValueRef<'_>, delay: Option<u64>);
    pub fn trigger(&mut self, ev: SignalId);
    pub fn sys_task(&mut self, id: SysTaskId, args: &[SysArgValue<'_>]) -> SysOutcome;
    pub fn now(&self) -> SimTime;
}
pub struct Simulation<B: Backend> { /* design, arena, sched, frames, backend, out */ }
impl<B: Backend> Simulation<B> {
    pub fn new(design: Arc<MirDesign>, backend: B, opts: SimOptions, out: Box<dyn OutputSink>) -> Self;
    pub fn run(&mut self) -> SimResult;                 // 終了理由、終了時刻、終了コード
    pub fn run_until(&mut self, t: SimTime) -> SimResult;
    pub fn snapshot(&self) -> SimSnapshot;              // WordArena + SchedState + FrameArena の複製
    pub fn restore(&mut self, s: &SimSnapshot);
}
```

### 6.3 スケジューラの状態 (`SchedState`)
- `active: VecDeque<Event>`、`inactive: Vec<Event>`、`nba: Vec<NbaUpdate>`、`future: BTreeMap<SimTime, TimeSlot>` (M1。時間ホイールは M5)、`seq: u64` (通し番号)。
- `waits: IndexVec<SignalId, Vec<Waiter>>` (動的な待ち合わせ。`Waiter { proc, sens, edge, gen }`)。プロセスが起きたら、同じ `SensList` の他の登録は世代番号 (`gen`) で無効にする (遅延削除。決定的)。
- `static_sens`: 連続代入の永続の感度 (信号 → プロセスの表。MIR から作る不変の表)。同じプロセスを同じ領域に二重に入れないためのフラグはアリーナに置く。
- NBA の値は `nba_values: Vec<u64>` のワード列にコピーして持つ (ポインタを持たない)。
- プロセスの呼び出しスタック、fork の join のカウンタ (アリーナ)、`$monitor` の状態 (前回の値のワード列)、`$random` の seed (引数が無い場合の内部 seed はアリーナの隠し変数)。
- **すべて添字とワード列だけ**で、`Clone` を実装する。M4 はこれを直列化してディスクに保存できる。

### 6.4 システムタスク (`svsim-runtime::systask`)
- **書式は MIR を作る時点で解析する** (書式文字列が定数の場合)。`FormatSpec` = 文字列片と変換指定 (`%5d` 等) の列。引数の数・種類の誤りは `SM` 診断になる。定数でない書式 (変数に入れた書式) は実行時に解析する。
- 数値の書式は `svsim_logic::fmt::format_int` (M0 §3.9 の規則)。`%e %f %g` は C の `printf` と同じ結果を出す自前の実装 (Rust の `format!` は `%g` と指数の表記が C と違うため)。`%t` は `$timeformat` の設定 (§20.4.2: 既定は単位 = 全体の精度、小数 0 桁、接尾辞なし、最小幅 20、未検証。[要VCS確認 V-20])。`%m` はスコープの階層名 (§21.2.1.6)。`%s` は 8 ビットずつの文字 (先頭の 0 のバイトの扱いは [要VCS確認 V-34])。`%v` (強度) は M2、`%u %z` は M3。
- 書式なしの引数 (`$display(a, b)`) は、`$display` なら 10 進、`$displayb` なら 2 進 …… で自動幅 (§21.2.1、未検証。[要VCS確認 V-23])。
- **`$monitor`**: 有効なものは 1 つだけ (後の呼び出しが置き換える)。引数の値 (`$time`、`$stime`、`$realtime` を除く) が前回の表示から変わっていれば、Postponed で表示する。最初の表示は呼んだ時刻のスロット。
- **`$strobe`**: 呼んだ時刻のスロットの Postponed で、その時点の値で表示する。
- **`$finish(n)`** (§20.2): n = 0 は何も表示しない、1 (既定) は時刻と位置を表示、2 はさらに統計 (M1 は 1 と同じ)。表示の形式は sv-sim 独自 (`$finish called at <time> (<file>:<line>)`)。差分テストではツール固有の行として除外する (§9.3)。
- **`$stop`** (§20.2): バッチ実行では「停止した」旨を表示して終了する (終了コード 0)。対話モードは M4。[要VCS確認 V-24] (**要マネージャ確認 U-4**)
- **`$random`** (§20.15.1): Annex N の C のコードと同じアルゴリズムを、規格の記述から自前で実装する。**Icarus (GPL) や Verilator (LGPL) のソースを写さない** (ライセンス)。seed 引数は inout の変数で、呼ぶたびに更新する。[要VCS確認 V-21]
- **`$readmemh`/`$readmemb`** (§21.4): 空白・注釈・`@アドレス`・`_`・x/z の数字。開始・終了アドレスの引数。データが範囲より少ない、アドレスが範囲外の場合は警告 ([要VCS確認 V-35])。ファイルが無ければ `RT` エラー (シミュレーションは続ける)。
- **出力** (`OutputSink`): 標準出力 (と `-l` のログファイル)。M6 でパーティション別のバッファに替えられるよう、出力はすべてこのトレイトを通す。

### 6.5 実行順の規則 (決定性)
規格は同じ領域の中の事象の順序を規定しない (§4.7)。決まっているのは §4.6 の 2 点 (begin-end 内の文は順に実行、同じプロセスの NBA は実行した順に反映) だけである。sv-sim は次の規則で**完全に決定的**にする。
1. 時刻 0 に開始するプロセス: (a) 連続代入とポート接続、(b) `initial` と `always` の順で、それぞれインスタンスの前順 (DFS) × モジュール内のソース順。
2. Active は FIFO。待ち合わせから起きたプロセスは、待ち合わせに登録した順 (= `Waiter` の登録順) で末尾に入る。1 回の書き込みで複数のプロセスが起きる場合も同じ。
3. Inactive (`#0`)、未来の時刻スロットの中も、予約した順 (`seq`)。
4. NBA は予約した順に反映する (§4.6 の要求を含む)。
5. Postponed の `$strobe` は呼んだ順、`$monitor` はその後。

この順序は Icarus と一致するとは限らない。差分テストの設計は**競合のないもの**にする (§9.2)。M6 では、この規則をパーティションの番号を含むキーに一般化し、シングルスレッドでも同じキーで実行する。

### 6.6 インタプリタ (`svsim-interp`)
```rust
pub struct Interp { scratch: Scratch, /* 一時のワード列 */ }
impl Backend for Interp { fn run_proc(&mut self, pid: ProcId, cx: &mut RtCtx<'_>) -> Suspend; }
```
- MIR のブロックを順に実行する (MIR 自体が線形の命令列なので、別のバイトコードには変換しない)。
- 幅 ≤ 64 は層 1 (`L64` と `_l64` 関数)、幅 > 64 は層 2 のスライスカーネルを、アリーナ上のビューで呼ぶ (`WordArena::disjoint_mut` で dst と src を同時に取る)。
- 燃料 (命令数) を持ち、0 になったら `Suspend::Error(Fuel)` を返す。**同じ時刻のデルタの回数の上限** (`--max-delta`、既定 10^6) も設け、0 遅延の無限ループを `RT` エラーにする (Icarus はこの場合止まらない)。
- インタプリタは状態を持たない (`Scratch` は作業領域だけ)。プロセスの状態はすべてアリーナと `SchedState` にある。

### 6.7 VCD (`svsim-runtime::vcd`、§21.7)
- `$dumpfile`、`$dumpvars(levels, scope_or_signal...)` (引数なしは全部)、`$dumpon`/`$dumpoff` (オフの間は x を出す、§21.7.1、未検証)、`$dumpall`、`$dumpflush`、`$dumplimit`。
- ヘッダ: `$date` (決定性のため固定文字列か省略。`--vcd-date` で現在時刻)、`$version sv-sim <版>`、`$timescale` (全体の精度)、`$scope module` / `$var` (`wire`/`reg`/`integer`/`real`/`event`/`time`、識別子コードは信号の番号から決定的に作る)、`$upscope`、`$enddefinitions`、`$dumpvars` の初期値。
- 値: 1 ビットは `0!`、ベクタは `b1010 !` (先頭の 0 は省略してよい、§21.7.2、未検証)、実数は `r1.5 !`。
- **記録の時期**: 各時刻スロットの Postponed で、そのスロットで変化した信号の最終値だけを出す (同じスロット内のグリッチは出さない)。比較は「信号ごとの (時刻、最終値) の列」で行う (§9.3)。
- CLI の `--vcd <file>` は、設計に `$dumpvars` が無くても全信号を出す (デバッグ用)。

---

## 7. CLI と driver (M1b で完成)

### 7.1 コマンド
```
svsim run [オプション] <ファイル>... [+plusarg ...]     コンパイルして実行する
svsim preprocess [オプション] <ファイル>...              プリプロセスの結果を出す (M1a)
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
  --vcd <file>  --max-delta <n>  --fuel <n>  --diag-format human|json  --jobs <n>
```
- `-v`/`-y`/`+libext+` (VCS のライブラリの探索) は業務の filelist でよく使われるので M1 で入れる。未解決のモジュールの名前から、`-y` のディレクトリの `<名前><libext>` を探す。
- 意味のない VCS のオプション (`-full64`、`-debug_access+all`、`-kdb`、`-lca` 等) は警告して無視する (PLAN §10.4)。それ以外の未知のオプションはエラー (終了コード 2)。
- `+` で始まり上のどれでもない引数は plusarg として `$test$plusargs`/`$value$plusargs` に渡す。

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
| Elaborate | + sema、エラボ、MIR | エラー診断が 0 件 | M1-T18 |
| Simulate | + 実行 (燃料と最大シミュレーション時刻の上限付き) | 実行時エラーが無く、出力の `:assert:` がすべて真 (sv-tests の規約、§8.4) | M1-T18 |
| Compare | ivtest のゴールド (§8.5) | 正規化した出力がゴールドと一致 | M1-T20 |

- runner は `catch_unwind` で panic を捕まえ、`Fail { category: "panic", .. }` にする (受け入れ基準は panic 0 件)。
- 時間切れは燃料で判定し (壁時計を使わない)、`Timeout` にする。結果が実行環境の速さに依存しないので、決定的になる。
- **新しい結果の種類** `StageOutcome::Unsupported { feature: String }`: 最初のエラー診断が `UN` コードのとき。M0 の `NotImplemented` (runner が無い) と区別する。

### 8.2 判定規則の見直し (持ち越し作業)
M0 の暫定規則 (「`target` までのどこかで `Fail` なら期待どおり」) を、次のように変える。
- `should_fail` のケース: `target` 以前の段階で `Fail` (`UN` 以外のエラー) が出たら `AsExpected`。`Unsupported` で止まったら `Undetermined` (未対応の機能のせいで「正しく失敗した」と数えない)。
- `should_fail` でないケース: `target` まで全部 `Pass` なら `AsExpected`、`Fail` なら `Unexpected`、`Unsupported`/`NotImplemented`/`Skipped`/`Timeout` なら `Undetermined`。
- UVM のケース (タグに `uvm` を含む 104 件): UVM のライブラリを取得していないので、Preprocess の前に `Skipped { reason: "uvm library not available" }`。
- `summary.json` に `Unsupported` の機能別の件数を足す (どの未実装機能が多いかを見るため、PLAN §10.1)。

### 8.3 M1 部分集合 (Parse の合格率の分母)
sv-tests は大半が SV の機能のテストで、M1 のパーサの範囲 (Verilog-2005) では読めない。合格率の目標は次の規則で決める部分集合に対して置く。
- **規則**: ファイルを 1800-2023 のキーワード表で字句解析し、(a) 1364-2005 に無いキーワード、(b) SV にしか無い演算子・区切り (`++ -- += -= *= /= %= &= |= ^= <<= >>= <<<= >>>= :: '{ ' ( (キャスト) ->> ==? !=? ##` 等)、(c) `'0 '1 'x 'z` のどれも含まないケース。`uvm` タグのケースは除く。
- svsim-corpus に `svsim-corpus subset sv-tests --rule m1 > corpus/subsets/sv-tests-m1.txt` を足し、結果 (ケース ID の一覧。ソースの内容は含まない) をコミットする。
- 計画時に別の簡易な方法 (注釈と文字列を除いて単語を数える) で見積もった件数は **約 235 件** (chapter-22 が 73 件、chapter-20 が 35 件 等)。T7 の実装の結果と大きく違えば、マネージャに報告する。
- テスト計画エージェントは、この一覧を独立のスクリプトで検算する。

### 8.4 sv-tests の `:assert:` 規約
sv-tests の Simulate の判定は、出力の行の `:assert: (<式>)` を Python の `eval` で評価する (sv-tests の `tools/logparser.py`)。sv-sim は **`eval` を使わず**、小さな評価器で `True`/`False`、整数、`== != < <= > >=`、`and`/`or`/`not`、括弧だけを受け付ける。それ以外の形は `Fail { category: "assert-unparsable" }`。

### 8.5 ivtest (Icarus のテストスイート) の取り込み (M1-T20、計測のみ)
- マニフェストに `ivtest` を追加する: `git = "https://github.com/steveicarus/iverilog"`、`rev` は v13_0 のコミット `dfeee909ed9f20b4870dd93423156c0170c0e1ff` (計画時に `git ls-remote` で確認)、`sparse = ["ivtest/"]`。ライセンスは GPL (取得するだけで取り込まないので CLAUDE.md §3 に反しない。T20 で `ivtest/COPYING` を確認して記入する)。
- アダプタ `kind = "ivtest"`: `regress-vlg.list` を読む。行の形は `<名前> <種類>[,<iverilog の追加引数>] <ディレクトリ> [<ゴールド>]`。種類は `normal` (実行して、ゴールドがあればゴールドと比較、無ければ出力に `PASSED` があること — `vvp_reg.pl` の規則を T20 で確認する)、`CE` (コンパイルエラーが期待)、`CO` (コンパイルだけ)、`RE` (実行時エラーが期待)。固定コミットでは `normal` 1456 件、`CE` 218 件 (計画時の集計)。
- `-g2005-sv` 等の追加引数を持つケースは SV のテストなので、M1 では `Skipped`。
- M1 は**計測だけ** (合格率の目標は M2、PLAN §11)。ゴールドは Icarus の出力なので、Icarus を手元に置かずに差分テストの材料が増える。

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

## 9. 差分テスト (Icarus / Verilator)

### 9.1 環境の制約と方針
- この開発環境には iverilog も verilator も無い。apt でのインストールは権限で拒否されたことがある。
- 計画時に確認した事実: github.com への HTTPS (git) は通る。ftp.gnu.org は代理で拒否される。gcc/g++/make/bison/autoconf/cmake/perl/python3 はあるが、**flex と gperf が無い** (Icarus のソースからのビルドには両方が要る)。OS は Ubuntu 24.04 (apt の iverilog は 12.0、verilator は 5.020)。
- そこで、**Icarus が手元に無くても回る形**を基本にする。

| 方式 | 内容 | 採否 |
|---|---|---|
| **A. 期待出力をコミットし、CI で Icarus と照合** | 設計集 (`tests/designs/`、自作の小さな設計) の Icarus の出力を `expected.icarus.txt` としてコミットする。sv-sim の差分テストは期待出力と比べるだけなので、Icarus は要らない。CI の `icarus-golden` ジョブ (GitHub Actions の ubuntu で `apt install iverilog`) が、全設計の期待出力を作り直して、コミットされたものと一致することを検査する。期待出力の作成・更新は、このジョブの成果物 (artifact) をマネージャが取り込む | **採用 (基本)** |
| B. ivtest のゴールド (§8.5) | 取得するだけで、Icarus の出力が数百件手に入る | 採用 (M1 は計測のみ) |
| C. 手元に Icarus を置く | (C1) YosysHQ の oss-cad-suite (github のリリース、ビルド済み。iverilog と verilator を含む) をスクラッチに展開、(C2) `apt-get download` + `dpkg -x` で root なしに展開、(C3) flex/gperf/iverilog をソースからビルド (gperf は GNU のサイトが通らないので github のミラーが要る) | **要ユーザ確認 U-2** (どれも外部のバイナリやソースを取得して実行するので、許可を得てから)。許可が無ければ A と B だけで進める |
| D. Verilator | CI の別ジョブ (`apt install verilator`、`--binary --timing`)。2 値のシミュレータなので、X/Z を出さない設計 (`meta.toml` の `verilator = true`) だけで比べる | 採用 (補助。不一致は警告のみで CI を落とさない) |

### 9.2 設計集 (`tests/designs/`)
```
tests/designs/<name>/
  top.v (と他の .v)         自作の設計とテストベンチ (Verilog-2005 の範囲。競合なし)
  meta.toml                 top、引数、verilator = bool、known_diff = ["V-8"] 等
  expected.icarus.txt       Icarus 12.0 の出力 (CI のジョブが作る)
  expected.vcd.icarus       (VCD を比べる設計だけ)
  expected.svsim.txt        (known_diff がある場合だけ。sv-sim の期待出力と、差の理由)
```
- 最低 30 本 (受け入れ基準 B-1)。カバーする内容: カウンタ (同期・非同期リセット、ロード付き)、同期 FIFO (メモリ配列、full/empty)、シフトレジスタ、LFSR、ALU (`case`)、優先エンコーダ (`casez`/`casex`)、FSM、`$readmemh` のメモリ、タスクでバスを駆動するテストベンチ、`automatic` の再帰関数、ブロッキングとノンブロッキングの使い分け (スワップ)、`#0`、代入内遅延、名前付きイベント、`wait`、`fork`/`join`、`$monitor`/`$strobe`、全表示書式と幅指定、実数演算と `%f %e %g`、timescale の組み合わせと `%t`/`$timeformat`、パラメータの上書きと位置・名前のポート接続、ポート幅の不一致、下向きの階層参照、X の伝搬 (未初期化、`if`/`case` の X)、符号付き演算、シフト、範囲外の部分選択、0 除算、`repeat` の X、`@*` の組合せ回路、`$random(seed)`、plusargs。
- **設計集は、sv-sim の実装を読まない別の実装エージェントが書く** (M0 の参照モデルと同じ考え方。M1-T9)。
- **競合の禁止**: 同じ時刻に、同じ変数を複数のプロセスが読み書きする設計を入れない (§6.5)。テストベンチの刺激はクロックの反対のエッジ、または NBA で与える。

### 9.3 比較と正規化 (`svsim-difftest`)
- 標準出力を行ごとに比べる。比べる前に次の行を除く: Icarus の `VCD info: dumpfile ... opened for output.`、`<file>:<line>: $finish called at <t> (<unit>)`、`... $stop called at ...`、sv-sim の `$finish`/`$stop` の行。
- 終了コードは比べない (Icarus の `vvp -n` と sv-sim で意味が違うため)。
- VCD は、両方を解析して「信号の階層名 → (時刻、その時刻の最終値) の列」にして比べる (識別子コード、ヘッダ、`$dumpvars` の書き方の違いは無視)。
- `known_diff` に VCS 確認リストの ID があれば、`expected.svsim.txt` と比べる。既知の差は §12 の表 (Icarus が規格と違う挙動: 例 V-8) に限る。
- 差分テストは `cargo test -p svsim-cli --test diff_designs` で走る (Icarus 不要)。

### 9.4 CI に足すジョブ
| ジョブ | 内容 | 失敗時 |
|---|---|---|
| `icarus-golden` | `apt install iverilog` → `scripts/difftest/gen-icarus.sh` で全設計の期待出力を作る → `git diff --exit-code tests/designs` → 成果物として期待出力を上げる。VCS 確認用テスト集 (§11) の V 版も Icarus で実行し、ログを成果物にする | CI を落とす |
| `verilator-diff` | `apt install verilator` → `verilator = true` の設計を実行して期待出力と比べる | 警告 (落とさない) |
| `corpus-parse` (定期 + 手動) | sv-tests を取得し、Preprocess/Parse (M1b 以降は全段階) を実行、`summary.json` を成果物にし、§10 の合格率の下限を検査する | 落とす |
- action は M0 と同じくコミット SHA で固定する。apt の版は記録する (`iverilog -V` をログに出す)。

---

## 10. 受け入れ基準

### 10.1 共通 (M1a と M1b の両方で確認)
- A-1 rustc 1.97.0 で `cargo build/test --workspace --locked`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`、`cargo deny check licenses bans sources` が通る。
- A-2 GitHub Actions の CI (既存ジョブ + §9.4 で足したジョブ。`verilator-diff` を除く) が緑。
- A-3 全 crate のルートに `#![forbid(unsafe_code)]`。M1 で追加したコードに `unsafe` が無い。外部依存の追加が無い (`Cargo.lock` の外部 crate の集合が M0 と同じ)。
- A-4 診断コードが一意 (§2.7。driver の単体テスト)。全コードに doc コメントがある。

### 10.2 M1a
- **P-1** プリプロセッサの単体テストが §22.3〜§22.14 の各指令にあり (条番号付き)、マクロの引数・既定値・`` ` ` ``・`` `" ``・入れ子・再帰の検出、include の探索順・再帰の検出、`` `line``、`` `begin_keywords`` の入れ子を含む。
- **P-2** sv-tests の Preprocess 段階: 全 1028 件で panic 0、時間切れ 0。UVM の 104 件は `Skipped`。残り 924 件のうち `AsExpected` が **97% 以上** (899 件以上)。chapter-22 の 75 件は、`AsExpected` でないものが 3 件以下で、それぞれに理由が test-report に書かれている。
- **S-1** sv-tests の Parse 段階: 全件で panic 0、時間切れ 0。M1 部分集合 (§8.3) の **90% 以上**が `AsExpected`。全体の合格率と `Unsupported` の機能別の件数を test-report に記録する (目標なし)。
- **S-2** 構文の単体テスト: §1.3 の「実行」「構文のみ」の全構文に、パースの成功例と CST の形 (ノードの種類の木を文字列にしたもの) のゴールドがある。
- **S-3** ロスレス: sv-tests の全ファイル (と include されたファイル) で、§3.2 の規則による再構成が元のバイト列と一致する。パースに成功したファイルでは、CST からの再構成も一致する。
- **S-4** エラー回復: 壊れた入力のテスト集 (`;` の欠落、`end` の欠落、不正なトークン、途中で終わるファイル 等、20 件以上) で、診断の位置とコードがゴールドと一致し、回復の後の正しい部分が CST に残る。
- **S-5** 頑健性: sv-tests のファイルを変異させた入力 (トークンの削除・重複・入れ替え、決定的な乱数、1 万件以上) で、プリプロセッサとパーサが panic しない (燃料で必ず止まる)。
- **S-6** 性能: 生成した 10 万行の Verilog (モジュール 1000 個) のプリプロセス + パースが release で 3 秒以内 (CI の ubuntu-latest で計測)。
- **K-1** §8.6 の持ち越し作業 (M1-T21, T22 の範囲) が済んでいる。`svsim-corpus discover sv-tests --strict` が 1028 件で終了コード 0。
- **VC-1** VCS 確認用テスト集 (§11) がそろい、`icarus-golden` ジョブで V 版が Icarus で実行できる (Icarus との差は記録するだけ)。README に VCS での実行手順がある。マネージャがユーザに渡せる状態。
- **DT-1** 設計集の基盤: `tests/designs/` に 30 本以上、`icarus-golden` ジョブが緑 (期待出力がコミット済みで、作り直したものと一致)。比較器 (`svsim-difftest`) の単体テスト (正規化、VCD の比較) がある。

### 10.3 M1b
- **B-1** 差分テスト: `tests/designs/` の全設計 (30 本以上) で、sv-sim の出力が期待出力と一致する (`known_diff` は §12 の ID 付きのものだけ)。VCD を比べる設計 (5 本以上) で、VCD の比較も一致する。
- **B-2** 幅・符号の単体テスト: §11.6.1 の表の全行、§11.8.1 の符号の規則、代入文脈、比較の中の拡張、混在 (M0 §3.5.1)、実数の混在について、「式 → 各ノードの (幅、符号、2/4 値)」と挿入された変換ノードのゴールドがある。
- **B-3** 定数評価: パラメータ、範囲、定数関数、`$clog2` を、`svsim-logic` の結果と比べるテストがある。
- **B-4** スケジューラの単体テスト (モックの Backend、MIR 不要): 領域の順序 (Active → Inactive → NBA → Postponed、NBA から Active への戻り)、`#0`、同じ時刻の複数の NBA の順序 (§4.6)、`$monitor`/`$strobe` の時期、`$finish` での停止、§6.5 の各規則。
- **B-5** 決定性: 全設計を 2 回実行して出力が同じ。終了時の `content_hash` も同じ。`--jobs 1` と `--jobs 4` (並列パース) で出力が同じ。
- **B-6** コーパス: sv-tests の Elaborate と Simulate を全件で実行し、panic 0。合格率と `Unsupported` の機能別の件数を記録する (目標なし。M2 以降で目標を置く)。ivtest の計測結果 (§8.5) も記録する。
- **B-7** 未対応の構文 (§1.3 の「構文のみ」) が、sema/エラボで `UN` 診断になる (panic しない)。各構文に 1 件以上のテスト。
- **B-8** CLI: §7.1 のオプション (`-f`/`-F` の入れ子、`+incdir+`、`+define+`、`-y`/`-v`/`+libext+`、`-top`、`-timescale=`、plusargs) と §7.2 の終了コードのテスト。
- **B-9** スナップショット: 設計集のうち 5 本で、途中の時刻 T でスナップショットを取り、最後まで実行した出力と、復元して T から再実行した出力 (T 以降の部分) が一致する。
- **B-10** VCS 確認用テスト集の V 版 (§11) を sv-sim で実行し、全行が `MATCH` (sv-sim の暫定の挙動と一致)。
- **B-11** 性能の緩い上限: 100 万サイクルのカウンタ (幅 32) の実行が release で 60 秒以内。

---

## 11. VCS 確認用 SV テスト集 (M1-T8)

### 11.1 目的と形式
決定 U-7: 規格で決まっていない挙動・実装で分かれる挙動を、ユーザが業務環境の VCS で実行して確認する。M0 の V-1〜V-18 (付録 A の A-1〜A-18) に、M1 で見つかった項目 (§12 の V-19〜V-35) を加える。

```
tests/vcs-check/
  README.md               目的、VCS での実行手順、返してほしいもの
  vcs_check_v.v           Verilog-2005 の範囲の項目 (sv-sim の M1 でも実行できる)
  vcs_check_sv.sv         SV が要る項目 (string, bit, int, ==?, logic 等。sv-sim では M3 から)
  vcs_check_warn.v        コンパイル時の警告を見る項目 (A-18、V-11 の警告)
  vcs_check_stop.v        $stop のバッチでの挙動 (V-24。単独で実行する必要がある)
  vcs_check_nots_a.v / vcs_check_nots_b.v   timescale の有無の混在 (V-19)
  provisional.txt         sv-sim の暫定の結果 (機械可読。テスト集の各行の svsim= と同じ)
```
- **自己記述の行形式**: 1 項目 1 行。
  ```
  VCSCHK <項目ID> <V-ID> | got=<実際の表示> | svsim=<sv-sim の暫定> | MATCH または DIFF
  ```
  `got` は `$sformat` (Verilog-2001 から使える) で文字列の変数に書き、`svsim` の文字列と比べて `MATCH`/`DIFF` を同じ行に出す (SV 版は `string` と `$sformatf`)。値そのものも行に残すので、`DIFF` のときに何が違うかがログだけで分かる。
- 先頭に `VCSCHK-BEGIN file=<名前> version=1`、末尾に `VCSCHK-END total=<n> diff=<n>` を出す。
- 時刻が要る項目 (エッジ、`$strobe`、`$monitor`、`%t`) は、項目ごとに 100 単位ずつずらした時刻で実行する (互いに干渉しない)。
- 1 項目は 1 つの `task` (または `initial` の区間) にまとめ、項目 ID のコメントに条番号と M0/M1 の計画の箇所を書く。
- 警告の項目 (`vcs_check_warn.v`) は実行結果ではなくコンパイルのログを見る。README に「どの行に警告が出たか」を返してもらう手順を書く。
- **README の実行手順** (案。ユーザの普段のオプションに合わせて直す、**要ユーザ確認 U-7**):
  ```
  vcs -full64 vcs_check_v.v -R -l v.log                 (Verilog モード)
  vcs -full64 -sverilog vcs_check_sv.sv -R -l sv.log
  vcs -full64 -sverilog vcs_check_v.v -R -l v_sv.log    (同じファイルを SV モードでも)
  vcs -full64 +lint=all vcs_check_warn.v -l warn.log
  vcs -full64 vcs_check_stop.v -R -l stop.log ; echo "exit=$?"
  vcs -full64 vcs_check_nots_a.v vcs_check_nots_b.v -R -l nots.log
  ```
  返してほしいもの: 各ログの `VCSCHK` の行、`warn.log` の警告の行、`stop.log` の終わりの数行と終了コード、`nots.log` のエラー/警告。VCS の版 (`vcs -ID` の版の行だけ)。業務の情報は含めない。
- sv-sim の側: V 版を M1b で、SV 版を M3 で実行し、`provisional.txt` と一致すること (B-10)。VCS の結果が届いたら、`DIFF` の項目ごとにマネージャが「暫定を VCS に合わせるか、`--compat=vcs` に回すか」を判断する (M0 の方針)。

### 11.2 項目の割り振り
| ファイル | 項目 |
|---|---|
| `vcs_check_v.v` | A-1 (V-1。`reg signed` で書き直す)、A-3 (V-3)、A-4 の `$rtoi` 部分 (V-4)、A-7 (V-7、`%-5d` を含む)、A-8 (V-8)、A-10 (V-10。`localparam` と実行時)、A-11 (V-11。`$bits` は SV なので幅は別の方法で見る: 連結に入れて `%b` で表示)、A-12 (V-12)、A-13 (V-13)、A-14 (V-14)、A-15 (V-15)、A-17 (V-17)、V-20〜V-23、V-26〜V-35 |
| `vcs_check_sv.sv` | A-2 (V-2。`int`)、A-4 の `int` 部分、A-5 (V-5。`string`)、A-6 (V-6。`atoi` 系)、A-9 (V-9。`bit`/`logic`)、A-16 (V-16。`==?`)、A-1/A-3 の `logic` 版 (Verilog 版と同じ結果になるかの確認) |
| `vcs_check_warn.v` | A-18 (V-18)、V-11 の警告、V-25 (`.v` で SV のキーワードを識別子に使う) |
| `vcs_check_stop.v` | V-24 |
| `vcs_check_nots_*.v` | V-19 |

---

## 12. VCS 確認リスト (追加分 V-19〜V-35)
M0 の V-1〜V-18 (M0 plan §11) はそのまま有効。M1 で次を追加する。暫定の挙動で実装し、テストに `[要VCS確認 V-n]` を付ける。

| ID | 確認する挙動 | 暫定の挙動 (sv-sim) | 他実装の情報 | 本計画の箇所 |
|---|---|---|---|---|
| V-19 | `` `timescale`` が無いときの既定の単位・精度。一部のモジュールにだけ `` `timescale`` がある場合 (エラーか警告か) | 1s/1s。混在は警告 | Icarus の既定は 1s/1s | §4.5 |
| V-20 | `$timeformat` を呼ばないときの `%t` の表示 (単位、小数の桁、幅 20)。`%0t` | §6.4 (単位 = 全体の精度、小数 0、幅 20) | — | §6.4 |
| V-21 | `$random(seed)` の系列 (seed = 0, 1, -1 から 5 個)、seed なしの `$random` の最初の 5 個 | Annex N のアルゴリズム | Icarus は規格のアルゴリズムと一致するとされる (未確認) | §6.4 |
| V-22 | `$finish` を呼んだ時刻のスロットで、予約済みの `$strobe`/`$monitor` が表示されるか | 表示しない (すぐ終える) | — | §6.2 |
| V-23 | 書式なしの引数の表示 (`$display(a, " ", b)`、`$display(5)`、`$display('bx)`、`$displayh(a)`) の幅 | 10 進の自動幅 (M0 §3.9 規則 3) | — | §6.4 |
| V-24 | バッチ (`-ucli` なし) での `$stop` の挙動と終了コード | 表示して終了、終了コード 0 | Icarus (`vvp -n`) は終了 | §6.4 |
| V-25 | `-sverilog` なしで `.v` の SV キーワード (`reg logic;`) を識別子に使えるか、`-sverilog` ありの場合 | §3.1 (なし: 使える、あり: エラー) | — | §3.1 |
| V-26 | 実数の表示: `%f %e %g` (1e20, 0.1, -0.0, 1.0/3, 1e-7)、`%10.3f`、`%-10.3f`、書式なしの実数の表示、`%d` に実数を渡した場合 | C の printf と同じ。書式なしは `%g` 相当、`%d` は整数に丸める | — | §6.4 |
| V-27 | 変数宣言の初期化子と `initial` の順序 (`reg a = 1; initial $display(a);`) | 初期化子が先 (§6.8) | — | §5.5 |
| V-28 | `$monitor`: 同じ時刻に複数回変化した場合 (1 回だけ表示)、`$monitoroff`/`$monitoron` の直後の表示、`$monitor` を 2 回呼んだ場合 | §6.4 | — | §6.4 |
| V-29 | `case` の式と項目の幅が違う場合の拡張 (符号付きと符号なしの混在)、`case` の項目に X を含む場合 | §4.4 | — | §4.4 |
| V-30 | ポート幅の不一致 (入力・出力ポートで実引数が広い/狭い) の拡張・切り詰めと警告、符号付きのポート | §5.6 (§23.3.3 に従う) | — | §5.6 |
| V-31 | 遅延の丸め (`` `timescale 1ns/100ps`` で `#1.55`)、X/Z の遅延、負の遅延 (`#(-1)`) | 四捨五入、X/Z は 0、負は符号なしとして解釈 | — | §6.1 |
| V-32 | `$time` の丸め (単位 1ns、精度 100ps で 1.6ns のとき) と `$realtime` | `$time` は四捨五入 (§20.3.1、未検証) | — | §6.4 |
| V-33 | `%m` の表示 (名前付きブロック、関数、タスクの中、`generate` は M2) | 階層名を `.` で連結 (`top.u1.blk`) | — | §6.4 |
| V-34 | `%s` の表示: 先頭の 0 のバイト (`reg [8*4:1] s = "ab";` → 空白 2 個か)、X/Z を含むバイト、`%c` に多ビットの値 | 先頭の 0 のバイトは空白、X/Z は 0 とみなす | — | §6.4 |
| V-35 | `$readmemh`: データが範囲より少ない、アドレスが範囲外、x/z の数字、開始 > 終了の範囲 | 足りない分はそのまま (警告)、範囲外は警告して無視、x/z はそのまま | — | §6.4 |

既知の Icarus と規格の違い (差分テストの `known_diff`): **V-8** (`?:` の z/z。Icarus は z、sv-sim は規格どおり X。M0 の決定 R-10)。M1 の実装中に見つかったものは、マネージャがこの表に追加する。

---

## 13. タスク分解

### 13.1 一覧
規模: S = 〜500 行、M = 500〜1200 行、L = 1200〜2000 行 (テストを除く目安)。

**M1a**
| ID | 内容 | 変更範囲 | 依存 | 規模 |
|---|---|---|---|---|
| **M1-T1** | workspace の骨組み。新 crate 10 個 (§2.1) の `Cargo.toml` (`[lints] workspace = true`、依存は workspace 内だけ) と `//!` 付きのスタブ。各 crate のモジュールのスタブ (§13.3 のファイル一覧を全部、空の中身で)。各 crate の `codes.rs` の空の表。svsim-mir の ID 型 (`SignalId` 等、`define_index!`) だけは実際に定義する (runtime と interp が先に使うため)。`Cargo.lock` の確定 | ルートの `Cargo.toml` (members は `crates/*` のままなので変更は workspace.dependencies への追加だけ)、`crates/svsim-{syntax,preproc,sema,elab,mir,runtime,interp,driver,cli,difftest}/**` (スタブのみ) | なし | S |
| **M1-T2** | 字句解析: `TokenKind`/`Token`/`Trivia`、`Lexer`、キーワード表 (§22.14 の 9 版、Annex B)、数値・文字列・時間リテラル・エスケープ識別子・注釈。単体テスト (§5 の各条、条番号付き)、ロスレスの往復テスト | `svsim-syntax/src/{token,lexer,keywords,trivia}.rs`、`codes.rs` (LX)、`tests/lexer_*.rs` | T1 | M |
| **M1-T8** | VCS 確認用テスト集 (§11)。Verilog/SV のテストファイル、README、`provisional.txt`。M0 付録 A と §12 の全項目。**sv-sim のコードは読まない・書かない** | `tests/vcs-check/**` | T1 (なしでも可) | M |
| **M1-T21** | コーパスの持ち越し作業 (§8.6: パス検査の OS 非依存化と Windows 形式のテスト、シンボリックリンクの検査関数、空白だけの `:files:` の警告、`discover --strict`、`run --jobs N`/`--filter`、`subset` サブコマンドの枠) と CI (`discover --strict` の件数検査) | `crates/svsim-corpus/**`、`.github/workflows/ci.yml` (ステップの追加のみ) | T1 | M |
| **M1-T22** | common の持ち越し作業: Interner の二重保持の解消と `u32::MAX` の予約、`SourceMap::add_line_directive` と `` `line`` を反映した位置の表示、`render_human` の拡張 (複数行の span、マクロ展開の注記、全角の表示幅)、`FileOrigin::Include` の doc。logic: shift の one_pass テストに 2 値版 | `crates/svsim-common/**`、`crates/svsim-logic/tests/diff_struct.rs` (または該当テスト) | T1 | M |
| **M1-T3** | プリプロセッサ (§3.2): 全指令、マクロ (引数、既定値、連結、文字列化、入れ子、再帰の検出)、include (探索順、再帰の検出、`FileOrigin::Include`)、条件、キーワード化、`DirectiveStateTable`、展開表、燃料。`svsim preprocess` の出力形式の関数。単体テスト (§22 の条ごと) | `crates/svsim-preproc/**` | T2, T22 (`add_line_directive`) | L |
| **M1-T4** | CST とパーサの基盤: `SyntaxTree`、`SyntaxKind` (M1 の全種類を列挙)、イベント方式の構築、カーソル・期待・回復・燃料、ロスレスの再構成、CST のゴールド用の木の文字列化。`parser/{expr,types,stmt,module}.rs` に関数のシグネチャだけのスタブ | `svsim-syntax/src/{cst,syntax_kind,parser/mod}.rs`、`parser/*.rs` (スタブ)、`tests/cst_*.rs` | T2 | M |
| **M1-T9** | 差分テストの基盤: `svsim-difftest` (設計集の列挙、`meta.toml`、外部ツールの実行、正規化、VCD の解析と比較)、`scripts/difftest/gen-icarus.sh`、CI の `icarus-golden`/`verilator-diff` ジョブ、**設計集 30 本** (§9.2)。**sv-sim のフロントエンド以降のコードは読まない** (別個体) | `crates/svsim-difftest/**`、`tests/designs/**`、`scripts/difftest/**`、`.github/workflows/ci.yml` (ジョブの追加のみ) | T1 | L |
| **M1-T5** | 式・データ型・宣言のパース (Pratt、範囲、連結、呼び出し、リテラルの組み立て、`parameter`/`localparam`、ネット・変数の宣言、SV の型キーワードの `UN` 回復) | `svsim-syntax/src/parser/{expr,types}.rs`、`tests/parse_expr*.rs`、`tests/parse_decl*.rs` | T4 | L |
| **M1-T6** | 文・モジュールのパース (文、タイミング制御、`case`、ループ、`fork`/`join`、関数・タスク、モジュール・ポート (ANSI/非 ANSI)、インスタンス、`generate`/ゲート/`defparam` (構文のみ)、`specify` の読み飛ばし、UDP/`config` の `UN` 回復)、型付きビュー (`ast.rs`)、エラー回復のゴールド (S-4) | `svsim-syntax/src/parser/{stmt,module}.rs`、`src/ast.rs`、`tests/parse_stmt*.rs`、`tests/parse_module*.rs`、`tests/recovery*.rs` | T5 | L |
| **M1-T7** | driver (M1a 部分: オプション、ファイル読み込み、プリプロセス、並列パース、診断の出力)、cli (`preprocess`/`parse`)、コーパスの Preprocess/Parse の runner、`Unsupported` の結果と判定規則 (§8.2)、UVM の `Skipped`、`subset --rule m1` と `corpus/subsets/sv-tests-m1.txt`、S-5 の変異テスト、S-6 の性能テスト | `crates/svsim-driver/**`、`crates/svsim-cli/**`、`crates/svsim-corpus/src/{stage,report,main}.rs` と新しい `runners.rs`、`corpus/subsets/**` | T3, T6, T21 | M |

**M1b**
| ID | 内容 | 変更範囲 | 依存 | 規模 |
|---|---|---|---|---|
| **M1-T10** | HIR の定義と CST → HIR (宣言、スコープ、局所の名前解決、暗黙のネット、`UN` 診断 (B-7)) | `crates/svsim-sema/src/{hir,lower,resolve,codes}.rs`、`tests/lower_*.rs` | T7 | L |
| **M1-T13** | ランタイムの核: `SimTime`、領域、`SchedState`、時刻スロット、待ち合わせ、NBA、`Backend`/`RtCtx`/`Simulation`、スナップショット、§6.5 の順序、デルタの上限、`OutputSink`。モックの Backend によるテスト (B-4) | `crates/svsim-runtime/src/{sched,ctx,sim,output,snapshot}.rs`、`tests/sched_*.rs` | T1 (mir の ID 型) | L |
| **M1-T14a** | MIR の定義 (§5.1〜§5.4 の型)、配置の補助 (`ArrayLayout`、`ConstPool`)、MIR の検証器 (型と幅の整合、ブロックの参照) とテキスト表示 | `crates/svsim-mir/src/{ir,layout,verify,print}.rs` | T1 | M |
| **M1-T11** | 型検査 (§4.3、§4.4) と定数評価 (§4.2)。リテラルの診断 (V-11、V-18、`MAX_WIDTH`)。B-2、B-3 のテスト | `crates/svsim-sema/src/{typeck,consteval,types}.rs`、`tests/typeck_*.rs`、`tests/consteval_*.rs` | T10 | L |
| **M1-T15** | インタプリタ: MIR の全命令と終端、層 1/層 2 の呼び分け、配列、関数・タスクの呼び出しスタック、`automatic` のフレーム、fork/join、燃料。手で組んだ MIR でのテスト | `crates/svsim-interp/**` | T13, T14a | L |
| **M1-T16** | システムタスク: 書式の解析 (`FormatSpec`)、`%e %f %g %t %m %s %c` の書式化、`$display` 系・`$strobe`・`$monitor`・`$finish`/`$stop`・時間・`$timeformat`/`$printtimescale`・`$random` (Annex N)・`$readmemh/b`・plusargs・VCS 固有タスクの no-op | `crates/svsim-runtime/src/systask/**`、`tests/systask_*.rs` | T13, T14a | L |
| **M1-T17** | VCD の出力 (§6.7) | `crates/svsim-runtime/src/vcd.rs`、`tests/vcd_*.rs` | T13, T14a | S |
| **M1-T12** | エラボレーション (§4.5): インスタンス木、パラメータ、特殊化と typeck の呼び出し、ポート、階層名、timescale、ドライバ表、`-y`/`-v` 用のモジュール解決のフック | `crates/svsim-elab/**` | T11 | L |
| **M1-T14b** | ELAB → MIR: 配置、プロセスの CFG (中断点で分割)、`@*` の感度、連続代入・ポート接続のプロセス、ポートコラプス、初期化の順序 (§5.5)、関数・タスク、書式の事前解析、デバッグ情報 | `crates/svsim-mir/src/{lower,lower_stmt,lower_expr,sens}.rs`、`tests/lower_*.rs` | T12, T14a, T16 (`FormatSpec` の型) | L |
| **M1-T18** | driver の完成 (エラボ〜実行、`-y`/`-v`/`+libext+`、plusargs、終了コード)、cli の `run`/`elab`/`mir`、コーパスの Elaborate/Simulate の runner と `:assert:` の評価器、B-8 のテスト | `crates/svsim-driver/**`、`crates/svsim-cli/**`、`crates/svsim-corpus/src/runners.rs` | T14b, T15, T16, T17 | M |
| **M1-T19** | 差分テストの接続: `svsim-cli/tests/diff_designs.rs` (sv-sim で設計集を実行して期待出力と比べる)、B-5 (決定性)、B-9 (スナップショット)、B-10 (VCS 確認用 V 版)、B-11 (性能)。不一致の調査結果をマネージャに報告 (直すのは各担当) | `crates/svsim-cli/tests/**` | T18 | M |
| **M1-T20** | ivtest のマニフェストとアダプタ、Compare 段階 (ゴールドとの比較)、計測 | `corpus/manifest.toml`、`crates/svsim-corpus/src/{discover,manifest}.rs` と新しい `ivtest.rs` | T18 | M |

### 13.2 波 (並列実行の順序)
M0 と同じ運用 (最大 4 本、波ごとにマネージャがレビュー・コミットしてから次の波を起動、`isolation: worktree`、`target/` は worktree ごと、依存の追加なし)。
```
M1a
 波 1: T1
 波 2: T2   T8   T21  T22          (4 本。T8 は sv-sim のコードを読まない別個体)
 波 3: T3   T4   T9                (3 本。T9 は別個体)
 波 4: T5
 波 5: T6
 波 6: T7                          → M1a の受け入れ (test-runner)
M1b
 波 7: T10  T13  T14a
 波 8: T11  T15  T16  T17
 波 9: T12
 波 10: T14b
 波 11: T18
 波 12: T19  T20                   → M1b の受け入れ
```
- クリティカルパス: T1 → T2 → T4 → T5 → T6 → T7 → T10 → T11 → T12 → T14b → T18 → T19。
- T5 と T6 を並列にしない理由: 文のパースは式のパースを呼び、テストも式のパースに依存する。T4 でスタブのシグネチャを固めても、T6 のテストが T5 の完成を待つことになる。
- T13・T14a・T15・T16・T17 (実行系) はフロントエンドと独立に進められる (手で組んだ MIR とモックの Backend でテストする)。マネージャの判断で、M1a の波 4〜6 と並行して前倒ししてよい (同時実行 4 本の範囲で)。
- **変更範囲の重なり**: `ci.yml` は T21 (波 2) と T9 (波 3) が触る。波が違うので衝突しない。`svsim-corpus` は T21 (波 2)、T7 (波 6)、T18 (波 11)、T20 (波 12) が触る。T18 と T20 は同じ波なので、T20 は `runners.rs` を触らない (Compare の runner は `ivtest.rs` に置く)。`svsim-runtime` は T13/T16/T17 が別ファイルを担当し、`lib.rs` のモジュール宣言は T1 が済ませる。

### 13.3 各タスクの補足
- **T1**: 各 crate の `lib.rs` に、後続タスクが使う全モジュールを宣言しておく (M0 の T3a と同じ)。後続タスクは担当ファイルだけを編集する。スタブには `//!` の 1 行説明を付ける。
- **T2**: キーワード表は Annex B と §22.14 の版の対応から作る。表の出典 (どの版でどのキーワードが追加されたか) をコメントに書く。Verilator や slang の表を写さない (ライセンスと独立性のため。必要なら照合だけ行う)。
- **T3**: マクロの細部 (引数の中の括弧・文字列・`{}` の扱い、既定値の空、`` `" `` の中の `` `\`" ``) は sv-tests の 22.5.1 系の 26 件を手がかりにする。規格の記述が確認できない点は推測で決めず、マネージャに質問する。
- **T5**: `**` の結合性と、単項演算子と `**` の優先順位は、規格の表を確認できないので、sv-tests の chapter-11 と Icarus の挙動 (ivtest のゴールド) で確認してから決める。決めたことを報告に書く。
- **T8**: M0 付録 A の SV 断片は要旨なので、完全なテストに書き起こす。SV 版の項目を Verilog 版にも入れられるものは両方に入れる (A-1, A-3)。`provisional.txt` の値は M0 plan §11 と本計画 §12 の暫定から写す。曖昧な点はマネージャに質問する。
- **T9**: 設計集は、sv-sim の M1 の範囲 (§1.3 の「実行」) だけを使う。競合を避ける (§9.2)。期待出力は CI の `icarus-golden` の成果物から取り込むので、T9 の時点では `expected.icarus.txt` が無くてもよい (ジョブは「未作成」を成果物の作成だけで通す初回モードを持つ)。マネージャが成果物を取り込んだ後で DT-1 を確認する。手元で Icarus を使えるかは U-2 の決定に従う。
- **T10/T11**: sema のテストは CST を作るところから (driver の関数で) 行ってよい。HIR の形を T10 で固め、T11 は HIR を変えない (必要なら報告)。
- **T13**: `SchedState` に `HashMap` を使わない (反復順が決定的でないため)。`BTreeMap` と `Vec` で書く。
- **T14b**: MIR の検証器 (T14a) を、生成したすべての MIR に対してテストで走らせる。
- **T15**: 幅 > 64 の経路を必ずテストする (幅 65、128、1000 の信号を使う MIR)。層 1 と層 2 で同じ結果になることを、同じ演算を幅だけ変えて確かめる。
- **T16**: `%e %f %g` は C の `printf` と比べるゴールドを用意する (ゴールドの値はテストの中に書く。C を呼ばない)。`$random` は規格の Annex N の記述から実装し、Icarus のソースを見ない。
- **T19**: 不一致が出たら、原因の段階 (sema/elab/mir/interp/systask) を特定してマネージャに報告する。T19 自身は他の crate を直さない。

---

## 14. リスクと未決事項

### 14.1 ユーザ・マネージャの判断事項
| ID | 事項 | 案 | 状態 |
|---|---|---|---|
| **U-1** | M1 を M1a (フロントエンド) と M1b (実行系) に分けること、PLAN §11 の更新 | 分ける (§1.2) | **要ユーザ確認** |
| **U-2** | 手元 (この開発環境) で Icarus/Verilator を使う方法: (C1) oss-cad-suite のビルド済みバイナリを github から取得してスクラッチに展開、(C2) `apt-get download` + `dpkg -x` (root なし)、(C3) ソースからビルド (flex/gperf も)、(なし) CI だけ | 「なし」でも M1 は完了できる (§9.1 の A と B)。手元にあると、設計集を書くとき・不一致を調べるときに速い。外部のバイナリを取得して実行することになるので、許可を得る | **要ユーザ確認** |
| U-3 | 既定のキーワード表 (`.v` は 1364-2005、`.sv` と `-sverilog` は 1800-2023) | VCS に合わせる (§3.1) | 要マネージャ確認 (V-25 で VCS を確認) |
| U-4 | バッチでの `$stop` (表示して終了、終了コード 0)、終了コードの割り当て (§7.2) | 案のとおり | 要マネージャ確認 (V-24) |
| U-5 | unpacked 配列の要素の配置 (M1 はワード単位で並べ、密な詰め方は M5) | §5.3 | 要計画レビュー |
| U-6 | 合格率の目標 (Preprocess 97%、Parse は M1 部分集合の 90%、Elaborate/Simulate は計測のみ) | §10 | 要マネージャ確認 |
| **U-7** | VCS 確認用テスト集の実行方法: ユーザが普段使う VCS のオプション (`-sverilog` の有無、`+v2k`、`-timescale` 等) と VCS の版。結果のログの受け渡し方法 | README (§11.1) の案を、ユーザのオプションに合わせて直す | **要ユーザ確認** |
| U-8 | ivtest (GPL) をコーパスとして取得して実行すること (リポジトリには取り込まない) | sv-tests と同じ扱い (§8.5) | 要マネージャ確認 |
| U-9 | 差分テストの期待出力の作成を CI の成果物から取り込む運用 (マネージャが `gh` で成果物を取得してコミットする) | §9.1 A | 要マネージャ確認 |

### 14.2 リスク
| リスク | 影響 | 対策 |
|---|---|---|
| M1 の規模 (新 crate 10 個) | 期間が延びる | M1a/M1b に分けて、それぞれで受け入れる。実行系の一部 (T13〜T17) をフロントエンドと並行に進められる構成にした |
| 規格本文を参照できない | 条番号・細部の規則の誤り | M0 と同じく確度を明記し、sv-tests・ivtest のゴールド・Icarus の期待出力・VCS 確認で補う。推測で決めた点は VCS 確認リストに入れる |
| Icarus との実行順の違い (§4.7 の非決定性) | 競合のある設計で出力が違う | 設計集を競合なしにする (§9.2)。sv-sim の順序規則は §6.5 で固定し文書化する |
| Icarus 自身の規格との違い・版の違い (CI は apt の 12.0) | 誤った期待出力 | `known_diff` と V-ID で管理する。ivtest のゴールドは v13_0 の版なので、12.0 との違いが出たら記録する |
| GPL/LGPL のコードの混入 (Icarus、Verilator) | ライセンス違反 | 実装エージェントにソースを写さないよう明示する (T2, T16)。照合は挙動 (出力) で行う |
| パーサの SV への拡張で作り直し | M3 の遅れ | CST の種類は列挙子の追加で済む形、トークンとキーワードは M1 で全部 (§3.4, §3.1) |
| 状態がアリーナ外 (`SchedState`) にある | M4 のスナップショットの設計の手戻り | 添字だけの `Clone` できるデータに限定し、B-9 で再実行の一致を M1 のうちに確認する |
| `%e %f %g` の C との一致 | 差分テストの不一致 | 自前実装 + C の printf の結果を書いたゴールド。最悪の場合、M1 の設計集は `%f` の固定桁だけにして、残りは V-26 の結果を待つ |
| ワード単位の配列の配置でメモリを多く使う | 大きなメモリモデルで遅い・重い | M1 の対象 (小さな設計) では問題ない。`ElemPacking` で M5 に密な配置を足す |
| CI の時間 (コーパスの全段階 + 差分テスト) | CI が遅くなる | コーパスは定期 + 手動のジョブにし、push の CI は設計集の差分テストだけにする |
