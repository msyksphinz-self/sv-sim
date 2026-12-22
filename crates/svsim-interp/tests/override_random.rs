//! 上書き (`force`/`release`、手続きの `assign`/`deassign`。IEEE 1800-2023 §10.6、plan M2 §5.1、M2-T12) の
//! ランダムな照合。
//!
//! 乱数で作った設計 (変数・ネット・連続のドライバを持つ変数・配列のネット、2 インスタンスで共有する上書きの位置、
//! 別名のあるネット) と文の列を、MIR から実行した結果とビットごとの素朴なモデル ([`Model`]) で毎ステップ比べる。
//! 3 つの実行順とスナップショットからの続きも見る。
//!
//! - 別名 (V-90): 2 つのネット、または 1 つのネットの 2 か所のビットが 1 つの単位に入る。インスタンス 2 は
//!   同じ局所番号で別のネットを見ることがあるので、別名のあるインスタンスとないインスタンスが混ざる。
//! - 右辺が自分の対象を読む上書き (V-124): 右辺のビットが対象のビットより必ず「前」にある ([`Design::rank`])
//!   ものだけを作る。上書き全体の依存に輪が無いので、落ち着いた値は 1 つに決まる。

mod exec_common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use exec_common::*;
use svsim_common::Idx;
use svsim_common::source::{FileOrigin, SourceMap, Span};
use svsim_interp::exec::Interp;
use svsim_logic::Logic;
use svsim_logic::fmt::FmtRadix;
use svsim_logic::strength::{DriveStrength, Strength};
use svsim_mir::*;
use svsim_runtime::*;

const L1: VType = VType::LOGIC1;
const I32: VType = VType::int(32, false, true);
/// インスタンスごとの右辺用の変数の幅。
const SRC_W: u32 = 160;
const STEPS: usize = 25;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Var,
    TwoState,
    Net,
    /// 連続のドライバを持つ変数 (m-21)。
    DrivenVar,
    /// 3 要素の配列のネット。
    Array,
}

/// 上書きの対象になる信号。
#[derive(Clone, Debug)]
struct Shape {
    kind: Kind,
    w: u32,
    elems: usize,
    /// ドライバの枠: (要素, ドライバの変数の番号, 枠の信号)。
    slots: Vec<(usize, usize, LocalSigId)>,
    ranges: Vec<(u32, u32)>,
    /// 特殊化 0 (実体) と 1 (2 インスタンスが共有) の局所番号。
    global: LocalSigId,
    local: LocalSigId,
    /// インスタンスごとの、`local` が指す実体 ([`Design::shapes`] の番号)。
    view: [usize; 2],
}

/// 実体のビット: (信号, 要素, ビット)。
type Bit = (usize, usize, u32);

/// つながった 2 つのビットの範囲: (信号, 先頭)、(信号, 先頭)、幅。
type Alias = ((usize, u32), (usize, u32), u32);

/// 右辺の信号。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rhs {
    Const,
    /// インスタンスごとの変数の、このビットから。
    Src(u32),
    /// `shapes` の番号 (局所番号の側) の、このビットから。
    Shape(usize, u32),
}

#[derive(Clone, Debug)]
struct Site {
    force: bool,
    /// (`shapes` の番号 (局所番号の側), 要素, 先頭のビット, 幅)。先頭が最上位。範囲外もある。
    targets: Vec<(usize, usize, i64, u32)>,
    rhs: Rhs,
    konst: Vec<Logic>,
    w: u32,
}

#[derive(Clone, Debug)]
enum Op {
    /// ドライバの変数。
    Drive(usize, Vec<Logic>),
    Src(u32, Vec<Logic>),
    /// 手続きの代入 (最後が真なら NBA)。
    Store(usize, u32, Vec<Logic>, bool),
    /// `force`/`assign`。
    Do(usize),
    /// `release`/`deassign`。
    Undo(usize),
    Show(usize),
}

#[derive(Default)]
struct Design {
    shapes: Vec<Shape>,
    aliases: Vec<Alias>,
    sites: Vec<Site>,
    /// ドライバの変数の幅。
    drivers: Vec<u32>,
}

impl Design {
    /// `b` と同じ単位のビットに当たる実体のビットの全部 (`b` を含む)。
    fn members(&self, b: Bit) -> Vec<Bit> {
        let mut v = vec![b];
        for &(x, y, n) in &self.aliases {
            for (from, to) in [(x, y), (y, x)] {
                if b.0 == from.0 && (from.1..from.1 + n).contains(&b.2) {
                    v.push((to.0, 0, b.2 - from.1 + to.1));
                }
            }
        }
        v
    }

    /// 依存の順の基準: つながったビットの中で最小のもの。
    fn rank(&self, b: Bit) -> Bit {
        self.members(b).into_iter().min().unwrap()
    }

    /// インスタンス `inst` での位置の対象の (実体のビット, 右辺のビット)。別名に広げる前。
    fn direct(&self, s: &Site, inst: usize) -> Vec<(Bit, u32)> {
        let mut at = s.w;
        let mut out = vec![];
        for &(t, e, lo, w) in &s.targets {
            at -= w;
            let t = self.shapes[t].view[inst];
            if e >= self.shapes[t].elems {
                continue;
            }
            for i in 0..w {
                let p = lo + i64::from(i);
                if (0..i64::from(self.shapes[t].w)).contains(&p) {
                    out.push(((t, e, p as u32), at + i));
                }
            }
        }
        out
    }

