# M1-T29: ivtest の Unexpected の調査と分類

- 対象: ivtest (v13_0, `dfeee909ed9f20b4870dd93423156c0170c0e1ff`) の `regress-vlg.list` 1769 件のうち、最終判定が **Unexpected の 64 件**
  (`should_fail` (CE) なのに sv-sim が Elaborate まで通す 32 件 + `normal`/`CO` なのに sv-sim がエラーにする 32 件)。
- 材料: M1-T19 の計測 (`/tmp/t19-corpus/ivtest/`)。HEAD 9ec0516 の release ビルドで `svsim-corpus run ivtest --out /tmp/iv-t29` を流し直し、
  **全 1769 件の段階結果が T19 と同じ** (Unexpected 64 件も同じ) であることを確認した。個別のケースは `svsim run` で動かして確かめた。
- ivtest は GPL なので、ここにはテストのコードを写さず、何を検査しているかを言葉で書く。
- この文書は調査と分類だけ。コードは変えていない。

## 0. 前提: ivtest の一覧の読み方 (分類に効く事実)

1. **`regress-fsv.list` による上書き**。ivtest のドライバ (`vvp_reg.pl` + `perl-lib/RegressionList.pm`) は、`--force-sv` のとき
   `regress-fsv.list` を最初に読み、同名のケースは**先に読んだ定義が勝つ** (後の一覧の同名行は読み飛ばす)。`regress-fsv.list` の冒頭には
   「SystemVerilog (1800-2012) に対応したシミュレータなら通るべきテスト」とある。つまり `regress-vlg.list` で `CE` でも
   `regress-fsv.list` で `normal` のケースは、**Icarus 自身が「1364 では誤り、1800 では合法」と言っている**ケースである。
   今回の 32 件のうち 11 件がこれに当たる (表の「fsv」列)。sv-sim のアダプタ (`crates/svsim-corpus/src/ivtest.rs`、M1 plan §8.5) は `regress-vlg.list` しか読まない。
2. **Icarus の既定の版は 1364-2005**。ただし `CE,-g1995` (check_constant_3)、`CE,-g1` (scope2b) のように **1364-1995 で動かしたときだけ CE** のケースがある。
   M1 plan §8.5 は `-g2005-sv` 等 (SV 版の指定) を Skipped にしているが、`-g1995`/`-g1` は Skipped にしていない。
3. **Icarus の独自オプションに依存するケース**: `-gno-io-range-error` (非 ANSI ポートの範囲の食い違いをエラーから警告に下げる)、
   `-gspecify` (specify を解釈する。既定の Icarus は specify を無視する)、`-Winfloop`、`-Ttyp`。
4. sv-sim は `.v` を **1364-2005 のキーワード表**で字句解析するが (M1 plan §3.1、U-3)、構文と意味は版によらず 1800-2023 で解釈する
   (`svsim-syntax`/`svsim-sema` は `KeywordVersion` を見ていない)。したがって「1364 だけで誤り」のケースは、現状の sv-sim では合法として通る。

## 1. 分類の記号

| 記号 | 意味 |
|---|---|
| **A** | 規格 (1800-2023。1364-2005 でも同じ) で不正 → sv-sim の検査漏れ。担当の段階を書く |
| **B-ver** | 1364 (-2005 または -1995) では不正だが 1800-2023 では合法。sv-sim (1800 で解釈) は正しい。Icarus 自身も `regress-fsv.list` 等で認めている。**ただし「`.v` を 1364 の規則で検査するか」の方針次第** (§4 の Q-1) |
| **B** | 規格では合法 (または規格は誤りにしていない) で、Icarus が厳しい/独自。sv-sim は正しい (`ICARUS:<種類>` として記録) |
| **C** | M1 範囲外の構文 (本来 `UN` にするか、PLAN の非目標として無視しているもの) |
| **D** | 規格だけでは判断がつかない、または VCS の挙動で決めるべき (VCS 確認候補) |
| **X** | (`normal`/`CO` のケース) sv-sim が誤ってエラーにしている |
| **OK** | (`normal`/`CO` のケース) sv-sim のエラーが規格上正しい (Icarus が寛容/独自拡張) |

## 2. `should_fail` (CE) なのに sv-sim が Elaborate まで通す 32 件

「sv-sim の結果」は `svsim run` で実行した結果 (`run` の終了コードと出力の要約)。T19 の段階判定はどれも Preprocess/Parse/Elaborate が Pass。

