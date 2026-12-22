//! 解決・遅延・減衰と、素朴なモデルとのランダムな照合 (plan M2 §4.4、§4.7、§4.11。test-plan M2-TC23〜TC26、TC52)。
//!
//! モデル ([`Model`]) は、枠のビットごとの強度付きの値と「(時刻, 値) の予約の列」だけを持ち、枠が変わるたびに、
//! その枠を読む単位を**全ビット**解き直す。`comb` は点の集合の定義 (plan §3.2) から直接計算し、runtime や
//! svsim-logic の表・範囲・予約の仕組みを使わない。runtime は書いた範囲だけを解くので、一致すれば「範囲を限っても
//! 結果が同じ」ことも確かめたことになる。
//!
//! 同じ時刻の規則: 期限の来た予約は、その時刻の新しい駆動より先に、減衰 → ネットの遅延 → 連続代入の順に反映する。

use std::collections::BTreeMap;

use svsim_logic::strength::SVal;
use svsim_logic::strength::Strength;
use svsim_mir::*;

use super::net_common::*;
use super::*;
use crate::{ExitReason, SchedOrder, Simulation};

/// splitmix64。
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn percent(&mut self, p: u64) -> bool {
        self.next() % 100 < p
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
}

// ---------------------------------------------------------------------------------------------
// モデル
// ---------------------------------------------------------------------------------------------

/// 強度付きの値 = 位置の範囲 (下端, 上端)。0 = Su0 … 7 = HiZ … 14 = Su1 (plan §3.1)。
type Val = (u8, u8);
const HIZ: Val = (7, 7);

/// 4 値の番号 (aval | bval << 1): 0, 1, z = 2, x = 3。
type Four = u8;
const Z: Four = 2;
const X: Four = 3;

fn hull(a: Val, b: Val) -> Val {
    (a.0.min(b.0), a.1.max(b.1))
}

/// 4 値に強度 (0 側, 1 側) を付ける (§28.12)。
fn with_strength(v: Four, (s0, s1): (u8, u8)) -> Val {
    let (p0, p1) = (7 - s0, 7 + s1);
    match v {
        0 => (p0, p0),
        1 => (p1, p1),
        Z => HIZ,
        _ => (p0, p1),
    }
}

fn four(v: Val) -> Four {
    match v {
        HIZ => Z,
        (_, hi) if hi < 7 => 0,
        (lo, _) if lo > 7 => 1,
        _ => X,
    }
}

/// 配線の種類。
#[derive(Clone, Copy)]
enum Wired {
    Wire,
    And,
    Or,
}

/// 2 点の組み合わせ (§28.12.1〜§28.12.4)。
fn comb_points(k: Wired, a: u8, b: u8) -> Val {
    let (sa, sb) = (a.abs_diff(7), b.abs_diff(7));
    let (lo, hi) = (a.min(b), a.max(b));
    match (sa.cmp(&sb), k) {
        (std::cmp::Ordering::Greater, _) => (a, a),
        (std::cmp::Ordering::Less, _) => (b, b),
        (_, Wired::Wire) => (lo, hi),
        (_, Wired::And) => (lo, lo),
        (_, Wired::Or) => (hi, hi),
    }
}

fn comb_ranges(k: Wired, a: Val, b: Val) -> Val {
    let points = (a.0..=a.1).flat_map(|x| (b.0..=b.1).map(move |y| comb_points(k, x, y)));
    points.reduce(hull).unwrap()
}

/// 単位。
#[derive(Clone, Debug)]
struct MUnit {
    kind: ResKind,
    width: usize,
    /// (信号, 先頭のビット)。
    members: Vec<(usize, usize)>,
    /// (枠, 先頭のビット)。
    taps: Vec<(usize, usize)>,
    delay: Option<DelaySpec>,
    decay: Option<u64>,
    /// メンバの信号の宣言が 1 ビット。
    scalar: bool,
}

impl MUnit {
    fn charge(&self, v: Four) -> Option<Val> {
        let ResKind::Trireg { charge } = self.kind else {
            return None;
        };
        Some(with_strength(v, (charge as u8, charge as u8)))
    }
}

/// 予約の対象。並びは同じ時刻の反映の順 (モジュールの doc)。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Key {
    Decay(usize, usize),
    Unit(usize),
    /// (枠, 先頭のビット, 幅)。
    Place(usize, usize, usize),
}