    /// [`Design::direct`] を、`force` なら別名の全部に広げたもの。1 つのビットには右辺の最下位のビットだけ。
    fn bits(&self, s: &Site, inst: usize) -> BTreeMap<Bit, u32> {
        let mut out = BTreeMap::new();
        for (b, k) in self.direct(s, inst) {
            let all = if s.force { self.members(b) } else { vec![b] };
            for b in all {
                let e = out.entry(b).or_insert(k);
                *e = k.min(*e);
            }
        }
        out
    }

    /// 右辺 `rhs` のビット `k` の実体 (`shapes` のときだけ)。
    fn rhs_bit(&self, rhs: Rhs, inst: usize, k: u32) -> Option<Bit> {
        match rhs {
            Rhs::Shape(j, lo) => Some((self.shapes[j].view[inst], 0, lo + k)),
            _ => None,
        }
    }
}

fn pad(v: &[Logic], lo: u32, w: u32) -> Vec<Logic> {
    let mut o = vec![Logic::Z; w as usize];
    o[lo as usize..lo as usize + v.len()].copy_from_slice(v);
    o
}

fn wire(a: Logic, b: Logic) -> Logic {
    match (a, b) {
        (Logic::Z, v) | (v, Logic::Z) => v,
        _ if a == b => a,
        _ => Logic::X,
    }
}

/// 有効な `assign`: 持ち主と値。
type Assigned = ((usize, usize), Vec<Logic>);

struct Model<'a> {
    d: &'a Design,
    /// 実体の値 `[信号][要素][ビット]`。
    v: Vec<Vec<Vec<Logic>>>,
    drv: Vec<Vec<Logic>>,
    src: [Vec<Logic>; 2],
    /// ビット → (インスタンス, 位置, 右辺のビット)。
    force: BTreeMap<Bit, (usize, usize, u32)>,
    assign: BTreeMap<usize, Assigned>,
    nba: Vec<(usize, u32, Vec<Logic>)>,
    /// 連続代入が最後に走ったときのドライバの値 `[信号][枠]`。
    slot: Vec<Vec<Vec<Logic>>>,
}

impl<'a> Model<'a> {
    fn new(d: &'a Design) -> Self {
        let xs = |w: u32| vec![Logic::X; w as usize];
        let value = |s: &Shape| match s.kind {
            Kind::TwoState => vec![vec![Logic::L0; s.w as usize]],
            _ => vec![xs(s.w); s.elems],
        };
        Model {
            d,
            v: d.shapes.iter().map(value).collect(),
            drv: d.drivers.iter().map(|&w| xs(w)).collect(),
            src: [xs(SRC_W), xs(SRC_W)],
            force: BTreeMap::new(),
            assign: BTreeMap::new(),
            nba: vec![],
            slot: d
                .shapes
                .iter()
                .map(|s| {
                    s.ranges
                        .iter()
                        .map(|&(lo, n)| pad(&xs(n), lo, s.w))
                        .collect()
                })
                .collect(),
        }
    }

    fn rhs(&self, site: usize, inst: usize) -> Vec<Logic> {
        let s = &self.d.sites[site];
        let (v, lo) = match s.rhs {
            Rhs::Const => return s.konst.clone(),
            Rhs::Src(lo) => (&self.src[inst], lo),
            Rhs::Shape(j, lo) => (&self.v[self.d.shapes[j].view[inst]][0], lo),
        };
        v[lo as usize..(lo + s.w) as usize].to_vec()
    }

    fn put(&mut self, b: Bit, x: Logic) {
        let two = self.d.shapes[b.0].kind == Kind::TwoState;
        let x = if two && x != Logic::L1 { Logic::L0 } else { x };
        self.v[b.0][b.1][b.2 as usize] = x;
    }

    /// 上書きされていなければ書く。
    fn store(&mut self, b: Bit, x: Logic) {
        if !self.force.contains_key(&b) && !self.assign.contains_key(&b.0) {
            self.put(b, x);
        }
    }

    /// 別名の全部のドライバの解決の値。
    fn resolved(&self, b: Bit) -> Logic {
        let mut a = Logic::Z;
        for (t, e, i) in self.d.members(b) {
            for (k, s) in self.d.shapes[t].slots.iter().enumerate() {
                if s.0 == e {
                    a = wire(a, self.slot[t][k][i as usize]);
                }
            }
        }
        a
    }

    /// `assign` の値を、`force` されていないビットに書く。
    fn show_assigned(&mut self, t: usize) {
        let words = self.assign[&t].1.clone();
        for (b, x) in words.into_iter().enumerate() {
            let b = (t, 0, b as u32);
            if !self.force.contains_key(&b) {
                self.put(b, x);
            }
        }
    }

    /// 連続代入と追従を、変わらなくなるまで続ける。
    fn settle(&mut self) {
        let d = self.d;
        for round in 0.. {
            assert!(round < 1000, "the model does not settle");
            let before = self.v.clone();
            for (t, s) in d.shapes.iter().enumerate() {
                for (i, k) in s.slots.iter().enumerate() {
                    self.slot[t][i] = pad(&self.drv[k.1], s.ranges[i].0, s.w);
                }
            }
            for (t, s) in d.shapes.iter().enumerate() {
                if s.slots.is_empty() {
                    continue;
                }
                for e in 0..s.elems {
                    for i in 0..s.w {
                        let r = self.resolved((t, e, i));
                        self.store((t, e, i), r);
                    }
                }
            }
            for (t, ((inst, site), _)) in self.assign.clone() {
                let r = self.rhs(site, inst);
                self.set_assign(t, inst, site, &r);
            }
            for (b, (inst, site, k)) in self.force.clone() {
                let x = self.rhs(site, inst)[k as usize];
                self.put(b, x);
            }
            if self.v == before {
                break;
            }
        }
    }

