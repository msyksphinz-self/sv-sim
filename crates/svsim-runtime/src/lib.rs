//! sv-sim のランタイム: スケジューラ、スレッド、フレーム、待ち合わせ、NBA、システムタスクの実行、表示、VCD (M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §6 を参照。MIR の命令の意味は知らず、`Backend` トレイトを
//! svsim-interp (と M5 の JIT) が実装する。

#![forbid(unsafe_code)]

pub mod codes;
pub mod ctx;
pub mod frame;
pub mod output;
pub mod sched;
pub mod sim;
pub mod snapshot;
pub mod systask;
pub mod thread;
pub mod vcd;
pub mod wait;
