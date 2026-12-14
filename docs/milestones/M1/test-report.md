# M1「Verilog コア」テスト報告 (M1-TR)

- 実施: テスト実行エージェント (test-runner)、2026-12-12
- 入力: `docs/milestones/M1/test-plan.md` v2 (M1-TC1〜TC77、M1-T26 による TC38/TC39 の更新を含む)、`docs/milestones/M1/plan.md` §10 (受け入れ基準: 共通 A-1〜A-4、M1a 12 項目、M1b 13 項目)、`docs/STATUS.md` の決定事項ログ (M1-TP Q-1〜Q-11、2026-12-09〜12-12 の計測と決定)
- 対象コード: worktree `/home/kimura/work/sv-sim/.claude/worktrees/w14-tr` (ブランチ `w14-tr`)、HEAD `b641927`。実行の前後とも `git status --short` は空 (変更なし)。
- 環境: Linux 6.5.0-15、Intel Xeon W-1370P (16 スレッド)、メモリ 31 GiB、rustc 1.97.0 (2d8144b78 2026-07-07)、python3 あり、`gh` (REST) あり。`jq` は無いので `summary.json`/`results.jsonl` の検査は `python3 -I` で行った。cargo-deny は無かったので `cargo install --locked --root /tmp/m1tr/tools cargo-deny` (0.22.3) で /tmp に入れた。Icarus は手元に入れない (U-2 の決定)。
- コーパスのキャッシュ: sv-tests は `SVSIM_CORPUS_CACHE=/tmp/w7t7-cache` (rev `7274242b…`)、ivtest は既定の `~/.cache/svsim/corpus` (rev `dfeee909…`)。出力は `/tmp/m1tr/` の下。
- コードとテストは一切変更していない。git 操作はしていない。

> **補足: テスト実行エージェントによる独立検算 (リポジトリ外、/tmp/m1tr)**
> test-plan の項目のうち、リポジトリのテストで直接見られないものを、本体の CLI と公開 API で確かめた。
> - `e2e/`: TC43 の E-1〜E-31 (と V-38 の `#(1:2:3)`)、TC45 の W18/W19/W29〜W34 を SV ファイルにして `svsim run` → **全部期待どおり** (§3.4)
> - `e2e/race*.v`: TC57 の競合設計 3 種を fifo / reverse / shuffle:1〜16 で実行 → **期待どおり** (§3.6)
> - `s3check/` (svsim-driver 等に path 依存の小さな crate): TC27 の sv-tests 全 1028 件の前処理の再構成と CST の `text_of` → **不一致 0** (§3.3)
> - `un/`、`cli/`: TC60 の `UN` 診断 31 種、TC62 の CLI オプション、TC72 の `$readmem`、TC69 の書式の数行 → **期待どおり**
> - `scripts/svt_count.py` (test-plan 付録 B をそのまま取り出したもの): TC19/TC21 の独立な検算

---

## 1. 結果の要約

| 区分 | 件数 | 項目 |
|---|---|---|
| 合格 | 73 | 下記以外の全部 |
| **不合格** | **2** | **TC22** (S-1: M1 部分集合の Parse 129/154 = 83.8%、目標 139 件。**ユーザ判断待ち**)、**TC38** (手順 5「競合の禁止」: `b1_recursive_func` に時刻 0 の競合がある) |
| 未実施 | 2 | **TC2** (A-2: HEAD がプッシュされておらず、M1 のコードで CI が 1 回も走っていない。`corpus-parse` ジョブは未実行)、**TC40** (`icarus-designs` の `workflow_dispatch` が 1 回も無い) |

テストの件数: `cargo test --workspace --locked` (debug) で **1759 passed / 0 failed / 20 ignored**、`cargo test --workspace --release --locked` で **1758 passed / 0 failed / 20 ignored** (差の 1 件は debug だけのテスト)。`#[ignore]` のうち受け入れに関わるもの (変異 1 万件、S-6、B-11、大きな配列、TC53 の 2^20、ch.11 の sv-tests、mirgen の性能) はすべて実行して合格 (§2.1 TC1)。

### 受け入れ基準 (plan.md §10) ごとの合否

| 基準 | 内容 (要約) | 判定 | 根拠の TC |
|---|---|---|---|
| A-1 | build/test/fmt/clippy/doc/deny | **合格** | TC1 |
| A-2 | CI (既存 + `icarus-golden`) と `corpus-parse` が緑 | **未実施** | TC2 |
| A-3 | `forbid(unsafe_code)`、`unsafe` なし、外部依存の集合が M0 と同じ | **合格** | TC3 |
| A-4 | 診断コードが一意、doc あり | **合格** | TC4 |
| P-1 | プリプロセッサの単体テスト | **合格** | TC5〜TC16 |
| P-2 | sv-tests の Preprocess: panic 0、Timeout 0、UVM 104 Skipped、897 件以上、chapter-22 の非 AsExpected 3 件以下 (6 件を除く) | **合格** (918/924、chapter-22 は 6 件を除いて 0 件) | TC17〜TC20 |
| **S-1** | sv-tests の Parse: panic 0、Timeout 0、M1 部分集合の 90% 以上 | **合格 (2026-12-14 再判定、§6)**: ユーザ決定の案 A (M1-T31) で 129/137 = 94.2% (目標 124)。初回は 129/154 = 83.8% で不合格 (ユーザ判断待ち) だった | TC17〜TC19, TC21, TC22 |
| S-2 | 全構文のパースと CST のゴールド、`@(*)` と属性 | **合格** | TC23〜TC26 |
| S-3 | ロスレス (sv-tests の全ファイル + include、CST) | **合格** (注 1) | TC6, TC27 |
| S-4 | エラー回復のゴールド 20 件以上 | **合格** (58 ケース) | TC28, TC29 |
| S-5 | 変異テスト (push 1000、定期 1 万) | **合格** (手元。CI 側は A-2 と同じく未確認) | TC30 |
| S-6 | 10 万行の preprocess + parse が中央値 3 秒以内 | **合格** (中央値 0.304 秒。手元で計測、注 2) | TC31 |
| S-7 | 深い入れ子、`max_nesting` ちょうど、式の深さ (全段は M1b) | **合格** (全段も合格) | TC32, TC33 |
| K-1 | 持ち越し作業、`discover --strict` 1028 件で 0 | **合格** | TC34, TC35, TC77 |
| VC-1 | VCS 確認用テスト集、Icarus で V 版が動く、README | **合格** (注 3) | TC36, TC37 |
| **DT-1** | 設計集 30 本以上、`icarus-golden` 緑、difftest の単体テスト、REST の手順と 1 回の成功 | **不合格** (TC38 手順 5) **+ 一部未実施** (TC40: `icarus-designs` の 1 回の成功が無い) | TC38〜TC40 |
| B-1 | 全設計が期待出力と一致、VCD 5 本以上、必須 5 本を含む | **合格** (test-plan の基準。35 一致 + known_diff 5、VCD 6 本。注 4) | TC41, TC42 (+ 支援) |
| B-2 | 幅・符号のゴールド | **合格** | TC45, TC46, TC76 |
| B-3 | 定数評価 | **合格** | TC47 |
| B-4 | スケジューラの単体テスト | **合格** | TC48〜TC55 |
| B-5 | 決定性 (2 回、`content_hash`、`--jobs`、fifo/reverse/shuffle) | **合格** (test-plan の基準。注 4) | TC56, TC57 |
| B-6 | コーパスの Elaborate/Simulate panic 0、記録、ivtest | **合格** | TC58, TC59 |
| B-7 | 「構文のみ」が `UN` | **合格** | TC60 (+ TC61) |
| B-8 | CLI のオプションと終了コード | **合格** | TC62, TC63 |
| B-9 | スナップショット (5 本以上) | **合格** (6 本) | TC64 |
| B-10 | VCS 確認用 V 版を sv-sim で全行 `MATCH` | **合格** (`diff=0`、注 5) | TC65 |
| B-11 | 100 万サイクルが release で 10 秒以内 | **合格** (中央値 0.680 秒) | TC66 |
| B-12 | 再帰の深さ・フレーム上限・巨大配列・4 GiB | **合格** | TC67 (+ TC75) |
| B-13 | MIR の検証器が全 MIR でエラー 0 | **合格** | TC68 |

