//! 定数評価 (IEEE 1800-2023 §11.2.1、§13.4.3、plan.md §4.2、M1-T11)。
//!
//! 型検査済みの式 ([`TExpr`](crate::typeck::TExpr)) を `svsim-logic` の層 3 ([`LogicVec`]) で評価する。幅・符号は型検査が
//! 決めたとおりで、ここでは決めない。整数の値はすべて 4 値の [`LogicVec`] で持ち、2 値への変換は
//! [`ConvKind::ToTwoState`] のときだけ行う (M0 plan §3.5.1 規則 3)。
//!
//! # 定数関数 (§13.4.3)
//! 利用者の関数の呼び出しは、本体の文を解釈して評価する (Verilog-2005 の constant function)。
//! - 局所変数 (引数・戻り値の変数・本体の宣言) は呼び出しごとに X (実数は 0.0) から始める。
//! - 使える文: 代入 (ブロッキング、遅延なし)、`begin`/`end`、`if`、`case`/`casez`/`casex`、`for`、
//!   `while`、`repeat`、`forever`、`;`。システムタスクの呼び出しは無視する (暫定)。それ以外
//!   (タイミング制御、NBA、タスク呼び出し、`fork`、unpacked 配列の局所変数) は
//!   [`ConstError::Unsupported`]。
//! - **呼び出しの深さの上限** ([`TyOptions::max_call_depth`]、既定 256。ちょうどまで許す、Q-7) を
//!   超えたら [`ConstError::DepthExceeded`] (R-7)。Rust の再帰で評価するので、上限ちょうどの再帰が
//!   2 MiB のスレッドで通ることを `tests/consteval.rs` (`call_depth_limit`) で確かめる。実測
//!   (debug ビルド) で深さ 256 の再帰に約 1096 KiB、深さ 2048 の式の評価に約 1207 KiB (型検査を含む、
//!   `tests/typeck_stack.rs`)。
//! - **燃料** ([`TyOptions::const_fuel`]): 実行した文とループの回数。尽きたら
//!   [`ConstError::FuelExhausted`]。
//!
//! [`TyOptions::max_call_depth`]: crate::typeck::TyOptions::max_call_depth
//! [`TyOptions::const_fuel`]: crate::typeck::TyOptions::const_fuel

use std::cell::Cell;
use std::collections::HashMap;

use svsim_common::source::Span;
use svsim_logic::ops::select::Index;
use svsim_logic::{Logic, LogicVec};
use svsim_mir::{SysFuncId, VType};

use crate::hir::{CaseKind, DeclId, DeclKind, ScopeKind, StmtId, StmtKind, SubrId, SubrKind};
use crate::typeck::{
    CompareOp, ConvKind, LogicalOp, ReduceOp, SelectKind, ShiftOp, TBinaryOp, TCallee, TExprId,
    TExprKind, TUnaryOp, TyCx,
};

/// 定数の値 (plan.md §4.2)。
#[derive(Clone, Debug, PartialEq)]
pub enum ConstValue {
    /// 整数 (幅は値の幅)。
    Int {
        /// 値。
        v: LogicVec,
        /// 符号付きか。
        signed: bool,
    },
    /// 実数。
    Real(f64),
    /// 文字列リテラル (エスケープ処理済みのバイト列。整数としては 8 ビット × 文字数の符号なし、§5.9)。
    Str(Vec<u8>),
}

impl ConstValue {
    /// 整数の値。
    pub fn int(v: LogicVec, signed: bool) -> Self {
        ConstValue::Int { v, signed }
    }

    /// 型 `t` の 0 (誤りのときの代わりの値)。
    pub fn zero_of(t: VType) -> Self {
        match t {
            VType::Int { width, signed, .. } => ConstValue::Int {
                v: LogicVec::zero(width.max(1)),
                signed,
            },
            _ => ConstValue::Real(0.0),
        }
    }

    /// 値そのものの型 (型の無いパラメータの型、§6.20.2)。
    pub fn natural_type(&self) -> VType {
        match self {
            ConstValue::Int { v, signed } => VType::int(v.width(), *signed, true),
            ConstValue::Real(_) => VType::Real,
            ConstValue::Str(s) => VType::int(8 * (s.len().max(1) as u32), false, true),
        }
    }

    /// 整数としての値 (文字列は §5.9 の整数)。実数は `None`。
    pub fn as_logic(&self) -> Option<(LogicVec, bool)> {
        match self {
            ConstValue::Int { v, signed } => Some((v.clone(), *signed)),
            ConstValue::Str(s) => Some((
                LogicVec::from_string_bytes(8 * (s.len().max(1) as u32), s),
                false,
            )),
            ConstValue::Real(_) => None,
        }
    }

