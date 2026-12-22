//! 関数・タスクの呼び出しと、システムタスク・関数の引数 (plan.md §5.2、§5.4、§6.4、M1-T14c)。
//!
//! # 利用者の関数・タスク (§13、R-7、N-16)
//! 呼び出しは終端命令 [`Terminator::Call`] で、ブロックを分ける。`args` は input/inout の引数を `params`
//! の順に (input は型検査が仮引数の型へ変換済み、inout は左辺値の今の値を仮引数の型へ変換)。output/inout
//! の書き戻し先は**呼び出しの時点で**添字を評価した書き込み先 ([要VCS確認 V-40])。書き込み先の型が仮引数の
//! 型と違う (幅の違い、連結) ときは、仮引数の型の一時値に受けて、戻った後で代入と同じ変換をして書く。
//!
//! # システムタスク・関数 (§20、§21、M1-T23、M1-T24)
//! 引数の位置の種類は表 ([`svsim_mir::systask`]) で決まる: 書き戻し (`Out`)、メモリ (`Mem`)、スコープ・信号
//! (`Scope`/`Sig`)、それ以外は値 (`Val`) か文字列リテラル (`Str`、エスケープ処理済み) か空 (`Empty`)。
//! 書式付きのタスクの書式は MIR を作る時点で解析する ([`FormatSpec`])。書式が文字列リテラルでない
//! `$sformat` だけは `fmt: None` (実行時に解析)。
//!
//! `$strobe`/`$monitor` は呼び出し箇所ごとに合成関数 ([`FuncKind::SysArgs`]) を作り、本体で引数を一時値に
//! 評価する (B-2)。`$monitor` の比較から除く引数 (`compare: false`) は、値が `$time`/`$stime`/`$realtime`
//! の呼び出しそのもの (変換を除いて) の引数 (§21.2.3、N-20)。
//!
//! **既知の制限 (M1)**: 合成関数の本体は Postponed で実行されるので、引数の中で呼んだ利用者関数が
//! モジュールの信号 (`SubrStatic` 以外) を書くと、実行時のエラー (runtime の Postponed での書き込みの
//! 禁止、§4.4.2.9、N-7) になる。コンパイル時の診断は M3 で入れる (呼び出しのグラフで書き込みを調べる)。
//!
//! # `%m` と名前付きブロック (§21.2.1.6)
//! 実行時の `%m` は本体のスコープ (`Proc.scope`/`Func.scope`) で表示される。本体の中の名前付きブロックの
//! 中の `$display("%m")` は、そのブロックのスコープを末尾の引数 ([`SysArg::Scope`]) に足し、`%m` の変換
//! 指定をその引数を使う変換に書き換える (幅・左寄せはそのまま。runtime はスコープの引数をスコープの名前で
//! 表示する)。`$strobe`/`$monitor` の合成関数はスコープを文のスコープにするので書き換えない。
//! 書式が文字列リテラルでない `$sformat` (実行時に解析) の `%m` は書き換えられないので、名前付きブロックの
//! 中では本体のスコープの名前になる (M1 の既知の制限)。

use svsim_mir::fmt::{FmtArg, FmtConv, FmtItem, FormatSpec, unescape};
use svsim_mir::{
    ArgDir, CallTarget, FuncId, FuncKind, Inst, LocalSigId, ParamDir, Place, ScopeRef, SigPlace,
    SigRef, SignalKind, Support, SysArg, SysArgRange, SysArgSlot, SysFuncId, SysTaskId, TaskExec,
    Terminator, VType,
};
use svsim_sema::hir::{Callee, DeclKind, ExprId, ExprKind, StmtId};
use svsim_sema::typeck::{TCallee, TExprId, TExprKind};

use crate::body::{BodyBuilder, DeclPlace, Lw, Src, install_spans, reserve_sysargs};
use crate::codes;
use crate::expr::{
    LValue, StoreKind, coerce, exact, expr, lv_read, lvalue, pin, store, to_temp, ty_of, x_const,
};
use crate::slots::SiteRes;

