//! スレッドと活性化の列 (plan.md §6.3、M1-T13)。
//!
//! スレッドはプロセス本体 (時刻 0 に `proc_insts` の順に作る) と fork の子 ([`crate::RtCtx::spawn`]) で、
//! 待ち合わせ・キューの要素はすべて [`ThreadId`] (B-1)。スレッドの状態はすべて添字とワード列で、
//! `Clone` で複製できる (M4 のスナップショット)。

use svsim_common::define_index;
use svsim_mir::{BlockId, CodeRef, InstId, ProcId, ProcInstId, SignalId};

use crate::ctx::{RtCtx, RuntimeError, ValueRef};
use crate::frame::FrameRef;
use crate::net::not_implemented;

define_index! {
    /// スレッドの ID。`Done` で返した ID は LIFO で再利用する (決定的。plan.md §6.3)。
    pub struct ThreadId;
}

impl ThreadId {
    /// 「スレッド無し」の番兵 (`u32::MAX`)。Postponed・初期化の最中の [`crate::RtCtx::current`] が返す。
    pub const NONE: ThreadId = ThreadId::from_u32(u32::MAX);
}

/// 活性化 (プロセス本体、fork の子、サブルーチンの呼び出し 1 回。plan.md §6.3、B-1)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Activation {
    /// 実行中の本体。
    pub code: CodeRef,
    /// インスタンス (本体の中の局所番号を実体に変える)。
    pub inst: InstId,
    /// この活性化のフレーム。
    pub frame: FrameRef,
    /// 再開するブロック (中断したら backend が [`crate::RtCtx::set_resume`] で書く)。
    pub resume: BlockId,
    /// 呼び出し側の `Call` 終端を持つブロック (戻るときに ret/outs/next を引く)。最下段は `None`。
    pub call_block: Option<BlockId>,
}

/// スレッド (plan.md §6.3)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Thread {
    /// 活性化の列。`[0]` はプロセス本体か fork の子、以降はサブルーチンの呼び出し。
    pub stack: Vec<Activation>,
    /// fork の子なら親。
    pub parent: Option<ThreadId>,
    /// `Fork` で起動して、まだ終わっていない子の数。
    pub join_pending: u32,
    /// 今の待ち合わせで登録した信号 (R-2)。世代は [`ThreadId`] の枠ごとに持つ (N-1)。
    pub registered: Vec<SignalId>,
    /// プロセス本体のスレッドで、終わらないもの (`always`、連続代入、ポート接続)。
    pub permanent: bool,
    /// プロセス本体のスレッドならその実体 (`Done` で `proc_threads` を `None` にするため。N-6)。
    pub proc_inst: Option<ProcInstId>,
    /// 切り離したスレッド ([`crate::RtCtx::spawn_detached`]) か。親を持たず、`disable` では終わらない
    /// (M2 plan §5.2、§5.3)。
    pub detached: bool,
}

/// [`RtCtx::spawn_detached`] の中身。**M2-T10 はシグネチャだけを確定させた。中身は M2-T12。**
///
/// `Thread { parent: None, detached: true, .. }` を作り、`init` を子の automatic 変数の先頭から順にコピーして、
/// `SchedState::enqueue` で Active の末尾に入れる。
pub(crate) fn spawn_detached(
    _cx: &mut RtCtx<'_>,
    _inst: InstId,
    _proc: ProcId,
    _init: &[ValueRef<'_>],
) -> Result<ThreadId, RuntimeError> {
    Err(not_implemented("detached threads (M2-T12)"))
}

/// [`RtCtx::kill_thread`] の中身。**M2-T10 はシグネチャだけを確定させた。中身は M2-T12。**
///
/// Active・Inactive・未来のスロットの要素と待ち合わせは、`SchedState::finish_thread` が世代を進めることで
/// 無効になる (m-11。要素を探して消さなくてよい)。
pub(crate) fn kill_thread(_cx: &mut RtCtx<'_>, _th: ThreadId) -> Result<(), RuntimeError> {
    Err(not_implemented("killing threads (M2-T12)"))
}

impl Thread {
    /// 最上位の活性化。
    ///
    /// # Panics
    /// 活性化の列が空のとき (起きない。スレッドは必ず最下段の活性化を持つ)。
    pub fn top(&self) -> &Activation {
        self.stack
            .last()
            .expect("Thread::top: empty activation stack")
    }

    /// 最上位の活性化 (可変)。
    ///
    /// # Panics
    /// [`top`](Self::top) と同じ。
    pub fn top_mut(&mut self) -> &mut Activation {
        self.stack
            .last_mut()
            .expect("Thread::top_mut: empty activation stack")
    }

    /// サブルーチンの呼び出しの深さ (最下段のプロセス本体・fork の子を数えない)。
    /// `--max-call-depth` はこの値の上限 (上限ちょうどまで許す。Q-7)。
    pub fn call_depth(&self) -> usize {
        self.stack.len().saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::Idx;
    use svsim_mir::ProcId;

    #[test]
    fn call_depth_excludes_base() {
        let act = Activation {
            code: CodeRef::Proc(ProcId::new(0)),
            inst: InstId::new(0),
            frame: FrameRef::NONE,
            resume: BlockId::new(0),
            call_block: None,
        };
        let mut t = Thread {
            stack: vec![act.clone()],
            parent: None,
            join_pending: 0,
            registered: vec![],
            permanent: false,
            proc_inst: None,
            detached: false,
        };
        assert_eq!(t.call_depth(), 0);
        t.stack.push(act);
        assert_eq!(t.call_depth(), 1);
        assert_eq!(ThreadId::NONE.as_u32(), u32::MAX);
    }
}
