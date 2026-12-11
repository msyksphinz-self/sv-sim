# VCS 確認用テスト集 (M1-T8)

IEEE 1800 で決まっていない挙動や、実装によって分かれる挙動を、業務環境の VCS で実行して確かめるためのテスト集です (M0 の決定 U-7)。
対象は M0 の V-1〜V-18 (M0 test-plan 付録 A の A-1〜A-18) と、M1 で追加した V-19〜V-41 です (`docs/milestones/M0/plan.md` §11、`docs/milestones/M1/plan.md` §11・§12)。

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

- 1 回の実行で全項目 (コンパイル 23 回、simv の単独実行 2 回) が流れ、`vcs_logs/summary.txt` に必要な行が全部まとまります。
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
- 各実行の成果物は出力先に置きます: `<run>.log` (`-l` のログ)、`<run>.out` (標準出力・標準エラー)、`<run>.exit` (終了コード)、`<run>.cmd` (実際のコマンド)。`simv` と `csrc` も `-o`・`-Mdir=` で出力先に作るので、このディレクトリは汚れません。
- シミュレーションの標準入力は全部 `/dev/null` です。`$stop` で入力待ちになっても止まりません (R-19)。
- **カレントディレクトリは必ず `tests/vcs-check`** です (スクリプトは自分で移動します)。V-35 (`$readmemh`) のデータファイル、V-36 (`include` の探索) と V-39 (filelist の相対パス) は、カレントディレクトリに依存する項目だからです。

## 2. 手で流す場合 (スクリプトと同じ内容)

`tests/vcs-check` で実行します。`-o`・`-Mdir=` は省略しています (付けなければ `simv`・`csrc` がカレントにできます)。

| 実行名 | コマンド | 対象 |
|---|---|---|
| `v` | `vcs -full64 vcs_check_v.v -R -l v.log` | Verilog モード |
| `v_sv` | `vcs -full64 -sverilog vcs_check_v.v -R -l v_sv.log` | 同じファイルを SV モードで |
| `sv` | `vcs -full64 -sverilog vcs_check_sv.sv -R -l sv.log` | SV が要る項目 |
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

コンパイルエラーになるのが確認内容の一部である実行 (`kw_v_sv`、`kw37_*`、`fl_hash` など) があるため、1 本のコマンドにはまとめられません。エラーになったらそのまま次へ進んでください (スクリプトも止まりません)。

### 2.1 `$stop` の扱い (V-24、R-19)
バッチ (`-R`) で `$stop` に達すると、VCS が対話プロンプト (UCLI) で入力を待つことがあります。待たせないための方法を 2 つ用意しました。**どちらで実行したか**も返してください (スクリプトは両方流します)。
1. 標準入力を `/dev/null` にする: `... -R -l stop_null.log < /dev/null ; echo "exit=$?"`。入力が EOF なので、プロンプトが出ても終わるはずです。
2. UCLI のスクリプトを与える: デバッグ機能付きでコンパイルし、`./simv -ucli -do stop.tcl`。`stop.tcl` は `run` (`$stop` まで実行) のあと `quit` します。

見たいのは、`$stop` のメッセージ、`VCSRAW t24a after-stop` の行が出るか (=`$stop` の後も実行が続くか)、終了コード、入力待ちで止まったかどうか、です。

### 2.2 `-sverilog` の有無と `.sv` (V-25、R-33)
- `vcs_check_v.v` は Verilog-2005 の範囲だけで書いてあり、SV のキーワードを識別子に使っていないので、`-sverilog` の有無のどちらでも通るはずです。両方で流して結果が同じかを見ます (`v` と `v_sv`)。
- `vcs_check_kw.sv` を `-sverilog` なしで渡したとき (`kw_sv`)、拡張子だけで SV として扱われるかを見ます。扱われなければコンパイルエラーになるはずです。`+systemverilogext+.sv` を付けた場合 (`kw_sv_ext`) と `-sverilog` を付けた場合 (`kw_sv_sv`) も流します。
- `vcs_check_kw.v` は `logic`、`bit`、`int`、`string` を変数名に使っています。`-sverilog` なし (`kw_v`) では通り、`-sverilog` あり (`kw_v_sv`) ではエラーになる見込みです。

## 3. 返してほしいもの
`run_vcs.sh` を使った場合は **`vcs_logs/summary.txt` 1 つ**です。中身は次のとおりです。手で流した場合は、同じものを集めてください。
- VCS の版: `vcs -ID` の出力のうち `version` を含む行だけ (ホスト名などは不要)。
- 各実行の終了コードと、ログの `VCSCHK` と `VCSRAW` で始まる行全部。
- コンパイルの警告とエラー (`Error-[...]`、`Warning-[...]`、`Lint-[...]` とその後の数行)。特に `warn.log` の警告が **どの行に出たか** (下の 5.1 のタグとの対応)。
- `stop_*`、`nots_*`、`kw*`、`inc`、`fl_*` の各ログの最後の十数行。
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

