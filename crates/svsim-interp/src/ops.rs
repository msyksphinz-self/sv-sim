//! 演算の実行 (層 1/層 2 の呼び分け。plan.md §6.6、M1-T15a)。
//!
//! [`eval_op`] は `Inst::Op` の 1 回分を、作業領域 (interp のワード列) に読み込んだオペランドから計算して
//! 結果のワード列に書く。値の配置は M0 の契約 (4 値は aval/bval のプレーン分離、2 値は 1 プレーン、
//! 実数は `f64` のビット列 1 ワード)。
//!
//! # 層の呼び分け (plan.md §6.6)
//! 結果と全オペランドの幅が 1〜64 なら層 1 (`L64`/`u64` と `_l64` 関数)、それ以外は層 2 のスライス
//! カーネル (`LogicRef`/`BitRef` のビュー) を呼ぶ。どちらの層も M0 で同じ規則に従うことを確かめてあり、
//! exec_width のテストで同じ演算を幅だけ変えて照合する。
//!
//! # 2 値と 4 値の混在 (svsim-logic のクレート doc「2 値と 4 値の混在」規則 1)
//! オペランドのどれか (自己決定のものを含む) が 4 値なら、その演算は 4 値のカーネルで評価する。2 値の
//! オペランドは bval = 0 のプレーン (`zeros`) を付けて 4 値として読む。全オペランドが 2 値なら 2 値の
//! カーネルで評価し、結果の型が 4 値なら bval = 0 にする。
//!
//! # 型の前提
//! 型は検証器 (svsim-mir `verify`、ir.rs の [`MirOp`] の doc) を通ったものとする。合わない型 (検証器を
//! 通っていない MIR) では panic しうる。

use svsim_logic::ops::{
    arith, bitwise, compare, cond, edge, logical, reduce, resize, select, shift,
};
use svsim_logic::real::{from_f64_round, from_f64_round2, to_f64, to_f64_2};
use svsim_logic::{BitMut, BitRef, L64, Logic, LogicMut, LogicRef, Scratch, words_for};
use svsim_mir::{EdgeFilter, MirOp, ReduceOp, VType};

/// 作業領域に読み込んだ値 1 個 (`ins[at .. at + ty.storage_words()]`)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Val {
    /// 型。
    pub ty: VType,
    /// 作業領域の中の先頭のワード位置。
    pub at: usize,
}

impl Val {
    /// ワード数。
    #[inline]
    pub fn words(self) -> usize {
        self.ty.storage_words() as usize
    }

    /// 整数の幅 (整数でなければ 0)。
    #[inline]
    pub fn width(self) -> u32 {
        self.ty.width().unwrap_or(0)
    }

    /// 4 値の整数か。
    #[inline]
    pub fn four(self) -> bool {
        self.ty.is_four_state()
    }
}

// ---------------------------------------------------------------------------------------------
// 読み出しの補助
// ---------------------------------------------------------------------------------------------

/// 幅 ≤ 64 の整数を 4 値として読む (2 値なら bval = 0)。
#[inline]
pub fn l64(ins: &[u64], v: Val) -> L64 {
    if v.width() == 0 {
        return L64::ZERO;
    }
    L64 {
        a: ins[v.at],
        b: if v.four() { ins[v.at + 1] } else { 0 },
    }
}

/// 幅 ≤ 64 の 2 値の整数を読む。
#[inline]
pub fn u64v(ins: &[u64], v: Val) -> u64 {
    if v.width() == 0 { 0 } else { ins[v.at] }
}

/// 任意幅の整数を 4 値のビューとして読む (2 値なら bval は `zeros`)。
#[inline]
pub fn lref<'a>(ins: &'a [u64], zeros: &'a [u64], v: Val) -> LogicRef<'a> {
    let w = v.width();
    let nw = words_for(w);
    if v.four() {
        LogicRef::from_planar(w, &ins[v.at..v.at + 2 * nw])
    } else {
        LogicRef::new(w, &ins[v.at..v.at + nw], &zeros[..nw])
    }
}

/// 任意幅の 2 値の整数のビュー。
#[inline]
pub fn bref(ins: &[u64], v: Val) -> BitRef<'_> {
    let w = v.width();
    BitRef::new(w, &ins[v.at..v.at + words_for(w)])
}

/// 実数を読む。
#[inline]
pub fn real(ins: &[u64], v: Val) -> f64 {
    f64::from_bits(ins[v.at])
}

