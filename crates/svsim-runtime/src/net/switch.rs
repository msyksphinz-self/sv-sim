//! スイッチ網の解法 (IEEE 1800-2023 §28.8、§28.13、§28.14、§6.6.4 (記憶)、`docs/milestones/M2/plan.md` §4.9。
//! M2-T11b)。
//!
//! # 値の定義 (plan §4.9.1、§4.9.2)
//! 「負けた値は通らない。引き分けは両方通る」。節点の強さは、自分の駆動と、隣から減衰して来る強さの最大で、その
//! 強さで来た側 (0/1) だけが節点の値になり、隣へ進む。`wire` 系では両方の側が進み、`wand` は 0、`wor` は 1 だけ。
//! 曖昧さ (駆動の範囲、制御 x/z、値 x の上書き) は、全部の選び方の値を含む最小の範囲で表す。駆動されていない
//! 節点の間では、同じ規則で `trireg` の電荷を分け合う。
//!
//! # 計算法 (plan §4.9.3)
//! 範囲の下端と上端を 1 回ずつ、強さの大きい順に求める (`Levels::run`)。下端の計算では 0 が制御 x/z のスイッチを
//! 通り、1 は通らない (上端は逆)。制御 x/z のスイッチの数によらず正確 (証明は plan)。
//!
//! 例外は `wand`/`wor` の節点と制御 x/z のスイッチが同じ部分にあるときで、オン/オフの組を総当たりする
//! (作業量が `ENUMERATION_LIMIT` まで)。超えたら上の 2 回で解く: 範囲は正しい範囲を必ず含み、4 値は正しい値か x。
//! その網で最初に超えたときに注記 `RT0020` を出す。
//!
//! # 順序 (plan §4.9.5)
//! 網を、オフでないスイッチでつながった部分に分け、**制御を読み直しながら**節点の番号順に 1 つずつ解いて書く
//! (`solve`)。全節点を古い制御で一度に解くと、互いに制御し合う節点 (たすき掛けのインバータ) が同時に反転し続ける。
//! 書いた節点が制御するスイッチの周りは、同じ `solve` の中で解き直す (延べ作業量の上限まで。残りは、制御の変化で
//! もう一度入った `ActiveItem::Comp` が解く)。
//!
//! # 決定性
//! 部分の値は定義だけで決まり、節点・スイッチの並びに依らない。部分を解く順と書く順は節点の番号順。
//!
//! # 費用
//! 部分 1 つが O(節点 + 辺) (電荷があれば解き直しを含めて数倍)。`wor` (上端では `wand`) のある部分では、同じ強さの
//! 0 と 1 の届く範囲を交互に求め直す分が掛かる (最悪で節点の数に比例した回数、ふつうは 2〜3 回)。
//! `ENUMERATION_LIMIT` の作業量の見積もりはこの回数を含まない。

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use svsim_common::diag::Severity;
use svsim_logic::Logic;
use svsim_logic::strength::{
    DriveStrength, SVal, Strength, WiredKind, reduce_nonresistive, reduce_resistive,
};
use svsim_mir::{CompId, CompNode, MirDesign, ResKind, SwitchKind, SwitchTerm, UnitId};

use super::resolve::{
    How, charge_of, own_strength, publish_strength, settle_ambiguous, trireg_value,
};
use super::{delay, plane_get, plane_words, read_bits, read_logic, segs_overlapping};
use crate::codes;
use crate::ctx::{CtxMode, RtCtx, RuntimeError};
use crate::output::RtDiag;
use crate::r#override::forced_unit_bits;

/// `wand`/`wor` の部分で、制御 x/z のスイッチの組を総当たりする作業量 (`2^k × (節点 + 2 × 辺)`) の上限
/// (plan §4.9.3)。
const ENUMERATION_LIMIT: u64 = 65_536;
/// 総当たりする制御 x/z のスイッチの数の上限。
const MAX_ENUMERATED: usize = 16;
/// 総当たりの作業量を、網を解く作業量 (節点 + 辺の延べ数) に足すときの割り算。総当たりは部分を組み直さないので、
/// 1 単位の時間がふつうの約 1/10 (実測)。割らずに足すと、時間の掛かっていない、発振しない網まで再実行の上限
/// (`RT0002`) に早く達する。
const ENUMERATION_DISCOUNT: u64 = 8;

// ---------------------------------------------------------------------------------------------
// 設計から決まる表
// ---------------------------------------------------------------------------------------------

/// 節点から出る辺 (スイッチと、その反対の端子)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Link {
    /// スイッチの番号 ([`svsim_mir::NetTable::switches`])。
    switch: u32,
    to: Far,
}

/// 辺の先。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Far {
    /// 網の中の節点の番号。
    Node(u32),
    /// 電源 (真 = `Su1`)。
    Rail(bool),
}

/// 起動時に MIR から作る網の表 (状態ではないので、中身は変わらない)。添字は
/// [`svsim_mir::NetTable::comp_nodes`] の番号。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct SwitchTables {
    /// 節点 `g` の辺は `links[link_starts[g]..link_starts[g + 1]]` (自己ループは入れない)。
    link_starts: Vec<u32>,
    links: Vec<Link>,
    /// 節点 `g` の 4 値が制御する同じ網のスイッチは `controls[control_starts[g]..control_starts[g + 1]]`。
    control_starts: Vec<u32>,
    controls: Vec<u32>,
}

