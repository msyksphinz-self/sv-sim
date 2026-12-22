# 設計集 (`tests/designs/`)

sv-sim と Icarus Verilog の差分テスト用の設計集 (docs/milestones/M1/plan.md §9.2)。
Icarus の期待出力の作り方・CI のジョブは `scripts/difftest/README.md`、比較の規則の詳細は
`crates/svsim-difftest` の doc を参照。sv-sim 側の差分テストは
`cargo test -p svsim-cli --test diff_designs -- --nocapture` (Icarus 不要)。

## 1. ディレクトリの中身

```
tests/designs/<name>/
  top.v (と他の .v)      設計とテストベンチ
  meta.toml              設定 (キーは crates/svsim-difftest/src/meta.rs の doc)
  expected.icarus.txt    Icarus 12 の vvp の標準出力そのまま (CI の icarus-golden が作り直して照合する)
  expected.vcd.icarus    VCD を比べる設計 (meta.toml の vcd) だけ
  expected.svsim.txt     known_diff がある設計だけ (§2)
```

`meta.toml` の検査は `cargo run -q -p svsim-difftest -- list` で手元でもできる (CI の `icarus-golden` も
同じ検査を通るので、`meta.toml` の誤りは CI を落とす)。

## 2. 既知の差 (`known_diff`)

Icarus と sv-sim の出力が違い、その差が説明できるものは `meta.toml` に書く。

```toml
known_diff = ["V-7"]                 # 差の ID (1 個以上。重複不可)
known_diff_reason = "..."            # 必須。差の中身と理由 (どちらがどう出すか)
svsim_exit_code = 3                  # 任意。fifo で実行した sv-sim の終了コード (§2.3)
order_dependent = true               # 任意。実行順で出力が変わることを許す (§2.4)
order_dependent_reason = "..."       # order_dependent = true のとき必須
```

### 2.1 ID の形 (M1-T26 のマネージャ決定)

| 形 | 意味 | 例 |
|---|---|---|
| `V-<番号>` | VCS 確認リスト (plan.md §12) の項目。VCS の挙動で決着する差。番号は 1 以上 (表は固定しない) | `V-7`、`V-8`、`V-57` |
| `PLAN:<節>` | 計画の決定による差 (sv-sim は計画どおり、Icarus は別の解釈) | `PLAN:5.4` |
| `ICARUS:<種類>` | Icarus 側の未対応・誤りで、Icarus の出力が期待値として使えない | `ICARUS:SORRY` |

これ以外の形 (`plan §5.4`、`Icarus SORRY`、`V-08` など) は `meta.toml` の誤り。

### 2.2 `expected.svsim.txt`

- `known_diff` のある設計は、sv-sim の出力を `expected.icarus.txt` ではなく `expected.svsim.txt` と比べる
  (`expected.icarus.txt` は Icarus の生の出力としてそのまま残し、`icarus-golden` が照合し続ける)。
- 中身は、release ビルドの sv-sim で、設計を写したディレクトリの中で
  `svsim run -top <top> [+define+..] <files> [plusargs] --sched-order=fifo` を実行した**標準出力そのまま**
  (標準エラーは含めない。比べるときは Icarus と同じ正規化をする)。出力が空なら空のファイル。
- 作ったら、`expected.icarus.txt` との差が `known_diff_reason` で説明できる差だけであることを目で確かめる。
- sv-sim の出力が `expected.icarus.txt` と一致するようになったら、差分テストが失敗して知らせる
  (`known_diff` と `expected.svsim.txt` を消す)。V-ID が VCS で決着したときも同じく見直す。

### 2.3 終了コード

- Icarus との比較では終了コードを比べない (plan.md §9.3。`vvp -n` と sv-sim で意味が違う)。
- `known_diff` の設計で `svsim_exit_code` を書いた場合だけ、fifo の実行の sv-sim の終了コードを比べる。
  実行時エラーで終わる設計 (標準出力が空や途中までになる) は、出力だけでは検査が弱いので書く
  (例: 何も出力せずに実行時エラーで終わる設計の場合)。
- panic と制限時間切れは、どの設計・どの実行順でも失敗。

### 2.4 実行順の依存 (`order_dependent`)

- 差分テストは各設計を `--sched-order=fifo`、`reverse`、`shuffle:<seed>` (seed 1, 2, 3, 0xdeadbeef) で実行し、
  出力が違えば競合の疑いとして失敗にする (plan.md §6.5 規則 7)。
- 設計側の競合だと切り分け済みで、すぐに直せないものだけ `order_dependent = true` と理由を書く。
  `known_diff` も必須 (fifo の出力が `expected.svsim.txt`)。
- その場合も、各実行順の出力は `expected.svsim.txt` か `expected.icarus.txt` のどちらかと一致しなければ
  ならない。全実行順で同じになったら失敗して知らせる (印を消す)。
- 設計の競合は本来は設計を直す (plan.md §9.2「競合の禁止」)。直したら Icarus の期待出力を作り直す。

### 2.5 登録済みの既知の差

