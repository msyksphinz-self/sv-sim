//! 式の下ろし方 (`?:`/`&&`/`||` を含む。plan.md §5.2、§4.3、M1-T14c)。
//!
//! 型付きの木 ([`TExpr`](svsim_sema::typeck::TExpr)) は幅・符号・2/4 値と変換ノードが決まっているので、
//! ノードごとに MIR の演算 1 個を、ノードの型の一時値に書く。演算の符号はノードの型の符号、比較は
//! `Compare.signed` (STATUS 2026-12-10 の申し送り)。葉 (定数・信号・automatic 変数) は命令を出さずに
//! オペランドのまま使う。
//!
//! # 作業用の列 (R-7、N-5)
//! 木は Rust の再帰でたどらず、作業の列 (`W`) と値の列で後順に評価する。深さ 2048 の式でもスタックは
//! 一定 (`tests/body_stack.rs` で実測)。
//!
//! # 評価の順と副作用
//! 子は左から順に評価する。後ろの兄弟が副作用 (`TExpr.effects`: 利用者関数、副作用のあるシステム関数) を
//! 持つときは、前の子の値が信号の直接の読み出し (オペランド `Sig`/`Auto`) なら一時値に写してから進む
//! (`a + f()` で `f` が `a` を書き換えても、`a` は呼び出しの前の値。規格はオペランドの評価の順序を
//! 決めないので、Icarus に合わせて左から右とする)。
//!
//! # `?:` と `&&`/`||` (§11.4.11、§11.4.7、R-8、N-3)
//! - `c ? t : e`: 両方の枝の `effects` が偽なら両方を評価して選択の演算 ([`MirOp::Cond`]、条件が X なら
//!   ビットごとの合成)。どちらかが真なら `Branch { unknown: Some(..) }` で、0/1 なら片方の枝だけ、X/Z なら
//!   両方を評価して合成する。枝の式は 1 回だけ下ろす (X のときの経路は「`t` の後に `e` も評価する」印 `xm`
//!   で同じブロックを通る。入れ子の `?:` でコードが指数的に増えない)。
//! - `a && b`/`a || b`: 右の `effects` が偽なら両方を評価して論理演算。真なら左の真理値で分岐し、
//!   確定 0 (`&&`)・確定 1 (`||`) のときだけ右を評価しない。X/Z と、もう一方の値では右も評価して論理演算で
//!   合わせる。
//!
//! # 値の符号 (§11.7、§11.8.1)
//! 実行系は、演算の符号は命令 (`Extend`/`Lt`/`ToReal` など) から取るが、システムタスク・関数の引数
//! (`$display("%0d", e)`、`$itor(e)`)、遅延、配列の添字では**オペランドの型**から取る。そこで `expr` が返す
//! 一時値・定数の型は、いつも型付きの木のノードの型と符号まで同じにする (符号だけが変わる `$signed`/
//! `$unsigned`・`+e` などは `retype` で型を付け替える)。命令が符号を持つ演算の子だけは、写しを
//! 省くため付け替えない (`W::EvalAny`)。
//! 信号の直接の読み出しの型は、ポートの接続で親の宣言の型になることがあるので、オペランドの型を見る使い手は
//! `exact` を通す。

use svsim_logic::{BitVec, Logic, LogicVec};
use svsim_mir::{
    AutoPlace, BitSel, BlockId, Inst, MirOp, Operand, Place, ReduceOp as MReduce, Sel, SigPlace,
    TempId, Terminator, VType,
};
use svsim_sema::hir::DeclRole;
use svsim_sema::typeck::{
    CompareOp, ConvKind, LogicalOp, ReduceOp, SelectKind, ShiftOp, TBinaryOp, TExprId, TExprKind,
    TUnaryOp,
};

use crate::body::{DeclPlace, Lw, Src, emit_op};
use crate::codes;
use crate::init::intern_const;
use crate::slots::{DriveLeaf, DrivePart};

/// 式の作業 1 個。
#[derive(Clone, Copy, Debug)]
enum W {
    /// 評価して値を値の列に積む。値の型は符号までノードの型と同じ (信号の直接の読み出しを除く)。
    Eval(TExprId),
    /// `Eval` と同じだが、値の型の符号は問わない (親の命令が符号を持つ)。
    EvalAny(TExprId),
    /// 値の列の先頭 (ノード `.0` の値) を、ノード `.1` の型に付け替える (符号だけが違う)。
    Retype(TExprId, TExprId),
    /// 値の列の先頭が信号の直接の読み出しなら一時値に写す (後ろの兄弟の副作用から守る)。
    Pin(TExprId),
    /// 子の値 (値の列の最後の n 個) から演算を出す。
    Apply(TExprId),
    /// 信号の選択 (添字の値が値の列にある)。
    SelPlace(TExprId),
    /// 副作用のある `?:`: 条件の値がある。
    CondA(TExprId),
    /// 副作用のある `?:`: 真の枝の値がある。
    CondB(u32),
    /// 副作用のある `?:`: 偽の枝の値がある。
    CondC(u32),
    /// 副作用のある右辺の `&&`/`||`: 左の値がある。
    LogA(TExprId),
    /// 右の値がある。
    LogB(u32),
}

#[derive(Clone, Copy, Debug)]
struct CondSt {
    t1: Operand,
    xm: TempId,
    tv: TempId,
    res: TempId,
    ee: BlockId,
    mx: BlockId,
    je: BlockId,
    jt: BlockId,
    j: BlockId,
    ty: VType,
}

#[derive(Clone, Copy, Debug)]
struct LogSt {
    l1: Operand,
    res: TempId,
    j: BlockId,
    and: bool,
    ty: VType,
}

/// 1 ビット 2 値 (分岐の印、エッジの一致)。
pub(crate) const BIT2: VType = VType::int(1, false, false);
/// シフト量などに使う 32 ビット 2 値の符号なし。
pub(crate) const U32_2: VType = VType::int(32, false, false);

// ---------------------------------------------------------------------------------------------
// 定数
// ---------------------------------------------------------------------------------------------

