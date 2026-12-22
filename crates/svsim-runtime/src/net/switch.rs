//! スイッチ網の解法 (IEEE 1800-2023 §28.8、§28.13、§28.14 (記憶)、`docs/milestones/M2/plan.md` §4.9。M2-T11)。
//!
//! # 解き方: ドライバ源ごとの伝搬 (R-6)
//! 節点の値を反復するのではなく、**元のドライバの値だけ**を経路に沿って伝える (エコーが起きず、必ず 1 回で
//! 終わる)。
//! 1. 源 = 自分のドライバの値 `own` (枠と暗黙のドライバの `comb`。trireg の電荷は入れない) が HiZ でない節点。
//! 2. 源の範囲の両端の点ごとに、各節点に届く最も強い強さを 2 通り求める (`Reach`): オンのスイッチだけを
//!    通る `on` と、制御 x/z のスイッチも通る `any`。
//! 3. 届いた値 = `on` があれば `[on, any]`、`any` だけなら `any` と HiZ の hull (§28.8 [要VCS確認 V-87])。
//!    源が HiZ を含むなら HiZ との hull。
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
//! # 決定性
//! 届く強さは経路の最大値で一意に決まり、`comb` は結合則と交換則を満たす (§3.2 の 3) ので、結果は節点・
//! スイッチの並び順に依らない。
//!
//! # 総当たりの定義 (plan §3.8) との違い
//! 源ごとに独立に範囲を求めるので、**1 つの制御 x のスイッチを複数の源が通る**と「片方だけ届く」組も数え、
//! 総当たりより広い範囲を出すことがある (例: `St0 –tran– Pu1 –tranif1(x)– b` の b は総当たりでは StL、ここでは
//! 65X)。狭くなることは無い。`tests/net_switch_diff.rs` が確かめる。
//!
//! # 費用
//! 到達は強さ (7 段) のバケツで強い順に確定させるので、1 回が O(節点 + 辺)。源 1 つにつき最大 4 回
//! (両端 × on/any) なので、最悪でも全体で O(節点 × (節点 + 辺))。つながっていない部分には触らない。

use svsim_logic::Logic;
use svsim_logic::strength::{
    SVal, Strength, WiredKind, comb, reduce_nonresistive, reduce_resistive,
};
use svsim_mir::{CompId, CompNode, ResKind, SwitchInfo, SwitchKind};

