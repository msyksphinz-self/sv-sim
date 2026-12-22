//! 命令と終端命令の実行、燃料 (plan.md §6.6、M1-T15a)。
//!
//! [`Interp`] はランタイムの [`Backend`] の実装 (リファレンス実装)。MIR のブロックを順に実行し
//! (別のバイトコードには変換しない)、中断点 (`Delay`/`WaitEvent`/`WaitStatic`/`Halt`) で
//! [`Suspend`] を返す。スレッドの状態はすべてアリーナ・フレーム・`SchedState` にあり、
//! `Interp` が持つのは作業領域だけ (plan.md §6.6)。
//!
//! # 実行の単位
//! - [`Interp`] が持つのは作業領域 (`buf` 等) と `run_func` の活性化の列 (`func_stack`) だけで、
//!   `func_stack` は 1 回の `run_func` の間だけ使う (戻るときに空に戻す)。
//! - 1 回の [`Backend::run_proc`] は、スレッドの最上位の活性化の `resume` から次の中断点まで。
//!   Rust の再帰を使わない (R-7。ブロックを順にたどるループ)。
//! - 燃料 (plan.md §6.6): ブロックに入るたびに「命令の数 + 終端命令 1」を [`RtCtx::consume_fuel`] で使う。
//!   尽きたら `Suspend::Error(Fuel)`。同じ燃料なら同じブロックで止まる (決定的)。
//! - `Call`/`Return` (M1-T15b、[`crate::call`]): `Call` は呼び出し先の活性化を [`RtCtx::push_call`] で
//!   積んで呼び出し先の entry に移り、`Return` は [`RtCtx::pop_call`] で降ろして呼び出し側の `next` に戻る。
//!   深さの上限 (`--max-call-depth`、[`RtCtx::max_call_depth`]) は、引数の評価・フレームの確保より前に
//!   [`RtCtx::call_depth`] で判定する (超えたら何も書かずに `CallDepth`)。`push_call` も同じ判定をする。
//! - `Fork` (M1-T15b、[`crate::fork`]): 子を `spawn` して `Suspend::Join`。
//! - [`Backend::run_func`] (M1-T15b、[`crate::func`]): 活性化を `func_stack` に積んで最後まで実行する。
//!
//! # 値の受け渡し
//! オペランドはいったん作業領域 (`buf`) に読み込み (選択と配列の添字はこの時点で評価する)、演算は
//! [`crate::ops::eval_op`] が作業領域の上で行い、結果を書き込み先に書く。信号への書き込みは
//! [`RtCtx::store`] を通す (変化の検出と待ち合わせの起動)。システムタスク・関数の引数も作業領域に
//! コピーしてから渡す (ctx.rs の「借用の規則」、M1-T13 の決定)。作業領域は使い回すので、
//! 最初に十分な大きさになった後は実行時に確保しない (§2.6)。例外: システムタスク・関数の引数が
//! 17 個以上、または書き戻しの引数が 2 個以上のときは引数の列を `Vec` に置く (表のタスクには無い)。
//!
//! # システムタスク・関数の引数 (M1-T23)
//! MIR の [`SysArg`] ごとに: `Val` は作業領域に読み込む (unpacked 配列全体は `Empty` で渡す)、`Str` は
//! MIR の `Body::strs` を直接指す、`Scope`/`Empty` はそのまま、`Mem` は信号の実体
//! ([`SysArgValue::Mem`])。`Out` (書き戻しの引数) は書き込み先の今の値を作業領域に読み (動的な添字は
//! この時点で評価する)、[`SysOut`] にして渡し、runtime が書いたもの (`written`) だけを呼び出しの後で
//! [`place::write_place`] で書き戻す (信号なら `Store` と同じ意味)。書き戻しは結果 (`dst`) より先。

use svsim_logic::{Logic, Scratch, words_for};
use svsim_mir::{
    BlockId, CaseKind, CodeRef, FuncId, InstId, InstLoc, MirDesign, MirScopeId, Operand, Place,
    SigPlace, SignalId, StrRange, SysArg, SysArgRange, Terminator, VType,
};
use svsim_runtime::systask::strength_arg;
use svsim_runtime::{
    Activation, Backend, FrameRef, FuncOutcome, ResolvedPlace, RtCtx, RuntimeError, Suspend,
    SysArgValue, SysOut, SysOutcome, ThreadId, ValueMut, ValueRef,
};