    fn set_assign(&mut self, t: usize, inst: usize, site: usize, r: &[Logic]) {
        let bits = self.d.bits(&self.d.sites[site], inst);
        let words = bits
            .range((t, 0, 0)..(t + 1, 0, 0))
            .map(|(_, &k)| r[k as usize])
            .collect();
        self.assign.insert(t, ((inst, site), words));
        self.show_assigned(t);
    }

    fn exec(&mut self, inst: usize, op: &Op) {
        let d = self.d;
        match op {
            Op::Drive(i, v) => self.drv[*i].clone_from(v),
            Op::Src(lo, v) => self.src[inst][*lo as usize..][..v.len()].clone_from_slice(v),
            Op::Store(t, lo, v, true) => self.nba.push((*t, *lo, v.clone())),
            Op::Store(t, lo, v, false) => {
                for (b, &x) in (*lo..).zip(v) {
                    self.store((*t, 0, b), x);
                }
            }
            Op::Do(site) => {
                let s = &d.sites[*site];
                let r = self.rhs(*site, inst);
                if s.force {
                    for (b, k) in d.bits(s, inst) {
                        self.force.insert(b, (inst, *site, k));
                        self.put(b, r[k as usize]);
                    }
                } else {
                    for t in &s.targets {
                        self.set_assign(t.0, inst, *site, &r);
                    }
                }
            }
            Op::Undo(site) => {
                let s = &d.sites[*site];
                if !s.force {
                    for t in &s.targets {
                        self.assign.remove(&t.0);
                    }
                    return;
                }
                for (b, _) in d.bits(s, inst) {
                    if self.force.remove(&b).is_none() {
                        continue;
                    }
                    if let Some(a) = self.assign.get(&b.0) {
                        let x = a.1[b.2 as usize];
                        self.put(b, x);
                    } else if !d.shapes[b.0].slots.is_empty() {
                        let x = self.resolved(b);
                        self.put(b, x);
                    }
                }
            }
            Op::Show(_) => {}
        }
    }

    /// 追従のスレッドの数 = 右辺が信号の、有効な持ち主の数。
    fn followers(&self) -> usize {
        let forces = self.force.values().map(|v| (v.0, v.1));
        let owners: BTreeSet<_> = forces.chain(self.assign.values().map(|a| a.0)).collect();
        let sites = &self.d.sites;
        let follows = |o: &&(usize, usize)| sites[o.1].rhs != Rhs::Const;
        owners.iter().filter(follows).count()
    }
}

// ---------------------------------------------------------------------------------------------
// 乱数の設計
// ---------------------------------------------------------------------------------------------

fn random_value(r: &mut Rng, w: u32) -> Vec<Logic> {
    let v = r.logic(w, 25);
    (0..w).map(|i| v.as_ref().bit(i)).collect()
}

/// `%b` の文字列。
fn text(v: &[Logic]) -> String {
    let c = |x: &Logic| match x {
        Logic::L0 => '0',
        Logic::L1 => '1',
        Logic::X => 'x',
        Logic::Z => 'z',
    };
    v.iter().rev().map(c).collect()
}

fn part(slot: LocalSigId, lo: u32, width: u32) -> SigPlace {
    SigPlace {
        slot,
        sel: Sel {
            elem: None,
            bits: BitSel::Const {
                lo: i64::from(lo),
                width,
            },
        },
    }
}

fn pick(r: &mut Rng, n: usize) -> usize {
    r.below(n as u64) as usize
}

/// `(0..=n)` の乱数。
fn upto(r: &mut Rng, n: u32) -> u32 {
    r.below(u64::from(n) + 1) as u32
}

