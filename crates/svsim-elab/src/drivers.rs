//! ドライバ表 v2 (M2 plan.md §4.1〜§4.8、IEEE 1800-2023 §6.5、§10.3、§10.6、§23.3.3、§28)。
//!
//! 特殊化ごとに**ひな形** (左辺値の葉ごとの書き込み先) を 1 回作り、インスタンスごとには子と階層名の
//! 解決先を当てはめる。書き込み先と書き込む側の節点は `InstId` で持つ (M2b で generate の節点が増えても
//! 形は変わらない。R-9)。つながったネットの組と多重ドライバの検査は `nets.rs`。

use std::collections::HashSet;

use svsim_common::diag::DiagCode;
use svsim_common::source::Span;
use svsim_common::{Idx, IndexVec};
use svsim_logic::LogicVec;
use svsim_logic::strength::{DriveStrength, Strength};
use svsim_mir::{ArrayLayout, ElemPacking, InstId, VType};
use svsim_sema::codes as sm;
use svsim_sema::consteval::{ConstValue, eval_const};
use svsim_sema::hir::{
    DeclId, DeclKind, DeclRole, DriveStrengthSpec, ExprKind, GateClass, GateType, HirDelay,
    ModuleDef, PortDir, ProcContKind, StmtId, StmtKind, StrengthLevel, SubrId, SubrKind,
    TerminalRole, UnconnectedDrive,
};
use svsim_sema::typeck::{Ctx, NoHier, SelectKind, TExprId, TExprKind, TyCx, typeck_expr};
use svsim_sema::types::DeclType;

use crate::elab::Elab;
use crate::walk::Writer;
use crate::{
    AliasSeg, Driver, DriverKind, DriverTable, HierTarget, NetBits, OverrideTarget, PortLink,
    PortLinkKind, SiteKey, SpecDelays, SpecId, StaticDelay, TypedModule, net_decl_assign_delay,
    net_delay,
};

/// 左辺値の書き込み先 1 個。
#[derive(Clone, Copy, Debug)]
enum LvTarget {
    Local(DeclId),
    /// 階層名 (インスタンスごとに解決する)。
    Hier(svsim_sema::hir::ExprId),
}

/// 左辺値の葉 1 個。
#[derive(Clone, Copy, Debug)]
struct LvPart {
    target: LvTarget,
    /// 宣言の種類。
    decl_kind: DeclKind,
    /// 宣言 (配列なら要素) の幅。整数でなければ 1。
    decl_width: u32,
    is_array: bool,
    /// 駆動するビット (宣言の幅で切ってある)。幅 0 は範囲外。
    lo: u32,
    width: u32,
    elem: Option<u64>,
    /// 最長の静的接頭辞 (§11.5.3) の指す要素の範囲 ([`Driver::elem_range`])。
    elem_range: Option<(u64, u64)>,
    /// 選択がすべて定数。偽なら `lo`/`width` は要素の全体で、`elem`/`elem_range` は先頭から続く定数の
    /// 添字だけで決めたもの。
    exact: bool,
    /// 選択の無い名前そのもの。
    plain: bool,
    leaf: u32,
    /// 左辺値の全体の中の先頭のビット。
    src_lo: u32,
    span: Span,
}

impl LvPart {
    fn bits(&self) -> Option<(u32, u32)> {
        (self.lo != 0 || self.width != self.decl_width).then_some((self.lo, self.width))
    }
    /// 定数の位置の整数のネット (別名でつなげる)。
    fn is_const_net(&self) -> bool {
        matches!(self.decl_kind, DeclKind::Net(_))
            && self.exact
            && (!self.is_array || self.elem.is_some() || self.width == 0)
    }
}

/// 式を左辺値として見た結果。
struct Lv {
    /// 葉 (書いた順)。
    parts: Vec<LvPart>,
    /// 全部の葉が信号の名前・選択・連結だった。
    lvalue: bool,
}

impl Lv {
    fn net_lvalue(&self) -> bool {
        self.lvalue && self.parts.iter().all(LvPart::is_const_net)
    }

    /// 最下位の 1 ビットだけにする (ゲートの端子。V-120)。
    fn low_bit(mut self) -> Lv {
        self.parts
            .retain(|p| !p.exact || (p.width > 0 && p.src_lo == 0));
        for p in &mut self.parts {
            if p.exact {
                p.width = 1;
            }
        }
        self
    }
}

