# VCS 確認用テスト集 (M1-T8、M1-T32・M2-T20 で追加)

IEEE 1800 で決まっていない挙動や、実装によって分かれる挙動を、業務環境の VCS で実行して確かめるためのテスト集です (M0 の決定 U-7)。
対象は M0 の V-1〜V-18 (M0 test-plan 付録 A の A-1〜A-18) と、M1 で追加した V-19〜V-41、M1 の作業中に決定事項ログに増えた V-42〜V-60 と番号の無かった候補 (V-61〜V-78 を振った) です (`docs/milestones/M0/plan.md` §11、`docs/milestones/M1/plan.md` §11・§12)。M1-T32 で足した分の説明は §2.3 にまとめています。M2-T20 で、ネットと強度などの V-79〜V-121 (M2a の分) を足しました (§2.4)。

各項目は「VCS で実行した値 (`got`)」と「sv-sim の暫定の値 (`svsim`)」を 1 行に並べ、一致すれば `MATCH`、違えば `DIFF` を出します。
ログをそのまま返してもらえば、どの項目が違うかがログだけで分かります。

> **お願い**: 返してもらうのは `summary.txt` (または下の「返してほしいもの」) だけです。
> 業務の情報 (社内のパス、ホスト名、設計の名前など) は含めないでください。`run_vcs.sh` はこのディレクトリと出力先のパスを `<DIR>`・`<OUT>`・`<HOME>` に置き換えますが、送る前に一度目で確かめてください。

---

## 1. いちばん簡単な実行方法

```sh
cd tests/vcs-check
sh run_vcs.sh                 # 出力は vcs_logs/ に入る
# → vcs_logs/summary.txt を返してください
```

- 1 回の実行で全項目 (コンパイル 115 回、simv の単独実行 2 回) が流れ、`vcs_logs/summary.txt` に必要な行が全部まとまります。M1-T32 でコンパイルが 41 回増えました (1 実行 1 項目の `ce*` が 36 回、VCD が 2 回、ライブラリが 3 回。§2.3)。M2-T20 で 51 回増えました (`net`・`net_sv` と、1 実行 1 ケースの `ce80a`〜`ce121d` が 49 回。§2.4)。
- 普段のオプションを使う場合は環境変数で渡します (U-7。ユーザに確認中の事項です)。
  ```sh
  VCS_OPTS="-full64 +v2k" sh run_vcs.sh
  VCS=/path/to/vcs VCS_OPTS="-full64" sh run_vcs.sh my_logs
  ```
  | 変数 | 既定 | 意味 |
  |---|---|---|
  | `VCS` | `vcs` | VCS のコマンド |
  | `VCS_OPTS` | `-full64` | すべての vcs コマンドに付けるオプション |
  | `VCS_UCLI_OPTS` | `-debug_access` | `$stop` を UCLI で流すときのコンパイルオプション (版が古く `-debug_access` が無ければ `-debug_pp` 等に) |
  | `VCSCHK_TIMEOUT` | `600` | 1 コマンドの制限時間 (秒)。`timeout` コマンドがある場合だけ |
  | `VCSCHK_NO_MDIR` | (なし) | `1` にすると `-Mdir=` を付けない (この版で `-Mdir=` が通らない場合) |
- 各実行の成果物は出力先に置きます: `<run>.log` (`-l` のログ)、`<run>.out` (標準出力・標準エラー)、`<run>.exit` (終了コード)、`<run>.cmd` (実際のコマンド)。`simv` と `csrc` も `-o`・`-Mdir=` で出力先に作るので、このディレクトリは汚れません。V-49 の VCD も plusarg (`+vcdfile=<出力先>/vcd.vcd`) で出力先に書きます。
- シミュレーションの標準入力は全部 `/dev/null` です。`$stop` で入力待ちになっても止まりません (R-19)。
- **カレントディレクトリは必ず `tests/vcs-check`** です (スクリプトは自分で移動します)。V-35 (`$readmemh`) のデータファイル、V-36 (`include` の探索) と V-39 (filelist の相対パス) は、カレントディレクトリに依存する項目だからです (V-58/V-59 の `-v`/`-y` もこのディレクトリからの相対パスで渡します)。

## 2. 手で流す場合 (スクリプトと同じ内容)

`tests/vcs-check` で実行します。`-o`・`-Mdir=` は省略しています (付けなければ `simv`・`csrc` がカレントにできます)。

