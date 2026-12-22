//! 回路の記述 (トランジスタとゲートの列) を MIR に組み、`名前=値 : 名前...` の行の列で動かす。

use super::*;
use svsim_logic::strength::Strength::*;

pub const W: ResKind = ResKind::Wire;

/// 節点の並べ方。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    Scalar,
    Up,
    Down,
}

/// 組んだ回路。名前で信号を引く。
pub struct Circuit {
    pub nets: Nets,
    /// 節点と入力の (名前、信号、ビット)。
    pub names: Vec<(String, usize, u32)>,
    /// ドライバの (節点の名前、枠)。
    pub drivers: Vec<(String, u32)>,
}

/// `groups` = 節点の組 (種類、名前の列)、`inputs` = 入力の変数、`drivers` = 強度 strong のドライバを持つ節点、
/// `devices` = トランジスタ `"<種類> <端子> <端子> <制御>"` の `;` 区切り。種類 `n`/`p` は `tranif1`/`tranif0`、
/// `N`/`P` は `rtranif1`/`rtranif0`。端子 `vdd`/`gnd` は電源。
pub fn circuit(
    groups: &[(ResKind, &str)],
    inputs: &str,
    drivers: &str,
    devices: &str,
    layout: Layout,
) -> Circuit {
    let mut spec = Spec::default();
    let mut names = vec![];
    for i in inputs.split_whitespace() {
        names.push((i.to_string(), names.len(), 0));
        spec = spec.var(L1);
    }
    let supply = names.len();
    let mut units = vec![];
    for sup in [ResKind::Supply0, ResKind::Supply1] {
        spec = spec.sig(SignalKind::Net, L1);
        let sig = (supply + units.len()) as u32;
        units.push(Unit::new(sup, ResMode::Strength, 1, sig, 0));
    }
    let mut next = supply + 2;
    let mut nodes: Vec<(String, usize)> = vec![]; // (名前, 単位)。番号順 = 単位とビットの順
    for &(kind, group) in groups {
        let mut group: Vec<&str> = group.split_whitespace().collect();
        if layout == Layout::Down {
            group.reverse();
        }
        let each = if layout == Layout::Scalar {
            1
        } else {
            group.len()
        };
        for net in group.chunks(each) {
            spec = spec.sig(SignalKind::Net, VType::int(each as u32, false, true));
            for (bit, name) in net.iter().enumerate() {
                nodes.push((name.to_string(), units.len()));
                names.push((name.to_string(), next, bit as u32));
            }
            let u = Unit::new(kind, ResMode::Strength, each as u32, next as u32, 0);
            units.push(u);
            next += 1;
        }
    }
    let node = |name: &str| nodes.iter().position(|n| n.0 == name);
    let place = |name: &str| {
        let n = names.iter().find(|n| n.0 == name);
        n.map(|n| (n.1, n.2)).unwrap_or_else(|| panic!("{name}"))
    };

    // 網 = 節点どうしのスイッチと、同じ単位のビットでつながった成分。
    let devs: Vec<Vec<&str>> = devices
        .split(';')
        .map(|d| d.split_whitespace().collect())
        .collect();
    let mut comp: Vec<usize> = nodes.iter().map(|n| n.1).collect();
    for d in &devs {
        if let (Some(a), Some(b)) = (node(d[1]), node(d[2])) {
            let (keep, gone) = (comp[a].min(comp[b]), comp[a].max(comp[b]));
            for c in &mut comp {
                if *c == gone {
                    *c = keep;
                }
            }
        }
    }
    let mut ids = comp.clone();
    ids.sort_unstable();
    ids.dedup();
    let comp: Vec<usize> = comp.iter().map(|c| ids.binary_search(c).unwrap()).collect();
    let mut nets = Nets::new(spec.initial());
    nets.comps = vec![vec![]; ids.len()];
    for d in &devs {
        let c = comp[node(d[1]).or(node(d[2])).unwrap()];
        let term = |name: &str| match name {
            "gnd" => rail(0, 0),
            "vdd" => rail(1, 0),
            _ => {
                let i = node(name).unwrap_or_else(|| panic!("{name}"));
                (0..i).filter(|&j| comp[j] == c).count() as u32
            }
        };
        let kind = SwitchKind::Tranif {
            ctl_high: d[0].eq_ignore_ascii_case("n"),
            resistive: d[0] == "N" || d[0] == "P",
        };
        let (sig, bit) = place(d[3]);
        let ctl = Some(SwitchCtl {
            sig: sid(sig),
            elem: None,
            bit,
        });
        nets.comps[c].push((kind, term(d[1]), term(d[2]), ctl));
    }
    for (i, n) in nodes.iter().enumerate() {
        units[n.1].comp = Some(comp[i] as u32);
    }
    let mut slots = vec![];
    for name in drivers.split_whitespace() {
        let (sig, bit) = place(name);
        let k = nets.slot(sig as u32, ST);
        nets.slots[k as usize].bits = Some((bit, bit + 1));
        units[nodes[node(name).unwrap()].1].taps.push((k, 0));
        slots.push((name.to_string(), k));
    }
    nets.units = units;
    Circuit {
        nets,
        names,
        drivers: slots,
    }
}

