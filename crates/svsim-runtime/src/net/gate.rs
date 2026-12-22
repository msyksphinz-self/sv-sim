//! ゲートの評価 (IEEE 1800-2023 §28.3〜§28.7、§28.9 (記憶)、`docs/milestones/M2/plan.md` §4.10)。
//!
//! **M2-T10 は入口のシグネチャだけを確定させた。中身は M2-T11 が書く** (plan M2 §13.2)。
//!
//! # T11 が使う部品 (T10)
//! - 入力: `RtCtx::strength_of` (強度付き。MOS のデータ)、その `to_logic` か
//!   `super::read_logic` (4 値)。
//! - 出力: `GateOut::Slot(k)` の枠は `super::drive_slot_strength` (`SlotFormat::Strength`)、`GateOut::Direct`
//!   と `SlotFormat::Value4` の枠は `RtCtx::store` (`super::bit_place` で場所を作る)。
//! - 遅延: `super::delay::schedule_gate` (慣性。真が返ったらその場で `commit` する)。
//! - 起動・二重に入れない旗・再実行の上限・時刻 0 の評価は `sched.rs`/`sim.rs` が済ませている。

use svsim_logic::strength::SVal;
use svsim_mir::GateId;

use super::not_implemented;
use crate::ctx::{RtCtx, RuntimeError};

/// ゲート `g` を評価する (`ActiveItem::Gate`): 入力を読んで出力を求め、遅延が無ければ [`commit`]、
/// あれば予約する。
pub(crate) fn eval(_cx: &mut RtCtx<'_>, g: GateId) -> Result<(), RuntimeError> {
    Err(not_implemented(&format!(
        "evaluation of gate#{} (M2-T11)",
        g.as_u32()
    )))
}

/// ゲート `g` の出力 (全部の出力の端子) に値 `v` を書く。遅延の予約の時刻が来たときに `net::delay` も呼ぶ。
pub(crate) fn commit(_cx: &mut RtCtx<'_>, g: GateId, _v: SVal) -> Result<(), RuntimeError> {
    Err(not_implemented(&format!(
        "output of gate#{} (M2-T11)",
        g.as_u32()
    )))
}
