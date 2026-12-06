//! 命令と終端命令の実行、燃料 (plan.md §6.6、M1-T15a)。
//!
//! [`Interp`] はランタイムの [`Backend`] の実装 (リファレンス実装)。MIR のブロックを順に実行し
//! (別のバイトコードには変換しない)、中断点 (`Delay`/`WaitEvent`/`WaitStatic`/`Halt`) で
//! [`Suspend`] を返す。スレッドの状態はすべてアリーナ・フレーム・`SchedState` にあり、
//! `Interp` が持つのは作業領域だけ (plan.md §6.6)。
//!
//! # 実行の単位
//! - 1 回の [`Backend::run_proc`] は、スレッドの最上位の活性化の `resume` から次の中断点まで。
//!   Rust の再帰を使わない (R-7。ブロックを順にたどるループ)。
//! - 燃料 (plan.md §6.6): ブロックに入るたびに「命令の数 + 終端命令 1」を [`RtCtx::consume_fuel`] で使う。
//!   尽きたら `Suspend::Error(Fuel)`。同じ燃料なら同じブロックで止まる (決定的)。
//! - `Call`/`Return`/`Fork` と `run_func` は M1-T15b の担当で、ここでは「未実装」の `UN6001` を返す。
//!
//! # 値の受け渡し
//! オペランドはいったん作業領域 (`buf`) に読み込み (選択と配列の添字はこの時点で評価する)、演算は
//! [`crate::ops::eval_op`] が作業領域の上で行い、結果を書き込み先に書く。信号への書き込みは
//! [`RtCtx::store`] を通す (変化の検出と待ち合わせの起動)。システムタスク・関数の引数も作業領域に
//! コピーしてから渡す (ctx.rs の「借用の規則」、M1-T13 の決定)。作業領域は使い回すので、
//! 最初に十分な大きさになった後は実行時に確保しない (§2.6)。

use svsim_logic::{Logic, Scratch, words_for};
use svsim_mir::{
    BlockId, CaseKind, CodeRef, FuncId, InstId, InstLoc, MirDesign, MirScopeId, Operand, Place,
    Terminator, VType,
};
use svsim_runtime::{
    Backend, FrameRef, FuncOutcome, RtCtx, RuntimeError, Suspend, SysArgValue, SysOutcome,
    ThreadId, ValueMut, ValueRef,
};

use crate::codes;
use crate::ops::{self, Val};
use crate::place::{self, Act, SigWrite};

/// MIR のインタプリタ (plan.md §6.6)。ランタイムの [`Backend`] を実装する。
///
/// 持つのは作業領域だけで、実行の状態は持たない (同じ `Interp` を別のシミュレーションに使ってもよい)。
#[derive(Debug, Default)]
pub struct Interp {
    /// オペランドと結果の値を置く作業領域 (命令ごとに空にして使い回す)。
    pub(crate) buf: Vec<u64>,
    /// 読み込んだオペランドの列 (命令ごとに空にして使い回す)。
    pub(crate) vals: Vec<Val>,
    /// 0 のワード列 (2 値のオペランドを 4 値として読むときの bval)。伸びるだけ。
    pub(crate) zeros: Vec<u64>,
    /// 層 2 の乗除算・べき乗の作業領域。
    pub(crate) scratch: Scratch,
}

/// ブロックを実行した結果。
#[derive(Debug)]
pub(crate) enum Flow {
    /// 次のブロックへ。
    Goto(BlockId),
    /// 中断する。`resume` があれば再開ブロックとして書く。
    Suspend {
        /// 中断の理由。
        s: Suspend,
        /// 再開ブロック。
        resume: Option<BlockId>,
    },
    /// `Call`/`Return`/`Fork`: 活性化の列の操作が要る (呼び出し側が処理する。M1-T15b)。
    Control,
}