| 実行名 | コマンド | 対象 |
|---|---|---|
| `v` | `vcs -full64 vcs_check_v.v -R -l v.log` | Verilog モード |
| `v_sv` | `vcs -full64 -sverilog vcs_check_v.v -R -l v_sv.log` | 同じファイルを SV モードで |
| `sv` | `vcs -full64 -sverilog vcs_check_sv.sv -R -l sv.log` | SV が要る項目 |
| `net` / `net_sv` | `vcs -full64 vcs_check_net.v -R -l net.log` / `vcs -full64 -sverilog vcs_check_net.v -R -l net_sv.log` | V-79〜V-118 のうちネット・強度・遅延・`force` (§2.4) |
| `warn` | `vcs -full64 +lint=all vcs_check_warn.v -R -l warn.log` | V-18, V-11 の警告 (コンパイルログを見る) |
| `warn_w10` | `vcs -full64 +lint=all +define+VCSCHK_W10 vcs_check_warn.v -R -l warn_w10.log` | V-10 (定数式の `$clog2(x)`) |
| `stop_null` | `vcs -full64 vcs_check_stop.v -R -l stop_null.log < /dev/null ; echo "exit=$?"` | V-24 (方法 1) |
| `stop_simv` | `./simv -l stop_simv.log < /dev/null ; echo "exit=$?"` (上でできた simv を直接) | V-24 (simv の終了コード) |
| `stop_dbg` + `stop_ucli` | `vcs -full64 -debug_access vcs_check_stop.v -o stop_dbg.simv -l stop_dbg.log` のあと `./stop_dbg.simv -ucli -do stop.tcl -l stop_ucli.log ; echo "exit=$?"` | V-24 (方法 2) |
| `nots_alone` | `vcs -full64 vcs_check_nots_a.v -R -l nots_alone.log` | V-19 (`timescale` が全く無い) |
| `nots_mix` | `vcs -full64 +define+VCSCHK_NOTS_SUB vcs_check_nots_a.v vcs_check_nots_b.v -R -l nots_mix.log` | V-19 (有無の混在) |
| `kw_v` | `vcs -full64 vcs_check_kw.v -R -l kw_v.log` | V-25 (`.v` で SV のキーワードを識別子に) |
| `kw_v_sv` | `vcs -full64 -sverilog vcs_check_kw.v -R -l kw_v_sv.log` | V-25 (同、`-sverilog` あり。エラーの見込み) |
| `kw_sv` | `vcs -full64 vcs_check_kw.sv -R -l kw_sv.log` | V-25 / R-33 (`.sv` を `-sverilog` なしで) |
| `kw_sv_ext` | `vcs -full64 +systemverilogext+.sv vcs_check_kw.sv -R -l kw_sv_ext.log` | V-25 / R-33 |
| `kw_sv_sv` | `vcs -full64 -sverilog vcs_check_kw.sv -R -l kw_sv_sv.log` | V-25 (比較用) |
| `kw37_1`〜`kw37_3` | `vcs -full64 -sverilog +define+VCSCHK_K37_<n> vcs_check_kw37.v -R -l kw37_<n>.log` (n = 1, 2, 3) | V-37 |
| `inc` | `vcs -full64 +incdir+vcs_check_inc/inc vcs_check_inc/sub/top_inc.v -R -l inc.log` | V-36 |
| `fl_f` | `vcs -full64 +define+F39_MODE_F -f vcs_check_filelist/list.f -R -l fl_f.log` | V-39 (`-f` の相対パス) |
| `fl_F` | `vcs -full64 +define+F39_MODE_BIGF -F vcs_check_filelist/list.f -R -l fl_F.log` | V-39 (`-F`) |
| `fl_hash` | `vcs -full64 +define+F39_MODE_HASH -f vcs_check_filelist/list_hash.f -R -l fl_hash.log` | V-39 (`#` の行) |
| `fl_env1` / `fl_env2` | `VCSCHK_F39ENV=$PWD/vcs_check_filelist/env vcs -full64 +define+F39_MODE_ENV1 -f vcs_check_filelist/list_env1.f -R -l fl_env1.log` (env2 は `ENV2`、`list_env2.f`) | V-39 (`$VAR`・`${VAR}`) |
| `ce<case>` (35 回) | `vcs -full64 [-sverilog] +define+VCSCHK_CE<CASE> vcs_check_ce.v -R -l ce<case>.log` (`<CASE>` は実行名の `ce` の後ろを大文字にしたもの。例: `ce47a` → `VCSCHK_CE47A`、`ce43_sv` → `-sverilog` + `VCSCHK_CE43`) | V-43〜V-78 (§2.3 の表) |
| `ce80a`〜`ce121d` (49 回) | 上と同じ形。`ce91`・`ce112a`・`ce112b`・`ce119b` は `-sverilog`、`ce107min`・`ce107nmin` は `+mindelays`、`ce107typ`・`ce107ntyp` は `+typdelays`、`ce107max`・`ce107nmax` は `+maxdelays` を付ける (例: `vcs -full64 +mindelays +define+VCSCHK_CE107MIN vcs_check_ce.v -R -l ce107min.log`) | V-80〜V-121 (§2.4 の表) |
| `ce74` | `vcs -full64 +define+VCSCHK_CE74 vcs_check_ce.v -R +v74=0xff -l ce74.log` | V-74 (plusarg は `-R` の後ろ = simv に渡す) |
| `vcd` / `vcd_sv` | `vcs -full64 vcs_check_vcd.v -R +vcdfile=vcd.vcd -l vcd.log` / `vcs -full64 -sverilog +define+VCSCHK_VCD_SV vcs_check_vcd.v -R +vcdfile=vcd_sv.vcd -l vcd_sv.log` | V-49 / V-76 (VCD のヘッダを見る) |
| `lib58` | `vcs -full64 +define+VCSCHK_L58 -v vcs_check_lib/l58lib.v vcs_check_lib/lib_top.v -R -l lib58.log` | V-58 |
| `lib59a` / `lib59b` | `vcs -full64 -v vcs_check_lib/l59v.v -y vcs_check_lib/l59y +libext+.v vcs_check_lib/lib_top.v -R -l lib59a.log` / `vcs -full64 +define+VCSCHK_L59B -y vcs_check_lib/l59y +libext+.v -v vcs_check_lib/l59v.v vcs_check_lib/lib_top.v -R -l lib59b.log` | V-59 (`-v` と `-y` の順を入れ替える) |

コンパイルエラーになるのが確認内容の一部である実行 (`kw_v_sv`、`kw37_*`、`fl_hash`、`ce*` の多く など) があるため、1 本のコマンドにはまとめられません。エラーになったらそのまま次へ進んでください (スクリプトも止まりません)。

### 2.1 `$stop` の扱い (V-24、R-19)
バッチ (`-R`) で `$stop` に達すると、VCS が対話プロンプト (UCLI) で入力を待つことがあります。待たせないための方法を 2 つ用意しました。**どちらで実行したか**も返してください (スクリプトは両方流します)。
1. 標準入力を `/dev/null` にする: `... -R -l stop_null.log < /dev/null ; echo "exit=$?"`。入力が EOF なので、プロンプトが出ても終わるはずです。
2. UCLI のスクリプトを与える: デバッグ機能付きでコンパイルし、`./simv -ucli -do stop.tcl`。`stop.tcl` は `run` (`$stop` まで実行) のあと `quit` します。

見たいのは、`$stop` のメッセージ、`VCSRAW t24a after-stop` の行が出るか (=`$stop` の後も実行が続くか)、終了コード、入力待ちで止まったかどうか、です。

### 2.2 `-sverilog` の有無と `.sv` (V-25、R-33)
- `vcs_check_v.v` は Verilog-2005 の範囲だけで書いてあり、SV のキーワードを識別子に使っていないので、`-sverilog` の有無のどちらでも通るはずです。両方で流して結果が同じかを見ます (`v` と `v_sv`)。
- `vcs_check_kw.sv` を `-sverilog` なしで渡したとき (`kw_sv`)、拡張子だけで SV として扱われるかを見ます。扱われなければコンパイルエラーになるはずです。`+systemverilogext+.sv` を付けた場合 (`kw_sv_ext`) と `-sverilog` を付けた場合 (`kw_sv_sv`) も流します。
- `vcs_check_kw.v` は `logic`、`bit`、`int`、`string` を変数名に使っています。`-sverilog` なし (`kw_v`) では通り、`-sverilog` あり (`kw_v_sv`) ではエラーになる見込みです。

### 2.3 M1-T32 で足した項目 (V-42〜V-78)
M1 の作業中に決定事項ログ (`docs/STATUS.md`) と ivtest の調査 (`docs/milestones/M1/ivtest-triage.md` §4) で「VCS で確認する」とした項目を足しました。番号の無かった候補には V-61〜V-78 を振りました (`docs/milestones/M1/plan.md` §12)。置き場所は 4 つです。

