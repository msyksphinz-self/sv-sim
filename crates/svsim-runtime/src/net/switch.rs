//! スイッチ網の解法 (IEEE 1800-2023 §28.8、§28.13、§28.14 (記憶)、`docs/milestones/M2/plan.md` §4.9。M2-T11)。
//!
//! # 解き方 (plan §4.9、v1.7)
//! 節点の値を反復するのではなく、**元のドライバの値だけ**を経路に沿って伝える (エコーが起きず、必ず 1 回で
//! 終わる。R-6)。制御 x/z のスイッチは、オン/オフの組を総当たりし、組ごとに次の 1〜5 を計算した結果の hull を取る。
//! 1. 源 = 自分のドライバの値 `own` (枠と暗黙のドライバの `comb`。trireg の電荷は入れない) が HiZ でない節点。
//! 2. 源の範囲の両端の点ごとに、オンのスイッチだけを通って各節点に届く最も強い強さを求める (`Reach`)。
//! 3. 届いた値 = その強さの点。源が HiZ を含むなら HiZ との hull。
//! 4. 節点の値 = 届いた全源の値の `comb` (種類は節点の単位の種別)。
//! 5. 電荷 (trireg): 4 の値が HiZ を含みうる節点 (「駆動されていないかもしれない」節点) の間で、trireg の電荷を
//!    源にして 2〜4 をもう一度行い、`trireg_value` で駆動の値と合わせる (強い電荷 = 大きい容量が勝つ
//!    [要VCS確認 V-85])。
//!    - 必ず駆動されている節点は、電荷の源にも通り道にもしない。オンのスイッチでそこにつながっていれば自分も
//!      駆動されているので、「駆動されていない」場合にその経路はつながっていない。
//!    - 同じ理由で、曖昧に駆動された trireg の電荷も、源としては曖昧にしない (相手が駆動されていない場合には、
//!      こちらも駆動されていない)。
//!    - trireg でない節点も、つながった trireg の電荷の値になる。
//!
//! hull の後で、曖昧に駆動された trireg の節点に自分の容量の電荷を合わせる (`settle_ambiguous`。§4.7、v1.6)。
//!
//! 総当たりの参照モデル (plan §3.8) と、強度まで含めて全件一致する (下のテストと `tests/net_switch_diff.rs`)。
//!
//! # 総当たりの範囲
//! オフでないスイッチでつながった部分 (`Part`) ごとに総当たりする。違う部分の間では何も伝わらず、節点の値は
//! 自分の部分のスイッチの組だけで決まるので、部分ごとの hull は全体の組の hull と同じ。ベクタのバスは 1 つの網に
//! 全ビットが入るが、ビットごとに別の部分になるので、組の数はビット数の指数にならない。源の無い部分は、どの組でも
//! 全部 HiZ なので飛ばす。
//!
//! 制御 x/z のスイッチが `MAX_ENUMERATED` 個を超える部分だけは、**源ごとの方式**で解く: 源ごとに「全部オフ」で
//! 届く強さと「全部オン」で届く強さを求め、その間の範囲 (全部オフで届かなければ HiZ まで。§28.8
//! [要VCS確認 V-87]) を `comb` する。1 つのスイッチを複数の源が通るとき「片方だけ届く」組も数えるので広めに
//! 出ることがある (例: `St0 –tran– Pu1 –tranif1(x)– b` の b は正しくは StL、ここでは 65X) が、4 値は「正しい値か x」。
//! ドライバだけの網では正しい範囲を必ず含む。曖昧に駆動された節点に電荷を合わせるときだけは、`trireg_value` が範囲の
//! 端の点しか見ないので、途中の弱い駆動の点が強度の範囲から落ちることがある (4 値には影響しない)。
//!
//! # 決定性
//! 届く強さは経路の最大値で一意に決まり、`comb` は結合則と交換則を満たす (§3.2 の 3) ので、結果は節点・
//! スイッチの並び順に依らない。
//!
//! # 費用
//! 到達は強さ (7 段) のバケツで強い順に確定させるので、1 回が O(節点 + 辺)。源 1 つにつき最大 2 回 (両端。源ごとの
//! 方式では 4 回) なので、1 組は最悪でも O(節点 × (節点 + 辺))。これが部分ごとに 2^(制御 x/z のスイッチの数) 倍に
//! なる。

use svsim_logic::Logic;
use svsim_logic::strength::{
    SVal, Strength, WiredKind, comb, reduce_nonresistive, reduce_resistive,
};
use svsim_mir::{CompId, CompNode, ResKind, SwitchInfo, SwitchKind};

use super::resolve::{
    How, charge_of, is_ambiguous, own_strength, publish_strength, settle_ambiguous, trireg_value,
};
use super::{delay, plane_get, plane_words, read_logic};
use crate::ctx::{CtxMode, RtCtx, RuntimeError};