/// 値の真理値 (§12.4。実数は 0.0 以外が真)。
pub fn truth_of(ins: &[u64], zeros: &[u64], v: Val) -> Logic {
    match v.ty {
        VType::Real => {
            if real(ins, v) != 0.0 {
                Logic::L1
            } else {
                Logic::L0
            }
        }
        VType::Int { width, .. } if (1..=64).contains(&width) => {
            logical::truth_l64(l64(ins, v), width)
        }
        VType::Int { width, .. } if width > 64 => logical::truth(lref(ins, zeros, v)),
        // 幅 0・イベント・値なし (検証器を通った MIR では来ない)。
        _ => Logic::L0,
    }
}

/// 1 ビットの結果を書く (2 値の結果に X/Z は来ない前提。来たら 0)。
#[inline]
pub fn put_logic(out: &mut [u64], ty: VType, v: Logic) {
    if ty.is_four_state() {
        out[0] = u64::from(v.aval());
        out[1] = u64::from(v.bval());
    } else {
        out[0] = u64::from(v.to_two_state());
    }
}

/// 層 1 の 4 値の結果を書く (結果が 2 値なら X/Z → 0)。
#[inline]
fn put_l64(out: &mut [u64], ty: VType, v: L64) {
    if ty.is_four_state() {
        out[0] = v.a;
        out[1] = v.b;
    } else {
        out[0] = v.to_two_state();
    }
}

/// 層 1 の 2 値の結果を書く (結果が 4 値なら bval = 0)。
#[inline]
fn put_u64(out: &mut [u64], ty: VType, v: u64) {
    out[0] = v;
    if ty.is_four_state() {
        out[1] = 0;
    }
}

/// 4 値のプレーン分離のワード列 `src` (`[a.., b..]`) を 2 値にして `dst` に書く (§6.11.2: X/Z → 0)。
pub fn to_two_state_words(dst: &mut [u64], src: &[u64]) {
    let (a, b) = src.split_at(dst.len());
    for ((d, &a), &b) in dst.iter_mut().zip(a).zip(b) {
        *d = a & !b;
    }
}

/// 結果の型が 4 値なら、aval のプレーンに書いた 2 値の結果の bval を 0 にする。
#[inline]
fn finish2(out: &mut [u64], ty: VType) {
    if ty.is_four_state() {
        let nw = words_for(ty.width().unwrap_or(0));
        out[nw..2 * nw].fill(0);
    }
}

/// 結果のビュー (4 値)。
#[inline]
fn lmut(out: &mut [u64], w: u32) -> LogicMut<'_> {
    LogicMut::from_planar(w, &mut out[..2 * words_for(w)])
}

/// 結果のビュー (2 値。結果の型が 4 値なら aval のプレーン)。
#[inline]
fn bmut(out: &mut [u64], w: u32) -> BitMut<'_> {
    BitMut::new(w, &mut out[..words_for(w)])
}

/// 実数の結果を書く。
#[inline]
fn put_real(out: &mut [u64], v: f64) {
    out[0] = v.to_bits();
}

// ---------------------------------------------------------------------------------------------
// 演算
// ---------------------------------------------------------------------------------------------

/// 演算の評価の文脈。
struct Cx<'a> {
    ins: &'a [u64],
    zeros: &'a [u64],
    args: &'a [Val],
    /// 4 値で評価するか (オペランドのどれかが 4 値。規則 1)。
    dom4: bool,
    /// 層 1 で評価するか (結果と全オペランドの幅が 1〜64)。
    small: bool,
    /// 結果の型。
    ty: VType,
    /// 結果の幅 (整数でなければ 0)。
    w: u32,
}

impl Cx<'_> {
    fn a(&self, i: usize) -> Val {
        self.args[i]
    }
    fn l(&self, i: usize) -> L64 {
        l64(self.ins, self.args[i])
    }
    fn u(&self, i: usize) -> u64 {
        u64v(self.ins, self.args[i])
    }
    fn lr(&self, i: usize) -> LogicRef<'_> {
        lref(self.ins, self.zeros, self.args[i])
    }
    fn br(&self, i: usize) -> BitRef<'_> {
        bref(self.ins, self.args[i])
    }
    fn r(&self, i: usize) -> f64 {
        real(self.ins, self.args[i])
    }
}

/// `zeros` に必要な長さ (オペランドの最大のワード数)。
pub fn zeros_needed(args: &[Val]) -> usize {
    args.iter().map(|v| words_for(v.width())).max().unwrap_or(0)
}

