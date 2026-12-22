//! M2-T14b: 乱数の Verilog の双方向のスイッチ網を、参照モデル `svsim_logic_ref::settle_network` と照合する
//! (IEEE 1800-2023 §28.8、§28.13、§28.14、§6.6.4。M2 plan.md §4.9)。
//!
//! 6 種類のスイッチを、最上位・子 (連結か名前だけの `inout` ポート)・孫 (ポートの部分選択) に混ぜて置き、節点は
//! スカラ・ベクタのビット・子の中のネット (階層名) に散らす。駆動は連続代入・`pullup`/`pulldown`・ゲート・MOS。ネットの種別、駆動強度、`force`/`release`、
//! `trireg` の電荷も混ぜる。1 刻みごとに入力を 1 つだけ変え、落ち着いた後の強度付きの値を全節点で比べる。
//!
//! 参照モデルに渡す網は、生成したときの表 (どの節点とどの節点を何でつないだか) から直接作る。sema・elab・mirgen の
//! 結果は使わない。値を読む場所だけは MIR の表から引く。
//!
//! - **`trireg` のある設計**: 途中の状態で電荷が変わりうるので、レジスタは 1 か所だけで使い、x から始める。
//! - **網の節点が制御するスイッチ**のある設計: 落ち着いた値を制御に入れた網の解が、その値と一致すること。
//!   発振して `RT0002` で止まった設計は、そこで照合をやめる。
//!
//! 環境変数 `SVSIM_SWITCH_RANDOM` に設計の数を入れると、長い照合ができる。

mod design_util;

use std::fmt::Write as _;
use std::sync::Arc;

use design_util::{Gen, gen_full};
use svsim_logic_ref::strength::{
    RefGateFn, RefSVal, RefStrength, RefWired, from_logic, gate_bufif, gate_mos, gate_nary, resolve,
};
use svsim_logic_ref::switch_net::{RefNetNode, RefSwitch, RefSwitchKind, settle_network_detail};
use svsim_logic_ref::value::RefLogic;
use svsim_runtime::{ExitReason, MemorySink, RuntimeError, SchedOrder, SimOptions, Simulation};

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
    /// `0..n`。
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    /// `pct` % の確率で真。
    fn pct(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
}

const KINDS: [&str; 9] = [
    "wire", "tri", "wand", "wor", "tri0", "tri1", "supply0", "supply1", "trireg",
];

/// ネットの宣言 1 個 (節点 `first..first + width`)。
struct Group {
    kind: &'static str,
    /// `trireg` の電荷強度の綴り。
    cap: &'static str,
    first: usize,
    width: usize,
    /// 範囲の無い宣言。
    scalar: bool,
    /// `[0:w-1]` の向き。
    ascending: bool,
    /// 子のインスタンスの中の宣言 (最上位からは階層名で指す)。
    in_child: bool,
}

impl Group {
    fn trireg(&self) -> bool {
        self.kind == "trireg"
    }
    fn decl(&self, g: usize) -> String {
        let range = match (self.scalar, self.ascending) {
            (true, _) => String::new(),
            (false, false) => format!(" [{}:0]", self.width - 1),
            (false, true) => format!(" [0:{}]", self.width - 1),
        };
        format!("{}{}{range} n{g};", self.kind, self.cap)
    }
    fn name(&self, g: usize) -> String {
        match self.in_child {
            true => format!("h{g}.n{g}"),
            false => format!("n{g}"),
        }
    }
    /// 宣言の添字 (`lsb` は最下位からの位置)。
    fn index(&self, lsb: usize) -> usize {
        match self.ascending {
            true => self.width - 1 - lsb,
            false => lsb,
        }
    }
}

/// 値を変えられるもの。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ctl {
    /// `tran`/`rtran` (制御なし)。
    None,
    Const(RefLogic),
    /// レジスタ (`true` なら反転して使う)。
    Reg(usize, bool),
    /// 節点の値。
    Node(usize),
}

struct Switch {
    kind: RefSwitchKind,
    a: usize,
    b: usize,
    ctl: Ctl,
}

/// 駆動するゲート (§28.4〜§28.7、§28.13、§28.14)。データの入力は [`Drive::src`]。
#[derive(Clone, Copy)]
enum DriveGate {
    Bufif1,
    Notif0,
    Nmos,
    Rpmos,
    Nand,
    Xor,
}