/// 網 `c` を解いて、節点の単位に書く (`ActiveItem::Comp`)。
///
/// 初期化 (`cx.mode() == CtxMode::Init`、plan M2 §4.12 の 3) でも呼ばれる。そのときは枠・電荷・強度の面が
/// 初期値になっていて、書き込みは変化事象を起こさない (`write_signal` が判断する)。
pub(crate) fn solve(cx: &mut RtCtx<'_>, c: CompId) -> Result<(), RuntimeError> {
    let design = cx.design;
    let nets = &design.nets;
    let nodes = nets.comp_nodes_of(c);
    // 節点は (単位, ビット) の昇順で、網の単位は全ビットが節点 (検証器) なので、単位ごとに連続する。
    let by_unit = || nodes.chunk_by(|a, b| a.unit == b.unit);
    // 期限が今の時刻の予約を先に反映する。制御・枠・電荷・今の値はこの後で読む。
    if cx.mode() != CtxMode::Init {
        for run in by_unit() {
            delay::flush_unit(cx, run[0].unit)?;
        }
    }

    let graph = Graph::new(
        nodes.len(),
        nets.comp_switches(c)
            .iter()
            .filter_map(|s| Some((s.a, s.b, resistive(s.kind), conduction(cx, s)?))),
        MAX_ENUMERATED,
    );
    let kinds: Vec<WiredKind> = nodes
        .iter()
        .map(|n| nets.units[n.unit].kind.wired())
        .collect();

    let mut own = vec![SVal::HIZ; nodes.len()];
    let mut rest = &mut own[..];
    for run in by_unit() {
        let (vals, tail) = rest.split_at_mut(run.len());
        own_strength(design, cx.arena, run[0].unit, 0, vals);
        rest = tail;
    }
    let charge: Vec<SVal> = nodes.iter().map(|n| charge_at(cx, n)).collect();
    let inputs = Inputs {
        kinds: &kinds,
        own: &own,
        charge: &charge,
    };
    let Solution { mut value, driven } = graph.solve(&inputs, MAX_ENUMERATED);
    for ((v, &d), n) in value.iter_mut().zip(&driven).zip(nodes) {
        // 曖昧な駆動の trireg をべき等にする (§4.7、v1.6)。スイッチの組によって駆動されたりされなかったりする
        // 節点も、`driven` が HiZ を含む範囲になるので曖昧な駆動。
        if let ResKind::Trireg { charge } = nets.units[n.unit].kind
            && is_ambiguous(d)
        {
            *v = settle_ambiguous(*v, charge);
        }
    }

    let how = match cx.mode() {
        CtxMode::Init => How::Init,
        _ => How::Event,
    };
    let mut at = 0;
    for run in by_unit() {
        let u = run[0].unit;
        let range = at..at + run.len();
        at = range.end;
        publish_strength(cx, u, 0, &value[range.clone()], how)?;
        if nets.units[u].decay.is_some() {
            // 保持の状態 = どのドライバからも駆動されていない (ほかの trireg の電荷は駆動ではない)。
            let held: Vec<bool> = driven[range].iter().map(|&d| d == SVal::HIZ).collect();
            delay::note_hold(cx, u, 0, &held);
        }
    }
    Ok(())
}

/// 節点 `n` の電荷の値 (直前の 4 値を電荷強度で表したもの。§4.7)。trireg でなければ HiZ。
fn charge_at(cx: &RtCtx<'_>, n: &CompNode) -> SVal {
    let unit = &cx.design.nets.units[n.unit];
    let (ResKind::Trireg { charge }, Some(off)) = (unit.kind, unit.strength_off) else {
        return SVal::HIZ;
    };
    // 減衰 0 は、保持に入ると同時に x (`resolve_unit_range` と同じ)。
    let prev = if unit.decay == Some(0) {
        Logic::X
    } else {
        plane_get(cx.arena.slice(off, plane_words(unit.width)), n.bit).to_logic()
    };
    charge_of(prev, charge)
}

/// 抵抗のある素子 (`r` 付き。§28.14) か。
const fn resistive(k: SwitchKind) -> bool {
    match k {
        SwitchKind::Tran { resistive } | SwitchKind::Tranif { resistive, .. } => resistive,
    }
}

/// スイッチの導通 (§28.8)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Conduction {
    /// オン。
    On,
    /// 制御が x/z で、オンかオフか分からない。
    Maybe,
}

/// スイッチ `s` の今の導通。オフなら `None`。`tran`/`rtran` は常にオン。
fn conduction(cx: &RtCtx<'_>, s: &SwitchInfo) -> Option<Conduction> {
    let (SwitchKind::Tranif { ctl_high, .. }, Some(ctl)) = (s.kind, s.ctl) else {
        return Some(Conduction::On);
    };
    match read_logic(cx, ctl.sig, ctl.elem, ctl.bit) {
        Logic::X | Logic::Z => Some(Conduction::Maybe),
        v => ((v == Logic::L1) == ctl_high).then_some(Conduction::On),
    }
}

/// 範囲が HiZ を含むか。
fn has_hiz(v: SVal) -> bool {
    let z = SVal::HIZ.lo();
    v.lo() <= z && z <= v.hi()
}

/// 総当たりする制御 x/z のスイッチの数の上限 (つながった部分ごと。plan §4.9)。
///
/// 実測 (`enumeration_cost`、release) で決めた。k 個のとき、節点 k + 1 個の部分を 1 回解く時間は k = 6 で 0.02 ms、
/// 8 で 0.1〜0.2 ms、10 で 0.5〜0.9 ms、12 で 2.5〜4.4 ms、14 で 11〜21 ms (1 個増えるごとに約 2 倍強)。64 節点の
/// 1 つながりの部分では 8 で 12 ms、10 で 61 ms (源ごとの方式は 0.1 ms)。網は駆動が変わるたびに解き直すので、
/// ふつうの大きさで 1 回 1 ms を十分に下回り、大きい部分でも十数 ms で済む 8 にした。1 本の線に 8 個までの
/// パッドや I2C の装置がつながる網は、全部の制御が x でも厳密に解ける。
const MAX_ENUMERATED: u32 = 8;

