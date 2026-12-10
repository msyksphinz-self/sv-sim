//! ドライバ表と多重ドライバの検出 (plan.md §5.6、IEEE 1800-2023 §6.5、§10.3、§23.3.3)。

use svsim_common::diag::{Diagnostic, Label};
use svsim_common::source::Span;
use svsim_common::{Idx, IndexVec};
use svsim_mir::InstId;
use svsim_sema::hir::{
    DeclId, DeclKind, DeclRole, ExprId, ExprKind, PortDir, StmtKind, SubrId, SubrKind,
};
use svsim_sema::typeck::{SelectKind, TExprId, TExprKind};

use crate::codes;
use crate::elab::Elab;
use crate::walk::Writer;
use crate::{Driver, DriverKind, DriverTable, HierTarget, SiteKey, SpecId, TypedModule};

/// (インスタンス, 宣言)。
type InstDecl = (InstId, DeclId);

/// ドライバのひな形の書き込み先 (特殊化ごと)。
#[derive(Clone, Copy, Debug)]
enum TTarget {
    /// 自分のモジュールの左辺値 (階層名はインスタンスごとに解決する)。
    Lv(LvTarget),
    /// 子 `instances[k]` の宣言 (入力ポート)。
    Child { k: u32, decl: DeclId },
}

/// ドライバのひな形の種類 (子は `instances` の添字)。
#[derive(Clone, Copy, Debug)]
enum TKind {
    Cont(u32),
    NetDecl,
    PortIn { k: u32, port: u32 },
    PortOut { k: u32, port: u32 },
    Proc(u32),
    Subr(SubrId),
}

#[derive(Clone, Copy, Debug)]
struct Tpl {
    target: TTarget,
    bits: Option<(u32, u32)>,
    elem: Option<i64>,
    kind: TKind,
    whole_port: bool,
    span: Span,
}

/// 特殊化 1 個分のドライバのひな形。
#[derive(Default)]
struct SpecTpl {
    drivers: Vec<Tpl>,
    /// (親の宣言, 子 `instances[k]`, 子の宣言): 名前全体同士のポート接続。
    pairs: Vec<(DeclId, u32, DeclId)>,
}

/// 左辺値の書き込み先 1 個。
#[derive(Clone, Copy, Debug)]
enum LvTarget {
    Local(DeclId),
    Hier(ExprId),
}

#[derive(Clone, Copy, Debug)]
struct LvPart {
    target: LvTarget,
    bits: Option<(u32, u32)>,
    elem: Option<i64>,
}

/// 型付きの左辺値の木から書き込み先を集める (選択・連結をたどる。作業用の列で反復)。
/// 定数のビット範囲と定数の添字の配列要素 (1 次元) だけを区別し、それ以外は宣言の全体。
fn lv_parts(tm: &TypedModule, root: TExprId) -> Vec<LvPart> {
    let mut out = Vec::new();
    let mut work = vec![root];
    while let Some(id) = work.pop() {
        match &tm.texprs[id].kind {
            TExprKind::Concat(v) => work.extend(v.iter().copied()),
            TExprKind::Signal(_) | TExprKind::Hier(_) | TExprKind::Select { .. } => {
                let mut cur = id;
                let mut bits: Option<(u32, u32)> = None;
                let mut elem: Option<i64> = None;
                let mut exact = true;
                let mut n_sel = 0;
                let target = loop {
                    match &tm.texprs[cur].kind {
                        TExprKind::Signal(d) => break Some(LvTarget::Local(*d)),
                        TExprKind::Hier(e) => break Some(LvTarget::Hier(*e)),
                        TExprKind::Select { base, sel } => {
                            n_sel += 1;
                            match sel {
                                SelectKind::BitsConst { lo, width } if n_sel == 1 => {
                                    let lo0 = (*lo).max(0);
                                    let hi = lo.saturating_add(i64::from(*width));
                                    if hi <= lo0 {
                                        bits = Some((0, 0));
                                    } else {
                                        let l = u32::try_from(lo0).unwrap_or(u32::MAX);
                                        let w = u32::try_from(hi - lo0).unwrap_or(u32::MAX);
                                        bits = Some((l, w));
                                    }
                                }
                                SelectKind::Elem { index } if elem.is_none() => {
                                    match &tm.texprs[*index].kind {
                                        TExprKind::Const(c) => match tm.consts[*c].to_i64() {
                                            Some(v) => elem = Some(v),
                                            None => exact = false,
                                        },
                                        _ => exact = false,
                                    }
                                }
                                _ => exact = false,
                            }
                            cur = *base;
                        }
                        _ => break None,
                    }
                };
                // 配列の要素の中のビット選択 (`m[1][3:0]`) は要素とビットの両方を持つ。それ以外の
                // 複雑な形は全体にする。
                if n_sel > 2 {
                    exact = false;
                }
                if let Some(target) = target {
                    out.push(if exact {
                        LvPart { target, bits, elem }
                    } else {
                        LvPart {
                            target,
                            bits: None,
                            elem: None,
                        }
                    });
                }
            }
            _ => {}
        }
    }
    out
}