`svsim=` の値は `provisional.txt` と同じです (機械可読。`<項目ID> | <V-ID> | <種類> | <実行名> | <svsim>`)。

## 5. ファイルと項目
| ファイル | 内容 |
|---|---|
| `README.md` | この説明 |
| `run_vcs.sh` | 全部を流してログを集めるスクリプト (POSIX sh) |
| `provisional.txt` | sv-sim の暫定の結果 (全 124 項目、機械可読) |
| `vcs_check_v.v` | Verilog-2005 の範囲の項目 (sv-sim は M1b から実行) |
| `vcs_check_sv.sv` | SV が要る項目 (`int`、`bit`、`logic`、`string`、`==?`。sv-sim は M3 から) |
| `vcs_check_warn.v` | コンパイル時の警告 (V-18、V-11、V-10) |
| `vcs_check_stop.v`、`stop.tcl` | `$stop` (V-24) |
| `vcs_check_nots_a.v`、`vcs_check_nots_b.v` | `timescale` の有無と混在 (V-19) |
| `vcs_check_kw.v`、`vcs_check_kw.sv` | SV キーワードと拡張子 (V-25) |
| `vcs_check_kw37.v` | マクロ本体のキーワード化 (V-37) |
| `vcs_check_inc/`、`v36a.vh` | `include` の探索順 (V-36)。`v36a.vh` はカレントディレクトリ側の同名ヘッダなのでここに置いています |
| `vcs_check_filelist/`、`f39_where.v`、`f39inc/` | filelist (V-39)。`f39_where.v` と `f39inc/` はカレントディレクトリ側の同名ファイルです。**直接 vcs に渡さないでください** |
| `vcs_check_data/` | `$readmemh` のデータ (V-35) |

`vcs_check_v.v` の時間を使う項目は、互いに干渉しないよう 100 ns ずつずらした時刻で実行します (0: 時間を使わない項目、100: V-27b・V-12a、200: V-12b、300: V-20、400: V-28、500: V-31、600: V-32、700: V-38b、800: V-40、900: V-41、1000: V-30・V-33、1100: V-22 と `$finish`)。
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

## 6. sv-sim の側での使い方
- `vcs_check_v.v` を M1b で、`vcs_check_sv.sv` を M3 で sv-sim で実行し、`DIFF` が 0 (= `provisional.txt` と一致) であることを確かめます (M1 plan §11.1、B-10)。`vcs_check_warn.v` などの `WARN`/`COMPILE` の項目は、sv-sim の診断と `provisional.txt` を比べます。
- VCS の結果が届いたら、`DIFF` の項目ごとに、マネージャが「暫定を VCS に合わせるか、`--compat=vcs` に回すか」を判断します (M0 の方針)。`NOEXP` の項目は、そのときに暫定を決めて `provisional.txt` と各ファイルの `svsim=` を更新します。
- `provisional.txt` を変えたときは、対応するテストファイルの `vc_check(...)` の最後の引数も同じ値に直してください (2 か所が同じであることが前提です)。

## 7. 未確定 (規格の本文が確認できない点、計画から値を決めきれない点)
推測で暫定を決めずに、`NOEXP` にした項目と、計画の記述から導いたが根拠が弱い項目です。

### 7.1 暫定の値を置いていない項目 (NOEXP)
- **V-21 (v21a–d)**: `$random` の具体的な数値。Annex N の C のコードの本文が手元に無く、正確に計算できないため。同じ seed で同じ系列になること (v21e) だけを判定しています。sv-sim が Annex N を実装した時点で値を埋めます。
- **V-7 (v07c)**: `%-5d` (左詰め)。M0 §3.9 の規則 7 で「規格にあるか未確認」のまま。
- **V-26 (v26h)**: 実数を `%d` (自動幅) で表示したときの幅。計画は「整数に丸める」までで、幅を決めていない。
- **V-34 (v34d–f)**: 真ん中の X のバイト (0 とみなした後に 0 のバイトを `%s` でどう出すか)、1 ビットだけ X のバイト (ビット単位で 0 にするか、バイト全体を 0 にするか)、`%c` に 16 ビットの値を渡したとき (下位 8 ビットか)。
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
- 条番号はすべて記憶によるもので、規格の本文と照合していません。

### 7.3 VCS のオプションについての未確認事項 (U-7)
- `-Mdir=`、`-debug_access`、`+lint=all`、`+systemverilogext+`、`-F`、`-ucli -do` の綴りと意味は、VCS の版によって違う可能性があります。通らない場合は環境変数 (`VCS_UCLI_OPTS`、`VCSCHK_NO_MDIR`) で外すか、手で流してください。
- ユーザが普段使うオプション (`+v2k`、`-timescale=`、`-sverilog` の常用 等) は未確認です (U-7)。`-timescale=` を常に付けている場合、V-19 と V-20 の結果が変わるので、その旨を書いてください。
- `begin_keywords` には VCS が知っている保証のある `"1364-2005"` と `"1800-2005"` を使いました (`"1800-2023"` を知らない版があり得るため)。
