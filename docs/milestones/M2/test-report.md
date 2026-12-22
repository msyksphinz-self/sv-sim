# M2「ネットと inout」テスト報告 — M2a の部 (M2a-TR)

- 実施: テスト実行エージェント (test-runner)、2026-12-22
- 対象: HEAD `efc4d9f` (M2-T11c)。実行の前後とも、本書以外に作業ツリーの変更なし。
- 入力: `test-plan.md` v1.1 (§4.1、§4.2、TC1〜TC59、TC79)、`plan.md` §9・§10、`docs/STATUS.md` (2026-12-22)、`ivtest-baseline.md`
- 環境: Linux 6.18、4 コア (他の作業と共用)、メモリ 15 GiB、rustc 1.97.0、cargo-deny 0.22.1。Icarus は手元に入れていない (CI だけで確認)。
- 方法: ツリーのコピーを別の `CARGO_TARGET_DIR` でビルドした。コードとテストは変更していない。git の commit/push はしていない。
- コーパス: ivtest `dfeee909…`、sv-tests `7274242b…`。直接実行には `ulimit -v` と時間の上限を付けた。
- V-n の項目は暫定値で判定した (VCS の結果は未着)。Q-11・Q-12・Q-13 は test-plan の仮置きどおり。

---

## 1. 結果の要約

60 項目 (TC1〜TC59、TC79) のうち **合格 59、条件付き 1 (TC56)、未実施 0**。

- **IV-1 (TC56) だけは、分母の決め方で合否が変わる。** test-plan §9.3 の式の字面どおりなら **不合格** (176/263 = 66.9%)。M2b の機能と対象外 (specify/SDF) を分母から外せば合格 (176/205 = 85.9%)。字面の式にこの除外は無いので、承認が要る (§4)。
- 受け入れ基準の外で、**M1 からある sv-sim の誤りを見つけた**。このうち 2 件は、よくある RTL で診断なしに誤った値を出す (§5.1)。

### 受け入れ基準ごとの合否

| 基準 | 内容 (要約) | 判定 | TC |
|---|---|---|---|
| A-1 | build/test/fmt/clippy/doc/deny | **合格** | TC1 |
| A-2 | CI と `corpus-parse`・`icarus-designs` が緑 | **合格** | TC2 |
| A-3 | `unsafe` の禁止、外部依存の集合 | **合格** | TC3 |
| A-4 | 診断コードの一意性・doc・範囲 | **合格** (注 1) | TC4 |
| DET-1 | 2 回の実行と 6 実行順 | **合格** | TC5, TC6 |
| MIR-1 | 検証器がエラー 0、否定テスト | **合格** | TC7, TC8 |
| SV-1 | sv-tests の回帰の禁止 | **合格** | TC9 |
| PERF-1 | カウンタが M1 の 1.2 倍以内 | **合格** (中央値の比 1.06) | TC10 |
| REG-1〜3 | M1 の数値を落とさない | **合格** (ケース単位で失ったもの 0) | TC12 |
| N-1 | 強度と参照モデル | **合格** | TC13〜TC21 |
| N-2 | runtime のネットの核 | **合格** | TC22〜TC31 |
| N-3 | 上書き | **合格** | TC32〜TC35 |
| N-4 | elab/mirgen | **合格** | TC36〜TC43 |
| DT-2 | M2a の設計集 47 本 | **合格** (注 2) | TC44〜TC51, TC57 |
| **IV-1** | ivtest 70% | **条件付き**: 字面の式では不合格、分母の見直しを承認すれば合格 | TC54〜**TC56** |
| DET-2 | スナップショット 3 本 | **合格** (注 3) | TC52 |
| PERF-2, PERF-3 (1) | ネットの解決、鎖 | **合格** (注 3) | TC53, TC11, TC79 |
| VC-2 | VCS 確認集 (M2a) | **合格** | TC59 |
| UN (M2a 部分) | M2a の `UN` が出ない | **合格** | TC58 |