/// 信号の種類・幅・別名・インスタンスごとの見え方 (信号の番号はまだ無い)。
fn random_shapes(r: &mut Rng) -> Design {
    let mut d = Design::default();
    let none = LocalSigId::new(0);
    for t in 0..3 + pick(r, 4) {
        let kinds = [
            Kind::Var,
            Kind::TwoState,
            Kind::Net,
            Kind::DrivenVar,
            Kind::Array,
            Kind::Net,
            Kind::Net,
            Kind::Var,
        ];
        let kind = kinds[pick(r, kinds.len())];
        let mut w = [1, 4, 8, 13, 64, 70][pick(r, 6)];
        // 2 つのインスタンスで別のネットを見られるように、幅をそろえることがある。
        let nets: Vec<u32> = d
            .shapes
            .iter()
            .filter(|s| s.kind == Kind::Net)
            .map(|s| s.w)
            .collect();
        if kind == Kind::Net && !nets.is_empty() && r.below(3) > 0 {
            w = nets[pick(r, nets.len())];
        }
        let elems = if kind == Kind::Array { 3 } else { 1 };
        let n = match kind {
            Kind::Net => 1 + pick(r, 4),
            Kind::DrivenVar => 1,
            Kind::Array => 3,
            _ => 0,
        };
        let mut slots = vec![];
        let mut ranges = vec![];
        for i in 0..n {
            let (rlo, rn) = if kind == Kind::DrivenVar || r.below(3) == 0 {
                (0, w)
            } else {
                let n = 1 + upto(r, w - 1);
                (upto(r, w - n), n)
            };
            ranges.push((rlo, rn));
            slots.push((
                if kind == Kind::Array { i } else { 0 },
                d.drivers.len(),
                none,
            ));
            d.drivers.push(rn);
        }
        d.shapes.push(Shape {
            kind,
            w,
            elems,
            slots,
            ranges,
            global: none,
            local: none,
            view: [t, t],
        });
    }
    let nets: Vec<usize> = (0..d.shapes.len())
        .filter(|&t| d.shapes[t].kind == Kind::Net)
        .collect();
    let mut free = nets.clone();
    while !free.is_empty() {
        let a = free.remove(pick(r, free.len()));
        let wa = d.shapes[a].w;
        match r.below(3) {
            // 自分の 2 か所。
            0 if wa >= 2 => {
                let n = 1 + upto(r, wa / 2 - 1);
                let lo = upto(r, wa - 2 * n);
                let hi = lo + n + upto(r, wa - 2 * n - lo);
                d.aliases.push(((a, lo), (a, hi), n));
            }
            1 if !free.is_empty() => {
                let b = free.remove(pick(r, free.len()));
                let wb = d.shapes[b].w;
                let n = 1 + upto(r, wa.min(wb) - 1);
                let (la, lb) = (upto(r, wa - n), upto(r, wb - n));
                d.aliases.push(((a, la), (b, lb), n));
            }
            _ => {}
        }
    }
    for &t in &nets {
        let same: Vec<usize> = nets
            .iter()
            .copied()
            .filter(|&u| d.shapes[u].w == d.shapes[t].w)
            .collect();
        d.shapes[t].view[1] = same[pick(r, same.len())];
    }
    d
}

fn random_site(r: &mut Rng, d: &Design) -> Site {
    let vars: Vec<usize> = procedural(d);
    let force = vars.is_empty() || r.below(3) > 0;
    let mut targets = vec![];
    let mut seen = BTreeSet::new();
    for _ in 0..1 + r.below(3) {
        let t = if force {
            pick(r, d.shapes.len())
        } else {
            vars[pick(r, vars.len())]
        };
        if !seen.insert(t) {
            continue;
        }
        let s = &d.shapes[t];
        let array = s.kind == Kind::Array;
        // 選択を書けるのはネットだけ。範囲外のビット・要素も作る (§11.5.1)。
        targets.push(if (array || s.kind == Kind::Net) && r.below(3) > 0 {
            let e = if array { pick(r, 4) } else { 0 };
            let lo = i64::from(upto(r, s.w)) - 1;
            (t, e, lo, 1 + upto(r, s.w - 1))
        } else {
            (t, if array { pick(r, 3) } else { 0 }, 0, s.w)
        });
    }
    let mut w: u32 = targets.iter().map(|t| t.3).sum();
    while w > SRC_W {
        w -= targets.pop().unwrap().3;
    }
    let mut s = Site {
        force,
        targets,
        rhs: Rhs::Const,
        konst: random_value(r, w),
        w,
    };
    s.rhs = match r.below(6) {
        0 => Rhs::Const,
        1 => Rhs::Src(upto(r, SRC_W - w)),
        _ => random_shape_rhs(r, d, &s).unwrap_or(Rhs::Src(upto(r, SRC_W - w))),
    };
    s
}

/// どちらのインスタンスでも、右辺のビットが対象のビットより前にある右辺 (輪ができない)。
fn random_shape_rhs(r: &mut Rng, d: &Design, s: &Site) -> Option<Rhs> {
    for _ in 0..12 {
        // 対象自身も選びやすくする。
        let j = if r.below(2) == 0 {
            s.targets[pick(r, s.targets.len())].0
        } else {
            pick(r, d.shapes.len())
        };
        let q = &d.shapes[j];
        if q.w < s.w || matches!(q.kind, Kind::Array | Kind::TwoState) {
            continue;
        }
        let rhs = Rhs::Shape(j, upto(r, q.w - s.w));
        let before = |inst| {
            d.direct(s, inst)
                .into_iter()
                .all(|(b, k)| d.rank(d.rhs_bit(rhs, inst, k).unwrap()) < d.rank(b))
        };
        if before(0) && before(1) {
            return Some(rhs);
        }
    }
    None
}

/// 手続きだけが書く変数。
fn procedural(d: &Design) -> Vec<usize> {
    (0..d.shapes.len())
        .filter(|&t| matches!(d.shapes[t].kind, Kind::Var | Kind::TwoState))
        .collect()
}