1. **`vcs_check_v.v` に追加** (Verilog-2005 の範囲で、どの VCS でも通るはずのもの。`v` と `v_sv` で流れる): v11d (V-11 の追加)、v20d (V-20 の追加)、v42a、v44a、v46a、v56a、v57a、v63a、v75a。実行方法は変わりません。
2. **`vcs_check_sv.sv` に追加** (SV が要るもの): s46a (関数の output 引数)。実行方法は変わりません。
3. **`vcs_check_ce.v` (新規)**: 「そもそもコンパイルが通るか」を見たい項目は、1 つがエラーになると他の項目も見えなくなるので、`+define+VCSCHK_CE<case>` で 1 項目ずつ別にコンパイルします (V-37 の `kw37_*` と同じ形)。sv-sim の暫定がコンパイルエラーの項目は、通った場合に `svsim=(compile error) | DIFF` を出し、`got` に VCS での値を出します。
4. **`vcs_check_vcd.v` (新規、V-49/V-76)** と **`vcs_check_lib/` (新規、V-58/V-59)**: VCD のヘッダとライブラリの探索はコマンドラインやファイルを見るので、別の実行にしました。

**VCS での実行方法の変更点**: `run_vcs.sh` を使う場合は何も変わりません (追加の実行も自動で流れ、`summary.txt` にまとまります。時間は増えます)。手で流す場合は §2 の表の `ce*`・`vcd*`・`lib*` の行を足してください。新しく出てくるオプションは、plusarg を `-R` の後ろに書いて simv に渡すこと (`ce74` の `+v74=0xff`、`vcd*` の `+vcdfile=`)、`-v`・`-y`・`+libext+.v` (`lib*`) だけです。