/// (鍵, 値) の列から CSR を作る (鍵の中の順は列の順)。
fn csr<V: Copy>(keys: usize, items: &[(u32, V)]) -> (Vec<u32>, Vec<V>) {
    let mut starts = vec![0u32; keys + 1];
    for (k, _) in items {
        starts[*k as usize + 1] += 1;
    }
    for i in 0..keys {
        starts[i + 1] += starts[i];
    }
    let mut sorted: Vec<&(u32, V)> = items.iter().collect();
    sorted.sort_by_key(|i| i.0);
    (starts, sorted.into_iter().map(|i| i.1).collect())
}

impl SwitchTables {
    pub(crate) fn new(design: &MirDesign) -> Self {
        let nets = &design.nets;
        if nets.comps.is_empty() {
            return Self::default();
        }
        let (mut links, mut controls) = (Vec::new(), Vec::new());
        for (c, comp) in nets.comps.iter_enumerated() {
            let base = comp.nodes.start;
            let nodes = nets.comp_nodes_of(c);
            for (switch, s) in (comp.switches.start..).zip(nets.comp_switches(c)) {
                let far = |t| match t {
                    SwitchTerm::Node(i) => Far::Node(i),
                    SwitchTerm::Rail { unit, .. } => {
                        Far::Rail(nets.units[unit].kind == ResKind::Supply1)
                    }
                };
                for (from, to) in [(s.a, s.b), (s.b, s.a)] {
                    if let SwitchTerm::Node(i) = from
                        && from != to
                    {
                        let to = far(to);
                        links.push((base + i, Link { switch, to }));
                    }
                }
                // 制御がこの網の節点か。
                let Some(ctl) = s.ctl else { continue };
                for g in segs_overlapping(design, ctl.sig, ctl.elem, ctl.bit, 1) {
                    if nets.units[g.unit].comp == Some(c) {
                        let node = CompNode {
                            unit: g.unit,
                            bit: g.unit_bit_lo + (ctl.bit - g.sig_bit_lo),
                        };
                        if let Ok(i) = nodes.binary_search(&node) {
                            controls.push((base + i as u32, switch));
                        }
                    }
                }
            }
        }
        let n = nets.comp_nodes.len();
        let (link_starts, links) = csr(n, &links);
        let (control_starts, controls) = csr(n, &controls);
        SwitchTables {
            link_starts,
            links,
            control_starts,
            controls,
        }
    }

    fn links(&self, g: u32) -> &[Link] {
        let g = g as usize;
        &self.links[self.link_starts[g] as usize..self.link_starts[g + 1] as usize]
    }

    fn controls(&self, g: u32) -> &[u32] {
        let g = g as usize;
        &self.controls[self.control_starts[g] as usize..self.control_starts[g + 1] as usize]
    }
}

// ---------------------------------------------------------------------------------------------
// 部分 1 つの計算 (plan §4.9.1〜§4.9.3)
// ---------------------------------------------------------------------------------------------

/// 辺の条件: 常にオン。それ以外は制御 x/z のスイッチの番号 (部分の中)。
const ALWAYS: u8 = u8::MAX;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Edge {
    to: u32,
    resistive: bool,
    gate: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct RailEdge {
    node: u32,
    one: bool,
    resistive: bool,
    gate: u8,
}

/// 節点の入力。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Node {
    kind: WiredKind,
    /// 自分の駆動 (電荷は入れない)。
    own: SVal,
    /// 上書きの値 (強度 strong、z は HiZ)。
    forced: Option<SVal>,
    /// trireg の容量。
    capacity: Option<Strength>,
    /// 電荷の 4 値 (0/1/x)。
    charge: Logic,
    /// 減衰 0 (保持に入ると同時に x。電荷は常に x)。
    fades: bool,
}

/// 節点の解。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Solved {
    value: SVal,
    /// 保持の状態 (どの世界でも駆動されていない。上書き中は偽)。
    held: bool,
}

/// オフでないスイッチでつながった節点の集まりと、その計算の作業領域。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Part {
    nodes: Vec<Node>,
    /// 節点 `i` の辺は `edges[first[i]..first[i + 1]]`。
    first: Vec<u32>,
    edges: Vec<Edge>,
    rails: Vec<RailEdge>,
    /// 制御 x/z のスイッチ ([`MAX_ENUMERATED`] + 1 個まで)。位置が辺の `gate`。
    unknown: Vec<u32>,
    /// 最後の [`Part::solve`] が総当たりで余分に使った作業量 (しなければ 0。[`ENUMERATION_DISCOUNT`] で割る前)。
    enumerated: u64,
    solved: Vec<Solved>,
    // 作業領域
    lv: Levels,
    /// 駆動だけの値。
    drive: Vec<(i8, i8)>,
    /// 駆動されていない世界の電荷の値。
    shared: Vec<Option<(i8, i8)>>,
}

/// 尺度の位置 (HiZ = 0、0 側が負)。
fn ends(v: SVal) -> (i8, i8) {
    let z = SVal::HIZ.lo() as i8;
    (v.lo() as i8 - z, v.hi() as i8 - z)
}

/// [`ends`] の逆。
fn sval((lo, hi): (i8, i8)) -> SVal {
    let z = SVal::HIZ.lo() as i8;
    SVal::new((lo + z) as u8, (hi + z) as u8)
}

