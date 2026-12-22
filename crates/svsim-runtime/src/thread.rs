//! スレッドと活性化の列 (plan.md §6.3、M1-T13)。
//!
//! スレッドはプロセス本体 (時刻 0 に `proc_insts` の順に作る) と fork の子 ([`crate::RtCtx::spawn`]) で、
//! 待ち合わせ・キューの要素はすべて [`ThreadId`] (B-1)。スレッドの状態はすべて添字とワード列で、
//! `Clone` で複製できる (M4 のスナップショット)。

use svsim_common::define_index;
use svsim_mir::{BlockId, CodeRef, InstId, ProcId, ProcInstId, SignalId, Terminator};

use crate::codes;
use crate::ctx::{CtxMode, RtCtx, RuntimeError, ValueRef};
use crate::frame::FrameRef;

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

/// 切り離したスレッドを作る (まだどこにも予約しない)。automatic 変数は初期値。
fn new_detached(cx: &mut RtCtx<'_>, inst: InstId, proc: ProcId) -> Result<ThreadId, RuntimeError> {
    if cx.mode == CtxMode::Postponed {
        return Err(RuntimeError::Other {
            code: codes::RT0031,
            message: "starting a thread in the Postponed region is not allowed (4.4.2.9)".into(),
        });
    }
    let body = &cx.design.procs[proc].body;
    let frame = cx.frames.alloc(&body.frame, FrameRef::NONE)?;
    cx.frames.init_autos(frame, &body.autos);
    Ok(cx.sched.alloc_thread(Thread {
        stack: vec![Activation {
            code: CodeRef::Proc(proc),
            inst,
            frame,
            resume: body.entry,
            call_block: None,
        }],
        parent: None,
        join_pending: 0,
        registered: Vec::new(),
        permanent: false,
        proc_inst: None,
        detached: true,
    }))
}

/// 新しいスレッドを Active の末尾に入れる。初期化の最中は時刻 0 のスロットに予約する。
fn start(cx: &mut RtCtx<'_>, th: ThreadId) {
    if cx.mode == CtxMode::Init {
        cx.sched.schedule_thread_at(th, 0);
    } else {
        cx.sched.enqueue(th);
    }
}

/// [`RtCtx::spawn_detached`] の中身 (§9.4.5、M2 plan §5.3)。
///
/// `init` の `k` 番目を子の `k` 番目の automatic 変数に写す (2 値の変数には X/Z が 0 で入る。§6.11.2)。
/// 数・幅が合わない、または配列の変数なら `RT0030` (スレッドは作らない)。
pub(crate) fn spawn_detached(
    cx: &mut RtCtx<'_>,
    inst: InstId,
    proc: ProcId,
    init: &[ValueRef<'_>],
) -> Result<ThreadId, RuntimeError> {
    let autos = &cx.design.procs[proc].body.autos;
    let fits = init.len() <= autos.len()
        && autos.iter().zip(init).all(|(a, v)| {
            a.array.is_none()
                && (a.ty == v.ty || (a.ty.width().is_some() && a.ty.width() == v.ty.width()))
        });
    if !fits {
        return Err(RuntimeError::Other {
            code: codes::RT0030,
            message: format!(
                "malformed MIR: arguments of detached thread proc{} do not match its variables",
                proc.as_u32()
            ),
        });
    }
    let th = new_detached(cx, inst, proc)?;
    let frame = cx.sched.th(th).top().frame;
    for (a, v) in autos.iter().zip(init) {
        let dst = cx.frames.words_mut(frame, a.off, a.ty.storage_words());
        match (a.ty.is_four_state(), v.logic()) {
            // 4 値 → 2 値。
            (false, Some(_)) => {
                let (va, vb) = v.words.split_at(dst.len());
                for ((d, a), b) in dst.iter_mut().zip(va).zip(vb) {
                    *d = a & !b;
                }
            }
            // 同じ形か、2 値 → 4 値 (bval は 0)。
            _ => {
                let (d, rest) = dst.split_at_mut(v.words.len());
                d.copy_from_slice(v.words);
                rest.fill(0);
            }
        }
    }
    start(cx, th);
    Ok(th)
}

/// 切り離したスレッドを、最初の `WaitEvent` で待っている状態で起動する (`force`/`assign` の追従。
/// M2 plan §5.1)。
///
/// Active を経由しないので、起動した直後 (同じプロセスの次の文) の変化も見える。初期化の最中は変化事象が
/// 無い (R-26) ので、代わりに待ち合わせの次のブロックを時刻 0 に実行する (右辺を評価し直す)。
/// 本体の入口が `WaitEvent` だけのブロックでなければ、[`spawn_detached`] と同じく入口から実行する。
pub(crate) fn spawn_waiting(
    cx: &mut RtCtx<'_>,
    inst: InstId,
    proc: ProcId,
) -> Result<ThreadId, RuntimeError> {
    let th = new_detached(cx, inst, proc)?;
    let design = cx.design;
    let body = &design.procs[proc].body;
    let entry = &body.blocks[body.entry];
    let Terminator::WaitEvent { sens, resume } = entry.term else {
        start(cx, th);
        return Ok(th);
    };
    if !entry.insts.is_empty() {
        start(cx, th);
        return Ok(th);
    }
    cx.sched.th_mut(th).top_mut().resume = resume;
    if cx.mode == CtxMode::Init {
        start(cx, th);
    } else {
        for item in &design.sens[sens].items {
            let sig = design.slot(inst, item.slot).sig;
            cx.sched.register_wait(th, sig, item.edge);
        }
    }
    Ok(th)
}

/// [`RtCtx::kill_thread`] の中身 (M2 plan §5.2)。
///
/// - 終えるのは `th` と fork の子孫。切り離したスレッドは親を持たないので残る (m-10 (b))。
/// - Active・Inactive・未来のスロットの要素と待ち合わせは、`SchedState::finish_thread` が世代を進めることで
///   無効になる (m-11)。予約済みの NBA は文の効果として残る (plan §5.2、[要VCS確認 V-96])。
/// - `th` の親の `join_pending` は減る (0 になれば親が動き出す)。
/// - 実行中のスレッドはフレームを使っているので、その場では終えずに印だけを付ける
///   ([`RtCtx::current_killed`])。backend が `Suspend::Done` を返したときに終わる。
/// - 生きていない `th` には何もしない。
pub(crate) fn kill_thread(cx: &mut RtCtx<'_>, th: ThreadId) -> Result<(), RuntimeError> {
    let sched = &mut *cx.sched;
    if sched.thread(th).is_none() {
        return Ok(());
    }
    // 再帰でなく作業リストで子孫を集める (R-7)。
    let mut victims = vec![th];
    let mut next = 0;
    while let Some(&p) = victims.get(next) {
        next += 1;
        // 子のいないスレッド (`join_pending` = 0) では表を見ない。
        if sched.th(p).join_pending > 0 {
            victims.extend(
                sched
                    .threads
                    .iter_enumerated()
                    .filter(|(_, t)| t.as_ref().is_some_and(|t| t.parent == Some(p)))
                    .map(|(c, _)| c),
            );
        }
    }
    // 子孫の親も一緒に終わるので、起こさないように先に切り離す。
    for &v in &victims[1..] {
        sched.th_mut(v).parent = None;
    }
    for &v in &victims {
        sched.th_mut(v).join_pending = 0;
    }
    for &v in victims.iter().rev() {
        if v == sched.current {
            sched.doomed = v;
        } else {
            sched.finish_thread(v, cx.frames);
        }
    }
    Ok(())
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