/// 型 `ty` の整数の定数 `v` (幅で切り詰め。実数なら `v as f64`)。
pub(crate) fn int_const(lw: &mut Lw<'_, '_>, ty: VType, v: u64) -> Operand {
    let c = match ty {
        VType::Int {
            width,
            signed,
            four_state,
        } => {
            if four_state {
                let x = LogicVec::from_u64(width, v);
                lw.d.consts.push_logic(signed, x.as_ref())
            } else {
                let x = BitVec::from_u64(width, v);
                lw.d.consts.push_bits(signed, x.as_ref())
            }
        }
        VType::Real => lw.d.consts.push_real(v as f64),
        _ => return int_const(lw, VType::LOGIC1, v),
    };
    Operand::Const(c)
}

/// 型 `ty` の「値なし」の定数 (4 値は全ビット X、2 値は 0、実数は 0.0)。誤りの代わりに使う。
pub(crate) fn x_const(lw: &mut Lw<'_, '_>, ty: VType) -> Operand {
    let c = match ty {
        VType::Int {
            width,
            signed,
            four_state: true,
        } => {
            let x = LogicVec::filled(width, Logic::X);
            lw.d.consts.push_logic(signed, x.as_ref())
        }
        VType::Int { .. } | VType::Real => return int_const(lw, ty, 0),
        _ => return x_const(lw, VType::LOGIC1),
    };
    Operand::Const(c)
}

/// 型付きの木の定数を、ノードの型 `ty` で定数プールに入れる。
fn const_of(
    lw: &mut Lw<'_, '_>,
    src: Src<'_>,
    c: svsim_sema::typeck::ConstId,
    ty: VType,
) -> Operand {
    match intern_const(&mut lw.d.consts, ty, &src.typed.consts[c]) {
        Some(r) => Operand::Const(r),
        None => x_const(lw, ty),
    }
}

// ---------------------------------------------------------------------------------------------
// 小さな補助
// ---------------------------------------------------------------------------------------------

/// 型付きのノードの型。
pub(crate) fn ty_of(src: Src<'_>, e: TExprId) -> VType {
    src.typed.texprs[e].ty
}

/// 値 `v` (型 `ty`) を新しい一時値に写す。
pub(crate) fn to_temp(lw: &mut Lw<'_, '_>, v: Operand, ty: VType) -> TempId {
    if let Operand::Temp(t) = v {
        return t;
    }
    let Operand::Temp(t) = emit_op(lw, MirOp::Copy, &[v], ty) else {
        unreachable!()
    };
    t
}

/// 値 `v` (型 `from`) を、符号だけが違う型 `ty` の値にする (§11.7: ビットは変えない)。
fn retype(lw: &mut Lw<'_, '_>, v: Operand, from: VType, ty: VType) -> Operand {
    if from.is_signed() == ty.is_signed() || !from.same_shape(ty) {
        return v;
    }
    match v {
        Operand::Const(c) => {
            let w = lw.d.consts.words(c).to_vec();
            Operand::Const(lw.d.consts.push_words(ty, &w))
        }
        _ => emit_op(lw, MirOp::Copy, &[v], ty),
    }
}

/// 式 `e` の値 `v` を、**オペランドの型を見る使い手** (システムタスク・関数の引数、遅延) に渡せる形にする。
///
/// ポートは、接続した相手の宣言と 1 つの信号にまとめられることがあり (§23.3.3)、そのとき信号の型は外側の
/// 宣言のもの (符号が違ってよい) になる。ポートと階層名の直接の読み出しは、宣言の型の一時値に写す。
pub(crate) fn exact(lw: &mut Lw<'_, '_>, src: Src<'_>, e: TExprId, v: Operand) -> Operand {
    let Operand::Sig(p) = v else { return v };
    let ty = ty_of(src, e);
    if p.sel.bits != BitSel::All || !ty.is_int() {
        return v; // ビットの選択は符号なし (§11.5.1)
    }
    let mut cur = e;
    let shared = loop {
        match &src.typed.texprs[cur].kind {
            TExprKind::Select { base, .. } => cur = *base,
            TExprKind::MinTypMax { chosen } => cur = *chosen,
            TExprKind::Unary {
                op: TUnaryOp::Plus,
                arg,
            } => cur = *arg,
            TExprKind::Signal(d) => {
                break matches!(src.m.decls[*d].role, DeclRole::Port { .. });
            }
            _ => break true,
        }
    };
    if shared {
        emit_op(lw, MirOp::Copy, &[v], ty)
    } else {
        v
    }
}

/// 値 `v` が信号・automatic 変数の直接の読み出しなら一時値に写す。
pub(crate) fn pin(lw: &mut Lw<'_, '_>, v: Operand, ty: VType) -> Operand {
    match v {
        Operand::Sig(_) | Operand::Auto(_) => Operand::Temp(to_temp(lw, v, ty)),
        o => o,
    }
}

/// 値 `v` (型 `ty`) の真理値 (1 ビット。§12.4)。1 ビットの整数ならそのまま。
pub(crate) fn truth(lw: &mut Lw<'_, '_>, v: Operand, ty: VType) -> Operand {
    if ty.width() == Some(1) {
        return v;
    }
    emit_op(
        lw,
        MirOp::Truth,
        &[v],
        VType::int(1, false, ty.is_four_state()),
    )
}

/// 変換 1 段 (§11.8.2、§6.12.1、§6.11.2)。
pub(crate) fn conv(
    lw: &mut Lw<'_, '_>,
    v: Operand,
    from: VType,
    kind: ConvKind,
    to: VType,
) -> Operand {
    if from.same_shape(to)
        && matches!(
            kind,
            ConvKind::Extend { .. }
                | ConvKind::Truncate
                | ConvKind::ToFourState
                | ConvKind::ToTwoState
        )
    {
        return v;
    }
    let op = match kind {
        ConvKind::Extend { signed } => MirOp::Extend { signed },
        ConvKind::Truncate => MirOp::Truncate,
        ConvKind::ToReal { signed } => MirOp::ToReal { signed },
        ConvKind::RealToInt => MirOp::RealToInt,
        ConvKind::ToFourState => MirOp::ToFourState,
        ConvKind::ToTwoState => MirOp::ToTwoState,
    };
    emit_op(lw, op, &[v], to)
}