    /// 型 `t` に変換する (代入と同じ。§6.12.1、§11.8.2 の拡張は値の符号)。
    pub fn convert(&self, t: VType) -> ConstValue {
        match (self.as_logic(), t) {
            (Some((v, s)), VType::Int { width, signed, .. }) => ConstValue::Int {
                v: v.resize(width, s),
                signed,
            },
            (Some((v, s)), _) => ConstValue::Real(v.to_f64(s)),
            (None, VType::Int { width, signed, .. }) => {
                let ConstValue::Real(f) = self else {
                    unreachable!()
                };
                ConstValue::Int {
                    v: LogicVec::from_f64_round(width, *f).0,
                    signed,
                }
            }
            (None, _) => self.clone(),
        }
    }

    /// 整数の値を `i64` で (X/Z、実数、範囲外は `None`)。
    pub fn to_i64(&self) -> Option<i64> {
        let (v, s) = self.as_logic()?;
        v.to_i64(s)
    }
}

/// 定数評価の誤り。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConstError {
    /// 定数でない (信号、`$time` 等)。位置はその部分式。
    NotConstant(Span),
    /// 定数関数の呼び出しの深さが上限を超えた (R-7)。
    DepthExceeded(Span),
    /// 燃料が尽きた。
    FuelExhausted(Span),
    /// 定数関数の中で使えない文・式。
    Unsupported(Span, &'static str),
    /// 式に誤りがある (診断済み)。
    Diagnosed,
}

type R<T> = Result<T, ConstError>;

/// 型検査済みの式 `e` を評価する (plan.md §4.2)。診断はしない (呼び出し側が [`ConstError`] を診断する)。
pub fn eval_const(cx: &TyCx<'_>, e: TExprId) -> Result<ConstValue, ConstError> {
    let ev = Ev {
        cx,
        frames: Vec::new(),
        fuel: Cell::new(cx.opts.const_fuel),
    };
    let mut ev = ev;
    ev.eval(e)
}

struct Frame {
    subr: SubrId,
    locals: HashMap<DeclId, ConstValue>,
}

struct Ev<'c, 'a> {
    cx: &'c TyCx<'a>,
    frames: Vec<Frame>,
    fuel: Cell<u64>,
}

fn lv(l: Logic) -> LogicVec {
    LogicVec::from(l)
}

fn truth_of(v: &ConstValue) -> Logic {
    match v {
        ConstValue::Real(f) => {
            if *f != 0.0 {
                Logic::L1
            } else {
                Logic::L0
            }
        }
        other => other.as_logic().map_or(Logic::X, |(v, _)| v.truth()),
    }
}

impl Ev<'_, '_> {
    fn burn(&self, span: Span) -> R<()> {
        let f = self.fuel.get();
        if f == 0 {
            return Err(ConstError::FuelExhausted(span));
        }
        self.fuel.set(f - 1);
        Ok(())
    }

    #[inline(never)]
    fn int(&mut self, e: TExprId) -> R<(LogicVec, bool)> {
        let v = self.eval(e)?;
        match v.as_logic() {
            Some(x) => Ok(x),
            None => Err(ConstError::Diagnosed),
        }
    }

    fn real(&mut self, e: TExprId) -> R<f64> {
        match self.eval(e)? {
            ConstValue::Real(f) => Ok(f),
            other => {
                let (v, s) = other.as_logic().ok_or(ConstError::Diagnosed)?;
                Ok(v.to_f64(s))
            }
        }
    }

    /// 型 `t` の整数の値にする (幅が型と違っても panic しないよう合わせる)。
    fn mk(&self, v: LogicVec, t: VType) -> ConstValue {
        match t {
            VType::Int { width, signed, .. } => {
                let v = if v.width() == width {
                    v
                } else {
                    v.resize(width, signed)
                };
                ConstValue::Int { v, signed }
            }
            VType::Real => ConstValue::Real(v.to_f64(false)),
            _ => ConstValue::Int { v, signed: false },
        }
    }

    fn fit(v: LogicVec, w: u32, s: bool) -> LogicVec {
        if v.width() == w { v } else { v.resize(w, s) }
    }

    /// 式を評価する。式の木の深さ (最大 `max_expr_depth`) だけ再帰するので、このフレームは振り分け
    /// だけにし、種類ごとの処理は `#[inline(never)]` の関数 (ノードの ID だけを受け取る) に分ける。
    fn eval(&mut self, e: TExprId) -> R<ConstValue> {
        match &self.cx.texprs[e].kind {
            TExprKind::Binary { .. } => self.eval_binary(e),
            TExprKind::Conv { .. } => self.eval_conv(e),
            TExprKind::Const(_) | TExprKind::Signal(_) | TExprKind::Hier(_) | TExprKind::Error => {
                self.eval_leaf(e)
            }
            TExprKind::Call { .. } => self.eval_call(e),
            _ => self.eval_other(e),
        }
    }