fn random_op(r: &mut Rng, d: &Design) -> Op {
    let vars = procedural(d);
    match r.below(12) {
        0 | 1 if !d.drivers.is_empty() => {
            let i = pick(r, d.drivers.len());
            Op::Drive(i, random_value(r, d.drivers[i]))
        }
        2 => {
            let w = 1 + upto(r, SRC_W - 1);
            Op::Src(upto(r, SRC_W - w), random_value(r, w))
        }
        3 | 4 if !vars.is_empty() => {
            let t = vars[pick(r, vars.len())];
            let fw = d.shapes[t].w;
            let w = 1 + upto(r, fw - 1);
            let mut v = random_value(r, w);
            if d.shapes[t].kind == Kind::TwoState {
                for x in &mut v {
                    *x = if *x == Logic::L1 {
                        Logic::L1
                    } else {
                        Logic::L0
                    };
                }
            }
            Op::Store(t, upto(r, fw - w), v, r.below(3) == 0)
        }
        5..=8 => Op::Do(pick(r, d.sites.len())),
        9 | 10 => Op::Undo(pick(r, d.sites.len())),
        _ => Op::Show(pick(r, d.shapes.len())),
    }
}

/// ステップごとの (実行するインスタンス, 文)。ステップの間は 1 刻み。
type Program = Vec<(usize, Vec<Op>)>;

fn random_program(r: &mut Rng, d: &Design) -> Program {
    let mut first: Vec<Op> = (0..d.drivers.len())
        .map(|i| Op::Drive(i, random_value(r, d.drivers[i])))
        .collect();
    first.push(Op::Src(0, random_value(r, SRC_W)));
    let second = vec![Op::Src(0, random_value(r, SRC_W))];
    let mut prog = vec![(0, first), (1, second)];
    for _ in 0..STEPS {
        let inst = pick(r, 2);
        let ops = (0..1 + r.below(6)).map(|_| random_op(r, d)).collect();
        prog.push((inst, ops));
    }
    prog
}

// ---------------------------------------------------------------------------------------------
// MIR
// ---------------------------------------------------------------------------------------------

fn shape_sig(b: &mut DesignB, s: &Shape) -> LocalSigId {
    let ty = VType::int(s.w, false, s.kind != Kind::TwoState);
    match s.kind {
        Kind::Net => b.sig_kind(SignalKind::Net, ty),
        Kind::Array => b.array(ty, vec![(0, 2)]),
        _ => b.sig(ty),
    }
}

/// 特殊化 1 の局所番号。
struct Locals {
    /// インスタンスの番号 (0・1)。
    id: LocalSigId,
    src: LocalSigId,
    drivers: Vec<LocalSigId>,
}

fn build(d: &mut Design, prog: &Program) -> MirDesign {
    let mut b = DesignB::new();
    // 特殊化 0: 実体と連続代入。
    let mut driver_vars = vec![];
    for s in &mut d.shapes {
        s.global = shape_sig(&mut b, s);
    }
    for s in &mut d.shapes {
        for (k, rg) in s.slots.iter_mut().zip(&s.ranges) {
            let ty = VType::int(rg.1, false, true);
            k.2 = b.sig_kind(SignalKind::DriverSlot, ty);
            driver_vars.push(b.sig(ty));
        }
    }
    let slots = d.shapes.iter().flat_map(|s| &s.slots);
    for (pi, &(_, drv, slot)) in slots.enumerate() {
        let src = driver_vars[drv];
        let sens = b.sens(&[(src.as_u32(), EdgeFilter::Any)]);
        let mut p = BodyB::new();
        let value = Operand::Sig(SigPlace::whole(src));
        p.store(BlockId::new(0), SigPlace::whole(slot), value);
        p.term(BlockId::new(0), Terminator::WaitStatic);
        b.proc(ProcKind::ContAssign { sens }, p);
        b.static_sens(src, pi as u32);
    }
    // 特殊化 1 (インスタンス 1・2 が共有)。2 は形だけ。
    let mut loc = None;
    for _ in 0..2 {
        b.new_spec();
        let (id, src) = (b.sig(L1), b.sig(VType::int(SRC_W, false, true)));
        for s in &mut d.shapes {
            s.local = shape_sig(&mut b, s);
        }
        let drivers = d
            .drivers
            .iter()
            .map(|&w| b.sig(VType::int(w, false, true)))
            .collect();
        loc = Some(Locals { id, src, drivers });
    }
    let loc = loc.unwrap();
    b.shared_specs = vec![(2, 1)];
    b.in_spec(1);
    let sites: Vec<OverrideSite> = (0..d.sites.len())
        .map(|i| build_site(&mut b, d, &loc, i))
        .collect();
    build_program(&mut b, d, &loc, prog);
    for k in [1, 2] {
        let sig = b.global_sig(k, loc.id);
        let value = b.consts.push_u64(L1, u64::from(k) - 1);
        b.extra_init.push(InitAction::Const {
            sig,
            elem: None,
            value,
        });
    }
    let (shapes, aliases) = (d.shapes.clone(), d.aliases.clone());
    b.post = Some(Box::new(move |m| {
        for inst in 0..2 {
            let st = m.insts[InstId::new(inst + 1)].slots.start as usize;
            let mut bind = |l: LocalSigId, g: LocalSigId| {
                let sig = SignalId::new(g.index());
                let off = m.signals[sig].storage.off;
                m.inst_slots[st + l.index()] = SlotEntry { sig, off };
            };
            for s in &shapes {
                bind(s.local, shapes[s.view[inst]].global);
            }
            for (&l, &g) in loc.drivers.iter().zip(&driver_vars) {
                bind(l, g);
            }
        }
        install_nets(m, &shapes, &aliases);
        m.specs[MirSpecId::new(1)].overrides = sites.into_iter().collect();
    }));
    b.build()
}