/// 代入と同じ変換 (`from` の値を `to` の書き込み先へ。§10.7、§23.3.3)。
pub(crate) fn coerce(lw: &mut Lw<'_, '_>, v: Operand, from: VType, to: VType) -> Operand {
    let mut cur = v;
    let mut ct = from;
    for (k, t) in crate::ports::out_conversions(from, to) {
        cur = conv(lw, cur, ct, k, t);
        ct = t;
    }
    cur
}

/// 宣言の読み出し・書き込み先 (選択 `sel` 付き)。automatic 変数を参照できない文脈では `None`。
fn decl_operand(
    lw: &mut Lw<'_, '_>,
    src: Src<'_>,
    d: svsim_sema::hir::DeclId,
    sel: Sel,
) -> Option<Place> {
    match src.decl(d)? {
        DeclPlace::Sig(slot) => Some(Place::Sig(SigPlace { slot, sel })),
        DeclPlace::Auto(id) => {
            if lw.in_sysargs {
                let span = lw.b.span;
                lw.error(
                    codes::UN0405,
                    span,
                    "unsupported: an automatic variable in the arguments of `$strobe`/`$monitor` \
                     (planned for M3)",
                );
                return None;
            }
            Some(Place::Auto(AutoPlace { up: lw.up, id, sel }))
        }
    }
}

/// 書き込み先をオペランドにする。
pub(crate) fn place_operand(p: Place) -> Operand {
    match p {
        Place::Sig(s) => Operand::Sig(s),
        Place::Temp(t) => Operand::Temp(t),
        Place::Auto(a) => Operand::Auto(a),
    }
}

/// 選択の連鎖 (内側から) と根。
fn select_chain(src: Src<'_>, id: TExprId) -> (Vec<SelectKind>, TExprId) {
    let mut chain = Vec::new();
    let mut cur = id;
    while let TExprKind::Select { base, sel } = &src.typed.texprs[cur].kind {
        chain.push(*sel);
        cur = *base;
    }
    chain.reverse();
    (chain, cur)
}

/// 選択の根が信号・automatic 変数で、形が「要素の添字の列 + 最後にビット範囲 1 個まで」か。
fn place_select(src: Src<'_>, id: TExprId) -> bool {
    let (chain, root) = select_chain(src, id);
    let root_ok = match &src.typed.texprs[root].kind {
        TExprKind::Signal(d) => src.decl(*d).is_some(),
        TExprKind::Hier(e) => src.hier_slot(*e).is_some(),
        _ => false,
    };
    let n_elem = chain
        .iter()
        .take_while(|s| matches!(s, SelectKind::Elem { .. }))
        .count();
    root_ok && chain.len() - n_elem <= 1
}

/// 信号の選択の添字の式 (要素の添字を次元の順に、最後に動的なビット範囲の先頭)。
fn select_indices(src: Src<'_>, id: TExprId) -> Vec<TExprId> {
    let (chain, _) = select_chain(src, id);
    chain
        .iter()
        .filter_map(|s| match s {
            SelectKind::Elem { index } => Some(*index),
            SelectKind::BitsDyn { lo, .. } => Some(*lo),
            SelectKind::BitsConst { .. } => None,
        })
        .collect()
}

/// 信号の選択を、評価済みの添字の値 `ops` (`select_indices` の順) から書き込み先にする。
fn build_select(lw: &mut Lw<'_, '_>, src: Src<'_>, id: TExprId, ops: &[Operand]) -> Option<Place> {
    let (chain, root) = select_chain(src, id);
    let idx = select_indices(src, id);
    let mut elems: Vec<Operand> = Vec::new();
    let mut bits = BitSel::All;
    let mut k = 0;
    for s in &chain {
        match *s {
            SelectKind::Elem { .. } => {
                let o = match ops[k] {
                    Operand::Const(c) => Operand::Const(c),
                    o => Operand::Temp(to_temp(lw, o, ty_of(src, idx[k]))),
                };
                elems.push(o);
                k += 1;
            }
            SelectKind::BitsConst { lo, width } => bits = BitSel::Const { lo, width },
            SelectKind::BitsDyn { width, .. } => {
                let t = to_temp(lw, ops[k], ty_of(src, idx[k]));
                bits = BitSel::Dyn { lo: t, width };
                k += 1;
            }
        }
    }
    let elem = if elems.is_empty() {
        None
    } else {
        Some(lw.b.arg_range(&elems))
    };
    let sel = Sel { elem, bits };
    match &src.typed.texprs[root].kind {
        TExprKind::Signal(d) => decl_operand(lw, src, *d, sel),
        TExprKind::Hier(e) => src
            .hier_slot(*e)
            .map(|slot| Place::Sig(SigPlace { slot, sel })),
        _ => None,
    }
}

/// 子の式 (評価の順)。`Call`/`SysCall` は入力の引数だけ。
fn kids(lw: &Lw<'_, '_>, src: Src<'_>, id: TExprId) -> Vec<TExprId> {
    match &src.typed.texprs[id].kind {
        TExprKind::Unary { arg, .. }
        | TExprKind::LogNot { arg }
        | TExprKind::Reduce { arg, .. }
        | TExprKind::Conv { arg, .. } => vec![*arg],
        TExprKind::Binary { lhs, rhs, .. }
        | TExprKind::Compare { lhs, rhs, .. }
        | TExprKind::Logical { lhs, rhs, .. } => vec![*lhs, *rhs],
        TExprKind::Shift { value, amount, .. } => vec![*value, *amount],
        TExprKind::Pow { base, exp } => vec![*base, *exp],
        TExprKind::Cond { c, t, e } => vec![*c, *t, *e],
        TExprKind::Concat(items) | TExprKind::Repl { items, .. } => items.clone(),
        TExprKind::Select { base, sel } => match sel {
            SelectKind::BitsDyn { lo, .. } => vec![*base, *lo],
            _ => vec![*base],
        },
        TExprKind::Call { callee, args } => {
            let dirs = crate::subr::call_dirs(lw, src, *callee, args.len());
            args.iter()
                .zip(dirs)
                .filter(|(_, d)| *d == svsim_mir::ParamDir::Input)
                .map(|(a, _)| *a)
                .collect()
        }
        TExprKind::SysCall { func, args } => args
            .iter()
            .enumerate()
            .filter(|(i, _)| func.info().args.dir_of(*i) != Some(svsim_mir::ArgDir::Out))
            .filter_map(|(_, a)| *a)
            .collect(),
        _ => Vec::new(),
    }
}