- 注 1: 一時的なガード `UN0499` が残っている (幅の違うネットのポート接続で、両方向に値が伝わる形)。§2.5 の範囲外だが STATUS に記録がある。`UN0401` は test-plan では定義を残すとあるが、実装では削除して欠番のコメントにしている。
- 注 2: `known_diff` は M2a の 47 本中 24 本 (51%)、全体では 87 本中 28 本 (32%)。TC51 の目安 (全体の 1/3 以下) は全体で数えれば内側だが、M2a だけなら超えるので報告する。Icarus と独立に確かめられる設計は M2a の約半分になる。
- 注 3: test-plan が指定したリポジトリのテストが**無い**。TC52 の 3 設計 (`snapshot.rs` は M1 の 6 設計だけ)、TC53 の `perf2`、TC11 の `perf3_1`。本書の値はスクラッチの入力で測った。CI には回帰の検出が無い。

---

## 2. 件数

| 実行 | 結果 |
|---|---|
| `cargo test --workspace --locked` (debug) | 2286 passed / 0 failed / 42 ignored |
| `cargo test --workspace --release --locked` | 2285 passed / 0 failed / 42 ignored |
| `#[ignore]` (runtime、logic-ref、mirgen、elab、interp、logic、driver、cli、syntax を release で) | 全部 終了コード 0 |
| 設計集 87 本 × 6 順 | 不一致 0、順序による差 0、`svsim_pending` 0、`order_dependent` は M2a で 0 |
| VCS 確認集 (sv-sim) | 492 項目 (実行ごとの延べ)、`DIFF` 0、`NOEXP` 21 |
| ivtest 1769 件 | AsExpected 1278 / Unexpected 109 / Undetermined 382、panic 0、Timeout 0 |
| sv-tests 1028 件 | AsExpected 210 / Unexpected 0 / Undetermined 818、panic 0、Timeout 0 |

---

## 3. 項目ごとの結果

TC13〜TC43 のうち「リポジトリ」とある項目は、対応するテストが debug と release の両方で通ったことによる判定。「独立」は、test-plan の入力と期待値から別に書き起こした E2E を 6 実行順 (fifo は 2 回) で流した結果。

### 3.1 共通

| TC | 判定 | コマンド / 手順 | 要点 |
|---|---|---|---|
| TC1 | 合格 | build、test (debug/release)、fmt、clippy `-D warnings`、doc `-D warnings`、`cargo deny check licenses bans sources` | 全部 rc=0。`bans ok, licenses ok, sources ok` |
| TC2 | 合格 | `gh api …/actions/runs` (読み取り) | push run 51026625472 と手動 run 51026640495 (どちらも `efc4d9f`) が success。実行されたジョブは全部 success。`icarus-designs`: `designs=87 errors=9 uncreated=0 changed=0 result=PASS` (errors の 9 本は Icarus が未対応・異常終了・時間切れの設計で、比較の対象外) |
| TC3 | 合格 | grep、`Cargo.lock` の差 | 全 crate に `forbid(unsafe_code)`。`unsafe` は `svsim-logic/tests/no_alloc_*.rs` だけ。`Cargo.lock` の差は workspace 内の依存だけ |
| TC4 | 合格 | codes の単体テスト、grep | 定義 207、重複なし (テスト内の `XX0000` を除く)。注 1 |
| TC5, TC6 | 合格 | `--test determinism --test diff_designs` (release) | 87 本 × 6 順で同じ。独立の E2E は fifo の 2 回で同じ |
| TC7 | 合格 | `svsim-mirgen` のテスト、`results.jsonl` の `DR0010` | ivtest・sv-tests とも 0 件。検証器は全コンパイルで動く |
| TC8 | 合格 | `cargo test -p svsim-mir` | 表の 1〜10、13、14 と v1.1 の追加の検査 (46 passed を含む)。11、12 は M2b |
| TC9 | 合格 | `svsim-corpus run sv-tests --jobs 1` | Preprocess 918/924、部分集合の Parse 129/137、Unexpected 0。Elaborate 95/820 (M1 は 91)、Simulate 25/307 (増減なし)。章別: 6.6 は Undetermined 3、10.6 は Undetermined 2、23 は AsExpected 2・Undetermined 1、27 と 28 は該当 0 件 |
| TC10 | 合格 | 同じマシンで `2e05b69` と HEAD を交互に 5 回 | M1 最小 0.591 / 中央値 0.624 秒、HEAD 最小 0.640 / 中央値 0.663 秒。**比は中央値 1.06、最小値 1.08** (上限 1.2) |
| TC11 | 合格 | スクラッチの入力 2 変種、5 回 (上限 5 秒) | 変種 1: 最小 0.720 / 中央値 0.734 秒。変種 2: 1.113 / 1.148 秒。出力は `0`。注 3 |
| TC12 | 合格 | REG-1〜3 (下の §3.4) | 失ったケース 0 |

