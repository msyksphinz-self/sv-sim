# M2「ネットと inout」テスト計画 (M2-TP)

- 作成: テスト計画エージェント (test-planner)、2026-12-15
- 入力: `CLAUDE.md`、`docs/PLAN.md`、`docs/milestones/M2/plan.md` **v1.1** (§3 強度、§4 ネット、§5 手続き、§6 階層、§7 システムタスク、§9 テスト、§10 受け入れ基準、§11 V-79〜V-118、§13 タスク、§14 決定と未決)、
  `docs/milestones/M2/plan-review.md` (M2-R)、`docs/milestones/M1/{test-plan.md, test-report.md, ivtest-triage.md}` (書式と M1 の受け入れの流れ)、
  `docs/STATUS.md` の決定事項ログ (2026-12-14〜2026-12-15 の行)、`tests/designs/README.md`、`tests/vcs-check/README.md`
- **v1.1 の入力** (2026-12-22): plan.md **v1.10** (§4.1、§4.5、§4.7、§4.9、§13.3)、plan-review.md の「v1.9 のレビュー」E 節、STATUS の決定事項ログの 2026-12-22 の行。
- 状態: **v1.1** (ドキュメントのみ。テスト入力の SV は本書の中に下書きとして載せた。リポジトリのテストコードと設計集は各実装タスクが書く)
- ユーザ確認 U-1〜U-5 は 2026-12-15 に回答済み (すべて推奨どおり)。結果は §11。

## 改訂履歴
| 版 | 日付 | 内容 |
|---|---|---|
| v1 | 2026-12-15 | 初版。受け入れ基準は plan §10 の 27 個 (共通 9、M2a 9、M2b 9) と本書の補助 4 個 (REG-1〜REG-3、UN の M2a 部分) の計 31 個。テスト項目 M2-TC1〜TC78 (78 項目)。強度の組み合わせの期待値表 (付録 A の 7 例 + 30 例)、スイッチ網の総当たりの期待値 (12 網) を独立に計算した (§6、§7)。質問 Q-1〜Q-10 (§13) |
| v1.1 | 2026-12-22 | M2-T20b。**(1) スイッチ網の定義の作り直し** (plan §4.9 v1.10「負けた値は通らない。引き分けは両方通る」): 方針 4、N-1、TC21、TC28、§7.1 を書き直し、「源ごとの伝搬」「端の点の伝搬」の記述を消した。§7.2 に W-13〜W-42 を追加。W-1〜W-12 の値は変わらない。TC28 の 5「網の中の trireg (W-12)」は誤りで、W-11・W-18・W-30 に訂正。**(2) M2-T14a-slot**: 枠は駆動するビットの範囲だけ (TC8、TC23、TC40、TC41、CR-8)。**(3) M2-T16a**: `%v` の 1 側だけの範囲は強い方が先 (`631`。Q-8 は確定済みの値)、`--delays` は後に書いたものが有効 (TC57)、`inout` の既定値は `SM0035` (TC43)。**(4) trireg**: 常に `Strength` 形式、曖昧な駆動の規則 (v1.5・v1.6)、`force` → `release` の電荷 (TC26、TC31、TC32)。**(5) 幅の違う入力・出力ポート**は連続代入 (TC42、V-89)。**(6) 受け入れ基準**: U-1〜U-5 の回答、VC-2 の範囲 (V-132 まで)、`%v` を使う設計の本数の制限の廃止、`svsim_pending` の設計が 0 本、網の性能 (TC79、新規) を反映。§10 に V-119〜V-132 を追加。質問 Q-11〜Q-13 を追加。テスト項目は 79 |

> **方針** (M1-TP と同じ)
> 1. 期待値は **plan.md v1.1 と IEEE 1800 の意味論から導いた**。M2 の実装は存在しない段階で書いており、M1 の実装のコードも読んでいない (読んだのはテストの置き場所の確認のための `crates/*/tests` のファイル名、`corpus/manifest.toml` と既存の README だけ)。
> 2. 規格の本文はこの環境から参照できない (M2-P・M2-R と同じ。Web 検索でも 1364/1800 の本文は得られず、得られたのは強度の順序と「同じ強さの逆の値は X、違えば強い方」という二次資料だけ)。
>    条番号は plan.md 冒頭の注記の確度に従い、第 3 階層の番号は「(推定)」の扱いを引き継ぐ。**記憶に頼った期待値には「(記憶)」と書き、必ず VCS 確認項目 (V-n) と組にした**。
> 3. **強度の組み合わせは D-4 (マネージャ決定) により plan §3.2 の「取りうる値の集合」の定義が sv-sim の仕様**である。本書の §6 の表は、その定義を本エージェントが plan の文章だけから Python で書き直して計算した (実装・参照モデル (T2) とは独立な第 3 の計算)。
>    120 通りの全 3 つ組で交換則・結合則が成り立つことも同じ計算で確かめた (wire/wand/wor とも反例 0)。
> 4. スイッチ網の期待値 (§7) は、v1 では「源ごとの伝搬」の総当たりを独立に書いて計算した。この定義は誤りと分かり (M2-T11 のレビュー B-1)、plan v1.9 で作り直された。v1.1 の値は plan §4.9.7・§13.3 の表の値で、2026-12-22 に参照モデル `svsim_logic_ref::switch_net` (T11b-ref、性質だけから書いた別個体の実装) と照合した範囲を §7.1 に書いた。**本エージェントが独立に計算した値ではない**。
> 5. 規格で決まらない挙動・実装で分かれる挙動は「**暫定 [V-n]**」と書いた。VCS の結果が出たら、その期待値だけを差し替える (M1 と同じ。不合格の理由にはしない)。
> 6. 計画に書かれていない細部・計画の記述どうしの食い違いは、期待値を決めずに §13 に質問 (Q-1〜Q-10) として挙げた。暫定の期待値を書いたものは「(Q-n の暫定)」と書いた。

---

## 1. テストの種類と配置

| 種類 | 記号 | 内容 | 置き場所 (plan §13.1 の担当ファイル。ファイル名は仮称) |
|---|---|---|---|
| 単体テスト | U | 公開 API の動作 | 各 crate の `src/**` の `#[cfg(test)]`、`tests/*.rs` |
| ゴールドテスト | G | 規格・計画から導いた固定値 (強度の表、`%v` の文字列、MIR のテキスト表示、診断) | 各 crate の `tests/` |
| 性質ベーステスト | P | proptest (svsim-logic と同じ) による性質 (結合則、`Res4` と強度の解決の等価性、層 1 = 層 2、順序に依らないこと) | `svsim-logic/tests/`、`svsim-runtime/tests/` |
| 参照モデルとの差分 | F | `svsim-logic-ref` (別個体、T2) と svsim-logic / runtime の全件・ランダムの比較 | `svsim-logic/tests/diff_strength.rs`、`svsim-runtime/tests/net_switch_diff.rs` |
| E2E (SV ソース) | X | SV ソースを `svsim run` で実行し、**本書が規格・計画から導いた期待出力** (Icarus ではない) と比べる | `crates/svsim-cli/tests/e2e_m2a.rs`・`e2e_m2b.rs`、入力は `tests/e2e-m2/<名前>.v` と `.expected` (Q-6) |
| 差分テスト (Icarus) | D | 設計集 `tests/designs/m2a_*`・`m2b_*` を sv-sim で実行し、Icarus の期待出力と比べる | `crates/svsim-cli/tests/diff_designs.rs` (既存。Icarus 不要) |
| 外部ツール (CI) | I | `icarus-golden`・`icarus-designs`・`icarus-vcs-check` | `.github/workflows/ci.yml` |
| コーパス | C | ivtest (Compare 込み) と sv-tests | `svsim-corpus run ...`、CI `corpus-parse` |
| 決定性 | R | 2 回実行、6 実行順、`content_hashes`、スナップショット | `svsim-cli/tests/{determinism,snapshot}.rs`、`svsim-runtime/tests/` |
| 性能 | B | release、3 回の中央値 | `svsim-cli/tests/perf.rs` の `#[ignore]` テスト |
| 静的検査 | S | grep・コードの表・ドキュメントの確認 | 手順 |
| 手動 | M | CI の画面、ユーザへの受け渡し、VCS での実行 | 手順 |

**トレーサビリティの規約** (M1 と同じ)
- テスト関数名に TC ID を小文字で入れる (例 `tc14_comb_appendix_a6_pul_plus_pu1`)。1 つの TC を複数の関数で実装してよい。
- ゴールドのコメントに条番号 (`// IEEE 1800-2023 §28.12`) を書く。暫定は `// [要VCS確認 V-n] 暫定`、記憶は `// (記憶)`。
- 設計集・E2E の SV ファイルの先頭コメントに、TC ID と条番号を書く。

**M2 で行わないもの**: Verilator との比較 (M1 と同じ。CI ジョブを作らない)、拡張 VCD (§21.7.3)、UDP の評価 (U-3 が (c) でない限り)、ファイル I/O を含むスナップショット (plan §14.3)、高速モード (M11)。

---

## 2. 実行環境と外部ツール

| ツール | 用途 | 必須の TC |
|---|---|---|
| rustup + Rust 1.97.0 (`rust-toolchain.toml`、rustfmt / clippy) | 全般 | 全部 |
| cargo-deny | ライセンス・ソース (無ければ M1-TR と同じく `/tmp` に入れる) | TC1 |
| git 2.x、github.com への HTTPS | ivtest・sv-tests の取得 | TC9, TC54〜TC57, TC76 |
| python3 (標準ライブラリのみ、`-I` で実行) | `summary.json`/`results.jsonl` の集計、ivtest の分母の独立な検算 (§9) | TC9, TC55〜TC57, TC76 |
| gh (REST の `gh api`) | CI の確認、`icarus-designs` の起動 | TC2, TC51, TC72 |
| **Icarus Verilog 12.0** (CI の ubuntu。手元には入れない) | 設計集の期待出力、VCS 確認用テスト集の Icarus 版 | TC51, TC59, TC72, TC78 (CI 上) |
| **Synopsys VCS** (ユーザの業務環境、U-4) | V-79〜V-132 の実行。**M2 の受け入れには結果を要しない** (M1 と同じ。届いたら期待値を差し替える) | TC59, TC78 (手動・ユーザ) |
| Verilator | **不要** | — |
| GNU coreutils / grep / time | 静的検査、時間 | TC3, TC4, TC10, TC11, TC58, TC77 |

---

## 3. 全テストに共通の検査規則

M1-TP §3 の CR-1〜CR-7 (panic しない、スタックを溢れさせない、診断は決定的、コードの形式、時間切れは燃料、`$finish` の行の正規化、終了コード 0/1/2/3) をそのまま適用する。M2 で足すもの:

| ID | 規則 | 根拠 |
|---|---|---|
| CR-8 | **ネットの解決は順序に依らない**。同じ入力で、ドライバの枠・網の節点・スイッチの番号の付け方、`--sched-order` によらずネットの値 (4 値と強度の面) が同じ。例外は、規格が順序を決めない本来の競争だけ (同じ時刻にドライバが 1 つずつ切れる trireg、同時に解放したラッチがどちらに倒れるか) | plan §2.3、§3.2 の 3、§4.7、§4.9.5 |
| CR-9 | **隠れた信号は外に出ない**。ドライバの枠 (`SignalKind::DriverSlot`) と `Hidden` の信号は VCD・`%m`・診断の名前・`$monitor` の出力に現れない | plan §12 (VCD の行)、§4.10 |
| CR-10 | **M1 の形は変わらない**。§4.2 の条件を満たすネットが無い設計 (M1 の設計集 40 本すべて) の MIR のテキスト表示は、規則 (5) の局所番号の追加を除いて M1 と同じで、`inst_slots` は同じ信号を指す | plan §13.3 T14a、§14.3 |
| CR-11 | 期待値の「暫定 [V-n]」は VCS の結果で差し替える。差し替えでの変化は不合格の理由にしない。ただし sv-sim の実行結果が「本書の暫定」と違うときは不合格 (実装が計画からずれた) | M1-TP 方針 3 |
| CR-12 | `%v` の期待文字列は §6.4 の書式 (記憶 [V-80]) で書く。書式だけが違う (強度の範囲は同じ) 場合は書式の不合格として別に数え、値の不合格と混ぜない | plan §3.7 |

---

## 4. 受け入れ基準とテスト項目の対応表

### 4.1 共通 (M2a と M2b の両方で確認。plan §10.1)
| 受け入れ基準 | 内容 (要約) | テスト項目 | 種別 |
|---|---|---|---|
| A-1 | rustc 1.97.0 で build/test `--locked`、fmt、clippy、doc、deny | TC1 | S/U |
| A-2 | CI (既存ジョブ全部) が緑、`corpus-parse` と `icarus-designs` の最新が緑 | TC2 | M |
| A-3 | `#![forbid(unsafe_code)]`、`unsafe` なし、外部 crate の集合が M1 と同じ | TC3 | S |
| A-4 | 診断コードが一意、doc あり、§2.5 の範囲に収まる | TC4 | U/S |
| DET-1 | 全設計 (M1 + M2) を 2 回実行して出力が同じ、`content_hashes` (`SchedState` の要約を含む) が同じ、6 実行順で出力が同じ | TC5, TC6 | R |
| MIR-1 | 検証器が設計集とコーパスの全 MIR でエラー 0 (新しい表・命令・`StrengthOf`・規則 (5)) | TC7, TC8 | U |
| SV-1 | sv-tests の回帰の禁止 (Preprocess 918/924 以上、S-1 129/137 以上、`Unexpected` 0、panic 0、時間切れ 0) | TC9 | C |
| PERF-1 | M1 の B-11 (100 万サイクルのカウンタ) が M1 の HEAD の 1.2 倍以内 | TC10 | B |
| PERF-3 | (1) は M2a、(2)(3) は M2b (下の表) | TC11, TC77 | B |
| **REG-1〜REG-3** (本書が足す補助基準。**Q-4**) | M1 の受け入れの数値を落とさない (下の表) | TC12 | D/C/X |

**補助の回帰基準 REG** (plan §9.2〜§9.3 と §14.3 の「回帰」を受け入れの形にしたもの。Q-4 でマネージャに採否を確認。採らない場合も TC12 は記録として実行する)
| ID | 内容 |
|---|---|
| REG-1 | M1 の設計集 40 本が、M1 と同じ判定 (Icarus と一致、または同じ `known_diff`) のまま。6 実行順で出力が同じ。VCD の比較も同じ |
| REG-2 | VCS 確認用テスト集の M1 の行 (V-1〜V-78) が sv-sim の実行で `DIFF` 0 (M1-TR の B-10 と同じ: `MATCH` 以外は `NOEXP` だけ)。ただし M2 で暫定を変えると plan に書かれた行 (V-55 の多重ドライバ: `UN0302` → 解決の値 `X5`) は新しい暫定のとおり (V-55 は `NOEXP` なので値を目で確かめる) |
| REG-3 | ivtest: Compare を除いた段階判定 (Preprocess〜Simulate) の `AsExpected` が、基準の計測 (T4) の値から減らない (減ったものはすべて理由を記録)。最終判定の `Unexpected` が基準の計測から増えない (増えたものは理由を記録) |

### 4.2 M2a (plan §10.2)
| 受け入れ基準 | 内容 (要約) | テスト項目 | 種別 |
|---|---|---|---|
| N-1 | 強度: 参照モデルとの差分全件一致 (付録 A の 7 例を含む)、結合則・交換則の全 3 つ組、`Res4` との等価性、**スイッチ網の参照モデル (T11b-ref、`settle_network`) と runtime の差分が全件一致** (`wand`/`wor` と制御 x/z があって作業量の上限を超えた部分だけは「範囲を含み、4 値は同じか x」)、§7.2 の固定の網が両方で一致 | TC13〜TC21 | U/G/P/F |
| N-2 | runtime の単体テスト (ネット種別、順序、部分代入、解く範囲、配列、遅延と慣性、trireg、tran 網、ゲート、強度だけの変化、発振、時刻 0、世代) | TC22〜TC31 | U |
| N-3 | 上書き (`force`/`release`、`assign`/`deassign`、優先、追従、すぐ効く、release 後、定数の右辺、2 インスタンス) | TC32〜TC35 | U/X |
| N-4 | elab/mirgen: `inout` のコラプスと別名、ネット型の違う接続、`uwire`・変数の多重ドライバ、R-4、`unconnected_drive`、単位のゴールド、規則 (5)、U-5 | TC36〜TC43 | U/G |
| DT-2 | M2a の設計集 (必須 16 項目、15 本以上。2026-12-22 の時点で 47 本) が期待出力と一致、VCD 3 本以上。**`svsim_pending` の設計が 0 本** (Q-12) | TC50, TC51 (+ 支援: TC44〜TC49) | D/X/I |
| IV-1 | ivtest の Compare が動き、基準の計測と `ivtest-m2` が記録され、M2a の目標 (U-2 の回答: 70%) を満たす | TC54〜TC56 | U/C |
| DET-2 | スナップショット 3 本 (遅延の予約・有効な `force`・trireg の保持)、復元直後の `SchedState` が `==` | TC52 | R |
| PERF-2 | 8 個のトライステート (`Res4`) 100 万回 5 秒以内、pullup + open-drain 4 個 100 万回 10 秒以内、PERF-3 (1)。加えて、網とゲートの鎖の費用が段数に比例すること (TC79。M2-T11c を M2a の受け入れの前に行う、2026-12-22 マネージャ決定。数値は Q-11) | TC53, TC11, TC79 | B |
| VC-2 | V-79〜V-132 の M2a の項目がテスト集にあり、Icarus で流れ、sv-sim で全行 `MATCH` (plan §10.2 の文は V-118 までのまま) | TC59 | S/I/X |
| (UN の M2a 部分) | §1.4 の M2a の `UN` が出ない (UN-1 の前半。M2b の受け入れで全体を判定) | TC58 | U/X |

**支援項目** (M1 と同じ扱い: 受け入れ基準に直接は書かれていないが、Icarus と sv-sim が同じ誤りをする場合に備え、規格・計画から独立に期待値を導いた E2E): TC44 (open-drain)、TC45 (双方向バス)、TC46 (配線論理・tri0/tri1/supply)、TC47 (tran・MOS)、TC48 (ゲートと遅延)、TC49 (`%v`)、TC57 (遅延の選択のオプション)。
**これらの失敗も M2a の不合格とする** (DT-2 の内訳)。ただし暫定 [V-n] の値が VCS の結果と違うと後で分かった場合は、期待値の差し替えで扱う。

### 4.3 M2b (plan §10.3)
| 受け入れ基準 | 内容 (要約) | テスト項目 | 種別 |
|---|---|---|---|
| H-1 | generate (ループ・条件・case・入れ子・名前・直接の入れ子、genvar の重複、階層名、特殊化の共有、generate の中のドライバが M2a と同じ表 (R-9)) | TC60〜TC63 | U/G/X |
| H-2 | インスタンスの配列 (モジュール・ゲート)、`defparam`、上向き・別トップ、パラメータの階層名、選択付きの階層名 | TC64〜TC67 | U/G/X |
| H-3 | `disable` と代入内のイベント制御 | TC68, TC69 | U/X |
| H-4 | ファイル I/O・`$writemem`・数学関数、U-3 が (b) なら UDP の定義のパースとインスタンスの `UN` | TC70, TC71 | U/X/G |
| DT-3 | M2b の設計集 (必須 15 項目、15 本以上) が一致、VCD 3 本以上 | TC72 | D/I |
| IV-2 | ivtest の M2b の目標 (U-2) | TC76 | C |
| UN-1 | §1.4 の「M2 の後」の欄のとおり | TC73 | U/S/X |
| PERF-3 | (2)(3) | TC77 | B |
| VC-3 | V-79〜V-118 の M2b の項目がテスト集にあり、全行 `MATCH` | TC78 | S/I/X |

**支援項目** (M2b): TC74 (generate・配列・defparam の E2E)、TC75 (`disable`・代入内イベントの E2E)。失敗は M2b の不合格。

### 4.4 U-1 (分割) の回答による使い方
**回答は (1)** (2026-12-15)。(2)・(3) の行は経緯として残す。

| 回答 | 受け入れの判定 |
|---|---|
| (1) 分ける・M2a が先 (推奨) | §4.1 + §4.2 で M2a、§4.1 (もう一度) + §4.3 で M2b。M2b の受け入れでは M2a の全 TC をもう一度流す (回帰) |
| (2) 分ける・M2b が先 | §4.1 + §4.3 で M2b を先に判定。ただし **TC63 (generate の中のドライバ・ゲート・pull・inout) と TC72 の必須項目 (15) (パッドの配列) は M2a の機能を使うので M2a の受け入れに回す**。TC30 (`ActiveItem` の世代) と TC68 の強制終了の部分は M2b の受け入れで判定する (T10/T12 の該当部分が M2b に移るため) |
| (3) 分けない | §4.1〜§4.3 を合わせて 1 回で判定 (共通は 1 回)。表の項目は変えない |

---

## 5. テスト項目の詳細

### 5.1 共通

#### M2-TC1 ビルド・静的検査一式 (A-1)
- 手順:
  ```
  cargo build --workspace --locked && cargo test --workspace --locked
  cargo test --workspace --release --locked
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
  RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
  cargo deny check licenses bans sources
  ```
- 期待結果: すべて終了コード 0。`FAILED` なし。`#[ignore]` は理由付きのものだけで、受け入れに関わるもの (性能、PERF-2/3、ivtest が要るもの) は別の TC で実行する。
- 根拠: plan §10.1 A-1、§13.1 の完了条件。担当: 全タスク。実行: 自動 (CI) + 受け入れ時に手元で 1 回。

#### M2-TC2 CI が緑 (A-2)
- 手順: `gh api repos/{owner}/{repo}/actions/runs?branch=<ブランチ>&per_page=10`。プッシュはユーザが手元で行う (STATUS 2026-12-14 (2)) ので、受け入れの前にマネージャがプッシュを依頼する。`icarus-designs`・`corpus-parse` は `workflow_dispatch` で起動 (M1-TC40 と同じ)。
- 期待結果: 最新の push の実行で全ジョブ `success`。`icarus-designs` が新しい設計 (`m2a_*`・`m2b_*`) を含めて PASS、`changed=0`。`icarus-vcs-check` の失敗は「意図したコンパイルエラーの項目」だけ。
- 根拠: plan §10.1 A-2。担当: マネージャ。実行: 手動 (M)。

#### M2-TC3 unsafe の禁止と依存の集合 (A-3)
- 手順:
  ```
  for f in crates/*/src/lib.rs crates/*/src/main.rs; do grep -L 'forbid(unsafe_code)' "$f"; done
  grep -rnw unsafe crates --include='*.rs' | grep -v 'forbid(unsafe_code)'
  git diff <M1 完了のコミット> HEAD -- Cargo.lock | grep -E '^[+-](name|version) = '
  ```
- 期待結果: 1 つ目は空。`unsafe` は M1 の許可リスト (`svsim-logic/tests/no_alloc_*.rs` の `GlobalAlloc` と注釈の 1 行) と同じ。`Cargo.lock` に外部 crate の追加・版の変更なし (新しい crate も作らない、plan §2.1)。`svsim-runtime` の dev-dependency に `svsim-logic-ref` が増えるのは workspace 内なので可 (T11)。
- 根拠: plan §2.1、§10.1 A-3。実行: 静的検査 (S)。

#### M2-TC4 診断コードの一意性・doc・範囲 (A-4)
- 手順: `cargo test -p svsim-driver --locked codes`。加えて `grep -rhoE 'DiagCode\("[A-Z]{2}[0-9]{4}"\)' crates/*/src | sort | uniq -d` (定義の重複) と、新しいコードが plan §2.5 の担当範囲に入っているかを、`git diff <M1 完了>..HEAD -- 'crates/*/src/codes.rs'` の追加行と §2.5 の表で照合する (python3 の小さなスクリプトでよい)。
- 期待結果: 重複 0。各コードに doc。M2 で足したコードがすべて §2.5 のどれかの範囲に入る (範囲外があればマネージャ承認の記録があること)。`UN0201` 等の M2 で出さなくなったコードは定義を残し doc に「M2 で欠番」と書かれている (plan §1.4、M1 の `UN6001` と同じ扱い)。`UN0218` の doc とメッセージに `%v` が無い (m-23)。
- 根拠: plan §2.5、§1.4、§10.1 A-4。実行: 自動 + 静的検査。

