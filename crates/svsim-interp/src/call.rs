//! `Call`/`Return` とフレームの確保・解放 (IEEE 1800-2023 §13、plan.md §5.4・§6.6、M1-T15b)。
//!
//! # 呼び出し (`Terminator::Call`)
//! 1. 呼び出し側の活性化で `input`/`inout` の引数 (`Body.args` の範囲、`params` の順) を評価して作業領域に置く
//!    (§13.3、§13.4: 引数は呼び出し時に値で渡す)。
//! 2. 呼び出し先のフレームを `env = NONE` で確保する (サブルーチンは呼び出し側の automatic 変数を見ない。
//!    plan.md §5.4)。続けて `init_autos` で automatic 変数を初期値にする (4 値は X。§6.21、§13.4.2。
//!    STATUS の M1-T13 の決定)。
//! 3. 引数を引数の置き場所 ([`ParamPlace`]) に書く。static のサブルーチン (§13.3.1、§13.4.2) は
//!    `SubrStatic` の信号 (呼び出し先のインスタンスの局所番号。`RtCtx::store` 経由)、automatic は
//!    呼び出し先のフレーム。
//! 4. 呼び出し先の活性化 (`call_block` = `Call` を持つブロック) を返す。積むのは呼び出し側
//!    (`run_proc` は `RtCtx::push_call`、`run_func` は `func_stack`)。
//!
//! # 戻り (`Terminator::Return`)
//! 1. 呼び出し先の活性化で、`Call.outs` の `output`/`inout` の引数と戻り値 (`Call.ret` があるとき) を
//!    作業領域に読む。
//! 2. 呼び出し先のフレームを返す (`release_frame`)。
//! 3. 呼び出し側の活性化で `outs` を列の順 (mirgen は `params` の順に並べる) に書き、その後で `ret` を書く
//!    (§13.3: output/inout は戻るときに書き戻す。順序は規格に無いので、システム関数の書き戻しと同じく
//!    「書き戻し → 結果」にした。[要VCS確認 V-46])。書き込み先が重なる場合 (`x = f(x)` で output と戻り値が
//!    同じ変数、`t(x, x)` で output 2 つが同じ変数) は、後に書いたもの (戻り値、後の引数) が残る。
//!    書き戻し先の動的な添字は mirgen が呼び出し時に一時値へ評価済み (N-16、[要VCS確認 V-40])。
//! 4. `Call.next` から続ける。
//!
//! 再帰は Rust の再帰を使わず、活性化の列 (スレッドの `stack` か `func_stack`) を伸ばすだけ (R-7)。

use svsim_mir::{
    AutoPlace, BlockId, CallTarget, CodeRef, FuncId, Operand, ParamPlace, Place, Sel, SigPlace,
    Terminator,
};
use svsim_runtime::{Activation, FrameRef, RtCtx, RuntimeError};

use crate::exec::{Interp, malformed};
use crate::place::{self, Act};

impl From<&Activation> for Act {
    fn from(a: &Activation) -> Self {
        Act {
            code: a.code,
            inst: a.inst,
            frame: a.frame,
        }
    }
}

/// 引数・戻り値の置き場所を書き込み先にする (呼び出し先の活性化で評価する)。
fn param_place(p: ParamPlace) -> Place {
    match p {
        ParamPlace::Static(s) => Place::Sig(SigPlace {
            slot: s,
            sel: Sel::WHOLE,
        }),
        ParamPlace::Auto(id) => Place::Auto(AutoPlace {
            up: 0,
            id,
            sel: Sel::WHOLE,
        }),
    }
}

/// 引数・戻り値の置き場所を読み出しのオペランドにする。
fn param_operand(p: ParamPlace) -> Operand {
    match param_place(p) {
        Place::Sig(sp) => Operand::Sig(sp),
        Place::Auto(ap) => Operand::Auto(ap),
        Place::Temp(t) => Operand::Temp(t),
    }
}

/// `Call` 終端の中身 (MIR への参照)。
struct CallTerm<'d> {
    func: FuncId,
    target: CallTarget,
    args: svsim_mir::ArgRange,
    ret: Option<&'d Place>,
    outs: &'d [(u32, Place)],
    next: BlockId,
}

/// 本体 `code` のブロック `b` の終端が `Call` ならその中身。
fn call_term(
    d: &svsim_mir::MirDesign,
    code: CodeRef,
    b: BlockId,
) -> Result<CallTerm<'_>, RuntimeError> {
    match &d.body(code).blocks.get(b).map(|blk| &blk.term) {
        Some(Terminator::Call {
            func,
            target,
            args,
            ret,
            outs,
            next,
        }) => Ok(CallTerm {
            func: *func,
            target: *target,
            args: *args,
            ret: ret.as_ref(),
            outs,
            next: *next,
        }),
        _ => Err(malformed("call_block does not end with Call")),
    }
}