impl DriveGate {
    const ALL: [DriveGate; 6] = [
        DriveGate::Bufif1,
        DriveGate::Notif0,
        DriveGate::Nmos,
        DriveGate::Rpmos,
        DriveGate::Nand,
        DriveGate::Xor,
    ];
    fn name(self) -> &'static str {
        match self {
            DriveGate::Bufif1 => "bufif1",
            DriveGate::Notif0 => "notif0",
            DriveGate::Nmos => "nmos",
            DriveGate::Rpmos => "rpmos",
            DriveGate::Nand => "nand",
            DriveGate::Xor => "xor",
        }
    }
    /// 駆動強度を書けるか (MOS は書けない。A.3.1)。
    fn has_strength(self) -> bool {
        !matches!(self, DriveGate::Nmos | DriveGate::Rpmos)
    }
    /// データ `v`、制御 (か 2 つ目の入力) `c` の出力。入力はレジスタなので strong。
    fn out(self, v: RefLogic, c: RefLogic, s0: RefStrength, s1: RefStrength) -> RefSVal {
        let data = from_logic(v, RefStrength::Strong, RefStrength::Strong);
        match self {
            DriveGate::Bufif1 => gate_bufif(false, true, v, c, s0, s1),
            DriveGate::Notif0 => gate_bufif(true, false, v, c, s0, s1),
            DriveGate::Nmos => gate_mos(true, false, data, c),
            DriveGate::Rpmos => gate_mos(false, true, data, c),
            DriveGate::Nand => from_logic(gate_nary(RefGateFn::Nand, &[v, c]), s0, s1),
            DriveGate::Xor => from_logic(gate_nary(RefGateFn::Xor, &[v, c]), s0, s1),
        }
    }
}

/// 節点 `node` への駆動 1 ビット。
struct Drive {
    node: usize,
    s0: RefStrength,
    s1: RefStrength,
    /// レジスタか、定数。
    src: Result<usize, RefLogic>,
    /// ゲートの出力なら、その種類と 2 つ目の入力のレジスタ。
    gate: Option<(DriveGate, usize)>,
}

#[derive(Default)]
struct Design {
    groups: Vec<Group>,
    /// 節点 → (宣言, 最下位からの位置)。
    nodes: Vec<(usize, usize)>,
    switches: Vec<Switch>,
    drives: Vec<Drive>,
    n_regs: usize,
    /// 節点の値が見えるはずのほかの名前: (インスタンス, ネット, 最下位からの位置, 節点)。
    aliases: Vec<(String, String, usize, usize)>,
    modules: String,
    items: String,
}

impl Design {
    fn node_expr(&self, n: usize) -> String {
        let (g, lsb) = self.nodes[n];
        let gr = &self.groups[g];
        match gr.scalar {
            true => gr.name(g),
            false => format!("{}[{}]", gr.name(g), gr.index(lsb)),
        }
    }
    fn reg(&mut self) -> usize {
        self.n_regs += 1;
        self.n_regs - 1
    }
    fn has_trireg(&self) -> bool {
        self.groups.iter().any(Group::trireg)
    }
}

fn keyword(s: RefStrength, one: bool) -> String {
    let n = match s {
        RefStrength::Supply => "supply",
        RefStrength::Strong => "strong",
        RefStrength::Pull => "pull",
        RefStrength::Weak => "weak",
        _ => "highz",
    };
    format!("{n}{}", u8::from(one))
}

fn switch_name(k: RefSwitchKind) -> &'static str {
    match k {
        RefSwitchKind::Tran => "tran",
        RefSwitchKind::Rtran => "rtran",
        RefSwitchKind::Tranif0 => "tranif0",
        RefSwitchKind::Tranif1 => "tranif1",
        RefSwitchKind::Rtranif0 => "rtranif0",
        RefSwitchKind::Rtranif1 => "rtranif1",
    }
}

fn bit(v: RefLogic) -> &'static str {
    match v {
        RefLogic::Zero => "1'b0",
        RefLogic::One => "1'b1",
        RefLogic::X => "1'bx",
        RefLogic::Z => "1'bz",
    }
}

fn invert(v: RefLogic) -> RefLogic {
    match v {
        RefLogic::Zero => RefLogic::One,
        RefLogic::One => RefLogic::Zero,
        _ => RefLogic::X,
    }
}

