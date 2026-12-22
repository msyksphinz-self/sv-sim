//! M2-T14b-1-fix: 乱数の Verilog のネットを、実装と独立な素朴なモデルと照合する (IEEE 1800-2023 §6.6、§10.6、
//! §23.3.3、§28.4〜§28.12。M2 plan.md §4、§5.1)。スイッチ網は `switch_random.rs` が照合する。
//!
//! # 値の照合 (`values_match`)
//! 1〜3 段のモジュールを混ぜ、同じモジュールを何度もインスタンス化する。ポートは `inout`・`input`・`output` に
//! 部分選択・連結・式をつなぐ。連続代入 (強度つき)・ゲート・`pullup`/`pulldown`・いろいろなネットの種別と遅延を置き、
//! 子の中のタスクと最上位の階層名から `force`/`release` と手続きの `assign`/`deassign` をする。
//!
//! 期待値は、生成した表 (構文の木とポートの接続) から直接計算する: 別名を素集合でまとめ、まとめたビットごとに全部の
//! ドライバを `svsim_logic_ref::strength` の定義で解く。sema・elab・mirgen の結果は使わない。
//!
//! 期待値が 1 つに決まらない設計は作り直す: 種別の違うネットの接続、組み合わせのループ、複数のドライバを持つ変数、
//! 途中の値が電荷に残りうる `trireg` (同じ変数から 2 つの道があるもの)。幅の違うネットどうしの接続で、まだ動かせない形
//! (`UN0499`) の設計は数えて飛ばす。
//!
//! # ゲートの遅延の時刻の照合 (`gate_delays_match`)
//! `timescale` の違うモジュールの中のゲートをつなぎ、出力が変わった時刻と値を、慣性遅延 (§28.16) の
//! 事象の待ち行列 1 本のモデルと比べる。
//!
//! 長い照合は `cargo test --release -p svsim-mirgen --test net_random -- --ignored`。

mod design_util;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};
use std::fmt::Write as _;
use std::sync::Arc;

use design_util::{Gen, gen_src};
use svsim_common::diag::Severity;
use svsim_logic_ref::strength::{
    RefGateFn, RefSVal, RefStrength, RefWired, from_logic, gate_buf, gate_bufif, gate_cmos,
    gate_mos, gate_nary, resolve,
};
use svsim_logic_ref::value::RefLogic;
use svsim_runtime::{ExitReason, MemorySink, SchedOrder, SimOptions, Simulation};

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
    /// `lo..=hi`。
    fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }
    /// `pct` % の確率で真。
    fn pct(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
}

fn order(seed: u64) -> SchedOrder {
    match seed % 3 {
        0 => SchedOrder::Shuffle { seed },
        1 => SchedOrder::Reverse,
        _ => SchedOrder::Fifo,
    }
}

/// 設計を最後まで実行し、標準出力の行を返す (`$finish` の行を除く)。
fn run(g: &Gen, seed: u64, src: &str) -> Vec<String> {
    let sink = MemorySink::new();
    let opts = SimOptions {
        sched_order: order(seed),
        ..SimOptions::default()
    };
    let mut sim = Simulation::new(
        Arc::new(g.d().clone()),
        svsim_interp::exec::Interp::default(),
        opts,
        Box::new(sink.clone()),
    );
    sim.set_interner(Arc::new(g.interner.clone()));
    let r = sim.run();
    if let ExitReason::Error(e) = &r.reason {
        panic!("seed {seed}: {e:?}\n{src}");
    }
    let out = sink.stdout_string();
    let lines = out.lines().filter(|l| !l.starts_with("$finish"));
    lines.map(str::to_owned).collect()
}

/// 本体まで作って検証器を通す。前段の誤りが `UN0499` だけなら `None`、ほかの誤りなら落ちる。
fn compile(seed: u64, src: &str) -> Option<Gen> {
    let mut g = gen_src(src);
    g.gen_bodies();
    let mut errors = g.front_diags.iter().chain(&g.gen_diags);
    let mut unsupported = false;
    let ok = errors.all(|d| {
        let un = d.code.is_some_and(|c| c.0 == "UN0499");
        unsupported |= un;
        un || d.severity != Severity::Error
    });
    assert!(ok, "seed {seed}: {}\n{src}", g.dump());
    if unsupported {
        return None;
    }
    g.assert_verified();
    Some(g)
}

// ================================================================================================
// 値の照合: 設計の表
// ================================================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dir {
    /// ポートでないネット。
    Local,
    Input,
    Output,
    Inout,
    /// `initial` かタスクが書く変数。
    Driven,
}

/// 宣言。
#[derive(Clone, Debug)]
struct Decl {
    name: String,
    kind: &'static str,
    width: usize,
    lsb: usize,
    /// `[lsb:msb]` の向き。
    ascending: bool,
    /// unpacked の次元 (先頭の添字, 要素の数)。
    dim: Option<(usize, usize)>,
    dir: Dir,
    delay: Option<usize>,
}

impl Decl {
    fn new(name: String, kind: &'static str, width: usize, dir: Dir) -> Decl {
        Decl {
            name,
            kind,
            width,
            lsb: 0,
            ascending: false,
            dim: None,
            dir,
            delay: None,
        }
    }
    fn is_reg(&self) -> bool {
        self.kind == "reg"
    }
    fn elems(&self) -> usize {
        self.dim.map_or(1, |d| d.1)
    }
    fn range(&self) -> String {
        let (l, m) = (self.lsb, self.lsb + self.width - 1);
        match (self.width, self.ascending) {
            (1, _) => String::new(),
            (_, false) => format!("[{m}:{l}] "),
            (_, true) => format!("[{l}:{m}] "),
        }
    }
    /// 最下位からの位置 `b` の添字。
    fn index(&self, b: usize) -> usize {
        match self.ascending {
            true => self.lsb + self.width - 1 - b,
            false => self.lsb + b,
        }
    }
}

/// 宣言 `decl` の要素 `elem` のビット `lo..lo + width` (最下位からの位置)。
#[derive(Clone, Copy, Debug)]
struct Pick {
    decl: usize,
    elem: usize,
    lo: usize,
    width: usize,
}

/// 式。
#[derive(Clone, Debug)]
enum Ex {
    /// 定数 (最下位が先)。
    Const(Vec<RefLogic>),
    Ref(Pick),
    /// `(c ? e : z…)`。
    Tri(Pick, Box<Ex>),
    Not(Box<Ex>),
    And(Box<Ex>, Box<Ex>),
    /// `{上位, 下位}`。
    Cat(Box<Ex>, Box<Ex>),
}

impl Ex {
    fn width(&self) -> usize {
        match self {
            Ex::Const(v) => v.len(),
            Ex::Ref(p) => p.width,
            Ex::Tri(_, e) | Ex::Not(e) | Ex::And(e, _) => e.width(),
            Ex::Cat(a, b) => a.width() + b.width(),
        }
    }
    fn refs(&self, out: &mut Vec<Pick>) {
        match self {
            Ex::Const(_) => {}
            Ex::Ref(p) => out.push(*p),
            Ex::Tri(c, e) => {
                out.push(*c);
                e.refs(out);
            }
            Ex::Not(e) => e.refs(out),
            Ex::And(a, b) | Ex::Cat(a, b) => {
                a.refs(out);
                b.refs(out);
            }
        }
    }
    /// 名前だけの式 (の連結) なら、上位から並べたもの (§23.3.3.7: 左辺値としてつながる)。
    fn as_picks(&self) -> Option<Vec<Pick>> {
        match self {
            Ex::Ref(p) => Some(vec![*p]),
            Ex::Cat(a, b) => {
                let mut v = a.as_picks()?;
                v.extend(b.as_picks()?);
                Some(v)
            }
            _ => None,
        }
    }
    /// 最下位のビットが信号そのものなら、その信号のビット。
    fn low_ref(&self) -> Option<Pick> {
        match self {
            Ex::Ref(p) => Some(Pick { width: 1, ..*p }),
            Ex::Cat(_, b) => b.low_ref(),
            _ => None,
        }
    }
    /// 値 (最下位が先)。
    fn eval(&self, read: &dyn Fn(Pick) -> Vec<RefLogic>) -> Vec<RefLogic> {
        match self {
            Ex::Const(v) => v.clone(),
            Ex::Ref(p) => read(*p),
            Ex::Tri(c, e) => {
                let v = e.eval(read);
                match read(*c)[0] {
                    RefLogic::One => v,
                    RefLogic::Zero => vec![RefLogic::Z; v.len()],
                    // §11.4.11: 相手が z なので、どのビットも x。
                    _ => vec![RefLogic::X; v.len()],
                }
            }
            Ex::Not(e) => e.eval(read).into_iter().map(|b| !b).collect(),
            Ex::And(a, b) => {
                let (a, b) = (a.eval(read), b.eval(read));
                a.into_iter().zip(b).map(|(x, y)| x.and(y)).collect()
            }
            Ex::Cat(a, b) => {
                let mut v = b.eval(read);
                v.extend(a.eval(read));
                v
            }
        }
    }
}