/// 子を左から評価する作業を積む (後ろの兄弟に副作用があれば前の子を一時値に写す)。
///
/// `any`: 親の命令が符号を持ち、子の値の型の符号を見ない。
fn push_kids(work: &mut Vec<W>, src: Src<'_>, ks: &[TExprId], any: bool) {
    // 後ろから積むので、「後ろの兄弟のどれかに副作用がある」を累積で持てば O(n)。
    let mut later = false;
    for &k in ks.iter().rev() {
        if later {
            work.push(W::Pin(k));
        }
        work.push(if any { W::EvalAny(k) } else { W::Eval(k) });
        later |= src.typed.texprs[k].effects;
    }
}

// ---------------------------------------------------------------------------------------------
// 式
// ---------------------------------------------------------------------------------------------

/// 型付きの式 `root` を評価する命令を今のブロックに出し、値のオペランドを返す (型は `root` の型)。
/// 関数呼び出し・副作用のある `?:`/`&&`/`||` ではブロックが分かれ、今のブロックが変わる。
pub fn expr(lw: &mut Lw<'_, '_>, src: Src<'_>, root: TExprId) -> Operand {
    let mut work: Vec<W> = vec![W::Eval(root)];
    let mut vals: Vec<Operand> = Vec::new();
    let mut conds: Vec<CondSt> = Vec::new();
    let mut logs: Vec<LogSt> = Vec::new();
    while let Some(w) = work.pop() {
        match w {
            W::Eval(id) => eval_node(lw, src, id, true, &mut work, &mut vals),
            W::EvalAny(id) => eval_node(lw, src, id, false, &mut work, &mut vals),
            W::Retype(arg, id) => {
                let v = vals.pop().expect("value");
                vals.push(retype(lw, v, ty_of(src, arg), ty_of(src, id)));
            }
            W::Pin(id) => {
                let v = vals.pop().expect("value");
                let v = pin(lw, v, ty_of(src, id));
                vals.push(v);
            }
            W::Apply(id) => {
                let n = kids(lw, src, id).len();
                let ops = vals.split_off(vals.len() - n);
                let v = apply(lw, src, id, &ops);
                vals.push(v);
            }
            W::SelPlace(id) => {
                let n = select_indices(src, id).len();
                let ops = vals.split_off(vals.len() - n);
                let v = match build_select(lw, src, id, &ops) {
                    Some(p) => place_operand(p),
                    None => x_const(lw, ty_of(src, id)),
                };
                vals.push(v);
            }
            W::CondA(id) => {
                let TExprKind::Cond { c, t, e } = src.typed.texprs[id].kind else {
                    unreachable!()
                };
                let cv = vals.pop().expect("value");
                let ty = ty_of(src, id);
                let t1 = truth(lw, cv, ty_of(src, c));
                // 条件の真理値は枝の副作用から守る。
                let t1 = pin(lw, t1, VType::int(1, false, ty_of(src, c).is_four_state()));
                let xm = lw.temp(BIT2);
                let tv = lw.temp(ty);
                let res = lw.temp(ty);
                let (pt, pe, px, te, ee, jt, je, mx, j) = (
                    lw.b.new_block(),
                    lw.b.new_block(),
                    lw.b.new_block(),
                    lw.b.new_block(),
                    lw.b.new_block(),
                    lw.b.new_block(),
                    lw.b.new_block(),
                    lw.b.new_block(),
                    lw.b.new_block(),
                );
                lw.b.term(Terminator::Branch {
                    cond: t1,
                    then_: pt,
                    else_: pe,
                    unknown: Some(px),
                });
                for (blk, flag, next) in [(pt, 0, te), (px, 1, te), (pe, 0, ee)] {
                    lw.b.switch(blk);
                    let c = int_const(lw, BIT2, flag);
                    set(lw, Place::Temp(xm), c, BIT2);
                    lw.b.term(Terminator::Jump(next));
                }
                lw.b.switch(te);
                let k = conds.len() as u32;
                conds.push(CondSt {
                    t1,
                    xm,
                    tv,
                    res,
                    ee,
                    mx,
                    je,
                    jt,
                    j,
                    ty,
                });
                work.push(W::CondC(k));
                work.push(W::Eval(e));
                work.push(W::CondB(k));
                work.push(W::Eval(t));
            }
            W::CondB(k) => {
                let st = conds[k as usize];
                let v = vals.pop().expect("value");
                set(lw, Place::Temp(st.tv), v, st.ty);
                lw.b.term(Terminator::Branch {
                    cond: Operand::Temp(st.xm),
                    then_: st.ee,
                    else_: st.jt,
                    unknown: None,
                });
                lw.b.switch(st.jt);
                set(lw, Place::Temp(st.res), Operand::Temp(st.tv), st.ty);
                lw.b.term(Terminator::Jump(st.j));
                lw.b.switch(st.ee);
            }
            W::CondC(k) => {
                let st = conds[k as usize];
                let ev = vals.pop().expect("value");
                lw.b.term(Terminator::Branch {
                    cond: Operand::Temp(st.xm),
                    then_: st.mx,
                    else_: st.je,
                    unknown: None,
                });
                lw.b.switch(st.je);
                set(lw, Place::Temp(st.res), ev, st.ty);
                lw.b.term(Terminator::Jump(st.j));
                lw.b.switch(st.mx);
                let a = lw.b.small_args(&[st.t1, Operand::Temp(st.tv), ev]);
                lw.b.push(Inst::Op {
                    dst: Place::Temp(st.res),
                    op: MirOp::Cond,
                    args: a,
                    ty: st.ty,
                });
                lw.b.term(Terminator::Jump(st.j));
                lw.b.switch(st.j);
                vals.push(Operand::Temp(st.res));
            }
            W::LogA(id) => {
                let TExprKind::Logical { op, lhs, rhs } = src.typed.texprs[id].kind else {
                    unreachable!()
                };
                let lv = vals.pop().expect("value");
                let lt = ty_of(src, lhs);
                // 左の真理値 (1 ビットならそのまま。右の副作用から守るため信号なら写す)。
                let l1 = truth(lw, lv, lt);
                let l1 = pin(lw, l1, VType::int(1, false, lt.is_four_state()));
                let ty = ty_of(src, id);
                let res = lw.temp(ty);
                let (r, s, j) = (lw.b.new_block(), lw.b.new_block(), lw.b.new_block());
                let and = op == LogicalOp::And;
                let (then_, else_) = if and { (r, s) } else { (s, r) };
                lw.b.term(Terminator::Branch {
                    cond: l1,
                    then_,
                    else_,
                    unknown: Some(r),
                });
                lw.b.switch(s);
                let c = int_const(lw, ty, u64::from(!and));
                set(lw, Place::Temp(res), c, ty);
                lw.b.term(Terminator::Jump(j));
                lw.b.switch(r);
                let k = logs.len() as u32;
                logs.push(LogSt {
                    l1,
                    res,
                    j,
                    and,
                    ty,
                });
                work.push(W::LogB(k));
                work.push(W::Eval(rhs));
            }
            W::LogB(k) => {
                let st = logs[k as usize];
                let rv = vals.pop().expect("value");
                let a = lw.b.small_args(&[st.l1, rv]);
                lw.b.push(Inst::Op {
                    dst: Place::Temp(st.res),
                    op: if st.and { MirOp::LogAnd } else { MirOp::LogOr },
                    args: a,
                    ty: st.ty,
                });
                lw.b.term(Terminator::Jump(st.j));
                lw.b.switch(st.j);
                vals.push(Operand::Temp(st.res));
            }
        }
    }
    debug_assert_eq!(vals.len(), 1);
    let v = vals.pop().expect("expression value");
    debug_assert!(
        match v {
            Operand::Temp(t) => lw.b.temps[t].ty == ty_of(src, root),
            Operand::Const(c) => lw.d.consts.ty(c) == ty_of(src, root),
            _ => true,
        },
        "the operand type differs from the type of the expression {:?}",
        src.typed.texprs[root]
    );
    v
}