const LEVELS: [RefStrength; 4] = [
    RefStrength::Supply,
    RefStrength::Strong,
    RefStrength::Pull,
    RefStrength::Weak,
];

fn generate(r: &mut Rng) -> Design {
    let mut d = Design::default();
    let feedback = r.pct(20);
    let trireg = !feedback && r.pct(35);
    let n_nodes = 2 + r.below(if trireg { 3 } else { 5 });
    // ---- 宣言 ----
    while d.nodes.len() < n_nodes {
        let width = (1 + r.below(3)).min(n_nodes - d.nodes.len());
        let kind = match r.below(10) {
            0..=3 => "wire",
            _ => r.pick(&KINDS[..if trireg { 9 } else { 8 }]),
        };
        let g = Group {
            kind,
            cap: match kind {
                "trireg" => r.pick(&["", " (small)", " (medium)", " (large)"]),
                _ => "",
            },
            first: d.nodes.len(),
            width,
            scalar: width == 1 && r.pct(70),
            ascending: r.pct(30),
            in_child: r.pct(20),
        };
        let id = d.groups.len();
        d.nodes.extend((0..width).map(|b| (id, b)));
        let decl = g.decl(id);
        if g.in_child {
            let _ = writeln!(d.modules, "module hold{id}; {decl} endmodule");
            let _ = writeln!(d.items, "  hold{id} h{id}();");
        } else {
            let _ = writeln!(d.items, "  {decl}");
        }
        d.groups.push(g);
    }
    // ---- 駆動 ----
    // 引き分けが多く出るように、使う強さを絞る。
    let levels: Vec<RefStrength> = (0..1 + r.below(3)).map(|_| r.pick(&LEVELS)).collect();
    for g in 0..d.groups.len() {
        for _ in 0..r.below(3) {
            let (first, width) = (d.groups[g].first, d.groups[g].width);
            let (s0, s1) = match r.below(8) {
                0 => (RefStrength::HighZ, r.pick(&levels)),
                1 => (r.pick(&levels), RefStrength::HighZ),
                2 | 3 => (r.pick(&levels), r.pick(&levels)),
                _ => (levels[0], levels[0]),
            };
            let st = format!("({}, {})", keyword(s0, false), keyword(s1, true));
            let node = first + r.below(width);
            if r.pct(15) {
                let (one, s) = (r.pct(50), r.pick(&levels));
                let v = if one { RefLogic::One } else { RefLogic::Zero };
                let pull = if one { "pullup" } else { "pulldown" };
                let e = d.node_expr(node);
                let _ = writeln!(d.items, "  {pull} ({}) ({e});", keyword(s, one));
                d.drives.push(Drive {
                    node,
                    s0: s,
                    s1: s,
                    src: Err(v),
                    gate: None,
                });
            } else if width > 1 && r.pct(50) {
                // ベクタの全体。右辺はビットごとのレジスタの連結 (最上位が先)。
                let regs: Vec<usize> = (0..width).map(|_| d.reg()).collect();
                let rhs: Vec<String> = regs.iter().rev().map(|k| format!("r{k}")).collect();
                let name = d.groups[g].name(g);
                let _ = writeln!(d.items, "  assign {st} {name} = {{{}}};", rhs.join(", "));
                for (b, k) in regs.into_iter().enumerate() {
                    d.drives.push(Drive {
                        node: first + b,
                        s0,
                        s1,
                        src: Ok(k),
                        gate: None,
                    });
                }
            } else {
                let k = d.reg();
                let e = d.node_expr(node);
                if r.pct(45) {
                    // ゲートの出力を網の節点に直接つなぐ。
                    let c = d.reg();
                    let gate = r.pick(&DriveGate::ALL);
                    let st = if gate.has_strength() { &st } else { "" };
                    let _ = writeln!(d.items, "  {} {st} ({e}, r{k}, r{c});", gate.name());
                    d.drives.push(Drive {
                        node,
                        s0,
                        s1,
                        src: Ok(k),
                        gate: Some((gate, c)),
                    });
                    continue;
                }
                if r.pct(25) {
                    // 子のポートを通した駆動。
                    let m = d.drives.len();
                    let _ = writeln!(
                        d.modules,
                        "module drv{m}(inout p, input v); assign {st} p = v; endmodule"
                    );
                    let _ = writeln!(d.items, "  drv{m} d{m}(.p({e}), .v(r{k}));");
                    d.aliases
                        .push((format!("top.d{m}"), "p".to_owned(), 0, node));
                } else {
                    let _ = writeln!(d.items, "  assign {st} {e} = r{k};");
                }
                d.drives.push(Drive {
                    node,
                    s0,
                    s1,
                    src: Ok(k),
                    gate: None,
                });
            }
        }
    }
    // ---- スイッチ ----
    let mut shared: Vec<usize> = Vec::new();
    let n_sw = 1 + r.below(if trireg { 5 } else { 7 });
    while d.switches.len() < n_sw {
        // 1 つの子に入れるスイッチの数 (0 なら最上位に直接)。
        let depth = r.below(3);
        let count = if depth == 0 { 1 } else { 1 + r.below(3) };
        // ポートの各ビットにつなぐ節点 (最下位が先)。名前だけの接続か、連結。
        let whole = r.pct(30).then(|| r.below(d.groups.len()));
        let port: Vec<usize> = match whole {
            Some(g) => (d.groups[g].first..d.groups[g].first + d.groups[g].width).collect(),
            None => {
                let mut v: Vec<usize> = (0..n_nodes).collect();
                for i in (1..v.len()).rev() {
                    v.swap(i, r.below(i + 1));
                }
                v.truncate(1 + r.below(n_nodes));
                v
            }
        };
        let u = d.switches.len();
        let mut body = String::new();
        let mut ctls: Vec<String> = Vec::new();
        for k in 0..count {
            let kind = r.pick(&RefSwitchKind::ALL);
            let (pa, pb) = match depth {
                0 => (r.below(n_nodes), r.below(n_nodes)),
                _ => (r.below(port.len()), r.below(port.len())),
            };
            let (a, b) = match depth {
                0 => (pa, pb),
                _ => (port[pa], port[pb]),
            };
            let tran = matches!(kind, RefSwitchKind::Tran | RefSwitchKind::Rtran);
            let ctl = if tran {
                Ctl::None
            } else if feedback && r.pct(60) {
                Ctl::Node(r.below(n_nodes))
            } else if r.pct(10) {
                Ctl::Const(r.pick(&[RefLogic::Zero, RefLogic::One, RefLogic::X, RefLogic::Z]))
            } else if !trireg && !shared.is_empty() && r.pct(40) {
                Ctl::Reg(r.pick(&shared), r.pct(30))
            } else {
                let k = d.reg();
                shared.push(k);
                Ctl::Reg(k, r.pct(30))
            };
            let expr = match ctl {
                Ctl::None => String::new(),
                Ctl::Const(v) => bit(v).to_owned(),
                Ctl::Reg(k, inv) => format!("{}r{k}", if inv { "~" } else { "" }),
                Ctl::Node(n) => d.node_expr(n),
            };
            d.switches.push(Switch { kind, a, b, ctl });
            let name = switch_name(kind);
            if depth == 0 {
                let (a, b) = (d.node_expr(a), d.node_expr(b));
                let c = if tran {
                    String::new()
                } else {
                    format!(", {expr}")
                };
                let _ = writeln!(d.items, "  {name} ({a}, {b}{c});");
                continue;
            }
            let c = match tran {
                true => String::new(),
                false => {
                    ctls.push(expr);
                    format!(", c[{}]", ctls.len() - 1)
                }
            };
            if depth == 2 && pa != pb && r.pct(60) {
                // 孫: 端子ごとのポートに、ポートの 1 ビットをつなぐ。
                let (cp, cn) = match tran {
                    true => (String::new(), String::new()),
                    false => (", input c".to_owned(), ", c".to_owned()),
                };
                let _ = writeln!(
                    d.modules,
                    "module leaf{u}_{k}(inout x, inout y{cp}); {name} (x, y{cn}); endmodule"
                );
                let _ = write!(body, " leaf{u}_{k} g{k}(p[{pa}], p[{pb}]{c});");
                for (n, node) in [("x", a), ("y", b)] {
                    let inst = format!("top.u{u}.g{k}");
                    d.aliases.push((inst, n.to_owned(), 0, node));
                }
            } else {
                let _ = write!(body, " {name} (p[{pa}], p[{pb}]{c});");
            }
        }
        if depth == 0 {
            continue;
        }
        let actual = match whole {
            Some(g) => d.groups[g].name(g),
            None => {
                let v: Vec<String> = port.iter().rev().map(|&n| d.node_expr(n)).collect();
                format!("{{{}}}", v.join(", "))
            }
        };
        let (cp, ca) = match ctls.len() {
            0 => (String::new(), String::new()),
            n => {
                ctls.reverse();
                (
                    format!(", input [{}:0] c", n - 1),
                    format!(", .c({{{}}})", ctls.join(", ")),
                )
            }
        };
        let hi = port.len() - 1;
        let _ = writeln!(
            d.modules,
            "module sw{u}(inout [{hi}:0] p{cp});{body} endmodule"
        );
        let _ = writeln!(d.items, "  sw{u} u{u}(.p({actual}){ca});");
        for (b, &n) in port.iter().enumerate() {
            d.aliases.push((format!("top.u{u}"), "p".to_owned(), b, n));
        }
    }
    d
}

