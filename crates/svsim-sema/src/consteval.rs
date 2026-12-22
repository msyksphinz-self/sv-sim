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
//!   `while`、`repeat`、`forever`、`;`。システムタスクの呼び出しは無視する (暫定)。関数の中で
//!   lowering (M1-T10) が診断済みの文 (タイミング制御、NBA、タスク呼び出し、`fork`、`->`) は
//!   [`ConstError::Diagnosed`] (重ねて診断しない)。モジュールの変数への代入は
//!   [`ConstError::Unsupported`]、unpacked 配列の局所変数は [`UNSUPPORTED_ARRAY`] (型検査が `UN0219`)。
//! - **呼び出しの深さの上限** ([`TyOptions::max_call_depth`]、既定 256。ちょうどまで許す、Q-7) と
//!   **入れ子の上限** ([`TyOptions::max_eval_depth`]、既定 3072。式の評価 1 段 = 1、文の実行 1 段 = 2 と
//!   数え、呼び出しをまたいで合計する) のどちらかを超えたら [`ConstError::DepthExceeded`] (R-7)。
//!   Rust の再帰で評価するので、再帰の経路では値を Rust の変数に持たずに値の列 (`vals`) に積み、
//!   1 オペランドの演算 (変換など) の連鎖は反復でたどる。実測 (debug ビルド、`tests/typeck_stack.rs`)
//!   で、上限で止まる最悪の形が約 1.3 MiB、深さ 256 の再帰 (`fact`) が約 1.3 MiB、深さ 2048 の式が
//!   約 0.9〜1.1 MiB (型検査を含む) で、2 MiB のスレッドに収まる。
//! - **燃料** ([`TyOptions::const_fuel`]): 実行した文とループの回数。尽きたら
//!   [`ConstError::FuelExhausted`]。
//!
//! [`TyOptions::max_call_depth`]: crate::typeck::TyOptions::max_call_depth
//! [`TyOptions::max_eval_depth`]: crate::typeck::TyOptions::max_eval_depth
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

/// 定数関数の局所の unpacked 配列 ([`ConstError::Unsupported`] の説明。型検査はこの説明のときだけ
/// `SM` ではなく `UN` (未対応、M3) で診断する)。
pub const UNSUPPORTED_ARRAY: &str = "an unpacked array variable in a constant function";

/// 型検査済みの式 `e` を評価する (plan.md §4.2)。診断はしない (呼び出し側が [`ConstError`] を診断する)。
/// 評価中の注意 ([`ConstNote`]) は捨てる。定数式でなければならない位置の評価は
/// [`eval_const_noted`] を使う。
pub fn eval_const(cx: &TyCx<'_>, e: TExprId) -> Result<ConstValue, ConstError> {
    eval_const_noted(cx, e).0
}

/// 評価は成り立つが、利用者に知らせるべきこと (警告の材料)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConstNote {
    /// `$clog2` の引数が X/Z を含んだ (§20.8.1 は結果を決めていない。結果は X。暫定 [V-10])。
    /// 位置は `$clog2` の呼び出し。
    Clog2Unknown(Span),
}

/// [`eval_const`] と同じだが、評価中の注意 ([`ConstNote`]) も返す。注意は出現順で、同じものは
/// 1 回だけ (定数関数のループの中で何度評価しても 1 個)。呼び出し側が診断する。
pub fn eval_const_noted(
    cx: &TyCx<'_>,
    e: TExprId,
) -> (Result<ConstValue, ConstError>, Vec<ConstNote>) {
    let mut ev = Ev {
        cx,
        frames: Vec::new(),
        fuel: Cell::new(cx.opts.const_fuel),
        depth: 0,
        vals: Vec::new(),
        chain: Vec::new(),
        notes: Vec::new(),
    };
    let r = ev.eval(e);
    (r, ev.notes)
}

struct Frame {
    subr: SubrId,
    locals: HashMap<DeclId, ConstValue>,
}

struct Ev<'c, 'a> {
    cx: &'c TyCx<'a>,
    frames: Vec<Frame>,
    fuel: Cell<u64>,
    /// 今の入れ子の数 (式の評価と文の実行。呼び出しをまたいで合計)。
    depth: u32,
    /// 評価した値の列 ([`Ev::ev`])。
    vals: Vec<ConstValue>,
    /// 1 オペランドの演算の連鎖の作業列 ([`Ev::ev_chain`])。
    chain: Vec<TExprId>,
    /// 評価中の注意 ([`eval_const_noted`])。
    notes: Vec<ConstNote>,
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

// 再帰の経路では `?` の代わりに明示的に `Err` を返す (debug ビルドで一時値がフレームを大きくするため)。
#[allow(clippy::question_mark)]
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