fn hull(a: (i8, i8), b: (i8, i8)) -> (i8, i8) {
    (a.0.min(b.0), a.1.max(b.1))
}

/// スイッチを 1 つ通った後の強さ (`[抵抗の有無][強さ]`。§28.13、§28.14 Table 28-8)。
const REDUCE: [[u8; 8]; 2] = {
    let mut t = [[0; 8]; 2];
    let mut s = 1;
    while s < 8 {
        let v = SVal::new(7 + s as u8, 7 + s as u8);
        t[0][s] = reduce_nonresistive(v).hi_strength().to_u8();
        t[1][s] = reduce_resistive(v).hi_strength().to_u8();
        s += 1;
    }
    t
};

/// 辺が通れるか。`on` が総当たりの組なら確定。`None` なら制御 x/z のスイッチは `weak` のときだけ通れる。
fn passes(gate: u8, on: Option<u32>, weak: bool) -> bool {
    gate == ALWAYS || on.map_or(weak, |on| on >> gate & 1 == 1)
}

/// 値が決まった (か、計算に入れない) 節点。
const DONE: u8 = 1;
/// 今の強さで 0 が届いた。
const ZERO: u8 = 2;
/// 今の強さで 1 が届いた。
const ONE: u8 = 4;

/// 片方の端の計算 ([`Levels::run`])。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Levels {
    /// 求めた端の位置。
    val: Vec<i8>,
    flags: Vec<u8>,
    /// 強さごとの、0 / 1 が来る節点。
    zeros: [Vec<u32>; 8],
    ones: [Vec<u32>; 8],
    /// 今の強さで 0 / 1 が届いた節点。
    zero_list: Vec<u32>,
    one_list: Vec<u32>,
    /// 必ず駆動されている節点。
    sure: Vec<bool>,
    stack: Vec<u32>,
}

/// 電荷の網を解くか、駆動の網を解くか。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Drive,
    /// [`Levels::sure`] の節点と上書きの節点を除いた網で、電荷を源にする。
    Charge,
}

/// 網の形 (部分の入力)。
#[derive(Clone, Copy)]
struct Shape<'a> {
    nodes: &'a [Node],
    first: &'a [u32],
    edges: &'a [Edge],
    rails: &'a [RailEdge],
}

impl Shape<'_> {
    fn edges(&self, n: u32) -> &[Edge] {
        &self.edges[self.first[n as usize] as usize..self.first[n as usize + 1] as usize]
    }
}

impl Levels {
    /// 強さ `s` のまま、`seeds` から届く未確定の節点を `list` に集めて `flag` を付ける。`stops` が真の節点には
    /// 届くが、その先へは進まない。
    #[allow(clippy::too_many_arguments)]
    fn close(
        g: &Shape<'_>,
        flags: &mut [u8],
        list: &mut Vec<u32>,
        seeds: &[u32],
        s: usize,
        flag: u8,
        (on, weak): (Option<u32>, bool),
        stops: impl Fn(u32, u8) -> bool,
    ) {
        list.clear();
        for &n in seeds {
            if flags[n as usize] & (DONE | flag) == 0 {
                flags[n as usize] |= flag;
                list.push(n);
            }
        }
        let mut at = 0;
        while let Some(&n) = list.get(at) {
            at += 1;
            if stops(n, flags[n as usize]) {
                continue;
            }
            for e in g.edges(n) {
                if usize::from(REDUCE[usize::from(e.resistive)][s]) == s
                    && flags[e.to as usize] & (DONE | flag) == 0
                    && passes(e.gate, on, weak)
                {
                    flags[e.to as usize] |= flag;
                    list.push(e.to);
                }
            }
        }
    }