    #[inline(never)]
    fn eval_leaf(&mut self, e: TExprId) -> R<ConstValue> {
        let x = &self.cx.texprs[e];
        match &x.kind {
            TExprKind::Const(c) => self.eval_constant(*c),
            TExprKind::Signal(d) => self.read_local(*d, x.span),
            TExprKind::Hier(_) => Err(ConstError::NotConstant(x.span)),
            _ => Err(ConstError::Diagnosed),
        }
    }

    #[inline(never)]
    fn eval_other(&mut self, e: TExprId) -> R<ConstValue> {
        let x = &self.cx.texprs[e];
        match &x.kind {
            TExprKind::Unary { op, arg } => self.eval_unary(*op, *arg, x.ty),
            TExprKind::Shift { op, value, amount } => self.eval_shift(*op, *value, *amount, x.ty),
            TExprKind::Pow { base, exp } => self.eval_pow(*base, *exp, x.ty),
            TExprKind::Compare {
                op,
                lhs,
                rhs,
                signed,
            } => self.eval_compare(*op, *lhs, *rhs, *signed),
            TExprKind::Logical { op, lhs, rhs } => self.eval_logical(*op, *lhs, *rhs),
            TExprKind::LogNot { arg } => self.eval_lognot(*arg),
            TExprKind::Reduce { op, arg } => self.eval_reduce(*op, *arg),
            TExprKind::Cond { c, t, e } => self.eval_cond(*c, *t, *e, x.ty),
            TExprKind::Concat(items) => self.eval_concat(items, 1, x.ty),
            TExprKind::Repl { count, items } => self.eval_concat(items, *count, x.ty),
            TExprKind::Select { base, sel } => self.eval_select(*base, *sel, x.ty, x.span),
            TExprKind::MinTypMax { chosen } => self.eval(*chosen),
            TExprKind::SysCall { func, args } => self.eval_sys(*func, args, x.ty, x.span),
            _ => Err(ConstError::Diagnosed),
        }
    }

    #[inline(never)]
    fn eval_constant(&self, c: crate::typeck::ConstId) -> R<ConstValue> {
        Ok(self.cx.consts[c].clone())
    }

    #[inline(never)]
    fn eval_lognot(&mut self, arg: TExprId) -> R<ConstValue> {
        let a = self.eval(arg)?;
        Ok(ConstValue::int(lv(truth_of(&a).not()), false))
    }

    #[inline(never)]
    fn eval_unary(&mut self, op: TUnaryOp, a: TExprId, t: VType) -> R<ConstValue> {
        if t == VType::Real {
            let f = self.real(a)?;
            return Ok(ConstValue::Real(match op {
                TUnaryOp::Minus => -f,
                _ => f,
            }));
        }
        let (v, _) = self.int(a)?;
        let r = match op {
            TUnaryOp::Plus => v,
            TUnaryOp::Minus => v.neg(),
            TUnaryOp::BitNot => !&v,
        };
        Ok(self.mk(r, t))
    }

    #[inline(never)]
    fn eval_binary(&mut self, e: TExprId) -> R<ConstValue> {
        let TExprKind::Binary { lhs, rhs, .. } = self.cx.texprs[e].kind else {
            return Err(ConstError::Diagnosed);
        };
        // `?` を使わない (debug ビルドで一時値がフレームを大きくするため)。
        #[allow(clippy::question_mark)]
        let a = match self.eval(lhs) {
            Ok(v) => v,
            Err(x) => return Err(x),
        };
        match self.eval(rhs) {
            Ok(b) => Ok(binop(&self.cx.texprs[e], a, b)),
            Err(x) => Err(x),
        }
    }

    #[inline(never)]
    fn eval_shift(&mut self, op: ShiftOp, v: TExprId, a: TExprId, t: VType) -> R<ConstValue> {
        let w = t.width().unwrap_or(1);
        let (x, sx) = self.int(v)?;
        let x = Self::fit(x, w, sx);
        let (n, _) = self.int(a)?;
        let r = match op {
            ShiftOp::Shl | ShiftOp::AShl => x.shl(&n),
            ShiftOp::Shr => x.shr(&n),
            ShiftOp::AShr => x.ashr(&n, t.is_signed()),
        };
        Ok(self.mk(r, t))
    }

    #[inline(never)]
    fn eval_pow(&mut self, b: TExprId, x: TExprId, t: VType) -> R<ConstValue> {
        if t == VType::Real {
            let a = self.real(b)?;
            let e = self.real(x)?;
            return Ok(ConstValue::Real(a.powf(e)));
        }
        let w = t.width().unwrap_or(1);
        let (a, sa) = self.int(b)?;
        let a = Self::fit(a, w, sa);
        let (e, se) = self.int(x)?;
        let se = se && self.cx.texprs[x].ty.is_signed();
        Ok(self.mk(a.pow(t.is_signed(), &e, se), t))
    }

