//! 文の下ろし方 (CFG。plan.md §5.2、§9〜§13、M1-T14c)。
//!
//! 文の木は作業用の列 (`SW`) で反復してたどる (Rust の再帰を使わない。R-7、else-if の連鎖は HIR で平ら)。
//! 制御の文は、条件の評価と分岐を今のブロックに出し、本体を下ろす作業を「ブロックに移る → 本体 →
//! 合流へ飛ぶ」の順に列に積む。
//!
//! - `if` (§12.4): 条件の真理値で `Branch { unknown: None }` (X/Z は偽)。
//! - `case` (§12.5): 選択の式と全項目を先に評価して `Switch`。
//! - `for`/`while` (§12.7): 先頭で条件を評価するループ。`repeat (n)` (§12.7.2) は入口で回数を一時値に写し
//!   (フレームにあるので中断をまたいでも呼び出しごとに別。B-1)、`n > 0` で回る (X/Z と負の回数は 0 回)。
//! - `forever`: 無条件のループ。
//! - `#d s` (§9.4.1): `Delay`。0 なら Inactive (R-14、runtime が実行時の値で決める)。
//! - `@(...) s`、`@* s`、`wait (c) s`: `event.rs`。
//! - `fork ... join` (§9.3.2): 子の文ごとに `ForkChild` のプロセスを作り (本体は後で。`body.rs` の [`Job`])、
//!   `Fork` で中断して `join` から続ける。
//! - 代入 (§10.4): ブロッキングは `Store`、ノンブロッキングは `ScheduleNba` (右辺と左辺の添字はその場で
//!   評価。§10.4.2、R-27)。代入内遅延 (§9.4.5) は「右辺を一時値に → `Delay` → 書く」、ノンブロッキングなら
//!   `ScheduleNba { delay }`。ブロッキングの代入内イベント制御は「右辺を一時値に → イベント制御 → 書く」
//!   (N-11。ノンブロッキングの代入内イベント制御は sema が `UN0210`)。
//!
//! [`Job`]: crate::body::Job

use svsim_common::Idx;
use svsim_mir::{Inst, MirScopeId, Operand, Terminator, VType};
use svsim_sema::hir::{CaseKind, DeclId, ExprId, StmtId, StmtKind, SubrId, Timing};

use crate::body::{Lw, Src, reserve_fork_child, stmt_scope};
use crate::codes;
use crate::expr::{
    StoreKind, U32_2, coerce, expr, int_const, lv_read, lvalue, pin, store, to_temp, truth, ty_of,
};
use crate::ports::PortConnSource;

/// 文の作業 1 個。
#[derive(Clone, Copy, Debug)]
enum SW {
    /// 文を今のブロックから下ろす。
    Stmt(StmtId),
    /// 今のブロックを `b` にする (前のブロックは終わっている)。
    Switch(svsim_mir::BlockId),
    /// 今のブロックを `Jump(b)` で終える。
    Jump(svsim_mir::BlockId),
    /// 今のスコープを戻す (`%m`)。
    Scope(MirScopeId),
    /// `for` の初期化の後: 条件の評価から。
    ForHead {
        cond: ExprId,
        step: Option<StmtId>,
        body: StmtId,
    },
}

/// 文 `root` (とその中の文) を下ろす。
pub fn lower_stmt(lw: &mut Lw<'_, '_>, root: StmtId) {
    let mut work = vec![SW::Stmt(root)];
    while let Some(w) = work.pop() {
        match w {
            SW::Stmt(s) => stmt(lw, s, &mut work),
            SW::Switch(b) => lw.b.switch(b),
            SW::Jump(b) => lw.b.term(Terminator::Jump(b)),
            SW::Scope(s) => lw.scope = s,
            SW::ForHead { cond, step, body } => loop_head(lw, cond, step, body, &mut work),
        }
    }
}