/// 右辺のオペランド。
fn rhs_operand(b: &mut DesignB, d: &Design, loc: &Locals, s: &Site) -> Operand {
    match s.rhs {
        Rhs::Const => b.cl(&lv(&text(&s.konst)), false),
        Rhs::Src(lo) => Operand::Sig(part(loc.src, lo, s.w)),
        Rhs::Shape(j, lo) => Operand::Sig(part(d.shapes[j].local, lo, s.w)),
    }
}

fn build_site(b: &mut DesignB, d: &Design, loc: &Locals, i: usize) -> OverrideSite {
    let s = &d.sites[i];
    let site = OverrideSiteId::new(i);
    let kind = if s.force {
        OverrideKind::Force
    } else {
        OverrideKind::Assign
    };
    let mut args = vec![];
    let mut targets = vec![];
    for &(t, e, lo, width) in &s.targets {
        let q = &d.shapes[t];
        let elem = (q.kind == Kind::Array).then(|| {
            args.push(b.c(I32, e as u64));
            ArgRange::new(args.len() as u32 - 1, 1)
        });
        let bits = if (lo, width) == (0, q.w) {
            BitSel::All
        } else {
            BitSel::Const { lo, width }
        };
        targets.push(SigPlace {
            slot: q.local,
            sel: Sel { elem, bits },
        });
    }
    let src = rhs_operand(b, d, loc, s);
    let follow = if let Operand::Sig(p) = src {
        let sens = b.sens(&[(p.slot.as_u32(), EdgeFilter::Any)]);
        let mut p = BodyB::new();
        let (wait, run) = (BlockId::new(0), p.block());
        p.term(wait, Terminator::WaitEvent { sens, resume: run });
        p.push(run, Inst::OverrideWrite { site, src });
        p.term(run, Terminator::Jump(wait));
        Some((b.proc(ProcKind::Override { site }, p), sens))
    } else {
        None
    };
    let file = SourceMap::new().add_file(FileOrigin::Virtual { name: "t.v".into() }, vec![]);
    OverrideSite {
        kind,
        targets,
        args,
        body: follow.map(|f| f.0),
        sens: follow.map(|f| f.1),
        span: Span::new(file, 0, 0),
    }
}

/// 2 つのインスタンスが同じ `initial` を実行し、各ステップの文は片方だけが実行する。
fn build_program(b: &mut DesignB, d: &Design, loc: &Locals, prog: &Program) {
    let mut p = BodyB::new();
    let mut cur = BlockId::new(0);
    let one = b.c(I32, 1);
    for (inst, ops) in prog {
        let (run, join, next) = (p.block(), p.block(), p.block());
        let (then_, else_) = if *inst == 1 { (run, join) } else { (join, run) };
        p.term(
            cur,
            Terminator::Branch {
                cond: Operand::Sig(SigPlace::whole(loc.id)),
                then_,
                else_,
                unknown: None,
            },
        );
        for op in ops {
            build_op(b, &mut p, run, d, loc, op);
        }
        p.term(run, Terminator::Jump(join));
        p.term(
            join,
            Terminator::Delay {
                amount: one,
                resume: next,
            },
        );
        cur = next;
    }
    b.initial(p);
}

fn build_op(b: &mut DesignB, p: &mut BodyB, run: BlockId, d: &Design, loc: &Locals, op: &Op) {
    match op {
        Op::Drive(i, v) => {
            let c = b.cl(&lv(&text(v)), false);
            p.store(run, SigPlace::whole(loc.drivers[*i]), c);
        }
        Op::Src(lo, v) => {
            let c = b.cl(&lv(&text(v)), false);
            p.store(run, part(loc.src, *lo, v.len() as u32), c);
        }
        Op::Store(t, lo, v, nba) => {
            let src = if d.shapes[*t].kind == Kind::TwoState {
                b.cb(&bv(&text(v)), false)
            } else {
                b.cl(&lv(&text(v)), false)
            };
            let dst = part(d.shapes[*t].local, *lo, v.len() as u32);
            if *nba {
                let delay = None;
                p.push(run, Inst::ScheduleNba { dst, src, delay });
            } else {
                p.store(run, dst, src);
            }
        }
        Op::Do(i) => {
            let site = OverrideSiteId::new(*i);
            let src = rhs_operand(b, d, loc, &d.sites[*i]);
            p.push(
                run,
                if d.sites[*i].force {
                    Inst::Force { site, src }
                } else {
                    Inst::ProcAssign { site, src }
                },
            );
        }
        Op::Undo(i) => {
            let site = OverrideSiteId::new(*i);
            p.push(
                run,
                if d.sites[*i].force {
                    Inst::Release { site }
                } else {
                    Inst::Deassign { site }
                },
            );
        }
        Op::Show(t) => {
            let s = &d.shapes[*t];
            for e in 0..s.elems {
                let f = b.format(&[FmtArg::Literal(b"%b"), FmtArg::Value], FmtRadix::Dec);
                let fmt = p.str_arg(b"%b");
                let sel = if s.kind == Kind::Array {
                    let i = b.c(I32, e as u64);
                    p.elem_sel(&[i], BitSel::All)
                } else {
                    Sel::WHOLE
                };
                let v = SysArg::Val(Operand::Sig(SigPlace { slot: s.local, sel }));
                p.sys_task(run, SysTaskId::Display, Some(f), &[fmt, v]);
            }
        }
    }
}