/// `dst = v` (一時値・automatic 変数は `Copy`、信号は `Store`)。
pub(crate) fn set(lw: &mut Lw<'_, '_>, dst: Place, v: Operand, ty: VType) {
    match dst {
        Place::Sig(s) => lw.b.push(Inst::Store {
            dst: s,
            src: v,
            driver: None,
        }),
        _ => {
            let a = lw.b.small_args(&[v]);
            lw.b.push(Inst::Op {
                dst,
                op: MirOp::Copy,
                args: a,
                ty,
            });
        }
    }
}

/// ノード 1 個の評価を始める (`exact`: 値の型の符号をノードの型に合わせる)。
fn eval_node(
    lw: &mut Lw<'_, '_>,
    src: Src<'_>,
    id: TExprId,
    exact: bool,
    work: &mut Vec<W>,
    vals: &mut Vec<Operand>,
) {
    let x = &src.typed.texprs[id];
    let ty = x.ty;
    // 値をそのまま通すノード (`arg` の値がこのノードの値)。
    let mut pass = |arg: TExprId| {
        if exact {
            work.push(W::Retype(arg, id));
            work.push(W::Eval(arg));
        } else {
            work.push(W::EvalAny(arg));
        }
    };
    match &x.kind {
        TExprKind::Const(c) => {
            let v = const_of(lw, src, *c, ty);
            vals.push(v);
        }
        TExprKind::Signal(d) => {
            let v = match decl_operand(lw, src, *d, Sel::WHOLE) {
                Some(p) => place_operand(p),
                None => x_const(lw, ty),
            };
            vals.push(v);
        }
        TExprKind::Hier(e) => {
            let v = match src.hier_slot(*e) {
                Some(slot) => Operand::Sig(SigPlace::whole(slot)),
                None => x_const(lw, ty),
            };
            vals.push(v);
        }
        TExprKind::Error => {
            let v = x_const(lw, ty);
            vals.push(v);
        }
        TExprKind::MinTypMax { chosen } => pass(*chosen),
        TExprKind::Unary {
            op: TUnaryOp::Plus,
            arg,
        } => pass(*arg),
        TExprKind::SysCall { func, args }
            if matches!(
                func,
                svsim_mir::SysFuncId::Signed | svsim_mir::SysFuncId::Unsigned
            ) && args.first().copied().flatten().is_some() =>
        {
            // §11.7: ビットはそのままで、型の符号だけが変わる。
            pass(args[0].expect("arg"));
        }
        TExprKind::Cond { c, t, e }
            if src.typed.texprs[*t].effects || src.typed.texprs[*e].effects =>
        {
            work.push(W::CondA(id));
            work.push(W::Eval(*c));
        }
        TExprKind::Logical { lhs, rhs, .. } if src.typed.texprs[*rhs].effects => {
            work.push(W::LogA(id));
            work.push(W::Eval(*lhs));
        }
        TExprKind::Select { .. } if place_select(src, id) => {
            let ks = select_indices(src, id);
            work.push(W::SelPlace(id));
            push_kids(work, src, &ks, false);
        }
        _ => {
            let ks = kids(lw, src, id);
            work.push(W::Apply(id));
            // 利用者の関数の引数は仮引数の型の変数に写すので、符号を見ない。
            let any = !matches!(x.kind, TExprKind::SysCall { .. } | TExprKind::Select { .. });
            push_kids(work, src, &ks, any);
        }
    }
}

fn reduce_op(op: ReduceOp) -> MReduce {
    match op {
        ReduceOp::And => MReduce::And,
        ReduceOp::Nand => MReduce::Nand,
        ReduceOp::Or => MReduce::Or,
        ReduceOp::Nor => MReduce::Nor,
        ReduceOp::Xor => MReduce::Xor,
        ReduceOp::Xnor => MReduce::Xnor,
    }
}