#[derive(Clone, Debug)]
struct Event {
    time: u64,
    seq: u64,
    /// `Place` は (4 値, 0) の列、`Unit` は強度付きの値、`Decay` は空。
    value: Vec<Val>,
}

struct Model {
    now: u64,
    /// 最後に何かが起きた時刻。
    last: u64,
    seq: u64,
    /// 枠: 強度、4 値、強度付きの値。
    strength: Vec<(u8, u8)>,
    slot4: Vec<Vec<Four>>,
    slots: Vec<Vec<Val>>,
    units: Vec<MUnit>,
    out: Vec<Vec<Val>>,
    held: Vec<Vec<bool>>,
    events: BTreeMap<Key, Event>,
}

fn is_zero(d: &DelaySpec) -> bool {
    d.rise == 0 && d.fall == 0 && d.turnoff.unwrap_or(0) == 0
}

/// Table 28-9 (スカラ) と §10.3.3 (ベクタ) の遅延の選択。
fn choose(d: &DelaySpec, scalar: bool, old: &[Four], new: &[Four]) -> u64 {
    let off = d.turnoff.unwrap_or(d.rise.min(d.fall));
    let all = |v: &[Four], x: Four| v.iter().all(|&b| b == x);
    match new {
        [0] if scalar => d.fall,
        [1] if scalar => d.rise,
        [Z] if scalar => off,
        _ if scalar => d.rise.min(d.fall).min(off),
        _ if all(new, 0) && !all(old, 0) => d.fall,
        _ if all(new, Z) => off,
        _ => d.rise,
    }
}

impl Model {
    fn new(units: Vec<MUnit>, strength: Vec<(u8, u8)>, slot4: Vec<Vec<Four>>) -> Self {
        let slots = slot4
            .iter()
            .zip(&strength)
            .map(|(v, &d)| v.iter().map(|&b| with_strength(b, d)).collect())
            .collect();
        let mut m = Model {
            now: 0,
            last: 0,
            seq: 0,
            strength,
            slot4,
            slots,
            out: units
                .iter()
                .map(|u| vec![u.charge(X).unwrap_or(HIZ); u.width])
                .collect(),
            held: units.iter().map(|u| vec![false; u.width]).collect(),
            units,
            events: BTreeMap::new(),
        };
        for u in 0..m.units.len() {
            m.eval(u, true);
        }
        m
    }

    fn post(&mut self, key: Key, delay: u64, value: Vec<Val>) {
        self.seq += 1;
        let (time, seq) = (self.now + delay, self.seq);
        self.events.insert(key, Event { time, seq, value });
    }

    /// 単位 `u` のビット `b` のドライバの解決 (暗黙のドライバを含む。§28.15)。
    fn drive(&self, u: usize, b: usize) -> Val {
        let unit = &self.units[u];
        let (k, implicit) = match unit.kind {
            ResKind::Wire | ResKind::Trireg { .. } => (Wired::Wire, HIZ),
            ResKind::Wand => (Wired::And, HIZ),
            ResKind::Wor => (Wired::Or, HIZ),
            ResKind::Tri0 => (Wired::Wire, (2, 2)),
            ResKind::Tri1 => (Wired::Wire, (12, 12)),
            ResKind::Supply0 => (Wired::Wire, (0, 0)),
            ResKind::Supply1 => (Wired::Wire, (14, 14)),
        };
        let drivers = unit.taps.iter().map(|&(s, lo)| self.slots[s][lo + b]);
        drivers.fold(implicit, |a, v| comb_ranges(k, a, v))
    }