/// `Inst::Op` を 1 回評価する (IEEE 1800-2023 §11.4)。
///
/// - `args` は作業領域 `ins` に読み込んだオペランド (選択は適用済み)。
/// - `zeros` は 0 のワード列で、長さは [`zeros_needed`] 以上。
/// - `out` は結果のワード列 (長さ `ty.storage_words()`)。中身は上書きする。
/// - `s` は層 2 の乗除算・べき乗の作業領域。
pub fn eval_op(
    op: MirOp,
    args: &[Val],
    ins: &[u64],
    zeros: &[u64],
    ty: VType,
    out: &mut [u64],
    s: &mut Scratch,
) {
    let w = ty.width().unwrap_or(0);
    let dom4 = args.iter().any(|v| v.four());
    let small = ((ty.is_int() && (1..=64).contains(&w)) || !ty.is_int())
        && args
            .iter()
            .all(|v| !v.ty.is_int() || (1..=64).contains(&v.width()));
    let c = Cx {
        ins,
        zeros,
        args,
        dom4,
        small,
        ty,
        w,
    };
    match op {
        MirOp::Copy => copy_val(&c, out),
        MirOp::Not => {
            if c.small {
                if c.dom4 {
                    put_l64(out, ty, bitwise::not_l64(c.l(0), w));
                } else {
                    put_u64(out, ty, bitwise::not2_l64(c.u(0), w));
                }
            } else if c.dom4 {
                bitwise::not(lmut(out, w), c.lr(0));
            } else {
                bitwise::not2(bmut(out, w), c.br(0));
                finish2(out, ty);
            }
        }
        MirOp::Neg => {
            if ty == VType::Real {
                put_real(out, -c.r(0));
            } else if c.small {
                if c.dom4 {
                    put_l64(out, ty, arith::neg_l64(c.l(0), w));
                } else {
                    put_u64(out, ty, arith::neg2_l64(c.u(0), w));
                }
            } else if c.dom4 {
                arith::neg(lmut(out, w), c.lr(0));
            } else {
                arith::neg2(bmut(out, w), c.br(0));
                finish2(out, ty);
            }
        }
        MirOp::Add | MirOp::Sub | MirOp::Mul | MirOp::Div { .. } if ty == VType::Real => {
            let (x, y) = (c.r(0), c.r(1));
            // §11.4.3: 実数の演算は IEEE 754 の倍精度 (0 除算は ±∞/NaN)。
            let v = match op {
                MirOp::Add => x + y,
                MirOp::Sub => x - y,
                MirOp::Mul => x * y,
                _ => x / y,
            };
            put_real(out, v);
        }
        MirOp::Add
        | MirOp::Sub
        | MirOp::Mul
        | MirOp::Div { .. }
        | MirOp::Rem { .. }
        | MirOp::And
        | MirOp::Or
        | MirOp::Xor
        | MirOp::Xnor => binary(&c, op, out, s),
        MirOp::Pow { .. } if ty == VType::Real => put_real(out, c.r(0).powf(c.r(1))),
        MirOp::Pow {
            base_signed,
            exp_signed,
        } => pow(&c, base_signed, exp_signed, out, s),
        MirOp::Shl | MirOp::Shr | MirOp::Ashr { .. } => shift_op(&c, op, out),
        MirOp::Eq
        | MirOp::Ne
        | MirOp::Lt { .. }
        | MirOp::Le { .. }
        | MirOp::Gt { .. }
        | MirOp::Ge { .. } => put_logic(out, ty, compare_op(&c, op)),
        MirOp::CaseEq | MirOp::CaseNe => {
            let eq = case_eq(&c);
            let r = if matches!(op, MirOp::CaseEq) { eq } else { !eq };
            put_logic(out, ty, if r { Logic::L1 } else { Logic::L0 });
        }
        MirOp::Truth => put_logic(out, ty, truth_of(ins, zeros, c.a(0))),
        MirOp::LogNot => put_logic(out, ty, truth_of(ins, zeros, c.a(0)).not()),
        MirOp::LogAnd | MirOp::LogOr => {
            // §11.4.7: 両方を評価した形 (短絡は MIR の分岐で表す。R-8)。
            let x = truth_of(ins, zeros, c.a(0));
            let y = truth_of(ins, zeros, c.a(1));
            let r = if matches!(op, MirOp::LogAnd) {
                x.and(y)
            } else {
                x.or(y)
            };
            put_logic(out, ty, r);
        }
        MirOp::Reduce(r) => put_logic(out, ty, reduce_op(&c, r)),
        MirOp::Cond => cond_op(&c, out),
        MirOp::Concat => concat_op(&c, out),
        MirOp::Repl { count } => repl_op(&c, count, out),
        MirOp::Extend { signed } => resize_op(&c, signed, out),
        MirOp::Truncate => resize_op(&c, false, out),
        MirOp::ToReal { signed } => {
            // §6.12.1: X/Z のビットは 0 として変換する [要VCS確認 V-14]。
            let a = c.a(0);
            let v = if a.four() {
                to_f64(c.lr(0), signed)
            } else {
                to_f64_2(c.br(0), signed)
            };
            put_real(out, v);
        }
        MirOp::RealToInt => {
            // §6.12.1: 最も近い整数に丸める (ちょうど半分は 0 から遠い方)。
            let v = c.r(0);
            if ty.is_four_state() {
                let _ = from_f64_round(lmut(out, w), v);
            } else {
                let _ = from_f64_round2(bmut(out, w), v);
            }
        }
        MirOp::ToFourState => {
            // 2 値 → 4 値: bval = 0。
            let nw = words_for(w);
            let a = c.a(0);
            out[..nw].copy_from_slice(&ins[a.at..a.at + nw]);
            out[nw..2 * nw].fill(0);
        }
        MirOp::ToTwoState => {
            // §6.11.2: X/Z → 0。
            let nw = words_for(w);
            let a = c.a(0);
            if a.four() {
                to_two_state_words(&mut out[..nw], &ins[a.at..a.at + 2 * nw]);
            } else {
                out[..nw].copy_from_slice(&ins[a.at..a.at + nw]);
            }
        }
        MirOp::EdgeMatch(e) => {
            let hit = edge_match(&c, e);
            put_logic(out, ty, if hit { Logic::L1 } else { Logic::L0 });
        }
    }
}