impl Interp {
    /// 呼び出し側の活性化 `caller` のブロック `b` の `Call` を始める: 引数を評価し、呼び出し先のフレームを
    /// 確保して引数を書き、呼び出し先の活性化を返す (積まない)。
    ///
    /// 失敗したら確保したフレームは返してから `Err` を返す。
    pub(crate) fn enter_call(
        &mut self,
        cx: &mut RtCtx<'_>,
        caller: &Act,
        b: BlockId,
    ) -> Result<Activation, RuntimeError> {
        let d = cx.design();
        let ct = call_term(d, caller.code, b)?;
        let fd = d
            .funcs
            .get(ct.func)
            .ok_or_else(|| malformed("Call of a function out of range"))?;
        let inst = match ct.target {
            CallTarget::Same => caller.inst,
            // §23.6 の下向きの階層参照による呼び出し (`tb.dut.drive(...)`、plan.md §5.1)。
            CallTarget::Hier(r) => cx.inst_ref(caller.inst, r),
        };
        // 1. 引数の評価 (呼び出し側のフレーム・信号から作業領域へ)。
        self.buf.clear();
        self.vals.clear();
        let ops = ct
            .args
            .get(&d.body(caller.code).args)
            .ok_or_else(|| malformed("Call argument range"))?;
        for o in ops {
            let v = place::load_operand(cx, caller, o, &mut self.buf);
            self.vals.push(v);
        }
        let n_in = fd.params.iter().filter(|p| p.dir.passes_in()).count();
        if n_in != self.vals.len() {
            return Err(malformed(
                "Call argument count differs from input/inout params",
            ));
        }
        // 2. フレームの確保と automatic 変数の初期値 (plan.md §5.4)。
        let frame = cx.alloc_frame(&fd.body.frame, FrameRef::NONE)?;
        cx.frames_mut().init_autos(frame, &fd.body.autos);
        let callee = Act {
            code: CodeRef::Func(ct.func),
            inst,
            frame,
        };
        // 3. 引数を引数の置き場所に書く (§13.3/§13.4)。
        let ins = fd.params.iter().filter(|p| p.dir.passes_in());
        for (p, k) in ins.zip(0..) {
            let v = self.vals[k];
            let dst = param_place(p.place);
            if let Err(e) = place::write_place(cx, &callee, &dst, v, &mut self.buf) {
                cx.release_frame(frame);
                return Err(e);
            }
        }
        Ok(Activation {
            code: callee.code,
            inst,
            frame,
            resume: fd.body.entry,
            call_block: Some(b),
        })
    }

    /// 呼び出し先の活性化 `callee` (もう列から降ろしたもの) の `Return` を処理する: 戻り値と
    /// output/inout を読み、フレームを返し、呼び出し側 `caller` の `ret`/`outs` に書く。
    /// 戻り値は呼び出し側で続けるブロック (`Call.next`)。
    pub(crate) fn leave_call(
        &mut self,
        cx: &mut RtCtx<'_>,
        callee: &Activation,
        caller: &Act,
    ) -> Result<BlockId, RuntimeError> {
        let d = cx.design();
        let Some(cb) = callee.call_block else {
            return Err(malformed("Return from the base activation"));
        };
        let ct = match call_term(d, caller.code, cb) {
            Ok(ct) => ct,
            Err(e) => {
                cx.release_frame(callee.frame);
                return Err(e);
            }
        };
        let Some(fd) = d.funcs.get(ct.func) else {
            cx.release_frame(callee.frame);
            return Err(malformed("Call of a function out of range"));
        };
        let from = Act::from(callee);
        // 1. 呼び出し先から読む。
        self.buf.clear();
        self.vals.clear();
        for (k, _) in ct.outs {
            let Some(p) = fd.params.get(*k as usize) else {
                cx.release_frame(callee.frame);
                return Err(malformed("Call output index out of range"));
            };
            let v = place::load_operand(cx, &from, &param_operand(p.place), &mut self.buf);
            self.vals.push(v);
        }
        let rv = match (ct.ret, fd.ret) {
            (Some(_), Some((_, pp))) => Some(place::load_operand(
                cx,
                &from,
                &param_operand(pp),
                &mut self.buf,
            )),
            _ => None,
        };
        // 2. フレームを返す。
        cx.release_frame(callee.frame);
        // 3. 呼び出し側に書く (output/inout を列の順に → 戻り値。[要VCS確認 V-46])。
        for ((_, dst), v) in ct.outs.iter().zip(self.vals.iter()) {
            place::write_place(cx, caller, dst, *v, &mut self.buf)?;
        }
        if let (Some(dst), Some(v)) = (ct.ret, rv) {
            place::write_place(cx, caller, dst, v, &mut self.buf)?;
        }
        Ok(ct.next)
    }
}