    /// 単位を全部解き直す。
    fn eval(&mut self, u: usize, init: bool) {
        let unit = self.units[u].clone();
        let mut v = vec![];
        for b in 0..unit.width {
            let d = self.drive(u, b);
            let prev = if unit.decay == Some(0) {
                X
            } else {
                four(self.out[u][b])
            };
            let Some(c) = unit.charge(prev) else {
                v.push(d);
                continue;
            };
            // §4.7: 駆動、保持、曖昧な駆動 (両端と電荷の hull。さらに結果の 4 値の電荷。v1.6)。
            v.push(if d == HIZ {
                c
            } else if d.0 > 7 || d.1 < 7 {
                d
            } else {
                let ends = [d.0, d.1].into_iter().filter(|&p| p != 7);
                let r = ends.fold(c, |r, p| hull(r, (p, p)));
                hull(r, unit.charge(four(r)).unwrap())
            });
            if let Some(decay) = unit.decay.filter(|&x| x > 0) {
                let hold = d == HIZ;
                if !hold {
                    self.events.remove(&Key::Decay(u, b));
                } else if !self.held[u][b] && !init {
                    self.post(Key::Decay(u, b), decay, vec![]);
                }
                self.held[u][b] = hold;
            }
        }
        let Some(d) = unit.delay.filter(|d| !init && !is_zero(d)) else {
            self.out[u] = v;
            return;
        };
        let key = Key::Unit(u);
        if self.events.get(&key).is_some_and(|e| e.value == v) {
            return;
        }
        self.events.remove(&key);
        if v != self.out[u] {
            let f = |v: &[Val]| v.iter().map(|&x| four(x)).collect::<Vec<_>>();
            match choose(&d, unit.scalar, &f(&self.out[u]), &f(&v)) {
                0 => self.out[u] = v,
                t => self.post(key, t, v),
            }
        }
    }

    /// 枠 `s` のビット `[lo, lo + w)` を読む単位を解き直す。
    fn touch(&mut self, s: usize, lo: usize, w: usize) {
        for u in 0..self.units.len() {
            let unit = &self.units[u];
            let hit = |&(k, l): &(usize, usize)| k == s && l < lo + w && lo < l + unit.width;
            if unit.taps.iter().any(hit) {
                self.eval(u, false);
            }
        }
    }

    fn store(&mut self, s: usize, lo: usize, v: &[Four]) {
        for (i, &x) in v.iter().enumerate() {
            self.slot4[s][lo + i] = x;
            self.slots[s][lo + i] = with_strength(x, self.strength[s]);
        }
        self.touch(s, lo, v.len());
    }

    fn drive_strength(&mut self, s: usize, b: usize, v: Val) {
        self.slots[s][b] = v;
        self.slot4[s][b] = four(v);
        self.touch(s, b, 1);
    }

    fn drive_delayed(&mut self, s: usize, lo: usize, v: &[Four], d: &DelaySpec) {
        let key = Key::Place(s, lo, v.len());
        let value: Vec<Val> = v.iter().map(|&x| (x, 0)).collect();
        if !is_zero(d) && self.events.get(&key).is_some_and(|e| e.value == value) {
            return;
        }
        self.events.remove(&key);
        let old = self.slot4[s][lo..lo + v.len()].to_vec();
        let t = choose(d, v.len() == 1, &old, v);
        if is_zero(d) {
            self.store(s, lo, v);
        } else if old != v {
            match t {
                0 => self.store(s, lo, v),
                t => self.post(key, t, value),
            }
        }
    }

    /// 時刻 `t` までの予約を反映する (`t` を含む)。
    fn advance(&mut self, t: u64) {
        let rank = |k: &Key| match k {
            Key::Decay(..) => 0,
            Key::Unit(_) => 1,
            Key::Place(..) => 2,
        };
        while let Some(key) = self
            .events
            .iter()
            .filter(|(_, e)| e.time <= t)
            .min_by_key(|(k, e)| (e.time, rank(k), e.seq))
            .map(|(&k, _)| k)
        {
            let e = self.events.remove(&key).unwrap();
            (self.now, self.last) = (e.time, e.time);
            match key {
                Key::Place(s, lo, _) => {
                    let v: Vec<Four> = e.value.iter().map(|x| x.0).collect();
                    self.store(s, lo, &v);
                }
                Key::Unit(u) => self.out[u] = e.value,
                Key::Decay(u, b) => {
                    let x = self.units[u].charge(X).unwrap();
                    self.out[u][b] = x;
                    if let Some(q) = self.events.get_mut(&Key::Unit(u)) {
                        q.value[b] = x;
                    }
                }
            }
        }
        self.now = t;
    }
}

// ---------------------------------------------------------------------------------------------
// 乱数の設計と刺激
// ---------------------------------------------------------------------------------------------

