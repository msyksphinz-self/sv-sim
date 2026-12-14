# M1「Verilog コア」テスト計画 (M1-TP)

- 作成: テスト計画エージェント (test-planner)、2026-12-04
- 入力: `CLAUDE.md`、`docs/PLAN.md`、`docs/milestones/M1/plan.md` **v2.1** (§8 段階判定、§9 差分テスト、§10 受け入れ基準、§11 VCS テスト集、§12 VCS 確認リスト)、`docs/milestones/M1/plan-review.md` (M1-R と M1-R2)、`docs/STATUS.md` (決定事項ログ 2026-12-04 まで)、M0 の `test-plan.md` と `test-report.md` (形式)
- 状態: **v2** (ドキュメントのみ。テスト入力 (SV ファイル、ゴールド) とテストコードは各実装タスク (T2〜T19) と、マネージャの指示があれば後でテスト計画エージェントが書く)

## 改訂履歴
| 版 | 日付 | 内容 |
|---|---|---|
| v1 | 2026-12-04 | 初版。75 項目 (M1-TC1〜TC75)。sv-tests の件数を固定コミットの実ファイルで独立に検算 (§6.3)。未確定事項 Q-1〜Q-11 を §10 に列挙 |
| v2 | 2026-12-04 | STATUS の決定事項ログ (M1-TP Q-1〜Q-11) と plan.md v2.2 (§4.3 手順 3 の拡張の符号、§6.6 の `run_func`) を反映して、Q-1〜Q-11 をすべて解消した。**Q-1**: P-2 の chapter-22 の条件から 6 件を除外し、6 件をプリプロセッサの `PP` エラーで期待 (TC13, TC20)。**Q-2**: 記録のみ (TC22)。**Q-3**: S-7 の全段部分は M1b で判定 (TC33)。**Q-4**: B-1 の必須設計 (1) は `f = a + f(n-1);` の形 (TC38, TC42)。**Q-5**: 拡張は伝わってきた型の符号 (TC43, TC45 の暫定を確定)。**Q-6**: 2 値 × 4 値の混在の typeck 単体テストを **TC76** として追加。**Q-7**: 上限ちょうどまで許し、上限 + 1 でエラー (TC52, TC55, TC67)。**Q-8**: filelist の未定義の環境変数は `DR`・終了コード 1、`$readmem` のファイルが無いときは警告のみでメモリ不変 (TC62, TC63, TC72)。**Q-9**: 支援項目の失敗も M1b の不合格 (§4.3)。**Q-10**: V-42 を追加し既知の差として記録 (TC38, TC43 の E-31, §8)。**Q-11**: `--sched-order=shuffle:<seed>` を必須にし、差分テストを fifo / reverse / shuffle (複数 seed) で行う (TC50, TC56, TC57, TC62)。M0-TC64 のゴールド 2 件 (複数行の span、全角の表示幅) を M1-T22 の表示に合わせて新しく導き、**TC77** として追加 (K-1)。77 項目 |

> **方針**
> 1. 期待値は **plan.md v2.1 と IEEE 1800 の意味論から導いた**。M1 の実装 (`crates/svsim-{syntax,preproc,...}`) のコードは見ていない。例外は M0 で承認済みの公開 API (`svsim-corpus` の `Stage`/`StageOutcome`/`Verdict` の列挙と `discover.rs` の `:type:` → `target` の規則) で、段階判定の検算の前提として読んだ。
> 2. 規格本文はこの環境から参照できない (M0 と同じ)。条番号の確度は plan.md 冒頭の注記に従う。**表番号は書かない**。規格の記述を記憶で使った期待値には「(記憶)」と書いた。
> 3. 規格が規定していないもの、確度の低いもの、実装で分かれるものは「**暫定 [V-n]**」と書き、plan.md §12 (V-19〜V-41) と M0 plan §11 (V-1〜V-18) に紐付けた (§8 に一覧)。VCS の結果が出たら、その期待値だけを差し替える。
> 4. 計画に書かれていない細部や、計画の記述どうしの食い違いは、v1 では期待値を決めずに §10 に質問 (Q-1〜Q-11) として挙げた。v2 では STATUS の決定事項ログ (M1-TP Q-1〜Q-11) と plan.md v2.2 に従って期待値を確定した (§10 は決定と反映先の一覧)。
> 6. TC77 (M0-TC64 のゴールドの更新) は、マネージャの指示により、M1-T22 の後の `crates/svsim-common/tests/diag_render.rs` の現行の出力を仕様として読み、M1 plan §3.3 (複数行の span の表示、全角の表示幅) から同じ値になることを確かめた。
> 5. 数値の期待値のうち手計算しにくいもの (C の `printf` の `%e %f %g`、sv-tests の件数) は、Python で独立に計算した (実装とは無関係の検算)。sv-tests は固定コミット `7274242b…` をスクラッチパッドに取得して数えた (リポジトリには入れていない)。

---

## 1. テストの種類と配置

| 種類 | 記号 | 内容 | 置き場所 (plan §13.1 の担当ファイル) |
|---|---|---|---|
| 単体テスト | U | 各モジュールの公開 API の動作 | 各 crate の `src/**` の `#[cfg(test)]`、`tests/*.rs` |
| ゴールドテスト | G | 規格・計画から導いた固定値 (CST の形、診断、幅・符号、書式)。テスト名かコメントに条番号と TC ID | 各 crate の `tests/` (例: `svsim-syntax/tests/parse_expr*.rs`、`svsim-sema/tests/typeck_*.rs`) |
| 性質ベーステスト | P | proptest (logic と同じ) または決定的 xorshift (common と同じ方針) による性質 (往復、層 1 = 層 2、決定性) | 各 crate の `tests/` |
| 変異テスト | F | sv-tests のファイルを決定的な乱数で壊した入力で panic しない (S-5) | `svsim-driver` または `svsim-corpus` (T7) |
| E2E (SV ソース) | X | SV ソースを `svsim run` で実行し、規格から導いた期待出力と比べる | `crates/svsim-cli/tests/` (T18/T19)。入力は `tests/` 以下 |
| 差分テスト (Icarus) | D | 設計集 `tests/designs/` を sv-sim で実行し、コミット済みの Icarus の期待出力と比べる (§9.3 の正規化) | `crates/svsim-cli/tests/diff_designs.rs` (Icarus 不要) |
| 外部ツール (CI) | I | `icarus-golden` (期待出力の作り直しと一致検査)、`icarus-designs` (手動) | `.github/workflows/ci.yml` |
| コーパス | C | sv-tests (と ivtest) を `svsim-corpus` で実行し、段階判定・最終判定を集計 | `cargo corpus ...`、CI `corpus-parse` |
| 決定性テスト | R | 2 回実行、`--jobs 1/4`、`--sched-order=fifo/reverse`、`content_hash` | `svsim-cli/tests/`、`svsim-runtime/tests/` |
| 性能 | B | 生成入力の時間 (S-6、B-11)。release、3 回の中央値 | `svsim-driver`/`svsim-cli` の `#[ignore]` テストまたはベンチ、CI |
| 静的検査 | S | grep・設定ファイル・ドキュメントの確認 | 手順 |
| 手動 | M | CI の画面、ユーザへの受け渡し、VCS での実行 | 手順 |

**トレーサビリティの規約** (実装タスクへの依頼。M0 と同じ)
- テスト関数名に TC ID を小文字で入れる (例: `tc17_stage_verdict_row9_early_fail`)。1 つの TC を複数の関数で実装してよい。
- ゴールドのコメントに条番号 (例: `// IEEE 1800-2023 §22.5.1`) を書き、表番号は書かない。暫定には `// [要VCS確認 V-n] 暫定` を書く。
- 設計集・E2E の SV ファイルの先頭コメントに、対応する TC ID と条番号を書く。

**M1 で行わないもの** (plan §1.4、Q-4)
- Verilator との比較 (CI ジョブを作らない)。ivtest のゴールド照合 (Compare 段階) と合格率の目標 (M2)。
- VCD を含むスナップショットの再実行 (M4)。SV 版の VCS 確認テスト集の sv-sim での実行 (M3)。

---

## 2. 実行環境と外部ツール

| ツール | 用途 | 必須の TC |
|---|---|---|
| rustup + Rust 1.97.0 (`rust-toolchain.toml`、rustfmt / clippy) | 全般 | 全部 |
| cargo-deny | ライセンス・ソース | TC1 |
| git 2.x、github.com への HTTPS | sv-tests・ivtest の取得 | TC19〜TC22, TC30, TC34, TC58, TC59 |
| python3 (標準ライブラリのみ、`-I` で実行) | sv-tests の件数・部分集合の独立な検算 (§6.3、付録 B)、`summary.json` の検査 | TC19, TC21 |
| jq | `summary.json` / `results.jsonl` の検査 | TC20, TC22, TC58 |
| gh (REST の `gh api` だけ。GraphQL 系のサブコマンドは使えない) | CI の確認、`icarus-designs` の起動と成果物の取得 | TC2, TC37, TC40 |
| **Icarus Verilog 12.0** (CI の ubuntu に apt) | `icarus-golden`、`icarus-designs`。**手元には入れない** (U-2) | TC37, TC40 (CI 上)。TC41 は期待出力の取り込み後は不要 |
| **Synopsys VCS** (ユーザの業務環境) | VCS 確認用テスト集の実行 (U-7)。M1 の受け入れには結果を要しない | TC37 (手動・ユーザ) |
| Verilator | **不要** (Q-4) | — |
| GNU coreutils / grep / find / time | 静的検査、時間の計測 | TC3, TC31, TC66 |

環境変数: `PROPTEST_CASES`、`SVSIM_CORPUS_CACHE` (M0 と同じ)。決定性テストでは `TZ`/`LANG` を固定しなくても出力が変わらないことも確かめる (VCD の `$date` は固定文字列、plan §6.7)。

---

## 3. 全テストに共通の検査規則

| ID | 規則 | 根拠 |
|---|---|---|
| CR-1 | **panic しない**。どんな入力でも、診断 (`PP`/`LX`/`SY`/`SM`/`EL`/`RT`/`UN`/`DR`) か正常終了。コーパスの runner は `catch_unwind` で `Fail{category:"panic"}` にするが、それが 1 件でも出たら不合格 | plan §8.1, P-2, S-1, B-6 |
| CR-2 | **スタックを溢れさせない**。深い入れ子・再帰のテストは、指定がなければ cargo test の既定のスレッド (2 MiB) で走らせる。溢れは abort で `catch_unwind` で捕まらないので、テストのプロセスが落ちたら不合格 | R-7, N-5 |
| CR-3 | **診断は決定的**。同じ入力で、`DiagSink::into_sorted` の後の (コード、重大度、位置、メッセージ) の列が毎回同じ。`--jobs` の値に依存しない | M0 Q-14、plan §2.3 |
| CR-4 | 診断コードは `<接頭辞><4 桁>` で、段階と接頭辞が §2.7 の表に合う (プリプロセッサのエラーは `PP`、未対応の機能は段階によらず `UN`) | plan §2.7 |
| CR-5 | **時間切れは燃料で決まる** (壁時計を使わない)。同じ入力・同じ燃料で `Timeout` になるかどうかが毎回同じ | plan §3.5, §8.1 |
| CR-6 | SV の実行テストの出力は、`$finish`/`$stop` の sv-sim 固有の行を除いて比べる (§9.3 の正規化と同じ)。終了コードは別に検査する | plan §9.3, §7.2 |
| CR-7 | 実行時エラーの終了コードは 3、コンパイルエラーは 1、使い方の誤りは 2 (§7.2)。それ以外の終了コード (101 = Rust の panic、134/139 = abort/SIGSEGV) は常に不合格 | plan §7.2 |

