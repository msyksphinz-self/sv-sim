//! つながったネットの組 ([`NetClass`]) と、多重ドライバの検査 (M2 plan.md §4.2、§4.5、§4.8、
//! IEEE 1800-2023 §6.5、§6.6.2、§23.3.3、§23.3.3.7 推定)。
//!
//! 1. 両側がネットのポートコラプスは宣言どうしの素集合でまとめる (ビットに触れない)。
//! 2. 静的な別名に出てくる格納 (宣言、または配列の要素) だけビットごとの素集合を作る (大きな設計の
//!    メモリのため。plan.md §13.3 の T14b)。
//! 3. ドライバのビット範囲の重なりは、端を整列して走査する O(n log n) (m-13)。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

use svsim_common::Idx;
use svsim_common::diag::{DiagCode, Diagnostic, Label};
use svsim_common::source::Span;
use svsim_mir::InstId;
use svsim_sema::hir::{DeclId, DeclKind, NetKind, ProcContKind};
use svsim_sema::types::DeclType;

use crate::codes;
use crate::elab::Elab;
use crate::{ClassDriver, Driver, DriverKind, DriverTable, NetBits, NetClass, PortLinkKind};

/// ポートでつないだ 2 つのネットの型から、まとめたネットの型を決める (§23.3.3.7 推定、M2 plan.md §4.5 の
/// D-3)。`(型, 警告するか)`。返すのは `outer` か `inner` のどちらかそのもの。
///
/// 1. `wire`/`tri` は相手に従う。`supply0`/`supply1` は他を従える。
/// 2. `trireg` は `tri0`/`tri1` に従う (記憶)。
/// 3. `uwire` は `wire` と `supply` 以外の相手を従えるが、警告する (記憶。計画に無い組)。
/// 4. それ以外 (支配関係が無い) は外側の型で、警告する (`supply0` と `supply1` も)。
///
/// 表は記憶なので組ごとに VCS で確かめる [要VCS確認 V-88a〜V-88g]。
pub fn dominating_net_kind(outer: NetKind, inner: NetKind) -> (NetKind, bool) {
    use NetKind as K;
    let norm = |k: NetKind| match k {
        K::Tri => K::Wire,
        K::Triand => K::Wand,
        K::Trior => K::Wor,
        k => k,
    };
    let (o, i) = (norm(outer), norm(inner));
    let supply = |k| matches!(k, K::Supply0 | K::Supply1);
    let pulled = |k| matches!(k, K::Tri0 | K::Tri1);
    if o == i || i == K::Wire {
        (outer, false)
    } else if o == K::Wire {
        (inner, false)
    } else if supply(o) {
        (outer, supply(i))
    } else if supply(i) {
        (inner, false)
    } else if pulled(o) && i == K::Trireg {
        (outer, false)
    } else if o == K::Trireg && pulled(i) {
        (inner, false)
    } else if i == K::Uwire {
        (inner, true)
    } else {
        (outer, true)
    }
}

/// ネットの通し番号 ((インスタンス, 宣言) の順。変数などは数えない)。
type NetId = u32;

/// ドライバのビット範囲 `[lo, hi)`。
#[derive(Clone, Copy, Debug)]
struct Ent {
    elem: Option<u64>,
    lo: u32,
    hi: u32,
    /// `DriverTable::drivers` の添字。
    idx: u32,
}

/// 範囲の端の走査: `[0, width)` を、寄与するドライバの集合が同じ区間に分ける (O(n log n + 出力))。
fn sweep(width: u32, ents: &[Ent], mut f: impl FnMut(u32, u32, &BTreeSet<usize>)) {
    let mut ev: Vec<(u32, bool, usize)> = Vec::with_capacity(ents.len() * 2);
    for (k, e) in ents.iter().enumerate() {
        if e.lo < e.hi {
            ev.push((e.lo, true, k));
            ev.push((e.hi, false, k));
        }
    }
    ev.sort_unstable();
    let mut active: BTreeSet<usize> = BTreeSet::new();
    let mut at = 0u32;
    let mut i = 0;
    while i < ev.len() {
        let p = ev[i].0;
        if at < p {
            f(at, p, &active);
            at = p;
        }
        while i < ev.len() && ev[i].0 == p {
            if ev[i].1 {
                active.insert(ev[i].2);
            } else {
                active.remove(&ev[i].2);
            }
            i += 1;
        }
    }
    if at < width {
        f(at, width, &active);
    }
}