type Str2 = (RefStrength, RefStrength);
const STRONG: Str2 = (RefStrength::Strong, RefStrength::Strong);

const GATES: [&str; 18] = [
    "and", "nand", "or", "nor", "xor", "xnor", "buf", "not", "bufif0", "bufif1", "notif0",
    "notif1", "nmos", "pmos", "rnmos", "rpmos", "cmos", "rcmos",
];

#[derive(Clone, Debug)]
struct GateItem {
    kind: &'static str,
    outs: Vec<Pick>,
    ins: Vec<Ex>,
    st: Str2,
    delay: &'static str,
}

#[derive(Clone, Debug)]
enum Item {
    Assign(Vec<Pick>, Ex, Str2),
    Gate(GateItem),
    Pull(Pick, bool),
    /// 変数のポート: `initial forever begin p = e; @(e の信号); end`。
    Follow(usize, Ex),
}

#[derive(Clone, Debug)]
enum Conn {
    Open,
    /// 左辺値 (の連結。上位が先)。
    Lval(Vec<Pick>),
    Expr(Ex),
}

/// 子の中のタスク: `force` (右辺がある) か `release`。
#[derive(Clone, Debug)]
struct Task {
    name: String,
    lhs: Vec<Pick>,
    rhs: Option<Ex>,
}

#[derive(Clone, Debug, Default)]
struct Module {
    name: String,
    /// 先頭の `ports` 個がポート。
    decls: Vec<Decl>,
    ports: usize,
    items: Vec<Item>,
    insts: Vec<(usize, String, Vec<Conn>)>,
    tasks: Vec<Task>,
    /// 変数 `lr` への手続きの `assign`・`force` の右辺 (`lq` だけを読む)。
    follow: Option<(Ex, Ex)>,
}

// ---- 表示 ----

fn index_text(r: &mut Rng, v: usize) -> String {
    match r.below(10) {
        0..=5 => v.to_string(),
        6 | 7 if v >= 1 => format!("P+{}", v - 1),
        6 | 7 => "P-1".to_owned(),
        _ if v < 8 => format!("3'd{v}"),
        _ => v.to_string(),
    }
}

fn pick_text(r: &mut Rng, ds: &[Decl], p: Pick) -> String {
    let d = &ds[p.decl];
    let mut t = d.name.clone();
    if let Some((base, _)) = d.dim {
        let _ = write!(t, "[{}]", index_text(r, base + p.elem));
    }
    if p.width == d.width {
        return t; // スカラは選択しない (§11.5.1)
    }
    let (hi, lo) = (d.index(p.lo + p.width - 1), d.index(p.lo));
    if p.width == 1 {
        let _ = write!(t, "[{}]", index_text(r, lo));
    } else if r.pct(25) {
        let _ = write!(t, "[{} +: {}]", index_text(r, hi.min(lo)), p.width);
    } else {
        let _ = write!(t, "[{}:{}]", index_text(r, hi), index_text(r, lo));
    }
    t
}

fn picks_text(r: &mut Rng, ds: &[Decl], v: &[Pick]) -> String {
    let t: Vec<String> = v.iter().map(|p| pick_text(r, ds, *p)).collect();
    match t.len() {
        1 => t.into_iter().next().unwrap(),
        _ => format!("{{{}}}", t.join(", ")),
    }
}

fn bits_text(v: &[RefLogic]) -> String {
    v.iter().rev().map(|b| b.to_char()).collect()
}

fn ex_text(r: &mut Rng, ds: &[Decl], e: &Ex) -> String {
    match e {
        Ex::Const(v) => format!("{}'b{}", v.len(), bits_text(v)),
        Ex::Ref(p) => pick_text(r, ds, *p),
        Ex::Tri(c, e) => {
            let (c, w) = (pick_text(r, ds, *c), e.width());
            format!("({c} ? {} : {{{w}{{1'bz}}}})", ex_text(r, ds, e))
        }
        Ex::Not(e) => format!("(~{})", ex_text(r, ds, e)),
        Ex::And(a, b) => format!("({} & {})", ex_text(r, ds, a), ex_text(r, ds, b)),
        Ex::Cat(a, b) => format!("{{{}, {}}}", ex_text(r, ds, a), ex_text(r, ds, b)),
    }
}

fn strength_text(s: Str2) -> String {
    let n = |s: RefStrength| match s {
        RefStrength::Supply => "supply",
        RefStrength::Strong => "strong",
        RefStrength::Pull => "pull",
        RefStrength::Weak => "weak",
        _ => "highz",
    };
    match s == STRONG {
        true => String::new(),
        false => format!("({}0, {}1) ", n(s.0), n(s.1)),
    }
}

/// モジュールの本文 (`endmodule` を除く)。
fn module_text(r: &mut Rng, mods: &[Module], m: &Module) -> String {
    let ds = &m.decls;
    let ports: Vec<&str> = ds[..m.ports].iter().map(|p| p.name.as_str()).collect();
    let mut o = match ports.is_empty() {
        true => format!("module {};\n", m.name),
        false => format!("module {}({});\n", m.name, ports.join(", ")),
    };
    o.push_str("  parameter P = 1;\n");
    for (k, d) in ds.iter().enumerate() {
        if k < m.ports {
            let dir = match d.dir {
                Dir::Input => "input",
                Dir::Output => "output",
                _ => "inout",
            };
            let _ = writeln!(o, "  {dir} {}{};", d.range(), d.name);
        }
        let delay = d.delay.map_or(String::new(), |x| format!("#{x} "));
        let dim = d
            .dim
            .map_or(String::new(), |(b, n)| format!(" [{b}:{}]", b + n - 1));
        let _ = writeln!(o, "  {} {}{delay}{}{dim};", d.kind, d.range(), d.name);
    }
    let mut v: Vec<String> = Vec::new();
    for it in &m.items {
        v.push(match it {
            Item::Assign(lhs, rhs, st) => {
                let w: usize = lhs.iter().map(|p| p.width).sum();
                let mut e = ex_text(r, ds, rhs);
                if rhs.width() != w {
                    e = format!("{{{e}}}"); // 右辺の幅を文脈で広げない
                }
                format!(
                    "  assign {}{} = {e};",
                    strength_text(*st),
                    picks_text(r, ds, lhs)
                )
            }
            Item::Gate(g) => {
                let mut t: Vec<String> = g.outs.iter().map(|p| pick_text(r, ds, *p)).collect();
                t.extend(g.ins.iter().map(|e| ex_text(r, ds, e)));
                let st = strength_text(g.st);
                format!("  {} {st}{}({});", g.kind, g.delay, t.join(", "))
            }
            Item::Pull(p, one) => {
                let k = if *one { "pullup" } else { "pulldown" };
                format!("  {k} ({});", pick_text(r, ds, *p))
            }
            Item::Follow(d, e) => {
                let mut refs = Vec::new();
                e.refs(&mut refs);
                let (n, x) = (&ds[*d].name, ex_text(r, ds, e));
                let on: Vec<String> = refs.iter().map(|p| pick_text(r, ds, *p)).collect();
                match on.is_empty() {
                    true => format!("  initial {n} = {x};"),
                    false => format!(
                        "  initial forever begin {n} = {x}; @({}); end",
                        on.join(" or ")
                    ),
                }
            }
        });
    }
    for t in &m.tasks {
        let l = picks_text(r, ds, &t.lhs);
        let s = match &t.rhs {
            Some(e) => format!("force {l} = {}", ex_text(r, ds, e)),
            None => format!("release {l}"),
        };
        v.push(format!("  task {}; {s}; endtask", t.name));
    }
    if let Some((asg, frc)) = &m.follow {
        let (a, f) = (ex_text(r, ds, asg), ex_text(r, ds, frc));
        v.push(format!("  task AS; assign lr = {a}; endtask"));
        v.push("  task DE; deassign lr; endtask".to_owned());
        v.push(format!("  task FV; force lr = {f}; endtask"));
        v.push("  task RV; release lr; endtask".to_owned());
    }
    for (c, n, conns) in &m.insts {
        let c = &mods[*c];
        let mut t = Vec::new();
        for (p, x) in c.decls.iter().zip(conns) {
            let e = match x {
                Conn::Open => String::new(),
                Conn::Lval(l) => picks_text(r, ds, l),
                Conn::Expr(e) => ex_text(r, ds, e),
            };
            t.push(format!(".{}({e})", p.name));
        }
        v.push(format!("  {} {n}({});", c.name, t.join(", ")));
    }
    for i in (1..v.len()).rev() {
        v.swap(i, r.below(i + 1));
    }
    o.push_str(&v.join("\n"));
    o.push('\n');
    o
}

