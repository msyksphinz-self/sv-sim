//! 時刻 0 の前の初期化 (plan.md §5.5、R-26、M1-T14b)。
//!
//! 1. 全信号の既定の初期値 ([`fill_of`]。§6.8 表 6-7、plan.md §5.3): 4 値の変数は X、ドライバの無い
//!    ネットは Z、ドライバのあるネットは X (ドライバが時刻 0 に評価されるまで)、実数・イベント・2 値は 0
//!    (アリーナが 0 で始まるので何もしない)。
//! 2. 変数宣言の初期化子 (`reg a = 1;`) をインスタンスの前順 × モジュールの中の宣言順に。定数に畳める
//!    ものは `InitAction::Const` ([`fold_init`])、畳めないものは引数なしの合成関数を `InitAction::Run`
//!    で実行する (本体は T14c)。**どちらも変化事象を起こさない** (R-26、[要VCS確認 V-27])。
//!    ネット宣言の代入 (`wire w = e;`) は初期化子ではなく連続代入 (§10.3.1) で、手順 3 のプロセスになる。
//! 3. プロセスの起動は runtime が `proc_insts` の順に行う (§6.5 規則 1)。

use svsim_common::Interner;
use svsim_elab::TypedModule;
use svsim_logic::{Logic, LogicVec};
use svsim_mir::{ConstPool, ConstRef, InitFill, SignalKind, VType};
use svsim_sema::consteval::{ConstValue, eval_const};
use svsim_sema::hir::ModuleDef;
use svsim_sema::typeck::{ConvKind, NoHier, TExprId, TExprKind, TyCx, TyOptions};

/// 信号の既定の初期値 (§5.5 手順 1)。何もしなくてよい (アリーナの 0 のまま) なら `None`。
pub fn fill_of(kind: SignalKind, ty: VType, has_driver: bool) -> Option<InitFill> {
    if !ty.is_four_state() {
        // 2 値は 0、実数は 0.0、イベントは世代 0 (アリーナは 0 で始まる)。
        return None;
    }
    match kind {
        SignalKind::Net | SignalKind::Hidden if !has_driver => Some(InitFill::Z),
        // ドライバの枠はプロセス・ゲートのドライバなら X (plan M2 §4.12。定数のドライバは M2-T14a)。
        SignalKind::Net
        | SignalKind::Hidden
        | SignalKind::Var
        | SignalKind::SubrStatic
        | SignalKind::DriverSlot => Some(InitFill::X),
        SignalKind::Event => None,
    }
}

/// 変換 1 段を定数に施す (`svsim_sema::consteval` の `conv` と同じ規則。§11.8.2、§6.12.1、§6.11.2)。
fn conv_const(kind: ConvKind, t: VType, v: ConstValue) -> ConstValue {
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

/// 初期化子の型付きの木 `root` が、定数 (リテラル・パラメータ) に変換 (`Conv`) を重ねただけの形なら、
/// 値を求める (§6.8)。それ以外 (演算・信号・関数呼び出しを含む) は `None` (`InitAction::Run` にする)。
pub fn fold_init(typed: &TypedModule, root: TExprId) -> Option<ConstValue> {
    // 変換の連鎖を内側へたどる (再帰しない)。
    let mut chain: Vec<TExprId> = Vec::new();
    let mut cur = root;
    let base = loop {
        let x = &typed.texprs[cur];
        match &x.kind {
            TExprKind::Conv { arg, .. } => {
                chain.push(cur);
                cur = *arg;
            }
            TExprKind::Const(c) => break typed.consts[*c].clone(),
            _ => return None,
        }
    };
    // 定数の型をノードの型に合わせる (リテラルの値の幅とノードの型は同じはずだが念のため)。
    let leaf_ty = typed.texprs[cur].ty;
    let mut v = match (&base, leaf_ty) {
        (ConstValue::Real(_), VType::Real) => base,
        (_, VType::Int { .. }) | (_, VType::Real) => base.convert(leaf_ty),
        _ => return None,
    };
    for &c in chain.iter().rev() {
        let x = &typed.texprs[c];
        let TExprKind::Conv { kind, .. } = x.kind else {
            unreachable!()
        };
        v = conv_const(kind, x.ty, v);
    }
    Some(v)
}

/// 定数評価の文脈 (特殊化 1 個分。型付きの式と定数を写したもの)。初期化子を定数に畳むときだけ作る。
pub struct InitEval<'a> {
    cx: TyCx<'a>,
}

