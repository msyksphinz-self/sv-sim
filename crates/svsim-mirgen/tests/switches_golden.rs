//! M2-T14b: 双方向のスイッチから作る網の表 (IEEE 1800-2023 §28.8、M2 plan.md §4.9.4)。値の照合は
//! `switch_random.rs` と `svsim-cli` の `e2e_switch.rs`。

mod design_util;

use design_util::*;
use svsim_common::diag::Severity;
use svsim_mir::net::sens_pos;
use svsim_mir::{CompId, SignalKind, SwitchTerm, UnitId};

/// 単位のビットを、最初のメンバの名前で書く。
fn bit_name(g: &Gen, unit: UnitId, bit: u32) -> String {
    let d = g.d();
    let m = d.nets.unit_members(unit)[0];
    let s = &d.signals[m.sig];
    let mut n = g.s(s.name).to_owned();
    if let Some(e) = m.elem {
        n += &format!("<{e}>");
    }
    if s.ty.width() != Some(1) {
        n += &format!("[{}]", m.bit_lo + bit);
    }
    n
}

/// 網ごとに `節点.. | スイッチ..`。電源の端子は `!名前`、式の制御は `?`。検証器も通す。
fn nets(g: &Gen) -> Vec<String> {
    g.assert_verified();
    let d = g.d();
    let t = &d.nets;
    let comp = |comp: CompId| {
        let c = comp;
        let nodes = t.comp_nodes_of(c);
        let names: Vec<String> = nodes.iter().map(|n| bit_name(g, n.unit, n.bit)).collect();
        let term = |x: SwitchTerm| match x {
            SwitchTerm::Node(i) => names[i as usize].clone(),
            SwitchTerm::Rail { unit, bit } => format!("!{}", bit_name(g, unit, bit)),
        };
        let sws = t.comp_switches(c).iter().map(|s| {
            let ctl = s.ctl.map_or(String::new(), |c| {
                let at = sens_pos(c.elem, c.bit);
                let hit = t.comp_sens.get(c.sig).overlapping(at, at + 1);
                assert!(hit.items.contains(&comp));
                let i = &d.signals[c.sig];
                match i.kind {
                    SignalKind::Hidden if g.s(i.name).starts_with("$gate") => ",?".to_owned(),
                    _ if i.ty.width() != Some(1) => format!(",{}[{}]", g.s(i.name), c.bit),
                    _ => format!(",{}", g.s(i.name)),
                }
            });
            format!("{}({},{}{ctl})", s.kind.name(), term(s.a), term(s.b))
        });
        let sws: Vec<String> = sws.collect();
        format!("{} | {}", names.join(" "), sws.join(" "))
    };
    t.comps.indices().map(comp).collect()
}

fn top(body: &str) -> Vec<String> {
    nets(&gen_full(&format!("module top; {body} endmodule\n")))
}

fn codes(src: &str) -> Vec<&'static str> {
    let g = gen_src(src);
    g.front_diags
        .iter()
        .chain(&g.gen_diags)
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.code.map_or("-", |c| c.0))
        .collect()
}

/// 6 種類のスイッチと、制御のつなぎ方 (信号のビット、定数、式)。
#[test]
fn kinds_and_controls() {
    assert_eq!(
        top("wire a, b; reg c; reg [3:0] v;\n\
             tran (a, b); rtran (b, a); tranif0 (a, b, c); tranif1 (a, b, v[2]);\n\
             rtranif0 (a, b, 1'b1); rtranif1 (a, b, c & v[0]);"),
        [
            "a b | tran(a,b) rtran(b,a) tranif0(a,b,c) tranif1(a,b,v[2]) \
          rtranif0(a,b,$const1) rtranif1(a,b,?)"
        ]
    );
}

/// 電源を共有するインバータは、出力ごとに別の網になる (§4.9.4、M-1)。
#[test]
fn shared_supplies_do_not_join_networks() {
    assert_eq!(
        top("supply1 vdd; supply0 gnd; wire o1, o2; reg i;\n\
             tranif0 (vdd, o1, i); tranif1 (gnd, o1, i);\n\
             tranif0 (vdd, o2, o1); tranif1 (o2, gnd, o1);"),
        [
            "o1 | tranif0(!vdd,o1,i) tranif1(!gnd,o1,i)",
            "o2 | tranif0(!vdd,o2,o1) tranif1(o2,!gnd,o1)",
        ]
    );
}

/// W-14: 両端が電源のスイッチは表に入れない。範囲外の端子 (§11.5.1) のスイッチも。
#[test]
fn switches_that_change_nothing_are_dropped() {
    assert_eq!(
        top("supply1 a; supply0 b; wire c; tran (a, b); tran (b, c);"),
        ["c | tran(!b,c)"]
    );
    assert!(top("supply1 a; supply0 b; tran (a, b);").is_empty());
    let g = gen_full("module top; wire a; wire [1:0] v; tran (a, v[5]); endmodule\n");
    assert!(nets(&g).is_empty());
}

