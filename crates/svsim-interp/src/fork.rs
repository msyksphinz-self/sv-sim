//! `Fork` の実行 (IEEE 1800-2023 §9.3.2、plan.md §5.4・§6.5 規則 6、M1-T15b)。
//!
//! `Fork { children, join }` は子 ([`ProcKind::ForkChild`](svsim_mir::ProcKind::ForkChild)) をソースの順に
//! [`RtCtx::spawn`] で起動し (子の順 = Active の末尾に入る順)、親は `resume = join` で
//! [`Suspend::Join`] を返して中断する。子が全部 `Done` になったら runtime が親を Active に戻す
//! (`fork ... join`。M1 は `join` だけ)。
//!
//! 子のフレームは `env = 親の活性化のフレーム` で確保され (runtime が親のフレームを retain する)、
//! 子は親 (とさらに外側) の automatic 変数を `AutoPlace { up: 1.. }` で読み書きできる (Q-2 マネージャ決定)。
//! 子のインスタンスは親と同じ (子の本体は親と同じ特殊化)。

use svsim_mir::{BlockId, ProcId};
use svsim_runtime::{RtCtx, RuntimeError, Suspend, ThreadId};

use crate::exec::Interp;
use crate::place::Act;

impl Interp {
    /// スレッド `th` (最上位の活性化 `act`) の `Fork` を実行する: 子を起動し、再開ブロックを `join` にする。
    /// 返すのは [`Suspend::Join`] (子が 0 個でも。その場合 runtime がすぐに Active へ戻す。N-6)。
    pub(crate) fn exec_fork(
        &mut self,
        cx: &mut RtCtx<'_>,
        th: ThreadId,
        act: &Act,
        children: &[ProcId],
        join: BlockId,
    ) -> Result<Suspend, RuntimeError> {
        // 再開ブロックを先に書く (spawn は親の活性化の列を変えない)。
        cx.set_resume(th, join);
        for &c in children {
            cx.spawn(th, c, act.inst, act.frame)?;
        }
        Ok(Suspend::Join)
    }
}