/// 入力の変化 1 つ。
#[derive(Clone, Copy)]
enum Step {
    Set(usize, RefLogic),
    Force(usize, RefLogic),
    Release(usize),
}

struct State {
    regs: Vec<RefLogic>,
    forced: Vec<Option<RefLogic>>,
    held: Vec<RefLogic>,
}

fn capacity(cap: &str) -> i8 {
    match cap {
        " (small)" => 1,
        " (large)" => 4,
        _ => 2,
    }
}

/// 参照モデルの節点。
fn ref_nodes(d: &Design, st: &State) -> Vec<RefNetNode> {
    let own = |n: usize| {
        let g = &d.groups[d.nodes[n].0];
        let wired = match g.kind {
            "wand" => RefWired::Wand,
            "wor" => RefWired::Wor,
            _ => RefWired::Wire,
        };
        let mut v: Vec<RefSVal> = d
            .drives
            .iter()
            .filter(|x| x.node == n)
            .map(|x| {
                let v = x.src.map_or_else(|v| v, |k| st.regs[k]);
                match x.gate {
                    Some((g, c)) => g.out(v, st.regs[c], x.s0, x.s1),
                    None => from_logic(v, x.s0, x.s1),
                }
            })
            .collect();
        match g.kind {
            "tri0" => v.push(RefSVal::point(false, RefStrength::Pull)),
            "tri1" => v.push(RefSVal::point(true, RefStrength::Pull)),
            "supply0" => v.push(RefSVal::point(false, RefStrength::Supply)),
            "supply1" => v.push(RefSVal::point(true, RefStrength::Supply)),
            _ => {}
        }
        RefNetNode {
            kind: wired,
            own: resolve(wired, &v),
            charge: g.trireg().then(|| (capacity(g.cap), st.held[n])),
            forced: st.forced[n],
        }
    };
    (0..d.nodes.len()).map(own).collect()
}