### 3.2 強度・runtime・上書き・elab

| TC | 判定 | 根拠 | 要点 |
|---|---|---|---|
| TC13〜TC20 | 合格 | リポジトリ (`strength_golden`、`strength_props`、`resolve4`、`diff_strength`) | 強度、組み合わせ、交換則・結合則、減衰、ゲート、`Res4`、`%v`、参照モデル |
| TC21 | 合格 | リポジトリ + `#[ignore]` の長い照合 | 20 万網 × 2 の照合で不一致 0。mirgen の乱数の網は 4 万設計のうち実際に比べたのは 9,063 (競合などで答えが 1 つに決まらない 28,367 は比較の対象外)。乱数のゲート遅延は 18,588 設計を比較して一致 |
| TC22〜TC28, TC30, TC31 | 合格 | リポジトリ (`net_*`、`sched_active_item`) | 乱数の kill 915,693 回も一致 |
| TC24 | 合格 | + 独立 | 時刻 0 の行を除き全順で一致。reverse と shuffle:1〜3 では時刻 0 に `@n` の行が余分に出る。Q-10 の「起きない」は fifo だけで成り立つ (test-plan は時刻 0 を比較しない) |
| TC29 | 合格 | 独立 | 全順で期待どおり |
| TC32〜TC35 | 合格 | 独立 + リポジトリ (乱数の override を含む) | 全順で期待どおり |
| TC36, TC37, TC40, TC41 | 合格 | リポジトリ | `inout`、ネット型の違い、単位、局所番号のゴールド |
| TC38 | 合格 | 独立 + リポジトリ | 変数への連続代入 2 件は `EL0015`/`EL0016` に加えて `SM0018` も出る (`drivers_v2.rs` に明記の仕様) |
| TC39, TC42 (案 a) | 合格 | 独立 | 全順で期待どおり |
| TC43 | 合格 | 独立 (TC38・TC58 と合わせて 76 入力) | 期待した診断が出る |

### 3.3 E2E・設計集・性能・コーパス・VCS

| TC | 判定 | コマンド / 手順 | 要点 |
|---|---|---|---|
| TC44〜TC49 | 合格 | 独立 | 全順で期待どおり |
| TC50 | 合格 | 静的検査 | 47 本、必須 16 項目あり、VCD 3 本 (`m2a_bidir_bus`、`m2a_gate_delays`、`m2a_i2c_open_drain`) |
| TC51 | 合格 | `--test diff_designs`、CI | 全設計一致。注 2 |
| TC52 | 合格 | スクラッチの crate で公開 API を使用 | 3 設計 12 時点 (遅延の予約 T=131、`force` 中 T=4、減衰の予約 T=120 を含む) で、`SchedState` が `==`、再実行の出力がバイト一致、最後の `content_hashes` が一致。注 3 |
| TC53 | 合格 | スクラッチの入力、5 回 | (1) `07070707`、最小 2.049 / 中央値 2.083 秒 (上限 5)。(2) 最後の値 (`Pu1`) と `sda` が 0 だった回数 (875,000) が計算どおり、1.139 / 1.159 秒 (上限 10)。注 3 |
| TC54 | 合格 | `svsim-corpus` のテスト | gold、unordered、diff、PASSED 行、`$finish` の規則 |
| TC55 | 合格 | 基準の版 (`9f9a28e` + 修正後の corpus runner) を再ビルドして再計測 | 1088 / 101 / 580 で `ivtest-baseline.md` と一致。M2a 部分集合の 272 件は基準で全部 Undetermined |
| **TC56** | **条件付き** | `svsim-corpus run ivtest --jobs 1` | §4。`ivtest-triage-m2a.md` は無く、分類は本書の §4・§5 で代える |
| TC57 | 合格 | 独立 | 既定・min・max、`+mindelays` 等、後に書いたものが有効、`--delays=bad` は終了コード 2 |
| TC58 | 合格 | 独立 | M2a の `UN` は出ず、残す `UN` は出る。test-plan の `un_m2` というテストは無い |
| TC59 | 合格 | grep、CI、`--test vcs_check` | V-79〜V-132 の M2a の ID は全部ある。`#+ ` の行 0。M2a の `NOEXP` は理由の書かれた e109e だけ。動かさない M2a の実行は SV の `ce119b` だけ。CI の Icarus のコンパイルエラーは、`trireg`・ネットの遅延に未対応か、エラーを確かめる項目 |
| TC79 | 合格 | runtime の `#[ignore]` 3 回、`--test perf` 3 回 | 下の表 |

