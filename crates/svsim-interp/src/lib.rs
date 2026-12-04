//! sv-sim の MIR インタプリタ (ランタイムの `Backend` の実装。リファレンス実装。M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §6.6 を参照。Rust の再帰を使わない (R-7)。

#![forbid(unsafe_code)]

pub mod call;
pub mod codes;
pub mod exec;
pub mod fork;
pub mod func;
pub mod ops;
pub mod place;
