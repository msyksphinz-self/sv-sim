# 進捗 (マネージャが更新)

**M0 基盤: 完了 (2026-11-27)。** 受け入れ基準 26/26 合格、CI run #8 success。

**M1 Verilog コア: 完了 (2026-12-15)。** 受け入れ基準 29/29 (M1/test-report.md §6)、CI run 49407597728 success。次は M2 (ネットと inout)。

状態: todo / doing / review / done / blocked

## M0 基盤
| タスク | 内容 | 担当 | 状態 |
|---|---|---|---|
| M0-P | M0 詳細計画 | planner | done |
| M0-R | 計画レビュー (条件付き承認 → v2 で反映) | plan-reviewer | done |
| M0-TP | テスト計画 (82 項目、Q 残りは plan v2.1 で解消) | test-planner | done |
| M0-T1 | workspace 骨組み (波1) | implementer | done |
| M0-T3a | logic 中核の型・API・全スタブ (波2) | implementer | done |
| M0-T9 | 参照モデル svsim-logic-ref (波2、独立実装) | implementer (別個体) | done |
| M0-T10 | ソースマップ・診断 (波2) | implementer | done |
| M0-T12 | コーパスマネージャ雛形 (波2) | implementer | done |
| M0-T3b | words/abi/diff_core/no_alloc_core + レビュー minor (波3) | implementer | done |
| M0-T4 | ビット演算・リダクション・論理・比較・?:・エッジ (波3) | implementer | done |
| M0-T6 | シフト・幅変更・連結・選択・$clog2 (波3) | implementer | done |
| M0-T2 + T12fix | CI・deny.toml + コーパスのレビュー修正 (波3) | implementer | done |
| M0-T5 | 算術 (+ - * / % **、混在 pow_bits) (波4) | implementer | done |
| M0-T7 | リテラル・整数変換・文字列 (波4) | implementer | done |
| M0-T8 | 実数変換・表示フォーマット (波4) | implementer | done |
| M0-T13 | コーパス段階評価 + CI corpus-fetch + 波3 nit (波4) | implementer | done |
| M0-T11 | インターン・アリーナ (波5) | implementer | done |
| M0-T14 | 整理 (改名・補助統合・正規化修正) (波5) | implementer | done |
| M0-CR5 | 波5 コードレビュー (T11/T13b/T14) | code-reviewer | done |
| M0-T13b | コーパスのパス安全性修正 (波4レビュー) | implementer | done |
| M0-T9b | 参照モデル RealToIntStatus 4種化 (本体を読まない別個体) | implementer | done |
| M0-TR | テスト実行 (合格 23/26、L-2 不合格、A-2/K-6 未実施) | test-runner | done |
| M0-T15 | テスト不足・L-2 修正、CI トリガ修正 | implementer | done |

## M1 Verilog コア
| タスク | 内容 | 担当 | 状態 |
|---|---|---|---|
| M1-P | M1 詳細計画 (v1、M1a/M1b に分割) | planner | done |
| M1-R | 計画レビュー (差し戻し → v2 改訂中) | plan-reviewer | done |
| M1-P2 | M1 計画 v2 (レビュー反映) | planner | done |
| M1-R2 | 計画 v2 の再レビュー (条件付き承認) | plan-reviewer | done |
| M1-P3 | 計画 v2.1 (N-1〜N-5, N-7, N-9) — マネージャ照合済み、確定 | planner | done |
| M1-TP | テスト計画 v2 (77 項目、Q-1〜Q-11 反映済み) | test-planner | done |
| M1-T1 | 新 crate の骨組み (波1) | implementer | done |
| M1-T2 | 字句解析・キーワード表 (波2) | implementer | done |
| M1-T8 | VCS 確認用テスト集 (波2、別個体、124 項目) | implementer | done |
| M1-T21 | コーパスの持ち越し作業 (波2) | implementer | done |
| M1-T22 | common の持ち越し作業 (波2) | implementer | done |
| M1-T3 | プリプロセッサ (波3、chapter-22 73/73) | implementer | done |
| M1-T4 | CST とパーサの基盤 (波3) | implementer | done |
| M1-T14a | MIR の定義・FormatSpec・システムタスク表・検証器 (波3) | implementer | done |
| M1-T9a | 差分テストの基盤 + VCS テスト集の Icarus 構文確認 (波3) | implementer | done |
| M1-T3b | プリプロセッサの小修正 (pragma protect、SV_COV_*) | implementer | done |
| M1-T9b | 差分テスト用の設計集 (40 本、別個体、全設計の Icarus 期待出力コミット済み) | implementer | done |
| M1-T9c | CI の Icarus 出力をジョブログ経由で取り込む仕組み | implementer | done |
| M1-T5 | 式・型・宣言・属性のパーサ (波4) | implementer | done |
| M1-T6a | 文のパーサ (波5) | implementer | done |
| M1-T6b | モジュールのパーサ (波5) | implementer | done |
| M1-T13 | ランタイムの核 (波4) | implementer | done |
| M1-T15a | インタプリタ (1) 命令と演算 (波5) | implementer | done |
| M1-T16 | システムタスク (波5) | implementer | done |
| M1-T6ab-fix | T6a/T6b のレビュー指摘の修正 | implementer | done |
| M1-T23 | システムタスクの引数の表現の拡張 (文字列/スコープ/空/出力/メモリ引数、名前と位置の表示、codes 登録、fmt: None 禁止) + T15a/T16 レビュー指摘 | implementer | done |
| M1-T6c | パーサの回復ゴールド・入れ子・統合テスト、syntax_kind doc (波6) | implementer | done |
| M1-T10 | HIR と名前解決 (波6、M1-T10-fix 済み) | implementer | done |
| M1-T15b | インタプリタ (2) 呼び出し・fork・run_func (波6) | implementer | done |
| M1-T17 | VCD (波6) | implementer | done |
| M1-T7 | driver/cli/コーパス runner (M1a 部分)、段階判定 (波7、M1-T7-fix 済み) | implementer | done |
| M1-T20 | ivtest のマニフェストとアダプタ、Preprocess/Parse の計測 (波8) | implementer | done |
| M1-T6e | ivtest の Parse の Fail 17 件の調査とパーサ修正 (Unexpected 9 → 1) | implementer | done |
| M1-T6d | 空の `;` 項目の受理 (S-1 の Unexpected 2 件) | implementer | done |
| M1-T11 | 型検査・定数評価 (波7、M1-T11-fix 済み) | implementer | done |
| M1-T12 | エラボレーション (波8、M1-T12-fix 済み) | implementer | done |
| M1-T14b | MIR 生成 (1) インスタンス側 (波9、M1-T14b-fix 済み) | implementer | done |
| M1-T14c | MIR 生成 (2) 本体側 (波10、M1-T14c-fix 済み) | implementer | done |
| M1-T18 | driver の完成 (エラボ〜実行、cli run/elab/mir、コーパスの Elaborate/Simulate runner、:assert: 評価器)。T14c に配線済み、`svsim run` でソースから実行可、M1-T18-fix 済み | implementer | done |
| M1-T19 | 設計集の差分テスト (波12) | implementer | done |
| M1-T26 | known_diff の仕組み (V-ID 以外の理由、expected.svsim.txt) と 5 本の登録 | implementer | done |
| M1-T27 | sema: 非 ANSI ポートの integer/reg 再宣言の誤拒否 (ivtest 17 件)、`$clog2(8'bx)` の診断 (c10a) | implementer | done |
| M1-T28 | runtime: Active 領域の中の繰り返しの上限 (ivtest br1000 の Timeout)、V-28 の `$monitoron` の暫定値の見直し | implementer | done |
| M1-T29 | ivtest の Unexpected 64 件の調査と分類 (docs/milestones/M1/ivtest-triage.md) | implementer | done |
| M1-T30 | ivtest の分類からの修正 (preproc P-a 指令の引数、syntax S-a parameter 省略、sema M-b br961 名前の探索・M-c 属性の定数・M-d specparam を UN、corpus K-a〜K-e 一覧の扱い) | implementer | done |
| M1-T31 | S-1 案 A: M1 部分集合の規則を構文まで見る (subset --rule m1、sv-tests-m1.txt、test-plan 付録 B) | implementer | done |
| M1-T32 | VCS 確認用テスト集に V-42〜V-78 を追加 (plan §12 の表も) | implementer | done |
| M1-TR | M1 の受け入れ判定 (test-runner) — 最終 基準 29/29、TC40 も合格 (2026-12-15) | test-runner | done |
| M1-T24 | MIR の VCD 用情報 (Scope のインスタンス特定、$dumpvars の信号引数、$var の範囲・型・別名の種類、レビュー修正済み) | implementer | done |
| M1-TR | テスト実行 | test-runner | todo |

