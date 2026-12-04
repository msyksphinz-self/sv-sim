//! sv-sim のエラボレーション: インスタンス木、パラメータの確定、ポート、階層名、ドライバ表 (IEEE 1800-2023 §23、M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §4.5 を参照。中身は M1-T12 が書く。

#![forbid(unsafe_code)]

pub mod codes;

pub use svsim_mir::InstId;