/// `elem` (`None` は残りの全要素) の格納に掛かるドライバ。`ents` は `elem` の順で `None` が先頭。
fn ents_of(ents: &[(NetId, Ent)], elem: Option<u64>) -> Vec<Ent> {
    let wild = ents.partition_point(|e| e.1.elem.is_none());
    let mut v: Vec<Ent> = ents[..wild].iter().map(|e| e.1).collect();
    if let Some(x) = elem {
        let lo = ents.partition_point(|e| e.1.elem < Some(x));
        let hi = ents.partition_point(|e| e.1.elem <= Some(x));
        v.extend(ents[lo..hi].iter().map(|e| e.1));
    }
    v
}

fn elem_count(t: &DeclType) -> u64 {
    t.unpacked
        .iter()
        .fold(1u64, |n, b| n.saturating_mul(b.len()))
}

fn width_of(t: &DeclType) -> u32 {
    t.vtype.width().unwrap_or(1)
}

/// ドライバの駆動するビット範囲 `[lo, hi)`。
fn range_of(bits: Option<(u32, u32)>, width: u32) -> (u32, u32) {
    bits.map_or((0, width), |(l, w)| (l, l + w))
}

fn driver_what(k: DriverKind) -> &'static str {
    match k {
        DriverKind::ContAssign(_) => "a continuous assignment",
        DriverKind::NetDeclAssign => "a net declaration assignment",
        DriverKind::PortIn { .. } => "an input port connection",
        DriverKind::PortOut { .. } => "an output port connection",
        DriverKind::Proc(_) | DriverKind::Subr(_) => "a procedural assignment",
        DriverKind::Gate { .. } => "a gate output",
        DriverKind::Pull { .. } => "a pull source",
        DriverKind::Switch { .. } => "a bidirectional switch",
        DriverKind::Unconnected { .. } => "`unconnected_drive`",
    }
}

/// 別名の片側: (ネットの代表, 要素, 先頭のビット, 幅)。
type Side = (NetId, Option<u64>, u32, u32);

/// 静的な別名に出てくる格納のビットの空間。
struct BitSpace {
    /// (ネットの代表, 要素) の昇順と、先頭のビットの通し番号。
    blocks: Vec<((NetId, Option<u64>), usize)>,
    uf: UnionFind,
}

impl BitSpace {
    fn block(&self, key: (NetId, Option<u64>)) -> Option<usize> {
        self.blocks.binary_search_by_key(&key, |b| b.0).ok()
    }
    /// 通し番号 → (ブロック, 格納の中のビット)。
    fn locate(&self, b: usize) -> (usize, u32) {
        let k = self.blocks.partition_point(|x| x.1 <= b) - 1;
        (k, (b - self.blocks[k].1) as u32)
    }
}

impl Elab<'_, '_> {
    fn decl_type(&self, (inst, decl): (InstId, DeclId)) -> &DeclType {
        &self.specs[self.insts[inst].spec].decl_types[decl]
    }

    fn net_kind(&self, (inst, decl): (InstId, DeclId)) -> NetKind {
        match self.module_of(inst).decls[decl].kind {
            DeclKind::Net(k) => k,
            _ => unreachable!("only nets are numbered"),
        }
    }

    fn two_spans(
        &mut self,
        code: DiagCode,
        msg: String,
        first: (Span, &str),
        second: (Span, &str),
    ) {
        self.diags.emit(
            Diagnostic::error(msg)
                .with_code(code)
                .with_label(Label::primary(second.0, second.1))
                .with_label(Label::secondary(first.0, first.1)),
        );
    }