impl Circuit {
    /// 1 行を実行するステップ: `名前=値` (入力の変数かドライバ) を順に書き、`#1` 進め、`: 名前...` の値を記録する。
    pub fn line(&self, t: &Trace, line: &str, strengths: bool) -> Vec<Step> {
        let (set, get) = line.split_once(':').unwrap_or((line, ""));
        let mut prog = vec![];
        for s in set.split_whitespace() {
            let (name, v) = s.split_once('=').unwrap();
            let v = v.chars().next().unwrap();
            let sig = match self.drivers.iter().find(|d| d.0 == name) {
                Some(d) => self.nets.slot_sig(d.1),
                None => self.names.iter().find(|n| n.0 == name).unwrap().1,
            };
            prog.push(st1(sig, v));
        }
        prog.push(delay(1));
        let get: Vec<(usize, u32)> = get
            .split_whitespace()
            .map(|g| {
                let n = self.names.iter().find(|n| n.0 == g).unwrap();
                (n.1, n.2)
            })
            .collect();
        let t = t.clone();
        prog.push(step(move |cx| {
            let text = |&(sig, bit): &(usize, u32)| {
                if strengths {
                    return pv(cx.strength_of(sid(sig), None, bit)) + " ";
                }
                let v = bin(cx.design(), cx.arena(), sig);
                v.chars().rev().nth(bit as usize).unwrap().to_string()
            };
            let s: String = get.iter().map(text).collect();
            if !s.is_empty() {
                t.borrow_mut().push(s.trim_end().to_string());
            }
            None
        }));
        prog
    }

    pub fn program(&self, t: &Trace, lines: &[&str], strengths: bool) -> Vec<Step> {
        lines
            .iter()
            .flat_map(|l| self.line(t, l, strengths))
            .collect()
    }

    /// 全部の順で走らせ、記録した値の列を `check` に渡す。
    pub fn run(&self, lines: &[&str], strengths: bool, check: impl Fn(&[String], SchedOrder)) {
        for order in orders() {
            let t = trace();
            let prog = self.program(&t, lines, strengths);
            run_ok(&mut sim_with(&self.nets, vec![prog], order));
            check(&t.borrow(), order);
        }
    }
}

pub fn orders() -> impl Iterator<Item = SchedOrder> {
    [SchedOrder::Fifo, SchedOrder::Reverse]
        .into_iter()
        .chain((0..20).map(|seed| SchedOrder::Shuffle { seed }))
}

pub const LAYOUTS: [Layout; 3] = [Layout::Scalar, Layout::Up, Layout::Down];

pub const PU: DriveStrength = DriveStrength::new(Pull, Pull);

impl Circuit {
    pub fn place(&self, name: &str) -> (usize, u32) {
        let n = self.names.iter().find(|n| n.0 == name).unwrap();
        (n.1, n.2)
    }

    /// `out` に、強度 pull で `inp` の反転を駆動するドライバの枠を足す。
    pub fn pull_slot(&mut self, out: &str) -> u32 {
        let (sig, bit) = self.place(out);
        let k = self.nets.slot(sig as u32, PU);
        self.nets.slots[k as usize].bits = Some((bit, bit + 1));
        let of = |u: &&mut Unit| u.members[0].0 == sig as u32;
        let unit = self.nets.units.iter_mut().find(of).unwrap();
        unit.taps.push((k, 0));
        k
    }

    pub fn not_gate(&mut self, out: &str, inp: &str) {
        let k = self.pull_slot(out);
        let pin = |(sig, bit), out| GatePin {
            sig: sid(sig),
            elem: None,
            bit,
            out,
            reads_strength: false,
        };
        let slot = GateOut::Slot(DrvSlotId::from_u32(k));
        let pins = vec![pin(self.place(out), Some(slot)), pin(self.place(inp), None)];
        self.nets
            .gates
            .push((GateKind::Buf { inv: true }, pins, None));
    }
}
