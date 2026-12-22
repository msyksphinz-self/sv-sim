# M2-T4: ivtest の基準の計測 (B0) と `ivtest-m2`

- 目的: M2 plan §9.2 の「基準の計測」。Compare 段階 (ゴールドとの照合) を入れた直後に、**M1 の機能のまま**で ivtest の全段を測り、
  M2 の受け入れ (IV-1/IV-2、REG-3) の比較の基準と、部分集合 `corpus/subsets/ivtest-m2.txt` を作る。U-2 (目標 70%/80%) の分母と数値の見直しの材料もここにまとめる。
- ivtest は GPL なので、ここにはテストのコードやゴールドを写さず、件数とケース名と言葉での説明だけを書く。

- **M2-T4-fix (2026-12-22)**: 照合の規則を厳しくして B0 を測り直した。**B0 の件数は変わらない** (変わったのは br1000 の失敗の分類だけ)。
  §1〜§9 は元の計測のまま残し、新しい規則・前後の表・変わったケースは **§10** に書く。

## 1. 計測の条件

| 項目 | 値 |
|---|---|
| sv-sim の版 | HEAD `9f9a28e` + M2-T4 の変更 (`crates/svsim-corpus` の Compare 段階と作業ディレクトリ。sv-sim 本体の機能は M1 のまま) |
| ivtest | `dfeee909ed9f20b4870dd93423156c0170c0e1ff` (タグ v13_0)、`regress-vlg.list` の 1769 件 (fsv の上書きは M1-T30 K-b のまま) |
| コマンド | `cargo build --release -p svsim-corpus` の後、`svsim-corpus run ivtest --out /tmp/m2t4-b0` (リポジトリの最上位で実行。`--jobs` は既定 = CPU 数 16) |
| 所要時間 | 約 6 秒 (壁時計。16 スレッド) |
| 結果 | `results.jsonl`・`summary.json` (マネージャの確認用に `/tmp/m2t4-b0/` に置いた。コミットはしない) |

同じ HEAD の M1 の runner (Compare なし) で測った値 (`/tmp/m2t4-iv-base`) と、Preprocess〜Simulate の全ケースの段階の結果が**完全に一致**することを確かめた
(差 0 件。作業ディレクトリと VCD の書き出しを足しても Simulate までの結果は変わらない)。

sv-tests (キャッシュ `/tmp/w7t7-cache`、release) も変更の前後で `results.jsonl` (所要時間を除く) と `summary.json` が**バイト単位で同じ**:
Preprocess の段階判定 918/924、S-1 (subset m1 の Parse) 129/137、最終判定 AsExpected 206 / Unexpected 0 / Undetermined 822。

## 2. 全段の件数 (B0)

### 2.1 段階 × 結果

| 段階 | Pass | Fail | Unsupported | Skipped |
|---|---|---|---|---|
| Preprocess | 1741 | 6 | 0 | 22 |
| Parse | 1656 | 11 | 74 | — |
| Elaborate | 1061 | 111 | 484 | — |
| Simulate | 1034 | 1 | 0 | — |
| **Compare** | **953** | **81** | 0 | — |

Timeout 0、panic 0。

### 2.2 段階判定

| 段階 | AsExpected / 分母 | Unexpected | EarlyFail | Undetermined | 対象外 |
|---|---|---|---|---|---|
| Preprocess | 1741/1769 (98.4%) | 2 | 4 | 22 | 0 |
| Parse | 1656/1765 (93.8%) | 1 | 10 | 98 | 4 |
| Elaborate | 1156/1765 (65.5%) | 16 | 0 | 593 | 4 |
| Simulate | 1034/1529 (67.6%) | 1 | 0 | 494 | 240 |
| **Compare** | **953/1528 (62.4%)** | **81** | 0 | 494 | 241 |

### 2.3 最終判定 (Compare 込み) と M1 の判定 (Simulate まで) の比較

| | AsExpected | Unexpected | Undetermined |
|---|---|---|---|
| M1 の判定 (Compare なし、同じ HEAD) | 1169 | 20 | 580 |
| **B0 (Compare 込み)** | **1088** | **101** | 580 |

差はちょうど Compare の `Fail` の 81 件 (Simulate までは合格していたケースが、出力の照合で `Unexpected` になった。plan §14.3 の「見かけの回帰」)。

種類別 (B0):

| 種類 | target | AsExpected | Unexpected | Undetermined |
|---|---|---|---|---|
| normal | Compare | 953 | 89 | 486 |
| normal (既知の差で期待をエラーにしたもの) | Elaborate | 1 | 3 | 2 |
| CE | Elaborate | 118 | 7 | 81 |
| CO | Elaborate | 16 | 2 | 6 |
| RE | Simulate | 0 | 0 | 1 |
| NI | Preprocess | 0 | 0 | 4 |