use crate::codes;
use crate::ops::{self, Val};
use crate::place::{self, Act, SigWrite};

/// MIR のインタプリタ (plan.md §6.6)。ランタイムの [`Backend`] を実装する。
///
/// 持つのは作業領域だけで、実行の状態は持たない (同じ `Interp` を別のシミュレーションに使ってもよい)。
/// `func_stack` は [`Backend::run_func`] の 1 回の呼び出しの間だけ使い、戻るときに空に戻す。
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
    /// システムタスク・関数の引数の列 (命令ごとに空にして使い回す。M1-T23)。
    pub(crate) sargs: Vec<ArgDesc>,
    /// 書き戻しの引数 (書き込み先と、作業領域の中の今の値。M1-T23)。
    pub(crate) souts: Vec<(Place, Val)>,
    /// `run_func` の活性化の列 (plan.md §6.6。容量は使い回す。M1-T15b)。
    pub(crate) func_stack: Vec<Activation>,
}

/// 作業領域に読み込んだシステムタスク・関数の引数 1 個 (M1-T23)。
#[derive(Clone, Copy, Debug)]
pub(crate) enum ArgDesc {
    /// 値 (作業領域の中)。
    Val(Val),
    /// 文字列リテラル (本体の `strs` の範囲)。
    Str(StrRange),
    /// スコープ (インスタンスは解決済み。M1-T24)。
    Scope(InstId, MirScopeId),
    /// 信号そのもの (インスタンスと実体は解決済み。M1-T24)。
    Sig(InstId, SignalId),
    /// `%v` の強度付きの場所 (解決済み。§21.2.1.5、M2-T16a)。
    Strength {
        /// 実体の信号。
        sig: SignalId,
        /// 配列の要素の通し番号。
        elem: Option<u64>,
        /// 先頭のビット位置。
        bit_lo: i64,
        /// 幅。
        width: u32,
    },
    /// 空の引数 (配列全体の値も)。
    Empty,
    /// 書き戻しの引数 (`souts` の番号)。
    Out(usize),
    /// メモリの信号。
    Mem(SignalId),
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
    /// `Call`/`Return`/`Fork`: 活性化の列の操作が要る (呼び出し側 `run_proc`/`run_func` が処理する)。
    Control,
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
/// - 整数: 単位 → 全体の精度の刻み。§9.4.1: 負の遅延は `time` と同じ 64 ビットの 2 の補数を符号なしとして
///   読む (64 ビット未満の符号付きの負の値は符号拡張する。32 ビットの `-1` は 2^64-1)。64 ビットを超える
///   正の値 (上位のワードが 0 でない)・溢れは `u64::MAX` (ランタイムが「起きない」として警告する。N-14)。
///   64 ビットを超える符号付きの負の値は下位 64 ビット (2^63 未満になるもの、すなわち -2^63 より小さい値は
///   `u64::MAX`)。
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
            width,
            signed,
            four_state,
        } => {
            if width == 0 {
                return 0;
            }
            let nw = words_for(width);
            if four_state && ins[v.at + nw..v.at + 2 * nw].iter().any(|&b| b != 0) {
                return 0;
            }
            let w = &ins[v.at..v.at + nw];
            let top = width - 1;
            let neg = signed && (w[(top / 64) as usize] >> (top % 64)) & 1 == 1;
            let x = if width <= 64 {
                if neg && width < 64 {
                    // §9.4.1: 64 ビットへ符号拡張して符号なしとして読む。
                    w[0] | (u64::MAX << width)
                } else {
                    w[0]
                }
            } else if neg {
                // 下位 64 ビット。-2^63 より小さい値は表せないので MAX。
                if w[0] >> 63 == 0 {
                    return u64::MAX;
                }
                w[0]
            } else {
                if w[1..].iter().any(|&x| x != 0) {
                    return u64::MAX;
                }
                w[0]
            };
            scale_pow10(x, unit - g)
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

/// 読み込んだ引数をシステムタスク・関数の引数にする。
fn sys_arg<'a>(ins: &'a [u64], strs: &'a [u8], a: ArgDesc) -> SysArgValue<'a> {
    match a {
        ArgDesc::Val(v) => SysArgValue::Value(ValueRef {
            ty: v.ty,
            words: &ins[v.at..v.at + v.words()],
        }),
        // 範囲は検証器が確かめる。
        ArgDesc::Str(r) => SysArgValue::Str(r.get(strs).unwrap_or(&[])),
        ArgDesc::Scope(inst, scope) => SysArgValue::Scope { inst, scope },
        ArgDesc::Sig(inst, sig) => SysArgValue::Sig { inst, sig },
        ArgDesc::Strength {
            sig,
            elem,
            bit_lo,
            width,
        } => SysArgValue::Strength {
            sig,
            elem,
            bit_lo,
            width,
        },
        ArgDesc::Empty => SysArgValue::Empty,
        ArgDesc::Out(k) => SysArgValue::Out(k),
        ArgDesc::Mem(sig) => SysArgValue::Mem(sig),
    }
}

/// 引数の列を作って `f` に渡す。16 個までは配列に置く (17 個以上なら `Vec` を確保する)。
fn with_sys_args<R>(
    ins: &[u64],
    strs: &[u8],
    descs: &[ArgDesc],
    f: impl FnOnce(&[SysArgValue<'_>]) -> R,
) -> R {
    const N: usize = 16;
    if descs.len() <= N {
        let mut arr = [SysArgValue::Empty; N];
        for (a, d) in arr.iter_mut().zip(descs) {
            *a = sys_arg(ins, strs, *d);
        }
        f(&arr[..descs.len()])
    } else {
        let v: Vec<SysArgValue<'_>> = descs.iter().map(|d| sys_arg(ins, strs, *d)).collect();
        f(&v)
    }
}

/// 書き戻しの引数の作業領域を [`SysOut`] にして `f` に渡す。`region` は作業領域の `base` 以降。
/// 戻り値は (`f` の結果, 書かれた引数のビット)。1 個までは配列に置く (2 個以上なら `Vec`)。
fn with_sys_outs<R>(
    region: &mut [u64],
    base: usize,
    outs: &[(Place, Val)],
    f: impl FnOnce(&mut [SysOut<'_>]) -> R,
) -> (R, u64) {
    debug_assert!(outs.len() <= 64);
    match outs {
        [] => (f(&mut []), 0),
        [(_, v)] => {
            let s = v.at - base;
            let mut o = [SysOut::new(ValueMut {
                ty: v.ty,
                words: &mut region[s..s + v.words()],
            })];
            let r = f(&mut o);
            (r, u64::from(o[0].written))
        }
        _ => {
            let mut list = Vec::with_capacity(outs.len());
            let mut rest = region;
            let mut pos = base;
            for (_, v) in outs {
                let r = std::mem::take(&mut rest);
                let (_, r) = r.split_at_mut(v.at - pos);
                let (cur, r) = r.split_at_mut(v.words());
                list.push(SysOut::new(ValueMut {
                    ty: v.ty,
                    words: cur,
                }));
                rest = r;
                pos = v.at + v.words();
            }
            let r = f(&mut list);
            let bits = list
                .iter()
                .enumerate()
                .fold(0u64, |m, (k, o)| m | (u64::from(o.written) << k));
            (r, bits)
        }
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

    /// システムタスクの値の引数を 1 個読み込む。unpacked 配列全体 (no-op のタスクの引数だけ。
    /// `Sel.elem` が `None` の配列) は値として渡せないので `Empty` にする。信号そのものの引数
    /// (`$dumpvars(1, top.mem)`) は `SysArg::Sig` で来る (M1-T24)。
    fn sys_operand(&mut self, cx: &RtCtx<'_>, act: &Act, op: &Operand) -> ArgDesc {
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
            ArgDesc::Empty
        } else {
            let v = place::load_operand(cx, act, op, &mut self.buf);
            if v.ty == VType::Void {
                ArgDesc::Empty
            } else {
                ArgDesc::Val(v)
            }
        }
    }

    /// システムタスク・関数の引数 `range` を読み込んで `sargs`・`souts` に置く (M1-T23)。
    /// 戻り値は書き戻しの引数の値の先頭 (作業領域の中。それより前が入力の値)。
    fn load_sys_args(
        &mut self,
        cx: &RtCtx<'_>,
        act: &Act,
        range: SysArgRange,
    ) -> Result<usize, RuntimeError> {
        let d = cx.design();
        let args = range
            .get(&d.body(act.code).sys_args)
            .ok_or_else(|| malformed("system task argument range"))?;
        self.sargs.clear();
        self.souts.clear();
        for a in args {
            let desc = match a {
                SysArg::Val(op) => self.sys_operand(cx, act, op),
                SysArg::Str(r) => ArgDesc::Str(*r),
                // スコープ・信号の参照は実行しているインスタンスから解決する (`inst_refs`。M1-T24)。
                SysArg::Scope(sc) => ArgDesc::Scope(d.resolve_inst(act.inst, sc.inst), sc.scope),
                SysArg::Sig(r) => {
                    let inst = d.resolve_inst(act.inst, r.inst);
                    ArgDesc::Sig(inst, d.slot(inst, r.slot).sig)
                }
                SysArg::Empty => ArgDesc::Empty,
                SysArg::Mem(slot) => ArgDesc::Mem(cx.slot(act.inst, *slot).sig),
                SysArg::StrengthOf { place } => {
                    match strength_arg(d, act.inst, d.body(act.code), place) {
                        SysArgValue::Strength {
                            sig,
                            elem,
                            bit_lo,
                            width,
                        } => ArgDesc::Strength {
                            sig,
                            elem,
                            bit_lo,
                            width,
                        },
                        _ => ArgDesc::Empty,
                    }
                }
                SysArg::Out(p) => {
                    self.souts.push((
                        *p,
                        Val {
                            ty: VType::Void,
                            at: 0,
                        },
                    ));
                    ArgDesc::Out(self.souts.len() - 1)
                }
            };
            self.sargs.push(desc);
        }
        // 書き戻しの引数の今の値 (inout の `$random` の seed は値を使う)。入力の値の後ろに並べる。
        let mark = self.buf.len();
        for k in 0..self.souts.len() {
            let op = place_operand(&self.souts[k].0);
            let v = place::load_operand(cx, act, &op, &mut self.buf);
            self.souts[k].1 = v;
        }
        Ok(mark)
    }

    /// 書かれた書き戻しの引数を書き込み先に書く (信号なら `Store` と同じ意味)。
    fn write_back_outs(
        &mut self,
        cx: &mut RtCtx<'_>,
        act: &Act,
        written: u64,
    ) -> Result<(), RuntimeError> {
        for k in 0..self.souts.len() {
            if written >> k & 1 == 1 {
                let (p, v) = self.souts[k];
                place::write_place(cx, act, &p, v, &mut self.buf)?;
            }
        }
        Ok(())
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
                let mark = self.load_sys_args(cx, act, args)?;
                let d = cx.design();
                let scope = code_scope(d, act.code);
                let loc = InstLoc {
                    code: act.code,
                    block: b,
                    index: i as u32,
                };
                let strs = &d.body(act.code).strs;
                let (out, written) = {
                    let Interp {
                        buf, sargs, souts, ..
                    } = self;
                    let (ins, rest) = buf.split_at_mut(mark);
                    with_sys_outs(rest, mark, souts, |outs| {
                        with_sys_args(ins, strs, sargs, |a| {
                            cx.sys_task(id, act.inst, scope, loc, fmt, a, outs)
                        })
                    })
                };
                if !matches!(out, SysOutcome::Error(_)) {
                    self.write_back_outs(cx, act, written)?;
                }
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
                let mark = self.load_sys_args(cx, act, args)?;
                let ty = place_ty(cx, act, &dst);
                let res = place::alloc_val(&mut self.buf, ty);
                let strs = &cx.design().body(act.code).strs;
                let (r, written) = {
                    let Interp {
                        buf, sargs, souts, ..
                    } = self;
                    let (ins, rest) = buf.split_at_mut(mark);
                    let (outs_region, dst_region) = rest.split_at_mut(res.at - mark);
                    let inst_id = act.inst;
                    with_sys_outs(outs_region, mark, souts, |outs| {
                        with_sys_args(ins, strs, sargs, |a| {
                            cx.sys_func(
                                id,
                                inst_id,
                                a,
                                outs,
                                ValueMut {
                                    ty,
                                    words: dst_region,
                                },
                            )
                        })
                    })
                };
                r?;
                // 書き戻し (`$random` の seed 等) を先に、結果を後に書く。
                self.write_back_outs(cx, act, written)?;
                place::write_place(cx, act, &dst, res, &mut self.buf)?;
            }
            Inst::Strobe { func } => cx.strobe(func, act.inst),
            Inst::Monitor { func } => cx.monitor(func, act.inst),
            Inst::DriveDelayed { dst, src, delay } => {
                self.exec_drive_delayed(cx, act, &dst, &src, &delay)?;
            }
            Inst::DrivePart {
                slot,
                pos,
                width,
                src,
                delay,
            } => {
                let dst = place::drive_part_place(cx, act, slot, pos, width);
                self.exec_drive_part(cx, act, dst, &src, delay.as_ref())?;
            }
            Inst::Force { .. }
            | Inst::Release { .. }
            | Inst::ProcAssign { .. }
            | Inst::Deassign { .. }
            | Inst::OverrideWrite { .. } => {
                self.exec_override(cx, act, &inst)?;
                // 追従のスレッドが右辺の関数の中で自分の上書きを外した: フレームはもう使えない。
                if cx.current_killed() {
                    return Ok(Some(Suspend::Done));
                }
            }
        }
        Ok(None)
    }

    /// 遅延付きの駆動 (§10.3.3、M2 plan §5.4)。遅延の換算は `Terminator::Delay` と同じ (m-9)。
    #[inline(never)] // 普通の命令の経路を小さく保つ
    fn exec_drive_delayed(
        &mut self,
        cx: &mut RtCtx<'_>,
        act: &Act,
        dst: &SigPlace,
        src: &Operand,
        delay: &[Option<Operand>; 3],
    ) -> Result<(), RuntimeError> {
        let v = self.push_operand(cx, act, src);
        let (ticks, n) = self.drive_ticks(cx, act, delay);
        place::drive_sig(cx, act, dst, v, &mut self.buf, &ticks[..n])
    }

    /// 連続代入の遅延を刻みにする (値と個数)。
    fn drive_ticks(
        &mut self,
        cx: &RtCtx<'_>,
        act: &Act,
        delay: &[Option<Operand>; 3],
    ) -> ([u64; 3], usize) {
        let mut ticks = [0u64; 3];
        let mut n = 0;
        for d in delay.iter().map_while(|d| d.as_ref()) {
            let dv = self.push_operand(cx, act, d);
            ticks[n] = delay_ticks(cx.design(), act.code, &self.buf, dv);
            n += 1;
        }
        (ticks, n)
    }

    /// 部分選択の連続の駆動 (`Inst::DrivePart`。§10.3、M2 plan §4.3)。
    #[inline(never)] // 普通の命令の経路を小さく保つ
    fn exec_drive_part(
        &mut self,
        cx: &mut RtCtx<'_>,
        act: &Act,
        dst: ResolvedPlace,
        src: &Operand,
        delay: Option<&[Option<Operand>; 3]>,
    ) -> Result<(), RuntimeError> {
        let v = self.push_operand(cx, act, src);
        let ticks = delay.map(|d| self.drive_ticks(cx, act, d));
        let val = ValueRef {
            ty: v.ty,
            words: &self.buf[v.at..v.at + v.words()],
        };
        match ticks {
            None => cx.store(dst, val),
            Some((t, n)) => cx.drive_delayed(dst, val, &t[..n]),
        }
    }

    /// `force`/`release`/`assign`/`deassign` と追従の書き込み (§10.6、M2 plan §5.1)。
    #[inline(never)] // 普通の命令の経路を小さく保つ
    fn exec_override(
        &mut self,
        cx: &mut RtCtx<'_>,
        act: &Act,
        inst: &svsim_mir::Inst,
    ) -> Result<(), RuntimeError> {
        use svsim_mir::Inst;
        let (site, src) = match inst {
            Inst::Force { site, src }
            | Inst::ProcAssign { site, src }
            | Inst::OverrideWrite { site, src } => (*site, src),
            Inst::Release { site } => return cx.release(act.inst, *site),
            Inst::Deassign { site } => return cx.deassign(act.inst, *site),
            _ => return Err(malformed("not an override instruction")),
        };
        let v = self.push_operand(cx, act, src);
        let val = ValueRef {
            ty: v.ty,
            words: &self.buf[v.at..v.at + v.words()],
        };
        match inst {
            Inst::Force { .. } => cx.force(act.inst, site, val),
            Inst::ProcAssign { .. } => cx.proc_assign(act.inst, site, val),
            _ => cx.override_write(act.inst, site, val),
        }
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
                self.ensure_zeros(words_for(v.width()));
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

/// 書き込み先を読み出しのオペランドにしたもの。
fn place_operand(p: &Place) -> Operand {
    match *p {
        Place::Sig(sp) => Operand::Sig(sp),
        Place::Temp(t) => Operand::Temp(t),
        Place::Auto(ap) => Operand::Auto(ap),
    }
}

/// 書き込み先の型 (選択があれば選択の型)。
fn place_ty(cx: &RtCtx<'_>, act: &Act, p: &Place) -> VType {
    place::operand_ty(cx, act, &place_operand(p))
}

impl Interp {
    /// `Call`/`Return`/`Fork` を処理する (`run_proc` 用)。`Ok(Ok(b))` はブロック `b` から続ける、
    /// `Ok(Err(s))` は中断する。`act` は最上位の活性化 (呼び出し・戻りで置き換える)。
    fn control_proc(
        &mut self,
        cx: &mut RtCtx<'_>,
        th: ThreadId,
        act: &mut Act,
        b: BlockId,
    ) -> Result<Result<BlockId, Suspend>, RuntimeError> {
        let d = cx.design();
        match &d.body(act.code).blocks[b].term {
            Terminator::Call { .. } => {
                // R-7 / Q-7: 深さの判定は引数の評価・static 引数への書き込み・フレームの確保より前。
                let limit = cx.max_call_depth();
                if cx.call_depth(th) >= limit {
                    return Err(RuntimeError::CallDepth { limit });
                }
                // §13: 呼び出し側の再開位置は Call のブロック (戻りは call_block の next で決まるので
                // 実行には使わないが、活性化の列を読みやすくする)。
                let callee = self.enter_call(cx, act, b)?;
                cx.set_resume(th, b);
                let entry = callee.resume;
                let next = Act::from(&callee);
                if let Err(e) = cx.push_call(th, callee) {
                    cx.release_frame(next.frame);
                    return Err(e);
                }
                *act = next;
                Ok(Ok(entry))
            }
            Terminator::Return => {
                if cx.top(th).call_block.is_none() {
                    return Err(malformed("Return from the base activation"));
                }
                let callee = cx.pop_call(th);
                let caller = Act::from(cx.top(th));
                let next = self.leave_call(cx, &callee, &caller)?;
                *act = caller;
                Ok(Ok(next))
            }
            Terminator::Fork { children, join } => {
                // §9.3.2。
                Ok(Err(self.exec_fork(cx, th, act, children, *join)?))
            }
            _ => Err(malformed("Flow::Control for a non-control terminator")),
        }
    }
}

impl Backend for Interp {
    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend {
        let top = cx.top(th);
        let mut act = Act::from(top);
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
                Ok(Flow::Control) => match self.control_proc(cx, th, &mut act, b) {
                    Ok(Ok(next)) => b = next,
                    Ok(Err(s)) => return s,
                    Err(e) => return Suspend::Error(e),
                },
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
        self.run_func_impl(f, inst, frame, cx)
    }
}