| V-ID | 実行 (項目) | 何を見るか | sv-sim の暫定 |
|---|---|---|---|
| V-11 (追加) | `v` (v11d) | 32 ビットを超えるサイズなしの符号付きリテラル (`'sh1_0000_0000`、`4294967296`、`'sd4294967296`、`3000000000`、`'sh8000_0000`) を 40 ビットに入れたときの符号拡張 (= 自己決定の幅と符号) | `'sh` は値のビット数ちょうど (33 ビットで負)、10 進は符号ビットを足す (34 ビットで正)、2^31〜2^32-1 は 32 ビットの負 |
| V-20 (追加) | `v` (v20d) | `$timeformat(-8, 0, "", 0)` での `%t` の丸め (整数 25・15、実数 2.5・-25.0) | 0 から遠い方へ四捨五入 (`[3][2][0][-3]`) |
| V-42 | `v` (v42a) | `@(a + b)` で、同じ時刻の中で式の値が 1 → 0 → 1 と変わって戻った場合に起きるか | 起きない (`none`。既知の差、M3 で直す) |
| V-43 | `ce43`、`ce43_sv` (e43a)、`ce43r` (e43b) | 定義済みマクロ `SV_COV_*` (§20.14) があるか・値 (`-sverilog` の有無で)、`` `undef``/`` `define`` で変えられるか | どちらのモードでも定義 (`0 1 2 3 10 11 20 21 22 23 -2 -1 0 1 2`。-99 は未定義)、変えられる (`9`) |
| V-44 | `v` (v44a) | `2 ** 3 ** 2` の結合 (左か右か)、`-2 ** 2` (単項と `**` の強さ) | 左結合 (64)、単項が強い (4) |
| V-45 | `ce45` (e45a, c45a) | 内側の波かっこの無い入れ子の複製 `{2{3{a}}}` | 構文エラー |
| V-46 | `v` (v46a)、`sv` (s46a) | 同じ変数を 2 つの output に渡す `t(x, x)`、関数の output と戻り値が同じ変数 `x = f(x, x)` | 引数の順に書き戻す (2)、output の後に戻り値 (15) |
| V-47 | `ce47a`、`ce47b` | タスクの本体からモジュールの後で宣言される変数を使う、連続代入で暗黙のネットになる名前をその前で使う | どちらもエラー (`SM0002`) |
| V-48 | `ce48` | `.v` (`-sverilog` なし) のモジュールの中の空の項目 `;` | 警告して受理 |
| V-49 | `vcd` (d49a) | VCD の `$var` に範囲を出すか (`reg`、`reg [0:0]`、`reg [1:1]`、`[0:3]`、`integer`、`time`、`real`、ネット)、パラメータを出すか | 幅 > 1 か左端 ≠ 0 のときだけ範囲を出す、パラメータは出さない (provisional.txt の d49a) |
| V-50 | `ce50` | マクロ本体の行コメントが `\` で終わるとき、次の行もマクロ本体になるか | ならない (マクロはコメントの行で終わる。`12 1`) |
| V-51 | `ce51` | 2 項の `~&`・`~\|` | 構文エラー |
| V-52 | `ce52` | 括弧の無いサイズ付きの遅延 `#4'd5 ;` | 構文エラー |
| V-53 | `ce53a`、`ce53b` | 書式の引数の不足 (`"%d %d", a`)、知らない変換 (`%q`) のコンパイル時の扱いと実行時の表示 | 警告、実行する (不足は何も出さない、`%q` はそのまま出して引数を既定の書式で後ろに出す) |
| V-54 | `ce54` | 連結の中のサイズなし定数 `{1, a}` | エラー |
| V-55 | `ce55` | 4 ビットの出力ポートを 8 ビットのネットにつなぎ、親で上位 4 ビットに代入 | 多重ドライバ (M1 は `UN0302` でエラー。M2-T14a からは `x5`)。値は NOEXP |
| V-56 | `v` (v56a) | パラメータの上書きの式 `8'hFF + 8'h01` の幅 (範囲のあるパラメータ、型の無いパラメータ) | 範囲があれば 9 ビットで 256、無ければ自己決定で 0 |
| V-57 | `v` (v57a) | 時刻 0 の連続代入を `initial` より先に評価するか (関数の呼び出しを記録して見る) | 先に X で評価し、`initial` の後にもう一度 (`000000x3`)。**時刻 0 の競合そのものを見る項目**で、sv-sim の値は既定の実行順 (fifo) のもの |
| V-58 | `lib58` (l58a, l58b) | `-v` のライブラリのファイルが、先に読んだ入力ファイルのマクロと `` `timescale`` を引き継ぐか | 引き継がない (マクロは未定義、時間の単位は既定の 1s) |
| V-59 | `lib59a`、`lib59b` | 同じモジュールが `-v` のファイルと `-y` のディレクトリの両方にあるとき、どちらを使うか (コマンドラインの順を入れ替えて) | 常に `-v` (`v`) |
| V-60 | `ce60` | 非 ANSI のポート・タスクの引数で片方の宣言だけに範囲がある (`input n; wire [7:0] n;`) | 受理して範囲のある側に合わせる |
| V-61 | `ce61` | 単項演算子のすぐ後の単項の縮約 (`~ \|a`、`~ &a`、`~ ^a`) | 受理 (`~(\|a)`) |
| V-62 | `ce62` | 文字列の中の知らないエスケープ `"\q"` | `\` を捨てて `q` |
| V-63 | `v` (v63a) | 空の引数 (`$swrite(s, "a", , "b")`) | 空白 1 つ |
| V-64 | `ce64` | generate 領域の直下の名前の無い `begin`〜`end` (1364-2001 の形) | 受理 (sv-sim は generate が M2 なので、sv-sim の側では流していません) |
| V-65 | `ce65a`、`ce65b` (`-sverilog`) | 関数の中の非ブロッキング代入、`->` | M1 は未対応 (M3) のエラー |
| V-66 | `ce66` | モジュールの中 (`module`〜`endmodule` の間) の `` `timescale`` | 受理し、次のモジュールから効く (`1.000 1000.000`) |
| V-67 | `ce67` (`-sverilog`) | `wire real` | エラー |
| V-68 | `ce68` | `$itor` に実数を渡す | エラー |
| V-69 | `ce69` | ポートの並びの無いモジュールの中のポート宣言 (`output reg a;`) | エラー |
| V-70 | `ce70a`、`ce70b`、`ce70c` | Annex E の指令 (`` `delay_mode_zero`` 等)、Verilog-XL の指令 (`` `suppress_faults`` 等)、`` `protect``/`` `endprotect`` | Annex E は受理して無視、XL の指令と `` `protect`` は未定義のマクロでエラー |
| V-71 | `ce71` | ポート接続の式の中の宣言されていない名前 (`.r(!r)`) | エラー (暗黙のネットにしない) |
| V-72 | `ce72` | モジュールのインスタンスの括弧の無い `#3` | エラー |
| V-73 | `ce73` | 関数の引数がモジュールのパラメータと同じ名前で、その範囲にパラメータを使う (`input [w-1:0] w`) | 受理、範囲は外側のパラメータ (`21`) |
| V-74 | `ce74` | `$value$plusargs("v74=%h", v)` に `+v74=0xff` | `0x` を受け付けず、`x` で止まって 0 |
| V-75 | `v` (v75a) | `$printtimescale` が出すスコープの名前 (引数あり・なし) | 階層名。引数なしは `%m` と同じ (タスクの中ならタスクの名前まで) |
| V-76 | `vcd_sv` (d76a) | SV の名前の無い `begin` の中で宣言した変数を VCD のどのスコープに出すか | 名前のある外側のスコープ (sv-sim は SV のこの宣言が M3 なので、sv-sim の側では流していません) |
| V-77 | `ce77a`〜`ce77d` | `.v` を `-sverilog` なしで渡したときの 1800 だけの構文 (方向の無いタスクの引数、出力ポートに変数、`parameter` の無いパラメータのポート、入力ポートの既定値) | すべて受理 (sv-sim は `.v` も 1800 の文法で読む。ユーザ判断で VCS の結果を見て決める) |
| V-78 | `ce78` | 暗号化の範囲の外の `` `pragma protect`` | 警告して無視 |

- `vcd`・`vcd_sv` は `VCSCHK` の行で値を比べません。`summary.txt` に VCD のヘッダ (`$enddefinitions` まで) を写すので、`$scope`・`$var` の行を provisional.txt の d49a・d76a と目で比べます (識別コードと `$var` の並び順は比べなくてよい)。
- `ce*` の多くは「コンパイルが通るか」が結果です。通らなかった場合は `VCSCHK` の行が出ないので、ログのエラー (`Error-[...]`) が結果になります。

### 2.4 M2-T20 で足した項目 (V-79〜V-121 のうち M2a の分)
M2 (ネットと inout) の計画 (`docs/milestones/M2/plan.md` §11) の確認項目です。V-94〜V-98、V-103〜V-106、V-108 は M2b の項目で、後で足します (M2-T22)。

1. **`vcs_check_net.v` (新規、実行 `net`・`net_sv`)**: Verilog-2005 の範囲で、どのツールでも通るはずのもの。強度の項目は 1 行に 1 つの問いで、`got` は `%v` の文字列です。
2. **`vcs_check_ce.v` に追加** (実行 `ce80a`〜`ce121d`、49 回): コンパイルが通らない可能性のあるもの (`trireg`、ネットの遅延、型の違う `inout` の接続など)。1 ケースずつ別にコンパイルするので、1 つがエラーでも他の項目に影響しません。

新しいオプションは `+mindelays`・`+typdelays`・`+maxdelays` (`ce107*`) だけです。

**先に結果が欲しい項目**: 強度の組み合わせとスイッチの V-81、V-82、V-85、V-86、V-87、V-110、V-113、V-114 です (sv-sim の実装 M2-T11 の前にあると助かります)。`net`、`ce85`、`ce86` の 3 回で全部出ます。
```sh
vcs -full64 vcs_check_net.v -R -l net.log
vcs -full64 +define+VCSCHK_CE85 vcs_check_ce.v -R -l ce85.log
vcs -full64 +define+VCSCHK_CE86 vcs_check_ce.v -R -l ce86.log
```

`%v` の読み方 (暫定): `St1` のような 2 文字 + 値が普通の強度、`StL`/`StH` は「St0 か z」/「St1 か z」、`65X` のような数字 2 つは強度の範囲の両端 (7 = supply、6 = strong、5 = pull、4 = large、3 = weak、2 = medium、1 = small) です。最後の 1 文字が値を表します。

| V-ID | 実行 (項目) | 何を見るか | sv-sim の暫定 |
|---|---|---|---|
| V-79 | `net` (n79a–c) | 曖昧な強度 L/H の `%b`、式の中の値、連続代入で写した先の強度 | `x`、x、StX |
| V-80 | `net` (n80a–j)、`ce80a`、`ce80b` | `%v` の書式 (曖昧でない強度、x、駆動なし、L/H、両端の強さが違う範囲、ベクタ、部分選択、`$display` での表示、変数、式) | 範囲は数字 2 つ + 値 (`65X`、`650`、`361`)、ベクタは MSB から空白区切り、変数と式は strong |
| V-81 | `net` (n81a–g) | 曖昧な強度を含む組み合わせ 7 通り (StL + StH、それに pullup、PuL + WeH、StL + We1、StH + We0、StX + Pu1、StL + Su1) | 「取りうる値の集合」の定義 |
| V-82 | `net` (n82a–d) | `wand`/`wor` の強度の違うドライバ、同じ強度の逆の値 | 強い方、同じ強度は AND/OR |
| V-83 | `net` (n83a–b) | `tri0` + We1、`tri1` + We0 | pull が勝つ |
| V-84 | `ce84a`、`c`、`d`、`f`、`h`、`j` | `trireg`: 保持の値と強度 (a, b)、`small`/`large` (c)、減衰の時刻と強度 (d, e)、x で駆動した後の保持 (f)、制御 x の `bufif1` で駆動 (h)、その後の保持 (i)、一度も駆動しない (j) | 1、Me1 / Sm1 La1 / 50、MeX / MeX / 62X / MeX / MeX |
| V-85 | `ce85` | 1 を持つ `large` と 0 を持つ `small` を `tranif1` でつなぐ | 大きい容量が勝つ |
| V-86 | `net` (n86a–d)、`ce86` | `rtran` を通るごとの強度 (supply、strong から 5 段、large)、`tran` を通った supply、St0 と pullup の衝突 | supply → pull、strong → pull → weak → medium → small → small、large → medium、`tran` は supply → strong、PuX |
| V-87 | `net` (n87a–d) | 制御が x・z の `tranif1` と x の `rtranif1` の両側 | HiZ までの範囲 (`56X`、`PuH`)。駆動側は St1 のまま |
| V-88a–g | `ce88a1`〜`ce88f2` | ネット型の違う `inout` の接続 (12 通り。表は `vcs_check_ce.v` の V-88 の注釈)。`got` は「親の値 子の値」。V-88g は警告の有無 (コンパイルのログ) | 支配する型、無ければ親の型 + 警告 |
| V-88 | `ce88w1`、`ce88w2` | 幅の違う `inout` の接続 | 下位の揃うビットだけつなぐ |
| V-89 | `ce89` | 幅の広い入力ポートを通った pull の強度、余りの上位ビット | Pu1、`zzzz` |
| V-90 | `net` (n90a–c) | 子のポートの名前への `force` が親から見えるか (入力、`inout`、`release` の後) | 見える (`0`、`0`、`1`) |
| V-91 | `net` (n91a–b)、`ce91` (`-sverilog`) | 変数の `release` の後の値 (単独、`assign` 中、出力ポートで駆動) | 値を保つ、`assign` の値、ドライバの値 |
| V-92 | `ce92` | ネットの部分選択の `force`、その間のドライバの変化、`release` | `ac`、`3c`、`3a` |
| V-93 | `net` (n93a–d) | `force` の右辺の変化への追従 (変数、ネット)、すぐ次の文で見えるか (変数、ネット) | 追従する、見える |
| V-99 | `net` (n99a–h) | 遅延より短いパルス、ベクタの遅延の選び方 (6 通り)、遅延 0 の連続代入 | 消える、`#(4,5,3)` で 5・4・3・4・5・4、遅延なしと同じ |
| V-100 | `ce100` | ネットの遅延 3 と連続代入の遅延 2 | 足して 5 |
| V-101 | `net` (n101a–c) | ゲートの x への遷移の遅延 (2 値、3 値の指定)、z の入力 | 最小の遅延、x とみなす |
| V-102 | `net` (n102a–b) | 入力が変わらないゲートの出力 (時刻 0 の `#0` の後、10 ns) | 時刻 0 に評価される |
| V-107 | `ce107min`/`typ`/`max`、`ce107nmin`/`ntyp`/`nmax` | `(2:4:6)` に対する遅延の選択のオプション (ゲートと手続き、ネット) | 全部に効く |
| V-109 | `ce109` (e109a–e) | `` `unconnected_drive pull1`` の下で定義したモジュールの未接続のポート (入力の値と強度、`inout`、出力)、外で定義して中でインスタンス化した場合 (e109e、NOEXP) | 入力だけ Pu1、他は z |
| V-110 | `net` (n110a–e) | 有効な 2 つの `bufif1` の衝突、それに pullup、1 つと pullup | x / StX、x / StX、St0 |
| V-111 | `ce111` | `supply0` のネットへの 1 の連続代入 | 0 / Su0 |
| V-112 | `ce112a`、`ce112b` (`-sverilog`) | `uwire` のドライバが 1 つ (比較用)、2 つ | 通る、エラー |
| V-113 | `net` (n113a–b) | PuL + Pu1 の値と強度 | x / PuX |
| V-114 | `net` (n114a–c) | StL + Pu0 + WeH の値と強度、ドライバを逆の順に書いた場合の強度 | 0 / 650、順に依らない |
| V-115 | `net` (n115a–b) | 予約中と同じ値を再評価したときの出力の時刻 (連続代入、`or` ゲート) | 5 (予約を動かさない) |
| V-116 | `net` (n116a–b)、`ce116` | 強度だけの変化で `@(n)`・`$monitor("%v")` が起きるか、`%v` の表示は変わるか | 起きない、変わる |
| V-117 | `net` (n117a–c)、`ce117d` | ビット選択につないだ入力・出力ポートを通った pull の強度、子の中で入力ポートを駆動した値が親に見えるか | 強度を保つ、見える |
| V-118 | `net` (n118a–b) | 時刻 0 に `tri1`・pullup のネットで `@(posedge)` が起きるか | 起きない |
| V-119 | `ce119a`、`ce119b` (`-sverilog`)、`ce119c` | ゲートの出力に `reg`・`logic`、`tran` の端子に `reg` | エラー |
| V-120 | `ce120a`、`ce120b` | 2 ビットのネットをゲートの入力・出力の端子に | 最下位のビットを使い、警告 |
| V-121 | `ce121a`〜`ce121d` | 関数の中の `force`・`release`・`assign`・`deassign` | エラー |

## 3. 返してほしいもの
`run_vcs.sh` を使った場合は **`vcs_logs/summary.txt` 1 つ**です。中身は次のとおりです。手で流した場合は、同じものを集めてください。
- VCS の版: `vcs -ID` の出力のうち `version` を含む行だけ (ホスト名などは不要)。
- 各実行の終了コードと、ログの `VCSCHK` と `VCSRAW` で始まる行全部。
- コンパイルの警告とエラー (`Error-[...]`、`Warning-[...]`、`Lint-[...]` とその後の数行)。特に `warn.log` の警告が **どの行に出たか** (下の 5.1 のタグとの対応)。
- `net*`、`stop_*`、`nots_*`、`kw*`、`inc`、`fl_*`、`ce*`、`lib*`、`vcd*` の各ログの最後の十数行。
- `vcd`・`vcd_sv` の VCD のヘッダ (`summary.txt` に入ります)。
- `$stop` をどちらの方法で実行したか、入力待ちで止まったか。
- 普段使っているオプションと違うものを付けた・外した場合は、その内容。

## 4. 行の形式と判定
```
VCSCHK-BEGIN file=<ファイル名> version=1
VCSCHK <項目ID> <V-ID> | got=<VCS の値> | svsim=<sv-sim の暫定> | MATCH | len=<n>
VCSCHK <項目ID> <V-ID> | got=<VCS の値> | svsim=? | NOEXP | len=<n>
VCSCHK <項目ID> <V-ID> | got=(see VCSRAW <項目ID> lines) | svsim=<期待する出力> | RAW
VCSRAW <項目ID> ...                      ($monitor などが直接出す行)
VCSCHK-END total=<項目数> diff=<DIFF の数> noexp=<NOEXP の数> raw=<RAW の数>
```
- **`got` の表示** (R-20): `got` は `$sformat` (SV 版は `$sformatf`) で文字列に書き、テスト集の中のタスク `vc_puts` で表示します。先頭の 0 のバイトを飛ばし、残りを 1 バイトずつ `%c` で出します。こうすると、`%s` が先頭の 0 のバイトをどう出すか (それ自体が V-34 の確認項目) に表示が左右されません。表示できない文字と `<`、`|` は `<hh>` (16 進 2 桁)、X/Z を含むバイトは `<xx>` と書きます。`len=` は先頭の 0 のバイトを除いたバイト数です。
- 空白が意味を持つ値 (`%d` の自動幅など) は `[...]` で囲んであります。
- **`MATCH`/`DIFF`**: `got` と `svsim` の文字列 (Verilog 版はレジスタの値) を `===` (SV 版は `==`) で比べた結果です。
- **`NOEXP`**: sv-sim の暫定がまだ決まっていない項目です。VCS の値を記録するだけで、`diff` には数えません (§7 の未確定)。
- **`RAW`**: 結果が `$monitor` などの直接の出力 (`VCSRAW` の行)、`$stop` のメッセージ、終了コードである項目です。`svsim=` の期待と目で比べます (` / ` は行の区切り)。`diff` には数えません。
- `provisional.txt` には、このほかに **`WARN`** (警告の有無、`vcs_check_warn.v`) と **`COMPILE`** (コンパイルが通るか、エラーになるか) の項目があります。これらはログの行ではなく、コンパイルのログと終了コードで判定します。
- **`VCD`** (M1-T32、`vcs_check_vcd.v`): VCD のヘッダの `$scope`/`$var`/`$upscope` を、識別コードを除いて ` / ` でつないだものです (§2.3)。
- `RAW` の ` / ` は行の区切りですが、行そのものに ` / ` を含む項目 (v75a の `1ns / 1ps`) があるので、sv-sim の側の照合は行をつないだ文字列で比べます。

`svsim=` の値は `provisional.txt` と同じです (機械可読。`<項目ID> | <V-ID> | <種類> | <実行名> | <svsim>`)。

## 5. ファイルと項目
| ファイル | 内容 |
|---|---|
| `README.md` | この説明 |
| `run_vcs.sh` | 全部を流してログを集めるスクリプト (POSIX sh) |
| `provisional.txt` | sv-sim の暫定の結果 (全 352 項目、機械可読。M1-T32 で 75 項目、M2-T20 で 153 項目を追加) |
| `vcs_check_v.v` | Verilog-2005 の範囲の項目 (sv-sim は M1b から実行) |
| `vcs_check_net.v` | ネット・強度・遅延・`force` (V-79〜V-118 の M2a の分。Verilog-2005) |
| `vcs_check_sv.sv` | SV が要る項目 (`int`、`bit`、`logic`、`string`、`==?`。sv-sim は M3 から) |
| `vcs_check_warn.v` | コンパイル時の警告 (V-18、V-11、V-10) |
| `vcs_check_stop.v`、`stop.tcl` | `$stop` (V-24) |
| `vcs_check_nots_a.v`、`vcs_check_nots_b.v` | `timescale` の有無と混在 (V-19) |
| `vcs_check_kw.v`、`vcs_check_kw.sv` | SV キーワードと拡張子 (V-25) |
| `vcs_check_kw37.v` | マクロ本体のキーワード化 (V-37) |
| `vcs_check_inc/`、`v36a.vh` | `include` の探索順 (V-36)。`v36a.vh` はカレントディレクトリ側の同名ヘッダなのでここに置いています |
| `vcs_check_filelist/`、`f39_where.v`、`f39inc/` | filelist (V-39)。`f39_where.v` と `f39inc/` はカレントディレクトリ側の同名ファイルです。**直接 vcs に渡さないでください** |
| `vcs_check_data/` | `$readmemh` のデータ (V-35) |
| `vcs_check_ce.v` | 1 実行 1 ケース (V-43〜V-121 のうちコンパイルの可否を見るもの、通らない可能性のあるもの等。`+define+VCSCHK_CE<case>`) |
| `vcs_check_vcd.v` | VCD の `$var` (V-49、V-76) |
| `vcs_check_lib/` | `-v`/`-y` の探索 (V-58、V-59)。`lib_top.v` だけが入力で、`l58lib.v`・`l59v.v`・`l59y/` は `-v`/`-y` で渡すライブラリです |

`vcs_check_v.v` の時間を使う項目は、互いに干渉しないよう 100 ns ずつずらした時刻で実行します (0: 時間を使わない項目、100: V-27b・V-12a、200: V-12b、300: V-20、400: V-28、500: V-31、600: V-32、700: V-38b、800: V-40、900: V-41、1000: V-30・V-33、1100: V-42・V-56・V-57、1200: V-20 の v20d (`$timeformat` を変えるので `%t` の項目の後)、1300: V-22 と `$finish`)。V-57 は時刻 0 の競合を見る項目なので、値は 1100 で読みます。
このファイルのモジュールは `timescale 1ns/100ps` で、V-20 のために `timescale 1ns/1ps` のモジュールを 1 つ含みます (設計全体の精度は 1 ps)。

### 5.1 項目一覧
暫定の値は `provisional.txt` を見てください。条番号は IEEE 1800-2023 で、記憶によるもの (本文と未照合) です。

| V-ID | 項目 | 内容 (暫定の要点) |
|---|---|---|
| V-1 | v01a–c, s01a–b | 符号付きの最小値 / -1 と剰余 (§11.4.2)。最小値に折り返し、剰余 0 |
| V-2 | s02a–c | 2 値の 0 除算・剰余、`0 ** -1` (§11.4.2, §11.4.7)。0 |
| V-3 | v03a, s03a | 符号ビットが Z の `>>>`、幅以上のシフト (§11.4.10)。Z で埋める |
| V-4 | v04a, s04a | NaN・±∞ を整数へ、`int'()`、`$rtoi` (§6.12.1, §20.5)。0 |
| V-5 | s05a–b | X/Z や 0 のバイトを含む整数を `string` へ (§6.24.1)。X/Z は 0、0 のバイトは捨てる |
| V-6 | s06a–b | `atoi`/`atohex` (§6.16.9)。符号・空白・`0x` は解釈しない、先頭の `_` は飛ばす、32 ビットで切り詰め |
| V-7 | v07a–c | `%d` の自動幅、`%5d`、`%05d`、`%5h`、`%0h`、X/Z の埋め、`%1h`、`%-5d` (§21.2.1.3/4、M0 §3.9) |
| V-8 | v08a | 条件が X の `?:` で両側が z (§11.4.11)。x |
| V-9 | s09a–d | 2 値のデータと 4 値の自己決定オペランド (§11.6, §6.11.2)。4 値で評価、`bit` への代入で 0、X 添字の選択は 0 |
| V-10 | v10a, w10v, c10a | `$clog2(0)`、X を渡した場合 (実行時・定数式) (§20.8.1)。0、実行時は x |
| V-11 | v11a–c, w11a–b, w11v | 32 ビットを超えるサイズなしリテラル、64 ビットの文脈の `'hx` (§5.7.1)。広げて警告、x で拡張 |
| V-12 | v12a–b | 0/1/x/z の間のエッジ、多ビットの式 (§9.4.2)。表どおり、LSB だけ |
| V-13 | v13a | `%h`/`%o` の桁に X と Z が混在 (§21.2.1.4)。`X` |
| V-14 | v14a | X/Z を含む整数を `real` へ (§6.12.2)。X/Z は 0 |
| V-15 | v15a | 既知ビットの不一致と X を含む `==`/`!=` (§11.4.5)。不一致があれば 0 |
| V-16 | s16a | `==?` (§11.4.6)。右の X/Z だけワイルドカード |
| V-17 | v17a | `casez`/`casex` の照合 (§12.5.1) |
| V-18 | w18a–c, w18v | サイズ付きリテラルの切り詰めの警告 (§5.7.1)。0 以外が落ちたときだけ |
| V-19 | n19a–c, c19a | `timescale` が無いときの既定、混在 (§22.7)。1s/1s、混在は警告 |
| V-20 | v20a–c | `$timeformat` なしの `%t`、`%0t` (§20.4.2)。単位 = 全体の精度、小数 0 桁、幅 20 |
| V-21 | v21a–e | `$random` の系列 (§20.15.1, Annex N)。値は NOEXP、同じ seed で同じ系列 |
| V-22 | v22a | `$finish` のスロットの `$strobe`/`$monitor` (§20.2)。表示しない |
| V-23 | v23a–f | 書式なしの引数の表示幅 (§21.2.1)。10 進の自動幅 (`$swrite*` で確認) |
| V-24 | t24a | バッチでの `$stop` と終了コード (§20.2)。表示して終了、0 |
| V-25 | k25a–b, c25a–e | `.v` の SV キーワード、`-sverilog`、`.sv` の扱い (§22.14) |
| V-26 | v26a–h | 実数の表示 `%f %e %g`、幅・精度、書式なし、`%d` (§21.2.1)。C の printf と同じ |
| V-27 | v27a–b | 変数宣言の初期化子と `initial` の順序、初期化子で `@` が起きるか (§6.8)。初期化子が先、起きない |
| V-28 | v28a | `$monitor` の同時刻の複数変化、`$monitoroff/on`、2 回目の `$monitor` (§21.2.3) |
| V-29 | v29a | `case` の式と項目の幅・符号の拡張、X を含む項目 (§12.5) |
| V-30 | v30a | ポート幅の不一致、符号付きポート (§23.3.3) |
| V-31 | v31a–c | 遅延の丸め (`#1.55`、`#1.25`)、X/Z の遅延、負の遅延 (§9.4.1)。四捨五入、0、符号なし |
| V-32 | v32a | `$time` の丸めと `$realtime` (§20.3.1)。四捨五入 |
| V-33 | v33a–f | `%m` (名前付きブロック、タスク、タスク内のブロック、関数) (§21.2.1.6) |
| V-34 | v34a–f | `%s` の先頭の 0 のバイト、X/Z のバイト、多ビットの `%c` (§21.2.1.7) |
| V-35 | v35a–e | `$readmemh` の不足・範囲外・x/z・開始 > 終了 (§21.4) |
| V-36 | i36a–c | `include "f"` の探索順 (§22.4)。カレント → include する側のディレクトリ → `+incdir+` |
| V-37 | k37a–c, c37a–c | `begin_keywords` とマクロ本体のキーワード化 (§22.14)。定義時の表、連結の結果だけ使用位置の表 |
| V-38 | v38a–b | min:typ:max の既定の選択 (§11.11)。typ |
| V-39 | f39a–e, c39c | filelist の `#` 行、相対パスの基準 (`-f`/`-F`)、環境変数 |
| V-40 | v40a | タスクの output の実引数の動的な添字 (§13.3)。呼び出し時の添字 |
| V-41 | v41a | `@(posedge a[i])` で `i` だけが変わる場合 (§9.4.2)。起きる |
| V-42〜V-78 | (§2.3 の表) | M1-T32 で追加。V-11 の v11d と V-20 の v20d も §2.3 |
| V-79〜V-121 | (§2.4 の表) | M2-T20 で追加 (M2a の分) |