/// 条件付きのループの頭 (`while`、`for`)。
fn loop_head(
    lw: &mut Lw<'_, '_>,
    cond: ExprId,
    step: Option<StmtId>,
    body: StmtId,
    work: &mut Vec<SW>,
) {
    let src = lw.src;
    let h = lw.b.new_block();
    lw.b.goto(h);
    let (bb, x) = (lw.b.new_block(), lw.b.new_block());
    let c = cond_value(lw, src, cond);
    lw.b.term(Terminator::Branch {
        cond: c,
        then_: bb,
        else_: x,
        unknown: None,
    });
    work.push(SW::Switch(x));
    work.push(SW::Jump(h));
    if let Some(st) = step {
        work.push(SW::Stmt(st));
    }
    work.push(SW::Stmt(body));
    work.push(SW::Switch(bb));
}

/// 条件の式の真理値 (1 ビット)。
pub(crate) fn cond_value(lw: &mut Lw<'_, '_>, src: Src<'_>, e: ExprId) -> Operand {
    match src.typed.root(e) {
        Some(r) => {
            let v = expr(lw, src, r);
            truth(lw, v, ty_of(src, r))
        }
        None => int_const(lw, crate::expr::BIT2, 0),
    }
}

fn stmt(lw: &mut Lw<'_, '_>, s: StmtId, work: &mut Vec<SW>) {
    let src = lw.src;
    let st = &src.m.stmts[s];
    lw.b.span = st.span;
    match &st.kind {
        StmtKind::Null | StmtKind::Error => {}
        StmtKind::Assign {
            lhs,
            rhs,
            nonblocking,
            timing,
        } => assign(lw, *lhs, *rhs, *nonblocking, timing.as_ref()),
        StmtKind::Block { scope, par, stmts } => {
            let inner = scope.map(|sc| src.map.scopes[sc.index()]);
            if *par {
                fork(lw, inner.unwrap_or(lw.scope), stmts);
                return;
            }
            if let Some(sc) = inner {
                work.push(SW::Scope(lw.scope));
                lw.scope = sc;
            }
            work.extend(stmts.iter().rev().map(|x| SW::Stmt(*x)));
        }
        StmtKind::If { arms, else_stmt } => {
            let j = lw.b.new_block();
            let mut bodies = Vec::with_capacity(arms.len() + 1);
            for a in arms {
                let c = cond_value(lw, src, a.cond);
                let (t, n) = (lw.b.new_block(), lw.b.new_block());
                lw.b.term(Terminator::Branch {
                    cond: c,
                    then_: t,
                    else_: n,
                    unknown: None,
                });
                bodies.push((t, Some(a.body)));
                lw.b.switch(n);
            }
            bodies.push((lw.b.cur, *else_stmt));
            work.push(SW::Switch(j));
            for (b, body) in bodies.into_iter().rev() {
                work.push(SW::Jump(j));
                if let Some(x) = body {
                    work.push(SW::Stmt(x));
                }
                work.push(SW::Switch(b));
            }
        }
        StmtKind::Case { kind, sel, items } => {
            let Some(sr) = src.typed.root(*sel) else {
                return;
            };
            let sv = expr(lw, src, sr);
            let any_eff = items
                .iter()
                .flat_map(|i| &i.labels)
                .filter_map(|l| src.typed.root(*l))
                .any(|r| src.typed.texprs[r].effects);
            let sv = if any_eff {
                pin(lw, sv, ty_of(src, sr))
            } else {
                sv
            };
            let j = lw.b.new_block();
            let mut arms = Vec::new();
            let mut default = j;
            let mut bodies = Vec::new();
            for it in items {
                let b = lw.b.new_block();
                bodies.push((b, it.body));
                if it.is_default {
                    default = b;
                    if it.labels.is_empty() {
                        continue;
                    }
                }
                let mut labels = Vec::with_capacity(it.labels.len());
                for l in &it.labels {
                    match src.typed.root(*l) {
                        Some(r) => {
                            let v = expr(lw, src, r);
                            labels.push(if any_eff {
                                pin(lw, v, ty_of(src, r))
                            } else {
                                v
                            });
                        }
                        None => labels.push(int_const(lw, ty_of(src, sr), 0)),
                    }
                }
                arms.push((labels, b));
            }
            lw.b.term(Terminator::Switch {
                kind: match kind {
                    CaseKind::Case => svsim_mir::CaseKind::Case,
                    CaseKind::Casez => svsim_mir::CaseKind::Casez,
                    CaseKind::Casex => svsim_mir::CaseKind::Casex,
                },
                sel: sv,
                arms,
                default,
            });
            work.push(SW::Switch(j));
            for (b, body) in bodies.into_iter().rev() {
                work.push(SW::Jump(j));
                work.push(SW::Stmt(body));
                work.push(SW::Switch(b));
            }
        }
        StmtKind::For {
            init,
            cond,
            step,
            body,
        } => {
            work.push(SW::ForHead {
                cond: *cond,
                step: Some(*step),
                body: *body,
            });
            work.push(SW::Stmt(*init));
        }
        StmtKind::While { cond, body } => loop_head(lw, *cond, None, *body, work),
        StmtKind::Repeat { count, body } => {
            let Some(r) = src.typed.root(*count) else {
                return;
            };
            let ty = ty_of(src, r);
            let ty = if ty.is_int() { ty } else { VType::INTEGER };
            let v = expr(lw, src, r);
            let v = coerce(lw, v, ty_of(src, r), ty);
            let n = to_temp(lw, v, ty);
            let h = lw.b.new_block();
            lw.b.goto(h);
            let zero = int_const(lw, ty, 0);
            let c = crate::body::emit_op(
                lw,
                svsim_mir::MirOp::Gt {
                    signed: ty.is_signed(),
                },
                &[Operand::Temp(n), zero],
                VType::int(1, false, ty.is_four_state()),
            );
            let (bb, x) = (lw.b.new_block(), lw.b.new_block());
            lw.b.term(Terminator::Branch {
                cond: c,
                then_: bb,
                else_: x,
                unknown: None,
            });
            // 本体の後で回数を 1 減らして頭へ。
            let dec = lw.b.new_block();
            work.push(SW::Switch(x));
            work.push(SW::Jump(h));
            work.push(SW::Switch(dec));
            work.push(SW::Jump(dec));
            work.push(SW::Stmt(*body));
            work.push(SW::Switch(bb));
            // dec ブロックの中身は先に作っておく。
            let cur = lw.b.cur;
            lw.b.switch(dec);
            let one = int_const(lw, ty, 1);
            let a = lw.b.small_args(&[Operand::Temp(n), one]);
            lw.b.push(Inst::Op {
                dst: svsim_mir::Place::Temp(n),
                op: svsim_mir::MirOp::Sub,
                args: a,
                ty,
            });
            lw.b.switch(cur);
        }
        StmtKind::Forever { body } => {
            let h = lw.b.new_block();
            lw.b.goto(h);
            let x = lw.b.new_block();
            work.push(SW::Switch(x));
            work.push(SW::Jump(h));
            work.push(SW::Stmt(*body));
        }
        StmtKind::Timed { control, body } => {
            timing(lw, control, Some(*body));
            work.push(SW::Stmt(*body));
        }
        StmtKind::Wait { cond, body } => {
            crate::event::wait(lw, *cond);
            work.push(SW::Stmt(*body));
        }
        StmtKind::Trigger { target } => {
            if let Some(slot) = src
                .typed
                .root(*target)
                .and_then(|r| crate::event::whole_slot(src, r))
            {
                lw.b.push(Inst::Trigger { ev: slot });
            }
        }
        StmtKind::TaskCall { callee, args } => crate::subr::task_call(lw, s, callee, args),
        StmtKind::SysTask { task, args } => crate::subr::sys_task(lw, *task, args),
        StmtKind::ExprStmt(e) => {
            if let Some(r) = src.typed.root(*e) {
                let _ = expr(lw, src, r);
            }
        }
    }
}