/// 子の値 `ops` から演算を出す。
fn apply(lw: &mut Lw<'_, '_>, src: Src<'_>, id: TExprId, ops: &[Operand]) -> Operand {
    let x = &src.typed.texprs[id];
    let ty = x.ty;
    let signed = ty.is_signed();
    // 回数 0 の複製は、要素を評価するだけで値に入れない (§11.4.12.1)。
    let mut kept = Vec::new();
    let ops = match &x.kind {
        TExprKind::Repl { count: 0, .. } => return x_const(lw, ty),
        TExprKind::Concat(items) | TExprKind::Repl { items, .. }
            if items.iter().any(|i| src.typed.texprs[*i].is_zero_repl()) =>
        {
            for (i, o) in items.iter().zip(ops) {
                if !src.typed.texprs[*i].is_zero_repl() {
                    kept.push(*o);
                }
            }
            &kept[..]
        }
        _ => ops,
    };
    let op = match &x.kind {
        TExprKind::Unary { op, .. } => match op {
            TUnaryOp::Plus => unreachable!("evaluated by eval_node"),
            TUnaryOp::Minus => MirOp::Neg,
            TUnaryOp::BitNot => MirOp::Not,
        },
        TExprKind::Binary { op, .. } => match op {
            TBinaryOp::Add => MirOp::Add,
            TBinaryOp::Sub => MirOp::Sub,
            TBinaryOp::Mul => MirOp::Mul,
            TBinaryOp::Div => MirOp::Div { signed },
            TBinaryOp::Mod => MirOp::Rem { signed },
            TBinaryOp::And => MirOp::And,
            TBinaryOp::Or => MirOp::Or,
            TBinaryOp::Xor => MirOp::Xor,
            TBinaryOp::Xnor => MirOp::Xnor,
        },
        TExprKind::Shift { op, .. } => match op {
            ShiftOp::Shl | ShiftOp::AShl => MirOp::Shl,
            ShiftOp::Shr => MirOp::Shr,
            ShiftOp::AShr => MirOp::Ashr { signed },
        },
        TExprKind::Pow { exp, .. } => MirOp::Pow {
            // 底は文脈で決まる項なので、符号は結果の型のもの (§11.6.1、§11.8.2。子の型は幅が同じだと元の符号のまま)。
            base_signed: signed,
            exp_signed: ty_of(src, *exp).is_signed(),
        },
        TExprKind::Compare { op, signed, .. } => match op {
            CompareOp::Eq => MirOp::Eq,
            CompareOp::Ne => MirOp::Ne,
            CompareOp::CaseEq => MirOp::CaseEq,
            CompareOp::CaseNe => MirOp::CaseNe,
            CompareOp::Lt => MirOp::Lt { signed: *signed },
            CompareOp::Le => MirOp::Le { signed: *signed },
            CompareOp::Gt => MirOp::Gt { signed: *signed },
            CompareOp::Ge => MirOp::Ge { signed: *signed },
        },
        TExprKind::Logical { op, .. } => match op {
            LogicalOp::And => MirOp::LogAnd,
            LogicalOp::Or => MirOp::LogOr,
        },
        TExprKind::LogNot { .. } => MirOp::LogNot,
        TExprKind::Reduce { op, .. } => MirOp::Reduce(reduce_op(*op)),
        TExprKind::Cond { .. } => MirOp::Cond,
        TExprKind::Concat(_) => MirOp::Concat,
        TExprKind::Repl { count, items } => {
            if ops.len() == 1 {
                MirOp::Repl { count: *count }
            } else {
                let (mut w, mut f) = (0u32, false);
                for it in items {
                    if src.typed.texprs[*it].is_zero_repl() {
                        continue;
                    }
                    let t = ty_of(src, *it);
                    w += t.width().unwrap_or(0);
                    f |= t.is_four_state();
                }
                let cat = emit_op(lw, MirOp::Concat, ops, VType::int(w, false, f));
                return emit_op(lw, MirOp::Repl { count: *count }, &[cat], ty);
            }
        }
        TExprKind::Conv { arg, kind } => {
            let at = ty_of(src, *arg);
            if at.same_shape(ty) {
                // 形の変わらない変換。子の値の符号は問わずに作っている (`W::EvalAny`)。
                return match ops[0] {
                    Operand::Temp(t) => retype(lw, ops[0], lw.b.temps[t].ty, ty),
                    Operand::Const(c) => retype(lw, ops[0], lw.d.consts.ty(c), ty),
                    o => retype(lw, o, at, ty),
                };
            }
            return conv(lw, ops[0], at, *kind, ty);
        }
        TExprKind::Select { base, sel } => {
            let lt = match sel {
                SelectKind::BitsDyn { lo, .. } => ty_of(src, *lo),
                _ => U32_2,
            };
            return value_select(lw, ops, ty_of(src, *base), *sel, lt, ty);
        }
        TExprKind::Call { .. } => return crate::subr::apply_call(lw, src, id, ops),
        TExprKind::SysCall { .. } => return crate::subr::apply_syscall(lw, src, id, ops),
        TExprKind::Const(_)
        | TExprKind::Signal(_)
        | TExprKind::Hier(_)
        | TExprKind::MinTypMax { .. }
        | TExprKind::Error => return x_const(lw, ty),
    };
    emit_op(lw, op, ops, ty)
}