/// 辺の条件: 常にオン。
const ALWAYS: u32 = 0;

/// 隣の節点への辺。
#[derive(Clone, Copy, Debug)]
struct Edge {
    to: u32,
    resistive: bool,
    /// 通れる条件: オンとみなす組 `on` が `gate` のビットを全部含む (0 = 常にオン)。
    gate: u32,
}

/// オフでないスイッチでつながった節点の集まり。
#[derive(Clone, Debug, Default)]
struct Part {
    /// 節点 (昇順)。
    nodes: Vec<u32>,
    /// 制御 x/z のスイッチの数。
    unknown: u32,
}

/// オフでないスイッチだけのグラフ (隣接リスト)。
struct Graph {
    /// 節点 `n` の辺は `edges[first[n]..first[n + 1]]`。
    first: Vec<u32>,
    edges: Vec<Edge>,
    /// 独立に解ける部分 (先頭の節点の昇順)。
    parts: Vec<Part>,
    /// スイッチを 1 つ通った後の強さ (`[抵抗の有無][強さ]`。§28.13、§28.14 Table 28-8)。
    reduce: [[u8; 8]; 2],
}

/// 1 つの源の点から各節点に届く最も強い強さ (0 = 届かない)。作業領域を使い回す。
struct Reach {
    best: Vec<u8>,
    /// 届いた節点 (確定の順。`best` を戻すときにも使う)。
    touched: Vec<u32>,
    /// 強さごとの、まだ広げていない節点。
    buckets: [Vec<u32>; 8],
}

impl Reach {
    fn new(n: usize) -> Self {
        Reach {
            best: vec![0; n],
            touched: Vec::new(),
            buckets: Default::default(),
        }
    }

    /// 節点 `src` の強さ `level` を、オンとみなす組 `on` で広げる。`pass` が偽の節点は通らない。
    fn run(&mut self, g: &Graph, src: usize, level: u8, on: u32, pass: &impl Fn(usize) -> bool) {
        for n in self.touched.drain(..) {
            self.best[n as usize] = 0;
        }
        self.best[src] = level;
        self.touched.push(src as u32);
        self.buckets[usize::from(level)].push(src as u32);
        // 強さはスイッチを通って増えないので、強い順に取り出せば取り出した時点で確定している。
        for l in (1..=level).rev() {
            while let Some(n) = self.buckets[usize::from(l)].pop() {
                // もっと強い強さで先に確定した節点。
                if self.best[n as usize] != l {
                    continue;
                }
                for e in g.edges_of(n as usize) {
                    let to = e.to as usize;
                    let nl = g.reduce[usize::from(e.resistive)][usize::from(l)];
                    if nl <= self.best[to] || e.gate & !on != 0 || !pass(to) {
                        continue;
                    }
                    if self.best[to] == 0 {
                        self.touched.push(e.to);
                    }
                    self.best[to] = nl;
                    self.buckets[usize::from(nl)].push(e.to);
                }
            }
        }
    }
}

/// [`Graph::spread`] の作業領域。
struct Work {
    any: Reach,
    on: Reach,
    /// 今の源から届いた値 (節点ごと。呼び出しの間は `None`)。
    arrived: Vec<Option<SVal>>,
}

/// 網の入力 (節点ごと)。
struct Inputs<'a> {
    kinds: &'a [WiredKind],
    /// 自分のドライバの値 (trireg の電荷は入れない)。
    own: &'a [SVal],
    /// trireg の電荷の値 (ほかの節点は HiZ)。
    charge: &'a [SVal],
}

/// 網の解 (節点ごと)。
struct Solution {
    /// 節点の値。
    value: Vec<SVal>,
    /// ドライバだけの値 (HiZ = 保持の状態)。
    driven: Vec<SVal>,
}