// ---- 生成 ----

const LOGIC4: [RefLogic; 6] = [
    RefLogic::Zero,
    RefLogic::Zero,
    RefLogic::One,
    RefLogic::One,
    RefLogic::X,
    RefLogic::Z,
];

fn random_bits(r: &mut Rng, w: usize) -> Vec<RefLogic> {
    (0..w).map(|_| r.pick(&LOGIC4)).collect()
}

/// `charge` の設計だけに `trireg` を置く。
fn net_kind(r: &mut Rng, charge: bool) -> &'static str {
    match r.below(100) {
        0..=29 if charge => "trireg",
        0..=88 => "wire",
        _ => r.pick(&[
            "tri", "wand", "wor", "triand", "trior", "tri0", "tri1", "supply0", "supply1",
        ]),
    }
}

fn width(r: &mut Rng) -> usize {
    match r.pct(3) {
        true => 70, // 1 ワードを超える
        false => r.pick(&[1, 1, 2, 3, 4, 4, 8]),
    }
}

/// `from` の宣言のどれかの範囲。
fn pick(r: &mut Rng, ds: &[Decl], from: &[usize], w: Option<usize>) -> Pick {
    let decl = r.pick(from);
    let d = &ds[decl];
    let w = w.unwrap_or_else(|| {
        if r.pct(50) {
            d.width
        } else {
            r.range(1, d.width)
        }
    });
    let w = w.min(d.width);
    Pick {
        decl,
        elem: r.below(d.elems()),
        lo: r.range(0, d.width - w),
        width: w,
    }
}

/// 幅 `w` の式。葉は主に `inputs` (無ければ `all`) を読む。
fn expr(r: &mut Rng, ds: &[Decl], all: &[usize], w: usize) -> Ex {
    let inputs: Vec<usize> = all
        .iter()
        .copied()
        .filter(|&d| matches!(ds[d].dir, Dir::Driven | Dir::Input))
        .collect();
    let from = if inputs.is_empty() || r.pct(7) {
        all
    } else {
        &inputs
    };
    expr_in(r, ds, from, w, 0)
}

fn expr_in(r: &mut Rng, ds: &[Decl], from: &[usize], w: usize, depth: usize) -> Ex {
    let k = r.below(100);
    let sub = |r: &mut Rng, w| Box::new(expr_in(r, ds, from, w, depth + 1));
    match k {
        0..=14 => {
            let v = (0..w).map(|_| match r.pct(20) {
                true => r.pick(&[RefLogic::X, RefLogic::Z]),
                false => RefLogic::from_bool(r.pct(50)),
            });
            return Ex::Const(v.collect());
        }
        15..=34 if depth < 3 => return Ex::Tri(pick(r, ds, from, Some(1)), sub(r, w)),
        35..=44 if depth < 2 => return Ex::Not(sub(r, w)),
        45..=59 if depth < 2 => return Ex::And(sub(r, w), sub(r, w)),
        60..=69 if depth < 2 && w > 1 => {
            let a = r.range(1, w - 1);
            return Ex::Cat(sub(r, w - a), sub(r, a));
        }
        _ => {}
    }
    let fit: Vec<usize> = from.iter().copied().filter(|&d| ds[d].width >= w).collect();
    if fit.is_empty() {
        let a = w / 2; // w == 1 ならどの宣言にも収まる
        return Ex::Cat(sub(r, w - a), sub(r, a));
    }
    Ex::Ref(pick(r, ds, &fit, Some(w)))
}

fn strength(r: &mut Rng) -> Str2 {
    if r.pct(75) {
        return STRONG;
    }
    let s = (r.pick(&RefStrength::DRIVE), r.pick(&RefStrength::DRIVE));
    match s == (RefStrength::HighZ, RefStrength::HighZ) {
        true => STRONG,
        false => s,
    }
}

fn gate_item(r: &mut Rng, ds: &[Decl], nets: &[usize], all: &[usize]) -> GateItem {
    let kind = r.pick(&GATES);
    // 出力の端子がベクタなら最下位のビット。
    let term = |r: &mut Rng| {
        let w = r.pct(80).then_some(1);
        pick(r, ds, nets, w)
    };
    let mut outs = vec![term(r)];
    if matches!(kind, "buf" | "not") && r.pct(30) {
        outs.push(term(r));
    }
    let n = match kind {
        "buf" | "not" => 1,
        "cmos" | "rcmos" => 3,
        _ if kind.contains("if") || kind.contains("mos") => 2,
        _ => r.range(1, 4),
    };
    let inputs: Vec<usize> = all
        .iter()
        .copied()
        .filter(|&d| matches!(ds[d].dir, Dir::Driven | Dir::Input))
        .collect();
    let direct = if inputs.is_empty() { all } else { &inputs };
    let mut ins: Vec<Ex> = (0..n)
        .map(|_| match r.pct(50) {
            true => {
                let w = r.pick(&[1, 1, 1, 3]);
                expr(r, ds, all, w)
            }
            false => Ex::Ref(pick(r, ds, direct, Some(1))),
        })
        .collect();
    let mos = kind.contains("mos");
    if n == 3 && r.pct(70) {
        ins[2] = Ex::Not(Box::new(ins[1].clone()));
    }
    GateItem {
        kind,
        outs,
        ins,
        st: if mos { STRONG } else { strength(r) },
        delay: r.pick(&["", "", "", "#1 ", "#(1,2) ", "#0 "]),
    }
}

/// 子のポート `p` につなぐもの。
fn connect(r: &mut Rng, p: &Decl, ds: &[Decl], nets: &[usize], all: &[usize]) -> Conn {
    let k = r.below(100);
    if k < 8 || nets.is_empty() {
        return Conn::Open;
    }
    let from = if p.dir == Dir::Input { all } else { nets };
    if p.dir == Dir::Input && k < 25 {
        return Conn::Expr(expr(r, ds, all, p.width));
    }
    let fits = |w: usize| -> Vec<usize> {
        let v = from.iter().copied();
        v.filter(|&d| ds[d].width >= w).collect()
    };
    let whole = fits(p.width);
    if !whole.is_empty() && k < 72 {
        return Conn::Lval(vec![pick(r, ds, &whole, Some(p.width))]);
    }
    if p.width > 1 && k < 92 {
        let a = r.range(1, p.width - 1);
        let (hi, lo) = (fits(a), fits(p.width - a));
        if hi.is_empty() || lo.is_empty() {
            return Conn::Open;
        }
        let hi = pick(r, ds, &hi, Some(a));
        return Conn::Lval(vec![hi, pick(r, ds, &lo, Some(p.width - a))]);
    }
    Conn::Lval(vec![pick(r, ds, from, None)]) // 幅が違うことがある
}