/// 信号でない値の選択 (パラメータの `P[i]`、`P[i -: 4]`、選択の選択など)。§11.5.1: 範囲外の部分は X
/// (2 値の型なら 0)、動的な先頭が X/Z なら全体が X。
///
/// 値の両側に選択の幅だけ X を足した 4 値の値を作り、(先頭 + 幅) だけ右へシフトして切り詰める。先頭が
/// 窓 `[-幅, 値の幅]` の外なら全体が X (`Cond` で選ぶ)。
fn value_select(
    lw: &mut Lw<'_, '_>,
    ops: &[Operand],
    bt: VType,
    sel: SelectKind,
    lt: VType,
    ty: VType,
) -> Operand {
    let Some(w) = bt.width() else {
        return x_const(lw, ty);
    };
    let (width, lo_const) = match sel {
        SelectKind::BitsConst { lo, width } => (width, Some(lo)),
        SelectKind::BitsDyn { width, .. } => (width, None),
        SelectKind::Elem { .. } => return x_const(lw, ty),
    };
    let f = bt.is_four_state();
    let rt = VType::int(width, false, f);
    if let Some(lo) = lo_const {
        let (lo, w64, wd) = (i128::from(lo), i128::from(w), i128::from(width));
        if lo + wd <= 0 || lo >= w64 {
            return x_const(lw, ty); // 全体が範囲外
        }
        if lo >= 0 && lo + wd <= w64 {
            // 全体が範囲の中: シフトと切り詰めだけ。
            let v = if lo > 0 {
                let a = int_const(lw, U32_2, lo as u64);
                emit_op(lw, MirOp::Shr, &[ops[0], a], bt)
            } else {
                ops[0]
            };
            let r = if width < w {
                emit_op(lw, MirOp::Truncate, &[v], rt)
            } else {
                v
            };
            return coerce(lw, r, rt, ty);
        }
    }
    // 一部が範囲外、または動的な先頭: X で挟んだ値から切り出す。
    let b4 = VType::int(w, false, true);
    let v4 = coerce(lw, ops[0], bt, b4);
    let pad = x_const(lw, VType::int(width, false, true));
    let pw = w + 2 * width;
    let pt = VType::int(pw, false, true);
    let padded = emit_op(lw, MirOp::Concat, &[pad, v4, pad], pt);
    let r4 = VType::int(width, false, true);
    let r = match (lo_const, sel) {
        (Some(lo), _) => {
            let a = int_const(lw, U32_2, (lo + i64::from(width)) as u64);
            let sh = emit_op(lw, MirOp::Shr, &[padded, a], pt);
            emit_op(lw, MirOp::Truncate, &[sh], r4)
        }
        (None, _) => {
            // 先頭を 64 ビット符号付きに広げ、窓の中かを調べる。
            let i64t = VType::int(64, true, true);
            let lo = coerce_index(lw, ops[1], lt, i64t);
            let wc = int_const(lw, i64t, u64::from(width));
            let amount = emit_op(lw, MirOp::Add, &[lo, wc], i64t);
            let sh = emit_op(lw, MirOp::Shr, &[padded, amount], pt);
            let cut = emit_op(lw, MirOp::Truncate, &[sh], r4);
            let neg = int_const(lw, i64t, (-i64::from(width)) as u64);
            let top = int_const(lw, i64t, u64::from(w));
            let b1 = VType::int(1, false, true);
            let ge = emit_op(lw, MirOp::Ge { signed: true }, &[lo, neg], b1);
            let le = emit_op(lw, MirOp::Le { signed: true }, &[lo, top], b1);
            let inw = emit_op(lw, MirOp::LogAnd, &[ge, le], b1);
            let xr = x_const(lw, r4);
            emit_op(lw, MirOp::Cond, &[inw, cut, xr], r4)
        }
    };
    coerce(lw, r, r4, ty)
}

/// 添字の値 `v` (型 `from`) を 64 ビット符号付き 4 値に (符号は `from` の符号で拡張。広ければ切り詰め)。
fn coerce_index(lw: &mut Lw<'_, '_>, v: Operand, from: VType, to: VType) -> Operand {
    let Some(fw) = from.width() else {
        return x_const(lw, to);
    };
    let f4 = VType::int(fw, from.is_signed(), true);
    let v = coerce(lw, v, from, f4);
    if fw < 64 {
        emit_op(
            lw,
            MirOp::Extend {
                signed: from.is_signed(),
            },
            &[v],
            to,
        )
    } else if fw > 64 {
        emit_op(lw, MirOp::Truncate, &[v], to)
    } else {
        v
    }
}

// ---------------------------------------------------------------------------------------------
// 左辺値
// ---------------------------------------------------------------------------------------------

/// 書き込み先 (連結なら部分の列、MSB 側から)。動的な添字は作った時点で評価して一時値にある。
#[derive(Clone, Debug)]
pub struct LValue {
    /// 部分 (書き込み先と型)。
    pub parts: Vec<(Place, VType)>,
    /// 全体の型。
    pub ty: VType,
}

impl LValue {
    /// 部分が 1 個ならその書き込み先。
    pub fn single(&self) -> Option<Place> {
        match self.parts.as_slice() {
            [(p, _)] => Some(*p),
            _ => None,
        }
    }
}

/// 左辺値の型付きの木 `root` を書き込み先にする (添字の式はここで評価する。R-27、N-16)。
pub fn lvalue(lw: &mut Lw<'_, '_>, src: Src<'_>, root: TExprId) -> LValue {
    let ty = ty_of(src, root);
    let mut parts = Vec::new();
    let mut work = vec![root];
    while let Some(id) = work.pop() {
        let x = &src.typed.texprs[id];
        let pty = x.ty;
        let place = match &x.kind {
            TExprKind::Concat(items) => {
                work.extend(items.iter().rev().copied());
                continue;
            }
            TExprKind::Signal(d) => decl_operand(lw, src, *d, Sel::WHOLE),
            TExprKind::Hier(e) => src.hier_slot(*e).map(|s| Place::Sig(SigPlace::whole(s))),
            TExprKind::Select { .. } if place_select(src, id) => {
                let idx = select_indices(src, id);
                let mut ops = Vec::with_capacity(idx.len());
                for (k, i) in idx.iter().enumerate() {
                    let v = expr(lw, src, *i);
                    let later = idx[k + 1..].iter().any(|j| src.typed.texprs[*j].effects);
                    ops.push(if later { pin(lw, v, ty_of(src, *i)) } else { v });
                }
                build_select(lw, src, id, &ops)
            }
            _ => None,
        };
        // 書けない形 (診断済みの誤り) は捨てる一時値へ。
        let place = place.unwrap_or_else(|| Place::Temp(lw.temp(pty)));
        parts.push((place, pty));
    }
    LValue { parts, ty }
}

/// 左辺値の今の値 (inout の引数、出力ポートの子の側)。
pub fn lv_read(lw: &mut Lw<'_, '_>, lv: &LValue) -> Operand {
    match lv.parts.as_slice() {
        [(p, _)] => place_operand(*p),
        ps => {
            let ops: Vec<Operand> = ps.iter().map(|(p, _)| place_operand(*p)).collect();
            emit_op(lw, MirOp::Concat, &ops, lv.ty)
        }
    }
}