impl Graph {
    /// 節点 `n` 個と、オフでないスイッチ (端子 a、端子 b、抵抗の有無、導通) から作る。制御 x/z のスイッチが
    /// `max` 個以下の部分は 1 個ずつ区別し、超える部分ではまとめて 1 個とみなす (源ごとの方式)。
    fn new(
        n: usize,
        switches: impl Iterator<Item = (u32, u32, bool, Conduction)>,
        max: u32,
    ) -> Self {
        // 自己ループは何も変えない (強さは増えない)。
        let list: Vec<_> = switches.filter(|s| s.0 != s.1).collect();
        // つながった部分に分ける (代表 = 一番小さい節点)。
        let mut root: Vec<u32> = (0..n as u32).collect();
        fn find(root: &mut [u32], mut a: u32) -> u32 {
            while root[a as usize] != a {
                root[a as usize] = root[root[a as usize] as usize];
                a = root[a as usize];
            }
            a
        }
        for &(a, b, ..) in &list {
            let (a, b) = (find(&mut root, a), find(&mut root, b));
            root[a.max(b) as usize] = a.min(b);
        }
        let mut parts: Vec<Part> = Vec::new();
        let mut part_of = vec![0u32; n];
        for i in 0..n as u32 {
            let r = find(&mut root, i);
            if r == i {
                part_of[i as usize] = parts.len() as u32;
                parts.push(Part::default());
            } else {
                part_of[i as usize] = part_of[r as usize];
            }
            parts[part_of[i as usize] as usize].nodes.push(i);
        }
        let part = |a: u32| part_of[a as usize] as usize;
        for &(a, .., c) in &list {
            parts[part(a)].unknown += u32::from(c == Conduction::Maybe);
        }

        let mut first = vec![0u32; n + 1];
        for &(a, b, ..) in &list {
            first[a as usize + 1] += 1;
            first[b as usize + 1] += 1;
        }
        for i in 0..n {
            first[i + 1] += first[i];
        }
        let mut next = first.clone();
        let mut edges = vec![
            Edge {
                to: 0,
                resistive: false,
                gate: ALWAYS,
            };
            2 * list.len()
        ];
        let mut numbered = vec![0u32; parts.len()];
        for &(a, b, resistive, cond) in &list {
            let gate = match cond {
                Conduction::On => ALWAYS,
                Conduction::Maybe if parts[part(a)].unknown > max => 1,
                Conduction::Maybe => {
                    let k = &mut numbered[part(a)];
                    *k += 1;
                    1 << (*k - 1)
                }
            };
            for (from, to) in [(a, b), (b, a)] {
                let i = &mut next[from as usize];
                edges[*i as usize] = Edge {
                    to,
                    resistive,
                    gate,
                };
                *i += 1;
            }
        }
        let level = |f: fn(SVal) -> SVal| {
            Strength::ALL.map(|s| f(SVal::point(true, s)).hi_strength().to_u8())
        };
        Graph {
            first,
            edges,
            parts,
            reduce: [level(reduce_nonresistive), level(reduce_resistive)],
        }
    }

    fn edges_of(&self, n: usize) -> &[Edge] {
        &self.edges[self.first[n] as usize..self.first[n + 1] as usize]
    }

    /// 網を解く (モジュールの doc)。`max` は [`Graph::new`] と同じ値。
    fn solve(&self, inp: &Inputs<'_>, max: u32) -> Solution {
        let n = inp.own.len();
        let mut w = Work {
            any: Reach::new(n),
            on: Reach::new(n),
            arrived: vec![None; n],
        };
        let mut sol = Solution {
            value: vec![SVal::HIZ; n],
            driven: vec![SVal::HIZ; n],
        };
        // 1 つの組の結果 (使うのは今の部分の節点だけ)。
        let mut one = Solution {
            value: vec![SVal::HIZ; n],
            driven: vec![SVal::HIZ; n],
        };
        let mut seen = vec![SVal::HIZ; n];
        for p in &self.parts {
            let quiet = |v: &[SVal]| p.nodes.iter().all(|&i| v[i as usize] == SVal::HIZ);
            if quiet(inp.own) && quiet(inp.charge) {
                continue; // 源が無ければ、どの組でも全部 HiZ
            }
            if p.unknown > max {
                // 源ごとの方式: 「全部オフ」と「全部オン」の間 (届く範囲を源ごとに求める)。
                self.assign(p, inp, (0, 1), &mut w, &mut seen, &mut sol);
                continue;
            }
            self.assign(p, inp, (0, 0), &mut w, &mut seen, &mut sol);
            for on in 1..1u32 << p.unknown {
                self.assign(p, inp, (on, on), &mut w, &mut seen, &mut one);
                for &i in &p.nodes {
                    let i = i as usize;
                    sol.value[i] = sol.value[i].hull(one.value[i]);
                    sol.driven[i] = sol.driven[i].hull(one.driven[i]);
                }
            }
        }
        sol
    }

    /// 部分 `p` を、オンのスイッチの組が `on.0` から `on.1` の間 (確定した組なら同じ) として解き、`out` の
    /// `p` の節点に書く (モジュールの doc の 1〜5)。
    fn assign(
        &self,
        p: &Part,
        inp: &Inputs<'_>,
        on: (u32, u32),
        w: &mut Work,
        seen: &mut [SVal],
        out: &mut Solution,
    ) {
        self.spread(p, inp.kinds, inp.own, on, w, |_| true, &mut out.driven);
        let driven = &out.driven;
        let open = |n: usize| has_hiz(driven[n]);
        let charged = |&n: &u32| open(n as usize) && inp.charge[n as usize] != SVal::HIZ;
        if !p.nodes.iter().any(charged) {
            for &n in &p.nodes {
                out.value[n as usize] = driven[n as usize];
            }
            return;
        }
        self.spread(p, inp.kinds, inp.charge, on, w, open, seen);
        for &n in &p.nodes {
            let n = n as usize;
            // 電荷はほかの trireg から届いたものを含むので、強さは自分の容量と違いうる (trireg でない節点もある)。
            out.value[n] = trireg_value(driven[n], seen[n]);
        }
    }

