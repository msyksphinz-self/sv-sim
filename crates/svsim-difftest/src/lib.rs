//! 差分テストの補助: 設計集の列挙、`meta.toml`、外部ツールの実行、正規化、VCD の比較 (M1a、M1-T9a)。
//!
//! 設計は `docs/milestones/M1/plan.md` §9 を参照。sv-sim の crate には依存しない (plan.md §2.1)。
//!
//! - [`meta`]: 設計ごとの `meta.toml`。
//! - [`designs`]: 設計集 (`tests/designs/<name>/`) の列挙と期待出力の読み込み。
//! - [`normalize`]: 標準出力の正規化と行ごとの比較 (§9.3)。
//! - [`vcd`]: VCD の解析と比較 (§9.3)。
//! - [`order`]: `--sched-order` を変えた実行どうしの比較 (§6.5 規則 7、Q-11)。
//! - [`tool`]: 外部ツールの実行 (制限時間付き)。
//! - [`icarus`]: Icarus で期待出力を作る (`scripts/difftest/gen-icarus.sh`、CI の `icarus-golden`・
//!   `icarus-designs`)。
//!
//! sv-sim との差分テスト本体 (`svsim-cli/tests/diff_designs.rs`) は M1-T19 が書き、この crate の
//! [`designs::discover`]、[`designs::Design::expected`]、[`normalize::normalize_output`]、
//! [`normalize::compare_lines`]、[`vcd::parse_vcd`]、[`vcd::compare_vcd`]、[`order::compare_orders`] を使う。

#![forbid(unsafe_code)]

pub mod designs;
pub mod icarus;
pub mod meta;
pub mod normalize;
pub mod order;
pub mod tool;
pub mod vcd;

#[cfg(test)]
pub(crate) mod testutil;