/// 代入の種類。
#[derive(Clone, Copy, Debug)]
pub enum StoreKind {
    /// ブロッキング (`Store`)。
    Blocking,
    /// ノンブロッキング (`ScheduleNba`)。代入内遅延の値。
    Nba(Option<Operand>),
}

/// 連続代入・ポート接続の左辺値 `lv` の書き込み先を、駆動の位置の局所番号に付け替える (局所番号の規則 (5)、
/// M2 plan.md §4.3)。配列の要素の選択は外す (要素の位置は `SlotEntry.off` が指す)。
///
/// `DrivePart` で書く葉のうち、宣言の範囲をはみ出した部分 (書きは無視。§11.5.1) は、捨てる一時値に分ける。
pub fn to_drive(lw: &mut Lw<'_, '_>, lv: LValue, drives: &[DriveLeaf]) -> DriveLv {
    let mut parts = Vec::with_capacity(lv.parts.len());
    for (k, (p, t)) in lv.parts.into_iter().enumerate() {
        let discard = |lw: &mut Lw<'_, '_>, t: VType| (DriveDst::Place(Place::Temp(lw.temp(t))), t);
        match (drives.get(k), p) {
            (Some(DriveLeaf::Slot(slot)), Place::Sig(mut s)) => {
                s.slot = *slot;
                s.sel.elem = None;
                parts.push((DriveDst::Place(Place::Sig(s)), t));
            }
            (Some(DriveLeaf::Part(d)), Place::Sig(s)) => {
                // 選択の先頭が負なら、下位のビットは範囲外。
                let low = match s.sel.bits {
                    BitSel::Const { lo, .. } => lo.min(0).unsigned_abs() as u32,
                    _ => 0,
                };
                let w = t.width().unwrap_or(0);
                let ty = |n| VType::int(n, false, t.is_four_state());
                debug_assert!(low + d.width <= w);
                let high = w - low - d.width;
                if high > 0 {
                    parts.push(discard(lw, ty(high)));
                }
                parts.push((DriveDst::Part(*d), ty(d.width)));
                if low > 0 {
                    parts.push(discard(lw, ty(low)));
                }
            }
            (Some(DriveLeaf::Discard), _) => parts.push(discard(lw, t)),
            (_, p) => parts.push((DriveDst::Place(p), t)),
        }
    }
    DriveLv { parts, ty: lv.ty }
}

/// 連続の駆動の書き込み先 1 個。
#[derive(Clone, Copy, Debug)]
pub enum DriveDst {
    /// 普通の書き込み先。
    Place(Place),
    /// 駆動の位置の一部のビット (`Inst::DrivePart`)。
    Part(DrivePart),
}

/// 連続代入・ポート接続の書き込み先 ([`LValue`] を [`to_drive`] で付け替えたもの。MSB 側から)。
#[derive(Clone, Debug)]
pub struct DriveLv {
    /// 部分 (書き込み先と型)。
    pub parts: Vec<(DriveDst, VType)>,
    /// 全体の型。
    pub ty: VType,
}

/// `lv = v` を連続の駆動として書く ([`store`] と同じ。`delay` は連続代入の遅延、§10.3.3)。
pub fn drive(lw: &mut Lw<'_, '_>, lv: &DriveLv, v: Operand, delay: Option<[Option<Operand>; 3]>) {
    split_store(lw, &lv.parts, lv.ty, v, |lw, d, v, t| match (d, delay) {
        (DriveDst::Part(d), _) => lw.b.push(Inst::DrivePart {
            slot: d.slot,
            pos: d.pos,
            width: d.width,
            src: v,
            delay,
        }),
        (DriveDst::Place(Place::Sig(dst)), Some(delay)) => {
            lw.b.push(Inst::DriveDelayed { dst, src: v, delay });
        }
        (DriveDst::Place(p), _) => set(lw, p, v, t),
    });
}

/// `lv = v` (`v` の型は `lv.ty` と同じ形)。連結の左辺は下位から順に部分を切り出して書く (§11.4.12)。
pub fn store(lw: &mut Lw<'_, '_>, lv: &LValue, v: Operand, kind: StoreKind) {
    split_store(lw, &lv.parts, lv.ty, v, |lw, p, v, t| {
        store_one(lw, p, v, t, kind);
    });
}

/// 値 `v` (型 `total`) を部分 `parts` (MSB 側から) に分け、下位から順に `one` で書く。
fn split_store<P: Copy>(
    lw: &mut Lw<'_, '_>,
    parts: &[(P, VType)],
    total: VType,
    v: Operand,
    one: impl Fn(&mut Lw<'_, '_>, P, Operand, VType),
) {
    if let [(p, t)] = parts {
        let v = coerce(lw, v, total, *t);
        one(lw, *p, v, *t);
        return;
    }
    let w = total.width().unwrap_or(0);
    let f = total.is_four_state();
    let v = pin(lw, v, total);
    let mut off = 0u32;
    for (p, t) in parts.iter().rev() {
        let pw = t.width().unwrap_or(0);
        let sh = if off > 0 {
            let a = int_const(lw, U32_2, u64::from(off));
            emit_op(lw, MirOp::Shr, &[v, a], total)
        } else {
            v
        };
        let part = if pw < w {
            emit_op(lw, MirOp::Truncate, &[sh], VType::int(pw, false, f))
        } else {
            sh
        };
        let part = coerce(lw, part, VType::int(pw, false, f), *t);
        one(lw, *p, part, *t);
        off += pw;
    }
}

fn store_one(lw: &mut Lw<'_, '_>, p: Place, v: Operand, ty: VType, kind: StoreKind) {
    match (p, kind) {
        (Place::Sig(s), StoreKind::Nba(delay)) => lw.b.push(Inst::ScheduleNba {
            dst: s,
            src: v,
            delay,
        }),
        // automatic 変数・一時値へのノンブロッキング代入は無い (sema)。ブロッキングとして書く。
        _ => set(lw, p, v, ty),
    }
}