/// 生成した表でつながる節点の組ごとに、参照モデルで解く (総当たりの大きさを抑える)。戻り値は (値, 次の電荷)。
/// 総当たりが大きすぎれば `None`。
fn ref_solve(
    d: &Design,
    nodes: &[RefNetNode],
    ctl: impl Fn(Ctl) -> RefLogic,
) -> Option<Vec<(RefSVal, Option<RefLogic>)>> {
    let n = nodes.len();
    let mut part: Vec<usize> = (0..n).collect();
    for s in &d.switches {
        let (x, y) = (part[s.a], part[s.b]);
        part.iter_mut().filter(|p| **p == y).for_each(|p| *p = x);
    }
    let mut out = vec![(RefSVal::HIZ, None); n];
    for root in 0..n {
        let ids: Vec<usize> = (0..n).filter(|&i| part[i] == root).collect();
        if ids.is_empty() {
            continue;
        }
        let at = |x: usize| ids.iter().position(|&i| i == x).expect("in this part");
        let ns: Vec<RefNetNode> = ids.iter().map(|&i| nodes[i]).collect();
        let ss: Vec<RefSwitch> = d
            .switches
            .iter()
            .filter(|s| part[s.a] == root)
            .map(|s| RefSwitch {
                kind: s.kind,
                a: at(s.a),
                b: at(s.b),
                ctl: ctl(s.ctl),
            })
            .collect();
        let points = |x: &RefNetNode| match x.forced {
            Some(RefLogic::X) => 2u64,
            Some(_) => 1,
            None if x.own.is_point() => 1,
            None => 3,
        };
        let unknown = ss.iter().filter(|s| s.kind.conduction(s.ctl).is_none());
        let worlds = ns.iter().map(points).product::<u64>() << unknown.count();
        if worlds > 20_000 {
            return None;
        }
        let r = settle_network_detail(&ns, &ss);
        for (k, &i) in ids.iter().enumerate() {
            out[i] = (r.values[k], r.held[k]);
        }
    }
    Some(out)
}