## 6. sv-sim の側での使い方
- `vcs_check_v.v` を M1b で、`vcs_check_sv.sv` を M3 で sv-sim で実行し、`DIFF` が 0 (= `provisional.txt` と一致) であることを確かめます (M1 plan §11.1、B-10)。照合は `crates/svsim-cli/tests/vcs_check.rs` で、M1-T32 から `ce*`・`vcd`・`lib*` も流し、`CHK` の行の `svsim=` が provisional.txt と同じことも確かめます。sv-sim で流さない実行は `sv`・`kw_sv*`・`kw37_2`・`stop_simv`・`stop_ucli` と、`ce64` (generate は M2)・`vcd_sv` (SV の名前の無いブロックの宣言は M3) です。M2-T20 の実行 (`net`・`net_sv`・`ce80a`〜`ce121d`) は、M2a の実装 (ネットの解決など) が入ってから sv-sim で流します。`vcs_check_warn.v` などの `WARN`/`COMPILE` の項目は、sv-sim の診断と `provisional.txt` を比べます。
- VCS の結果が届いたら、`DIFF` の項目ごとに、マネージャが「暫定を VCS に合わせるか、`--compat=vcs` に回すか」を判断します (M0 の方針)。`NOEXP` の項目は、そのときに暫定を決めて `provisional.txt` と各ファイルの `svsim=` を更新します。
- `provisional.txt` を変えたときは、対応するテストファイルの `vc_check(...)` の最後の引数も同じ値に直してください (2 か所が同じであることが前提です)。