/// `NetTable` を組む: 別名の範囲は 2 つのメンバを持つ単位、残りは信号ごとの単位 (広いものは途中でも分ける)。
fn install_nets(m: &mut MirDesign, shapes: &[Shape], aliases: &[Alias]) {
    /// 単位のメンバ 1 つ: (信号, 要素, 先頭のビット)。
    type Member = (usize, usize, u32);
    let mut units: Vec<(Vec<Member>, u32)> = aliases
        .iter()
        .map(|&(a, b, n)| (vec![(a.0, 0, a.1), (b.0, 0, b.1)], n))
        .collect();
    for (t, s) in shapes.iter().enumerate() {
        if s.slots.is_empty() {
            continue;
        }
        let mut taken: Vec<(u32, u32)> = vec![];
        for &(a, b, n) in aliases {
            taken.extend([a, b].iter().filter(|x| x.0 == t).map(|x| (x.1, x.1 + n)));
        }
        let mut cuts = BTreeSet::from([0, s.w]);
        if s.w > 4 {
            cuts.insert(3);
        }
        cuts.extend(taken.iter().flat_map(|x| [x.0, x.1]));
        let cuts: Vec<u32> = cuts.into_iter().collect();
        for c in cuts.windows(2) {
            if !taken.iter().any(|x| x.0 <= c[0] && c[0] < x.1) {
                units.extend((0..s.elems).map(|e| (vec![(t, e, c[0])], c[1] - c[0])));
            }
        }
    }
    let span = m.signals[SignalId::new(0)].span;
    let gsig = |t: usize| SignalId::new(shapes[t].global.index());
    let elem = |t: usize, e: usize| (shapes[t].kind == Kind::Array).then_some(e as u64);
    let mut n = NetTable::default();
    for (t, s) in shapes.iter().enumerate() {
        for (&(e, _, slot), rg) in s.slots.iter().zip(&s.ranges) {
            let sig = SignalId::new(slot.index());
            m.signals[sig].store = StoreKind::DriverSlot(DrvSlotId::new(n.slots.len()));
            n.slots.push(DriverSlot {
                sig,
                target: gsig(t),
                elem: elem(t, e),
                bit_lo: rg.0,
                format: SlotFormat::Value4,
                strength: DriveStrength::STRONG,
                strength_off: None,
                driver: None,
                constant: None,
            });
        }
    }
    let mut segs: Vec<Vec<SigSeg>> = vec![vec![]; shapes.len()];
    for (u, (members, width)) in units.into_iter().enumerate() {
        let (m0, t0) = (n.members.len() as u32, n.taps.len() as u32);
        let mut taps = vec![];
        for (t, e, lo) in members {
            n.members.push(UnitMember {
                sig: gsig(t),
                elem: elem(t, e),
                bit_lo: lo,
            });
            segs[t].push(SigSeg {
                unit: UnitId::new(u),
                elem: elem(t, e),
                sig_bit_lo: lo,
                unit_bit_lo: 0,
                width,
            });
            let mine = |k: &DriverSlot| k.target == gsig(t) && k.elem == elem(t, e);
            let slots = n.slots.iter_enumerated().filter(|(_, k)| mine(k));
            taps.extend(slots.filter_map(|(k, sl)| {
                let sw = m.signals[sl.sig].ty.width().unwrap();
                let (a, b) = (lo.max(sl.bit_lo), (lo + width).min(sl.bit_lo + sw));
                (a < b).then(|| (k, a - sl.bit_lo, a - lo, b - a))
            }));
        }
        taps.sort_unstable();
        n.taps.extend(
            taps.into_iter()
                .map(|(slot, slot_bit_lo, unit_bit_lo, width)| UnitTap {
                    slot,
                    slot_bit_lo,
                    unit_bit_lo,
                    width,
                }),
        );
        n.units.push(NetUnit {
            kind: ResKind::Wire,
            mode: ResMode::Res4 {
                s: Strength::Strong,
            },
            width,
            members: m0..n.members.len() as u32,
            taps: t0..n.taps.len() as u32,
            strength_off: None,
            delay: None,
            decay: None,
            comp: None,
            span,
        });
    }
    for (t, mut sg) in segs.into_iter().enumerate() {
        let info = &mut m.signals[gsig(t)];
        info.store = StoreKind::Overridable;
        if shapes[t].kind == Kind::Array {
            info.kind = SignalKind::Net;
        }
        if !sg.is_empty() {
            sg.sort_by_key(|g| (g.elem, g.sig_bit_lo));
            let s0 = n.sig_segs.len() as u32;
            n.sig_segs.extend(sg);
            info.net = Some(NetSigInfo {
                kind: NetKind::Wire,
                segs: s0..n.sig_segs.len() as u32,
            });
        }
    }
    // 配列の局所番号の形 (特殊化 1・2 の、使わない実体)。
    for s in shapes.iter().filter(|s| s.kind == Kind::Array) {
        for spec in 1..3 {
            let st = m.insts[InstId::new(spec)].slots.start as usize;
            let sig = m.inst_slots[st + s.local.index()].sig;
            m.signals[sig].kind = SignalKind::Net;
        }
    }
    m.nets = n;
}

// ---------------------------------------------------------------------------------------------
// 照合
// ---------------------------------------------------------------------------------------------