/// 乱数の設計の形。
#[derive(Clone, Copy)]
struct Shape {
    /// 遅延・減衰を使う。
    delays: bool,
    /// 1 つの単位に 1 つの枠だけ。刺激と予約の時刻がよく重なる (境界の照合用。取り出し順によらず一致する)。
    ///
    /// 偽なら、枠が複数で、信号 1 と 2 が別名で、同じ信号のビットが 1 つの単位に 2 回入ることもある。刺激の時刻は
    /// 予約の時刻と重ならない。
    edges: bool,
}

/// 刺激 1 つ (枠, 先頭のビット, …)。
#[derive(Clone, Debug)]
enum Act {
    Store(usize, usize, Vec<Four>),
    Delayed(usize, usize, Vec<Four>, DelaySpec),
    Strength(usize, usize, Val),
}

fn random_delay(r: &mut Rng, shape: Shape, base: u64) -> DelaySpec {
    let mut one = || match (r.percent(20), shape.edges) {
        (true, _) => 0,
        (_, true) => 1 + r.below(4) as u64,
        _ => base + 10 * r.below(4) as u64,
    };
    let (rise, fall, off) = (one(), one(), one());
    DelaySpec {
        rise,
        fall,
        turnoff: r.percent(50).then_some(off),
    }
}

/// 値の列をプレーン分離のワード列にする。
fn planar(v: &[Four]) -> Vec<u64> {
    let nw = v.len().div_ceil(64);
    let mut w = vec![0; 2 * nw];
    for (i, &x) in v.iter().enumerate() {
        w[i / 64] |= u64::from(x & 1) << (i % 64);
        w[nw + i / 64] |= u64::from(x >> 1) << (i % 64);
    }
    w
}

/// 設計、モデル、刻みごとの刺激。
struct Case {
    nets: Nets,
    model: Model,
    acts: Vec<Vec<Act>>,
    /// 刺激の間隔。
    step: u64,
}

const DRIVE: [Strength; 5] = Strength::DRIVE;

impl Case {
    fn random(r: &mut Rng, shape: Shape) -> Case {
        let widths: Vec<usize> = (0..3)
            .map(|_| match r.below(20) {
                0..=4 => 1,
                5..=7 => 60 + r.below(80),
                _ => 2 + r.below(9),
            })
            .collect();
        let mut spec = Spec::default();
        for &w in &widths {
            spec = spec.sig(SignalKind::Net, VType::int(w as u32, false, true));
        }
        let mut nets = Nets::new(spec.initial());

        // 枠: (信号, 駆動するビット)。全部同じ強度 (`Res4` にできる) か、ばらばら。
        let same = r.percent(40).then(|| r.pick(&DRIVE[1..]));
        let mut slots = vec![];
        for (s, &w) in widths.iter().enumerate() {
            // 枠が多い単位は、ビットの位置からタップを引く (`TapIndex`)。
            let count = match r.below(8) {
                _ if shape.edges => 1,
                0 => 9 + r.below(6),
                _ => 1 + r.below(3),
            };
            for _ in 0..count {
                let strength = loop {
                    let d = same.map_or_else(|| (r.pick(&DRIVE), r.pick(&DRIVE)), |s| (s, s));
                    if d != (Strength::HighZ, Strength::HighZ) {
                        break ds(d.0, d.1);
                    }
                };
                let format = if same.is_some() || r.percent(60) {
                    SlotFormat::Value4
                } else {
                    SlotFormat::Strength
                };
                let k = nets.slot_with(s as u32, format, strength);
                let (lo, hi) = if r.percent(50) {
                    (0, w)
                } else {
                    let lo = r.below(w);
                    (lo, lo + 1 + r.below(w - lo))
                };
                nets.slots[k as usize].bits = Some((lo as u32, hi as u32));
                slots.push((s, lo, hi));
            }
        }

        let units: Vec<MUnit> = random_regions(r, shape, &widths)
            .into_iter()
            .map(|(members, width)| {
                random_unit(r, shape, &mut nets, &slots, &widths, members, width)
            })
            .collect();

        let strength = nets.slots.iter().map(|s| s.strength);
        let slot4 = slots
            .iter()
            .map(|&(s, lo, hi)| {
                let bit = |i| if (lo..hi).contains(&i) { X } else { Z };
                (0..widths[s]).map(bit).collect()
            })
            .collect();
        let model = Model::new(
            units,
            strength.map(|d| (d.s0 as u8, d.s1 as u8)).collect(),
            slot4,
        );
        let (ticks, step) = if shape.edges { (30, 1) } else { (12, 10) };
        let style: Vec<usize> = slots.iter().map(|_| r.below(3)).collect();
        let acts = (0..ticks)
            .map(|_| {
                (0..r.below(4))
                    .map(|_| {
                        let k = r.below(slots.len());
                        random_act(r, shape, k, slots[k], style[k], nets.slots[k].format)
                    })
                    .collect()
            })
            .collect();
        Case {
            nets,
            model,
            acts,
            step,
        }
    }

