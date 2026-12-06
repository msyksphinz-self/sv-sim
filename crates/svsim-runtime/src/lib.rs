//! sv-sim のランタイム: スケジューラ、スレッド、フレーム、待ち合わせ、NBA、システムタスクの実行、表示、VCD (M1b)。
//!
//! 設計は `docs/milestones/M1/plan.md` §6 を参照。MIR の命令の意味は知らず、`Backend` トレイトを
//! svsim-interp (と M5 の JIT) が実装する。
//!
//! - [`ctx`] — [`Backend`]、[`Suspend`]、[`RtCtx`]、値のビュー ([`ValueRef`] 等)、[`RuntimeError`] (§6.2)
//! - [`sched`] — [`SchedState`]、[`SimTime`]、[`SchedOrder`] (§6.3, §6.5)
//! - [`thread`] — [`ThreadId`]、[`Thread`]、[`Activation`] (§6.3)
//! - [`frame`] — [`FrameArena`]、[`FrameRef`] (§5.4)
//! - [`wait`] — [`WaitList`] (§6.3、R-2)
//! - [`sim`] — [`Simulation`]、[`SimOptions`]、[`SimResult`] (§6.2)
//! - [`snapshot`] — [`SimSnapshot`]
//! - [`output`] — [`OutputSink`]
//! - [`systask`] — システムタスクの実行 (M1-T16)
//! - [`vcd`] — VCD (M1-T17。変化の記録のフックは M1-T13)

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

pub use ctx::{
    Backend, CtxMode, FuncOutcome, ResolvedPlace, RtCtx, RuntimeError, Suspend, SysArgValue,
    SysOut, SysOutcome, ValueMut, ValueRef,
};
pub use frame::{FrameArena, FrameError, FrameRef};
pub use output::{MemorySink, OutputSink, RtDiag, StdSink};
pub use sched::{
    MonitorState, NbaUpdate, ParseSchedOrderError, Region, SchedOrder, SchedState, SimTime,
    TimeSlot,
};
pub use sim::{ContentHashes, ExitReason, SimOptions, SimResult, Simulation};
pub use snapshot::SimSnapshot;
pub use thread::{Activation, Thread, ThreadId};
pub use wait::{WaitEntry, WaitList};