`Undetermined` 580 件の止まり方: Elaborate の Unsupported 484、Parse の Unsupported 74、Preprocess の Skipped 22。

## 3. Compare 段階

### 3.1 照合の規則 (ivtest のドライバの挙動から確かめたもの)

ivtest のドライバ (`vvp_reg.pl`、`perl-lib/Diff.pm`、`perl-lib/RegressionList.pm`。GPL) の挙動を読んで決めた。コードは写していない。実装は
`crates/svsim-corpus/src/compare.rs` (規則の doc と単体テスト) と `runners.rs` の `CompareRunner`。

| 一覧の 4/5 欄目 | 件数 (vlg+fsv の上書き後、normal のうち Compare まで行くもの) | 規則 |
|---|---|---|
| `gold=<f>` | 354 | 正規化した sv-sim の標準出力と `gold/<f>` が行ごとに一致 |
| `unordered=<f>` | 0 (一覧に 1 行あるが、Compare まで行くケースには無い) | 行を並べ替えてから一致 |
| `diff=<a>:<b>[:<n>]` | 7 | ケースの作業ディレクトリのファイル `a` と `<root>/<b>` が、先頭 `n` 行を両方から除いて一致 |
| なし | 1167 | **出力に、前後の空白を除いて大文字小文字を区別せずに `passed` だけの行が 1 行以上ある** (ドライバの規則そのまま。`FAILED` の行があっても `PASSED` の行があれば合格) |