    /// 変数の連続のドライバ (§6.5): 同じビットに 2 つ以上なら `EL0015`、手続きの書き込みと重なれば
    /// `EL0016`。変数 1 個につき 1 件だけ報告する。
    pub(crate) fn check_variables(&mut self, tab: &DriverTable) {
        let is_proc = |d: &Driver| matches!(d.kind, DriverKind::Proc(_) | DriverKind::Subr(_));
        let same = |a: &Driver, b: &Driver| (a.inst, a.decl) == (b.inst, b.decl);
        for ds in tab.drivers.chunk_by(same) {
            let key = (ds[0].inst, ds[0].decl);
            let decl = &self.module_of(key.0).decls[key.1];
            if decl.kind != DeclKind::Var || ds.iter().all(is_proc) {
                continue;
            }
            let ty = self.decl_type(key);
            let width = width_of(ty);
            // (要素, lo, hi, 手続きか, 位置, 説明)。手続き的な `assign` は手続きの書き込み (§6.5 記憶)。
            // `force` は連続のドライバのある変数にも書ける (§10.6.2)。
            type W = (Option<u64>, u32, u32, bool, Span, &'static str);
            let mut ws: Vec<W> = Vec::new();
            for d in ds {
                let (lo, hi) = range_of(d.bits, width);
                ws.push((d.elem, lo, hi, is_proc(d), d.span, driver_what(d.kind)));
            }
            for o in tab.overrides_of(key.0, key.1) {
                if o.kind == ProcContKind::Assign && !o.end {
                    let (lo, hi) = range_of(o.bits, width);
                    let what = "a procedural continuous assignment";
                    ws.push((o.elem, lo, hi, true, o.span, what));
                }
            }
            ws.retain(|w| w.1 < w.2);
            let mut elems: Vec<Option<u64>> = ws.iter().map(|w| w.0).collect();
            elems.sort_unstable();
            elems.dedup();
            let mut found: Option<(W, W)> = None;
            'elems: for el in elems {
                let mut v: Vec<&W> = ws.iter().filter(|w| w.0.is_none() || w.0 == el).collect();
                v.sort_by_key(|w| w.1);
                // それまでで最も右まで届く連続のドライバ・手続きの書き込み。
                let mut reach: [Option<&W>; 2] = [None, None];
                for w in v {
                    let hit = |r: Option<&W>| r.filter(|r| r.2 > w.1).copied();
                    let other = hit(reach[0]).or_else(|| if w.3 { None } else { hit(reach[1]) });
                    if let Some(o) = other {
                        found = Some((o, *w));
                        break 'elems;
                    }
                    let r = &mut reach[usize::from(w.3)];
                    if r.is_none_or(|r| r.2 < w.2) {
                        *r = Some(w);
                    }
                }
            }
            if let Some((mut a, mut b)) = found {
                if b.4 < a.4 {
                    std::mem::swap(&mut a, &mut b);
                }
                let n = self.name(decl.name);
                let (code, msg) = if a.3 || b.3 {
                    (
                        codes::EL0016,
                        format!(
                            "variable `{n}` is written by both a continuous driver and a \
                             procedural assignment (§6.5)"
                        ),
                    )
                } else {
                    (
                        codes::EL0015,
                        format!("variable `{n}` has more than one continuous driver (§6.5)"),
                    )
                };
                self.two_spans(code, msg, (a.4, a.5), (b.4, b.5));
            }
        }
    }

    /// `members` (ネットの番号の昇順 = 外側が先) の型を畳み込む (§23.3.3.7)。
    fn merged_kind(
        &mut self,
        nets: &[(InstId, DeclId)],
        members: &[NetId],
    ) -> (NetKind, (InstId, DeclId)) {
        let mut from = nets[members[0] as usize];
        let mut kind = self.net_kind(from);
        for &n in &members[1..] {
            let inner = nets[n as usize];
            let ik = self.net_kind(inner);
            let (k, warn) = dominating_net_kind(kind, ik);
            let inner_wins = k == ik && k != kind;
            if warn {
                let od = &self.module_of(from.0).decls[from.1];
                let id = &self.module_of(inner.0).decls[inner.1];
                let msg = format!(
                    "`{}` nets `{}` and `{}` nets `{}` are connected through a port; neither net \
                     type dominates, so `{}` is used (§23.3.3.7)",
                    kind.keyword(),
                    self.name(od.name),
                    ik.keyword(),
                    self.name(id.name),
                    k.keyword()
                );
                self.diags.emit(
                    Diagnostic::warning(msg)
                        .with_code(codes::EL0013)
                        .with_label(Label::primary(id.span, "inner net"))
                        .with_label(Label::secondary(od.span, "outer net")),
                );
            }
            if inner_wins {
                (kind, from) = (k, inner);
            }
        }
        (kind, from)
    }