// ---------------------------------------------------------------------------------------------
// 利用者の関数・タスク
// ---------------------------------------------------------------------------------------------

/// 呼び出し先 (関数と相手のインスタンス)。解決できなければ `None` (エラボで診断済み)。
fn callee_of(src: Src<'_>, callee: TCallee) -> Option<(FuncId, CallTarget)> {
    match callee {
        TCallee::Subr(s) => Some((src.map.subr_func(s), CallTarget::Same)),
        TCallee::Hier(e) => match src.site(svsim_elab::SiteKey::Expr(e)) {
            SiteRes::Call { target, func } => Some((func, target)),
            _ => None,
        },
    }
}

/// 呼び出しの引数の方向 (`n` 個)。呼び出し先が分からなければ全部 input。
pub(crate) fn call_dirs(lw: &Lw<'_, '_>, src: Src<'_>, callee: TCallee, n: usize) -> Vec<ParamDir> {
    match callee_of(src, callee) {
        Some((f, _)) => {
            let ps = &lw.d.funcs[f].params;
            (0..n)
                .map(|i| ps.get(i).map_or(ParamDir::Input, |p| p.dir))
                .collect()
        }
        None => vec![ParamDir::Input; n],
    }
}

/// `Call` を出す。`inputs` は input の引数の値 (順に)、`args` は全部の引数の型付きの木。
/// 戻り値があればその一時値を返す。呼んだ後は次のブロックが今のブロックになる。
fn emit_call(
    lw: &mut Lw<'_, '_>,
    src: Src<'_>,
    func: FuncId,
    target: CallTarget,
    args: &[TExprId],
    inputs: &[svsim_mir::Operand],
) -> Option<svsim_mir::TempId> {
    let params: Vec<(ParamDir, VType)> = lw.d.funcs[func]
        .params
        .iter()
        .map(|p| (p.dir, p.ty))
        .collect();
    let fret = lw.d.funcs[func].ret.map(|(t, _)| t);
    let mut ins = inputs.iter().copied();
    let mut ops = Vec::new();
    let mut outs: Vec<(u32, Place)> = Vec::new();
    let mut post: Vec<(svsim_mir::TempId, VType, LValue)> = Vec::new();
    for (i, (&a, &(dir, pty))) in args.iter().zip(&params).enumerate() {
        match dir {
            ParamDir::Input => {
                let v = ins.next().unwrap_or_else(|| x_const(lw, pty));
                ops.push(v);
            }
            ParamDir::Inout | ParamDir::Output => {
                let lv = lvalue(lw, src, a);
                if dir == ParamDir::Inout {
                    let cur = lv_read(lw, &lv);
                    let v = coerce(lw, cur, lv.ty, pty);
                    // 書き戻しの前に読むので、信号の直接の読み出しは呼び出しの時点の値に固定する。
                    ops.push(pin(lw, v, pty));
                }
                match lv.single() {
                    Some(p) if lv.ty.same_shape(pty) => outs.push((i as u32, p)),
                    _ => {
                        let t = lw.temp(pty);
                        outs.push((i as u32, Place::Temp(t)));
                        post.push((t, pty, lv));
                    }
                }
            }
        }
    }
    let ret = fret.map(|t| lw.temp(t));
    let range = lw.b.arg_range(&ops);
    let next = lw.b.new_block();
    lw.b.term(Terminator::Call {
        func,
        target,
        args: range,
        ret: ret.map(Place::Temp),
        outs,
        next,
    });
    lw.b.switch(next);
    for (t, pty, lv) in post {
        let v = coerce(lw, svsim_mir::Operand::Temp(t), pty, lv.ty);
        store(lw, &lv, v, StoreKind::Blocking);
    }
    ret
}