    /// 全節点の範囲の下端 (`upper` なら上端) を `val` に求める (plan §4.9.3)。
    ///
    /// 上端は、0 と 1、`wand` と `wor` を入れ替えた下端の計算で、値の符号を戻したもの。
    fn run(&mut self, g: &Shape<'_>, stage: Stage, upper: bool, on: Option<u32>) {
        let n = g.nodes.len();
        self.val.clear();
        self.val.resize(n, 0);
        self.flags.clear();
        self.flags.resize(n, 0);
        let end = |v: SVal| if upper { -ends(v).1 } else { ends(v).0 };
        let is = |n: u32, k| g.nodes[n as usize].kind == k;
        let (keeps_zero, keeps_one) = if upper {
            (WiredKind::Wor, WiredKind::Wand)
        } else {
            (WiredKind::Wand, WiredKind::Wor)
        };

        // 値の決まっている節点。
        for (i, node) in g.nodes.iter().enumerate() {
            let out = match stage {
                Stage::Drive => node.forced.is_some(),
                Stage::Charge => node.forced.is_some() || self.sure[i],
            };
            if out {
                self.flags[i] = DONE;
            }
        }
        // 源を強さごとに分ける。
        for (i, node) in (0..).zip(g.nodes) {
            let v = match (stage, node.forced) {
                (Stage::Drive, Some(v)) => {
                    let v = end(v);
                    self.val[i as usize] = v;
                    self.offer(g, i, v, on, |_, _| true);
                    continue;
                }
                (Stage::Drive, None) => end(node.own),
                (Stage::Charge, _) if self.flags[i as usize] & DONE != 0 => 0,
                (Stage::Charge, _) => match node.capacity {
                    Some(c) => end(charge_of(node.charge, c)),
                    None => 0,
                },
            };
            self.push(i, v);
        }
        if stage == Stage::Drive {
            for r in g.rails {
                let s = REDUCE[usize::from(r.resistive)][7] as i8;
                let v = if r.one != upper { s } else { -s };
                if passes(r.gate, on, v < 0) {
                    self.push(r.node, v);
                }
            }
        }

        for s in (1..8usize).rev() {
            if self.zeros[s].is_empty() && self.ones[s].is_empty() {
                continue;
            }
            let zeros = std::mem::take(&mut self.zeros[s]);
            let ones = std::mem::take(&mut self.ones[s]);
            let Levels {
                flags,
                zero_list,
                one_list,
                ..
            } = self;
            // 0 が最も広い解: 1 が届いていないとみなして始め、交互に求め直す。1 の範囲は広がるだけ。
            one_list.clear();
            let (mut before, mut rounds) = (usize::MAX, 0);
            loop {
                for &n in &*zero_list {
                    flags[n as usize] &= !ZERO;
                }
                Self::close(g, flags, zero_list, &zeros, s, ZERO, (on, true), |n, f| {
                    f & ONE != 0 && is(n, keeps_one)
                });
                for &n in &*one_list {
                    flags[n as usize] &= !ONE;
                }
                Self::close(g, flags, one_list, &ones, s, ONE, (on, false), |n, f| {
                    f & ZERO != 0 && is(n, keeps_zero)
                });
                rounds += 1;
                debug_assert!(rounds <= n + 2, "0/1 sides do not settle");
                if one_list.len() == before || !one_list.iter().any(|&n| is(n, keeps_one)) {
                    break;
                }
                before = one_list.len();
            }
            for list in [&*zero_list, &*one_list] {
                for &n in list {
                    flags[n as usize] |= DONE;
                }
            }
            // 引き分け (wire) の節点からは両方の側を配る。
            let (zero_list, one_list) = (
                std::mem::take(&mut self.zero_list),
                std::mem::take(&mut self.one_list),
            );
            let s8 = s as i8;
            let weaker = |r: u8, s: i8| (r as i8) < s;
            for &n in &one_list {
                if self.flags[n as usize] & ZERO == 0 || !is(n, keeps_zero) {
                    self.val[n as usize] = s8;
                    self.offer(g, n, s8, on, weaker);
                }
            }
            for &n in &zero_list {
                if self.flags[n as usize] & ONE == 0 || !is(n, keeps_one) {
                    self.val[n as usize] = -s8;
                    self.offer(g, n, -s8, on, weaker);
                }
            }
            for (slot, mut v) in [
                (&mut self.zeros[s], zeros),
                (&mut self.ones[s], ones),
                (&mut self.zero_list, zero_list),
                (&mut self.one_list, one_list),
            ] {
                v.clear();
                *slot = v;
            }
        }
        if upper {
            for v in &mut self.val {
                *v = -*v;
            }
        }
    }

    /// 節点 `n` に位置 `v` の値が来る (0 なら何もしない)。
    fn push(&mut self, n: u32, v: i8) {
        match v {
            0 => {}
            v if v < 0 => self.zeros[usize::from(v.unsigned_abs())].push(n),
            v => self.ones[usize::from(v.unsigned_abs())].push(n),
        }
    }

    /// 節点 `n` の値 `v` を、減衰後の強さ `r` で `wanted(r, |v|)` の隣に配る。
    fn offer(
        &mut self,
        g: &Shape<'_>,
        n: u32,
        v: i8,
        on: Option<u32>,
        wanted: impl Fn(u8, i8) -> bool,
    ) {
        if v == 0 {
            return;
        }
        for e in g.edges(n) {
            let r = REDUCE[usize::from(e.resistive)][usize::from(v.unsigned_abs())];
            if self.flags[e.to as usize] & DONE == 0
                && wanted(r, v.abs())
                && passes(e.gate, on, v < 0)
            {
                self.push(e.to, r as i8 * v.signum());
            }
        }
    }

    /// 必ず駆動されている節点を `sure` に求める: HiZ を含まない `own`、値が z でない上書き、電源から、オンのスイッチで
    /// 届く節点。上書きの節点は通り抜けない。
    fn find_sure(&mut self, g: &Shape<'_>, on: Option<u32>) {
        self.sure.clear();
        self.sure.resize(g.nodes.len(), false);
        self.stack.clear();
        let Levels { sure, stack, .. } = self;
        let mut reach = |n: u32, stack: &mut Vec<u32>| {
            if !sure[n as usize] && g.nodes[n as usize].forced.is_none() {
                sure[n as usize] = true;
                stack.push(n);
            }
        };
        for (i, node) in (0..).zip(g.nodes) {
            match node.forced {
                Some(SVal::HIZ) => {}
                Some(_) => {
                    for e in g.edges(i) {
                        if passes(e.gate, on, false) {
                            reach(e.to, stack);
                        }
                    }
                }
                None => {
                    let (lo, hi) = ends(node.own);
                    if lo > 0 || hi < 0 {
                        reach(i, stack);
                    }
                }
            }
        }
        for r in g.rails {
            if passes(r.gate, on, false) {
                reach(r.node, stack);
            }
        }
        while let Some(n) = stack.pop() {
            for e in g.edges(n) {
                if passes(e.gate, on, false) {
                    reach(e.to, stack);
                }
            }
        }
    }
}