/// ひな形の書き込み先の節点。
#[derive(Clone, Copy, Debug)]
enum TNode {
    /// 自分 (階層名なら解決先)。
    Own,
    /// 子 `instances[k]`。
    Child(u32),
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
    Gate { gate: u32, term: u32 },
    Pull { gate: u32, value: bool },
    Switch { gate: u32, term: u32 },
    Unconnected { k: u32, port: u32, value: bool },
}

/// ドライバのひな形の、葉によらない部分。
#[derive(Clone, Copy, Debug)]
struct Src {
    node: TNode,
    kind: TKind,
    whole_port: bool,
    strength: DriveStrength,
    delay: Option<HirDelay>,
    /// ひな形の `links` の添字。
    link: Option<u32>,
    span: Span,
}

impl Src {
    fn new(kind: TKind, span: Span) -> Src {
        Src {
            node: TNode::Own,
            kind,
            whole_port: false,
            strength: DriveStrength::STRONG,
            delay: None,
            link: None,
            span,
        }
    }
}

/// ビットの位置のひな形。
#[derive(Clone, Copy, Debug)]
struct TBits {
    target: LvTarget,
    elem: Option<u64>,
    bit_lo: u32,
}

#[derive(Clone, Debug)]
enum TLinkKind {
    Collapse {
        parent_decl: DeclId,
        child_decl: DeclId,
        with_var: bool,
    },
    /// (親の側, 子の側, 幅)。
    Alias(Vec<(TBits, TBits, u32)>),
    Conn,
}

#[derive(Clone, Debug)]
struct TLink {
    k: u32,
    port: u32,
    dir: PortDir,
    widths: (u32, u32),
    parent_net_lvalue: bool,
    kind: TLinkKind,
    span: Span,
}

#[derive(Clone, Copy, Debug)]
struct TOver {
    part: LvPart,
    kind: ProcContKind,
    end: bool,
    stmt: StmtId,
    span: Span,
}

/// 特殊化 1 個分のひな形。
#[derive(Default)]
struct SpecTpl {
    drivers: Vec<(LvPart, Src)>,
    links: Vec<TLink>,
    overrides: Vec<TOver>,
    /// 階層名の根の種類の誤り (sema が検査できなかったもの)。
    errors: Vec<(DiagCode, Span, String)>,
}

impl SpecTpl {
    fn push(&mut self, lv: &Lv, src: Src) {
        self.drivers.extend(lv.parts.iter().map(|p| (*p, src)));
    }
}

fn level(l: StrengthLevel) -> Strength {
    match l {
        StrengthLevel::Highz => Strength::HighZ,
        StrengthLevel::Weak => Strength::Weak,
        StrengthLevel::Pull => Strength::Pull,
        StrengthLevel::Strong => Strength::Strong,
        StrengthLevel::Supply => Strength::Supply,
    }
}

/// 駆動強度 (書いていない側は `default`。§28.11)。
fn drive_strength(s: Option<&DriveStrengthSpec>, default: Strength) -> DriveStrength {
    let f = |l: Option<StrengthLevel>| l.map_or(default, level);
    DriveStrength::new(f(s.and_then(|s| s.zero)), f(s.and_then(|s| s.one)))
}

/// 先頭の次元から続く定数の添字 `prefix` の指す要素の範囲 (最初の通し番号, 個数)。通し番号は行優先
/// なので連続する。範囲外なら `None`。
fn prefix_range(ty: &DeclType, prefix: &[i64]) -> Option<(u64, u64)> {
    let (fixed, rest) = ty.unpacked.split_at_checked(prefix.len())?;
    let first = ArrayLayout {
        dims: fixed.iter().map(|b| (b.left, b.right)).collect(),
        elem_words: 1,
        packing: ElemPacking::Words,
    }
    .linear_index(prefix)?;
    let count = rest.iter().try_fold(1u64, |n, b| n.checked_mul(b.len()))?;
    Some((first.checked_mul(count)?, count))
}