    /// 全ネットの組を作り ([`NetClass`])、`uwire` の多重ドライバを診断する。
    pub(crate) fn build_classes(&mut self, tab: &mut DriverTable) {
        // ネットに番号を振る。
        let mut nets: Vec<(InstId, DeclId)> = Vec::new();
        // インスタンスごとの先頭の番号 (最後に番兵)。
        let mut first: Vec<usize> = Vec::with_capacity(self.insts.len() + 1);
        for inst in self.insts.indices() {
            first.push(nets.len());
            let ds = self.module_of(inst).decls.iter_enumerated();
            nets.extend(
                ds.filter(|(_, d)| matches!(d.kind, DeclKind::Net(_)))
                    .map(|(d, _)| (inst, d)),
            );
        }
        first.push(nets.len());
        let has_uwire = nets.iter().any(|n| self.net_kind(*n) == NetKind::Uwire);
        let id = |inst: InstId, decl: DeclId| -> Option<usize> {
            let (lo, hi) = (first[inst.index()], first[inst.index() + 1]);
            let k = nets[lo..hi].binary_search_by_key(&decl, |n| n.1).ok()?;
            Some(lo + k)
        };
        // 1. コラプス。
        let mut uf = UnionFind::new(nets.len());
        for l in &tab.links {
            if let PortLinkKind::Collapse {
                parent_decl,
                child_decl,
                with_var: false,
            } = l.kind
                && let (Some(a), Some(b)) = (id(l.parent, parent_decl), id(l.child, child_decl))
            {
                uf.union(a, b);
            }
        }
        // 代表ごとのネット。代表は最小の番号 (最も外側) なので、代表の順に並ぶ。
        let mut by_root: Vec<(NetId, NetId)> = (0..nets.len())
            .map(|n| (uf.find(n) as NetId, n as NetId))
            .collect();
        by_root.sort_unstable();
        let mut groups: Vec<(NetId, Range<usize>)> = Vec::new();
        for (i, &(r, _)) in by_root.iter().enumerate() {
            match groups.last_mut() {
                Some((x, rg)) if *x == r => rg.end = i + 1,
                _ => groups.push((r, i..i + 1)),
            }
        }
        let members_of = |r: NetId| -> Vec<NetId> {
            let k = groups
                .binary_search_by_key(&r, |g| g.0)
                .expect("a representative");
            by_root[groups[k].1.clone()].iter().map(|x| x.1).collect()
        };
        // 2. 別名のビットの空間。
        let mut keys: Vec<(NetId, Option<u64>)> = Vec::new();
        let mut segs: Vec<[Side; 2]> = Vec::new();
        for s in &tab.alias_segs {
            let mut side = |b: &NetBits| Some((uf.find(id(b.inst, b.decl)?) as NetId, b.elem));
            if let (Some(a), Some(b)) = (side(&s.parent), side(&s.child)) {
                keys.extend([a, b]);
                segs.push([
                    (a.0, a.1, s.parent.bit_lo, s.width),
                    (b.0, b.1, s.child.bit_lo, s.width),
                ]);
            }
        }
        keys.sort_unstable();
        keys.dedup();
        let mut total = 0usize;
        let blocks: Vec<_> = keys
            .into_iter()
            .map(|k| {
                let at = total;
                total += width_of(self.decl_type(nets[k.0 as usize])) as usize;
                (k, at)
            })
            .collect();
        let mut space = BitSpace {
            blocks,
            uf: UnionFind::new(total),
        };
        for [a, b] in segs {
            let base = |s: &BitSpace, x: Side| {
                s.blocks[s.block((x.0, x.1)).expect("collected above")].1 + x.2 as usize
            };
            let (x, y) = (base(&space, a), base(&space, b));
            for i in 0..a.3 as usize {
                space.uf.union(x + i, y + i);
            }
        }
        // 3. 代表ごとのドライバ。まとめた接続 (両側がネット) は数えない。
        let mut ents: Vec<(NetId, Ent)> = Vec::new();
        for (k, d) in tab.drivers.iter().enumerate() {
            let merged = d.link.is_some_and(|l| {
                matches!(
                    tab.links[l as usize].kind,
                    PortLinkKind::Alias { .. }
                        | PortLinkKind::Collapse {
                            with_var: false,
                            ..
                        }
                )
            });
            let Some(n) = id(d.inst, d.decl).filter(|_| !merged) else {
                continue;
            };
            let (lo, hi) = range_of(d.bits, width_of(self.decl_type((d.inst, d.decl))));
            if lo < hi {
                let e = Ent {
                    elem: d.elem,
                    lo,
                    hi,
                    idx: k as u32,
                };
                ents.push((uf.find(n) as NetId, e));
            }
        }
        ents.sort_by_key(|(r, e)| (*r, e.elem, e.lo, e.idx));
        let ents_root = |r: NetId| -> &[(NetId, Ent)] {
            let lo = ents.partition_point(|e| e.0 < r);
            let hi = ents.partition_point(|e| e.0 <= r);
            &ents[lo..hi]
        };

        // 4. 別名の無い格納。
        let mut out = ClassOut {
            keep_roots: has_uwire,
            ..ClassOut::default()
        };
        for (r, _) in &groups {
            let r = *r;
            let rep = nets[r as usize];
            let ty = self.decl_type(rep);
            let (width, is_array, count) = (width_of(ty), ty.is_array(), elem_count(ty));
            let es = ents_root(r);
            let blk = {
                let lo = space.blocks.partition_point(|b| b.0.0 < r);
                let hi = space.blocks.partition_point(|b| b.0.0 <= r);
                &space.blocks[lo..hi]
            };
            // 個別に扱う要素と、残り。
            let mut elems: Vec<Option<u64>> = Vec::new();
            if is_array {
                elems.extend(es.iter().map(|e| e.1.elem).filter(Option::is_some));
                elems.extend(blk.iter().map(|b| b.0.1).filter(Option::is_some));
                elems.sort_unstable();
                elems.dedup();
            }
            if !is_array || (elems.len() as u64) < count {
                elems.push(None);
            }
            elems.retain(|e| space.block((r, *e)).is_none());
            if elems.is_empty() {
                continue;
            }
            let ms = members_of(r);
            let (kind, from) = self.merged_kind(&nets, &ms);
            for el in elems {
                let v = ents_of(es, el);
                sweep(width, &v, |lo, hi, active| {
                    let mut ds: Vec<ClassDriver> = active
                        .iter()
                        .map(|&k| ClassDriver {
                            driver: v[k].idx,
                            bit_lo: lo,
                        })
                        .collect();
                    ds.sort_unstable();
                    let m = NetBits {
                        inst: rep.0,
                        decl: rep.1,
                        elem: el,
                        bit_lo: lo,
                    };
                    out.push(kind, from, hi - lo, &[m], &ds, &[r]);
                });
            }
        }
        // 5. 別名のある格納: 同じ組のビットごとに、メンバとドライバを並べる。
        let mut mb: Vec<(usize, usize)> = (0..total).map(|b| (space.uf.find(b), b)).collect();
        mb.sort_unstable();
        // (組, ドライバ, 対象のビット)
        let mut db: Vec<(usize, ClassDriver)> = Vec::new();
        for ((r, el), at) in space.blocks.clone() {
            for e in ents_of(ents_root(r), el) {
                for bit in e.lo..e.hi {
                    let d = ClassDriver {
                        driver: e.idx,
                        bit_lo: bit,
                    };
                    db.push((space.uf.find(at + bit as usize), d));
                }
            }
        }
        db.sort_unstable();
        // 1 ビット進めても同じ形の組をまとめる。
        let mut cur: Option<Run> = None;
        let mut kinds: HashMap<Vec<NetId>, (NetKind, (InstId, DeclId))> = HashMap::new();
        let mut runs: Vec<Run> = Vec::new();
        let mut d0 = 0;
        for ms in mb.chunk_by(|a, b| a.0 == b.0) {
            let root = ms[0].0;
            let d1 = d0 + db[d0..].iter().take_while(|d| d.0 == root).count();
            let members: Vec<(usize, u32)> = ms.iter().map(|m| space.locate(m.1)).collect();
            let drivers: Vec<ClassDriver> = db[d0..d1].iter().map(|d| d.1).collect();
            d0 = d1;
            if let Some(c) = &mut cur {
                let w = c.width;
                let same = c.members.len() == members.len()
                    && c.drivers.len() == drivers.len()
                    && c.members
                        .iter()
                        .zip(&members)
                        .all(|(a, b)| a.0 == b.0 && a.1 + w == b.1)
                    && c.drivers
                        .iter()
                        .zip(&drivers)
                        .all(|(a, b)| a.driver == b.driver && a.bit_lo + w == b.bit_lo);
                if same {
                    c.width += 1;
                    continue;
                }
            }
            runs.extend(cur.replace(Run {
                members,
                drivers,
                width: 1,
            }));
        }
        runs.extend(cur);
        for run in runs {
            let mut roots: Vec<NetId> = run.members.iter().map(|m| space.blocks[m.0].0.0).collect();
            roots.sort_unstable();
            roots.dedup();
            let (kind, from) = match kinds.get(&roots) {
                Some(k) => *k,
                None => {
                    let mut ms: Vec<NetId> = roots.iter().flat_map(|r| members_of(*r)).collect();
                    ms.sort_unstable();
                    let k = self.merged_kind(&nets, &ms);
                    kinds.insert(roots.clone(), k);
                    k
                }
            };
            let ms: Vec<NetBits> = run
                .members
                .iter()
                .map(|&(b, bit_lo)| {
                    let (r, elem) = space.blocks[b].0;
                    let (inst, decl) = nets[r as usize];
                    NetBits {
                        inst,
                        decl,
                        elem,
                        bit_lo,
                    }
                })
                .collect();
            out.push(kind, from, run.width, &ms, &run.drivers, &roots);
        }
        // 6. uwire (§6.6.2)。
        if has_uwire {
            let mut done: HashSet<NetId> = HashSet::new();
            for (c, roots) in out.classes.iter().zip(&out.roots) {
                let ds = &out.drivers[c.drivers.start as usize..c.drivers.end as usize];
                let is_switch = |d: &&ClassDriver| {
                    let k = tab.drivers[d.driver as usize].kind;
                    matches!(k, DriverKind::Switch { .. })
                };
                let sw = ds.iter().find(is_switch);
                if ds.len() < 2 && sw.is_none() {
                    continue;
                }
                let Some(u) = roots
                    .iter()
                    .flat_map(|r| members_of(*r))
                    .find(|n| self.net_kind(nets[*n as usize]) == NetKind::Uwire)
                else {
                    continue;
                };
                if !done.insert(u) {
                    continue;
                }
                let (ui, ud) = nets[u as usize];
                let decl = &self.module_of(ui).decls[ud];
                let n = self.name(decl.name);
                if let Some(s) = sw {
                    let msg = format!(
                        "`uwire` net `{n}` cannot be connected to a bidirectional switch (§6.6.2)"
                    );
                    let sp = tab.drivers[s.driver as usize].span;
                    let decl_span = decl.span;
                    self.two_spans(
                        codes::EL0014,
                        msg,
                        (decl_span, "declared here"),
                        (sp, "switch terminal"),
                    );
                } else {
                    let msg = format!("`uwire` net `{n}` has more than one driver (§6.6.2)");
                    let at = |d: &ClassDriver| {
                        let d = &tab.drivers[d.driver as usize];
                        (d.span, driver_what(d.kind))
                    };
                    self.two_spans(codes::EL0014, msg, at(&ds[0]), at(&ds[1]));
                }
            }
        }
        tab.classes = out.classes;
        tab.class_members = out.members;
        tab.class_drivers = out.drivers;
    }
}

/// まとめている途中の組 (メンバは (ブロック, ビット))。
struct Run {
    members: Vec<(usize, u32)>,
    drivers: Vec<ClassDriver>,
    width: u32,
}

#[derive(Default)]
struct ClassOut {
    classes: Vec<NetClass>,
    members: Vec<NetBits>,
    drivers: Vec<ClassDriver>,
    /// 組ごとの、メンバの代表 (`uwire` の検査用。`keep_roots` のときだけ)。
    roots: Vec<Vec<NetId>>,
    keep_roots: bool,
}

impl ClassOut {
    fn push(
        &mut self,
        kind: NetKind,
        kind_from: (InstId, DeclId),
        width: u32,
        ms: &[NetBits],
        ds: &[ClassDriver],
        roots: &[NetId],
    ) {
        let (m0, d0) = (self.members.len() as u32, self.drivers.len() as u32);
        self.members.extend_from_slice(ms);
        self.drivers.extend_from_slice(ds);
        self.classes.push(NetClass {
            kind,
            kind_from,
            width,
            members: m0..self.members.len() as u32,
            drivers: d0..self.drivers.len() as u32,
        });
        if self.keep_roots {
            self.roots.push(roots.to_vec());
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
