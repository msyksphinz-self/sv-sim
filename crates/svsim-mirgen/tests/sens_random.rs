//! M2-T11d: 静的な感度をビットの範囲で引いても結果が変わらないことの、乱数の照合 (IEEE 1800-2023 §10.3.2、§11.5.1、
//! §23.3.3)。
//!
//! 連続代入の網を乱数で作り、mirgen の表 (読むビットの範囲) での実行と、同じ設計で**感度の信号のどのビットの変化でも
//! 起こす**表での実行の、全信号の値を 1 刻みごとに比べる。起こし漏れがあれば値が違う。網には次を混ぜる: 定数・動的な
//! ビットと部分選択 (昇順・降順の範囲、範囲外)、配列の要素とその部分選択、連結、条件演算、関数の呼び出し (中で別の信号を
//! 読むものを含む)、同じネットの下位のビットを読む鎖、部分選択のポート (`input`/`output`/`inout`、共有の特殊化)、遅延。
//!
//! 照合が効いていることは、表から 1 件を除いた設計で値が変わることを数えて確かめる。
//!
//! 長い照合は `cargo test --release -p svsim-mirgen --test sens_random -- --ignored`。

mod design_util;

use std::fmt::Write as _;
use std::sync::Arc;

use design_util::{Gen, gen_src};
use svsim_common::IndexVec;
use svsim_common::diag::Severity;
use svsim_mir::{MirDesign, ProcInstId, SignalId, StaticSensTable};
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
}

/// packed の信号 (`dim` があれば unpacked の要素の数)。
#[derive(Clone)]
struct Sig {
    name: String,
    width: usize,
    lsb: usize,
    ascending: bool,
    dim: Option<usize>,
}

impl Sig {
    fn new(r: &mut Rng, name: String, width: usize) -> Sig {
        Sig {
            name,
            width,
            lsb: [0, 0, 5][r.below(3)],
            ascending: r.below(4) == 0,
            dim: None,
        }
    }
    fn decl(&self, kind: &str) -> String {
        let (a, b) = (self.lsb + self.width - 1, self.lsb);
        let (a, b) = if self.ascending { (b, a) } else { (a, b) };
        let dim = self.dim.map(|n| format!(" [0:{}]", n - 1));
        format!(
            "{kind} [{a}:{b}] {}{};\n",
            self.name,
            dim.unwrap_or_default()
        )
    }
    /// ビットの位置 (LSB = 0) → 宣言の添字。
    fn ix(&self, bit: usize) -> usize {
        if self.ascending {
            self.lsb + self.width - 1 - bit
        } else {
            self.lsb + bit
        }
    }
    /// `[lo, lo + w)` の定数の選択。
    fn part(&self, r: &mut Rng, lo: usize, w: usize) -> String {
        let (a, b) = (self.ix(lo + w - 1), self.ix(lo));
        match r.below(3) {
            0 if w == 1 => format!("[{a}]"),
            1 => format!("[{} +: {w}]", a.min(b)),
            _ => format!("[{a}:{b}]"),
        }
    }
}

struct Design {
    src: String,
    /// 値を調べる信号の数 × 刻みの数だけ出力がある。
    steps: usize,
}