/// 両側がネットの左辺値の接続を、静的な別名 ([`TLinkKind::Alias`]) にするか (U-5 の案 (a)、
/// M2 plan.md §4.5)。`widths` は (親の側の式, ポート) の幅。
///
/// 幅の違う入力・出力は連続代入 (M1 と同じ拡張・切り捨て) のまま。VCS が余りのビットを接続しない (z)
/// と分かったら、この条件を外して常に真にする [要VCS確認 V-89]。`inout` は連続代入にできないので、
/// 幅が違っても下位の揃うビットだけの別名にする [要VCS確認 V-88]。
fn joins_as_alias(dir: PortDir, widths: (u32, u32)) -> bool {
    dir == PortDir::Inout || widths.0 == widths.1
}

/// 宣言の全体を指す葉。
fn whole_part(d: DeclId, kind: DeclKind, ty: &DeclType, span: Span) -> LvPart {
    let w = ty.vtype.width().unwrap_or(1);
    LvPart {
        target: LvTarget::Local(d),
        decl_kind: kind,
        decl_width: w,
        is_array: ty.is_array(),
        lo: 0,
        width: w,
        elem: None,
        elem_range: None,
        exact: true,
        plain: true,
        leaf: 0,
        src_lo: 0,
        span,
    }
}

/// 両側の葉の並びから、揃うビットの区間を作る (§23.3.3。幅が違えば下位から揃う分だけ)。
fn zip_parts(parent: &Lv, child: &Lv) -> Vec<(TBits, TBits, u32)> {
    let sorted = |l: &Lv| {
        let mut v: Vec<LvPart> = l.parts.iter().copied().filter(|p| p.width > 0).collect();
        v.sort_by_key(|p| p.src_lo);
        v
    };
    let (ps, cs) = (sorted(parent), sorted(child));
    let at = |p: &LvPart, src: u32| TBits {
        target: p.target,
        elem: p.elem,
        bit_lo: p.lo + (src - p.src_lo),
    };
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < ps.len() && j < cs.len() {
        let (p, c) = (&ps[i], &cs[j]);
        let (pe, ce) = (p.src_lo + p.width, c.src_lo + c.width);
        let lo = p.src_lo.max(c.src_lo);
        let hi = pe.min(ce);
        if lo < hi {
            out.push((at(p, lo), at(c, lo), hi - lo));
        }
        if pe <= ce {
            i += 1;
        } else {
            j += 1;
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

    /// 型付きの木を左辺値として葉に分ける (連結は書いた順。作業用の列で反復)。階層名は特殊化の最初の
    /// インスタンスの解決先で宣言の型を見る (下向きの参照の解決先の特殊化はインスタンスによらない)。
    /// 根の変換 (入力ポートの接続の式に型検査が入れる幅・2/4 値の変換) は外して見る。
    fn lvalue_parts(&self, spec: SpecId, tm: &TypedModule, root: TExprId) -> Lv {
        let sp = &self.specs[spec];
        let mut lv = Lv {
            parts: Vec::new(),
            lvalue: true,
        };
        let mut root = root;
        while let TExprKind::Conv { arg, .. } = tm.texprs[root].kind {
            root = arg;
        }
        let width_of = |id: TExprId| tm.texprs[id].ty.width().unwrap_or(1);
        // 連結は MSB 側から並ぶので、残りの幅を減らしながら位置を決める。
        let mut pos = width_of(root);
        let mut leaf = 0u32;
        let mut work = vec![root];
        while let Some(id) = work.pop() {
            if let TExprKind::Concat(v) = &tm.texprs[id].kind {
                work.extend(v.iter().rev().copied());
                continue;
            }
            pos = pos.saturating_sub(width_of(id));
            let this_leaf = leaf;
            leaf += 1;
            // 選択の鎖をたどる (外側から: ビットの選択、最後の次元の添字、…、最初の次元の添字)。
            let mut cur = id;
            let mut range: Option<(i64, u32)> = None;
            // 添字ごとに、定数でなければ `None`、定数なら値 (X などで値が無ければ `Some(None)`)。
            let mut idx: Vec<Option<Option<i64>>> = Vec::new();
            let mut exact = true;
            let target = loop {
                match &tm.texprs[cur].kind {
                    TExprKind::Signal(d) => break Some(LvTarget::Local(*d)),
                    TExprKind::Hier(e) => break Some(LvTarget::Hier(*e)),
                    TExprKind::Select { base, sel } => {
                        match sel {
                            SelectKind::BitsConst { lo, width } if cur == id => {
                                range = Some((*lo, *width));
                            }
                            SelectKind::Elem { index } => match &tm.texprs[*index].kind {
                                TExprKind::Const(c) => idx.push(Some(tm.consts[*c].to_i64())),
                                _ => {
                                    idx.push(None);
                                    exact = false;
                                }
                            },
                            _ => exact = false,
                        }
                        cur = *base;
                    }
                    _ => break None,
                }
            };
            let resolved = target.and_then(|t| match t {
                LvTarget::Local(d) => Some((spec, d)),
                LvTarget::Hier(_) => {
                    let (i, d) = self.lv_target(*sp.insts.first()?, t)?;
                    Some((self.insts[i].spec, d))
                }
            });
            let (Some(target), Some((ts, td))) = (target, resolved) else {
                lv.lvalue = false;
                continue;
            };
            let ty = &self.specs[ts].decl_types[td];
            let kind = self.hir.modules[self.specs[ts].module].decls[td].kind;
            let mut p = whole_part(td, kind, ty, tm.texprs[id].span);
            p.target = target;
            p.leaf = this_leaf;
            p.src_lo = pos;
            p.exact = exact;
            p.plain = cur == id;
            if exact && let Some((lo, w)) = range {
                let hi = lo.saturating_add(i64::from(w)).min(i64::from(p.decl_width));
                let lo0 = lo.max(0);
                if lo0 < hi {
                    // 0 <= lo0 < hi <= u32 の幅。
                    p.lo = lo0 as u32;
                    p.width = (hi - lo0) as u32;
                    p.src_lo += (lo0 - lo) as u32;
                } else {
                    p.lo = 0;
                    p.width = 0;
                }
            }
            // 最長の静的接頭辞 (§11.5.3): 最初の次元から続く定数の添字までは範囲を絞れる。その先に定数で
            // ない選択があれば、絞った要素の全体に書くとみなす。
            let prefix: Vec<Option<i64>> = idx.into_iter().rev().map_while(|i| i).collect();
            if !prefix.is_empty() {
                let known: Option<Vec<i64>> = prefix.into_iter().collect();
                match known.and_then(|v| Some((v.len(), prefix_range(ty, &v)?))) {
                    Some((n, r)) => {
                        p.elem = (n == ty.unpacked.len()).then_some(r.0);
                        p.elem_range = Some(r);
                    }
                    // 範囲外・X の添字には何も書かない (§7.4.6)。
                    None => {
                        p.lo = 0;
                        p.width = 0;
                    }
                }
            }
            lv.parts.push(p);
        }
        lv
    }

    /// 特殊化 `spec` のひな形を作る (特殊化ごとに 1 回。階層名のタスクの output/inout の向きは
    /// 最初のインスタンスの解決先で決める)。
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
        // 連続代入 (§10.3)。
        for (i, ca) in m.cont_assigns.iter().enumerate() {
            if let Some(r) = tm.root(ca.lhs) {
                let mut s = Src::new(TKind::Cont(i as u32), ca.span);
                s.strength = drive_strength(ca.strength.as_ref(), Strength::Strong);
                s.delay = ca.delay;
                t.push(&self.lvalue_parts(spec, tm, r), s);
            }
        }
        // ネット宣言の代入 (§10.3.1)。遅延はこの代入のもの (§10.3.3)。
        for (d, decl) in m.decls.iter_enumerated() {
            if matches!(decl.kind, DeclKind::Net(_)) && decl.init.is_some() {
                let mut s = Src::new(TKind::NetDecl, decl.span);
                let st = m.net_attrs(d).and_then(|a| a.strength.as_ref());
                s.strength = drive_strength(st, Strength::Strong);
                s.delay = net_decl_assign_delay(m, d);
                t.drivers
                    .push((whole_part(d, decl.kind, &sp.decl_types[d], decl.span), s));
            }
        }
        self.gate_templates(&mut t, spec, tm, m);
        self.port_templates(&mut t, spec, tm, m);
        // 手続きの書き込み (変数)。
        let wk = |w: Writer| match w {
            Writer::Proc(i) => TKind::Proc(i),
            Writer::Subr(s) => TKind::Subr(s),
        };
        for w in &info.writes {
            let s = Src::new(wk(w.writer), m.exprs[w.expr].span);
            if w.memory {
                // `$readmemh` のメモリの引数は型付きの木が無い。
                let target = match &m.exprs[w.expr].kind {
                    ExprKind::Name(d) => LvTarget::Local(*d),
                    ExprKind::HierName(_) => LvTarget::Hier(w.expr),
                    _ => continue,
                };
                let Some((ti, td)) = self.lv_target(first, target) else {
                    continue;
                };
                let ty = &self.specs[self.insts[ti].spec].decl_types[td];
                let mut p = whole_part(td, self.module_of(ti).decls[td].kind, ty, s.span);
                p.target = target;
                t.drivers.push((p, s));
            } else if let Some(r) = tm.root(w.expr) {
                t.push(&self.lvalue_parts(spec, tm, r), s);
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
                    let s = Src::new(wk(wr), m.exprs[*a].span);
                    t.push(&self.lvalue_parts(spec, tm, r), s);
                }
            }
        }
        // 手続き的連続代入の対象 (§10.6)。
        for o in &info.overrides {
            let Some(r) = tm.root(o.expr) else { continue };
            for part in self.lvalue_parts(spec, tm, r).parts {
                // 階層名の根の種類 (このモジュールの名前は sema の SM0030 が見た)。
                if matches!(part.target, LvTarget::Hier(_)) {
                    let msg = match (part.decl_kind, o.kind) {
                        (DeclKind::Var, ProcContKind::Force) if !part.plain => Some(
                            "the target of `force`/`release` cannot be a select of a variable \
                             (§10.6.2)",
                        ),
                        (DeclKind::Var, _) | (DeclKind::Net(_), ProcContKind::Force) => None,
                        (_, ProcContKind::Assign) => {
                            Some("the target of `assign`/`deassign` must be a variable (§10.6.1)")
                        }
                        _ => Some(
                            "the target of `force`/`release` must be a variable or a net (§10.6.2)",
                        ),
                    };
                    if let Some(msg) = msg {
                        t.errors.push((sm::SM0030, part.span, msg.to_owned()));
                        continue;
                    }
                }
                t.overrides.push(TOver {
                    part,
                    kind: o.kind,
                    end: o.end,
                    stmt: o.stmt,
                    span: m.exprs[o.expr].span,
                });
            }
        }
        t
    }

    /// ゲートの出力・`pullup`/`pulldown`・スイッチの端子 (§28.3)。
    fn gate_templates(&self, t: &mut SpecTpl, spec: SpecId, tm: &TypedModule, m: &ModuleDef) {
        for (gi, g) in m.gates.iter().enumerate() {
            let gate = gi as u32;
            for (i, &e) in g.terminals.iter().enumerate() {
                let role = g.terminal_role(i);
                if !matches!(role, TerminalRole::Output | TerminalRole::Inout) {
                    continue;
                }
                let Some(r) = tm.root(e) else { continue };
                let mut lv = self.lvalue_parts(spec, tm, r);
                // 階層名の根の種類 (このモジュールの名前は sema の SM0029 が見た)。
                for p in &lv.parts {
                    if matches!(p.target, LvTarget::Hier(_))
                        && !matches!(p.decl_kind, DeclKind::Net(_))
                    {
                        t.errors.push((
                            sm::SM0029,
                            p.span,
                            format!(
                                "an output or inout terminal of `{}` must be a net (A.3.3)",
                                g.kind.keyword()
                            ),
                        ));
                    }
                }
                lv.parts.retain(|p| matches!(p.decl_kind, DeclKind::Net(_)));
                let term = i as u32;
                let mut s = Src::new(TKind::Gate { gate, term }, m.exprs[e].span);
                match g.kind.class() {
                    GateClass::Pull => {
                        let value = g.kind == GateType::Pullup;
                        s.kind = TKind::Pull { gate, value };
                        // 使うのは駆動する値の側の強度だけ (§28.10)。
                        let st = drive_strength(g.strength.as_ref(), Strength::Pull);
                        s.strength = DriveStrength::uniform(if value { st.s1 } else { st.s0 });
                    }
                    GateClass::Pass | GateClass::PassEnable => {
                        s.kind = TKind::Switch { gate, term };
                    }
                    _ => {
                        s.strength = drive_strength(g.strength.as_ref(), Strength::Strong);
                        s.delay = g.delay;
                    }
                }
                t.push(&lv.low_bit(), s);
            }
        }
    }

    /// ポートの接続 (§23.3.3) と未接続の入力ポート (§22.9)。
    fn port_templates(&self, t: &mut SpecTpl, spec: SpecId, tm: &TypedModule, m: &ModuleDef) {
        let sp = &self.specs[spec];
        let children: &[Option<crate::ChildSpec>] = sp.children.as_deref().unwrap_or(&[]);
        for (k, cs) in children.iter().enumerate() {
            let Some(cs) = cs else { continue };
            let k = k as u32;
            let csp = &self.specs[cs.spec];
            let cm = &self.hir.modules[csp.module];
            // 既にコラプスの候補にした子の宣言 (`module m(.a(x), .b(x))`)。
            let mut taken: HashSet<DeclId> = HashSet::new();
            for c in &cs.port_conns {
                let port = &csp.ports[c.port as usize];
                // 子の側の葉。
                let child_lv = match (port.decl, port.expr) {
                    (Some(d), _) => Lv {
                        parts: vec![whole_part(
                            d,
                            cm.decls[d].kind,
                            &csp.decl_types[d],
                            cm.decls[d].span,
                        )],
                        lvalue: true,
                    },
                    (None, Some(pe)) => {
                        match csp.typed.as_ref().and_then(|x| Some((x, x.root(pe)?))) {
                            Some((ctm, r)) => self.lvalue_parts(cs.spec, ctm, r),
                            None => continue,
                        }
                    }
                    (None, None) => continue, // 空のポート (EL0012)
                };
                let Some(e) = c.expr else {
                    if c.dir == PortDir::Input
                        && let Some(u) = cm.unconnected_drive
                    {
                        let value = u == UnconnectedDrive::Pull1;
                        let port = c.port;
                        let mut s = Src::new(TKind::Unconnected { k, port, value }, c.span);
                        s.node = TNode::Child(k);
                        s.strength = DriveStrength::uniform(Strength::Pull);
                        t.push(&child_lv, s);
                    }
                    continue;
                };
                let Some(r) = tm.root(e) else { continue };
                let parent_lv = self.lvalue_parts(spec, tm, r);
                if c.dir == PortDir::Inout {
                    let mut bad = false;
                    for p in &parent_lv.parts {
                        // 階層名の変数 (このモジュールの名前は型検査の SM0125 が見た)。
                        if matches!(p.target, LvTarget::Hier(_)) && p.decl_kind == DeclKind::Var {
                            bad = true;
                            t.errors.push((
                                sm::SM0125,
                                p.span,
                                "an inout port must be connected to a net, not to a variable \
                                 (§23.3.3)"
                                    .to_owned(),
                            ));
                        }
                    }
                    if bad {
                        continue;
                    }
                }
                let parent_decl = match m.exprs[e].kind {
                    ExprKind::Name(d)
                        if matches!(m.decls[d].kind, DeclKind::Var | DeclKind::Net(_)) =>
                    {
                        Some(d)
                    }
                    _ => None,
                };
                let is_net = |m: &ModuleDef, d: DeclId| matches!(m.decls[d].kind, DeclKind::Net(_));
                let collapse = match (parent_decl, port.decl) {
                    (Some(pd), Some(cd)) if !taken.contains(&cd) => {
                        let (pn, cn) = (is_net(m, pd), is_net(cm, cd));
                        let (pt, ct) = (&sp.decl_types[pd], &csp.decl_types[cd]);
                        let ok = match c.dir {
                            PortDir::Input => cn,
                            PortDir::Output => pn,
                            PortDir::Inout => pn && cn,
                        };
                        (ok && pt.vtype.same_shape(ct.vtype) && pt.unpacked == ct.unpacked)
                            .then_some((pd, cd, !(pn && cn)))
                    }
                    _ => None,
                };
                let widths = {
                    let mut r = r;
                    while let TExprKind::Conv { arg, .. } = tm.texprs[r].kind {
                        r = arg;
                    }
                    let w = |t: VType| t.width().unwrap_or(0);
                    (w(tm.texprs[r].ty), w(port.ty))
                };
                let kind = if let Some((parent_decl, child_decl, with_var)) = collapse {
                    taken.insert(child_decl);
                    TLinkKind::Collapse {
                        parent_decl,
                        child_decl,
                        with_var,
                    }
                } else if parent_lv.net_lvalue()
                    && child_lv.net_lvalue()
                    && joins_as_alias(c.dir, widths)
                {
                    TLinkKind::Alias(zip_parts(&parent_lv, &child_lv))
                } else if c.dir == PortDir::Inout {
                    continue; // 誤り (SM0018、SM0125、UN0223 済み。残りは mirgen が EL0407・UN0408 で止める)
                } else {
                    TLinkKind::Conn
                };
                let link = t.links.len() as u32;
                t.links.push(TLink {
                    k,
                    port: c.port,
                    dir: c.dir,
                    widths,
                    parent_net_lvalue: parent_lv.net_lvalue(),
                    kind,
                    span: c.span,
                });
                let port_no = c.port;
                let mut s = Src::new(TKind::PortIn { k, port: port_no }, c.span);
                s.link = Some(link);
                s.whole_port = parent_decl.is_some() && port.decl.is_some();
                match c.dir {
                    PortDir::Input => {
                        s.node = TNode::Child(k);
                        t.push(&child_lv, s);
                    }
                    PortDir::Output => {
                        s.kind = TKind::PortOut { k, port: port_no };
                        t.push(&parent_lv, s);
                    }
                    PortDir::Inout => {}
                }
            }
        }
    }

    /// 静的な遅延 (ネットの宣言・ゲート) を評価する (§28.16、§6.7)。定数でないものは型検査が `UN0222` に
    /// したので載せない。
    fn static_delays(&self, spec: SpecId) -> SpecDelays {
        let hir = self.hir;
        let sp = &self.specs[spec];
        let m = &hir.modules[sp.module];
        let mut out = SpecDelays::default();
        if sp.insts.is_empty()
            || (m.net_attrs.iter().all(|a| a.delay.is_none())
                && m.gates.iter().all(|g| g.delay.is_none()))
        {
            return out;
        }
        let mut cx = TyCx::new(m, self.interner, &NoHier, self.opts.ty);
        for (d, v) in &sp.overrides {
            cx.set_param_override(*d, v.clone());
        }
        let mut eval = |d: &HirDelay| -> Option<StaticDelay> {
            let mut values = Vec::with_capacity(3);
            for e in d.values() {
                let id = typeck_expr(&mut cx, e, Ctx::SelfDetermined);
                values.push(eval_const(&cx, id).ok()?);
            }
            Some(StaticDelay { values })
        };
        for a in &m.net_attrs {
            if let Some(mut v) = net_delay(m, a.decl).as_ref().and_then(&mut eval) {
                if m.decls[a.decl].init.is_some() {
                    // 効くのは `trireg` の減衰だけ ([`net_delay`])。
                    v.values[..2].fill(ConstValue::int(LogicVec::zero(1), false));
                }
                out.nets.push((a.decl, v));
            }
        }
        for (i, g) in m.gates.iter().enumerate() {
            if let Some(v) = g.delay.as_ref().and_then(&mut eval) {
                out.gates.push((i as u32, v));
            }
        }
        out
    }

    /// ドライバ表 v2 を作り、`uwire` と変数の多重ドライバ・ネット型の違う接続を診断する。
    pub(crate) fn build_drivers(&mut self) -> DriverTable {
        let mut tab = DriverTable::default();
        let mut tpls: Vec<SpecTpl> = self
            .specs
            .indices()
            .map(|s| self.spec_template(s))
            .collect();
        for t in &mut tpls {
            for (code, span, msg) in std::mem::take(&mut t.errors) {
                self.diags.error(code, span, msg);
            }
        }
        tab.delays = IndexVec::from_raw(
            self.specs
                .indices()
                .map(|s| self.static_delays(s))
                .collect(),
        );
        for inst in self.insts.indices() {
            self.instantiate(inst, &tpls[self.insts[inst].spec.index()], &mut tab);
        }
        tab.drivers
            .sort_by_key(|d| (d.inst, d.decl, d.writer, d.span));
        tab.overrides
            .sort_by_key(|d| (d.inst, d.decl, d.writer, d.span));
        self.check_variables(&tab);
        self.build_classes(&mut tab);
        tab
    }

    /// ひな形をインスタンス `inst` に当てはめる。
    fn instantiate(&self, inst: InstId, t: &SpecTpl, tab: &mut DriverTable) {
        let child = |k: u32| self.insts[inst].children.get(k as usize).copied().flatten();
        // 子が無い接続 (エラー済み) は載らないので、ひな形の番号と対応を取る。
        let mut link_ids: Vec<Option<u32>> = Vec::with_capacity(t.links.len());
        for l in &t.links {
            let Some(c) = child(l.k) else {
                link_ids.push(None);
                continue;
            };
            let kind = match &l.kind {
                TLinkKind::Collapse {
                    parent_decl,
                    child_decl,
                    with_var,
                } => PortLinkKind::Collapse {
                    parent_decl: *parent_decl,
                    child_decl: *child_decl,
                    with_var: *with_var,
                },
                TLinkKind::Alias(v) => {
                    let start = tab.alias_segs.len() as u32;
                    let at = |i: InstId, b: &TBits| {
                        let (inst, decl) = self.lv_target(i, b.target)?;
                        Some(NetBits {
                            inst,
                            decl,
                            elem: b.elem,
                            bit_lo: b.bit_lo,
                        })
                    };
                    for (p, q, width) in v {
                        if let (Some(parent), Some(child)) = (at(inst, p), at(c, q)) {
                            tab.alias_segs.push(AliasSeg {
                                parent,
                                child,
                                width: *width,
                            });
                        }
                    }
                    PortLinkKind::Alias {
                        segs: start..tab.alias_segs.len() as u32,
                    }
                }
                TLinkKind::Conn => PortLinkKind::Conn,
            };
            link_ids.push(Some(tab.links.len() as u32));
            tab.links.push(PortLink {
                parent: inst,
                child: c,
                port: l.port,
                dir: l.dir,
                widths: l.widths,
                parent_net_lvalue: l.parent_net_lvalue,
                kind,
                span: l.span,
            });
        }
        for (p, s) in &t.drivers {
            let node = match s.node {
                TNode::Own => inst,
                TNode::Child(k) => match child(k) {
                    Some(c) => c,
                    None => continue,
                },
            };
            let Some((ti, decl)) = self.lv_target(node, p.target) else {
                continue;
            };
            let kind = match s.kind {
                TKind::Cont(i) => DriverKind::ContAssign(i),
                TKind::NetDecl => DriverKind::NetDeclAssign,
                TKind::PortIn { k, port } => match child(k) {
                    Some(child) => DriverKind::PortIn { child, port },
                    None => continue,
                },
                TKind::PortOut { k, port } => match child(k) {
                    Some(child) => DriverKind::PortOut { child, port },
                    None => continue,
                },
                TKind::Proc(i) => DriverKind::Proc(i),
                TKind::Subr(s) => DriverKind::Subr(s),
                TKind::Gate { gate, term } => DriverKind::Gate { gate, term },
                TKind::Pull { gate, value } => DriverKind::Pull { gate, value },
                TKind::Switch { gate, term } => DriverKind::Switch { gate, term },
                TKind::Unconnected { k, port, value } => match child(k) {
                    Some(child) => DriverKind::Unconnected { child, port, value },
                    None => continue,
                },
            };
            tab.drivers.push(Driver {
                inst: ti,
                decl,
                bits: p.bits(),
                elem: p.elem,
                elem_range: p.elem_range,
                kind,
                writer: inst,
                whole_port: s.whole_port,
                span: s.span,
                leaf: p.leaf,
                src_lo: p.src_lo,
                strength: s.strength,
                delay: s.delay,
                link: s.link.and_then(|l| link_ids[l as usize]),
            });
        }
        for o in &t.overrides {
            if let Some((ti, decl)) = self.lv_target(inst, o.part.target) {
                tab.overrides.push(OverrideTarget {
                    inst: ti,
                    decl,
                    bits: o.part.bits(),
                    elem: o.part.elem,
                    kind: o.kind,
                    end: o.end,
                    writer: inst,
                    stmt: o.stmt,
                    leaf: o.part.leaf,
                    span: o.span,
                });
            }
        }
    }
}