    /// 式を評価する (再帰の本体 [`Ev::ev`] の結果を値の列から取り出す)。
    fn eval(&mut self, e: TExprId) -> R<ConstValue> {
        self.ev(e)?;
        Ok(self.vals.pop().expect("value"))
    }

    /// 式を評価して値を値の列 (`vals`) に積む。式の木の深さ (最大 `max_expr_depth`) だけ再帰するので、
    /// 再帰の経路では値を Rust の変数に持たず (debug ビルドでフレームが大きくなるため)、値の列を使う。
    /// 種類ごとの処理は `#[inline(never)]` の関数 (ノードの ID だけを受け取る) に分ける。
    /// 入れ子の数 (式と文。呼び出しをまたいで合計) が [`TyOptions::max_eval_depth`] を超えたら
    /// [`ConstError::DepthExceeded`]。
    ///
    /// [`TyOptions::max_eval_depth`]: crate::typeck::TyOptions::max_eval_depth
    fn ev(&mut self, e: TExprId) -> R<()> {
        if self.depth >= self.cx.opts.max_eval_depth {
            return self.too_deep(e);
        }
        self.depth += 1;
        let r = match shape(&self.cx.texprs[e].kind) {
            Shape::Two => self.ev2(e),
            Shape::One => self.ev_chain(e),
            _ => self.ev_slow(e),
        };
        self.depth -= 1;
        r
    }

    #[cold]
    #[inline(never)]
    fn too_deep(&self, e: TExprId) -> R<()> {
        Err(ConstError::DepthExceeded(self.cx.texprs[e].span))
    }

    /// `e` を評価する。1 オペランドの演算 (変換・単項・縮約・静的な選択) の連鎖は再帰せずに
    /// 反復でたどり、その下の式だけを [`Ev::ev`] で評価する (入れ子の数を 1 段と数える)。
    #[inline(never)]
    fn ev_chain(&mut self, e: TExprId) -> R<()> {
        let start = self.chain.len();
        let mut cur = e;
        while let Shape::One = shape(&self.cx.texprs[cur].kind) {
            self.chain.push(cur);
            cur = operand1(&self.cx.texprs[cur].kind);
        }
        let r = self.ev(cur);
        if r.is_err() {
            self.chain.truncate(start);
            return r;
        }
        self.finish_chain(start)
    }

    #[inline(never)]
    fn finish_chain(&mut self, start: usize) -> R<()> {
        while self.chain.len() > start {
            let x = self.chain.pop().expect("chain");
            let a = self.vals.pop().expect("value");
            match apply1(self.cx, x, a) {
                Ok(v) => self.vals.push(v),
                Err(err) => {
                    self.chain.truncate(start);
                    return Err(err);
                }
            }
        }
        Ok(())
    }

    /// 2 つのオペランドを順に評価する演算 (2 項演算、シフト、べき、比較、動的な選択)。
    #[inline(never)]
    fn ev2(&mut self, e: TExprId) -> R<()> {
        let (l, r) = operands2(&self.cx.texprs[e].kind);
        if let Err(x) = self.ev_chain(l) {
            return Err(x);
        }
        if let Err(x) = self.ev_chain(r) {
            return Err(x);
        }
        self.finish2(e)
    }

    #[inline(never)]
    fn finish2(&mut self, e: TExprId) -> R<()> {
        let b = self.vals.pop().expect("value");
        let a = self.vals.pop().expect("value");
        let v = apply2(self.cx, e, a, b)?;
        self.vals.push(v);
        Ok(())
    }

    /// その他 (葉、呼び出し、論理演算、`?:`、連結、システム関数)。
    #[inline(never)]
    fn ev_slow(&mut self, e: TExprId) -> R<()> {
        match &self.cx.texprs[e].kind {
            TExprKind::Logical { .. } => self.ev_logical(e),
            TExprKind::Cond { .. } => self.ev_cond(e),
            TExprKind::Concat(_) | TExprKind::Repl { .. } => self.ev_concat(e),
            _ => self.ev_value(e),
        }
    }