/// タイミング制御 (`body` は `@*` の感度を集める文)。終わると再開のブロックが今のブロック。
fn timing(lw: &mut Lw<'_, '_>, t: &Timing, body: Option<StmtId>) {
    let src = lw.src;
    match t {
        Timing::Delay(e) => {
            let amount = match src.typed.root(*e) {
                Some(r) => expr(lw, src, r),
                None => int_const(lw, U32_2, 0),
            };
            let r = lw.b.new_block();
            lw.b.term(Terminator::Delay { amount, resume: r });
            lw.b.switch(r);
        }
        Timing::Event(items) => crate::event::event_control(lw, items),
        Timing::Implicit => crate::event::implicit(lw, body),
        Timing::Repeat { events, .. } => {
            // sema が `UN0210` 済み。イベント制御 1 回として下ろす。
            let span = lw.b.span;
            lw.error(
                codes::UN0404,
                span,
                "unsupported: `repeat` in an intra-assignment timing control (planned for M2)",
            );
            crate::event::event_control(lw, events);
        }
    }
}

/// `fork ... join` (§9.3.2)。
fn fork(lw: &mut Lw<'_, '_>, scope: MirScopeId, stmts: &[StmtId]) {
    let mut children = Vec::with_capacity(stmts.len());
    for &s in stmts {
        let sc = stmt_scope(lw, s, scope);
        children.push(reserve_fork_child(lw, s, sc));
    }
    let j = lw.b.new_block();
    lw.b.term(Terminator::Fork { children, join: j });
    lw.b.switch(j);
}