impl Elab<'_, '_> {
    fn lv_target(&self, inst: InstId, t: LvTarget) -> Option<(InstId, DeclId)> {
        match t {
            LvTarget::Local(d) => Some((inst, d)),
            LvTarget::Hier(e) => {
                let info = self.mods[self.specs[self.insts[inst].spec].module.index()].as_ref()?;
                let k = *info.site_index.get(&SiteKey::Expr(e))?;
                match self.insts[inst].hier_refs.get(k as usize)? {
                    HierTarget::Signal { inst, decl } => Some((*inst, *decl)),
                    _ => None,
                }
            }
        }
    }

    /// 特殊化 `spec` のドライバのひな形を作る (lv_parts は特殊化ごとに 1 回。階層名のタスクの
    /// output/inout の向きは最初のインスタンスの解決先で決める: 下向きの参照の解決先の特殊化は
    /// インスタンスによらない)。
    fn spec_template(&self, spec: SpecId) -> SpecTpl {
        let hir = self.hir;
        let sp = &self.specs[spec];
        let mut t = SpecTpl::default();
        let (Some(tm), Some(info), Some(&first)) = (
            sp.typed.as_ref(),
            self.mods[sp.module.index()].as_ref(),
            sp.insts.first(),
        ) else {
            return t;
        };
        let m = &hir.modules[sp.module];
        let push = |t: &mut SpecTpl,
                    tm: &TypedModule,
                    root: TExprId,
                    kind: TKind,
                    whole_port: bool,
                    span: Span,
                    child: Option<u32>| {
            for p in lv_parts(tm, root) {
                let target = match (p.target, child) {
                    (LvTarget::Local(d), Some(k)) => TTarget::Child { k, decl: d },
                    (LvTarget::Hier(_), Some(_)) => continue,
                    (x, None) => TTarget::Lv(x),
                };
                t.drivers.push(Tpl {
                    target,
                    bits: p.bits,
                    elem: p.elem,
                    kind,
                    whole_port,
                    span,
                });
            }
        };
        // 連続代入 (§10.3)。
        for (i, ca) in m.cont_assigns.iter().enumerate() {
            if let Some(r) = tm.root(ca.lhs) {
                push(&mut t, tm, r, TKind::Cont(i as u32), false, ca.span, None);
            }
        }
        // ネット宣言の代入 (§10.3.1)。
        for (d, decl) in m.decls.iter_enumerated() {
            if matches!(decl.kind, DeclKind::Net(_)) && decl.init.is_some() {
                t.drivers.push(Tpl {
                    target: TTarget::Lv(LvTarget::Local(d)),
                    bits: None,
                    elem: None,
                    kind: TKind::NetDecl,
                    whole_port: false,
                    span: decl.span,
                });
            }
        }
        // ポートの接続 (§23.3.3)。
        let children: &[Option<crate::ChildSpec>] = sp.children.as_deref().unwrap_or(&[]);
        for (k, cs) in children.iter().enumerate() {
            let Some(cs) = cs else { continue };
            let k = k as u32;
            let ctm = self.specs[cs.spec].typed.as_ref();
            for c in &cs.port_conns {
                let Some(e) = c.expr else { continue };
                let port = &self.specs[cs.spec].ports[c.port as usize];
                let parent_whole = match m.exprs[e].kind {
                    ExprKind::Name(d) => Some(d),
                    _ => None,
                };
                let whole = parent_whole.is_some() && port.decl.is_some();
                if let (Some(pd), Some(cd)) = (parent_whole, port.decl) {
                    t.pairs.push((pd, k, cd));
                }
                match c.dir {
                    PortDir::Input => {
                        let kind = TKind::PortIn { k, port: c.port };
                        if let Some(cd) = port.decl {
                            t.drivers.push(Tpl {
                                target: TTarget::Child { k, decl: cd },
                                bits: None,
                                elem: None,
                                kind,
                                whole_port: whole,
                                span: c.span,
                            });
                        } else if let (Some(pe), Some(ctm)) = (port.expr, ctm)
                            && let Some(r) = ctm.root(pe)
                        {
                            push(&mut t, ctm, r, kind, false, c.span, Some(k));
                        }
                    }
                    PortDir::Output => {
                        if let Some(r) = tm.root(e) {
                            let kind = TKind::PortOut { k, port: c.port };
                            push(&mut t, tm, r, kind, whole, c.span, None);
                        }
                    }
                    PortDir::Inout => {} // M2 (sema が UN0211 済み)
                }
            }
        }
        // 手続きの書き込み (変数)。
        let wk = |w: Writer| match w {
            Writer::Proc(i) => TKind::Proc(i),
            Writer::Subr(s) => TKind::Subr(s),
        };
        for w in &info.writes {
            let span = m.exprs[w.expr].span;
            if w.memory {
                let target = match &m.exprs[w.expr].kind {
                    ExprKind::Name(d) => LvTarget::Local(*d),
                    ExprKind::HierName(_) => LvTarget::Hier(w.expr),
                    _ => continue,
                };
                t.drivers.push(Tpl {
                    target: TTarget::Lv(target),
                    bits: None,
                    elem: None,
                    kind: wk(w.writer),
                    whole_port: false,
                    span,
                });
            } else if let Some(r) = tm.root(w.expr) {
                push(&mut t, tm, r, wk(w.writer), false, span, None);
            }
        }
        // 階層名のタスクの output/inout の実引数 (§13.3)。
        for &(st, wr) in &info.hier_task_calls {
            let Some(&k) = info.site_index.get(&SiteKey::TaskCall(st)) else {
                continue;
            };
            let HierTarget::Subr { inst: ti, subr } = self.insts[first].hier_refs[k as usize]
            else {
                continue;
            };
            let tmod = self.module_of(ti);
            if tmod.subrs[subr].kind != SubrKind::Task {
                continue;
            }
            let StmtKind::TaskCall { args, .. } = &m.stmts[st].kind else {
                continue;
            };
            for (a, f) in args.iter().zip(&tmod.subrs[subr].args) {
                if let DeclRole::SubrArg { dir, .. } = tmod.decls[*f].role
                    && dir != PortDir::Input
                    && let Some(r) = tm.root(*a)
                {
                    let span = m.exprs[*a].span;
                    push(&mut t, tm, r, wk(wr), false, span, None);
                }
            }
        }
        t
    }