## M2 ネットと inout
| タスク | 内容 | 担当 | 状態 |
|---|---|---|---|
| M2-P | M2 詳細計画 v1 | planner | done |
| M2-R | 計画レビュー (条件付き承認: major 9、minor 23、質問 3) | plan-reviewer | done |
| M2-P2 | 計画 v1.1 (レビュー反映) | planner | done |
| M2-TP | テスト計画 (受け入れ基準 31、TC 78) | test-planner | done |
| M2-T1 | 強度付きの値・Res4 (波1) | implementer | done |
| M2-T2 | 強度とスイッチ網の参照モデル (波2、別個体) | implementer | done |
| M2-T3a | MIR の定義 (M2a) (波2) — レビュー済み、修正後承認 | implementer | done |
| M2-T3a-fix | 検証器の抜けの修正 | implementer | done |
| M2-T11 | runtime: ゲートの評価とスイッチ網の解法 (波4) | implementer | done |
| M2-T12 | runtime + interp: 上書き (force/assign)、スレッドの強制終了 (波4) | implementer | done |
| M2-T10 | runtime のネット解決の土台 (波3) — レビュー済み、修正後承認 | implementer | done |
| M2-T10-fix | T10 のレビュー指摘 (満了時刻ちょうどの予約、強度だけの変化の通知、検証器の条件、trireg のべき等性ほか) | implementer | done |
| M2-T14a | mirgen: 解決単位の構築、別名のネット、ドライバの枠 (波4) | implementer | done |
| M2-T14a-fix | 宣言と同時の代入の遅延 (§10.3.3)、幅の違うポートのガード、定数関数の添字ほか | implementer | done |
| M2-T14a-slot | ドライバの枠を「駆動するビットの範囲」の幅にする (O(N²) のメモリの解消)。T12-fix と T14a-fix の後、T14b の前に必須 | implementer | done |
| M2-T12 のレビュー | 上書き・強制終了 — 修正後承認 | code-reviewer | done |
| M2-T12-fix | T12 のレビュー指摘 (別名への force、対象と右辺の重なり、cancel_wakeups、VCD の隠れた信号) | implementer | done |
| M2-T11 のレビュー | ゲート (承認)、スイッチ網 (差し戻し) | code-reviewer | done |
| M2-T11b 計画 | plan §4.9 の作り直し (v1.10) | planner / plan-reviewer | done |
| M2-T11b-ref | スイッチ網の参照モデル (性質の総当たり、経路の列挙、答えの検査器)。計画レビューの後 | implementer (別個体) | done |
| M2-T11b-icarus | 新旧の定義で値が変わるスイッチ網を設計集に足し、CI の Icarus と照合 (T11b の前) | test-planner | done |
| M2-T11b | MIR の型 (Rail)・検証器・solve の作り直し。T12-fix・T11b-ref の後 | implementer | done |
| M2-T11b レビュー | スイッチ網の実装のコードレビュー | code-reviewer | done |
| M2-T11b-fix | レビューの指摘 (ゲートを通る帰還、Rail の検査、総当たりの作業量、減衰の余分な x) | implementer | done |
| M2-T14b-1 | mirgen (M2a 2) のスイッチ網以外: `inout`・別名、ゲート、force/assign、`%v` の引数。T11b と並行 | implementer | done |
| M2-T14b-1 レビュー | `inout`・ゲート・force のコードレビュー | code-reviewer | done |
| M2-T16a | `%v` の書式化、遅延の選択、`inout` の既定値の検査 | implementer | done |
| M2-T14b-2 | mirgen のスイッチ網の構築。T11b と T14b-1 の後 | implementer | done |
| M2-T14b-2 レビュー | スイッチ網の構築のコードレビュー | code-reviewer | done |
| M2-T14b-1-fix | レビューの minor: force の印付けの二次 (単位ごとに 1 回)、連結の中の暗黙のネット (§6.10)、乱数の照合をテストに、スカラへのビット選択の誤り (§11.5.1) | implementer | done |
| M2-T14a-slot レビュー | T14a-fix・T12-fix・T14a-slot のコードレビュー | code-reviewer | done |
| M2-T11c | gate_sens・gate_strength_sens を (信号, ビット範囲) 単位にする (性能)。T14b-2 と T11b-fix の後、**M2a の受け入れの前** | implementer | done |
| M2-T11c/T14b-1-fix/T11b-fix レビュー | 3 つの修正のコードレビュー | code-reviewer | done |
| M2-T11e | 遅延の付いた強度のネットで、ビットごとの駆動が N 個のときの二次 (`delay.rs` の `schedule_unit_strength`) と nit 3 件、`$value$plusargs` の変換できない文字 (B6)、trireg の模型との不一致の確認。T11d の後 | implementer | done |
| M2a 受け入れ | test-plan §4.1・§4.2 の全項目 → test-report.md。60 項目中 59 合格、条件付き 1 (IV-1 の分母)。**ユーザの承認待ち** | test-runner | blocked |
| M2-FIX1 | 受け入れで見つかった黙って誤る 2 件 (`$display` の引数の `$signed`、`` `W'hff ``) と B3・B4・B6、性能・スナップショットのテストの追加 | implementer | done |
| M2-FIX1/T11d レビュー | 2 つの修正のコードレビュー | code-reviewer | done |
| M2-T11d | 連続代入の感度もビットの範囲で引く (性能。`generate` で効く)。M2b の最初 | implementer | done |
| M2-T11f | `@(v[i])`・`@(posedge v[i])` の待ち合わせもビットの範囲で引く。`always @*` は V-133 の結果まで信号全体のまま。引数だけで決まる関数を呼ぶ assign も候補 | implementer | todo |
| M2-T20b | VCS 確認集に V-122〜V-131 を足す | test-planner | done |
| M2-T20 | M2 の VCS 確認用テスト集 (波3) — 153 項目、Icarus で構文確認済み | implementer | done |
| M2-T7 | M2a の設計集 21 本 (波2、別個体) — 16 本の Icarus の期待出力を取り込み済み | implementer | done |
| M2-T7-fix | Icarus が動かせない 5 本の扱い (分割・known_diff) と、16 本の期待出力の意図との照合 (別個体) — 新 5 本を足して 26 本 | implementer | done |
| M2-T8 | elab のドライバ表 v2 (波3) — レビュー済み、修正後承認 | implementer | done |
| M2-T8-fix | T8 のレビュー指摘 (ガードの見逃し、EL0016 の誤検出、幅の違う接続の既定、二次の計算量) | implementer | done |
| M2-T4 | ivtest の Compare 段階と基準計測 B0 (波1) — レビュー済み、修正後承認 | implementer | done |
| M2-T4-fix | Compare の甘さの修正 ($finish の時刻、バイト比較、出力の上限) と B0 の再計測 | implementer | done |
| M2-T5 | sema の M2a 部分 (波1、M2-T5-fix 済み) | implementer | done |

## 決定事項ログ
| 日付 | 項目 | 決定 | 決定者 |
|---|---|---|---|
| 2026-11-27 | M0 U-1 4値メモリ配置 | 64bit プレーン分離 (D-1) を採用。4値は DPI 境界で変換、2値はゼロコピー。PLAN.md §3/§6.1 を修正する | マネージャ (レビュー結果で再確認) |
| 2026-11-27 | M0 U-2 完了条件 | sv-tests 取得可能まで。パース計測は M1 | マネージャ |
| 2026-11-27 | M0 U-3 ツールチェーン | 1.97.0 に固定 (rust-toolchain.toml) | マネージャ |
| 2026-11-27 | M0 U-4 CI | GitHub Actions を使用 | ユーザ |
| 2026-11-27 | M0 U-5 action 固定 | コミット SHA で固定 | マネージャ |
| 2026-11-27 | M0 U-7 未規定挙動 | M1 で確認用 SV テスト集を用意し、ユーザが業務環境の VCS で結果を確認する。それまでは暫定挙動 | ユーザ |
| 2026-11-27 | M0 R-2 例外 | 2値ベクタを X インデックスで読むと 0 (§11.5.1 明文どおり) を採用 | マネージャ |
| 2026-11-27 | M0 U-6 MAX_WIDTH | 2^24 ビットで確定 | マネージャ |
| 2026-11-27 | M0 R-9/R-10 | atoi は符号を解析しない / ?: の z/z は X (LRM 優先)。VCS 確認リスト V-6/V-8 | マネージャ |
| 2026-11-27 | T13 範囲 | T13 の変更範囲に crates/svsim-corpus/src/lib.rs (モジュール宣言・Error 追加) を含める | マネージャ |
| 2026-11-27 | corpus file:// | マニフェスト検証で file:// URL を拒否し、テスト用フラグ時のみ許可する (T13 で対応) | マネージャ |
| 2026-11-27 | M0 Q-22 bits 文字列 | 空 = 幅0 で Ok、0/1/x/X/z/Z を受理、'_' 等はエラー、出力は小文字 (T3a/T9 に通知) | マネージャ |
| 2026-11-27 | M0 Q-13 診断 JSON | T10 実装を採用: end_* は hi (排他) の位置、severity 小文字、code 無しは null、ラベルは発行順 | マネージャ |
| 2026-11-27 | M0 Q-3 リテラル切り詰め | truncated は 0 以外 (1/x/z) のビットが落ちたときだけ立てる (Verilator と同じ)。VCS 確認リストに追加 | マネージャ |
| 2026-11-27 | M0 Q-7/Q-8, A-15〜17 | VCS 確認リストに追加 (%05d の負数、%Nh で N < 自動幅、条番号未検証の期待値) | マネージャ |
| 2026-11-27 | M0 Q-1〜Q-21 残り | planner が plan.md v2.1 で回答し、test-plan.md の期待値を確定する | マネージャ |
| 2026-11-27 | M0 ops 命名 | ops/mod.rs で glob 再エクスポートしない。カーネルは `ops::<分野>::<名前>`。同じファイル内の層1スカラ版は `_l64` 接尾辞 | マネージャ |
| 2026-11-27 | proptest 回帰ファイル | proptest 既定 (テストファイル隣の `tests/<name>.proptest-regressions`) を採用しコミットする | マネージャ |
| 2026-11-27 | M0 Q-1〜Q-22 | plan.md v2.1 §12 の回答を採用 (要ユーザ確認なし)。注意: Q-6 の RealToIntStatus は4種 (Exact/Rounded/Wrapped/NotFinite) だが参照モデルは2種 → T8 着手時に参照モデルも合わせる | マネージャ |
| 2026-11-27 | test-plan v2 解釈 | from_f64_trunc で小数部を捨てたら Rounded / alloc(0, align) は整列オフセットを返し次位置は進めない、を採用 | マネージャ |
| 2026-11-27 | 波2レビュー | T3a/T9/T10 承認、T12 修正後承認 (major: ロック形式を created_unix= に)。T12 修正は波3で T2 と同じエージェントが実施 | マネージャ |
| 2026-11-27 | T12 追加修正 | ロックに File::try_lock (flock) を併用、git に protocol 許可リスト (https のみ、テスト時 file)、マニフェスト未検出は終了コード 1 | マネージャ |
| 2026-11-27 | T3b 範囲拡大 | tests/common に RefLogic/bool/Edge 用の比較補助を追加、L64::bit に debug_assert、Scratch は「公開カーネルは Scratch、内部はスライス」方針を doc 化 + split_words 相当を追加。scalar.rs/scratch.rs/tests/common/mod.rs を範囲に含める | マネージャ |
| 2026-11-27 | サイズなし10進 2^31〜2^32-1 | 参照モデルの現挙動 (32bit 符号付き、負値になる) を暫定採用、V-11 で VCS 確認 | マネージャ |
| 2026-11-27 | リテラル先頭の `_` | 文法どおりエラー (T7 も同じにする) | マネージャ |
| 2026-11-27 | コーパス URL | マニフェストは https:// のみ許可 (テスト時 file://)。業務の社内リポジトリで ssh が必要になったら見直す | マネージャ |
| 2026-11-27 | 運用メモ | T2 担当エージェントが worktree ガードを base64 で回避しようとして権限チェックで拒否された (以後は試行せず crates.io から導入)。実装エージェント定義に「ガードや権限チェックを回避しない」を追記 | マネージャ |
| 2026-11-27 | T3b 残件 | view.rs の panic メッセージに関数名を入れる (TC57) は波4で小修正タスクとして実施。words.rs の allow(dead_code) は M0 完了時に外す。公開カーネル同士の Scratch 入れ子は避け、内部はスライスを渡す (T5 へ伝達) | マネージャ |
| 2026-11-27 | 命名規約 (2値) | 2値版は名前の末尾に `2` (`shl2`, `shl_const_assign2`, `clog2_2`)、層1は `<name>2_l64`、2値×4値の混在は `_bits` (カーネル) / `_logic` (BitVec メソッド)。T6 の命名を規約として採用 | マネージャ |
| 2026-11-27 | ビット補助の統合 | shift.rs の pub(crate) ビット補助 (read_bits 等) は波4の小修正タスクで words.rs に移す | マネージャ |
| 2026-11-27 | 層3 の eq/ne/not | PartialEq::eq を隠す固有メソッドは紛らわしいので、LogicVec/BitVec の固有 eq/ne は `logic_eq`/`logic_ne` に改名、not は std::ops::Not を実装。波4の整理タスクで実施 | マネージャ |
| 2026-11-27 | 整理タスク M0-T14 (波4) | 上記改名、ビット補助の words.rs への移動、view.rs の panic メッセージに関数名、テストのローカル比較補助を tests/common に寄せる | マネージャ |
| 2026-11-27 | 波3レビュー | 全タスク承認 (blocker/major 0)。レビュアが規格から独立モデルを書いて照合し不一致 0 | マネージャ |
| 2026-11-27 | T14 追加項目 | concat/replicate/get_slice の dst 上位ビット正規化 + 上位を汚した dst のテスト、shift の 1 パス化は任意 | マネージャ |
| 2026-11-27 | T13 追加項目 | fetch.rs: 禁止プロトコルに ftp/ftps、GIT_SSL_NO_VERIFY 等を env_remove、manifest の https は小文字に限定、LockGuard::drop で remove 直前に same_file 再確認。ci.yml: push は main のみ + pull_request、main では cancel-in-progress しない | マネージャ |
| 2026-11-27 | 波構成の変更 | T14 は words.rs/vec.rs を触るため T5/T7/T8 と衝突 → 波5 (T11 と並行) に移す。参照モデルの RealToIntStatus 4種化は T9 担当エージェント (本体を読まない) に別途依頼 | マネージャ |
| 2026-11-27 | T7 | リテラル幅 > MAX_WIDTH は Err(TooWide) (参照モデルは上限なし、差分テスト範囲外)。sema での警告/エラーは M1 で決める。文字列変換の層1版は作らない (JIT では層2を呼ぶ) | マネージャ |
| 2026-11-27 | T13 | discover の解析エラーは当面 終了コード 0 + 件数表示。CI で件数 (1028) を検査する厳格モードは M1 で追加。GIT_ASKPASS 除去は社内 https 認証が必要になったら見直し | マネージャ |
| 2026-11-27 | T8 | 幅0の表示は panic せず空/`0` (呼び出し側の誤り扱い)。T9b 完了後に diff_real_fmt へ状態の直接照合を追加 (T14 で実施)。10進表示 O(nw²) は M5 で必要なら改善 | マネージャ |
| 2026-11-27 | T9b | Wrapped と Rounded が同時なら Wrapped 優先。幅0 dst は「n=0 のときだけ収まる」(本体と揃える、T14 で確認)。TC44 の状態照合の保留を解除 (T14 で diff_real_fmt に追加) | マネージャ |
| 2026-11-27 | alloc(0, align) 変更 | 先の決定を変更: BadAlign 検査のみ行い、整列せず現在位置を返す (次位置も進めない)。オフセットが常にレイアウト長以下になり、幅0ビューが範囲外にならないため。test-plan TC68 の期待値を更新すること | マネージャ |
| 2026-11-27 | svsim-common のテスト | proptest は dev-dependency に追加せず、決定的 xorshift で代用 | マネージャ |
| 2026-11-27 | 波4レビュー | T5/T7/T8/T9b 承認、T13 修正後承認 (minor: 明示 :files: の外部パス、--json の絶対パス)。レビュアの独立モデル照合: 算術 6万件・実数 80万件・log10 定数 全件で不一致 0。修正は M0-T13b | マネージャ |
| 2026-11-27 | M1 への持ち越し | コーパス runner はファイルを開く時にシンボリックリンクでチェックアウト外に出ないか確認する (T13b の検査は字句のみ) | マネージャ |
| 2026-11-27 | T14 | Logic::not (1bit, const fn) は固有メソッドのまま。BitVec の bool 版は bit_eq/bit_ne。fmt 幅0 dst の状態は本体・参照・Q-6 の3者一致 | マネージャ |
| 2026-11-27 | 波5レビュー | T11/T14 承認、T13b 修正後承認 (minor のみ)。汚れた dst で層2全カーネル 5246 件合格、T14 前後で出力ハッシュ 7952 件完全一致 | マネージャ |
| 2026-11-27 | CI トリガ | T13 で push を main 限定にした結果、作業ブランチで CI が走らなくなっていた → 全ブランチに戻す (T15)。corpus-fetch は workflow_dispatch でも実行 | マネージャ |
| 2026-11-27 | L64::bit の範囲外 | 層1 (JIT 仕様・ホットパス) は debug_assert のみで可。Q-1 の「release でも panic」は層2/層3 の API に適用 | マネージャ |

| 2026-12-04 | M1 分割 | M1a (フロントエンド・コーパス P/Parse・VCS テスト集・差分テスト基盤) / M1b (sema〜interp・システムタスク・VCD・CLI) の 2 段階に分ける。PLAN §11 を更新 | ユーザ |
| 2026-12-04 | Icarus/Verilator の手元実行 | 入れない。差分比較は CI (GitHub Actions に apt で iverilog) だけ。設計集作成用に workflow_dispatch の軽いジョブを用意 (M1-R R-10) | ユーザ |
| 2026-12-04 | M1-R | 差し戻し (部分改訂)。B-1/B-2 と major R-1〜R-11 を全採用。minor は planner が v2 に反映 (タスク指示に回すものは明記) | マネージャ |
| 2026-12-04 | M1-R Q-1 | マクロ本体のキーワード化は slang 方式 (定義時の字句種別、連結結果だけ使用位置の版)。VCS 確認に追加 | マネージャ |
| 2026-12-04 | M1-R Q-2 | fork の子は親フレームの automatic 変数を参照できる (§9.3.2)。B-1 の設計に含める | マネージャ |
| 2026-12-04 | M1-R Q-3 | VType は svsim-mir に置く (mir/runtime/jit を sema に依存させない) | マネージャ |
| 2026-12-04 | M1-R Q-4 | ivtest は取得・計測のみ M1、取り込み (ゴールド照合) は M2。verilator-diff ジョブは M1 から外す | マネージャ |
| 2026-12-04 | M1-R2 | 条件付き承認。major N-1〜N-5 を v2.1 で修正 (マネージャが照合、再レビュー不要)。N-7/N-9 も T13 前に反映 | マネージャ |
| 2026-12-04 | M1-R2 Q2-1 | automatic 変数 (フレーム上の値) の変化待ち (wait/@ で参照) は M1 では sema で検出して UN 診断 (未対応)。M3/M7 で対応 | マネージャ |
| 2026-12-04 | 診断 UN 番号 | crate ごとに範囲: syntax UN0xx、preproc UN1xx、sema UN2xx、elab UN3xx、mirgen UN4xx、runtime UN5xx、interp UN6xx、driver UN7xx | マネージャ |
| 2026-12-04 | M1-T1 | cli に clap、difftest に serde/toml (既存 workspace 依存) を採用。corpus → driver の依存追加は T7 | マネージャ |
| 2026-12-04 | M1-T21 | 空白だけの :files: はファイル無しケースとして残す / --filter は部分文字列 / --jobs 既定 0 (CPU 数) を採用。T7 は subset 規則を runners.rs に置き、必要なら subset.rs も範囲に含めてよい | マネージャ |
| 2026-12-04 | M1-T22 | M0-TC64 のゴールド 2 件 (複数行 span・全角幅) は新しい表示に更新 (M1 test-plan で期待値を更新)。render_json は物理位置のまま (スキーマ v1)。`line 反映の位置を JSON に載せるのは M4 (AI/MCP) で検討。名前付きの展開注記は T3 が展開表から付ける | マネージャ |

| 2026-12-04 | M1-TP Q-1 | chapter-22 の should_fail で target が Preprocess より後の 6 件 (22.3 resetall_illegal、22.7 timescale-basic-3/4、22.9 unconnected_drive-invalid-1/2/3) はプリプロセッサで検出してよい。P-2 の「AsExpected でないもの 3 件以下」はこの 6 件を除いて数える (案 b) | マネージャ |
| 2026-12-04 | M1-TP Q-2 | 正しく振る舞っても EarlyFail になる 2 件 (sanity.sv、5.6--wrong-identifiers.sv) は記録だけ | マネージャ |
| 2026-12-04 | M1-TP Q-3 | S-7 の「全段を通す」部分は M1b の受け入れで判定 | マネージャ |
| 2026-12-04 | M1-TP Q-4 | B-1 必須設計 (1) は Verilog-2005 では `f = a + f(n-1);` の形で書く (T9b に指示) | マネージャ |
| 2026-12-04 | M1-TP Q-5 | 拡張の符号は §11.8.2 どおり伝わってきた型の符号。plan §4.3 を訂正 (v2.2)。T11 に指示 | マネージャ |
| 2026-12-04 | M1-TP Q-6 | 2 値 × 4 値の混在は typeck の単体テスト (HIR/型を直接組み立てる) で M1 に検査 | マネージャ |
| 2026-12-04 | M1-TP Q-7 | --max-call-depth / --max-delta は上限ちょうどまで許し、上限 + 1 でエラー | マネージャ |
| 2026-12-04 | M1-TP Q-8 | filelist の未定義の環境変数は DR エラー (終了コード 1)。$readmem のファイルが無い場合は警告を出してメモリは変更しない | マネージャ |
| 2026-12-04 | M1-TP Q-9 | 支援項目 (TC43、44、61、69〜75) の失敗も M1b の不合格とする | マネージャ |
| 2026-12-04 | M1-TP Q-10 | @(式) の形 2 は同じ時刻の中ですぐ戻る変化 (グリッチ) を見逃しうる。M1 では既知の差として記録し V-42 を VCS 確認に追加、設計集では避ける。正しい実装 (オペランドの変化ごとに再評価) は M3 で | マネージャ |
| 2026-12-04 | M1-TP Q-11 | `--sched-order=shuffle:<seed>` を M1 の必須に格上げ (T13)。一度しか起きない競合の検出用。差分テストは fifo / reverse / shuffle (複数 seed) で出力一致を確認 | マネージャ |
| 2026-12-04 | M1-T2 | Trivia に expn 欄を追加し、再構成規則を「file 由来で expn == NONE」に (T3 は従う)。キーワード表の版ごとの分類は記憶ベース → sv-tests 22.14 系で T3/T7 時に照合。BOM を列番号に数えない処理は common の小修正として後続で (T7 の前) | マネージャ |
| 2026-12-04 | M1-T8 $sformat | $sformat/$swrite* を M1 のシステムタスクに追加 (plan v2.3)。T14a/T16 に伝達 | マネージャ |
| 2026-12-04 | M1-T8 構文未確認 | VCS テスト集は未コンパイル。T9a の CI ジョブで Icarus に通して構文確認し、問題があれば修正してからユーザに渡す | マネージャ |
| 2026-12-04 | M1-T4 | SY/UN の診断コードは parser 側で定義し codes.rs で再エクスポートして ALL に並べる (T5/T6 も同じ方式、codes.rs への追記を範囲に含める)。specparam は plan どおり T6b。max_nesting 512 は T6c が実際の文法で再測定。Unsupported ノードを採用 | マネージャ |
| 2026-12-04 | M1-T14a 規約 | InitAction = Fill/Const/Run{func,inst}。Call の args は input/inout を params 順、output は outs。Sel のビット位置は LSB=0 に正規化、配列添字は宣言範囲の値で ArrayLayout が正規化。Timescale/TimeExp は svsim-mir に置き、preproc (mir 非依存) は独自の値を持ち sema が mir の型に変換。未知のエスケープ \\c は c、旗 - は整数にも許可、空の引数は空白 1 文字 (いずれも VCS 確認候補) | マネージャ |
| 2026-12-04 | M1-T3 | `"...`" 内の埋め込みマクロ展開は再帰 (上限 16、PP0028) で可。`pragma protect は暗号化エンベロープ (begin_protected〜end_protected) だけ UN0101、それ以外は警告で無視 (sv-tests 5.6.4 を通す)。SV_COV_* は §20.14 の定義済みマクロとして定義する (値は記憶ベース、V 項目に追加)。その他の推測点 (実引数の展開時期、連結と文字列化の順、空白、include の既定キーワード表の引き継ぎ等) は VCS 確認候補として記録 | マネージャ |
| 2026-12-04 | M1-T9a | VCS テスト集は別ジョブ icarus-vcs-check (落とさない)。known_diff の理由は meta.toml の known_diff_reason。expected.icarus.txt は vvp の生出力、正規化は比較時。workflow_dispatch に icarus_only を追加 (マネージャ) | マネージャ |
| 2026-12-04 | CI 成果物の取得 | この環境から artifact の zip は取れない (blob ホストがネットワークで拒否、ホスト名も可変)。ジョブログは gh api で取れるので、CI の Icarus 系ジョブは出力をマーカー付きでログに出し、ログから復元する (M1-T9c) | マネージャ |
| 2026-12-04 | VCS テスト集の Icarus 結果 (初回) | v / v_sv / sv / warn / stop / nots / inc / fl_f / fl_hash / fl_env2 はコンパイル・実行成功 (v: 72 項目中 diff 11、sv: 16 中 diff 5 は Icarus と暫定値の差で、構文の問題ではない)。kw_v / kw_v_sv / kw_sv / kw37_* / fl_F / fl_env1 はコンパイル失敗 (一部は意図した失敗の可能性)。詳細は T9c 後にログから取得して判断 | マネージャ |
| 2026-12-04 | M1-T3b | `pragma protect の encoding 単独は警告 (暗号化データを持たないため)。SV_COV_* は通常マクロと同じく `undef/`define/`undefineall で変更可。値と扱いは V-43 として VCS 確認リストに追加 (次回の VCS テスト集更新時) | マネージャ |
| 2026-12-04 | VCS テスト集の Icarus 確認 (ログ経由で詳細取得) | コンパイル失敗はテスト集の誤りではない: kw_v (.v で logic/bit/int/string を識別子に使用) は Icarus 12 の -g2005 が SV キーワードを予約するための Icarus 側の差 (VCS の -sverilog なしの挙動を見るのが目的)、kw_v_sv / kw_sv / kw37_* は意図した失敗、fl_F は Icarus に -F が無い、fl_env1 は Icarus が $VAR (波かっこ無し) を展開しない。テスト集はこのまま VCS で実行してもらえる状態 | マネージャ |
| 2026-12-04 | ログ経由の取り込み | 実際の CI ログで import-from-log.sh が動作 (vcs-check の summary、golden の 17 ファイル)。見本 3 本の expected.icarus.txt / VCD を取り込んでコミット | マネージャ |
| 2026-12-04 | M1-T5 | `**` は Table 11-2 どおり左結合、単項は `**` より強い (sv-tests では決まらず)。V-44 (`**` の連鎖・`-a**b`) と V-45 (入れ子の複製 {2{3{a}}}) を VCS 確認に追加予定。UN もファイルごとのエラー上限に数える (SV ファイルは最初の UN で Unsupported と分かるので可)。syntax_kind.rs の doc の差分 (キーワード無しの ParamDecl、SV の [size]、DataType 内の Unsupported 等) は T6c で doc を更新 | マネージャ |
| 2026-12-04 | M1-T13 | RtCtx::sys_task / systask::sys_task に `loc: InstLoc` を追加 (マネージャ修正済み)。RT 番号は runtime RT0xxx、interp RT1xxx。sys_task/sys_func の引数は backend の作業領域にコピーしてから渡す (T15a)。Call では alloc_frame の後に frames_mut().init_autos を呼ぶ (T15b)。CtxMode::Init を採用。$monitor の比較を表示の前に行う (V-28 暫定) | マネージャ |
| 2026-12-04 | M1-T9b | disable/defparam/generate (M2 の構文のみ扱い) と $stop (vvp -n の出力が正規化されない) は設計集に入れない、を了承 | マネージャ |
| 2026-12-04 | 設計集の Icarus 結果 | 40 本中 39 本が Icarus 12 でそのまま動作し、期待出力をコミット (B-1 必須設計の値は設計者の意図どおり)。attributes_rtl は `(* cont *) assign` を Icarus が受け付けないため、その属性だけ外した (sv-sim のパーサ単体テストで扱う)。次の CI で attributes_rtl の期待出力を取り込む | マネージャ |
| 2026-12-06 | 前セッションの波5 消失 | T6a/T6b/T15a/T16 の作業はコミット前に失われていた (クラウドセッション)。4 タスクとも最初から再実行 (worktree で並列) | マネージャ |
| 2026-12-06 | 実行モード | 厳密モード (VCS と同じ精密さ・同等速度) と高速モード (Verilator 同等以上) の 2 つを持つ。高速モードは 2 値・サイクルベース・DUT 内の遅延無視・強度/tran の簡略化、DUT 高速 + TB 厳密の混在、厳密モード完成後に M11 として着手。PLAN §9.1 | ユーザ |
| 2026-12-06 | 波5 の統合 | T15a/T16 は先にコミット (レビュー中)。T6a/T6b は作業ツリーで統合しレビュー中。T6b の範囲外変更 (cst_roundtrip.rs の T4 スタブ前提のテスト置き換え) を了承 | マネージャ |
| 2026-12-06 | M1-T23 新設 | MIR の SysTask/SysFunc の引数が Operand のみで、文字列・スコープ・空・出力 (`$sformat`/`$random(seed)`/`$value$plusargs`)・メモリ (`$readmem`) を表せない (T15a/T16 で判明)。MIR に専用の引数型、RtCtx に出力引数の正式メソッド (backend の作業領域に書き backend が書き戻す)、Simulation から Interner/SourceMap を参照、表示系の fmt: None を検証器で禁止 | マネージャ |
| 2026-12-06 | M1-T16 既知の差 | `%5o`/`%2h` など幅 < 自動幅・幅 > 値の表示で Icarus と差 (M0 規則 5、A-17 系)。設計集 display_formats/sformat_swrite で差が出る見込み。VCS 確認まで M0 規則のまま | マネージャ |
| 2026-12-06 | T6a/T6b レビュー | 修正後承認 (major 2: 長い else-if 連鎖で入れ子上限超過・回復の連鎖 / 関数・タスク本体でネット・genvar を誤受理)。修正は M1-T6ab-fix | マネージャ |
| 2026-12-06 | else-if の連鎖 | else-if の連鎖は入れ子の深さに数えない (パーサはループで読み、CST は従来どおり入れ子の IfStmt)。sema 以降も連鎖は反復でたどる (T10/T11 へ申し送り) | マネージャ |
| 2026-12-06 | 手続き内の SV の形 | 関数・タスク本体の automatic/static/const 宣言、利用者定義型の宣言、文 2 つ以上・文なしの本体、空の `f()`、`for (genvar ...)` は UN0001。文の後の宣言、本体のネット・genvar は SY0001 | マネージャ |
| 2026-12-06 | 裸の begin / generate の入れ子 | モジュール直下の裸の begin は SY0001、generate 領域の中は 1364-2001 互換で受理 (VCS 確認候補)。generate 領域の入れ子は SY0001 | マネージャ |
| 2026-12-06 | T10 への申し送り | モジュールのインスタンスで名前が無い・遅延や強度がある場合はエラー (パーサは UDP と区別できないので受理する)。モジュール直下の `t(a);` もここで検出される | マネージャ |
| 2026-12-06 | T6c への申し送り | 統合後の initial/always/関数・タスク本体の CST ゴールド (宣言と文、旧形式の引数、属性の後の宣言/文の切り替え)。endtask 忘れの回復で行頭の assign で止めるか。syntax_kind.rs の doc の更新 (T6a/T6b 報告の木の形の差分) | マネージャ |
| 2026-12-06 | T15a/T16 レビュー | T16 承認、T15a 修正後承認 (major: 負の整数遅延を 64 ビットに符号拡張していない、§9.4.1/TC70)。修正と minor (%t の丸め統一、readmem の溢れ・範囲外 @addr) は M1-T23 に含める | マネージャ |
| 2026-12-06 | T15a 計画との差 | interp はオペランドを作業領域にコピーしてからカーネルを呼ぶ (plan §6.6 はアリーナ上のビュー直接)。リファレンス実装として了承。費用は M1 のベンチで測り、M5 (JIT) で見直す | マネージャ |
| 2026-12-06 | T16 計画との差 | seed なし $random の seed は SysState (SchedState 内、スナップショットに含まれる) に置く。TC71(3) の「アリーナの隠し変数」はこの形で満たすとする | マネージャ |
| 2026-12-06 | %t の丸め | 整数・実数とも 0 から遠い方へ四捨五入に統一 (V-20 に追加) | マネージャ |
| 2026-12-06 | $readmem の範囲外 @addr | §21.4 どおりエラーでロード打ち切り (それまでの分は残す)。V-35 で VCS 確認 | マネージャ |
| 2026-12-06 | T6ab-fix | 関数・タスク本体のネット宣言: 最初の文より前は SY0001+Error、文の後は endtask 忘れとみなして SY0002 で止まる (M-2 と m-5 の折り合い) を了承。関数の空の `()` のみ UN (task t(); は 1364-2005 で合法) | マネージャ |
| 2026-12-06 | T10 以降への申し送り (深さ) | else-if の連鎖は CST の深さに上限が無い (10 万本で 10 万段の IfStmt)。HIR 以降は else 側の連鎖をループでたどること (再帰禁止)。関数の本体が `;` だけ、旧形式で引数 0 個の関数 (1364-2005 A.2.6) の検査も T10 で | マネージャ |
| 2026-12-06 | M1-T23 API | MIR: `Body.sys_args: Vec<SysArg>` (`Val/Str/Scope/Empty/Out(Place)/Mem(LocalSigId)`)、`Body.strs`、`SysArgRange`/`StrRange`、`SysArgSlot` に Str/Scope/Empty。表に `ArgDir`。runtime: `SysArgValue::Out(usize)/Mem(SignalId)`、`SysOut { value, written }`、`RtCtx::sys_task/sys_func(.., outs)`、`Simulation::set_interner/set_source_map` (表示専用、スナップショット外)。plan §5.2/§6.2 更新済み | マネージャ |
| 2026-12-06 | 書式が変数の $sformat | `fmt: None` を許し runtime が実行時に解析 (リテラル書式で None、変数書式で Some は検証器エラー) | マネージャ |
| 2026-12-06 | T14c への申し送り | 文字列リテラルは Body::strs + SysArg::Str/SysArgSlot::Str。書式中のリテラル引数も Str。書き戻し位置は Out、メモリ位置は Mem (automatic 配列は UN)。合成関数は fmt: Some 必須 | マネージャ |
| 2026-12-06 | 再開時刻 SimTime::MAX | `now + delay` が溢れる、または結果が SimTime::MAX なら起きない (wake_time)。時刻 0 からの `#(-1)` も TC70 どおり起きない (マネージャ修正) | マネージャ |
| 2026-12-07 | worktree の作り方 | Agent の isolation: worktree は origin の HEAD から作られ、未プッシュのコミットが入らない。プッシュするまでは worktree をマネージャがローカル HEAD から手で作る (.claude/worktrees/w6-*) | マネージャ |
| 2026-12-07 | 作業時間 | エージェント作業は JST 02:00〜08:00 のみ (トークン消費のため) | ユーザ |
| 2026-12-07 | T15b レビュー | 修正後承認。major: run_func の深さ上限が Interp 側の別管理 → RtCtx::max_call_depth() (と call_depth の読み出し) を追加して一元化 (§6.2 API 追加をマネージャ承認)。深さ判定は enter_call より前 | マネージャ |
| 2026-12-07 | V-46 書き戻し順 | 呼び出しの戻りで output/inout を params の順に書き、その後に戻り値。`x = f(x)`、`t(x, x)` の結果は VCS 確認 | マネージャ |
| 2026-12-07 | T6c レビュー | 修正後承認 (minor: `'{` の深さ、arg_list の `)` 抜けで後続を飲む、名前付き接続の `,` 抜け、`.begin(` 等)。修正は T6c の担当に戻す | マネージャ |
| 2026-12-07 | 回復規則 1 の解釈 | 閉じ記号の欠落は、行頭・同期点・EOF の手前なら挿入 (SY0002)、それ以外は読み飛ばし (SY0001)。plan §3.5 の「挿入扱い」をこの意味に読む | マネージャ |
| 2026-12-07 | endtask 忘れと assign | 本体の文の位置の素の `assign a = b;` は手続き的連続代入 (§10.6.1) として読み、止めない (最初の診断が UN「文 2 つ目」になることは許容)。強度・遅延・括弧外の `,` を持つ assign では止まる | マネージャ |
| 2026-12-07 | T7 への申し送り | TC28-21 (マクロ展開の中の構文エラーの注記) は syntax が preproc に依存できないため T7 の driver 結合テストで確認する | マネージャ |
| 2026-12-07 | T17 レビュー | 修正後承認 → 修正済み (VCD の入出力エラーをスロット終わり・終了時に RT0107 で報告、dumplimit はヘッダに数えない、同スロットの値行は SignalId 順、出さない信号は旧値と比べない)。名前の無いスコープの変数は外側の名前付きスコープに出す (VCS 確認候補) | マネージャ |
| 2026-12-07 | T11 への申し送り | T10 が関数の中のタイミング制御 (SM0016)・関数からのタスク呼び出し (SM0017)・代入の左辺の種類 (SM0018)・システムタスク/関数の引数の個数 (SM0019) を実装済み。T11 は同じ診断を重複して出さない | マネージャ |
| 2026-12-07 | T18 への申し送り | VCD: driver は `sim.vcd_mut().set_opener(Box::new(FileVcdOpener::new(dir)))` を必ず設定 (しないと書かない)。`--vcd <file>` は dump_all、`--vcd-date` は set_date。T10: driver は preproc の指令の状態表 (timescale/default_nettype 等) を sema の DirectiveTable に写す。フロントエンドとエラボは 2 MiB 以上のスタックのスレッドで | マネージャ |
| 2026-12-07 | T10 レビュー | 修正後承認。major: (1) automatic サブルーチンの項目を階層名で参照してもエラーにならない → SM エラー、(2) `$fsdbDumpvars(0, tb)` 等の no-op タスクのスコープ引数が SM0001 → 名前を解決しない/スコープ引数として下ろす、(3) default_nettype が wand/tri0 等のとき M2 のネットを黙って作る → UN0201、(4) lowering のスタック必要量が上限の式で約 3.2 MiB (debug) → 式の match の腕を分けてフレームを小さくし、driver のスタックは T11 を含めた実測で決める (T18 申し送りの「2 MiB 以上」は撤回)。minor 3〜7・9 も T10-fix で直す | マネージャ |
| 2026-12-07 | V-47 前方参照 | 関数・タスクの本体からモジュールの変数を宣言より前に参照、暗黙のネットより前の使用は、M1 では SM0002 (R-5 の文言どおり)。VCS/Icarus は通す可能性があるので VCS 確認に追加し、sv-tests/ivtest で件数を測る | マネージャ |
| 2026-12-07 | 関数の中の NBA と `->` | M1 では UN (M3) にする。$strobe/$monitor から呼んだ関数が Postponed で書き込みを起こす経路 (N-7) を作らないため。1364-2005 §10.4.4 は禁止、1800 は要確認 (VCS 確認) | マネージャ |
| 2026-12-08 | 作業日の空振り | 02:37 に T7/T24 再開と T10-fix を指示したが、3 体とも直後にレート制限 (解除 04:30) で止まり進捗なし。以後は解除時刻に 1 回だけの再開を予約する | マネージャ |
| 2026-12-09 | M1a の計測 (T7) | sv-tests 全 1028 件: Preprocess panic 0・Timeout 0、P-2 = 918/924 (99.4%) 合格。S-1 = 127/154 (82.5%) で目標 90% 未達 (Undetermined 23: SV 構文の UN0001 17 件 + Q-1 の chapter-22 6 件、Unexpected 2: 空の `;`、EarlyFail 2: Q-2)。S-5 変異 1 万件 panic 0、S-6 10 万行 0.31 秒。S-1 の扱いはユーザ確認待ち | マネージャ |
| 2026-12-09 | 空の `;` 項目 | SV では コンパイル単位・モジュール項目・generate 項目の空の `;` を受理 (1800 の文法)。Verilog では警告で受理 (V-48 VCS 確認)。M1-T6d | マネージャ |
| 2026-12-09 | T10-fix | 取り込み済み。lowering のスタックは上限の式で最大 952 KiB (debug)。driver のスタック (現在 256 MiB の定数) は T11 の実測後に見直す | マネージャ |
| 2026-12-09 | T24 レビュー | 修正後承認 → 修正済み。HierTarget にスコープ・信号を足す申し送りを plan §4.5/§5.1/§13.3 に。$var の範囲は $var 側で決める (幅 > 1 か左端 ≠ 0 のときだけ出す、V-49)。$printtimescale の引数はスコープだけ。Icarus 未観察の integer/time/[0:0]/parameter の $var は icarus-designs に小さな VCD 設計を足して確認する (T19 前) | マネージャ |
| 2026-12-09 | T7 レビュー | 修正後承認。major: include にチェックアウト外の検査が効かない (preproc に読み込みフック)、corpus-parse の CI ジョブの担当が無かった → どちらも M1-T7-fix に含める。マクロ展開の注記の 2 回目の使用の誤り (m-2) はパーサの診断にトークン位置が要るので後続 (syntax) | マネージャ |
| 2026-12-09 | V-48 | 空の項目 `;` を 1364 でも警告 SY0007 で受理 (VCS 確認) | マネージャ |
| 2026-12-09 | 作業時間の変更 | エージェント作業は JST 03:00〜20:00 (以前の 02:00〜08:00 を置き換え)。21:00 以降のユーザの作業のためにトークンを残す: 16:00 以降は新しいエージェントを起動せず、19:30 までに止める | ユーザ |
| 2026-12-10 | T7-fix | 取り込み済み。include の拒否は PP0016 (入力ファイルは DR0007)。`` `include "/dev/null"`` だけはチェックアウト外でも許可 (sv-tests 5.6.4 で使用)。`+systemverilogext+` はフロントエンドのスレッドのスレッドローカルで実現 (preproc の default_keywords が関数ポインタのため) → バックログ: default_keywords をクロージャにして置き換える。S-1 は 129/154 (83.8%)。corpus-parse CI ジョブは未実行 (初回の workflow_dispatch で jq・rev 取り出し・成果物を確認、プッシュ後) | マネージャ |
| 2026-12-10 | マクロ注記の近似 | 同じマクロを複数回使い 2 回目以降の展開の中でだけエラーが出ると、注記が 1 回目の使用位置を指す。直すには svsim-syntax のパーサの診断にトークンの位置を持たせる (後続) | マネージャ |
| 2026-12-10 | T20 | 取り込み済み。ivtest 1769 ケース (normal 1517、CE 227、CO 24、RE 1)、Skipped 6 (SV 世代 3、-f/-y 3)。Preprocess AsExpected 1754/1769、Parse 1669/1769 (94.3%)、panic 0・Timeout 0。ライセンス GPL-2.0-or-later (取得のみ)。上流の一覧に重複 2 件 → CI では discover --strict を使わず --expect-count 1769。`-D__ICARUS_UNSIZED__` は付けない | マネージャ |
| 2026-12-10 | T18 への申し送り (T20) | ivtest の Skipped は discover の meta["skip"] と SkipMarked で実現し main.rs で Preprocess の runner を包んでいる。T18 で runners::pipeline() の中に移す (UVM の判定と一般化)。Simulate では meta["plusargs"] を使う | マネージャ |
| 2026-12-10 | T11 | 取り込み済み (レビュー中)。上限の式で型検査+定数評価のスタックは最大 1.2 MiB (debug)。フロントエンド全体の必要量は約 1.2〜1.5 MiB → driver の DEFAULT_STACK_SIZE (256 MiB) は T18 で実測して見直す | マネージャ |
| 2026-12-10 | rustdoc | `RUSTDOCFLAGS=-D warnings cargo doc --workspace` が通らない箇所が 4 つあった (マネージャ修正)。以後エージェントの完了条件に cargo doc も入れる | マネージャ |
| 2026-12-10 | T6e | ivtest の Parse の Unexpected 9 → 1 (残りは br_gh435 のプリプロセッサ起因)。sv-tests は不変 (S-1 129/154)。遅延 `#` の直後の基数付きリテラルはサイズだけを遅延にする (`#1 'h5` = 遅延 1・値 'h5、A.2.2.3)。sema/elab は遅延の直下の IntSize 単独の LiteralExpr を 10 進の符号なし整数として読むこと (T11/T12 に申し送り) | マネージャ |
| 2026-12-10 | V-50〜V-52 | V-50: マクロ本体の `// comment \` で継続するか (br_gh435、現状は継続しない、§22.5.1)。V-51: 2 項の `~&`/`~|` を受理するか (現状 SY、Icarus は受理)。V-52: 文としての `#4'd5 ;` (現状 SY0001) | マネージャ |
| 2026-12-10 | T11 レビュー | 修正後承認。major: パラメータの循環 (定数関数経由) の未診断、添字の probe が副作用のある呼び出しを畳み込む、出力ポートに左辺値でない式の未診断、比較・論理・選択の連鎖でスタックが 2 MiB を超える (2.2〜5.3 MiB、定数関数の再帰×深い式は 145 MiB)。STATUS の「最大 1.2 MiB」は誤りだった → M1-T11-fix で直し実測し直す | マネージャ |
| 2026-12-10 | 診断の既定 | SM0122 (代入の切り詰めの警告) は既定で出さず lint オプションで有効 (VCS 互換)。書式の誤り・引数の不足は警告 (V-53)。連結の中のサイズなし定数は §11.4.12 どおりエラー (V-54) | マネージャ |
| 2026-12-10 | T11-fix | 取り込み済み。上限の式 10 形の実測で型検査・定数評価は最大 1.32 MiB (debug)、すべて 2 MiB で通る。定数評価は入れ子の予算 3072 (式 1 段 = 1、文 1 段 = 2、呼び出しをまたいで合計) で SM0109。T18 へ: `--lint` を TyOptions::lint に配線、フロントエンドのスタックは最大 1.32 MiB を基準に見直す。バックログ: svsim-logic でサイズなし 10 進の大きな値 (9223372036854775807) が負になる (必要な幅に符号ビットを数えていない、V-11 関連) | マネージャ |
| 2026-12-10 | T12 | 取り込み済み (レビュー中)。設計集 40 本がエラボのエラー 0。出力ポートの「ポートの型 → 接続先の幅」の変換は mirgen で入れる。sema への指摘候補: no-op タスクの引数を値として型付けしている (エラボで SM0114 を抑えている)、`$display(top.u1)` のスコープを値の位置に書くと EL0009 | マネージャ |
| 2026-12-10 | M1-T25 | サイズなしの符号付き 10 進 (基数なし、`'sd`) が 32 ビットを超えるときは符号ビットを含めて広げる (2^32 → 34 ビット、2^63-1 → 64 ビット)。2^31〜2^32-1 は従来どおり 32 ビット負。`'sh`/`'so`/`'sb` は値のビット数ちょうど (V-11 で一緒に VCS 確認) | マネージャ |
| 2026-12-10 | T12 レビュー | 修正後承認。major: パラメータ上書き式を自己決定で評価 (型付きパラメータは代入文脈で、§6.20.2/§10.8、V-56)、定数式の配列添字 (m[I-1]) で多重ドライバの誤検出 (sema で定数添字を Const に畳む)。局所番号の規則 (3) は hier_sites の順で Value/Memory だけに振る (plan §5.1 を更新)。V-55: 幅の違うポート接続 + 親側の部分代入の多重ドライバ判定 | マネージャ |
| 2026-12-10 | レート制限 | 04:40 ごろ T12-fix と T14b がレート制限 (解除 06:50) で停止。停止の通知が 16:17 まで届かず、解除時刻の再開予約ができなかった。16:00 以降は新規起動しない方針のため翌日 03:37 に再開 | マネージャ |
| 2026-12-11 | T12-fix / T14b | どちらも取り込み済み (T14b はレビュー中)。設計集全件が elab → mirgen (インスタンス側) で検証器エラー 0。局所番号に規則 (4) (コラプスしないポート接続の子の宣言) を追加 (plan §5.1)。InstRefId は位置ごとに振る。`reg m [0:4294967295]` は V-11 の決定 (2^31〜2^32-1 は 32 ビット負) により範囲が (0,-1) になる (仕様どおり、VCS 確認待ち) | マネージャ |
| 2026-12-11 | T14b レビュー | 修正後承認。major: コラプスした未駆動のネットが X 固定 (Z であるべき。elab がコラプスした接続も PortIn/PortOut ドライバとして記録するため)、連続代入の多いモジュールで O(n²)。`unconnected_drive pull` は M1 では UN (M2) | マネージャ |
| 2026-12-11 | T14c | 取り込み済み (レビュー中)。設計集 40 本: 検証器エラー 0、interp で 35 本が Icarus と一致。不一致 5 本: b1_recursive_func (時刻 0 の連続代入で fact(X) が無限再帰 → CallDepth。§6.5 の時刻 0 の順序、V-57 候補)、b1_static_task_repeat (計画の決定 §5.4 と Icarus の差)、display_formats/sformat_swrite (既知の %Nh の差、M0 規則 5)、monitor_strobe (Icarus の SORRY 行、期待出力が不正)。known_diff の扱いは T19 で決める。診断コードの衝突 (T14b-fix と T14c の EL0403/UN0401) はマネージャが T14c 側を EL0404/UN0404〜UN0406 に付け替えた | マネージャ |
| 2026-12-11 | T18 | 取り込み済み (レビュー前)。マネージャが build_bodies を T14c の generate_bodies に配線し、T14c 待ちのテスト 5 件を有効化。delta 上限の CLI テストは時刻 0 の競合を含んでいたので `initial #1 a = 0` に修正。DEFAULT_STACK_SIZE は 256 MiB → 32 MiB (全段の実測最大 1.42 MiB、1/8 の 4 MiB で通るテストあり)。`-v`/`-y` のライブラリは入力側の `timescale`/マクロを引き継がない (VCS は引き継ぐ。preproc の状態を持ち越す API が要る、後続) | マネージャ |
| 2026-12-11 | T14c レビュー | 修正後承認。major: automatic のブロック局所変数の初期化子をサブルーチン入口で 1 回だけ実行 (§6.21 違反)、case の項目を全部先に評価 (§12.5、副作用のある項目)。b1_recursive_func は設計集の時刻 0 の競合 (連続代入が initial より先に fact(X) を評価) — 規格どおりの意味論で sv-sim は正しい。設計を `reg [3:0] k = 4'd0;` に直すかは T19 で (Icarus の期待出力の再生成が要る)。V-57: VCS が時刻 0 に連続代入を評価するか | マネージャ |
| 2026-12-11 | T18 レビュー | 修正後承認。終了コード・段階の流れ・VCD・暦計算・スタック 32 MiB・panic 0 は問題なし。major: `:assert:` が実数・文字列を受けない (sv-tests の Unexpected 3 件の原因 → 実数と文字列を足す、plan §8.4 更新)、`-v`/`-y` のファイルを丸ごと下ろして入力と同名のモジュールで SM0006 (→ 未解決の名前だけ下ろす)、`--fuel` がフロントエンドと実行を兼ねる (→ run の `--fuel` は実行用、`--frontend-fuel` を新設)。V-58: ライブラリが入力の `timescale/マクロを引き継ぐか。V-59: -v と -y の探索順。fork の入れ子 256 段以上で DR0010 → mirgen で診断 | マネージャ |
| 2026-12-11 | レート制限の自動再開 | ユーザの指示: 解除時刻に自動で再開する。停止の通知が遅れて届くので、03:00〜16:00 の毎時の定時ジョブで止まったエージェントを確かめて再開する | ユーザ |
| 2026-12-12 | T18-fix | 取り込み済み。sv-tests 全件: 最終判定 AsExpected 206 / Unexpected 0 / Undetermined 822。段階判定 Preprocess 918/924、Parse 130/834、Elaborate 91/820、Simulate 25/307 (いずれも Unexpected 0)。S-1 129/154 (83.8%)。m1 部分集合の Elaborate 90/142、Simulate 25/58。実行時エラー (3) とログの誤りが重なれば 3 を返す | マネージャ |
| 2026-12-12 | T19 | 取り込み済み。設計集: 6 順序で 35 一致・既知の差 5 (b1_recursive_func は設計側の時刻 0 の競合で順序依存、ほか 4 本は順序に依らない)、VCD 6 本一致。B-5/B-9/B-11 (100 万サイクル 0.67 秒)/B-12 (変異 240 件 panic 0) 合格。B-10 は CHK 全一致、差 2 件 (v28a: `$monitoron` 直後の表示 — sv-sim の方が §21.2.3 に合う可能性、c10a: `$clog2(8'bx)` の診断なし)。ivtest 全段: Preprocess 1754/1769、Parse 1671/1769、Elaborate 1134/1769、Simulate 1011/1518、Timeout 1 (br1000)、panic 0。設計集の b1_recursive_func・monitor_strobe の作り直しは Icarus の期待出力の再生成 (CI、プッシュが要る) を待つ | マネージャ |
| 2026-12-12 | T26 | 取り込み済み。known_diff の ID は `V-<n>`・`PLAN:<節>`・`ICARUS:<種類>`。5 本を登録 (b1_recursive_func V-57 + order_dependent + svsim_exit_code=3、b1_static_task_repeat PLAN:5.4、display_formats/sformat_swrite V-7、monitor_strobe ICARUS:SORRY)。差分テスト: 35 一致・既知の差 5・その他 0 | マネージャ |
| 2026-12-12 | T27/T28 | 取り込み済み。ivtest Elaborate 1134 → 1144/1769、Simulate 1011 → 1023/1518。タスク・関数の旧形式の引数の方向宣言と変数宣言をまとめる。`$clog2(X)` は警告 SM0124。同じ Active 領域の中の同じスレッドの再実行も --max-delta で数え RT0002 (br1000 は Timeout → RT0002、止まるまで約 800 万行出力)。V-28 の暫定は「$monitoron は直ちに表示」(§21.2.3) に改訂し、vcs_check_v.v の期待値と README も更新 (マネージャ)。V-60: 非 ANSI のポート・引数で片方だけに範囲がある形 (`input n; reg [7:0] n;`) — 今は範囲のある側に合わせて受理 (Icarus は既定でエラー、ivtest の *_vec_fail2/3 が Unexpected) | マネージャ |
| 2026-12-12 | T29 | ivtest の Unexpected 64 件を分類: CE を通す 32 件 = A (検査漏れ) 7 / B-ver (1364 だけで誤り、fsv では normal) 11 / B (Icarus 独自: タイミング制御の無い always) 11 / C 1 / D 2。エラーにする 32 件 = X (sv-sim の誤り) 18 (うち 13 件は T27 で解消済み) / OK 5 / C 1 / D 8。ユーザ確認事項: `.v` を 1364 の規則で検査するか (B-ver 11 件) | マネージャ |
| 2026-12-12 | M1-TR | 受け入れ基準 26/29 合格、テスト項目 73/77 合格。不合格: S-1 (129/154、ユーザ判断待ち)、DT-1 (b1_recursive_func の時刻 0 の競合、設計集の修正と Icarus 期待出力の再生成が要る)。未実施: A-2/TC40 (未プッシュのため M1 のコードで CI が一度も走っていない)。plan §10.3 の B-1/B-5 の文言を M1-T26 の決定に合わせて改訂 (マネージャ)。M1 の完了には S-1 の判断とプッシュ (CI 実行) が要る | マネージャ |
| 2026-12-14 | ユーザ判断 (4 件) | (1) S-1 は案 A: M1 部分集合の規則を構文まで見るよう変え、SV 構文を含むファイルを分母から外す。(2) プッシュはユーザが手元で行う (この環境の鍵は書き込み不可)。(3) `.v` を 1364 の規則で厳しく検査するかは、M1 では今のまま (SV の規則) とし、VCS 確認後に決める。(4) VCS 確認用テスト集に V-42〜V-60 を足してから渡す | ユーザ |
| 2026-12-14 | T30 / DT-1 | T30 取り込み (ivtest Unexpected 50 → 20、sv-tests 不変)。設計集 b1_recursive_func の時刻 0 の競合を `reg [3:0] k = 4'd0;` で解消し (マネージャ)、6 順序すべてで既存の Icarus 期待出力と一致 → known_diff/order_dependent/expected.svsim.txt を削除。Icarus の期待出力はプッシュ後の CI (icarus-golden) で再確認する | マネージャ |
| 2026-12-14 | S-1 合格 | M1-T31 (案 A) で部分集合 239 → 222 件、S-1 分母 154 → 137、**129/137 = 94.2% で合格**。外れた 17 件は 1364-2005 の範囲外 (plan §8.3 の表)。test-report §6 に再判定 (S-1 合格、DT-1 合格、A-2 未実施)。**M1 の残り: プッシュして CI (A-2) を確認するだけ** (VCS 確認用テスト集の追加 M1-T32 は並行) | マネージャ |
| 2026-12-14 | T32 | 取り込み済み。VCS 確認用テスト集に 75 項目 (V-42〜V-60 と、番号の無かった候補に V-61〜V-78 を採番)。VCS の実行は 23 → 64 コンパイル。sv-sim の暫定との食い違い 0。CI の icarus-vcs-check に新しい 41 実行 (ce*/vcd*/lib*) をマネージャが追加 (Icarus の -l/-y/-Y で -v/-y/+libext+ を代用)。プッシュの準備完了 | マネージャ |
| 2026-12-14 | プッシュと CI | ユーザが 771289f までプッシュ (このマシンの ssh の別名 github-msyksphinz を使用)。push の CI はすべて success: A-2 合格、icarus-golden で期待出力は不変、icarus-vcs-check の新しい失敗はすべて意図したコンパイルエラーの項目。gh の新しい版がログの ANSI を拒むので import-from-log.sh に --allow-escape-sequences を追加。残り: workflow_dispatch で icarus-designs と corpus-parse (TC40) | マネージャ |
| 2026-12-15 | CI の corpus-parse | 定期実行 (run 49233545401) で corpus-parse が success: 変異 1 万件 panic 0、sv-tests Unexpected 0、P-2 918/924、S-1 129/137。M1 の残りは icarus-designs の手動起動 (TC40) だけ | マネージャ |
| 2026-12-15 | 次の作業 | ユーザ承認 (推奨どおり): TC40 の CI はマネージャが gh で起動 (run 49407597728)、M1 の後は M2 (ネットと inout) の計画に着手 (planner → plan-reviewer → test-planner) | ユーザ |
| 2026-12-15 | M1 完了 | TC40: workflow_dispatch の run 49407597728 で icarus-designs が PASS (40 設計、changed=0)、corpus-parse ほかも success。受け入れ基準 29/29、テスト項目の未実施なし。M1 を完了とする | マネージャ |
| 2026-12-15 | M2-R | 条件付き承認。マネージャ判断: D-1 ファイル I/O 等は M2b、D-2 は T4 の件数で、D-3 §23.3.3.7 の支配する型の規則で実装、D-4 強度の組み合わせは「取りうる値の集合」の定義 (食い違いうる 2 か所は VCS 確認)、Q-2 強度だけの変化では @/$monitor を起こさない (暫定)。VCS 確認項目は V-79〜V-118 で確定。ユーザ確認待ち (2026-12-15 08:00 に質問、未回答): U-1 M2a/M2b の分割と順序、U-2 ivtest の目標、U-3 UDP、U-4 VCS 実行の時期、U-5 部分選択・連結のポート接続 (別名にして強度を通すか) | マネージャ |
| 2026-12-15 | M2-TP | テスト計画 (受け入れ基準 31、TC78)。強度の組み合わせ表とスイッチ網の期待値を計画の文章から独立に計算 (計画の固定例と一致、交換則・結合則の反例 0)。質問 Q-1〜Q-10 にマネージャが回答 (test-plan §14): REG-1〜3 採用、PERF-1 の基準は 2e05b69、E2E は計画を正、trireg の z は電荷強度、%v の順は暫定 361 など | マネージャ |
| 2026-12-15 | M2 の U-1〜U-5 | ユーザ「全部推奨どおり」: U-1 M2a/M2b に分け M2a が先、U-2 ivtest の目標は M2a 70% / M2 全体 80% (回帰禁止、基準計測後に分母と数値を見直す)、U-3 UDP は定義を構文だけ読みインスタンス化で UN、U-4 V-79〜V-118 は M2a の受け入れ前に業務の VCS で実行 (強度関連は T11 の前が望ましい)、U-5 部分選択・連結のポート接続は VCS に合わせて別名にし強度を通す (案 a) | ユーザ |
| 2026-12-15 | M2 波1 の統合 | T1/T4/T5 を取り込み (テスト 1876 合格)。T5 の HIR 変更で elab/mirgen の網羅的 match が壊れたので、マネージャが最小の arm を追加。T5 の後は sema が M2a の構文を受け付けるが下流がまだ実行しないため、mirgen に一時的なガード UN0499 (ゲート・wire/tri 以外のネット・inout・強度/遅延・assign/force) を入れた。T8〜T14 で配線するたびに外す。T4: ivtest に Compare 段階、B0 = AsExpected 1088 / Unexpected 101、Compare の合格 953/1034、ivtest-m2 は 453 件 (M2a 272 / M2b 181、合格線は M2a 191・全体 363、見込み 82%/83%)。運用メモ: 統合のコマンドを && でつながず ; で続けて、fmt/clippy の失敗を見落としてコミットした (直後に修正)。今後は検査が通ったときだけコミットする | マネージャ |
| 2026-12-15 | M2-T2 | 参照モデルと本体の差分テストは全件一致 (組み合わせ 43200、結合則 518 万、解決 22.6 万、ゲート、%v)。T11 への申し送り: 総当たりの参照は「範囲の点の数の積 × 2^(制御 x/z のスイッチ数)」の費用なので、ランダムな網は源の範囲の幅と曖昧な源の数を抑える | マネージャ |
| 2026-12-15 | T1/T5 レビュー | T1 承認、T5 修正後承認 (関数の中の force/assign を SM に、計画 §1.4 の inout 実引数の記述を実装 (式は SM0018、定数でない選択は UN0223) に合わせる、ゲート出力に変数は SM0029 のまま V-119、幅 1 以外のゲート端子 SM0127 は V-120)、マネージャの arm と UN0499 ガードは承認 (%v は UN0499 に足す)。T8 への申し送り: elab walk.rs がゲートの端子・ゲート/連続代入/ネットの遅延の式をたどらず、そこの階層名が SM0114 になる → T8 で訪問を足し、出力端子とスイッチ端子はドライバとして扱う。MinTypMax は選ばれた枝だけたどる。T10/T11 への申し送り: comb の表を外に出す API (`comb_table(k)`) を足してビット単位の呼び出しの費用を下げる | マネージャ |
| 2026-12-15 | M2-T7 | M2a の設計集 21 本 (必須 16 項目すべて) を取り込み。Icarus の期待出力はプッシュ後に icarus-designs で作る。sv-sim はまだ実行できないので、meta.toml に `svsim_pending = "M2a"` を新設して付け (マネージャ)、差分テストは PENDING と表示して失敗にしない。決定性・性能・頑健性・elab/mirgen/sema の設計集テストは対応待ちの設計を飛ばす。Icarus が SORRY になりうるもの: m2a_force_partial、m2a_inout_concat、m2a_trireg_hold | マネージャ |
| 2026-12-15 | M2-T3a | 取り込み (テスト 1943 合格)。計画の API への追加を了承: `DriverSlot.strength_off` (bufif の制御 x の StL 等を表す強度の面)、`OverrideSite.args` (ネット配列の要素への force の添字)。TC8 の 6 (枠の信号を書けるのは駆動の位置だけ) の Store の検査は、M1 の連続代入が規則 (1) の局所番号を使うため一部緩めた → **T14a で連続代入を規則 (5) に移したら `verify_net.rs` の `check_drive_store` の条件を外して無条件にする** (T14a への申し送り)。`release`/`deassign` の文も上書きの位置を 1 個持つ | マネージャ |
| 2026-12-15 | 一時停止 | ユーザの指示で作業を止める。T8/T10/T20 はレート制限 (解除 13:30) で止まったまま、途中成果は worktree に残す。定時ジョブ (毎日の再開・締め・終了、毎時の自動再開) はすべて削除。再開はユーザの指示を待つ (再開時は各エージェントに SendMessage で続きを依頼し、必要なら定時ジョブを作り直す) | ユーザ |
| 2026-12-17 | 再開 | ユーザの指示で再開。M2-T8/T10/T20 に続きを依頼、定時ジョブ (再開・締め・終了・毎時の自動再開) を作り直した | ユーザ |
| 2026-12-22 | クラウドセッションへ引き継ぎ | ユーザの判断で、以後はクラウドセッションが進める。M2-T8/T10/T20 は手元の worktree の途中成果を使わず、プッシュ済みの 0c213cf から最初からやり直す (手元のセッションは止めておく)。引き継ぎ時の確認: 0c213cf でテスト 1943 合格、定期 CI success。クラウド側に残っていた 11/27 開始分の古い worktree (T6a/T6b/T15a/T16、別途完了済み) は削除 | ユーザ |
| 2026-12-22 | M2-T7 の Icarus 結果 | run 49937479112 で 16/21 本が動作、期待出力をコミット。残り 5 本は Icarus 12 の未対応か異常終了で、設計の文法誤りではない: m2a_trireg_hold・m2a_strength_ambiguous (trireg 未対応)、m2a_inertial_delay (ネットの遅延 未対応)、m2a_force_partial (部分選択への force 未対応)、m2a_assign_deassign (vvp_process.c の assert で core dump)。M2-T7-fix で、Icarus で確かめられる部分を分けて残し、未対応の部分は known_diff = ICARUS:<種類> と手計算の expected.svsim.txt にする | マネージャ |
| 2026-12-22 | M2-T7-fix | 5 本を「Icarus で確かめる側」と「未対応部分 (known_diff = ICARUS:*、手計算の expected.svsim.txt)」に分け、計 26 本。16 本の照合で食い違い 4 件: force の右辺の式 (ICARUS:FORCE_RHS_EXPR)、notif の強度 (ICARUS:NOTIF_STRENGTH)、強度の違う wand/wor (V-82、VCS 待ち) は known_diff。m2a_bidir_bus のタグの先頭が切れるのは設計の表示の誤りで、sv-sim も同じになるのでそのまま。計画 §4.7 の曖昧な trireg を comb(Wire, d, c) に訂正 (v1.2、T10 に連絡済み)。icarus-golden は、ICARUS: と宣言した期待出力なしの設計のコンパイル失敗を失敗にしないよう修正 | マネージャ |
| 2026-12-22 | M2-T20 | M2a の VCS 確認項目 153 件 (vcs_check_net.v の 76 項目と vcs_check_ce.v の 49 ケース、計 51 実行)。svsim-cli の vcs_check テストでは NOT_RUN_M2A として流さない → **M2-T19a で RUNS に移す**。強度とスイッチ網の項目は net・ce85・ce86 の 3 実行で全部出る (T11 の前に VCS の結果が欲しい部分) | マネージャ |
| 2026-12-22 | M2-T20 と新設計の Icarus 結果 (run 50979084667、全ジョブ success) | テスト集: net/net_sv はそのまま動作 (75 項目中 diff 13)。コンパイルエラーは trireg・ネットの遅延の未対応か、意図したエラー (ce112b、ce119a/c、ce120b、ce91) だけで、構文の誤りは無し。sv-sim の暫定と Icarus が違う項目 (VCS で決着させる): V-79/V-80 (%v のベクタの区切り `_`、数字の順 631)、V-82 (強度の違う wand/wor)、V-89 (e89a/b)、V-99 (n99e/g)、V-114 (n114a/b)、V-117 (n117a)、V-119 (e119b)、V-121 (関数の中の force/assign を Icarus は受理)。新設計 5 本: m2a_assign_deassign・m2a_force_partial・m2a_override_concat は意図と全行一致、m2a_inertial_delay (V-99) と m2a_strength_ambiguous (V-80、V-114) は known_diff に登録 | マネージャ |
| 2026-12-22 | M2-T3a/T4 のレビュー | どちらも修正後承認 (blocker 0、T8/T10 の作り直し無し)。T3a: 表の形は後続 (T11〜T14、M4〜M6) を妨げない。major 3 件はすべて検証器の抜け (単位で管理するビットへの直接の Store、Res4 とタップの不一致・タップの無い枠・書き手の重複、枠の検査が先頭インスタンスだけ) → M2-T3a-fix。決定: trireg は常に Strength 形式、ネットの遅延の選択は単位ごと (plan v1.3)。T4: major 1 件 ($finish の時刻・有無の違いが Compare で合格になる) → M2-T4-fix で直し B0 を測り直す。**申し送り**: T13/T18 — $fopen の書き込みを有効にする変更と、corpus の runner を作業ディレクトリに閉じ込める配線は必ず同じ統合で入れる ($readmemh がチェックアウトの外を読める件も同時に塞ぐ)。T19a — CE の合格の診断コードを一覧にして目で確かめる | マネージャ |
| 2026-12-22 | M2-T8 | 取り込み (テスト 1961 合格)。UN0302 を外したことで `wire` の多重ドライバが診断なしに誤った値で動くようになったため、mirgen の UN0499 ガードに多重ドライバの検査 (`unresolved_nets`) を追加 → **T14a で単位を作ったら外す**。elab.rs の 1 行 (遅延の選択を渡す) と SpecDelays の追加を了承。**T14b への申し送り**: (1) 案 a で V-55 (ce55) は重なりがなくなるので期待と README を見直す、(2) 幅の違う入力ポートの余りのビットは計画 (VCS に合わせる、記憶) では未接続 = z、M1 と Icarus は 0/符号拡張 (e89b: Icarus 0000、暫定 zzzz)。RTL でよくある形なので **T14b の着手前に VCS の ce89 の結果で決める**。結果が無ければ M1 と同じ拡張のまま (連続代入) にする。**T19a への申し送り**: m2subset.rs は UN0302 を M2a の印に使っている (固定の一覧は変えない。選び直すときだけ影響) | マネージャ |
| 2026-12-22 | M2-T8 のレビュー | 修正後承認 (blocker 0、major 3)。NetClass はランダムな階層 6 万件で参照モデルと全件一致。**決定**: (1) M-1 は案 (a): T14a でメンバ 2 個以上の class をすべて複数メンバの単位にし、`PortLinkKind::Alias` の PortConn を作らない (§4.2 の条件 5 をポートの向きによらず適用)。T14a はこの配線と同時に `unresolved_nets` を外す。(2) 幅の違う**入力・出力**の接続は既定を `Conn` (M1 と同じ拡張) にし、VCS の ce89 が z なら条件を外す (`inout` は下位だけの別名のまま)。(3) 同じ型のネットをつなぎ、外側に遅延 (trireg の電荷強度も) が無く内側にあれば内側のものを使う (暫定、VCS 確認 V-122)。(4) `m[i]` のように先頭の添字が変数の書き込みと連続ドライバの重なりは、最長の静的接頭辞 (§11.5.3) が変数全体なので EL0016 で正しい (M1 では動いていた) | マネージャ |
| 2026-12-22 | M2-T10 | 取り込み。PERF-1 (counter_1m) は揺れの範囲 (命令数 +2%)。**trireg の規則を再訂正 (plan v1.5)**: 曖昧な駆動は「駆動の両端 (HiZ を除く) と電荷の hull」。前の決定 comb(d, c) は trireg (large) を weak で曖昧に駆動すると 4 値まで変わり §6.6.4 (駆動中は駆動の値) に反する。エージェントの判断を了承: 連続代入の遅延の規則は書き込む葉の幅で選ぶ、強度だけの変化もネットの遅延の対象、減衰 0 は即 x、減衰の起点はドライバが切れた時刻、曖昧な駆動は減衰を取り消す (いずれも V-84/V-99/V-100 の範囲で暫定)。**T14a が守る MIR の条件**: プロセス・ゲートの枠は InitAction で「駆動するビットは X、ほかは Z」、定数の枠・強度の面・メンバの初期値は runtime が作る (面の領域の確保だけ)、trireg・supply* は Strength (ネットの遅延があり tri0/tri1 か force の対象の単位も Strength を推奨)、`trireg #(r,f,decay)` の 3 番目は NetUnit.decay に入れ DelaySpec.turnoff は None、proc_insts は連続代入・ポート接続を先に並べる。**T11/T12 への引き渡し**: ゲートは net::gate::{eval, commit}、網は net::switch::solve、上書きは override::*、thread::{spawn_detached, kill_thread} がスタブ (RT0010) | マネージャ |
| 2026-12-22 | M2-T3a-fix | 取り込み。検証器に、単位のビットへの直接の書き込み、枠・単位・タップの整合、枠の局所番号の使い方、force の対象、強度の面の重なり、trireg の形式の検査を追加。4 万要素の検証 3.06 s → 48 ms。指示より厳しい 3 点 (手続きの Store/NBA も単位のビットに直接書けない、Strength 形式の枠に 4 値の書き手は不可、上書きの対象の種類を全インスタンスで確認) を了承。**T14a への申し送り**: 規則 (5) の `SlotEntry.off` に配列の先頭を入れる誤りは検証器では見つからないので、T14a のゴールドで確かめる。単位の無いネットに直接のドライバが 2 つ以上ある形も検証器は見ない | マネージャ |
| 2026-12-22 | 誤り | マネージャの誤り: 61a77aa を runtime のテスト 24 件が失敗したままプッシュした (T10 のテスト用の MIR が、T3a-fix の厳しくなった検証器に合っていなかった。終了コードを確かめずに進めた)。次のコミットで修正。以後は全検査の終了コードが 0 のときだけコミット・プッシュする | マネージャ |
| 2026-12-22 | M2-T4-fix | 取り込み。Compare が `$finish`/`$stop` の種類と時刻も比べるようになった。B0 の件数は不変 (AsExpected 1088 / Unexpected 101 / Undetermined 580)、見かけの合格は 0 件。HEAD で Unexpected になった 11 件は Icarus の独自の受け入れ (V-123)。残り: (1) `should_fail` のケースで panic・output-limit・workdir-failed が AsExpected になる → 失敗扱いに直す (該当 0 件)、(2) br1000 の無限ループの調査、(3) `$readmemh` の閉じ込めは T13/T18 | マネージャ |
| 2026-12-22 | M2-T8-fix | 取り込み。ガードの見逃し 3 形と EL0016 の誤検出を修正、二次の計算量を解消 (1 万インスタンスの最悪 52 s → 30 ms)、ランダム照合テストを追加。**申し送りの訂正**: 幅の違う接続を連続代入のままにしたので、V-55 (ce55、4 ビットの出力を 8 ビットのネットにつなぎ `assign b[7:4]` も書く形) は上位 4 ビットが多重ドライバのまま。T14a の後に x になるかを確かめ、VCS の ce55・ce89 で最終的に決める。V-122 は遅延と電荷強度を 1 つの宣言からまとめて取る (型の違う接続で従う側の遅延は使わない) | マネージャ |
| 2026-12-22 | M2-T10 のレビュー | 修正後承認 (blocker 0、major 3)。解決・遅延・スナップショットは素朴なモデルと 18 万 + 15 万実行で一致、M1 の 89 本 × 4 順の出力は不変。**決定**: (1) 満了時刻ちょうどの予約は、同じ時刻の再評価の前に必ず反映する (`flush_due`。幅 = 遅延のパルスは実行順によらず通る)。(2) 遅延のある `Res4` の単位で、メンバに Overridable があるもの・`tri0`/`tri1` のものは検証器の誤りにし、T14a は必ず Strength にする (推奨 → 必須)。(3) trireg の曖昧な駆動は、結果 r に r の 4 値の電荷をもう一度 hull してべき等にする (plan v1.6) | マネージャ |
| 2026-12-22 | M2-T12 | 取り込み。**決定**: (1) 強制終了したスレッドの予約済みの NBA は残す (plan §5.2。V-96)。(2) 別名でつながるネットへの `force` は全体に効かせる: T14b が上書きの対象を単位の全メンバに広げる (V-90)。`tran` の先へは値の伝搬だけ (特別扱いしない)。**T15 への申し送り**: `kill_thread` は実行中のスレッドには印だけを付けるので、呼んだ後に `RtCtx::current_killed()` を確かめる。世代だけを進めてスレッドを残すなら `queued[th]` も戻す | マネージャ |
| 2026-12-22 | M2-T11 | 取り込み。源ごとの伝搬 (R-6 の案) は、制御 x/z のスイッチを複数の源が通るとき総当たりの参照モデルより範囲が広く、乱数の網の 0.36% で 4 値も x になる (必ず含む側)。**決定: 案 B** (制御 x/z のスイッチのオン/オフの組ごとに伝搬して hull。試作は 30.4 万の網で参照モデルと全件一致)。組の数に上限を置き、超えたら今の方式 → M2-T10-fix で一緒に実装 (plan v1.7)。test-plan TC27-7 を訂正 (`not` だけの輪は x で落ち着く)。trireg の hull の追加 (v1.6) は曖昧な駆動だけに掛け、保持の状態には掛けない (W-11)。駆動の無い wire の節点が、つながった trireg の電荷の値になる解釈は V-85 で確かめる | マネージャ |
| 2026-12-22 | M2-T12 のレビュー | 修正後承認 (blocker 0、major 2)。上書きは 15,000 設計 × 3 順、強制終了は 6,000 種 × 3 順のランダム照合で不一致 0。**決定**: (1) 別名への `force` は、mirgen でなく **runtime の `targets()` で単位の全メンバに広げる** (別名の相手はインスタンスごとに違い、特殊化ごとの表では書けない。「M2-T12」の決定 (2) を訂正)。T14b は、force の対象の単位の全メンバの信号を Overridable にし、検証器でも検査する。(2) 右辺が自分の対象を読む `force {a,b} = {b,c}` は連続代入と同じく収束するまで再評価し、`force a = ~a` は再実行の上限 (RT0002) で止める (V-124)。(3) `cancel_wakeups(th)` を作り finish_thread と共用 (T15 が使う)。(4) 強制終了の印が付いたスレッドの backend が Done 以外を返しても終わらせる。ランダム照合の 2 本をリポジトリに入れる | マネージャ |
| 2026-12-22 | M2-T10-fix | 取り込み。幅 = 遅延のパルスが実行順によらず通る。スイッチ網は制御 x/z のスイッチ 8 個 (つながった部分ごと) まで総当たりで、参照モデルと 50 万網で全件一致。**決定**: (1) 電荷の共有のある網は、1 回の `solve` の中で、結果の 4 値を電荷にして変わらなくなるまで解き直す (解く回数で値が変わらないように。80 万網で追加 1 回で収束) → T12-fix で実装 (plan v1.8)。(2) 遅延のあるネットの複数のドライバが同じ時刻に変わるとき、途中の値と予約が取り出し順に依るのは残す (規格が順序を決めない範囲。同じ順なら結果は同じ)。(3) 上限を超えた網で、曖昧な駆動と電荷の組み合わせの強度の範囲が狭く出ることがある (4 値は正しいか x) | マネージャ |
| 2026-12-22 | M2-T14a | 取り込み。多重ドライバ・配線論理・強度・遅延・trireg・supply・別名のポートが Verilog から動く。ivtest の Compare は AsExpected 953 → 1018、Unexpected 79 → 69 (新しく Unexpected の 2 件は specify のパス遅延が要る br_gh316a/b)。ドライバの無いビットは x でなく z (§6.6、M1 の誤りの修正)。範囲外の古い期待値 5 件を更新 (「T14a まで」の暫定の記述だけ)。了承: `assign m[i]` (i が変数) は EL0407 (§10.3.2。M1 では通っていた)、幅の違うポートで逆向きに値が伝わる接続は UN0499。**決定**: `wire #5 w = a;` の遅延はネットの遅延でなく、その代入の遅延 (§10.3.3 記憶: 他のドライバの遅延には足さない、ベクタの個々のビットに rise/fall を適用しない) → T14a-fix。残り: ce89 は `%v` 待ち (T16a)、ce55 は `X5` | マネージャ |
| 2026-12-22 | M2-T11/T10-fix のレビュー | ゲート・flush_due・スロットの詰め直しは承認。**スイッチ網は差し戻し (blocker 1、major 2)**: 源ごとに独立に伝搬する定義 (plan §4.9、R-6 で採用) では、途中の節点で負けた値が通り抜ける。`St1 –tran– supply0 –tran– c` が StX (期待 St0)、共有電源の CMOS インバータの鎖が x に固着。参照モデルも同じ定義だったので差分テストで見つからなかった。電源で全スイッチが 1 つの網になる問題と、大きい網で遅い問題もある。**決定**: §4.9 を設計し直し (v1.9)、参照モデルは別個体が性質の定義から作り直す。T14b のうちスイッチ網の構築は T11b の後、ゲート・`inout`・`force` は先に進めてよい。T12-fix の項目 6 (電荷の収束) は取りやめて T11b に移す | マネージャ |
| 2026-12-22 | M2-T14a のレビュー | 修正後承認 (blocker 0、major 4)。ランダムな Verilog 83,532 設計 (trireg なし) が参照モデルと全件一致。**決定**: (1) VCD に隠れた枠の信号が出る件は T12-fix の項目 7 で直す (`Hidden` も除く)。(2) 幅の違うポートのガードは簡単な規則にする: 幅の違うネットどうしの接続で、つながるビットに別のドライバか暗黙のドライバ (tri0/tri1/supply) があれば UN0499 (読みは調べない)。拡張されたビットだけの重なり (ce55) は通す。(3) 左辺の添字は elab で定数関数込みで評価し、elab と mirgen が同じ値を使う。評価できない添字の連続代入は常に EL0407 (§10.3.2)。(4) 枠の幅は駆動するビットの範囲にする (1 万インスタンスで 386 MB → 直前の 112 MB 程度が目標)。インスタンスごとのビットのずれは駆動の位置だけに持たせ、通常の読み書きに費用を足さない → M2-T14a-slot。(5) `number_drives` が最初のインスタンスだけで決めている前提は、全インスタンスで一致することを検査する (T17 への備え) | マネージャ |
| 2026-12-22 | plan v1.9 (§4.9) | 節点の値を性質 3 つ (最大の強さ、その強さで来た側だけ、エコーの禁止) で定義し直した。Python の 3 通りの計算を約 190 万網で照合。**決定**: (1) `wire` 系の網では x/z の総当たりと個数の上限を廃止 (下端・上端の 2 回で正確)。`wand`/`wor` と x/z が同じ部分にあるときだけ作業量の上限つきで総当たり。(2) `release` 後にドライバの無い `trireg` は、上書きの最後の値を電荷として保つ (T12 の「force の前の電荷に戻る」を変える。T11b で単独の trireg も合わせる)。(3) `wand`/`wor` の節点の規則は推定なので V-130 の結果まで暫定。(4) 実装の前に §4.9 だけの計画レビューを入れる (前回の誤りは計画レビューも通っていたため) | マネージャ |
| 2026-12-22 | M2-T14a-fix | 取り込み。`wire #5 w = a;` は代入の遅延、左辺の添字は定数関数込みで評価 (sema の SM0104 の誤検出も修正)、変数の添字の連続代入は常に EL0407。幅の違うポートのガードに trireg も足した (電荷が相手から見えないため)。sv-tests・ivtest の判定は不変。**申し送り**: verify_net.rs の `rule5` の条件は不要になったので T14a-slot で消す。`inout` の接続の `w[f(2)]` の UN0223 は T14b で、`wire #(f(2))` の UN0222 は T16a までに見直す | マネージャ |
| 2026-12-22 | M2-T12-fix | 取り込み (項目 6 は T11b へ)。上書き 2 万設計・強制終了 2 万種のランダム照合で不一致 0。了承: 左辺に同じネットが 2 回現れる force は右辺の最下位側のビットを使う (V-124 に追加)、VCD は隠れたネットにつながるポートの名前だけは出す。**申し送り**: T14b は force の対象と単位を共有する全信号を Overridable にする (検証器が検査)、T15 は実行中のスレッドに最後の enqueue をしない | マネージャ |
| 2026-12-22 | CI の不安定なテスト | fa39538 の CI で `compare_runner_is_strict` が失敗。`WorkDirs` の根のディレクトリ名がプロセス番号と時刻だけで、2 スレッドが同じ時刻に作ると衝突した。通し番号を付けて修正し、並行に作るテストを追加 | マネージャ |
| 2026-12-22 | plan v1.9 のレビュー | 条件付き承認 (blocker 0、major 5)。計画担当の検算を見ずに書いた計算で、縮めたネットとの一致 32 万網・計算法 34 万網などを確認。**すべて採用**: R9-1 互いに制御し合う節点が同じ網にあると止まらない (部分ごとに制御を読み直して順に解く)、R9-2 上書き・`SuX` の電源の定義の不足 (`SuX` になりうる電源は境界にしない)、R9-3 引き分けの節点は両側を配る、R9-4 定義を CI の Icarus と照合する (T11b-icarus)、R9-5 T14a-slot → T11b の直列。v1.10 の後は再レビューせず、修正案との照合で進める | マネージャ |
| 2026-12-22 | plan v1.10 | レビューの major 5・minor 8・question 2 をすべて反映。**承認**: 書いた節点が制御するスイッチの周りだけを解き直す段 (ベクタの逆順の鎖の二次を解消、上限を超えた分は次の Comp に回す)、`Rail` は `Su0`/`Su1` に確定する電源だけなので `rail_sens` を廃止。test-plan への W-13〜W-42・TC21・TC28 の反映は、T11b-icarus の後に test-planner が行う | マネージャ |
| 2026-12-22 | M2-T11b-icarus | 21 設計を CI の Icarus 12 で実行 (run 50997861685)。予想は実行前に作成 (`predict.py` の計算)。**静的な網 (supply・inv_pair・rtran_levels) の判定行 22 行は 4 値がすべて新定義と一致、旧定義とは 0 行一致**。tran_collapse・pass_mux・sram・cross_vector も全行一致 (cross_vector の判定行 8 行も新定義)。→ **T11b に進む**。一致した 7 設計だけ期待出力を取り込んだ。不一致の判断: (1) inv_chain・cross_scalar・sr_latch・osc_*_scalar: Icarus は、制御が同じ網のスカラの節点のとき 1 段前の値を使うと見られる (inv_chain の 10 値がこの仮説どおり。同じたすき掛けをベクタで書くと Icarus も新定義と一致)。(2) bitline・tgate_latch: `not` の出力が z になる、どの定義でも出ない値で、原因は未調査。(3) wired: Icarus は網の中の wand/wor を区別しないと見られる (V-130 のまま)。(4) **ctl_x の W-23 は未解決**: 制御 x で c3 が Icarus は `65X`、新旧とも `650`。Icarus も制御 0 と 1 では 0 なので定義は変えないが、**V-87 を VCS で優先して確かめる**。(5) trireg は Icarus 未対応。osc_*_vector は Icarus も止まらない (制限時間を 5 秒に短縮)。残りの設計の known_diff と期待出力は T14b で付ける | マネージャ |
| 2026-12-22 | M2-T14a-slot | 取り込み。枠は駆動するビットの幅だけ (`DriverSlot.bit_lo`)、インスタンスごとに位置が違う部分の駆動は別の表 `NetTable.drives` と新しい命令 `Inst::DrivePart`。ff 1 万で 386→99 MB、2 万で 1340→196 MB、counter_1m の命令数は +0.06%。設計集・ivtest・sv-tests の結果は不変。fuzz の trireg の不一致 5 件は変更前からで、4 件は `--sched-order` で値が変わる競合 (ドライバが 1 つずつ切れる途中の値を電荷が覚える)、1 件 (seed 203819) は左辺の連結に同じネットが 2 回現れる形で同じ理由と推定。fuzz のモデルは途中の値を見ない | マネージャ |
| 2026-12-22 | M2-T11b-ref | 取り込み (`svsim_logic_ref::switch_net`)。総当たりと経路の列挙が 17 万網で一致、計画の表・W の値と食い違い無し。(P3) の始点に `\|own\| = S` も要るという解釈は承認。電荷の衝突 (0 と 1) の先に `wand`/`wor` があると解き直しで値が変わる件は、計画の文章どおりのまま V-130 に含める。世界の選び方と電荷の合わせ方は 2 つの方法で共通のコードなので、T11b のレビューで重点的に見る | マネージャ |
| 2026-12-22 | T14a-fix・T12-fix・T14a-slot のレビュー | 修正後承認 (blocker 0、major 1、minor 2、nit 2)。枠・上書き・左辺の添字は乱数の照合で不一致 0 (上書き + 部分の枠は 2 万設計 × 3 順)。**major** (変更前からある): 幅の違うポートで書き込み先が `wand`/`wor`、もとが別の種別のとき、黙って x が渡る → UN0499 にする (T14b-1 に追加)。minor: 部分の枠の上書きの照合をテストに反映 (済)、`DrivePart` の位置の検査と doc (T11b に追加)。兄弟のインスタンス名への参照が `EL0008` になる件は M2b の上向きの参照 (plan §6.4) に明記。後で: `override_write` が追従のたびに `targets()` を作り直す (性能、T22) | マネージャ |
| 2026-12-22 | M2-T14b-1 | 取り込み。`inout`・部分選択のポートの別名、ゲート (n 入力・bufif・mos・cmos・pull)、force/release・assign/deassign が Verilog から動く。設計集の 20 本が全実行順で Icarus と一致 (`svsim_pending` を外した)。fuzz (inout・ゲート・force) 3460 一致・不一致 0。ivtest AsExpected 1171→1253、後退 0。**Unexpected に 20 件増** (UN0499 で止まっていたもの): specify が要る 8、Icarus が独自に拒否する `always assign` 9 (V-132 候補: 遅延の無い always)、警告文だけの違い 2、`inout` ポートの既定値を誤りにしていない 1 (module_inout_port_list_def。**直す**: T16a と一緒に)。m2a_bidir_bus は `$finish` と clk の変化が同じ時刻に重なる設計側の競合だったので、時刻をずらして期待出力を取り直す。**残り**: `%v` (T16a)、スイッチ (T14b-2)、静的なタスクの変数への force (UN0409)、`force w[f(2)]` (SM0126)。10 万段のゲートの鎖を 1 本のベクタで書くと 129 秒 (二次。T11c を M2a に入れるか計測して決める)。force 中の trireg の電荷の規則は §4.9.6 に従い T11b で合わせる | マネージャ |
| 2026-12-22 | M2-T11b | 取り込み。参照モデルと約 105 万網 (核 40 万、MIR から 15 万、上限 0 で 20 万、縮めたネット 30 万) で食い違い無し、R9-1 の 3 例は全部の順と書き方で落ち着く。1 万節点の網は 1 回 3 ms、counter_1m の命令数は不変。**計画の変更 (承認)**: 再実行は `1 + 作業量の合計 / max(16, ceil(4N²/max_delta))` 回と数える (N = 節点 + スイッチ。発振しない鎖に約 0.42N² が要るため。旧い数え方では電源が節点の鎖 2,048 段が誤って RT0002)。8,192 段の鎖が 9 秒で終わり、1,023 段のリングは 2.6 秒で止まる。遅延つきネットの release の値が網の内外で違うのは計画のまま (V-125 と一緒に VCS で確かめる)。mirgen が守る 12 条件は T14b-2 に渡す | マネージャ |
| 2026-12-22 | M2-T14b-1 のレビュー | 承認 (blocker 0、major 0、minor 4)。乱数の値 12,134 設計・時刻付き 3,605 設計で不一致 0。minor は T14b-1-fix へ。幅の違う接続を通る強度 (MOS で 4 値の違いになる) は V-89/V-117 の確認項目に足す (T20b) | マネージャ |
| 2026-12-22 | M2-T16a | 取り込み。`%v`、`--delays`/`+mindelays` 等、`inout` の既定値の誤り (SM0035)、定数関数の遅延。m2a_strength_display・m2a_trireg_strength が動く。**`%v` の 1 側だけの範囲は強い方を先に書く (`631`、Icarus と同じ。旧 `361`)** に変更 (Q-8)。ベクタの区切りは空白のまま V-80 で確かめる (ivtest の multi_bit_strength は食い違いのまま)。m2a_strength_ambiguous の期待 10 行目は Icarus の値が残っていた誤り (`rnmos` 系の減衰、§28.14) なので直した。ivtest の always3.1.3A〜H・J は既存の `ICARUS:INFLOOP` と同じ理由なので既知の差に登録 (Skipped)。変数の添字の `%v` は strong と出る (計画どおり、要改善) | マネージャ |
| 2026-12-22 | M2-T11b のレビュー | 修正後承認 (blocker 0、major 1、minor 5)。独立に書いた計算と 60 万網で一致、参照モデルの共有部分も正しいと判断。**決定**: (1) ゲートを通る帰還 (両側が同じ値から保持に入る SRAM セル) が fifo で RT0002 → 同じ区切りの再実行が 64 回を超えた網だけ Active の先頭に入れる。(2) `Rail` の検査でゲートの強度も見る。(3) 総当たりの費用を作業量に足す。(4) 減衰の瞬間の余分な x を消す。(5) 共有で電荷が戻った trireg の減衰の起点は計画のまま V-84 に足す。(6) ベクタ 1 本に部分やゲートが N 個あると N² (12,288 個で 87〜207 ms/回) → 業務の設計で起こりうる形なので、**T11c を M2a の受け入れの前に行う** | マネージャ |
| 2026-12-22 | M2-T14b-2 | 取り込み。双方向スイッチが Verilog から動く。乱数の Verilog 65 万照合で参照モデルと不一致 0、予想 (Icarus の前に書いた pred) と 21 本全行一致。**設計集 87 本の `svsim_pending` が 0 になった** (Icarus と一致 59、既知の差 28)。CMOS インバータ 1 万段 0.31 秒、SRAM 64×64 0.86 秒。ivtest AsExpected 1277 / Unexpected 110 / Undetermined 382、sv-tests 210 / 0 / 818。ivtest の M2a 部分集合は 175/272 (64.3%)。残りの主な理由: インスタンス・ゲートの配列 30 (M2b)、specify・SDF (対象外) 約 25、INFLOOP 9、V-123 の Icarus 独自の受け入れ 11、`$countdrivers` 5、定数でない遅延 6、遅延付き tranif 3 → 受け入れ基準の 70% は、対象外を除いた分母で test-runner が判定する。**要確認**: `wire vdd=1; wire gnd=0;` で電源を書いた CMOS の鎖は、強さが同じ衝突で x が自分を保ち、2 段以上で x のまま (§4.9.1 の定義どおり。`supply` なら動く)。V-132 として VCS で確かめる。pr1833024 (スカラへのビット選択を誤りにしていない、§11.5.1) は T14b-1-fix で直す | マネージャ |
| 2026-12-22 | M2-T20b・T19a | 取り込み。VCS 確認集に V-122〜V-132 と V-84/V-87/V-89/V-90 の追加分 (85 項目、計 437)、優先組だけを流す `VCSCHK_ONLY=first`。**`NOT_RUN_M2A` を廃止して M2a の実行を全部有効にした** (SV の `ce119b` だけ `NOT_RUN`)。sv-sim で全項目 `MATCH`。test-plan v1.1。**決定**: Q-11 T11c の合格は「大きさ 4 倍で、鎖は 8 倍以内、独立な網は 2 倍以内」(TC79)、Q-12 M2a の受け入れ時に `svsim_pending` は 0 本 (達成済み)、Q-13 VC-2 の範囲は V-132 まで | マネージャ |
| 2026-12-22 | M2-T11b-fix | 取り込み。承認案からの変更 2 つを承認: (1) 先頭に入れる網も、再実行が 64 の倍数のときは末尾 (常に先頭だと、発振を止めるはずの他のプロセスが動けない)、(2) 総当たりの作業量は 1/8 に割り引く (割らないと発振しない網を誤って止めうる)。レビューの例は 23.3 → 0.75 秒。counter の命令数は +0.019%。**既知**: 片側 3 段の `not` で組んだラッチは、両側が同じ値から保持に入ると、スイッチが無くても `fifo` で RT0002 (同時に動く 0 遅延のゲートの既存の性質。本来の競合) | マネージャ |
| 2026-12-22 | M2-T14b-2・T16a のレビュー | 承認 (blocker 0、major 0、minor 1、nit 2)。独立に書いた Python の模型と 1 万設計、参照モデルとゲート・MOS 入りで 9.2 万設計 (約 303 万回)、不一致 0。minor (スカラの網 N 個の制御が 1 本のベクタだと 1 ビットの変化で全部の網を解き直す) は T11c に入れる。nit とゲート・MOS 入りの乱数の照合は T14b-1-fix へ | マネージャ |
| 2026-12-22 | M2-T14b-1-fix | 取り込み。暗黙のネットを連結・複製・選択の中に広げた (§6.10)。演算子の式の中 (`.r(!r)`) は **V-71 の暫定 (エラー) のまま** VCS の結果を待つ (Icarus は受理。広げると ivtest の pr1705027 が合格する)。スカラへの選択は SM0104。変数の添字の `%v` は警告 EL0409 (実際の強度を出すには svsim-mir の検証器と interp の変更が要る。M2b の後の候補)。終わらない定数関数の遅延は SM0110。ivtest 1278 / 109 / 382。**残り**: 同じ 1 ビットのネットに 1 万インスタンスから `force` すると実行に約 48 秒 (runtime の `override.rs`。まれな形なので M2b の T17/T22 で扱う) | マネージャ |
| 2026-12-22 | M2-T11c | 取り込み。ゲート・網の感度をビット単位に。`not` のベクタの鎖 4 万段 10.3 → 0.27 秒、スイッチの鎖 16.9 → 0.81 秒。TC79 合格 (鎖 4.2〜6.1 倍、独立 1.0〜1.14 倍)。設計集・ivtest・sv-tests の 4,491 ファイル × 4 順で出力の差 0。counter の命令数 +0.24%。**承認**: 0 遅延の競合があるとグリッチの回数が前の版と違うことがある (規格が順を決めない範囲。最終の値と決定性は同じ)。**連続代入にも同じ二次** (`assign y[i]=~v[i];` が N=12,288 で 2 ms/回、鎖は 4 倍で 10〜11 倍) → M2-T11d | マネージャ |
| 2026-12-22 | M2a の受け入れ | 60 項目中 59 合格、未実施 0。IV-1 (ivtest 70%) は分母で変わる: 元の分母 176/272 = 64.7%、M2b の機能 33・specify/SDF 25・INFLOOP 9 を外すと 176/205 = 85.9% (test-runner の独立の判断。`$countdrivers` と V-123 は外さない)。plan の U-2 は分母をユーザに再確認する前提なので、**承認まで M2a を完了にしない**。M2b の 33 件は M2b の受け入れで分母に戻す。ivtest の Unexpected 109 件に M2a の機能の誤りは無し。**M1 からの誤り 2 件をマネージャが再現**: `$display("%0d",$signed(8'hfe))` が 254、`` `define W 8 `` の `` `W'hff `` が 8 → M2-FIX1 で最優先に直す | マネージャ |
| 2026-12-22 | M2-T11c・T14b-1-fix・T11b-fix のレビュー | 3 つとも承認 (blocker 0、major 0、minor 1、nit 3)。読み手を全部起こす版との照合 23,700 設計 × 4 順で不一致 0。minor (以前からある): `wire [N-1:0] #1 y;` を強度付きのゲート N 個で駆動すると N² (12,000 個で 4 回の全反転に 4.6 秒) → T11e。trireg ありの Python の模型との不一致 10 設計は、変更前の版と出力が同じ。模型が途中の時刻の駆動を見ないためと見るが、1 件ずつは追っていない → T11e で確かめる | マネージャ |
| 2026-12-22 | M2-T11d | 取り込み。`assign y[i]=~v[i];` 12,288 個の 1 ビットの変化 2.0 ms → 約 1 µs、鎖 129 → 約 3 ms。乱数 2 万設計で「全部起こす」表と不一致 0。4,491 ファイル × 4 順の出力の差は `pr2901556` の shuffle だけ (同じ時刻の `$display` の分かれ方。最終の値は同じ)。counter の命令数 0.00%、フィールドで読む小さい RTL は +1〜2.3% (承認)。メモリ +4.7% (assign 10 万個)。**残り**: `always @*`・`@(v[i])` の待ち合わせの同じ二次 (12,288 個で 2〜8 ms) → T11f。`always @*` を狭めると本体の `$display` の回数が変わるので、V-133 で VCS を確かめるまで狭めない | マネージャ |
| 2026-12-22 | M2-FIX1 | 取り込み。(B1) `$display`・`$itor`・遅延・添字などの引数で `$signed`/`$unsigned` が効かない誤り。同じ原因で、親子で符号の違うポートと、定数式の `?:` の符号も直した。(B2) 大きさ・基数・桁が別トークンの数値 (`` `W'hff ``、`` `define H(a) 8'h a ``、`` 'h``v ``)。使えないトークンが残れば必ず SM0036。(B3) 条件が x の実数の `?:` は両辺が等しければその値。(B4) `{0{f(x)}}` のオペランドを 1 回評価。ivtest **1285 / 102 / 382**。TC11・TC52・TC53 の自動テストを追加。**決定 (B6)**: `$value$plusargs` は変換できない文字があれば変数を `'bx` にする (§21.6 (記憶)、ivtest pr2202706c と同じ)。V-74 の暫定も変える → T11e で直す | マネージャ |
| 2026-12-22 | M2-FIX1・T11d のレビュー | どちらも承認 (blocker 0、major 0、minor 1、nit 4)。独立に書いた Python の評価器と乱数の式 510 万件、数値リテラル 15 万個、感度 7,000 設計を照合。見つかった誤りは以前からの 1 件だけ: `**` の底の符号が文脈の符号にならない (底が -1・指数が負・式全体が符号なしのとき)。マネージャが直した。nit は既知の制限として記録: 実数の比較どうしの 1 ビットの 0 除算が x でなく 0、`always @*` の感度に min:typ:max の選ばれない式が入らない (警告は出る)、桁の途中の `?` だけのマクロはエラー | マネージャ |
| 2026-12-22 | M2-T11e | 取り込み。遅延付きネットの N² (予約の表・タップの走査・trireg の減衰の 3 か所) を解消: 強度付きの `not` 12,000 個 4.75 → 0.10 秒。`$value$plusargs` は変換できない文字で `'bx` (V-74 の暫定は `1 00000xff` に)。ivtest **1286 / 101 / 382**。4,491 ファイル × 3 順で、意図した `pr2202706c` 以外の差 0。trireg の模型との食い違い 10 件は、途中の駆動から手で導いた値が全部 sv-sim と一致 (模型の限界。sv-sim の誤り 0)。空の文字列を 0、整数の変換の先頭の `+` などは規格の本文で未確認 | マネージャ |
| 2026-12-23 | GPU 化 | 最初の目標は多数テストの同時実行。高速エンジンの小さな版を M5 の直後 (M5G) に前倒しする。PLAN §9.2 を新設し、M3 (`always_*` の種類を MIR に残す) と M5 (バックエンドに依存しない中間表現) に備えを追加 | ユーザ |

## M1 に持ち越す作業 (バックログ)
| 項目 | 由来 |
|---|---|
| コーパスのパス検査を OS 非依存に (`\` と `:` を常に拒否、Windows 形式のテスト 4 件)。空白だけの :files: に警告。結合パスの正規化 | 波5レビュー (T13b) |
| コーパス runner でファイルを開くときにシンボリックリンクで外に出ないか確認 | T13b |
| discover の厳格モード (解析エラーで終了コード 1、CI で 1028 件を検査) | T13 |
| should_fail の判定規則 (target 前段の Fail を AsExpected にする暫定規則) の見直し | T13 / plan §7.4 |
| Interner の文字列二重保持の解消、u32::MAX 予約の方針を index と揃える | 波5レビュー (T11) |
| アリーナのスナップショットに layout 識別子 (M4/M6 候補) | 波5レビュー (T11) |
| shift の one_pass テストに 2 値版を追加 | 波5レビュー (T14) |
| VCS 確認用 SV テスト集 (plan.md §11 の V-1〜V-18、test-plan 付録 A) を作成し、ユーザに業務環境の VCS で実行してもらう | U-7 |
| FileOrigin::Include の設計見直し、全角文字の表示幅 | T10 |
| リテラル幅 > MAX_WIDTH の診断 (警告/エラー) | T7 |