/// 式の中の関数呼び出し (`inputs` は input の引数の値)。
pub(crate) fn apply_call(
    lw: &mut Lw<'_, '_>,
    src: Src<'_>,
    id: TExprId,
    inputs: &[svsim_mir::Operand],
) -> svsim_mir::Operand {
    let ty = ty_of(src, id);
    let TExprKind::Call { callee, args } = &src.typed.texprs[id].kind else {
        unreachable!()
    };
    let Some((f, target)) = callee_of(src, *callee) else {
        return x_const(lw, ty);
    };
    match emit_call(lw, src, f, target, args, inputs) {
        Some(t) => coerce(
            lw,
            svsim_mir::Operand::Temp(t),
            lw.d.funcs[f].ret.map_or(ty, |r| r.0),
            ty,
        ),
        None => x_const(lw, ty),
    }
}

/// タスク呼び出しの文 (§13.3)。
pub(crate) fn task_call(lw: &mut Lw<'_, '_>, stmt: StmtId, callee: &Callee, args: &[ExprId]) {
    let src = lw.src;
    let target = match callee {
        Callee::Subr(s) => Some((src.map.subr_func(*s), CallTarget::Same)),
        Callee::Hier(_) => match src.site(svsim_elab::SiteKey::TaskCall(stmt)) {
            SiteRes::Call { target, func } => Some((func, target)),
            _ => None,
        },
    };
    let Some((f, target)) = target else { return };
    let roots: Option<Vec<TExprId>> = args.iter().map(|a| src.typed.root(*a)).collect();
    let Some(roots) = roots else { return };
    let dirs: Vec<ParamDir> = lw.d.funcs[f].params.iter().map(|p| p.dir).collect();
    let mut inputs = Vec::new();
    for (k, (&r, d)) in roots.iter().zip(&dirs).enumerate() {
        if *d != ParamDir::Input {
            continue;
        }
        let v = expr(lw, src, r);
        let later = roots[k + 1..].iter().any(|j| src.typed.texprs[*j].effects);
        inputs.push(if later { pin(lw, v, ty_of(src, r)) } else { v });
    }
    let _ = emit_call(lw, src, f, target, &roots, &inputs);
}

// ---------------------------------------------------------------------------------------------
// システム関数
// ---------------------------------------------------------------------------------------------

/// 書き戻しの引数 (`SysArg::Out`)。左辺値が 1 個の書き込み先ならそれ、そうでなければ今の値を入れた
/// 一時値に受けて呼び出しの後で書く (`post` に足す)。
fn out_arg(
    lw: &mut Lw<'_, '_>,
    src: Src<'_>,
    root: TExprId,
    post: &mut Vec<(svsim_mir::TempId, LValue)>,
) -> SysArg {
    let lv = lvalue(lw, src, root);
    match lv.single() {
        Some(p) => SysArg::Out(p),
        None => {
            let cur = lv_read(lw, &lv);
            let t = to_temp(lw, cur, lv.ty);
            post.push((t, lv));
            SysArg::Out(Place::Temp(t))
        }
    }
}

fn finish_post(lw: &mut Lw<'_, '_>, post: Vec<(svsim_mir::TempId, LValue)>) {
    for (t, lv) in post {
        store(lw, &lv, svsim_mir::Operand::Temp(t), StoreKind::Blocking);
    }
}

fn sys_range(lw: &mut Lw<'_, '_>, args: Vec<SysArg>) -> SysArgRange {
    let start = lw.b.sys_args.len() as u32;
    let n = args.len() as u32;
    lw.b.sys_args.extend(args);
    SysArgRange::new(start, n)
}