    #[inline(never)]
    fn eval_compare(&mut self, op: CompareOp, l: TExprId, r: TExprId, s: bool) -> R<ConstValue> {
        let lt = self.cx.texprs[l].ty;
        let res = if lt == VType::Real {
            let a = self.real(l)?;
            let b = self.real(r)?;
            let c = match op {
                CompareOp::Eq | CompareOp::CaseEq => a == b,
                CompareOp::Ne | CompareOp::CaseNe => a != b,
                CompareOp::Lt => a < b,
                CompareOp::Le => a <= b,
                CompareOp::Gt => a > b,
                CompareOp::Ge => a >= b,
            };
            Logic::from(c)
        } else {
            let (a, sa) = self.int(l)?;
            let (b, sb) = self.int(r)?;
            let w = a.width().max(b.width());
            let a = Self::fit(a, w, sa);
            let b = Self::fit(b, w, sb);
            match op {
                CompareOp::Eq => a.logic_eq(&b),
                CompareOp::Ne => a.logic_ne(&b),
                CompareOp::CaseEq => Logic::from(a.case_eq(&b)),
                CompareOp::CaseNe => Logic::from(a.case_ne(&b)),
                CompareOp::Lt => a.lt(&b, s),
                CompareOp::Le => a.le(&b, s),
                CompareOp::Gt => a.gt(&b, s),
                CompareOp::Ge => a.ge(&b, s),
            }
        };
        Ok(ConstValue::int(lv(res), false))
    }

    #[inline(never)]
    fn eval_logical(&mut self, op: LogicalOp, l: TExprId, r: TExprId) -> R<ConstValue> {
        let a = truth_of(&self.eval(l)?);
        // §11.4.7: 左が確定で結果が決まれば右を評価しない。
        match (op, a) {
            (LogicalOp::And, Logic::L0) => return Ok(ConstValue::int(lv(Logic::L0), false)),
            (LogicalOp::Or, Logic::L1) => return Ok(ConstValue::int(lv(Logic::L1), false)),
            _ => {}
        }
        let b = truth_of(&self.eval(r)?);
        let v = match op {
            LogicalOp::And => a.and(b),
            LogicalOp::Or => a.or(b),
        };
        Ok(ConstValue::int(lv(v), false))
    }

    #[inline(never)]
    fn eval_reduce(&mut self, op: ReduceOp, a: TExprId) -> R<ConstValue> {
        let (v, _) = self.int(a)?;
        let r = match op {
            ReduceOp::And => v.reduce_and(),
            ReduceOp::Nand => v.reduce_nand(),
            ReduceOp::Or => v.reduce_or(),
            ReduceOp::Nor => v.reduce_nor(),
            ReduceOp::Xor => v.reduce_xor(),
            ReduceOp::Xnor => v.reduce_xnor(),
        };
        Ok(ConstValue::int(lv(r), false))
    }

    #[inline(never)]
    fn eval_cond(&mut self, c: TExprId, t: TExprId, e: TExprId, ty: VType) -> R<ConstValue> {
        let cv = truth_of(&self.eval(c)?);
        match cv {
            Logic::L1 => self.eval(t),
            Logic::L0 => self.eval(e),
            _ => {
                // §11.4.11: 両方を評価してビットごとに合成 (実数は 0.0。暫定)。
                if ty == VType::Real {
                    let _ = self.eval(t)?;
                    let _ = self.eval(e)?;
                    return Ok(ConstValue::Real(0.0));
                }
                let w = ty.width().unwrap_or(1);
                let (a, sa) = self.int(t)?;
                let (b, sb) = self.int(e)?;
                let a = Self::fit(a, w, sa);
                let b = Self::fit(b, w, sb);
                Ok(self.mk(a.cond_merge(&b), ty))
            }
        }
    }

    #[inline(never)]
    fn eval_concat(&mut self, items: &[TExprId], n: u32, t: VType) -> R<ConstValue> {
        let mut parts = Vec::with_capacity(items.len());
        for i in items {
            parts.push(self.int(*i)?.0);
        }
        let refs: Vec<&LogicVec> = parts.iter().collect();
        let v = LogicVec::concat(&refs);
        let v = if n == 1 { v } else { v.replicate(n) };
        Ok(self.mk(v, t))
    }

    #[inline(never)]
    fn eval_select(
        &mut self,
        base: TExprId,
        sel: SelectKind,
        t: VType,
        span: Span,
    ) -> R<ConstValue> {
        match sel {
            SelectKind::Elem { .. } => Err(ConstError::NotConstant(span)),
            SelectKind::BitsConst { lo, width } => {
                let (v, _) = self.int(base)?;
                Ok(self.mk(v.get_slice(width, Index::Value(lo)), t))
            }
            SelectKind::BitsDyn { lo, width } => {
                let (v, _) = self.int(base)?;
                let (i, si) = self.int(lo)?;
                let si = si && self.cx.texprs[lo].ty.is_signed();
                let idx = i.index_value(si);
                Ok(self.mk(v.get_slice(width, idx), t))
            }
        }
    }

