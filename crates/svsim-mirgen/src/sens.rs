//! `@*` の感度 (IEEE 1800-2023 §9.4.2.2、plan.md §5.2 の R-27、M1-T14c)。
//!
//! 文の木を作業用の列でたどり、次の式で読む信号を集める ([`crate::slots::walk_reads`] を再利用):
//! 代入の右辺、左辺の添字・動的な部分選択の式 (R-27)、`if`/`while`/`for`/`wait` の条件、`repeat` の回数、
//! `case` の選択の式と項目、関数・タスクの input の引数 (output の引数は添字だけ。呼ばれる本体の中は
//! 含まない、未検証)、システムタスクの値の引数、式の文。遅延とイベント制御の式は含まない (§9.4.2.2 の
//! 列挙に無い)。automatic 変数は待てないので含めない (N-2)。結果は局所番号の順に並べ、重複を除く。

use svsim_mir::{ArgDir, EdgeFilter, SensItem};
use svsim_sema::hir::{Callee, PortDir, StmtId, StmtKind, Timing};
use svsim_sema::typeck::TExprId;

use crate::body::Src;
use crate::event::leaf_slot;
use crate::slots::walk_reads;

/// 文 `root` の `@*` の感度の項目。
pub fn implicit_sens(src: Src<'_>, root: StmtId) -> Vec<SensItem> {
    let mut roots: Vec<(TExprId, bool)> = Vec::new();
    let m = src.m;
    let t = src.typed;
    let add = |e, lv: bool, roots: &mut Vec<(TExprId, bool)>| {
        if let Some(r) = t.root(e) {
            roots.push((r, lv));
        }
    };
    let mut work = vec![root];
    while let Some(s) = work.pop() {
        match &m.stmts[s].kind {
            StmtKind::Null | StmtKind::Error | StmtKind::Trigger { .. } => {}
            StmtKind::Assign { lhs, rhs, .. } => {
                add(*lhs, true, &mut roots);
                add(*rhs, false, &mut roots);
            }
            StmtKind::Block { stmts, .. } => work.extend(stmts.iter().rev().copied()),
            StmtKind::If { arms, else_stmt } => {
                for a in arms {
                    add(a.cond, false, &mut roots);
                }
                work.extend(else_stmt.iter().copied());
                work.extend(arms.iter().rev().map(|a| a.body));
            }
            StmtKind::Case { sel, items, .. } => {
                add(*sel, false, &mut roots);
                for it in items {
                    for l in &it.labels {
                        add(*l, false, &mut roots);
                    }
                }
                work.extend(items.iter().rev().map(|i| i.body));
            }
            StmtKind::For {
                init,
                cond,
                step,
                body,
            } => {
                add(*cond, false, &mut roots);
                work.extend([*body, *step, *init]);
            }
            StmtKind::While { cond, body } | StmtKind::Wait { cond, body } => {
                add(*cond, false, &mut roots);
                work.push(*body);
            }
            StmtKind::Repeat { count, body } => {
                add(*count, false, &mut roots);
                work.push(*body);
            }
            StmtKind::Forever { body } => work.push(*body),
            StmtKind::Timed { control, body } => {
                let _: &Timing = control;
                work.push(*body);
            }
            StmtKind::TaskCall { callee, args } => {
                // output の引数は書き込み先 (添字だけを読む)。inout は値も読む。階層名のタスクは
                // 方向が分からないので全部を値として読む。
                let dirs: Vec<PortDir> = match callee {
                    Callee::Subr(sub) => t.subr_sigs[*sub].args.iter().map(|(d, _)| *d).collect(),
                    Callee::Hier(_) => Vec::new(),
                };
                for (i, a) in args.iter().enumerate() {
                    let lv = dirs.get(i) == Some(&PortDir::Output);
                    add(*a, lv, &mut roots);
                }
            }
            StmtKind::SysTask { task, args } => {
                let info = task.info();
                for (i, a) in args.iter().enumerate() {
                    let Some(a) = *a else { continue };
                    match info.args.dir_of(i) {
                        Some(ArgDir::Out) => add(a, true, &mut roots),
                        Some(ArgDir::Mem) | Some(ArgDir::Ref) => {}
                        _ => add(a, false, &mut roots),
                    }
                }
            }
            StmtKind::ExprStmt(e) => add(*e, false, &mut roots),
            StmtKind::ProcCont { lhs, rhs, .. } => {
                add(*lhs, true, &mut roots);
                add(*rhs, false, &mut roots);
            }
            StmtKind::ProcContEnd { target, .. } => add(*target, true, &mut roots),
        }
    }
    let mut items = Vec::new();
    for (r, lv) in roots {
        walk_reads(t, r, lv, &mut |leaf| {
            if let Some(slot) = leaf_slot(src, leaf) {
                items.push(SensItem {
                    slot,
                    edge: EdgeFilter::Any,
                });
            }
        });
    }
    items.sort_by_key(|i| i.slot);
    items.dedup();
    items
}