static NO_HIER: NoHier = NoHier;

impl<'a> InitEval<'a> {
    /// 特殊化の型検査の結果から作る (型付きの式と定数を写す)。
    pub fn new(m: &'a ModuleDef, interner: &'a Interner, typed: &TypedModule) -> Self {
        let mut cx = TyCx::new(m, interner, &NO_HIER, TyOptions::default());
        cx.texprs = typed.texprs.clone();
        cx.consts = typed.consts.clone();
        InitEval { cx }
    }

    /// 初期化子 `root` を定数評価する (§11.2.1 の定数式: 演算子・パラメータ・リテラルだけの式。
    /// `integer i = -1;`、`reg [7:0] b = W - 1;`)。信号・関数呼び出し・`$time` 等を含めば `None`
    /// (`InitAction::Run` にする)。
    pub fn eval(&self, root: TExprId) -> Option<ConstValue> {
        eval_const(&self.cx, root).ok()
    }
}

/// 定数を信号の型 `ty` で定数プールに入れる。型が合わない (実数と整数、幅) ときは代入と同じに変換する。
/// 値を持たない型 (イベント、値なし) は `None`。
pub fn intern_const(pool: &mut ConstPool, ty: VType, v: &ConstValue) -> Option<ConstRef> {
    match ty {
        VType::Int {
            width,
            signed,
            four_state,
        } => {
            let (x, s) = v.convert(ty).as_logic()?;
            let x = if x.width() == width {
                x
            } else {
                x.resize(width, s)
            };
            if four_state {
                Some(pool.push_logic(signed, x.as_ref()))
            } else {
                let b = x.to_two_state();
                Some(pool.push_bits(signed, b.as_ref()))
            }
        }
        VType::Real => match v.convert(VType::Real) {
            ConstValue::Real(f) => Some(pool.push_real(f)),
            _ => None,
        },
        VType::Event | VType::Void => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §6.8 表 6-7 (既定の初期値)、plan.md §5.3。
    #[test]
    fn default_fill_6_8() {
        let u8 = VType::int(8, false, true);
        assert_eq!(fill_of(SignalKind::Var, u8, false), Some(InitFill::X));
        assert_eq!(
            fill_of(SignalKind::SubrStatic, u8, false),
            Some(InitFill::X)
        );
        assert_eq!(fill_of(SignalKind::Net, u8, false), Some(InitFill::Z));
        assert_eq!(fill_of(SignalKind::Net, u8, true), Some(InitFill::X));
        assert_eq!(fill_of(SignalKind::Var, VType::Real, false), None);
        assert_eq!(fill_of(SignalKind::Event, VType::Event, false), None);
        assert_eq!(fill_of(SignalKind::Var, VType::INT, false), None);
    }

    #[test]
    fn intern_const_converts_like_assignment() {
        let mut p = ConstPool::new();
        let u8 = VType::int(8, false, true);
        let c = intern_const(
            &mut p,
            u8,
            &ConstValue::int(LogicVec::from_u64(32, 0x1ff), true),
        )
        .unwrap();
        assert_eq!(p.ty(c), u8);
        assert_eq!(LogicVec::from_ref(p.logic(c).unwrap()).to_u64(), Some(0xff));
        let r = intern_const(
            &mut p,
            VType::Real,
            &ConstValue::int(LogicVec::from_u64(32, 3), true),
        )
        .unwrap();
        assert_eq!(p.real(r), Some(3.0));
        let i = intern_const(&mut p, VType::INTEGER, &ConstValue::Real(2.5)).unwrap();
        // 0 から遠い方へ四捨五入 (§6.12.1)。
        assert_eq!(LogicVec::from_ref(p.logic(i).unwrap()).to_u64(), Some(3));
        assert!(intern_const(&mut p, VType::Event, &ConstValue::Real(0.0)).is_none());
    }
}
