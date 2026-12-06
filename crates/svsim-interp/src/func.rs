//! `run_func` (plan.md §6.2・§6.6、B-2、M1-T15b)。
//!
//! 中断しない関数 (`$strobe`/`$monitor` の合成関数 `FuncKind::SysArgs` と、初期化子の
//! `InitAction::Run` の関数) を、runtime が確保したフレームの上で最後まで実行する。
//!
//! - 活性化は `Interp::func_stack` に積む (`SchedState` のスレッドの列は使わない・変えない。中断しないので
//!   スナップショットに入らない)。Rust の再帰は使わない (R-7)。
//! - 呼び出しの深さ (最下段の活性化を除く) の上限は [`Interp::max_func_call_depth`]
//!   (`run_proc` の `--max-call-depth` と同じ数え方。上限ちょうどまで許し、+1 で
//!   [`RuntimeError::CallDepth`]。STATUS M1-TP Q-7)。
//! - 本体のシステムタスクの `$finish`/`$stop` は [`FuncOutcome`] で返す (N-7)。
//! - 中断点 (`Delay`/`WaitEvent`/`WaitStatic`/`Fork`/`Halt`) に達したら MIR の不整合 (`RT1001`。
//!   検証器を通った MIR では関数の本体に中断点は無い)。
//! - 最下段のフレームは runtime が確保・解放する。呼び出し先のフレームは、途中で終わった (エラー・
//!   `$finish`) 場合も含めてここで全部返す。

use svsim_mir::{CodeRef, FuncId, InstId, Terminator};
use svsim_runtime::{Activation, FrameRef, FuncOutcome, RtCtx, RuntimeError, Suspend};

use crate::exec::{Flow, Interp, malformed};
use crate::place::Act;

impl Interp {
    /// [`Backend::run_func`](svsim_runtime::Backend::run_func) の本体。
    pub(crate) fn run_func_impl(
        &mut self,
        f: FuncId,
        inst: InstId,
        frame: FrameRef,
        cx: &mut RtCtx<'_>,
    ) -> Result<FuncOutcome, RuntimeError> {
        let d = cx.design();
        let fd = d
            .funcs
            .get(f)
            .ok_or_else(|| malformed("run_func of a function out of range"))?;
        // 入れ子に呼ばれても (起きないが) 自分の分だけを扱う。
        let base = self.func_stack.len();
        self.func_stack.push(Activation {
            code: CodeRef::Func(f),
            inst,
            frame,
            resume: fd.body.entry,
            call_block: None,
        });
        let r = self.func_loop(cx, base);
        // 呼び出し先のフレームを返す (最下段は runtime が返す)。
        while self.func_stack.len() > base + 1 {
            let a = self.func_stack.pop().expect("non-empty");
            cx.release_frame(a.frame);
        }
        self.func_stack.truncate(base);
        r
    }

    fn func_loop(&mut self, cx: &mut RtCtx<'_>, base: usize) -> Result<FuncOutcome, RuntimeError> {
        let top = self.func_stack.last().expect("base activation");
        let mut act = Act::from(top);
        let mut b = top.resume;
        loop {
            match self.exec_block(cx, &act, b)? {
                Flow::Goto(n) => b = n,
                Flow::Suspend { s, .. } => {
                    return match s {
                        Suspend::Finish { verbosity } => Ok(FuncOutcome::Finish { verbosity }),
                        Suspend::Stop => Ok(FuncOutcome::Stop),
                        Suspend::Error(e) => Err(e),
                        _ => Err(malformed("suspension point in a function run by run_func")),
                    };
                }
                Flow::Control => {
                    let d = cx.design();
                    match &d.body(act.code).blocks[b].term {
                        Terminator::Call { .. } => {
                            let callee = self.enter_call(cx, &act, b)?;
                            // 深さ = 最下段を除いた活性化の数 (Thread::call_depth と同じ数え方)。
                            let depth = self.func_stack.len() - base;
                            if depth > self.max_func_call_depth as usize {
                                cx.release_frame(callee.frame);
                                return Err(RuntimeError::CallDepth {
                                    limit: self.max_func_call_depth,
                                });
                            }
                            if let Some(t) = self.func_stack.last_mut() {
                                t.resume = b;
                            }
                            act = Act::from(&callee);
                            b = callee.resume;
                            self.func_stack.push(callee);
                        }
                        Terminator::Return => {
                            if self.func_stack.len() == base + 1 {
                                return Ok(FuncOutcome::Done);
                            }
                            let callee = self.func_stack.pop().expect("callee");
                            let caller = Act::from(self.func_stack.last().expect("caller"));
                            b = self.leave_call(cx, &callee, &caller)?;
                            act = caller;
                        }
                        _ => return Err(malformed("Fork in a function run by run_func")),
                    }
                }
            }
        }
    }
}