/// 信号 `net` (インスタンス `hier`) のビットの 4 値と、網の節点なら強度の面の値 (下端 + 上端 << 4)。
fn read(g: &Gen, words: &[u64], hier: &str, net: &str, b: usize) -> (RefLogic, Option<u8>) {
    let m = g.d();
    let sig = g.sig(hier, net);
    let info = &m.signals[sig];
    let nw = info.ty.width().unwrap().div_ceil(64) as usize;
    let off = info.storage.off.0 as usize + b / 64;
    let (a, x) = (words[off] >> (b % 64) & 1, words[off + nw] >> (b % 64) & 1);
    let v = match (a, x) {
        (0, 0) => RefLogic::Zero,
        (1, 0) => RefLogic::One,
        (0, _) => RefLogic::Z,
        _ => RefLogic::X,
    };
    let segs = info.net.as_ref().map(|n| m.nets.segs_of(&n.segs));
    let seg = segs.and_then(|s| {
        s.iter()
            .find(|s| (s.sig_bit_lo..s.sig_bit_lo + s.width).contains(&(b as u32)))
    });
    let strength = seg.and_then(|s| {
        let u = &m.nets.units[s.unit];
        u.comp?;
        let at = (s.unit_bit_lo + (b as u32 - s.sig_bit_lo)) as usize;
        let w = words[u.strength_off?.0 as usize + at / 8];
        Some((w >> (8 * (at % 8))) as u8)
    });
    (v, strength)
}

/// 結果の集計。
#[derive(Default, Debug)]
struct Tally {
    checked: usize,
    skipped: usize,
    oscillated: usize,
    in_network: usize,
    rails: usize,
}