impl Part {
    fn clear(&mut self) {
        self.nodes.clear();
        self.first.clear();
        self.first.push(0);
        self.edges.clear();
        self.rails.clear();
        self.unknown.clear();
    }

    /// 制御 x/z のスイッチ `switch` の条件の番号。[`MAX_ENUMERATED`] 個を超えたスイッチは区別しない
    /// (総当たりしないので使わない)。
    fn gate(&mut self, switch: u32) -> u8 {
        let known = self.unknown.iter().position(|&s| s == switch);
        known.unwrap_or_else(|| {
            if self.unknown.len() <= MAX_ENUMERATED {
                self.unknown.push(switch);
            }
            self.unknown.len() - 1
        }) as u8
    }

    /// 解いて `solved` に置く。総当たりの作業量が `limit` を超えたために、広めの範囲で済ませたら真。
    fn solve(&mut self, limit: u64) -> bool {
        let Part {
            nodes,
            first,
            edges,
            rails,
            unknown,
            enumerated,
            solved,
            lv,
            drive,
            shared,
        } = self;
        let n = nodes.len();
        let mut wide = false;
        *enumerated = 0;
        // 総当たりする組の数 (しなければ `None`)。
        let mut sets = None;
        if !unknown.is_empty()
            && nodes
                .iter()
                .any(|n| n.kind != WiredKind::Wire && n.forced.is_none())
        {
            // `edges` は節点どうしの辺を両向きで持つ。
            let size = (n + edges.len() + 2 * rails.len()) as u64;
            if unknown.len() <= MAX_ENUMERATED && size << unknown.len() <= limit {
                sets = Some(1u32 << unknown.len());
                *enumerated = (size << unknown.len()) - size;
            } else {
                wide = true;
            }
        }
        let picks = || (0..sets.unwrap_or(1)).map(|i| sets.map(|_| i));

        let empty = (i8::MAX, i8::MIN);
        drive.clear();
        drive.resize(n, empty);
        let g = Shape {
            nodes: &nodes[..],
            first,
            edges,
            rails,
        };
        for on in picks() {
            for upper in [false, true] {
                lv.run(&g, Stage::Drive, upper, on);
                for (d, &v) in drive.iter_mut().zip(&lv.val) {
                    *d = hull(*d, (v, v));
                }
            }
        }
        solved.clear();
        solved.extend(nodes.iter().zip(&*drive).map(|(n, &d)| Solved {
            value: sval(d),
            held: d == (0, 0) && n.forced.is_none(),
        }));

        // 電荷 (plan §4.9.2)。結果の 4 値を次の電荷にして、値が変わらなくなるまで解き直す。
        if !nodes
            .iter()
            .any(|n| n.capacity.is_some() && n.forced.is_none())
        {
            return wide;
        }
        for round in 0.. {
            // 2 回目の解き直しからは、電荷は x へ変わるだけなので必ず止まる。
            debug_assert!(round <= n + 2, "charges do not settle");
            shared.clear();
            shared.resize(n, None);
            let g = Shape {
                nodes: &nodes[..],
                first,
                edges,
                rails,
            };
            for on in picks() {
                lv.find_sure(&g, on);
                if lv.sure.iter().all(|&s| s) {
                    continue;
                }
                for upper in [false, true] {
                    lv.run(&g, Stage::Charge, upper, on);
                    for (i, c) in shared.iter_mut().enumerate() {
                        if !lv.sure[i] && g.nodes[i].forced.is_none() {
                            let v = (lv.val[i], lv.val[i]);
                            *c = Some(c.map_or(v, |c| hull(c, v)));
                        }
                    }
                }
            }
            let (mut changed, mut recharged) = (round == 0, false);
            for (i, node) in nodes.iter_mut().enumerate() {
                let Some(c) = shared[i] else { continue };
                let d = sval(drive[i]);
                let mut v = trireg_value(d, sval(c));
                if let Some(cap) = node.capacity {
                    if d != SVal::HIZ {
                        v = settle_ambiguous(v, cap);
                    }
                    let q = match v.to_logic() {
                        _ if node.fades => Logic::X,
                        Logic::Z => Logic::X,
                        // 収束を保証するための保険。乱数の約 60 万網では一度も通らなかった (M2-T11b のレビュー)。
                        l if round > 0 && l != node.charge => Logic::X,
                        l => l,
                    };
                    recharged |= q != node.charge;
                    node.charge = q;
                }
                changed |= v != solved[i].value;
                solved[i].value = v;
            }
            if !changed || !recharged {
                break;
            }
        }
        wide
    }
}

// ---------------------------------------------------------------------------------------------
// 網を解く (plan §4.9.5)
// ---------------------------------------------------------------------------------------------

/// まだ部分に入っていない節点。
const OUTSIDE: u32 = u32::MAX;

