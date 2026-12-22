//! モジュールの HIR をたどって、階層参照の位置・書き込み・検査の対象を集める (モジュールごとに 1 回)。
//!
//! 文も式も作業用の列でたどる (再帰しない)。

use std::collections::HashMap;

use svsim_common::source::Span;
use svsim_mir::{ArgKind, Support, SysTaskId};
use svsim_sema::hir::{
    Callee, DeclKind, DeclRole, ExprId, ExprKind, HierPath, HirDelay, MODULE_SCOPE, ModuleDef,
    PortDir, ProcContKind, ScopeId, StmtId, StmtKind, SubrId, SubrKind, Timing,
};
use svsim_sema::typeck::DelaySelect;

use crate::{HierSite, SiteKey, SiteKind};

/// 書き込む構文。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Writer {
    /// `procs[i]`。
    Proc(u32),
    /// 関数・タスク。
    Subr(SubrId),
}

/// 手続きの書き込み 1 個。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Write {
    pub writer: Writer,
    /// 書き込み先の式。
    pub expr: ExprId,
    /// メモリ全体の引数 (`$readmemh`。型付きの木が無い)。
    pub memory: bool,
}

/// 手続き的連続代入の対象 1 個 (§10.6)。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Override {
    /// 文。
    pub stmt: StmtId,
    /// `assign`/`deassign` か `force`/`release` か。
    pub kind: ProcContKind,
    /// `deassign`/`release`。
    pub end: bool,
    /// 対象の式。
    pub expr: ExprId,
}

/// モジュール 1 個の解析結果。
#[derive(Debug, Default)]
pub(crate) struct ModInfo {
    /// 階層参照の位置 (キーの順)。
    pub sites: Vec<HierSite>,
    /// キー → 添字。
    pub site_index: HashMap<SiteKey, u32>,
    /// 関数の本体の中の、階層名のタスク呼び出しの文。
    pub task_calls_in_function: Vec<StmtId>,
    /// 手続きの代入の左辺 (`for` の初期化・更新を含む)。
    pub proc_lhs: Vec<ExprId>,
    /// 連続代入の左辺。
    pub cont_lhs: Vec<ExprId>,
    /// 手続きの書き込み (変数のドライバ。plan.md §5.6)。
    pub writes: Vec<Write>,
    /// 手続き的連続代入の対象 (`writes` には入れない。§10.6)。
    pub overrides: Vec<Override>,
    /// 階層名のタスク呼び出しの文と、それを含む構文 (output/inout の書き込みは解決後に分かる)。
    pub hier_task_calls: Vec<(StmtId, Writer)>,
}

impl ModInfo {
    /// 位置 `key` の階層名。
    pub(crate) fn path(m: &ModuleDef, key: SiteKey) -> &HierPath {
        match key {
            SiteKey::Expr(e) => match &m.exprs[e].kind {
                ExprKind::HierName(p)
                | ExprKind::Call {
                    callee: Callee::Hier(p),
                    ..
                } => p,
                _ => unreachable!("not a hierarchical site"),
            },
            SiteKey::TaskCall(s) => match &m.stmts[s].kind {
                StmtKind::TaskCall {
                    callee: Callee::Hier(p),
                    ..
                } => p,
                _ => unreachable!("not a hierarchical task call"),
            },
        }
    }
}

struct Walker<'m> {
    m: &'m ModuleDef,
    delays: DelaySelect,
    info: ModInfo,
}