    #[inline(never)]
    fn eval_conv(&mut self, e: TExprId) -> R<ConstValue> {
        let TExprKind::Conv { arg, .. } = self.cx.texprs[e].kind else {
            return Err(ConstError::Diagnosed);
        };
        let v = self.eval(arg)?;
        Ok(conv(&self.cx.texprs[e], v))
    }

    #[inline(never)]
    fn eval_sys(
        &mut self,
        f: SysFuncId,
        args: &[Option<TExprId>],
        t: VType,
        span: Span,
    ) -> R<ConstValue> {
        let arg = |i: usize| args.get(i).copied().flatten().ok_or(ConstError::Diagnosed);
        match f {
            SysFuncId::Signed | SysFuncId::Unsigned => {
                let (v, _) = self.int(arg(0)?)?;
                Ok(self.mk(v, t))
            }
            SysFuncId::Clog2 => {
                let (v, _) = self.int(arg(0)?)?;
                // §20.8.1。X/Z を含めば X (暫定 [V-10])。
                let r = match v.clog2() {
                    Some(n) => LogicVec::from_u64(32, u64::from(n)),
                    None => LogicVec::filled(32, Logic::X),
                };
                Ok(self.mk(r, t))
            }
            SysFuncId::RToI => {
                let x = self.real(arg(0)?)?;
                Ok(self.mk(LogicVec::from_f64_trunc(32, x).0, t))
            }
            SysFuncId::IToR => {
                let a = arg(0)?;
                let s = self.cx.texprs[a].ty.is_signed();
                let (v, _) = self.int(a)?;
                Ok(ConstValue::Real(v.to_f64(s)))
            }
            SysFuncId::RealToBits => {
                let x = self.real(arg(0)?)?;
                Ok(self.mk(
                    LogicVec::from_u64(64, svsim_logic::real::real_to_bits(x)),
                    t,
                ))
            }
            SysFuncId::BitsToReal => {
                let (v, _) = self.int(arg(0)?)?;
                let v = v.resize(64, false);
                match v.to_u64() {
                    Some(b) => Ok(ConstValue::Real(svsim_logic::real::bits_to_real(b))),
                    None => Ok(ConstValue::Real(0.0)),
                }
            }
            _ => Err(ConstError::NotConstant(span)),
        }
    }

    // ---- 定数関数 (§13.4.3) ----

    /// 宣言 `d` が、今の呼び出しの関数の局所 (スコープが関数の中) なら値を返す。
    #[inline(never)]
    fn read_local(&mut self, d: DeclId, span: Span) -> R<ConstValue> {
        let m = self.cx.module;
        let Some(fr) = self.frames.last() else {
            return Err(ConstError::NotConstant(span));
        };
        if let Some(v) = fr.locals.get(&d) {
            return Ok(v.clone());
        }
        if self.local_of(d) == Some(fr.subr) {
            // まだ書かれていない局所変数は X (実数は 0.0)。
            let t = self.cx_decl_vtype(d);
            return Ok(match t {
                VType::Int { width, signed, .. } => ConstValue::Int {
                    v: LogicVec::filled(width, Logic::X),
                    signed,
                },
                _ => ConstValue::Real(0.0),
            });
        }
        let _ = m;
        Err(ConstError::NotConstant(span))
    }

    fn cx_decl_vtype(&self, d: DeclId) -> VType {
        // 関数の本体は型付け済み (ensure_subr_typed) なので、宣言の型は表にある。
        self.cx.cached_decl_vtype(d).unwrap_or(VType::LOGIC1)
    }

    /// 宣言 `d` を含む関数 (スコープを外側へたどって最初の関数・タスク)。
    fn local_of(&self, d: DeclId) -> Option<SubrId> {
        let m = self.cx.module;
        let mut sc = Some(m.decls[d].scope);
        while let Some(s) = sc {
            if let ScopeKind::Subr(sid) = m.scopes[s].kind {
                return Some(sid);
            }
            sc = m.scopes[s].parent;
        }
        None
    }

    #[inline(never)]
    fn eval_call(&mut self, e: TExprId) -> R<ConstValue> {
        let x = &self.cx.texprs[e];
        let TExprKind::Call { callee, args } = &x.kind else {
            return Err(ConstError::Diagnosed);
        };
        let span = x.span;
        let s = self.call_check(*callee, span)?;
        let mut vals = Vec::with_capacity(args.len());
        for a in args {
            vals.push(self.eval(*a)?);
        }
        let body = self.push_frame(s, vals);
        let r = self.exec(body);
        self.pop_frame(r, s, span)
    }