/// `Copy` (と `$signed`/`$unsigned`、§11.7): ワード列を写す。
fn copy_val(c: &Cx<'_>, out: &mut [u64]) {
    let a = c.a(0);
    let n = a.words();
    if a.ty.is_four_state() == c.ty.is_four_state() || !c.ty.is_int() {
        out[..n].copy_from_slice(&c.ins[a.at..a.at + n]);
    } else if c.ty.is_four_state() {
        // 2 値 → 4 値 (検証器を通った MIR では来ないが、同じ値として扱う)。
        out[..n].copy_from_slice(&c.ins[a.at..a.at + n]);
        out[n..2 * n].fill(0);
    } else {
        let nw = words_for(c.w);
        to_two_state_words(&mut out[..nw], &c.ins[a.at..a.at + 2 * nw]);
    }
}

/// 文脈決定の 2 項演算 (§11.4.3 算術、§11.4.8 ビット演算)。
fn binary(c: &Cx<'_>, op: MirOp, out: &mut [u64], s: &mut Scratch) {
    let (w, ty) = (c.w, c.ty);
    if c.small {
        if c.dom4 {
            let (x, y) = (c.l(0), c.l(1));
            let r = match op {
                MirOp::Add => arith::add_l64(x, y, w),
                MirOp::Sub => arith::sub_l64(x, y, w),
                MirOp::Mul => arith::mul_l64(x, y, w),
                MirOp::Div { signed } => arith::div_l64(x, y, w, signed),
                MirOp::Rem { signed } => arith::rem_l64(x, y, w, signed),
                MirOp::And => bitwise::and_l64(x, y, w),
                MirOp::Or => bitwise::or_l64(x, y, w),
                MirOp::Xor => bitwise::xor_l64(x, y, w),
                MirOp::Xnor => bitwise::xnor_l64(x, y, w),
                _ => unreachable!("binary: {op:?}"),
            };
            put_l64(out, ty, r);
        } else {
            let (x, y) = (c.u(0), c.u(1));
            let r = match op {
                MirOp::Add => arith::add2_l64(x, y, w),
                MirOp::Sub => arith::sub2_l64(x, y, w),
                MirOp::Mul => arith::mul2_l64(x, y, w),
                MirOp::Div { signed } => arith::div2_l64(x, y, w, signed),
                MirOp::Rem { signed } => arith::rem2_l64(x, y, w, signed),
                MirOp::And => bitwise::and2_l64(x, y, w),
                MirOp::Or => bitwise::or2_l64(x, y, w),
                MirOp::Xor => bitwise::xor2_l64(x, y, w),
                MirOp::Xnor => bitwise::xnor2_l64(x, y, w),
                _ => unreachable!("binary: {op:?}"),
            };
            put_u64(out, ty, r);
        }
    } else if c.dom4 {
        let (x, y) = (c.lr(0), c.lr(1));
        let d = lmut(out, w);
        match op {
            MirOp::Add => arith::add(d, x, y),
            MirOp::Sub => arith::sub(d, x, y),
            MirOp::Mul => arith::mul(d, x, y, s),
            MirOp::Div { signed } => arith::div(d, x, y, signed, s),
            MirOp::Rem { signed } => arith::rem(d, x, y, signed, s),
            MirOp::And => bitwise::and(d, x, y),
            MirOp::Or => bitwise::or(d, x, y),
            MirOp::Xor => bitwise::xor(d, x, y),
            MirOp::Xnor => bitwise::xnor(d, x, y),
            _ => unreachable!("binary: {op:?}"),
        }
    } else {
        let (x, y) = (c.br(0), c.br(1));
        let d = bmut(out, w);
        match op {
            MirOp::Add => arith::add2(d, x, y),
            MirOp::Sub => arith::sub2(d, x, y),
            MirOp::Mul => arith::mul2(d, x, y, s),
            MirOp::Div { signed } => arith::div2(d, x, y, signed, s),
            MirOp::Rem { signed } => arith::rem2(d, x, y, signed, s),
            MirOp::And => bitwise::and2(d, x, y),
            MirOp::Or => bitwise::or2(d, x, y),
            MirOp::Xor => bitwise::xor2(d, x, y),
            MirOp::Xnor => bitwise::xnor2(d, x, y),
            _ => unreachable!("binary: {op:?}"),
        }
        finish2(out, ty);
    }
}