    /// 値を返す処理 (葉、呼び出し、システム関数) の結果を値の列に積む。
    #[inline(never)]
    fn ev_value(&mut self, e: TExprId) -> R<()> {
        let v = match shape(&self.cx.texprs[e].kind) {
            Shape::Leaf => self.eval_leaf(e)?,
            Shape::Call => self.eval_call(e)?,
            _ => self.eval_other(e)?,
        };
        self.vals.push(v);
        Ok(())
    }

    /// `&&`、`||` (§11.4.7: 左が確定で結果が決まれば右を評価しない)。
    #[inline(never)]
    fn ev_logical(&mut self, e: TExprId) -> R<()> {
        let TExprKind::Logical { lhs, rhs, .. } = self.cx.texprs[e].kind else {
            unreachable!()
        };
        if let Err(x) = self.ev_chain(lhs) {
            return Err(x);
        }
        if self.logical_decided(e) {
            return Ok(());
        }
        if let Err(x) = self.ev_chain(rhs) {
            return Err(x);
        }
        self.logical_finish(e);
        Ok(())
    }

    /// 左の値で結果が決まれば、左の値を結果に置き換えて真。
    #[inline(never)]
    fn logical_decided(&mut self, e: TExprId) -> bool {
        let TExprKind::Logical { op, .. } = self.cx.texprs[e].kind else {
            unreachable!()
        };
        let a = truth_of(self.vals.last().expect("value"));
        let r = match (op, a) {
            (LogicalOp::And, Logic::L0) => Logic::L0,
            (LogicalOp::Or, Logic::L1) => Logic::L1,
            _ => return false,
        };
        *self.vals.last_mut().expect("value") = ConstValue::int(lv(r), false);
        true
    }

    #[inline(never)]
    fn logical_finish(&mut self, e: TExprId) {
        let TExprKind::Logical { op, .. } = self.cx.texprs[e].kind else {
            unreachable!()
        };
        let b = self.vals.pop().expect("value");
        let a = truth_of(&self.vals.pop().expect("value"));
        self.vals.push(logical(op, a, &b));
    }

    /// `?:` (§11.4.11)。
    #[inline(never)]
    fn ev_cond(&mut self, e: TExprId) -> R<()> {
        let TExprKind::Cond { c, t, e: f } = self.cx.texprs[e].kind else {
            unreachable!()
        };
        if let Err(x) = self.ev_chain(c) {
            return Err(x);
        }
        let cv = truth_of(&self.vals.pop().expect("value"));
        match cv {
            Logic::L1 | Logic::L0 => {
                let r = self.ev_chain(if cv == Logic::L1 { t } else { f });
                if r.is_ok() {
                    // 結果の符号は選んだ枝ではなく式の型 (両辺で決まる。§11.8.1)。
                    let ty = self.cx.texprs[e].ty;
                    let v = self.vals.pop().expect("value");
                    self.vals.push(with_sign_of(v, ty));
                }
                r
            }
            _ => {
                // 両方を評価して合成 ([`cond_merge`])。
                if let Err(x) = self.ev_chain(t) {
                    return Err(x);
                }
                if let Err(x) = self.ev_chain(f) {
                    return Err(x);
                }
                self.cond_finish(e);
                Ok(())
            }
        }
    }

    #[inline(never)]
    fn cond_finish(&mut self, e: TExprId) {
        let b = self.vals.pop().expect("value");
        let a = self.vals.pop().expect("value");
        let ty = self.cx.texprs[e].ty;
        self.vals.push(cond_merge(a, b, ty));
    }

    /// 連結・複製 (§11.4.12)。
    #[inline(never)]
    fn ev_concat(&mut self, e: TExprId) -> R<()> {
        let n = match &self.cx.texprs[e].kind {
            TExprKind::Concat(items) | TExprKind::Repl { items, .. } => items.len(),
            _ => unreachable!(),
        };
        for k in 0..n {
            let it = match &self.cx.texprs[e].kind {
                TExprKind::Concat(items) | TExprKind::Repl { items, .. } => items[k],
                _ => unreachable!(),
            };
            if let Err(x) = self.ev_chain(it) {
                return Err(x);
            }
        }
        self.concat_finish(e, n);
        Ok(())
    }