/// 網 1 つを解く作業領域。添字は網の中の節点の番号。中身は [`solve`] のたびに作り直し、呼び出しの間は意味を持たない
/// (容量だけを使い回す)。
#[derive(Debug, Default)]
pub(crate) struct SwitchScratch {
    part: Part,
    own: Vec<SVal>,
    forced: Vec<Option<SVal>>,
    /// 部分の中の番号 ([`OUTSIDE`] = 入っていない)。
    local: Vec<u32>,
    /// 部分の節点 (見つけた順 = 部分の中の番号順)。
    found: Vec<u32>,
    /// 部分の節点 (番号順)。
    order: Vec<u32>,
    todo: Vec<bool>,
    /// 今 `trireg` の減衰の期限が来て、電荷を x とみなす節点 (値を書いたら外す)。
    decayed: Vec<bool>,
    dirty: Vec<bool>,
    /// `dirty` の節点 (古い要素を含みうる)。
    queue: BinaryHeap<Reverse<u32>>,
    /// 遅延のある単位の節点の最後の値 (最後にまとめて予約する)。
    late: Vec<SVal>,
    /// `late` の節点が保持の状態か (減衰のある単位だけ)。
    late_held: Vec<bool>,
    late_units: Vec<UnitId>,
    vals: Vec<SVal>,
    /// 制御になっている節点の、書く前の 4 値。
    before: Vec<(u32, Logic)>,
}

/// 中身は状態ではないので、写さない (スナップショットに入れない)。
impl Clone for SwitchScratch {
    fn clone(&self) -> Self {
        Self::default()
    }
}
/// 中身は状態ではないので、いつも等しい。
impl PartialEq for SwitchScratch {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for SwitchScratch {}

/// 網 `c` を解いて、節点の単位に書く (`ActiveItem::Comp`)。解いた節点と調べた辺の延べ数 (総当たりの分を含む) を
/// 返す。期限の来た `trireg` の減衰も、ここで反映する。電荷を x にして解いた**最後の値だけ**を書くので、つながった
/// 相手から電荷が戻る節点に x は見えない (plan §4.7、§4.9.5)。
///
/// 初期化 (`CtxMode::Init`、plan M2 §4.12 の 3) でも呼ばれる。そのときは枠・電荷・強度の面が初期値になっていて、
/// 書き込みは変化事象を起こさない。
pub(crate) fn solve(cx: &mut RtCtx<'_>, c: CompId) -> Result<u64, RuntimeError> {
    solve_released(cx, c, &[])
}

/// [`solve`] と同じだが、`released` (単位、ビットの範囲 `[lo, hi)`) は今 `release` したビットで、ネットの遅延を
/// 使わずに書く (plan §4.9.6)。
pub(crate) fn solve_released(
    cx: &mut RtCtx<'_>,
    c: CompId,
    released: &[(UnitId, u32, u32)],
) -> Result<u64, RuntimeError> {
    let mut w = std::mem::take(&mut cx.sched.scratch.switch);
    let r = Solver {
        c,
        base: cx.design.nets.comps[c].nodes.start,
        tables: cx.sched.switch_tables.clone(),
        enumerated: 0,
        w: &mut w,
    }
    .run(cx, released);
    cx.sched.scratch.switch = w;
    r
}

struct Solver<'w> {
    c: CompId,
    /// 網の最初の節点 (`NetTable::comp_nodes` の番号)。
    base: u32,
    tables: std::sync::Arc<SwitchTables>,
    /// 総当たりの作業量の合計 (`dirty` の段の上限には数えない)。
    enumerated: u64,
    w: &'w mut SwitchScratch,
}

/// 節点の列を単位ごとに分ける (節点は (単位, ビット) の昇順で、網の単位は全ビットが節点なので、必ず連続する)。
fn by_unit(nodes: &[CompNode]) -> impl Iterator<Item = &[CompNode]> {
    nodes.chunk_by(|a, b| a.unit == b.unit)
}