| # | ケース | 種類 (一覧) | fsv | 期待される誤り (Icarus) | sv-sim の結果 | 分類 | 担当 | 根拠の条 | メモ |
|---|---|---|---|---|---|---|---|---|---|
| 1 | always3.1.10A | CE | — | always にタイミング制御が無い (イベントを起こすだけ) → 無限ループ | run が終わらない (10 s で打ち切り) | B | (runtime) | 1800-2023 §9.2.2.1、1364-2005 §9.9.2 | 規格は「時間が進まない always はデッドロックになる」と書くだけで誤りにしない。Icarus は「always process does not have any delay」を独自にエラーにする。`ICARUS:INFLOOP` 候補。打ち切りは T28 (Active 領域の繰り返しの上限) の範囲 |
| 2 | always3.1.1A | CE | — | 同上 (遅延の無い代入だけの always) | run が終わらない | B | (runtime) | 同上 | 同上 |
| 3 | always3.1.1B | CE | — | 同上 | `PASSED` で終了 (initial が先に走り `$finish`) | B | — | 同上 | 実行順に依存して終わる。終わらない順もありうる (order_dependent) |
| 4 | always3.1.2A | CE | — | 同上 (遅延の無いノンブロッキング代入) | `PASSED` で終了 | B | — | 同上 | 同上 |
| 5 | always3.1.2B | CE | — | 同上 | `PASSED` で終了 | B | — | 同上 | 同上 |
| 6 | always3.1.2C | CE | — | 同上 (代入内遅延付きのノンブロッキング代入。プロセス自体は止まらない) | run が終わらない | B | (runtime) | 同上、§10.4.2 | 代入内遅延は always を止めない |
| 7 | always3.1.2D | CE | — | 同上 | run が終わらない | B | (runtime) | 同上 | |
| 8 | always3.1.2E | CE,-Ttyp | — | 同上 (min:typ:max の代入内遅延) | run が終わらない | B | (runtime) | 同上 | |
| 9 | always3.1.2F | CE,-Ttyp | — | 同上 | run が終わらない | B | (runtime) | 同上 | |
| 10 | br1027a | CE | normal | タスクの引数に方向が無い (「Missing task/function port direction」) | 実行して `regress-fsv` のゴールドと同じ出力 | B-ver | — | 1800-2023 §13.3 (方向の省略は input、以降は直前を継承)、1364-2005 §10.2.1 (方向は必須) | |
| 11 | br1027c | CE | normal | 同上 (型だけ書いて方向が無い引数) | 同上 (fsv のゴールドと一致) | B-ver | — | 同上 | |
| 12 | br1027e | CE | normal | 同上 (2 番目の引数の方向が無い) | 同上 (fsv のゴールドと一致) | B-ver | — | 同上 | |
| 13 | br_gh956a | CE | normal | 出力ポートに変数 (reg) をつなぐ (「Variable cannot be driven by a continuous assignment … allowed when SystemVerilog is enabled」) | `PASSED` | B-ver | — | 1800-2023 §23.3.3.2 (変数を出力ポートにつないでよい。駆動は 1 つ)、1364-2005 §12.3.9.2 (出力ポートの先はネット) | |
| 14 | check_constant_3 | CE,**-g1995** | normal | 変数の宣言の初期値に定数でない式 (別の変数) | `PASSED` | B-ver | (corpus) | 1800-2023 §6.8 (初期値は任意の式)、1364-2005 A.2.1.3 (`= constant_expression`)、1364-1995 (宣言の初期値そのものが無い) | Icarus は -g1995 のときだけ誤り。アダプタで `-g1995`/`-g1` を Skipped にすべき (§4 の corpus 案) |
| 15 | check_constant_4 | CE | — | 属性の値に定数でない式 (変数) | 実行して `x` を表示 | **A** | sema | 1800-2023 §5.12 (`attr_spec ::= attr_name [= constant_expression]`)、1364-2005 §3.8 | sv-sim は属性を「読んで無視」(M1 plan §1.3) するので値の式を検査していない。名前の解決と定数性の検査だけ足せばよい |
| 16 | module_input_port_list_def | CE | normal | ANSI の入力ポートの既定値 (`= 値`) | `PASSED` | B-ver | — | 1800-2023 §23.2.2.4 (入力ポートの既定値。1800-2009 から)、1364-2005 A.1.3 (無い) | 一覧の注記も「SV でだけ可」 |
| 17 | module_nonansi_vec_fail2 | CE | — | 非 ANSI のスカラの出力ポートを、ベクタの reg で再宣言 (範囲の食い違い) | 実行して `FAILED` を表示 | **A** | sema | 1800-2023 §23.2.2.1 (再宣言でベクタにするなら範囲は同一)、1364-2005 §12.3.3 | T27 (非 ANSI ポートの再宣言) と同じ規則。§3 の SM0003 群のうち 4 件もこの規則に当たる |
| 18 | module_nonansi_vec_fail3 | CE | — | 非 ANSI のベクタの出力ポートを、スカラの reg で再宣言 | 実行して `FAILED` を表示 | **A** | sema | 同上 | 同上 |
| 19 | no_if_statement | CE | — | always の中が「条件だけで本体が空の if」で、タイミング制御が無い → 無限ループ | run が終わらない | B | (runtime) | 1800-2023 §9.2.2.1、§12.4 (`statement_or_null`) | ファイル名は if の空文だが、空文は合法 (`statement_or_null`)。Icarus の誤りは always の無遅延。`var` は 1364-2005 では識別子 (sv-sim も `.v` を 1364-2005 の表で読むので通る) |
| 20 | no_timescale_in_module | CE | — | モジュールの中に `` `timescale`` | 何も表示せず終了 (以降のモジュールに効く) | D | preproc | 1800-2023 §22.7、1364-2005 §19.8 | Icarus は「モジュールの中には書けない」とする。規格の本文にこの禁止があるか (記憶では無い) と VCS の挙動を確認したい。M1 plan にも記述なし |
| 21 | par_mismatch | CE,**-gspecify** | — | specify の並列接続 (`=>`) で、入力と出力の幅が違う | 実行して `FAILED` を表示 (specify を無視) | C | (syntax) | 1800-2023 §30.4.5、1364-2005 §14.2.5 | 規格上は不正だが、specify は PLAN §0 の非目標で「読み飛ばして無視」(M1 plan §1.3)。Icarus も `-gspecify` が無ければ無視する。`PLAN:0` の既知の差として記録 |
| 22 | parameter_no_default | CE | normal (sv.list も `-g2005-sv` で normal) | パラメータのポートの並びで既定値の無いパラメータ | `PASSED` | B-ver | — | 1800-2023 §6.20.1 (並びの中の既定値の省略は可。上書きが無ければ誤り)、1364-2005 A.1.3 | sv-sim は上書きが無い場合に `SM0107` を出すことを確認済み |
| 23 | parameter_omit1 | CE | normal | パラメータのポートの並びで `parameter` を省略 | `PASSED` | B-ver | — | 1800-2023 A.1.3 (`parameter_port_list ::= #( list_of_param_assignments …)`)、§6.20.1、1364-2005 A.1.3 (`parameter` 必須) | |
| 24 | parameter_omit2 | CE | normal | 同上 (型だけ書いて `parameter` を省略) | `PASSED` | B-ver | — | 1800-2023 A.1.3 (`parameter_port_declaration ::= data_type list_of_param_assignments`) | |
| 25 | parameter_omit3 | CE | normal | 2 個目以降で `parameter` を省略して型を変える | `PASSED` | B-ver | — | 同上 | |
| 26 | parameter_omit_invalid1 | CE | — | `parameter` を省略して、型の無い範囲だけ (暗黙の型) を書く | `FAILED` を表示 (通る) | **A** | syntax | 1800-2023 A.1.3 (`data_type list_of_param_assignments` の `data_type` に暗黙の型 (範囲だけ・`signed` だけ) は来ない) | パーサが並びの要素を `ParamDecl (DataType (Range …))` として受け付けている (`svsim parse --dump-cst` で確認)。1364-2005 でも不正 |
| 27 | parameter_omit_invalid2 | CE | — | 同上 (`signed` だけ) | `FAILED` を表示 | **A** | syntax | 同上 | |
| 28 | parameter_omit_invalid3 | CE | — | `parameter real …` の後の要素で、`parameter` を省略して暗黙の型 (`signed`) に変える | `FAILED` を表示 | **A** | syntax | 同上 | |
| 29 | pr1704013 | CE | — | 非 ANSI のスカラの出力ポートを 2 ビットの reg で再宣言 | 何も表示せず終了 | **A** | sema | 1800-2023 §23.2.2.1、1364-2005 §12.3.3 | #17 と同じ規則 |
| 30 | pr1862744b | CE,-Winfloop | — | 遅延の無い always のいろいろな形 (if/for/forever/repeat/wait/空ブロック 等) 30 個余り | run が終わらない。`wait(1)` 等で EL0404 の警告 | B | (runtime) | 1800-2023 §9.2.2.1 | Icarus 独自の静的解析 (「does not have any delay」はエラー、「may not have」は警告)。`ICARUS:INFLOOP` 候補 |
| 31 | pr2794144 | CE | — | 単項の `~` の直後に単項の縮約演算子 (`~ |x`、`~ &x`、`~ ^x`。空白で分けた形) | 通る (`FAILED` の文を表示) | D | syntax | 1800-2023 A.8.3 (`unary_operator primary`)、§11.4.9 | 文法を字面どおり読めば単項演算子の後は `primary` なので不正だが、その読み方だと `!!a`、`- -a` も不正になり、実際の処理系は受け付ける (sv-sim も受け付ける)。Icarus は `~|` 等と紛らわしい 3 形だけを独自に拒否している。VCS の挙動で決めたい |
| 32 | scope2b | CE,**-g1** | normal | 宣言していない名前を連続代入の左辺に使う (1995 では暗黙のネットにならない) | `PASSED` | B-ver | (corpus) | 1800-2023 §6.10、1364-2005 §4.5 (2001 から左辺の暗黙のネットが入った) | 1364-1995 だけで誤り。アダプタで `-g1`/`-g1995` を Skipped にすべき |