/// `mods` のモジュールをインスタンス化するモジュール。`charge` なら `trireg` を置き、途中の値が電荷に残らない設計が
/// 十分に出るように、道の数を増やすもの (連続代入の数、子の中の `force`) を減らす。
fn module(r: &mut Rng, mods: &[Module], top: bool, charge: bool) -> Module {
    let mut m = Module {
        name: match top {
            true => "top".to_owned(),
            false => format!("m{}", mods.len()),
        },
        ..Module::default()
    };
    if !top {
        for j in 0..r.range(1, 4) {
            let dir = r.pick(&[Dir::Input, Dir::Output, Dir::Inout, Dir::Inout, Dir::Inout]);
            let kind = match dir {
                Dir::Output if r.pct(25) => "reg",
                Dir::Inout | Dir::Output => net_kind(r, charge),
                _ => r.pick(&["wire", "wire", "wire", "wire", "tri1", "wand"]),
            };
            let w = width(r);
            m.decls.push(Decl::new(format!("p{j}"), kind, w, dir));
        }
        m.ports = m.decls.len();
    }
    for j in 0..if top { r.range(1, 4) } else { r.below(3) } {
        let kind = net_kind(r, charge);
        let mut d = Decl::new(format!("n{j}"), kind, width(r), Dir::Local);
        if r.pct(25) {
            d.dim = Some((r.below(2), r.range(2, 4)));
        } else if r.pct(35) {
            d.delay = Some(r.range(2, 3));
        }
        if d.width > 1 {
            d.lsb = r.pick(&[0, 0, 0, 2]);
            d.ascending = r.pct(15);
        }
        m.decls.push(d);
    }
    if top {
        for j in 0..3 {
            let w = r.pick(&[1, 4, 8]);
            m.decls
                .push(Decl::new(format!("r{j}"), "reg", w, Dir::Driven));
        }
    } else {
        for n in ["lr", "lq"] {
            m.decls.push(Decl::new(n.to_owned(), "reg", 4, Dir::Driven));
        }
    }
    let ds = m.decls.clone();
    let all: Vec<usize> = (0..ds.len()).collect();
    let nets: Vec<usize> = all.iter().copied().filter(|&d| !ds[d].is_reg()).collect();
    if !mods.is_empty() {
        for k in 0..r.range(1, if top { 4 } else { 3 }) {
            // 直前のモジュールを選びやすくして、段を深くする。
            let c = match r.pct(50) {
                true => mods.len() - 1,
                false => r.below(mods.len()),
            };
            let ports = &mods[c].decls[..mods[c].ports];
            let conns = ports.iter().map(|p| connect(r, p, &ds, &nets, &all));
            let conns = conns.collect();
            m.insts.push((c, format!("u{k}"), conns));
        }
    }
    if !nets.is_empty() {
        let n = if top { r.range(1, 5) } else { r.below(5) };
        for _ in 0..if charge { n.min(2) } else { n } {
            let mut lhs = vec![pick(r, &ds, &nets, None)];
            if r.pct(20) {
                lhs.push(pick(r, &ds, &nets, None));
            }
            let w: usize = lhs.iter().map(|p| p.width).sum();
            let rw = if r.pct(85) { w } else { r.range(1, w + 2) };
            let rhs = expr(r, &ds, &all, rw);
            m.items.push(Item::Assign(lhs, rhs, strength(r)));
        }
        for _ in 0..r.pick(&[0, 0, 1, 1, 2, 3]) {
            m.items.push(Item::Gate(gate_item(r, &ds, &nets, &all)));
        }
        if r.pct(15) {
            let p = pick(r, &ds, &nets, Some(1));
            m.items.push(Item::Pull(p, r.pct(50)));
        }
    }
    for (k, d) in ds.iter().enumerate().filter(|(_, d)| d.is_reg()) {
        if d.dir == Dir::Output {
            let from: Vec<usize> = nets.clone();
            let e = match from.is_empty() {
                true => Ex::Const(random_bits(r, d.width)),
                false => expr(r, &ds, &from, d.width),
            };
            m.items.push(Item::Follow(k, e));
        }
    }
    if !top {
        let (lr, lq) = (ds.len() - 2, ds.len() - 1);
        for k in 0..if nets.is_empty() || charge { 0 } else { 2 } {
            let mut lhs = vec![pick(r, &ds, &nets, None)];
            if r.pct(25) {
                lhs.push(pick(r, &ds, &nets, None));
            }
            let w = lhs.iter().map(|p| p.width).sum();
            let rhs = Some(expr(r, &ds, &[lr, lq], w));
            let back = match r.pct(50) {
                true => vec![pick(r, &ds, &[lhs[k % lhs.len()].decl], None)],
                false => lhs.clone(),
            };
            let name = format!("F{k}");
            m.tasks.push(Task { name, lhs, rhs });
            m.tasks.push(Task {
                name: format!("R{k}"),
                lhs: back,
                rhs: None,
            });
        }
        m.follow = Some((expr(r, &ds, &[lq], 4), expr(r, &ds, &[lq], 4)));
    }
    m
}

// ================================================================================================
// 値の照合: 参照のモデル
// ================================================================================================

/// インスタンス。
struct Inst {
    /// 最上位からの階層名 (最上位は空)。
    path: String,
    module: usize,
    /// 宣言ごとの最初の節点。
    base: Vec<usize>,
}

enum Source {
    Expr(Ex),
    Gate(GateItem),
}

/// 節点 (宣言のビット) の並び `targets` への駆動 (最下位が先)。
struct Drive {
    inst: usize,
    src: Source,
    targets: Vec<usize>,
    st: Str2,
}

/// 期待値が 1 つに決まらない設計。
struct Ambiguous;

struct Model<'a> {
    mods: &'a [Module],
    insts: Vec<Inst>,
    /// 節点 → 素集合の親。
    parent: Vec<usize>,
    kinds: Vec<&'static str>,
    drives: Vec<Drive>,
    /// 組の代表 → (駆動, 駆動の中のビット)。
    by: HashMap<usize, Vec<(usize, usize)>>,
    /// 組の代表の種別 (`wire` にそろえたもの)。
    group_kind: HashMap<usize, &'static str>,
    /// 評価の順。
    order: Vec<usize>,
    /// `trireg` の電荷。
    charge: HashMap<usize, RefLogic>,
    /// 組の代表ごとの最後の値。
    value: HashMap<usize, RefLogic>,
}