    /// 部分 `p` の全部の源 (`src[n]` が HiZ でなく `pass` が真の節点) の値を広げ、節点ごとに `comb` した値を
    /// `out` の `p` の節点に書く。`pass` が偽の節点は源にも通り道にも行き先にもしない (値は HiZ)。
    #[allow(clippy::too_many_arguments)]
    fn spread(
        &self,
        p: &Part,
        kinds: &[WiredKind],
        src: &[SVal],
        (lo_on, hi_on): (u32, u32),
        w: &mut Work,
        pass: impl Fn(usize) -> bool,
        out: &mut [SVal],
    ) {
        for &n in &p.nodes {
            out[n as usize] = SVal::HIZ;
        }
        let Work { any, on, arrived } = w;
        for &n in &p.nodes {
            let n = n as usize;
            let v = src[n];
            if v == SVal::HIZ || !pass(n) {
                continue;
            }
            // 中間の点は端の点より弱く、減衰は強さの順を保つので、届く範囲は両端で決まる。
            let ends = [(v.lo(), v.lo_strength()), (v.hi(), v.hi_strength())];
            let ends = if v.is_point() { &ends[..1] } else { &ends[..] };
            for &(pos, s) in ends {
                if s == Strength::HighZ {
                    continue;
                }
                let one = pos > SVal::HIZ.lo();
                let at = |l: u8| match Strength::from_u8(l) {
                    // 強さ 0 (届かない) は HiZ。
                    Some(s) => SVal::point(one, s),
                    None => SVal::HIZ,
                };
                any.run(self, n, s.to_u8(), hi_on, &pass);
                if lo_on != hi_on {
                    on.run(self, n, s.to_u8(), lo_on, &pass);
                }
                for &m in &any.touched {
                    let m = m as usize;
                    let strongest = at(any.best[m]);
                    let r = if lo_on != hi_on {
                        strongest.hull(at(on.best[m]))
                    } else {
                        strongest
                    };
                    arrived[m] = Some(arrived[m].map_or(r, |a| a.hull(r)));
                }
            }
            // 届く節点の集合は強さに依らないので、最後の `any` の節点が全部。
            for &m in &any.touched {
                let m = m as usize;
                if let Some(mut a) = arrived[m].take() {
                    if has_hiz(v) {
                        a = a.hull(SVal::HIZ);
                    }
                    out[m] = comb(kinds[m], out[m], a);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! 解法の核 ([`Graph::solve`]) と総当たりの参照モデル (svsim-logic-ref、plan §3.8) の差分。源の値は
    //! 120 通り全部から選ぶ。MIR から組んだ網は `tests/net_switch.rs`・`tests/net_switch_diff.rs`。

    use super::*;
    use svsim_logic::strength::DriveStrength;
    use svsim_logic_ref::strength::{RefSVal, RefWired};
    use svsim_logic_ref::switch::{RefNode, RefSwitch, RefSwitchKind, solve_network_bruteforce};
    use svsim_logic_ref::value::RefLogic;

    type Sw = (u32, u32, bool, Conduction);

    fn rng(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    fn reference(kinds: &[WiredKind], own: &[SVal], sws: &[Sw]) -> Vec<SVal> {
        let nodes: Vec<RefNode> = kinds
            .iter()
            .zip(own)
            .map(|(k, v)| RefNode {
                kind: match k {
                    WiredKind::Wire => RefWired::Wire,
                    WiredKind::Wand => RefWired::Wand,
                    WiredKind::Wor => RefWired::Wor,
                },
                own: RefSVal::from_plan(v.lo(), v.hi()),
            })
            .collect();
        let sws: Vec<RefSwitch> = sws
            .iter()
            .map(|&(a, b, r, c)| RefSwitch {
                kind: if r {
                    RefSwitchKind::Rtranif1
                } else {
                    RefSwitchKind::Tranif1
                },
                a: a as usize,
                b: b as usize,
                ctl: match c {
                    Conduction::On => RefLogic::One,
                    Conduction::Maybe => RefLogic::X,
                },
            })
            .collect();
        solve_network_bruteforce(&nodes, &sws)
            .into_iter()
            .map(|v| SVal::new(v.plan_lo(), v.plan_hi()))
            .collect()
    }

    /// 解く。`max` は総当たりの上限 (0 なら源ごとの方式)。`charge` は節点の電荷。
    fn solve(
        kinds: &[WiredKind],
        own: &[SVal],
        charge: &[SVal],
        sws: &[Sw],
        max: u32,
    ) -> Vec<SVal> {
        let inp = Inputs { kinds, own, charge };
        Graph::new(own.len(), sws.iter().copied(), max)
            .solve(&inp, max)
            .value
    }

    fn driven_only(kinds: &[WiredKind], own: &[SVal], sws: &[Sw], max: u32) -> Vec<SVal> {
        solve(kinds, own, &vec![SVal::HIZ; own.len()], sws, max)
    }

    /// 乱数の電荷 (3 節点に 2 つ)。
    fn random_charge(s: &mut u64, n: usize) -> Vec<SVal> {
        (0..n)
            .map(|_| {
                let c = [Strength::Small, Strength::Medium, Strength::Large][(rng(s) % 3) as usize];
                match rng(s) % 9 {
                    0..=2 => charge_of(Logic::L0, c),
                    3..=5 => charge_of(Logic::L1, c),
                    6 => charge_of(Logic::X, c),
                    _ => SVal::HIZ,
                }
            })
            .collect()
    }

    /// 乱数の網 (節点 ≤ 6、スイッチ ≤ 6)。総当たりの組み合わせの数を `budget` 以下にする。
    fn random_net(s: &mut u64, budget: u64) -> (Vec<WiredKind>, Vec<SVal>, Vec<Sw>) {
        let n = 1 + rng(s) % 6;
        let kinds = (0..n)
            .map(|_| WiredKind::ALL[(rng(s) % 6).saturating_sub(3) as usize])
            .collect();
        let sws: Vec<Sw> = (0..rng(s) % 7)
            .map(|_| {
                let c = if rng(s).is_multiple_of(3) {
                    Conduction::Maybe
                } else {
                    Conduction::On
                };
                let r = rng(s) % 2 == 1;
                ((rng(s) % n) as u32, (rng(s) % n) as u32, r, c)
            })
            .collect();
        let maybe = sws.iter().filter(|w| w.3 == Conduction::Maybe).count();
        let mut left = budget >> maybe;
        let own = (0..n)
            .map(|_| {
                let v = SVal::ALL[(rng(s) % 120) as usize];
                let points = u64::from(v.hi() - v.lo()) + 1;
                if rng(s).is_multiple_of(4) {
                    SVal::HIZ
                } else if points <= left {
                    left /= points;
                    v
                } else {
                    SVal::new(v.lo(), v.lo())
                }
            })
            .collect();
        (kinds, own, sws)
    }

    /// 総当たりの定義 (plan §3.8) と全件一致すること。源ごとの方式は、必ず総当たりの範囲を含み、制御 x/z の
    /// スイッチが無ければ一致すること。戻り値は (網の数、源ごとの方式が違う網の数、4 値まで違う網の数)。
    fn compare(cases: u64, seed: u64, budget: u64) -> (u64, u64, u64) {
        let mut s = seed;
        let (mut diff, mut diff4) = (0, 0);
        for case in 0..cases {
            let (kinds, own, sws) = random_net(&mut s, budget);
            let want = reference(&kinds, &own, &sws);
            let what = || format!("case {case}: {kinds:?} {own:?} {sws:?}");
            assert_eq!(driven_only(&kinds, &own, &sws, 6), want, "{}", what());
            let wide = driven_only(&kinds, &own, &sws, 0);
            for (g, w) in wide.iter().zip(&want) {
                assert_eq!(g.hull(*w), *g, "{} got {wide:?} want {want:?}", what());
            }
            if sws.iter().all(|w| w.3 == Conduction::On) {
                assert_eq!(wide, want, "{}", what());
            }
            diff += u64::from(wide != want);
            diff4 += u64::from(logic(&wide) != logic(&want));
        }
        (cases, diff, diff4)
    }

    fn logic(v: &[SVal]) -> Vec<Logic> {
        v.iter().map(|v| v.to_logic()).collect()
    }

    #[test]
    fn enumeration_matches_brute_force() {
        println!("{:?}", compare(4_000, 0x5eed_0001, 500));
    }

    #[test]
    #[ignore = "long: 300k networks"]
    fn enumeration_matches_brute_force_long() {
        println!("{:?}", compare(300_000, 0x5eed_0002, 4_000));
    }

    /// 電荷の共有 (§4.9 の 5) の定義の総当たり: スイッチの組と、源の範囲の端の点 (と HiZ) の選び方ごとに、
    /// 駆動されていない節点の間だけで電荷を分け合う。
    fn charge_oracle(
        kinds: &[WiredKind],
        own: &[SVal],
        charge: &[SVal],
        sws: &[Sw],
    ) -> Vec<Vec<Logic>> {
        let maybe = sws.iter().filter(|w| w.3 == Conduction::Maybe).count();
        let mut seen: Vec<Vec<Logic>> = vec![vec![]; own.len()];
        // 値の候補: 端の点と、含むなら HiZ。
        let ends = |v: SVal| {
            let mut e = vec![SVal::new(v.lo(), v.lo()), SVal::new(v.hi(), v.hi())];
            if is_ambiguous(v) {
                e.push(SVal::HIZ);
            }
            e.dedup();
            e
        };
        for mask in 0..1u32 << maybe {
            let mut k = 0;
            let on: Vec<Sw> = sws
                .iter()
                .filter(|w| {
                    if w.3 == Conduction::On {
                        return true;
                    }
                    k += 1;
                    mask >> (k - 1) & 1 == 1
                })
                .map(|w| (w.0, w.1, w.2, Conduction::On))
                .collect();
            let picks: Vec<Vec<SVal>> = own.iter().map(|&v| ends(v)).collect();
            let mut idx = vec![0; own.len()];
            loop {
                let src: Vec<SVal> = picks.iter().zip(&idx).map(|(p, &i)| p[i]).collect();
                let d = reference(kinds, &src, &on);
                let open = |n: u32| d[n as usize] == SVal::HIZ;
                let q: Vec<SVal> = (0..own.len())
                    .map(|n| if open(n as u32) { charge[n] } else { SVal::HIZ })
                    .collect();
                let sub: Vec<Sw> = on
                    .iter()
                    .copied()
                    .filter(|w| open(w.0) && open(w.1))
                    .collect();
                let q = reference(kinds, &q, &sub);
                for (n, l) in seen.iter_mut().enumerate() {
                    let v = if open(n as u32) { q[n] } else { d[n] };
                    if !l.contains(&v.to_logic()) {
                        l.push(v.to_logic());
                    }
                }
                let Some(i) = (0..idx.len()).find(|&i| idx[i] + 1 < picks[i].len()) else {
                    break;
                };
                idx[i] += 1;
                idx[..i].fill(0);
            }
        }
        seen
    }

    /// 駆動と電荷の混ざった網の 4 値が [`charge_oracle`] と一致すること。源ごとの方式の 4 値は必ずそれを含む。
    #[test]
    fn charge_sharing_matches_definition() {
        let mut s = 0x5eed_0004;
        let (mut wide_x, mut narrow) = (0, 0);
        for case in 0..3_000 {
            let (kinds, mut own, sws) = random_net(&mut s, 1 << 20);
            for v in &mut own {
                if rng(&mut s).is_multiple_of(2) {
                    *v = SVal::HIZ;
                }
            }
            let charge = random_charge(&mut s, own.len());
            let seen = charge_oracle(&kinds, &own, &charge, &sws);
            let got = solve(&kinds, &own, &charge, &sws, 6);
            let wide = solve(&kinds, &own, &charge, &sws, 0);
            for (n, l) in seen.iter().enumerate() {
                let want = match l[..] {
                    [v] => v,
                    _ => Logic::X,
                };
                let what = || {
                    format!("case {case} node {n}: {kinds:?} {own:?} {charge:?} {sws:?} {got:?}")
                };
                assert_eq!(got[n].to_logic(), want, "{}", what());
                let w = wide[n].to_logic();
                assert!(w == want || w == Logic::X, "{} {wide:?}", what());
                wide_x += u32::from(w != want);
                narrow += u32::from(wide[n].hull(got[n]) != wide[n]);
            }
        }
        println!(
            "per-source method: {wide_x} nodes wider in 4-state, {narrow} narrower in strength"
        );
    }

    /// 全節点が trireg の網を、結果の 4 値を電荷にして落ち着くまで解き直す。戻り値は解くたびの節点の値
    /// (1 個なら、解き直しても変わらない)。
    fn resolve_until_stable(
        own: &[SVal],
        caps: &[Strength],
        q: Vec<SVal>,
        sws: &[Sw],
    ) -> Vec<Vec<SVal>> {
        let kinds = vec![WiredKind::Wire; own.len()];
        let full = |charge: &[SVal]| {
            let inp = Inputs {
                kinds: &kinds,
                own,
                charge,
            };
            let Solution { mut value, driven } =
                Graph::new(own.len(), sws.iter().copied(), 6).solve(&inp, 6);
            for ((v, &d), &c) in value.iter_mut().zip(&driven).zip(caps) {
                if is_ambiguous(d) {
                    *v = settle_ambiguous(*v, c);
                }
            }
            value
        };
        let mut hist = vec![full(&q)];
        while hist.len() < 10 {
            let v = &hist[hist.len() - 1];
            let q: Vec<SVal> = v
                .iter()
                .zip(caps)
                .map(|(v, &c)| charge_of(v.to_logic(), c))
                .collect();
            let next = full(&q);
            if &next == v {
                break;
            }
            hist.push(next);
        }
        hist
    }

    /// 同じ入力で解き直すと値が変わる網の割合の測定 (plan §4.9 の 5、[要VCS確認 V-85])。制御 x/z のスイッチの
    /// 無い、保持だけの網では必ず変わらない。変わる網も、もう 1 回解けば落ち着く。
    #[test]
    #[ignore = "measurement; run with --release -- --ignored --nocapture"]
    fn repeated_solve_stability() {
        let pick = |s: &mut u64, v: &[SVal]| v[(rng(s) % v.len() as u64) as usize];
        let we = DriveStrength::uniform(Strength::Weak);
        let lv = |l, d| SVal::from_logic(l, d);
        let drives = [
            SVal::HIZ,
            SVal::HIZ,
            SVal::HIZ,
            SVal::ST0,
            SVal::ST1,
            SVal::STX,
            SVal::ST0.hull(SVal::HIZ),
            SVal::ST1.hull(SVal::HIZ),
            lv(Logic::L0, we),
            lv(Logic::L1, we),
            lv(Logic::X, we),
        ];
        for (name, drives) in [("hold only", &drives[..1]), ("driven", &drives[..])] {
            for unknown in [false, true] {
                let mut s = 0x5eed_0005;
                let (mut changed, mut changed4) = (0, 0);
                let mut smallest = (usize::MAX, String::new());
                let total = 200_000;
                for _ in 0..total {
                    let (kinds, _, mut sws) = random_net(&mut s, 1);
                    if !unknown {
                        sws.retain(|w| w.3 == Conduction::On);
                    }
                    let n = kinds.len();
                    let own: Vec<SVal> = (0..n).map(|_| pick(&mut s, drives)).collect();
                    let (mut caps, mut q) = (vec![], vec![]);
                    for _ in 0..n {
                        let c = [Strength::Small, Strength::Medium, Strength::Large]
                            [(rng(&mut s) % 3) as usize];
                        let v = [Logic::L0, Logic::L1, Logic::X][(rng(&mut s) % 7 / 3) as usize];
                        caps.push(c);
                        q.push(charge_of(v, c));
                    }
                    let h = resolve_until_stable(&own, &caps, q.clone(), &sws);
                    assert!(h.len() <= 2, "{own:?} {q:?} {sws:?} {h:?}");
                    if h.len() == 1 {
                        continue;
                    }
                    assert!(unknown || drives.len() > 1);
                    changed += 1;
                    changed4 += u32::from(logic(&h[0]) != logic(&h[1]));
                    if 10 * n + sws.len() < smallest.0 {
                        let f = |v: &[SVal]| {
                            let mut t = String::new();
                            for v in v {
                                svsim_logic::strength::format_strength(*v, &mut t);
                                t.push(' ');
                            }
                            t
                        };
                        let text = format!(
                            "own {}charge {}{sws:?} first {}second {}",
                            f(&own),
                            f(&q),
                            f(&h[0]),
                            f(&h[1])
                        );
                        smallest = (10 * n + sws.len(), text);
                    }
                }
                println!(
                    "{name}, unknown switches {unknown}: {changed}/{total} change \
                     ({changed4} in 4-state) {}",
                    smallest.1
                );
            }
        }
    }

    /// 上限を超えた部分だけが源ごとの方式になり、ほかの部分は厳密なまま。部分ごとの総当たりは全体の総当たりと
    /// 同じ。
    #[test]
    fn parts_are_independent() {
        let w = WiredKind::Wire;
        let sth = |v: bool| SVal::point(v, Strength::Strong);
        // St0 –tran– Pu1 –tranif1(x)– Pu0 (総当たりでは 650、源ごとでは 65X) を 2 つ。
        let own = [sth(false), SVal::PU1, SVal::PU0].repeat(2);
        let mut sws = vec![];
        for b in [0, 3] {
            sws.push((b, b + 1, false, Conduction::On));
            sws.push((b + 1, b + 2, false, Conduction::Maybe));
        }
        let kinds = [w; 6];
        let v = driven_only(&kinds, &own, &sws, 1);
        assert_eq!(v, reference(&kinds, &own, &sws));
        assert_eq!(v[2].to_logic(), Logic::L0);
        // 2 つ目の部分だけ上限を超える。
        sws.push((3, 5, true, Conduction::Maybe));
        let v = driven_only(&kinds, &own, &sws, 1);
        assert_eq!(v[2].to_logic(), Logic::L0);
        assert_eq!(v[5].to_logic(), Logic::X);
    }

    /// 上限 [`MAX_ENUMERATED`] を決めるための時間の測定。
    #[test]
    #[ignore = "measurement; run with --release -- --ignored --nocapture"]
    fn enumeration_cost() {
        for (name, nodes) in [("star", 0u32), ("chain", 1), ("64-node chain", 64)] {
            for k in [0u32, 2, 4, 6, 8, 10, 12, 14] {
                let n = (k + 1).max(nodes);
                let sws: Vec<Sw> = (1..n)
                    .map(|i| {
                        let c = if i <= k {
                            Conduction::Maybe
                        } else {
                            Conduction::On
                        };
                        (if name == "star" { 0 } else { i - 1 }, i, false, c)
                    })
                    .collect();
                let kinds = vec![WiredKind::Wire; n as usize];
                let own: Vec<SVal> = (0..n)
                    .map(|i| if i % 4 == 0 { SVal::ST0 } else { SVal::PU1 })
                    .collect();
                let time = |max| {
                    let reps = if max == 0 { 1000 } else { 1 + (2000 >> k) };
                    let t = std::time::Instant::now();
                    for _ in 0..reps {
                        std::hint::black_box(driven_only(&kinds, &own, &sws, max));
                    }
                    t.elapsed().as_secs_f64() * 1e6 / f64::from(reps)
                };
                println!(
                    "{name} k={k}: {:.1} us (per source {:.1} us)",
                    time(20),
                    time(0)
                );
            }
        }
    }

    /// 結果が節点の番号とスイッチの順・向きに依らない (決定性)。
    #[test]
    fn independent_of_numbering() {
        let mut s = 0x5eed_0003;
        for _ in 0..5_000 {
            let (kinds, own, mut sws) = random_net(&mut s, 1 << 40);
            let max = (rng(&mut s) % 7) as u32;
            let charge = random_charge(&mut s, own.len());
            let base = solve(&kinds, &own, &charge, &sws, max);
            let n = own.len();
            // 節点の並べ替え `to[i]`。
            let mut to: Vec<usize> = (0..n).collect();
            for i in (1..n).rev() {
                to.swap(i, (rng(&mut s) % (i as u64 + 1)) as usize);
            }
            for i in (1..sws.len()).rev() {
                sws.swap(i, (rng(&mut s) % (i as u64 + 1)) as usize);
            }
            let (mut k2, mut o2, mut c2) = (kinds.clone(), own.clone(), charge.clone());
            for i in 0..n {
                k2[to[i]] = kinds[i];
                o2[to[i]] = own[i];
                c2[to[i]] = charge[i];
            }
            let s2: Vec<Sw> = sws
                .iter()
                .map(|w| (to[w.1 as usize] as u32, to[w.0 as usize] as u32, w.2, w.3))
                .collect();
            let v2 = solve(&k2, &o2, &c2, &s2, max);
            for i in 0..n {
                assert_eq!(v2[to[i]], base[i]);
            }
        }
    }
}
