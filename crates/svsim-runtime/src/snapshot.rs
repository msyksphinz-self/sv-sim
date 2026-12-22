//! スナップショットと復元 (plan.md §2.3, §6.2、M1-T13。M4 の土台)。
//!
//! シミュレーションの状態は `WordArena` (信号) + [`FrameArena`] (活性化のフレーム) + [`SchedState`]
//! (スレッド、キュー、待ち合わせ、`$monitor`、shuffle の乱数、燃料、M2 の遅延の予約と上書き) で全部で、どれも添字とワード列だけ
//! なので複製で取れる。VCD の書き出し状態は含まない (R-25)。backend は状態を持たない (plan.md §6.6)。

use svsim_common::ArenaSnapshot;

use crate::frame::FrameArena;
use crate::sched::SchedState;
use crate::sim::ContentHashes;

/// [`crate::Simulation::snapshot`] の結果。
#[derive(Clone, Debug)]
pub struct SimSnapshot {
    pub(crate) arena: ArenaSnapshot,
    pub(crate) frames: FrameArena,
    pub(crate) sched: SchedState,
}

impl SimSnapshot {
    /// 取った時点の内容ハッシュ ([`crate::Simulation::content_hashes`] と同じ定義)。
    pub fn content_hashes(&self) -> ContentHashes {
        ContentHashes {
            arena: self.arena.content_hash(),
            frames: self.frames.content_hash(),
            sched: self.sched.content_hash(),
        }
    }

    /// 取った時点の時刻。
    pub fn time(&self) -> crate::sched::SimTime {
        self.sched.now()
    }

    /// スケジューラの状態。
    pub fn sched(&self) -> &SchedState {
        &self.sched
    }
}