/// `**` (§11.4.3、表 11-4)。指数は自己決定。
fn pow(c: &Cx<'_>, bs: bool, es: bool, out: &mut [u64], s: &mut Scratch) {
    let (w, ty) = (c.w, c.ty);
    let ew = c.a(1).width();
    if c.small {
        if c.dom4 {
            put_l64(out, ty, arith::pow_l64(c.l(0), w, bs, c.l(1), ew, es));
        } else {
            put_u64(out, ty, arith::pow2_l64(c.u(0), w, bs, c.u(1), ew, es));
        }
    } else if c.dom4 {
        arith::pow(lmut(out, w), c.lr(0), bs, c.lr(1), es, s);
    } else {
        arith::pow2(bmut(out, w), c.br(0), bs, c.br(1), es, s);
        finish2(out, ty);
    }
}

/// シフト (§11.4.10)。シフト量は自己決定 (符号なしとして扱う)。
fn shift_op(c: &Cx<'_>, op: MirOp, out: &mut [u64]) {
    let (w, ty) = (c.w, c.ty);
    if c.small {
        if c.dom4 {
            let (x, n) = (c.l(0), c.l(1));
            let r = match op {
                MirOp::Shl => shift::shl_l64(x, w, n),
                MirOp::Shr => shift::shr_l64(x, w, n),
                MirOp::Ashr { signed } => shift::ashr_l64(x, w, n, signed),
                _ => unreachable!("shift: {op:?}"),
            };
            put_l64(out, ty, r);
        } else {
            let (x, n) = (c.u(0), c.u(1));
            let r = match op {
                MirOp::Shl => shift::shl2_l64(x, w, n),
                MirOp::Shr => shift::shr2_l64(x, w, n),
                MirOp::Ashr { signed } => shift::ashr2_l64(x, w, n, signed),
                _ => unreachable!("shift: {op:?}"),
            };
            put_u64(out, ty, r);
        }
    } else if c.dom4 {
        let (x, n) = (c.lr(0), c.lr(1));
        let d = lmut(out, w);
        match op {
            MirOp::Shl => shift::shl(d, x, n),
            MirOp::Shr => shift::shr(d, x, n),
            MirOp::Ashr { signed } => shift::ashr(d, x, n, signed),
            _ => unreachable!("shift: {op:?}"),
        }
    } else {
        let (x, n) = (c.br(0), c.br(1));
        let d = bmut(out, w);
        match op {
            MirOp::Shl => shift::shl2(d, x, n),
            MirOp::Shr => shift::shr2(d, x, n),
            MirOp::Ashr { signed } => shift::ashr2(d, x, n, signed),
            _ => unreachable!("shift: {op:?}"),
        }
        finish2(out, ty);
    }
}