- **ゴールドの無い `normal` の判定規則** (TC54 #6 の「T4 の報告で確定」): 上の表の最後の行。ドライバにはほかに VHDL の `report note` の形の規則があるが、Verilog のケースには関係しないので入れていない。
- **比べる出力**: ドライバは iverilog と vvp の標準出力・標準エラーを 1 つのログにまとめてゴールドと比べる (ゴールドに Icarus のコンパイルの警告や実行時の警告が入っている)。
  sv-sim は**シミュレーションの標準出力だけ**を比べる (警告の文言が違うので、混ぜても一致しない)。
- **正規化**: `svsim-difftest` の Icarus の行の規則 (`VCD info: dumpfile ...` の行、`<file>:<line>: $finish called at ...` の行、sv-sim の `$finish called at ...` の行を除く、
  最後の行の改行の有無を区別しない) を両方に掛ける。**(M2-T4-fix で変更: `$finish`/`$stop` の行は捨てずに種類と時刻を比べる。§10.1)**その前に `\r\n` を `\n` にする (ドライバも同じ)。行末の空白は残す (ドライバも残す)。
- **CE と RE のゴールドは比べない**: CE のゴールド (42 件) は Icarus のエラーメッセージ、RE のゴールド (1 件) は実行時エラーのメッセージなので、sv-sim のメッセージと比べても意味が無い。
  CE は Elaborate まで、RE は Simulate までの判定のまま (M1 と同じ)。
- `EF` (期待どおりの不一致) は M1 と同じく種類の `Skipped` (vlg の一覧には無い)。
- **失敗の分類** (`Fail` の `category`): `compare-mismatch` (違う。メッセージに最初に違う行)、`compare-no-passed` (`PASSED` の行が無い)、`compare-gold-missing`、
  `compare-output-missing` (`diff=` の出力ファイルを sv-sim が書かなかった)、`compare-no-output` / `compare-bad-spec` (内部の誤り。B0 で 0 件)。

### 3.2 Compare の内訳 (B0)

| 照合の種類 | Compare まで進んだ | Pass | Fail |
|---|---|---|---|
| gold | 229 | 187 | 42 (`compare-mismatch`) |
| passed (ゴールドなし) | 803 | 766 | 37 (`compare-no-passed`) |
| diff | 2 | 0 | 2 (`compare-mismatch`) |
| 計 | 1034 | 953 | 81 |

Compare まで進んだ normal のケースの合格率は **953/1034 = 92.2%** (M2 の機能のケースが Compare に進んだときの見込みの目安。§6.3)。

### 3.3 Compare の失敗 81 件の分類 (目安。原因の段階の特定は T19a)

| 分類 | 件数 | ケース | 説明 |
|---|---|---|---|
| A. ゴールドに Icarus のメッセージがある | 24 | array_word_check br1007 br916a br916b br_gh127a br_gh127c br_gh127d br_gh127f format macro_redefinition macro_replacement mem1 nested_impl_event2 pic pr1792152 pr1830834 pr1866215 pr1866215b pr2043585 pr3441576 pr751 readmem-error sel_rval_bit_ob sel_rval_part_ob | ゴールドに `<file>:<n>: warning: ...`、`SORRY: ...`、`WARNING: ...`、`VCD warning: ...` 等の行がある。sv-sim の標準出力には出ないので、出力が正しくても一致しない (`ICARUS:*` の既知の差の候補。Q-3 の回答により目標の分子に数えない) |
| B. `$readmemh`/`$readmemb` の相対パス | 11 | pr2709097 pr690 pr704 readmemb1 readmemb2 readmemb3 readmemh1 readmemh1a readmemh2 readmemh3 readmemh4 | ivtest のドライバは作業ディレクトリ `<root>` で実行するので `ivltests/x.dat` が読める。sv-sim の runtime はプロセスの作業ディレクトリから読むので見つからない (§7 の T18 への申し送り) |
| C. VCD のヘッダ | 2 | dump_memword vcd-dup | `diff=` の VCD。`$version` が `Icarus Verilog` と `sv-sim 0.1.0` で違う (先頭 2 行は読み飛ばすが `$version` は 5 行目)。識別子の付け方も違いうる |
| D. その他 (出力の値・形の違い) | 44 | br1006 br1008 br1029a br1029b br968 br_gh99a br_gh99p br_gh99q br_gh99r concat3 concat4 param_string port-test5 port-test6 pr1002a pr1026 pr1474318 pr1695322 pr1698499 pr1703120 pr1776485 pr1820472 pr1861212a pr1877743 pr1985582 pr2159630 pr2166311 pr2172606b pr2202706c pr243 pr2453002 pr2837451 pr2973532 pr2974051 pr2986528 pr3197917 pr590 pr596 pr812 pr985 signed10 signed_a specify4 string13 | ケースが自分で `FAILED` を表示するもの (sv-sim の値が Icarus と違う。例: `-0` の実数の表示、`z` と `x`、符号付きの連結、`1/0.0`) と、ゴールドとの値の違い。規格と Icarus のどちらが正しいかは未調査 (T19a の分類の対象) |

A の判定は「ゴールドに上の形の行がある」だけで行った (ゴールドのその行以外が一致するかは見ていない)。

## 4. `regress-fsv.list` のゴールドの扱い (M2 plan-review m-22)

**決定: fsv の行を使うケースは、照合も fsv の行 (fsv のゴールド、fsv の行にゴールドが無ければ `PASSED` の行) を使う。** vlg の行のゴールドは使わない。

理由: M1-T30 K-b で、`regress-vlg.list` の名前が `regress-fsv.list` にもあれば fsv の行 (「1800 として解釈したときの期待」) を使うと決めている。sv-sim は `.v` も 1800-2023 で解釈するので、
期待 (種類) と照合 (ゴールド) を別々の行から取ると食い違う。両方の一覧にある 29 件のゴールドを比べた結果:

| vlg の種類 → fsv の種類 | 件数 | ゴールドの違い | B0 の結果 (fsv の行で測ったもの) |
|---|---|---|---|
| CE → normal、ゴールドが違う | 3 (br1027a/c/e) | vlg のゴールドは Icarus のエラーメッセージ、fsv のゴールド (`*-fsv.gold`) は実行の出力 | 3 件とも Compare Pass (fsv のゴールドと一致) |
| CE → normal、vlg だけゴールドあり | 2 (br_gh956a、br_gh1182) | vlg のゴールドはエラーメッセージ、fsv はゴールドなし (`PASSED` の行) | br_gh956a は Pass、br_gh1182 は SV の構文で Undetermined |
| CE → normal、どちらもゴールドなし | 15 | — | 8 件 Pass、7 件は SV の構文・M2 の機能で Undetermined |
| CE → CE、ゴールドが違う | 2 (br_gh956b、pr3015421) | どちらも Icarus のエラーメッセージ (版の違い) | CE のゴールドは比べない (§3.1)。どちらも Undetermined |
| RE → RE、ゴールドが違う | 1 (sys_func_task_error) | 実行時エラーのメッセージ | RE のゴールドは比べない。Undetermined |
| normal → normal、ゴールドが違う | 2 (resetall、br_gh567) | resetall: 先頭の Icarus の警告の文言だけが違う。br_gh567: vlg のゴールドは `-g2001` の警告 + 出力 + `PASSED`、fsv はゴールドなし | どちらも M2 の機能 (上向きの階層参照、genvar) で Undetermined。`ivtest-m2` に入る |
| CE/normal → NI | 4 (br1015a、br605a、br605b、br971) | — | 種類の Skipped (M1 と同じ) |

vlg のゴールドを使った方が良くなるケースは無い (vlg のゴールドが実行の出力なのは resetall と br_gh567 だけで、resetall は fsv の方が警告の文言の違いだけ、br_gh567 は vlg 側に Icarus の
`-g2001` の警告が入っていて sv-sim の出力とは一致しえない)。単体テスト: `ivtest::tests::fsv_definitions_win`、`tests/compare.rs` (TC54 #8)。

## 5. `-Tmin`/`-Tmax` (min:typ:max の選択)

追加引数の最後の `-T<min|typ|max>` を `meta` の `delays` に残した (`ivtest.rs` の `delay_selection`)。runner はまだ使わない (既定の typ で実行。配線は M2-T16a)。
該当: `-Tmin` 1 件 (sdf_del_min)、`-Tmax` 2 件 (sdf_del_max、pr2972866)、`-Ttyp` 4 件 (CE 2 件は Skipped)。`-Tmin`/`-Tmax` の 3 件は B0 では `$sdf_annotate` (表に無いシステムタスク) で
Undetermined なので、`ivtest-m2` には入らず、配線の前後で結果は変わらない見込み。

## 6. `ivtest-m2` (`corpus/subsets/ivtest-m2.txt`)

### 6.1 規則と作り方

- 規則: test-plan §9.1。B0 で**最初のエラー** (最初に `Pass` でない段階の、`Unsupported` の機能のコード、または `Fail` の分類) が M2 の `UN` コードのケース。区分は最初のエラーのコードで決める。
  - M2a: `UN0201` `UN0202` `UN0203` `UN0207` `UN0208` `UN0211` `UN0302` `UN0401`、`UN0218` のうち `%v` (Q-1)。
  - M2b: `UN0204` `UN0205` `UN0206` `UN0209` `UN0210` `UN0301` `UN0303`、`UN0213` のうち表で `support: M2` の名前 (固定の一覧 `M2_SYSTEM_NAMES`、22 個)、`UN0215` のうち「a select inside a hierarchical name」、
    **パーサの `UN0001`「hierarchical name with a select or member access」** (下の注)。
  - 入れない: UDP の `UN0001`、SV の構文の `UN0001`、SV の世代の Skipped、`UN0212` 等の M3/M7、`UN0220` (specparam)、表に無いシステムタスク (`unknown system ...`)、M3 の `UN0213` (`$bits`、`$urandom_range`)。
- **注 (要確認)**: plan §1.4 の `UN0215` の行は「sema / パーサ (`parser/expr.rs` の "hierarchical name with a select")」を含むが、パーサは実際にはコード **`UN0001`** (`planned for M2`) で出す。
  test-plan §9.1 のコードの列挙 (`UN0215` の定数の選択) だけを字面どおり使うとこの 18 件が漏れるので、M2b に入れた。18 件 (br_gh621 defparam2 defparam3 defparam4 generate_multi_loop
  parameter_in_generate1 pr1691599b pr1704726b pr1755629 pr1828642 pr1956211 pr1960625 pr1988302 pr1988302b pr2138682 pr3011327 pr3557493 scoped_events) はすべて generate のブロックや
  インスタンスの配列の要素を通る階層名 (`g[0].x`、`U[1].n`) で、M2b の機能。外す場合は `ivtest-m2.txt` から `UN0001` の行を消せばよい (区分の件数は M2b 163 件になる)。
- 作り方: `svsim-corpus subset ivtest --rule m2 --results /tmp/m2t4-b0/results.jsonl > ...` (規則は `crates/svsim-corpus/src/m2subset.rs`)。外したケースと理由は `--explain`。
- 形: 1 行に `<ID>\t<M2a|M2b>\t<コード>`。`#` の行は注釈。`svsim-corpus run` はこのファイルを読み、`summary.json` の `subsets` に `m2`、`m2/M2a`、`m2/M2b` の段階判定の集計を入れる。
- 検算: 別に書いた python (§8.2) で `results.jsonl` から同じ規則で一覧を作り、`comm -3` で**差 0** を確かめた。

### 6.2 件数

**453 件 (M2a 272、M2b 181)**。

| 区分 | コード | 件数 |
|---|---|---|
| M2a | `UN0207` ゲート | 90 |
| M2a | `UN0208` `assign`/`deassign`/`force`/`release` | 63 |
| M2a | `UN0202` 強度 | 36 |
| M2a | `UN0203` ネット・連続代入の遅延 | 27 |
| M2a | `UN0211` `inout` | 26 |
| M2a | `UN0201` M2 のネット型 | 23 |
| M2a | `UN0302` 多重ドライバ | 6 |
| M2a | `UN0218` `%v` | 1 |
| M2b | `UN0206` generate・genvar | 50 |
| M2b | `UN0213` M2 のシステムタスク・関数 | 35 |
| M2b | `UN0209` `disable` | 26 |
| M2b | `UN0001` (パーサ) 階層名の途中の選択 | 18 |
| M2b | `UN0301` 上向き・別トップの階層参照 | 18 |
| M2b | `UN0205` `defparam` | 16 |
| M2b | `UN0210` 代入内のイベント制御 | 10 |
| M2b | `UN0204` インスタンスの配列 | 6 |
| M2b | `UN0303` パラメータの階層名参照 | 2 |

種類別:

| 区分 | normal (gold) | normal (PASSED の行) | normal (diff) | normal (既知の差で期待はエラー) | CE | CO | 計 |
|---|---|---|---|---|---|---|---|
| M2a | 51 | 186 | 0 | 0 | 31 | 4 | 272 |
| M2b | 46 | 109 | 4 | 2 | 20 | 0 | 181 |

B0 の段階判定 (`summary.json` の `subsets`): どの区分も Elaborate 以降は全件 Undetermined (AsExpected 0)。M2b の 18 件 (パーサの `UN0001`) は Parse で Undetermined。

## 7. U-2 (目標 70%/80%) の分母と数値の見直しの材料

### 7.1 分母 (test-plan §9.3)

- 除外 (Q-2): 「B0 の時点で登録済みの Skipped の理由」。B0 で登録済みの Skipped の理由の種類は次の 6 種類 (22 件。どれも `ivtest-m2` には入っていない):
  `known difference ICARUS:INFLOOP` (11)、`ivtest test type NI` (4)、`SystemVerilog test (-g2005-sv)` (3)、`unsupported iverilog option -f...` (2)、`unsupported iverilog option -y...` (1)、
  `known difference PLAN:0` (1)。`ivtest-m2` の中で後にこれらの理由で Skipped になるケースは、今の規則では生じない (理由は列挙の時点で決まり、B0 で Skipped でないケースには付かない)。
- したがって B0 の時点の分母は **D_a = 272、D_all = 453**。推奨の数値なら合格の線は **N_a ≥ ceil(0.70 × 272) = 191**、**N_all ≥ ceil(0.80 × 453) = 363**。

### 7.2 M3 の機能・M2 以外の誤りで止まりうるケース (B0 の時点の見積り。Q-3)

plan §9.2 のとおり「M2 の `UN` を全部外したら次に出る診断」は B0 では分からない (T19a で再計測する)。目安として、`ivtest-m2` の各ケースを `svsim mir --diag-format json` で
コンパイルし、**エラーの診断を全部** (最初の 1 つだけでなく) 集めて分類した。パーサで止まるケースは sema の診断が出ないので、これは**下限**の見積り。

| 区分 | 種類 | M2 の `UN` だけ | M2 以外の `UN` もある (M3 等) | `UN` 以外のエラーもある |
|---|---|---|---|---|
| M2a | normal | 216 | 18 | 3 |
| M2a | CE | 30 | 1 | 0 |
| M2a | CO | 4 | 0 | 0 |
| M2b | normal | 139 | 12 | 10 |
| M2b | CE | 18 | 1 | 1 |
| 計 | | 407 | 32 | 14 |

- M2 以外の `UN` の内訳: `UN0213` 30 件 (M2a 18、M2b 12。表に無い `$sdf_annotate`・`$sscanf`・`$fscanf`・`$countdrivers` 等と M3 の名前)、`UN0215` (SV) 1、`UN0212` 1。
- `UN` 以外のエラーの内訳: `EL0008` 9、`EL0009` 1、`SM0001` 1、`SM0011` 1、`SM0104` 1、`SM0112` 1 (M2 の機能を入れると消えるもの (generate の中の名前の解決など) を含みうる)。
- **区分をまたぐケース**: M2a の 7 件は M2b の `UN` も持つ (M2a の受け入れの時点では通らない)。M2b の 2 件は M2a の `UN` も持つ (M2b の受け入れの時点では M2a も入っているので問題ない)。

### 7.3 見込み (目安)

- M2a: 272 件のうち、M2 以外の誤りの見積り 22 件と M2b の機能も要る 7 件を除くと、M2a の機能だけで最後まで進みうるのは最大 243 件。Compare の合格率を §3.2 の 92.2% とすると
  **約 224 件 (82%)**。ただし (1) CE の 31 件は「M2 の機能の誤りを sv-sim が検出する」ことが要る (検出しなければ Unexpected)、(2) M2a の機能のケースはゴールドに Icarus の警告
  (ポートの強制、幅の違い等) を含む割合が高い可能性がある (§3.3 の A は Q-3 により分子に数えない)、(3) パーサで止まっていたケースの後ろの診断は未知、の 3 点で下がりうる。
  **70% (191 件) は届く見込みが高いが、余裕は 30 件程度。**
- M2 全体: 453 件のうち M2 以外の誤りの見積り 46 件を除くと最大 407 件、× 92.2% で **約 375 件 (83%)**。80% (363 件) に対して余裕は 12 件程度で、上の (1)〜(3) と
  `UN0213` の表に無い I/O 関数 (§7.4、D-2) 次第で届かない可能性がある。
- 見直しの選択肢 (マネージャ判断): (a) 数値はそのまま (T19a の再計測で再確認)、(b) 分母から「M3 の機能で止まるケース」を外す (S-1 案 A と同じ。T19a で件数を確定)、
  (c) D-2 で `$fscanf`/`$sscanf`/`$fgets` 等を T13 に足す (§7.4)。

### 7.4 `UN0213` の名前別の件数 (D-2 の材料)

ivtest の全ケース (Skipped を除く 1747 件) を `svsim mir --diag-format json` でコンパイルし、`UN0213` の診断に出た名前をケース単位で数えた (「どこかに出る」)。「最初のエラー」は B0 の
`results.jsonl` で最初のエラーがその名前の `UN0213` のケースの数。パーサで止まるケースは sema の診断が出ないので下限。

| 名前 | 表の扱い | 最初のエラー | どこかに出る |
|---|---|---|---|
| `$fopen` | M2 | 19 | 20 |
| `$sdf_annotate` | 表に無い | 6 | 19 |
| `$fclose` | M2 | 0 | 17 |
| `$fdisplay` | M2 | 3 | 15 |
| `$fwrite` | M2 | 2 | 13 |
| `$sscanf` | 表に無い | 8 | 10 |
| `$fscanf` | 表に無い | 0 | 9 |
| `$bits` | M3 | 8 | 8 |
| `$countdrivers` | 表に無い | 0 | 5 |
| `$fgets` | 表に無い | 0 | 4 |
| `$sqrt` | M2 | 3 | 4 |
| `$fflush` | M2 | 0 | 3 |
| `$fstrobe` | M2 | 2 | 3 |
| `$urandom_range` | M3 | 3 | 3 |
| `$writememb` | M2 | 3 | 3 |
| `$writememh` | M2 | 2 | 3 |
| `$feof` | M2 | 0 | 2 |
| `$fgetc` | M2 | 0 | 2 |
| `$fread` | 表に無い | 0 | 2 |
| `$fseek` | 表に無い | 0 | 2 |
| `$ftell` | 表に無い | 1 | 2 |
| `$rewind` | 表に無い | 0 | 2 |
| `$ungetc` | 表に無い | 0 | 2 |
| `$q_initialize` | 表に無い | 2 | 2 |
| `$q_add`、`$q_exam`、`$q_remove` | 表に無い | 0 | 各 2 |
| `$fdisplayb`、`$fdisplayh`、`$fdisplayo`、`$fwriteb`、`$fwriteh`、`$fwriteo`、`$pow` | M2 | 0 | 各 1 |
| `$log10` | M2 | 1 | 1 |
| `$ferror`、`$q_full` | 表に無い | 0 | 各 1 |
| `$floor` | 表に無い (SV の `$floor` は §20.8 の M3 の範囲) | 1 | 1 |
| `$this_icarus_call_should_not_exist` | 表に無い (わざと存在しない名前を呼ぶ RE のテスト) | 1 | 1 |

D-2 の観点: 表に無い I/O 関数のうち多いのは `$sscanf` (10)、`$fscanf` (9)、`$fgets` (4)。`$fread`・`$fseek`・`$ftell`・`$rewind`・`$ungetc` は各 2。`$sdf_annotate` (19) は SDF (PLAN の範囲外) で、
`-Tmin`/`-Tmax` の 3 件もこれ。`$countdrivers` (5) と `$q_*` (確率的キュー、§20.16 推定) は I/O ではない。

## 8. 再現の手順

### 8.1 計測

```sh
cargo build --release -p svsim-corpus
target/release/svsim-corpus run ivtest --out /tmp/m2t4-b0           # B0
target/release/svsim-corpus subset ivtest --rule m2 --results /tmp/m2t4-b0/results.jsonl   # ivtest-m2 の本体
target/release/svsim-corpus subset ivtest --rule m2 --results /tmp/m2t4-b0/results.jsonl --explain   # 外したケースと理由
```

### 8.2 独立な検算 (python3、標準ライブラリだけ。`python3 -I` で実行)

`results.jsonl` の各行で、最初に `outcome` が `Pass` でない段階を取り、`Unsupported` なら `feature` を最初の `": "` で分けてコードと内容に、`Fail` なら `category` をコードにする。
コードと内容を §6.1 の規則で区分に分け、`<id>\t<区分>\t<コード>` を id のバイト順に並べたものが、`ivtest-m2.txt` の注釈以外の行と一致すること (`comm -3` で差 0)。

## 9. 申し送り

- **M2-T13/T18 (ファイル I/O の作業ディレクトリ)**: 作業ディレクトリは `svsim-corpus` の runner がケースごとに作る (`runners.rs` の `WorkDirs`/`WorkDir`)。今は VCD だけをそこに書く
  (`WorkVcdOpener`)。ivtest のドライバの作業ディレクトリは `<root>` で、ケースは**読む**ファイル (`$readmemh("ivltests/x.dat")`、`$fopen(..., "r")`) を `<root>` からの相対パスで、
  **書く**ファイルを `work/<x>` (`diff=` の `a`) に置く。sv-sim で同じ結果にするには、runtime のファイルの開き方に「読みは `<root>` (チェックアウトの検査付き)、書きはケースの作業ディレクトリ」
  の 2 つの基準を渡すのが素直 (§3.3 の B の 11 件はこれで変わるはず)。driver/runtime の API の形は T13/T18 で決める必要がある (今の `SimOptions` には作業ディレクトリが無い)。
- **M2-T16a**: `meta["delays"]` (`min`/`typ`/`max`) を `--delays` に写す配線 (Simulate の runner)。
- **M2-T19a**: Compare の失敗の分類 (§3.3) と、`ivtest-m2` の再計測 (§7.2 の見積りの確定)。B0 からの回帰 (REG-3) の比較は `/tmp/m2t4-b0/results.jsonl` (または同じ手順で測り直したもの) と行う。

## 10. M2-T4-fix: 規則の修正と再計測 (2026-12-22)

### 10.1 規則の変更 (`compare.rs`、`runners.rs`、`svsim-difftest` の `normalize.rs`)

| # | 前 | 後 |
|---|---|---|
| 1 | `$finish`/`$stop` の行を両側から捨てる (時刻や有無が違っても合格) | (種類, 時刻) の列を取り出し、行の列が一致した後で比べる。違えば `compare-finish-mismatch`。設計集の差分テストも同じ |
| 2 | UTF-8 として不正なバイトを U+FFFD に置き換えてから比べる | バイト列で比べ、表示だけ置き換える |
| 3 | 出力の量に上限なし | 標準出力・VCD とも 1 ケース 16 MiB。超えたら Simulate の `Fail { output-limit }` |
| 4 | 部分集合の集計は段階判定だけ | 最終判定の件数 (`verdicts`) と固定の一覧の件数 (`total` = `cases + missing`) を足した。**M2 の目標の合格率は `verdicts.AsExpected / total`** |
| 5 | `diff=` で読み飛ばした後に 1 行も残らなくても合格 | `compare-nothing-compared` で失敗 |

**`$finish` の時刻の単位** (1 の根拠): Icarus も sv-sim も、設計全体の精度 (§3.14.3) の刻みで表示するので、換算せずに整数で比べる。

| 確かめたもの | timescale | Icarus の行 | sv-sim |
|---|---|---|---|
| 設計集 `timescale_mix` | 1ns/1ps、10ns/1ns、1ps/1ps の混在 | `300753 (1ps)` | `300753` |
| 設計集の残り (1ns/1ns 等) | 1ns または 1ps の精度 | `(1ns)`・`(1ps)` | 実行できる設計は全部一致 |
| ivtest `dumpfile` (`regress-vvp.list`) | なし | `30 (1s)` | `30` |
| ivtest `sdf_interconnect1`・`3`・`4` (同) | 1ns/1ps | 25 ns・90 ns・25 ns が `25000`・`90000`・`25000 (1ps)` | SDF が未対応で実行できない |

- 精度が 10 の倍数 (`100ps` 等) の Icarus の実例は手元に無い (行の形は受け付ける)。sv-sim の行には単位が無いので、Icarus の単位の文字列は比べない。
- Icarus 13 は引数を書いた呼び出しを `$finish(1) called at ...` と表示する (`br_gh1242`、`vvp_quiet_mode` のゴールド)。前の正規化はこの形をツールの行と見なしていなかったので、受け付けるようにした。

**ゴールドに行が無いとき**: 不一致にする (例外なし)。ivtest のドライバは `$finish` の行も含めて 1 行ずつ比べるので、固定コミットのゴールドに行が無いのは、
その版の Icarus が表示しなかったから。`regress-vlg.list` (401 個) と `regress-fsv.list` (10 個) のゴールドには行が 1 つも無い。ソースの `$finish`/`$stop` はほとんどが `$finish(0)` (両方のツールとも何も表示しない) で、
引数なしや 1 以上の呼び出しを含むのは 7 件 (initmod2、pic、pr993、pr1008、pr1687193、pr3527694、undef) だけ。どれも失敗のときの分岐などで、その前に `$finish(0)` で終わるか、呼び出しに達しない。
版の違いで行の無いゴールドが後で見つかったら、規則を緩めずに既知の差として登録する。`PASSED` の行で判定するケースには期待の出力が無いので、`$finish` の時刻は確かめられない。

### 10.2 B0 の前後

「前」は元の B0 (9f9a28e + M2-T4)、「後」は**同じ 9f9a28e の sv-sim** に M2-T4-fix の `svsim-corpus`・`svsim-difftest` を載せて測ったもの。右の 2 列は現在の HEAD (a2bae90。M2-T5 等が入っている) での同じ比較。
「前」は今回も測り直し、§2 の値と一致した。

| | B0 前 | **B0 後** | HEAD 前 | HEAD 後 |
|---|---|---|---|---|
| 最終判定 AsExpected | 1088 | **1088** | 1103 | 1103 |
| 最終判定 Unexpected | 101 | **101** | 112 | 112 |
| 最終判定 Undetermined | 580 | **580** | 554 | 554 |
| Elaborate Pass / Fail / Unsupported | 1061 / 111 / 484 | 1061 / 111 / 484 | 1061 / 137 / 458 | 1061 / 137 / 458 |
| Simulate Pass / Fail | 1034 / 1 | 1034 / 1 | 1034 / 1 | 1034 / 1 |
| Compare Pass / Fail | 953 / 81 | **953 / 81** | 953 / 81 | 953 / 81 |
| `ivtest-m2` の AsExpected (分母 453) | 0 | 0 | 15 | 15 |
| うち M2a (分母 272) | 0 | 0 | 15 | 15 |
| うち M2b (分母 181) | 0 | 0 | 0 | 0 |

Preprocess と Parse の件数も 4 列とも同じ。HEAD と B0 の差は M2-T5 (sema) の進みによるもので、規則とは関係ない。

### 10.3 変わったケース (B0・HEAD とも 1 件)

| ケース | 前 | 後 | 原因 |
|---|---|---|---|
| br1000 | Simulate `Fail` `RT0002` (0 遅延のループ) | Simulate `Fail` `output-limit` (メッセージに `RT0002` も残る) | 項目 3。sv-sim がループして表示し続け、16 MiB を超える。最終判定は前後とも Unexpected。ループ自体は B0 からある sv-sim の未解決の失敗 |

**新しく不一致になったケースは 0 件**。Compare まで進んだ `gold=` の 229 件 (Compare の不一致の 42 件も含む) で、`$finish`/`$stop` の列は両側とも空だった。
つまり、この穴で見かけの合格になっていたケースは B0 には無かった。M2 の機能で新しく Compare に進むケースには効く。

### 10.4 上限の根拠

上限をかけた計測での 1 ケースの最大 (HEAD): 標準出力は `pr2138979d` の 157,500 バイト (次は `pr820` の 18,600)、VCD は `pr2994193` の 5,758 バイト。sv-tests は標準出力 375 バイト。
16 MiB は標準出力の最大の約 100 倍。暴走する br1000 だけが超える。

### 10.5 sv-tests

HEAD の規則の変更の前後で、`results.jsonl` は所要時間を除いて 1028 件すべて同じ (AsExpected 206 / Unexpected 0 / Undetermined 822、Preprocess 918/924、S-1 129/137)。

### 10.6 残っている抜け

- `$readmemh`/`$readmemb` は runtime が直接ファイルを開くので、runner だけではチェックアウトの外を読むのを塞げない (M2-T13/T18)。
- 上限を超えても実行は止まらず、燃料か最大時刻まで続く (出力先から止める手段が runtime に無い)。
- `should_fail` で `target` が Simulate 以降のケース (ivtest の RE) が `output-limit` になると、最終判定の規則 (`Fail` なら AsExpected) で合格になる。該当は今は 0 件。