## 7. 未確定 (規格の本文が確認できない点、計画から値を決めきれない点)
推測で暫定を決めずに、`NOEXP` にした項目と、計画の記述から導いたが根拠が弱い項目です。

### 7.1 暫定の値を置いていない項目 (NOEXP)
- **V-21 (v21a–d)**: `$random` の具体的な数値。Annex N の C のコードの本文が手元に無く、正確に計算できないため。同じ seed で同じ系列になること (v21e) だけを判定しています。sv-sim が Annex N を実装した時点で値を埋めます。
- **V-7 (v07c)**: `%-5d` (左詰め)。M0 §3.9 の規則 7 で「規格にあるか未確認」のまま。
- **V-26 (v26h)**: 実数を `%d` (自動幅) で表示したときの幅。計画は「整数に丸める」までで、幅を決めていない。
- **V-34 (v34d–f)**: 真ん中の X のバイト (0 とみなした後に 0 のバイトを `%s` でどう出すか)、1 ビットだけ X のバイト (ビット単位で 0 にするか、バイト全体を 0 にするか)、`%c` に 16 ビットの値を渡したとき (下位 8 ビットか)。
- **V-109 (e109e)**: 指令の外で定義し、中でインスタンス化したモジュールの未接続の入力 (§7.2)。
- **V-10 (c10a, w10v)**: 定数式の `$clog2(8'bx)`。計画は「診断」とだけあり、エラーか警告か、値をどうするかは決まっていない。

