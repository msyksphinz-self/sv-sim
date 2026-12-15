//! sv-sim の意味解析: HIR、名前解決、型検査 (`TExpr`)、幅・符号、定数評価 (M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §4.1〜§4.4 を参照。型 `VType` は svsim-mir のものを使う (Q-3)。

#![forbid(unsafe_code)]

pub mod codes;
pub mod consteval;
pub mod hir;
pub mod lower;
mod lower_m2;
pub mod resolve;
pub mod typeck;
pub mod types;

pub use svsim_mir::VType;
