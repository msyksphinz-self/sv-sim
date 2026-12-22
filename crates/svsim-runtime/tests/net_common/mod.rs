//! ネットの核のテストの共通部品 (N-2、M2-T10): 手で組んだ `NetTable` と、クロージャの列を実行する Backend。
//!
//! - 信号は `common::Spec` の順 (`SignalId(i)`)。その後ろに、ドライバの枠を足し、
//!   強度の面は全信号の格納の後ろに置く。組んだ設計は MIR の検証器 (`verify`) を通す。
//! - プロセス `p` の本体はステップ ([`Step`]) の列で、再開ブロックの番号をプログラムカウンタに使う
//!   (`common::Mock` と同じ。スナップショットで一緒に戻る)。

#![allow(dead_code, missing_docs, unused_imports)]

/// 名前で書いた回路。
pub mod circuit;
#[path = "../common/mod.rs"]
pub mod common;
/// 参照モデルの網 (`svsim_logic_ref::switch_net`) を MIR に組む。
pub mod reference;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use common::build;
pub use common::{L1, L4, L8, Spec};
use svsim_common::Idx;
use svsim_common::arena::{ArenaLayoutBuilder, WordOffset};
pub use svsim_logic::strength::DriveStrength;
use svsim_logic::strength::{SVal, Strength, format_strength};
use svsim_mir::*;
use svsim_runtime::*;

pub const ST: DriveStrength = DriveStrength::STRONG;

pub fn ds(s0: Strength, s1: Strength) -> DriveStrength {
    DriveStrength::new(s0, s1)
}

pub fn sid(i: usize) -> SignalId {
    SignalId::new(i)
}

/// ドライバの枠の記述。
#[derive(Clone, Debug)]
pub struct Slot {
    pub target: u32,
    pub elem: Option<u64>,
    pub format: SlotFormat,
    pub strength: DriveStrength,
    /// 定数のドライバ (aval, bval)。幅 ≤ 64。
    pub constant: Option<(u64, u64)>,
    /// 駆動する対象のビット `[lo, hi)`。枠はこの幅だけを持つ (枠のビット 0 = `lo`)。`None` は全体。
    pub bits: Option<(u32, u32)>,
}

/// 単位の記述。タップは「対象と要素がメンバと同じ枠」の全部 (または `taps` で限る)。
#[derive(Clone, Debug)]
pub struct Unit {
    pub kind: ResKind,
    pub mode: ResMode,
    pub width: u32,
    pub members: Vec<(u32, Option<u64>, u32)>,
    /// (枠, 単位のビット 0 に当たる**対象の**ビット)。枠の駆動しないビットは除いてタップにする。
    pub taps: Vec<(u32, u32)>,
    pub delay: Option<DelaySpec>,
    pub decay: Option<u64>,
    pub comp: Option<u32>,
}

impl Unit {
    pub fn new(kind: ResKind, mode: ResMode, width: u32, sig: u32, bit_lo: u32) -> Self {
        Unit {
            kind,
            mode,
            width,
            members: vec![(sig, None, bit_lo)],
            taps: vec![],
            delay: None,
            decay: None,
            comp: None,
        }
    }
    pub fn taps(mut self, t: &[(u32, u32)]) -> Self {
        self.taps = t.to_vec();
        self
    }
}

/// スイッチ (種類、端子 a、端子 b、制御)。端子は節点の番号か [`rail`]。
pub type Switch = (SwitchKind, u32, u32, Option<SwitchCtl>);

const RAIL: u32 = 1 << 31;

/// スイッチの端子: 電源の単位 `unit` のビット `bit` ([`SwitchTerm::Rail`])。
pub const fn rail(unit: u32, bit: u32) -> u32 {
    RAIL | bit << 20 | unit
}

fn term(t: u32) -> SwitchTerm {
    if t & RAIL == 0 {
        return SwitchTerm::Node(t);
    }
    SwitchTerm::Rail {
        unit: UnitId::new((t & 0xf_ffff) as usize),
        bit: (t & !RAIL) >> 20,
    }
}