    /// ドライバ表を作り、ネットの多重ドライバを `UN0302` にする。ひな形は特殊化ごとに 1 回作り、
    /// インスタンスごとには子と階層名の解決先を当てはめるだけ。
    pub(crate) fn build_drivers(&mut self) -> DriverTable {
        let mut out: Vec<Driver> = Vec::new();
        // ポートで全体同士をつないだ組 (ポートコラプスの候補)。
        let mut pairs: Vec<(InstDecl, InstDecl)> = Vec::new();
        let tpls: Vec<SpecTpl> = self
            .specs
            .indices()
            .map(|s| self.spec_template(s))
            .collect();
        for inst in self.insts.indices() {
            let t = &tpls[self.insts[inst].spec.index()];
            let child = |k: u32| self.insts[inst].children.get(k as usize).copied().flatten();
            for &(pd, k, cd) in &t.pairs {
                if let Some(c) = child(k) {
                    pairs.push(((inst, pd), (c, cd)));
                }
            }
            for tp in &t.drivers {
                let target = match tp.target {
                    TTarget::Lv(lv) => self.lv_target(inst, lv),
                    TTarget::Child { k, decl } => child(k).map(|c| (c, decl)),
                };
                let Some((ti, decl)) = target else { continue };
                let kind = match tp.kind {
                    TKind::Cont(i) => DriverKind::ContAssign(i),
                    TKind::NetDecl => DriverKind::NetDeclAssign,
                    TKind::PortIn { k, port } => match child(k) {
                        Some(c) => DriverKind::PortIn { child: c, port },
                        None => continue,
                    },
                    TKind::PortOut { k, port } => match child(k) {
                        Some(c) => DriverKind::PortOut { child: c, port },
                        None => continue,
                    },
                    TKind::Proc(i) => DriverKind::Proc(i),
                    TKind::Subr(s) => DriverKind::Subr(s),
                };
                out.push(Driver {
                    inst: ti,
                    decl,
                    bits: tp.bits,
                    elem: tp.elem,
                    kind,
                    writer: inst,
                    whole_port: tp.whole_port,
                    span: tp.span,
                });
            }
        }
        out.sort_by_key(|d| (d.inst, d.decl, d.writer, d.span));
        self.check_multi_drivers(&out, &pairs);
        DriverTable { drivers: out }
    }