### 3.1 ゴールドの方針 (エラー回復と診断、CST)
- **診断のゴールド**は 1 診断 1 行のテキストで、`<重大度> <コード> <ファイル>:<開始行>:<開始列>-<終了行>:<終了列>` と、注記 (マクロ展開の注記、`` `line`` の付け替え) の行を、`into_sorted` の順に並べる。**メッセージの文言は比べない** (文言の改善でゴールドが壊れないように)。文言は `render_human` の表示のゴールド (TC35) で数件だけ固定する。
- 位置は M0 の決定 (Q-13) どおり、終了は排他 (`hi`)、列はバイト単位で 1 始まり。表示幅 (全角) は `render_human` だけの話で、ゴールドの列には使わない。
- **CST のゴールド**は `SyntaxKind` の木を S 式風の文字列にしたもの (トークンは種類だけ、トリビアは含めない)。`Error` ノードと、その子として読み飛ばしたトークンの種類も含める (回復の後に正しい部分が残ることを形で検査する)。
- ゴールドの更新は、環境変数 (例 `SVSIM_BLESS=1`) で書き出す補助があってよいが、**CI では書き出さない**。ゴールドの差分はコードレビューで確認する。
- 置き場所は実装タスクが決める (例: `crates/svsim-syntax/tests/recovery/<名前>.v` と `.diag`、`.cst`)。

---

## 4. 受け入れ基準とテスト項目の対応表

### 4.1 共通 (M1a と M1b の両方で確認)
| 受け入れ基準 (plan §10.1) | 内容 (要約) | テスト項目 | 種別 |
|---|---|---|---|
| A-1 | build/test `--locked`、fmt、clippy、doc、deny | TC1 | S/U |
| A-2 | CI (既存 + `icarus-golden`) と `corpus-parse` が緑 | TC2 | M |
| A-3 | `#![forbid(unsafe_code)]`、`unsafe` なし、外部依存の集合が M0 と同じ | TC3 | S |
| A-4 | 診断コードが一意、全コードに doc | TC4 | U/S |

### 4.2 M1a
| 受け入れ基準 (plan §10.2) | 内容 (要約) | テスト項目 | 種別 |
|---|---|---|---|
| P-1 | プリプロセッサの単体テスト (§22.3〜§22.14、マクロ、include、`` `line``、`` `begin_keywords``、キーワード化、`` `ifdef (式)``、`\r\n`/BOM、仮想ファイル) | TC5〜TC16 | U/G |
| P-2 | sv-tests の Preprocess の段階判定: panic 0、時間切れ 0、UVM 104 件 `Skipped`、924 件中 897 件以上 `AsExpected`、chapter-22 の非 `AsExpected` 3 件以下 (§6.3 の 6 件を除いて数える。Q-1 決定) | TC17, TC18, TC19, TC20 | U/C |
| S-1 | sv-tests の Parse の段階判定: 全件 panic 0・時間切れ 0、M1 部分集合 (`target ≥ Parse`) の 90% 以上 | TC17, TC18, TC19, TC21, TC22 | U/C |
| S-2 | §1.3 の全構文のパースと CST のゴールド、`@(*)` と属性 | TC23〜TC26 | G |
| S-3 | ロスレス (sv-tests の全ファイル + include、CST からも) | TC6, TC27 | P/C |
| S-4 | エラー回復のゴールド 20 件以上 | TC28, TC29 | G |
| S-5 | 変異テスト (push 1000 件、定期 1 万件) | TC30 | F |
| S-6 | 10 万行の preprocess + parse が release で 3 回の中央値 3 秒以内 | TC31 | B |
| S-7 | 深い入れ子 (括弧・`begin` 10 万段)、`max_nesting` ちょうど、式の木の深さ (`max_expr_depth` ちょうどを全段、超過は `SY`)。**全段を通す部分は M1b の受け入れで判定** (Q-3 決定) | TC32, TC33 | U/X |
| K-1 | 持ち越し作業 (T21, T22)、`discover --strict` が 1028 件で 0 | TC34, TC35, TC77 | U/C/G |
| VC-1 | VCS 確認用テスト集がそろい、`icarus-golden` で V 版が動く、README (`$stop` の手順) | TC36, TC37 | S/M/I |
| DT-1 | 設計集 30 本以上 (B-1 の 5 本を含む)、`icarus-golden` 緑、`svsim-difftest` の単体テスト、REST の手順と 1 回の成功 | TC38, TC39, TC40 | S/U/I/M |

### 4.3 M1b
| 受け入れ基準 (plan §10.3) | 内容 (要約) | テスト項目 | 種別 |
|---|---|---|---|
| B-1 | 全設計の出力が Icarus の期待出力と一致、VCD 5 本以上、B-1 の 5 本を含む | TC41, TC42 (+ 支援: TC43, TC44, TC46, TC69〜TC75) | D/X |
| B-2 | 幅・符号のゴールド (§11.6.1 の全行、§11.8.1、代入文脈、比較、混在、実数の例外、複製 0) | TC45, TC46, TC76 | G |
| B-3 | 定数評価 (パラメータ、範囲、定数関数と深さ、`$clog2`) | TC47 | U/G |
| B-4 | スケジューラの単体テスト (モックの Backend) | TC48〜TC55 | U |
| B-5 | 決定性 (2 回、`content_hash`、`--jobs`、fifo / reverse / shuffle (複数 seed)。shuffle は Q-11 決定で必須) | TC56, TC57 | R |
| B-6 | コーパスの Elaborate/Simulate 全件 panic 0、記録、ivtest の計測 | TC58, TC59 | C |
| B-7 | 「構文のみ」が `UN` 診断 (各構文 1 件以上) | TC60 (+ 支援: TC61) | U/X |
| B-8 | CLI のオプションと終了コード | TC62, TC63 | X |
| B-9 | スナップショット → 復元 → 再実行で標準出力が一致 (5 本) | TC64 | R |
| B-10 | VCS 確認用 V 版を sv-sim で実行して全行 `MATCH` | TC65 | X |
| B-11 | 100 万サイクルのカウンタが release で 10 秒以内 | TC66 | B |
| B-12 | 再帰の深さ・フレーム上限・巨大配列・4 GiB 検査 | TC67 | U/X |
| B-13 | MIR の検証器が全 MIR でエラー 0 | TC68 | U |

**支援項目** (受け入れ基準に直接は書かれていないが、B-1 の一致の原因を段階ごとに切り分けるため、また Icarus と sv-sim が同じ誤りをする場合に備えて、規格から独立に期待値を導いたもの): TC43 (E2E の意味論)、TC44 (sema/elab)、TC61 (sema の診断)、TC69 (書式)、TC70 (時間)、TC71 (`$random`)、TC72 (`$readmem`)、TC73 (VCD)、TC74 (幅の経路)、TC75 (呼び出し・フレームの MIR 単体)。**これらの失敗も M1b の不合格とする** (B-1 の内訳として扱う。Q-9 決定)。ただし暫定 [V-n] の値が VCS の結果と違うことが後で分かった場合は、期待値の差し替えで扱う (不合格の理由にはしない)。

---

## 5. テスト項目の詳細

### 5.1 共通 (A 系)

#### M1-TC1 ビルド・静的検査一式 (A-1)
- 目的: A-1。
- 手順: クリーンな checkout で次を順に実行。
  ```
  cargo build --workspace --locked && cargo test --workspace --locked
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
  cargo deny check licenses bans sources
  ```
- 期待結果: すべて終了コード 0。`cargo test` に `FAILED` が無い。`ignored` は性能 (TC31, TC66)・1 万件の変異 (TC30)・大きなスタックを要する測定など、理由が doc に書かれた `#[ignore]` だけ。
- 根拠: plan §10.1 A-1。
- 実行: 自動 (CI `test`/`fmt`/`clippy`/`doc`/`deny`)。

#### M1-TC2 CI が緑 (A-2)
- 手順: `gh api repos/{owner}/{repo}/actions/runs?branch=<作業ブランチ>&per_page=5` で最新の実行を取り、`conclusion` を見る。`icarus-golden` のジョブを含むこと、`corpus-parse` の最新の実行 (定期または手動) も `success` であること。
- 期待結果: 全ジョブ `success`。`icarus-golden` のログに `iverilog -V` の版 (12.0) が出ている。
- 根拠: plan §9.4、§10.1 A-2。
- 実行: 手動 (M)。

#### M1-TC3 unsafe の禁止と依存の集合 (A-3)
- 手順:
  ```
  for f in crates/*/src/lib.rs crates/*/src/main.rs; do grep -L 'forbid(unsafe_code)' "$f"; done   # 新 crate の分は空であること
  grep -rnw unsafe crates --include='*.rs' | grep -v 'forbid(unsafe_code)'                          # M0 の既存箇所だけ
  git diff <M0 完了のコミット> -- Cargo.lock | grep -E '^[+-]name = ' | sort -u
  ```
- 期待結果: 新 crate 11 個 (§2.1) すべてに `#![forbid(unsafe_code)]`。`unsafe` の出現は M0 の既存箇所 (`no_alloc*.rs` など、M0 TC7 の許可リスト) と同じ。`Cargo.lock` で増えた `name` はすべて workspace 内の `svsim-*` (外部 crate の集合が同じ)。
- 根拠: plan §2.1、§10.1 A-3。
- 実行: 静的検査 (S)。M1a と M1b の受け入れ時にそれぞれ 1 回。

#### M1-TC4 診断コードの一意性と doc (A-4)
- 手順: svsim-driver の単体テスト (全 crate の `codes.rs` の表を集めて検査) を流す。加えて `grep -rhoE '"(PP|LX|SY|SM|EL|RT|UN|DR)[0-9]{4}"' crates | sort | uniq -d` で重複が無いことを独立に確かめる。
- 期待結果: 重複 0。各 `pub const` に doc コメント (意味と条番号) がある (`missing_docs` で検査される)。コードの形式が CR-4 に合う。接頭辞と crate の対応が §2.7 どおり (`PP` は svsim-preproc の表にだけある、など)。
- 根拠: plan §2.7、§10.1 A-4。
- 実行: `cargo test -p svsim-driver codes` / 自動 + 静的検査。

### 5.2 M1a — 字句解析とキーワード (P-1, S-2, S-3 の土台)

#### M1-TC5 トークンの切り出し (§5)
- 目的: 1800-2023 の全トークンを正しい種類で切り出す。数値リテラルを 3 トークンに分ける (plan §3.1)。
- 入力と期待結果 (種類の列):
  | 入力 | 期待するトークンの種類 |
  |---|---|
  | `4 'b 1010` / `4'b1010` | どちらも `IntSize` `IntBase` `IntDigits` (空白を挟んでよい、§5.7.1) |
  | `8'shFF`、`'hx`、`'o7_7`、`16'd_5` (先頭の `_` は M0 の決定でエラー、値は sema) | `IntSize? IntBase IntDigits`。`s` は `IntBase` に含む |
  | `'0 '1 'x 'Z` | `UnbasedUnsized` (パーサは `UN`) |
  | `123`、`1_000` | `UnsizedDecimal` |
  | `1.5`、`1.5e3`、`1e-3`、`2.0E+10` | `RealLit` |
  | `1.`、`.5` | 実数として受けない (§5.7.2 「小数点の両側に数字」、sv-tests の should_fail あり)。`1.` は `LX` または `SY` の診断 |
  | `10ns`、`1.5us`、`1step` | `TimeLit` |
  | `"a\n\t\\\"\101"` | `StringLit` 1 個 (中身の解釈は sema) |
  | `\bus+idx ` (末尾の空白まで) | `EscapedIdent` (綴りに末尾の空白を含めない。空白はトリビア) |
  | `$display`、`$`、`$$` | `SystemIdent`、(`$` 単独は区切り `Punct`) |
  | `<<<=`、`>>>=`、`===`、`!==`、`==?`、`->>`、`##`、`::`、`'{`、`+:`、`-:`、`(*`、`*)` | 最長一致で 1 トークン (SV の演算子も切る。`(*` `*)` は `(` `*` と `*` `)` のまま切ってよい: plan §3.5 は字句で区別しない) |
  | `` `define ``、`` `FOO `` | `Directive`、`MacroUsage` |
- エッジ: 閉じない `/*` → `LX` 診断 1 件で `Eof` まで (panic しない)。閉じない文字列 (改行まで) → `LX`。`/* /* */` は最初の `*/` で閉じる。文字列の中の `//` は注釈ではない。NUL バイト・0x80 以上のバイトは文字列・注釈の中では通し、それ以外では `Unknown` + `LX`。
- 根拠: §5.5〜§5.9、plan §3.1。
- 実行: `cargo test -p svsim-syntax --test lexer_tokens` (仮称) / 自動 (G)。

#### M1-TC6 改行・BOM と字句のロスレス (§5、R-15、S-3)
- 入力: (a) 空ファイル、(b) BOM だけ、(c) BOM + `module m; endmodule`、(d) `\r\n` だけの改行、(e) 単独の `\r`、(f) 最終行に改行なし、(g) タブ・全角を含む注釈、(h) 不正な UTF-8 を含む注釈、(i) `\r\n` と `\n` の混在。
- 期待結果: すべてで「トークンの綴り + トリビア」を連結すると元のバイト列と一致する (性質テスト: ランダムなバイト列 1 万件でも一致、panic なし)。`\r\n` は行番号を 1 だけ進め、単独の `\r` は進めない (M0 Q-10 は「改行は LF だけ」で一致)。BOM は空白のトリビアで、(c) の `module` の列は 1。
- 根拠: plan §3.1 (R-15)、S-3。
- 実行: 自動 (P/G)。

#### M1-TC7 キーワード表と既定の版 (§22.14、Annex B、U-3、V-25)
- 目的: 9 版の表の境界語が正しい。既定の版の選択が U-3 どおり。
- 入力と期待結果 (`keyword(word, ver)` が `Some` か): 
  | 語 | 1364-1995 | 1364-2001 | 2001-noconfig | 1364-2005 | 1800-2005 | 1800-2009 | 1800-2012 | 1800-2017/2023 |
  |---|---|---|---|---|---|---|---|---|
  | `generate`, `localparam`, `signed`, `automatic` | × | ○ | ○ | ○ | ○ | ○ | ○ | ○ |
  | `config`, `library`, `cell`, `design`, `liblist`, `use`, `instance`, `incdir`, `include`, `endconfig` | × | ○ | **×** | ○ | ○ | ○ | ○ | ○ |
  | `uwire` | × | × | × | ○ | ○ | ○ | ○ | ○ |
  | `logic`, `bit`, `always_ff`, `class`, `interface` | × | × | × | × | ○ | ○ | ○ | ○ |
  | `checker`, `let`, `unique0`, `until`, `global` | × | × | × | × | × | ○ | ○ | ○ |
  | `nettype`, `interconnect`, `soft`, `implements` | × | × | × | × | × | × | ○ | ○ |
  | `reg`, `wire`, `module` | ○ | ○ | ○ | ○ | ○ | ○ | ○ | ○ |
  (版ごとの追加語は記憶。T2 が Annex B から作った表と食い違えば、T2 の出典を確認してマネージャに報告。)
- 既定の版: `a.v` → 1364-2005 (`reg logic;` が識別子として通る)、`a.sv`/`a.svh` → 1800-2023、`-sverilog` 付きの `a.v` → 1800-2023。**暫定 [V-25]**。
- 根拠: §22.14、Annex B、plan §3.1、U-3。
- 実行: `cargo test -p svsim-syntax --test keywords` / 自動 (G)。

### 5.3 M1a — プリプロセッサ (P-1)

各 TC は `svsim-preproc` の公開 API (`Preprocessor::process_file`) と、`svsim preprocess` のテキスト出力の両方で確かめてよい。期待値は「展開後のトークンの綴りの列 (空白 1 個区切り)」で書く。

#### M1-TC8 `` `define``/`` `undef``/`` `undefineall`` (§22.5, §22.5.2, §22.5.3)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | `` `define W 8 `` / `` reg [`W-1:0] r; `` | `reg [ 8 - 1 : 0 ] r ;` |
  | 行継続 `` `define M a \⏎ + b `` / `` `M `` | `a + b` (改行は消える) |
  | 同じ名前の再定義 (本体が違う) | 後の定義が有効。警告は任意 (診断があれば `PP`、エラーにしない) |
  | `` `undef W `` の後の `` `W `` | `PP` エラー (未定義のマクロ)。同じファイルで 2 回目以降は診断を出さず、件数の注記 1 件 (R-31) |
  | 未定義の名前の `` `undef X `` | エラーにしない (sv-tests `22.5.2--undef-nonexisting` は should_fail でない) |
  | `` `undefineall `` の後で、それ以前のマクロを使う | `PP` エラー。`` `undefineall`` の後の再定義は有効 (`22.5.3--undefineall-and-redefine`) |
  | `` `define define 1 `` など、指令の名前をマクロ名にする | `PP` エラー (sv-tests の should_fail「指令名は予約」) |
  | コマンドラインの `+define+A=3+B` | `` `A`` → `3`、`` `B`` は定義済み (本体は空)。`` `ifdef B`` は真 |
  | マクロ定義がファイルをまたぐ | 1 個目のファイルで定義したマクロを 2 個目で使える (§22.5.1、§3.12.1) |
- 根拠: §22.5〜§22.5.3、plan §3.2。
- 実行: `cargo test -p svsim-preproc` / 自動 (G)。

#### M1-TC9 引数付きマクロ・既定値・文字列化・連結・入れ子・再帰 (§22.5.1)
- 入力と期待結果 (LRM の例は記憶。sv-tests の 22.5.1 系 26 件で照合する):
  | 入力 | 期待結果 |
  |---|---|
  | `` `define MACRO1(a=5,b="B",c) $display(a,,b,,c); `` | |
  | `` `MACRO1( , 2, 3 ) `` | `$display ( 5 , , 2 , , 3 ) ;` |
  | `` `MACRO1( 1 , , 3 ) `` | `$display ( 1 , , "B" , , 3 ) ;` |
  | `` `MACRO1( , 2, ) `` | `$display ( 5 , , 2 , , ) ;` |
  | `` `MACRO1( 1 ) `` | `PP` エラー (既定値の無い `c` が足りない) |
  | `` `define MACRO3(a=5,b=0,c="C") $display(a,,b,,c); `` / `` `MACRO3( 1 ) `` | `$display ( 1 , , 0 , , "C" ) ;` |
  | `` `MACRO3( ) `` | `$display ( 5 , , 0 , , "C" ) ;` |
  | `` `MACRO3 `` (括弧なし) | `PP` エラー (引数付きマクロは括弧が必須) |
  | 実引数が多すぎる | `PP` エラー |
  | 実引数の中の括弧・`{}`・文字列のコンマ: `` `define F(x,y) x+y `` / `` `F((a,b), "c,d") `` | 実引数は `(a,b)` と `"c,d"` の 2 個 |
  | 文字列化: `` `define S(x) `"x`" `` / `` `S(abc) `` | `"abc"` (1 トークン、仮想ファイルに綴りがある) |
  | `` `define msg(x,y) `"x: `\`"y`\`"`" `` / `` `msg(left side,right side) `` | `"left side: \"right side\""` |
  | 連結: `` `define app(f) f``_master `` / `` `app(clock) `` | `clock_master` (識別子 1 個) |
  | 入れ子: `` `define A `B `` → `` `define B 1 `` → `` `A `` | `1` (展開は使用時) |
  | 実引数にマクロ: `` `F(`W, 1) `` | `8 + 1` |
  | 再帰: `` `define R `R `` / `` `R `` | `max_expansion_depth` (1000) で `PP` エラー 1 件、停止する (ハングしない、スタックを溢れさせない: 明示的なスタック、R-7) |
  | 相互再帰 `` `define P `Q `` `` `define Q `P `` | 同上 |
  | 文字列リテラルをまたいでマクロ本体を分ける | `PP` エラー (sv-tests の should_fail) |
- エッジ: 引数名と同じ綴りが本体の文字列の中にある (`"x"`) → 置換しない (`` `" `` の外の文字列は不変、記憶)。既定値が空 (`a=`) → 空に置換。
- 根拠: §22.5.1 (sv-tests で番号確認済み)、plan §3.2。
- 実行: 自動 (G)。

#### M1-TC10 マクロ本体の中の指令、ファイルをまたぐ状態 (R-15)
- 入力: `` `define D `ifdef X 1 `else 0 `endif `` を、`X` 未定義・定義済みの各状態で `` `D`` として使う。`` `define T `timescale 1ns/1ps `` / `` `T ``。
- 期待結果: 展開結果の中の指令をその場で処理する: `X` 未定義なら `0`、定義済みなら `1`。`` `T`` の後のモジュールの timescale は 1ns/1ps (`DirectiveStateTable`)。細部で規格と sv-tests が食い違う点は T3 の報告に従う (この TC は上の 2 点だけを固定する)。
- 根拠: plan §3.2 (R-15)。
- 実行: 自動 (G)。

#### M1-TC11 条件コンパイル (§22.6、1800-2023 の `` `ifdef (式)``)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | `` `ifdef A x `elsif B y `else z `endif `` (A, B の定義の 4 通り) | A → `x`、¬A∧B → `y`、¬A∧¬B → `z` |
  | `` `ifndef A x `else y `endif `` | 逆 |
  | 入れ子 3 段 (sv-tests `22.6--ifdef-chained-nested`) | 外側が偽なら内側の `` `define`` も無効 (偽の区間の指令は処理しない) |
  | 偽の区間の中の未定義マクロ・不正なトークン | 診断なし (`DisabledText` のトリビア) |
  | `` `endif `` の不足 (ファイル末尾) | `PP` エラー (位置は対応する `` `ifdef``) |
  | 余分な `` `endif`` / `` `else`` の後の `` `elsif`` | `PP` エラー |
  | `` `ifdef (A && B) `` | `UN` 診断 1 件 + 偽として扱う (R-15)。式の構文 (`!`、`&&`、`\|\|`、`->`、`<->`、括弧) は読む |
- 根拠: §22.6、plan §1.3、§3.2。
- 実行: 自動 (G)。

#### M1-TC12 `` `include`` (§22.4、V-36)
- 準備: 一時ディレクトリに `cwd/h.vh` (`` `define H 1 ``)、`src/h.vh` (`H 2`)、`inc1/h.vh` (`H 3`)、`inc2/h.vh` (`H 4`) と `src/top.v` (`` `include "h.vh" `` / `` `H ``) を置き、作業ディレクトリを `cwd` にして `+incdir+inc1+inc2` で処理する。
- 期待結果: 全部ある → `1` (カレント)。`cwd/h.vh` を消す → `2` (includer のディレクトリ)。`src/h.vh` も消す → `3` (`+incdir+` の先頭)。`inc1/h.vh` も消す → `4`。全部消す → `PP` エラー。**暫定 [V-36]** (Icarus は既定で 2 番目を探さないので、設計集ではこの状況を作らない)。
- 追加:
  | 入力 | 期待結果 |
  |---|---|
  | `` `include <h.vh> `` | `+incdir+` だけを探す (全部ある場合 `3`) |
  | 絶対パス | そのまま開く |
  | `` `define HF "h.vh" `` / `` `include `HF `` | マクロで作った名前を受ける (`22.4--include_via_define`) |
  | ファイル名が文字列でない (`` `include h.vh ``)、名前なし | `PP` エラー (sv-tests の should_fail 2 件) |
  | 自分自身を include | `max_include_depth` (200) で `PP` エラー 1 件、停止 (R-7) |
  | include 先の `` `ifdef`` が閉じない | `PP` エラーの位置は include 先のファイル |
  | include 先の診断 | 主ラベルは include 先、注記に include の位置 (`FileOrigin::Include { path, from }` の連鎖) |
  | `svsim preprocess --trace-includes` | include ごとに試した候補 (上の順) と選んだファイルを出す |
- 根拠: §22.4、plan §3.2 (R-9)。
- 実行: 自動 (U、`tempfile`)。

#### M1-TC13 その他の指令 (§22.3, §22.7〜§22.13)
- 入力と期待結果:
  | 指令 | 入力 | 期待結果 |
  |---|---|---|
  | `` `timescale`` (§22.7) | `1ns/1ps`、`10us/100ns`、`100 ps / 1 fs` | `DirectiveStateTable` に記録 |
  | | `9 ns / 1 ps` (1/10/100 以外) | プリプロセッサの `PP` エラー (Q-1 決定: プリプロセッサで検出してよい。sv-tests `22.7--timescale-basic-3` は `target = Simulate` なので段階判定は `EarlyFail` になり、P-2 では除外して数える) |
  | | `1 ns / 10 ns` (精度 > 単位) | プリプロセッサの `PP` エラー (`22.7--timescale-basic-4`) |
  | `` `resetall`` (§22.3) | `` `timescale`` 等の後に `` `resetall`` | 既定に戻る。マクロは消えない |
  | | モジュールの中の `` `resetall`` | エラー (sv-tests `22.3--resetall_illegal`、`target = Parse`)。プリプロセッサの `PP` エラーでよい (Q-1 決定。パーサで出してもよい) |
  | `` `default_nettype`` (§22.8) | `none`、`wire`、`tri`、`wand` 等 | 記録 (効果は TC44)。不正な値 → `PP` エラー |
  | `` `unconnected_drive`` (§22.9) | `pull0`/`pull1` | 記録 |
  | | 引数なし、`pull2`、`` `nounconnected_drive pull0`` | プリプロセッサの `PP` エラー (sv-tests 22.9 の 3 件、`target = Simulate`。Q-1 決定) |
  | `` `celldefine`` (§22.10) | 対 | 記録 |
  | `` `pragma`` (§22.11) | `` `pragma foo a=1, b `` | 記録だけ。名前なし → エラー (`22.11--pragma-invalid`)。`` `pragma protect`` → `UN` |
  | `` `line`` (§22.12) | `` `line 100 "foo.v" 0 `` の次の行の誤り | 診断の表示位置が `foo.v:100` |
  | | 番号が正でない、ファイル名が文字列でない、level が 0/1/2 以外 | `PP` エラー (sv-tests 22.12 の illegal 5 件) |
  | `` `__FILE__``/`` `__LINE__`` (§22.13) | 3 行目の `` `__LINE__ `` | `3` (10 進の数)。`` `__FILE__`` は現在のファイル名の文字列。`` `line`` の後は付け替えた値 |
- 根拠: §22.3, §22.7〜§22.13 (番号は sv-tests で確認済み。§22.13 は未検証)。
- 実行: 自動 (G)。

#### M1-TC14 `` `begin_keywords`` とマクロ本体のキーワード化 (§22.14、Q-1、V-37)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | `.sv` のファイルで `` `begin_keywords "1364-2005" `` / `reg logic;` / `` `end_keywords `` / `logic x;` | 1 個目の `logic` は識別子、2 個目はキーワード |
  | 入れ子 3 段 (2005 → 1364-1995 → 1800-2009) | 各区間でその版の表 (TC7 の境界語で確認) |
  | 対応しない `` `end_keywords`` | `PP` エラー |
  | 不正な版文字列 `"1364-2099"` | `PP` エラー |
  | `` `begin_keywords "1364-2005" `` の中で `` `define L logic `` → 終了後 (1800 の区間) で `` `L x; `` | `logic` は**識別子のまま** (定義時の表。Q-1 マネージャ決定) **暫定 [V-37]** |
  | 逆: 1800 の区間で `` `define L logic `` → 1364-2005 の区間で `` `L `` | キーワードのまま **暫定 [V-37]** |
  | 連結で作った綴り: 1364-2005 の区間で `` `define C(a,b) a``b `` → 1800 の区間で `` `C(lo,gic) `` | 使用位置の表 (1800) でキーワード **暫定 [V-37]** |
- 根拠: §22.14、plan §3.1 (Q-1)。
- 実行: 自動 (G)。

#### M1-TC15 展開の追跡: 仮想ファイル・展開表・診断の注記 (R-16, R-31, §3.3)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | 1 回の最上位の展開の中で連結を 50 回、文字列化を 50 回行うマクロ | `SourceMap` に増える仮想ファイルは **1 個** (R-16)。展開 2 回なら 2 個 |
  | 1 万回使われるマクロ (連結を含む) | 仮想ファイル 1 万個以下 (= 最上位の展開の数)。行の表の合計が入力に比例 |
  | 3 段の入れ子のマクロの中の構文エラー | 主ラベルは綴りの位置。注記が 3 件 (内側から: `FOO` の展開の中 (使用位置、定義位置))。10 段なら注記は 8 件 + 省略の 1 件 (§3.3) |
  | 同じ未定義マクロを 1 ファイルで 100 回使う | エラー 1 件 + 件数の注記 1 件 (R-31) |
  | `Expansion.parent` | 入れ子の展開の親をたどると最上位で `ExpnId::NONE` |
- 根拠: plan §3.2, §3.3。
- 実行: 自動 (U)。

#### M1-TC16 プリプロセッサの燃料と出力形式
- 入力: 出力トークンが燃料を超える入力 (マクロの指数的な展開 `` `define A0 x x `` / `` `define A1 `A0 `A0 `` … `A30`)。
- 期待結果: 燃料で `Timeout` 相当の打ち切り (診断 1 件)。同じ燃料なら毎回同じ位置で止まる (CR-5)。`svsim preprocess` の出力は、同じ入力で毎回同じバイト列。
- 根拠: plan §3.2 (`fuel`)、§8.1。
- 実行: 自動 (U)。

### 5.4 M1a — 判定規則とコーパス (P-2, S-1)

#### M1-TC17 段階判定 `stage_verdict` の全行 (§8.2)
- 目的: §8.2 の表の全行と、行の優先順位 (N-8: 上から最初に一致) を独立に検算する。`stage.rs` の純関数 `stage_verdict` に対する表駆動テスト (T7 が書く) の期待値を、この表で固定する。
- 入力と期待結果: §6.1 の表 V1〜V22 (全行 + 優先順位の境界)。
- 根拠: plan §8.2 (R-1、N-8)。
- 実行: `cargo test -p svsim-corpus stage_verdict` / 自動 (G)。

#### M1-TC18 最終判定と `summary.json` の段階別集計 (§8.2)
- 目的: 最終判定 (M0 の `judge` を置き換えるもの) と、段階別の集計の形と数を検算する。
- 入力と期待結果: §6.2 の 12 件の合成ケース。集計 `stage_verdicts.preprocess` と `.parse`、最終判定の件数、合格率の分母が表どおり。`summary.json` に `stage_verdicts` (5 つの数: `as_expected`/`unexpected`/`early_fail`/`undetermined`/`excluded`)、ケースごとの段階判定、`Unsupported` の機能別の件数がある。
- 追加: M0 の `judge` のテスト (M0-TC77 等) を最終判定の規則に合わせて変えた行を T7 が報告していること (plan §13.3 T7)。
- 根拠: plan §8.2。
- 実行: `cargo test -p svsim-corpus` / 自動 (G)。

#### M1-TC19 sv-tests の件数の独立な検算 (P-2, S-1 の分母)
- 目的: P-2 の分母 924・目標 897、chapter-22 の内訳、S-1 の部分集合・分母を、svsim-corpus を使わずに数える。
- 手順: §6.3 (付録 B のスクリプト)。
- 期待結果 (2026-12-04 に固定コミットで計算した値。§6.3): 全 1028、UVM 104、残り 924、`ceil(924 × 0.97) = 897`。`svsim-corpus discover sv-tests --json` の件数・`target`・`should_fail` の集計が付録 B のスクリプトと**完全に一致**する (違えばどちらかの解釈の誤り。ケース ID の差分を報告)。
- 根拠: plan §8.2, §8.3, P-2, S-1。
- 実行: 半自動 (Python + jq)。M1a の受け入れ時に 1 回。

#### M1-TC20 sv-tests の Preprocess 段階 (P-2)
- 手順:
  ```
  cargo corpus fetch sv-tests
  cargo corpus run sv-tests --out /tmp/m1a-r1        # M1a 時点の runner (Preprocess, Parse)
  jq '.stage_verdicts.preprocess' /tmp/m1a-r1/summary.json
  jq -r 'select(.outcomes[]?.category=="panic")' /tmp/m1a-r1/results.jsonl | wc -l        # 0 (キー名は T7 の形式に合わせる)
  ```
- 期待結果:
  1. 全 1028 件で panic 0、`Timeout` 0 (Preprocess と Parse の両方)。
  2. UVM タグの 104 件は Preprocess が `Skipped { reason: "uvm library not available" }` で、段階判定は `excluded`。
  3. `stage_verdicts.preprocess`: `excluded = 104`、`as_expected + unexpected + early_fail + undetermined = 924`、**`as_expected ≥ 897`**。
  4. chapter-22 の 75 件: 段階判定で `AsExpected` でないものが、**次の 6 件を除いて 3 件以下** (Q-1 決定)。それぞれの理由が test-report にある。除外する 6 件 (`should_fail` で `target > Preprocess`、プリプロセッサで検出してよい誤り): `chapter-22/22.3--resetall_illegal.sv`、`chapter-22/22.7--timescale-basic-3.sv`、`chapter-22/22.7--timescale-basic-4.sv`、`chapter-22/22.9--unconnected_drive-invalid-1.sv`、`chapter-22/22.9--unconnected_drive-invalid-2.sv`、`chapter-22/22.9--unconnected_drive-invalid-3.sv`。この 6 件は `PP` エラーで `EarlyFail` になるのが期待どおり (パーサで落ちる `22.3--resetall_illegal` は `AsExpected` でもよい)。6 件の判定を test-report に別に列挙する。6 件は 924 件の分母には入ったままで、897 件の目標の計算は変えない。
  5. `EarlyFail` の一覧 (ケース ID と最初の診断) が `summary.json` (またはログ) にある。
  6. 2 回目の実行 (`--out /tmp/m1a-r2`) で `summary.json` が同じ (時刻・所要時間の欄を除く。CR-3, CR-5)。`--jobs 1` と `--jobs 4` でも同じ。
- 根拠: plan §10.2 P-2、§8.2。
- 実行: 自動 (CI `corpus-parse`) + test-report に記録 (C)。

#### M1-TC21 M1 部分集合の検算 (S-1、§8.3)
- 手順: `svsim-corpus subset sv-tests --rule m1 > /tmp/sub.txt` と `svsim-corpus subset sv-tests --rule m1 --explain > /tmp/sub_explain.tsv` を実行し、付録 B の手順で検算する。字句の規則 (plan §8.3 (a)〜(c)) は付録 B のスクリプトの部分集合 (`/tmp/sub_indep.tsv`) と比べ、構文の規則 ((d)、M1-T31) は `--explain` の `syntax:` の行を付録 B.2 の方法で確かめる。コミット済みの `corpus/subsets/sv-tests-m1.txt` と `/tmp/sub.txt` が同じことも確かめる。
- 期待結果:
  - コミット済みの一覧と `subset` の出力が一致 (決定的)。一覧にソースの内容が無い (ケース ID だけ)。
  - **字句の規則**: 独立なスクリプトの部分集合 (2026-12-04 の値で **239** 件、分母 **154** 件、§6.3) から `--explain` の `syntax:` のケースを除いたものが、`/tmp/sub.txt` と一致する。一致しないケースは、どちらの規則の解釈が違うかを test-report に書く (差分があること自体は不合格にしない。規則 (a)〜(c) の簡易さの違いが出るため)。
  - **構文の規則**: `syntax:` の行が付録 B.2 の条件 (理由がパーサの SV の構文の `UN0001` の一覧にある、理由が plan §8.3 の表にある、ファイルに表の構文が実際にある) をすべて満たす。固定コミット `7274242b…` では **17** 件 (plan §8.3 の表。2026-12-14、M1-T31)、部分集合は **222** 件、S-1 の分母は **137** 件。
  - 部分集合に UVM のケースが無い。
- 根拠: plan §8.3。
- 実行: 半自動。

#### M1-TC22 sv-tests の Parse 段階 (S-1)
- 手順: TC20 と同じ実行の `summary.json` から、部分集合のケースの Parse の段階判定を数える (`jq` で `corpus/subsets/sv-tests-m1.txt` の ID に絞る。T7 が部分集合の集計を `summary.json` に出すならそれを使う)。
- 期待結果:
  1. 全 1028 件で Parse の panic 0、`Timeout` 0。
  2. 分母 N = 部分集合のうち `target ≥ Parse` の件数 (`subset` の結果。M1-T31 の規則で **N = 137**、`should_fail` 14 件)。`AsExpected ≥ ceil(0.9 × N)` (**N = 137 なら 124**。参考: 字句の規則だけの N = 154 なら 139、計画の見込み N = 158 なら 143)。分母の中で `AsExpected` にならないことが分かっているのは、Q-1 の chapter-22 の 6 件 (Preprocess の `PP` エラーで Parse を実行しない `Undetermined`。§6.3) と下の 3. の 2 件。
  3. `EarlyFail` の一覧。**次の 2 件は正しい振る舞いでも `EarlyFail` になる** (§6.3): `sanity.sv` (構文エラー、`target = Elaborate`)、`chapter-5/5.6--wrong-identifiers.sv` (識別子の先頭が数字・`$`、`target = Elaborate`)。この 2 件は `EarlyFail` が期待どおり (Parse で落ちるのが正しい) と test-report に書く (Q-2 決定: 記録だけ)。
  4. test-report に: 分母、`AsExpected`/`Unexpected`/`EarlyFail`/`Undetermined` の件数、全体 (924 件) の Parse の段階判定の合格率 (目標なし)、`Unsupported` の機能別の件数。
- 根拠: plan §10.2 S-1、§8.3。
- 実行: 自動 (CI) + 記録 (C)。

### 5.5 M1a — パーサ (S-2〜S-7)

S-2 の CST のゴールドは §3.1 の形式。各構文に**成功例 1 件以上**と、`SyntaxKind` の木のゴールドを置く。

#### M1-TC23 式のパース: 優先順位・結合性・各種の式 (S-2)
- 入力と期待結果 (括弧付きの木で書く。`·` は 2 項演算):
  | 入力 | 期待する木 |
  |---|---|
  | `a + b * c` | `(a + (b * c))` |
  | `a - b - c` | `((a - b) - c)` |
  | `a ** b ** c` | `((a ** b) ** c)` (左結合。記憶、plan §3.5。T5 が sv-tests 11.x で確認した結果と照合) |
  | `-a ** b` | `((-a) ** b)` (単項が `**` より強い) |
  | `a << 1 + 2` | `(a << (1 + 2))` |
  | `a < b == c` | `((a < b) == c)` |
  | `a & b ^ c \| d` | `(((a & b) ^ c) \| d)` |
  | `a && b \|\| c && d` | `((a && b) \|\| (c && d))` |
  | `a ? b : c ? d : e` | `(a ? b : (c ? d : e))` (右結合) |
  | `~&a`, `~\|a`, `~^a`, `^~a` | 単項のリダクション (`~&` は 1 トークン) |
  | `a ~^ b`、`a ^~ b` | 2 項の XNOR |
  | `!a == b` | `((!a) == b)` |
  | `{a, {2{b, c}}, 4'h0}` | 連結の中に複製 |
  | `{0{a}}` | パースは通る (意味の検査は sema、TC45) |
  | `a[3]`、`a[7:0]`、`a[i+:4]`、`a[i-:4]`、`m[1][2][3:0]` | `Index`/`Slice{Fixed,PlusIdx,MinusIdx}` の入れ子 |
  | `f(a, b)`、`top.u.f(x)`、`$clog2(W)`、`$display()`、`$display(a,,b)` (空の引数) | 呼び出し。空の引数は `Empty` の要素 |
  | `(1:2:3)`、`#(1:2:3)` | `MinTypMax` (§11.11) |
  | `a <= b` (式の中、`if (a <= b)`) | 比較。文の位置の `a <= b;` はノンブロッキング代入 (TC25) |
  | `a + (* foo *) b` | 演算子の後の属性 `Attribute` (意味は無視) |
  | `a++`、`a += 1`、`int'(x)`、`a inside {1}` | `UN` 診断 + 回復 (M3) |
- 根拠: §11.3.2 (未検証)、§11.11、plan §3.5。
- 実行: `cargo test -p svsim-syntax --test parse_expr` / 自動 (G)。

#### M1-TC24 宣言と型のパース (S-2)
- 入力 (各 1 件以上、ゴールド付き): `wire`/`tri`/`reg`/`integer`/`time`/`real`/`realtime`/`event`、`reg signed [7:0] a, b = 1;`、`reg [7:0] mem [0:255][0:3];`、`wire [3:0] w = a & b;` (ネット宣言の代入)、ANSI のヘッダの `parameter`/`localparam` と本体の `parameter W = 8, D = W*2;`、`parameter signed [3:0] P = -1;`、`parameter real R = 1.5;`、**構文のみ**: `wand`/`wor`/`tri0`/`tri1`/`trireg`/`supply0`/`supply1`/`triand`/`trior`/`uwire`、強度 `wire (strong0, weak1) w;`、ネット遅延 `wire #5 w;`、`trireg (large) t;`、`genvar i;`、`specparam` (モジュール項目)。
- 期待結果: CST のゴールドと一致、`SY` 診断 0 (「構文のみ」も `SY` は出さない。`UN` は sema、TC60)。`logic`/`bit`/`int`/`typedef`/`struct` は `UN0001` + 回復して後続の宣言を正しく読む。
- 根拠: §6、plan §1.3。
- 実行: `cargo test -p svsim-syntax --test parse_decl` / 自動 (G)。

#### M1-TC25 文とタイミング制御のパース、`@(*)` と属性 (S-2、R-6)
- 入力 (各 1 件以上): `begin : blk reg t; ... end`、`fork ... join`、`if/else` の連鎖、`case`/`casez`/`casex` (`default` の有無、複数ラベル)、`for`/`while`/`repeat`/`forever`、`#5 a = b;`、`#(d) ;`、`#1.5`、`#(1:2:3)`、`@(posedge clk or negedge rst)`、`@(a, b)`、`@(a + b)`、`@(posedge a[i])`、`@ev`、`@*`、`@(*)`、**`@( * )`**、**`@ (*)`** (空白)、`wait (x) ;`、`a = #5 b;`、`a <= #5 b;`、`a = @(posedge clk) b;`、`a <= @(posedge clk) b;`、`a = repeat (2) @(posedge clk) b;`、`-> ev;`、タスク呼び出し `t(a, b);`、`tb.dut.drive(1);`、システムタスク、**構文のみ**: `disable blk;`、`assign a = b;` (手続きの中)、`deassign a;`、`force a = 1;`、`release a;`。`(* full_case *) case ...`、`(* foo *) begin ... end`。
- 期待結果: CST のゴールドと一致、`SY` 0。**`@(*)`・`@( * )`・`@ (*)`・`@*` の 4 つは同じ種類のノード** (イベント制御の「全部」) で、`Attribute` にならない。`(* full_case *) case` は `Attribute` + `CaseStmt`。`(*)` 単独 (属性の位置で中身が空) の扱いは T5 の判断 (診断が出ても panic しない)。
- 根拠: §9.2〜§9.4、§12、§5.12、plan §3.5。
- 実行: `cargo test -p svsim-syntax --test parse_stmt` / 自動 (G)。

#### M1-TC26 モジュール項目と、読み飛ばし・未対応の回復 (S-2)
- 入力 (各 1 件以上): `module`/`macromodule`、ANSI ポート (`input wire [7:0] a, output reg b`)、非 ANSI ポート (`module m(a, b); input a; output b;`)、ポートなし、`#(parameter W = 8)`、インスタンス (位置・名前付き・空の接続 `.a()`・`#(4)`・`#(.W(4))`)、**インスタンスの配列** `foo u[3:0] (...)`、関数 (`function [7:0] f;`、`function automatic integer f(input integer n);`、`function signed [3:0] g`)、タスク (`task automatic t(input a, output b);`、旧形式の宣言)、`initial`/`always`、`assign` (複数)、**構文のみ**: `generate`/`endgenerate`/`for` の generate/`if` の generate、`defparam u.W = 4;`、ゲート `and g1 (y, a, b);`、`specify ... endspecify` (中身にパス遅延と `$setup`)、属性 `(* keep *) reg r;`、**未対応**: `primitive ... endprimitive` (UDP)、`config ... endconfig`、`class`、`interface`、`package`、`always_ff`。
- 期待結果: 実行・読んで無視・構文のみの項目は CST のゴールドと一致し `SY` 0。`specify`/`specparam` は `SpecifyBlock`/`Specparam` ノード。UDP・`config`・SV の構文は `UN` 診断 (パーサの段階、`UN0001` 等) + 同期点まで読み飛ばして、**後続のモジュールを正しく読む** (後続のモジュールの CST が残ることをゴールドで確認)。
- 根拠: §23、§27〜§33、plan §1.3、§3.5。
- 実行: `cargo test -p svsim-syntax --test parse_module` / 自動 (G)。

#### M1-TC27 ロスレス (S-3)
- 手順: (1) sv-tests の全 1028 件 (と include されるファイル) を前処理し、§3.2 の規則 (「F 由来で展開外のトークン」のトリビアと綴り) で各ファイルを再構成して元のバイト列と比べる。(2) パースに成功したファイルについて、CST の `text_of(root)` を元のバイト列と比べる。(3) TC6 の合成入力、偽の `` `ifdef`` の区間、複数行のマクロ使用、行継続の `` `define``、エラーで読み飛ばしたトークン (`Error` ノード) を含む合成入力でも同じ。
- 期待結果: すべて一致 (不一致 0 件)。include されたファイル (sv-tests の `dummy_include.sv`、`include_directory/defs.sv` など) も一致。
- 根拠: plan §3.2, §3.4、S-3。
- 実行: コーパスのテストモード (T7) または `svsim-driver` の結合テスト / 自動 (C/P)。

#### M1-TC28 エラー回復のゴールド (S-4)
- 入力: 次の 20 種以上 (各 1 ファイル。誤りの後に正しいモジュール項目・文を置き、それが CST に残ることを見る)。
  1. 文末の `;` の欠落 (`a = b` ⏎ `c = d;`) → fix-it 付きの `SY` 1 件 (挿入扱い)、`c = d;` は正しい文
  2. `end` の欠落 (`begin a=1; endmodule`)
  3. `endmodule` の欠落 (ファイル末尾)
  4. `endcase`/`endfunction`/`endtask` の欠落
  5. 閉じない `(` (`if (a b = 1;`)
  6. 余分な `)`
  7. 不正なトークン (`a = b @@ c;`)
  8. キーワードを識別子に (`reg module;`)
  9. 途中で終わるファイル (式の途中)
  10. 途中で終わるファイル (ポートリストの途中)
  11. 演算子の後の被演算子の欠落 (`a = b + ;`)
  12. `case` の項目の `:` の欠落
  13. ポート宣言の誤り (`input [7:0 a;`)
  14. インスタンスの接続の誤り (`.a(x .b(y));`)
  15. `else` の重複
  16. モジュールの外の文 (`a = 1;` が最上位)
  17. 閉じない注釈・文字列 (`LX` の後の回復)
  18. 未対応の SV 構文の後 (`always_ff @(posedge c) q <= d;` の後に Verilog の `always`)
  19. 連続した誤り 3 個 (連鎖の抑制: 回復の後、トークンを 1 つ正常に消費するまで新しい `SY` を出さない)
  20. 1 ファイルに誤り 150 個 (TC29)
  21. マクロ展開の中の構文エラー (注記付き)
  22. `begin` の入れ子の途中で `endmodule`
- 期待結果: 診断のゴールド (§3.1: コード・重大度・位置) と CST のゴールド (`Error` ノードの位置と、後続の正しい部分) が一致。panic なし。
- 根拠: plan §3.5 のエラー回復 1〜4、S-4。
- 実行: `cargo test -p svsim-syntax --test recovery` / 自動 (G)。

#### M1-TC29 診断の上限 (S-4 の補助、R-31)
- 入力: (a) 1 ファイルに構文エラー 150 個、(b) 各 50 個の構文エラーを持つファイル 30 個を `--max-errors 1000` (既定)、(c) 同じ入力を `--max-errors 10`。
- 期待結果: (a) `SY` 100 件 + 打ち切りの診断 1 件 (`max_errors_per_file`)。(b) 合計 1500 件なので、全体の上限で打ち切り、件数の報告 1 行。報告の時期は「その段階の終わり」(plan §7.1) で、その段階の診断はすべて数えた後。(c) 10 件の時点の段階の終わりで打ち切る。終了コード 1。
- 根拠: plan §3.5 (4)、§7.1。
- 実行: 自動 (U/X)。

#### M1-TC30 変異テスト (S-5)
- 手順: sv-tests の全ファイルから、決定的な乱数 (seed 固定) でトークンの削除・重複・入れ替え・バイトの置き換えをした入力を作り、プリプロセス + パースを実行する。push の CI では 1000 件、`corpus-parse` では 1 万件以上。
- 期待結果: panic 0、スタック溢れ 0 (テストのプロセスが最後まで走る)、全件が燃料以内で終わる (`Timeout` は許すが件数を記録)。同じ seed で同じ入力列・同じ結果 (再現できる)。失敗したら seed と変異の番号で再現できるログを出す。
- 根拠: plan §10.2 S-5。
- 実行: `cargo test -p svsim-driver --test mutate` (1000 件) と `-- --ignored` (1 万件) / 自動 (F)。

#### M1-TC31 フロントエンドの性能 (S-6)
- 入力: 生成した Verilog 10 万行、モジュール 1000 個 (生成器は決定的。各モジュールに宣言・`always`・`case`・連続代入・インスタンス・マクロ使用を含める。生成器のコードと行数をテストに書く)。
- 手順: release で `svsim parse <生成ファイル>` (または driver の API) を 3 回実行し、中央値を取る (`/usr/bin/time -f %e`)。CI の ubuntu-latest で計測。
- 期待結果: 中央値 ≤ 3.0 秒。実測値 (3 回分) と `--jobs` の値を test-report に記録 (R-30)。診断 0。
- 根拠: plan §2.6、S-6。
- 実行: `#[ignore]` のテストまたは CI のステップ / 自動 (B)。

#### M1-TC32 パーサの深い入れ子 (S-7)
- 入力と期待結果 (cargo test の既定の 2 MiB のスレッド、debug と release の両方):
  | 入力 | 期待結果 |
  |---|---|
  | 括弧の入れ子 10 万段 `((((…a…))))` | `SY` 診断 (入れ子の上限) 1 件で正常に終わる |
  | `begin` の入れ子 10 万段 | 同上 |
  | `if` の連鎖 (`if (a) if (a) …` 10 万段) | 同上 |
  | 括弧・`begin`・`if` をそれぞれ **`max_nesting` ちょうど** (既定 512 の場合 512 段) | `SY` 0 でパースが通る (`std::thread::Builder::stack_size(2 << 20)` のスレッド) |
  | `max_nesting + 1` 段 | `SY` 1 件 |
- 根拠: plan §3.5 (R-7)、S-7。
- 実行: `cargo test -p svsim-syntax --test nesting` / 自動 (U)。

#### M1-TC33 式の木の深さと全段の通過 (S-7、N-5)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | 左結合の連鎖 `a+a+…+a` で木の深さが **`max_expr_depth` ちょうど** (既定 2048) の式を、連続代入の右辺に置いた設計 | **debug ビルド**で、driver の API (大きなスタックのスレッドを使う、§7.1) から preprocess → parse → sema → elab → mirgen まで診断なしで通る。`svsim elab`/`svsim mir` の CLI でも同じ |
  | 括弧の入れ子で深さが `max_expr_depth` ちょうど (ただし `max_nesting` を超えない形: 括弧と連鎖の組み合わせで深さを作る) | 同上 |
  | 10 万項の連鎖 | `SY` 診断 (式の深さの上限) で正常に終わる。プロセスが落ちない |
  | `max_expr_depth + 1` | `SY` 1 件 |
  | 上限ちょうどの式を `svsim run` で実行 (M1b) | 正しい値 (例 `a` = 1 の 2048 項 → `2048`、幅 32 に合わせる) |
- 判定の時期 (Q-3 決定): M1a の受け入れでは、パーサまでの部分 (`max_expr_depth` ちょうどがパースを通る、超過・10 万項が `SY`) と、driver が大きなスタックのスレッドでフロントエンドを実行する仕組みを判定する。sema 以降の全段を通す部分 (表の 1, 2, 5 行目の elab/mir/run) は **M1b の受け入れで判定する** (T18 の後。test-report の M1b の節に S-7 (全段) として記録)。
- 根拠: plan §3.5 (N-5)、§7.1、S-7、§13.3 T18。
- 実行: `cargo test -p svsim-driver --test depth` (M1a はパースまで)、`cargo test -p svsim-cli --test depth_full` (M1b) / 自動 (U/X)。

### 5.6 M1a — 持ち越し作業 (K-1)

#### M1-TC34 コーパスの持ち越し作業 (T21)
- 入力と期待結果:
  | 項目 | 入力 | 期待結果 |
  |---|---|---|
  | パス検査の OS 非依存化 | `:files: a\b.sv`、`:files: C:/x.sv`、`:incdirs: c:foo`、`:files: \\server\x` (Windows 形式 4 件) | Linux 上でも除外 + 警告 (`\` と `:` を常に拒否) |
  | 空白だけの `:files:` | `:files:    ` | 警告 1 件 |
  | 結合パスの正規化 | `:files: ./a/../a/b.sv` | `..` を含むので除外 (M0 の規則)。`./a/b.sv` は `a/b.sv` と同じケースとして扱う |
  | シンボリックリンク | チェックアウトの中にチェックアウトの外を指すリンク (ファイルとディレクトリの 2 種) を置き、`:files:` と `` `include`` でそれを読む | 読まない (runner が `Fail` または警告。外のファイルの内容が出力に出ない) |
  | `discover --strict` | 解析エラーのある合成コーパス | 終了コード 1 |
  | | 実際の sv-tests | `svsim-corpus discover sv-tests --strict` が **1028 件、終了コード 0** |
  | `run --jobs N` | `--jobs 1` と `--jobs 8` | `results.jsonl` (ケースの順) と `summary.json` が同じ (所要時間の欄を除く) |
  | `run --filter` | `--filter 'chapter-22/*'` | 75 件だけ |
- 根拠: plan §8.6、STATUS「M1 に持ち越す作業」。
- 実行: `cargo test -p svsim-corpus` + 実 sv-tests での手順 / 自動 + C。

#### M1-TC35 common と logic の持ち越し作業 (T22)
- 入力と期待結果:
  | 項目 | 期待結果 |
  |---|---|
  | Interner の二重保持の解消 | 同じ文字列のインターンで確保量が 1 回分 (確保回数を数える、または `capacity` の和)。`Symbol` の値と `resolve` の結果が改修前と同じ (M0-TC66 が通る) |
  | `u32::MAX` の予約 | `Symbol` と `define_index!` の型で、`u32::MAX` が「無効値」として同じ規則 (作れない、または `NONE`) |
  | `SourceMap::add_line_directive` | `` `line 100 "foo.v" 0`` を登録した後の位置の表示が `foo.v:100:…`。登録前の行は元のまま |
  | `render_human`: 複数行の span | 開始行と終了行の両方に印。中間の行は省略記号 (書式は T22 の決定。ゴールド 1 件) |
  | `render_human`: マクロ展開の注記 | TC15 の 3 段の展開で注記 3 行 |
  | `render_human`: 全角文字の表示幅 | `// あいう` の後の誤りの `^` が表示幅 2 で数えた位置 (East Asian Width の W/F を 2) |
  | 仮想ファイルへの追記 API | 追記した後の行の表が正しい (追記した範囲の行・列が引ける) |
  | `FileOrigin::Include` の doc | `from` をたどる連鎖の説明がある (静的検査) |
  | logic: shift の one_pass テストの 2 値版 | `svsim-logic` のテストに 2 値版の one_pass があり通る |
- 根拠: plan §8.6、§13.1 T22。
- 実行: `cargo test -p svsim-common -p svsim-logic` / 自動 (U/G)。

### 5.7 M1a — VCS 確認用テスト集 (VC-1)

テスト集そのもの (T8) はこの計画では作らない。ここでは、テスト集が §11 を満たすかの検査と、使い方の手順を決める。

#### M1-TC36 テスト集の内容の検査 (VC-1)
- 手順と期待結果:
  1. `tests/vcs-check/` に §11.1 の全ファイル (`README.md`、`vcs_check_v.v`、`vcs_check_sv.sv`、`vcs_check_warn.v`、`vcs_check_stop.v`、`vcs_check_nots_a.v`/`_b.v`、`vcs_check_inc/`、`vcs_check_kw.v`/`.sv`、`vcs_check_filelist/`、`provisional.txt`) がある。
  2. **網羅**: V-1〜V-41 (V-39 を含む) の各 ID が、§11.2 の割り振りどおりのファイルに 1 項目以上ある (`grep -ho 'V-[0-9]*' tests/vcs-check/* | sort -u` と §8 の一覧を比べる)。SV が要る項目 (V-2, V-5, V-6, V-9, V-16) は `vcs_check_sv.sv`。
  3. **行形式**: 実行ログの行が `VCSCHK <項目ID> <V-ID> | got=<…> | svsim=<…> | MATCH` または `DIFF` で、先頭に `VCSCHK-BEGIN file=<名前> version=1`、末尾に `VCSCHK-END total=<n> diff=<n>`。`total` が項目の行数と一致。
  4. `got` は 1 バイトずつ `%c` で出し、`len=<n>` がある (R-20)。`$sformat` (Verilog 版)/`$sformatf` (SV 版) を使う。
  5. 時刻が要る項目は 100 単位ずつずらしてある (項目ごとの開始時刻が互いに 100 以上離れている)。
  6. 各項目のコメントに条番号と M0/M1 の計画の箇所がある。
  7. `provisional.txt` の各行の値が、テスト集の各行の `svsim=` と一致 (スクリプトで突き合わせ)。値が M0 plan §11 と本計画 §8 の暫定と一致 (例: A-7 の `[ 42][   42][-0005]…`)。
  8. README: §11.1 の実行手順、`$stop` の 2 通りの方法 (`</dev/null` と `-ucli -do stop.tcl`) と、どちらで実行したかを返すこと、返してほしいもの (業務情報を含めない) が書かれている (R-19)。
  9. テスト集が Verilog-2005 の範囲 (V 版) で、Icarus で構文エラーにならない (TC37 の CI ログ)。
- 根拠: plan §11、VC-1。
- 実行: 静的検査 + スクリプト (S)。

#### M1-TC37 テスト集の CI 実行とユーザへの受け渡し (VC-1)
- 手順: (1) `icarus-golden` のジョブで V 版 (`vcs_check_v.v`、`vcs_check_kw.v`、`vcs_check_inc/`、`vcs_check_filelist/`、`vcs_check_nots_*`、`vcs_check_stop.v`) が Icarus で実行され、ログが成果物になっていることを `gh api` で確認する。(2) マネージャが README と一緒にユーザに渡す (U-7 の実行オプションはユーザ確認)。
- 期待結果: Icarus での実行がコンパイルエラーなく `VCSCHK-END` まで出る (`DIFF` の数は記録するだけで合否に使わない)。V-8 など既知の Icarus の差が `DIFF` に出ていることを確認し、test-report に一覧する。
- VCS の結果が届いた後 (M1 の受け入れの外): `DIFF` の項目ごとに、マネージャが「暫定を VCS に合わせるか、`--compat=vcs` に回すか」を決め、本計画 §8 の該当 TC の期待値を差し替える。
- 根拠: plan §9.4、§11.1、VC-1、U-7。
- 実行: 手動 (M) + CI (I)。

### 5.8 M1a — 設計集の基盤 (DT-1)

設計集の中身 (T9b) はこの計画では作らない。ここでは、設計集が §9.2 を満たすかの検査と、差分テストの基盤のテストを決める。

#### M1-TC38 設計集の目録と規則の検査 (DT-1)
- 手順と期待結果:
  1. `tests/designs/*/` が 30 本以上。各設計に `top.v` (と他の `.v`)、`meta.toml`、`expected.icarus.txt` (コミット済み)。VCD を比べる設計 (5 本以上) に `expected.vcd.icarus`。
  2. **必須の 5 本** (§9.2 の B-1 の設計): (1) automatic の再帰関数で、再帰呼び出しの前に評価した値を足す形 (**`f = a + f(n-1);` の形**。`return` は SV のキーワードなので使わない。Q-4 決定、T9b に指示済み)、(2) 同じ automatic タスク (`repeat (n) @(posedge clk)` と代入内遅延を含む) を 2 プロセスから同時に、(3) static タスクの `repeat` の回数と代入内遅延が呼び出しごとに別、(4) automatic タスクの中の `fork`/`join` を 2 プロセスから呼び、子が親の automatic 変数を読み書き (子どうしの同期は信号か名前付きイベント)、(5) `?:` の条件が X で両方の枝に関数呼び出し。`meta.toml` か先頭コメントで (1)〜(5) のどれかが分かる。
  3. **§9.2 のカバー一覧のチェックリスト**: §9.2 の列挙 (カウンタ、FIFO、…、`$random(seed)`、選ばれない枝の `$random`、plusargs、属性付きの RTL) の各項目について、それを含む設計名を test-report に表で書く。欠けがあれば T9b に戻す。
  4. **範囲の検査**: SV のキーワード・演算子を含まない (TC21 の規則 (a)〜(c) で検査)。「構文のみ」「未対応」の構文 (§1.3) を含まない。automatic 変数を `@`/`wait` で待たない (N-2)。`@(posedge a[i])` で `i` だけが変わる形 (V-41)、`@(式)` で同じ時刻の中で値がすぐ元に戻る形 (グリッチ、V-42)、`` `include`` の探索順に依存する形 (V-36) を含まない。
  5. **競合の禁止** (§9.2): 同じ時刻に同じ変数を複数のプロセスが読み書きしない。目視のレビューに加え、M1b で TC56 (fifo/reverse) で機械的に検査する。
  6. `meta.toml` の `known_diff` は `V-<番号>`・`PLAN:<節>`・`ICARUS:<種類>` の形 (M1-T26。`tests/designs/README.md`)。`known_diff` がある設計に `expected.svsim.txt` と差の理由がある。
- 根拠: plan §9.2、DT-1。
- 実行: 静的検査 + スクリプト (S)。

#### M1-TC39 `svsim-difftest` の単体テスト (DT-1)
- 入力と期待結果:
  | 機能 | 入力 | 期待結果 |
  |---|---|---|
  | 正規化 | Icarus の `VCD info: dumpfile x.vcd opened for output.`、`top.v:12: $finish called at 100 (1s)`、`… $stop called at …`、sv-sim の `$finish called at …` の行を含む出力 | これらの行だけが消え、他の行 (空行を含む) の順序と内容は不変 |
  | | 行末の空白、最終行の改行の有無 | 規則を T9a が決めて doc に書く (どちらでも決定的であること) |
  | 比較 | 1 行だけ違う 2 つの出力 | 不一致。最初に違う行番号と両方の行を報告 |
  | VCD の解析 | 識別子コードの付け方・ヘッダ・`$dumpvars` の書き方だけが違い、値の変化が同じ 2 つの VCD | 一致 |
  | | 同じ時刻に 0→1→0 のグリッチが片方にだけある (最終値は同じ) | 一致 (時刻ごとの最終値で比べる、§9.3) |
  | | 最終値が違う / 変化の時刻が違う / 信号が片方にない | 不一致 (信号の階層名と時刻を報告) |
  | | `b0011` と `b11` (先頭の 0 の省略) | 同じ値 |
  | | 実数 `r1.5` | 値として比べる |
  | `known_diff` | `known_diff = ["V-8"]` で `expected.svsim.txt` と一致 | 一致 (理由付き)。形 (`V-<番号>`・`PLAN:<節>`・`ICARUS:<種類>`) に合わない ID は設定の誤り (M1-T26) |
  | fifo/reverse の比較 | 2 つの出力が違う | 「競合の疑い」として報告 |
  | 設計集の列挙 | 名前の順 (バイト順) | 決定的 |
- 根拠: plan §9.3、DT-1。
- 実行: `cargo test -p svsim-difftest` / 自動 (U)。

#### M1-TC40 `icarus-golden` と `icarus-designs` (DT-1)
- 手順:
  1. `icarus-golden` (push/PR): 全設計の期待出力を作り直し、`git diff --exit-code tests/designs` が 0。成果物に期待出力。`expected.icarus.txt` の無い設計は「未作成」として成果物だけ作って通る (初回モード、§13.3 T9a)。
  2. `icarus-designs` (`workflow_dispatch`): `scripts/difftest/README.md` の手順どおり、`gh api -X POST repos/{owner}/{repo}/actions/workflows/ci.yml/dispatches -f ref=<branch> -f inputs[filter]=<名前>` で起動し、`GET …/actions/runs?event=workflow_dispatch` で run を見つけ、`GET …/runs/{id}/artifacts` → `…/artifacts/{id}/zip` で取得できる。**マネージャが 1 回成功させる** (DT-1)。
  3. 故意に構文エラーの設計を 1 本含めて `icarus-designs` を回すと、ジョブは落ちずに `iverilog` のエラーが成果物に入る。
- 期待結果: 上のとおり。README に GraphQL を使う `gh` のサブコマンドが出てこない。
- 根拠: plan §9.1, §9.4、DT-1、U-9。
- 実行: CI (I) + 手動 (M)。

### 5.9 M1b — 差分テストと意味論 (B-1 と支援項目)

#### M1-TC41 設計集の差分テスト (B-1)
- 手順: `cargo test -p svsim-cli --test diff_designs` (Icarus 不要)。
- 期待結果: 全設計 (30 本以上) で、正規化した sv-sim の標準出力が `expected.icarus.txt` と一致 (`known_diff` の設計は `expected.svsim.txt` と一致)。VCD を比べる設計 (5 本以上) で VCD も一致 (TC39 の規則)。必須の 5 本 (TC38) を含む。不一致の設計は、原因の段階 (sema/elab/mirgen/interp/systask) を T19 が特定して報告している。
- 根拠: plan §9.3、B-1。
- 実行: 自動 (D)。

#### M1-TC42 必須の 5 本の、規格から導いた期待値 (B-1)
Icarus の期待出力と独立に、規格と計画から期待値を決めておく (Icarus と sv-sim が同じ誤りをしても検出するため)。T9b の設計の値に合わせて数値を置き換えてよいが、**性質**は次のとおり。
- (1) 再帰 (Q-4 決定の形 `f = a + f(n-1);`): `function automatic integer f(input integer n); if (n <= 0) f = 0; else f = n + f(n - 1); endfunction` で `f(10) = 55`、`f(100) = 5050`。`n * f(n-1)` 形で `f(5) = 120`。呼び出しの後で `n` を読む形 (`f = f(n-1) + n`) でも同じ値 (automatic なので `n` は呼び出しごと)。
- (2) automatic タスクの並行呼び出し: `task automatic wait_n(input integer n, input integer id); begin repeat (n) @(posedge clk); $display("%0t %0d", $time, id); end endtask`、クロックの posedge が 5, 15, 25, …、`initial wait_n(3, 1); initial wait_n(1, 2);` → `5 2` の後に `25 1`。代入内遅延 `x = #3 y;` の右辺の値も呼び出しごとに別 (各呼び出しが自分の引数から作った値を表示する)。
- (3) static タスク: `task t(input integer n); begin repeat (n) #1; $display("%0t", $time); end endtask` を時刻 0 に `t(3)`、時刻 1 に `t(1)` (別プロセス) → `2` の後に `3`。引数 `n` は共有されるが (Verilog の意味論)、`repeat` は入口で回数を評価して呼び出しごとの一時値に持つ (§12.7.2 (記憶)、plan §5.4)。
- (4) fork in automatic task: `task automatic t(input integer base, output integer sum); integer a, b; begin fork begin #1 a = base + 1; end begin #2 b = base + 2; end join sum = a + b; end endtask` を 2 プロセスから `t(10, r1)`、`t(100, r2)` → 時刻 2 で `r1 = 23`、`r2 = 203`。
- (5) `?:` の条件 X と関数: `function [3:0] f1(input d); begin cnt = cnt + 1; f1 = 4'b1100; end endfunction` (`f2` は `4'b1010` を返し同様に数える)、`c = 1'bx; y = c ? f1(0) : f2(0);` → `y = 4'b1xx0`、`cnt` が 2 増える (両方を評価してビットごとに合成、§11.4.11 (記憶))。`c = 1` なら `y = 4'b1100` で `cnt` は 1 増える。
- 根拠: §13.4.2、§13.3.1、§9.3.2、§11.4.11、plan §5.4、§9.2。
- 実行: TC41 の一部として自動 (D)。値を `$display` で出す設計にしておけば、`expected.icarus.txt` を目視で上の値と照合する (M、1 回)。

#### M1-TC43 意味論の E2E (支援)
SV のソースを `svsim run` で実行し、規格から導いた期待出力と比べる小さなテスト群。`tests/` 以下 (例 `crates/svsim-cli/tests/e2e/`) に置く。Icarus との比較の対象外 (sv-sim 固有の順序規則に依存するもの E-37 を含むため)。各行の `→` の右が期待出力 (行)。`` `timescale 1ns/1ns`` を付ける。
| ID | 入力 (要旨) | 期待出力 | 根拠 |
|---|---|---|---|
| E-1 | `reg a=0, b=1; initial begin a <= b; b <= a; #1 $display("%b%b", a, b); end` | `10` | §10.4.2、§6.8 |
| E-2 | `initial begin a = 0; a <= 1; $display("%b", a); #0 $display("%b", a); #1 $display("%b", a); end` | `0` / `0` / `1` (`#0` の後もまだ NBA の前) | §4.5 |
| E-3 | `initial begin a = 0; a <= 1; $display("d=%b", a); $strobe("s=%b", a); end` | `d=0` / `s=1` | §21.2.2 |
| E-4 | `initial begin $monitor("%0t a=%b", $time, a); a = 0; #5 a = 1; a = 0; a = 1; #5 a = 1; #5 $finish; end` | `0 a=0` / `5 a=1` (時刻 10 は変化なし。時刻 15 は `$finish` で Postponed 無し **暫定 [V-22]**) | §21.2.3 |
| E-5 | `initial begin a = 1; b = #5 a; $display("%0t %b", $time, b); end initial #2 a = 0;` | `5 1` (右辺は時刻 0 の値) | §9.4.5 |
| E-6 | `initial begin a = 1; b <= #5 a; #2 a = 0; #4 $display("%b", b); end` | `1` | §9.4.5 |
| E-7 | `reg [3:0] v; reg [1:0] i; reg y; always @* y = v[i];` に v と i を別々の時刻に変える | `y` が毎回追従 (`$strobe` で確認) | §9.4.2.2 |
| E-8 | `always @* begin o = 4'b0; o[sel] = d; end`、`sel` だけを変える | `o` が追従 (左辺の添字の信号も感度に含む、R-27 (記憶)) | §9.4.2.2 |
| E-9 | `reg [1:0] m = 0; integer i; initial begin i = 0; m[i] <= 1'b1; i = 1; #1 $display("%b", m); end` | `01` (NBA の左辺の添字は予約時に評価) | §10.4.2 |
| E-10 | `repeat (1'bx) $display("x"); repeat (-1) …` | 何も出ない (X/Z と負は 0 回 (記憶、§12.7.2)) | §12.7.2 |
| E-11 | `case (2'bx0) 2'b00: $display("a"); 2'bx0: $display("b"); default: $display("c"); endcase` | `b` | §12.5 |
| E-12 | `if (1'bx) $display("t"); else $display("e");` | `e` | §12.4 |
| E-13 | `reg [7:0] v = 8'hff; reg [3:0] ix = 4'bx; $display("%b %b %b", v[ix], v[9], v[9:6]); v[ix] = 0; v[9] = 0; $display("%h", v);` | `x x xx11` / `ff` (範囲外・X の読み出しは X、書き込みは無視) | §11.5.1, §7.4.6 |
| E-14 | `$display("%b %b", 8'd5 / 8'd0, 8'd5 % 8'd0);` | `xxxxxxxx xxxxxxxx` | §11.4.3 |
| E-15 | `$display("%b", 8'h01 << 4'bx);` | `xxxxxxxx` | §11.4.10 |
| E-16 | `reg signed [7:0] s = -8; $display("%0d %0d", s >>> 1, s >> 1);` | `-4 124` | §11.4.10 |
| E-17 | `reg signed [3:0] s = -1; reg [7:0] u = 0, r; r = s + u; $display("%0d", r);` | `15` (式が符号なしなので `s` は 0 拡張、§11.8.2。plan v2.2 §4.3 手順 3、Q-5 決定) | §11.8.2 |
| E-18 | `integer i = 7, j = 2; real r; r = (i / j) + 2.0; $display("%f", r);` | `5.000000` (R-13) | §11.8.2 |
| E-19 | `integer k; k = 2.5; $display(k); k = -2.5; $display(k); $display("%0d", $rtoi(2.9));` | `3` / `-3` (表示の幅は書式なしの自動幅 **暫定 [V-23]**) / `2` | §6.12.1, §20.5 |
| E-20 | `reg c = 1'bx; $display("%b", c ? 4'b1100 : 4'b1010);` | `1xx0` | §11.4.11 |
| E-21 | `$display("%b %b %b %b", 1'b0 && 1'bx, 1'b1 \|\| 1'bx, 1'bx && 1'b0, 1'bx \|\| 1'b1);` | `0 1 0 1` | §11.4.7 |
| E-22 | `integer seed = 5, s0; reg en = 0; reg [31:0] d; s0 = seed; d = en ? $random(seed) : 0; if (0 && ($random(seed) & 1)) ; $display("%0d", seed == s0);` | `1` (選ばれない枝・短絡した右辺の `$random` は呼ばれない、N-3) | §11.4.11, §11.4.7 |
| E-23 | `event e; initial #1 -> e; initial begin @e $display("got %0t", $time); end` | `got 1` | §15.5 |
| E-24 | `initial begin wait (done) $display("w %0t", $time); end initial #3 done = 1;` / `done` が既に 1 なら即座に続く | `w 3` | §9.4.3 |
| E-25 | `reg a = 1; always @(a) $display("chg");` (他に何もしない) | 何も出ない (初期化子は変化事象を起こさない、R-26) **暫定 [V-27]** | §6.8 |
| E-26 | `wire w = a & b;` (ネット宣言の代入) で a, b を変える | `w` が追従 | §10.3.1 |
| E-27 | `wire w = 1'b1; initial $display("%b", w);` | `1` (§6.5 規則 1: 連続代入を先に開始。**sv-sim の順序規則のテスト**。Icarus との比較には使わない) | plan §6.5 |
| E-28 | `` `timescale 1ns/100ps`` で `#1.55 $display("%0t %0d %f", $realtime, $time, $realtime);` | 遅延は 1.6ns、`$time` は 2、`$realtime` は 1.6 **暫定 [V-31, V-32]** (`%t` の表示は TC70) | §3.14, §20.3 |
| E-29 | `$finish(0)` / `$finish` / `$finish(2)` | 0 は何も表示しない、1 と 2 は sv-sim 形式の 1 行 (`$finish called at <time> (<file>:<line>)`) | §20.2 |
| E-30 | `@(posedge a[i])` で `a[i]` が 0→1 | 起きる (`i` だけが変わる場合は V-41。ここでは試さない) | §9.4.2 |
| E-31 | `reg a = 1, b = 0; initial begin @(a + b) $display("hit %0t", $time); end initial begin #1 a = 0; b = 1; #1 a = 0; #1 $finish; end` | sv-sim の暫定: 時刻 1 では**起きない** (`a + b` は 1 → 0 → 1 とすぐ戻り、待つスレッドが走る時点では変化が無い。形 2 の既知の差)。時刻 2 の `a = 0` は `a` の値が変わらないので起きない。何も出ない。**既知の差 [V-42]** として記録 (Icarus/VCS は時刻 1 で起きる可能性がある。正しい実装 (オペランドの変化ごとに再評価) は M3。Q-10 決定)。設計集には入れない | plan §5.2 形 2 |
- 実行: `cargo test -p svsim-cli --test e2e_semantics` / 自動 (X)。

#### M1-TC44 sema とエラボの意味 (支援)
- 入力と期待結果:
  | 項目 | 入力 | 期待結果 |
  |---|---|---|
  | 前方参照 (R-5) | モジュールの末尾で定義した関数を上の `always` から呼ぶ、後で定義したモジュールをインスタンス化、下向きの階層名 | 通る |
  | | 宣言前の変数・パラメータの参照 | `SM` エラー |
  | 暗黙のネット (§6.10) | ポート接続と連続代入の左辺の未宣言の名前 | 1 ビットの `wire` (`` `default_nettype`` の型) |
  | | `` `default_nettype none`` の下で同じ | `SM` エラー |
  | | 暗黙に宣言した後で同じ名前を明示的に宣言 | `SM` エラー (再宣言) |
  | トップ (§23.3.1) | どこからもインスタンス化されない `b`、`a` | トップは `a`、`b` の順 (名前のバイト順)。`-top b` で `b` だけ |
  | パラメータ (§23.10.2) | `module m #(parameter A = 1, parameter B = A * 2)` を `#(.A(3))` で | `B = 6` (上書き後の値で既定値を評価) |
  | | `localparam` を上書き | `EL` (または `SM`) エラー |
  | 特殊化の共有 (R-3) | 同じパラメータ値のインスタンス 1 万個 | 特殊化 1 個、MIR の本体は 1 組 (`svsim mir --dump` で確認)。`inst_slots` の長さ = 1 万 × 信号数 |
  | | パラメータ値が 2 種類 | 特殊化 2 個 |
  | ポートコラプス (R-22) | 同じ幅のネットを接続 | 別の信号を作らない (`SignalInfo.aliases` に子の名前)。VCD に両方の名前が同じ識別子コードで出る |
  | | 子の側が `signed` | コラプスしてよく、子の本体は自分の型で読む (子で `$display("%0d", p)` が負の値を出す) |
  | ポート幅の不一致 (§23.3.3) | 入力ポート 8 ビットに 4 ビットの実引数、16 ビットの実引数 | 0 拡張 / 切り詰め + 警告 **暫定 [V-30]** |
  | 下向きの階層参照 | `tb.dut.cnt` の読み書き、`tb.dut.drive(1)` | 動く。存在しない名前は `EL` エラー |
  | 再帰的なインスタンス化 | `module m; m u(); endmodule` | `EL` エラーで停止 (燃料・深さの上限) |
  | timescale | 一部のモジュールにだけ `` `timescale`` | 警告 **暫定 [V-19]** (既定 1s/1s) |
  | 全体の精度 | 1ns/1ps と 1us/10ns のモジュール | 全体の精度は 1ps (最小) |
  | 多重ドライバ | 同じネットに `assign` 2 つ | `UN` (M2) |
- 根拠: plan §4.1, §4.5, §5.1, §5.6。
- 実行: `cargo test -p svsim-sema -p svsim-elab -p svsim-mirgen` + `svsim elab --dump-hier` / 自動 (U/X)。

#### M1-TC45 幅・符号のゴールド (B-2)
- 宣言: `reg [7:0] a, u8; reg [15:0] b; reg [3:0] c4; reg signed [7:0] sa; reg signed [3:0] sb; reg c; integer i, j; real r;`
- 入力と期待結果 (`ctx` の欄が「自己」なら自己決定、`←Wn` なら幅 n の左辺への代入。ノードの型は (幅, S=符号付き/U=符号なし)。4 値の変数だけなので全部 4 値):
  | # | 式 | ctx | 式全体の型 | 葉の変換 (Conv) | 根拠 |
  |---|---|---|---|---|---|
  | W1 | `a + b` | 自己 | (16, U) | `a`: Extend 8→16 (0 拡張) | §11.6.1 (`+` は max) |
  | W2 | `a + b` | ←W32 | (32, U) | `a`, `b` を 32 へ 0 拡張 | §11.6.1, §11.8.2 |
  | W3 | `sa + sb` | ←W16 (signed の左辺) | (16, S) | 両方を 16 へ符号拡張 | §11.8.1 |
  | W4 | `sa + a` | 自己 | (8, U) | (同じ幅なので拡張なし。符号なしとして扱う) | §11.8.1 |
  | W5 | `sb + a` | ←W16 | (16, U) | `sb` を 16 へ **0 拡張** (式が符号なしなので伝わってきた型で拡張。plan v2.2 §4.3 手順 3、Q-5 決定) | §11.8.2 |
  | W6 | `-a`、`~a` | 自己 | (8, U) | — | §11.6.1 |
  | W7 | `a == b` | 自己 | (1, U)。比較の中で `a` を 16 へ | | §11.6.1 |
  | W8 | `a == b` | ←W8 | 比較の結果 (1, U) を 8 へ 0 拡張。比較の中は 16 のまま (左辺の幅は比較の中に入らない) | | §11.6.1 |
  | W9 | `sa < sb` | 自己 | (1, U)。符号付き比較、`sb` を 8 へ符号拡張 | | §11.8.1 |
  | W10 | `sa < a` | 自己 | (1, U)。**符号なし比較** | | §11.8.1 |
  | W11 | `sa < 0` | 自己 | (1, U)。符号付き比較、32 ビット (`0` は 32 ビット符号付き) | | §5.7.1 |
  | W12 | `sa < 8'd0` | 自己 | (1, U)。符号なし比較 | | §11.8.1 |
  | W13 | `a && b`、`!a`、`&a` | 自己 | (1, U)。オペランドは自己決定 (拡張なし) | | §11.6.1 |
  | W14 | `a << sb`、`a ** sb`、`sa >>> c4` | ←W16 | (16, ·)。左は文脈決定 (16 へ)、右は自己決定 (拡張なし、符号なしとして解釈) | | §11.6.1, §11.4.10 |
  | W15 | `c ? a : b` | 自己 | (16, U)。`c` は自己決定 | | §11.6.1 |
  | W16 | `{a, sb}` | ←W32 | 連結は (12, U) の自己決定、全体を 32 へ 0 拡張。中の `sb` は拡張しない | | §11.6.1 |
  | W17 | `{2{a, c4}}` | 自己 | (24, U) | | §11.4.12.1 |
  | W18 | `{b, {0{a}}}` | 自己 | (16, U)。`{0{a}}` は幅 0 として無視 | | §11.4.12.1 (R-32) |
  | W19 | `{0{a}}` 単独、`{ {0{a}} }`、`{-1{a}}`、`{1'bx{a}}` | — | `SM` エラー | | 同上 |
  | W20 | `a + 1` | 自己 | (32, U) (`1` は 32 ビット符号付き、`a` が符号なし) | | §5.7.1, §11.8.1 |
  | W21 | `sa + 1` | 自己 | (32, S) | | 同上 |
  | W22 | `sa + 1'b1` | 自己 | (8, U) | | 同上 |
  | W23 | `a + 'hF` | 自己 | (32, U) (基数付きサイズなしは符号なし 32) | | §5.7.1 |
  | W24 | `$signed(a)`、`$unsigned(sa)` | 自己 | (8, S)、(8, U) | | §11.7 |
  | W25 | `i / j` | 自己 | (32, S) | | |
  | W26 | `(i / j) + 2.0` | 自己 | Real。`i / j` は (32, S) の整数除算を**自己決定で**評価してから `ToReal` | | §11.8.2 例外 (R-13) |
  | W27 | `(a + b) * 2.0` (a, b を 8 ビットにした版: `(a + u8) * 2.0`) | 自己 | Real。`a + u8` は (8, U) で評価 (桁あふれを捨てる) してから `ToReal` | | 同上 |
  | W28 | `a + u8 * 2.0` | 自己 | Real。`a` は (8, U) のまま `ToReal`、`u8 * 2.0` は Real | | 同上 |
  | W29 | `i = r` | ←integer | `RealToInt` (四捨五入、0 から遠い方) | | §6.12.1 |
  | W30 | `r = a` | ←real | `ToReal { signed: false }`。`r = sa` は `signed: true` | | §6.12.1 |
  | W31 | `u8 = a + a` / 9 ビットの左辺 / 32 ビット | ←W8/W9/W32 | 8 / 9 / 32 ビットで加算 (`a = 8'hff` なら `fe` / `1fe` / `000001fe`) | | §11.6.1 |
  | W32 | `u8 = (a + a) >> 1` / 9 ビットの左辺 | ←W8/W9 | (8, U) で `7f` / (9, U) で `0ff` (`a = 8'hff`) | | §11.6.1 |
  | W33 | `b = sa` / `b = sa + u8` | ←W16 | `sa` だけなら式は符号付きで符号拡張 → `ffff` (sa = -1) / 混在なら式は符号なしで 0 拡張 → `00ff` (sa = -1, u8 = 0) (Q-5 決定) | | §11.8.2 |
  | W34 | `b = {sa}` | ←W16 | 連結は符号なし → `00ff` (sa = -1) | | §11.4.12 |
- 混在 (2 値 × 4 値、M0 §3.5.1): M1 の Verilog の型はすべて 4 値なので、ソースからは作れない。**TC76 で typeck の単体テストとして検査する** (Q-6 決定)。
- 期待結果: 各ノードの (幅、符号、2/4 値) と挿入された `Conv` の列が表のとおり。値を書いた行 (W29〜W34) は、`svsim run` の E2E でも値を確かめる。
- 根拠: §11.6.1, §11.8.1, §11.8.2, §11.4.12.1、plan §4.3。
- 実行: `cargo test -p svsim-sema --test typeck_width` / 自動 (G)。

#### M1-TC46 X の意味を保つ下ろし方と `effects` (B-2、B-13、B-1)
- 入力と期待結果 (MIR の形は `svsim mir --dump`、値は `svsim run`):
  | 入力 | MIR の期待 | 値の期待 |
  |---|---|---|
  | `y = c ? a : b;` (副作用なし) | `Branch` を使わず、両方を評価して選択カーネル | `c = x` で a, b のビットごとの合成 |
  | `y = c ? f(a) : b;` (`f` は利用者関数) | `Branch { unknown: Some(_) }` | `c = 0/1` で片方だけ呼ぶ (関数の中のカウンタで確認)、`c = x` で両方呼んで合成 |
  | `y = c ? $random(s) : 0;` | `effects = true` なので `Branch` (N-3) | `c = 0` で `s` が変わらない |
  | `y = p && f(q);` | `Branch { unknown: Some(_) }` | `p = 0` → `f` を呼ばない、`p = 1` → 呼ぶ、`p = x` → 呼んで論理カーネル (`x && 0 = 0`) |
  | `y = p \|\| f(q);` | 同上 | `p = 1` → 呼ばない、`p = 0/x` → 呼ぶ |
  | `y = p && q;` (副作用なし) | `Branch` なし | `0 && x = 0`、`x && 1 = x` |
  | `if (c) …` | `Branch { unknown: None }` | `c = x/z` は else |
  | `TExpr.effects` | `$random`、`$value$plusargs` を含む式で真、`$time` だけなら偽 | (システム関数の表の `has_side_effects`) |
- 根拠: §11.4.7, §11.4.11, §12.4、plan §5.2 (R-8, N-3)。
- 実行: `cargo test -p svsim-mirgen --test body_lowering` + E2E / 自動 (G/X)。

#### M1-TC47 定数評価 (B-3)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | `parameter W = 8; parameter D = W * 2 - 1;` | `D = 15` (32 ビット符号付き) |
  | `parameter [3:0] P = 5'h1f;` | `4'hf` (切り詰め + 警告) |
  | `localparam L = $clog2(0), L1 = $clog2(1), L2 = $clog2(2), L3 = $clog2(3), L256 = $clog2(256), L257 = $clog2(257)` | `0, 0, 1, 2, 8, 9` (M0-TC36 と同じ。V-10 の `$clog2(0) = 0`) |
  | 範囲 `reg [W-1:0] r;` (W = 8) | 幅 8 |
  | 範囲に X: `reg [1'bx:0] r;` | `SM` エラー |
  | 定数関数 `function integer clog2f(input integer v); integer k; begin clog2f = 0; for (k = v - 1; k > 0; k = k >> 1) clog2f = clog2f + 1; end endfunction` / `parameter C = clog2f(1000);` | `10` |
  | 再帰の定数関数 `fact(10)` | `3628800` |
  | 再帰の深さが上限ちょうど (既定 256) | 成功 (2 MiB のスレッドで。CR-2) |
  | 深さ上限 + 1 | `SM` 診断 (panic・スタック溢れなし) |
  | 無限ループの定数関数 (`while (1)`) | 燃料で `SM` 診断 |
  | `svsim-logic` との照合 | 上の各値を `svsim-logic` 層 3 で同じ式を計算した値と比べる (性質テスト: ランダムな 2 項演算の定数式 1000 件で consteval と層 3 が一致) |
- 根拠: §13.4.3、§11.2.1 (定数式)、plan §4.2。
- 実行: `cargo test -p svsim-sema --test consteval` / 自動 (U/G/P)。

### 5.10 M1b — スケジューラ (B-4。モックの Backend と手で組んだ MIR)

モックの Backend は「スレッドごとに、行う操作の列 (store、schedule_nba、Delay、Wait、spawn、Done 等) を持ち、実行した順に (時刻、スレッド、操作) をトレースに書く」ものとする。期待値はトレースで書く。

#### M1-TC48 領域の順序 (§4.4, §4.5)
- 入力と期待結果:
  | 状況 | 期待するトレース |
  |---|---|
  | T1: `store a=1; schedule_nba b=1; Delay 0; (resume) read b; Done`、T2 (`b` の変化を待つ) | T1 の前半 → (Active 空) → Inactive の T1 → T1 が `b = 0` を読む → NBA で `b = 1` → T2 が起きる → Postponed |
  | 実行時に 0 になる遅延 `Delay { ticks: 0 }` (R-14) | Inactive に入る (Active の末尾ではない): 同じ時刻の Active の残りが先に全部走る |
  | NBA の反映で起きたスレッドが NBA を予約 | 同じ時刻で再び NBA の段 (Active → NBA → Active → NBA) |
  | Postponed | Active/Inactive/NBA がすべて空になってから 1 回だけ |
- 根拠: §4.5 (記憶)、plan §6.2。
- 実行: `cargo test -p svsim-runtime --test sched_regions` / 自動 (U)。

#### M1-TC49 NBA (§4.6、§9.4.5)
- 入力と期待結果:
  | 状況 | 期待結果 |
  |---|---|
  | 1 スレッドが同じ時刻に `b <= 1; b <= 2;` | 最終値 2 (予約順に反映、§4.6) |
  | 2 スレッドが別々の信号に NBA | 予約順に反映。反映が全部済んでから、起きたスレッドを実行 (一括、plan §6.2) |
  | 逆順モードで上の 2 つ | 最終値と反映の順は同じ。起きたスレッドの実行順だけが逆 |
  | `a <= #5 b` (代入内遅延) | 時刻 +5 のスロットの NBA 領域で反映。値は予約時の `b` |
  | 遅延 `u64::MAX` の NBA を時刻 1 で予約 | 予約されない。`RT` 警告 1 回。シミュレーションは他の事象で続き、正常終了 (N-14) |
  | 同じ値を NBA で書く | 変化なしなので待ち合わせは起きない |
- 根拠: §4.6、§9.4.5、plan §6.2, §6.3。
- 実行: 自動 (U)。

#### M1-TC50 実行順の規則と逆順モード (§6.5)
- 入力と期待結果:
  | 状況 | fifo | reverse |
  |---|---|---|
  | 時刻 0: 連続代入 C1, C2 と `initial` I1, I2 (`proc_insts` の順は C1, C2, I1, I2) | C1, C2, I1, I2 | I2, I1, C2, C1 |
  | 1 回の書き込みで、静的な感度の C (ProcInstId 小) と、動的な待ち W1, W2 (この順に登録) が起きる。書き込んだスレッドは直後に `Delay` | C, W1, W2 | **W2, W1, C** (N-4) |
  | A, B, C がこの順に `Delay 0` | A, B, C | C, B, A |
  | fork の子 K1, K2, K3 (ソースの順) | K1, K2, K3。親は全員の `Done` の後 | K3, K2, K1。親は全員の `Done` の後 |
  | 同じスレッドが既に Active にあるときに再び起こされる (静的な感度) | 二重に入らない (`queued`) | 同じ |
  | 同じ時刻の未来のスロットに A, B の順で `Delay 5` | A, B | B, A |
- **shuffle モード** (`--sched-order=shuffle:<seed>`、Q-11 決定で必須。plan §6.5 規則 7 の「同じ領域の中を決定的な乱数で並べ替える」):
  | 状況 | 期待結果 |
  |---|---|
  | 同じ seed で 2 回 | 実行順のトレースが同じ (決定的) |
  | 1 回の書き込みで起きる 8 スレッドを seed 1〜16 で | 実行順が全部 fifo と同じにはならない (少なくとも 1 つの seed で順が違う)。各 seed の順は 8 スレッドの順列 (欠け・重複なし) |
  | NBA の反映順、begin-end の中の順 | fifo と同じ (§4.6 は守る) |
  | `seed` の値の範囲 | `u64` の全範囲を受ける。`shuffle:` (値なし)・`shuffle:abc` は CLI のエラー (TC62) |
  | 乱数の状態 | スナップショットに含まれ、復元後の順が復元前の続きと同じ (TC64 と同じ考え方) |
- 根拠: §4.7 (同じ領域の順序は規定なし)、plan §6.5 規則 1〜7 (R-21, N-4)。
- 実行: `cargo test -p svsim-runtime --test sched_order` / 自動 (U)。

#### M1-TC51 待ち合わせ・エッジ・世代 (R-2、N-1、§9.4.2)
- 入力と期待結果:
  | 状況 | 期待結果 |
  |---|---|
  | `posedge` の待ちで、1 ビット信号を 0→1, 0→x, 0→z, x→1, z→1, 1→0, x→z, z→x, 1→1 | 0→1, 0→x, 0→z, x→1, z→1 で起きる。それ以外では起きない (M0 V-12、§9.4.2) |
  | `negedge` | 1→0, 1→x, 1→z, x→0, z→0 で起きる |
  | 多ビット信号の `posedge` (`4'b0010` → `4'b0011`) | LSB の遷移で判定 → 起きる。`4'b0001` → `4'b1001` は起きない |
  | Any の待ち (`@(a)`) で同じ値を書く | 起きない |
  | `@(a or b)` のスレッドが `a` で起きる | `gens[th]` が 1 増え、`b` のリストの登録は無効になる。続けて `b` が変わっても起きない (再登録するまで) |
  | **N-1**: fork の子 T が `@(a or b)` で待つ → `a` で起きて `Done` → 次の fork の子が同じ ID を再利用して `@(c)` で待つ → `b` が変わる | 新しいスレッドは**起きない**。その後 `c` が変わると起きる |
  | **R-2**: `always @(a or b)` で `a` だけが 10^5 回変化 (`b` は不変) | `b` の `WaitList.entries.len()` が常に `2 × 有効数 + 8` 以下 (有効数 1 なので 10 以下)。詰め直しの後も登録順が保たれる |
  | 世代の型 | `u64` で、ID の枠ごとに単調増加 (スレッドの `Done` でも増える) |
- 根拠: §9.4.2、plan §6.3 (R-2, N-1)。
- 実行: `cargo test -p svsim-runtime --test sched_wait` / 自動 (U)。検査用に `SchedState` の読み出し口 (`#[doc(hidden)]` または crate 内テスト) が要る。

#### M1-TC52 スレッド・fork・フレーム (B-1、N-6、N-12)
- 入力と期待結果:
  | 状況 | 期待結果 |
  |---|---|
  | `spawn` 3 回 → 子が順に `Done` | 親の `join_pending` が 3 → 0、最後の子の `Done` で親が Active の末尾へ |
  | 子 0 個の fork (`fork join`) (N-6) | `Suspend::Join` を返した時点で `join_pending == 0` なので即座に Active の末尾へ。止まらない |
  | `initial` のスレッドが `Halt` | `proc_threads` がその枠で `None`。ID は `free_threads` に戻り、次の `spawn` が LIFO で再利用 |
  | `alloc_frame` → `release_frame` → 同じ `class` で `alloc_frame` | 同じ `FrameRef` が返る (LIFO)。別の `class` では再利用しない |
  | 再利用したフレーム | ヘッダの後、autos は初期値 (4 値は X)、temps は 0 (N-6) |
  | 子が親のフレームを参照 | `spawn` で親のフレームの `refs` が 1 増え、子の `Done` で 1 減る。`env(f, 1)` が親のフレーム、`env(f, 2)` がさらに外側 |
  | 同じ操作の列を 2 回実行 | `FrameRef` の値の列、`ThreadId` の列、`content_hash` が同じ |
  | `--max-frame-words` を超える確保 | `RT` エラー (`FrameError` → `RuntimeError`)、終了コード 3 |
  | `push_call` で深さがちょうど `--max-call-depth` になる / 上限 + 1 になる | `Ok` / `Err` (Q-7 決定: 上限ちょうどまで許す) |
- 根拠: plan §5.4, §6.2, §6.3。
- 実行: `cargo test -p svsim-runtime --test sched_threads` / 自動 (U)。

#### M1-TC53 Postponed: `$strobe`・`$monitor`・書き込みの禁止 (§21.2.2, §21.2.3、N-7)
- 入力と期待結果:
  | 状況 | 期待結果 |
  |---|---|
  | 同じ時刻に `$strobe` を 2 回 (S1, S2) | Postponed で S1, S2 の順に `run_func`。値は Postponed の時点の値 |
  | `$monitor` を時刻 0 に呼ぶ | 時刻 0 の Postponed で必ず 1 回表示 |
  | 同じスロットで引数が 3 回変わる | 表示は 1 回 (最終値) **暫定 [V-28]** |
  | `$time` だけが変わる (`compare = false` の引数) | 表示しない (N-20) |
  | `$monitoroff` の後の変化 | 表示しない。`$monitoron` で、そのスロットの Postponed で値が変わっていなくても 1 回表示 (記憶、§21.2.3) **暫定 [V-28]** |
  | `$monitor` を 2 回呼ぶ | 後の呼び出しで置き換わる (前の引数の変化では表示しない) |
  | Postponed で合成関数から呼んだ利用者関数が信号に書く | `RT` エラー、値は書かれない |
  | 同、`SubrStatic` に書く | 値は書かれ、待ち合わせ・静的な感度は起きない |
  | 同、`schedule_nba`/`trigger` | `RT` エラー (予約・起動しない) |
  | 同、`$finish` | `FuncOutcome::Finish`。そのスロットの残りの Postponed を実行せずに終了 |
- 根拠: §21.2.2, §21.2.3、§4.4.2.9 (記憶)、plan §6.2, §6.4 (N-7)。
- 実行: `cargo test -p svsim-runtime --test sched_postponed` / 自動 (U)。

#### M1-TC54 `$finish` と `$stop` (§20.2、V-22、V-24)
- 入力と期待結果: (1) 時刻 10 で `$strobe` を予約してから `$finish` → strobe は表示されない **暫定 [V-22]**。終了時刻 10、終了コード 0。(2) `$finish` の後の Active の残り (同じ時刻の他のスレッド) も実行しない。(3) `$stop` → 停止の旨を表示して終了コード 0 **暫定 [V-24]**。(4) 事象が無くなって終わる → 終了コード 0。
- 根拠: §20.2、plan §6.2, §6.4, §7.2。
- 実行: 自動 (U/X)。

#### M1-TC55 デルタ・燃料 (N-14)
- 入力と期待結果:
  | 状況 | 期待結果 |
  |---|---|
  | 同じ時刻で NBA → Active を N 回繰り返す設計を `--max-delta N` で | 正常に進む (Q-7 決定: 上限ちょうどまで許す) |
  | 同じ設計を `--max-delta N-1` で | `RT` エラー、終了コード 3 |
  | `always @(a) a <= ~a;` 相当の 0 遅延の発振 | `--max-delta` (既定 10^6) で `RT` エラー (止まる)。メッセージに時刻 |
  | `always #0 x = ~x;` (Inactive の繰り返し) | 同上 (Inactive の移し替えもデルタに数える) |
  | 時刻が進むとデルタの数は 0 に戻る | 時刻ごとに N 回までは何時刻でも続く |
  | 燃料 (命令数) が尽きる | `RT` エラー、終了コード 3。同じ燃料なら同じ時刻・同じ位置で止まる (CR-5) |
- 根拠: plan §6.6 (N-14)。
- 実行: 自動 (U/X)。

### 5.11 M1b — 決定性・コーパス・CLI・その他

#### M1-TC56 決定性 (B-5)
- 手順と期待結果:
  1. 全設計を 2 回実行 → 標準出力がバイト単位で同じ。終了時の `WordArena`・`FrameArena` の `content_hash` が同じ (テスト用の出力口で取る)。
  2. `--jobs 1` と `--jobs 4` → 標準出力・診断・`content_hash` が同じ。
  3. **全設計で `--sched-order=fifo`、`reverse`、`shuffle:<seed>` (seed は 1, 2, 3, 0xdeadbeef の 4 個以上。固定してテストに書く) の正規化した出力がすべて同じ** (VCD を比べる設計では VCD も。Q-11 決定)。違う設計は T19 が「設計の競合か sv-sim の誤りか」を切り分けて報告している。
  4. VCD のヘッダの `$date` が固定 (2 回の VCD がバイト単位で同じ)。
  5. `HashMap` の反復順に依存しないこと: `RUST_HASH_SEED` 相当が無いので、同じテストを別プロセスで 2 回実行して比べる (1 と同じ)。
- 根拠: plan §2.3, §6.5, §9.3、B-5、CLAUDE.md §2 (決定性)。
- 実行: `cargo test -p svsim-cli --test diff_designs` (fifo / reverse / shuffle の各 seed) + `--test determinism` / 自動 (R)。

#### M1-TC57 逆順モードが競合を検出できること (B-5 の検査の有効性)
- 入力: 故意に競合のある設計 (設計集には入れない。テストの中に置く。ブロッキング代入のシフトレジスタ):
  ```
  reg clk = 0, in = 0, a = 0, b = 0;
  always @(posedge clk) a = in;
  always @(posedge clk) b = a;
  initial begin
    in = 1; #1 clk = 1; #1 $display("%b%b", a, b); clk = 0; in = 0;
            #1 clk = 1; #1 $display("%b%b", a, b); clk = 0; in = 1;
            #1 clk = 1; #1 $display("%b%b", a, b); $finish;
  end
  ```
- 期待結果 (plan §6.5 の規則から手で追った値):
  - fifo: `11` / `00` / `11` (毎回 1 個目の `always` が先)。
  - reverse: `11` / **`01`** / `11`。時刻 0 に `always` が逆順に登録されるので、**1 回目のエッジでは 2 回の逆転が打ち消し合って fifo と同じ順**になり、登録順が入れ替わった 2 回目のエッジで初めて差が出る (Q-11。このため shuffle を必須にした)。
  - **2 行目が違う**ことを確認する (逆順モードが競合を検出できることの E2E 版。N-4)。
  - shuffle: seed 1〜16 のうち少なくとも 1 つで出力が fifo と違う (どの seed で違ったかを記録し、その seed をテストに固定する)。**1 回目のエッジだけで決まる競合** (下の変形) も、seed 1〜16 のうち少なくとも 1 つで検出できる (reverse では検出できない、Q-11)。
    変形: 同じ 2 つの `always` で、`initial begin in = 1; #1 clk = 1; #1 $display("%b%b", a, b); $finish; end` (エッジ 1 回) → fifo と reverse は `11`、shuffle で `a2` が先になる seed では `10`。
  - 競合のない版 (`a <= in; b <= a;`) では fifo・reverse・全 seed の shuffle で `10` / `01` / `10`。
- 根拠: plan §6.5 規則 1, 2, 7。
- 実行: `cargo test -p svsim-cli --test sched_reverse` / 自動 (R)。

#### M1-TC58 コーパスの Elaborate/Simulate と `:assert:` (B-6)
- 手順: `cargo corpus run sv-tests --out /tmp/m1b-r1` (全段階の runner あり)。
- 期待結果:
  1. 全 1028 件で panic 0 (全段階)。スタック溢れでプロセスが落ちない (runner が最後まで走り `summary.json` ができる)。
  2. test-report に: 最終判定の件数、段階判定 (Preprocess〜Simulate) の件数と合格率、`Unsupported` の機能別の件数、`EarlyFail` の一覧。目標なし。
  3. M1a の Preprocess/Parse の段階判定の件数が、M1a の受け入れ時 (TC20, TC22) から悪化していない (悪化があれば理由を記録)。
  4. `:assert:` の評価器の単体テスト: `True`/`False`、整数、`== != < <= > >=`、`and`/`or`/`not`、括弧を受ける (例 `:assert: (1 == 1 and not False)` → 真、`:assert: ((2 < 1) or (3 >= 3))` → 真、`:assert: (0)` → 偽)。それ以外 (`:assert: (x.y)`、文字列、関数呼び出し) は `Fail { category: "assert-unparsable" }`。`eval` を使わない (静的検査: Python の呼び出しが無い)。出力に `:assert:` の行が 1 つも無い Simulate のケースの扱いは T18 の doc どおり (記録)。
- 根拠: plan §8.1, §8.4、B-6。
- 実行: 自動 (C/U)。

#### M1-TC59 ivtest の計測 (B-6)
- 手順: `cargo corpus fetch ivtest && cargo corpus run ivtest --out /tmp/iv`。
- 期待結果: マニフェストの `rev` が `dfeee909ed9f20b4870dd93423156c0170c0e1ff`、`sparse = ["ivtest/"]`、`license` が `ivtest/COPYING` を確認した値。アダプタの単体テスト: `regress-vlg.list` の行 `<名前> normal <dir> [<gold>]` → `target = Simulate`、`CE` → `should_fail`・`target = Elaborate`、`CO` → `target = Elaborate`、`RE` → `should_fail`・`target = Simulate`、`-g2005-sv` 等の追加引数 → `Skipped`、注釈行・空行は無視。件数 (`normal` 約 1456、`CE` 約 218) を記録。全件で panic 0。Compare は `NotImplemented`。
- 根拠: plan §8.5、Q-4。
- 実行: 自動 (C/U)。

#### M1-TC60 「構文のみ」「未対応」の `UN` 診断 (B-7)
- 入力 (各 1 件以上、小さなモジュール。`svsim elab` で実行): `wand`/`wor`/`tri0`/`tri1`/`trireg`/`supply0`/`supply1`/`triand`/`trior`/`uwire` の各ネット型、強度付きの宣言、ネット遅延、遅延付きの `assign #5`、インスタンスの配列、`defparam`、`generate` (ループと条件)、`genvar`、ゲート (`and`/`nand`/`buf`/…)、手続きの `assign`/`deassign`/`force`/`release`、`disable`、ノンブロッキングの代入内イベント制御 `a <= @(posedge c) b;` (N-11)、`a = repeat (2) @(posedge c) b;`、`inout` ポート、同じネットへの 2 つのドライバ、上向きの階層参照、automatic 変数のイベント待ち (`@(x)`・`wait (x)`・`@*` の対象、N-2)、未対応のシステムタスク (`$fopen`、`$fdisplay`、`$sformatf` 等)、`join_any`/`join_none` (SV キーワードなのでパーサの `UN` で可)。
- 期待結果: 各入力で、最初のエラー診断が `UN` コード、メッセージに回す先のマイルストーン (M2/M3/M7) が書かれている。panic なし。終了コード 1。コーパスの段階の結果が `Unsupported { feature }` になる (sv-tests の該当ケースで確認)。
- 根拠: plan §1.3, §4.4, §5.6、B-7。
- 実行: `cargo test -p svsim-sema --test unsupported` / `svsim-cli` / 自動 (U/X)。

#### M1-TC61 sema の診断 (B-7 の支援)
- 入力と期待結果 (すべて `SM`、終了コード 1):
  | 入力 | 根拠 |
  |---|---|
  | 関数の中の `#1`、`@(…)`、`wait`、関数からのタスク呼び出し | §13.4 |
  | 手続きの中でネットに代入 (`wire w; initial w = 1;`) | §10.4 (sv-tests `10.3--proc-assignment--bad` と同類) |
  | 連続代入の左辺が変数 (`reg r; assign r = 1;`) | §10.3 |
  | automatic 変数を NBA の左辺、`$strobe`/`$monitor` の引数に使う | plan §4.4 (R-17、記憶) |
  | 変数の宣言前の参照、同じスコープの再宣言 | plan §4.1 |
  | 書式と引数の数・種類の不一致 (`$display("%d %d", a)`) | plan §6.4 (警告かエラーかは T11 の判断、診断が出ること) |
  | リテラル幅 > `MAX_WIDTH` (2^24) | `SM` エラー (持ち越し作業) |
  | サイズ付きリテラルの切り詰め (`4'hff`) | 警告 **暫定 [V-18]**。`4'o17`・`8'h0ff` は警告なし |
  | サイズなしリテラルが 32 ビット超 (`'h1_0000_0000`) | 警告 **暫定 [V-11]** |
  | real のビット選択、real のエッジ (`@(posedge r)`) | `SM` (sv-tests `6.12--real_bit_select*`、`6.12--real_edge`) |
- 根拠: 上の各条。
- 実行: 自動 (U)。

#### M1-TC62 CLI のオプションと filelist (B-8)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | `-f a.f` (中で `-f sub/b.f`) | 入れ子を読む。`-f` の中の相対パスはカレントディレクトリ基準 **暫定 [V-39]** |
  | `-F a.f` (中で `x.v`、`+incdir+inc`) | filelist のディレクトリ基準 **暫定 [V-39]** |
  | filelist の `//`、`/* */` (複数行)、`#` の行 | 注釈 (`#` は **暫定 [V-39]**) |
  | `$HOME/x.v`、`${SRC}/y.v` | 展開する。未定義の変数 → `DR` エラー、**終了コード 1** (Q-8 決定) |
  | filelist の自己参照 (`-f a.f` の中に `-f a.f`) | `DR` エラーで止まる (無限ループしない) |
  | `+incdir+a+b`、`+define+X=1+Y` | TC12、TC8 と同じ効果 |
  | `-y lib +libext+.v+.sv` と未定義のモジュール `foo` | `lib/foo.v` を読む。`-v lib.v` は中のモジュールを必要なときだけ使う |
  | `-top t` (`--top t`)、存在しない名前 | `t` だけがトップ / `EL` エラー |
  | `-timescale=1ns/1ps` | `` `timescale`` の無いモジュールに効く |
  | `-sverilog` | `.v` も 1800-2023 の表 |
  | `-l log.txt` | 標準出力と同じ内容がファイルにも |
  | `-full64 -debug_access+all -kdb -lca` | 警告して無視、実行は続く |
  | 未知のオプション `--bogus` | エラー、終了コード 2 |
  | 存在しない入力ファイル | `DR` エラー、終了コード 2 |
  | `+foo +bar=5` (plusargs) | `$test$plusargs("foo")` → 1、`$test$plusargs("baz")` → 0、`$value$plusargs("bar=%d", v)` → 1 で `v = 5`、`%h`/`%s` も、無いときは 0 で `v` 不変 |
  | `--sched-order reverse` / `--sched-order=reverse` / `--sched-order=shuffle:42` / 不正値 (`bogus`、`shuffle:`、`shuffle:abc`) | 受ける / 受ける / 受ける / 終了コード 2 |
  | `--max-errors 3` | TC29 |
  | `--vcd out.vcd` | `$dumpvars` の無い設計でも全信号の VCD |
  | `--diag-format json` | 診断が JSON (M0 Q-13 の形式) |
- 根拠: plan §7.1 (R-18)、B-8。
- 実行: `cargo test -p svsim-cli --test cli_options` / 自動 (X)。

#### M1-TC63 終了コード (B-8、§7.2)
- 期待結果: 0 = `$finish`/`$finish(2)`/事象が無くなった/`$stop` (暫定 V-24)、1 = `PP`/`SY`/`SM`/`EL` のエラー (と `UN`)、filelist の未定義の環境変数 (`DR`、Q-8 決定)、2 = オプションの誤り・入力ファイルが無い、3 = 燃料切れ・デルタの上限・再帰の上限・フレームの上限。`$finish(n)` の `n` は終了コードに影響しない。警告だけなら 0。**どの入力でも 101 (panic) にならない** (CR-7)。
- 根拠: plan §7.2。
- 実行: 自動 (X)。

#### M1-TC64 スナップショット (B-9)
- 手順: 設計集のうち 5 本 (fork/join と automatic タスクを含むもの 2 本以上、TC38 の (2) と (4) を推奨) について、`run_until(T)` (T は途中の時刻、fork の子が生きている時刻を 1 つ以上含む) → `snapshot` → `run` で最後まで (出力 O1)。別の `Simulation` を作り `restore` → `run` (出力 O2)。
- 期待結果: O1 の時刻 T 以降の部分と O2 が一致。`restore` 直後の `content_hash` (2 つのアリーナ) と `snapshot` 時の値が一致。同じスナップショットから 2 回再実行しても同じ。VCD は比べない (R-25)。
- 根拠: plan §6.2, §2.5 (M4)、B-9。
- 実行: `cargo test -p svsim-cli --test snapshot` / 自動 (R)。

#### M1-TC65 VCS 確認用 V 版を sv-sim で (B-10)
- 手順: `svsim run tests/vcs-check/vcs_check_v.v` (と `vcs_check_kw.v`、`vcs_check_inc/`、`vcs_check_filelist/`、`vcs_check_nots_*`、`vcs_check_stop.v` を README の手順の sv-sim 版で)。
- 期待結果: 全 `VCSCHK` 行が `MATCH`、`VCSCHK-END … diff=0`。`provisional.txt` と出力の `svsim=` が一致 (TC36 の 7)。`vcs_check_stop.v` は終了コード 0 (V-24 暫定)。
- 根拠: plan §11.1、B-10。
- 実行: 自動 (X)。

#### M1-TC66 実行の性能 (B-11)
- 入力: 32 ビットのカウンタ、`always #5 clk = ~clk;`、`always @(posedge clk) cnt <= cnt + 1;`、100 万サイクルで `$display(cnt); $finish;`。
- 期待結果: release で 10 秒以内 (3 回の中央値を記録)。出力は `1000000` (または設計どおりの値)。可能なら `icarus-designs` で同じ設計の Icarus の時間も記録して比を残す (任意)。
- 根拠: plan §2.6、B-11。
- 実行: `#[ignore]` のテスト / CI / 自動 (B)。

#### M1-TC67 頑健性 (B-12)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | automatic の再帰 深さ 9000 (TC42 (1) の形) | 正常終了、正しい値 (`f(9000) = 40504500`)。cargo test の既定のスレッド (2 MiB) の中で `Simulation::run` を呼んでも落ちない (R-7) |
  | 深さ 10001 以上 (例 20000、10^6) | `RT` エラー、終了コード 3、プロセスが落ちない |
  | 深さがちょうど `--max-call-depth` (既定 10000) / 上限 + 1 | 正常終了 / `RT` エラー・終了コード 3 (Q-7 決定)。深さの数え方 (プロセス本体の活性化を含むか) は T15b の doc に従い、その数え方で境界の両側を試す。小さな上限 (`--max-call-depth 50`) でも同じ境界を確かめる |
  | static 関数の再帰 (深さ 100) | 落ちない (値は Verilog の共有の意味論。値は検査しない) |
  | `--max-frame-words 1000` で、大きな automatic 関数を 100 段 | `RT` エラー |
  | `reg [7:0] m [0:2**31]` (配置が `WordOffset` (u32 ワード) を溢れる) | `EL` 診断、panic なし |
  | `reg m [0:2**26]` (1 ビット要素、128 倍の配置) | 溢れるなら `EL`、溢れないなら実行できる (記録) |
  | 読み込み前の大きさの検査関数に 4 GiB + 1 を与える | `DR` 診断 (ファイルは作らない。関数の単体テスト) |
  | 4 GiB ちょうど、4 GiB − 1 | 上限の定義どおり (T7 の doc) |
- 根拠: plan §5.3, §5.4, §7.1 (R-7, R-24)、B-12。
- 実行: 自動 (U/X)。

#### M1-TC68 MIR の検証器 (B-13)
- 手順と期待結果:
  1. 設計集の全設計と、sv-tests の Elaborate が通った全ケースの MIR に検証器を走らせて、エラー 0。
  2. **否定テスト**: 規則ごとに、規則に反する MIR を手で組んで、検証器が拒否する: 型・幅の不一致、範囲外のブロック/一時値/スロット、関数の本体に `Delay`、`SysArgs` の本体に信号への `Store` (`SubrStatic` 以外)・`ScheduleNba`・`Trigger`・`Strobe`・`Monitor`、`AutoPlace.up` が env の段数を超える、`Call` の引数の数・型の不一致、`WaitStatic` が `Initial` の本体、`Return` が `Proc` の本体、`Halt` が `Func` の本体、`Fork.children` の子が `ForkChild` でない・`parent` が違う (N-13)。各 1 件以上。
  3. `sens` が空の `WaitEvent` (`wait (0)`) は検証器のエラーではなく mirgen の警告 (N-2)。
- 根拠: plan §5.7、B-13。
- 実行: `cargo test -p svsim-mir --test verify` + T14c のテスト / 自動 (U)。

#### M1-TC69 表示の書式 (支援。V-7, V-20, V-23, V-26, V-33, V-34)
- 入力と期待結果 (C の `printf` と同じ部分は Python の `%` で計算した値):
  | 入力 | 期待出力 |
  |---|---|
  | `$display("%f %e %g", 1e20, 1e20, 1e20)` | `100000000000000000000.000000 1.000000e+20 1e+20` |
  | 0.1 | `0.100000 1.000000e-01 0.1` |
  | -0.0 | `-0.000000 -0.000000e+00 -0` **暫定 [V-26]** |
  | 1.0/3 | `0.333333 3.333333e-01 0.333333` |
  | 1e-7 | `0.000000 1.000000e-07 1e-07` |
  | 123456789.0 | `123456789.000000 1.234568e+08 1.23457e+08` |
  | `%10.3f` / `%-10.3f` of 3.14159 | `     3.142` / `3.142     ` |
  | `%.3e` of 12345.678、`%10.2e` of -1.5 | `1.235e+04`、` -1.50e+00` |
  | `%g` of 100000.0 / 1000000.0 / 1e-4 / 1e-5 | `100000` / `1e+06` / `0.0001` / `1e-05` |
  | `%d` (8'd5)、`%0d`、`%5d`、`%05d` (-5、8 ビット符号付き)、`%h` (8'h5)、`%b` (4'b0101)、`%o` (6'o7) | `  5`、`5`、`    5`、`-0005` **[V-7]**、`05`、`0101`、`07` |
  | `$display(5)`、`$display(8'd5)`、`$displayh(8'd5)`、`$display("a", 1'bx)` | 書式なしは 10 進の自動幅 (`         5` (幅 11)、`  5`)、`05`、`ax` **暫定 [V-23]** |
  | 書式なしの実数 `$display(1.5)` | `1.5` (`%g` 相当) **暫定 [V-26]** |
  | `%d` に実数 (`$display("%d", 2.7)`) | 整数に丸めて `3` (幅は T16 の決定) **暫定 [V-26]** |
  | `%s` of `reg [8*4:1] s = "ab"` | `  ab` (先頭の 0 のバイトは空白) **暫定 [V-34]** |
  | `%c` of `8'h41`、`%c` of `16'h4142` | `A`、`B` (下位 8 ビット) **暫定 [V-34]** |
  | `%m` (名前付きブロック `top.u1.blk`、タスクの中 `top.u1.t`、関数の中) | `top.u1.blk`、`top.u1.t` **暫定 [V-33]** |
  | `%t` (`$timeformat` なし、精度 1ps の設計で時刻 10ns) | 単位 = 全体の精度 (ps)、小数 0 桁、幅 20 → `               10000` **暫定 [V-20]** |
  | `$timeformat(-9, 2, " ns", 10)` の後の `%t` (10ns) | `  10.00 ns` |
  | `%%`、`\n`、`\t`、`\\`、`\"`、`\101` | `%`、改行、タブ、`\`、`"`、`A` |
  | `$write` | 改行なし |
- 根拠: §21.2.1、§20.4.2、plan §6.4、M0 §3.9。
- 実行: `cargo test -p svsim-runtime --test systask_format` / 自動 (G)。

#### M1-TC70 時間と timescale (支援。V-19, V-31, V-32)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | `` `timescale 1ns/100ps`` で `#1.55` | 1.6ns (精度に丸め、四捨五入) **暫定 [V-31]** |
  | 同、`#1.54` | 1.5ns |
  | 同、時刻 1.6ns で `$time`、`$stime`、`$realtime` | `2`、`2`、`1.6` **暫定 [V-32]** |
  | 1ns/1ps のモジュール A と 10ns/1ns のモジュール B で各 `#1` | A は 1000 刻み、B は 10000 刻み (全体の精度 1ps) |
  | `#(1'bx)` | 0 (**暫定 [V-31]**) |
  | `#(-1)` (32 ビット符号付き) | 符号なしとして巨大な遅延 → 事象は起きない (`now + ticks` の溢れの扱い、N-14) **暫定 [V-31]** |
  | `` `timescale`` なし | 1s/1s **暫定 [V-19]** |
  | `$printtimescale` | 単位と精度を表示 (書式は §20.4.1 (記憶)。T16 の形式を記録) |
- 根拠: §3.14、§20.3、§22.7、plan §6.1。
- 実行: 自動 (U/X)。

#### M1-TC71 `$random` (支援。V-21)
- 期待結果: (1) `$random(seed)` の seed は inout で、呼ぶたびに更新される。(2) seed = 0, 1, -1 から 5 個ずつの系列が、Annex N のアルゴリズムの値と一致する。**期待値は Icarus の期待出力 (設計集の `$random(seed)` の設計) から取る** (Annex N のコードの値を記憶から書かない)。**暫定 [V-21]**。(3) seed なしの `$random` の系列が実行ごとに同じ (決定性)、内部の seed はアリーナの隠し変数 (スナップショットで復元される、TC64)。(4) Icarus・Verilator のソースを写していないこと (コードレビュー)。
- 根拠: §20.15.1、Annex N、plan §6.4。
- 実行: 自動 (D/X)。

#### M1-TC72 `$readmemh`/`$readmemb` (支援。V-35)
- 入力と期待結果:
  | 入力ファイル | 期待結果 |
  |---|---|
  | `// c` / `0a 0B` / `/* c */ @4 ff` / `1_0` | `m[0]=0a, m[1]=0b, m[4]=ff, m[5]=10` (注釈・`@アドレス`・`_`) |
  | `x z 1x` (8 ビット要素) | `xx`、`zz`、`1x` |
  | `$readmemb` で `1010_0101` | `a5` |
  | 開始・終了アドレス `($readmemh("f", m, 2, 5))` | 2〜5 だけ |
  | データが範囲より少ない | 足りない要素は不変 + 警告 **暫定 [V-35]** |
  | アドレスが範囲外 (`@100`) | 警告して無視 **暫定 [V-35]** |
  | ファイルが無い | **警告**を出し、メモリは変更しない。シミュレーションは続き、他に誤りが無ければ終了コード 0 (Q-8 決定) |
- 根拠: §21.4、plan §6.4。
- 実行: 自動 (U/X)。

#### M1-TC73 VCD (支援。B-1 の VCD の比較)
- 入力と期待結果:
  | 入力 | 期待結果 |
  |---|---|
  | `$dumpfile("a.vcd"); $dumpvars;` | ヘッダに `$version sv-sim …`、`$timescale` (全体の精度)、`$scope module top` … `$upscope`、`$enddefinitions`、`$dumpvars` の初期値 (4 値の変数は `x`) |
  | 変数の種類 | `wire`/`reg`/`integer`/`real`/`event`/`time` の `$var` |
  | 識別子コード | 信号の番号から決定的 (2 回の実行で同じ) |
  | ポートコラプスした信号 | 親と子のスコープに同じ識別子コードで 2 つの `$var` |
  | 同じ時刻に 0→1→0 | その時刻の値の変化を出さない (最終値が前と同じ) |
  | 1 ビット / ベクタ / 実数 | `1!` / `b1010 "` / `r1.5 #` |
  | `$dumpoff` / `$dumpon` | オフの時刻に全信号 `x`、オンで現在値 **暫定 (§21.7.1 未検証)** |
  | `$dumpall` | その時刻に全信号の現在値 |
  | `$dumpvars(1, top.u)` | `top.u` の直下の信号だけ |
  | `$dumplimit(n)` | n バイトで出力を止める |
  | VCS 固有 `$fsdbDumpvars`、`$vcdpluson` | 何もしない + 注記 1 回 |
- 根拠: §21.7、plan §6.7。
- 実行: `cargo test -p svsim-runtime --test vcd` + 設計集の VCD 比較 (TC41) / 自動 (G/D)。

#### M1-TC74 インタプリタの幅の経路 (支援。B-1、B-2)
- 入力: 同じ演算 (全 2 項演算子、単項、シフト、選択、比較、連結) を、幅 1, 8, 32, 63, 64, 65, 127, 128, 129, 1000 の信号で行う手で組んだ MIR (と SV の E2E)。値は X/Z を含むものと含まないもの、符号付き・符号なし、0 除算、シフト量に X、シフト量 ≥ 幅。
- 期待結果: 結果が `svsim-logic` 層 3 (`LogicVec`) で同じ演算をした値と一致 (性質テスト、1 万件)。幅 ≤ 64 (層 1) と幅 > 64 (層 2) の境界 (64/65) で、同じ値を上位 0 拡張した入力の結果の下位ビットが一致。dst と src が同じ信号 (`a = a + a`、`a = {a[63:0], a[127:64]}`) でも正しい (`disjoint_mut` の補助の検査)。フレーム上の一時値とアリーナ上の信号の組でも正しい。配列要素の添字は `ArrayLayout` 経由 (コードレビュー: interp・mirgen に `elem_words *` の直書きが無いことを grep)。
- 根拠: plan §6.6、§5.3 (U-5 の条件)、§13.3 T15a。
- 実行: `cargo test -p svsim-interp --test exec_width` / 自動 (P)。

#### M1-TC75 インタプリタの呼び出し・フレーム・fork (支援。B-1、B-12)
- 入力: 手で組んだ MIR で、TC42 の 5 つの状況 (再帰、automatic タスクの並行呼び出し、static タスクの一時値、fork の子からの `AutoPlace { up: 1 }` の読み書き、`?:` の X と関数) と、output/inout の書き戻し先の動的な添字 (`t(mem[i])` でタスクの中で時間を消費し、その間に `i` が変わる)。
- 期待結果: TC42 の値。書き戻しは**呼び出し時の添字** **暫定 [V-40]**。`run_func` の中の利用者関数の呼び出しは `func_stack` で行い、`SchedState` の活性化の列が変わらない。interp が Rust の再帰を使わない (深さ 10000 の再帰が 2 MiB のスレッドで通る、TC67 と同じ)。
- 根拠: plan §5.2, §5.4, §6.6 (R-7, N-16)。
- 実行: `cargo test -p svsim-interp --test call_frames` / 自動 (U)。

#### M1-TC76 2 値 × 4 値の混在の型検査 (B-2、Q-6 決定)
- 目的: M1 のソースからは作れない 2 値の型 (`VType::Int { four_state: false }`) を含む式の型付けを、typeck の単体テストで検査する (HIR と型を直接組み立てる。Q-6 決定)。
- 入力と期待結果 (`b8` = 2 値 8 ビット符号なし、`l8` = 4 値 8 ビット符号なし、`b16` = 2 値 16 ビット、`sb8` = 2 値 8 ビット符号付き):
  | # | 式 | ctx | 期待 (幅, 符号, 2/4 値) と変換 | 根拠 |
  |---|---|---|---|---|
  | M1 | `b8 + b16` | 自己 | (16, U, 2 値)。`b8` を Extend。`ToFourState` は無い | §11.6.1、M0 §3.5.1 |
  | M2 | `b8 + l8` | 自己 | (8, U, **4 値**) (自己決定の 4 値オペランドがあれば 4 値で評価、plan §4.3 手順 7)。`b8` に `ToFourState` | M0 §3.5.1 |
  | M3 | `b8 << l8[2:0]` | 自己 | (8, U, 4 値) (シフト量が 4 値なら結果も 4 値: X のシフト量で全ビット X。M0 決定 V-9) | M0 §3.5.1, V-9 |
  | M4 | `b8[l8[2:0]]` | 自己 | (1, U, **2 値**) (選択だけは例外: 2 値のデータを X の添字で読むと 0。M0 決定 R-2) | §11.5.1、STATUS 2026-11-27 |
  | M5 | `b8 == l8` | 自己 | (1, U, 4 値)。比較の中で 4 値 | §11.4.5 |
  | M6 | `b8 = l8` (2 値の左辺への代入) | ←b8 | 右辺 (8, U, 4 値) の後に `ToTwoState` (X/Z → 0) | §6.11.2、plan §4.3 手順 5 |
  | M7 | `b16 = sb8 + b8` | ←b16 | (16, U, 2 値)。`sb8` は伝わってきた型 (符号なし) で 0 拡張 (plan v2.2 §4.3 手順 3) | §11.8.2 |
  | M8 | `b16 = sb8` | ←b16 | (16, S, 2 値) で符号拡張 | §11.8.2 |
  | M9 | `c ? b8 : l8` (`c` は 2 値 1 ビット) | 自己 | (8, U, 4 値) | M0 §3.5.1 |
  | M10 | `real_v + b8` | 自己 | Real。`b8` を `ToReal { signed: false }` | §11.8.2 |
- 期待結果: 各ノードの `VType` と挿入された `Conv` の列が表のとおり。値の検査は、typeck の結果を consteval (層 3) で評価できる定数の式で行う (例 M2 で `l8 = 8'bx` なら結果は全ビット X、M6 で `l8 = 8'b1x0z_1100` なら `b8 = 8'b1000_1100`)。
- 根拠: §11.6.1, §11.8.2, §6.11.2、M0 plan §3.5.1、plan v2.2 §4.3。
- 実行: `cargo test -p svsim-sema --test typeck_mixed` / 自動 (G)。

#### M1-TC77 M0-TC64 のゴールドの更新 (K-1、M1-T22)
- 目的: M1-T22 で `render_human` を拡張した (plan §3.3: 複数行の span は開始行と終了行を表示、全角文字は表示幅 2) ので、M0-TC64 のゴールドのうち 2 件の期待値が変わった。新しい期待値をここで固定する (M0 の test-plan.md は変更しない。以後はこの TC が正)。M0-TC64 の他のゴールド (主ラベル + 副ラベル + 注記) は変わらない。
- 入力 (M0-TC64 と同じ): `a.sv` = `"module m;\n  wire w\nendmodule\n"` (バイト 10〜18 が 2 行目 `  wire w`、19〜28 が 3 行目 `endmodule`)、`m.sv` = `"  wire あw\n"` (`あ` は 3 バイト、バイト 7〜9)。
- 期待結果 1 (複数行の主ラベル。`Diagnostic::error("in scope")`、主ラベル `Span(a.sv, 10, 28)` = 2 行目の行頭から 3 行目の `endmodule` の終わり (排他) まで、メッセージ `scope`):
  ```
  error: in scope
   --> a.sv:2:1
    |
  2 |   wire w
    | ^^^^^^^^
  3 | endmodule
    | ^^^^^^^^^ scope
  ```
  導出: 開始行は開始位置 (列 1) から行末まで 8 桁 (`  wire w` の 8 文字)、終了行は行頭から終了位置 (列 10、排他) まで 9 桁 (`endmodule`)。ラベルのメッセージは終了行の印の後ろ (plan §3.3 の拡張)。M0 の旧ゴールドは「開始行だけを、開始位置から行末まで、メッセージ付き」だった。
- 期待結果 2 (全角の表示幅。`Diagnostic::error("e")`、主ラベル `Span(m.sv, 10, 11)` = `w`、メッセージ空):
  ```
  error: e
   --> m.sv:1:9
    |
  1 |   wire あw
    |          ^
  ```
  導出: ヘッダの列は文字単位のまま (M0 規則 5: `  wire ` の 7 文字 + `あ` 1 文字の次で 9)。印の位置は表示幅で数える (`  wire ` 7 桁 + `あ` 2 桁 = 9 桁の後ろ) ので、`|` の後ろの空白 1 個に続けて空白 9 個、その後に `^`。M0 の旧ゴールドより 1 桁右。メッセージが空なので印の後ろに空白を付けない。
- 追加で固定するもの (M1-T22 で増えた表示。現行の `diag_render.rs` と同じ値): 3 行以上の span は中間の行を `...` で省略し、行番号の欄の幅は終了行の番号の桁数で決める (`human_multiline_elided_and_gutter_from_end_line`)。全角文字を含む span の印の幅は表示幅 (`信号` は 4 桁、`human_wide_chars_underline_width`)。
- 根拠: plan §3.3、M0-TC64、`crates/svsim-common/tests/diag_render.rs` (`tc64_human_a_sv_multiline_primary`、`tc64_human_multibyte_column`)。
- 実行: `cargo test -p svsim-common --test diag_render` / 自動 (G)。

---

## 6. 段階判定と sv-tests の件数の検算

### 6.1 `stage_verdict(case, s)` の全行 (TC17)
記号: `sf` = should_fail、`T` = target、`P` = Preprocess、`Pa` = Parse、`E` = Elaborate、`S` = Simulate。「未実行」は前の段階で止まって s の runner を呼んでいないこと。期待値は §8.2 の表を上から順に当てた結果 (N-8)。

| # | uvm | sf | T | s | s の結果 | 期待 | 当たる行 (§8.2) |
|---|---|---|---|---|---|---|---|
| V1 | 否 | 否 | Pa | E | Pass | **対象外** | 1 (`s > target`) |
| V2 | 否 | 是 | P | Pa | Fail | 対象外 | 1 (結果によらない) |
| V3 | 是 | 否 | E | P | `Skipped{uvm}` | 対象外 | 2 |
| V4 | 是 | 否 | Pa | E | `Skipped{uvm}` | 対象外 | 1 (行 1 が先) |
| V5 | 否 | 否 | E | Pa | `Unsupported` | `Undetermined` | 3 |
| V6 | 否 | 否 | E | E | `NotImplemented` | `Undetermined` | 3 |
| V7 | 否 | 否 | E | P | `Skipped` (UVM 以外の理由) | `Undetermined` | 3 (UVM でない `Skipped` は分母に入る) |
| V8 | 否 | 否 | S | Pa | `Timeout` | `Undetermined` | 3 |
| V9 | 否 | 否 | E | Pa | 未実行 (P が Fail) | `Undetermined` | 3 |
| V10 | 否 | 是 | Pa | Pa | `Unsupported` | `Undetermined` | 3 (行 6 より先) |
| V11 | 否 | 是 | S | Pa | 未実行 (P が Fail) | `Undetermined` | 3 |
| V12 | 否 | 否 | Pa | Pa | Pass | `AsExpected` | 4 |
| V13 | 否 | 否 | S | P | Pass | `AsExpected` | 4 |
| V14 | 否 | 否 | E | Pa | Fail | `Unexpected` | 5 |
| V15 | 否 | 否 | P | P | Fail | `Unexpected` | 5 |
| V16 | 否 | 是 | P | P | Fail | `AsExpected` | 6 |
| V17 | 否 | 是 | Pa | Pa | Fail | `AsExpected` | 6 |
| V18 | 否 | 是 | P | P | Pass | `Unexpected` | 7 |
| V19 | 否 | 是 | Pa | Pa | Pass | `Unexpected` | 7 |
| V20 | 否 | 是 | S | P | Pass | `AsExpected` | 8 |
| V21 | 否 | 是 | E | Pa | Pass | `AsExpected` | 8 |
| V22 | 否 | 是 | S | P | Fail | **`EarlyFail`** | 9 |
| V23 | 否 | 是 | E | Pa | Fail | **`EarlyFail`** | 9 |

- 合格率 = `AsExpected` / (`s ≤ T` かつ UVM 以外の件数)。`Undetermined` と `EarlyFail` は分母に入り、分子に入らない。
- `Unsupported` は「最初のエラー診断が `UN` コード」(plan §8.1)。`Fail` のうち `category` が `UN…` のものが無いこと (`Unsupported` と `Fail` の取り違え) も TC17 で確かめる: 最初のエラーが `UN0001` で次が `SY0003` のケース → `Unsupported` → V5 と同じく `Undetermined`。

### 6.2 集計の検算用の合成ケース (TC18)
M1a の時点 (Elaborate/Simulate の runner は `NotImplemented`) を想定した 12 件。

| ケース | uvm | sf | T | P の結果 | Pa の結果 | P の段階判定 | Pa の段階判定 | 最終判定 |
|---|---|---|---|---|---|---|---|---|
| c1 | 否 | 否 | Pa | Pass | Pass | AsExpected | AsExpected | AsExpected |
| c2 | 否 | 否 | E | Pass | Fail | AsExpected | Unexpected | Unexpected |
| c3 | 否 | 是 | P | Fail | (未実行) | AsExpected | 対象外 | AsExpected |
| c4 | 否 | 是 | P | Pass | (任意) | Unexpected | 対象外 | Unexpected |
| c5 | 否 | 是 | S | Pass | Pass | AsExpected | AsExpected | Undetermined (E が `NotImplemented`) |
| c6 | 否 | 是 | S | Fail (`PP`) | (未実行) | EarlyFail | Undetermined | AsExpected (target 以前の `Fail`) |
| c7 | 否 | 是 | E | Pass | Fail (`SY`) | AsExpected | EarlyFail | AsExpected |
| c8 | 否 | 是 | Pa | Pass | Fail | AsExpected | AsExpected | AsExpected |
| c9 | 否 | 否 | E | Pass | Unsupported | AsExpected | Undetermined | Undetermined |
| c10 | 是 | 否 | E | Skipped(uvm) | (未実行) | 対象外 | 対象外 | Undetermined |
| c11 | 否 | 否 | Pa | Timeout | (未実行) | Undetermined | Undetermined | Undetermined |
| c12 | 否 | 是 | Pa | Pass | Pass | AsExpected | Unexpected | Unexpected |

期待する集計:
- `preprocess`: `as_expected = 8` (c1, c2, c3, c5, c7, c8, c9, c12)、`unexpected = 1` (c4)、`early_fail = 1` (c6)、`undetermined = 1` (c11)、`excluded = 1` (c10)。分母 11、合格率 8/11。
- `parse`: `as_expected = 3` (c1, c5, c8)、`unexpected = 2` (c2, c12)、`early_fail = 1` (c7)、`undetermined = 3` (c6, c9, c11)、`excluded = 3` (c3, c4, c10)。分母 9、合格率 3/9。
- 最終判定: AsExpected 5 (c1, c3, c6, c7, c8)、Unexpected 3 (c2, c4, c12)、Undetermined 4 (c5, c9, c10, c11)。
- 注: c6 の最終判定は §8.2 の「`target` 以前の段階で `Fail` (`UN` 以外) が出たら `AsExpected`」による。段階判定では `EarlyFail` なので、**最終判定と段階判定は食い違ってよい** (規則どおり)。c4 の Parse の結果は対象外なので集計に影響しない。

### 6.3 sv-tests の件数の検算手順と結果 (TC19, TC21)
**手順** (svsim-corpus を使わない独立な検算):
1. 固定コミットを取得する。取得物は信頼しない入力として専用の空ディレクトリに置き、スクリプトは別のディレクトリに置く。
   ```
   mkdir -p $W/svt && cd $W/svt && git init -q && git remote add origin https://github.com/chipsalliance/sv-tests
   git fetch -q --depth 1 --filter=blob:none origin 7274242bcf99a2f6f8282493d0200c92eb87d347
   git sparse-checkout set tests && git checkout -q FETCH_HEAD
   ```
2. 付録 B のスクリプトを `python3 -I svt_count.py $W/svt $W/subset_indep.tsv` で実行する。メタデータの解釈は sv-tests の runner と同じ (`^:([a-zA-Z_-]+):\s*(.+)`、`should_fail` は `should_fail_because` の有無、`:type:` の既定は `parsing elaboration`、`target` は語のうち最も後の段階、UVM は `:tags:` に `uvm`)。
3. 部分集合の字句の規則 (plan §8.3 (a)〜(c)): 注釈と文字列を除いたテキストに、(a) 1364-2005 に無い 1800 のキーワード、(b) SV の演算子 (`++ -- += -= *= /= %= &= |= ^= <<= >>= <<<= >>>= :: '{ '( ->> ==? !=? ##`)、(c) `'0 '1 'x 'z`、のどれも無く、UVM でないもの。構文の規則 (d) (M1-T31) はスクリプトでは判定せず、付録 B.2 の方法で `subset --explain` の `syntax:` の行を検算する。
4. `svsim-corpus discover sv-tests --json` の集計と、`svsim-corpus subset sv-tests --rule m1` の出力と比べる (TC19、TC21)。

**結果** (2026-12-04、テスト計画エージェントが実行):
| 量 | 値 | 計画の値 |
|---|---|---|
| 全ケース | 1028 | 1028 |
| UVM タグ | 104 | 104 |
| UVM 以外 (P-2 の分母) | **924** | 924 |
| P-2 の目標 `ceil(0.97 × 924)` | **897** | 897 |
| UVM 以外の `target` の内訳 | Preprocess 90、Parse 14、Elaborate 513、Simulate 307 | (preprocessing 90、parsing 14: M1-R と一致) |
| UVM 以外の `should_fail` | 76 (target 別: P 13、Pa 1、E 12、S 50) | — |
| chapter-22 | 75 件、UVM 0、`should_fail` 19 (target 別: P 13、Pa 1、S 5) | 75 件、should_fail 19 |
| M1 部分集合 (付録 B の簡易規則) | **239** (chapter-22: 72、chapter-20: 35、generic: 27、chapter-9: 26、chapter-5: 24、chapter-6: 20、chapter-11: 12、chapter-12: 8 …) | 244 (M1-R2)、239 (M1-R) |
| 部分集合の `target` の内訳 | P 85、Pa 12、E 84、S 58 | P 86 (M1-R2) |
| 字句の規則だけの S-1 の分母 (部分集合で `target ≥ Parse`) | 154 (`should_fail` 14: Pa 1、E 2、S 11) | 158 (`should_fail` 14) |
| 構文の規則 (d) で外れるケース (M1-T31、`subset --explain` の `syntax:`。付録 B.2) | **17** (すべて `target ≥ Parse`: E 6、S 11。`should_fail` 0) | — |
| **M1 部分集合 (M1-T31 の規則)** | **222** (`target`: P 85、Pa 12、E 78、S 47) | — |
| **S-1 の分母** (M1-T31 の規則) | **137** (`should_fail` 14) | — |
| S-1 の目標 `ceil(0.9 × N)` | **N = 137 なら 124** (参考: N = 154 なら 139、N = 158 なら 143) | 143 |

- 字句の規則だけの分母 (154) と計画の見込み (158) との差は −2.5% で、±10% の範囲だった。M1-TR で S-1 が 129/154 = 83.8% になり、分母の中に字句では拾えない SV の構文の 17 件 (パーサは正しく `UN0001`) が残っていたため、ユーザ決定 (S-1 案 A、2026-12-14) で plan §8.3 に構文の規則 (d) を足した (M1-T31)。17 件・222 件・137 件は、固定コミット `7274242b…` で M1-T31 の実装エージェントが `subset` と `subset --explain` で計算した値 (2026-12-14。テスト計画エージェントの独立な検算ではない。字句の部分は上の 239 件と一致することを付録 B.2 の手順 3 で確かめる)。正式な分母は `subset` の結果 (TC21)。
- **chapter-22 の `should_fail` で `target > Preprocess` の 6 件** (Q-1 決定: プリプロセッサで検出してよく、P-2 の chapter-22 の「3 件以下」から除外して数える):
  | ケース | target | 期待する誤り | プリプロセッサで検出できるか |
  |---|---|---|---|
  | `22.3--resetall_illegal` | Parse | モジュールの中の `` `resetall`` | できる (モジュールの境界を数えれば) |
  | `22.7--timescale-basic-3` | Simulate | `` `timescale 9 ns / 1 ps`` | できる (plan §3.2 は値を検査する) |
  | `22.7--timescale-basic-4` | Simulate | `` `timescale 1 ns / 10 ns`` | できる |
  | `22.9--unconnected_drive-invalid-1` | Simulate | 引数なし | できる |
  | `22.9--unconnected_drive-invalid-2` | Simulate | `pull2` | できる |
  | `22.9--unconnected_drive-invalid-3` | Simulate | `` `nounconnected_drive pull0`` | できる |
  この 6 件はプリプロセッサの `PP` エラーで `EarlyFail` (`22.3--resetall_illegal` はパーサで落ちれば `AsExpected`) になるのが期待どおりで、P-2 の chapter-22 の「3 件以下」から除外して数える (Q-1 決定)。
- **S-1 の分母の中で、正しく振る舞っても `EarlyFail` になる 2 件** (Q-2 決定: 記録だけ): `sanity.sv` (`target = Elaborate`、本文に `syntaxerror` という裸の識別子)、`chapter-5/5.6--wrong-identifiers.sv` (`target = Elaborate`、`reg $dollar; reg 0number;`)。部分集合の他の `should_fail` (`10.3--proc-assignment--bad`、`6.12--real_bit_select*`、`6.12--real_edge`、`6.20.5--specparam_inv`、`6.5--variable_redeclare`) は sema の誤りなので Parse は `Pass` が正しい。

---

## 7. エッジケースの一覧

| 分類 | エッジケース | TC |
|---|---|---|
| 幅 | 1、8、32、63、64、65、127、128、129、1000 の信号。2 値 × 4 値の混在 (TC76)。層 1/層 2 の境界 (64/65)。`MAX_WIDTH` (2^24) を超えるリテラル | 45, 61, 74 |
| 符号 | 符号付きと符号なしの混在の拡張 (W5、E-17)、`sa < 0` と `sa < 8'd0`、`>>>` と `>>`、`$signed`/`$unsigned`、連結は符号なし、符号付きのポートのコラプス | 43, 44, 45 |
| X/Z | `?:` の条件 X (副作用の有無)、`&&`/`\|\|` の X、`if`/`case`/`repeat`/`wait` の X、X の添字の読み書き、X のシフト量、X の遅延、`$clog2(x)`、エッジ表 16 通り (x↔z)、`$readmem` の x/z | 43, 46, 51, 70, 72 |
| 0 除算 | `/`、`%` (4 値で X) | 43 |
| 範囲外 | 範囲外のビット・部分選択 (一部・全部)、範囲外の配列添字、`$readmem` のアドレス | 43, 72 |
| 複製 | `{0{a}}` (単独・連結の中)、負・X の回数 | 45 |
| 実数 | `(i/j)+2.0`、`(a+b)*2.0`、2.5/-2.5 の丸め、-0.0、1e20、1e-7、`%g` の切り替え | 43, 45, 69 |
| 時刻 | 遅延の丸め (1.55 → 1.6)、`$time` の丸め、精度の最小、`u64` の溢れ、負の遅延、`#0` と実行時に 0 の遅延 | 48, 49, 70 |
| スケジューラ | 1 回の書き込みで起きる 3 スレッドの順 (fifo/reverse/shuffle)、1 回目のエッジだけで決まる競合、`@(式)` のグリッチ (V-42)、ID の再利用と世代、10^5 回の片側の変化、子 0 個の fork、二重の挿入、デルタの境界、Postponed の書き込み | 48〜55, 57 |
| スレッド/フレーム | 深さ 9000/10001/10^6 の再帰、static 関数の再帰、automatic タスクの並行呼び出し、fork の子からの親の変数、フレームの LIFO 再利用と 0 埋め、`--max-frame-words` | 42, 52, 67, 75 |
| プリプロセッサ | 再帰マクロ、相互再帰、指数的な展開 (燃料)、自己 include、閉じない `` `ifdef``、既定値の組み合わせ、引数の中のコンマ、文字列化の中のエスケープ、マクロ本体の指令、キーワード化の版の境界 | 8〜16 |
| 字句 | 空ファイル、BOM、`\r\n`/単独 `\r`、最終行の改行なし、不正な UTF-8、NUL、閉じない注釈・文字列、`1.`、`4 'b 1010` | 5, 6 |
| パーサ | 括弧・`begin`・`if` の 10 万段、`max_nesting` ちょうど、式の木の深さちょうど・+1・10 万項、`@( * )` と属性、`a <= b` の 2 つの意味 | 23, 25, 32, 33 |
| 巨大入力 | 10 万行 1000 モジュール (S-6)、同じモジュールのインスタンス 1 万個 (特殊化 1 個)、u32 ワードを溢れる配列、4 GiB 超のファイル (検査関数)、1 ファイル 150 個の構文エラー、マクロ 1 万回の使用 | 15, 29, 31, 44, 67 |
| コーパス | Windows 形式のパス、シンボリックリンク、空白だけの `:files:`、UVM の `Skipped`、`EarlyFail` になる正しい振る舞い | 20, 22, 34 |
| CLI | filelist の自己参照、未定義の環境変数、未知のオプション、VCS の無意味なオプション | 62 |

---

## 8. 暫定期待値と VCS 確認リストの対応

VCS の結果が暫定と違ったら、該当 TC の期待値を差し替える (挙動を `--compat=vcs` に回すかはマネージャが判断)。

| V-ID | 暫定期待値 (要旨) | TC |
|---|---|---|
| V-1〜V-18 (M0) | M0 test-plan §7 のとおり。M1 では表示・演算の E2E で再確認 (V-7: `%05d` の負数、V-8: `?:` の z/z、V-10: `$clog2(0)`、V-11/V-18: リテラルの警告、V-12: エッジ表) | 43, 47, 51, 61, 69 |
| V-19 | `` `timescale`` なしは 1s/1s、一部だけは警告 | 44, 70 |
| V-20 | `%t` の既定: 単位 = 全体の精度、小数 0、幅 20 | 69 |
| V-21 | `$random` は Annex N (値は Icarus の期待出力から) | 71 |
| V-22 | `$finish` のスロットの `$strobe`/`$monitor` は表示しない | 43 (E-4), 54 |
| V-23 | 書式なしの引数は 10 進の自動幅 (`$display(5)` は幅 11) | 43 (E-19), 69 |
| V-24 | バッチの `$stop` は表示して終了コード 0 | 54, 63, 65 |
| V-25 | `.v` は 1364-2005、`.sv`/`-sverilog` は 1800-2023 | 7 |
| V-26 | `%f %e %g` は C と同じ、書式なしの実数は `%g` 相当、`%d` の実数は丸め、`-0.0` の表示 | 69 |
| V-27 | 変数の初期化子が `initial` より先、変化事象を起こさない | 43 (E-25) |
| V-28 | `$monitor` は 1 スロット 1 回、`$monitoron` で即表示、2 回目の呼び出しで置き換え | 53 |
| V-29 | `case` の式と項目の幅・符号の混在の拡張 | (設計集で計測。M1 では暫定の値を固定しない) |
| V-30 | ポート幅の不一致は 0 拡張/切り詰め + 警告 | 44 |
| V-31 | 遅延は四捨五入、X/Z は 0、負は符号なし | 43 (E-28), 70 |
| V-32 | `$time` は四捨五入 | 43 (E-28), 70 |
| V-33 | `%m` は `.` で連結した階層名 | 69 |
| V-34 | `%s` の先頭の 0 のバイトは空白、`%c` は下位 8 ビット | 69 |
| V-35 | `$readmem` の不足・範囲外は警告 | 72 |
| V-36 | `` `include`` はカレント → includer → `+incdir+` | 12 |
| V-37 | マクロ本体は定義時の表、連結の結果だけ使用位置の表 | 14 |
| V-38 | min:typ:max の既定は typ (`#(1:2:3)` は 2) | 23 (パース)、E2E で `#(1:2:3)` の遅延が 2 であることを確認 (43 に追加してよい) |
| V-39 | filelist: `#` の行は注釈、`-f` はカレント基準、`-F` は filelist 基準、環境変数を展開 | 62 |
| V-40 | output の書き戻し先は呼び出し時の添字 | 75 |
| V-41 | `@(posedge a[i])` で `i` だけが変わり LSB が 0→1 なら起きる | (設計集に入れない。VCS 確認だけ) |
| V-42 | `@(式)` (形 2) で、同じ時刻の中で式の値が変わってすぐ戻った場合 (グリッチ) は起きない (既知の差。正しい実装は M3。Q-10 決定) | 43 (E-31)。設計集に入れない (TC38) |

条番号自体が未検証のもの (plan 冒頭の注記) を根拠にした期待値は、規格本文を参照できるようになった時点で照合する。

---

## 9. 実行手順のまとめ (テスト実行エージェント向け)

```
# 1. 共通 (TC1〜TC4)
cargo build --workspace --locked && cargo test --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo deny check licenses bans sources
grep -rnw unsafe crates --include='*.rs' | grep -v 'forbid(unsafe_code)'

# 2. M1a: 字句・プリプロセッサ・パーサ (TC5〜TC16, TC23〜TC33)
cargo test -p svsim-syntax -p svsim-preproc
cargo test -p svsim-driver                         # 変異 1000 件、深さ、診断の上限
cargo test -p svsim-driver -- --ignored            # 変異 1 万件、性能 (release で: --release)
cargo test -p svsim-common -p svsim-logic          # TC35

# 3. M1a: コーパス (TC17〜TC22, TC27, TC34)
cargo test -p svsim-corpus
cargo corpus fetch sv-tests
cargo corpus discover sv-tests --strict ; echo "exit=$?"     # 1028 件、0
cargo corpus run sv-tests --out /tmp/m1a-r1 --jobs 4
cargo corpus run sv-tests --out /tmp/m1a-r2 --jobs 1         # 同じ summary であること
jq '.stage_verdicts' /tmp/m1a-r1/summary.json
cargo corpus subset sv-tests --rule m1 | diff - corpus/subsets/sv-tests-m1.txt
python3 -I <scripts>/svt_count.py <svt> /tmp/sub_indep.tsv  # 付録 B (独立な検算)

# 4. M1a: 設計集・VCS テスト集 (TC36〜TC40)
cargo test -p svsim-difftest
gh api repos/{owner}/{repo}/actions/runs?per_page=5          # icarus-golden の結果

# 5. M1b (TC41〜TC75)
cargo test -p svsim-mir -p svsim-sema -p svsim-elab -p svsim-mirgen -p svsim-runtime -p svsim-interp
cargo test -p svsim-cli                                      # diff_designs (fifo/reverse/shuffle)、e2e、snapshot、cli
cargo test -p svsim-cli --release -- --ignored               # 性能 (B-11)
cargo corpus run sv-tests --out /tmp/m1b-r1                  # 全段階
cargo corpus fetch ivtest && cargo corpus run ivtest --out /tmp/iv
```
(コマンド名・テストファイル名は計画 §13 の担当ファイルからの仮称。実装後の名前に合わせて読み替える。)

テスト実行エージェントは test-report.md に、TC ごとの合否、実際のコマンド出力 (件数・所要時間)、TC20/TC22 の段階別の件数と `EarlyFail` の一覧、TC21 の独立な検算との差分、TC31/TC66 の実測値 (3 回分)、§10 の末尾の「決定の文言から導いた 2 点」について実装がどう振る舞ったかを書く。

---

## 10. 未確定事項の解消 (STATUS の決定事項ログ「M1-TP Q-1〜Q-11」と plan.md v2.2 の反映先)

v1 で挙げた Q-1〜Q-11 は、マネージャの決定 (2026-12-04) で**すべて解消**した。

| ID | 決定 (要旨) | 反映した TC |
|---|---|---|
| Q-1 | chapter-22 の `should_fail` で `target > Preprocess` の 6 件 (`22.3--resetall_illegal`、`22.7--timescale-basic-3`、`22.7--timescale-basic-4`、`22.9--unconnected_drive-invalid-1`、`-2`、`-3`) はプリプロセッサで検出してよい。P-2 の「3 件以下」はこの 6 件を除いて数える | TC13, TC20, §4.2, §6.3, 付録 A |
| Q-2 | 正しく振る舞っても `EarlyFail` になる 2 件 (`sanity.sv`、`5.6--wrong-identifiers.sv`) は記録だけ | TC22 |
| Q-3 | S-7 の全段を通す部分は M1b の受け入れで判定 | TC33, §4.2, 付録 A |
| Q-4 | B-1 の必須設計 (1) は `f = a + f(n-1);` の形 | TC38, TC42 |
| Q-5 | 拡張の符号は伝わってきた型の符号 (§11.8.2)。plan v2.2 §4.3 手順 3 で訂正 | TC43 (E-17), TC45 (W5, W33), TC76 (M7) |
| Q-6 | 2 値 × 4 値の混在は typeck の単体テスト (HIR と型を直接組み立てる) で M1 に検査 | **TC76 (新規)**, TC45 |
| Q-7 | `--max-call-depth`/`--max-delta` は上限ちょうどまで許し、上限 + 1 でエラー | TC52, TC55, TC67 |
| Q-8 | filelist の未定義の環境変数は `DR` エラー (終了コード 1)。`$readmem` のファイルが無い場合は警告を出してメモリは変更しない | TC62, TC63, TC72 |
| Q-9 | 支援項目 (TC43, TC44, TC61, TC69〜TC75) の失敗も M1b の不合格 | §4.3 |
| Q-10 | `@(式)` の形 2 はグリッチを見逃しうる。M1 は既知の差として記録し V-42 を追加、設計集では避ける。正しい実装は M3 | TC38, TC43 (E-31), §8 |
| Q-11 | `--sched-order=shuffle:<seed>` を M1 の必須に格上げ (T13)。差分テストは fifo / reverse / shuffle (複数 seed) で出力一致 | TC50, TC56, TC57, TC62, §9 |

v1 で挙げた計画の小さな食い違いは解消した: plan v2.2 §6.6 の `run_func` の戻り値は §6.2 と同じ `Result<FuncOutcome, RuntimeError>` になった (TC53 はこれに従う)。P-2 の括弧書きの件数 (5 件と 6 件) は Q-1 の決定 (6 件を明記) で置き換わる。

新たな未確定事項は無い。ただし次の 2 点は決定の文言から期待値を導いた (実装で食い違えばマネージャに報告すること):
- TC67: `--max-call-depth` の「深さ」にプロセス本体 (または fork の子) の活性化を含めるかは決定に無いので、T15b の doc の数え方に従って境界の両側を試す。
- TC50/TC57: shuffle の seed による順の違いは実装の乱数に依存するので、「seed 1〜16 のうち少なくとも 1 つで fifo と違う」を検査し、違った seed をテストに固定する。

---

## 付録 A. 受け入れ基準のカバー状況

| 区分 | 基準 | TC | 状態 |
|---|---|---|---|
| 共通 | A-1, A-2, A-3, A-4 | 1, 2, 3, 4 | 全部カバー |
| M1a | P-1 | 5〜16 | カバー (§22.3〜§22.14 の各指令、マクロ、include、`` `line``、`` `begin_keywords``、キーワード化、`` `ifdef (式)``、`\r\n`/BOM、仮想ファイル) |
| M1a | P-2 | 17, 18, 19, 20 | カバー (chapter-22 の条件は §6.3 の 6 件を除いて数える。Q-1 決定) |
| M1a | S-1 | 17, 18, 19, 21, 22 | カバー (正しい `EarlyFail` 2 件は記録のみ) |
| M1a | S-2 | 23, 24, 25, 26 | カバー |
| M1a | S-3 | 6, 27 | カバー |
| M1a | S-4 | 28, 29 | カバー |
| M1a | S-5 | 30 | カバー |
| M1a | S-6 | 31 | カバー |
| M1a | S-7 | 32, 33 | カバー (全段の部分は M1b の受け入れで判定。Q-3 決定) |
| M1a | K-1 | 34, 35, 77 | カバー (M0-TC64 のゴールドの更新を含む) |
| M1a | VC-1 | 36, 37 | カバー |
| M1a | DT-1 | 38, 39, 40 | カバー |
| M1b | B-1 | 41, 42 (+ 支援 43, 44, 46, 69〜75) | カバー |
| M1b | B-2 | 45, 46, 76 | カバー (混在は TC76、符号の拡張は plan v2.2) |
| M1b | B-3 | 47 | カバー |
| M1b | B-4 | 48〜55 | カバー (B-4 の列挙の全項目: 領域、`#0`/実行時 0、NBA の順序、`$monitor`/`$strobe`/`run_func`、`$finish`、§6.5 の各規則、逆順の NBA、R-2、join、フレーム、N-7、N-1、N-4、N-6、N-14 のデルタと溢れ) |
| M1b | B-5 | 56, 57 | カバー (fifo / reverse / shuffle) |
| M1b | B-6 | 58, 59 | カバー |
| M1b | B-7 | 60 (+ 支援 61) | カバー |
| M1b | B-8 | 62, 63 | カバー |
| M1b | B-9 | 64 | カバー |
| M1b | B-10 | 65 | カバー |
| M1b | B-11 | 66 | カバー |
| M1b | B-12 | 67 (+ 75) | カバー |
| M1b | B-13 | 68 | カバー |

---

## 付録 B. sv-tests の件数の独立な検算 (TC19, TC21)

部分集合の規則 (plan §8.3) は、字句の規則 (a)〜(c) と構文の規則 (d) (M1-T31) からなる。字句の規則と件数は B.1 の独立なスクリプトで検算する。構文の規則は sv-sim 自身のパーサの判定 (SV の構文の `UN0001`) を使うので、スクリプトでは判定せず、B.2 の方法 (sv-sim の SV の構文の `UN0001` の一覧と、外れたファイルの構文の種類の表) で検算する。

### B.1 字句の規則と件数の独立な検算スクリプト

スクリプトの `subset` と `S-1 denominator` は**字句の規則だけ**の値 (構文の規則 (d) を適用する前。B.2 の手順 3 で使う)。

標準ライブラリだけを使う。取得した sv-tests は信頼しない入力なので、スクリプトは取得物とは別のディレクトリに置き、`python3 -I` で実行する。キーワード表は 1364-2005 と 1800-2017 (= 1800-2023) の Annex B (記憶) から書いた。T2 の表とは独立。

```python
# usage: python3 -I svt_count.py <sv-tests checkout> [<subset tsv out>]
import os, re, sys, collections
root = sys.argv[1]
ORDER = {"preprocessing":0,"parsing":1,"elaboration":2,"simulation":3}
NAMES = ["Preprocess","Parse","Elaborate","Simulate"]
V2005 = set("""always and assign automatic begin buf bufif0 bufif1 case casex casez cell cmos config deassign default defparam design disable edge else end endcase endconfig endfunction endgenerate endmodule endprimitive endspecify endtable endtask event for force forever fork function generate genvar highz0 highz1 if ifnone incdir include initial inout input instance integer join large liblist library localparam macromodule medium module nand negedge nmos nor noshowcancelled not notif0 notif1 or output parameter pmos posedge primitive pull0 pull1 pulldown pullup pulsestyle_onevent pulsestyle_ondetect rcmos real realtime reg release repeat rnmos rpmos rtran rtranif0 rtranif1 scalared showcancelled signed small specify specparam strong0 strong1 supply0 supply1 table task time tran tranif0 tranif1 tri tri0 tri1 triand trior trireg unsigned use uwire vectored wait wand weak0 weak1 while wire wor xnor xor""".split())
SVONLY = set("""accept_on alias always_comb always_ff always_latch assert assume before bind bins binsof bit break byte chandle checker class clocking const constraint context continue cover covergroup coverpoint cross dist do endchecker endclass endclocking endgroup endinterface endpackage endprogram endproperty endsequence enum eventually expect export extends extern final first_match foreach forkjoin global iff ignore_bins illegal_bins implements implies import inside int interconnect interface intersect join_any join_none let local logic longint matches modport nettype new nexttime null package packed priority program property protected pure rand randc randcase randsequence ref reject_on restrict return s_always s_eventually s_nexttime s_until s_until_with sequence shortint shortreal soft solve static string strong struct super sync_accept_on sync_reject_on tagged this throughout timeprecision timeunit type typedef union unique unique0 until until_with untyped var virtual void wait_order weak wildcard with within""".split())
assert not (V2005 & SVONLY)
OPS = ["<<<=",">>>=","<<=",">>=","++","--","+=","-=","*=","/=","%=","&=","|=","^=","::","'{","'(","->>","==?","!=?","##"]
meta_re = re.compile(r"^:([a-zA-Z_-]+):\s*(.+)")
def strip(text):                      # 注釈と文字列を除く (簡易)
    out=[];i=0;n=len(text)
    while i<n:
        c=text[i]
        if text.startswith("//",i):
            j=text.find("\n",i); i = n if j<0 else j
        elif text.startswith("/*",i):
            j=text.find("*/",i+2); i = n if j<0 else j+2; out.append(" ")
        elif c=='"':
            j=i+1
            while j<n and text[j]!='"' and text[j]!="\n":
                j += 2 if text[j]=="\\" else 1
            i=j+1; out.append(' "" ')
        else:
            out.append(c); i+=1
    return "".join(out)
def sv_reason(text):
    t=strip(text)
    for w in re.findall(r"(?<![`$\\\w])[A-Za-z_][A-Za-z0-9_$]*", t):
        if w in SVONLY: return "kw:"+w
    for op in OPS:
        if op in t: return "op:"+op
    if re.search(r"'[01xXzZ](?![0-9a-zA-Z_])", t): return "unbased"
    return None
rows=[]
for dp,dn,fn in os.walk(os.path.join(root,"tests")):
    dn.sort()
    for f in sorted(fn):
        if not f.lower().endswith(".sv"): continue
        p=os.path.join(dp,f); text=open(p,"rb").read().decode("latin-1")
        meta={}
        for line in text.splitlines():
            m=meta_re.match(line)
            if m: meta[m.group(1).lower()]=m.group(2).strip()
        sf = meta.get("should_fail", "1" if "should_fail_because" in meta else "0")
        if sf=="0" and meta.get("should_fail_because"): sf="1"
        ty = meta.get("type","parsing elaboration").split()
        tg = max([ORDER[w] for w in ty if w in ORDER] or [2])
        uvm = "uvm" in meta.get("tags","").split()
        rel=os.path.relpath(p,os.path.join(root,"tests"))
        rows.append(dict(id=rel,sf=sf=="1",target=tg,uvm=uvm,chap=rel.split(os.sep)[0],sv=sv_reason(text)))
print("total",len(rows)); print("uvm",sum(r["uvm"] for r in rows))
nu=[r for r in rows if not r["uvm"]]
print("non-uvm",len(nu),"97% ceil =",-(-len(nu)*97//100))
print("non-uvm by target",collections.Counter(NAMES[r["target"]] for r in nu))
print("non-uvm should_fail by target",collections.Counter(NAMES[r["target"]] for r in nu if r["sf"]))
c22=[r for r in rows if r["chap"]=="chapter-22"]
print("chapter-22",len(c22),"sf",sum(r["sf"] for r in c22),
      "sf by target",collections.Counter(NAMES[r["target"]] for r in c22 if r["sf"]))
for r in c22:
    if r["sf"] and r["target"]>0: print("  c22 sf late:",r["id"],NAMES[r["target"]])
sub=[r for r in nu if r["sv"] is None]
print("subset",len(sub),collections.Counter(r["chap"] for r in sub).most_common(8))
print("subset by target",collections.Counter(NAMES[r["target"]] for r in sub))
den=[r for r in sub if r["target"]>=1]
print("S-1 denominator",len(den),"sf",sum(r["sf"] for r in den),"90% ceil =",-(-len(den)*9//10))
if len(sys.argv)>2:
    with open(sys.argv[2],"w") as o:
        for r in sorted(sub,key=lambda r:r["id"]): o.write(f'{r["id"]}\t{NAMES[r["target"]]}\t{int(r["sf"])}\n')
```

2026-12-04 の実行結果 (固定コミット `7274242b…`):
```
total 1028
uvm 104
non-uvm 924 97% ceil = 897
non-uvm by target Counter({'Elaborate': 513, 'Simulate': 307, 'Preprocess': 90, 'Parse': 14})
non-uvm should_fail by target Counter({'Simulate': 50, 'Preprocess': 13, 'Elaborate': 12, 'Parse': 1})
chapter-22 75 sf 19 sf by target Counter({'Preprocess': 13, 'Simulate': 5, 'Parse': 1})
  c22 sf late: chapter-22/22.3--resetall_illegal.sv Parse
  c22 sf late: chapter-22/22.7--timescale-basic-3.sv Simulate
  c22 sf late: chapter-22/22.7--timescale-basic-4.sv Simulate
  c22 sf late: chapter-22/22.9--unconnected_drive-invalid-1.sv Simulate
  c22 sf late: chapter-22/22.9--unconnected_drive-invalid-2.sv Simulate
  c22 sf late: chapter-22/22.9--unconnected_drive-invalid-3.sv Simulate
subset 239 [('chapter-22', 72), ('chapter-20', 35), ('generic', 27), ('chapter-9', 26), ('chapter-5', 24), ('chapter-6', 20), ('chapter-11', 12), ('chapter-12', 8)]
subset by target Counter({'Preprocess': 85, 'Elaborate': 84, 'Simulate': 58, 'Parse': 12})
S-1 denominator 154 sf 14 90% ceil = 139
```

### B.2 構文の規則 (d) の検算 (M1-T31)

`svsim-corpus subset sv-tests --rule m1 --explain` は外したケースを `<ID>\t<理由>` の形で出す。構文の規則で外れたケースは理由が `syntax:<構文>` の行。次をすべて確かめる (作業ディレクトリはリポジトリ、`LC_ALL=C`)。

1. 外れたケースの一覧を作る。
   ```
   svsim-corpus subset sv-tests --rule m1 > /tmp/sub.txt
   svsim-corpus subset sv-tests --rule m1 --explain > /tmp/sub_explain.tsv
   grep -P '\tsyntax:' /tmp/sub_explain.tsv > /tmp/sub_syntax.tsv
   ```
2. **理由が sv-sim の SV の構文の `UN0001` であること**: パーサが SV の構文として出す `UN0001` の一覧 (メッセージが `SystemVerilog ` で始まるもの) を作り、各理由が一覧にあることを確かめる。
   ```
   grep -rhoE '"SystemVerilog [^"]*"' crates/svsim-syntax/src/parser | sort -u > /tmp/un_sv.txt
   cut -f2 /tmp/sub_syntax.tsv | sed 's/^syntax://' | sort -u | while read -r r; do grep -qxF "\"$r\"" /tmp/un_sv.txt || echo "NOT IN LIST: $r"; done
   ```
   (`` format!("SystemVerilog `{kw}`") `` のようにキーワードを埋め込むものは grep の一覧に完全な形では出ないので、`NOT IN LIST` が出たら呼び出し元を目視する。) 1364-2005 にある構文の `UN0001` (`user-defined primitive (UDP)`、`` configuration (`config`) ``、`library map declaration`、`hierarchical name with a select or member access`) が理由に**無い**ことも確かめる (これらは `SystemVerilog` で始まらないので、規則 (d) では外れない。`runners.rs` の `m1_rule_syntax` の単体テストが UDP で確かめている)。
3. **字句の規則と合わせて一覧が閉じること**: B.1 のスクリプトの部分集合 (`/tmp/sub_indep.tsv`) から `syntax:` のケースを除いたものが `/tmp/sub.txt` と一致し、`syntax:` のケースはすべて `/tmp/sub_indep.tsv` にある (字句の規則を通ったケースだけが構文の規則で外れる)。
   ```
   cut -f1 /tmp/sub_indep.tsv | sed 's|^|sv-tests/|' | sort > /tmp/indep_ids.txt
   cut -f1 /tmp/sub_syntax.tsv | sort > /tmp/syntax_ids.txt
   comm -13 /tmp/indep_ids.txt /tmp/syntax_ids.txt          # 空であること
   comm -23 /tmp/indep_ids.txt /tmp/syntax_ids.txt | diff - /tmp/sub.txt   # 差分は TC21 の「字句の規則」の差分として扱う
   ```
4. **外れた構文が 1364-2005 の範囲外であること**: 各 `syntax:` の理由が plan §8.3 の「構文の規則で外れたケース」の表にあり、理由ごとの件数とケースが表と一致することを確かめる。表の各行には、1800-2023 の条番号と、1364-2005 の Annex A の生成規則にその構文が無い根拠が書いてある。さらに各ファイルを開いて、表の「ケース」の列に書いた構文 (`endtask : mytask`、`@(edge clk)` 等) が本当にあり、それがパーサの最初のエラーの位置であることを目視する (`svsim-corpus run sv-tests --filter <ID>` の `results.jsonl` の Parse の `Unsupported` の機能名が `UN0001: <理由>` であること)。表に無い理由が出たら、不合格ではなく「表の追加が必要」として test-report に書き、マネージャに報告する。
5. 件数: 外れたケースの数、部分集合の件数、S-1 の分母 (部分集合のうち `target ≥ Parse`) を記録する。

2026-12-14 の結果 (固定コミット `7274242b…`、M1-T31 の実装エージェントが実行): `syntax:` は **17 件** (`declaration in an unnamed block` 8、`` end label `: name` `` 2、`block end label` 2、`statement label` 2、`` `edge` event `` 1、`streaming concatenation` 1、`compilation-unit declaration` 1。理由はすべて手順 2 の一覧にある)。字句の規則だけの 239 件から 17 件を除いた **222 件**が `subset` の出力と一致し、17 件はすべて字句の規則の部分集合にある。S-1 の分母は **137 件** (`should_fail` 14)、目標 `ceil(0.9 × 137) = 124`。