#[derive(Clone, Debug, Default)]
pub struct Nets {
    pub spec: Spec,
    pub slots: Vec<Slot>,
    pub units: Vec<Unit>,
    pub gates: Vec<(GateKind, Vec<GatePin>, Option<DelaySpec>)>,
    /// 網ごとのスイッチ (節点は `comp` の単位の全ビット)。
    pub comps: Vec<Vec<Switch>>,
    /// 配列にする信号 (信号、要素の数)。
    pub arrays: Vec<(u32, u32)>,
    /// `force`/`release` の位置 (追従なし)。対象は (信号, 先頭のビット, 幅) の列で、右辺の下位から順に当たる。
    pub forces: Vec<Vec<(u32, u32, u32)>>,
}

impl Nets {
    pub fn new(spec: Spec) -> Self {
        Nets {
            spec,
            ..Nets::default()
        }
    }
    /// 4 値のプロセスのドライバの枠を足し、枠の番号を返す。
    pub fn slot(&mut self, target: u32, strength: DriveStrength) -> u32 {
        self.slot_with(target, SlotFormat::Value4, strength)
    }
    pub fn slot_with(&mut self, target: u32, format: SlotFormat, strength: DriveStrength) -> u32 {
        self.slots.push(Slot {
            target,
            elem: None,
            format,
            strength,
            constant: None,
            bits: None,
        });
        self.slots.len() as u32 - 1
    }
    /// 枠 `k` の信号の番号。
    pub fn slot_sig(&self, k: u32) -> usize {
        self.spec.sigs.len() + k as usize
    }