/// モジュール `m` を解析する。`delays` は min:typ:max (§11.11) で選ぶ枝 (型検査と同じもの。型検査は
/// 選ばない枝を型付けしないので、ここでも選んだ枝だけをたどる)。
pub(crate) fn analyze(m: &ModuleDef, delays: DelaySelect) -> ModInfo {
    let mut w = Walker {
        m,
        delays,
        info: ModInfo::default(),
    };
    // 宣言の初期値 (ネット宣言の代入、変数の初期値)。パラメータの値は定数なので見ない。
    for d in m.decls.iter() {
        if let Some(init) = d.init
            && !matches!(d.kind, DeclKind::Param { .. })
        {
            w.expr(init, d.scope, None);
        }
    }
    for ca in &m.cont_assigns {
        w.info.cont_lhs.push(ca.lhs);
        w.expr(ca.lhs, MODULE_SCOPE, None);
        w.expr(ca.rhs, MODULE_SCOPE, None);
        w.delay(ca.delay.as_ref()); // §10.3.3
    }
    // ネットの遅延 (§6.7)、ゲートの端子と遅延 (§28.3、§28.16)。
    for a in &m.net_attrs {
        w.delay(a.delay.as_ref());
    }
    for g in &m.gates {
        for &t in &g.terminals {
            w.expr(t, MODULE_SCOPE, None);
        }
        w.delay(g.delay.as_ref());
    }
    for (i, p) in m.procs.iter().enumerate() {
        w.stmts(p.body, MODULE_SCOPE, Writer::Proc(i as u32), false);
    }
    for (s, sd) in m.subrs.iter_enumerated() {
        w.stmts(
            sd.body,
            sd.scope,
            Writer::Subr(s),
            sd.kind == SubrKind::Function,
        );
    }
    for inst in &m.instances {
        match &inst.ports {
            svsim_sema::hir::Conns::Ordered(v) => {
                for e in v.iter().flatten() {
                    w.expr(*e, MODULE_SCOPE, None);
                }
            }
            svsim_sema::hir::Conns::Named(v) => {
                for nc in v {
                    if let Some(e) = nc.expr {
                        w.expr(e, MODULE_SCOPE, None);
                    }
                }
            }
        }
    }
    let mut info = w.info;
    info.sites.sort_by_key(|s| s.key);
    info.sites.dedup_by_key(|s| s.key);
    info.site_index = info
        .sites
        .iter()
        .enumerate()
        .map(|(i, s)| (s.key, i as u32))
        .collect();
    info
}