    /// 呼び出しの前の検査 (定数関数か、深さ、局所の配列)。
    #[inline(never)]
    fn call_check(&mut self, callee: TCallee, span: Span) -> R<SubrId> {
        let TCallee::Subr(s) = callee else {
            return Err(ConstError::NotConstant(span));
        };
        let m = self.cx.module;
        let sd = &m.subrs[s];
        if sd.kind != SubrKind::Function || !self.cx.subr_typed(s) {
            return Err(ConstError::NotConstant(span));
        }
        // 呼び出しの深さ: 上限ちょうどまで許す (Q-7)。
        if self.frames.len() as u32 >= self.cx.opts.max_call_depth {
            return Err(ConstError::DepthExceeded(span));
        }
        self.burn(span)?;
        for d in &m.scopes[sd.scope].decls {
            if self.cx.cached_is_array(*d) {
                return Err(ConstError::Unsupported(
                    m.decls[*d].span,
                    "an unpacked array variable",
                ));
            }
        }
        Ok(s)
    }

    /// 局所変数の枠を積む (引数を仮引数に入れる)。本体の文を返す。
    #[inline(never)]
    fn push_frame(&mut self, s: SubrId, vals: Vec<ConstValue>) -> StmtId {
        let sd = &self.cx.module.subrs[s];
        let mut locals = HashMap::new();
        for (v, d) in vals.into_iter().zip(&sd.args) {
            locals.insert(*d, v);
        }
        self.frames.push(Frame { subr: s, locals });
        sd.body
    }

    /// 枠を降ろして戻り値を返す。
    #[inline(never)]
    fn pop_frame(&mut self, r: R<()>, s: SubrId, span: Span) -> R<ConstValue> {
        let fr = self.frames.pop().expect("frame");
        r?;
        self.call_result(fr, s, span)
    }

    /// 戻り値の変数の値 (書かれていなければ X)。
    #[inline(never)]
    fn call_result(&self, fr: Frame, s: SubrId, span: Span) -> R<ConstValue> {
        match self.cx.module.subrs[s].ret {
            Some(rd) => match fr.locals.get(&rd) {
                Some(v) => Ok(v.clone()),
                None => {
                    let t = self.cx_decl_vtype(rd);
                    Ok(match t {
                        VType::Int { width, signed, .. } => ConstValue::Int {
                            v: LogicVec::filled(width, Logic::X),
                            signed,
                        },
                        _ => ConstValue::Real(0.0),
                    })
                }
            },
            None => Err(ConstError::NotConstant(span)),
        }
    }

    /// 文を実行する。入れ子の文 (`max_nesting` で抑えられる) と呼び出しだけ再帰する。再帰の経路の
    /// フレームを小さく保つため、種類ごとの処理は `#[inline(never)]` の関数に分ける。
    fn exec(&mut self, s: StmtId) -> R<()> {
        let st = &self.cx.module.stmts[s];
        self.burn(st.span)?;
        match &st.kind {
            StmtKind::Null | StmtKind::SysTask { .. } | StmtKind::ExprStmt(_) => Ok(()),
            StmtKind::Block { par, stmts, .. } => self.exec_block(*par, stmts, st.span),
            StmtKind::If { arms, else_stmt } => self.exec_if(arms, *else_stmt, st.span),
            StmtKind::Error => Err(ConstError::Diagnosed),
            _ => self.exec_other(s),
        }
    }

    #[inline(never)]
    fn exec_block(&mut self, par: bool, stmts: &[StmtId], span: Span) -> R<()> {
        if par {
            return Err(ConstError::Unsupported(span, "`fork`"));
        }
        for x in stmts {
            self.exec(*x)?;
        }
        Ok(())
    }

    #[inline(never)]
    fn exec_if(
        &mut self,
        arms: &[crate::hir::IfArm],
        else_stmt: Option<StmtId>,
        span: Span,
    ) -> R<()> {
        for a in arms {
            if self.cond(a.cond, span)? {
                return self.exec(a.body);
            }
        }
        if let Some(e) = else_stmt {
            self.exec(e)?;
        }
        Ok(())
    }

    #[inline(never)]
    fn exec_other(&mut self, s: StmtId) -> R<()> {
        let m = self.cx.module;
        let st = &m.stmts[s];
        match &st.kind {
            StmtKind::Assign {
                lhs,
                rhs,
                nonblocking,
                timing,
            } => {
                if *nonblocking || timing.is_some() {
                    return Err(ConstError::Unsupported(
                        st.span,
                        "a nonblocking or delayed assignment",
                    ));
                }
                self.exec_assign(*lhs, *rhs, st.span)
            }
            StmtKind::Case { kind, sel, items } => self.exec_case(*kind, *sel, items, st.span),
            StmtKind::For { .. }
            | StmtKind::While { .. }
            | StmtKind::Repeat { .. }
            | StmtKind::Forever { .. } => self.exec_loop(s),
            StmtKind::Timed { .. } | StmtKind::Wait { .. } => {
                Err(ConstError::Unsupported(st.span, "a timing control"))
            }
            StmtKind::Trigger { .. } => Err(ConstError::Unsupported(st.span, "an event trigger")),
            StmtKind::TaskCall { .. } => Err(ConstError::Unsupported(st.span, "a task call")),
            _ => Ok(()),
        }
    }