**29 項目中: 合格 26、不合格 2 (S-1 はユーザ判断待ち、DT-1)、未実施 1 (A-2)。** → **2026-12-14 の再判定 (§6) で 合格 28、未実施 1 (A-2: プッシュ後の CI 待ち)。**

- 注 1 (S-3): リポジトリのテストは合成入力 (TC6、各パーサのテスト、`pp_lossless.rs`、`cst_roundtrip.rs`) だけで、**実際の sv-tests 全ファイルのロスレスを確かめるテストはリポジトリに無い** (test-plan TC27 は「コーパスのテストモード (T7) または driver の結合テスト」)。本エージェントが `s3check` で全 1028 件 (include されたファイル 9 個を含む 1037 ファイル) を確かめ、前処理の再構成・CST の `text_of` とも不一致 0。
- 注 2 (S-6): plan は「CI の ubuntu-latest で計測」。CI が走っていないので手元の値。手元の値は上限の 1/10 程度で余裕がある。
- 注 3 (VC-1): Icarus での実行は CI の `icarus-vcs-check` / `icarus-golden` (run #45、コミット `152f0f9`、2026-12-04) で確認。その後 `vcs_check_v.v` が M1-T28 で 6 行変わっているが、CI では再実行されていない (A-2 と同じ理由)。
- 注 4 (B-1, B-5): 設計集の `b1_recursive_func` (必須設計 (1)) は設計側に時刻 0 の競合があり、fifo では `RT0003` (終了コード 3) で何も出力しない。`known_diff = ["V-57"]` と `order_dependent = true` で登録済みで、test-plan TC41 (「`known_diff` の設計は `expected.svsim.txt` と一致」) と TC56 手順 3 (「違う設計は T19 が切り分けて報告している」) の基準では合格になる。ただし **plan.md §10.3 の文言どおりに読むと外れる点がある**: B-1「`known_diff` は §12 の ID 付きのものだけ」(V-57 は §12 の表 (V-19〜V-41) に無く、`PLAN:5.4`・`ICARUS:SORRY` は V-ID でない。§9.3 は M1-T26 で更新済みだが §10.3 は未更新)、B-5「全設計で fifo と reverse の出力が同じ」(`b1_recursive_func` は違う)。§4 にマネージャ確認事項として書いた。
- 注 5 (B-10): `MATCH` でない行は `NOEXP` (暫定値を置いていない行。V-21 の `$random` の系列など) の 10 行だけで、`DIFF` は 0。

---

## 2. 項目ごとの結果

### 2.1 共通 (A 系)

| TC | 判定 | 実行したコマンド / 手順 | 出力の要点 |
|---|---|---|---|
| TC1 | 合格 | `cargo build --workspace --locked` → `cargo test --workspace --locked`、`cargo test --workspace --release --locked`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`、`cargo deny check licenses bans sources` | 全部 終了コード 0。test (debug) 1759 passed / 0 failed / 20 ignored (69 秒)、release 1758 / 0 / 20 (42 秒)。fmt の出力は空。deny: `bans ok, licenses ok, sources ok`。ignored 20 件はすべて理由が `#[ignore = "…"]` か doc コメントにある (性能 4、変異 1 万件、スタックの実測用 8、ネットワーク 1、子プロセス用の補助 1、メモリ 1 GiB 1、TC53 の 2^20 3、sv-tests が要る 1)。受け入れに関わる ignored は下の「ignored の実行」で全部実行して合格 |
| TC1 (ignored の実行) | 合格 | `SVSIM_MUTATE_DIR=<sv-tests>/tests cargo test --release -p svsim-driver --test mutate -- --ignored`、`cargo test --release -p svsim-driver --test perf -- --ignored`、`cargo test --release -p svsim-cli --test perf -- --ignored`、`… --test robustness -- --ignored`、`cargo test --release -p svsim-logic -- --ignored`、`cargo test --release -p svsim-mirgen --test design_fix -- --ignored`、`SVSIM_SV_TESTS_DIR=<sv-tests>/tests cargo test --release -p svsim-syntax --test parse_expr_sv_tests -- --ignored` | すべて合格。`mutate_10000`、`frontend_100k_lines`、`counter_1m_cycles`、`design_set_times`、`large_bit_array_runs` (0.68 秒)、`tc53_*`/`smoke_width_2_20`、`perf_many_assigns_and_ports` (連続代入 8 万個: 全体 264 ms)、`sv_tests_chapter_11` (88 ファイル、clean 11、UN だけ 73、SY 4、テストは合格)。スタック実測用 (`stack_probe` 等、環境変数で大きさを指定して手で二分探索するもの) と `fetch_real_sv_tests` (ネットワーク) は対象外として実行していない |
| TC2 | **未実施** | `gh api repos/msyksphinz-self/sv-sim/actions/runs?per_page=15` 等 | origin のブランチの先端は `152f0f9` (2026-12-04) で、HEAD `b641927` までの **78 コミットがプッシュされていない**。CI の実行は全 52 回 (push 39、schedule 13) とも `152f0f9` 以前。最新 push run #45 (`152f0f9`) は fmt/clippy/test/doc/deny/corpus-fetch/icarus-golden/icarus-vcs-check が success、`icarus-golden` のログに `Icarus Verilog version 12.0 (stable)`。**`corpus-parse` ジョブは一度も実行されていない** (`workflow_dispatch` の実行が 0 件、schedule の実行は `proptest-long` だけ) |
| TC3 | 合格 | `for f in crates/*/src/lib.rs crates/*/src/main.rs; do grep -L 'forbid(unsafe_code)' "$f"; done`、`grep -rnw unsafe crates --include='*.rs' \| grep -v 'forbid(unsafe_code)'`、`git diff 7f918a5 HEAD -- Cargo.lock \| grep -E '^[+-](name\|version) = '` | 1 つ目は出力なし (全 crate にある)。`unsafe` は M0 の許可リスト (`svsim-logic/tests/no_alloc_*.rs` 6 ファイルの `GlobalAlloc`) と `intern.rs` の注釈の 1 行だけ。`Cargo.lock` で増えた `name` は `svsim-{cli,difftest,driver,elab,interp,mir,mirgen,preproc,runtime,sema,syntax}` の 11 個だけ、外部 crate の追加・版の変更なし (`7f918a5` = M0 完了のコミット) |
| TC4 | 合格 | `cargo test -p svsim-driver --locked codes`、`grep -rhoE 'DiagCode\("[A-Z]{2}[0-9]{4}"\)' crates/*/src \| sort \| uniq -d` | `codes::tests::all_codes_unique_and_well_formed`、`usage_codes` ok。定義 (`pub const XX0000: DiagCode = DiagCode("…")`) は 168 個で重複なし (`uniq -d` の出力は単体テスト内の `XX0000` だけ)。test-plan の文字列リテラルの `grep … \| uniq -d` は、テストのゴールドやタイムアウト判定の表 (`TIMEOUT_CODES`) の同じ文字列も拾うので重複が出るが、定義の重複ではない。`missing_docs` は clippy/doc で通る |

### 2.2 M1a — 字句・プリプロセッサ (P-1)

| TC | 判定 | 実行したコマンド / 手順 | 出力の要点 |
|---|---|---|---|
| TC5 | 合格 | `cargo test -p svsim-syntax --test lexer_tokens` (TC1 の実行に含む) | 32 passed |
| TC6 | 合格 | `--test lexer_roundtrip`、`--test cst_roundtrip` | 5 + 4 passed (BOM、`\r\n`、単独 `\r`、不正な UTF-8、ランダムなバイト列) |
| TC7 | 合格 | `cargo test -p svsim-syntax` (keywords の単体テスト)、`pp_keywords.rs` | 合格 |
| TC8〜TC11 | 合格 | `cargo test -p svsim-preproc` (`pp_macros` 24、`pp_conditional` 7、`pp_directives` 15) | すべて合格 |
| TC12 | 合格 | `pp_include.rs` | 9 passed |
| TC13 | 合格 | `pp_directives.rs` | 合格。sv-tests の Q-1 の 6 件が `PP0018/PP0020/PP0021` になることも TC20 で確認 |
| TC14 | 合格 | `pp_keywords.rs` | 7 passed |
| TC15 | 合格 | `pp_macros.rs`、`svsim-driver/tests/frontend.rs` (TC28-21 の注記) | 合格 |
| TC16 | 合格 | `pp_limits.rs` | 10 passed |

### 2.3 M1a — 判定規則とコーパス (P-2, S-1)

| TC | 判定 | 実行したコマンド / 手順 | 出力の要点 |
|---|---|---|---|
| TC17, TC18 | 合格 | `cargo test -p svsim-corpus` | lib 109 + main 24 + 結合 29 passed (`stage.rs`、`report.rs` の表駆動テストを含む) |
| TC19 | 合格 | `svsim-corpus discover sv-tests --json > disc.json` と `python3 -I svt_count.py <sv-tests> …` (付録 B、ケースごとの (target, should_fail, uvm) を出す行を足した版で比較) | 付録 B の出力は test-plan §6.3 の値と完全に同じ (total 1028、uvm 104、non-uvm 924、97% ceil = 897、target 内訳 E 513 / S 307 / P 90 / Pa 14、chapter-22 75 件・sf 19)。discover の 1028 件と付録 B の 1028 件で **ID・target・should_fail・uvm が全件一致 (差 0)** |
| TC20 | 合格 | `svsim-corpus run sv-tests --out /tmp/m1tr/svt-r1` (jobs 0 = 16)、`--jobs 1` (`svt-r2`)、`--jobs 4` (`svt-r3`)、`--jobs 8` | 1. panic 0、Timeout 0 (全段)。2. Preprocess `Skipped{"uvm library not available"}` 104 件、段階判定 excluded 104。3. **Preprocess AsExpected 918/924 (99.4%) ≥ 897**、Unexpected 0、EarlyFail 6、Undetermined 0。4. chapter-22 の非 AsExpected は **Q-1 の 6 件だけ (6 件を除くと 0 件 ≤ 3)** (§3.1)。5. `summary.json` の `early_fail` に一覧あり。6. `summary.json` は r1/r2/r3/j8 でバイト一致、`results.jsonl` は `duration_us` を除いて一致 |
| TC21 | 合格 | `svsim-corpus subset sv-tests --rule m1 > sub.txt`、`diff sub.txt corpus/subsets/sv-tests-m1.txt`、付録 B の `/tmp/m1tr/sub_indep.tsv` と `comm -3` | 239 件。コミット済みの一覧と同一 (ID だけ)。付録 B の独立な部分集合とも **差 0**。件数 239 / 分母 154 は test-plan §6.3 の値と同じ (計画の見込み 244/158 とは −2.0%/−2.5% で ±10% 以内)。UVM 0 件 |
| **TC22** | **不合格 (ユーザ判断待ち)** | TC20 の r1 の `summary.json` の `subsets.m1` と、`results.jsonl` を部分集合の ID に絞った集計 | 1. 全 1028 件で Parse の panic 0、Timeout 0。2. 分母 N = 154、**AsExpected 129 (83.8%) < ceil(0.9 × 154) = 139**。Unexpected 0、EarlyFail 2、Undetermined 23。3. EarlyFail 2 件は `sanity.sv` と `chapter-5/5.6--wrong-identifiers.sv` で、どちらも Parse で落ちるのが正しい (Q-2: 記録のみ)。4. 全体 (UVM 以外) の Parse の段階判定は AsExpected 130/834 (15.6%)。詳細と案 B の数え方は §3.2 |

### 2.4 M1a — パーサ (S-2〜S-7)

| TC | 判定 | 実行したコマンド / 手順 | 出力の要点 |
|---|---|---|---|
| TC23 | 合格 | `--test parse_expr` | 25 passed |
| TC24 | 合格 | `--test parse_decl` | 9 passed |
| TC25 | 合格 | `--test parse_stmt`、`--test parse_attr` | 37 + 4 passed |
| TC26 | 合格 | `--test parse_module` | 47 passed |
| TC27 | 合格 | リポジトリ: `pp_lossless.rs`、`cst_roundtrip.rs`、`cst_parser.rs`、`recovery.rs` (合成入力)。独立検算: `/tmp/m1tr/s3check` | 独立検算: sv-tests 1028 件・1037 ファイル (include 9 を含む) で前処理の再構成の不一致 0、CST の `text_of_in(root)` の不一致 0 (§3.3)。リポジトリに実コーパスのテストが無い点は §4 の指摘 |
| TC28 | 合格 | `--test recovery` (11 テスト)、`svsim-driver --test frontend` | ゴールドのケースは 58 個 (test-plan の 1〜19 と 22 の全番号 + 追加 14)。20 は `error_limit_in_module`、21 は driver の結合テストにある |
| TC29 | 合格 | `svsim-driver --test frontend`、`recovery.rs` | 合格 |
| TC30 | 合格 | `cargo test -p svsim-driver --test mutate` (1000 件) と `SVSIM_MUTATE_DIR=<sv-tests>/tests … -- --ignored` (1 万件)、debug/release | 1000 件: `957 with errors, 0 timeouts, 0 panics`。1 万件 (sv-tests の全ファイル + 設計集を種に): `9601 with errors, 0 timeouts (fuel), 0 panics`。種を設計集だけにした 1 万件も `0 panics`。プロセスは最後まで走った。注: 既定 (`SVSIM_MUTATE_DIR` なし) の種は設計集だけで、test-plan の「sv-tests の全ファイルから」には環境変数が要る |
| TC31 | 合格 | `cargo test --release -p svsim-driver --test perf -- --ignored --nocapture`、`SVSIM_PERF_OUT=/tmp/m1tr/gen100k.v` で書き出したファイルを `/usr/bin/time -f %e target/release/svsim parse` で 3 回 | API: 100002 行・1000 モジュールで **[308.6, 298.9, 304.4] ms、中央値 304 ms**。CLI: **0.31 / 0.32 / 0.31 秒**、診断 0、終了コード 0。`--jobs` は既定 (0 = 16。ファイル 1 つなのでパースは 1 スレッド)。手元の計測 (CI ではない) |
| TC32 | 合格 | `--test nesting`、`cst_parser.rs`、`parse_stmt.rs` (debug/release とも TC1 で実行) | 合格 |
| TC33 | 合格 (M1a 部分・M1b の全段とも) | `cargo test -p svsim-driver --test depth`、`cargo test -p svsim-cli --test depth_full` (debug で TC1 に含む。release でも実行) | `limit_expression_through_elab_and_mir`、`limit_expression_runs` ok (Q-3 の全段部分) |

### 2.5 M1a — 持ち越し作業・VCS テスト集・設計集 (K-1, VC-1, DT-1)

| TC | 判定 | 実行したコマンド / 手順 | 出力の要点 |
|---|---|---|---|
| TC34 | 合格 | `cargo test -p svsim-corpus`、`svsim-corpus discover sv-tests --strict`、`run --filter 'chapter-22/'`、`run --jobs 1` と `--jobs 8` | `discover --strict`: `1028 cases (79 should_fail, 0 warnings, 0 errors)`、**終了コード 0**。`--filter`: `75 of 1028 cases selected`、results 75 行。jobs 1/8 で `summary.json` バイト一致 |
| TC35, TC77 | 合格 | `cargo test -p svsim-common -p svsim-logic` | `diag_render` 20 passed (`tc64_human_a_sv_multiline_primary`、`tc64_human_multibyte_column`、`human_multiline_elided_and_gutter_from_end_line`、`human_wide_chars_underline_width` を含む)。2 値の one_pass (`diff_struct.rs::one_pass_matches_in_place_two_state`) あり |
| TC36 | 合格 | `ls tests/vcs-check`、V-1〜V-42 の各 ID を `grep -rlw` | §11.1 のファイルがそろう。**V-1〜V-41 は全部あり**。V-42 (Q-10 で追加) と V-43 以降 (STATUS の決定で追加された V-43〜V-60) はテスト集に無い (TC36 の範囲外。§4 に記録)。README に `</dev/null` と `-ucli -do stop.tcl` の 2 通り。`provisional.txt` 164 行と各行の `svsim=` の照合は TC65 のテスト (`vcs_check_verilog_runs_match_provisional`) が行い合格 |
| TC37 | 合格 (CI 部分) | `gh api …/runs/47349835172/jobs` → `icarus-vcs-check` のジョブログ | run #45 (`152f0f9`) で success。V 版 `v`: `total=72 diff=11 noexp=9`、`sv`: `total=16 diff=5`、`inc`: `diff=1`。Icarus との DIFF の項目: v04a (V-4)、v07a (V-7)、v08a (V-8)、v26a/b/c/f (V-26)、v27b (V-27)、v33d (V-33)、v35c (V-35)、v40a (V-40)、s02a/s02c (V-2)、s04a (V-4)、s09a/s09c (V-9)、i36a/i36b (V-36)。コンパイル失敗の kw_* / fl_F / fl_env1 は STATUS 2026-12-04 の記録どおり (意図した失敗・Icarus 側の差)。ユーザへの受け渡しはマネージャの作業 (本エージェントは確認していない)。M1-T28 以後の `vcs_check_v.v` は CI で未実行 |
| **TC38** | **不合格** (手順 5) | `ls -d tests/designs/*/`、各設計のファイルの有無、`meta.toml` の `b1`/`known_diff`/`covers`、付録 B の `sv_reason` を全 `.v` に適用 | 1. 40 本、全部に `top.v`・`meta.toml`・`expected.icarus.txt`。`expected.vcd.icarus` 6 本。2. `b1 = 1〜5` が 1 本ずつ。3. カバー一覧は §3.5。4. SV のキーワード・演算子: 43 ファイルで 0 件。「構文のみ」の構文 (`disable`/`defparam`/`generate`/`force` 等) も 0 件。6. `known_diff` の 5 本すべてに `expected.svsim.txt` と理由あり。**5. 競合の禁止: `b1_recursive_func` に時刻 0 の競合がある** (`assign wfact = fact(k);` と、初期化子の無い `reg [3:0] k;` を `initial` で設定。T14c/T19 のレビューで判明、STATUS 2026-12-11/12)。直し方 (`reg [3:0] k = 4'd0;`) は分かっているが、Icarus の期待出力の作り直し (CI、プッシュが要る) を待っている |
| TC39 | 合格 | `cargo test -p svsim-difftest` (TC1 に含む) | lib 41 passed (`normalize.rs`、`vcd.rs`、`meta.rs`、`order.rs`、`designs.rs`) |
| **TC40** | **未実施** | `gh api 'repos/…/actions/runs?event=workflow_dispatch'` | `total_count = 0`。**`icarus-designs` を起動した実行が 1 回も無い** (DT-1「マネージャが 1 回成功させている」を満たさない)。`icarus-golden` は run #45 (`152f0f9`) で success (`git diff --exit-code tests/designs` の段も success) だが、その後の `meta.toml`/`expected.svsim.txt` の追加 (T26) を含む HEAD では未実行。README (`scripts/difftest/README.md` §2) は `gh api` の REST だけで、GraphQL のサブコマンドは「使えない」という注意書きにだけ出る |

### 2.6 M1b — 差分テストと意味論 (B-1, B-2, B-3)

| TC | 判定 | 実行したコマンド / 手順 | 出力の要点 |
|---|---|---|---|
| TC41 | 合格 | `cargo test --release -p svsim-cli --test diff_designs -- --nocapture` (debug でも TC1 で合格) | `40 designs x 6 orders (fifo, reverse, shuffle:1, shuffle:2, shuffle:3, shuffle:3735928559)`、**`summary: 35 match, 5 known diff, 0 other; VCD matched in 6 designs`**。known_diff: `b1_recursive_func` (V-57、`order_dependent`、fifo の終了コード 3)、`b1_static_task_repeat` (PLAN:5.4)、`display_formats`/`sformat_swrite` (V-7)、`monitor_strobe` (ICARUS:SORRY)。test-plan の基準 (TC41、TC38 の 6) では許される。plan §10.3 B-1 の文言との違いは §1 注 4 |
| TC42 | 合格 | `expected.icarus.txt` の目視照合、`b1_recursive_func` を `--sched-order=reverse` で実行、`call_frames.rs`/`body_run.rs` | (1) Icarus: `sum_to(10)=55 sum_to(100)=5050`、`fact(5)=120`、`sum_rev(10)=55`。sv-sim は fifo では競合のため `RT0003` で出力なし、**reverse では Icarus の出力と全行一致**。(2) `5 wait_n id=2 …` が `25 wait_n id=1 …` より先、代入内遅延の値は呼び出しごと (res=1012/1020/1031/1013)。(3) static task: PLAN:5.4 の差 (sv-sim は呼び出しごとに保持、Icarus は共有)。(4) `2 P1 r1=23`、`3 P2 r2=203`。(5) `c=x y=1xx0 cnt=2`、`c=1 y=1100 cnt=3`。いずれも test-plan の性質どおり |
| TC43 | 合格 | 独立検算 `/tmp/m1tr/e2e/E*.v` を `svsim run` (リポジトリ側: `svsim-mirgen/tests/body_run.rs` に E-1〜E-13、E-20〜E-26 の表記) | E-1〜E-31 すべて期待どおり (§3.4)。E-31 (V-42) は何も出ず `$finish called at 3` だけ (sv-sim の暫定どおり)。`#(1:2:3)` の遅延は 2 (V-38) |
| TC44 | 合格 | `cargo test -p svsim-sema -p svsim-elab -p svsim-mirgen` | elab 58、sema 139、mirgen 80 passed (`elab_hier`、`elab_drivers`、`elab_tree`、`lower_names` 等) |
| TC45 | 合格 | `--test typeck_width` (16)、独立検算 W18/W19/W29〜W34 | テスト名 `w1_w2_add_width`〜`w29_w34_values` で W1〜W34 を網羅。E2E: W29 `3`/`-3`、W30 `255.000000`/`-1.000000`、W31 `fe 1fe 000001fe`、W32 `7f 0ff`、W33 `ffff`/`00ff`、W34 `00ff`、W18 `3456`、W19 `{0{a}}` 単独と `{-1{a}}` は `SM0105` (終了コード 1) |
| TC46 | 合格 | `--test body_lowering`、`body_run` | 16 + 31 passed |
| TC47 | 合格 | `--test consteval` | 17 passed |
| TC76 | 合格 | `--test typeck_mixed` | 11 passed (`m1_two_state_only`〜`m10_real`、`m2_value_all_x`) |

### 2.7 M1b — スケジューラ (B-4)

| TC | 判定 | 実行したコマンド / 手順 | 出力の要点 |
|---|---|---|---|
| TC48 | 合格 | `--test sched_regions` | `tc48_region_order`、`tc48_delay0_goes_to_inactive`、`tc48_nba_chain_same_time`、`tc48_postponed_once_per_slot` ほか 18 passed |
| TC49 | 合格 | 同上 | `tc49_*` 5 件 (同じスレッドの NBA の順、一括、代入内遅延、時刻の溢れ、同じ値) |
| TC50 | 合格 | `--test sched_order` | 9 passed (時刻 0 の順、静的 → 動的、Inactive、fork の子、二重挿入、未来のスロット、shuffle の決定性・順列・NBA の順・スナップショット) |
| TC51 | 合格 | `--test sched_wait` | 9 passed (`n1_reused_id_not_woken_by_stale_registration`、`r2_wait_list_bounded` を含む) |
| TC52 | 合格 | `--test sched_threads` | 8 passed (`zero_child_fork`、`frame_reuse_is_reinitialized`、`call_depth_boundary` 等) |
| TC53 | 合格 | `--test sched_postponed` | 8 passed (V-28 の改訂後の暫定: `$monitoron` で直ちに表示) |
| TC54 | 合格 | `sched_regions.rs` の `tc54_*` | 合格 |
| TC55 | 合格 | `sched_regions.rs` の `tc55_*`、`sched_active_loop.rs` (M1-T28) | 合格 |

### 2.8 M1b — 決定性・コーパス・CLI・その他

| TC | 判定 | 実行したコマンド / 手順 | 出力の要点 |
|---|---|---|---|
| TC56 | 合格 | `cargo test --release -p svsim-cli --test determinism --test diff_designs -- --nocapture` | `two_runs_give_identical_output`、`jobs_do_not_change_output`、`content_hashes_are_deterministic` (40 設計の `arena`/`frames` のハッシュを表示) ok。6 順序で 39 本が `orders=same`。`b1_recursive_func` だけ `orders=allowed` (設計側の競合として T19 が切り分け済み。§1 注 4) |
| TC57 | 合格 | 独立検算 `/tmp/m1tr/e2e/race.v`、`race1.v`、`norace.v` を fifo / reverse / shuffle:1〜16 | §3.6。リポジトリには E2E の `sched_reverse` テストが無い (§4 の指摘)。スケジューラの単体 (`sched_order.rs`) はある |
| TC58 | 合格 | TC20 の `svt-r1` | panic 0 (全段)。§3.2 に段階別の件数。M1a の時点 (STATUS 12-09/10: Preprocess 918/924、S-1 127→129) から悪化なし。`:assert:` の評価器は `runners.rs` の `assert_evaluator`/`assert_lines`/`real_and_string_asserts_in_simulation` で合格、Python の呼び出しなし (`Command::new` は `fetch.rs` の git だけ) |
| TC59 | 合格 | `svsim-corpus discover ivtest`、`svsim-corpus run ivtest --out /tmp/m1tr/iv` | マニフェスト: rev `dfeee909ed9f20b4870dd93423156c0170c0e1ff`、`sparse = ["ivtest/"]`、`license = "GPL-2.0-or-later"`。1769 件 (normal 1517、CE 227、CO 24、RE 1。一覧の重複 2 件は警告で無視)、Skipped 6。**panic 0、Timeout 0**。所要 6.4 秒。§3.7 |
| TC60 | 合格 | `lower_unsupported.rs` ほか + 独立検算 `/tmp/m1tr/un/*.v` を `svsim elab` | 31 種すべて最初のエラーが `UN` で、メッセージに M2/M3/M7 を含み、終了コード 1 (§3.8) |
| TC61 | 合格 | `typeck_diags.rs` (19)、`lower_names.rs`、`lower_stmts.rs` | 合格 |
| TC62 | 合格 | `--test cli_options` (15) + 独立検算 `/tmp/m1tr/cli` | plusargs `foo`/`nobaz`/`bar=5`/`v=7` (無いとき不変)、`--bogus` → 2、存在しない入力 → `DR0001`・2、`-full64 …` → `DR0005` 警告で続行・0、未定義の環境変数 → `DR0003`・**1**、filelist の自己参照 → `DR0004`・1、`--sched-order reverse`/`=reverse`/`=shuffle:42` → 0、`bogus`/`shuffle:`/`shuffle:abc` → 2、`-l` のログは標準出力と同一、`--vcd` で `$dumpvars` なしでも VCD、`--diag-format json` で JSON |
| TC63 | 合格 | `cli_options.rs` の `usage_errors_and_exit_codes`/`runtime_exit_codes`、`robustness.rs` | 合格。変異 240 件の終了コードは {0: 40, 1: 198, 3: 2} で 101 なし |
| TC64 | 合格 | `--test snapshot`、`sched_snapshot.rs` | 6 設計 (`b1_auto_task_concurrent`、`b1_auto_task_fork`、`fork_join`、`monitor_strobe`、`random_seed`、`fifo_sync`) で 7 時点ずつ、`live frames seen = true` |
| TC65 | 合格 | `--test vcs_check -- --nocapture` | `v`: `VCSCHK-END total=72 diff=0 noexp=9`、`v_sv`: 同、`warn` 2/0、`warn_w10` 3/0 (noexp 1)、`stop_null` 終了コード 0、`nots_alone`/`nots_mix`/`kw_v`/`kw37_1`/`inc`/`fl_f`/`fl_F`/`fl_hash`/`fl_env1`/`fl_env2` すべて `diff=0`。`kw_v_sv`・`kw37_3` は意図したコンパイルエラー (終了コード 1)。v28a・c10a (以前の PENDING) も MATCH |
| TC66 | 合格 | `cargo test --release -p svsim-cli --test perf -- --ignored --nocapture` | `counter_1m: runs ["0.680", "0.683", "0.674"], median 0.680 s`、出力 `1000000`。設計集 40 本の合計 0.088 秒。Icarus の時間は未計測 (任意) |
| TC67 | 合格 | `--test robustness` (+ `--ignored`)、`cli_options.rs` の境界テスト | `recursion_depth_9000_on_default_test_thread`、`recursion_depth_boundary`、`recursion_depth_cli`、`static_function_recursion_does_not_crash`、`frame_words_limit`、`huge_array_is_elab_error`、`input_size_check`、`large_bit_array_runs` ok |
| TC68 | 合格 | `--test verify` (46)、`body_designs`/`design_designs`、コーパスの結果で `DR0010` (検証器のエラー) を検索 | 否定テスト含め合格。sv-tests・ivtest の `results.jsonl` に `DR0010` は 0 件 (コーパスの Elaborate の runner は `CompileStage::Mir` まで実行し、検証器に通す) |
| TC69 | 合格 | `--test systask_format` (15) + 独立検算 | `100000000000000000000.000000 1.000000e+20 1e+20`、`     3.142\|3.142     \|`、`100000 1e+06 0.0001 1e-05`、`$display(5)` → `          5`、`$display(1.5)` → `1.5`、`%d` of 2.7 → `3` |
| TC70 | 合格 | `systask_tasks.rs`、`exec_control.rs`、E-28 | E-28: `$time` 2、`$realtime` 1.600000 |
| TC71 | 合格 | 設計集 `random_seed` が Icarus と MATCH | (2) の系列は Icarus の期待出力と一致 |
| TC72 | 合格 | `systask_tasks.rs` + 独立検算 | ファイルが無い → `warning[RT0101] … memory is not changed`、値不変、終了コード 0。`// c` / `0a 0B` / `@4 ff` / `1_0` → `0a 0b xx xx ff 10 xx xx` |
| TC73 | 合格 | `--test vcd_output` (29)、`exec_vcd.rs`、TC41 の VCD 6 本 | 合格 |
| TC74 | 合格 | `--test exec_width` | 8 passed |
| TC75 | 合格 | `--test call_frames`、`call_run_func` | 20 + 7 passed |

---

## 3. 詳細

### 3.1 TC20 (P-2) chapter-22 の非 AsExpected

`svt-r1/results.jsonl` で `stage_verdicts.preprocess != "AsExpected"` の chapter-22 のケースは次の 6 件だけで、すべて Q-1 の除外の 6 件 (should_fail、target > Preprocess、プリプロセッサで検出、EarlyFail が期待どおり)。**6 件を除いた非 AsExpected は 0 件 (≤ 3)**。chapter-22 以外の Preprocess の非 AsExpected も 0 件。

| ケース | target | 段階判定 | 最初の診断 |
|---|---|---|---|
| `22.3--resetall_illegal` | Parse | EarlyFail | `PP0021` `` `resetall shall not be used inside a design element `` |
| `22.7--timescale-basic-3` | Simulate | EarlyFail | `PP0018` malformed `` `timescale `` |
| `22.7--timescale-basic-4` | Simulate | EarlyFail | `PP0018` precision coarser than the unit |
| `22.9--unconnected_drive-invalid-1` | Simulate | EarlyFail | `PP0020` needs pull0 or pull1 |
| `22.9--unconnected_drive-invalid-2` | Simulate | EarlyFail | `PP0020` |
| `22.9--unconnected_drive-invalid-3` | Simulate | EarlyFail | `PP0020` `` `nounconnected_drive takes no argument `` |

### 3.2 TC22 (S-1) と TC58 (B-6) の sv-tests の段階別の件数

コマンド: `SVSIM_CORPUS_CACHE=/tmp/w7t7-cache target/release/svsim-corpus run sv-tests --out /tmp/m1tr/svt-r1` (標準出力):
```
sv-tests: 1028 cases (79 should_fail)
  Preprocess: Pass 905, Fail 19, Skipped 104
  Parse: Pass 130, Fail 2, Unsupported 696
  Elaborate: Pass 91, Fail 6, Unsupported 22
  Simulate: Pass 25
  verdict: AsExpected 206, Unexpected 0, Undetermined 822
  stage verdict Preprocess: AsExpected 918/924 (99.4%), Unexpected 0, EarlyFail 6, Undetermined 0, excluded 104
  stage verdict Parse: AsExpected 130/834 (15.6%), Unexpected 0, EarlyFail 2, Undetermined 702, excluded 194
  stage verdict Elaborate: AsExpected 91/820 (11.1%), Unexpected 0, EarlyFail 6, Undetermined 723, excluded 208
  stage verdict Simulate: AsExpected 25/307 (8.1%), Unexpected 0, EarlyFail 0, Undetermined 282, excluded 721
  subset m1: 239 cases (0 missing)
    Preprocess: AsExpected 233/239 (97.5%), Unexpected 0, EarlyFail 6, Undetermined 0, excluded 0
    Parse: AsExpected 129/154 (83.8%), Unexpected 0, EarlyFail 2, Undetermined 23, excluded 85
    Elaborate: AsExpected 90/142 (63.4%), Unexpected 0, EarlyFail 6, Undetermined 46, excluded 97
    Simulate: AsExpected 25/58 (43.1%), Unexpected 0, EarlyFail 0, Undetermined 33, excluded 181
```
panic 0、Timeout 0 (全段)。`Fail` の内訳: Preprocess 19 (should_fail の chapter-22 等)、Parse 2 (`SY0001`: `sanity.sv`、`5.6--wrong-identifiers.sv`)、Elaborate 6 (should_fail の `SM0018`、`SM0104` × 2、`SM0112`、`SM0001`、`SM0003` → Elaborate の EarlyFail 6、最終判定は AsExpected)。

**S-1 の判定 (今の定義): 129/154 = 83.8%、目標 ceil(0.9 × 154) = 139 → 10 件不足で不合格 (ユーザ判断待ち)。** 前回の計測 (STATUS 2026-12-10/12: 129/154) と同じ値。

分母 154 のうち AsExpected でない 25 件:

| 種類 | 件数 | ケース |
|---|---|---|
| Undetermined: Q-1 の chapter-22 6 件 (Preprocess の `PP` エラーで Parse まで行かない) | 6 | §3.1 の 6 件 |
| Undetermined: パーサの `UN0001` (部分集合の規則 (キーワード・演算子・`'0`) では拾えない SV の構文) | 17 | 名前の無いブロックの中の宣言 8 (`20.15--dist_*` 7、`20.9--isunknown`)、終了ラベル `: name` 2 (`13.3--task-label`、`23.2--module-label`)、ブロックの終了ラベル 2 (`9.3.4--block_names_par/seq`)、文のラベル 2 (`9.3.5--statement_labels_par/seq`)、ストリーム連結 1 (`11.4.14.3--simple_unpack_stream-sim`)、`edge` イベント 1 (`9.4.2--event_control_edge`)、コンパイル単位の宣言 1 (`generic/number/number_test_0`) |
| EarlyFail: 正しい振る舞い (Q-2、記録のみ) | 2 | `sanity.sv` (`SY0001` 22:1)、`chapter-5/5.6--wrong-identifiers.sv` (`SY0001` 17:7) |

参考値 (判定には使わない):
- **案 B** (Q-1 の chapter-22 の 6 件を分母から外す): 129 / 148 = **87.2%**、目標 ceil(0.9 × 148) = 134 → 5 件不足で、案 B だけでは届かない。
- 案 B + Q-2 の 2 件も外す: 129 / 146 = 88.4% (目標 132、3 件不足)。
- 案 A の見込み (部分集合の規則を構文まで見て上の `UN0001` の 17 件を部分集合から外す。6 件は分母に残す): 129 / 137 = 94.2% (目標 124)。17 件が実際に外れるかは規則の作り方次第なので、見込みの値。

`Unsupported` の機能別 (全体 718 件 = Parse 696 + Elaborate 22。`summary.json` の `unsupported`、67 種): 多い順に `class` 138、`int` 129、`logic` 80、コンパイル単位の宣言 58、`bit` 48、`string` 39、コンパイル単位の項目 31、`typedef` 31、`interface` 23、コンパイル単位の `function` 18、`package` 12、`struct` 8、名前の無いブロックの中の宣言 8、終了ラベル 8 … (`UN0001` 合計 696)。sema/elab の `UN02xx` 21 件 (`tri1`、ネット遅延、`disable` 3、`repeat` の代入内イベント 2、`$exp`/`$ln`/`$sqrt` 等の数学関数、`$info`/`$exit` 等)、`UN03xx` 1 件。全一覧は `/tmp/m1tr/svt-r1/summary.json`。

### 3.3 TC27 (S-3) の独立検算

`/tmp/m1tr/s3check` (path 依存で `svsim-driver`・`svsim-syntax`・`svsim-common`・`svsim-preproc` を使う。リポジトリ外)。`discover --json` の各ケースの `files`/`incdirs`/`defines` で `run_frontend(cfg, FrontStage::Parse)` を実行し、(1) 前処理の出力のトークン列に現れる各ファイル (マクロの仮想ファイルとコマンドラインを除く) について `TokenStream::reconstruct` が元のバイト列と一致するか、(2) 各 `SyntaxTree` について `text_of_in(root, file)` が元のバイト列と一致するか、を見た。
```
cases 1028; preprocess reconstruct: files 1037 (include files 9) mismatches 0; CST text_of: files 1037 mismatches 0; cases parsed without errors 206
```
UVM のケース (uvm のマクロが無くエラーになるもの) やパースのエラーのあるケースを含めて不一致 0。

### 3.4 TC43 / TC45 の独立検算 (E2E)

`/tmp/m1tr/e2e/` に各行を `` `timescale 1ns/1ns `` + `module top; … endmodule` にして `target/release/svsim run`。すべて終了コード 0。

| ID | 出力 | | ID | 出力 |
|---|---|---|---|---|
| E-1 | `10` | | E-17 | `15` |
| E-2 | `0` / `0` / `1` | | E-18 | `5.000000` |
| E-3 | `d=0` / `s=1` | | E-19 | `          3` / `         -3` / `2` |
| E-4 | `0 a=0` / `5 a=1` (時刻 15 は `$finish` の行だけ) | | E-20 | `1xx0` |
| E-5 | `5 1` | | E-21 | `0 1 0 1` |
| E-6 | `1` | | E-22 | `1` |
| E-7 | `1 0` / `3 1` / `5 0` / `7 1` (追従) | | E-23 | `got 1` |
| E-8 | `0001` / `0100` / `1000` (追従) | | E-24 | `w 3` (done が既に 1 なら `w 0`) |
| E-9 | `01` | | E-25 | 出力なし |
| E-10 | `done` だけ (`x`/`n` は出ない) | | E-26 | `1` / `0` (追従) |
| E-11 | `b` | | E-27 | `1` |
| E-12 | `e` | | E-28 | `%0t`=`16` (精度 100ps 単位)、`$time` `2`、`$realtime` `1.600000` |
| E-13 | `x x xx11` / `ff` | | E-29 | `$finish(0)` は何も出さない、`$finish`/`$finish(2)` は `$finish called at 0 (E29b.v:3)` |
| E-14 | `xxxxxxxx xxxxxxxx` | | E-30 | `pe 1` |
| E-15 | `xxxxxxxx` | | E-31 | 出力なし (`$finish called at 3` だけ。V-42 の暫定どおり) |
| E-16 | `-4 124` | | V-38 | `#(1:2:3)` の後の `$time` = `2` |

W 系: §2.6 TC45 の行。

### 3.5 TC38 手順 3: §9.2 のカバー一覧

| §9.2 の項目 | 設計 |
|---|---|
| カウンタ (同期・非同期リセット、ロード付き) | `counter_sync`、`counter_async_updown`、`clkdiv_gray` |
| 同期 FIFO / シフトレジスタ / LFSR | `fifo_sync` / `shift_register` / `lfsr` |
| ALU (`case`) / 優先エンコーダ (`casez`/`casex`) / FSM | `alu_case` / `priority_encoder` / `fsm_seq_detect` |
| `$readmemh` のメモリ | `readmem_rom` |
| タスクでバスを駆動するテストベンチ | `task_bus` |
| ブロッキングとノンブロッキング (スワップ) | `blocking_nba_swap` |
| `#0`、実行時に 0 の `#d`、代入内遅延 | `delay_zero`、`b1_auto_task_concurrent`、`intra_assign_delay` |
| 名前付きイベント、`wait` | `named_event_wait`、`fork_join`、`hier_ref` |
| `@(a + b)` と `@(posedge a[i])` | `event_expr` |
| `fork`/`join` | `fork_join`、`b1_auto_task_fork` |
| `$monitor`/`$strobe` (式の引数) | `monitor_strobe` (Icarus は SORRY。known_diff) |
| 全表示書式と幅指定 | `display_formats`、`sformat_swrite` |
| 実数演算、`%f %e %g`、`(i/j)+2.0` | `real_math` |
| timescale の組み合わせ、`%t`/`$timeformat` | `timescale_mix`、`display_formats` |
| パラメータの上書き、位置・名前のポート接続、ポート幅の不一致 | `param_ports`、`fifo_sync`、`clkdiv_gray` |
| 下向きの階層参照、階層名でのタスク呼び出し | `hier_ref`、`readmem_rom` |
| X の伝搬 (未初期化、`if`/`case` の X、`?:` の X) | `x_propagation`、`b1_cond_x_funcs` |
| 符号付き演算、シフト、範囲外の部分選択、0 除算、`repeat` の X | `signed_arith`、`shift_select`、`memory_2d` |
| `@*` の組合せ回路 (左辺の変数の添字)、NBA の左辺の動的な添字 | `comb_always_star` |
| `$random(seed)`、選ばれない枝・短絡の右辺の `$random` | `random_seed` |
| plusargs | `plusargs_cfg`、`task_bus` |
| 属性付きの RTL | `attributes_rtl` |

欠けは無い。

### 3.6 TC57 の独立検算

| 設計 | fifo | reverse | shuffle:1〜16 |
|---|---|---|---|
| 競合あり (ブロッキングのシフトレジスタ、エッジ 3 回) | `11` / `00` / `11` | `11` / **`01`** / `11` | seed 1〜16 のうち 15 個で fifo と違う出力 (例 shuffle:1 `10`/`01`/`10`)。seed 3 だけ fifo と同じ |
| 変形 (エッジ 1 回) | `11` | `11` (reverse では検出できない) | `10` (fifo と違う) になる seed: 1、2、4〜10、13、15 (11 個)。`11` の seed: 3、11、12、14、16 |
| 競合なし (`<=`) | `10` / `01` / `10` | 同じ | 16 個すべて同じ |

test-plan の期待 (fifo `11/00/11`、reverse の 2 行目が `01`、変形は shuffle のどれかで `10`、競合なしは全部 `10/01/10`) と一致。

### 3.7 TC59 ivtest の計測

`target/release/svsim-corpus run ivtest --out /tmp/m1tr/iv` (6.37 秒):
```
ivtest: 1769 cases (228 should_fail)
  Preprocess: Pass 1754, Fail 9, Skipped 6
  Parse: Pass 1671, Fail 8, Unsupported 75
  Elaborate: Pass 1074, Fail 112, Unsupported 485
  Simulate: Pass 1023, Fail 1
  verdict: AsExpected 1153, Unexpected 50, Undetermined 566
  stage verdict Preprocess: AsExpected 1754/1769 (99.2%), Unexpected 6, EarlyFail 3, Undetermined 6, excluded 0
  stage verdict Parse: AsExpected 1671/1769 (94.5%), Unexpected 1, EarlyFail 7, Undetermined 90, excluded 0
  stage verdict Elaborate: AsExpected 1144/1769 (64.7%), Unexpected 42, EarlyFail 0, Undetermined 583, excluded 0
  stage verdict Simulate: AsExpected 1023/1518 (67.4%), Unexpected 1, EarlyFail 0, Undetermined 494, excluded 251
```
- panic 0、Timeout 0。Skipped 6: `-g2005-sv` 3、`-fivltests/pr1403406-1.cf` 2、`-yivltests` 1。
- Simulate の Fail 1 件は `br1000` (`RT0002`: 同じ Active 領域で 100 万回の再実行。M1-T28 で Timeout から変わったもの)。
- Compare: test-plan は「`NotImplemented`」だが、M1 の ivtest のケースはすべて `target ≤ Simulate` なので Compare は実行されず全件 `excluded` (`stages.Compare` は全部 0)。M2 で Compare を入れるまで同じ。
- `Unsupported` の上位: ゲート 90、手続きの連続代入 61、連続代入の強度 35、UDP 33、generate 30、`disable` 26、`inout` 26、遅延付きの連続代入 24、`genvar` 20、`$fopen` 19 (84 種、560 件)。
- Elaborate の Unexpected 42 は、主に CE (コンパイルエラーを期待) のケースを sv-sim が通すもの (M1-T29 が調査中、V-60 を含む)。ivtest に M1 の目標は無い (Q-4)。

### 3.8 TC60 の独立検算 (`svsim elab`、すべて終了コード 1)

`wand`/`wor`/`tri0`/`tri1`/`trireg`/`supply0`/`supply1`/`triand`/`trior`/`uwire` → `UN0201`、強度 → `UN0202`、ネット遅延・`assign #5` → `UN0203`、インスタンスの配列 → `UN0204`、`defparam` → `UN0205`、`generate` (for/if)・`genvar` → `UN0206`、ゲート → `UN0207`、`assign`/`deassign`/`force`/`release` → `UN0208`、`disable` → `UN0209`、`a <= @(posedge c) b`・`a = repeat (2) @(posedge c) b` → `UN0210`、`inout` → `UN0211`、automatic 変数の `@(x)` → `UN0212` (M3/M7)、`$fopen`/`$fdisplay` → `UN0213`、`$sformatf` → `UN0213` (later milestone)、同じネットに 2 つの `assign` → `UN0302`、上向きの階層参照 → `UN0301`、`.sv` の `join_any`/`join_none` → `UN0001` (M7)。メッセージは「planned for M2」等。(`.v` の `join_any` は識別子なので `SY0002` になる。これは期待どおり)

---

## 4. 不合格・未実施の一覧と原因の見立て

| 項目 | 判定 | 原因の見立て / 担当 | 対応案 |
|---|---|---|---|
| **S-1 / TC22** | 不合格 (ユーザ判断待ち) | 実装の誤りではなく、受け入れ基準の数え方の問題。分母 154 の非 AsExpected 25 件は、Q-1 の chapter-22 の 6 件 (プリプロセッサで落ちるのが正しい)、部分集合の簡易規則 (plan §8.3 の (a)〜(c)、担当 T7 `svsim-corpus` の `runners.rs`/`subset`) が拾えない SV の構文の 17 件 (パーサは正しく `UN0001` を出す)、Q-2 の 2 件 (正しい EarlyFail)。Unexpected は 0 件 | ユーザが案 A / B / C を選ぶ。案 B だけでは 87.2% で届かない (§3.2)。案 A (規則を構文まで見る、または 17 件を部分集合から外す) なら見込み 94.2% |
| **DT-1 / TC38 手順 5** | 不合格 | `tests/designs/b1_recursive_func/top.v` の時刻 0 の競合 (`assign wfact = fact(k);` と初期化子の無い `reg [3:0] k;`)。設計集の作成 (M1-T9b) の誤り。sv-sim の振る舞いは規格どおり (STATUS 2026-12-11 T14c レビュー) | `reg [3:0] k = 4'd0;` に直し、CI の `icarus-golden` で期待出力を作り直す (プッシュが要る)。直した後は `known_diff`/`order_dependent`/`svsim_exit_code`/`expected.svsim.txt` を消す (差分テストが「一致したら known_diff を消せ」で失敗するはず) |
| **DT-1 / TC40** | 未実施 | `icarus-designs` の `workflow_dispatch` が 0 回 (マネージャの作業)。`icarus-golden` も HEAD では未実行 | プッシュ後に `scripts/difftest/README.md` §2 の手順で 1 回起動して成功させる |
| **A-2 / TC2** | 未実施 | HEAD `b641927` までの 78 コミットが未プッシュで、M1 のコードで CI が走っていない。`corpus-parse` ジョブは一度も実行されていない | プッシュして push の CI と、`workflow_dispatch` で `corpus-parse` を 1 回実行する (S-5 の 1 万件、S-6 の CI 計測、VC-1 の再確認もここで済む) |

### マネージャに確認してほしいこと (判定の解釈)
1. **plan.md §10.3 の B-1・B-5 の文言が M1-T26 の決定に追従していない**。B-1「`known_diff` は §12 の ID 付きのものだけ」は、V-57 が §12 の表 (V-19〜V-41) に無いこと、`PLAN:5.4`・`ICARUS:SORRY` が V-ID でないことで、文言どおりには外れる。B-5「全設計で fifo と reverse の出力が同じ」は `b1_recursive_func` で外れる。本報告は test-plan (TC41、TC56 手順 3、TC38 の 6) の基準で合格とした。§10.3 を §9.3 に合わせて更新するか、上の競合を直してから再判定するかの判断が要る。
2. `b1_recursive_func` は B-1 の必須設計 (1) だが、fifo では何も出力しない (`RT0003`)。再帰の値は reverse の実行 (Icarus と全行一致) と単体テスト (`call_frames.rs`、`body_run.rs`、`robustness.rs` の深さ 9000) で確かめた。
3. `monitor_strobe` は Icarus の期待出力が `SORRY` だけで、sv-sim の出力 (`expected.svsim.txt`) は人の目視でしか確かめられていない。TC43 の E-3/E-4 (独立検算で期待どおり) と TC53 の単体テストが補っている。

### 合格だが指摘しておくこと (テストの不足。実装の誤りではない)
1. **TC27 (S-3)**: 実際の sv-tests の全ファイルでロスレスを確かめるテストがリポジトリに無い (test-plan は「コーパスのテストモード (T7) または driver の結合テスト」)。本エージェントの `s3check` で不一致 0 は確認済み。担当: T7 (`svsim-corpus` か `svsim-driver/tests`)。
2. **TC57**: 競合設計の E2E テスト (`svsim-cli --test sched_reverse`) が無い。独立検算で期待どおり。担当: T19 (`svsim-cli/tests`)。
3. **TC43**: リポジトリのテストに E-14〜E-19、E-27、E-28、E-30、E-31 の表記が無い (内容は他のテストで一部カバー)。独立検算で全部期待どおり。担当: T18/T19。
4. **TC30**: `mutate_10000` の既定の種は設計集だけで、sv-tests を使うには `SVSIM_MUTATE_DIR` が要る。CI の `corpus-parse` で設定されているかは、ジョブが未実行なので未確認。
5. **TC36**: VCS 確認テスト集に V-42 (Q-10) と V-43〜V-60 (STATUS の決定で追加された項目) が無い。TC36 の範囲は V-1〜V-41 なので合否には影響しないが、ユーザに渡す前に追加するかの判断が要る。
6. **TC4**: test-plan の `grep … "XX0000" … \| uniq -d` は、テストのゴールドなど定義以外の出現も拾うので、そのままでは重複が出る。定義 (`DiagCode("…")`) に絞れば重複 0。test-plan の手順の書き方の問題。

---

## 5. 実行ログと作成物 (すべて /tmp/m1tr、リポジトリ外)

- ビルド・テスト: `build.log`、`test-debug.log`、`test-release.log`、`fmt.log`、`clippy.log`、`doc.log`、`deny.log`、`deny-install.log` (cargo-deny は `/tmp/m1tr/tools/bin`)
- ignored: `mutate10k.log`、`mutate-svt.log`、`mutate-svt-debug.log`、`perf-s6.log`、`perf-b11.log`、`large_array.log`、`logic-ign.log`、`mirgen-ign.log`、`ch11.log`、`gen100k.v`、`parse{1,2,3}.err`
- svsim-cli の結合テストの出力: `cli-tests.log`
- コーパス: `discover.txt`、`disc.json`、`svt-r1`〜`svt-r4`、`svt-j8`、`svt-c22`、`sub.txt`、`sub_indep.tsv`、`all_indep.tsv`、`iv-discover.txt`、`iv/`、`iv.log`
- CI のログ: `ci-golden.log`、`ci-vcscheck.log`
- 独立検算: `scripts/` (`svt_count.py`、`svt_all.py`、`an.py`)、`s3check/` (`s3.log`)、`e2e/`、`un/`、`cli/`、`b1r_rev.txt`、`b1r_fifo.txt`
- リポジトリの中で作られたもの: worktree の `target/` (ビルド、テスト、`target/doc`)。`.gitignore` の対象で、`git status --short` は空のまま


## 6. 再判定 (2026-12-14、マネージャ)

M1-TR の後に入った修正で、不合格だった 2 項目を再判定した。

| 項目 | 初回 | 再判定 | 根拠 |
|---|---|---|---|
| **S-1 / TC21 / TC22** | 不合格 (129/154 = 83.8%、ユーザ判断待ち) | **合格**: 129/137 = 94.2% (目標 ceil(0.9 × 137) = 124) | ユーザ決定「S-1 案 A」(STATUS 2026-12-14)。M1-T31 で部分集合の規則に (d) 「最初のエラーが SystemVerilog の構文の `UN0001`」を追加し、部分集合は 239 → 222 件、S-1 の分母は 154 → 137 件。外れた 17 件は初回の Undetermined 17 件と一致し、すべて 1364-2005 の範囲外 (plan §8.3 の表)。字句の規則の独立スクリプト (付録 B.1) の結果から `syntax:` の 17 件を除いた一覧は `subset` の出力と一致。P-2 (918/924) とほかの段階判定は不変。release の `svsim-corpus run sv-tests` で確認 (`/tmp/sv-t31/run`) |
| **DT-1 / TC38 手順 5** | 不合格 (`b1_recursive_func` の時刻 0 の競合) | **合格** (Icarus の期待出力の CI での再確認は A-2 と一緒に) | マネージャが設計を `reg [3:0] k = 4'd0;` に直し (08b84aa)、`--sched-order` fifo / reverse / shuffle:3 / shuffle:0xdeadbeef の出力がすべて同じで、既存の `expected.icarus.txt` と正規化後に一致。`known_diff`・`order_dependent`・`expected.svsim.txt` を削除。差分テスト `diff_designs` は 36 一致・既知の差 4 |
| **A-2 / TC2** | 未実施 | **合格** (2026-12-14) | ユーザがプッシュ (771289f)。push の CI run 49194087030 で fmt / clippy / test / doc / deny / corpus-fetch / icarus-golden / icarus-vcs-check がすべて success。icarus-golden の「Committed expected outputs are up to date」も通過 (b1_recursive_func の修正後も Icarus の期待出力は不変) |
| **corpus-parse (S-5/S-6/P-2/S-1 の CI 側)** | 未実施 | **合格** (2026-12-15) | 定期実行 run 49233545401 の corpus-parse が success: 変異 1000 件・1 万件 (sv-tests を種に) panic 0・timeout 0、sv-tests 全件 Unexpected 0、P-2 918/924、S-1 129/137 = 94.2% (手元の計測と一致) |
| **TC40** (icarus-designs の手動起動) | 未実施 | **合格** (2026-12-15) | マネージャが workflow_dispatch で起動 (run 49407597728、ユーザ承認)。icarus-designs: `TOTAL designs=40 errors=0 uncreated=0 changed=0 result=PASS` (b1_recursive_func の修正後も Icarus の出力は不変)。同じ run の corpus-fetch / corpus-parse / icarus-vcs-check / proptest-long も success |

**受け入れ基準 29 項目中: 合格 29。テスト項目も TC40 を含めて未実施なし (2026-12-15)。M1 完了。**

icarus-vcs-check (同じ run): Icarus 12 でのコンパイル失敗は、既知のもの (sv、kw*、kw37_*、fl_F、fl_env1) と、M1-T32 で足した「コンパイルエラーを期待する」項目 (ce45、ce52、ce54、ce60、ce61、ce65a、ce66、ce77a〜d) だけ。後者は provisional.txt の期待 `(compile error)` と一致し、構文の書き誤りによる失敗は無い。