impl<'a> Model<'a> {
    fn new(mods: &'a [Module]) -> Result<Model<'a>, Ambiguous> {
        let mut m = Model {
            mods,
            insts: Vec::new(),
            parent: Vec::new(),
            kinds: Vec::new(),
            drives: Vec::new(),
            by: HashMap::new(),
            group_kind: HashMap::new(),
            order: Vec::new(),
            charge: HashMap::new(),
            value: HashMap::new(),
        };
        m.add_inst(mods.len() - 1, String::new());
        m.prepare()?;
        Ok(m)
    }

    fn find(&self, mut n: usize) -> usize {
        while self.parent[n] != n {
            n = self.parent[n];
        }
        n
    }

    /// 節点 (最下位が先)。
    fn nodes(&self, inst: usize, p: Pick) -> Vec<usize> {
        let i = &self.insts[inst];
        let d = &self.mods[i.module].decls[p.decl];
        let at = i.base[p.decl] + p.elem * d.width + p.lo;
        (at..at + p.width).collect()
    }

    fn lvalue(&self, inst: usize, v: &[Pick]) -> Vec<usize> {
        v.iter().rev().flat_map(|p| self.nodes(inst, *p)).collect()
    }

    fn drive(&mut self, inst: usize, src: Source, targets: Vec<usize>, st: Str2) {
        self.drives.push(Drive {
            inst,
            src,
            targets,
            st,
        });
    }

    fn add_inst(&mut self, module: usize, path: String) -> usize {
        let mods = self.mods;
        let m = &mods[module];
        let mut base = Vec::new();
        for d in &m.decls {
            base.push(self.parent.len());
            for _ in 0..d.elems() * d.width {
                self.parent.push(self.parent.len());
                self.kinds.push(d.kind);
            }
        }
        let id = self.insts.len();
        self.insts.push(Inst {
            path: path.clone(),
            module,
            base,
        });
        let whole = |k: usize| Pick {
            decl: k,
            elem: 0,
            lo: 0,
            width: m.decls[k].width,
        };
        for it in &m.items {
            match it {
                Item::Assign(l, e, st) => {
                    let t = self.lvalue(id, l);
                    self.drive(id, Source::Expr(e.clone()), t, *st);
                }
                Item::Gate(g) => {
                    for o in &g.outs {
                        let t = self.nodes(id, *o)[..1].to_vec();
                        self.drive(id, Source::Gate(g.clone()), t, g.st);
                    }
                }
                Item::Pull(p, one) => {
                    let c = Ex::Const(vec![RefLogic::from_bool(*one)]);
                    let t = self.nodes(id, *p);
                    let st = (RefStrength::Pull, RefStrength::Pull);
                    self.drive(id, Source::Expr(c), t, st);
                }
                Item::Follow(d, e) => {
                    let t = self.nodes(id, whole(*d));
                    self.drive(id, Source::Expr(e.clone()), t, STRONG);
                }
            }
        }
        for (c, name, conns) in &m.insts {
            let sep = if path.is_empty() { "" } else { "." };
            let child = self.add_inst(*c, format!("{path}{sep}{name}"));
            for (k, x) in conns.iter().enumerate() {
                self.connect(id, child, k, x);
            }
        }
        id
    }

    /// 子 `child` の `k` 番目のポートの接続 (§23.3.3): ネットどうしなら同じネット、それ以外は連続代入。
    fn connect(&mut self, parent: usize, child: usize, k: usize, x: &Conn) {
        let mods = self.mods;
        let p = &mods[self.insts[child].module].decls[k];
        let whole = Pick {
            decl: k,
            elem: 0,
            lo: 0,
            width: p.width,
        };
        let port = self.nodes(child, whole);
        let picks = match x {
            Conn::Open => return,
            Conn::Lval(l) => l.clone(),
            Conn::Expr(e) => match e.as_picks() {
                Some(l) => l,
                None => {
                    self.drive(parent, Source::Expr(e.clone()), port, STRONG);
                    return;
                }
            },
        };
        let ds = &mods[self.insts[parent].module].decls;
        let outer = self.lvalue(parent, &picks);
        let nets = !p.is_reg() && picks.iter().all(|q| !ds[q.decl].is_reg());
        if p.dir == Dir::Inout || (nets && outer.len() == p.width) {
            for (a, b) in port.into_iter().zip(outer) {
                let (a, b) = (self.find(a), self.find(b));
                self.parent[a] = b;
            }
        } else if p.dir == Dir::Input {
            let e = picks.iter().map(|q| Ex::Ref(*q));
            let e = e.reduce(|a, b| Ex::Cat(Box::new(a), Box::new(b))).unwrap();
            self.drive(parent, Source::Expr(e), port, STRONG);
        } else {
            self.drive(child, Source::Expr(Ex::Ref(whole)), outer, STRONG);
        }
    }

    /// 駆動 `d` が読む節点の組。
    fn reads(&self, d: &Drive) -> BTreeSet<usize> {
        let mut v = Vec::new();
        match &d.src {
            Source::Expr(e) => e.refs(&mut v),
            Source::Gate(g) => g.ins.iter().for_each(|e| e.refs(&mut v)),
        }
        let nodes = v.iter().flat_map(|p| self.nodes(d.inst, *p));
        nodes.map(|n| self.find(n)).collect()
    }

    fn prepare(&mut self) -> Result<(), Ambiguous> {
        self.parent = (0..self.parent.len()).map(|n| self.find(n)).collect();
        for n in 0..self.parent.len() {
            let f = self.find(n);
            let k = match self.kinds[n] {
                "tri" => "wire",
                "triand" => "wand",
                "trior" => "wor",
                k => k,
            };
            let e = self.group_kind.entry(f).or_insert(k);
            if *e == "wire" {
                *e = k;
            } else if k != "wire" && k != *e {
                return Err(Ambiguous); // §23.3.3.7: 種別の違うネットの接続
            }
        }
        for (i, d) in self.drives.iter().enumerate() {
            for (b, t) in d.targets.iter().enumerate() {
                self.by.entry(self.find(*t)).or_default().push((i, b));
            }
        }
        let many = |f: &usize| self.by.get(f).is_some_and(|v| v.len() > 1);
        if self.group_kind.iter().any(|(f, k)| *k == "reg" && many(f)) {
            return Err(Ambiguous);
        }
        // 読む順に並べる (深さ優先)。
        let reads: Vec<BTreeSet<usize>> = self.drives.iter().map(|d| self.reads(d)).collect();
        let mut state: HashMap<usize, bool> = HashMap::new(); // false = 途中
        let mut groups: Vec<usize> = self.group_kind.keys().copied().collect();
        groups.sort_unstable();
        for &g in &groups {
            let mut work = vec![(g, false)];
            while let Some((f, leave)) = work.pop() {
                if leave {
                    state.insert(f, true);
                    self.order.push(f);
                    continue;
                }
                match state.get(&f) {
                    Some(true) => continue,
                    Some(false) => return Err(Ambiguous), // 組み合わせのループ
                    None => {}
                }
                state.insert(f, false);
                work.push((f, true));
                let deps: BTreeSet<usize> = self
                    .by
                    .get(&f)
                    .into_iter()
                    .flatten()
                    .flat_map(|(i, _)| &reads[*i])
                    .copied()
                    .collect();
                if deps.iter().any(|d| state.get(d) == Some(&false)) {
                    return Err(Ambiguous);
                }
                // まだの依存を先に。同じものが 2 回積まれても、2 回目は済みになっている。
                work.extend(
                    deps.into_iter()
                        .filter(|d| !state.contains_key(d))
                        .map(|d| (d, false)),
                );
            }
        }
        for (&f, &k) in &self.group_kind {
            if k == "trireg" {
                self.charge.insert(f, RefLogic::X);
            }
        }
        if !self.charge.is_empty() {
            self.check_glitch_free()?;
        }
        Ok(())
    }

    /// `trireg` の組に、同じ変数の変化が 2 つの道で届かないこと (途中の値が電荷に残りうるため)。`lr` は `lq` を
    /// 追従しうるので同じ変数とみなし、タスクの `force` も道に数える。
    fn check_glitch_free(&self) -> Result<(), Ambiguous> {
        // 組 → (出発点, 道の数) の表。`order` の順に作る。
        let mut from: HashMap<usize, BTreeMap<(usize, usize), usize>> = HashMap::new();
        let mut forced: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
        for (i, inst) in self.insts.iter().enumerate() {
            for (t, task) in self.mods[inst.module].tasks.iter().enumerate() {
                for n in self.lvalue(i, &task.lhs) {
                    forced.entry(self.find(n)).or_default().push((i, t));
                }
            }
        }
        let var_of: HashMap<usize, (usize, usize)> = self
            .insts
            .iter()
            .enumerate()
            .flat_map(|(i, inst)| {
                let ds = &self.mods[inst.module].decls;
                let vars = ds.iter().enumerate().filter(|(_, d)| d.dir == Dir::Driven);
                vars.flat_map(move |(k, d)| {
                    let key = if d.name == "lr" { k + 1 } else { k };
                    (0..d.width).map(move |b| (inst.base[k] + b, (i, key)))
                })
            })
            .collect();
        for &f in &self.order {
            let mut m: BTreeMap<(usize, usize), usize> = BTreeMap::new();
            if let Some(v) = var_of.get(&f) {
                m.insert(*v, 1);
            }
            for (d, _) in self.by.get(&f).into_iter().flatten() {
                let d = &self.drives[*d];
                // 1 つの式は 1 回で評価される。ゲートは端子ごとに別の式。
                let terms: Vec<&Ex> = match &d.src {
                    Source::Expr(e) => vec![e],
                    Source::Gate(g) => g.ins.iter().collect(),
                };
                for e in terms {
                    let mut refs = Vec::new();
                    e.refs(&mut refs);
                    let nodes = refs.iter().flat_map(|p| self.nodes(d.inst, *p));
                    let groups: BTreeSet<usize> = nodes.map(|n| self.find(n)).collect();
                    let mut direct = BTreeSet::new();
                    for g in groups {
                        match var_of.get(&g) {
                            Some(v) => {
                                direct.insert(*v);
                            }
                            None => {
                                for (k, n) in &from[&g] {
                                    *m.entry(*k).or_default() += n;
                                }
                            }
                        }
                    }
                    for v in direct {
                        *m.entry(v).or_default() += 1;
                    }
                }
            }
            for (i, t) in forced.get(&f).into_iter().flatten() {
                // 右辺の変数と、タスクの呼び出しそのもの。
                let lq = self.mods[self.insts[*i].module].decls.len() - 1;
                *m.entry((*i, lq)).or_default() += 1;
                *m.entry((*i, lq + 1 + t)).or_default() += 1;
            }
            if self.group_kind[&f] == "trireg" && m.values().any(|n| *n > 1) {
                return Err(Ambiguous);
            }
            from.insert(f, m);
        }
        Ok(())
    }

    /// 変数の値 `vars` と上書き `forced` (組の代表 → 値) で落ち着いた値を求める。
    fn settle(&mut self, vars: &HashMap<usize, RefLogic>, forced: &HashMap<usize, RefLogic>) {
        let mut range: HashMap<usize, RefSVal> = HashMap::new();
        let mut value: HashMap<usize, RefLogic> = HashMap::new();
        let strong = |v| from_logic(v, STRONG.0, STRONG.1);
        for &f in &self.order {
            if let Some(&v) = vars.get(&f).or(forced.get(&f)) {
                value.insert(f, v);
                range.insert(f, strong(v));
                if let Some(c) = self.charge.get_mut(&f) {
                    // §10.6.2: 解放した後は、最後の値を電荷として保つ (z は x)。
                    *c = if v == RefLogic::Z { RefLogic::X } else { v };
                }
                continue;
            }
            let kind = self.group_kind[&f];
            let mut ds: Vec<RefSVal> = Vec::new();
            match kind {
                "tri0" => ds.push(RefSVal::point(false, RefStrength::Pull)),
                "tri1" => ds.push(RefSVal::point(true, RefStrength::Pull)),
                "supply0" => ds.push(RefSVal::point(false, RefStrength::Supply)),
                "supply1" => ds.push(RefSVal::point(true, RefStrength::Supply)),
                _ => {}
            }
            for (d, bit) in self.by.get(&f).into_iter().flatten() {
                let d = &self.drives[*d];
                let read = |p: Pick| -> Vec<RefLogic> {
                    let n = self.nodes(d.inst, p);
                    n.into_iter().map(|n| value[&self.find(n)]).collect()
                };
                ds.push(match &d.src {
                    Source::Expr(e) => {
                        // 右辺が短ければ 0 で広げる (§10.7)。
                        let v = e.eval(&read).get(*bit).copied();
                        from_logic(v.unwrap_or(RefLogic::Zero), d.st.0, d.st.1)
                    }
                    Source::Gate(g) => {
                        let data = match g.ins[0].low_ref() {
                            Some(p) => range[&self.find(self.nodes(d.inst, p)[0])],
                            None => strong(g.ins[0].eval(&read)[0]),
                        };
                        let ins: Vec<RefLogic> = g.ins.iter().map(|e| e.eval(&read)[0]).collect();
                        gate_out(g, data, &ins)
                    }
                });
            }
            if kind == "reg" {
                let v = ds.first().map_or(RefLogic::X, |d| d.to_logic());
                value.insert(f, v);
                range.insert(f, strong(v));
                continue;
            }
            let wired = match kind {
                "wand" => RefWired::Wand,
                "wor" => RefWired::Wor,
                _ => RefWired::Wire,
            };
            let mut v = resolve(wired, &ds);
            if let Some(c) = self.charge.get_mut(&f) {
                if v.points().any(|p| p == 0) {
                    // §28.15.2: 切れている (かもしれない) なら電荷 (medium)。
                    let own = from_logic(*c, RefStrength::Medium, RefStrength::Medium);
                    let on = v.points().filter(|p| *p != 0).map(RefSVal::at);
                    v = RefSVal::hull_of(on.chain([own])).unwrap();
                }
                *c = v.to_logic();
            }
            value.insert(f, v.to_logic());
            range.insert(f, v);
        }
        self.value = value;
    }

    /// 全インスタンスの全宣言 (配列は要素ごと) の名前と節点。
    fn names(&self) -> Vec<(String, Vec<usize>)> {
        let mut out = Vec::new();
        for (i, inst) in self.insts.iter().enumerate() {
            for (k, d) in self.mods[inst.module].decls.iter().enumerate() {
                for elem in 0..d.elems() {
                    let sep = if inst.path.is_empty() { "" } else { "." };
                    let at = d
                        .dim
                        .map_or(String::new(), |(b, _)| format!("[{}]", b + elem));
                    let p = Pick {
                        decl: k,
                        elem,
                        lo: 0,
                        width: d.width,
                    };
                    let name = format!("{}{sep}{}{at}", inst.path, d.name);
                    out.push((name, self.nodes(i, p)));
                }
            }
        }
        out
    }
}

fn gate_out(g: &GateItem, data: RefSVal, v: &[RefLogic]) -> RefSVal {
    let k = g.kind;
    let nary = |f| from_logic(gate_nary(f, v), g.st.0, g.st.1);
    let resistive = k.starts_with('r');
    match k {
        "and" => nary(RefGateFn::And),
        "nand" => nary(RefGateFn::Nand),
        "or" => nary(RefGateFn::Or),
        "nor" => nary(RefGateFn::Nor),
        "xor" => nary(RefGateFn::Xor),
        "xnor" => nary(RefGateFn::Xnor),
        "buf" | "not" => from_logic(gate_buf(k == "not", v[0]), g.st.0, g.st.1),
        "cmos" | "rcmos" => gate_cmos(resistive, data, v[1], v[2]),
        _ if k.ends_with("mos") => {
            gate_mos(k.contains('n') && !k.contains('p'), resistive, data, v[1])
        }
        _ => gate_bufif(
            k.starts_with('n'),
            k.ends_with('1'),
            v[0],
            v[1],
            g.st.0,
            g.st.1,
        ),
    }
}

// ================================================================================================
// 値の照合: 実行
// ================================================================================================

/// 変数 `lr` の状態 (§10.6)。
#[derive(Clone)]
struct Local {
    lr: Vec<RefLogic>,
    lq: Vec<RefLogic>,
    assigned: bool,
    forced: bool,
}

/// 上書き中の値の出どころ。
#[derive(Clone)]
enum Held {
    Const(RefLogic),
    /// (インスタンス, 右辺, ビット)。右辺を追従する。
    Follow(usize, Ex, usize),
}

/// 刺激を出しながら、参照のモデルの状態を進める。
struct Stim<'a> {
    model: Model<'a>,
    src: String,
    /// 最上位の変数の値 (宣言の番号 → 値) と、上書き中の変数。
    regs: BTreeMap<usize, Vec<RefLogic>>,
    reg_forced: BTreeSet<usize>,
    locals: BTreeMap<usize, Local>,
    held: HashMap<usize, Held>,
}