    /// ネットの多重ドライバ (plan.md §5.6。M1 は `UN0302`)。lib.rs の doc の規則。
    fn check_multi_drivers(&mut self, drivers: &[Driver], pairs: &[(InstDecl, InstDecl)]) {
        let hir = self.hir;
        // (インスタンス, 宣言) → 節点の番号。
        let mut base: IndexVec<InstId, usize> = IndexVec::with_capacity(self.insts.len());
        let mut n = 0usize;
        for i in self.insts.iter() {
            base.push(n);
            n += hir.modules[self.specs[i.spec].module].decls.len();
        }
        let node = |i: InstId, d: DeclId| base[i] + d.index();
        let mut uf = UnionFind::new(n);
        // 名前全体同士のポート接続は幅が違っても 1 つの組にする: ポートの接続は接続先の全体を駆動する
        // 連続代入とみなす (§23.3.3) ので、親の側の部分への代入と重なれば多重ドライバ。
        // [要VCS確認 V-55]
        for &((a, da), (b, db)) in pairs {
            uf.union(node(a, da), node(b, db));
        }
        let mut size = vec![0u32; n];
        let mut has_net = vec![false; n];
        for inst in self.insts.indices() {
            let m = self.module_of(inst);
            for (d, decl) in m.decls.iter_enumerated() {
                if !matches!(decl.kind, DeclKind::Var | DeclKind::Net(_)) {
                    continue;
                }
                let r = uf.find(node(inst, d));
                size[r] += 1;
                if matches!(decl.kind, DeclKind::Net(_)) {
                    has_net[r] = true;
                }
            }
        }
        // 組ごとのドライバ: 連続のドライバ (全体同士のポート接続を除く) と、手続きで書かれる変数
        // (1 個として数える)。
        struct Ent {
            root: usize,
            bits: Option<(u32, u32)>,
            elem: Option<i64>,
            span: Span,
            inst: InstId,
            decl: DeclId,
        }
        let mut ents: Vec<Ent> = Vec::new();
        let mut last_var: Option<(InstId, DeclId)> = None;
        for d in drivers {
            let r = uf.find(node(d.inst, d.decl));
            if !(has_net[r] || size[r] >= 2) {
                continue;
            }
            match d.kind {
                DriverKind::Proc(_) | DriverKind::Subr(_) => {
                    if last_var == Some((d.inst, d.decl)) {
                        continue;
                    }
                    last_var = Some((d.inst, d.decl));
                    ents.push(Ent {
                        root: r,
                        bits: None,
                        elem: None,
                        span: d.span,
                        inst: d.inst,
                        decl: d.decl,
                    });
                }
                _ if d.whole_port => {}
                _ => ents.push(Ent {
                    root: r,
                    bits: d.bits,
                    elem: d.elem,
                    span: d.span,
                    inst: d.inst,
                    decl: d.decl,
                }),
            }
        }
        ents.sort_by_key(|e| (e.root, e.span, e.inst, e.decl));
        let overlap = |a: &Ent, b: &Ent| {
            let el = match (a.elem, b.elem) {
                (Some(x), Some(y)) => x == y,
                _ => true,
            };
            let bi = match (a.bits, b.bits) {
                (Some((l1, w1)), Some((l2, w2))) => {
                    u64::from(l1) < u64::from(l2) + u64::from(w2)
                        && u64::from(l2) < u64::from(l1) + u64::from(w1)
                }
                _ => true,
            };
            el && bi
        };
        let mut i = 0;
        while i < ents.len() {
            let mut j = i;
            while j < ents.len() && ents[j].root == ents[i].root {
                j += 1;
            }
            'grp: for b in i + 1..j {
                for a in i..b {
                    if overlap(&ents[a], &ents[b]) {
                        let tm = self.module_of(ents[b].inst);
                        let nm = self.name(tm.decls[ents[b].decl].name);
                        let (s1, s2) = (ents[a].span, ents[b].span);
                        self.diags.emit(
                            Diagnostic::error(format!(
                                "`{nm}` has more than one driver; resolving multiple drivers is \
                                 not supported yet (planned for M2)"
                            ))
                            .with_code(codes::UN0302)
                            .with_label(Label::primary(s2, "another driver"))
                            .with_label(Label::secondary(s1, "first driver")),
                        );
                        break 'grp;
                    }
                }
            }
            i = j;
        }
    }
}

/// 素集合 (反復の経路の半分化。再帰しない)。
struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        UnionFind {
            parent: (0..n).collect(),
        }
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            // 小さい番号を根にする (決定的)。
            let (lo, hi) = if ra < rb { (ra, rb) } else { (rb, ra) };
            self.parent[hi] = lo;
        }
    }
}