    pub fn build(&self) -> MirDesign {
        let mut spec = self.spec.clone();
        let base = spec.sigs.len();
        for s in &self.slots {
            let ty = match s.bits {
                Some((lo, hi)) => VType::int(hi - lo, false, true),
                None => self.spec.sigs[s.target as usize].1,
            };
            spec.sigs.push((SignalKind::DriverSlot, ty));
        }
        let mut d = build(&spec);
        // 強度の面 (1 ビット 1 バイト): 信号の格納の後ろに専用の領域を取る (検証器は重なりを誤りにする)。
        let mut lb = ArenaLayoutBuilder::new();
        lb.alloc(d.layout.len_words(), 1).unwrap();
        let slot_planes: Vec<Option<WordOffset>> = self
            .slots
            .iter()
            .map(|s| {
                let full = self.spec.sigs[s.target as usize].1.width().unwrap();
                let w = s.bits.map_or(full, |(lo, hi)| hi - lo);
                (s.format == SlotFormat::Strength).then(|| lb.alloc(w.div_ceil(8), 1).unwrap())
            })
            .collect();
        let unit_planes: Vec<Option<WordOffset>> = self
            .units
            .iter()
            .map(|u| {
                (u.mode == ResMode::Strength).then(|| lb.alloc(u.width.div_ceil(8), 1).unwrap())
            })
            .collect();
        d.layout = lb.finish();
        for &(s, n) in &self.arrays {
            // 要素の格納は、直後に置いた 2 値の変数 (`arrays` を使うテストが足す) まで使う。
            let w = d.signals[sid(s as usize)].ty.storage_words();
            d.signals[sid(s as usize)].storage.array =
                Some(ArrayLayout::new(vec![(0, i64::from(n) - 1)], w).unwrap());
        }
        let span = d.signals[sid(0)].span;
        let mut t = NetTable::default();
        for (k, s) in self.slots.iter().enumerate() {
            let sig = sid(base + k);
            let ty = d.signals[sig].ty;
            d.signals[sig].store = StoreKind::DriverSlot(DrvSlotId::new(k));
            // 初期値は X (§4.12)。
            d.init.push(InitAction::Fill {
                sig,
                value: InitFill::X,
            });
            let constant = s.constant.map(|(a, b)| d.consts.push_words(ty, &[a, b]));
            t.slots.push(DriverSlot {
                sig,
                target: sid(s.target as usize),
                elem: s.elem,
                bit_lo: s.bits.map_or(0, |b| b.0),
                format: s.format,
                strength: s.strength,
                strength_off: slot_planes[k],
                driver: None,
                constant,
            });
        }
        // 信号ごとの範囲 (elem, sig_bit_lo の昇順)。
        let mut segs: Vec<Vec<SigSeg>> = vec![vec![]; d.signals.len()];
        for (ui, u) in self.units.iter().enumerate() {
            let m0 = t.members.len() as u32;
            for &(s, elem, bit_lo) in &u.members {
                t.members.push(UnitMember {
                    sig: sid(s as usize),
                    elem,
                    bit_lo,
                });
                segs[s as usize].push(SigSeg {
                    unit: UnitId::new(ui),
                    elem,
                    sig_bit_lo: bit_lo,
                    unit_bit_lo: 0,
                    width: u.width,
                });
            }
            let t0 = t.taps.len() as u32;
            let tap = |&(slot, at): &(u32, u32)| {
                let s = &self.slots[slot as usize];
                let w = self.spec.sigs[s.target as usize].1.width().unwrap();
                let (lo, hi) = s.bits.unwrap_or((0, w));
                let (a, b) = (at.max(lo), (at + u.width).min(hi));
                (a < b).then(|| UnitTap {
                    slot: DrvSlotId::new(slot as usize),
                    slot_bit_lo: a - lo,
                    unit_bit_lo: a - at,
                    width: b - a,
                })
            };
            let mut taps: Vec<UnitTap> = u.taps.iter().filter_map(tap).collect();
            taps.sort_unstable_by_key(|t| (t.slot, t.slot_bit_lo, t.unit_bit_lo));
            t.taps.extend(taps);
            t.units.push(NetUnit {
                kind: u.kind,
                mode: u.mode,
                width: u.width,
                members: m0..t.members.len() as u32,
                taps: t0..t.taps.len() as u32,
                strength_off: unit_planes[ui],
                delay: u.delay,
                decay: u.decay,
                comp: u.comp.map(|c| CompId::new(c as usize)),
                span,
            });
        }
        for (i, mut sg) in segs.into_iter().enumerate() {
            if sg.is_empty() {
                continue;
            }
            sg.sort_by_key(|g| (g.elem, g.sig_bit_lo));
            let s0 = t.sig_segs.len() as u32;
            t.sig_segs.extend(sg);
            let s = &mut d.signals[sid(i)];
            s.store = StoreKind::Unit;
            s.net = Some(NetSigInfo {
                kind: NetKind::Wire,
                segs: s0..t.sig_segs.len() as u32,
            });
        }
        let n = d.signals.len();
        let (mut gs, mut gss) = (vec![], vec![]);
        for (gi, (kind, pins, delay)) in self.gates.iter().enumerate() {
            let p0 = t.gate_pins.len() as u32;
            for p in pins {
                if p.out.is_none() {
                    gs.push((
                        p.sig,
                        svsim_mir::net::sens_pos(p.elem, p.bit),
                        GateId::new(gi),
                    ));
                }
                if p.reads_strength {
                    gss.push((
                        p.sig,
                        svsim_mir::net::sens_pos(p.elem, p.bit),
                        GateId::new(gi),
                    ));
                }
            }
            t.gate_pins.extend(pins);
            // ゲートの強度は、出力の枠の強度 (検証器が一致を確かめる)。
            let strength = match pins[0].out {
                Some(GateOut::Slot(k)) => self.slots[k.index()].strength,
                _ => ST,
            };
            t.gates.push(GateInfo {
                kind: *kind,
                pins: p0..t.gate_pins.len() as u32,
                strength,
                delay: *delay,
                inst: InstId::new(0),
                span,
            });
        }
        let mut cs = vec![];
        for (ci, sws) in self.comps.iter().enumerate() {
            let n0 = t.comp_nodes.len() as u32;
            for (ui, u) in self.units.iter().enumerate() {
                if u.comp == Some(ci as u32) {
                    t.comp_nodes.extend((0..u.width).map(|bit| CompNode {
                        unit: UnitId::new(ui),
                        bit,
                    }));
                }
            }
            let s0 = t.switches.len() as u32;
            for &(kind, a, b, ctl) in sws {
                if let Some(c) = ctl {
                    cs.push((
                        c.sig,
                        svsim_mir::net::sens_pos(c.elem, c.bit),
                        CompId::new(ci),
                    ));
                }
                t.switches.push(SwitchInfo {
                    kind,
                    a: term(a),
                    b: term(b),
                    ctl,
                    inst: InstId::new(0),
                    span,
                });
            }
            t.comps.push(Component {
                nodes: n0..t.comp_nodes.len() as u32,
                switches: s0..t.switches.len() as u32,
            });
        }
        t.gate_sens = BitSensTable::from_entries(n, gs);
        t.gate_strength_sens = BitSensTable::from_entries(n, gss);
        t.comp_sens = BitSensTable::from_entries(n, cs);
        d.nets = t;
        for site in &self.forces {
            for &(sig, ..) in site {
                d.signals[sid(sig as usize)].store = StoreKind::Overridable;
            }
            let targets = site.iter().rev().map(|&(sig, lo, width)| SigPlace {
                slot: LocalSigId::new(sig as usize),
                sel: Sel {
                    elem: None,
                    bits: BitSel::Const {
                        lo: i64::from(lo),
                        width,
                    },
                },
            });
            d.specs[MirSpecId::new(0)].overrides.push(OverrideSite {
                kind: OverrideKind::Force,
                targets: targets.collect(),
                args: vec![],
                body: None,
                sens: None,
                span,
            });
        }
        if let Err(e) = verify(&d) {
            panic!("invalid MIR: {e:#?}");
        }
        d
    }
}