#### M2-TC5 決定性: 2 回の実行と `content_hashes` (DET-1)
- 手順: `cargo test --release -p svsim-cli --test determinism -- --nocapture` (既存のテストに M2 の設計を足す)。対象は M1 の設計集 40 本 + M2 の設計集全部 + §5 の E2E の入力全部。
- 期待結果: 2 回の実行で標準出力がバイト一致。終了時の `content_hashes` が一致し、**`SchedState` の要約 (遅延の予約の表、上書きの表、切り離したスレッドの集合のハッシュ) を含む** (m-17)。`--jobs 1/4` で出力が同じ。
- 追加の検査 (単体): `content_hashes` が `SchedState` の要約に敏感であること — 同じアリーナで遅延の予約が 1 つ違う 2 つの状態のハッシュが違う (要約が常に定数になっていないことの確認)。
- 根拠: plan §10.1 DET-1、§2.3。担当: T10 (要約)、T19a/T19b (接続)。実行: 自動 (R)。

#### M2-TC6 決定性: 6 実行順 (DET-1、CR-8)
- 手順: `cargo test --release -p svsim-cli --test diff_designs -- --nocapture` (fifo、reverse、shuffle 1/2/3/0xdeadbeef)。E2E の入力も同じ 6 順序で流す (`e2e_m2a.rs` が各順序で実行)。
- 期待結果: 全設計で 6 順序の出力が同じ。`order_dependent` は M1 と同じ規則 (理由と `known_diff` 必須) で、M2 の設計集には**新しい `order_dependent` を作らない** (設計側の競合は設計を直す)。
- 特に見る形: 同じ時刻に複数のドライバが変わる多重ドライバのネット (解決の結果は順序に依らない)、ゲートとスイッチ網が同じ時刻に起きる設計 (§4.4 の 5 の順)、`force` と連続代入が同じ時刻に書く設計。
- 根拠: plan §10.1 DET-1、§4.4。実行: 自動 (R)。

#### M2-TC7 MIR の検証器: 全 MIR でエラー 0 (MIR-1)
- 手順: `cargo test -p svsim-mirgen` (設計集の MIR を作って検証する既存のテスト `design_designs` 等に M2 の設計を足す)。コーパス: ivtest・sv-tests の `results.jsonl` で検証器のエラー (`DR0010`) を検索。
- 期待結果: 設計集 (M1 + M2)・E2E の入力・コーパスで検証器のエラー 0。
- 根拠: plan §10.1 MIR-1。担当: T3a/T3b (検証器)、T14a〜T17 (生成)。実行: 自動。

#### M2-TC8 MIR の検証器: 否定テスト (MIR-1)
- 目的: 新しい検査が実際に誤りを捕まえること。手で壊した MIR を検証器に通し、それぞれ 1 件以上のエラーになることを確かめる。
- 入力と期待結果 (各 1 件以上のエラー):
  | # | 壊し方 | 根拠 (plan) |
  |---|---|---|
  | 1 | `NetUnit.members` が `NetTable.members` の範囲外 | §4.1 |
  | 2 | `UnitMember` のビット範囲 `[bit_lo, bit_lo+width)` が信号の幅を超える (幅 64 の信号に bit_lo 60、width 8) | §4.1 |
  | 3 | 配列のネットの `UnitMember.elem` が要素数以上 | §4.1、R-7 |
  | 4 | `UnitTap.slot` が存在しない `DrvSlotId` | §4.1 |
  | 5 | `DriverSlot.sig` の `SignalKind` が `DriverSlot` でない | §4.1 |
  | 6 | 規則 (5) の局所番号の `Sel` に配列の要素の選択がある | §4.3 |
  | 7 | `Inst::OverrideWrite` が `ProcKind::Override` 以外の本体にある | §5.1 |
  | 8 | `SysArg::StrengthOf` が `%v` に対応しない引数の位置にある (`%b` の位置) | §3.7、R-3 |
  | 9 | `GateInfo.pins` の出力のピンの `out` が `None` | §4.10 |
  | 10 | `OverrideSiteId` が特殊化の `SpecInfo.overrides` の範囲外 | §5.1、R-8 |
  | 11 | (M2b) `Inst::Spawn` の子が `ProcKind::Detached` でない | §5.3 |
  | 12 | (M2b) `Terminator::Disable` の対象の `RegionId` が範囲外、`Region.blocks` が昇順でない | §5.2 |
  | 13 | `ResMode::Res4` の単位が `comp: Some` (スイッチ網の中は `Strength` のはず) | §4.9 |
  | 14 | `supply0`/`supply1` の単位が `Res4` (常に `Strength`、m-5) | §3.4 |
- 正の例: M1 の MIR を作るテストが全部通り、M1 の設計の `NetTable` が空であること (T3a の申し送り)。
- 根拠: plan §13.1 T3a/T3b の検証器の項目。担当: T3a、T3b。実行: `cargo test -p svsim-mir --test verify` / 自動 (U)。
- **v1.1 で足した誤りの種類** (plan §4.1、§4.9.4。1 つずつ入れた MIR が拒否されること):
  (a) タップの範囲が枠か単位の幅を超える、(b) `slots[k].bit_lo + slot_bit_lo` のビットが、単位のビット `unit_bit_lo` のメンバでない、(c) `bit_lo + 枠の幅` が対象を超える、
  (d) `Rail` の単位が `Supply0`/`Supply1` でない・`Strength` でない・`comp` を持つ・`bit` が単位の幅を超える、(e) 反対の側を supply の強さで駆動しうるドライバか、`force` の対象のメンバがある supply を `Rail` にしている、
  (f) 両端とも `Rail` のスイッチ、(g) `Node` の番号が同じ網の範囲の外、(h) 遅延のある単位で `force` の対象か `tri0`/`tri1` なのに `Res4`、(i) `trireg` が `Res4`。

#### M2-TC9 sv-tests の回帰の禁止 (SV-1)
- 手順: `svsim-corpus run sv-tests --out <dir>` (release)。`summary.json` を python3 で集計。
- 期待結果: 全段で panic 0・Timeout 0。Preprocess の段階判定 `AsExpected` ≥ 918/924。`sv-tests-m1` の部分集合の Parse ≥ 129/137。全段の `Unexpected` 0。
  Elaborate/Simulate の段階判定の件数を記録し、chapter-6.6、10.6、23、27、28 の件数を別に出す (目標なし。M1 の値 (Elaborate 91/820、Simulate 25/307) からの増減を書く)。
- 根拠: plan §9.3、§10.1 SV-1。実行: 自動 (C)。M2a・M2b の受け入れでそれぞれ 1 回。

#### M2-TC10 性能: 縮退の確認 (PERF-1)
- 手順: 同じマシンで、(a) M1 完了のコミットの release ビルド、(b) 受け入れ対象の HEAD の release ビルドで、M1 の B-11 のテスト (`cargo test --release -p svsim-cli --test perf counter_1m_cycles -- --ignored --nocapture`) を交互に 3 回ずつ実行し、中央値を取る。基準のコミットは Q-5。
- 期待結果: (b) の中央値 ≤ 1.2 × (a) の中央値。参考: M1-TR の値は 0.680 秒 (Xeon W-1370P)。
- 根拠: plan §10.1 PERF-1、§4.4 の 4 (m-12)、§13.3 T10 (Plain の経路に分岐 1 つ)。担当: T10、T19a。実行: 手動 + `#[ignore]` テスト (B)。

#### M2-TC11 性能: 解く範囲が書いたビットに限られること (PERF-3 (1)、M2a)
- 入力 (下書き):
  ```verilog
  // M2-TC11 PERF-3(1)  plan §4.4 の 1、R-7
  module top;
    reg  [1023:0] src; reg a, b; wire [1023:0] n;
    assign n[1022:0] = src[1022:0];   // 単位の外 (直接) … ただし同じドライバが n[1023] を書かないこと
    assign n[1023] = a;               // n[1023] は 2 ドライバ
    assign n[1023] = b;
    integer i;
    initial begin
      a = 0; b = 0; src = 0;
      for (i = 0; i < 1000000; i = i + 1) begin src[i % 1023] = ~src[i % 1023]; #1; end
      $display("%b", n[1023]);   // 0
      $finish;
    end
  endmodule
  ```
  変種: 1 つの `assign n = src;` (1024 ビット全部) と `assign n[1023] = a;` の 2 ドライバ (plan §4.2 の「単位の範囲と直接の範囲の両方に掛かるドライバ」の形)。
- 期待結果: 出力 `0`。release で 5 秒以内 (両方の変種)。実測値を test-report に記録。変種 2 で、1 回の `store` で解く単位の幅が 1 (n[1023] の単位) か、タップ 1 つの単位の書いたビットだけであることを、runtime の計測用カウンタ (あれば) か時間で確かめる。
- 根拠: plan §10.1 PERF-3 (1)、R-7。担当: T10、T19a。実行: `cargo test --release -p svsim-cli --test perf perf3_1 -- --ignored` (B)。

#### M2-TC12 回帰の禁止 (REG-1〜REG-3)
- 手順:
  1. REG-1: `cargo test --release -p svsim-cli --test diff_designs -- --nocapture` の M1 の 40 本の行を、M1-TR の結果 (40 本、6 順序で同じ、`known_diff` は `b1_static_task_repeat`・`display_formats`・`sformat_swrite`・`monitor_strobe` の 4 本) と比べる。
  2. REG-2: `cargo test --release -p svsim-cli --test vcs_check -- --nocapture` で `provisional.txt` の M1 の行が `DIFF` 0。
  3. REG-3: TC55 の基準の計測と、受け入れ時の計測 (TC56/TC76) を case ID ごとに突き合わせる (python3)。
  4. M1 の B-4 (スケジューラ) の単体テスト (`svsim-runtime/tests/sched_*.rs`) と M1 のスナップショットのテスト (`snapshot.rs` の 6 設計) が変更なしで通る (`ActiveItem` への変更、plan §14.3)。テストファイルの差分が無いことを `git diff <M1 完了> -- crates/svsim-runtime/tests/sched_*.rs` で確かめる (変えた場合は理由がタスクの報告にあること)。
- 期待結果: 1〜4 がすべて成り立つ。REG-3 で外れたケースはすべて理由付きで一覧。
- 根拠: plan §9.2 (回帰の禁止)、§9.3、§14.3。実行: 自動 + 集計。

### 5.2 M2a — 強度付きの値 (N-1、`svsim-logic::strength`、T1・T2)

#### M2-TC13 強度の尺度・`SVal`・`value_kind`・`from_logic`・`to_logic` (§28.11、§21.2.1.5)
- 入力と期待結果:
  1. `Strength` の順序: `HighZ < Small < Medium < Weak < Large < Pull < Strong < Supply`、番号 0〜7 (§28.11、二次資料で確認済み)。
  2. `SVal::new(lo, hi)` は `lo ≤ hi ≤ 14` だけ作れる (不正な値を作れない API。debug の `debug_assert` か `Option`)。全 120 通りを列挙できる。
  3. `value_kind` の 120 通り: §6.1 の規則 (hi < 7 → 0、lo > 7 → 1、[7,7] → Z、lo < 7 = hi → L、lo = 7 < hi → H、lo < 7 < hi → X) の全件。件数の検算: 0 が 28、1 が 28、Z が 1、L が 7、H が 7、X が 49 (計 120)。
  4. 16 位置 (HiZ0・HiZ1 を分ける) で表した場合との対応 (m-1): 16 位置の範囲を 15 位置に写したとき、`value_kind` と §6 の `comb` の結果が変わらない (T1 の単体テスト)。
  5. `from_logic(v, d)` の 4 × 25 (s0, s1 ∈ {Supply, Strong, Pull, Weak, HighZ}) の全件: 0 → 点 (s0 の 0)、1 → 点 (s1 の 1)、z → HiZ、x → hull(0 の結果, 1 の結果)。固定の例:
     | v | d | 期待 (`%v`) |
     |---|---|---|
     | 0 | (strong0, strong1) | St0 |
     | x | (strong0, strong1) | StX |
     | 1 | (strong0, highz1) | HiZ |
     | x | (strong0, highz1) | StL ([St0, HiZ]) |
     | 0 | (highz0, pull1) | HiZ |
     | x | (highz0, pull1) | PuH |
     | x | (pull0, weak1) | 53X ([Pu0, We1]) |
     | x | (supply0, supply1) | SuX |
     | z | (任意) | HiZ |
     `(highz0, highz1)` は sema のエラーなので `from_logic` に渡らない (渡ったときの挙動は規定しない。panic してもよいかは T1 の doc に書く)。
  6. `to_logic`: 0 → 0、1 → 1、Z → z、X → x、**L・H → x** 暫定 [V-79]。
- 根拠: §28.11、§28.12、§21.2.1.5 (推定)、plan §3.1、m-1。担当: T1。実行: `cargo test -p svsim-logic --test strength_golden` / 自動 (G)。

#### M2-TC14 組み合わせ `comb` の固定の例 (§28.12、D-4)
- 入力と期待結果: **§6.2 の表の全行** (付録 A の A-1〜A-7 と追加の 30 例)。`wire`/`wand`/`wor` の別を守る。
- 根拠: §28.12.1〜§28.12.4 (推定)、§6.6 Table 6-2〜6-4、plan §3.2 (D-4)。A-6・A-7 は暫定 [V-113]・[V-114]。`wand`/`wor` の強さの違うドライバは暫定 [V-82]。
- 担当: T1 (固定のテスト)、T2 (参照モデルでも同じ表)。実行: `cargo test -p svsim-logic --test strength_golden` / 自動 (G)。

#### M2-TC15 交換則・結合則の全件 (§3.2 の 3)
- 入力: 3 種 (`Wire`、`Wand`、`Wor`) × 120 × 120 (交換則)、× 120 × 120 × 120 (結合則、計 518 万組/種)。
- 期待結果: 反例 0 (本エージェントの独立な計算でも 0)。反例が出た場合は plan §3.2 の 3 に従い、例を報告に書いてマネージャ判断 (その時点で TC15 は「切り替え済みで、N 個の計算と N ≤ 4 の総当たりの差分が一致」に読み替える)。
- 実行時間: release で数秒の見込み。debug で遅い場合は `#[ignore]` にして受け入れで release 実行 (理由を doc に)。
- 根拠: plan §3.2 の 3、§10.2 N-1。担当: T1。実行: `cargo test --release -p svsim-logic --test strength_props` / 自動 (P)。

#### M2-TC16 強度の減衰 (§28.13、§28.14 Table 28-8)
- 入力と期待結果: `reduce_nonresistive` と `reduce_resistive` を全 120 値に適用。範囲の両端に適用する。
  | 入力の強度 | nonresistive (記憶) | resistive (Table 28-8、記憶) |
  |---|---|---|
  | supply | strong | pull |
  | strong | strong | pull |
  | pull | pull | weak |
  | large | large | medium |
  | weak | weak | medium |
  | medium | medium | small |
  | small | small | small |
  | highz | highz | highz |
  固定の例: `reduce_resistive(StX)` = PuX、`reduce_resistive(StL)` = PuL、`reduce_resistive([Su0, We1])` = [Pu0, Me1] (`53X` ではなく `52X`)、`reduce_nonresistive(SuX)` = StX、`reduce_nonresistive(Su1)` = St1。
- 根拠: §28.13、§28.14 (記憶)、暫定 [V-86]。担当: T1、T2。実行: `strength_golden` / 自動 (G)。

#### M2-TC17 ゲートの真理値 (層 1、§28.4〜§28.9)
- 入力と期待結果:
  1. `gate_nary` (Table 28-3): 各 `GateFn` について入力 2 個・3 個の 4^n 通り全件。**z の入力は x とみなす**。出力は 0/1/x だけ。例: `and(0, z)` = 0、`and(1, z)` = x、`or(1, x)` = 1、`xor(1, z)` = x、`nand(0, x)` = 1、`xnor(z, z)` = x。
  2. `gate_buf` (Table 28-4): buf: 0→0、1→1、x→x、z→x。not: 0→1、1→0、x→x、z→x。
  3. `gate_bufif` (Table 28-5): 4 × 4 × 4 種類。`(strong0, strong1)` の期待:
     | | ctl=0 | ctl=1 | ctl=x | ctl=z |
     |---|---|---|---|---|
     | bufif1, data 0 | HiZ | St0 | StL | StL |
     | bufif1, data 1 | HiZ | St1 | StH | StH |
     | bufif1, data x | HiZ | StX | StX | StX |
     | bufif1, data z | HiZ | StX | StX | StX |
     | bufif0 | (ctl の 0 と 1 を入れ替え) | | | |
     | notif1, data 0 | HiZ | St1 | StH | StH |
     | notif1, data 1 | HiZ | St0 | StL | StL |
     強度の指定付き: `bufif1 (pull0, weak1)`、data 1、ctl x → WeH、data 0、ctl x → PuL。
  4. `gate_mos` (Table 28-6): nmos/pmos × resistive の有無 × 代表 12 の data × ctl 4。nmos (ctl=1) と pmos (ctl=0) は data を減衰して通す、反対は HiZ、ctl x/z は hull(通した値, HiZ)。
     | 素子 | data | ctl | 期待 |
     |---|---|---|---|
     | nmos | Su1 | 1 | St1 |
     | nmos | Pu1 | 1 | Pu1 |
     | nmos | St0 | 0 | HiZ |
     | nmos | St1 | x | StH |
     | nmos | StX | z | StX |
     | rnmos | St0 | 1 | Pu0 |
     | rnmos | Pu1 | 1 | We1 |
     | rnmos | We0 | 1 | Me0 |
     | rnmos | Pu1 | x | WeH |
     | pmos | St1 | 0 | St1 |
     | pmos | St1 | 1 | HiZ |
     | rpmos | Su0 | 0 | Pu0 |
     | nmos | HiZ | 1 | HiZ |
     | nmos | StL | 1 | StL |
  5. `gate_cmos`: cmos(data, nctl, pctl) = comb(Wire, nmos(data, nctl), pmos(data, pctl))。data St1 で (n,p) = (1,0) → St1、(0,1) → HiZ、(1,1) → St1、(0,0) → St1、(x,1) → StH、(x,0) → St1、(x,x) → StH。rcmos (1,0)、data St1 → Pu1。
- 根拠: §28.4〜§28.9 (記憶)。MOS の制御 x の扱いは暫定 [V-87 と同じ考え]。担当: T1、T2。実行: `strength_golden` / 自動 (G)。

#### M2-TC18 4 値の高速な解決 `Res4` と等価性 (§6.6 Table 6-2〜6-6、§3.4)
- 入力と期待結果:
  1. 2 入力の真理値表 (層 1・層 2):
     | a, b | wire/tri | wand/triand | wor/trior | tri0 (wire の後 z→0) | tri1 |
     |---|---|---|---|---|---|
     | 0,0 | 0 | 0 | 0 | 0 | 0 |
     | 0,1 | x | 0 | 1 | x | x |
     | 0,x | x | 0 | x | x | x |
     | 0,z | 0 | 0 | 0 | 0 | 0 |
     | 1,1 | 1 | 1 | 1 | 1 | 1 |
     | 1,x | x | x | 1 | x | x |
     | 1,z | 1 | 1 | 1 | 1 | 1 |
     | x,x | x | x | x | x | x |
     | x,z | x | x | x | x | x |
     | z,z | z | z | z | **0** | **1** |
  2. 幅 1、63、64、65、128、1000 のワード並列 (層 2) が、ビットごとに層 1 と一致 (proptest)。ドライバ数 1〜8。境界: 幅 64 の最上位ビットと 65 の 65 番目のビットだけが違う入力。
  3. **等価性** (§3.4): 全ドライバが同じ駆動強度 `(s, s)`、bufif/MOS なし、網なしの条件で、`resolve4` の結果 = `to_logic(resolve_strength(from_logic(…)))` (proptest、上の幅)。`s` は supply/strong/pull/weak の 4 種。`tri0`/`tri1` は `s ≥ strong` のときだけ等価 (s = weak/pull では**等価でないこと**も反例で確かめる: weak1 のドライバ 1 個の `tri0` は 4 値の規則では 1、強度の規則では Pu0 に負けて 0 (V-83))。
  4. `Res4 { s }` の強度の読み出し (m-5): `strength_of` は「4 値 + s」、`tri0`/`tri1` の z → 0/1 になったビットは Pu0/Pu1。
  5. アロケーションしない (M0 の `no_alloc_*.rs` と同じ方式で `resolve4` を確かめる)。
- 根拠: §6.6 (Table 6-2〜6-6)、plan §3.4、m-5。担当: T1。実行: `cargo test -p svsim-logic --test resolve4` と `no_alloc_resolve` / 自動 (G/P)。

#### M2-TC19 `%v` の書式 `format_strength` (§21.2.1.5、Table 21-4〜21-6)
- 入力と期待結果: §6.4 の規則の表と、§6.2 の表の右端の列の文字列全部。加えて: HiZ → `HiZ`、[Sm0, Sm0] → `Sm0`、[Me1, Me1] → `Me1`、[La0, La1] → `LaX`、[Su0, HiZ] → `SuL`、[HiZ, Sm1] → `SmH`、[St0, We0] → `630`、[We1, St1] → `631` (Q-8 の暫定)、[Su0, Su1] → `SuX`。
- 根拠: §21.2.1.5 (推定)、Table 21-4〜21-6 (記憶)、暫定 [V-80]。担当: T1 (関数)、T16a (`$display` への接続は TC49)。実行: `strength_golden` / 自動 (G)。

#### M2-TC20 参照モデルとの差分 (§3.8、T2)
- 手順: `cargo test -p svsim-logic --test diff_strength` (T2 が書く。参照モデルは集合の定義の総当たりで、表を使わない)。
- 期待結果 (全件一致): `comb` 3 種 × 120 × 120、`from_logic` 4 × 25、`reduce_*` 120 × 2、`gate_*` の全入力 (TC17 の範囲)、`resolve_strength` と `resolve4` の幅 1/7/8/9/63/64/65/128/1000 のランダム入力 (ドライバ数 1〜6)、結合則・交換則の全 3 つ組、付録 A の 7 例。**強度の面は 1 ビット 1 バイトで 8 ビット/ワード**なので、幅 7/8/9 と 63/64/65 の両方を境界として入れる。
- 根拠: plan §3.8、§10.2 N-1。担当: T2 (別個体。svsim-logic の本体を読まない)。実行: 自動 (F)。

#### M2-TC21 スイッチ網の参照モデルと runtime の差分 (§4.9.1、§4.9.2、§3.8) (v1.1 で書き直し)
- 定義: §7.1。**「負けた値は通らない。引き分けは両方通る」**。
- 手順と期待結果:
  1. **参照モデルの中の照合** (`cargo test -p svsim-logic-ref --test switch_net`、T11b-ref): 性質の総当たり `check_all_solutions` (節点 ≤ 3) と世界の列挙 `solve_network_worlds` の解の集合が、`wand`/`wor` を含む乱数 1,000 網以上で一致。
     §7.2 の W-1〜W-34・W-39・W-40・W-42 の値が一致。検査器 `verify_solution` が、正しい答えを受け入れ、わざと 1 節点を変えた答えを拒否する。
  2. **定義に依らない基準** (W-31、レビューの E-1): `tran`/`tranif` だけ・supply なし・1 種類のネットの乱数の網が、オンのスイッチで縮めた 1 本のネットの §3.2 の解決と全件一致 (制御 x/z はオン/オフの全組の hull)。
     **合わない場合は参照モデルを直さずに報告する** (前回の誤りは、参照モデルが実装と同じ定義を写したために見つからなかった)。
  3. **runtime との差分** (`cargo test -p svsim-runtime --test net_switch_diff`、T11b): 固定の種で 10 万網以上。全スイッチの種類 × 制御 0/1/x/z、`wire`/`wand`/`wor`/`tri0`/`tri1`/`supply*`/`trireg`、`force` を含み、`settle_network` と全件一致。
     **強さを 1〜3 種に絞った生成を半分以上混ぜる** (引き分けの多い網を作るため。一様な乱数では定義の誤りが出にくい)。
  4. 作業量の上限を 0 にした `wand`/`wor` + 制御 x/z の網: 参照モデルの範囲を必ず含み、4 値は同じか x。上限を超えた網の注記 `RT0020` は 1 つの網で 1 回だけ。
  5. 節点 〜200 の `wire` 系・制御が確定した網で、runtime の答えが `verify_solution` に合格する。
  6. 入力を変えずに `solve` をもう 1 回呼んでも、値も電荷も変わらない (電荷・上書きを含む乱数の網)。
  7. 電源: `Rail` を使った網と、supply をふつうの節点として解いた参照モデルが一致。