集計: **A = 7** (sema 4: check_constant_4, module_nonansi_vec_fail2/3, pr1704013 / syntax 3: parameter_omit_invalid1/2/3)、
**B-ver = 11**、**B = 11** (always 無遅延 9 + no_if_statement + pr1862744b)、**C = 1** (par_mismatch)、**D = 2** (no_timescale_in_module, pr2794144)。

## 3. `normal`/`CO` なのに sv-sim がエラーにする 32 件

| # | ケース | 種類 (一覧) | sv-sim の結果 (最初の診断) | 何が問題か | 分類 | 担当 | 根拠の条 | メモ |
|---|---|---|---|---|---|---|---|---|
| 33 | br961 | normal | SM0002 `w` is used before its declaration | 関数の戻り値の範囲と入力ポートの範囲で、モジュールの localparam と**同名**の名前を使い、その後で同名の入力ポートを宣言する。宣言前の位置では外側の localparam が見えるはず | **X** | sema | 1800-2023 §23.9 (名前の探索)、1364-2005 §12.7 | sv-sim は「同じスコープに後で宣言される名前」を見つけた時点で SM0002 にし、外側を探さない (`resolve.rs` の R-5 の実装。名前付きブロックでも同じことを確認)。宣言前の位置ではその宣言は存在しないものとして外側を探すべき。VCS で念のため確認 |
| 34 | br_gh156 | normal | SM0023 a net cannot have the variable type `real` | `wire real` (実数のネット) | OK (D) | — | 1800-2023 §6.7.1 (ネットのデータ型は 4 値の整数型とその配列・構造体。`real` は不可。実数のネットは `nettype` で作る §6.6.7)、1364-2005 A.2.1.3 | Icarus の拡張。VCS が `-sverilog` で受け付けるかは確認したい (受け付けるなら互換のため対応を検討) |
| 35 | br_gh435 | normal | SY0001 expected `module` | マクロ本体の行コメント (`//`) の末尾の `\` を行の継続として扱わず、マクロがそこで終わっている | **X** | preproc | 1800-2023 §22.5.1 (行の継続と、本体の中の行コメントは置換結果に含めない) | Icarus は gh435 で修正済み (継続する)。他の処理系も継続として扱う (記憶)。VCS で念のため確認 |
| 36 | br_gh782c | normal | PP0020 `` `unconnected_drive`` needs pull0 or pull1 | 指令と引数の間がブロックコメントと改行で分かれている | **X** | preproc | 1800-2023 §22.9、§5.3 (空白は改行を含む)、§5.4 | 1 行に収まる形は通っている。指令の引数を読むときに改行・複数行のコメントを越えて次のトークンを探していない |
| 37 | br_gh782e | normal | PP0024 `` `begin_keywords`` needs a version specifier | 同上 (`` `begin_keywords`` の後に行コメント、引数の文字列は次の行) | **X** | preproc | 1800-2023 §22.14、§5.3 | 同上 |
| 38 | br_gh782f | normal | PP0019 `` `default_nettype`` needs one of … | 同上 (`` `default_nettype`` の引数が次の行) | **X** | preproc | 1800-2023 §22.8、§5.3 | 同上 |
| 39 | br_gh788 | normal,**-gno-io-range-error** | SM0003 `n` is already declared | 非 ANSI の入力ポート (スカラ) を `reg [7:0]` で再宣言 (範囲の食い違い) | OK (理由は誤り) | sema (T27) | 1800-2023 §23.2.2.1、1364-2005 §12.3.3 | 規格上は誤り。Icarus もオプションで警告に下げて通している。T27 でエラーの理由を「範囲が違う」に直す (今の SM0003 は理由が違う) |
| 40 | function7 | normal | SM0003 | 関数の入力ポート (型なし) を `integer` で再宣言 | **X** | sema (T27) | 1364-2005 §10.3.1・§12.3.3 の非 ANSI 形、1800-2023 §13.4 | T27 の対象 |
| 41 | itor_rtoi | normal | SM0101 `$itor` requires an integer argument | `$itor` に実数を渡す (Icarus は丸めて整数にしてから実数にする) | D (X 寄り) | sema | 1800-2023 §20.5、1364-2005 §17.8 | 規格は引数の型を書くだけで、違う型を渡したときを決めていない (テストのコメントも「規格で決まらない」と書く)。sv-sim は `$rtoi(1)` (整数→実数) は受け付けるのに逆を拒否しており非対称。代入と同じ暗黙の変換 (§6.12.2、実数→整数は丸め) で受け付けるのが自然。VCS 確認 |
| 42 | module_output_port_var2 | normal | SM0010 `a` is declared as a port but is not in the module's port list | ポートの並びの無いモジュールの本体で `output reg` 等を宣言 | D (OK 寄り) | — | 1800-2023 §23.2.2.1、1364-2005 §12.3.3 | 規格は「並びの名前は本体で宣言する」を書くが、逆 (並びに無い名前のポート宣言) を明示的には禁じていない (記憶)。Icarus はトップのポートとして受け付ける。VCS はエラーにすると思われる (要確認) |
| 43 | pr1467825 | CO,-gno-specify | PP0001 undefined macro `` `suppress_faults`` | Verilog-XL の指令 (`` `suppress_faults``、`` `enable_portfaults``、`` `delay_mode_path``、`` `disable_portfaults``、`` `nosuppress_faults``) | D | preproc | 1800-2023 Annex E (任意の指令: `` `delay_mode_*``、`` `default_decay_time``、`` `default_trireg_strength``)、1364-2005 Annex E | `` `delay_mode_path`` は規格の付録 (任意) にある。fault 系は XL 独自で規格に無い。VCS は受け付けて無視すると思われる (要確認)。受け付けるなら「警告して無視」。後にゲート・specify もあるので通っても Elaborate は UN の見込み |
| 44 | pr1628288 | normal | SM0003 | タスクの出力ポート (ベクタ) を同じ範囲の reg で再宣言 | **X** | sema (T27) | 1364-2005 §10.2.1・§12.3.3、1800-2023 §13.3 | T27 |
| 45 | pr1628300 | normal | SM0003 | 関数の入力ポートを `real` で再宣言 | **X** | sema (T27) | 同上 | T27 |
| 46 | pr1634526 | normal | SM0003 | 関数の入力ポートを `integer` で再宣言 | **X** | sema (T27) | 同上 | T27 |
| 47 | pr1657307 | normal | SM0003 | 同上 | **X** | sema (T27) | 同上 | T27 |
| 48 | pr1705027 | CO | SM0001 `r` is not declared | ポートの接続の式 (`!r`。式全体は識別子でない) の中の未宣言の名前 | D (X 寄り) | sema | 1800-2023 §6.10 (「インスタンスのポートの接続の並びに使われた未宣言の識別子は暗黙のネット」)、1364-2005 §4.5 | sv-sim は「接続の式全体が単純な識別子のときだけ暗黙のネット」と暫定で決めている (`resolve.rs` の「規格で決まらない点」)。条文は式の中の識別子も含むと読める。VCS 確認 |
| 49 | pr1841300 | normal,**-gno-io-range-error** | SM0003 | 関数の入力ポート (スカラ) を `reg [4:0]` で再宣言 (範囲の食い違い) | OK (理由は誤り) | sema (T27) | 1800-2023 §23.2.2.1、1364-2005 §12.3.3 | #39 と同じ |
| 50 | pr1960619 | normal,**-gno-io-range-error** | SM0003 | 同上 | OK (理由は誤り) | sema (T27) | 同上 | 同上 |
| 51 | pr1992729 | normal | SM0003 | 関数の入力ポートを `real` で再宣言 | **X** | sema (T27) | 1364-2005 §10.3.1、1800-2023 §13.4 | T27 |
| 52 | pr2001162 | normal,**-gno-io-range-error** | SM0003 | 関数の入力ポート (スカラ 2 個) を `reg [31:0]` で再宣言 | OK (理由は誤り) | sema (T27) | 1800-2023 §23.2.2.1 | #39 と同じ |
| 53 | pr3309391 | normal | SM0001 `Tdelay` is not declared | specify ブロックの中の `specparam` を specify の外 (initial) から参照 | C | syntax/sema | 1800-2023 §6.20.5、§30 | specify は M1 では読み飛ばすので名前が無い。SM0001 ではなく `UN` (specparam の参照は未対応) にすべき |
| 54 | pr3445452 | normal | SM0003 | タスクの入力ポートを `integer` で再宣言 | **X** | sema (T27) | 1364-2005 §10.2.1 | T27 |
| 55 | pr478 | normal | PP0001 undefined macro `` `protect`` | Verilog-XL の `` `protect``/`` `endprotect`` | D | preproc | 1800-2023 §34 (保護は `` `pragma protect``。`` `protect`` は規格に無い) | VCS は自前の暗号化で `` `protect`` を使うので、無指定のときの扱いを確認したい |
| 56 | queue_stat | normal | SM0003 | タスクの入力ポートを `integer` で再宣言 | **X** | sema (T27) | 同上 | T27 |
| 57 | task_iotypes | normal | SM0003 | タスクの入力ポートを `integer` で再宣言 | **X** | sema (T27) | 同上 | T27 |
| 58 | task_nonansi_real1 | normal | SM0003 | タスクの入力ポートを `real` で再宣言 (ポート宣言が先) | **X** | sema (T27) | 同上 | T27 |
| 59 | task_nonansi_real2 | normal | SM0003 | 同上 (`real` の宣言が先) | **X** | sema (T27) | 同上 | T27 (順序が逆の形も要る) |
| 60 | task_nonansi_vec1 | normal | SM0003 | タスクの入力ポート (ベクタ) を同じ範囲の reg で再宣言 | **X** | sema (T27) | 同上 | T27 |
| 61 | task_nonansi_vec2 | normal | SM0003 | 同上 (reg が先) | **X** | sema (T27) | 同上 | T27 |
| 62 | undef | normal | PP0001 undefined macro `` `a`` | `` `undef`` した後のマクロを使う | OK | — | 1800-2023 §22.5.2、§22.5.1 | Icarus は警告して空に置き換える (ゴールドに警告が出ている)。定義されていないマクロの使用は誤り。`ICARUS:LENIENT` 候補 |
| 63 | z1 | normal | SM0011 instance of module `bar` has a delay | モジュールのインスタンスに括弧なしの `#数` (Icarus はパラメータの上書きとして扱う) | D (OK 寄り) | elab | 1800-2023 A.4.1.1 (`parameter_value_assignment ::= # ( … )`。括弧なしの `#値` は UDP・ゲートの遅延 `delay2` だけ)、1364-2005 A.4.1.1 | 規格どおりなら誤り。Verilog-XL 由来の書き方で VCS が受け付けるか確認したい |
| 64 | z2 | normal | SM0011 | 同上 | D (OK 寄り) | elab | 同上 | 同上 |

集計: **X = 18** (sema 14: T27 の 13 件 (function7, pr1628288, pr1628300, pr1634526, pr1657307, pr1992729, pr3445452,
queue_stat, task_iotypes, task_nonansi_real1/2, task_nonansi_vec1/2) + br961 / preproc 4: br_gh435, br_gh782c/e/f)、
**OK = 5** (br_gh788, pr1841300, pr1960619, pr2001162 (理由の文言は直す), undef)、**C = 1** (pr3309391)、
**D = 8** (br_gh156, itor_rtoi, module_output_port_var2, pr1467825, pr1705027, pr478, z1, z2)。

STATUS の T27 の「17 件」(SM0003 の全部) のうち 4 件 (br_gh788, pr1841300, pr1960619, pr2001162) は範囲の食い違いで、
規格どおりならエラーのままが正しい (Icarus も `-gno-io-range-error` を付けて通している)。T27 でこれらを通してしまわないよう注意。

## 4. 修正タスク案 (担当ごと)

### preproc (svsim-preproc)
| 案 | 対象 | 件数 | 難しさ | 内容 |
|---|---|---|---|---|
| P-a | br_gh782c, br_gh782e, br_gh782f | 3 | 小 | `` `unconnected_drive``/`` `begin_keywords``/`` `default_nettype`` (と同じ作りの指令すべて: `` `timescale``、`` `line`` 等も点検) の引数を、改行・行コメント・複数行のブロックコメントを越えて読む (§5.3)。`` `define`` の本体と `` `include`` の 1 行の制約とは区別する |
| P-b | br_gh435 | 1 | 小 | マクロ本体の行コメントの末尾の `\` + 改行を行の継続として扱う (コメントは置換結果に含めない。§22.5.1) |
| P-c | pr1467825, pr478 | 2 | 小 (方針決定後) | Annex E の任意の指令 (`` `delay_mode_*``、`` `default_decay_time``、`` `default_trireg_strength``) と Verilog-XL の指令 (`` `suppress_faults`` 等、`` `protect``/`` `endprotect``) を「警告して無視」にするか。VCS の挙動 (下の V 候補) で決める |
| P-d | no_timescale_in_module | 1 | 小 (方針決定後) | モジュールの中の `` `timescale`` を誤りにするか。規格の本文と VCS で確認してから |

### syntax (svsim-syntax)
| 案 | 対象 | 件数 | 難しさ | 内容 |
|---|---|---|---|---|
| S-a | parameter_omit_invalid1/2/3 | 3 | 小 | パラメータのポートの並びで `parameter`/`localparam` を省略した要素は、型が明示された `data_type` (または型なしの `name = 値`) だけを受け付け、暗黙の型 (範囲だけ・`signed`/`unsigned` だけ) は SY エラー (1800-2023 A.1.3)。`parameter` の後に続く同じ宣言の名前 (`parameter real A = 1.0, B = 2`) は従来どおり可 |
| S-b | pr2794144 | 1 | 小 (方針決定後) | 空白で分けた `~ |`・`~ &`・`~ ^` を誤りにするか。VCS の挙動で決める (`!!a` 等は受け付けたまま) |

### sema (svsim-sema)
| 案 | 対象 | 件数 | 難しさ | 内容 |
|---|---|---|---|---|
| M-a (**T27 に統合**) | X の 13 件 + module_nonansi_vec_fail2/3, pr1704013 (A) + br_gh788, pr1841300, pr1960619, pr2001162 (理由の修正) | 20 | 中 | 非 ANSI のポート (モジュール・タスク・関数) とネット・変数の宣言の組み合わせ: 片方だけに型があれば 1 つにまとめる (どちらの順でも)。**範囲 (ベクタかどうか) が食い違えばエラー** (§23.2.2.1 / 1364-2005 §12.3.3。今の SM0003 ではなく専用の SM コード)。`integer`/`real`/`time` で再宣言する形 (ポート側に範囲が無い場合) は可 |
| M-b | br961 | 1 | 中 | 単純名の探索で、同じスコープの「参照より後の宣言」は無いものとして外側のスコープを探し、外側にも無いときだけ SM0002 にする (§23.9)。R-5 の実装 (`resolve.rs`) の変更なのでテストの影響範囲を確認 |
| M-c | check_constant_4 | 1 | 小 | 属性の値の式の名前を解決し、定数式でなければ SM エラー (§5.12)。属性の意味は無視のまま |
| M-d | pr3309391 | 1 | 小 | specify ブロックの中の `specparam` の名前を「未対応の宣言」として登録し、参照されたら SM0001 ではなく `UN` にする (M1 plan §1.3 の「読んで無視」との整合) |
| M-e | itor_rtoi | 1 | 小 (方針決定後) | `$itor` に実数を渡したときの扱い (暗黙の変換で受け付ける案)。VCS 確認後 |
| M-f | pr1705027 | 1 | 小 (方針決定後) | ポートの接続の式の中の未宣言の識別子を暗黙のネットにするか (`resolve.rs` の暫定の決定の見直し)。VCS 確認後 |
| M-g | module_output_port_var2 | 1 | — | VCS 確認で「受け付ける」と分かった場合だけ |

### elab (svsim-elab)
| 案 | 対象 | 件数 | 難しさ | 内容 |
|---|---|---|---|---|
| E-a | z1, z2 | 2 | 小 (方針決定後) | モジュールのインスタンスの括弧なしの `#値` をパラメータの上書きとして受け付けるか (VCS 確認後)。受け付けるなら `#(値)` と同じに扱う |

### runtime / 診断 (svsim-runtime, svsim-mirgen)
| 案 | 対象 | 件数 | 難しさ | 内容 |
|---|---|---|---|---|
| R-a (**T28 に関連**) | always3.1.* の 6 件、no_if_statement、pr1862744b | 8 | 小〜中 | 時間が進まない always で `run` が終わらない。T28 の「Active 領域の中の繰り返しの上限」が 1 つのプロセスの中の無限ループ (待ちの無い always の周回) も止めるか確認する。止めるならエラー終了 (終了コード 3) になる |
| R-b (任意) | 同上 | — | 中 | Icarus の `-Winfloop` 相当の静的な警告 (「always にタイミング制御が無い」)。規格上の誤りではないので**警告** (`--lint` か常時か) にとどめる。M1 で必要かはマネージャ判断 |

### corpus アダプタ (svsim-corpus) / 既知の差の記録
| 案 | 対象 | 件数 | 難しさ | 内容 |
|---|---|---|---|---|
| K-a | check_constant_3, scope2b (と同様の `-g1995`/`-g1`/`-g2001` 等の付いた CE) | 2 (今回) | 小 | `-g2005-sv` と同様に、1364-1995 等の版を指定するケースを Skipped にする (sv-sim は 1995 の規則を持たない) |
| K-b | B-ver の 11 件 | 11 | 小 | `regress-fsv.list` を読み、`regress-vlg.list` の CE が fsv で `normal` のケースを「1364 でだけ誤り」として記録する (例: `should_fail` を外して Simulate まで見る、または known_diff `ICARUS:V2005ONLY`)。§4 の Q-1 の方針次第 |
| K-c | B の 11 件 (always 無遅延)、undef | 12 | 小 | `ICARUS:INFLOOP`、`ICARUS:LENIENT` のような種類で既知の差に記録する。終わらないケースは T28 の上限が入るまで Timeout 扱い |
| K-d | br_gh788, pr1841300, pr1960619, pr2001162 | 4 | 小 | `-gno-io-range-error` 付きのケースは Icarus の非標準オプションに依存する。既知の差 (`ICARUS:NO_IO_RANGE_ERROR` 等) として記録 |
| K-e | par_mismatch | 1 | 小 | `-gspecify` 付きのケースは specify を解釈する前提なので、PLAN の非目標 (`PLAN:0`) として記録または Skipped |

### マネージャ/ユーザに決めてほしいこと
- **Q-1 (版の扱い)**: sv-sim は `.v` を 1364-2005 のキーワード表で読むが、構文と意味は 1800-2023 で解釈している。
  B-ver の 11 件 (タスクの引数の方向の省略、変数を出力ポートにつなぐ、パラメータの並びの `parameter` の省略 等) は 1364 では誤り。
  VCS は `-sverilog` なしだと 1364 系の文法で読むので、これらを CE にする可能性がある (V-25 の延長)。
  (a) 今のまま (`.v` でも SV の構文を受け付ける。寛容)、(b) `.v` かつ `-sverilog` なしのときは 1364 の規則で SV の構文を誤り (または警告) にする、のどちらにするか。
  (b) は syntax/sema の広い範囲に版の判定を入れる大きな作業になる。
- **VCS 確認候補** (V-ID はマネージャが採番): no_timescale_in_module (モジュール内の `` `timescale``)、pr2794144 (`~ |x`)、
  br_gh156 (`wire real`)、itor_rtoi (`$itor(実数)`)、module_output_port_var2 (並びに無いポート宣言)、pr1467825/pr478 (XL の指令、`` `protect``)、
  pr1705027 (接続の式の中の暗黙のネット)、z1/z2 (モジュールのインスタンスの `#値`)、br961 と br_gh435 (念のため)、
  非 ANSI ポートの範囲の食い違い (br_gh788 系) をエラーにするか警告にするか、always 無遅延を警告するか。

### まとめ (件数)
| 担当 | 確定の修正 (A/X) | 方針・VCS 確認後 (D) | 記録だけ (B/B-ver/OK/C) |
|---|---|---|---|
| preproc | 4 (P-a 3、P-b 1) | 3 (P-c 2、P-d 1) | undef 1 |
| syntax | 3 (S-a) | 1 (S-b) | par_mismatch 1 (C) |
| sema | 18 (M-a のうち X 13 + A 3、M-b 1、M-c 1) + C 1 (M-d) | 4 (M-e, M-f, M-g, br_gh156) | 理由の文言修正 4 (M-a に含む) |
| elab | 0 | 2 (E-a) | — |
| runtime | 0 (T28 で 8 件の打ち切りを確認) | — | B 11 件 |
| corpus | — | — | K-a〜K-e (B-ver 11、B 11 + undef、範囲オプション 4、specify 1、-g1995 系 2) |

## 5. M1-T30 の結果 (§4 のうち P-a、S-a、M-b、M-c、M-d、K-a〜K-e)

計測: release ビルドで `svsim-corpus run ivtest` (前 = HEAD e72b292 を `/tmp/iv-t30-base`、後 = `/tmp/iv-t30`) と
`run sv-tests` (キャッシュ `/tmp/w7t7-cache`、前 `/tmp/sv-t30-base`、後 `/tmp/sv-t30`)。

### 5.1 修正

| 案 | 内容 | 条 | 結果 |
|---|---|---|---|
| P-a | 行の制約の無い指令 (`` `undef``、`` `ifdef``/`` `ifndef``/`` `elsif``、`` `timescale``、`` `default_nettype``、`` `unconnected_drive``、`` `begin_keywords``) の引数を、改行・(複数行の) コメントを越えて読む。`` `define`` (行末で終わる)、`` `include`` (同じ行には空白とコメントだけ)、`` `line``、`` `pragma``、Annex E の指令は従来どおり同じ行。引数が誤っているときは同じ行の残りだけを読み飛ばす | §22.4、§22.5.1、§22.6〜§22.9、§22.12、§22.14、§5.3、§5.4 | br_gh782e/f は AsExpected。br_gh782c は Preprocess を通り、Elaborate で `UN0301` (上向きの階層名 `top.pass`。M2) の Undetermined |
| S-a | パラメータのポートの並びで `parameter`/`localparam` を省いた要素に暗黙の型 (範囲だけ、`signed`/`unsigned` だけ) を書いたら `SY0001` | A.1.3 `parameter_port_declaration`、§6.20.1 | parameter_omit_invalid1/2/3 は AsExpected (Parse で失敗) |
| M-b | 単純名の探索で、内側のスコープの「参照より後の宣言」は無いものとして外側を探す。外側にも参照より前の宣言が無いときだけ R-5 の `SM0002` | §23.9 | br961 は AsExpected (Simulate まで通る) |
| M-c | 属性の値の式の単純名を、属性を囲む最も内側のスコープから解決し、パラメータ・genvar 以外 (変数・ネット・イベント) なら `SM0107`、未宣言なら `SM0001`。階層名と関数の名前は見ない | §5.12 (A.9.1 `attr_spec`) | check_constant_4 は AsExpected |
| M-d | `specparam` (モジュール項目と specify の中) の名前を読み飛ばしたトークンから集め、参照されたら `SM0001` ではなく `UN0220` (未対応。PLAN §0)。ただしパラメータの宣言の中での参照は `SM0024` (§6.20.5 の表: パラメータに specparam を代入できない) | §6.20.5、§30 | pr3309391 は Undetermined (`UN0220`)。sv-tests の 6.20.5--specparam_inv は AsExpected のまま (`SM0024`) |
| K-a | `-g1995`/`-g1` のケースは Skipped (`Verilog-1995 test (-g1995): sv-sim has no IEEE 1364-1995 rules`)。`-g2001`/`-g2001-noconfig`/`-g2`/`-g2005` は受け付ける | — | 該当の 2 件 (check_constant_3、scope2b) は K-b で fsv の定義 (normal) になるので Skipped にはならない |
| K-b | `regress-fsv.list` を先に読み、同名の `regress-vlg.list` の定義を使わない (ドライバと同じ「先に読んだ定義が勝つ」)。fsv だけにある名前はケースにしない (ケースの集合は vlg の 1769 件のまま)。fsv の行を使ったケースは `meta.list = regress-fsv.list`、元の vlg の 2 欄目を `meta.vlg_type` に残す | — | B-ver の 11 件はすべて AsExpected (Simulate まで通る)。ほかに fsv で normal になったケース (br_gh1182、br_gh25a/b 等) は `UN` で Undetermined のまま。fsv で `NI` のもの (br605a/b、br971、br1015a) は種類の Skipped |
| K-c | 名前の表 (`KNOWN_DIFF_CASES`) で既知の差の ID を `meta.known_diff` に付ける。`ICARUS:INFLOOP` (always 無遅延の CE 11 件) は Skipped (理由に ID と §9.2.2.1)、`ICARUS:LENIENT` (undef) は期待はエラー | §9.2.2.1、§22.5.1、§22.5.2 | INFLOOP の 11 件は Undetermined (Skipped)。undef は AsExpected |
| K-d | `-gno-io-range-error` の `normal`/`CO` は期待はエラー (`should_fail`、`target = Elaborate`、`ICARUS:NO_IO_RANGE_ERROR`) | §23.2.2.1 | br_gh788、pr1841300、pr1960619 は **Unexpected** (sv-sim は V-60 の暫定で範囲の食い違いを受理している)。pr1723367、pr2001162 は Elaborate の `UN` で Undetermined |
| K-e | `-gspecify` の `CE` は Skipped (`PLAN:0`)。`normal`/`CO` は specify を無視したまま測る。`-Winfloop` は警告の切り替えなので受け付ける (その CE は K-c の表)。`-Ttyp` は既定 (typ) と同じなので受け付ける。`-Tmin`/`-Tmax` も受け付ける (M1 は出力を照合しない。Compare (M2) で選択の仕組みが要る) | §30 (PLAN §0) | par_mismatch は Undetermined (Skipped) |

### 5.2 前後の比較

ivtest (1769 件):

| | 前 (e72b292) | 後 |
|---|---|---|
| should_fail | 228 | 213 |
| 最終判定 | AsExpected 1153 / Unexpected 50 / Undetermined 566 | AsExpected 1169 / Unexpected 20 / Undetermined 580 |
| 段階判定 Preprocess | 1754/1769、Unexpected 6、EarlyFail 3、Undetermined 6 | 1741/1769、Unexpected 2、EarlyFail 4、Undetermined 22 |
| 段階判定 Parse | 1671/1769、Unexpected 1、EarlyFail 7、Undetermined 90 | 1656/1765、Unexpected 1、EarlyFail 10、Undetermined 98 |
| 段階判定 Elaborate | 1144/1769、Unexpected 42、Undetermined 583 | 1156/1765、Unexpected 16、Undetermined 593 |
| 段階判定 Simulate | 1023/1518、Unexpected 1、Undetermined 494 | 1034/1529、Unexpected 1、Undetermined 494 |

Preprocess の AsExpected が減ったのは Skipped (6 → 22: INFLOOP 11、PLAN:0 1、fsv の NI 4) が増えたため。

sv-tests (1028 件): 最終判定 AsExpected 206 / Unexpected 0 / Undetermined 822、段階判定 Preprocess 918/924、Parse 130/834、
Elaborate 91/820、Simulate 25/307 (いずれも Unexpected 0)、m1 部分集合 Elaborate 90/142・Simulate 25/58 で、**前後で全ケースの結果が同じ**。

### 5.3 残りの Unexpected (20 件)

- 今回やらない (VCS 確認・ユーザ判断待ち): br_gh435 (P-b)、pr2794144 (S-b)、itor_rtoi (M-e)、pr1705027 (M-f)、module_output_port_var2 (M-g)、
  z1/z2 (E-a)、br_gh156、no_timescale_in_module (P-d)、pr1467825/pr478 (P-c)。
- V-60 (非 ANSI のポートの範囲の食い違いを暫定で受理): module_nonansi_vec_fail2/3、task_nonansi_vec_fail2/3、pr1704013、
  および K-d で期待をエラーにした br_gh788、pr1841300、pr1960619。V-60 を「エラー」に決めれば 8 件とも解消する見込み。
- br1000: T28 の RT0002 (`--max-delta` の上限による実行時エラー) で Simulate が Fail (T28 からの既知。今回の変更とは無関係)。