/// 「未実装」のエラー (M1-T15b で実装する機能)。
pub(crate) fn unimplemented(what: &str) -> RuntimeError {
    RuntimeError::Other {
        code: codes::UN6001,
        message: format!("interpreter: {what} is not implemented yet (M1-T15b)"),
    }
}

/// MIR の不整合のエラー (検証器を通った MIR では起きない)。
pub(crate) fn malformed(what: &str) -> RuntimeError {
    RuntimeError::Other {
        code: codes::RT1001,
        message: format!("interpreter: malformed MIR: {what}"),
    }
}

/// 本体のスコープ (`%m` 用。§21.2.1.6)。
fn code_scope(d: &MirDesign, code: CodeRef) -> MirScopeId {
    match code {
        CodeRef::Proc(p) => d.procs[p].scope,
        CodeRef::Func(f) => d.funcs[f].scope,
    }
}

/// `10^e` 倍する (溢れたら `u64::MAX`。`e < 0` なら割って四捨五入)。
fn scale_pow10(n: u64, e: i32) -> u64 {
    if n == 0 || e == 0 {
        return n;
    }
    if e > 0 {
        10u64
            .checked_pow(e as u32)
            .and_then(|m| n.checked_mul(m))
            .unwrap_or(u64::MAX)
    } else {
        match 10u64.checked_pow((-e) as u32) {
            Some(m) => n / m + u64::from(n % m >= m.div_ceil(2)),
            None => 0,
        }
    }
}

/// 遅延の値 (本体のスコープの時間の単位) を全体の精度の刻みに変える (§9.4.1、§3.14、§22.7、plan.md §6.1)。
///
/// - 整数: 単位 → 全体の精度の刻み。値は符号なしとして読む (負の遅延は大きな値。§9.4.1、未検証)。
///   64 ビットを超える値・溢れは `u64::MAX` (ランタイムが「起きない」として警告する。N-14)。
/// - X/Z を含む遅延は 0 [要VCS確認 V-31]。
/// - 実数: スコープの精度に四捨五入してから刻みに変える [要VCS確認 V-31]。負の値は 2 の補数の
///   64 ビットとして符号なしに読む (整数と同じく大きな値)。NaN は 0、+∞ は `u64::MAX`。
pub fn delay_ticks(d: &MirDesign, code: CodeRef, ins: &[u64], v: Val) -> u64 {
    let ts = d.specs[d.code_spec(code)].timescale;
    let g = i32::from(d.time_precision.0);
    let unit = i32::from(ts.unit.0);
    let prec = i32::from(ts.precision.0);
    match v.ty {
        VType::Int {
            width, four_state, ..
        } => {
            if width == 0 {
                return 0;
            }
            let nw = words_for(width);
            if four_state && ins[v.at + nw..v.at + 2 * nw].iter().any(|&b| b != 0) {
                return 0;
            }
            if ins[v.at + 1..v.at + nw].iter().any(|&w| w != 0) {
                return u64::MAX;
            }
            scale_pow10(ins[v.at], unit - g)
        }
        VType::Real => {
            let r = f64::from_bits(ins[v.at]);
            if r.is_nan() {
                return 0;
            }
            // f64::round はちょうど半分を 0 から遠い方へ丸める。
            let x = (r * 10f64.powi(unit - prec)).round();
            let n = if x < 0.0 {
                if x < i64::MIN as f64 {
                    u64::MAX
                } else {
                    (x as i64) as u64
                }
            } else if x >= u64::MAX as f64 {
                u64::MAX
            } else {
                x as u64
            };
            scale_pow10(n, prec - g)
        }
        _ => 0,
    }
}

/// 作業領域の値をシステムタスク・関数の引数にする。型が `Void` の値は「配列全体」等の値として渡せない
/// 引数で、`Empty` にする (M1-T15a の報告を参照)。
fn sys_arg<'a>(ins: &'a [u64], v: Val) -> SysArgValue<'a> {
    if v.ty == VType::Void {
        SysArgValue::Empty
    } else {
        SysArgValue::Value(ValueRef {
            ty: v.ty,
            words: &ins[v.at..v.at + v.words()],
        })
    }
}

