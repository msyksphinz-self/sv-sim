//! M1-T14b-fix: コラプスした信号の初期値 (§6.6、§5.5)、`unconnected_drive` (§22.9)、規則 (4) の
//! 出現順、特殊化を共有する子のコラプスの違い、コラプスした子のポートへの階層参照、ポート接続の
//! ドライバ、1 万インスタンス (TC44)、定数式の初期化子、大きな設計の時間 (release で `--ignored`)。

mod design_util;

use design_util::*;
use svsim_common::Idx;
use svsim_mir::{DriverKind, InitAction, InitFill, ProcKind, SignalKind};
use svsim_mirgen::design::ProcSource;
use svsim_mirgen::slots::{SiteRes, SlotOrigin};

fn fill(g: &Gen, hier: &str, name: &str) -> Option<InitFill> {
    let s = g.sig(hier, name);
    g.d().init.iter().find_map(|a| match *a {
        InitAction::Fill { sig, value } if sig == s => Some(value),
        _ => None,
    })
}

/// M-1: コラプスした未駆動のネットは Z (§6.6)。コラプスした接続そのものはドライバに数えない。
#[test]
fn collapsed_undriven_nets_start_z() {
    // 入力ポート。
    let g = gen_src("module c(input a); endmodule module top; wire w; c u(.a(w)); endmodule");
    g.assert_verified();
    assert_eq!(g.sig("top.u", "a"), g.sig("top", "w"));
    assert_eq!(fill(&g, "top", "w"), Some(InitFill::Z));
    // 出力ポート (子はネット)。
    let g = gen_src("module c(output o); endmodule module top; wire w; c u(.o(w)); endmodule");
    g.assert_verified();
    assert_eq!(fill(&g, "top", "w"), Some(InitFill::Z));
    assert_eq!(g.d().signals[g.sig("top", "w")].kind, SignalKind::Net);
    // 孫までの連鎖。
    let g = gen_src(
        "module gc(input a); endmodule module c(input a); gc g(.a(a)); endmodule
         module top; wire w; c u(.a(w)); endmodule",
    );
    g.assert_verified();
    assert_eq!(g.sig("top.u.g", "a"), g.sig("top", "w"));
    assert_eq!(fill(&g, "top", "w"), Some(InitFill::Z));
    assert_eq!(g.d().signals[g.sig("top", "w")].aliases.len(), 2);
}

/// M-1 / 6: `output reg` を親のネットにコラプスしたら変数 (X)。駆動されたネットも X。
#[test]
fn collapsed_with_variable_or_driver_starts_x() {
    let g = gen_src("module c(output reg o); endmodule module top; wire w; c u(.o(w)); endmodule");
    g.assert_verified();
    let w = g.sig("top", "w");
    assert_eq!(g.sig("top.u", "o"), w);
    assert_eq!(g.d().signals[w].kind, SignalKind::Var);
    assert_eq!(fill(&g, "top", "w"), Some(InitFill::X));
    // 親の側に連続代入があるネットを子の入力にコラプス。
    let g = gen_src(
        "module c(input a); endmodule module top; reg r; wire w; assign w = r; c u(.a(w)); endmodule",
    );
    g.assert_verified();
    assert_eq!(fill(&g, "top", "w"), Some(InitFill::X));
    // 子の中で駆動される出力のネット。
    let g = gen_src(
        "module c(output o); assign o = 1'b1; endmodule module top; wire w; c u(.o(w)); endmodule",
    );
    g.assert_verified();
    assert_eq!(fill(&g, "top", "w"), Some(InitFill::X));
}