/// 比較 (§11.4.4、§11.4.5)。実数どうしは `f64` で比べる。
fn compare_op(c: &Cx<'_>, op: MirOp) -> Logic {
    let b = |x: bool| if x { Logic::L1 } else { Logic::L0 };
    if c.a(0).ty == VType::Real {
        let (x, y) = (c.r(0), c.r(1));
        return b(match op {
            MirOp::Eq => x == y,
            MirOp::Ne => x != y,
            MirOp::Lt { .. } => x < y,
            MirOp::Le { .. } => x <= y,
            MirOp::Gt { .. } => x > y,
            MirOp::Ge { .. } => x >= y,
            _ => unreachable!("compare: {op:?}"),
        });
    }
    let w = c.a(0).width();
    if c.small {
        if c.dom4 {
            let (x, y) = (c.l(0), c.l(1));
            match op {
                MirOp::Eq => compare::eq_l64(x, y, w),
                MirOp::Ne => compare::ne_l64(x, y, w),
                MirOp::Lt { signed } => compare::lt_l64(x, y, w, signed),
                MirOp::Le { signed } => compare::le_l64(x, y, w, signed),
                MirOp::Gt { signed } => compare::gt_l64(x, y, w, signed),
                MirOp::Ge { signed } => compare::ge_l64(x, y, w, signed),
                _ => unreachable!("compare: {op:?}"),
            }
        } else {
            let (x, y) = (c.u(0), c.u(1));
            b(match op {
                MirOp::Eq => compare::eq2_l64(x, y, w),
                MirOp::Ne => compare::ne2_l64(x, y, w),
                MirOp::Lt { signed } => compare::lt2_l64(x, y, w, signed),
                MirOp::Le { signed } => compare::le2_l64(x, y, w, signed),
                MirOp::Gt { signed } => compare::gt2_l64(x, y, w, signed),
                MirOp::Ge { signed } => compare::ge2_l64(x, y, w, signed),
                _ => unreachable!("compare: {op:?}"),
            })
        }
    } else {
        // 層 2 は 4 値のカーネルだけを使う (2 値は bval = 0 のビュー。結果は既知になる)。
        let (x, y) = (c.lr(0), c.lr(1));
        match op {
            MirOp::Eq => compare::eq(x, y),
            MirOp::Ne => compare::ne(x, y),
            MirOp::Lt { signed } => compare::lt(x, y, signed),
            MirOp::Le { signed } => compare::le(x, y, signed),
            MirOp::Gt { signed } => compare::gt(x, y, signed),
            MirOp::Ge { signed } => compare::ge(x, y, signed),
            _ => unreachable!("compare: {op:?}"),
        }
    }
}

/// `===` (§11.4.5)。X/Z もそのまま比べる。
fn case_eq(c: &Cx<'_>) -> bool {
    let w = c.a(0).width();
    if c.small {
        compare::case_eq_l64(c.l(0), c.l(1), w)
    } else {
        compare::case_eq(c.lr(0), c.lr(1))
    }
}

/// 縮約 (§11.4.9)。
fn reduce_op(c: &Cx<'_>, r: ReduceOp) -> Logic {
    let a = c.a(0);
    let w = a.width();
    if (1..=64).contains(&w) {
        let x = c.l(0);
        match r {
            ReduceOp::And => reduce::reduce_and_l64(x, w),
            ReduceOp::Nand => reduce::reduce_nand_l64(x, w),
            ReduceOp::Or => reduce::reduce_or_l64(x, w),
            ReduceOp::Nor => reduce::reduce_nor_l64(x, w),
            ReduceOp::Xor => reduce::reduce_xor_l64(x, w),
            ReduceOp::Xnor => reduce::reduce_xnor_l64(x, w),
        }
    } else if a.four() {
        let x = c.lr(0);
        match r {
            ReduceOp::And => reduce::reduce_and(x),
            ReduceOp::Nand => reduce::reduce_nand(x),
            ReduceOp::Or => reduce::reduce_or(x),
            ReduceOp::Nor => reduce::reduce_nor(x),
            ReduceOp::Xor => reduce::reduce_xor(x),
            ReduceOp::Xnor => reduce::reduce_xnor(x),
        }
    } else {
        let x = c.br(0);
        let v = match r {
            ReduceOp::And => reduce::reduce_and2(x),
            ReduceOp::Nand => reduce::reduce_nand2(x),
            ReduceOp::Or => reduce::reduce_or2(x),
            ReduceOp::Nor => reduce::reduce_nor2(x),
            ReduceOp::Xor => reduce::reduce_xor2(x),
            ReduceOp::Xnor => reduce::reduce_xnor2(x),
        };
        if v { Logic::L1 } else { Logic::L0 }
    }
}

/// `c ? t : f` (§11.4.11、両方を評価した形)。条件が X/Z なら、整数はビットごとに合成し
/// (両方 0 → 0、両方 1 → 1、それ以外 X。z と z も X [要VCS確認 V-8])、実数は、両方が等しければその値、
/// 等しくなければ 0.0 にする (§11.4.11: 論理的に等しければどちらかの式を返し、そうでなければ、整数以外は型の
/// 既定値 (表 7-1) を返す。1364-2005 §5.1.13 は実数ならいつも 0 としていた)。
fn cond_op(c: &Cx<'_>, out: &mut [u64]) {
    let (w, ty) = (c.w, c.ty);
    let pick = |i: usize, out: &mut [u64]| {
        let a = c.a(i);
        write_as(c.ins, a, ty, out);
    };
    match truth_of(c.ins, c.zeros, c.a(0)) {
        Logic::L1 => pick(1, out),
        Logic::L0 => pick(2, out),
        _ => {
            if ty == VType::Real {
                let (t, f) = (c.r(1), c.r(2));
                put_real(out, if t == f { t } else { 0.0 });
            } else if (1..=64).contains(&w) {
                let (t, f) = (c.a(1), c.a(2));
                if t.four() || f.four() {
                    put_l64(out, ty, cond::cond_merge_l64(c.l(1), c.l(2), w));
                } else {
                    put_l64(out, ty, cond::cond_merge_bits_l64(c.u(1), c.u(2), w));
                }
            } else if ty.is_four_state() {
                cond::cond_merge(lmut(out, w), c.lr(1), c.lr(2));
            } else {
                // 2 値の結果に 4 値の条件は来ない (検証器)。2 値の条件は X にならない。
                pick(2, out);
            }
        }
    }
}