    #[inline(never)]
    fn concat_finish(&mut self, e: TExprId, n: usize) {
        let x = &self.cx.texprs[e];
        let count = match x.kind {
            TExprKind::Repl { count, .. } => count,
            _ => 1,
        };
        let items = match &x.kind {
            TExprKind::Concat(items) | TExprKind::Repl { items, .. } => items,
            _ => unreachable!(),
        };
        // 回数 0 の複製は評価だけして値に入れない (§11.4.12.1)。
        let parts: Vec<LogicVec> = self
            .vals
            .drain(self.vals.len() - n..)
            .zip(items)
            .filter(|(_, i)| !self.cx.texprs[**i].is_zero_repl())
            .map(|(v, _)| int_of(&v, 1).0)
            .collect();
        if count == 0 {
            self.vals.push(mk_int(LogicVec::filled(1, Logic::X), x.ty));
            return;
        }
        let refs: Vec<&LogicVec> = parts.iter().collect();
        let v = LogicVec::concat(&refs);
        let v = if count == 1 { v } else { v.replicate(count) };
        self.vals.push(mk_int(v, x.ty));
    }

    #[inline(never)]
    fn eval_leaf(&mut self, e: TExprId) -> R<ConstValue> {
        let x = &self.cx.texprs[e];
        match &x.kind {
            TExprKind::Const(c) => Ok(self.cx.consts[*c].clone()),
            TExprKind::Signal(d) => self.read_local(*d, x.span),
            TExprKind::Hier(_) => Err(ConstError::NotConstant(x.span)),
            TExprKind::Select { .. } => Err(ConstError::NotConstant(x.span)),
            _ => Err(ConstError::Diagnosed),
        }
    }

