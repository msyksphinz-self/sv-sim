//! スイッチ網の解法 (IEEE 1800-2023 §28.8、§28.13、§28.14 (記憶)、`docs/milestones/M2/plan.md` §4.9)。
//!
//! **M2-T10 は入口のシグネチャだけを確定させた。中身は M2-T11 が書く** (plan M2 §13.2)。
//!
//! # T11 が使う部品 (T10)
//! - 節点の自分のドライバの値 `own[n]`: `super::resolve::own_strength` (枠と暗黙のドライバの `comb`。
//!   trireg の電荷は入れない)。
//! - 電荷の値: `super::resolve::charge_of`、曖昧な駆動の規則: `super::resolve::trireg_value`。
//! - 制御: `super::read_logic`。
//! - 結果: `super::resolve::publish_strength` (ネットの遅延があれば予約、無ければ強度の面とメンバに書いて
//!   通知。R-2) と、減衰のある trireg は `super::delay::note_hold`。
//! - 網の要素を 2 回入れない旗・再実行の上限・時刻 0 の評価は `sched.rs`/`sim.rs` が済ませている。

use svsim_mir::CompId;

use super::not_implemented;
use crate::ctx::{CtxMode, RtCtx, RuntimeError};

/// 網 `c` を解いて、節点の単位に書く (`ActiveItem::Comp`)。
///
/// 初期化 (`cx.mode() == CtxMode::Init`、plan M2 §4.12 の 3) でも呼ばれる。そのときは枠・電荷・強度の面が
/// 初期値になっていて、書き込みは変化事象を起こさない (`write_signal` が判断する)。
pub(crate) fn solve(cx: &mut RtCtx<'_>, c: CompId) -> Result<(), RuntimeError> {
    if cx.mode() == CtxMode::Init {
        // スタブ: 時刻 0 の `ActiveItem::Comp` が必ずエラーにするので、初期化は素通しにする。
        return Ok(());
    }
    Err(not_implemented(&format!(
        "solving switch network#{} (M2-T11)",
        c.as_u32()
    )))
}