impl Solver<'_> {
    fn run(
        mut self,
        cx: &mut RtCtx<'_>,
        released: &[(UnitId, u32, u32)],
    ) -> Result<u64, RuntimeError> {
        let design = cx.design;
        let nodes = design.nets.comp_nodes_of(self.c);
        self.w.decayed.clear();
        self.w.decayed.resize(nodes.len(), false);
        // 期限が今の時刻の予約を先に反映する。制御・電荷・今の値はこの後で読む。
        if cx.mode() != CtxMode::Init {
            let mut at = 0;
            for run in by_unit(nodes) {
                for b in delay::flush_net_unit(cx, run[0].unit)? {
                    self.w.decayed[at + b as usize] = true;
                }
                at += run.len();
            }
        }
        // 枠と上書きは、解いている間は変わらない。
        let n = nodes.len();
        let w = &mut *self.w;
        fn fill<T: Clone>(v: &mut Vec<T>, n: usize, x: T) {
            v.clear();
            v.resize(n, x);
        }
        fill(&mut w.own, n, SVal::HIZ);
        fill(&mut w.forced, n, None);
        fill(&mut w.late, n, SVal::HIZ);
        fill(&mut w.late_held, n, false);
        fill(&mut w.local, n, OUTSIDE);
        fill(&mut w.todo, n, true);
        fill(&mut w.dirty, n, false);
        w.queue.clear();
        w.late_units.clear();
        let mut at = 0;
        for run in by_unit(nodes) {
            let u = run[0].unit;
            let end = at + run.len();
            own_strength(
                design,
                cx.arena,
                &cx.sched.tap_index,
                u,
                0,
                &mut w.own[at..end],
            );
            for (lo, hi) in forced_unit_bits(cx, u, 0, run.len() as u32) {
                let m = &design.nets.unit_members(u)[0];
                for b in lo..hi {
                    let v = read_bits(design, cx.arena, m.sig, m.elem, m.bit_lo + b, 1).bit(0);
                    w.forced[at + b as usize] = Some(SVal::from_logic(v, DriveStrength::STRONG));
                }
            }
            at = end;
        }

        let mut work = 0;
        for i in 0..n as u32 {
            if self.w.todo[i as usize] {
                work += self.step(cx, i)?;
            }
        }
        // 書いた節点が制御するスイッチの周りを解き直す。
        let limit = 3 * work;
        while work < limit
            && let Some(Reverse(i)) = self.w.queue.pop()
        {
            if self.w.dirty[i as usize] {
                work += self.step(cx, i)?;
            }
        }
        self.publish_late(cx, released)?;
        let work = work + self.enumerated / ENUMERATION_DISCOUNT;
        #[cfg(test)]
        tests::WORK.with(|w| w.set(w.get() + work));
        Ok(work)
    }

    /// 節点 `n` の部分を、制御の今の値で解いて書く。調べた節点と辺の数を返す。
    fn step(&mut self, cx: &mut RtCtx<'_>, n: u32) -> Result<u64, RuntimeError> {
        let work = self.collect(cx, n);
        if self.w.part.solve(ENUMERATION_LIMIT) {
            self.note_wide(cx);
        }
        self.enumerated += self.w.part.enumerated;
        let design = cx.design;
        let nodes = design.nets.comp_nodes_of(self.c);
        let how = match cx.mode() {
            CtxMode::Init => How::Init,
            _ => How::Event,
        };
        self.w.before.clear();
        for i in 0..self.w.order.len() {
            let i = self.w.order[i];
            self.w.todo[i as usize] = false;
            self.w.dirty[i as usize] = false;
            if !self.tables.controls(self.base + i).is_empty() {
                let v = node_logic(cx, &nodes[i as usize]);
                self.w.before.push((i, v));
            }
        }
        let order = std::mem::take(&mut self.w.order);
        for run in
            order.chunk_by(|&a, &b| a + 1 == b && nodes[a as usize].unit == nodes[b as usize].unit)
        {
            let CompNode { unit: u, bit: lo } = nodes[run[0] as usize];
            let unit = &design.nets.units[u];
            let w = &mut *self.w;
            let solved = |i: &u32| w.part.solved[w.local[*i as usize] as usize];
            w.vals.clear();
            w.vals.extend(run.iter().map(|i| solved(i).value));
            let held: Vec<bool> = match unit.decay {
                Some(_) => run.iter().map(|i| solved(i).held).collect(),
                None => Vec::new(),
            };
            if how == How::Event && unit.delay.is_some_and(|d| !d.is_zero()) {
                // 単位の値がそろってから 1 回だけ予約する。遅延の間は制御の値も変わらない。
                let at = run[0] as usize;
                w.late[at..at + run.len()].copy_from_slice(&w.vals);
                if !held.is_empty() {
                    w.late_held[at..at + run.len()].copy_from_slice(&held);
                }
                w.late_units.push(u);
            } else {
                for i in run {
                    w.decayed[*i as usize] = false;
                }
                publish_strength(cx, u, lo, &w.vals, how)?;
            }
            if !held.is_empty() {
                delay::note_hold(cx, u, lo, &held);
            }
        }
        for &i in &order {
            self.w.local[i as usize] = OUTSIDE;
        }
        self.w.order = order;
        for k in 0..self.w.before.len() {
            let (i, old) = self.w.before[k];
            if node_logic(cx, &nodes[i as usize]) == old {
                continue;
            }
            for &s in self.tables.controls(self.base + i) {
                let s = &design.nets.switches[s as usize];
                for t in [s.a, s.b] {
                    if let SwitchTerm::Node(j) = t
                        && !self.w.todo[j as usize]
                        && !self.w.dirty[j as usize]
                    {
                        self.w.dirty[j as usize] = true;
                        self.w.queue.push(Reverse(j));
                    }
                }
            }
        }
        Ok(work)
    }

    /// 節点 `n` からオフでないスイッチをたどって部分を作る。
    fn collect(&mut self, cx: &RtCtx<'_>, n: u32) -> u64 {
        let design = cx.design;
        let nodes = design.nets.comp_nodes_of(self.c);
        let SwitchScratch {
            part,
            own,
            forced,
            local,
            found,
            order,
            decayed,
            ..
        } = &mut *self.w;
        part.clear();
        found.clear();
        found.push(n);
        local[n as usize] = 0;
        let (mut at, mut work) = (0, 0);
        while let Some(&i) = found.get(at) {
            at += 1;
            let links = self.tables.links(self.base + i);
            work += 1 + links.len() as u64;
            part.nodes.push(node_input(
                cx,
                &nodes[i as usize],
                own[i as usize],
                forced[i as usize],
                decayed[i as usize],
            ));
            for l in links {
                let s = &design.nets.switches[l.switch as usize];
                let (resistive, ctl) = match s.kind {
                    SwitchKind::Tran { resistive } => (resistive, None),
                    SwitchKind::Tranif {
                        ctl_high,
                        resistive,
                    } => (resistive, s.ctl.map(|c| (ctl_high, c))),
                };
                let gate = match ctl {
                    None => ALWAYS,
                    Some((on, c)) => match read_logic(cx, c.sig, c.elem, c.bit) {
                        Logic::X | Logic::Z => part.gate(l.switch),
                        v if (v == Logic::L1) == on => ALWAYS,
                        _ => continue,
                    },
                };
                match l.to {
                    Far::Rail(one) => part.rails.push(RailEdge {
                        node: at as u32 - 1,
                        one,
                        resistive,
                        gate,
                    }),
                    Far::Node(j) => {
                        if local[j as usize] == OUTSIDE {
                            local[j as usize] = found.len() as u32;
                            found.push(j);
                        }
                        part.edges.push(Edge {
                            to: local[j as usize],
                            resistive,
                            gate,
                        });
                    }
                }
            }
            part.first.push(part.edges.len() as u32);
        }
        order.clone_from(found);
        order.sort_unstable();
        work
    }

    /// 遅延のある単位の値を、単位ごとに 1 回だけ予約する (`release` したビットはその場で書く)。
    ///
    /// 減衰も遅延を使わない: 今減衰したビットは、保持のままなら電荷を分け合った後の値を、同じ時刻に駆動されたなら
    /// x (駆動の値は遅延の後) を、その場で書く。
    fn publish_late(
        &mut self,
        cx: &mut RtCtx<'_>,
        released: &[(UnitId, u32, u32)],
    ) -> Result<(), RuntimeError> {
        let nodes = cx.design.nets.comp_nodes_of(self.c);
        let mut units = std::mem::take(&mut self.w.late_units);
        units.sort_unstable();
        units.dedup();
        for &u in &units {
            let at = nodes.partition_point(|n| n.unit < u);
            let w = cx.design.nets.units[u].width as usize;
            let vals = &self.w.late[at..at + w];
            for &(_, lo, hi) in released.iter().filter(|r| r.0 == u) {
                publish_strength(cx, u, lo, &vals[lo as usize..hi as usize], How::Release)?;
            }
            if let ResKind::Trireg { charge } = cx.design.nets.units[u].kind {
                for i in (0..w).filter(|i| self.w.decayed[at + i]) {
                    let v = match self.w.late_held[at + i] {
                        true => vals[i],
                        false => charge_of(Logic::X, charge),
                    };
                    publish_strength(cx, u, i as u32, &[v], How::Release)?;
                }
            }
            publish_strength(cx, u, 0, vals, How::Event)?;
        }
        self.w.late_units = units;
        Ok(())
    }

    /// 総当たりの上限を超えたことを、網ごとに 1 回だけ知らせる (plan §4.9.3)。
    fn note_wide(&self, cx: &mut RtCtx<'_>) {
        if cx.mode() == CtxMode::Init || std::mem::replace(&mut cx.sched.comp_wide[self.c], true) {
            return;
        }
        let design = cx.design;
        let node = &design.nets.comp_nodes_of(self.c)[self.w.order[0] as usize];
        let m = &design.nets.unit_members(node.unit)[0];
        let info = &design.signals[m.sig];
        let name = match cx.names() {
            Some(names) => names.resolve(info.name).to_string(),
            None => format!("sig{}", m.sig.as_u32()),
        };
        let elem = m.elem.map(|e| format!("[#{e}]")).unwrap_or_default();
        let bit = m.bit_lo + node.bit;
        let time = cx.sched.now;
        cx.out().diag(&RtDiag {
            code: codes::RT0020,
            severity: Severity::Note,
            time,
            message: format!(
                "the switch network of net `{name}{elem}` (bit {bit}) has too many switches with an \
                 unknown control next to wand/wor nets to try every combination; some of its nets \
                 may be x where a smaller network would give 0 or 1 (reported once per network)"
            ),
        });
    }
}