use super::resolve::{How, charge_of, own_strength, publish_strength, trireg_value};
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
    // M2-T10-fix: flush_due をここで呼ぶ (`by_unit()` のうちネットの遅延のある単位、鍵 `PendingKey::Unit(u)`)。
    // 期限が今の時刻の予約を先に反映する。制御・枠・電荷・今の値はこの後で読む。

    let graph = Graph::new(
        nodes.len(),
        nets.comp_switches(c)
            .iter()
            .filter_map(|s| Some((s.a, s.b, resistive(s.kind), conduction(cx, s)?))),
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
    let driven = graph.spread(&kinds, &own, |_| true);
    let mut value = driven.clone();
    let charge: Vec<SVal> = nodes
        .iter()
        .zip(&driven)
        .map(|(n, &d)| {
            if has_hiz(d) {
                charge_at(cx, n)
            } else {
                SVal::HIZ
            }
        })
        .collect();
    if charge.iter().any(|&q| q != SVal::HIZ) {
        let seen = graph.spread(&kinds, &charge, |n| has_hiz(driven[n]));
        for ((v, &d), &q) in value.iter_mut().zip(&driven).zip(&seen) {
            // `q` はほかの trireg から届いた電荷を含むので、強さは自分の容量と違いうる (trireg でない節点もある)。
            *v = trireg_value(d, q);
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

/// 隣の節点への辺。
#[derive(Clone, Copy, Debug)]
struct Edge {
    to: u32,
    resistive: bool,
    cond: Conduction,
}

/// オフでないスイッチだけのグラフ (隣接リスト)。
struct Graph {
    /// 節点 `n` の辺は `edges[first[n]..first[n + 1]]`。
    first: Vec<u32>,
    edges: Vec<Edge>,
    /// 制御 x/z のスイッチがあるか (無ければ `on` と `any` は同じ)。
    maybe: bool,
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

    /// 節点 `src` の強さ `level` を広げる。`pass` が偽の節点は通らない。
    fn run(
        &mut self,
        g: &Graph,
        src: usize,
        level: u8,
        maybe: bool,
        pass: &impl Fn(usize) -> bool,
    ) {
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
                    if nl <= self.best[to] || (e.cond == Conduction::Maybe && !maybe) || !pass(to) {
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

impl Graph {
    /// 節点 `n` 個と、オフでないスイッチ (端子 a、端子 b、抵抗の有無、導通) から作る。
    fn new(n: usize, switches: impl Iterator<Item = (u32, u32, bool, Conduction)>) -> Self {
        // 自己ループは何も変えない (強さは増えない)。
        let list: Vec<_> = switches.filter(|s| s.0 != s.1).collect();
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
                cond: Conduction::On,
            };
            2 * list.len()
        ];
        for &(a, b, resistive, cond) in &list {
            for (from, to) in [(a, b), (b, a)] {
                let i = &mut next[from as usize];
                edges[*i as usize] = Edge {
                    to,
                    resistive,
                    cond,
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
            maybe: list.iter().any(|s| s.3 == Conduction::Maybe),
            reduce: [level(reduce_nonresistive), level(reduce_resistive)],
        }
    }

    fn edges_of(&self, n: usize) -> &[Edge] {
        &self.edges[self.first[n] as usize..self.first[n + 1] as usize]
    }

    /// 全部の源 (`src[n]` が HiZ でない節点) の値を広げ、節点ごとに `comb` した値を返す (モジュールの doc の
    /// 2〜4)。`pass` が偽の節点は通り道にも行き先にもしない (源は `pass` が真の節点だけに置くこと)。
    fn spread(&self, kinds: &[WiredKind], src: &[SVal], pass: impl Fn(usize) -> bool) -> Vec<SVal> {
        let mut out = vec![SVal::HIZ; src.len()];
        let mut any = Reach::new(src.len());
        let mut on = Reach::new(src.len());
        let mut arrived: Vec<Option<SVal>> = vec![None; src.len()];
        for (n, &v) in src.iter().enumerate() {
            if v == SVal::HIZ {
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
                any.run(self, n, s.to_u8(), true, &pass);
                if self.maybe {
                    on.run(self, n, s.to_u8(), false, &pass);
                }
                for &m in &any.touched {
                    let m = m as usize;
                    let strongest = at(any.best[m]);
                    let r = if self.maybe {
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
        out
    }
}

#[cfg(test)]
mod tests {
    //! 伝搬の核 ([`Graph::spread`]) と総当たりの参照モデル (svsim-logic-ref、plan §3.8) の差分。源の値は
    //! 120 通り全部から選ぶ。MIR から組んだ網は `tests/net_switch.rs`・`tests/net_switch_diff.rs`。

    use super::*;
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

    fn spread(kinds: &[WiredKind], own: &[SVal], sws: &[Sw]) -> Vec<SVal> {
        Graph::new(own.len(), sws.iter().copied()).spread(kinds, own, |_| true)
    }

    /// 制御 x/z のスイッチのオン/オフの全組み合わせごとに解いて hull を取る (総当たりの定義に合わせる代案。
    /// 費用は [`Graph::spread`] の 2^(制御 x/z のスイッチの数) 倍)。
    fn spread_per_assignment(kinds: &[WiredKind], own: &[SVal], sws: &[Sw]) -> Vec<SVal> {
        let maybe: Vec<usize> = (0..sws.len())
            .filter(|&i| sws[i].3 == Conduction::Maybe)
            .collect();
        (0u32..1 << maybe.len())
            .map(|mask| {
                let on = |i: usize| {
                    maybe
                        .iter()
                        .position(|&m| m == i)
                        .is_none_or(|j| mask >> j & 1 == 1)
                };
                let v: Vec<Sw> = (0..sws.len())
                    .filter(|&i| on(i))
                    .map(|i| (sws[i].0, sws[i].1, sws[i].2, Conduction::On))
                    .collect();
                spread(kinds, own, &v)
            })
            .reduce(|a, b| a.iter().zip(&b).map(|(x, y)| x.hull(*y)).collect())
            .unwrap()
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

    /// (網の数、違う網の数、4 値まで違う網の数)。
    fn compare(cases: u64, seed: u64, budget: u64) -> (u64, u64, u64) {
        let mut s = seed;
        let (mut diff, mut diff4) = (0, 0);
        for case in 0..cases {
            let (kinds, own, sws) = random_net(&mut s, budget);
            let want = reference(&kinds, &own, &sws);
            let got = spread(&kinds, &own, &sws);
            let what = || format!("case {case}: {kinds:?} {own:?} {sws:?}");
            // 源の範囲の扱い (両端だけを伝える) は総当たりと厳密に同じで、違いは制御 x/z のスイッチの
            // 共有だけから来る。
            assert_eq!(
                spread_per_assignment(&kinds, &own, &sws),
                want,
                "{}",
                what()
            );
            // 狭くなることは無い。
            for (g, w) in got.iter().zip(&want) {
                assert_eq!(g.hull(*w), *g, "{} got {got:?} want {want:?}", what());
            }
            if sws.iter().all(|w| w.3 == Conduction::On) {
                assert_eq!(got, want, "{}", what());
            }
            diff += u64::from(got != want);
            diff4 += u64::from(
                got.iter()
                    .zip(&want)
                    .any(|(g, w)| g.to_logic() != w.to_logic()),
            );
        }
        (cases, diff, diff4)
    }

    #[test]
    fn spread_against_brute_force() {
        println!("{:?}", compare(4_000, 0x5eed_0001, 500));
    }

    #[test]
    #[ignore = "long: 300k networks"]
    fn spread_against_brute_force_long() {
        println!("{:?}", compare(300_000, 0x5eed_0002, 4_000));
    }

    /// 結果が節点の番号とスイッチの順・向きに依らない (決定性)。
    #[test]
    fn independent_of_numbering() {
        let mut s = 0x5eed_0003;
        for _ in 0..5_000 {
            let (kinds, own, mut sws) = random_net(&mut s, 1 << 40);
            let base = spread(&kinds, &own, &sws);
            let n = own.len();
            // 節点の並べ替え `to[i]`。
            let mut to: Vec<usize> = (0..n).collect();
            for i in (1..n).rev() {
                to.swap(i, (rng(&mut s) % (i as u64 + 1)) as usize);
            }
            for i in (1..sws.len()).rev() {
                sws.swap(i, (rng(&mut s) % (i as u64 + 1)) as usize);
            }
            let (mut k2, mut o2) = (kinds.clone(), own.clone());
            for i in 0..n {
                k2[to[i]] = kinds[i];
                o2[to[i]] = own[i];
            }
            let s2: Vec<Sw> = sws
                .iter()
                .map(|w| (to[w.1 as usize] as u32, to[w.0 as usize] as u32, w.2, w.3))
                .collect();
            let v2 = spread(&k2, &o2, &s2);
            for i in 0..n {
                assert_eq!(v2[to[i]], base[i]);
            }
        }
    }
}