| 設計 | ID | 差 |
|---|---|---|
| `b1_static_task_repeat` | `PLAN:5.4` | static タスクの代入内遅延の右辺の値を呼び出しごとに持つ (時刻 8 の `sres`: Icarus 202、sv-sim 101) |
| `display_formats` | `V-7` | `%2h`/`%3b` で N が自動の幅より小さい: sv-sim は N 桁、Icarus は自動の幅 |
| `sformat_swrite` | `V-7` | `%5o` で N が自動の幅より大きい: sv-sim は 0 で埋める、Icarus は空白で埋める |
| `monitor_strobe` | `ICARUS:SORRY` | Icarus が式を引数にした `$monitor`/`$strobe` に未対応 (期待出力が SORRY 行だけ) |
| `m2a_trireg_hold` | `ICARUS:TRIREG` | Icarus 12 が `trireg` に未対応 (Icarus の期待出力なし) |
| `m2a_trireg_strength` | `ICARUS:TRIREG`、`V-84`、`V-80` | 同上。曖昧な駆動の `26X` は V-84/V-80 の暫定 |
| `m2a_net_delay` | `ICARUS:NET_DELAY`、`V-100` | Icarus 12 がネットの遅延に未対応 (期待出力なし) |
| `m2a_force_partial_follow` | `ICARUS:FORCE_PARTSEL`、`V-92`、`V-93` | Icarus 12 が信号を右辺にした部分選択への force に未対応 (期待出力なし) |
| `m2a_override_concat_follow` | `ICARUS:CRASH`、`V-93` | 連結の左辺 + 信号の右辺の force/assign で Icarus 12 が異常終了 (期待出力なし) |
| `m2a_force_release` | `ICARUS:FORCE_RHS_EXPR` | Icarus は式を右辺にした force を 1 回しか評価しない (時刻 16 の `w`: Icarus 1、sv-sim 0) |
| `m2a_strength_display` | `ICARUS:NOTIF_STRENGTH` | 制御 x の `notif1` の `%v`: Icarus `StX`、Table 28-5 と sv-sim は `StL`/`StH` |
| `m2a_inertial_delay` | `V-99` | x を含む値へのベクタの遅延: Icarus は fall (133)、sv-sim は rise (132) |
| `m2a_strength_ambiguous` | `V-80`、`V-114`、`ICARUS:RMOS_STRENGTH` | StL + Pu0 + WeH: Icarus `63X` (値 x)、sv-sim `650` (値 0)。ベクタの `%v` の区切り。`rnmos`/`rpmos`/`rcmos` の強度を Icarus が下げない (§28.14) |
| `m2a_switch_inv_chain` | `ICARUS:SWITCH_STALE_CTL`、`V-128` | Icarus は、制御が同じ網のスカラの節点のとき 1 段前の値を使うと見られる |
| `m2a_switch_cross_scalar`、`m2a_switch_sr_latch`、`m2a_switch_osc_inv_scalar`、`m2a_switch_osc_nand_scalar`、`m2a_switch_osc_sram` | `ICARUS:SWITCH_STALE_CTL` | 同上 (cross_scalar はベクタで書いた cross_vector が Icarus とも一致。ほかは推定) |
| `m2a_switch_osc_inv_vector`、`m2a_switch_osc_nand_vector` | `ICARUS:SWITCH_LOOP` | Icarus が 0 遅延で止まらない (期待出力なし) |
| `m2a_switch_bitline`、`m2a_switch_tgate_latch` | `ICARUS:SWITCH_NOT_Z` | Icarus で `not` の出力が z になる (§28.4 では出ない。原因は未調査) |
| `m2a_switch_wired` | `ICARUS:SWITCH_WIRED`、`V-130` | Icarus は網の中の `wand`/`wor` を区別しないと見られる |
| `m2a_switch_ctl_x` | `V-87` | 制御 x/z の c3: Icarus `65X`、sv-sim `650` |
| `m2a_switch_trireg_precharge` | `ICARUS:TRIREG`、`V-85` | Icarus 12 が `trireg` に未対応 (期待出力なし) |
| `m2a_switch_trireg_share` | `ICARUS:TRIREG`、`V-85`、`V-129` | 同上 |
| `m2a_wired_logic` | `V-82` | 強度の違うドライバの wand/wor: Icarus は強度を見ずに AND/OR、sv-sim は強い方が勝つ (時刻 25) |

`ICARUS:` の ID があり `expected.icarus.txt` が無い設計は、Icarus がコンパイルできなくても `icarus-golden` を失敗にしません。


## sv-sim の対応待ちの設計 (`svsim_pending`、2026-12-15)

`meta.toml` に `svsim_pending = "<マイルストーン>"` (例 `"M2a"`) を書いた設計は、sv-sim がまだ実行できない (未対応の診断で止まる) ものです。
差分テスト (`crates/svsim-cli/tests/diff_designs.rs`) は実行して `PENDING(<マイルストーン>)` と表示しますが、不一致を失敗にしません (panic と制限時間は失敗のまま)。
全実行順で期待出力と一致するようになったら、キーを消すよう失敗させます。M2-T7 の `m2a_*` 26 本がこれにあたります。