impl Stim<'_> {
    fn read(&self, inst: usize, p: Pick) -> Vec<RefLogic> {
        let name = &self.model.mods[self.model.insts[inst].module].decls[p.decl].name;
        let v = match self.locals.get(&inst) {
            Some(l) if name == "lr" => &l.lr,
            Some(l) => &l.lq,
            None => &self.regs[&p.decl],
        };
        v[p.lo..p.lo + p.width].to_vec()
    }

    /// 命令 `op` を出し、落ち着くまで待つ。
    fn op(&mut self, op: &str) {
        let _ = writeln!(self.src, "    {op}; #200;");
        self.settle();
    }

    fn settle(&mut self) {
        // 追従する `lr` (強制が手続きの代入より優先。§10.6.2)。
        let ids: Vec<usize> = self.locals.keys().copied().collect();
        for i in ids {
            let m = &self.model.mods[self.model.insts[i].module];
            let (asg, frc) = m.follow.as_ref().unwrap();
            let l = &self.locals[&i];
            let e = match (l.forced, l.assigned) {
                (true, _) => frc,
                (_, true) => asg,
                _ => continue,
            };
            let v = e.eval(&|p| self.read(i, p));
            self.locals.get_mut(&i).unwrap().lr = v;
        }
        let mut vars = HashMap::new();
        for (i, inst) in self.model.insts.iter().enumerate() {
            let ds = &self.model.mods[inst.module].decls;
            for (k, d) in ds.iter().enumerate().filter(|(_, d)| d.dir == Dir::Driven) {
                let whole = Pick {
                    decl: k,
                    elem: 0,
                    lo: 0,
                    width: d.width,
                };
                for (b, v) in self.read(i, whole).into_iter().enumerate() {
                    vars.insert(inst.base[k] + b, v);
                }
            }
        }
        let forced: HashMap<usize, RefLogic> = self
            .held
            .iter()
            .map(|(f, h)| match h {
                Held::Const(v) => (*f, *v),
                Held::Follow(i, e, b) => (*f, e.eval(&|p| self.read(*i, p))[*b]),
            })
            .collect();
        self.model.settle(&vars, &forced);
    }

    /// 節点 `nodes` を上書きする。同じ組が 2 回あれば下位の方 (V-124)。
    fn force(&mut self, nodes: &[usize], inst: usize, e: &Ex) {
        let mut seen = BTreeSet::new();
        for (b, n) in nodes.iter().enumerate() {
            let f = self.model.find(*n);
            if seen.insert(f) {
                let h = match e {
                    Ex::Const(v) => Held::Const(v[b]),
                    _ => Held::Follow(inst, e.clone(), b),
                };
                self.held.insert(f, h);
            }
        }
    }

    fn release(&mut self, nodes: &[usize]) {
        for n in nodes {
            self.held.remove(&self.model.find(*n));
        }
    }

    /// 子の中の 1 つの操作。
    fn child_op(&mut self, r: &mut Rng, i: usize) {
        let h = self.model.insts[i].path.clone();
        let m = &self.model.mods[self.model.insts[i].module];
        let l = self.locals.get_mut(&i).unwrap();
        let op = match r.below(10) {
            0..=2 => {
                l.lq = random_bits(r, 4);
                format!("{h}.lq = 4'b{}", bits_text(&l.lq))
            }
            3 | 4 => {
                let v = random_bits(r, 4);
                let op = format!("{h}.lr = 4'b{}", bits_text(&v));
                if !l.assigned && !l.forced {
                    l.lr = v;
                }
                op
            }
            5 | 6 => {
                let k = r.pick(&["AS", "DE", "FV", "RV"]);
                match k {
                    "AS" => l.assigned = true,
                    "DE" => l.assigned = false,
                    "FV" => l.forced = true,
                    _ => l.forced = false,
                }
                format!("{h}.{k}")
            }
            _ if m.tasks.is_empty() => return,
            _ => {
                let t = &m.tasks[r.below(m.tasks.len())];
                let nodes = self.model.lvalue(i, &t.lhs);
                match &t.rhs {
                    Some(e) => self.force(&nodes, i, e),
                    None => self.release(&nodes),
                }
                format!("{h}.{}", t.name)
            }
        };
        self.op(&op);
    }

    /// 最上位から、階層名のネットへの `force`/`release`。
    fn net_op(&mut self, r: &mut Rng) {
        let i = r.below(self.model.insts.len());
        let mods = self.model.mods;
        let ds = &mods[self.model.insts[i].module].decls;
        let nets: Vec<usize> = (0..ds.len()).filter(|&d| !ds[d].is_reg()).collect();
        if nets.is_empty() {
            return;
        }
        // 電荷に途中の値が残らないように、1 ビットずつ、定数で。
        let single = !self.model.charge.is_empty();
        let p = pick(r, ds, &nets, single.then_some(1));
        let name = pick_text(r, ds, p);
        let path = &self.model.insts[i].path;
        let sep = if path.is_empty() { "" } else { "." };
        let name = format!("{path}{sep}{name}");
        let nodes = self.model.nodes(i, p);
        if !self.held.is_empty() && r.pct(45) {
            self.release(&nodes);
            self.op(&format!("release {name}"));
            return;
        }
        let top = &mods[mods.len() - 1].decls;
        let regs: Vec<usize> = self.regs.keys().copied().collect();
        let e = match r.pct(50) && !single {
            true => expr(r, top, &regs, p.width),
            false => Ex::Const(random_bits(r, p.width)),
        };
        let text = ex_text(r, top, &e);
        self.force(&nodes, 0, &e);
        self.op(&format!("force {name} = {text}"));
    }
}