    /// 刺激を実行するプロセスの本体。
    fn program(&self) -> Vec<Step> {
        let mut prog = vec![];
        for (i, acts) in self.acts.iter().enumerate() {
            if i > 0 {
                prog.push(delay(self.step));
            }
            for a in acts {
                let (a, base) = (a.clone(), self.nets.slot_sig(0));
                prog.push(step(move |cx| {
                    apply(cx, base, &a);
                    None
                }));
            }
        }
        prog
    }
}

/// 刺激を runtime に与える (`base` は枠 0 の信号の番号)。
fn apply(cx: &mut RtCtx<'_>, base: usize, a: &Act) {
    match a {
        Act::Strength(k, b, v) => {
            let v = SVal::new(v.0, v.1);
            drive_slot_strength(cx, DrvSlotId::from_u32(*k as u32), *b as u32, v).unwrap();
        }
        Act::Store(k, lo, v) | Act::Delayed(k, lo, v, _) => {
            let mut p = ResolvedPlace::whole(cx.design(), sid(base + k));
            // モデルの枠は対象の全幅 (駆動しないビットは z)、runtime の枠は駆動するビットだけ。
            p.bit_lo = *lo as u32 - cx.design().nets.slots[DrvSlotId::from_u32(*k as u32)].bit_lo;
            p.width = v.len() as u32;
            let words = planar(v);
            let src = ValueRef::new(VType::int(p.width, false, true), &words);
            if let Act::Delayed(.., d) = a {
                let mut l = vec![d.rise, d.fall];
                l.extend(d.turnoff);
                cx.drive_delayed(p, src, &l).unwrap();
            } else {
                cx.store(p, src).unwrap();
            }
        }
    }
}

/// 全信号のビットを単位に分ける: (メンバ (信号, 先頭のビット), 幅)。
fn random_regions(
    r: &mut Rng,
    shape: Shape,
    widths: &[usize],
) -> Vec<(Vec<(usize, usize)>, usize)> {
    let mut out = vec![];
    let mut whole: Vec<(usize, usize, usize)> = vec![(0, 0, widths[0])];
    if shape.edges {
        whole.extend([(1, 0, widths[1]), (2, 0, widths[2])]);
    } else {
        // 信号 1 と 2 のビットの別名。余地があれば信号 1 のビットをもう 1 回入れる。
        let w = 1 + r.below(widths[1].min(widths[2]));
        let (lo1, lo2) = (r.below(widths[1] - w + 1), r.below(widths[2] - w + 1));
        let mut members = vec![(1, lo1), (2, lo2)];
        let mut rest = lo1 + w;
        if widths[1] - rest >= w && r.percent(60) {
            members.push((1, rest));
            rest += w;
        }
        out.push((members, w));
        whole.extend([
            (1, 0, lo1),
            (1, rest, widths[1]),
            (2, 0, lo2),
            (2, lo2 + w, widths[2]),
        ]);
    }
    for (s, mut lo, hi) in whole {
        while lo < hi {
            let w = 1 + r.below(hi - lo);
            out.push((vec![(s, lo)], w));
            lo += w;
        }
    }
    out
}