/// 引数の列を作って `f` に渡す。16 個までは配列に置く (実行時に確保しない)。
fn with_sys_args<R>(ins: &[u64], vals: &[Val], f: impl FnOnce(&[SysArgValue<'_>]) -> R) -> R {
    const N: usize = 16;
    if vals.len() <= N {
        let mut arr = [SysArgValue::Empty; N];
        for (a, v) in arr.iter_mut().zip(vals) {
            *a = sys_arg(ins, *v);
        }
        f(&arr[..vals.len()])
    } else {
        let v: Vec<SysArgValue<'_>> = vals.iter().map(|v| sys_arg(ins, *v)).collect();
        f(&v)
    }
}

impl Interp {
    /// 作る。
    pub fn new() -> Self {
        Self::default()
    }

    /// `zeros` を `n` ワード以上にする。
    fn ensure_zeros(&mut self, n: usize) {
        if self.zeros.len() < n {
            self.zeros.resize(n, 0);
        }
    }

    /// オペランドを作業領域に読み込み、`vals` に足す。
    fn push_operand(&mut self, cx: &RtCtx<'_>, act: &Act, op: &Operand) -> Val {
        let v = place::load_operand(cx, act, op, &mut self.buf);
        self.vals.push(v);
        v
    }

    /// システムタスクの引数を 1 個読み込む。unpacked 配列全体 (`$readmemh` のメモリ等。
    /// `Sel.elem` が `None` の配列) は値として渡せないので `Void` の値にする (`Empty` で渡す)。
    fn push_sys_operand(&mut self, cx: &RtCtx<'_>, act: &Act, op: &Operand) {
        let d = cx.design();
        let whole_array = match op {
            Operand::Sig(sp) => {
                sp.sel.elem.is_none()
                    && d.signals[d.slot(act.inst, sp.slot).sig]
                        .storage
                        .array
                        .is_some()
            }
            Operand::Auto(ap) => {
                ap.sel.elem.is_none()
                    && place::body_up(d, act.code, ap.up)
                        .is_some_and(|b| b.autos[ap.id].array.is_some())
            }
            _ => false,
        };
        if whole_array {
            self.vals.push(Val {
                ty: VType::Void,
                at: self.buf.len(),
            });
        } else {
            self.push_operand(cx, act, op);
        }
    }

    /// ブロック `b` の命令を順に実行し、終端命令を評価する。
    pub(crate) fn exec_block(
        &mut self,
        cx: &mut RtCtx<'_>,
        act: &Act,
        b: BlockId,
    ) -> Result<Flow, RuntimeError> {
        let n = cx.design().body(act.code).blocks[b].insts.len();
        cx.consume_fuel(n as u64 + 1)?;
        for i in 0..n {
            if let Some(s) = self.exec_inst(cx, act, b, i)? {
                return Ok(Flow::Suspend { s, resume: None });
            }
        }
        Ok(self.exec_term(cx, act, b))
    }

    /// 命令を 1 つ実行する。`$finish`/`$stop` なら `Some`。
    fn exec_inst(
        &mut self,
        cx: &mut RtCtx<'_>,
        act: &Act,
        b: BlockId,
        i: usize,
    ) -> Result<Option<Suspend>, RuntimeError> {
        use svsim_mir::Inst;
        // 命令は Vec を持たないので複製は安い (RtCtx の可変の借用と分けるため)。
        let inst = cx.design().body(act.code).blocks[b].insts[i].clone();
        self.buf.clear();
        self.vals.clear();
        match inst {
            Inst::Op { dst, op, args, ty } => {
                {
                    let body = cx.design().body(act.code);
                    for o in args.as_slice(&body.args) {
                        let v = place::load_operand(cx, act, o, &mut self.buf);
                        self.vals.push(v);
                    }
                }
                self.ensure_zeros(ops::zeros_needed(&self.vals));
                let res = place::alloc_val(&mut self.buf, ty);
                {
                    let (ins, out) = self.buf.split_at_mut(res.at);
                    ops::eval_op(op, &self.vals, ins, &self.zeros, ty, out, &mut self.scratch);
                }
                place::write_place(cx, act, &dst, res, &mut self.buf)?;
            }
            Inst::Store { dst, src, .. } => {
                // §10.4.1 ブロッキング代入。
                let v = self.push_operand(cx, act, &src);
                place::write_sig(cx, act, &dst, v, &mut self.buf, SigWrite::Store)?;
            }
            Inst::ScheduleNba { dst, src, delay } => {
                // §10.4.2: 値と dst の添字はこの時点で評価する (R-27)。代入内遅延は §9.4.5。
                let v = self.push_operand(cx, act, &src);
                let ticks = match delay {
                    Some(dl) => {
                        let dv = self.push_operand(cx, act, &dl);
                        delay_ticks(cx.design(), act.code, &self.buf, dv)
                    }
                    None => 0,
                };
                place::write_sig(cx, act, &dst, v, &mut self.buf, SigWrite::Nba(ticks))?;
            }
            Inst::Trigger { ev } => {
                // §15.5.1。
                let sig = cx.slot(act.inst, ev).sig;
                cx.trigger(sig)?;
            }
            Inst::SysTask { id, fmt, args } => {
                {
                    let body = cx.design().body(act.code);
                    let ops = args
                        .get(&body.args)
                        .ok_or_else(|| malformed("SysTask argument range"))?;
                    for o in ops {
                        self.push_sys_operand(cx, act, o);
                    }
                }
                let scope = code_scope(cx.design(), act.code);
                let loc = InstLoc {
                    code: act.code,
                    block: b,
                    index: i as u32,
                };
                let (buf, vals) = (&self.buf, &self.vals);
                let out =
                    with_sys_args(buf, vals, |a| cx.sys_task(id, act.inst, scope, loc, fmt, a));
                match out {
                    SysOutcome::Continue => {}
                    SysOutcome::Finish { verbosity } => {
                        return Ok(Some(Suspend::Finish { verbosity }));
                    }
                    SysOutcome::Stop => return Ok(Some(Suspend::Stop)),
                    SysOutcome::Error(e) => return Err(e),
                }
            }
            Inst::SysFunc { id, dst, args } => {
                {
                    let body = cx.design().body(act.code);
                    let ops = args
                        .get(&body.args)
                        .ok_or_else(|| malformed("SysFunc argument range"))?;
                    for o in ops {
                        self.push_sys_operand(cx, act, o);
                    }
                }
                let ty = place_ty(cx, act, &dst);
                let res = place::alloc_val(&mut self.buf, ty);
                {
                    let (ins, out) = self.buf.split_at_mut(res.at);
                    let vals = &self.vals;
                    let inst_id = act.inst;
                    with_sys_args(ins, vals, |a| {
                        cx.sys_func(id, inst_id, a, ValueMut { ty, words: out })
                    })?;
                }
                place::write_place(cx, act, &dst, res, &mut self.buf)?;
            }
            Inst::Strobe { func } => cx.strobe(func, act.inst),
            Inst::Monitor { func } => cx.monitor(func, act.inst),
        }
        Ok(None)
    }

    /// 終端命令を評価する (`RtCtx` は読むだけ)。
    fn exec_term(&mut self, cx: &RtCtx<'_>, act: &Act, b: BlockId) -> Flow {
        self.buf.clear();
        self.vals.clear();
        let d = cx.design();
        let term = &d.body(act.code).blocks[b].term;
        match term {
            Terminator::Jump(t) => Flow::Goto(*t),
            Terminator::Branch {
                cond,
                then_,
                else_,
                unknown,
            } => {
                // §12.4: 0 は偽、X/Z は (unknown が無ければ) 偽。R-8 の unknown 枝。
                let v = place::load_operand(cx, act, cond, &mut self.buf);
                match ops::truth_of(&self.buf, &self.zeros, v) {
                    Logic::L1 => Flow::Goto(*then_),
                    Logic::L0 => Flow::Goto(*else_),
                    Logic::X | Logic::Z => Flow::Goto(unknown.unwrap_or(*else_)),
                }
            }
            Terminator::Switch {
                kind,
                sel,
                arms,
                default,
            } => Flow::Goto(self.switch(cx, act, *kind, sel, arms, *default)),
            Terminator::Delay { amount, resume } => {
                // §9.4.1。0 なら Inactive (R-14。ランタイムが決める)。
                let v = place::load_operand(cx, act, amount, &mut self.buf);
                let ticks = delay_ticks(d, act.code, &self.buf, v);
                Flow::Suspend {
                    s: Suspend::Delay { ticks },
                    resume: Some(*resume),
                }
            }
            Terminator::WaitEvent { sens, resume } => Flow::Suspend {
                // §9.4.2。登録はランタイムが最上位の活性化の inst で行う。
                s: Suspend::Wait { sens: *sens },
                resume: Some(*resume),
            },
            Terminator::WaitStatic => Flow::Suspend {
                s: Suspend::WaitStatic,
                resume: None,
            },
            Terminator::Halt => Flow::Suspend {
                s: Suspend::Done,
                resume: None,
            },
            Terminator::Call { .. } | Terminator::Return | Terminator::Fork { .. } => Flow::Control,
        }
    }

    /// `case`/`casez`/`casex` (§12.5): 腕の項目を上から順に比べ、最初に一致した腕へ。
    fn switch(
        &mut self,
        cx: &RtCtx<'_>,
        act: &Act,
        kind: CaseKind,
        sel: &Operand,
        arms: &[(Vec<Operand>, BlockId)],
        default: BlockId,
    ) -> BlockId {
        let s = place::load_operand(cx, act, sel, &mut self.buf);
        let mark = self.buf.len();
        for (items, target) in arms {
            for it in items {
                self.buf.truncate(mark);
                let v = place::load_operand(cx, act, it, &mut self.buf);
                self.ensure_zeros(words_for(s.width()).max(words_for(v.width())));
                if ops::case_match(kind, &self.buf, &self.zeros, s, v) {
                    return *target;
                }
            }
        }
        default
    }
}

/// 書き込み先の型 (選択があれば選択の型)。
fn place_ty(cx: &RtCtx<'_>, act: &Act, p: &Place) -> VType {
    let op = match *p {
        Place::Sig(sp) => Operand::Sig(sp),
        Place::Temp(t) => Operand::Temp(t),
        Place::Auto(ap) => Operand::Auto(ap),
    };
    place::operand_ty(cx, act, &op)
}

impl Backend for Interp {
    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend {
        let top = cx.top(th);
        let act = Act {
            code: top.code,
            inst: top.inst,
            frame: top.frame,
        };
        let mut b = top.resume;
        loop {
            match self.exec_block(cx, &act, b) {
                Ok(Flow::Goto(next)) => b = next,
                Ok(Flow::Suspend { s, resume }) => {
                    if let Some(r) = resume {
                        cx.set_resume(th, r);
                    }
                    return s;
                }
                Ok(Flow::Control) => return Suspend::Error(unimplemented("Call/Return/Fork")),
                Err(e) => return Suspend::Error(e),
            }
        }
    }

    fn run_func(
        &mut self,
        f: FuncId,
        inst: InstId,
        frame: FrameRef,
        cx: &mut RtCtx<'_>,
    ) -> Result<FuncOutcome, RuntimeError> {
        let _ = (f, inst, frame, cx);
        Err(unimplemented("run_func"))
    }
}