#[derive(Default, Debug)]
struct Tally {
    checked: usize,
    ambiguous: usize,
    unsupported: usize,
    trireg: usize,
    repeated: usize,
    /// 3 段以上 (最上位を除いて 2 段以上) の設計。
    nested: usize,
    /// 上書きしたまま値を比べた組の延べ数。
    forced: usize,
}

const ROUNDS: usize = 5;

fn check_values(seed: u64, tally: &mut Tally) {
    let mut r = Rng(seed);
    let mut mods: Vec<Module> = Vec::new();
    let charge = r.pct(30);
    for _ in 0..r.range(2, 5) {
        let m = module(&mut r, &mods, false, charge);
        mods.push(m);
    }
    let top = module(&mut r, &mods, true, charge);
    mods.push(top);
    let Ok(model) = Model::new(&mods) else {
        tally.ambiguous += 1;
        return;
    };
    let trireg = !model.charge.is_empty();
    let used: BTreeSet<usize> = model.insts.iter().map(|i| i.module).collect();
    let repeated = used.len() < model.insts.len();
    let nested = model.insts.iter().any(|i| i.path.contains('.'));
    let names = model.names();
    let kids: Vec<usize> = (1..model.insts.len()).collect();
    let mut src = String::new();
    for &m in &used {
        src.push_str(&module_text(&mut r, &mods, &mods[m]));
        if m + 1 < mods.len() {
            src.push_str("endmodule\n");
        }
    }
    src.push_str("  task show; begin\n");
    for (n, _) in &names {
        let _ = writeln!(src, "    $display(\"{n} %b\", {n});");
    }
    src.push_str("  end endtask\n  initial begin\n");
    let ds = &mods[mods.len() - 1].decls;
    let x = |n| vec![RefLogic::X; n];
    let regs = ds.iter().enumerate().filter(|(_, d)| d.is_reg());
    let mut s = Stim {
        model,
        src,
        regs: regs.map(|(k, d)| (k, x(d.width))).collect(),
        reg_forced: BTreeSet::new(),
        locals: kids
            .iter()
            .map(|&i| {
                let l = Local {
                    lr: x(4),
                    lq: x(4),
                    assigned: false,
                    forced: false,
                };
                (i, l)
            })
            .collect(),
        held: HashMap::new(),
    };
    s.settle();
    s.src.push_str("    #200;\n");
    let ids: Vec<usize> = s.regs.keys().copied().collect();
    let mut want = Vec::new();
    for _ in 0..ROUNDS {
        for &k in &ids {
            let v = random_bits(&mut r, ds[k].width);
            let op = format!("{} = {}'b{}", ds[k].name, v.len(), bits_text(&v));
            if !s.reg_forced.contains(&k) {
                s.regs.insert(k, v);
            }
            // 電荷があるときは 1 つずつ落ち着かせる。
            match trireg {
                true => s.op(&op),
                false => {
                    let _ = writeln!(s.src, "    {op};");
                }
            }
        }
        for _ in 0..r.below(9) {
            if !kids.is_empty() {
                let i = r.pick(&kids);
                s.child_op(&mut r, i);
            }
        }
        for _ in 0..r.pick(&[0, 0, 1, 1, 2]) {
            s.net_op(&mut r);
        }
        if r.pct(30) {
            let k = r.pick(&ids);
            let n = &ds[k].name;
            if s.reg_forced.remove(&k) {
                s.op(&format!("release {n}")); // 変数は値を保つ (§10.6.2)
            } else {
                let v = random_bits(&mut r, ds[k].width);
                let op = format!("force {n} = {}'b{}", v.len(), bits_text(&v));
                s.reg_forced.insert(k);
                s.regs.insert(k, v);
                s.op(&op);
            }
        }
        s.src.push_str("    #200 show;\n");
        s.settle();
        tally.forced += s.held.len();
        for (n, nodes) in &names {
            let v: Vec<RefLogic> = nodes
                .iter()
                .map(|n| s.model.value[&s.model.find(*n)])
                .collect();
            want.push(format!("{n} {}", bits_text(&v)));
        }
    }
    s.src.push_str("    $finish; end\nendmodule\n");
    let Some(g) = compile(seed, &s.src) else {
        tally.unsupported += 1;
        return;
    };
    let got = run(&g, seed, &s.src);
    assert_eq!(got.len(), want.len(), "seed {seed}\n{}", s.src);
    for (k, (g, w)) in got.iter().zip(&want).enumerate() {
        let round = k / names.len();
        assert_eq!(g, w, "seed {seed} round {round}\n{}", s.src);
    }
    tally.checked += 1;
    tally.trireg += usize::from(trireg);
    tally.repeated += usize::from(repeated);
    tally.nested += usize::from(nested);
}

fn values_match(n: u64) {
    let mut t = Tally::default();
    for seed in 0..n {
        check_values(seed, &mut t);
    }
    println!("{n} designs: {t:?}");
    // 生成が偏って照合しなくなったら気付くように。
    let n = n as usize;
    assert!(t.checked > n / 7 && t.trireg > n / 100, "{t:?}");
    assert!(t.repeated > n / 10 && t.nested > n / 10, "{t:?}");
    assert!(t.forced > n, "{t:?}");
}

#[test]
fn random_nets_match_the_reference_model() {
    values_match(300);
}

#[test]
#[ignore = "long random comparison; run with --release -- --ignored"]
fn random_nets_match_the_reference_model_long() {
    values_match(40_000);
}

// ================================================================================================
// ゲートの遅延の時刻
// ================================================================================================

/// `timescale`、単位 / 100ps、遅延の 1 刻み (単位の 1/10 なら真)。
const SCALES: [(&str, u64, bool); 4] = [
    ("1ns/1ns", 10, false),
    ("1ns/100ps", 10, true),
    ("10ns/1ns", 100, true),
    ("100ps/100ps", 1, false),
];