/// 式の中のシステム関数 (`inputs` は書き戻しでない引数の値)。
pub(crate) fn apply_syscall(
    lw: &mut Lw<'_, '_>,
    src: Src<'_>,
    id: TExprId,
    inputs: &[svsim_mir::Operand],
) -> svsim_mir::Operand {
    let ty = ty_of(src, id);
    let TExprKind::SysCall { func, args } = &src.typed.texprs[id].kind else {
        unreachable!()
    };
    let info = func.info();
    let mut ins = inputs.iter().copied();
    let mut sargs = Vec::with_capacity(args.len());
    let mut post = Vec::new();
    for (i, a) in args.iter().enumerate() {
        let Some(a) = *a else {
            sargs.push(SysArg::Empty);
            continue;
        };
        if info.args.dir_of(i) == Some(ArgDir::Out) {
            sargs.push(out_arg(lw, src, a, &mut post));
        } else {
            let v = match ins.next() {
                Some(v) => exact(lw, src, a, v),
                None => x_const(lw, ty_of(src, a)),
            };
            sargs.push(SysArg::Val(v));
        }
    }
    let rt = info
        .ret_type(args.first().copied().flatten().map(|a| ty_of(src, a)))
        .unwrap_or(ty);
    let t = lw.temp(rt);
    let range = sys_range(lw, sargs);
    lw.b.push(Inst::SysFunc {
        id: *func,
        dst: Place::Temp(t),
        args: range,
    });
    finish_post(lw, post);
    coerce(lw, svsim_mir::Operand::Temp(t), rt, ty)
}

// ---------------------------------------------------------------------------------------------
// システムタスク
// ---------------------------------------------------------------------------------------------

/// メモリの引数の局所番号 (`$readmemh` の第 2 引数)。
fn mem_arg(lw: &mut Lw<'_, '_>, src: Src<'_>, e: ExprId) -> Option<LocalSigId> {
    match &src.m.exprs[e].kind {
        ExprKind::Name(d) => match src.decl(*d) {
            Some(DeclPlace::Sig(s)) => Some(s),
            Some(DeclPlace::Auto(_)) => {
                let span = src.m.exprs[e].span;
                lw.error(
                    codes::UN0406,
                    span,
                    "unsupported: an automatic memory as the argument of a system task \
                     (planned for M3)",
                );
                None
            }
            None => None,
        },
        ExprKind::HierName(_) => src.hier_slot(e),
        _ => None,
    }
}

/// スコープまたは信号の引数 (`$dumpvars` の 2 番目以降、`$printtimescale`。M1-T24)。
fn ref_arg(src: Src<'_>, e: ExprId) -> Option<SysArg> {
    match &src.m.exprs[e].kind {
        ExprKind::Name(d) => {
            let x = &src.m.decls[*d];
            if !matches!(x.kind, DeclKind::Var | DeclKind::Net(_) | DeclKind::Event) {
                return None;
            }
            match src.decl(*d)? {
                DeclPlace::Sig(s) => Some(SysArg::Sig(SigRef::same(s))),
                DeclPlace::Auto(_) => None,
            }
        }
        ExprKind::HierName(_) => match src.site(svsim_elab::SiteKey::Expr(e)) {
            SiteRes::Scope(r) => Some(SysArg::Scope(r)),
            SiteRes::Sig(r) => Some(SysArg::Sig(r)),
            _ => None,
        },
        _ => None,
    }
}

/// 文字列リテラルなら、エスケープを処理したバイト列。
fn str_lit(src: Src<'_>, e: ExprId) -> Option<Vec<u8>> {
    match &src.m.exprs[e].kind {
        ExprKind::StrLit(raw) => Some(unescape(raw).map_or_else(|_| raw.to_vec(), |(b, _)| b)),
        _ => None,
    }
}