/// 単位を 1 つ `nets` に足し、モデルの単位を返す。
fn random_unit(
    r: &mut Rng,
    shape: Shape,
    nets: &mut Nets,
    slots: &[(usize, usize, usize)],
    widths: &[usize],
    members: Vec<(usize, usize)>,
    width: usize,
) -> MUnit {
    let mut taps = vec![];
    for &(s, l) in &members {
        for (k, &(t, lo, hi)) in slots.iter().enumerate() {
            if t == s && lo < l + width && l < hi {
                taps.push((k as u32, l as u32));
            }
        }
    }
    let trireg = ResKind::Trireg {
        charge: r.pick(&[Strength::Small, Strength::Medium, Strength::Large]),
    };
    let kind = r.pick(&[
        ResKind::Wire,
        ResKind::Wand,
        ResKind::Wor,
        ResKind::Tri0,
        ResKind::Tri1,
        trireg,
        trireg,
        trireg,
        ResKind::Supply0,
        ResKind::Supply1,
    ]);
    let delay = (shape.delays && r.percent(60)).then(|| random_delay(r, shape, 1));
    let decay =
        (shape.delays && matches!(kind, ResKind::Trireg { .. }) && r.percent(70)).then(|| {
            match (r.percent(10), shape.edges) {
                (true, _) => 0,
                (_, true) => 1 + r.below(5) as u64,
                _ => 5 + 10 * r.below(6) as u64,
            }
        });
    // 全部の枠が 4 値で同じ強度なら `Res4` にできる (§3.4、v1.6)。
    let uniform = |k: u32| {
        let s = &nets.slots[k as usize];
        (s.format == SlotFormat::Value4 && s.strength.s0 == s.strength.s1).then_some(s.strength.s0)
    };
    let common = taps
        .first()
        .and_then(|t| uniform(t.0))
        .filter(|&s| taps.iter().all(|t| uniform(t.0) == Some(s)));
    let res4 = common.filter(|&s| match kind {
        ResKind::Trireg { .. } | ResKind::Supply0 | ResKind::Supply1 => false,
        ResKind::Tri0 | ResKind::Tri1 => s >= Strength::Strong && delay.is_none(),
        _ => true,
    });
    let mode = match res4.filter(|_| r.percent(80)) {
        Some(s) => ResMode::Res4 { s },
        None => ResMode::Strength,
    };
    let mut u = Unit::new(kind, mode, width as u32, 0, 0).taps(&taps);
    u.members = members
        .iter()
        .map(|&(s, l)| (s as u32, None, l as u32))
        .collect();
    (u.delay, u.decay) = (delay, decay);
    nets.units.push(u);
    MUnit {
        kind,
        width,
        scalar: widths[members[0].0] == 1,
        members,
        taps: taps.iter().map(|t| (t.0 as usize, t.1 as usize)).collect(),
        delay,
        decay,
    }
}

fn random_act(
    r: &mut Rng,
    shape: Shape,
    k: usize,
    (_, first, end): (usize, usize, usize),
    style: usize,
    format: SlotFormat,
) -> Act {
    let lo = first + r.below(end - first);
    if format == SlotFormat::Strength && style == 0 {
        let (a, b) = (r.below(15) as u8, r.below(15) as u8);
        let v = match r.below(3) {
            0 => HIZ,
            1 => (a, a),
            _ => (a.min(b), a.max(b)),
        };
        return Act::Strength(k, lo, v);
    }
    let bias = r.pick(&[Z, 0, 1, Z]);
    let mut value = |n: usize| -> Vec<Four> {
        let bit = |r: &mut Rng| {
            if r.percent(60) {
                bias
            } else {
                r.below(4) as u8
            }
        };
        (0..n).map(|_| bit(r)).collect()
    };
    if shape.delays && style == 1 {
        let v = value(end - first);
        return Act::Delayed(k, first, v, random_delay(r, shape, 3));
    }
    let w = end - lo;
    let v = value(w);
    let n = 1 + r.below(w);
    Act::Store(k, lo, v[..n].to_vec())
}

// ---------------------------------------------------------------------------------------------
// 照合
// ---------------------------------------------------------------------------------------------

/// 全単位の全メンバの 4 値と強度がモデルと同じか。
fn check(s: &mut Simulation<StepBackend>, m: &Model) -> Result<(), String> {
    let cx = s.test_cx();
    for (u, unit) in m.units.iter().enumerate() {
        for (&(sig, lo), b) in unit
            .members
            .iter()
            .flat_map(|t| (0..unit.width).map(move |b| (t, b)))
        {
            let bit = (lo + b) as u32;
            let g = cx.strength_of(sid(sig), None, bit);
            let v = read_bits(cx.design, cx.arena, sid(sig), None, bit, 1);
            let got = ((v.a | v.b << 1) as Four, (g.lo(), g.hi()));
            let want = (four(m.out[u][b]), m.out[u][b]);
            if got != want {
                return Err(format!(
                    "unit {u} bit {b} (signal {sig}): got {got:?}, want {want:?}\n{unit:?}\ndrive {:?}",
                    m.drive(u, b)
                ));
            }
        }
    }
    Ok(())
}