- 食い違いがあれば、その網を最小化して報告し、どちらに合わせるかはマネージャが決める。
- 根拠: §28.8、§28.13、§28.14 (記憶)、plan §3.8、§4.9.1、§4.9.2、§13.3 (T11b-ref、T11b)。暫定 [V-85〜V-87、V-125〜V-132]。担当: T11b-ref (参照)、T11b (差分)。実行: 自動 (F)。

### 5.3 M2a — runtime のネットの核 (N-2、T10・T11。手で組んだ MIR とモックの Backend)

#### M2-TC22 ネット種別ごとの解決と順序に依らないこと
- 入力と期待結果: 単位 1 個 (幅 1 と 8) に 2〜4 個のドライバの枠を手で組み、枠への `store` の後のメンバの 4 値と強度の面を見る。
  | 種別 | ドライバ | 期待 (4 値 / `%v`) |
  |---|---|---|
  | wire | St0, St1 | x / StX |
  | wire | St0, Pu1 | 0 / St0 |
  | wire | (全部 HiZ) | z / HiZ |
  | wand | St0, St1 | 0 / St0 |
  | wor | St0, St1 | 1 / St1 |
  | wand | We0, St1 | 1 / St1 暫定 [V-82] |
  | tri0 | HiZ のみ | 0 / Pu0 |
  | tri1 | HiZ のみ | 1 / Pu1 |
  | tri0 | We1 | 0 / Pu0 暫定 [V-83] |
  | tri1 | St0 | 0 / St0 |
  | supply0 | St1 (連続代入) | 0 / Su0 暫定 [V-111] |
  | supply1 | (なし) | 1 / Su1 |
  | trireg | St1 → (全部 HiZ) | 1 / Me1 (保持。TC26) |
  - **順序**: 同じドライバの集合を、枠の番号の並びを全順列 (4! = 24) に変えて組み、結果が同じ (CR-8)。
  - 4 値のドライバの枠 (`SlotFormat::Value4`) と強度の枠 (`SlotFormat::Strength`) が混ざった単位でも同じ。
- 根拠: §6.6、§28.12、§28.15、plan §3.3、§4.1。担当: T10。実行: `cargo test -p svsim-runtime --test net_resolve` / 自動 (U)。

#### M2-TC23 部分代入の枠・解く範囲・配列の要素 (R-7)
- 入力と期待結果:
  1. `assign w[3:0] = a;` の枠の**幅は 4 で `bit_lo` = 0** (T14a-slot。v1 の「幅 8 の枠の [7:4] は常に Z」は廃止)。`assign w[6:3] = a;` なら幅 4・`bit_lo` = 3。枠のビット b は w のビット `bit_lo + b` にだけ寄与し、タップの無いビットへの寄与は z。2 個目のドライバ `assign w = b;` (8 ビット) と組み合わせた結果が、ビットごとに wire の規則 (TC18) どおり。
  2. **解く範囲**: 幅 1024 の単位で、枠のビット 5 だけを書いたとき、解く関数が触るビットが [5, 6) とそれを含む単位の範囲だけ (計測用のフック、またはメンバの他のビットを「解くと変わるはずの値」に細工しておき変わらないことで確かめる。`store` の後の他のビットのメンバの値が前のまま)。
  3. 単位の範囲と直接の範囲の両方に掛かるドライバ (plan §4.2): `assign n = src;` (8 ビット) + `assign n[3:0] = t;`。n[7:4] は src[7:4] (タップ 1 つ = 写すだけ)、n[3:0] は 2 ドライバの解決。src[7:4] の変化で n[7:4] の読み手が起きる。
  4. 配列のネット `wire [7:0] m [0:4095]`: 要素 5 だけ 2 ドライバ → 単位は要素 5 だけ、枠は 2 個 (要素 1 個分)。要素 6 への書き込みで単位の解決が走らない。
  5. 変化の検出: 枠の値が変わっても、解いた結果が変わらなければメンバの読み手を起こさない (例: wand で St0 が居るときに他方が 1 → x に変わる)。
  6. **枠の大きさ** (T14a-slot): 1 本の N ビットのバスを、1 ビットずつ N 個のインスタンスが駆動し、全ビットに 2 個目のドライバがある設計で、枠の格納の合計が N に比例する (N² でない)。目安: ff 1 万個の設計の最大メモリ 99 MB (変更前 386 MB。STATUS 2026-12-22)。
  7. インスタンスごとに駆動の位置が違う部分選択 (`.q(bus[0])`・`.q(bus[5])` の同じ特殊化): 本体は 1 つで、それぞれのビットだけが変わる。幅の境界 (63/64/65 ビット目をまたぐ部分選択) と、配列の要素の中の部分選択も同じ。
- 根拠: plan §4.1〜§4.4、R-7。担当: T10。実行: `cargo test -p svsim-runtime --test net_resolve` / 自動 (U)。

#### M2-TC24 強度だけの変化の通知 (R-2、Q-2)
- 入力 (E2E 版の下書き。runtime の単体テストは同じ形を手で組む):
  ```verilog
  // M2-TC24  plan §4.4 の 2 (R-2)、Q-2 暫定 [V-116]
  module top;
    reg en;
    wire n, out2;
    pullup (n);
    bufif1 (n, 1'b1, en);                 // en=0: HiZ、en=1: St1
    rnmos (out2, n, 1'b1);                // n の強度を 1 段下げて通す
    assign (weak0, weak1) out2 = 1'b0;    // We0
    always @(n) $display("%0t @n fired", $time);
    initial begin
      en = 0;
      #1 $display("%0t n=%b %v out2=%b %v", $time, n, n, out2, out2);
      en = 1;
      #1 $display("%0t n=%b %v out2=%b %v", $time, n, n, out2, out2);
      $monitor("%0t mon n=%v", $time, n);
      #1 en = 0;
      #1 $finish;
    end
  endmodule
  ```
- 期待出力 (時刻 0 の `@n` については TC31。時刻 0 に n は X → 1 に変わるので、時刻 0 の評価の後で `@n` が 1 回起きうる。その行は期待から外して比べる (Q-10)):
  ```
  1 n=1 Pu1 out2=x WeX
  2 n=1 St1 out2=1 Pu1
  2 mon n=St1
  ```
  - 時刻 1→2: n は Pu1 → St1 (4 値は 1 のまま)。**`@n` は起きない** (暫定 [V-116])。rnmos のデータ入力は強度を読むので再評価され、out2 は We1 + We0 = WeX (x) → Pu1 + We0 = Pu1 (1) に変わる。
  - 時刻 3: n は St1 → Pu1。`$monitor` は 4 値だけを比べるので**表示しない** (暫定 [V-116])。out2 は x に戻る (表示はしない)。
- 単体テスト版: 強度の面だけが変わったとき、`gate_strength_sens` のゲートと、そのビットを端子に持つ網の `ActiveItem` が入り、静的な感度のプロセス・動的な待ち合わせは起きないことを、モックの Backend の呼び出し記録で確かめる。
- 根拠: plan §4.4 の 2、§4.10、Q-2。担当: T10 (通知)、T11 (ゲートの再評価)、T16a (E2E)。実行: `net_resolve` と `e2e_m2a` / 自動 (U/X)。

#### M2-TC25 遅延: 選び方・慣性・遅延 0・ネットの遅延 (§10.3.3、§28.16、Table 28-9、R-1)
- 入力と期待結果:
  1. `select_delay_scalar` (Table 28-9、記憶): `DelaySpec{rise 2, fall 3, turnoff Some(4)}` で 新しい値 0 → 3、1 → 2、z → 4、x → 2 (= min)。turnoff なし `{2, 3, None}`: z → 2 (= min(rise, fall))、x → 2。1 値 `#5`: 全部 5。暫定 [V-101]。
  2. `select_delay_vector` (記憶、R-1): `{2, 3, Some(4)}` で 4 ビット: 0001 → 0000: 3 (fall)、0000 → 0001: 2、0001 → zzzz: 4、0000 → 0x01: 2 (x を含む → rise)、zzzz → 0000: 3、xxxx → 0000: 3 (Q-9 の暫定)。暫定 [V-99]。
  3. **慣性** (R-1): 連続代入 `assign #5 y = a | b;` 相当の予約の列で、
     | 時刻 | 入力 | 期待される y の変化 |
     |---|---|---|
     | 0 | a=0, b=0 | 5 に 0 (初期値 x から) |
     | 20 | a=1 | 25 に 1 を予約 |
     | 22 | b=1 (新しい値 1 = 予約中の 1) | **何もしない**。y は 25 に 1 (27 ではない) 暫定 [V-115] |
     | 40 | a=0, b=0 | 45 に 0 を予約 |
     | 42 | a=1 | 予約 (0) を取り消し、新しい値 1 = 今の出力 1 なので予約しない。y は 1 のまま (グリッチなし) 暫定 [V-99] |
     | 60 | a=0, b=0 | 65 に 0 |
     | 70 | a=1 | 75 に 1 |
  4. **遅延 0** (m-9): `#0` の連続代入・ゲートは遅延なしと同じ (Inactive にしない)。単体テストでは、予約の表に入らないこと。暫定 [V-99]。
  5. **ネットの遅延と連続代入の遅延の和**: `wire #3 w; assign #2 w = a;` で a が 10 に変わると w は 15 に変わる。暫定 [V-100]。
  6. 予約の取り消しは世代で: 取り消した予約の `ActiveItem::Pending` が未来のスロットから取り出されても何もしない。
  7. 遅延の値の換算 (m-9 (b)): 非定数の遅延の式が X/Z → 0、負の値 (`-1` を整数として) は M1 の `Delay` と同じ換算 (M1 plan §6.1)。`#(1/0)` (0 除算で x) → 0。
- 根拠: §10.3.3 (推定)、§28.16、Table 28-9 (記憶)、plan §4.11、R-1、m-9。担当: T10 (予約・慣性・選び方)、T12 (`DriveDelayed` の換算)。実行: `cargo test -p svsim-runtime --test net_delay` / 自動 (U)。

#### M2-TC26 trireg (§6.6.4、§28.15.2、§28.16.2、m-3)
- 入力と期待結果 (単体。E2E は TC46):
  1. 初期値: X、保持の状態 (`%v` は `MeX`。記憶)。
  2. 駆動の状態: St1 で駆動 → 1 / St1。ドライバが全部 HiZ に → 保持: 1 / **Me1** (既定の電荷強度 medium)。`trireg (small)` → Sm1、`(large)` → La1。暫定 [V-84]。
  3. 減衰: `trireg #(0, 0, 50) t;` で時刻 100 に保持に入る → 150 に x (`%v` の強度は暫定 [V-84]。本書の暫定は `MeX`)。120 に再び駆動されたら 150 の事象は取り消し (値は駆動の値のまま)。
  4. 曖昧な駆動 (m-3): bufif1 (data 0、ctl x) で StL を駆動、電荷は Me1 → 値は hull((d の HiZ 以外の点) = [St0, Sm0], c = Me1) = [St0, Me1] → `%v` `62X`、4 値 x。規則は「d の両端 (HiZ を除く) と電荷の hull に、その結果の 4 値を電荷強度で表した値をもう一度合わせる」(plan §4.7、v1.5・v1.6)。例: 電荷 Me1 を StH で駆動 → [Me1, St1]、電荷 La1 を WeX で駆動 → LaX。同じ駆動のまま解き直しても変わらない (べき等)。電荷はその 4 値 (x) で更新され、次に全部 HiZ になると MeX。暫定 [V-84]。
  5. 保持に入ったのが x の場合の減衰: x のまま (時刻の事象は予約しても値は変わらない)。暫定 [V-84]。
  6. `trireg` の単位は**常に `Strength` 形式** (plan §4.7、v1.3。v1 の「`trireg` の `Res4`」は無くなった)。保持中の強度の読み出しは電荷強度 (Q-7)。
  7. `force` → `release` (W-30、V-125 (d)): ドライバの無い trireg は**上書きの最後の 4 値**を電荷として保つ (0 を保持 → 1 に force → release → 1 / Me1)。z に force → release → x (V-84)。駆動があればその値。
  8. 減衰の起点: 駆動が切れた時刻。`force` があれば `release` の時刻 (0 で切れ、20 で force、40 で release、減衰 50 → 90 に x)。`force` の間は減衰しない。暫定 [V-84、V-125]。
  9. 電荷の共有で値が変わっても、減衰の起点は動かない (0 で切れ、20〜30 で共有 → 50 に x)。減衰した後に共有で値が戻っても、もう一度は減衰しない。暫定 [V-84]。網が要るので TC28 で見る。
- 根拠: §6.6.4、§28.15.2、§28.16.2 (推定・記憶)、plan §4.7、m-3。担当: T10。実行: `cargo test -p svsim-runtime --test net_trireg` / 自動 (U)。

#### M2-TC27 ゲートの評価 (§4.10、T11)
- 入力と期待結果:
  1. 全ゲートの種類で、入力の変化 → `ActiveItem::Gate` → 出力 (直接か枠) が TC17 の真理値どおり。
  2. 出力の強度: `and (weak0, pull1) g(y, a, b)` で y = 1 → Pu1、0 → We0。
  3. 直接書く出力 (`GateOut::Direct`): `and` の既定の強度・1 ドライバのネットは単位を作らない (TC40 のゴールドでも確かめる)。
  4. MOS のデータ入力の強度: データが `Res4 { s = weak }` の単位 → We、単位でないネット → St、強度の単位 → 強度の面。
  5. 入力が式 `and g(y, a & b, c)` → 隠れたネット (`Hidden`) を経由して同じ結果。隠れたネットは VCD に出ない (CR-9)。
  6. 同じ時刻に 1 回の書き込みで起きるものの順: 静的な感度のプロセス (`ProcInstId` 順) → ゲート (`GateId` 順) → 網 (`CompId` 順) → 動的な待ち合わせ (plan §4.4 の 5)。モックの Backend の呼び出し記録で確かめる。
  7. 0 遅延の発振: `not g(n, n);` だけの輪は、初期値 x の否定が x なので x で落ち着く (発振しない。M2-T11 で訂正)。`nand g(n, n, en);` を en = 0 (n = 1) から en = 1 にして輪を閉じる → `RT0002` (Active の再実行の上限) で終了コード 3。`not #1 g(n, n)` は発振するが時間が進むので上限に掛からない (10 刻みで止める)。
  8. ゲートの `queued` の旗: 同じ時刻に入力が 2 回変わっても `ActiveItem::Gate` は 1 個 (出力の計算は最後の入力で 1 回)。
- 根拠: §28.3〜§28.10、plan §4.4、§4.10。担当: T11。実行: `cargo test -p svsim-runtime --test net_gate` / 自動 (U)。

#### M2-TC28 スイッチ網の runtime (§4.9、T11b) (v1.1 で書き直し)
- 入力と期待結果: §7.2 の W-1〜W-42 を手で組んだ MIR で組み、各節点のメンバの 4 値と強度の面が §7.2 の値。W-14 の両端が電源のスイッチは MIR に入れられない (検証器が拒否する) ので除き、除くことは TC40 で見る。
  **スイッチ・節点の番号を並べ替えても、`--sched-order` の 3 種 (`fifo`/`reverse`/`shuffle`) でも同じ値**。加えて:
  1. 制御の変化 (`comp_sens`) で網が再計算される (W-3 の ctl を 0 → 1 → x と変える)。
  2. 網の端子の強度の面だけが変わったとき (R-2) に網が再計算される (W-3 の b の pulldown を外から強度だけ変える形)。
  3. `ActiveItem::Comp` は網ごとに同時に 1 個だけ入っている (`queued`)。取り出した後に制御が変われば、同じ時刻にもう一度入る。
  4. 電荷の共有 (W-11、W-18、W-27、W-39): 暫定 [V-85、V-129]。大きい容量が勝ち、負けた電荷は先に出ない。1 回の `solve` の中で値が落ち着く (W-28)。
  5. 網の中の trireg の保持 (**W-11、W-18、W-30**。v1 の「W-12」は誤り)。減衰は、網の向こうのドライバが切れた時刻から数える (TC26 の 8・9)。
  6. **負けた値は通らない** (W-13〜W-17): 電源を共有する別のインバータに x が漏れない。旧定義 (源ごとの伝搬) の値 (W-13 の c が `StX`、W-16 の o2 が `StX`、W-17 が xxx のまま) が出たら不合格。
  6b. 電源を St のネットで書いた鎖 (§7.2 の V-132): `tranif` の 2 段・3 段は全段 x のまま、1 段と `pmos`/`nmos` の鎖は反転する。3 つの順で同じ。
  7. **互いに制御し合う回路** (W-35): (a) たすき掛けのインバータの同時の解放、(b) トランジスタの NAND の SR ラッチの S = R = 0 → 1、(c) 等化トランジスタつきの SRAM 列に両側 0 を書いて閉じる。
     それぞれ**スカラとベクタ × 3 つの順**で止まり、q ≠ qb になり、その後の書き込みと読み出しが正しい。q がどちらに倒れるかは問わない。
  8. 発振 (W-41): `RT0002` で終了コード 3。ベクタ 1 本で書いた 1,023 段のリングが 10 秒以内に止まる。発振しない長い鎖 (8,192 段) は `RT0002` にならない。
  9. `force`/`release` (W-26、W-30、W-33、W-42): すぐ次の文で解決後の値が読める。上書き中の節点は来た値を中継しない。
  10. ネットの遅延のある節点の `release` は、遅延を使わずに今のドライバで解いた値になる。単独のネット (網の外) は、遅延を通った値に戻る。遅延の途中に `release` したときだけ違いが出る。暫定 [V-125]。
  11. 電源: `Rail` にした supply としない supply で値が同じ。`SuX` になりうる supply と `force` の対象の supply はふつうの節点 (W-25、W-34、W-42)。
- 根拠: §28.8、§28.13、§28.14、plan §4.9、§13.3 (T11b)。暫定 [V-84〜V-87、V-111、V-125〜V-132]。担当: T11b。実行: `cargo test -p svsim-runtime --test net_switch --test net_switch_circuits` / 自動 (U)。