/// 書式 (§21.2.1)。書式の誤り (sema の警告 `SM0113`) でも実行はする: 引数の不足は足りない変換指定を
/// 捨て、それ以外の誤りは文字列リテラルを書式として解析せずにそのまま表示する。
fn build_format(fa: &[FmtArg<'_>], radix: svsim_logic::fmt::FmtRadix) -> FormatSpec {
    if let Ok(s) = FormatSpec::from_args(fa, radix) {
        return s;
    }
    // 引数の不足: 空の引数を足して解析し、足した引数を使う変換指定を捨てる。
    let n = fa.len();
    let mut padded: Vec<FmtArg<'_>> = fa.to_vec();
    for _ in 0..64 {
        padded.push(FmtArg::Empty);
        if let Ok(mut s) = FormatSpec::from_args(&padded, radix) {
            s.n_args = n as u32;
            s.items.retain(|it| match it {
                FmtItem::Conv { arg: Some(a), .. } => (*a as usize) < n,
                FmtItem::Empty { arg } | FmtItem::Arg { arg } => (*arg as usize) < n,
                _ => true,
            });
            return s;
        }
    }
    // それ以外: リテラルは文字列のまま。
    let mut spec = FormatSpec {
        default_radix: radix,
        text: Vec::new(),
        items: Vec::new(),
        n_args: n as u32,
    };
    for (i, a) in fa.iter().enumerate() {
        let i = i as u32;
        match a {
            FmtArg::Literal(raw) | FmtArg::RuntimeFormat(raw) => {
                let b = unescape(raw).map_or_else(|_| raw.to_vec(), |(b, _)| b);
                let start = spec.text.len() as u32;
                spec.text.extend_from_slice(&b);
                spec.items.push(FmtItem::Text {
                    start,
                    len: b.len() as u32,
                });
            }
            FmtArg::Value => spec.items.push(FmtItem::Arg { arg: i }),
            FmtArg::Empty => spec.items.push(FmtItem::Empty { arg: i }),
        }
    }
    spec
}

/// `%m` を、末尾に足すスコープの引数 (番号 `arg`) を使う変換に書き換える (モジュールの doc)。
/// 書き換えたら `true`。
fn retarget_module(spec: &mut FormatSpec, arg: u32) -> bool {
    let mut hit = false;
    for it in &mut spec.items {
        if let FmtItem::Conv { spec: c, arg: a } = it
            && c.conv == FmtConv::Module
        {
            c.conv = FmtConv::Str;
            *a = Some(arg);
            hit = true;
        }
    }
    if hit {
        spec.n_args += 1;
    }
    hit
}

/// 引数の書式の種類。
fn fmt_args<'s>(src: Src<'s>, args: &'s [Option<ExprId>]) -> Vec<FmtArg<'s>> {
    args.iter()
        .map(|a| match a {
            None => FmtArg::Empty,
            Some(e) => match &src.m.exprs[*e].kind {
                ExprKind::StrLit(raw) => FmtArg::Literal(raw),
                _ => FmtArg::Value,
            },
        })
        .collect()
}

/// 書式 `spec` の `%v` (§21.2.1.5) に当たる引数か (`k` は書式から数えた番号)。
fn is_strength_arg(spec: &FormatSpec, k: usize) -> bool {
    spec.items.iter().any(|it| {
        matches!(it, FmtItem::Conv { spec, arg: Some(a) }
            if spec.conv == FmtConv::Strength && *a as usize == k)
    })
}

/// 局所番号 `slot` の信号がネットか (信号の種類は特殊化の全インスタンスで同じ)。
fn is_net_slot(lw: &Lw<'_, '_>, slot: LocalSigId) -> bool {
    let mut insts = lw.d.insts.iter_enumerated();
    insts
        .find(|(_, i)| i.spec == lw.spec)
        .is_some_and(|(id, _)| lw.d.signals[lw.d.slot(id, slot).sig].kind == SignalKind::Net)
}

/// `%v` の引数 `r` が信号 (の定数の選択) なら、強度付きで読む場所 (M2 plan.md §3.7、R-3)。それ以外の式は `None` で、
/// 4 値の値を渡す (strong とみなす)。ネットの定数でない選択 (`w[i]`) もこの扱いになるので、警告 `EL0409` を出す。
fn strength_place(lw: &mut Lw<'_, '_>, src: Src<'_>, r: TExprId) -> Option<SigPlace> {
    let mut e = r;
    while let TExprKind::Select { base, .. } = &src.typed.texprs[e].kind {
        e = *base;
    }
    let net = match &src.typed.texprs[e].kind {
        TExprKind::Signal(d) => matches!(src.m.decls[*d].kind, DeclKind::Net(_)),
        TExprKind::Hier(h) => src.hier_slot(*h).is_some_and(|s| is_net_slot(lw, s)),
        _ => return None,
    };
    if !ty_of(src, r).is_int() {
        return None;
    }
    if crate::slots::has_dynamic_select(src.typed, r) {
        if net {
            lw.warn(
                codes::EL0409,
                src.typed.texprs[r].span,
                "`%v` of a net select whose index is not a constant shows the value with `strong` \
                 strength, not the actual strength of the net (§21.2.1.5)",
            );
        }
        return None;
    }
    match lvalue(lw, src, r).single() {
        Some(Place::Sig(p)) => Some(p),
        _ => None,
    }
}

/// システムタスクの文 (§20、§21)。
pub(crate) fn sys_task(lw: &mut Lw<'_, '_>, task: SysTaskId, args: &[Option<ExprId>]) {
    let src = lw.src;
    let info = task.info();
    match info.support {
        Support::Unsupported { .. } => return, // sema が `UN` 済み
        Support::NoOp => {
            // 引数は使わない (文字列リテラル以外は空として渡す)。
            let sargs: Vec<SysArg> = args
                .iter()
                .map(|a| match a.and_then(|e| str_lit(src, e)) {
                    Some(b) => SysArg::Str(lw.b.str_range(&b)),
                    None => SysArg::Empty,
                })
                .collect();
            let range = sys_range(lw, sargs);
            lw.b.push(Inst::SysTask {
                id: task,
                fmt: None,
                args: range,
            });
            return;
        }
        Support::Exec => {}
    }
    if info.exec != TaskExec::Immediate {
        sysargs_task(lw, task, args);
        return;
    }
    // 書式 (実行時まで分からなければ `None`) と、その最初の引数の番号。
    let fmt_start = info.args.format_start().filter(|&s| s <= args.len());
    let mut spec = fmt_start
        .filter(|&s| {
            let lit = args.get(s).copied().flatten();
            let lit = lit.is_some_and(|e| matches!(src.m.exprs[e].kind, ExprKind::StrLit(_)));
            task != SysTaskId::SFormat || lit
        })
        .map(|s| {
            let radix = info.default_radix;
            let radix = radix.unwrap_or(svsim_logic::fmt::FmtRadix::Dec);
            build_format(&fmt_args(src, &args[s..]), radix)
        });
    let strength = |i: usize| match (&spec, fmt_start) {
        (Some(s), Some(start)) => i >= start && is_strength_arg(s, i - start),
        _ => false,
    };
    let strength: Vec<bool> = (0..args.len()).map(strength).collect();
    let mut sargs = Vec::with_capacity(args.len());
    let mut post = Vec::new();
    for (i, a) in args.iter().enumerate() {
        let Some(e) = *a else {
            sargs.push(SysArg::Empty);
            continue;
        };
        let sa = match info.args.dir_of(i) {
            Some(ArgDir::Out) => match src.typed.root(e) {
                Some(r) => out_arg(lw, src, r, &mut post),
                None => SysArg::Empty,
            },
            Some(ArgDir::Mem) => match mem_arg(lw, src, e) {
                Some(s) => SysArg::Mem(s),
                None => SysArg::Empty,
            },
            Some(ArgDir::Ref) => ref_arg(src, e)
                .unwrap_or_else(|| SysArg::Scope(ScopeRef::same(src.map.root_scope()))),
            _ => match str_lit(src, e) {
                Some(b) => SysArg::Str(lw.b.str_range(&b)),
                None => match src.typed.root(e) {
                    Some(r)
                        if strength[i]
                            && let Some(place) = strength_place(lw, src, r) =>
                    {
                        SysArg::StrengthOf { place }
                    }
                    Some(r) => {
                        let v = expr(lw, src, r);
                        let v = exact(lw, src, r, v);
                        let later = args[i + 1..]
                            .iter()
                            .flatten()
                            .filter_map(|x| src.typed.root(*x))
                            .any(|x| src.typed.texprs[x].effects);
                        SysArg::Val(if later { pin(lw, v, ty_of(src, r)) } else { v })
                    }
                    None => SysArg::Empty,
                },
            },
        };
        sargs.push(sa);
    }
    let mut fmt = None;
    if let (Some(mut spec), Some(start)) = (spec.take(), fmt_start) {
        if lw.scope != lw.body_scope && retarget_module(&mut spec, (args.len() - start) as u32) {
            sargs.push(SysArg::Scope(ScopeRef::same(lw.scope)));
        }
        fmt = Some(lw.d.formats.push(spec));
    }
    let range = sys_range(lw, sargs);
    lw.b.push(Inst::SysTask {
        id: task,
        fmt,
        args: range,
    });
    finish_post(lw, post);
}

/// 値が `$time`/`$stime`/`$realtime` の呼び出しそのもの (変換を除いて) か (N-20)。
fn is_time_call(src: Src<'_>, mut r: TExprId) -> bool {
    loop {
        match &src.typed.texprs[r].kind {
            TExprKind::Conv { arg, .. } => r = *arg,
            TExprKind::SysCall { func, .. } => {
                return matches!(
                    func,
                    SysFuncId::Time | SysFuncId::STime | SysFuncId::RealTime
                );
            }
            _ => return false,
        }
    }
}

/// `$strobe`/`$monitor` (§21.2.2、§21.2.3、B-2): 合成関数を作り、`Strobe`/`Monitor` を出す。
fn sysargs_task(lw: &mut Lw<'_, '_>, task: SysTaskId, args: &[Option<ExprId>]) {
    let src = lw.src;
    let info = task.info();
    let fa = fmt_args(src, args);
    let spec = build_format(
        &fa,
        info.default_radix
            .unwrap_or(svsim_logic::fmt::FmtRadix::Dec),
    );
    let strength: Vec<bool> = (0..args.len()).map(|i| is_strength_arg(&spec, i)).collect();
    let fmt = lw.d.formats.push(spec);
    let span = lw.b.span;
    let fid = reserve_sysargs(
        lw,
        FuncKind::SysArgs {
            sys: task,
            fmt: Some(fmt),
            args: Vec::new(),
        },
        span,
    );
    // 合成関数の本体を、組み立て器を入れ替えて作る。
    let outer = std::mem::replace(
        &mut lw.b,
        BodyBuilder::new(
            svsim_common::IndexVec::new(),
            svsim_mir::FrameBuilder::new(),
            span,
        ),
    );
    let (outer_code, outer_up, outer_sys) = (lw.code, lw.up, lw.in_sysargs);
    lw.code = svsim_mir::CodeRef::Func(fid);
    lw.in_sysargs = true;
    let mut slots = Vec::with_capacity(args.len());
    for (i, a) in args.iter().enumerate() {
        let Some(e) = *a else {
            slots.push(SysArgSlot::Empty);
            continue;
        };
        if let Some(b) = str_lit(src, e) {
            slots.push(SysArgSlot::Str(lw.b.str_range(&b)));
            continue;
        }
        match src.typed.root(e) {
            Some(r)
                if strength[i]
                    && let Some(place) = strength_place(lw, src, r) =>
            {
                slots.push(SysArgSlot::StrengthOf { place });
            }
            Some(r) => {
                let ty = ty_of(src, r);
                let v = expr(lw, src, r);
                let t = to_temp(lw, v, ty);
                slots.push(SysArgSlot::Val {
                    temp: t,
                    ty,
                    compare: !is_time_call(src, r),
                });
            }
            None => slots.push(SysArgSlot::Empty),
        }
    }
    let inner = std::mem::replace(&mut lw.b, outer);
    lw.code = outer_code;
    lw.up = outer_up;
    lw.in_sysargs = outer_sys;
    if let FuncKind::SysArgs { args: a, .. } = &mut lw.d.funcs[fid].kind {
        *a = slots;
    }
    crate::body::check_frame(lw.diags, &inner, span);
    let (body, spans) = inner.finish(Terminator::Return, lw.classes);
    install_spans(lw.d, svsim_mir::CodeRef::Func(fid), spans, &body);
    lw.d.funcs[fid].body = body;
    lw.b.push(match info.exec {
        TaskExec::Monitor => Inst::Monitor { func: fid },
        _ => Inst::Strobe { func: fid },
    });
}