TC79 の実測 (3 回の幅):

| # | 結果 | 上限 |
|---|---|---|
| 1 | 節点 1,025・制御 x 64: 0.178〜0.240 ms | 1 ms |
| 2 | N=1,024 / 256 の比: 4.0〜4.1。作業量はスカラの 3 倍 | 8、4 倍 |
| 3 | N=12,288 / 3,072 の比: `not` 2.88〜4.52、インバータ 3.23〜5.73 | 8 |
| 4 | 同じ比: 0.61〜1.68 (`nmos` の 1 回が 1.68、ほかは 1.02 以下) | 2 |

`assign y[i] = ~v[i];` の連続代入の鎖には二次の費用が残る (STATUS の M2-T11d)。TC79 の対象外。

### 3.4 回帰 (TC12)

- **REG-1**: M1 の 40 本は設計のファイルに変更なし。判定は M1 と同じで、`known_diff` も同じ 4 本 (`b1_static_task_repeat`、`display_formats`、`sformat_swrite`、`monitor_strobe`)。
- **REG-2**: `DIFF` 0。V-55 は `X5` (計画どおり)。
- **REG-3**: 基準と HEAD をケースごとに突き合わせた。基準で AsExpected だった 1088 件は **全部 AsExpected のまま**。sv-tests でも失ったものは 0。
  - 段階判定の Preprocess (1741 → 1732) と Parse (1656 → 1647) が 9 ずつ減ったのは、always3.1.3A〜H・J を `ICARUS:INFLOOP` の Skipped にしたため。
  - Unexpected は 101 → 109。14 件が合格、2 件 (br_gh127c、f) が Undetermined になり、Undetermined だった 24 件が最後まで動くか別の診断で止まって Unexpected になった。24 件は全部 M2a 部分集合で、理由は §4 にある。
- M1 のスケジューラのテスト (`sched_*.rs`) は `sched_active_item.rs` の追加だけ。`snapshot.rs` は変更なし。

---

## 4. IV-1 の判定 (TC56)

### 4.1 数値

| 分母 | 外す件数 | 率 | 70% の線 | 結果 |
|---|---|---|---|---|
| 元の分母 | 0 | 176/272 = 64.7% | 191 | 不合格 |
| **test-plan §9.3 の字面** (基準の時点で登録済みの理由の Skipped だけ外す = E7) | 9 | 176/263 = 66.9% | 185 | 不合格 |
| **本書の推奨** (E1〜E4、E7) | 67 | **176/205 = 85.9%** | 144 | 合格 |
| 上に E5・E6 も加える | 83 | 176/189 = 93.1% | 133 | 合格 |

合格の結論は除外の選び方に左右されにくい。E1 の配列 30 件だけを外しても 176/242 = 72.7% で 70% を超える。

### 4.2 AsExpected でない 96 件 (ソースを 1 件ずつ確認)