/// 値が変わりうる電源はふつうの節点 (V-111、§4.9.6)。弱いドライバしか無い電源は境界のまま。
#[test]
fn supplies_whose_value_can_change_are_nodes() {
    assert_eq!(
        top("supply0 s; wire c; reg r; assign (supply0, supply1) s = r; tran (s, c);"),
        ["s c | tran(s,c)"]
    );
    assert_eq!(
        top("supply0 s; wire c; reg r; assign (supply0, strong1) s = r; tran (s, c);"),
        ["c | tran(!s,c)"]
    );
    assert_eq!(
        top("supply1 s; wire c; tran (s, c); initial force s = 0;"),
        ["s c | tran(s,c)"]
    );
    // 別名でつながる名前への `force` も (条件 9)。
    let g = gen_full(
        "module m(inout p); initial begin force p = 0; release p; end endmodule\n\
         module top; supply1 [1:0] s; wire c, e; tran (s[0], c); tran (s[1], e); m u(s[0]); endmodule\n",
    );
    assert_eq!(nets(&g), ["c s[0] | tran(s[0],c)", "e s[1] | tran(s[1],e)"]);
}

/// 網に入った単位は全ビットが節点 (遅延のあるベクタは 1 つの単位)。節点は (単位, ビット) の順。
#[test]
fn delayed_vectors_enter_the_network_whole() {
    assert_eq!(
        top("wire [2:0] #2 v; wire a; tran (v[1], a);"),
        ["v[0] v[1] v[2] a | tran(v[1],a)"]
    );
    // 遅延が無ければビットごとの単位。
    assert_eq!(
        top("wire [2:0] v; wire a, b; tran (v[1], a); tran (v[2], b); assign v = 3'b101;"),
        ["v[1] a | tran(v[1],a)", "v[2] b | tran(v[2],b)"]
    );
}

/// 階層をまたぐ端子: 名前だけの接続、部分選択、連結、階層名、配列の要素。
#[test]
fn terminals_across_the_hierarchy() {
    let src = "module leaf(inout x, inout y); tran (x, y); endmodule\n\
               module mid(inout [2:0] p, input c); wire w;\n\
                 leaf l(p[0], w); tranif1 (w, p[2], c); endmodule\n\
               module top; wire a; wire [3:0] b; wire m [0:1]; wire z; reg c;\n\
                 mid u(.p({b[3], a, b[1]}), .c(c)); rtran (u.w, m[1]); tran (z, m[0]); endmodule\n";
    let v = nets(&gen_full(src));
    assert_eq!(v.len(), 2, "{v:?}");
    assert!(v.iter().any(|x| x.ends_with("| tran(z,m<0>)")), "{v:?}");
    let (nodes, sws) = v
        .iter()
        .find_map(|x| x.split_once(" | ").filter(|x| x.1.contains("rtran")))
        .unwrap();
    let mut n: Vec<&str> = nodes.split(' ').collect();
    n.sort_unstable();
    assert_eq!(n, ["b[1]", "b[3]", "m<1>", "w"]);
    assert_eq!(sws, "rtran(w,m<1>) tranif1(w,b[3],c) tran(b[1],w)");
}

/// 親が変数の入力ポートのネットに付いたスイッチ: 変数とはまとめず、変数の値はドライバの 1 つになる (§23.3.3)。
#[test]
fn a_switch_on_a_port_connected_to_a_variable() {
    let src = "module c(input i, output o); tran (i, o); endmodule\n\
               module top; reg r; wire q; c u(r, q); pulldown (q);\n\
                 initial begin r = 1; #1 $display(\"%b%b\", u.i, q);\n\
                   r = 1'bz; #1 $display(\"%b%b\", u.i, q); end endmodule\n";
    let g = gen_full(src);
    assert_ne!(g.sig("top", "r"), g.sig("top.u", "i"));
    assert_eq!(nets(&g), ["q i | tran(i,q)"]);
    let (out, _) = run_design(&g, &[]);
    assert_eq!(out.lines().take(2).collect::<Vec<_>>(), ["11", "00"]);
}

/// 自己ループと二重のスイッチは入れてよい。
#[test]
fn self_loops_and_parallel_switches() {
    assert_eq!(
        top("wire a, b; tran (a, a); rtran (a, b); tran (a, b);"),
        ["a b | tran(a,a) rtran(a,b) tran(a,b)"]
    );
}

/// スイッチの無い設計では表が空のまま。
#[test]
fn no_switches_no_tables() {
    let g = gen_full("module top; supply1 v; tri0 t; wire w; nmos (w, v, t); endmodule\n");
    let t = &g.d().nets;
    assert!(t.comps.is_empty() && t.switches.is_empty() && t.comp_nodes.is_empty());
    assert!(t.comp_sens.starts.is_empty() && t.units.iter().all(|u| u.comp.is_none()));
}

/// 動かない形は診断で止まる: 遅延のある `tranif` (§28.8。M2 の制限)、変数の端子 (A.3.3)、定数でない選択、
/// `uwire` (§6.6.2)。
#[test]
fn unsupported_forms_are_diagnosed() {
    let c = |s: &str| codes(&format!("module top; {s} endmodule\n"));
    assert_eq!(c("wire a, b, e; tranif1 #(1, 2) (a, b, e);"), ["UN0221"]);
    assert_eq!(c("wire a; reg b; tran (a, b);"), ["SM0029"]);
    assert_eq!(c("uwire a; wire b; tran (a, b);"), ["EL0014"]);
    let dynamic = c("wire a; wire [3:0] v; integer i; tran (a, v[i]);");
    assert!(!dynamic.is_empty(), "{dynamic:?}");
}