/// 代入の文 (§10.4、§9.4.5)。
fn assign(
    lw: &mut Lw<'_, '_>,
    lhs: ExprId,
    rhs: ExprId,
    nonblocking: bool,
    timing_: Option<&Timing>,
) {
    let src = lw.src;
    let (Some(l), Some(r)) = (src.typed.root(lhs), src.typed.root(rhs)) else {
        return;
    };
    let lt = ty_of(src, l);
    let v = expr(lw, src, r);
    let rt = ty_of(src, r);
    match (nonblocking, timing_) {
        (false, None) => {
            let lv = lvalue(lw, src, l);
            let v = coerce(lw, v, rt, lt);
            store(lw, &lv, v, StoreKind::Blocking);
        }
        (false, Some(t)) => {
            // 右辺はその場で評価し、書くのは遅延・イベントの後 (左辺の添字もそのとき。§9.4.5)。
            let t0 = to_temp(lw, v, rt);
            timing(lw, t, None);
            let lv = lvalue(lw, src, l);
            let v = coerce(lw, Operand::Temp(t0), rt, lt);
            store(lw, &lv, v, StoreKind::Blocking);
        }
        (true, None) => {
            let v = pin(lw, v, rt);
            let lv = lvalue(lw, src, l);
            let v = coerce(lw, v, rt, lt);
            store(lw, &lv, v, StoreKind::Nba(None));
        }
        (true, Some(Timing::Delay(d))) => {
            let v = pin(lw, v, rt);
            let lv = lvalue(lw, src, l);
            let v = coerce(lw, v, rt, lt);
            let dl = src.typed.root(*d).map(|dr| {
                let x = expr(lw, src, dr);
                pin(lw, x, ty_of(src, dr))
            });
            store(lw, &lv, v, StoreKind::Nba(dl));
        }
        (true, Some(_)) => {
            // ノンブロッキングの代入内イベント制御 (N-11): sema が `UN0210` 済み。
            let span = lw.b.span;
            lw.error(
                codes::UN0404,
                span,
                "unsupported: an event control in a nonblocking assignment (planned for M2)",
            );
        }
    }
}

/// 連続代入の本体 (§10.3): 右辺を評価して書く (終端の `WaitStatic` は呼び出し側)。
pub fn cont_assign(lw: &mut Lw<'_, '_>, lhs: ExprId, rhs: ExprId) {
    assign(lw, lhs, rhs, false, None);
}