/// ステップ: `None` なら次へ、`Some` なら中断する (再開は次のステップ)。
pub type Step = Rc<dyn Fn(&mut RtCtx<'_>) -> Option<Suspend>>;
pub type Trace = Rc<RefCell<Vec<String>>>;

pub struct StepBackend {
    pub progs: Vec<Vec<Step>>,
}

impl Backend for StepBackend {
    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend {
        loop {
            let top = cx.top(th).clone();
            let CodeRef::Proc(p) = top.code else {
                unreachable!()
            };
            let pc = top.resume.index();
            let Some(step) = self.progs[p.index()].get(pc).cloned() else {
                return Suspend::Done;
            };
            cx.set_resume(th, BlockId::new(pc + 1));
            if let Some(s) = step(cx) {
                return s;
            }
        }
    }
    fn run_func(
        &mut self,
        _f: FuncId,
        _inst: InstId,
        _frame: FrameRef,
        _cx: &mut RtCtx<'_>,
    ) -> Result<FuncOutcome, RuntimeError> {
        unreachable!()
    }
}

pub fn step(f: impl Fn(&mut RtCtx<'_>) -> Option<Suspend> + 'static) -> Step {
    Rc::new(f)
}

/// 遅延。
pub fn delay(ticks: u64) -> Step {
    step(move |_| Some(Suspend::Delay { ticks }))
}

/// 感度 `s` を待つ。
pub fn wait(s: usize) -> Step {
    step(move |_| {
        Some(Suspend::Wait {
            sens: SensId::new(s),
        })
    })
}

/// 信号のビット範囲に (aval, bval) を書く (幅 ≤ 64)。
pub fn put(cx: &mut RtCtx<'_>, sig: usize, lo: u32, w: u32, a: u64, b: u64) {
    let mut p = ResolvedPlace::whole(cx.design(), sid(sig));
    p.bit_lo = lo;
    p.width = w;
    cx.store(p, ValueRef::new(VType::int(w, false, true), &[a, b]))
        .unwrap();
}

/// [`put`] のステップ。
pub fn st(sig: usize, lo: u32, w: u32, a: u64, b: u64) -> Step {
    step(move |cx| {
        put(cx, sig, lo, w, a, b);
        None
    })
}

/// `force` の位置 `site` ([`Nets::forces`]) を値 `v` (`0 1 x z` の列。**先頭が右辺の最下位**) で実行する。
pub fn force_str(site: usize, v: &str) -> Step {
    let w = v.len() as u32;
    let mut words = vec![0u64; 2 * w.div_ceil(64) as usize];
    let nw = words.len() / 2;
    for (i, c) in v.chars().enumerate() {
        let (a, b) = bit_of(c);
        words[i / 64] |= a << (i % 64);
        words[nw + i / 64] |= b << (i % 64);
    }
    step(move |cx| {
        let v = ValueRef::new(VType::int(w, false, true), &words);
        cx.force(InstId::new(0), OverrideSiteId::new(site), v)
            .unwrap();
        None
    })
}

/// `release` の位置 `site`。
pub fn release(site: usize) -> Step {
    step(move |cx| {
        cx.release(InstId::new(0), OverrideSiteId::new(site))
            .unwrap();
        None
    })
}

/// 1 ビットの値の文字 (`0 1 x z`) を枠・信号のビット 0 に書く。
pub fn st1(sig: usize, v: char) -> Step {
    let (a, b) = bit_of(v);
    st(sig, 0, 1, a, b)
}

pub fn bit_of(v: char) -> (u64, u64) {
    match v {
        '0' => (0, 0),
        '1' => (1, 0),
        'z' => (0, 1),
        'x' => (1, 1),
        _ => panic!("{v}"),
    }
}

/// 信号の値 (`%b`)。
pub fn bin(design: &MirDesign, arena: &svsim_common::WordArena, sig: usize) -> String {
    let i = &design.signals[sid(sig)];
    let v = ValueRef::new(i.ty, arena.slice(i.storage.off, i.ty.storage_words()));
    let l = v.logic().unwrap();
    let nw = v.words.len() / 2;
    (0..l.width())
        .rev()
        .map(|b| {
            let at = |p: usize| v.words[p + (b / 64) as usize] >> (b % 64) & 1;
            ['0', '1', 'z', 'x'][(at(0) | at(nw) << 1) as usize]
        })
        .collect()
}

/// `%v` の文字列。
pub fn pv(v: SVal) -> String {
    let mut s = String::new();
    format_strength(v, &mut s);
    s
}

/// `"<時刻> <値>/<%v>"` を記録するステップ (ビット 0 の強度)。
pub fn show(t: &Trace, sig: usize) -> Step {
    let t = t.clone();
    step(move |cx| {
        let s = format!(
            "{} {}/{}",
            cx.now(),
            bin(cx.design(), cx.arena(), sig),
            pv(cx.strength_of(sid(sig), None, 0))
        );
        t.borrow_mut().push(s);
        None
    })
}

/// 文字列を記録するステップ。
pub fn log(t: &Trace, s: &str) -> Step {
    let (t, s) = (t.clone(), s.to_string());
    step(move |cx| {
        t.borrow_mut().push(format!("{} {s}", cx.now()));
        None
    })
}

/// 信号 `sig` が変わるたびに `"<時刻> <名前>=<値>"` を記録するプロセスの本体 (感度 `sens`、最初は待つ)。
/// 1 ステップずつ戻れないので、`n` 回分を並べる。
pub fn watcher(t: &Trace, name: &str, sig: usize, sens: usize, n: usize) -> Vec<Step> {
    let mut v = Vec::new();
    for _ in 0..n {
        let (t, name) = (t.clone(), name.to_string());
        v.push(wait(sens));
        v.push(step(move |cx| {
            let s = bin(cx.design(), cx.arena(), sig);
            t.borrow_mut().push(format!("{} {name}={s}", cx.now()));
            None
        }));
    }
    v
}

pub fn sim_with(nets: &Nets, progs: Vec<Vec<Step>>, order: SchedOrder) -> Simulation<StepBackend> {
    Simulation::new(
        Arc::new(nets.build()),
        StepBackend { progs },
        SimOptions {
            sched_order: order,
            ..SimOptions::default()
        },
        Box::new(MemorySink::new()),
    )
}

pub fn sim(nets: &Nets, progs: Vec<Vec<Step>>) -> Simulation<StepBackend> {
    sim_with(nets, progs, SchedOrder::Fifo)
}

pub fn trace() -> Trace {
    Rc::new(RefCell::new(Vec::new()))
}

/// 最後まで実行する (正常に事象が無くなること)。
pub fn run_ok(s: &mut Simulation<StepBackend>) -> SimResult {
    let r = s.run();
    assert_eq!(r.reason, ExitReason::NoEvents);
    r
}