| 記号 | 理由 | 件数 | ケース | 外してよいか |
|---|---|---|---|---|
| E1 | インスタンス・ゲートの配列 (`UN0204`、M2b) | 30 | br_gh99g,h,i,j,k,t,u、bufif、force1、ga_and、ga_mod、ga_mod1、ga_nand、ga_nor、ga_or、ga_xnor、ga_xor、gate_connect2、npmos2、pr1787423c、pr1873146、pr2219441,b、pr2725700b,c、pr3296466c,d、pullupdown2,3、rnpmos2 | 可 (M2b で分母に戻す) |
| E2 | `genvar` (M2b) | 1 | pr3437290b | 可 (同上) |
| E3 | 上向きの階層参照 (`UN0301`、M2b) | 2 | def_nettype、pr2728032 | 可 (同上) |
| E4 | specify のパス遅延・specparam・SDF (PLAN §0 の対象外) | 25 | br960a〜d、br_gh889、br_ml20190814、sdf1,2,3,4,7,8、sdf_esc_id、br_gh732、pr3306516、br_gh316a,b,c、br_gh356a,b、pr1587669、pr2829776b、specify2,3、specify_01 | 可 |
| E7 | `ICARUS:INFLOOP` (Skipped) | 9 | always3.1.3A〜H,J | 可 (字面の規則でも可) |
| E5 | `$countdrivers` | 5 | countdrivers1〜5 | **推奨では残す**。IEEE 1800 の附属書 D にある任意のシステム関数 (記憶) で、Icarus 独自ではない。sv-sim の未実装 |
| E6 | V-123 (sv-sim はエラー、Icarus は受理) | 11 | assign3.2E、assign_deassign_pv、force_lval_part、force_release_reg_pv、pr1832097b、pr2943394、pr1787423,b、pr2834340,b、pr3194155 | **推奨では残す**。VCS が受理すれば sv-sim の不足になる |
| — | 定数でない遅延 (`UN0222`) | 5 | delay5、delay_var、rise_fall_decay2、rise_fall_delay2、verify_two_var_delays | 不可 (未実装) |
| — | 遅延付き `tranif` (`UN0221`) | 3 | pr2941939、pr3499807、rise_fall_delay3 | 不可 (未実装) |
| — | その他 | 5 | pr1628288 (`UN0409`)、br_gh1173 (`UN0215`)、br_gh127b,e (差は Icarus の警告行だけ、値は一致)、multi_bit_strength (`%v` の区切り、V-80) | 不可 |

E1 と E3 は今の時点では配列や上向き参照で止まるので、その先に別の誤りが隠れていても見えない。M2b の受け入れで分母に戻すことを条件にする。

### 4.3 判断

除外は都合のよい選び方ではないと判断する。ただし §9.3 の字面にある除外は「登録済みの Skipped」と「U-2 で決めた M3 の機能」だけで、**M2b の機能と対象外を外す規則は無い**。plan の U-2 は、基準の計測の後に分母と数値を**ユーザに再確認する**ことを前提にしている。STATUS (2026-12-22、M2-T14b-2) にはマネージャの方針があるが、ユーザの再確認の記録は見つからなかった。推奨の分母での承認を求める。

---

## 5. ivtest の残りの Unexpected 109 件

24 件は M2a 部分集合 (§4.2)。残る 85 件は、基準の計測でもすべて Unexpected だった (M2a で増えたものは無い)。

### 5.1 sv-sim の誤りの疑い (全部 M1 の版でも同じ出力か、M1 の機能)