impl Walker<'_> {
    fn site(&mut self, key: SiteKey, kind: SiteKind, scope: ScopeId, span: Span) {
        self.info.sites.push(HierSite {
            key,
            kind,
            scope,
            span,
        });
    }

    /// 遅延の値 (1〜3 個) をたどる。
    fn delay(&mut self, d: Option<&HirDelay>) {
        for e in d.iter().flat_map(|d| d.values()) {
            self.expr(e, MODULE_SCOPE, None);
        }
    }

    /// 式をたどる (値の文脈)。`writer` は書き込みを記録する構文 (システム関数の出力の引数)。
    fn expr(&mut self, root: ExprId, scope: ScopeId, writer: Option<Writer>) {
        let m = self.m;
        let mut work = vec![root];
        while let Some(e) = work.pop() {
            let x = &m.exprs[e];
            match &x.kind {
                ExprKind::IntLit(_)
                | ExprKind::RealLit { .. }
                | ExprKind::StrLit(_)
                | ExprKind::Name(_)
                | ExprKind::Error => {}
                ExprKind::HierName(_) => {
                    self.site(SiteKey::Expr(e), SiteKind::Value, scope, x.span);
                }
                ExprKind::Unary { arg, .. } => work.push(*arg),
                ExprKind::Binary { lhs, rhs, .. } => work.extend([*rhs, *lhs]),
                ExprKind::Cond {
                    cond,
                    then_e,
                    else_e,
                } => work.extend([*else_e, *then_e, *cond]),
                ExprKind::Concat(v) => work.extend(v.iter().rev().copied()),
                ExprKind::Repl { count, items } => {
                    work.extend(items.iter().rev().copied());
                    work.push(*count);
                }
                ExprKind::Index { base, index } => work.extend([*index, *base]),
                ExprKind::Slice {
                    base, left, right, ..
                } => work.extend([*right, *left, *base]),
                ExprKind::MinTypMax { min, typ, max } => {
                    work.push(self.delays.pick(*min, *typ, *max));
                }
                ExprKind::Call { callee, args } => {
                    if let Callee::Hier(_) = callee {
                        self.site(SiteKey::Expr(e), SiteKind::Call, scope, x.span);
                    }
                    work.extend(args.iter().rev().copied());
                }
                ExprKind::SysCall { func, args } => {
                    let info = func.info();
                    for (i, a) in args.iter().enumerate().rev() {
                        let Some(a) = *a else { continue };
                        match info.args.kind_of(i) {
                            Some(ArgKind::ScopeOrSignal) => self.scope_arg(a, scope, false),
                            Some(ArgKind::Memory) => self.memory_arg(a, scope, None),
                            Some(ArgKind::Lvalue) => {
                                if let Some(wr) = writer {
                                    self.info.writes.push(Write {
                                        writer: wr,
                                        expr: a,
                                        memory: false,
                                    });
                                }
                                work.push(a);
                            }
                            _ => work.push(a),
                        }
                    }
                }
            }
        }
    }

    fn scope_arg(&mut self, a: ExprId, scope: ScopeId, scope_only: bool) {
        let x = &self.m.exprs[a];
        if let ExprKind::HierName(_) = x.kind {
            self.site(
                SiteKey::Expr(a),
                SiteKind::ScopeArg { scope_only },
                scope,
                x.span,
            );
        }
    }

    fn memory_arg(&mut self, a: ExprId, scope: ScopeId, writer: Option<Writer>) {
        let x = &self.m.exprs[a];
        if let ExprKind::HierName(_) = x.kind {
            self.site(SiteKey::Expr(a), SiteKind::Memory, scope, x.span);
        }
        if let Some(wr) = writer {
            self.info.writes.push(Write {
                writer: wr,
                expr: a,
                memory: true,
            });
        }
    }

    fn timing(&mut self, t: &Timing, scope: ScopeId, writer: Writer) {
        match t {
            Timing::Delay(e) => self.expr(*e, scope, Some(writer)),
            Timing::Event(items) => {
                for it in items {
                    self.expr(it.expr, scope, Some(writer));
                }
            }
            Timing::Repeat { count, events } => {
                self.expr(*count, scope, Some(writer));
                for it in events {
                    self.expr(it.expr, scope, Some(writer));
                }
            }
            Timing::Implicit => {}
        }
    }

    fn stmts(&mut self, root: StmtId, scope0: ScopeId, writer: Writer, in_function: bool) {
        let m = self.m;
        let mut work: Vec<(StmtId, ScopeId)> = vec![(root, scope0)];
        while let Some((s, scope)) = work.pop() {
            let st = &m.stmts[s];
            let wr = Some(writer);
            match &st.kind {
                StmtKind::Null | StmtKind::Error => {}
                StmtKind::Assign {
                    lhs, rhs, timing, ..
                } => {
                    self.info.proc_lhs.push(*lhs);
                    self.info.writes.push(Write {
                        writer,
                        expr: *lhs,
                        memory: false,
                    });
                    self.expr(*lhs, scope, wr);
                    if let Some(t) = timing {
                        self.timing(t, scope, writer);
                    }
                    self.expr(*rhs, scope, wr);
                }
                StmtKind::Block {
                    scope: bs, stmts, ..
                } => {
                    let inner = bs.unwrap_or(scope);
                    work.extend(stmts.iter().rev().map(|x| (*x, inner)));
                }
                StmtKind::If { arms, else_stmt } => {
                    for a in arms {
                        self.expr(a.cond, scope, wr);
                    }
                    if let Some(e) = else_stmt {
                        work.push((*e, scope));
                    }
                    work.extend(arms.iter().rev().map(|a| (a.body, scope)));
                }
                StmtKind::Case { sel, items, .. } => {
                    self.expr(*sel, scope, wr);
                    for it in items {
                        for l in &it.labels {
                            self.expr(*l, scope, wr);
                        }
                    }
                    work.extend(items.iter().rev().map(|i| (i.body, scope)));
                }
                StmtKind::For {
                    init,
                    cond,
                    step,
                    body,
                } => {
                    self.expr(*cond, scope, wr);
                    work.extend([(*body, scope), (*step, scope), (*init, scope)]);
                }
                StmtKind::While { cond, body } | StmtKind::Wait { cond, body } => {
                    self.expr(*cond, scope, wr);
                    work.push((*body, scope));
                }
                StmtKind::Repeat { count, body } => {
                    self.expr(*count, scope, wr);
                    work.push((*body, scope));
                }
                StmtKind::Forever { body } => work.push((*body, scope)),
                StmtKind::Timed { control, body } => {
                    self.timing(control, scope, writer);
                    work.push((*body, scope));
                }
                StmtKind::Trigger { target } => self.expr(*target, scope, wr),
                StmtKind::TaskCall { callee, args } => {
                    match callee {
                        Callee::Hier(_) => {
                            self.site(SiteKey::TaskCall(s), SiteKind::TaskCall, scope, st.span);
                            self.info.hier_task_calls.push((s, writer));
                            if in_function {
                                self.info.task_calls_in_function.push(s);
                            }
                            // output/inout の書き込みは解決後に分かる (elab.rs)。
                        }
                        Callee::Subr(t) => {
                            for (a, f) in args.iter().zip(&m.subrs[*t].args) {
                                if let DeclRole::SubrArg { dir, .. } = m.decls[*f].role
                                    && dir != PortDir::Input
                                {
                                    self.info.writes.push(Write {
                                        writer,
                                        expr: *a,
                                        memory: false,
                                    });
                                }
                            }
                        }
                    }
                    for a in args {
                        self.expr(*a, scope, wr);
                    }
                }
                StmtKind::SysTask { task, args } => self.sys_task(*task, args, scope, writer),
                StmtKind::ExprStmt(e) => self.expr(*e, scope, wr),
                // 手続き的連続代入 (§10.6)。普通の書き込み (writes) ではなく overrides に入れる。
                StmtKind::ProcCont { kind, lhs, rhs } => {
                    self.info.overrides.push(Override {
                        stmt: s,
                        kind: *kind,
                        end: false,
                        expr: *lhs,
                    });
                    self.expr(*lhs, scope, wr);
                    self.expr(*rhs, scope, wr);
                }
                StmtKind::ProcContEnd { kind, target } => {
                    self.info.overrides.push(Override {
                        stmt: s,
                        kind: *kind,
                        end: true,
                        expr: *target,
                    });
                    self.expr(*target, scope, wr);
                }
            }
        }
    }

    fn sys_task(
        &mut self,
        task: SysTaskId,
        args: &[Option<ExprId>],
        scope: ScopeId,
        writer: Writer,
    ) {
        let info = task.info();
        if info.support == Support::NoOp {
            // no-op のタスクの引数は解決しない (型検査も値として型付けしない。lib.rs の doc)。
            return;
        }
        let scope_only = task == SysTaskId::PrintTimescale;
        for (i, a) in args.iter().enumerate() {
            let Some(a) = *a else { continue };
            match info.args.kind_of(i) {
                Some(ArgKind::ScopeOrSignal) => self.scope_arg(a, scope, scope_only),
                Some(ArgKind::Memory) => self.memory_arg(a, scope, Some(writer)),
                Some(ArgKind::Lvalue) => {
                    self.info.writes.push(Write {
                        writer,
                        expr: a,
                        memory: false,
                    });
                    self.expr(a, scope, Some(writer));
                }
                _ => self.expr(a, scope, Some(writer)),
            }
        }
    }
}