#### M2-TC29 時刻 0 の初期化と評価の順 (§4.12、§4.4 の 6)
- 入力と期待結果:
  1. `tri1 n; always @(posedge n) $display("posedge");` → 時刻 0 に**表示しない** (初期化モードで解くので x → 1 の事象が無い)。暫定 [V-118]。`pullup (p); always @(posedge p)` も同じ。
  2. `tri0`・`supply1`・`pullup` の値は `initial` の最初の文で読める (`initial $display("%b %b", t0, s1)` → `0 1`)。
  3. 入力が変わらないゲート `not g(y, 1'b0);` → 時刻 0 に評価され y = 1 (`initial #1 $display(y)` → 1)。暫定 [V-102]。
  4. 時刻 0 の順: (a) 連続代入・ポート接続、(a') 全ゲート (`GateId` 順)、(a'') 全網、(b) `initial`/`always`。モックで確かめる。
  5. ドライバの枠の初期値: プロセス・ゲートのドライバは X、定数のドライバ (pullup) は定数、ドライバの無いネットは Z、trireg は X。
- 根拠: plan §4.12、§4.4 の 6。担当: T10、T14a。実行: `net_resolve`、`e2e_m2a` / 自動 (U/X)。

#### M2-TC30 `ActiveItem` の世代と M1 の順序 (m-11)
- 入力と期待結果:
  1. スレッド T が Active に入っている間に強制終了され、同じ ThreadId の枠が新しいスレッドに再利用される → 古い要素を取り出しても新しいスレッドは走らない (世代の不一致で捨てる)。未来のスロット・Inactive の要素も同じ。
  2. スレッドだけの設計 (M1 の B-4 のテスト全部) で実行順が M1 と同じ (REG-1 の一部)。
  3. `--sched-order=reverse/shuffle` で、要素の種類 (Thread/Gate/Comp/Pending) によらず同じ規則で取り出す。
- 根拠: plan §4.4 の 3、m-11。担当: T10、T12 (`kill_thread`)。実行: `cargo test -p svsim-runtime --test sched_active_item` / 自動 (U)。

#### M2-TC31 `strength_of` と `%v` の値の出所
- 入力と期待結果: `strength_of(sig, elem, bit)` が、強度の単位 → 強度の面、`Res4 { s }` → 「4 値 + s」、単位でないネット → 「4 値 + strong」(z は HiZ)、`trireg`・`supply*` は常に強度の面、変数 → 「4 値 + strong」。`supply1` → Su1。
- 根拠: plan §3.7、§7、m-5。担当: T10。実行: `net_resolve` / 自動 (U)。

### 5.4 M2a — 上書き (N-3、T12・T14b)

#### M2-TC32 `force`/`release` (ネット・変数・部分選択・連結・階層名) (§10.6.2)
- 入力 (E2E。runtime の単体テストは同じ形を手で組む):
  ```verilog
  // M2-TC32  IEEE 1800-2023 §10.6.2 (推定)。暫定 [V-90〜V-93]
  module child(input i, output o); wire n; assign n = i; assign o = n; endmodule
  module top;
    reg a, b; wire w; reg [3:0] r4, s4; wire [3:0] w4; wire ci, co;
    assign w = a;
    assign w4 = s4;
    child u(.i(ci), .o(co));
    assign ci = a;
    initial begin
      a = 0; b = 0; r4 = 4'h5; s4 = 4'h0;
      #1 force w = 1'b1;     $display("A %b", w);        // A 1   すぐに効く [V-93]
      a = 1; a = 0;
      #1 $display("B %b", w);                            // B 1
      release w;             $display("C %b", w);        // C 0   ネットはすぐドライバの値 (a=0)
      force r4 = 4'h3; r4 = 4'h7; $display("D %h", r4);  // D 3   手続きの代入は効かない
      release r4;            $display("E %h", r4);        // E 3   変数は値を保つ [V-91]
      r4 = 4'h9;             $display("F %h", r4);        // F 9
      force w4[1:0] = 2'b11; $display("G %b", w4);        // G 0011 [V-92]
      s4 = 4'b1100;
      #1 $display("H %b", w4);                           // H 1111
      release w4[1:0];       $display("I %b", w4);        // I 1100
      force w = b;           $display("J %b", w);         // J 0
      b = 1;
      #1 $display("K %b", w);                            // K 1   右辺に追従 [V-93]
      release w;
      force top.u.n = 1'b1;
      #1 $display("L %b %b", co, u.n);                   // L 1 1   階層名
      release top.u.n;
      #1 $display("M %b", co);                           // M 0   (a=0)
      force {w, w4} = 5'b1_0101;                         // ネットの連結
      #1 $display("N %b %b", w, w4);                     // N 1 0101
      release {w, w4};
      #1 $display("O %b %b", w, w4);                     // O 0 1100   (a=0, s4=1100)
    end
  endmodule
  ```
  追加の入力 (v1.1、V-124・V-90。V の番号ごとに VCS 確認用テスト集の `ce124a`・`ce124c`・`ce90d` と同じ形):
  - `force {a, b} = {b, c};` (a、b はネット): c = 1 で a b = `1 1`、c を 0 にすると `0 0` (変わらなくなるまで追従)。
  - `force a = ~a;` (a = 0 から): `RT0002`、終了コード 3。a が x なら x で落ち着く。
  - 左辺に同じネットが 2 回: `force {a, a} = 2'b10;` → 0 (右端のビット)。ポートでつながった 2 つの名前 `force {w, u.i} = 2'b10;` も `0 0`。
  - trireg と網の中のネットの `force`/`release` は TC26 の 7・8 と TC28 の 9・10。

  変数のビット選択を含む連結 (`force {r4[3:2], w} = …`) は「変数のビット選択への force は誤り」(記憶) の否定テスト (TC43 の 13) に回す。
- 期待結果: コメントのとおり (行 A〜M)。
- エッジ: X の値を force (`force w = 1'bx` → x)、force 中のネットに別の `assign` のドライバが変化 (枠は更新され、表示は force の値)、同じ時刻に force と release を 2 回ずつ、force 中の `$monitor` (force の時点で 1 回表示)、z を force (`%v` は HiZ)。
- 根拠: §10.6.2 (推定、記憶)、plan §5.1。暫定 [V-90〜V-93]。担当: T12 (runtime)、T14b (mirgen)、T16a (E2E)。実行: `cargo test -p svsim-runtime --test override` と `e2e_m2a` / 自動 (U/X)。

#### M2-TC33 `assign`/`deassign` と優先 (§10.6.1)
- 入力と期待結果 (`reg [3:0] r4, s4;`):
  | 手順 | 期待 |
  |---|---|
  | `s4 = 2; assign r4 = s4;` | r4 = 2 |
  | `r4 = 7;` | r4 = 2 (手続きの代入は効かない) |
  | `s4 = 5; #1` | r4 = 5 (追従) |
  | `force r4 = 4'hF;` | r4 = F (`force` が優先) |
  | `release r4;` | r4 = 5 (`assign` の値に戻る) 暫定 [V-91] |
  | `deassign r4; s4 = 6; #1` | r4 = 5 (値を保つ) |
  | `r4 = 1;` | r4 = 1 |
  | `assign r4 = 4'hA; assign r4 = 4'hB;` | r4 = B (2 回目が置き換える) |
  | `deassign r4;` を 2 回 | エラーにならない |
- 否定テスト (sema、TC43): `assign r4[1] = 1;` (変数のビット選択) → SM エラー、`assign w = 1;` が手続きの中で w がネット → SM エラー (`assign` は変数だけ。§10.6.1、記憶)。
- 根拠: §10.6.1 (推定)、plan §5.1。担当: T12、T14b。実行: `override`、`e2e_m2a` / 自動 (U/X)。

#### M2-TC34 連続のドライバを持つ変数の `force`/`release` (m-21)
- 入力: 子の `output reg` ではなく、親の変数を子の出力ポートにつなぐ形 (SV の §23.3.3.2 で合法、M1 の br_gh956a と同じ形)。`module drv(output o); assign o = q; ...` の `o` を親の `reg v` に接続 (R-4 により `Conn`)。
- 期待結果: `force v = 0;` の間 v = 0。`release v;` → すぐにドライバの値 (q) に戻る (ネットと同じ扱い) 暫定 [V-91]。
- 根拠: plan §5.1 (m-21)、§4.5 (R-4)。担当: T12、T14a。実行: `override`、`e2e_m2a` / 自動 (U/X)。

#### M2-TC35 追従のスレッドと 2 インスタンス (R-8、m-18)
- 入力と期待結果:
  1. 右辺が定数 (`force w = 1'b1;`) → 追従のスレッドを作らない (`OverrideSite.body: None`。MIR のゴールドと、runtime のスレッド数で確かめる)。
  2. 同じモジュールの 2 インスタンスで同じ `force` 文を実行 → 上書きの状態が `(InstId, OverrideSiteId)` ごとに別。片方の `release` が他方を解かない。
  3. 2 回目の `force` で前の追従のスレッドが強制終了される (古い右辺に追従しない)。
  4. 右辺に automatic 変数 → sema のエラー (m-18、§6.21 記憶。TC43)。
  5. コラプスしたポートの子の名前への force が親から見える (共有した格納) 暫定 [V-90]。
- 根拠: plan §5.1、R-8、m-18。担当: T12、T14b。実行: `override`、`cargo test -p svsim-mirgen --test overrides_golden` / 自動 (U/G)。

### 5.5 M2a — elab/mirgen (N-4、T5・T8・T14a・T14b)

#### M2-TC36 `inout` のコラプスと静的な別名 (§23.3.3)
- 入力と期待結果 (ゴールドは MIR のテキスト表示 + 実行の値):
  | # | 接続 | 期待 |
  |---|---|---|
  | 1 | `.io(bus)` 両側 8 ビットのネット、同じ型 | コラプス (格納を共有、`SignalAlias`) |
  | 2 | `.sda(bus[0])` | 静的な別名: 子の `sda` と親の `bus[0]` が同じ単位のメンバ。子の pullup + 親の `assign (strong0, highz1) bus[0] = d;` で d=1 → 両側 1 (Pu1)、d=0 → 両側 0 (St0) |
  | 3 | `.d({a, b[3:0]})` (5 ビットの inout) | 子のビット 4 ↔ a、ビット 3:0 ↔ b[3:0] |
  | 4 | 子のポート式 `module m(.p({x, y}))` の inout (m-19) | 別名 (子の x, y と親の実引数のビット) |
  | 5 | 幅が違う: 子 8 ビット、親 4 ビットのネット | 下位 4 ビットだけ別名、子の上位 4 ビットは子のドライバだけで決まる (記憶) 暫定 [V-88 の幅] |
  | 6 | 親の側が式 (`.io(a & b)`) | SM/EL エラー (`inout` に接続できるのはネットの左辺値) |
  | 7 | 親の側が変数 (`reg r; .io(r)`) | エラー (記憶) |
  | 8 | 2 段の階層 (`top` → `mid` → `dev` の inout) | 3 つの名前が同じ単位 (コラプス) で、どの階層のドライバも全員に見える |
  | 9 | 別名のメンバの VCD | それぞれ自分の信号として出る (値は同じ) |
- 根拠: §23.3.3、§23.2.2.1 (ポート式)、plan §4.5。担当: T8、T14b。実行: `cargo test -p svsim-mirgen --test ports_inout` / 自動 (G/U)。

#### M2-TC37 ネット型の違う接続 (§23.3.3.7、D-3)
- 入力: `inout` のコラプス (単純な名前) で、子 (内側) と親 (外側) の型を組み合わせる。
- 期待結果 (単位の種別。「警告」は `EL` の警告 1 件。**表全体が記憶**で、組ごとに V-88a〜V-88g):
  | 内側 \ 外側 | wire | wand | wor | trireg | tri0 | tri1 | supply0 | supply1 |
  |---|---|---|---|---|---|---|---|---|
  | wire | wire | wand (V-88a) | wor | trireg (V-88d) | tri0 (V-88f) | tri1 | supply0 | supply1 |
  | wand | wand (V-88a) | wand | wor + 警告 (V-88b) | trireg + 警告 | tri0 + 警告 | tri1 + 警告 | supply0 (V-88e) | supply1 |
  | wor | wor | wand + 警告 (V-88b) | wor | trireg + 警告 | tri0 + 警告 | tri1 + 警告 | supply0 | supply1 |
  | trireg | trireg (V-88d) | wand + 警告 | wor + 警告 | trireg | tri0 | tri1 | supply0 | supply1 |
  | tri0 | tri0 (V-88f) | wand + 警告 | wor + 警告 | tri0 | tri0 | tri1 + 警告 (V-88c) | supply0 | supply1 |
  | tri1 | tri1 | wand + 警告 | wor + 警告 | tri1 | tri0 + 警告 (V-88c) | tri1 | supply0 | supply1 |
  | supply0 | supply0 | supply0 (V-88e) | supply0 | supply0 | supply0 | supply0 | supply0 | supply1 + 警告 |
  | supply1 | supply1 | supply1 | supply1 | supply1 | supply1 | supply1 | supply0 + 警告 | supply1 |
  - 規則 (plan §4.5 の D-3): (1) wire/tri は相手に従う、(2) supply は相手を従える、(3) 支配関係が無ければ**外側 (親) の型 + 警告**。
  - 本書の推測の部分 (plan に書かれていない組): trireg と tri0/tri1 は tri0/tri1 が支配する (記憶)、wand/wor と trireg・tri0・tri1 は支配関係なし (外側 + 警告)、supply0 と supply1 は支配関係なし (外側 + 警告)。T8 の報告の「推測で決めた組」と照合し、食い違えばマネージャ判断。
  - 実行の値でも 1 組ずつ確かめる: 例 内側 wand・外側 wire で、子の St0 と親の St1 → 0 (wand)。内側 tri0・外側 wire で未駆動 → 0。
- 根拠: §23.3.3.7 (推定、記憶)、plan §4.5 (D-3)。暫定 [V-88a〜V-88g]。担当: T8。実行: `cargo test -p svsim-elab --test nets_dissimilar` / 自動 (G)。

#### M2-TC38 `uwire`・変数の多重ドライバ、R-4 のコラプス (§6.5、§6.6.2、§4.8)
- 入力と期待結果:
  | # | 入力 | 期待 |
  |---|---|---|
  | 1 | `uwire u; assign u = a; assign u = b;` | EL エラー (elab) 暫定 [V-112] |
  | 2 | `uwire [7:0] u; assign u[3:0] = a; assign u[7:4] = b;` | エラーなし (ビットが重ならない) |
  | 3 | `uwire u;` を inout のコラプスで 2 つのモジュールが駆動 | EL エラー (コラプス・別名の後で数える) |
  | 4 | `reg r; assign r = a; assign r = b;` (SV の形) | EL エラー (変数の連続ドライバ 2 つ) |
  | 5 | `reg r; assign r = a; initial r = 0;` | EL エラー (連続 + 手続き) |
  | 6 | R-4 (i): 子 `module c(input in); pullup(in); endmodule`、親 `reg r; c u(.in(r));` | エラーなし。`Conn` (連続代入) で、子の in = comb(St(r), Pu1)。r=0 → in=0、r=z → in=1 (Pu1) |
  | 7 | R-4 (ii): 子 `output reg q`、親のネット `wire n` に接続、親にもう 1 つのドライバ `assign n = 1'bz;` | エラーなし (`Conn`)、n は q の値 |
  | 8 | ネットの多重ドライバ (M1 の `UN0302` の形) | エラーも `UN` もなし (解決する) |
- 根拠: §6.5、§6.6.2 (推定)、plan §4.5 (R-4)、§4.8。担当: T8、T14a。実行: `cargo test -p svsim-elab --test drivers_v2`、`e2e_m2a` / 自動 (U/X)。

#### M2-TC39 `` `unconnected_drive`` (§22.9)
- 入力と期待結果:
  ```verilog
  // M2-TC39  §22.9、暫定 [V-109]
  `unconnected_drive pull1
  module m(input a, input b, output y, inout z);
    assign y = a & b;
    initial #1 $display("%m a=%b %v b=%b z=%b", a, a, b, z);
  endmodule
  `nounconnected_drive
  module top; reg b; wire y; m u(.b(b), .y(y)); initial b = 1; endmodule
  ```
  期待: `top.u a=1 Pu1 b=1 z=z` (未接続の入力 a は Pu1。inout の z は対象外で z)。`pull0` なら a=0 / Pu0。`` `nounconnected_drive`` の後のモジュールは対象外 (未接続の入力は z)。
- 根拠: §22.9、plan §4.6。暫定 [V-109]。担当: T14a。実行: `e2e_m2a` / 自動 (X)。

#### M2-TC40 解決単位を作る/作らないのゴールド (§4.2、CR-10)
- 入力と期待結果 (MIR のテキスト表示のゴールド。各 1 ファイル):
  | # | 入力 | 単位 |
  |---|---|---|
  | 1 | M1 の設計集 40 本 | **単位 0 個、枠 0 個**。MIR は M1 と同じ (規則 (5) の局所番号の追加を除く。CR-10) |
  | 2 | `wire w; assign w = a;` | なし (直接) |
  | 3 | `wire [7:0] w; assign w[3:0] = a; assign w[7:4] = b;` | なし (ビットが重ならない) |
  | 4 | `wire w; assign w = a; assign w = b;` | 1 個 (条件 1)、`Res4 { s: Strong }`、枠 2 |
  | 5 | `tri0 t; assign t = a;` | 1 個 (条件 2)、`Tri0`、`Res4 { s: Strong }` |
  | 6 | `supply0 s;` | 1 個、`Strength` (m-5) |
  | 7 | `assign (weak0, weak1) w = a;` (1 ドライバ) | 1 個 (条件 3: 既定でない強度)、`Res4 { s: Weak }` (全ドライバが同じ強度なので plan §3.4 の条件を満たす) |
  | 8 | `bufif1 (w, d, e);` (1 ドライバ) | 1 個 (条件 3、曖昧な出力)、`Strength` |
  | 9 | `wire #3 w; assign w = a;` | 1 個 (条件 4、`delay: Some`) |
  | 10 | `tran (a, b);` | a, b の単位 (条件 5)、`comp: Some`、`Strength` |
  | 10b | 電源を共有する CMOS インバータ 2 個 | supply の単位は `comp: None` で、スイッチの端子は `Rail`。**インバータごとに別の網** (電源をまたいでつながらない) |
  | 10c | `tran (s1, s0);` (`supply1 s1; supply0 s0;`)  (W-14) | 両端とも `Rail` のスイッチは表に入らない |
  | 10d | supply0 に `assign (supply0, supply1)` のドライバがある、または `force` の対象の supply が `tran` につながる (W-25、W-42) | supply の単位も節点 (`comp: Some`) |
  | 11 | `force w = 1;` の対象の w (1 ドライバ) | 1 個 (条件 6)、`StoreKind::Overridable` |
  | 12 | `wire [1023:0] n;` の n[1023] だけ 2 ドライバ | `SigSeg` は n[1023] (と、そこに書くドライバが触る範囲)。他は直接 |
  | 13 | `wire [7:0] m [0:15];` 要素 5 だけ 2 ドライバ | 単位は要素 5 だけ、枠は要素のうち駆動するビットの幅 × 2 (`DriverSlot.elem` = 5)。規則 (5) の局所番号の `SlotEntry.off` は、**枠なら 0** (配列の先頭を入れる誤りは検証器では見つからないので、ここで見る。STATUS 2026-12-22 の T3a-fix) |
  | 13b | `wire [7:0] w; assign w[6:3] = a; assign w = b;` | 枠 2 個: 幅 4・`bit_lo` 3 と、幅 8・`bit_lo` 0。タップの範囲が一致する (T14a-slot) |
  | 13c | 同じモジュールの 2 インスタンスが `.q(bus[0])`・`.q(bus[5])` を駆動 | 本体は 1 つ。位置の違いは `NetTable.drives` の表と `DrivePart` 命令だけに現れ、ふつうの `Store` は増えない (T14a-slot) |
  | 14 | `and g(y, a, b);` (既定の強度、1 ドライバ) | なし (`GateOut::Direct`) |
  | 15 | `pullup (w); assign w = a;` | 1 個、`Strength`、定数のドライバの枠 (`SlotFormat::Strength`) |
- 根拠: plan §4.2、§4.3、§3.4、R-7。担当: T14a (T14b: 10・11)。実行: `cargo test -p svsim-mirgen --test nets_golden` / 自動 (G)。

#### M2-TC41 局所番号の規則 (5) (§4.3)
- 入力と期待結果: 同じモジュールの 2 インスタンスで、片方だけネットが多重ドライバ (親の接続が違う) → 本体は 1 つ (特殊化を共有) で、規則 (5) の局所番号の `inst_slots` が、片方はネット、片方はドライバの枠を指す。右辺に同じネットを読む場所は規則 (1) の番号 (解決後の値を読む)。片方のインスタンスだけ直接書き、もう片方は枠に書く場合も、部分選択の先頭のビット (直接 = ネットの中の位置、枠 = 0) が正しい。
- 根拠: plan §4.3。担当: T14a。実行: `nets_golden` / 自動 (G)。

#### M2-TC42 U-5: 部分選択・連結でつないだ入力・出力ポート (両案の期待値)
- 入力 (下書き):
  ```verilog
  // M2-TC42  U-5、暫定 [V-89, V-117]
  module pu(output p); pullup (p); endmodule
  module drv_in(input i); assign i = 1'b0; endmodule   // 子の中で入力ポートを駆動 (ポートの強制)
  module top;
    wire [1:0] bus; reg d;
    pu      u1(.p(bus[0]));
    drv_in  u2(.i(bus[1]));
    assign (strong0, highz1) bus[0] = d;
    assign bus[1] = 1'b1;
    initial begin
      d = 1;
      #1 $display("A %b %v | %b", bus[0], bus[0], u1.p);
      d = 0;
      #1 $display("B %b %v | %b", bus[0], bus[0], u1.p);
      $display("C %b %b", bus[1], u2.i);
    end
  endmodule
  ```
- 期待結果:
  | 行 | 案 (a) 別名にする (M2-R の推奨) | 案 (b) 連続代入のまま (回答までの既定) |
  |---|---|---|
  | A | `A 1 Pu1 \| 1` (pull が親に強度ごと届く) | `A 1 St1 \| 1` (ポートの連続代入が strong で駆動) |
  | B | `B 0 St0 \| 0` (St0 が Pu1 に勝ち、子からも 0 に見える) | `B x StX \| 1` (St1 と St0 の衝突。子の p は自分の pullup だけ) |
  | C | `C x x` (親の St1 と子の St0 が同じ単位で衝突。ポートの強制で親にも見える) | `C 1 x` (親の `bus[1]` は親のドライバ St1 だけで 1。子の `i` は「親からの連続代入 St1」と「子の `assign i = 0` (St0)」の 2 ドライバで x) |
  - 単純な名前の接続 (`.p(w)`) はどちらの案でもコラプスなので、案 (a) の列と同じ結果になる (確認用に 1 行入れる)。
- 判定: **U-5 の回答は案 (a)** (2026-12-15)。(a) の列で判定し、(b) の列の値が出たら不合格。
- **幅の違う入力・出力ポートは別** (plan §4.5、v1.4): VCS の結果 (V-89、`ce89`・`ce55`) が出るまで連続代入 (M1 と同じ拡張・切り捨て)。期待 (`tests/vcs-check` の `ce89` と同じ形):
  8 ビットの入力ポートに 4 ビットの pull のネット → 子のビット 0 は `St1`、7:4 は `0000`。`module o8(output [7:0] o); pullup(o[0]); endmodule` を 4 ビットのネットにつなぐ → 親のビット 0 は `St1`、`nmos` で pulldown と戦わせると 1。
  つながるビットに別のドライバか暗黙のドライバがあるネットどうしの接続は `UN0499` (黙って誤った値を出さない)。
- 根拠の補足: 両案の表は経緯として残す。
- 根拠: §23.3.3 (記憶、ポートの強制)、plan §4.5 (R-5)、§14.1 U-5。担当: T14b。実行: `e2e_m2a` / 自動 (X)。

#### M2-TC43 sema (M2a) の検査と診断
- 入力と期待結果 (各行 1 ファイル、診断のゴールドは M1-TP §3.1 の形: コードと位置だけ):
  | # | 入力 | 期待 |
  |---|---|---|
  | 1 | `assign (highz0, highz1) w = a;` | SM エラー (§28.3.2 推定) |
  | 2 | `and (pull0, weak1) g(y, a, b);` | エラーなし |
  | 3 | `nmos (strong0, strong1) g(y, a, c);` | SM エラー (MOS は強度の指定を持てない。Table 28-2、記憶) |
  | 4 | `tran (strong0, strong1) (a, b);` | SM エラー (記憶) |
  | 5 | `pullup (pull1) (w);`、`pullup (strong1) (w);` | エラーなし (記憶)。`pullup (strong0) (w)` は SM エラーか無視かは Table 28-2 次第 → T5 の報告と照合 (Q なし、記録) |
  | 6 | `wire (small) w;` (電荷強度を trireg 以外) | SM エラー |
  | 7 | `trireg (large) t;` | エラーなし |
  | 8 | `tran #1 (a, b);` | SM エラー (m-7) |
  | 9 | `tranif1 #1 (a, b, c);` | `UN` (M2 の制限、m-7。T5 の範囲 `UN0221`〜`UN0229`) |
  | 10 | `and #(d) g(y, a, b);` (d は変数) | `UN` (非定数のゲート遅延、M2 の制限) |
  | 11 | `and g(y, a, b);` で y・a・b が未宣言 (`` `default_nettype wire``) | エラーなし、暗黙のネット (m-8、§6.10) |
  | 12 | 同上で `` `default_nettype none`` | SM エラー |
  | 13 | `force r4[1] = 1;` (変数のビット選択) | SM エラー (記憶) |
  | 14 | 右辺に automatic 変数 (`task automatic t; reg x; force w = x; endtask`) | SM エラー (m-18) |
  | 15 | `assign w = 1;` を手続きの中で w がネット | SM エラー |
  | 16 | `inout` の実引数が名前・選択・連結以外 | `UN` か SM (plan §1.4: 「`inout` の実引数が名前・選択・連結以外の式」は M2 の制限の `UN`。TC36 #6 と照合) |
  | 17 | `wire vectored [7:0] v; wire scalared [7:0] s;` | 診断なし (読んで無視) |
  | 18 | `$display("%v", w)` | 診断なし (`UN0218` を出さない)。`%u` は `UN0218` のまま |
  | 19 | `#(1:2:3)` の選択: 既定 typ → 2、`--delays=min` → 1、`max` → 3 (`TyOptions`) | 値のゴールド (sema の `MinTypMax { chosen }`) |
  | 20 | `inout` のポート宣言に既定値 (`module m(inout wire a = 1'b0);`) | SM エラー `SM0035` (T16a) |
  | 21 | 連続代入の左辺の変数の添字 (`assign m[i] = a;`、i が変数) | EL エラー `EL0407` (§10.3.2、T14a) |
- 根拠: §28.3.2 (推定)、Table 28-2 (記憶)、§10.6、§6.10、§6.21、plan §13.1 T5。担当: T5。実行: `cargo test -p svsim-sema --test typeck_m2a` / 自動 (G)。

### 5.6 M2a — E2E (支援項目。期待値は本書が規格・計画から導いたもの)

以下の SV は E2E のテスト入力の下書き。T16a (または T19a) が `tests/e2e-m2/` に置き、`.expected` に本書の期待出力を書く (Q-6)。**時刻 0 の競合を作らない** (値は `#1` 以降に表示する)。

#### M2-TC44 open-drain バス (§28.12、§6.6)
- 入力:
  ```verilog
  // M2-TC44  §28.11, §28.12, §28.10
  module top;
    wire sda; reg d0, d1, d2;
    assign (strong0, highz1) sda = d0;
    assign (strong0, highz1) sda = d1;
    assign (strong0, highz1) sda = d2;
    pullup (sda);
    initial begin
      d0 = 1; d1 = 1; d2 = 1;
      #1 $display("%0t %b %v", $time, sda, sda);
      d1 = 0;
      #1 $display("%0t %b %v", $time, sda, sda);
      d0 = 0;
      #1 $display("%0t %b %v", $time, sda, sda);
      d0 = 1; d1 = 1;
      #1 $display("%0t %b %v", $time, sda, sda);
      d2 = 1'bx;
      #1 $display("%0t %b %v", $time, sda, sda);
      d2 = 1'bz;
      #1 $display("%0t %b %v", $time, sda, sda);
    end
  endmodule
  ```
- 期待出力:
  ```
  1 1 Pu1
  2 0 St0
  3 0 St0
  4 1 Pu1
  5 x 65X
  6 1 Pu1
  ```
  行 5: d2 = x → `from_logic(x, (strong0, highz1))` = StL、StL + Pu1 = [St0, Pu1] (付録 A-2)。行 6: z → HiZ。
- 根拠: §28.11、§28.12 (記憶)、plan §3.1〜§3.2。`%v` の書式は暫定 [V-80]、行 5 は [V-81]。担当: T16a/T19a。実行: `cargo test -p svsim-cli --test e2e_m2a` / 自動 (X)。

#### M2-TC45 双方向バス (2 段の階層、`assign` と `bufif1`)
- 入力:
  ```verilog
  // M2-TC45  §23.3.3, §28.6
  module dev(inout [7:0] bus, input oe, input [7:0] d, output [7:0] q);
    assign bus = oe ? d : 8'bz;
    assign q = bus;
  endmodule
  module mid(inout [7:0] bus, input oe, input [7:0] d, output [7:0] q);
    dev u(.bus(bus), .oe(oe), .d(d), .q(q));
  endmodule
  module top;
    wire [7:0] bus; reg oeA, oeB, oeC, dC; reg [7:0] dA, dB; wire [7:0] qA, qB;
    mid a(.bus(bus), .oe(oeA), .d(dA), .q(qA));
    mid b(.bus(bus), .oe(oeB), .d(dB), .q(qB));
    bufif1 (bus[0], dC, oeC);
    initial begin
      oeA = 0; oeB = 0; oeC = 0; dA = 8'h0F; dB = 8'hFF; dC = 1;
      #1 $display("%0t %b %b %b", $time, bus, qA, qB);
      oeA = 1;
      #1 $display("%0t %b %b %b", $time, bus, qA, qB);
      oeA = 0; oeB = 1;
      #1 $display("%0t %b %b %b", $time, bus, qA, qB);
      oeA = 1;
      #1 $display("%0t %b", $time, bus);
      oeA = 0; oeB = 0; oeC = 1;
      #1 $display("%0t %b %v", $time, bus, bus[0]);
      oeC = 1'bx;
      #1 $display("%0t %b %v", $time, bus, bus[0]);
      oeA = 1; dA = 8'h00;
      #1 $display("%0t %b %v", $time, bus, bus[0]);
    end
  endmodule
  ```
- 期待出力:
  ```
  1 zzzzzzzz zzzzzzzz zzzzzzzz
  2 00001111 00001111 00001111
  3 11111111 11111111 11111111
  4 xxxx1111
  5 zzzzzzz1 St1
  6 zzzzzzzx StH
  7 0000000x StX
  ```
  - 行 4: ビット 7:4 は 0 (A) と 1 (B) の衝突で x、ビット 3:0 は 1 と 1 で 1。
  - 行 6: bufif1 の制御 x、data 1 → StH。4 値の読み出しは H → x 暫定 [V-79]。
  - 行 7: bus[0] = St0 (dA[0]、strong) + StH。St0 + HiZ = St0、St0 + Sm1〜Pu1 = St0、St0 + St1 = StX の hull で [St0, St1] = StX、4 値 x。
- 根拠: §23.3.3、§28.6 (Table 28-5)、§28.12。暫定 [V-79、V-80、V-110]。担当: T16a/T19a。実行: `e2e_m2a` / 自動 (X)。

#### M2-TC46 配線論理・tri0/tri1・supply・trireg (§6.6)
- 入力の要点 (1 ファイル、`#1` ごとに表示):
  1. `wand wa; wor wo; triand ta; trior to; tri0 t0; tri1 t1;` を `assign X = a; assign X = b;` で 2 ドライバにし、(a, b) を (0,0)(0,1)(0,x)(0,z)(1,1)(1,x)(1,z)(x,x)(x,z)(z,z) と変える。期待は TC18 の表。
  2. `wand (weak0) …`: `assign (weak0, weak1) wa2 = 1'b0; assign wa2 = 1'b1;` → 1 暫定 [V-82]。`wor` で `assign (weak0, weak1) wo2 = 1'b1; assign wo2 = 1'b0;` → 0 暫定 [V-82]。
  3. `tri0 t0w; assign (weak0, weak1) t0w = 1'b1;` → 0 暫定 [V-83]。`tri1` の対称形 → 1。
  4. `supply0 s0; assign s0 = 1'b1;` → 0、`%v` Su0 暫定 [V-111]。
  5. trireg: `trireg tr; assign tr = en ? d : 1'bz;` で en=1, d=1 → `1 St1`、en=0 → `1 Me1`、d=0, en=1 → `0 St0`、en=0 → `0 Me0` (減衰なし)。暫定 [V-84]。
- 期待: 上のとおり (各行の 4 値と、tri・supply・trireg の行だけ `%v`)。
- 根拠: §6.6 (Table 6-2〜6-6)、§6.6.4、§6.6.6、§28.15。担当: T16a/T19a。実行: `e2e_m2a` / 自動 (X)。

#### M2-TC47 tran 網と MOS (§28.7〜§28.9、§28.13、§28.14)
- 入力: §7 の W-1、W-3、W-5、W-12 を SV にしたもの (下書き):
  ```verilog
  // M2-TC47  §28.8, §28.13, §28.14。暫定 [V-86, V-87]
  module top;
    wire a, b, c, d, e;         // W-1: a=St1 -tran- b -rtran- c -rtran- d -rtran- e
    assign a = 1'b1;
    tran  (a, b); rtran (b, c); rtran (c, d); rtran (d, e);
    wire p, q; reg ctl;         // W-3: p=St1 -tranif1(ctl)- q (pulldown)
    assign p = 1'b1; pulldown (q); tranif1 (p, q, ctl);
    wire m, n;                  // W-12: m=St0 -rtran- n (pullup)
    assign m = 1'b0; pullup (n); rtran (m, n);
    wire mo, mi; reg mc;        // MOS
    pullup (mi); nmos (mo, mi, mc);
    initial begin
      ctl = 0; mc = 1;
      #1 $display("W1 %v %v %v %v %v", a, b, c, d, e);
      $display("W3 %v %v", p, q);
      ctl = 1;  #1 $display("W3 %v %v", p, q);
      ctl = 1'bx; #1 $display("W3 %v %v", p, q);
      $display("W12 %v %v", m, n);
      $display("MOS %v", mo);
      mc = 1'bx; #1 $display("MOS %v", mo);
      mc = 0;    #1 $display("MOS %v", mo);
    end
  endmodule
  ```
- 期待出力:
  ```
  W1 St1 St1 Pu1 We1 Me1
  W3 St1 Pu0
  W3 St1 St1
  W3 St1 56X
  W12 St0 PuX
  MOS Pu1
  MOS PuH
  MOS HiZ
  ```
- 根拠: §28.7〜§28.9、§28.13、§28.14 (記憶)、plan §4.9、§3.5。暫定 [V-86、V-87]。担当: T16a/T19a。実行: `e2e_m2a` / 自動 (X)。

#### M2-TC48 ゲートと遅延 (§28.16、Table 28-9、§10.3.3)
- 入力 (下書き。**パルス幅を遅延と同じにしない** (同じ時刻の予約の成熟と入力の変化が競合するため)):
  ```verilog
  // M2-TC48  §28.16 Table 28-9, §10.3.3。暫定 [V-99, V-100, V-101, V-115]
  module top;
    reg a, b, p, q, d, en, x1, x2; reg [3:0] s;
    wire y, y2, y3, yo; wire [3:0] v; wire #3 nd;
    and    #(2,3)   g1(y,  a, b);
    buf    #4       g2(y2, p);
    bufif1 #(1,2,3) g3(y3, d, en);
    assign #5 yo = x1 | x2;
    assign #(2,3,4) v = s;
    assign #2 nd = q;
    always @(y)  $display("%0t y=%b",  $time, y);
    always @(y2) $display("%0t y2=%b", $time, y2);
    always @(y3) $display("%0t y3=%b", $time, y3);
    always @(yo) $display("%0t yo=%b", $time, yo);
    always @(v)  $display("%0t v=%b",  $time, v);
    always @(nd) $display("%0t nd=%b", $time, nd);
    initial begin
      a = 0; b = 0; p = 0; q = 0; d = 1; en = 0; x1 = 0; x2 = 0; s = 4'b0000;
      #10 a = 1; b = 1;                 // 10
      #10 b = 0;                        // 20
      #10 b = 1'bx;                     // 30
      #10 b = 0;                        // 40
      #10 p = 1; #2 p = 0;              // 50, 52: 幅 2 < 4
      #8  p = 1; #5 p = 0;              // 60, 65: 幅 5 > 4
      #15 q = 1; #10 q = 0;             // 80, 90
      #10 en = 1;                       // 100
      #10 en = 0;                       // 110
      #10 en = 1'bx;                    // 120
      #10 x1 = 1;                       // 130
      #2  x2 = 1;                       // 132
      #8  x1 = 0; x2 = 0;               // 140
      #2  x1 = 1;                       // 142
      #18 s = 4'b0001;                  // 160
      #10 s = 4'b0000;                  // 170
      #10 s = 4'bzzzz;                  // 180
      #10 s = 4'b0x01;                  // 190
      #20 $finish;                      // 210
    end
  endmodule
  ```
- 期待出力 (時刻 0〜9 の行は別に下で見る。時刻 10 以降はこの行だけで、この順。同じ時刻の行は 1 行ずつしかない):
  ```
  12 y=1
  23 y=0
  32 y=x
  43 y=0
  64 y2=1
  69 y2=0
  85 nd=1
  95 nd=0
  101 y3=1
  113 y3=z
  121 y3=x
  135 yo=1
  162 v=0001
  173 v=0000
  184 v=zzzz
  192 v=0x01
  ```
  - 要点 (無いことを確かめる行): `54`/`56` の y2 (幅 2 のパルスは消える)、`137` の yo (132 の再評価は予約中と同じ値なので予約を動かさない、R-1)、`145` の yo (142 で取り消し、出力と同じ値なので予約しない)。
  - 32: and の出力が x へ → min(rise, fall) = 2 [V-101]。121: bufif1 の出力は H (data 1、制御 x) → 4 値 x として遅延を選ぶ → min(1, 2, 3) = 1 (本書の暫定。V-101 に「H/L への遷移」を足してほしい)。113: z へ → turnoff 3。
  - 85/95: 連続代入の遅延 2 + ネットの遅延 3 = 5 [V-100]。
  - 162〜192: ベクタの選び方 (rise 2 / fall 3 / turnoff 4、x を含む → rise) [V-99]。
- 時刻 0〜9 の期待 (個別に見る。`always @(…)` は時刻 0 の初期化の後の変化で起きる): y は 3 に 0 (x → 0 は fall)、y2 は 4 に 0、y3 は 3 に z (turnoff、en = 0)、yo は 5 に 0、v は 3 に 0000 (xxxx → 0000 を fall とする。Q-9 の暫定)、nd は 5 に 0 (2 + 3)。
- 根拠: §28.16、Table 28-9 (記憶)、§10.3.3 (推定)、plan §4.11。暫定 [V-99、V-100、V-101、V-115]。担当: T16a/T19a。実行: `e2e_m2a` / 自動 (X)。

#### M2-TC49 `%v` の表示 (§21.2.1.5)
- 入力と期待結果 (`$display("%v", x)`):
  | x | 期待 |
  |---|---|
  | `reg r = 1` | St1 |
  | `reg r = 1'bz` | HiZ |
  | `reg r = 1'bx` | StX |
  | 未駆動の `wire` | HiZ |
  | `supply1` | Su1 |
  | `tri0` (未駆動) | Pu0 |
  | `assign (weak0, weak1) w = 0` | We0 |
  | `pullup` + `bufif1` (data 0、ctl x) | 65X ([St0, Pu1]、A-2) |
  | `bufif1 (pull0, pull1)` (data 0、ctl x) + `pullup` | PuX (付録 A-6) 暫定 [V-113] |
  | `bufif1` (data 0、ctl x) + `pulldown` + `bufif1 (weak0, weak1)` (data 1、ctl x) | 650 (付録 A-7)、`%b` は 0 暫定 [V-114] |
  | `trireg (small)` の保持 (1) | Sm1 |
  | 式の引数 `%v` に `a & b` (= 1) | St1 (式は「4 値 + strong」、plan §3.7) |
  | ベクタ `wire [3:0] b4` (値 `01zx`、全部 strong) | `St0 St1 HiZ StX` 暫定 [V-80] (MSB から空白区切り) |
  | 階層名 `%v` に `u.n` | `u.n` の強度 |
- 根拠: §21.2.1.5 (推定)、Table 21-4〜21-6 (記憶)、plan §3.7、§7。暫定 [V-80]。担当: T16a。実行: `e2e_m2a` / 自動 (X)。

### 5.7 M2a — 設計集・決定性・性能・コーパス・VCS

#### M2-TC50 M2a の設計集の要件 (DT-2 の前提、T7)
- 手順: `ls tests/designs | grep '^m2a_'`、各 `meta.toml` と先頭のコメント、`cargo run -q -p svsim-difftest -- list`。
- 期待結果: §8 の要件 (必須 16 項目の全部を含む 15 本以上、VCD 3 本以上、`%v` の表示が値 (`%b`) の表示と別の行にある (v1.1。本数の制限は廃止。§8.1 の 3)、U-5 の形を含まない、時刻 0 の競合なし、`known_diff` は ID と理由付き) を満たす。§8.2 の必須項目と設計の対応表 (どの設計がどの項目を兼ねるか) が T7 の報告にある。
- 根拠: plan §9.1、§10.2 DT-2。担当: T7。実行: 静的検査 (S)。

#### M2-TC51 M2a の設計集の差分テスト (DT-2)
- 手順: (1) CI の `icarus-designs` (手動起動) で期待出力を作り、マネージャがログから取り込む。(2) `cargo test --release -p svsim-cli --test diff_designs -- --nocapture`。
- 期待結果: `m2a_*` の全設計が Icarus の期待出力と一致 (`known_diff` は `expected.svsim.txt` と一致)。6 順序で同じ。VCD を比べる設計 3 本以上で VCD も一致 (隠れた信号が VCD に無い、CR-9)。
  **`svsim_pending` のある設計が 0 本** (スイッチ網の設計は T14b-2 の後に外す)。
  `known_diff` の許容: ID が `V-79`〜`V-132` (VCS で決着)、`ICARUS:<種類>` (Icarus の誤り・未対応)、`PLAN:<節>` (計画の決定)。`known_diff` の設計は全体の 1/3 以下を目安とし、超える場合はマネージャに報告 (設計集の意味が薄れるため)。
- 根拠: plan §9.1、§10.2 DT-2。担当: T7、T19a。実行: 自動 (D) + CI (I)。

#### M2-TC52 スナップショット (DET-2)
- 入力: 次の 3 設計 (E2E の入力を流用してよい):
  1. 遅延の予約が残る: TC48 (時刻 T = 131 で取る: yo の 135 の予約が残っている)。
  2. 有効な `force`: TC32 の `force w = b;` の後 (時刻 T = 4 付近、追従のスレッドが生きている)。
  3. trireg の保持と減衰の予約: `trireg #(0,0,50)` が時刻 100 に保持に入り、T = 120 で取る (150 の減衰の予約が残る)。
- 手順: 時刻 T でスナップショット → (a) そのまま最後まで実行した出力、(b) 復元して T から再実行した出力を比べる。復元直後の `SchedState` を取ったときの値と `==` で比べる。
- 期待結果: (a) と (b) の T 以降の出力がバイト一致。`SchedState` が `==`。`content_hashes` も一致。
- 根拠: plan §10.2 DET-2、m-17。ファイル I/O は含めない (plan §14.3)。担当: T10、T19a。実行: `cargo test --release -p svsim-cli --test snapshot` / 自動 (R)。

#### M2-TC53 性能: ネットの解決の費用 (PERF-2)
- 入力 (下書き):
  ```verilog
  // M2-TC53 PERF-2 (1): 32 ビットのバスに 8 個のトライステート (Res4)
  module top;
    wire [31:0] bus; reg [7:0] oe; reg [31:0] d [0:7];
    assign bus = oe[0] ? d[0] : 32'bz;
    // … 同じ形を k = 1〜7 について 8 行 (assign bus = oe[k] ? d[k] : 32'bz;)。generate は使わない (M2a)
    integer i;
    initial begin
      for (i = 0; i < 8; i = i + 1) d[i] = i * 32'h01010101;
      for (i = 0; i < 1000000; i = i + 1) begin oe = 8'b1 << (i % 8); #1; end
      $display("%h", bus); $finish;   // i=999999 → oe = 1<<7 → d[7] = 07070707
    end
  endmodule
  ```
  (2): `pullup (sda)` + `assign (strong0, highz1) sda = q[k];` × 4 (`Strength`)、`q` を 100 万回変える。最後の表示を期待値で確かめる。
- 期待結果: (1) 出力 `07070707`、release で 5 秒以内。(2) 期待の値で 10 秒以内。実測値 (3 回の中央値) を test-report に記録。「100 万回のドライバの変化」は**ドライバの枠の値が実際に変わる書き込みが 100 万回** (本書の定義)。
- 根拠: plan §10.2 PERF-2。担当: T19a。実行: `cargo test --release -p svsim-cli --test perf perf2 -- --ignored` (B)。

#### M2-TC54 ivtest の Compare 段階の単体テスト (IV-1)
- 入力と期待結果 (合成のケースで `svsim-corpus` の判定を確かめる。ivtest の実ファイルは使わない):
  | # | ケース | 期待 |
  |---|---|---|
  | 1 | `gold=` あり、出力がゴールドと一致 (正規化の後) | Compare Pass → 最終 `AsExpected` |
  | 2 | 同、1 行違う | Compare Fail → `Unexpected` (差の最初の行を記録) |
  | 3 | 正規化: `$finish` の sv-sim 固有の行、Icarus の `VCD info:` の行、行末の空白 | 無視して一致 (`svsim-difftest` の Icarus の行の規則を共有) |
  | 4 | `unordered=` (順序を問わない) で行の順が違う | 一致 |
  | 5 | `diff=a:b` (出力ファイルの比較)、一致 / 不一致 | Pass / Fail |
  | 6 | ゴールドの無い `normal` のケース | T4 が ivtest のドライバの挙動から確かめた規則 (例: 出力の文字列の条件) の表の各行に 1 ケース。**規則そのものは T4 の報告で確定** (本書では規則を決めない) |
  | 7 | `-Tmin`/`-Tmax` のケース | meta に残り、実行時に `--delays=min/max` が渡る (T16a の配線後) |
  | 8 | `regress-fsv.list` で上書きされたケースのゴールド | `ivtest-baseline.md` に書いた規則どおりのゴールドを使う (m-22) |
  | 9 | ケースごとの作業ディレクトリ | ケースが書いたファイルが他のケースから見えない。並列 (`--jobs 4`) でも同じ結果 |
  | 10 | Compare の前の段階で失敗 | Compare は `excluded` (M1 の段階判定の規則のまま) |
- 根拠: plan §9.2、m-22。担当: T4。実行: `cargo test -p svsim-corpus --test compare` / 自動 (U)。

#### M2-TC55 ivtest の基準の計測と `ivtest-m2` (IV-1)
- 手順: §9 の手順 1〜3。
- 期待結果: `docs/milestones/M2/ivtest-baseline.md` に、計測の HEAD、ivtest の rev、全段の件数、最終判定の件数 (Compare 込み)、`UN0213` の名前別の件数 (D-2 の材料)、`regress-fsv.list` のゴールドの扱いが書かれている。`corpus/subsets/ivtest-m2.txt` があり、各行が case ID と区分 (M2a/M2b) と最初のエラーのコード。§9.2 の独立な検算と**差 0**。
- 根拠: plan §9.2、§13.1 T4。担当: T4。実行: 手順 + 検算 (C)。

#### M2-TC56 ivtest の M2a の目標 (IV-1)
- 手順: §9 の手順 4〜6 (受け入れの HEAD で全件を計測)。
- 期待結果: (1) 全 1769 件 (基準の計測の件数) で panic 0、Timeout 0。(2) §9.3 の式で M2a の率が U-2 の目標以上 (目標の数値は U-2 の回答と基準の計測の後に確定。出発点は 70%)。(3) REG-3 (基準の計測で `AsExpected` だったケースが外れたら全部理由付き)。(4) `AsExpected` でない M2a のケースの分類 (M1-T29 の記号) が `ivtest-triage-m2a.md` にある。(5) M3 の機能で止まるケースの件数が別に記録されている (Q-3)。
- 根拠: plan §9.2、§10.2 IV-1。担当: T19a (計測と分類)、test-runner (判定)。実行: (C)。

#### M2-TC57 遅延の選択のオプション (§4.11、V-107)
- 入力: `and #(1:2:3, 4:5:6) g(y, a, b); wire #(1:2:3) nd; initial begin #(1:2:3) $display("%0t", $time); end` と、a を 10 で 0 → 1 にする形。
- 期待結果: `svsim run`: 既定 (typ): 手続きの表示 2、y の rise 2。`--delays=min` / `+mindelays`: 1、rise 1。`--delays=max` / `+maxdelays`: 3、rise 3。ネットの遅延も同じ。`--delays=bad` → 使い方の誤り (終了コード 2)。`+mindelays` と `--delays=max` を両方 → **後に書いたものが有効** (T16a の決定): `+mindelays --delays=max` は 3、`--delays=max +mindelays` は 1。`--delays max` (空白区切り) も同じ。定数関数を使う遅延 `#(f(2))` も受け付ける (T16a)。暫定 [V-107]。
- 根拠: §11.11、§28.16.1 (推定)、plan §4.11。担当: T5 (sema)、T16a (配線)。実行: `cargo test -p svsim-cli --test cli_options` / 自動 (X)。

#### M2-TC58 M2a の `UN` が出ないこと (UN-1 の前半)
- 入力と期待結果: 各コードを M1 で出していた最小の入力 1 件ずつで、そのコードが**出ない**こと。M2a: `UN0201` (wand 等の宣言、`` `default_nettype tri0``)、`UN0202` (強度)、`UN0203` (遅延付きの連続代入・ネットの遅延)、`UN0207` (ゲート・pullup)、`UN0208` (force 等)、`UN0211` (inout)、`UN0218` の `%v`、`UN0302` (ネットの多重ドライバ)、`UN0401` (`unconnected_drive`)、`vectored`/`scalared`、`PortAction::Skip` の廃止 (inout が接続される)。
  逆に、M2 でも残るもの (`UN0218` の `%u`、`UN0212`、`UN0220`、`disable fork` の `UN0001`) と、M2 で新しく作る制限の `UN` (`tranif` の遅延、非定数のゲート遅延、`inout` の実引数の式) が**出る**こと。
- 根拠: plan §1.4、§10.3 UN-1。担当: T5、T8、T14a、T14b。実行: `cargo test -p svsim-driver --test un_m2` (仮称) / 自動 (U/X)。

#### M2-TC59 VCS 確認用テスト集 (M2a、VC-2)
- 手順: (1) `grep -l` で V-79〜V-93、V-99〜V-102、V-107、V-109〜V-132 (M2a の項目) の ID がテスト集にあることを確かめる (V-88 は a〜g の 7 個、V-91・V-96・V-99 の追加分も。M2-T20b の V-84・V-87・V-89・V-90 の追加分は `tests/vcs-check/README.md` §2.5)。(2) CI の `icarus-vcs-check` の実行 (差は記録だけ)。(3) `cargo test --release -p svsim-cli --test vcs_check -- --nocapture`。
- 期待結果: (1) 全部ある。`provisional.txt` の sv-sim の暫定が §10 の表 (本書の暫定) と一致。(2) Icarus で流れる (コンパイルエラーは意図した項目だけ)。(3) sv-sim の実行で M2a の行が全部 `MATCH` (`NOEXP` は理由付きのものだけ)。`provisional.txt` に行頭の `#+ ` (未登録の実行) が残っていない。`vcs_check.rs` の `NOT_RUN_M2A` が空。M1 の行は REG-2。
- 根拠: plan §9.4、§10.2 VC-2。担当: T20。実行: 自動 + CI + 手動 (VCS はユーザ、U-4)。

#### M2-TC79 性能: スイッチ網とゲートの鎖 (T11b、T11c) (v1.1 で追加)
- 入力と期待結果 (release、3 回の中央値。実測値を記録):
  | # | 入力 | 期待 |
  |---|---|---|
  | 1 | 制御 x のスイッチ 64 個・節点 1,025 個の 1 つながりの網 | `solve` 1 回が 1 ms 以内 |
  | 2 | 電源を共有する N 段のインバータの鎖の入力の変化 1 回。スカラ、ベクタ 1 本 (番号が昇順・逆順・乱数) | N = 1,024 と 256 の時間の比が 8 以内 (N に比例)。解いた節点と辺の延べ数はスカラの 4 倍以内 |
  | 3 | ベクタ 1 本 `wire [N:0] n;` の上の N 段の `not` の鎖 (T11c) | N = 12,288 と 3,072 の、入力の変化 1 回の時間の比が 8 以内 (比例なら 4、二次なら 16)。**本書の提案 (Q-11)** |
  | 4 | ベクタ 1 本に、独立な網の部分 (`tranif1` 1 個ずつ) が N 個ある形で、1 か所の制御だけを変える (T11c) | N = 12,288 と 3,072 の、変化 1 回の時間の比が 2 以内 (変わらない部分を解き直さない)。**本書の提案 (Q-11)** |
- 出力の値 (鎖の最後のビット) が正しいことも確かめる。
- 根拠: plan §13.3 T11b の 6、STATUS 2026-12-22 (M2-T11b のレビューの (6)、M2-T14b-1)。担当: T11b、T11c、T19a。実行: 1・2 は手で組んだ MIR (`svsim-runtime` の `#[ignore]`)、3・4 は `cargo test --release -p svsim-cli --test perf -- --ignored` (B)。

### 5.8 M2b — generate・階層 (H-1、H-2、T6・T9・T17)

#### M2-TC60 generate の展開と名前 (§27.3〜§27.6)
- 入力と期待結果:
  1. ループ: `genvar i; for (i = 0; i < 4; i = i + 1) begin : g reg [3:0] r; initial #1 $display("%m"); end` → `top.g[0]`〜`top.g[3]` の 4 行 (表示の順は同じ時刻の複数のプロセスなので、ソートして比べるか、1 つのプロセスから `g[k].r` を読む形にする)。
  2. 条件・case: `parameter P = 2; if (P == 1) begin : a … end else begin : b … end`、`case (P) 1: … 2: begin : c … end default: … endcase` → 選ばれたブロックだけ。
  3. **名前の無いブロック** (§27.6 の例、記憶。暫定 [V-103]):
     ```verilog
     module top;
       parameter genblk2 = 0;
       genvar i;
       if (genblk2) begin reg a; initial #1 $display("%m"); end         // top.genblk1
       else begin reg b; initial #1 $display("%m"); end                  // top.genblk1
       if (genblk2) begin reg a; initial #2 $display("%m"); end          // top.genblk02 (genblk2 が既に使われている)
       else begin reg b; initial #2 $display("%m"); end                  // top.genblk02
       for (i = 0; i < 1; i = i + 1) begin : g1                          // 3 番目の構成 (名前あり)
         if (1) begin reg a; initial #3 $display("%m"); end              // top.g1[0].genblk1
       end
       for (i = 0; i < 1; i = i + 1)                                     // 4 番目: genblk4
         if (1) begin reg a; initial #4 $display("%m"); end              // top.genblk4[0].genblk1
       if (1) begin reg a; initial #5 $display("%m"); end                // top.genblk5
     endmodule
     ```
     期待出力: `top.genblk1`、`top.genblk02`、`top.g1[0].genblk1`、`top.genblk4[0].genblk1`、`top.genblk5` (この順。時刻をずらしてある)。
     (4 番目のループの本体の `if` は begin〜end の無い条件の generate なので「直接の入れ子」の扱いを受けるかどうかで名前が変わりうる。上の期待は「ループの本体は常にブロック」の読み (記憶)。T6 の報告と照合し、食い違えば V-103 に追加。)
  4. 直接の入れ子 (§27.5、記憶): `if (A) begin : blk … end else if (B) begin : blk2 … end` の `else if` は別のスコープを作らない (`top.blk2` であって `top.genblk1.blk2` ではない)。
  5. genvar の重複: `for (i = 0; i < 4; i = i + 0)` (同じ値が 2 回) → EL エラー。`for (i = 0; i < 4; i = i)` も。燃料切れ (非常に長いループ) → EL エラー (時間切れではなく)。
  6. 1364 の `generate`〜`endgenerate` の有無で結果が同じ。
  7. generate の中の `localparam`、genvar を引数にした定数関数。
- 根拠: §27.3〜§27.6 (記憶)、plan §6.1。暫定 [V-103]。担当: T6、T9、T17。実行: `cargo test -p svsim-elab --test gen` と `e2e_m2b` / 自動 (G/X)。

#### M2-TC61 generate ブロックの中の項目への階層名と特殊化の共有
- 入力と期待結果:
  1. `top` から `g[2].r` を読み書き、`g[1].u.x`、`gen[1].f()` の呼び出し (§6.5、§6.6)。範囲外 `g[9].r` → EL エラー。
  2. 特殊化の共有のゴールド: 本体が genvar に依存しないブロック 4 個は特殊化 1 個 (plan §6.1 の鍵: genvar の値が鍵に入るので、**genvar を参照するブロックは値ごとに別**、参照しないブロックも鍵に外側の genvar の値が入るので別、という plan の定義どおりの数をゴールドにする。T9 の報告の特殊化の数と照合)。
  3. VCD の `$scope` (generate ブロックの種類は暫定 `begin`、名前 `g[0]`) 暫定 [V-103]。
- 根拠: §23.6、§23.7、§27、plan §6.1、§6.5。担当: T9、T17。実行: `gen`、`e2e_m2b`、`vcd_output` / 自動。

#### M2-TC62 generate の中の宣言の型付け
- 入力と期待結果: `for (i = 1; i <= 3; i = i + 1) begin : g wire [i-1:0] w; end` → `g[1].w` は 1 ビット、`g[3].w` は 3 ビット (`$bits` 相当の幅を `%b` の桁数で確かめる)。
- 根拠: plan §6.1 (型検査)。担当: T9。実行: `e2e_m2b` / 自動 (X)。

#### M2-TC63 generate の中のドライバ・ゲート・pull・inout (R-9)
- 入力と期待結果:
  1. `for (i…) assign bus[i] = …;` で外側のネットを駆動し、別に `assign bus[2] = …;` → bus[2] だけ単位 (2 ドライバ)。MIR のゴールドが「同じ形を generate なしで書いた設計」(TC40 の 13 番の形) と同じ単位・枠の数。
  2. generate で作る `bufif1` の配列 (8 個) → 8 個の `GateInfo`、出力のネットは `Strength` の単位。
  3. generate の中の `pullup (bus[i])` → 定数のドライバの枠。
  4. パッドの配列: `for (i…) begin : pad  io_cell c(.pad(pads[i]), …); end` (inout) → 別名で親の `pads[i]` と同じ単位。open-drain の動作が TC44 と同じ値。
  5. `wire [7:0] m [0:4095]` を generate で要素ごとに駆動、要素 5 だけ 2 ドライバ → 単位は要素 5 だけ (PERF-3 (2) と同じ形)。
- 根拠: plan §6.1 (R-9)、§4.2。担当: T9、T17。実行: `cargo test -p svsim-mirgen --test gen_nets_golden`、`e2e_m2b` / 自動 (G/X)。

#### M2-TC64 インスタンスの配列 (§23.3.3.5、§28.3.5〜§28.3.6)
- 入力と期待結果:
  ```verilog
  // M2-TC64  §23.3.3.5 (推定)、暫定 [V-104]
  module m(input [1:0] a, input c, output [1:0] y); assign y = a ^ {2{c}}; endmodule
  module top;
    reg [7:0] A; reg C; wire [7:0] Y; wire [3:0] G; reg [3:0] P, Q;
    m u[3:0] (.a(A), .c(C), .y(Y));        // a: 8 = 2 × 4 で分配、c: 1 = ポートの幅で全要素に同じ
    nand g[3:0] (G, P, Q);
    initial begin
      A = 8'b11_10_01_00; C = 0; P = 4'b1100; Q = 4'b1010;
      #1 $display("%b %b %b", Y, u[2].a, G);
      C = 1;
      #1 $display("%b", Y);
    end
  endmodule
  ```
  期待: `11100100 10 0111` (u[3] ← A[7:6]、…、u[0] ← A[1:0]。u[2].a = A[5:4] = 10。G = ~(P & Q) = ~1000 = 0111)、次に `00011011`。
  幅の不一致 (`.a(A[6:0])`: 7 ≠ 2 と ≠ 8) → EL エラー。`%m` は `top.u[2]` 暫定 [V-104]。`m u[0:3]` (昇順) は u[0] が上位のビット (左の添字に上位、記憶)。
- 根拠: §23.3.3.5、§28.3.5〜§28.3.6 (推定・記憶)、plan §6.2。担当: T9、T17。実行: `e2e_m2b` / 自動 (X)。

#### M2-TC65 `defparam` (§23.10.1)
- 入力と期待結果:
  ```verilog
  module m; parameter W = 1; initial #1 $display("%m W=%0d", W); endmodule
  module top;
    m #(.W(4)) u1(); m u2(); m u3();
    defparam u1.W = 8;           // #(…) より優先 [V-105]
    defparam u2.W = 3;
    defparam u3.W = 5; defparam u3.W = 6;   // 後のもの [V-105]
  endmodule
  ```
  期待 (時刻 1 の 3 行、順は ID で並べて比べる): `top.u1 W=8`、`top.u2 W=3`、`top.u3 W=6`。
  追加: (1) `defparam` が generate の構成を変える (W で generate の if を切り替え) → 反復で収束。(2) 互いに依存して収束しない (`defparam a.P = b.P + 1; defparam b.P = a.P + 1;` の形) → 上限 16 回で EL エラー。(3) generate ブロック・インスタンスの配列の中から外の階層のパラメータを変える → EL エラー。(4) `localparam` への `defparam` → エラー。
- 根拠: §23.10.1 (推定、記憶)、plan §6.3。暫定 [V-105]。担当: T9。実行: `cargo test -p svsim-elab --test defparam`、`e2e_m2b` / 自動 (U/X)。

#### M2-TC66 上向き・別トップの階層参照とパラメータの階層名 (§23.6、§23.8)
- 入力と期待結果:
  1. モジュール名での上向き参照: `module leaf; initial #1 $display("%0d", mid.x); endmodule` (祖先の `mid` モジュールの `x`) と、インスタンス名での上向き参照 (`u_mid.x`)。暫定 [V-106]。
  2. 別トップの参照: トップ 2 個 (`top`、`tb`) で `tb` から `top.x`。
  3. 上向きの単純名のタスク呼び出し (自分のモジュールに無いタスク `t()` を祖先から) 暫定 [V-106]。
  4. 特殊化の分割: 同じモジュール・同じパラメータの 2 インスタンスで、上向きの参照の先の型 (幅) が違う → 別の特殊化 (ゴールド)。下向きだけの特殊化は分割しない。
  5. パラメータの階層名参照 `u1.W` を式で読む → 値 (8)。範囲の中 (`wire [u1.W-1:0] x;`) → SM/EL エラー。
- 根拠: §23.6、§23.8 (Figure 23-2、記憶)、plan §6.4。担当: T9。実行: `cargo test -p svsim-elab --test hier_up`、`e2e_m2b` / 自動 (U/X)。

#### M2-TC67 階層名の途中の選択のパース (§23.6、§23.7)
- 入力と期待結果: `g[1].r`、`u[2].q`、`a.g[0].b[1].c` が CST に `HierSeg` の添字として残る (ゴールド)。非定数の添字 `g[i].r` (i が変数) → SY/SM エラー。構造体のメンバの選択 (SV) は M3 のまま `UN0215`。
- 根拠: plan §6.5。担当: T6。実行: `cargo test -p svsim-syntax --test parse_expr` / 自動 (G)。

### 5.9 M2b — 手続き (H-3、T15・T16)

#### M2-TC68 `disable` (§9.6.2)
- 入力と期待結果:
  1. break の形 (速い道 `Jump`):
     ```verilog
     initial begin : outer integer i; for (i = 0; i < 10; i = i + 1) begin if (i == 3) disable outer; $display("i=%0d", i); end end
     ```
     → `i=0` `i=1` `i=2`。continue の形 (`begin : body if (i == 3) disable body; $display… end`) → 3 を除く 0〜9。MIR のゴールドで `Terminator::Jump` (runtime を通らない)。
  2. 他のプロセスから: `initial begin begin : blk #100 $display("X"); end $display("%0t after", $time); end` と `initial #10 disable blk;` → `10 after` (`X` は出ない)。暫定 [V-96]。
  3. タスク: `task t; begin #50 $display("t end"); end endtask` を 2 つのプロセスが時刻 0 に呼び、時刻 10 に `disable t;` → 両方が 10 に呼び出しの次へ (`t end` は出ない)。暫定 [V-95]。
  4. タスクの output の書き戻し: `task t2(output [3:0] o); begin o = 5; #10 o = 7; end endtask` を `t2(v)` で呼び、時刻 5 に disable → v は呼び出し前の値のまま (書き戻さない) 暫定 [V-94]。
  5. タスクの中のブロック (速い道を使わない、m-10 (a)): タスクの中の名前付きブロックを 2 スレッドが同時に実行中に disable → 両方止まる。
  6. 関数の中の囲むブロック: `function f; … begin : fb … disable fb; … end … endfunction` → 許す (Jump)。関数の中から外のブロック・タスクを disable → `UN` (M2 の制限) 暫定 [V-96]。
  7. fork の子の終了: `begin : blk fork #10 $display("a"); #20 $display("b"); join end` を時刻 5 に disable → `a`・`b` とも出ない。
  8. 切り離したスレッドを殺さない: `begin : blk a <= @(posedge clk) 1; #100; end` を disable しても、次の posedge で a = 1 になる。`force` の追従も止まらない。暫定 [V-96]。
  9. 待ち合わせ・遅延の取り消し: disable したブロックの `@(e)` 待ちに後で e が起きても何も起きない。
  10. 決定性: 複数のスレッドが対象のとき、再開は `ThreadId` 順 (6 順序で出力が同じ)。
  11. 自分自身を disable したスレッドが、`Disable` の後で正しく出口から続く (T15 の申し送り: 局所の状態の読み直し)。入れ子の名前付きブロックの外側を内側から disable。
- 根拠: §9.6.2 (推定)、plan §5.2、m-10。暫定 [V-94、V-95、V-96]。担当: T15、T16。実行: `cargo test -p svsim-runtime --test disable`、`e2e_m2b` / 自動 (U/X)。

#### M2-TC69 代入内のイベント制御 (§9.4.5、Table 9-3)
- 入力と期待結果:
  ```verilog
  // M2-TC69  §9.4.5。暫定 [V-97, V-98]
  module top;
    reg clk = 0; always #5 clk = ~clk;
    reg [3:0] a, b, c, e, f; integer n;
    initial begin
      b = 1; a = 0; c = 0; e = 0; f = 0;
      a <= @(posedge clk) b;            // 右辺 1 をこの場で評価
      c <= repeat (2) @(posedge clk) b; // 2 回目の posedge (15) で
      b = 2;
      e = repeat (2) @(posedge clk) b;  // ブロッキング: b を 0 に評価 (= 2)、15 に代入、ここで待つ
      $display("%0t e=%0d", $time, e);  // 15 e=2
      n = 0;
      f = repeat (n) @(posedge clk) 4'd9; $display("%0t f=%0d", $time, f);  // 15 f=9 (待たない) [V-97]
      n = 'bx;
      f = repeat (n) @(posedge clk) 4'd8; $display("%0t f=%0d", $time, f);  // 15 f=8 [V-97]
    end
    initial begin #6 $display("%0t a=%0d", $time, a); #10 $display("%0t c=%0d", $time, c); $finish; end
  endmodule
  ```
  期待出力: `6 a=1`、`15 e=2`、`15 f=9`、`15 f=8`、`16 c=1`。
  - `a <= @(posedge clk) b` の後、起動した側は待たずに次の文へ (b = 2 の代入が時刻 0)。a は 5 の NBA で 1 (評価時の値)。
  - 負の回数 (`repeat (-1)`) も待たない。左辺の動的な添字 `m[k] <= @(posedge clk) v;` は文の実行時の k を使う。
- 根拠: §9.4.5 (Table 9-3、Figure 9-1)、plan §5.3。暫定 [V-97、V-98]。担当: T15、T16。実行: `e2e_m2b` / 自動 (X)。

### 5.10 M2b — システムタスク・UDP (H-4、T6・T13)

#### M2-TC70 ファイル I/O・`$writemem`・数学関数 (§21.3、§21.5、§20.8)
- 入力と期待結果:
  1. `fd = $fopen("o.txt", "w"); $fdisplay(fd, "A%0d", 1); $fwrite(fd, "B"); $fclose(fd); fd = $fopen("o.txt", "r");` → `$fgetc` を EOF (-1) まで読んで表示 → `A`, `1`, `\n`, `B` の 4 文字、その後 `$feof(fd)` ≠ 0。fd の値そのものは表示しない (値は暫定 [V-108])。
  2. MCD: `m = $fopen("m.txt");` → 1 以外の 2 の冪 (bit 0 は標準出力)。`$fdisplay(m | 1, "X")` → 標準出力とファイルの両方。`$fdisplay(1, …)` は標準出力。
  3. `$fstrobe`・`$fmonitor` は時刻の終わりに書く (M1 の Postponed と同じ)。`$fflush`。
  4. 開けない (`$fopen("/nonexistent/x", "r")`) → 0。
  5. `$writememh("w.hex", mem)` → `$readmemh("w.hex", mem2)` → `mem2 == mem` (内容だけ比べる。ファイルの書式 (アドレスの注釈の有無) は比べない)。X/Z を含む要素は x/z のまま往復。`$writememb` も同じ。
  6. 数学関数: `$ln(1.0)` = 0.0、`$log10(100.0)` = 2.0、`$exp(0.0)` = 1.0、`$sqrt(16.0)` = 4.0、`$pow(2.0, 10.0)` = 1024.0。定数式の中 (`parameter real P = $sqrt(4.0);`) でも使える。`$sqrt(-1.0)`、`$ln(0.0)` の表示は C の数学関数の値 (NaN・-inf) で、`%f` の表示の文字列は暫定 (記録のみ)。
  7. ケースごとの作業ディレクトリ: コーパスの runner で、相対パスのファイルがケースの一時ディレクトリにできる (T18)。
- 根拠: §21.3、§21.5、§20.8 (推定)、plan §7。暫定 [V-108]。担当: T13、T18。実行: `cargo test -p svsim-runtime --test systask_file`、`e2e_m2b` / 自動 (U/X)。

#### M2-TC71 UDP (U-3)
- **案 (b) (推奨、本書の前提)**:
  1. 定義のパース (CST のゴールド): 組み合わせ (`table 0 0 : 0; 1 ? : 1; endtable`)、順序 (`reg q; initial q = 0; table (01) 0 : ? : 1; r ? : ? : -; f ? : ? : -; * ? : ? : -; b ? : ? : -; endtable`)、`?`・`*`・`(01)`・`(0x)`・`b`・`r`・`f`・`p`・`n`・`-` の字句を含む。panic・`SY` なし。
  2. UDP の定義を含むが使わないファイルの RTL が実行できる (通常の設計と同じ出力)。
  3. UDP をインスタンス化 → `UN` (T6 の範囲 `UN0230`〜`UN0239`)。
  4. 壊れた table (`endtable` が無い) → `SY` エラーで回復 (panic なし)。
- **案 (a) の場合の差分**: 1〜2 は「定義を含むファイルは `UN0001`」で、ゴールドは作らない。TC71 は「`UN0001` が出る」の 1 行だけになる。
- **案 (c) の場合の差分**: 3 が「評価する」になり、組み合わせの UDP (mux の真理値表、`?` と x の入力) と順序の UDP (レベル・エッジ、`-` の保持、初期値) の E2E を足す (§29、本書では期待値を作らない。U-3 の回答後に追加の test-plan を書く)。
- 根拠: §29、plan §1.3、§14.1 U-3。担当: T6。実行: `cargo test -p svsim-syntax --test parse_udp` / 自動 (G)。

### 5.11 M2b — 設計集・UN・性能・コーパス・VCS

#### M2-TC72 M2b の設計集 (DT-3)
- 手順と期待結果: TC50・TC51 と同じ (`m2b_*`、必須 15 項目、15 本以上、VCD 3 本以上)。必須 (15) はパッドの配列で外側のバスを generate のループから多重駆動する形 (R-9)。ファイル I/O の設計はケースの作業ディレクトリで実行され、ファイルの中身を `$fgetc` で読み戻して標準出力で比べる (ファイルそのものは比べない)。
- 根拠: plan §9.1、§10.3 DT-3。担当: T21、T19b。実行: 自動 (D) + CI (I)。

#### M2-TC73 `UN` の棚卸しの完了 (UN-1)
- 手順: (1) TC58 の M2a の行をもう一度。(2) M2b: `UN0204` (インスタンスの配列)、`UN0205` (`defparam`)、`UN0206` (generate)、`UN0209` (`disable`)、`UN0210` (代入内の NBA のイベント制御・`repeat`)、`UN0213` (`support: M2` の行のシステムタスク全部: 表から機械的に列挙)、`UN0215` (定数の添字の選択)、`UN0301` (上向き・別トップ)、`UN0303` (パラメータの階層名) が出ない。(3) 静的検査: `grep -rn 'UN02(01|02|03|04|05|06|07|08|09|10|11)\b\|UN030[123]\b\|UN0401\b' crates/*/src --include='*.rs'` で、定義 (`codes.rs`) とテスト以外に発行箇所が無い。`crates/svsim-mir/src/systask.rs` の表に `support: M2` の行が無い。
- 期待結果: 1〜3 がすべて成り立つ。残る `UN` (plan §1.4 の「M2 でも残る」) は出る。
- 根拠: plan §1.4、§10.3 UN-1。担当: T6、T9、T13、T16、T17。実行: 自動 + 静的検査。

#### M2-TC74 generate・配列・defparam の E2E (支援)
- 入力: TC60 の 3、TC64、TC65 の SV と、generate のループのカウンタの配列 (`for (i…) begin : c always @(posedge clk) cnt <= cnt + i; end`、10 クロック後に `c[k].cnt` = 10 × k) を E2E にする。
- 期待結果: 各 TC に書いた値。
- 担当: T18/T19b。実行: `cargo test -p svsim-cli --test e2e_m2b` / 自動 (X)。

#### M2-TC75 `disable`・代入内イベントの E2E (支援)
- 入力と期待結果: TC68 の 1〜4・7・8 と TC69 の SV。
- 担当: T18/T19b。実行: `e2e_m2b` / 自動 (X)。

#### M2-TC76 ivtest の M2b の目標 (IV-2)
- 手順と期待結果: TC56 と同じで、分母を `ivtest-m2` 全体 (§9.3 の D_all) にする。U-2 の目標 (出発点 80%)。分類は `ivtest-triage-m2b.md`。U-3 が (b) なら、UDP を定義だけ含むケースの変化 (`UN0001` → 先へ進む) を別に記録する (分母には入れない: plan §9.2 は UDP を部分集合に入れない)。
- 根拠: plan §9.2、§10.3 IV-2。担当: T19b、test-runner。実行: (C)。

#### M2-TC77 性能 (PERF-3 (2)(3))
- 入力: (2) TC63 の 5 の形 (4096 要素の配列のネット、generate で要素ごとに駆動、要素 5 だけ多重ドライバ) で実行 10 万回の変化。(3) 4096 回の generate のループ (各回に `always` 1 個) の elab〜mirgen。
- 期待結果: 時間とメモリ (最大常駐) の実測値を記録 (`/usr/bin/time -v`)。目標は上限だけ: (2) の実行が release で 5 秒以内 (本書の提案。plan は記録だけなので、超えた場合も不合格ではなく報告。Q-5 の確認事項)。単位が 1 個、枠が 2 個であることを MIR の統計で確かめる (これは合否に入れる)。
- 根拠: plan §10.1 PERF-3、R-7、m-20。担当: T19b。実行: `cargo test --release -p svsim-cli --test perf perf3 -- --ignored` (B)。

#### M2-TC78 VCS 確認用テスト集 (M2b、VC-3)
- 手順と期待結果: TC59 と同じで、V-94〜V-98、V-103〜V-106、V-108 (M2b の項目) を対象にする。
- 根拠: plan §9.4、§10.3 VC-3。担当: T22。実行: 自動 + CI + 手動。

---

## 6. 強度の組み合わせの独立な期待値表 (TC14、TC19、TC20)

### 6.1 計算の方法
plan §3.1〜§3.2 の文章から、次の定義を本エージェントが Python で書いて計算した (実装・T2 の参照モデルとは独立)。
- 尺度の位置 0〜14 = `Su0 St0 Pu0 La0 We0 Me0 Sm0 HiZ Sm1 Me1 We1 La1 Pu1 St1 Su1`。値は範囲 `[lo, hi]`。
- `comb_point(k, a, b)`: どちらかが HiZ なら他方。強さが違えば強い方。同じ強さ・同じ値ならそれ。同じ強さ・逆の値: wire は `[s の 0, s の 1]`、wand は 0 側、wor は 1 側。
- `comb(k, A, B) = hull { comb_point(k, x, y) | x ∈ A, y ∈ B }`。
- 検算: 120 通りの全 2 つ組で交換則、全 3 つ組で結合則 — wire/wand/wor とも**反例 0**。

### 6.2 固定の例 (付録 A の 7 例 + 追加 30 例)
「`%v`」の列は §6.4 の書式 (暫定 [V-80])。

| # | 種類 | 入力 A | 入力 B | 結果の範囲 | `%v` | 4 値 | 備考 |
|---|---|---|---|---|---|---|---|
| A-1 | wire | StX | Pu1 | [St0, St1] | StX | x | |
| A-2 | wire | StL | Pu1 | [St0, Pu1] | 65X | x | open-drain の x + pullup |
| A-3 | wire | StL | StH | [St0, St1] | StX | x | |
| A-4 | wire | PuL | WeH | [Pu0, We1] | 53X | x | |
| A-5 | wand | St0 | StX | [St0, St0] | St0 | 0 | |
| A-6 | wire | PuL | Pu1 | [Pu0, Pu1] | PuX | x | [V-113] |
| A-7 | wire | [St0, Pu0] | WeH | [St0, Pu0] | 650 | 0 | [V-114] |
| E-1 | wire | St0 | St1 | [St0, St1] | StX | x | |
| E-2 | wire | Su0 | St1 | Su0 | Su0 | 0 | |
| E-3 | wire | Pu0 | We1 | Pu0 | Pu0 | 0 | |
| E-4 | wand | St0 | St1 | St0 | St0 | 0 | |
| E-5 | wor | St0 | St1 | St1 | St1 | 1 | |
| E-6 | wand | We0 | St1 | St1 | St1 | 1 | [V-82] 強い方 |
| E-7 | wor | We0 | St1 | St1 | St1 | 1 | |
| E-8 | wand | Pu0 | Pu1 | Pu0 | Pu0 | 0 | [V-82] |
| E-9 | wor | Pu0 | Pu1 | Pu1 | Pu1 | 1 | [V-82] |
| E-10 | wand | HiZ | St1 | St1 | St1 | 1 | |
| E-11 | wand | StX | St1 | [St0, St1] | StX | x | Table 6-3 の x & 1 = x |
| E-12 | wor | StX | St0 | [St0, St1] | StX | x | x \| 0 = x |
| E-13 | wor | StX | St1 | St1 | St1 | 1 | x \| 1 = 1 |
| E-14 | wire | StL | Pu0 | [St0, Pu0] | 650 | 0 | |
| E-15 | wire | StH | Pu0 | [Pu0, St1] | 56X | x | tranif の制御 x (W-3) と同じ形 |
| E-16 | wire | StL | StL | StL | StL | x (L) | [V-79] |
| E-17 | wire | StH | We0 | [We0, St1] | 36X | x | |
| E-18 | wire | PuH | St0 | St0 | St0 | 0 | |
| E-19 | wire | StL | Su1 | Su1 | Su1 | 1 | |
| E-20 | wire | [Pu0, Me0] | HiZ | [Pu0, Me0] | 520 | 0 | |
| E-21 | wire | [Pu0, Me0] | We1 | [Pu0, We1] | 53X | x | |
| E-22 | wire | [St0, Pu1] | We0 | [St0, Pu1] | 65X | x | |
| E-23 | wire | StL | PuH | [St0, Pu1] | 65X | x | |
| E-24 | wand | StL | St1 | [St0, St1] | StX | x | z & 1 = 1、0 & 1 = 0 の hull |
| E-25 | wor | StL | St1 | St1 | St1 | 1 | |
| E-26 | wand | StH | St0 | St0 | St0 | 0 | |
| E-27 | wor | StH | St0 | [St0, St1] | StX | x | |
| E-28 | wire | PuL | Pu0 | Pu0 | Pu0 | 0 | |
| E-29 | wire | Sm0 | Sm1 | [Sm0, Sm1] | SmX | x | 電荷どうし |
| E-30 | wire | HiZ | HiZ | HiZ | HiZ | z | |

### 6.3 3 個以上のドライバ (TC22、順序)
- St0, St1, Pu1 (wire) → StX (どの順でも)。
- (strong0, highz1) の 1 × 3 + pullup → Pu1。そのうち 1 個が 0 → St0。1 個が x → 65X (TC44)。
- wand: St0, We1, StX → St0。wor: St1, We0, StX → St1。
- bufif1 (ctl x, data 0) = StL、bufif1 (ctl x, data 1) = StH、pullup = Pu1 → StL + StH + Pu1 = [St0, St1] = StX (V-81)。

### 6.4 `%v` の書式 (記憶。暫定 [V-80])
| 範囲 | 書式 | 例 |
|---|---|---|
| HiZ | `HiZ` | |
| 点 (曖昧でない) | 強度の略記 2 文字 + 値 (`0`/`1`) | St0、Pu1、Me0 |
| 両端が同じ強さで 0 側と 1 側 | 略記 + `X` | StX、PuX |
| HiZ を含み片側だけ (L/H) | 強い方の端の略記 + `L`/`H` | StL、PuH |
| それ以外 (両端の強さが違う) | 数字 2 桁 (`0`/`1` は強い方が先、`X` は 0 側・1 側の順) + 値 (`0`/`1`/`X`) | 65X、520、36X、`631` (= [We1, St1]、Q-8) |
- 強度の略記 (Table 21-5、記憶): Su (7)、St (6)、Pu (5)、La (4)、We (3)、Me (2)、Sm (1)、Hi (0、HiZ だけで使う)。
- 1364 の `%v` の例 (記憶) に `520`・`65X`・`PuH` の形が出ることと整合する。

---

## 7. スイッチ網の期待値 (TC21、TC28、TC47)

### 7.1 計算の方法 (v1.1 で書き直し)
**定義** (plan §4.9.1・§4.9.2、v1.10)。まとめると「負けた値は通らない。引き分けは両方通る」。
1. **世界**: 曖昧さを全部決めた網。各節点の own の範囲の点 (下端・上端、HiZ を含めば HiZ)、制御 x/z のスイッチのオン/オフ (スイッチごとに独立)、値 x の上書きの 0 と 1 を 1 つずつ選ぶ。
2. **1 つの世界の解**: 節点ごとの強さ S と側の集合 D。(P1) S は、own と、隣の S を `r_e` (TC16 の表) で減衰したものの最大。(P2) D は、S に等しい強さで来た側だけ。0 と 1 の両方なら `wire` 系は両方、`wand` は 0、`wor` は 1。
   (P1') S > 0 と D が空でないことは同値。(P3) D の各側には own か上書きから始まる鎖がある (輪を回って戻るだけの値は認めない)。上書きされた節点は strong の値に固定され、来た値を中継しない。
3. **節点の値**: 全部の世界の解の hull。
4. **電荷**: 駆動されていない節点の間だけで、own の代わりに電荷 (容量の強度) を置いて同じ規則で解き、駆動の結果と合わせる。値が変わらなくなるまで解き直す。

**v1 の計算方法は廃止**: v1 は「源ごとに、最も強い経路で届く値を求めて `comb` で畳み込む」定義だった。途中の節点で負けた値が先に届くので、W-13・W-14・W-16・W-17・W-18・W-20〜W-22 などで値が変わる。W-1〜W-12 の値はどちらの定義でも同じ (途中で負けた値の先に、強さの並ぶ節点が無い)。

**値の出所**: plan §4.9.7・§13.3。2026-12-22 に、次の網を参照モデル `settle_network` で計算し、VCS 確認用テスト集の形で一致を確かめた: W-13〜W-18、W-20、W-22 (両方の形)、W-23、W-24、W-26 (a)(b)(d)(e)、W-30。残りは T11b-ref・T11b の固定のテストが見る。

### 7.2 期待値 (節点の種類は、書いていなければ `wire`。`%v` は §6.4)
| ID | 網 | 制御 | 期待 (節点: 値) | 暫定 |
|---|---|---|---|---|
| W-1 | a=St1 (`assign`) –tran– b –rtran– c –rtran– d –rtran– e | — | a St1, b St1, c Pu1, d We1, e Me1 | V-86 |
| W-2 | a=Su1 (`supply1` のネット) –tran– b –rtran– c | — | a Su1, b St1, c Pu1 | V-86 |
| W-3 | a=St1 –tranif1(ctl)– b (pulldown) | ctl=0 | a St1, b Pu0 | |
| W-3 | 同上 | ctl=1 | a St1, b St1 | |
| W-3 | 同上 | ctl=x (z も同じ) | a St1, b 56X | V-87 |
| W-4 | a=St0 –tran– b –tran– c=St1 | — | a StX, b StX, c StX | |
| W-5 | a=St0 –rtran– b –tran– c=St1 | — | a St0, b St1, c St1 | V-86 (a は c の St1 が rtran で Pu1 に下がって St0 に負ける) |
| W-6 | a=We0 –tranif0(ctl)– b=Pu1 | ctl=x | a 35X, b Pu1 | V-87 |
| W-7 | a=Su1 –rtranif1(ctl)– b (ドライバなし) | ctl=x | a Su1, b PuH | V-86, V-87 |
| W-8 | a=St1; a –rtran– b –rtran– d; a –tran– c –rtran– d (ひし形) | — | a St1, b Pu1, c St1, d Pu1 | (2 経路の強い方) |
| W-9 | a=St1 –tranif1(c1)– b –tranif1(c2)– c=We0 | c1=x, c2=x | a St1, b 36X, c 36X | V-87 |
| W-10 | a=StL (bufif1 の data 0、ctl x) –tran– b=Pu1 | — | a 65X, b 65X | V-81 |
| W-11 | t1 = `trireg (large)` 保持 1、t2 = `trireg (small)` 保持 0、t1 –tranif1(c)– t2、ドライバなし | c: 0 → 1 | t1 La1、t2 La1 (大きい容量が勝つ。記憶) | V-85 |
| W-12 | a=St0 –rtran– b (pullup) | — | a St0, b PuX | V-86 (rtran で St0 → Pu0 が b の Pu1 と同じ強さで衝突) |

**W-13〜W-42** (v1.1 で追加。値は節点を書いた順。n* は上書きされた節点。`a / b` は形が 2 つあるときの順)
| ID | 網 | 期待 | 暫定 |
|---|---|---|---|
| W-13 | St1 –tran– supply0 –tran– c | StX Su0 St0 | V-126 |
| W-14 | supply1 –tran– supply0 –tran– c。runtime では両端が電源のスイッチを除く (TC28、TC40 の 10c) | Su1 Su0 St0 | V-126 |
| W-15 | St1 –rtran– supply0 –rtran– c | St1 Su0 Pu0 | V-126 |
| W-16 | 電源を共有する CMOS インバータ 2 個、入力 (0,1) (1,1) (x,1) (x,0) | (o1 o2) St1 St0、St0 St0、StX St0、StX St1 | V-127 |
| W-17 | インバータの 3 段の鎖、入力 x → 0 → 1 | xxx → 101 → 010 | V-128 |
| W-18 | trireg Me1 –tranif1– trireg Sm0 –rtran– w、オンの後オフ | Me1 Me1 Sm1、オフの後 Me1 Sm1 Sm1 | V-129 |
| W-19 | 駆動の無い `tran` 3 個の輪 / St1 –tran– We0 –rtran– c –rtran– (最初に戻る) | HiZ HiZ HiZ / St1 St1 Pu1 | |
| W-20 | a=St1 –tran– m (`wand`) –tran– b=St0、m –tran– c (a m b c) / m が `wor` | StX St0 St0 St0 / St1 St1 StX St1 | V-130 |
| W-21 | St0 –tran– `wand` –tran– `wor` –tran– St1 / 両端を入れ替えた形 | St0 St0 St1 St1 / StX StX StX StX | V-130 |
| W-22 | St1 –tran– m –tran– St0、m –tran– c (`wand`) (a m b c) / StX –tran– `wand` | StX StX StX St0 / StX StX | V-130 |
| W-23 | St0 –tran– Pu1 –tranif1(x)– Pu0。**Icarus 12 は右端が `65X`** (制御 0 と 1 では Icarus も 0)。未解決で、VCS の結果で決める | St0 St0 650 | V-87 |
| W-24 | St1 –tranif(x)– y –tranif(x)– St1 (a b y) | St1 St1 StH | V-131 |
| W-25 | supply0 に Su1 のドライバ –tran– c | SuX StX | V-111 |
| W-26 | (a) St1 –tran– n*=0 –tran– c、(b) St1 –tran– n*=z –tran– Pu0、(c) Pu1 –tran– n*=x –rtran– c、(d) n*=1 –tran– St0、(e) (a) を `release` | (a) StX St0 St0、(b) St1 HiZ Pu0、(c) StX StX PuX、(d) St1 StX、(e) St1 St1 St1 | V-125 |
| W-27 | trireg Me1 –tran– trireg Me0 / trireg La1 –rtran– trireg Me0 | MeX MeX / La1 MeX | V-85、V-86 |
| W-28 | trireg La1 –tran– n (own [Sm0, We1]。解き直しが 1 回要る) | LaX LaX | V-84 |
| W-29 | StH で駆動した trireg (Me、保持 1) –tran– trireg (Sm、保持 0) | [Me1, St1]、[Sm1, St1] | V-84 |
| W-30 | 駆動の無い trireg への `force` 1 → `release` (単独 / `tran` でつながった trireg (Sm、保持 0) あり) | Me1 / Me1 Me1 | V-125 |
| W-31 | (性質、E-1) `tran`/`tranif` だけ・supply なし・1 種類のネットの乱数の網と、縮めた 1 本のネット (TC21 の 2) | 全件一致 | |
| W-32 | (E-2) Pu1 –tran– Pu0 –rtran– `wand` (引き分けの節点から両側を配る) | PuX PuX We0 | V-130 |
| W-33 | (E-3) n*=x –tran– `wand` | StX StX | V-125、V-130 |
| W-34 | (E-4) supply0 に `Su1` のドライバ –rtran– b –rtran– trireg (large、保持 1) | SuX PuX LaX | V-84、V-111 |
| W-35 | (E-5) 互いに制御し合う 3 例 (TC28 の 7)。スカラとベクタ、3 つの順 | 止まる。q ≠ qb | |
| W-36 | (E-6) 伝送ゲートのラッチ: 取り込み、閉じる、閉じたまま d を変える、開く | (n q) 10、10、10、01。3 つの順で同じ | |
| W-37 | (E-7) SRAM (弱いインバータ、`rtranif`): x から書き込み → 保持 → プリチャージ (Pu) → **プリチャージを切る** → 読み出し → 反転の書き込み。ビット線は `trireg` (medium)。切らずに読むと、セルの 0 側 (Pu) と衝突して x | 読み出しでビット線が `Pu1`/`Pu0`、セルは壊れない | |
| W-38 | (E-8) SRAM (`tranif` のインバータ) への書き込み。強度モデルの帰結で誤りではない (弱いインバータか `rtranif` が要る。m9-6) | x のまま | |
| W-39 | (E-9) プリチャージした trireg (medium、1) と内部の trireg (small、0) の共有 → 切る → 放電 | Me1 Me1 → Me1 Sm1 → St0 St0 | V-85 |
| W-40 | (E-10) core –tran– pad –rtran– pullup、core が z / 0 / 1 / StL | pad: We1 / St0 / St1 / x (4 値 1 / 0 / 1 / x) | |
| W-41 | (E-11) トランジスタのリング、en = x → 0 → 1 | x、確定、`RT0002` (10 秒以内) | |
| W-42 | (E-12) 値が変わる supply (V-111 の `Su1`、`force` 0/1/x/z と `release`)。`Rail` でなく節点になること | 参照モデルと一致 | V-111、V-125 |
- **電荷の衝突の先の `wor`** (V-130): trireg Me1 –tran– trireg Me0 –tran– `wor` は `MeX MeX MeX` (電荷の合わせ方と解き直しの順で決まる。計画の文章どおり、暫定)。
- W-11 と電荷の網も、参照モデルとの差分テストの対象 (v1 の「対象外」は廃止)。
- **V-132** (電源を `wire vdd = 1'b1; wire gnd = 1'b0;` と書いた形。V-128 と電源の強さだけが違う): `tranif0`/`tranif1` の 2 段・3 段の鎖は、入力 x → 0 → 1 → 0 でも、入力が最初から 0 でも、**全段と電源のネットが x のまま**。
  1 段目の出力が x の間は 2 段目の両方のスイッチがオンの世界があり、St の電源どうしが引き分けて x になり、その x が 1 段目を通って自分を保つ (§4.9.1 の帰結、暫定)。1 段だけなら x 1 0 1。対照の `pmos`/`nmos` の鎖は xxx → 101 → 010 → 101。
- Icarus 12 との照合 (M2-T11b-icarus、21 設計): 制御 0/1 の静的な網は、4 値がすべてこの表の定義と一致し、旧定義とは一致しなかった。違いは W-23 (上)、`wand`/`wor` を区別しない、1 段前の制御の値を使う、`trireg` 未対応。

---

## 8. 設計集に足す設計の要件 (T7、T21)

### 8.1 共通の要件 (M1 の規則 + M2 の追加)
1. Verilog-2005 の範囲で書く (手元に Icarus が無いので構文は慎重に)。ファイルは `.v`。名前の接頭辞は `m2a_`・`m2b_`。
2. **時刻 0 の競合を作らない**。値の表示は `#1` 以降、または `$strobe`。同じ時刻に複数のプロセスが表示する場合は時刻をずらす (6 順序で出力が同じこと)。
3. **値は主に `%b`/`%h` で確かめる**。`%v` は値と別の行に出し、書式だけの差 (V-80) で値の行まで `known_diff` にならないようにする (v1.1。v1 の「`%v` は 3 本まで」は、スイッチ網の設計 21 本を足したので廃止)。強度の効果は値で見える形にする (例: pull と strong の衝突で 0 になる、rtran の減衰で衝突の結果が変わる (W-5、W-12)、wand の強さの違い)。
4. U-5 は (a) に決まったので、部分選択でつないだ入力・出力ポートの形を入れてよい。**幅の違うポートを通る強度・余りのビット** (V-89) は、VCS の結果が出るまで入れない。
5. Icarus の既知の弱点 (記憶): trireg の減衰、`%v` の細部、tran の強度の細部、`tranif` の制御 x。これらは 1 本にまとめ、差があれば `known_diff` (`V-<n>` か `ICARUS:<種類>`) にする。
6. VCD を比べる設計を各区分で 3 本以上。VCD に隠れた信号が出ないこと (CR-9) は sv-sim 側で確かめる。
7. 先頭のコメントに対応する TC ID と条番号。自己検査 (`if (x !== exp) $display("FAILED …")`) を入れてよいが、出力は値も出す (Icarus と sv-sim の差を見るため)。
8. 遅延のある設計は、遅延より十分長い間隔で入力を変える部分と、慣性 (パルスが消える) を見る部分を分ける (慣性の細部は V-99/V-115 の暫定に依存するので、1 本にまとめる)。

### 8.2 M2a の必須 16 項目と設計の例
| # (plan §9.1) | 必須項目 | 設計の例 (名前は例) | 見るもの |
|---|---|---|---|
| (1) | open-drain バス (I2C 風、`(strong0, highz1)` 3 つ以上 + pullup、衝突と解放) | `m2a_i2c_open_drain` | スタート・ストップの条件、ACK、複数のマスタの衝突 (どれかが 0 なら 0)、解放で 1 |
| (2) | 双方向バス (`inout` 2 段、`assign … 'bz` と `bufif1`、読み戻し) | `m2a_bidir_bus` | TC45 の形を拡張 (メモリへの読み書き) |
| (3) | `wand`/`wor`/`triand`/`trior` | `m2a_wired_logic` | TC18 の表の全行 |
| (4) | `tri0`/`tri1` と未駆動 | `m2a_tri01` | 未駆動で 0/1、駆動で値 |
| (5) | `supply0`/`supply1` | `m2a_supply` | supply に連続代入しても supply の値 (V-111 の差の可能性あり) |
| (6) | `trireg` の電荷保持 (減衰なし) | `m2a_trireg_hold` | 駆動 → 保持で値を保つ |
| (7) | `%v` (pull と strong の衝突、bufif の制御 X) | `m2a_strength_display` | TC49 の一部 (1〜2 本に限る設計) |
| (8) | tran 網 (`tran`、`tranif1`、`rtran` の連鎖) | `m2a_tran_network` | W-1、W-3、W-5、W-12 の値を `%b` で (W-12 の b は x、W-5 の a は 0) |
| (9) | MOS スイッチ (`nmos`/`pmos`/`cmos`、pull で駆動したネットをデータ入力、強度の変化) | `m2a_mos_switches` | TC24 の形 (強度だけの変化で out2 の値が x → 1) |
| (10) | 全 n 入力ゲートと `buf`/`not` の複数出力 | `m2a_gates_all` | `and`〜`xnor` の 2/3 入力の全組み合わせ (z の入力を含む)、`buf (o1, o2, i)` |
| (11) | ゲートの遅延 (rise/fall/turnoff) | `m2a_gate_delays` | TC48 の g1・g3 |
| (12) | 連続代入の遅延の慣性 (短いパルス、予約中と同じ値の再評価) とネットの遅延 | `m2a_inertial_delay` | TC48 の yo・y2・nd |
| (13) | `force`/`release` (ネット・変数・階層名) | `m2a_force_release` | TC32 |
| (14) | `assign`/`deassign` | `m2a_assign_deassign` | TC33 |
| (15) | `` `unconnected_drive pull1`` | `m2a_unconnected_drive` | TC39 (`%b` だけで) |
| (16) | `inout` の部分選択の接続 (`.sda(bus[0])`) | `m2a_inout_partsel` | TC36 の 2 (inout なので U-5 に依らない) |
- 15 本以上 (1 本で複数の項目を兼ねてよい)。VCD を比べる設計の候補: (1)、(2)、(11)。
- スイッチ網の設計 21 本 (`m2a_switch_*`、T11b-icarus) が W-3〜W-41 の主な形を Verilog で書いている (対応は各 `meta.toml` の `covers` と `top.v` の先頭)。

### 8.3 M2b の必須 15 項目と設計の例
| # | 必須項目 | 設計の例 | 見るもの |
|---|---|---|---|
| (1) | generate のループ (カウンタの配列) | `m2b_gen_counters` | TC74 のカウンタ |
| (2) | 条件・case の generate | `m2b_gen_config` | パラメータで加算器の構成を切り替え (2 インスタンスで別の構成) |
| (3) | 入れ子の generate と名前の無いブロック、`%m` | `m2b_gen_names` | TC60 の 3 (**V-103 の差の可能性があるので、`%m` の行は 1 本にまとめる**) |
| (4) | generate ブロックの中の項目への階層名 | `m2b_gen_hier` | `g[1].r` の読み書き |
| (5) | インスタンスの配列とポートの分配 | `m2b_inst_array` | TC64 |
| (6) | ゲートの配列 | `m2b_gate_array` | TC64 の nand の配列、スカラの入力の共有 |
| (7) | `defparam` | `m2b_defparam` | TC65 (2 つの `defparam` の行は V-105 の差の可能性があるので除くか `known_diff`) |
| (8) | 上向きの階層参照とタスク呼び出し | `m2b_upward_ref` | TC66 の 1・3 |
| (9) | パラメータの階層名参照 | `m2b_param_hier` | `u1.W` |
| (10) | `disable` (break の形、他のプロセスから、タスク) | `m2b_disable` | TC68 の 1〜3 |
| (11) | `a <= @(posedge clk) b` と `repeat` | `m2b_intra_event` | TC69 (回数 0/X の行は V-97 の差の可能性あり) |
| (12) | ファイル I/O (書いて `$fgetc` で読み戻す) | `m2b_file_io` | TC70 の 1 |
| (13) | `$writememh` → `$readmemh` | `m2b_writemem` | TC70 の 5 |
| (14) | 数学関数 | `m2b_math` | TC70 の 6 (`%f` などの表示は Icarus と同じ C の書式で) |
| (15) | generate + `inout` (パッドの配列、generate のループで外側のバスを多重駆動、R-9) | `m2b_gen_pads` | TC63 の 4 |

---

## 9. ivtest の計測方法 (TC54〜TC56、TC76)

### 9.1 用語
- **全件**: `regress-vlg.list` のケース (M1 の時点で 1769 件。fsv の上書きは M1-T30 K-b のまま)。
- **基準の計測 (B0)**: T4 が Compare を実装した直後に、**M1 の機能のまま** (M2 の機能を入れる前の HEAD) で全段を計測したもの。HEAD と ivtest の rev を記録する。
- **最初のエラー**: ケースの段階の結果で最初に `Fail`/`Undetermined` になった段階の、最初の診断のコード (`UN`・`SY`・`SM`・`EL`・`RT`)。
- **M2 の `UN` コード**: M2a = {`UN0201`, `UN0202`, `UN0203`, `UN0207`, `UN0208`, `UN0211`, `UN0302`, `UN0401`} (と Q-1 で `UN0218` の `%v`)、M2b = {`UN0204`, `UN0205`, `UN0206`, `UN0209`, `UN0210`, `UN0213` の `support: M2` の名前, `UN0215` の定数の選択, `UN0301`, `UN0303`}。plan §9.2 の列挙 (`UN0201`〜`UN0211`、M2 の `UN0213`、`UN0215`、`UN0301`〜`UN0303`、`UN0401`) と同じ集合を区分に分けたもの。
- **`ivtest-m2`**: B0 で最初のエラーが M2 の `UN` コードのケース。UDP (`UN0001` の UDP) と SV (`-g2005-sv` 等で Skipped、または SV の構文の `UN0001`) は入れない。各行に区分 (最初のエラーのコードが M2a なら M2a、M2b なら M2b)。以後固定 (計測のたびに作り直さない)。

### 9.2 手順
1. B0: `svsim-corpus run ivtest --out <B0>` (release、Compare 込み)。`summary.json`・`results.jsonl` を保存し、`ivtest-baseline.md` に件数を書く。
2. `ivtest-m2` の作成: T4 の `svsim-corpus subset ivtest --rule m2` (仮称) で作る。**独立な検算**: テスト実行エージェントが python3 で `results.jsonl` から同じ規則 (§9.1) で一覧を作り、`comm -3` で差 0 を確かめる。
3. M2a の途中の再計測 (T19a): M2a の機能を入れた HEAD で全件を計測し、`ivtest-m2` の各ケースの「次に止まった段階と診断」を記録する。そのうち **M3 の機能 (SV の構文、`UN0214`・`UN0216`・`UN0217`・`UN0219`・`UN0405`〜`UN0407` 等) で止まるケースの件数**を別に数える (Q-3、U-2 の材料)。
4. 受け入れの計測: 受け入れの HEAD で全件 (§9.2 の 1 と同じコマンド)。
5. 集計 (python3): §9.3 の式、REG-3、panic/Timeout。
6. 分類: `AsExpected` でない `ivtest-m2` のケースを M1-T29 の記号 (A/B/B-ver/C/D/X/OK) と原因の段階で分類し、`ivtest-triage-m2a.md` (M2a) / `ivtest-triage-m2b.md` (M2b) に書く。

### 9.3 合否の式 (U-2 の回答: r_a = 0.70、r_b = 0.80。基準の計測の後に見直してよい)
- 分母: D_a = `ivtest-m2` のうち区分 M2a の件数 − 除外、D_all = `ivtest-m2` の全件数 − 除外。
  **除外** = 最終判定が `Skipped` のケースのうち、理由が §9.2 の手順 1 の時点で `ivtest-baseline.md` に登録済みの種類 (`PLAN:0` の specify、`ICARUS:INFLOOP` 等) のもの (Q-2)。U-2 で「M3 の機能で止まるケースを外す」と決まった場合は、手順 3 で数えたケースも除外に入れ、一覧を test-report に書く (M1 の S-1 案 A と同じ)。
- 分子: 区分のケースのうち最終判定 (Compare 込み) が `AsExpected` の件数 N_a、N_all。
- 合格: **N_a ≥ ceil(r_a × D_a)** (M2a、r_a = 0.70)、**N_all ≥ ceil(r_b × D_all)** (M2b、r_b = 0.80)。
- 数値と独立に必須 (U-2 の回答によらない): 全件 panic 0・Timeout 0。REG-3。`AsExpected` でない `ivtest-m2` のケースが全部分類されている。
- U-1 で「分けない」場合は、M2b の式だけで判定する (M2a の式は記録)。
- `known_diff` の扱い: コーパスの `KNOWN_DIFF_CASES` (M1-T30 K-c) で既知の差と登録したケースを `AsExpected` に数えるかは Q-3。

---

## 10. 暫定期待値と VCS 確認項目の対応 (V-79〜V-132)

| V | 本書の暫定 (sv-sim の期待値) | TC | 区分 |
|---|---|---|---|
| V-79 | L/H は式で x、`%b` で x | TC13, TC45 | M2a |
| V-80 | `%v` の書式は §6.4、ベクタは MSB から空白区切り | TC19, TC49 | M2a |
| V-81 | 集合の定義 (A-2、E-23、§6.3 の StL + StH + Pu1 = StX) | TC14, TC44 | M2a |
| V-82 | wand/wor の強さの違うドライバは強い方、同じ強さの逆の値は wand 0 / wor 1 | TC14, TC22, TC46 | M2a |
| V-83 | tri0 + We1 → 0 (Pu0)、tri1 + We0 → 1 | TC18, TC22, TC46 | M2a |
| V-84 | trireg の保持は Me (既定)、減衰で x (`MeX`)、曖昧な駆動は d の両端と c の hull (plan v1.5・v1.6)、z の `force` → `release` は x、減衰の起点は駆動が切れた時刻 (共有で値が変わっても動かず、減衰の後に戻った電荷はもう減衰しない) | TC26, TC28, TC46 | M2a |
| V-85 | 容量の大きい方が勝つ (W-11) | TC28 | M2a |
| V-86 | Table 28-8 の減衰 (W-1, W-2, W-5, W-12) | TC16, TC47 | M2a |
| V-87 | `tranif` の制御 x/z は HiZ までの範囲 (W-3, W-6, W-7, W-9)。途中で負けた値は制御 x でも通らない (W-23) | TC21, TC28, TC47 | M2a |
| V-88a〜g | §5.5 TC37 の表 | TC37 | M2a |
| V-89, V-117 | 部分選択・連結でつないだポートは別名で強度を保つ (U-5 の (a))。**幅の違うポート**は連続代入 (St1、余りは 0) | TC42 | M2a |
| V-90 | コラプスしたポートの子への force が親に見える | TC35 | M2a |
| V-91 | 変数の release は値を保つ / assign 中なら assign の値 / 連続のドライバがあればドライバの値 | TC32, TC33, TC34 | M2a |
| V-92 | `force w[3:0]` の他のビットはドライバに従う、release で戻る | TC32 | M2a |
| V-93 | force はすぐ効き、右辺に追従する | TC32 | M2a |
| V-94 | disable したタスクの output は書き戻さない | TC68 | M2b |
| V-95 | 2 つのプロセスの同じタスクは両方止まる | TC68 | M2b |
| V-96 | 他のプロセスのブロックは止まる / 代入内イベントの子は消えない / 関数の中から外は `UN` | TC68 | M2b |
| V-97 | `repeat` の回数 0・負・x は待たない | TC69 | M2b |
| V-98 | 右辺は文の実行時、代入はイベントの時刻の NBA | TC69 | M2b |
| V-99 | 慣性 (パルスが消える)、ベクタの遅延の選び方、x を含む → rise、遅延 0 は遅延なし | TC25, TC48 | M2a |
| V-100 | ネットの遅延と連続代入の遅延を足す | TC25, TC48 | M2a |
| V-101 | ゲートの x への遅延は min、z の入力は x | TC17, TC25, TC48 | M2a |
| V-102 | 時刻 0 に入力が変わらないゲートも評価 | TC29 | M2a |
| V-103 | `genblk<n>`、衝突で `genblk0<n>`、VCD の `$scope` は `begin` | TC60, TC61 | M2b |
| V-104 | 配列の `%m` は `u[2]`、左の添字に上位のビット | TC64 | M2b |
| V-105 | defparam が `#()` に勝つ、同じパラメータへの 2 つは後のもの | TC65 | M2b |
| V-106 | 上向きの単純名のタスク、モジュール名とインスタンス名の両方 | TC66 | M2b |
| V-107 | `+mindelays` 等がゲート・ネット・手続きに効く | TC57 | M2a |
| V-108 | `$fopen` の値 (本書では比べない) | TC70 | M2b |
| V-109 | 未接続の入力は Pu1、出力・inout は対象外 | TC39 | M2a |
| V-110 | 2 つの bufif の衝突、pullup とバスの衝突 | TC45 | M2a |
| V-111 | supply0 に連続代入しても 0 (Su0) | TC22, TC46 | M2a |
| V-112 | uwire の 2 ドライバは elab のエラー | TC38 | M2a |
| V-113 | A-6 は PuX | TC14, TC49 | M2a |
| V-114 | A-7 は 650 (値 0) | TC14, TC49 | M2a |
| V-115 | 予約中と同じ値は何もしない | TC25, TC48 | M2a |
| V-116 | 強度だけの変化で `@`・`$monitor` は起きない | TC24 | M2a |
| V-118 | 時刻 0 に tri1・pullup で posedge は起きない | TC29 | M2a |
| V-119 | ゲートの出力端子・`tran` の端子の変数はエラー (`SM0029`) | TC43 | M2a |
| V-120 | 幅が 1 でないゲートの端子は最下位のビット + 警告 (`SM0127`) | TC43 | M2a |
| V-121 | 関数の中の `force` 等はエラー (`SM0034`) | TC43 | M2a |
| V-122 | 同じ型のネットは、外側に遅延・電荷強度があれば外側、無ければ内側のもの | TC36 | M2a |
| V-123 | 変数の選択への `force`/`assign`、端子 2 個の `pullup`、括弧の無い `#1` はエラー | TC43 | M2a |
| V-124 | 自分の対象を読む `force` は変わらなくなるまで追従、`force a = ~a` は `RT0002`、左辺に 2 回なら右端のビット | TC32 | M2a |
| V-125 | 網の中の `force` は strong の駆動として伝わる (W-26、W-42)、`release` はすぐ解決の値、trireg は上書きの最後の値を保つ (W-30)、遅延のあるネットの `release` は網の中なら今の駆動の値、単独なら遅延を通った値 | TC26, TC28, TC32 | M2a |
| V-126 | W-13〜W-15 (電源は負けた値を中継しない) | TC21, TC28 | M2a |
| V-127 | W-16 (電源を共有するインバータに x が漏れない) | TC21, TC28 | M2a |
| V-128 | W-17 (3 段の鎖の x が消える) | TC21, TC28 | M2a |
| V-129 | W-18 (負けた電荷は先に出ない) | TC21, TC28 | M2a |
| V-130 | W-20〜W-22、W-32、W-33、電荷の衝突の先の `wor` | TC21, TC28 | M2a |
| V-131 | W-24 (同じ制御でもスイッチごとに独立) | TC21, TC28 | M2a |
| V-132 | 電源を St の `wire` で書いた `tranif` のインバータの鎖は x のまま (`pmos`/`nmos` なら反転)。業務の設計で起こりうるので、VCS の結果を優先して見る | TC28 | M2a |

---

## 11. ユーザ確認 (U-1〜U-5) の回答と扱い (2026-12-15 に全部回答済み。推奨どおり)

| U | 本書での扱い |
|---|---|
| U-1 分割 | **分ける、M2a が先**。§4.4 の (1) で判定する |
| U-2 ivtest の目標 | **M2a 70%、M2 全体 80%** (基準の計測の後に見直してよい)。式は §9.3。panic 0・Timeout 0・REG-3・分類は数値によらず必須 |
| U-3 UDP | **案 (b)**。TC71 の (b) で判定する。TC76 で UDP のケースは分母に入れない |
| U-4 VCS の時期 | V-79 以降の M2a の項目を **M2a の受け入れの前**に VCS で実行してもらう (受け入れの判定そのものは結果を待たない)。1〜2 回しか実行できないので、先に欲しい組を `tests/vcs-check/README.md` の先頭にまとめた (`VCSCHK_ONLY=first`)。結果が届いたら §10 の暫定を項目ごとに差し替え、差し替えた TC を再実行する |
| U-5 ポート接続 | **案 (a)** (部分選択・連結は別名)。TC42 の (a) の列で判定する。幅の違う入力・出力ポートは V-89 の結果まで連続代入 |

---

## 12. 実行手順のまとめ (テスト実行エージェント向け)

```
# 共通 (M2a・M2b の受け入れでそれぞれ)
cargo build --workspace --locked && cargo test --workspace --locked
cargo test --workspace --release --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo deny check licenses bans sources
cargo test -p svsim-driver --locked codes                                    # TC4
cargo test --release -p svsim-cli --test determinism --test diff_designs -- --nocapture   # TC5, TC6, TC12, TC51, TC72
cargo test --release -p svsim-cli --test vcs_check -- --nocapture           # TC12 (REG-2), TC59, TC78
cargo test --release -p svsim-cli --test snapshot                           # TC52
cargo test --release -p svsim-cli --test perf -- --ignored --nocapture      # TC10, TC11, TC53, TC77, TC79
svsim-corpus run sv-tests --out <dir>                                        # TC9
svsim-corpus run ivtest   --out <dir>                                        # TC55, TC56, TC76

# M2a の主なテスト (ファイル名は仮称。実装タスクの命名に合わせて読み替える)
cargo test -p svsim-logic --test strength_golden --test resolve4             # TC13, TC14, TC16〜TC19
cargo test --release -p svsim-logic --test strength_props --test diff_strength  # TC15, TC20
cargo test -p svsim-logic-ref                                                # TC21 の 1・2 (W-1〜W-34, W-39, W-40, W-42)
cargo test -p svsim-runtime --test net_resolve --test net_delay --test net_trireg --test net_gate --test net_switch --test net_switch_circuits --test net_switch_diff --test sched_active_item --test override   # TC21〜TC35
cargo test -p svsim-mir --test verify                                        # TC8
cargo test -p svsim-elab --test drivers_v2 --test nets_dissimilar           # TC37, TC38
cargo test -p svsim-mirgen --test nets_golden --test ports_inout --test overrides_golden   # TC35, TC36, TC40, TC41
cargo test -p svsim-sema --test typeck_m2a                                   # TC43
cargo test -p svsim-cli --test e2e_m2a --test cli_options                    # TC24, TC29, TC32〜TC34, TC39, TC42, TC44〜TC49, TC57
cargo test -p svsim-corpus --test compare                                    # TC54

# M2b
cargo test -p svsim-syntax --test parse_expr --test parse_udp                # TC67, TC71
cargo test -p svsim-elab --test gen --test defparam --test hier_up          # TC60, TC61, TC65, TC66
cargo test -p svsim-mirgen --test gen_nets_golden                            # TC63
cargo test -p svsim-runtime --test disable --test systask_file              # TC68, TC70
cargo test -p svsim-cli --test e2e_m2b                                       # TC60〜TC66, TC68〜TC70, TC74, TC75
```
- 性能は release で 3 回の中央値。同じマシンで M1 完了のコミットのビルドも計測する (TC10)。
- CI: `gh api` で最新の実行。`icarus-designs`・`corpus-parse` は `workflow_dispatch`。プッシュはユーザ (マネージャが依頼)。
- E2E の期待出力は本書のコメント・表から作る。**Icarus の出力で上書きしない** (違えば記録して報告。Q-6)。

---

## 13. 質問 (マネージャへ)

| ID | 質問 | 本書の暫定 |
|---|---|---|
| **Q-1** | plan §9.2 の `ivtest-m2` の選び方のコードの列挙に `UN0218` (`%v`) が入っていない。`%v` で止まる ivtest のケースを M2a の区分に入れるか | 入れる (M2a)。入れない場合は §9.1 から外すだけ |
| **Q-2** | ivtest の分母の除外: 基準の計測の後で `Skipped` になったケース (例: T4 が新しく Skipped の種類を足した) を分母から外してよいか。外すのは「B0 の時点で登録済みの理由」だけにするか | B0 の時点で登録済みの理由だけ外す (後から足した Skipped は分母に残し、`AsExpected` でない扱い) |
| **Q-3** | コーパスの既知の差 (`KNOWN_DIFF_CASES`、`ICARUS:*`) で Compare の差を説明できるケースを、M2 の目標の分子 (`AsExpected`) に数えてよいか | 数えない (分類に記録するだけ)。数える場合は件数を別に出す |
| **Q-4** | 本書が足した補助の回帰基準 REG-1〜REG-3 を受け入れ基準に採るか (plan §10 には「回帰の禁止」が ivtest (§9.2) と sv-tests (SV-1) にしか明文化されていない) | 採る (TC12)。採らない場合も記録として実行 |
| **Q-5** | PERF-1 の比較の基準のコミット (「M1 の HEAD」) はどれか。また PERF-3 (2) に本書は上限 5 秒を提案したが、plan は記録だけ | 基準は M1 完了の記録のコミット (STATUS 2026-12-15 の M1 完了の時点のコード)。PERF-3 (2) の 5 秒は超えても報告のみ |
| **Q-6** | 本書の E2E (TC24・TC32 等、`tests/e2e-m2/`) の期待出力は規格・計画から導いたもの。Icarus の出力 (設計集) と食い違った場合、E2E の期待値をどちらに合わせるか。また E2E を誰が置くか (T16a/T19a か、テスト計画エージェントが書くか) | 本書の期待値 (計画) を正とし、Icarus との差は設計集の `known_diff` に記録。置くのは T16a (M2a)・T18 (M2b)。マネージャの指示があれば本エージェントが `tests/e2e-m2/` を書く |
| **Q-7** | `trireg` の `Res4` の単位で、z のビットの強度の読み出し (`%v`) は電荷強度 (Me) か `s` か (plan §3.4 は「4 値 + s」、§4.7 は電荷強度)。食い違いうる | 電荷強度 (§4.7 を優先)。T10 の判断を記録 |
| **Q-8** | `%v` の範囲が 1 側だけ (例 [We1, St1]) の数字 2 桁の順 (lo の端が先 = `361` か、強い方が先 = `631` か) | `631` (強い方が先。0 側の `520` と同じ考え方で、Icarus 12 の出力とも合う。2026-12-22 に `361` から変更)。V-80 で確かめる |
| **Q-9** | ベクタの遅延の選び方 (R-1) の「非 0 → 0 なら fall」で、前の値が x を含む (xxxx → 0000) 場合も fall か | fall (「非 0」を「全ビット 0 でない」と読む)。V-99 に追加してほしい |
| **Q-10** | TC24 の時刻 0 に `@n` が起きるか (n は初期化モードで解くので x → 1 の事象が無い (§4.12 の 3) が、bufif1 のゲートの時刻 0 の評価 (§4.4 の 6) で単位が解き直されて値が変わらない) — 期待は「起きない」でよいか | 起きない (時刻 0 の評価で 4 値が変わらないため)。V-118 と同じ扱い |

**v1.1 で足した質問** (未回答)
| ID | 質問 | 本書の暫定 |
|---|---|---|
| **Q-11** | M2-T11c (ベクタ 1 本に多数のゲートや網の部分がある形の二次の費用) は M2a の受け入れの前に行うと決まったが、合格の数値が plan に無い | TC79 の 3・4 の比 (4 倍の大きさで 8 倍以内、2 倍以内)。plan §10.2 の PERF-2 に足すかを決めてほしい |
| **Q-12** | `svsim_pending` の設計が残ったまま M2a を受け入れてよいか (plan §10.2 の DT-2 は「一致」とだけある) | 不可 (0 本)。Icarus の期待出力が無い網の設計は、`known_diff` と手計算の `expected.svsim.txt` を付ける |
| **Q-13** | VC-2 の範囲 (plan §10.2 は V-79〜V-118) を V-132 まで広げてよいか | 広げる (V-119〜V-132 も同じ形でテスト集にある) |

---

## 付録 A. 受け入れ基準のカバー状況

| 基準 | TC | 自動 / 手動 |
|---|---|---|
| A-1 | TC1 | 自動 |
| A-2 | TC2 | 手動 |
| A-3 | TC3 | 静的 |
| A-4 | TC4 | 自動 + 静的 |
| DET-1 | TC5, TC6 | 自動 |
| MIR-1 | TC7, TC8 | 自動 |
| SV-1 | TC9 | 自動 (コーパス) |
| PERF-1 | TC10 | 手動 + ignored |
| PERF-3 | TC11 (1)、TC77 (2)(3) | ignored |
| REG-1〜3 (Q-4) | TC12 | 自動 + 集計 |
| N-1 | TC13〜TC21 | 自動 |
| N-2 | TC22〜TC31 | 自動 |
| N-3 | TC32〜TC35 | 自動 |
| N-4 | TC36〜TC43 | 自動 |
| DT-2 | TC50, TC51 (+ TC44〜TC49, TC57) | 自動 + CI |
| IV-1 | TC54〜TC56 | 自動 + 集計 |
| DET-2 | TC52 | 自動 |
| PERF-2 | TC53, TC79 (+ TC11) | ignored |
| VC-2 | TC59 | 自動 + CI + 手動 |
| UN (M2a 部分) | TC58 | 自動 |
| H-1 | TC60〜TC63 | 自動 |
| H-2 | TC64〜TC67 | 自動 |
| H-3 | TC68, TC69 | 自動 |
| H-4 | TC70, TC71 | 自動 |
| DT-3 | TC72 (+ TC74, TC75) | 自動 + CI |
| IV-2 | TC76 | 集計 |
| UN-1 | TC73 (+ TC58) | 自動 + 静的 |
| VC-3 | TC78 | 自動 + CI + 手動 |

基準の数: plan §10 の 27 個 (§10.1 の 9: A-1〜A-4、DET-1、MIR-1、SV-1、PERF-1、PERF-3 / §10.2 の 9: N-1〜N-4、DT-2、IV-1、DET-2、PERF-2、VC-2 / §10.3 の 9: H-1〜H-4、DT-3、IV-2、UN-1、PERF-3 の (2)(3)、VC-3) + 本書の補助 4 個 (REG-1〜REG-3 (Q-4)、UN の M2a 部分) = 31 個。全部に 1 つ以上の TC がある。

## 付録 B. エッジケースの一覧

| 分類 | エッジケース | TC |
|---|---|---|
| 幅 | `Res4` の幅 1/63/64/65/128/1000、強度の面の 7/8/9 (8 ビット/ワード)、1024 ビットのネットの 1 ビットだけ単位 | TC18, TC20, TC11, TC23 |
| 強度 | `(highz0, highz1)` (エラー)、`(strong0, highz1)` の x = StL、supply と strong の衝突、同じ強さの逆の値 (wire/wand/wor)、HiZ を含む曖昧な値どうし、付録 A の D4-a・D4-b | TC13, TC14, TC43 |
| X/Z | ゲートの z の入力 (x とみなす)、bufif の制御 x/z、MOS の制御 x/z、L/H の 4 値の読み出し、z を force、x を force | TC17, TC32 |
| 遅延 | 遅延 0、遅延の式が x/z・0 除算 (→ 0)、ベクタの x への遷移、予約中と同じ値、パルス = 遅延ちょうど (`buf #4` に幅 4 のパルス: 通る。慣性の規則は「遅延より短いパルスが消える」(記憶) [V-99])、turnoff なしの z、ネット + 連続代入の和 | TC25, TC48 |
| trireg | 初期の x、保持に入ったのが x、減衰の直前の再駆動、曖昧な駆動、容量の違う電荷の共有、網の中の保持、`force` (z を含む) → `release`、共有の後の減衰の起点 | TC26, TC28 |
| スイッチ | 自己ループの tran (`tran (a, a)`: 値は変わらない)、制御が x のスイッチの直列、ひし形、supply の源、rtran で同じ強さの衝突になる W-12、空の網 (源なし: 全部 HiZ)、駆動の無い輪 (エコー)、途中で負ける値 (電源・強いドライバ)、引き分けの先の `wand`/`wor`、`SuX` の電源、互いに制御し合う節点、発振 | TC21, TC28, §7 |
| force | 同じ時刻の force/release の繰り返し、2 インスタンス、force 中のドライバの変化、部分 force と release、変数の force 中の NBA (NBA の反映も効かない)、自分の対象を読む右辺、左辺に同じネットが 2 回、網の中のネット・電源・遅延のあるネット | TC32〜TC35 |
| disable | 自分自身、入れ子の外側、タスクの 2 呼び出し、関数の中、fork の子、切り離したスレッド、待ち合わせ中、存在しないブロック名 (SM エラー) | TC68 |
| generate | 0 回のループ (節点なし)、genvar の重複・燃料切れ、名前の衝突 (`genblk02`)、直接の入れ子、範囲外の `g[9]` | TC60, TC61 |
| 配列 | 昇順・降順の範囲、ポートの幅 × 個数 / ポートの幅 / それ以外 (エラー)、スカラの共有 | TC64 |
| defparam | 収束しない、generate の構成を変える、localparam、配列の中から外へ | TC65 |
| 時刻 0 | tri1・pullup の posedge、入力の変わらないゲート、初期化の順 | TC29 |
| 決定性 | 多重ドライバの全順列、6 実行順、`--jobs`、スナップショット | TC5, TC6, TC22, TC52 |

## 14. マネージャの回答 (2026-12-15)

| Q | 回答 |
|---|---|
| Q-1 | `UN0218` (`%v`) は M2a の区分に入れる |
| Q-2 | ivtest の分母から外すのは、基準計測の時点で登録済みの Skipped の理由だけ (新しい理由を足すときはマネージャの承認を取り、基準計測の値も同じ規則で数え直す) |
| Q-3 | `KNOWN_DIFF_CASES` / `ICARUS:*` で説明できる Compare の差は目標の分子に数えない (件数は別に報告する) |
| Q-4 | REG-1〜REG-3 を受け入れ基準に採る |
| Q-5 | PERF-1 の比較の基準は M1 完了のコミット `2e05b69`。PERF-3 (2) の上限 5 秒は報告のみ (合否に入れない) |
| Q-6 | E2E の期待値は計画 (本書) を正とし、Icarus との差は設計集の `known_diff` に記録する。`tests/e2e-m2/` の入力は T16a/T18 が置く |
| Q-7 | trireg の `Res4` の単位の z ビットの強度は電荷強度で読む (plan §4.7 を正とし、§3.4 は T3a で揃える)。**v1.1: trireg は常に `Strength` 形式になったので、読むのは強度の面 (値は同じ電荷強度)** |
| Q-8 | `%v` の 1 側だけの範囲の数字の順は暫定 `631` (V-80 で確認) |
| Q-9 | ベクタの遅延で `xxxx → 0000` は fall (V-99 に追加) |
| Q-10 | TC24 の時刻 0 に `@n` は起きない、でよい |

V 項目への追加: V-99 に `xxxx → 0000` の遅延の選び方、V-101 にゲート出力の H/L への遷移の遅延の選び方を足す (M2 の VCS 確認用テスト集の作成 (M2-T20) で反映)。