/// 値 `a` を型 `ty` (同じ幅) として `out` に書く (2/4 値の差は変換する)。
fn write_as(ins: &[u64], a: Val, ty: VType, out: &mut [u64]) {
    if !ty.is_int() || a.four() == ty.is_four_state() {
        let n = a.words();
        out[..n].copy_from_slice(&ins[a.at..a.at + n]);
        return;
    }
    let nw = words_for(a.width());
    if ty.is_four_state() {
        out[..nw].copy_from_slice(&ins[a.at..a.at + nw]);
        out[nw..2 * nw].fill(0);
    } else {
        to_two_state_words(&mut out[..nw], &ins[a.at..a.at + 2 * nw]);
    }
}

/// 連結 `{a, b, …}` (§11.4.12)。先頭の引数が最上位。
///
/// 要素の数は任意なので、ビューの列を作らず (実行時に確保しない)、LSB 側から順に
/// [`select::set_slice`] で書き込む。
fn concat_op(c: &Cx<'_>, out: &mut [u64]) {
    let (w, ty) = (c.w, c.ty);
    let n = ty.storage_words() as usize;
    out[..n].fill(0);
    if (1..=64).contains(&w) {
        let mut acc = L64::ZERO;
        let mut pos = 0u32;
        for i in (0..c.args.len()).rev() {
            let pw = c.a(i).width();
            if pw == 0 {
                continue;
            }
            let v = c.l(i);
            acc.a |= v.a << pos;
            acc.b |= v.b << pos;
            pos += pw;
        }
        put_l64(out, ty, acc);
        return;
    }
    let mut pos: i64 = 0;
    if ty.is_four_state() {
        for i in (0..c.args.len()).rev() {
            let pw = c.a(i).width();
            if pw == 0 {
                continue;
            }
            select::set_slice(lmut(out, w), select::Index::Value(pos), c.lr(i));
            pos += i64::from(pw);
        }
    } else {
        for i in (0..c.args.len()).rev() {
            let pw = c.a(i).width();
            if pw == 0 {
                continue;
            }
            select::set_slice2(bmut(out, w), select::Index::Value(pos), c.br(i));
            pos += i64::from(pw);
        }
    }
}

/// 複製 `{n{a}}` (§11.4.12.1)。
fn repl_op(c: &Cx<'_>, count: u32, out: &mut [u64]) {
    let (w, ty) = (c.w, c.ty);
    let a = c.a(0);
    let pw = a.width();
    if (1..=64).contains(&w) {
        let v = c.l(0);
        let mut acc = L64::ZERO;
        for k in 0..count {
            acc.a |= v.a << (k * pw);
            acc.b |= v.b << (k * pw);
        }
        put_l64(out, ty, acc);
    } else if ty.is_four_state() {
        resize_check(w, pw, count);
        svsim_logic::ops::concat::replicate(lmut(out, w), c.lr(0), count);
    } else {
        resize_check(w, pw, count);
        svsim_logic::ops::concat::replicate2(bmut(out, w), c.br(0), count);
    }
}

#[inline]
fn resize_check(w: u32, pw: u32, count: u32) {
    debug_assert_eq!(u64::from(w), u64::from(pw) * u64::from(count));
}

/// 拡張・切り詰め (§11.6.1、§11.8.2)。`signed` なら符号拡張。
fn resize_op(c: &Cx<'_>, signed: bool, out: &mut [u64]) {
    let (w, ty) = (c.w, c.ty);
    let a = c.a(0);
    let from = a.width();
    if c.small {
        if a.four() {
            put_l64(out, ty, resize::resize_l64(c.l(0), from, w, signed));
        } else {
            put_u64(out, ty, resize::resize2_l64(c.u(0), from, w, signed));
        }
    } else if a.four() {
        resize::resize(lmut(out, w), c.lr(0), signed);
    } else {
        resize::resize2(bmut(out, w), c.br(0), signed);
        finish2(out, ty);
    }
}