/// ネット宣言の代入 `wire w = e;` の本体 (§10.3.1)。
pub fn net_decl_assign(lw: &mut Lw<'_, '_>, decl: DeclId) {
    let src = lw.src;
    let Some(r) = src.m.decls[decl].init.and_then(|e| src.typed.root(e)) else {
        return;
    };
    let Some(crate::body::DeclPlace::Sig(slot)) = src.decl(decl) else {
        return;
    };
    let dt = src.typed.decl_type(decl).vtype;
    let v = expr(lw, src, r);
    let v = coerce(lw, v, ty_of(src, r), dt);
    lw.b.push(Inst::Store {
        dst: svsim_mir::SigPlace::whole(slot),
        src: v,
        driver: None,
    });
}

/// 変数宣言の初期化子の関数の本体 (§6.8、§5.5。`InitAction::Run`)。
pub fn init_expr(lw: &mut Lw<'_, '_>, decl: DeclId) {
    net_decl_assign(lw, decl);
}

/// automatic のサブルーチンの局所変数の初期化子 (呼び出しのたびに。§6.21)。
pub fn auto_inits(lw: &mut Lw<'_, '_>, s: SubrId) {
    let src = lw.src;
    if src.autos.is_empty() {
        return;
    }
    let sd = &src.m.subrs[s];
    for (d, x) in src.m.decls.iter_enumerated() {
        let Some(init) = x.init else { continue };
        if sd.args.contains(&d) || sd.ret == Some(d) {
            continue;
        }
        let Some(crate::body::DeclPlace::Auto(id)) = src.decl(d) else {
            continue;
        };
        let Some(r) = src.typed.root(init) else {
            continue;
        };
        let dt = src.typed.decl_type(d).vtype;
        let v = expr(lw, src, r);
        let v = coerce(lw, v, ty_of(src, r), dt);
        crate::expr::set(
            lw,
            svsim_mir::Place::Auto(svsim_mir::AutoPlace {
                up: lw.up,
                id,
                sel: svsim_mir::Sel::WHOLE,
            }),
            v,
            dt,
        );
    }
}

/// コラプスしないポート接続の本体 (§23.3.3、plan.md §5.6)。親の特殊化のコード。
pub fn port_conn(
    lw: &mut Lw<'_, '_>,
    pc: &PortConnSource,
    cm: &svsim_sema::hir::ModuleDef,
    csp: &svsim_elab::Specialization,
) {
    let psrc = lw.src;
    let csrc = Src {
        m: cm,
        typed: &csp.typed,
        sp: csp,
        map: psrc.map,
        autos: &[],
        port: Some(&pc.child_slots),
    };
    let Some(pr) = psrc.typed.root(pc.parent_expr) else {
        return;
    };
    let child_lv = |lw: &mut Lw<'_, '_>| -> Option<crate::expr::LValue> {
        match pc.child_expr {
            None => pc.child_slots.first().map(|(_, s)| crate::expr::LValue {
                parts: vec![(
                    svsim_mir::Place::Sig(svsim_mir::SigPlace::whole(*s)),
                    pc.port_ty,
                )],
                ty: pc.port_ty,
            }),
            Some(e) => csp.typed.root(e).map(|r| lvalue(lw, csrc, r)),
        }
    };
    match pc.dir {
        svsim_sema::hir::PortDir::Output => {
            let Some(clv) = child_lv(lw) else { return };
            let mut v = lv_read(lw, &clv);
            let mut ct = clv.ty;
            for (k, t) in &pc.out_conv {
                v = crate::expr::conv(lw, v, ct, *k, *t);
                ct = *t;
            }
            let plv = lvalue(lw, psrc, pr);
            let v = coerce(lw, v, ct, plv.ty);
            store(lw, &plv, v, StoreKind::Blocking);
        }
        _ => {
            let v = expr(lw, psrc, pr);
            let vt = ty_of(psrc, pr);
            let Some(clv) = child_lv(lw) else { return };
            let v = coerce(lw, v, vt, clv.ty);
            store(lw, &clv, v, StoreKind::Blocking);
        }
    }
}