/// §22.9: `unconnected_drive` の下のモジュールの未接続の入力は、pull の強度の定数のドライバになる (M2-T14a。
/// M1 では UN0401)。指令の無いモジュールの未接続は Z のまま。
#[test]
fn unconnected_drive_is_a_constant_slot() {
    let g = gen_src(
        "`unconnected_drive pull1
         module c(input a, input b); endmodule
         `nounconnected_drive
         module top; wire x; c u(.b(x)); endmodule",
    );
    g.assert_verified();
    let n = &g.d().nets;
    assert_eq!((n.slots.len(), n.units.len()), (1, 1), "{}", g.dump());
    let s = n.slots.iter().next().unwrap();
    assert_eq!(s.target, g.sig("top.u", "a"));
    assert!(s.constant.is_some() && s.driver.is_none());
    let g = gen_src("module c(input a); endmodule module top; c u(); endmodule");
    g.assert_verified();
    assert!(g.d().nets.units.is_empty());
    assert_eq!(fill(&g, "top.u", "a"), Some(InitFill::Z));
}

/// minor 8: 規則 (4) で子のポートが連結 (`.p({x, y})`) のときは式の中の出現順。
#[test]
fn rule4_concat_port_order() {
    let g = gen_src(
        "module c(.p({x, y})); input x; input [1:0] y; endmodule
         module top; reg [2:0] v; c u(.p(v)); endmodule",
    );
    g.assert_verified();
    let pcs: Vec<_> = g
        .g()
        .proc_src
        .iter()
        .filter_map(|s| match s {
            ProcSource::PortConn(pc) => Some(pc),
            _ => None,
        })
        .collect();
    assert_eq!(pcs.len(), 1);
    let names: Vec<&str> = pcs[0]
        .child_slots
        .iter()
        .map(|(d, _)| {
            let e = g.e();
            let m = &e.hir.modules[e.spec_of(g.inst("top.u")).module];
            g.s(m.decls[*d].name)
        })
        .collect();
    assert_eq!(names, ["x", "y"]);
    let top = g.inst("top");
    let slots: Vec<u32> = pcs[0].child_slots.iter().map(|(_, s)| s.as_u32()).collect();
    assert_eq!(slots, [1, 2]); // v が 0
    assert_eq!(
        g.d().slot(top, pcs[0].child_slots[0].1).sig,
        g.sig("top.u", "x")
    );
    assert_eq!(
        g.d().slot(top, pcs[0].child_slots[1].1).sig,
        g.sig("top.u", "y")
    );
}

/// minor 8: 同じ子の特殊化でも、親によってコラプスしたりしなかったりする。
#[test]
fn shared_child_spec_collapses_per_parent() {
    let g = gen_src(
        "module c(input [3:0] a); endmodule
         module p1; wire [3:0] w; c u(.a(w)); endmodule
         module p2; wire [7:0] w; c u(.a(w)); endmodule
         module top; p1 x(); p2 y(); endmodule",
    );
    g.assert_verified();
    let d = g.d();
    assert_eq!(
        d.insts[g.inst("top.x.u")].spec,
        d.insts[g.inst("top.y.u")].spec
    );
    assert_eq!(g.sig("top.x.u", "a"), g.sig("top.x", "w"));
    assert_ne!(g.sig("top.y.u", "a"), g.sig("top.y", "w"));
    // 同じ局所番号が、インスタンスごとに別の実体を指す。
    assert_eq!(g.slot("top.x.u", "a"), g.slot("top.y.u", "a"));
}

/// minor 8: コラプスした子のポートへの階層参照と `$dumpvars(1, u.i)` (別名で解決)。
#[test]
fn hier_ref_to_collapsed_port() {
    let g = gen_src(
        "module c(input [3:0] i); endmodule
         module top; wire [3:0] w; c u(.i(w));
           initial begin $display(\"%b\", u.i); $dumpvars(1, u.i); end
         endmodule",
    );
    g.assert_verified();
    let top = g.inst("top");
    let w = g.sig("top", "w");
    let map = &g.g().maps[g.d().insts[top].spec];
    let mut saw_slot = false;
    let mut saw_sig = false;
    for r in &map.sites {
        match *r {
            SiteRes::Slot(s) => {
                assert_eq!(g.d().slot(top, s).sig, w);
                assert!(matches!(map.slots[s.index()], SlotOrigin::Hier(_)));
                saw_slot = true;
            }
            SiteRes::Sig(sr) => {
                let t = g.d().resolve_inst(top, sr.inst);
                assert_eq!(t, g.inst("top.u"));
                assert_eq!(sr.slot, g.slot("top.u", "i"));
                assert_eq!(g.d().slot(t, sr.slot).sig, w);
                saw_sig = true;
            }
            _ => {}
        }
    }
    assert!(saw_slot && saw_sig);
    // 別名は子のインスタンスにある (検証器も確かめる)。
    assert!(
        g.d().signals[w]
            .aliases
            .iter()
            .any(|a| a.inst == g.inst("top.u"))
    );
}

/// minor 8: ポート接続 (コラプスしない) の DriverInfo は PortConn のプロセスの実体を指す。
#[test]
fn port_conn_driver_infos() {
    let g = gen_src(
        "module c(input [7:0] i, output [7:0] o); assign o = i; endmodule
         module top; reg [3:0] a; wire [3:0] y; c u(.i(a), .o(y)); endmodule",
    );
    g.assert_verified();
    let d = g.d();
    for (hier, name) in [("top.u", "i"), ("top", "y")] {
        let s = g.sig(hier, name);
        let drs: Vec<_> = d.signals[s]
            .drivers
            .iter()
            .map(|&x| &d.drivers[x])
            .filter(|x| x.kind == DriverKind::PortConn)
            .collect();
        assert_eq!(drs.len(), 1, "{hier}.{name}");
        let pi = drs[0].proc.expect("proc inst");
        assert_eq!(d.proc_insts[pi].inst, g.inst("top"));
        assert!(matches!(
            d.procs[d.proc_insts[pi].proc].kind,
            ProcKind::PortConn { .. }
        ));
    }
    // 子の出力のネット o は子の連続代入で駆動される。
    let o = g.sig("top.u", "o");
    assert!(
        d.signals[o]
            .drivers
            .iter()
            .any(|&x| d.drivers[x].kind == DriverKind::ContAssign && d.drivers[x].proc.is_some())
    );
}

/// TC44: 同じパラメータ値のインスタンス 1 万個は特殊化 1 個、`inst_slots` = 1 万 × (信号数 + 駆動の位置の数)。
#[test]
fn ten_thousand_instances_tc44() {
    let mut src = String::from(
        "module leaf(input i); reg [3:0] r; wire w = i; always @(i) r = r + 1; endmodule\nmodule top; reg c;\n",
    );
    for k in 0..10_000 {
        src.push_str(&format!("leaf l{k}(.i(c));\n"));
    }
    src.push_str("endmodule\n");
    let g = gen_src(&src);
    g.assert_verified();
    let d = g.d();
    assert_eq!(d.specs.len(), 2);
    // i, r, w と、`w = i` の駆動の位置 (規則 (5)。M2 plan.md §4.3)。
    assert_eq!(d.inst_slots.len(), 1 + 10_000 * 4);
    // 本体は 1 組 (ネット宣言の代入 + always)、実体は 2 万個。
    assert_eq!(d.procs.len(), 2);
    assert_eq!(d.proc_insts.len(), 20_000);
    // c は 1 万個の子の入力にコラプスし、ネット宣言の代入 1 万個を起こす。
    assert_eq!(d.static_sens.get(g.sig("top", "c")).len(), 10_000);
}

/// nit: パラメータを使う定数式の初期化子 (`W - 1`) も定数に畳む (§11.2.1)。
#[test]
fn const_expr_initializer() {
    let g = gen_src(
        "module top #(parameter W = 8); reg [7:0] b = W - 1; integer k = W * 2 + 1; endmodule",
    );
    g.assert_verified();
    let d = g.d();
    assert!(!d.init.iter().any(|a| matches!(a, InitAction::Run { .. })));
    let b = g.sig("top", "b");
    let c = d
        .init
        .iter()
        .find_map(|x| match *x {
            InitAction::Const { sig, value, .. } if sig == b => Some(value),
            _ => None,
        })
        .unwrap();
    assert_eq!(d.consts.words(c), &[7, 0]);
}

/// (前段込みの時間, mirgen だけの時間)。
fn timed(src: &str) -> (std::time::Duration, std::time::Duration) {
    let t = std::time::Instant::now();
    let g = gen_src(src);
    let el = t.elapsed();
    assert!(g.gen_.is_some(), "{}", g.dump());
    (el, g.gen_time)
}

/// M-2 / minor 3: 連続代入 8 万個、ポート 8000 個のモジュールの時間 (前段込み)。
/// `cargo test --release -p svsim-mirgen --test design_fix -- --ignored --nocapture`
#[test]
#[ignore]
fn perf_many_assigns_and_ports() {
    let n = 80_000;
    let mut s = String::from("module top;\n");
    for k in 0..n {
        s.push_str(&format!("wire w{k}; assign w{k} = 1'b0;\n"));
    }
    s.push_str("endmodule\n");
    eprintln!("{n} assigns (total, mirgen): {:?}", timed(&s));
    let n = 8_000;
    let mut s = String::from("module c(");
    for k in 0..n {
        if k > 0 {
            s.push_str(", ");
        }
        s.push_str(&format!("input [1:0] p{k}"));
    }
    s.push_str("); endmodule\nmodule top;\n");
    for k in 0..n {
        s.push_str(&format!("wire [{}:0] q{k};\n", k % 2));
    }
    s.push_str("c u(");
    for k in 0..n {
        if k > 0 {
            s.push_str(", ");
        }
        s.push_str(&format!(".p{k}(q{k})"));
    }
    s.push_str(");\nendmodule\n");
    eprintln!("{n} ports (total, mirgen): {:?}", timed(&s));
}