/// 実体の値 `[要素][ビット]`。
fn read(sim: &Simulation<Interp>, s: &Shape) -> Vec<Vec<Logic>> {
    let info = &sim.design().signals[SignalId::new(s.global.index())];
    let nw = s.w.div_ceil(64) as usize;
    (0..s.elems)
        .map(|e| {
            let off = match &info.storage.array {
                Some(a) => a.elem_offset_linear(info.storage.off, e as u64).unwrap(),
                None => info.storage.off,
            };
            let w = sim.arena().slice(off, info.ty.storage_words());
            let bit = |p: usize, i: usize| w[p + i / 64] >> (i % 64) & 1;
            (0..s.w as usize)
                .map(|i| {
                    let b = if s.kind == Kind::TwoState {
                        0
                    } else {
                        bit(nw, i)
                    };
                    [Logic::L0, Logic::L1, Logic::Z, Logic::X][(bit(0, i) | b << 1) as usize]
                })
                .collect()
        })
        .collect()
}

/// 作った設計が見たい場合を含んでいるかの数。
#[derive(Default, Debug)]
struct Stats {
    overrides: usize,
    /// 別名に広がった `force`。
    aliased: usize,
    /// 片方のインスタンスだけで別名に広がる位置の `force`。
    mixed: usize,
    /// 右辺が自分の対象を読む `force`。
    overlapping: usize,
}

impl Stats {
    fn count(&mut self, d: &Design, site: usize, inst: usize) {
        self.overrides += 1;
        let s = &d.sites[site];
        if !s.force {
            return;
        }
        let aliased = [0, 1].map(|i| {
            let direct: BTreeSet<Bit> = d.direct(s, i).into_iter().map(|x| x.0).collect();
            d.bits(s, i).len() > direct.len()
        });
        self.aliased += usize::from(aliased[inst]);
        self.mixed += usize::from(aliased[0] != aliased[1]);
        let bits = d.bits(s, inst);
        let own = |k| {
            d.rhs_bit(s.rhs, inst, k)
                .is_some_and(|b| bits.contains_key(&b))
        };
        self.overlapping += usize::from((0..s.w).any(own));
    }
}

fn check(seed: u64, stats: &mut Stats) {
    let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    for _ in 0..5 {
        r.next();
    }
    let mut d = random_shapes(&mut r);
    for _ in 0..6 + r.below(8) {
        let s = random_site(&mut r, &d);
        d.sites.push(s);
    }
    let prog = random_program(&mut r, &d);
    let mir = Arc::new(build(&mut d, &prog));
    for order in [
        SchedOrder::Fifo,
        SchedOrder::Reverse,
        SchedOrder::Shuffle { seed },
    ] {
        let mk = |out: &MemorySink| {
            let opts = SimOptions {
                sched_order: order,
                ..SimOptions::default()
            };
            Simulation::new(mir.clone(), Interp::new(), opts, Box::new(out.clone()))
        };
        let mut out = MemorySink::new();
        let mut sim = mk(&out);
        let mut seen = 0;
        let mut model = Model::new(&d);
        let snapshot_at = pick(&mut r, prog.len());
        for (i, (inst, ops)) in prog.iter().enumerate() {
            let mut shows = vec![];
            for op in ops {
                model.exec(*inst, op);
                match op {
                    Op::Show(t) => {
                        shows.extend(model.v[d.shapes[*t].view[*inst]].iter().map(|v| text(v)))
                    }
                    Op::Do(s) => stats.count(&d, *s, *inst),
                    _ => {}
                }
            }
            model.settle();
            for (t, lo, v) in std::mem::take(&mut model.nba) {
                for (b, x) in (lo..).zip(v) {
                    model.store((t, 0, b), x);
                }
            }
            model.settle();

            let res = sim.run_until(i as u64);
            let what = || {
                format!(
                    "seed {seed} step {i} {order} inst {inst}\nops {ops:?}\nshapes {:?}\naliases \
                     {:?}\nsites {:#?}",
                    d.shapes, d.aliases, d.sites
                )
            };
            assert!(
                !matches!(res.reason, ExitReason::Error(_)),
                "{:?} {}",
                res.reason,
                what()
            );
            let all = out.stdout_string();
            let got: Vec<&str> = all[seen..].lines().collect();
            assert_eq!(got, shows, "{}", what());
            seen = all.len();
            for (t, s) in d.shapes.iter().enumerate() {
                let f = |v: &[Vec<Logic>]| v.iter().map(|v| text(v)).collect::<Vec<_>>();
                assert_eq!(f(&read(&sim, s)), f(&model.v[t]), "signal {t} {}", what());
            }
            let sched = sim.sched();
            let detached = (0..sched.thread_slots())
                .filter_map(|k| sched.thread(ThreadId::new(k)))
                .filter(|t| t.detached)
                .count();
            assert_eq!(detached, model.followers(), "followers {}", what());
            if i == snapshot_at {
                let snap = sim.snapshot();
                out = MemorySink::new();
                sim = mk(&out);
                sim.restore(&snap);
                seen = 0;
            }
        }
    }
}

fn run(seeds: std::ops::Range<u64>) {
    let mut stats = Stats::default();
    for seed in seeds {
        check(seed, &mut stats);
    }
    println!("{stats:?}");
    assert!(stats.aliased > 0 && stats.mixed > 0 && stats.overlapping > 0);
}

#[test]
fn random_overrides() {
    run(0..200);
}

#[test]
#[ignore = "long: 20k designs; run with --release"]
fn random_overrides_long() {
    run(1_000..21_000);
}