/// 節点の今の 4 値 (制御として見える値。全メンバが同じなので先頭のメンバ)。
fn node_logic(cx: &RtCtx<'_>, n: &CompNode) -> Logic {
    let m = &cx.design.nets.unit_members(n.unit)[0];
    read_logic(cx, m.sig, m.elem, m.bit_lo + n.bit)
}

/// 節点の入力。電荷は強度の面の今の値 (直前の値。上書き中は上書きの値) から読む。`decayed` なら x。
fn node_input(
    cx: &RtCtx<'_>,
    n: &CompNode,
    own: SVal,
    forced: Option<SVal>,
    decayed: bool,
) -> Node {
    let unit = &cx.design.nets.units[n.unit];
    let mut node = Node {
        kind: unit.kind.wired(),
        own,
        forced,
        capacity: None,
        charge: Logic::X,
        fades: unit.decay == Some(0),
    };
    if let (ResKind::Trireg { charge }, Some(off)) = (unit.kind, unit.strength_off) {
        node.capacity = Some(charge);
        // 減衰 0 は、保持に入ると同時に x (`resolve_unit_range` と同じ)。z は z の上書きの後だけで、x を保つ。
        if !node.fades && !decayed {
            let plane = cx.arena.slice(off, plane_words(unit.width));
            node.charge = match plane_get(plane, n.bit).to_logic() {
                Logic::Z => Logic::X,
                v => v,
            };
        }
    }
    node
}

#[cfg(test)]
#[path = "switch_tests.rs"]
mod tests;