fn check(seed: u64, tally: &mut Tally) {
    let mut r = Rng(seed);
    let d = generate(&mut r);
    let n = d.nodes.len();
    let trireg = d.has_trireg();
    // ---- 入力の列 ----
    let value = |r: &mut Rng| match r.below(10) {
        0..=3 => RefLogic::Zero,
        4..=7 => RefLogic::One,
        8 => RefLogic::X,
        _ => RefLogic::Z,
    };
    let forces = r.pct(40);
    let mut steps: Vec<Step> = Vec::new();
    let mut forced: Vec<usize> = Vec::new();
    if trireg {
        // x から始めて、1 つずつ値を決める。
        steps.extend((0..d.n_regs).map(|k| Step::Set(k, value(&mut r))));
    }
    for _ in 0..10 {
        if forces && r.pct(40) {
            if !forced.is_empty() && r.pct(60) {
                let k = r.below(forced.len());
                steps.push(Step::Release(forced.swap_remove(k)));
            } else {
                let k = r.below(n);
                if !forced.contains(&k) {
                    forced.push(k);
                }
                steps.push(Step::Force(k, value(&mut r)));
            }
        } else if d.n_regs > 0 {
            steps.push(Step::Set(r.below(d.n_regs), value(&mut r)));
        }
    }
    // ---- ソース ----
    let mut src = format!("{}module top;\n", d.modules);
    let mut st = State {
        regs: vec![RefLogic::X; d.n_regs],
        forced: vec![None; n],
        held: vec![RefLogic::X; n],
    };
    for k in 0..d.n_regs {
        if !trireg {
            st.regs[k] = value(&mut r);
        }
        let _ = writeln!(src, "  reg r{k} = {};", bit(st.regs[k]));
    }
    let _ = writeln!(src, "{}  initial begin", d.items);
    for s in &steps {
        let _ = match *s {
            Step::Set(k, v) => writeln!(src, "    #10 r{k} = {};", bit(v)),
            Step::Force(k, v) => writeln!(src, "    #10 force {} = {};", d.node_expr(k), bit(v)),
            Step::Release(k) => writeln!(src, "    #10 release {};", d.node_expr(k)),
        };
    }
    src.push_str("  end\nendmodule\n");

    // ---- 実行 ----
    let g = gen_full(&src);
    g.assert_verified();
    let t = &g.d().nets;
    tally.in_network += usize::from(!t.comps.is_empty());
    tally.rails += t
        .switches
        .iter()
        .filter(|s| {
            [s.a, s.b]
                .iter()
                .any(|x| matches!(x, svsim_mir::SwitchTerm::Rail { .. }))
        })
        .count();
    let orders = [
        SchedOrder::Fifo,
        SchedOrder::Reverse,
        SchedOrder::Shuffle { seed },
    ];
    let mut sims: Vec<_> = orders
        .into_iter()
        .map(|sched_order| {
            Simulation::new(
                Arc::new(g.d().clone()),
                svsim_interp::exec::Interp::default(),
                SimOptions {
                    sched_order,
                    max_delta: 5_000,
                    ..SimOptions::default()
                },
                Box::new(MemorySink::new()),
            )
        })
        .collect();
    let feedback = d.switches.iter().any(|s| matches!(s.ctl, Ctl::Node(_)));
    for k in 0..=steps.len() {
        if let Some(s) = k.checked_sub(1).map(|k| steps[k]) {
            match s {
                Step::Set(k, v) => st.regs[k] = v,
                Step::Force(k, v) => st.forced[k] = Some(v),
                Step::Release(k) => {
                    // §4.9.6: 上書きの最後の値を電荷として保つ (z なら x)。
                    let v = st.forced[k].take();
                    st.held[k] = v.filter(|v| *v != RefLogic::Z).unwrap_or(RefLogic::X);
                }
            }
        }
        let nodes = ref_nodes(&d, &st);
        // 制御が節点なら実行順ごとに違う状態に落ち着きうるので、期待値も実行順ごとに作る。
        let mut want: Option<Vec<(RefSVal, Option<RefLogic>)>> = None;
        for (sim, order) in sims.iter_mut().zip(orders) {
            let res = sim.run_until(k as u64 * 10 + 5);
            if let ExitReason::Error(e) = &res.reason {
                assert!(
                    feedback && matches!(e, RuntimeError::ActiveLimit { .. }),
                    "seed {seed} step {k} {order:?}: {e:?}\n{src}"
                );
                tally.oscillated += 1;
                return;
            }
            let words = sim.arena().words();
            let node = |i: usize| {
                let (gi, b) = d.nodes[i];
                let hier = match d.groups[gi].in_child {
                    true => format!("top.h{gi}"),
                    false => "top".to_owned(),
                };
                read(&g, words, &hier, &format!("n{gi}"), b)
            };
            if feedback || want.is_none() {
                want = ref_solve(&d, &nodes, |c| match c {
                    Ctl::None => RefLogic::X,
                    Ctl::Const(v) => v,
                    Ctl::Reg(k, false) => st.regs[k],
                    Ctl::Reg(k, true) => invert(st.regs[k]),
                    Ctl::Node(i) => node(i).0,
                });
            }
            let Some(want) = &want else {
                tally.skipped += 1;
                if trireg {
                    return; // 次の電荷が分からない
                }
                break;
            };
            let at = || format!("seed {seed} step {k} {order:?}\n{src}\n{want:?}");
            for (i, (w, _)) in want.iter().enumerate() {
                let (v, s) = node(i);
                assert_eq!(v, w.to_logic(), "node {i}: {}", at());
                if let Some(s) = s {
                    assert_eq!(s, w.plan_lo() | w.plan_hi() << 4, "node {i}: {}", at());
                }
            }
            for (inst, net, b, i) in &d.aliases {
                let v = read(&g, words, inst, net, *b).0;
                assert_eq!(v, want[*i].0.to_logic(), "{inst}.{net}[{b}]: {}", at());
            }
            tally.checked += 1;
        }
        if let Some(w) = &want {
            for (h, (_, new)) in st.held.iter_mut().zip(w) {
                *h = new.unwrap_or(*h);
            }
        }
    }
}

#[test]
fn random_switch_networks_match_the_reference_model() {
    let n = std::env::var("SVSIM_SWITCH_RANDOM")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(400);
    let mut t = Tally::default();
    for seed in 0..n {
        check(seed, &mut t);
    }
    println!("{n} designs: {t:?}");
    // 生成が偏って照合しなくなったら気付くように。
    assert!(t.checked as u64 > n * 15, "{t:?}");
    assert!(
        t.in_network as u64 > n / 2 && t.rails as u64 > n / 10,
        "{t:?}"
    );
}