    #[inline(never)]
    fn exec_loop(&mut self, s: StmtId) -> R<()> {
        let st = &self.cx.module.stmts[s];
        match &st.kind {
            StmtKind::For {
                init,
                cond,
                step,
                body,
            } => {
                self.exec(*init)?;
                while self.cond(*cond, st.span)? {
                    self.burn(st.span)?;
                    self.exec(*body)?;
                    self.exec(*step)?;
                }
                Ok(())
            }
            StmtKind::While { cond, body } => {
                while self.cond(*cond, st.span)? {
                    self.burn(st.span)?;
                    self.exec(*body)?;
                }
                Ok(())
            }
            StmtKind::Repeat { count, body } => {
                let id = self.root(*count, st.span)?;
                let n = match self.eval(id)?.as_logic() {
                    // §12.7.2: X/Z の回数は 0 回。
                    Some((v, s)) => v.to_i64(s).unwrap_or(0).max(0),
                    None => 0,
                };
                for _ in 0..n {
                    self.burn(st.span)?;
                    self.exec(*body)?;
                }
                Ok(())
            }
            StmtKind::Forever { body } => loop {
                self.burn(st.span)?;
                self.exec(*body)?;
            },
            _ => Ok(()),
        }
    }

    fn root(&self, e: crate::hir::ExprId, span: Span) -> R<TExprId> {
        self.cx
            .root(e)
            .ok_or(ConstError::Unsupported(span, "an untyped expression"))
    }

    #[inline(never)]
    fn cond(&mut self, c: crate::hir::ExprId, span: Span) -> R<bool> {
        let id = self.root(c, span)?;
        let v = self.eval(id)?;
        // §12.4: X/Z は偽。
        Ok(truth_of(&v) == Logic::L1)
    }

    #[inline(never)]
    fn exec_case(
        &mut self,
        kind: CaseKind,
        sel: crate::hir::ExprId,
        items: &[crate::hir::CaseItem],
        span: Span,
    ) -> R<()> {
        let sid = self.root(sel, span)?;
        let sv = self.eval(sid)?;
        let mut default = None;
        for it in items {
            if it.is_default {
                default = Some(it.body);
                continue;
            }
            for l in &it.labels {
                let lid = self.root(*l, span)?;
                let lvv = self.eval(lid)?;
                let hit = match (&sv, &lvv) {
                    (ConstValue::Real(a), ConstValue::Real(b)) => a == b,
                    _ => {
                        let (a, _) = sv.as_logic().ok_or(ConstError::Diagnosed)?;
                        let (b, _) = lvv.as_logic().ok_or(ConstError::Diagnosed)?;
                        let w = a.width().max(b.width());
                        let a = Self::fit(a, w, false);
                        let b = Self::fit(b, w, false);
                        match kind {
                            CaseKind::Case => a.case_eq(&b),
                            CaseKind::Casez => a.casez_match(&b),
                            CaseKind::Casex => a.casex_match(&b),
                        }
                    }
                };
                if hit {
                    return self.exec(it.body);
                }
            }
        }
        if let Some(b) = default {
            self.exec(b)?;
        }
        Ok(())
    }

    #[inline(never)]
    fn exec_assign(
        &mut self,
        lhs: crate::hir::ExprId,
        rhs: crate::hir::ExprId,
        span: Span,
    ) -> R<()> {
        let rid = self.root(rhs, span)?;
        let v = self.eval(rid)?;
        self.store_root(lhs, v, span)
    }

    #[inline(never)]
    fn store_root(&mut self, lhs: crate::hir::ExprId, v: ConstValue, span: Span) -> R<()> {
        let lid = self.root(lhs, span)?;
        self.store(lid, v, span)
    }