/// 1 件。途中の 1 時刻でスナップショットを取って別の実体に戻し、その先が同じことも確かめる。
fn run_case(seed: u64, shape: Shape, order: SchedOrder) -> Result<(), String> {
    let mut r = Rng(seed);
    let mut case = Case::random(&mut r, shape);
    let prog = case.program();
    let mut s = sim_with(&case.nets, vec![prog.clone()], order);
    let end = case.acts.len() as u64 * case.step;
    let horizon = end + if shape.edges { 12 } else { 120 };
    let snap_at = r.below(horizon as usize) as u64;
    let mut other: Option<Simulation<StepBackend>> = None;
    let m = &mut case.model;
    for t in 0..horizon {
        m.advance(t);
        if t < end && t % case.step == 0 {
            m.last = t;
            for a in &case.acts[(t / case.step) as usize] {
                match a {
                    Act::Store(k, lo, v) => m.store(*k, *lo, v),
                    Act::Delayed(k, lo, v, d) => m.drive_delayed(*k, *lo, v, d),
                    Act::Strength(k, b, v) => m.drive_strength(*k, *b, *v),
                }
            }
        }
        let res = s.run_until(t);
        check(&mut s, m).map_err(|e| format!("time {t}: {e}"))?;
        if !res.is_paused() && (res.reason != ExitReason::NoEvents || res.time != m.last) {
            return Err(format!("ended with {res:?}, want time {}", m.last));
        }
        if let Some(o) = &mut other {
            let ro = o.run_until(t);
            if ro != res || o.content_hashes() != s.content_hashes() || o.sched() != s.sched() {
                return Err(format!("time {t}: the restored run differs"));
            }
        }
        if t == snap_at {
            let snap = s.snapshot();
            let mut o = sim_with(&case.nets, vec![prog.clone()], order);
            o.restore(&snap);
            if o.sched() != s.sched() || o.content_hashes() != s.content_hashes() {
                return Err(format!("time {t}: restore"));
            }
            other = Some(o);
        }
    }
    if !m.events.is_empty() || s.sched().future_times().next().is_some() {
        return Err(format!("not finished: {:?}", m.events));
    }
    Ok(())
}

const ORDERS: [SchedOrder; 3] = [
    SchedOrder::Fifo,
    SchedOrder::Reverse,
    SchedOrder::Shuffle { seed: 5 },
];

fn run(shape: Shape, orders: &[SchedOrder], seeds: std::ops::Range<u64>) {
    for seed in seeds {
        for &order in orders {
            if let Err(e) = run_case(seed, shape, order) {
                panic!("seed {seed} {order}: {e}");
            }
        }
    }
}

const STATIC: Shape = Shape {
    delays: false,
    edges: false,
};
const DELAYS: Shape = Shape {
    delays: true,
    edges: false,
};
const EDGES: Shape = Shape {
    delays: true,
    edges: true,
};

/// 遅延の無い解決 (Table 6-2〜6-6、§28.12、§28.15、§4.7) = 毎回全体を解くモデル。取り出し順によらない。
#[test]
fn resolution_matches_model() {
    run(STATIC, &ORDERS, 0..120);
}

/// 遅延・慣性・減衰 (§4.11、§4.7) = 予約の列のモデル。1 つの単位の複数の枠が同時に変わる間の途中の値は順に
/// よるので、FIFO だけ。
#[test]
fn delays_match_event_model() {
    run(DELAYS, &ORDERS[..1], 0..500);
}

/// 期限と再評価の時刻が重なる境界 (幅 = 遅延のパルス、減衰の期限ちょうどの駆動など)。取り出し順によらない
/// (マネージャ決定 2026-12-22)。
#[test]
fn coinciding_times_match_model_in_any_order() {
    run(EDGES, &ORDERS, 0..200);
}

#[test]
#[ignore = "long: 100k designs; run with --release"]
fn models_long() {
    run(STATIC, &ORDERS, 1_000_000..1_020_000);
    run(DELAYS, &ORDERS[..1], 1_000_000..1_060_000);
    run(EDGES, &ORDERS, 1_000_000..1_020_000);
}