### 7.2 計画から導いたが、規格の本文と照合していない暫定
- **V-35 (v35e)**: 開始アドレス > 終了アドレスのとき、アドレスを減らしながら読む (規格の記憶による)。**(v35c)**: 範囲外のアドレスの語は「警告して無視」したあと、続きの `@1 01` を読み続ける、と解釈した。
- **V-28 (v28a)**: `$monitoron` を呼ぶと、値が変わっていなくてもその時点で表示する、とした (§21.2.3 の「監視の開始時の値を示すため、`$monitoron` の直後に表示する」趣旨の記述に従う。M1-T28 で暫定を改訂。条文との照合は VCS 確認で)。
- **V-20 (v20a)**: `%0t` は埋めない (`300000`)。計画は `%0t` の暫定を書いていないので、M0 §3.9 規則 4 (`%0d` 等は最小表示) に合わせた。
- **V-30 (v30a)**: 符号付きの 4 ビットの出力ポートを符号なしの 8 ビットのネットにつないだとき、符号拡張 (`ff`) とした (ポート接続を代入として扱う §23.3.3 の読み方)。
- **V-29 (v29a)**: `case` の幅と符号の決め方は計画 §4.4 (規格 §12.5 の規則は未検証) による。
- **V-31 (v31c)**: 負の遅延を 64 ビットの符号なしとして扱うので、`$finish` までに起きない (`none`) とした。
- **V-32 (v32a)**: `$time` の .5 の丸めを切り上げ (`600.5` → `601`) とした (計画の「四捨五入」)。
- **V-23**: `$display` そのものの出力は文字列として比べられないので、同じ書式規則の `$swrite`/`$swriteh`/`$swriteb` (§21.3.3) で確かめています。`$display` と `$swrite` で表示が違う実装の場合は区別できません。
- **V-11 (v11a)**: 10 進の `4294967296` の幅 (33 か、符号付きとして 34 か) は計画に無いので、どちらでも同じになる `%h` の表示で比べています。
- **V-36**: VCS が include する側のディレクトリを全く探さない場合、i36b が `incdir` になります (探さないのか順位が低いのかは、このテストでは区別しません。区別するにはヘッダが includer にだけある場合が必要ですが、見つからないとコンパイルエラーになるため入れていません)。
- **V-39 (fl_hash)**: `#` の行が注釈でない場合はコンパイルエラーになり、f39c の行は出ません (そのこと自体が結果です)。
- **V-57 (v57a)**: 時刻 0 の競合そのものを見る項目です。sv-sim の値は既定の実行順 (fifo) のもので、`--sched-order reverse` などでは `00000003` になります。VCS の値は「VCS が時刻 0 にどの順で評価するか」の記録として扱ってください。
- **V-55 (e55a)**: sv-sim は M1 では多重ドライバを解決しなかった (`UN0302`) ので、値は NOEXP にしました (M2-T14a からは `x5`)。
- **V-65**: 1800 で許されるかが問題なので `-sverilog` でだけ流します。`-sverilog` なしの結果も欲しい場合は、`run_vcs.sh` の `ce65a`・`ce65b` の行から `-sverilog` を外して流してください。
- **V-67**: `wire real` も `-sverilog` でだけ流します (1364 の文法には無いため)。
- **V-76 (d76a)**: 名前の無いブロックの変数を外側のスコープのどこに並べるかは決めていません (provisional.txt では `w4` の後に置いた)。sv-sim の側では流していないので、並びは M3 で実装するときに決めます。
- **V-75 (v75a)**: §20.4.1 は「引数が無ければ呼んだモジュール」と読めますが、sv-sim は `%m` と同じ (呼んだスコープ、ここではタスク `v75a` まで) の名前を出します。この違いも VCS で見ます。
- **V-88 (`ce88*`)**: 計画は支配関係の細部を記憶としている (M2 plan §4.5)。V-88g は「支配関係の無い組 (`ce88b1`・`b2`・`c1`・`c2`) で警告が出るか」を、ログで見る項目とした。
- **V-109 (e109e)**: 指令が効くのがモジュールの定義の位置かインスタンス化の位置かは計画から読み切れない。e109a〜d は定義が指令の下にある形 (M2 test-plan TC39 と同じ) で、外で定義して中でインスタンス化した形は NOEXP。
- **V-112**: `uwire` を `-sverilog` なしで知らない版があり得るので、`-sverilog` で流す。`ce112a` (ドライバ 1 つ) も通らなければ、`ce112b` のエラーは多重ドライバのものではない。
- **V-118 (n118a、n118b)**: 時刻 0 の事象と `always` の開始の順に依存しうる。`none` は「`always` が事象を見なかった」という意味。
- **V-119 (e119b)**: sv-sim は `logic` が M3 からなので、M2 の間は別の理由 (`UN0001`) でエラーになる。
- **M2-T20 の構文**: VCS でも Icarus でも手元では確かめていない (sv-sim の `parse` だけ)。Icarus は CI の `icarus-vcs-check` で流す。Icarus が対応していない構文 (`trireg` など) のケースは、そこでコンパイルエラーになりうる。
- 条番号はすべて記憶によるもので、規格の本文と照合していません。

### 7.3 VCS のオプションについての未確認事項 (U-7)
- `-Mdir=`、`-debug_access`、`+lint=all`、`+systemverilogext+`、`-F`、`-ucli -do` の綴りと意味は、VCS の版によって違う可能性があります。通らない場合は環境変数 (`VCS_UCLI_OPTS`、`VCSCHK_NO_MDIR`) で外すか、手で流してください。
- ユーザが普段使うオプション (`+v2k`、`-timescale=`、`-sverilog` の常用 等) は未確認です (U-7)。`-timescale=` を常に付けている場合、V-19 と V-20 の結果が変わるので、その旨を書いてください。
- `begin_keywords` には VCS が知っている保証のある `"1364-2005"` と `"1800-2005"` を使いました (`"1800-2023"` を知らない版があり得るため)。