    #[inline(never)]
    fn eval_other(&mut self, e: TExprId) -> R<ConstValue> {
        let x = &self.cx.texprs[e];
        match &x.kind {
            TExprKind::SysCall { func, args } => self.eval_sys(*func, args, x.ty, x.span),
            _ => Err(ConstError::Diagnosed),
        }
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
                // §20.8.1。X/Z を含めば X (暫定 [V-10])。呼び出し側が警告する (`SM0124`)。
                let r = match v.clog2() {
                    Some(n) => LogicVec::from_u64(32, u64::from(n)),
                    None => {
                        let note = ConstNote::Clog2Unknown(span);
                        if !self.notes.contains(&note) {
                            self.notes.push(note);
                        }
                        LogicVec::filled(32, Logic::X)
                    }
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
                return Err(ConstError::Unsupported(m.decls[*d].span, UNSUPPORTED_ARRAY));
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
        // 文の実行はフレームが式の評価より大きいので 2 と数える。
        if self.depth + 1 >= self.cx.opts.max_eval_depth {
            return Err(ConstError::DepthExceeded(st.span));
        }
        self.depth += 2;
        let r = match &st.kind {
            StmtKind::Null | StmtKind::SysTask { .. } | StmtKind::ExprStmt(_) => Ok(()),
            StmtKind::Block { par, stmts, .. } => self.exec_block(*par, stmts, st.span),
            StmtKind::If { arms, else_stmt } => self.exec_if(arms, *else_stmt, st.span),
            StmtKind::Error => Err(ConstError::Diagnosed),
            _ => self.exec_other(s),
        };
        self.depth -= 2;
        r
    }

    #[inline(never)]
    fn exec_block(&mut self, par: bool, stmts: &[StmtId], _span: Span) -> R<()> {
        if par {
            return Err(ConstError::Diagnosed); // 関数の中の fork は SM0016 (T10) 済み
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
                    // 関数の中の NBA (UN0217)・代入内遅延 (SM0016) は lowering (T10) が診断済み。
                    return Err(ConstError::Diagnosed);
                }
                self.exec_assign(*lhs, *rhs, st.span)
            }
            StmtKind::Case { kind, sel, items } => self.exec_case(*kind, *sel, items, st.span),
            StmtKind::For { .. }
            | StmtKind::While { .. }
            | StmtKind::Repeat { .. }
            | StmtKind::Forever { .. } => self.exec_loop(s),
            // 関数の中のタイミング制御 (SM0016)・`->` (UN0217)・タスク呼び出し (SM0017) は lowering
            // (T10) が診断済み。重ねて診断しない。
            StmtKind::Timed { .. }
            | StmtKind::Wait { .. }
            | StmtKind::Trigger { .. }
            | StmtKind::TaskCall { .. } => Err(ConstError::Diagnosed),
            // 関数の中の手続き的連続代入は lowering が SM0034 で診断済み (重ねて診断しない)。
            StmtKind::ProcCont { .. } | StmtKind::ProcContEnd { .. } => Err(ConstError::Diagnosed),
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

/// `eval` の振り分け。
#[derive(Clone, Copy)]
enum Shape {
    Two,
    One,
    Leaf,
    Call,
    Other,
}

fn shape(k: &TExprKind) -> Shape {
    match k {
        TExprKind::Binary { .. }
        | TExprKind::Shift { .. }
        | TExprKind::Pow { .. }
        | TExprKind::Compare { .. }
        | TExprKind::Select {
            sel: SelectKind::BitsDyn { .. },
            ..
        } => Shape::Two,
        TExprKind::Unary { .. }
        | TExprKind::LogNot { .. }
        | TExprKind::Reduce { .. }
        | TExprKind::Conv { .. }
        | TExprKind::MinTypMax { .. }
        | TExprKind::Select {
            sel: SelectKind::BitsConst { .. },
            ..
        } => Shape::One,
        TExprKind::Const(_)
        | TExprKind::Signal(_)
        | TExprKind::Hier(_)
        | TExprKind::Error
        | TExprKind::Select { .. } => Shape::Leaf,
        TExprKind::Call { .. } => Shape::Call,
        _ => Shape::Other,
    }
}

fn operands2(k: &TExprKind) -> (TExprId, TExprId) {
    match *k {
        TExprKind::Binary { lhs, rhs, .. } | TExprKind::Compare { lhs, rhs, .. } => (lhs, rhs),
        TExprKind::Shift { value, amount, .. } => (value, amount),
        TExprKind::Pow { base, exp } => (base, exp),
        TExprKind::Select {
            base,
            sel: SelectKind::BitsDyn { lo, .. },
        } => (base, lo),
        _ => unreachable!("operands2"),
    }
}

fn operand1(k: &TExprKind) -> TExprId {
    match *k {
        TExprKind::Unary { arg, .. }
        | TExprKind::LogNot { arg }
        | TExprKind::Reduce { arg, .. }
        | TExprKind::Conv { arg, .. }
        | TExprKind::MinTypMax { chosen: arg }
        | TExprKind::Select { base: arg, .. } => arg,
        _ => unreachable!("operand1"),
    }
}

/// 整数の値 (実数は X とみなす。型検査済みなので起きない)。
fn int_of(v: &ConstValue, w: u32) -> (LogicVec, bool) {
    v.as_logic()
        .unwrap_or_else(|| (LogicVec::filled(w.max(1), Logic::X), false))
}

fn real_of(v: &ConstValue) -> f64 {
    match v {
        ConstValue::Real(f) => *f,
        o => o.as_logic().map_or(0.0, |(v, s)| v.to_f64(s)),
    }
}

/// 型 `t` の整数の値にする (幅が型と違っても panic しないよう合わせる)。
fn mk_int(v: LogicVec, t: VType) -> ConstValue {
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

fn fit_to(v: LogicVec, w: u32, s: bool) -> LogicVec {
    if v.width() == w { v } else { v.resize(w, s) }
}

/// 1 オペランドの演算 (オペランドは評価済み)。
#[inline(never)]
fn apply1(cx: &TyCx<'_>, e: TExprId, v: ConstValue) -> R<ConstValue> {
    let x = &cx.texprs[e];
    let t = x.ty;
    let w = t.width().unwrap_or(1);
    Ok(match x.kind {
        TExprKind::Unary { op, .. } => {
            if t == VType::Real {
                let f = real_of(&v);
                ConstValue::Real(if op == TUnaryOp::Minus { -f } else { f })
            } else {
                let a = fit_to(int_of(&v, w).0, w, false);
                mk_int(
                    match op {
                        TUnaryOp::Plus => a,
                        TUnaryOp::Minus => a.neg(),
                        TUnaryOp::BitNot => !&a,
                    },
                    t,
                )
            }
        }
        TExprKind::LogNot { .. } => ConstValue::int(lv(truth_of(&v).not()), false),
        TExprKind::Reduce { op, .. } => {
            let a = int_of(&v, 1).0;
            let r = match op {
                ReduceOp::And => a.reduce_and(),
                ReduceOp::Nand => a.reduce_nand(),
                ReduceOp::Or => a.reduce_or(),
                ReduceOp::Nor => a.reduce_nor(),
                ReduceOp::Xor => a.reduce_xor(),
                ReduceOp::Xnor => a.reduce_xnor(),
            };
            ConstValue::int(lv(r), false)
        }
        TExprKind::Conv { .. } => conv(x, v),
        TExprKind::MinTypMax { .. } => with_sign_of(v, x.ty),
        TExprKind::Select {
            sel: SelectKind::BitsConst { lo, width },
            ..
        } => mk_int(int_of(&v, 1).0.get_slice(width, Index::Value(lo)), t),
        _ => return Err(ConstError::Diagnosed),
    })
}

/// 2 オペランドの演算 (オペランドは評価済み)。
#[inline(never)]
fn apply2(cx: &TyCx<'_>, e: TExprId, a: ConstValue, b: ConstValue) -> R<ConstValue> {
    let x = &cx.texprs[e];
    let t = x.ty;
    let w = t.width().unwrap_or(1);
    Ok(match x.kind {
        TExprKind::Binary { .. } => binop(x, a, b),
        TExprKind::Shift { op, .. } => {
            let (v, sv) = int_of(&a, w);
            let v = fit_to(v, w, sv);
            let n = int_of(&b, 1).0;
            mk_int(
                match op {
                    ShiftOp::Shl | ShiftOp::AShl => v.shl(&n),
                    ShiftOp::Shr => v.shr(&n),
                    ShiftOp::AShr => v.ashr(&n, t.is_signed()),
                },
                t,
            )
        }
        TExprKind::Pow { exp, .. } => {
            if t == VType::Real {
                ConstValue::Real(real_of(&a).powf(real_of(&b)))
            } else {
                let (v, sv) = int_of(&a, w);
                let v = fit_to(v, w, sv);
                let (n, sn) = int_of(&b, 1);
                let sn = sn && cx.texprs[exp].ty.is_signed();
                mk_int(v.pow(t.is_signed(), &n, sn), t)
            }
        }
        TExprKind::Compare {
            op, lhs, signed, ..
        } => compare(op, cx.texprs[lhs].ty, signed, &a, &b),
        TExprKind::Select {
            sel: SelectKind::BitsDyn { lo, width },
            ..
        } => {
            let v = int_of(&a, 1).0;
            let (i, si) = int_of(&b, 1);
            let si = si && cx.texprs[lo].ty.is_signed();
            mk_int(v.get_slice(width, i.index_value(si)), t)
        }
        _ => return Err(ConstError::Diagnosed),
    })
}

/// 比較 (§11.4.4、§11.4.5)。
#[inline(never)]
fn compare(op: CompareOp, lt: VType, s: bool, a: &ConstValue, b: &ConstValue) -> ConstValue {
    let res = if lt == VType::Real {
        let (a, b) = (real_of(a), real_of(b));
        Logic::from(match op {
            CompareOp::Eq | CompareOp::CaseEq => a == b,
            CompareOp::Ne | CompareOp::CaseNe => a != b,
            CompareOp::Lt => a < b,
            CompareOp::Le => a <= b,
            CompareOp::Gt => a > b,
            CompareOp::Ge => a >= b,
        })
    } else {
        let (a, sa) = int_of(a, 1);
        let (b, sb) = int_of(b, 1);
        let w = a.width().max(b.width());
        let a = fit_to(a, w, sa);
        let b = fit_to(b, w, sb);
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
    ConstValue::int(lv(res), false)
}

fn logical(op: LogicalOp, a: Logic, b: &ConstValue) -> ConstValue {
    let b = truth_of(b);
    ConstValue::int(
        lv(match op {
            LogicalOp::And => a.and(b),
            LogicalOp::Or => a.or(b),
        }),
        false,
    )
}

/// 値はそのままで、符号だけ型 `ty` のものにする。
fn with_sign_of(v: ConstValue, ty: VType) -> ConstValue {
    match v {
        ConstValue::Int { v, .. } => ConstValue::Int {
            v,
            signed: ty.is_signed(),
        },
        v => v,
    }
}

/// `?:` の条件が X/Z のときの合成 (§11.4.11)。実数は、両辺が等しければその値、
/// 等しくなければ 0.0 (型の既定値、表 7-1)。
fn cond_merge(a: ConstValue, b: ConstValue, ty: VType) -> ConstValue {
    if ty == VType::Real {
        return match (a, b) {
            (ConstValue::Real(a), ConstValue::Real(b)) if a == b => ConstValue::Real(a),
            _ => ConstValue::Real(0.0),
        };
    }
    let w = ty.width().unwrap_or(1);
    let (a, sa) = int_of(&a, w);
    let (b, sb) = int_of(&b, w);
    mk_int(fit_to(a, w, sa).cond_merge(&fit_to(b, w, sb)), ty)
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