| # | 誤り | 再現 | 該当 | 見立て |
|---|---|---|---|---|
| **B1** | **`$signed`/`$unsigned` を `$display`・`$itor` などの引数に直接渡すと、符号の変換が効かない**。診断なし | `b=8'hfe; $display("%0d",$signed(b))` → 254 (正しくは -2)。`$display("%0d",$unsigned(-1))` → -1。代入・比較・演算の中では正しい | signed10、br968、pr2159630、pr1698499 (4 件とも `0+$signed(…)` に書き換えると期待どおり) | `crates/svsim-mirgen/src/expr.rs:636-643` が中身の値をそのまま返すので、使う側が元の変数の型の符号を見ている |
| **B2** | **マクロを幅に使った定数 `` `W'h10 `` が幅の値 (8) になり、`'h10` が捨てられる**。診断なし | `` `define W 8 `` で `` v = `W'hff; `` → 00000008 (正しくは 000000ff) | pr985、pr596 (リテラルに直すと pr985 は reverse で一致。pr596 は fifo で時刻 0 の 1 行だけの差になる) | `crates/svsim-sema/src/lower.rs:1763-1773`。CST には 3 トークンが正しくあるが、先頭が `UnsizedDecimal` だと残りを見ずに 10 進として返す |
| B3 | 実数の `?:` で条件が x のとき、両辺が等しくても 0.0 | `x ? 6.0 : 6.0` → 0.000000 | pr2453002 | 実装は §11.4.11 を「実数は 0」と読んでいる。規格の確認が要る |
| B4 | 回数 0 の複製の中の関数を評価しない | `{ {0{f(0)}}, 8'h5 }` で `f` が呼ばれない | concat3、concat4 | §11.4.12.1 は 1 回評価すると読める (記憶) |
| B5 | マクロ本体の行コメントの末尾の `\` | — | br_gh435 | M1 の triage で既知 |
| B6 | `$value$plusargs` で変換できない文字があると、x ではなくそこまでの値か 0 になる。`x`/`z` の桁も読まない | `+d=abc` → 0、`+h=1x2z` → 1 | pr2202706c | §21.6 は 'bx を書くと読める (記憶)。実装には「暫定」とあり、V-74 の近く |

### 5.2 誤りではないと判断したもの・決定待ち

| 分類 | 件数 | ケース |
|---|---|---|
| Icarus の警告・メッセージの行だけの差 (警告行を除くと一致) | 13 | br1007、br_gh127a,d、macro_redefinition、macro_replacement、nested_impl_event2、pr1792152、pr1866215,b、pr3441576、pr751、sel_rval_bit_ob、sel_rval_part_ob |
| ivtest のディレクトリで動かすと一致 (`$readmem` の相対パス) | 12 | pr2709097、pr690、pr704、readmemb1,2,3、readmemh1,1a,2,3,4、mem1 |
| 時刻 0 や同時刻の実行順。reverse で一致 | 9 | port-test5,6、pr2986528、pr1002a、pr1026、pr590、pr812、pr1861212a と、同じ種類で一致する順が見つからなかった pr243 |
| 範囲の食い違いの受理 (V-60) | 8 | br_gh788、module_nonansi_vec_fail2,3、pr1704013、pr1841300、pr1960619、task_nonansi_vec_fail2,3 |
| Icarus の書式・メッセージ・未対応 | 9 | array_word_check、br916a,b、pr1830834 (Icarus は選択の `$strobe`/`$monitor` を受けない)、format、pic、readmem-error、pr2043585、vcd-dup |
| VCD のヘッダ | 1 | dump_memword |
| specify (対象外) | 3 | br1006、pr1877743、specify4 |
| Icarus 独自の仕様・表示 (値は sv-sim が正しいか、規格に決まりがない) | 8 | br1029a,b、signed_a、pr2172606b、pr1985582、pr1703120、string13、param_string |
| VCS の確認・方針待ち | 10 | no_timescale_in_module、pr2794144、br_gh156、module_output_port_var2、z1、z2、pr1705027 (V-71)、pr1467825、pr478、itor_rtoi |
| 終わらない設計 (出力の上限) | 1 | br1000 |

string13 と param_string (文字列の `$display`) は VCS の動作を記憶で判断しているので、VCS で確かめるのがよい。

---

## 6. テストの不足 (合否には影響しない)

1. TC52 の 3 設計、TC53、TC11 のリポジトリのテストが無い (注 3)。
2. `determinism.rs` は設計集だけで、E2E の入力を含まない。
3. `ivtest-triage-m2a.md` と `un_m2` のテストが無い。
4. specify のパス遅延と specparam の宣言は、診断なしに無視する (PLAN §0 の方針どおり)。遅延の効かない結果に気づきにくいので、警告を検討するとよい。
5. mirgen の乱数の網は、4 万設計のうち比べているのが約 23%。

## 7. M2a を完了としてよいか

**IV-1 の分母 (§4.3) が承認されれば、完了としてよい。** ほかの受け入れ基準は全部合格で、M2a の機能の中に sv-sim の誤りは見つからなかった。

B1 と B2 は M1 の範囲で M2a の基準の外だが、黙って誤った値を出すので、M2b の前に直すことを勧める。