/// ゲートの入力につながる信号。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Wire {
    /// `a[i]` (刺激)。
    Reg(usize),
    /// `w[i]` (ゲート `i` の出力)。
    Out(usize),
}

struct Timed {
    kind: &'static str,
    ins: Vec<Wire>,
    /// 1・0・z・x へ変わるときの遅延 (100ps 単位)。
    rise: u64,
    fall: u64,
    off: u64,
    to_x: u64,
}

impl Timed {
    fn delay(&self, v: RefLogic) -> u64 {
        match v {
            RefLogic::One => self.rise,
            RefLogic::Zero => self.fall,
            RefLogic::Z => self.off,
            RefLogic::X => self.to_x,
        }
    }
    /// 出力。強度の幅のある値 (制御が x の `bufif`) は期待値が 1 つに決まらないので `None`。
    fn out(&self, v: &[RefLogic]) -> Option<RefLogic> {
        let (s0, s1) = STRONG;
        let g = GateItem {
            kind: self.kind,
            outs: Vec::new(),
            ins: Vec::new(),
            st: (s0, s1),
            delay: "",
        };
        if self.kind.contains("if") && v[1].is_unknown() {
            return None;
        }
        Some(gate_out(&g, RefSVal::HIZ, v).to_logic())
    }
}

/// 最初に落ち着くまで待つ時間。
const START: u64 = 3000;

/// 照合したら真。同じ時刻に 2 つの入力が変わる (結果が順による) 設計は飛ばす。
fn check_delays(seed: u64) -> bool {
    let mut r = Rng(seed);
    let n = r.range(2, 7);
    let (mut mods, mut insts, mut gates) = (String::new(), String::new(), Vec::new());
    for i in 0..n {
        let (scale, unit, tenth) = r.pick(&SCALES);
        let kind = r.pick(&GATES[..12]);
        let enable = kind.contains("if");
        let count = match kind {
            "buf" | "not" => 1,
            _ if enable => 2,
            _ => r.range(2, 3),
        };
        let mut ins: Vec<Wire> = (0..count)
            .map(|_| match i == 0 || r.pct(50) {
                true => Wire::Reg(r.below(4)),
                false => Wire::Out(r.below(i)),
            })
            .collect();
        if enable {
            ins[1] = Wire::Reg(r.below(4));
        }
        let mut text = Vec::new();
        let mut d = Vec::new();
        for _ in 0..r.range(1, if enable { 3 } else { 2 }) {
            let q = r.range(1, if tenth { 30 } else { 9 }) as u64;
            let t = match tenth {
                true => format!("{}.{}", q / 10, q % 10),
                false => q.to_string(),
            };
            // min:typ:max の既定は typ (§11.11)。
            text.push(match r.pct(30) {
                true => format!("1:{t}:99"),
                false => t,
            });
            d.push(if tenth { q * unit / 10 } else { q * unit });
        }
        // 遅延が 1 つなら全部、2 つなら z と x は小さい方 (§28.16 Table 28-9)。
        let (rise, fall) = (d[0], *d.get(1).unwrap_or(&d[0]));
        let off = *d.get(2).unwrap_or(&rise.min(fall));
        let to_x = if enable {
            rise.min(fall).min(off)
        } else {
            rise.min(fall)
        };
        let terms: Vec<String> = (0..count)
            .map(|j| match enable && j == 1 {
                true => "e".to_owned(),
                false => format!("i[{j}]"),
            })
            .collect();
        let _ = writeln!(
            mods,
            "`timescale {scale}\nmodule g{i}(inout o, input [{}:0] i, input e); {kind} #({}) q(o, {}); endmodule",
            count - 1,
            text.join(","),
            terms.join(", ")
        );
        let name = |w: &Wire| match w {
            Wire::Reg(k) => format!("a[{k}]"),
            Wire::Out(k) => format!("w[{k}]"),
        };
        let v: Vec<String> = ins.iter().rev().map(name).collect();
        let e = if enable {
            name(&ins[1])
        } else {
            "1'b0".to_owned()
        };
        let _ = writeln!(insts, "  g{i} u{i}(w[{i}], {{{}}}, {e});", v.join(", "));
        gates.push(Timed {
            kind,
            ins,
            rise,
            fall,
            off,
            to_x,
        });
    }
    // ---- 刺激 ----
    let mut src = format!(
        "{mods}`timescale 100ps/100ps\nmodule top; reg [3:0] a; wire [{}:0] w;\n{insts}  \
         initial begin a = 4'b0000; #{START};\n",
        n - 1
    );
    // (時刻, 発生順, 信号, 値)。
    let mut queue: BinaryHeap<Reverse<(u64, usize, Wire, char)>> = BinaryHeap::new();
    let (mut now, mut serial) = (START, 0);
    for _ in 0..20 {
        let gap = r.pick(&[1, 3, 7, 13, 29, 53, 111, 400]);
        now += gap;
        let (k, v) = (r.below(4), r.pick(&['0', '0', '1', '1', '0', '1', 'x']));
        let _ = writeln!(src, "    #{gap} a[{k}] = 1'b{v};");
        serial += 1;
        queue.push(Reverse((now, serial, Wire::Reg(k), v)));
    }
    let _ = write!(
        src,
        "    #{START} $finish; end\n  always @(w) if ($time >= {START}) \
         $strobe(\"%0d %b\", $time, w);\nendmodule\n"
    );
    // ---- モデル ----
    let mut value: BTreeMap<Wire, RefLogic> =
        (0..4).map(|k| (Wire::Reg(k), RefLogic::Zero)).collect();
    for (i, g) in gates.iter().enumerate() {
        let ins: Vec<RefLogic> = g.ins.iter().map(|w| value[w]).collect();
        let Some(o) = g.out(&ins) else { return false };
        value.insert(Wire::Out(i), o);
    }
    let shown = |value: &BTreeMap<Wire, RefLogic>| -> String {
        (0..n)
            .rev()
            .map(|i| value[&Wire::Out(i)].to_char())
            .collect()
    };
    // 出力ごとの予定 (事象の番号, 値)。新しい予定は前の予定を取り消す (慣性遅延)。
    let mut pending: BTreeMap<usize, (usize, RefLogic)> = BTreeMap::new();
    let mut want: Vec<String> = Vec::new();
    while let Some(&Reverse((t, ..))) = queue.peek() {
        let mut changed: BTreeSet<Wire> = BTreeSet::new();
        let before = shown(&value);
        while let Some(&Reverse((at, id, w, v))) = queue.peek() {
            if at != t {
                break;
            }
            queue.pop();
            if let Wire::Out(i) = w {
                if pending.get(&i).is_none_or(|p| p.0 != id) {
                    continue;
                }
                pending.remove(&i);
            }
            let v = RefLogic::from_char(v).unwrap();
            if value.insert(w, v) != Some(v) {
                changed.insert(w);
            }
        }
        for (i, g) in gates.iter().enumerate() {
            let hit: BTreeSet<Wire> = g
                .ins
                .iter()
                .copied()
                .filter(|w| changed.contains(w))
                .collect();
            match hit.len() {
                0 => continue,
                1 => {}
                _ => return false,
            }
            let ins: Vec<RefLogic> = g.ins.iter().map(|w| value[w]).collect();
            let Some(o) = g.out(&ins) else { return false };
            if pending.get(&i).is_some_and(|p| p.1 == o) {
                continue;
            }
            pending.remove(&i);
            if value[&Wire::Out(i)] != o {
                serial += 1;
                pending.insert(i, (serial, o));
                queue.push(Reverse((t + g.delay(o), serial, Wire::Out(i), o.to_char())));
            }
        }
        let after = shown(&value);
        if after != before {
            want.push(format!("{t} {after}"));
        }
    }
    let g = compile(seed, &src).expect("no unsupported construct");
    let mut got = run(&g, seed, &src);
    // 同じ時刻に 2 つの出力が変わると、`@(w)` は 2 回起きうる。`$strobe` はどちらも最後の値を出す (§21.2.2)。
    got.dedup();
    assert_eq!(got, want, "seed {seed}\n{src}");
    true
}

fn gate_delays_match(n: u64) {
    let checked = (0..n).filter(|&s| check_delays(s)).count();
    println!("{n} designs: {checked} checked");
    assert!(checked as u64 > n / 4, "{checked}");
}

#[test]
fn random_gate_delays_match_the_event_model() {
    gate_delays_match(1500);
}

#[test]
#[ignore = "long random comparison; run with --release -- --ignored"]
fn random_gate_delays_match_the_event_model_long() {
    gate_delays_match(40_000);
}