    fn store(&mut self, l: TExprId, v: ConstValue, span: Span) -> R<()> {
        let x = &self.cx.texprs[l];
        match &x.kind {
            TExprKind::Signal(d) => {
                let d = *d;
                let fr = self.frames.last().ok_or(ConstError::NotConstant(span))?;
                if self.local_of(d) != Some(fr.subr)
                    || !matches!(self.cx.module.decls[d].kind, DeclKind::Var)
                {
                    return Err(ConstError::Unsupported(
                        x.span,
                        "an assignment to a non-local variable",
                    ));
                }
                let v = match x.ty {
                    t @ VType::Int { .. } => v.convert(t),
                    _ => v,
                };
                self.frames.last_mut().expect("frame").locals.insert(d, v);
                Ok(())
            }
            TExprKind::Select { base, sel } => {
                let (base, sel) = (*base, *sel);
                let (lo, width) = match sel {
                    SelectKind::Elem { .. } => {
                        return Err(ConstError::Unsupported(x.span, "an array element"));
                    }
                    SelectKind::BitsConst { lo, width } => (Index::Value(lo), width),
                    SelectKind::BitsDyn { lo, width } => {
                        let (i, si) = self.int(lo)?;
                        let si = si && self.cx.texprs[lo].ty.is_signed();
                        (i.index_value(si), width)
                    }
                };
                let (mut cur, s) = self.int(base)?;
                let (nv, _) = v.as_logic().ok_or(ConstError::Diagnosed)?;
                cur.set_slice(lo, &Self::fit(nv, width, false));
                self.store(base, ConstValue::Int { v: cur, signed: s }, span)
            }
            TExprKind::Concat(items) => {
                let items = items.clone();
                let (nv, _) = v.as_logic().ok_or(ConstError::Diagnosed)?;
                let mut off = nv.width();
                for it in items {
                    let w = self.cx.texprs[it].ty.width().unwrap_or(1);
                    off -= w.min(off);
                    let part = nv.get_slice(w, Index::Value(i64::from(off)));
                    self.store(
                        it,
                        ConstValue::Int {
                            v: part,
                            signed: false,
                        },
                        span,
                    )?;
                }
                Ok(())
            }
            TExprKind::Error => Err(ConstError::Diagnosed),
            _ => Err(ConstError::Unsupported(x.span, "this assignment target")),
        }
    }
}

/// 変換 (plan.md §4.3 の `ConvKind`)。オペランドは評価済み。
#[inline(never)]
fn conv(x: &crate::typeck::TExpr, v: ConstValue) -> ConstValue {
    let TExprKind::Conv { kind, .. } = x.kind else {
        return v;
    };
    let t = x.ty;
    let w = t.width().unwrap_or(1);
    let int = |v: &ConstValue| {
        v.as_logic()
            .unwrap_or_else(|| (LogicVec::filled(w, Logic::X), false))
            .0
    };
    let mk = |v: LogicVec| {
        let v = if v.width() == w {
            v
        } else {
            v.resize(w, false)
        };
        ConstValue::Int {
            v,
            signed: t.is_signed(),
        }
    };
    match kind {
        ConvKind::Extend { signed } => mk(int(&v).resize(w, signed)),
        ConvKind::Truncate => mk(int(&v).resize(w, false)),
        ConvKind::ToReal { signed } => match v {
            ConstValue::Real(f) => ConstValue::Real(f),
            o => ConstValue::Real(int(&o).to_f64(signed)),
        },
        ConvKind::RealToInt => match v {
            ConstValue::Real(f) => mk(LogicVec::from_f64_round(w, f).0),
            o => mk(int(&o)),
        },
        ConvKind::ToFourState => mk(int(&v)),
        ConvKind::ToTwoState => mk(int(&v).to_two_state().to_logic_vec()),
    }
}

/// 2 項演算 (§11.4.3、§11.4.8)。オペランドは評価済み (再帰の経路から外すため別の関数)。
#[inline(never)]
fn binop(x: &crate::typeck::TExpr, a: ConstValue, b: ConstValue) -> ConstValue {
    let TExprKind::Binary { op, .. } = x.kind else {
        return a;
    };
    let t = x.ty;
    let real = |v: &ConstValue| match v {
        ConstValue::Real(f) => *f,
        o => o.as_logic().map_or(0.0, |(v, s)| v.to_f64(s)),
    };
    if t == VType::Real {
        let (a, b) = (real(&a), real(&b));
        return ConstValue::Real(match op {
            TBinaryOp::Add => a + b,
            TBinaryOp::Sub => a - b,
            TBinaryOp::Mul => a * b,
            _ => a / b,
        });
    }
    let w = t.width().unwrap_or(1);
    let s = t.is_signed();
    let fit = |v: &ConstValue| {
        let (x, sx) = v
            .as_logic()
            .unwrap_or_else(|| (LogicVec::filled(w, Logic::X), false));
        if x.width() == w { x } else { x.resize(w, sx) }
    };
    let (a, b) = (fit(&a), fit(&b));
    let v = match op {
        TBinaryOp::Add => a.add(&b),
        TBinaryOp::Sub => a.sub(&b),
        TBinaryOp::Mul => a.mul(&b),
        TBinaryOp::Div => a.div(&b, s),
        TBinaryOp::Mod => a.rem(&b, s),
        TBinaryOp::And => a.and(&b),
        TBinaryOp::Or => a.or(&b),
        TBinaryOp::Xor => a.xor(&b),
        TBinaryOp::Xnor => a.xnor(&b),
    };
    ConstValue::Int { v, signed: s }
}

impl From<bool> for ConstValue {
    fn from(b: bool) -> Self {
        ConstValue::int(LogicVec::from_u64(1, u64::from(b)), false)
    }
}