/// `@(式)` の形 2 の一致判定 (§9.4.2、plan.md §5.2)。`Any` は `old !== new`、`Pos`/`Neg` は LSB の遷移。
fn edge_match(c: &Cx<'_>, e: EdgeFilter) -> bool {
    let w = c.a(0).width();
    match e {
        EdgeFilter::Any => !case_eq(c),
        EdgeFilter::Pos | EdgeFilter::Neg => {
            let ed = if (1..=64).contains(&w) && (1..=64).contains(&c.a(1).width()) {
                edge::edge_l64(c.l(0), c.l(1))
            } else {
                edge::edge_lsb(c.lr(0), c.lr(1))
            };
            if e == EdgeFilter::Pos {
                ed.is_pos()
            } else {
                ed.is_neg()
            }
        }
    }
}

/// `case`/`casez`/`casex` の 1 項目の一致 (§12.5、§12.5.1)。`sel` と `item` は同じ幅の整数か実数。
pub fn case_match(
    kind: svsim_mir::CaseKind,
    ins: &[u64],
    zeros: &[u64],
    sel: Val,
    item: Val,
) -> bool {
    use svsim_mir::CaseKind;
    if sel.ty == VType::Real || item.ty == VType::Real {
        let x = if sel.ty == VType::Real {
            real(ins, sel)
        } else {
            0.0
        };
        let y = if item.ty == VType::Real {
            real(ins, item)
        } else {
            0.0
        };
        return x == y;
    }
    let w = sel.width();
    if (1..=64).contains(&w) {
        let (x, y) = (l64(ins, sel), l64(ins, item));
        match kind {
            CaseKind::Case => compare::case_eq_l64(x, y, w),
            CaseKind::Casez => compare::casez_match_l64(x, y, w),
            CaseKind::Casex => compare::casex_match_l64(x, y, w),
        }
    } else {
        let (x, y) = (lref(ins, zeros, sel), lref(ins, zeros, item));
        match kind {
            CaseKind::Case => compare::case_eq(x, y),
            CaseKind::Casez => compare::casez_match(x, y),
            CaseKind::Casex => compare::casex_match(x, y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_logic::LogicVec;

    /// 4 値の値を作業領域に置く。
    fn push_l(buf: &mut Vec<u64>, v: &LogicVec) -> Val {
        let at = buf.len();
        let r = v.as_ref();
        buf.extend_from_slice(r.aval());
        buf.extend_from_slice(r.bval());
        Val {
            ty: VType::int(v.width(), false, true),
            at,
        }
    }

    fn run(op: MirOp, args: &[Val], buf: &[u64], ty: VType) -> Vec<u64> {
        let zeros = vec![0u64; zeros_needed(args)];
        let mut out = vec![0u64; ty.storage_words() as usize];
        let mut s = Scratch::new();
        eval_op(op, args, buf, &zeros, ty, &mut out, &mut s);
        out
    }

    /// §11.4.3: 4 値の加算で X があれば全 X。層 1 と層 2 で同じ。
    #[test]
    fn add_with_x_is_all_x_both_layers() {
        for w in [8u32, 100] {
            let mut buf = Vec::new();
            let a = push_l(
                &mut buf,
                &LogicVec::from_bits_str(&"1".repeat(w as usize)).unwrap(),
            );
            let mut xs = "0".repeat(w as usize - 1);
            xs.push('x');
            let b = push_l(&mut buf, &LogicVec::from_bits_str(&xs).unwrap());
            let ty = VType::int(w, false, true);
            let out = run(MirOp::Add, &[a, b], &buf, ty);
            let r = LogicRef::from_planar(w, &out);
            assert!((0..w).all(|i| r.bit(i) == Logic::X));
        }
    }

    /// §11.4.11: 条件が X のとき、実数は両辺が等しければその値、等しくなければ 0.0。
    #[test]
    fn cond_x_real_compares_the_branches() {
        for (t, f, want) in [
            (2.5, 2.5, 2.5),
            (2.5, 2.25, 0.0),
            (-1.0, 1.0, 0.0),
            (f64::NAN, f64::NAN, 0.0),
        ] {
            assert_eq!(cond_x_real(t, f), want, "{t} {f}");
        }
    }

    fn cond_x_real(tv: f64, fv: f64) -> f64 {
        let mut buf = vec![1u64, 1u64]; // 1 ビットの X
        let c = Val {
            ty: VType::LOGIC1,
            at: 0,
        };
        let t = Val {
            ty: VType::Real,
            at: buf.len(),
        };
        buf.push(tv.to_bits());
        let f = Val {
            ty: VType::Real,
            at: buf.len(),
        };
        buf.push(fv.to_bits());
        let out = run(MirOp::Cond, &[c, t, f], &buf, VType::Real);
        f64::from_bits(out[0])
    }
}