/// 子のモジュール。どれも 4 ビットのポートに部分選択をつなぎ、特殊化は全インスタンスで共有する。
const LIB: &str = "\
module bitsof(input [3:0] a, input b, output [3:0] y);
  assign y[0] = ~a[3] ^ b;
  assign y[1] = a[0];
  assign y[3:2] = a[2:1] + {1'b0, b};
endmodule
module nest(input [3:0] a, input b, output [3:0] y);
  wire [3:0] t;
  bitsof u(.a({a[1:0], a[3:2]}), .b(a[2]), .y(t));
  bitsof v(.a(t), .b(b), .y(y));
endmodule
module thru(inout [3:0] p, input b, output [3:0] y);
  assign y[2:0] = {p[1] & b, p[3], p[0]};
  assign y[3] = ~p[2];
endmodule
";

/// 式の材料: 読んでよい信号と、今のネットの読んでよい下位のビットの数。
struct Avail<'a> {
    sigs: &'a [Sig],
    own: Option<(&'a Sig, usize)>,
}

fn leaf(r: &mut Rng, av: &Avail<'_>) -> String {
    if let Some((s, n)) = av.own
        && n > 0
        && r.below(3) == 0
    {
        let w = r.range(1, n.min(6));
        let lo = r.range(0, n - w);
        return format!("{}{}", s.name, s.part(r, lo, w));
    }
    let s = &av.sigs[r.below(av.sigs.len())];
    let mut e = s.name.clone();
    if let Some(n) = s.dim {
        match r.below(8) {
            0 => e += "[ix[1:0]]",
            _ => _ = write!(e, "[{}]", r.below(n)),
        }
    }
    match r.below(10) {
        0 => e,
        1 => format!("{e}[ix]"),
        2 => format!("{e}[ix +: 3]"),
        // 範囲外に掛かる選択は X (§11.5.1)。
        3 if !s.ascending => format!("{e}[{} +: 4]", s.lsb + s.width - 2),
        _ => {
            let w = r.range(1, s.width.min(8));
            let lo = r.range(0, s.width - w);
            e + &s.part(r, lo, w)
        }
    }
}

fn expr(r: &mut Rng, av: &Avail<'_>, depth: usize) -> String {
    if depth == 0 || r.below(4) == 0 {
        return leaf(r, av);
    }
    let mut e = || expr(r, av, depth - 1);
    let (a, b, c) = (e(), e(), e());
    match r.below(12) {
        0 => format!("(~{a})"),
        1 | 2 => format!("({a} ^ {b})"),
        3 => format!("({a} + {b})"),
        4 => format!("({a} & {b})"),
        5 | 6 => format!("{{{a}, {b}}}"),
        7 => format!("(^{a})"),
        8 => format!("(({a} != 0) ? {b} : {c})"),
        9 => format!("inc({a})"),
        10 => format!("$clog2({a})"),
        _ => format!("({a} | {b})"),
    }
}

fn design(r: &mut Rng) -> Design {
    let mut src = String::from(LIB);
    // g は宣言で初期化する (時刻 0 の `initial` で書くと、withg の最初の評価と競合する。§4.8)。
    src += "module top;\nreg [4:0] ix = 3;\nreg [7:0] g = 0;\n";
    // 引数だけで決まる関数と、別の信号 g を読む関数。
    src += "function [7:0] inc(input [7:0] x); inc = x + 1; endfunction\n";
    src += "function [7:0] withg(input [7:0] x); withg = x ^ g; endfunction\n";
    let mut sigs: Vec<Sig> = Vec::new();
    for i in 0..r.range(1, 3) {
        let w = [8, 40, 64, 65, 150][r.below(5)];
        let mut s = Sig::new(r, format!("r{i}"), w);
        if i == 1 {
            s.dim = Some(4);
        }
        src += &s.decl("reg");
        sigs.push(s);
    }
    let regs = sigs.clone();
    let mut inst = 0;
    for i in 0..r.range(2, 6) {
        let w = [4, 9, 33, 70][r.below(4)];
        let s = Sig::new(r, format!("n{i}"), w);
        src += &s.decl("wire");
        let mut at = 0;
        while at < w {
            let n = r.range(1, 8).min(w - at);
            let av = Avail {
                sigs: &sigs,
                own: Some((&s, at)),
            };
            let kind = r.below(10);
            if kind < 3 && w - at >= 4 {
                let y = s.part(r, at, 4);
                let m = ["bitsof", "nest", "thru"][kind];
                let nets: Vec<&Sig> = sigs.iter().filter(|s| s.name.starts_with('n')).collect();
                let a = if kind < 2 {
                    expr(r, &av, 1)
                } else if let Some(p) = nets.last() {
                    // `inout` はネットの部分選択と静的な別名になる (§23.3.3)。
                    let lo = r.range(0, p.width - 4);
                    format!("{}{}", p.name, p.part(r, lo, 4))
                } else {
                    String::new()
                };
                let b = expr(r, &av, 1);
                let y = format!("{}{y}", s.name);
                _ = writeln!(src, "{m} u{inst}({a}, {b}, {y});");
                inst += 1;
                at += 4;
                continue;
            }
            // g を読む関数の引数は変数だけ: ネットだと途中の値 (グリッチ) の有無で g を読む時刻が変わりうる。
            let from_regs = Avail {
                sigs: &regs,
                own: None,
            };
            let e = if kind == 9 {
                format!("withg({})", leaf(r, &from_regs))
            } else {
                expr(r, &av, 2)
            };
            let d = ["", "", "", "", "#3 "][r.below(5)];
            _ = writeln!(src, "assign {d}{}{} = {e};", s.name, s.part(r, at, n));
            at += n;
        }
        sigs.push(s);
    }
    // 刺激: 1 刻みに 1 つの変数の一部だけを変え、落ち着いてから全部の値を出す。
    src += "initial begin\n";
    let steps = 24;
    for k in 0..steps {
        let v = r.next();
        let s = &regs[r.below(regs.len())];
        let elem = |i| s.dim.map(|_| format!("[{i}]")).unwrap_or_default();
        if k < 3 {
            for i in 0..s.dim.unwrap_or(1) {
                _ = writeln!(src, "{}{} = {{5{{32'd{}}}}};", s.name, elem(i), v >> 34);
            }
        } else {
            match r.below(10) {
                0 => _ = writeln!(src, "ix = {};", v % 32),
                1 => _ = writeln!(src, "g = {};", v % 256),
                _ => {
                    let w = [1, 1, 2, s.width.min(70)][r.below(4)];
                    let lo = r.range(0, s.width - w);
                    let part = s.part(r, lo, w);
                    let i = r.below(s.dim.unwrap_or(1));
                    let val = ["~", "", "2 + "][r.below(3)];
                    let rhs = if val.is_empty() {
                        format!("{{3{{32'h{:x}}}}}", v >> 32)
                    } else {
                        format!("{val}{}{}{part}", s.name, elem(i))
                    };
                    _ = writeln!(src, "{}{}{part} = {rhs};", s.name, elem(i));
                }
            }
        }
        let nets: Vec<&str> = (sigs[regs.len()..].iter()).map(|s| &*s.name).collect();
        let fmt = vec!["%b"; nets.len()].join(" ");
        _ = writeln!(src, "#10 $display(\"{fmt}\", {});", nets.join(", "));
    }
    src += "end\nendmodule\n";
    Design { src, steps }
}

fn run(g: &Gen, d: MirDesign, order: SchedOrder, src: &str) -> String {
    let sink = MemorySink::new();
    let opts = SimOptions {
        sched_order: order,
        ..SimOptions::default()
    };
    let mut sim = Simulation::new(
        Arc::new(d),
        svsim_interp::exec::Interp::default(),
        opts,
        Box::new(sink.clone()),
    );
    sim.set_interner(Arc::new(g.interner.clone()));
    let r = sim.run();
    if let ExitReason::Error(e) = &r.reason {
        panic!("{e:?}\n{src}");
    }
    sink.stdout_string()
}

/// `(信号, 実体, 範囲)` の件。
fn parts_of(d: &MirDesign) -> Vec<(SignalId, ProcInstId, std::ops::Range<u64>)> {
    let of = |s| d.static_sens.parts(s).iter().map(move |(r, p)| (s, p, r));
    let v: Vec<Vec<_>> = d.signals.indices().map(|s| of(s).collect()).collect();
    v.concat()
}

/// 感度の信号のどのビットの変化でも起こす表 (M2-T11d の前と同じ)。
fn wake_all(d: &MirDesign) -> StaticSensTable {
    let mut lists: IndexVec<SignalId, Vec<ProcInstId>> = d
        .signals
        .indices()
        .map(|s| d.static_sens.get(s).to_vec())
        .collect();
    for (s, p, _) in parts_of(d) {
        lists[s].push(p);
    }
    StaticSensTable::from_lists(&lists)
}

fn check(seeds: std::ops::Range<u64>) {
    let (mut parts, mut in_arrays, mut found) = (0, 0, 0);
    let n = seeds.end - seeds.start;
    for seed in seeds {
        let r = &mut Rng(seed);
        let Design { src, steps } = design(r);
        let mut g = gen_src(&src);
        g.gen_bodies();
        let mut ds = g.front_diags.iter().chain(&g.gen_diags);
        assert!(
            ds.all(|d| d.severity != Severity::Error),
            "seed {seed}: {}\n{src}",
            g.dump()
        );
        g.assert_verified();
        let d = g.d().clone();
        let p = parts_of(&d);
        parts += p.len();
        let array = |s: SignalId| d.signals[s].storage.array.is_some();
        in_arrays += p.iter().filter(|e| array(e.0)).count();
        let mut all = d.clone();
        all.static_sens = wake_all(&d);
        for order in [
            SchedOrder::Fifo,
            SchedOrder::Reverse,
            SchedOrder::Shuffle { seed },
        ] {
            let want = run(&g, all.clone(), order, &src);
            assert_eq!(want.lines().count(), steps, "{src}");
            let got = run(&g, d.clone(), order, &src);
            assert_eq!(got, want, "seed {seed} {order}\n{src}");
        }
        // 1 件を除くと、値の誤りになりうる。
        if !p.is_empty() {
            let mut q = p.clone();
            q.remove(r.below(q.len()));
            let mut bad = d.clone();
            let whole = (d.signals.indices())
                .flat_map(|s| d.static_sens.get(s).iter().map(move |&p| (s, p)))
                .collect();
            bad.static_sens = StaticSensTable::from_entries(d.signals.len(), whole, q);
            let want = run(&g, all, SchedOrder::Fifo, &src);
            found += u64::from(run(&g, bad, SchedOrder::Fifo, &src) != want);
        }
    }
    println!("{n} designs, {parts} ranges ({in_arrays} in arrays), {found} dropped ranges seen");
    assert!(parts as u64 > 10 * n && in_arrays as u64 > n);
    assert!(
        found * 5 > n,
        "only {found} of {n} dropped ranges change a value"
    );
}

#[test]
fn ranges_give_the_same_values_as_waking_all() {
    check(0..150);
}

#[test]
#[ignore = "long; run with --release -- --ignored"]
fn ranges_give_the_same_values_as_waking_all_long() {
    check(1000..21_000);
}
