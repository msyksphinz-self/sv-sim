//! ドライバ表 v2 (M2-T8): 強度・遅延・ゲート・pull・`unconnected_drive`・`inout` と別名・`force` の対象、
//! `uwire` と変数の多重ドライバ (IEEE 1800-2023 §6.5、§6.6.2、§10.3、§10.6、§22.9、§23.3.3、§28。
//! M2 plan.md §4.1〜§4.8、M2-TC36、M2-TC38、M2-TC39)。

mod common;

use common::*;
use svsim_common::Idx;
use svsim_elab::{Driver, DriverKind as D, InstId, PortLinkKind};
use svsim_logic::strength::{DriveStrength, Strength};
use svsim_sema::hir::{PortDir, ProcContKind};

fn drivers<'a>(e: &'a Elab, inst: &str, name: &str) -> &'a [Driver] {
    let i = e.inst(inst);
    e.d().drivers.of(i, e.decl(i, name))
}

/// 組の表示: `種別[幅] メンバ… <- ドライバの数`。
fn classes(e: &Elab) -> Vec<String> {
    let d = e.d();
    let t = &d.drivers;
    let show = |c: &svsim_elab::NetClass| {
        let ms: Vec<String> = t
            .members(c)
            .iter()
            .map(|m| {
                let n = e.s(e.module_of(m.inst).decls[m.decl].name);
                let el = m.elem.map_or(String::new(), |x| format!("#{x}"));
                format!("{}.{n}{el}+{}", d.insts[m.inst].hier_name, m.bit_lo)
            })
            .collect();
        format!(
            "{}[{}] {} <- {}",
            c.kind.keyword(),
            c.width,
            ms.join(" "),
            c.drivers.len()
        )
    };
    t.classes.iter().map(show).collect()
}

/// §28.11、§10.3.4 推定: 強度 (既定を補う)、葉の番号と位置、遅延。
#[test]
fn strength_delay_and_leaves() {
    let e = elab(
        "module top; wire [3:0] a; wire b, c; wire (pull0, supply1) n = c;\n\
           assign (weak0, highz1) #3 {a[2:1], b} = 3'b101;\n\
           assign c = 1'b0;\n\
         endmodule\n",
    );
    e.assert_clean();
    let a = drivers(&e, "top", "a")[0];
    assert_eq!((a.bits, a.leaf, a.src_lo), (Some((1, 2)), 0, 1));
    assert_eq!(
        a.strength,
        DriveStrength::new(Strength::Weak, Strength::HighZ)
    );
    assert!(a.delay.is_some());
    let b = drivers(&e, "top", "b")[0];
    assert_eq!((b.bits, b.leaf, b.src_lo), (None, 1, 0));
    let n = drivers(&e, "top", "n")[0];
    assert_eq!(
        n.strength,
        DriveStrength::new(Strength::Pull, Strength::Supply)
    );
    assert_eq!(drivers(&e, "top", "c")[0].strength, DriveStrength::STRONG);
}

/// §28.3、§28.8、§28.10: ゲートの出力・pull・スイッチの端子が表に載る。入力の端子は載らない。
#[test]
fn gates_pulls_and_switches() {
    let e = elab(
        "module top; wire y, y2, a, b, p, q; wire [3:0] v;\n\
           and (weak0, weak1) #(1, 2) g (y, a, b);\n\
           buf (y, y2, a);\n\
           pullup (p); pulldown (supply0) (p);\n\
           tranif1 (p, q, a);\n\
           not (v, a);\n\
           nmos (v[2], a, b);\n\
         endmodule\n",
    );
    e.assert_front_clean();
    assert_eq!(e.codes(), ["SM0127"], "{}", e.dump()); // `not (v, a)` の幅
    let kinds = |n| -> Vec<D> { drivers(&e, "top", n).iter().map(|d| d.kind).collect() };
    let g = |gate, term| D::Gate { gate, term };
    assert_eq!(kinds("y"), [g(0, 0), g(1, 0)]);
    assert_eq!(kinds("y2"), [g(1, 1)]);
    assert!(kinds("a").is_empty() && kinds("b").is_empty());
    assert_eq!(
        drivers(&e, "top", "y")[0].strength,
        DriveStrength::uniform(Strength::Weak)
    );
    assert!(drivers(&e, "top", "y")[0].delay.is_some());
    let (up, down) = (
        D::Pull {
            gate: 2,
            value: true,
        },
        D::Pull {
            gate: 3,
            value: false,
        },
    );
    assert_eq!(kinds("p"), [up, down, D::Switch { gate: 4, term: 0 }]);
    assert_eq!(kinds("q"), [D::Switch { gate: 4, term: 1 }]);
    let s: Vec<DriveStrength> = drivers(&e, "top", "p").iter().map(|d| d.strength).collect();
    assert_eq!(s[0], DriveStrength::uniform(Strength::Pull));
    assert_eq!(s[1], DriveStrength::uniform(Strength::Supply));
    // 幅のある端子は最下位の 1 ビットだけ [V-120]。
    let v: Vec<_> = drivers(&e, "top", "v").iter().map(|d| d.bits).collect();
    assert_eq!(v, [Some((0, 1)), Some((2, 1))]);
}

/// ゲートの端子・遅延の式の階層名を解決する (§23.6。T1/T5 レビューの申し送り: 以前は `SM0114`)。
/// min:typ:max は選ばれた枝だけをたどる (§11.11)。
#[test]
fn hierarchical_names_in_gates_and_delays() {
    let leaf = "module leaf; reg q; wire w; reg [7:0] d; endmodule\n";
    let e = elab(&format!(
        "{leaf}module top; wire y, z; leaf u ();\n\
           and (y, u.q, u.w); pullup (u.w); tran (u.w, z);\n\
           assign #(u.d) z = u.q;\n\
         endmodule\n"
    ));
    let d = e.assert_clean();
    let kinds: Vec<D> = drivers(&e, "top.u", "w").iter().map(|d| d.kind).collect();
    let sw = D::Switch { gate: 2, term: 0 };
    assert_eq!(
        kinds,
        [
            D::Pull {
                gate: 1,
                value: true
            },
            sw
        ]
    );
    assert_eq!(d.spec_of(e.inst("top")).hier_sites.len(), 6);
    // ネット・ゲートの遅延の階層名は「定数でない」(UN0222) で、SM0114 ではない。
    let e = elab(&format!(
        "{leaf}module top; wire #(u.d) y; leaf u (); not #(u.d) (y, 1'b0); endmodule\n"
    ));
    assert_eq!(e.errors(), ["UN0222", "UN0222"], "{}", e.dump());
    // 選ばれない枝 (min、max) は解決しない。選ばれた枝 (typ) は解決して誤りを出す。
    let mtm = |x: &str| {
        elab(&format!(
            "{leaf}module top; wire y; leaf u (); assign #({x}) y = 1'b0; endmodule\n"
        ))
    };
    mtm("u.nope:1:u.nope").assert_clean();
    mtm("1:u.nope:1").assert_has("EL0008");
    // 階層名の変数はゲートの出力にできない (A.3.3)。
    let e = elab(&format!(
        "{leaf}module top; leaf u (); buf (u.q, 1'b0); endmodule\n"
    ));
    assert_eq!(e.errors(), ["SM0029"], "{}", e.dump());
}

/// §28.16、§6.7: 静的な遅延の値は特殊化ごとに評価する (パラメータ、min:typ:max)。
#[test]
fn static_delays() {
    let e = elab(
        "module m #(parameter P = 1) (); wire #(P + 1, 2:3:4) w; wire a, b;\n\
           bufif1 #(P, 2.5, 7) g (a, b, b);\n\
         endmodule\n\
         module top; m #(5) x (); m y (); endmodule\n",
    );
    let d = e.assert_clean();
    let of = |n: &str| &d.drivers.delays[d.insts[e.inst(n)].spec];
    let ints = |v: &svsim_elab::StaticDelay| -> Vec<Option<i64>> {
        v.values.iter().map(|v| v.to_i64()).collect()
    };
    assert_eq!(ints(&of("top.x").nets[0].1), [Some(6), Some(3)]);
    assert_eq!(ints(&of("top.y").nets[0].1), [Some(2), Some(3)]);
    let (g, v) = &of("top.x").gates[0];
    assert_eq!((*g, v.values.len(), v.values[0].to_i64()), (0, 3, Some(5)));
    assert!(of("top").nets.is_empty() && of("top").gates.is_empty());
}

/// §22.9、M2-TC39: 未接続の入力ポートだけに pull のドライバ。`inout`・接続済み・トップは対象外 [V-109]。
#[test]
fn unconnected_drive() {
    let e = elab(
        "`unconnected_drive pull1\n\
         module m(input a, input b, input c, output y, inout z); endmodule\n\
         `nounconnected_drive\n\
         module k(input a); endmodule\n\
         module top(input t); wire b, y; m u(.b(b), .y(y), .c()); k v(); endmodule\n",
    );
    e.assert_clean();
    let child = e.inst("top.u");
    let a = drivers(&e, "top.u", "a");
    let un = |port| D::Unconnected {
        child,
        port,
        value: true,
    };
    assert_eq!(a[0].kind, un(0));
    assert_eq!(
        (a[0].strength, a[0].writer),
        (DriveStrength::uniform(Strength::Pull), e.inst("top"))
    );
    assert_eq!(drivers(&e, "top.u", "c")[0].kind, un(2));
    for (i, n) in [("top.u", "z"), ("top.u", "y"), ("top.v", "a"), ("top", "t")] {
        assert!(drivers(&e, i, n).is_empty(), "{i}.{n}");
    }
}

/// §23.3.3、M2-TC36 の 1〜5・8: `inout` のコラプスと静的な別名の組。
#[test]
fn inout_classes() {
    // 1・8: 2 段のコラプスは 1 つの組で、どの階層のドライバも入る。
    let e = elab(
        "module dev (inout [7:0] io); assign io = 8'hzz; endmodule\n\
         module mid (inout [7:0] io); dev d (.io(io)); assign io = 8'h01; endmodule\n\
         module top; wire [7:0] bus; mid m (.io(bus)); assign bus = 8'hzz; endmodule\n",
    );
    let d = e.assert_clean();
    assert_eq!(classes(&e), ["wire[8] top.bus+0 <- 3"]);
    for l in &d.drivers.links {
        assert!(matches!(
            l.kind,
            PortLinkKind::Collapse {
                with_var: false,
                ..
            }
        ));
        assert_eq!((l.dir, l.parent_net_lvalue), (PortDir::Inout, true));
    }
    // 2: 部分選択。
    let e = elab(
        "module dev (inout sda); pullup (sda); endmodule\n\
         module top; wire [1:0] bus; reg r; dev d (.sda(bus[0]));\n\
           assign (strong0, highz1) bus[0] = r; endmodule\n",
    );
    e.assert_clean();
    let bus = [
        "wire[1] top.bus+0 top.d.sda+0 <- 2",
        "wire[1] top.bus+1 <- 0",
    ];
    assert_eq!(classes(&e), bus);
    // 3: 連結。
    let e = elab(
        "module dev (inout [4:0] d); endmodule\n\
         module top; wire a; wire [3:0] b; dev u (.d({a, b[3:0]})); endmodule\n",
    );
    e.assert_clean();
    let want = [
        "wire[1] top.a+0 top.u.d+4 <- 0",
        "wire[4] top.b+0 top.u.d+0 <- 0",
    ];
    assert_eq!(classes(&e), want);
    // 4: 子の側がポート式 (§23.2.2.1)。
    let e = elab(
        "module dev ({x, y}); inout [1:0] x; inout y; endmodule\n\
         module top; wire [2:0] p; dev u (p); endmodule\n",
    );
    e.assert_clean();
    let want = [
        "wire[1] top.p+0 top.u.y+0 <- 0",
        "wire[2] top.p+1 top.u.x+0 <- 0",
    ];
    assert_eq!(classes(&e), want);
    // 5: 幅の違いは下位だけ [V-88]。
    let e = elab(
        "module dev (inout [7:0] d); assign d = 8'h0; endmodule\n\
         module top; wire [3:0] p; dev u (.d(p)); endmodule\n",
    );
    assert!(e.errors().is_empty(), "{}", e.dump());
    let want = ["wire[4] top.p+0 top.u.d+0 <- 1", "wire[4] top.u.d+4 <- 1"];
    assert_eq!(classes(&e), want);
}

/// §23.3.3、M2-TC36 の 6・7: `inout` に式・変数はつなげない (階層名の変数はエラボで分かる)。
#[test]
fn inout_errors() {
    let m = "module dev (inout p); endmodule\nmodule leaf; reg q; wire w; endmodule\n";
    for (x, code) in [("a & b", "SM0018"), ("r", "SM0125"), ("u.q", "SM0125")] {
        let e = elab(&format!(
            "{m}module top; wire a, b; reg r; leaf u (); dev d (.p({x})); endmodule\n"
        ));
        assert_eq!(e.errors(), [code], "{x}: {}", e.dump());
    }
    // 階層名のネットは別名にできる。
    let e = elab(&format!(
        "{m}module top; leaf u (); dev d (.p(u.w)); endmodule\n"
    ));
    e.assert_clean();
    assert_eq!(classes(&e), ["wire[1] top.u.w+0 top.d.p+0 <- 0"]);
}

/// U-5 の案 (a)、M2-TC42: 部分選択・連結の入力・出力ポートも、両側がネットなら別名。片側が変数・式なら
/// `Conn`、名前同士で片側が変数なら `with_var` のコラプス (R-4)。
#[test]
fn input_output_links() {
    let e = elab(
        "module pu (output p); pullup (p); endmodule\n\
         module drv (input i); assign i = 1'b0; endmodule\n\
         module ff (output reg q); initial q = 0; endmodule\n\
         module top; wire [2:0] bus; reg r; wire n;\n\
           pu u1 (.p(bus[0])); drv u2 (.i(bus[1])); assign bus[1] = 1'b1;\n\
           drv u3 (.i(r)); drv u4 (.i(~r)); drv u5 (.i({r}));\n\
           ff u6 (.q(n)); ff u7 (.q(bus[2]));\n\
         endmodule\n",
    );
    let d = e.assert_clean();
    let show = |k: &PortLinkKind| match k {
        PortLinkKind::Collapse { with_var: true, .. } => "var",
        PortLinkKind::Collapse { .. } => "collapse",
        PortLinkKind::Alias { .. } => "alias",
        PortLinkKind::Conn => "conn",
    };
    let t = &d.drivers;
    let ks: Vec<&str> = t.links.iter().map(|l| show(&l.kind)).collect();
    assert_eq!(ks, ["alias", "alias", "var", "conn", "conn", "var", "conn"]);
    let s = t.segs(&t.links[1])[0];
    assert_eq!((s.parent.bit_lo, s.child.bit_lo, s.width), (1, 0, 1));
    // 別名の接続はドライバに数えない (子の pullup だけ、子の assign と親の assign)。変数の接続は数える。
    let want = [
        "wire[1] top.bus+2 <- 1",
        "wire[1] top.n+0 <- 1",
        "wire[1] top.u3.i+0 <- 2",
        "wire[1] top.u4.i+0 <- 2",
        "wire[1] top.u5.i+0 <- 2",
        "wire[1] top.bus+0 top.u1.p+0 <- 1",
        "wire[1] top.bus+1 top.u2.i+0 <- 2",
    ];
    let mut got = classes(&e);
    let mut want: Vec<String> = want.iter().map(|x| (*x).to_owned()).collect();
    got.sort();
    want.sort();
    assert_eq!(got, want);
}

/// §4.2 の粒度 (R-7): 配列のネットは触った要素ごとの組と残り。多次元の要素は行優先の通し番号。
#[test]
fn array_elements() {
    let e = elab(
        "module dev (inout [3:0] p); endmodule\n\
         module top; wire [7:0] m [0:15]; wire t [3:2][0:3];\n\
           assign m[5] = 8'h1; assign m[5][3:0] = 4'h2; dev u (.p(m[7][5:2]));\n\
           assign t[2][1] = 1'b1;\n\
         endmodule\n",
    );
    e.assert_clean();
    let mut got = classes(&e);
    got.sort();
    let want = [
        "wire[1] top.t#5+0 <- 1",
        "wire[1] top.t+0 <- 0",
        "wire[2] top.m#7+0 <- 0",
        "wire[2] top.m#7+6 <- 0",
        "wire[4] top.m#5+0 <- 2",
        "wire[4] top.m#5+4 <- 1",
        "wire[4] top.m#7+2 top.u.p+0 <- 0",
        "wire[8] top.m+0 <- 0",
    ];
    assert_eq!(got, want);
}

/// 同じネットを 2 回つないだ `inout` は、ビットどうしがつながる (`{a, a}`)。
#[test]
fn shorted_bits() {
    let e = elab(
        "module dev (inout [1:0] p); assign p[0] = 1'b0; endmodule\n\
         module top; wire a; dev u (.p({a, a})); endmodule\n",
    );
    e.assert_clean();
    assert_eq!(classes(&e), ["wire[1] top.a+0 top.u.p+0 top.u.p+1 <- 1"]);
}

/// §10.6: `force`/`assign` の対象。`force` はドライバに数えず、階層名の対象の種類を検査する。
#[test]
fn override_targets() {
    let leaf = "module leaf; reg [3:0] q; wire [3:0] w; endmodule\n";
    let e = elab(&format!(
        "{leaf}module top; reg r; wire [3:0] n; leaf u ();\n\
           initial begin force {{n[2:1], u.w}} = 6'h0; release u.w; assign r = 1; deassign r; end\n\
         endmodule\n"
    ));
    let d = e.assert_clean();
    let of = |i: InstId, n: &str| -> Vec<_> {
        let t = d.drivers.overrides_of(i, e.decl(i, n));
        t.iter().map(|o| (o.kind, o.end, o.bits, o.leaf)).collect()
    };
    let (top, u) = (e.inst("top"), e.inst("top.u"));
    let (f, a) = (ProcContKind::Force, ProcContKind::Assign);
    assert_eq!(of(top, "n"), [(f, false, Some((1, 2)), 0)]);
    assert_eq!(of(u, "w"), [(f, false, None, 1), (f, true, None, 0)]);
    assert_eq!(of(top, "r"), [(a, false, None, 0), (a, true, None, 0)]);
    assert!(drivers(&e, "top", "n").is_empty());
    for (st, ok) in [
        ("force u.q = 1", true),
        ("force u.q[0] = 1", false),
        ("force u.w[0] = 1", true),
        ("assign u.w = 1", false),
        ("assign u.q = 1", true),
    ] {
        let e = elab(&format!(
            "{leaf}module top; leaf u (); initial {st}; endmodule\n"
        ));
        let want: &[&str] = if ok { &[] } else { &["SM0030"] };
        assert_eq!(e.errors(), want, "{st}: {}", e.dump());
    }
}

/// §6.6.2 推定、M2-TC38 の 1〜3: `uwire` の多重ドライバ [V-112]。
#[test]
fn uwire_multiple_drivers() {
    let e = elab("module top; uwire u; assign u = 1'b0; assign u = 1'b1; endmodule\n");
    assert_eq!(e.errors(), ["EL0014"], "{}", e.dump());
    let e =
        elab("module top; uwire [7:0] u; assign u[3:0] = 4'h0; assign u[7:4] = 4'h1; endmodule\n");
    e.assert_clean();
    // コラプス・別名の後で数える。ドライバが 1 つなら良い。
    let d = "module d (inout p); assign p = 1'b0; endmodule\nmodule i (inout p); endmodule\n";
    for (body, n) in [
        ("uwire u; d a (.p(u)); d b (.p(u));", 1),
        ("uwire [1:0] u; d a (.p(u[1])); d b (.p(u[1]));", 1),
        ("uwire [1:0] u; d a (.p(u[0])); d b (.p(u[1]));", 0),
        ("uwire u; d a (.p(u)); i b (.p(u));", 0),
        // 双方向スイッチの端子にはつなげない (記憶)。
        ("uwire u; wire w; tran (u, w);", 1),
    ] {
        let e = elab(&format!("{d}module top; {body} endmodule\n"));
        assert_eq!(e.errors(), vec!["EL0014"; n], "{body}: {}", e.dump());
    }
}

/// §6.5、M2-TC38 の 4〜7: 変数の多重ドライバ。
#[test]
fn variable_drivers() {
    let m = "module d (output [3:0] y); assign y = 4'h0; endmodule\n\
             module c (input in); pullup (in); endmodule\n\
             module f (output reg q); initial q = 0; endmodule\n";
    for (body, want) in [
        ("reg [3:0] r; d a (.y(r)); d b (.y(r));", Some("EL0015")),
        ("reg [7:0] r; d a (.y(r[3:0])); d b (.y(r[7:4]));", None),
        (
            "reg [7:0] r; d a (.y(r[3:0])); d b (.y(r[6:3]));",
            Some("EL0015"),
        ),
        ("reg [3:0] r; d a (.y(r)); initial r = 0;", Some("EL0016")),
        (
            "reg [3:0] r; d a (.y(r)); task t; r[2] = 0; endtask",
            Some("EL0016"),
        ),
        ("reg [7:0] r; d a (.y(r[3:0])); initial r[7:4] = 0;", None),
        (
            "reg [7:0] r; integer i; d a (.y(r[3:0])); initial r[i] = 0;",
            Some("EL0016"),
        ),
        // 手続き的な assign は手続きの書き込み、force は別 (§10.6)。
        (
            "reg [3:0] r; d a (.y(r)); initial assign r = 0;",
            Some("EL0016"),
        ),
        ("reg [3:0] r; d a (.y(r)); initial force r = 0;", None),
        // R-4: 子のネットのドライバを親の変数のドライバとして数えない。
        ("reg r; c u (.in(r)); initial r = 0;", None),
        ("wire n; f u (.q(n)); assign n = 1'bz;", None),
    ] {
        let e = elab(&format!("{m}module top; {body} endmodule\n"));
        let want: Vec<&str> = want.into_iter().collect();
        assert_eq!(e.errors(), want, "{body}: {}", e.dump());
    }
    // 変数への連続代入 (SV の形) は sema が先に止める (SM0018、M3)。エラボ側の規則も働く。
    let e = elab("module top; reg r; assign r = 1'b0; assign r = 1'b1; endmodule\n");
    assert_eq!(e.errors(), ["EL0015"], "{}", e.dump());
}

/// 全ネットの全ビットが、ちょうど 1 つの組に入る。ドライバの `bit_lo` は対象のビット。
#[test]
fn classes_cover_every_bit_once() {
    let e = elab(
        "module dev (inout [5:0] p, input [2:0] q); wire [9:0] z; assign p[4:2] = 3'h0; endmodule\n\
         module top; wire [15:0] b; wire [3:0] c; wire s;\n\
           dev u0 (.p({c, b[9:8]}), .q(b[2:0])); dev u1 (.p(b[13:8]), .q({c[1:0], s}));\n\
           assign b[10:1] = 10'h0; assign {s, c[3]} = 2'h0;\n\
         endmodule\n",
    );
    let d = e.assert_clean();
    let t = &d.drivers;
    let mut seen = std::collections::BTreeSet::new();
    for c in &t.classes {
        for m in t.members(c) {
            for i in 0..c.width {
                assert!(seen.insert((m.inst, m.decl, m.bit_lo + i)));
            }
        }
        for x in t.drivers_of_class(c) {
            let dr = &t.drivers[x.driver as usize];
            let (lo, w) = dr.bits.unwrap_or((0, 99));
            assert!(lo <= x.bit_lo && x.bit_lo + c.width <= lo + w);
            let hit = |m: &svsim_elab::NetBits| {
                (m.inst, m.decl, m.bit_lo) == (dr.inst, dr.decl, x.bit_lo)
            };
            assert!(t.members(c).iter().any(hit));
        }
    }
    // top: 16 + 4 + 1、dev: (6 + 3 + 10) × 2。
    assert_eq!(seen.len(), 21 + 38);
    assert!(seen.iter().all(|x| x.1.index() < 8));
}

/// 重なりの判定は O(n log n) (m-13): 2 万個のドライバを、全対比較なら終わらない時間で扱う。
#[test]
fn many_drivers() {
    let n = 20_000;
    let mut s = format!(
        "module d (inout p); endmodule\nmodule top; wire [{}:0] b;\n",
        n - 1
    );
    for i in 0..n {
        s.push_str(&format!("assign b[{i}] = 1'b0;\n"));
        if i % 4 == 0 {
            s.push_str(&format!("d u{i} (.p(b[{i}]));\n"));
        }
    }
    s.push_str("endmodule\n");
    let e = elab(&s);
    let d = e.assert_clean();
    assert_eq!(d.drivers.classes.len(), n);
    assert!(d.drivers.classes.iter().all(|c| c.drivers.len() == 1));
}

/// §23.3.3、M2 plan.md §4.5 (v1.4): 幅の違う入力・出力は連続代入 (接続そのものがドライバ) [要VCS確認 V-89]。
/// 幅の同じ部分選択は別名、幅の違う `inout` は下位だけの別名。
#[test]
fn mismatched_widths_stay_continuous() {
    let e = elab(
        "module i8 (input [7:0] p); endmodule\n\
         module o4 (output [3:0] p); endmodule\n\
         module io (inout [7:0] p); endmodule\n\
         module top; wire [3:0] a; wire [7:0] b; wire [3:0] c;\n\
           i8 u0 (.p(a)); o4 u1 (.p(b)); io u2 (.p(c));\n\
           i8 u3 (.p({a, a})); o4 u4 (.p(b[4:1])); i8 u5 (.p(b[3:0]));\n\
         endmodule\n",
    );
    assert!(e.errors().is_empty(), "{}", e.dump());
    let t = &e.d().drivers;
    let conn: Vec<bool> = t
        .links
        .iter()
        .map(|l| l.kind == PortLinkKind::Conn)
        .collect();
    assert_eq!(conn, [true, true, false, false, false, true]);
    assert_eq!(t.segs(&t.links[2])[0].width, 4);
    // 拡張した全ビットを駆動する。
    assert!(classes(&e).contains(&"wire[8] top.u0.p+0 <- 1".to_owned()));
    assert_eq!(drivers(&e, "top", "b")[0].bits, None);
}

/// §6.5、§11.5.3: 変数の重なりは最長の静的接頭辞で判定する。先頭から続く定数の添字は区別し、定数でない
/// 添字から先は全体とみなす。
#[test]
fn variable_static_prefix() {
    let m = "module d (output [7:0] y); assign y = 8'h1; endmodule\n";
    let one = "reg [7:0] m [0:3]; integer i; d u (.y(m[0]));";
    let two = "reg [7:0] m [0:1][0:3]; integer i; d u (.y(m[0][1]));";
    let desc = "reg [7:0] m [4:3][3:0]; integer i; d u (.y(m[3][1]));";
    for (decl, lhs, clash) in [
        (one, "m[2][i]", false),
        (one, "m[2][i+:2]", false),
        (one, "m[0][i]", true),
        (one, "m[i]", true),
        (one, "m[i][3:0]", true),
        // 範囲外・X の添字には書かない (§7.4.6)。
        (one, "m[4][i]", false),
        (one, "m[1'bx][i]", false),
        (two, "m[1][i]", false),
        (two, "m[1][i][2]", false),
        (two, "m[0][2][i]", false),
        (two, "m[0][1][i]", true),
        (two, "m[0][i]", true),
        // 定数の添字でも、定数でない添字の後ろなら接頭辞ではない。
        (two, "m[i][2]", true),
        (two, "m[2][i]", false),
        (desc, "m[4][i]", false),
        (desc, "m[3][i]", true),
    ] {
        let e = elab(&format!(
            "{m}module top; {decl} initial {lhs} = 0; endmodule\n"
        ));
        let want: &[&str] = if clash { &["EL0016"] } else { &[] };
        assert_eq!(e.errors(), want, "{decl} {lhs}: {}", e.dump());
    }
    // 連続のドライバどうし (EL0015)。
    let e = elab(&format!(
        "{m}module top; {two} d v (.y(m[0][1])); endmodule\n"
    ));
    assert_eq!(e.errors(), ["EL0015"], "{}", e.dump());
    let e = elab(&format!(
        "{m}module top; {two} d v (.y(m[1][1])); endmodule\n"
    ));
    e.assert_clean();
    // 表の欄。
    let e = elab(&format!(
        "{m}module top; {two} initial m[1][i] = 0; initial m[1][2][i] = 0; endmodule\n"
    ));
    e.assert_clean();
    let mut got: Vec<_> = drivers(&e, "top", "m")
        .iter()
        .map(|d| (d.elem_range, d.elem, d.bits))
        .collect();
    got.sort_unstable();
    let want = [
        (Some((1, 1)), Some(1), None),
        (Some((4, 4)), None, None),
        (Some((6, 1)), Some(6), None),
    ];
    assert_eq!(got, want);
}

/// 子のポートの宣言から、コラプスの代表と組を引く ([`svsim_elab::DriverTable::net_rep`])。
#[test]
fn net_rep_of_child_ports() {
    let e = elab(
        "module c (input [3:0] p, input q); endmodule\n\
         module b (input [3:0] p); c u (.p(p), .q(p[1])); endmodule\n\
         module top; wire [3:0] n; reg [3:0] r; b x (.p(n)); b y (.p(r)); endmodule\n",
    );
    let d = e.assert_clean();
    let at = |i: &str, n: &str| (e.inst(i), e.decl(e.inst(i), n));
    let rep = |i: &str, n: &str| {
        let (i, n) = at(i, n);
        d.drivers.net_rep(i, n)
    };
    assert_eq!(rep("top.x.u", "p"), at("top", "n"));
    assert_eq!(rep("top.x", "p"), at("top", "n"));
    assert_eq!(rep("top", "n"), at("top", "n"));
    // 部分選択の別名は格納を共有しない。変数との接続はまとめない。
    assert_eq!(rep("top.x.u", "q"), at("top.x.u", "q"));
    assert_eq!(rep("top.y.u", "p"), at("top.y", "p"));
}

/// 組の計算量 (M2-T8 のレビュー m-2、m-3): バス全体と各ビットを多数のインスタンスにつなぐ形と、出力ポートで
/// 駆動する配列の変数。二次の実装では分の単位になる件数。
#[test]
fn many_instances_on_one_bus_or_array() {
    let n = 20_000;
    // 型の警告 (wand と wor) が出る形でも同じ。
    for (kind, codes) in [("wire", &[][..]), ("wor", &["EL0013"][..])] {
        let mut s = format!(
            "module l (all, sel); input [{0}:0] all; {kind} [{0}:0] all; input sel; endmodule\n\
             module top; {1} [{0}:0] all;\n",
            n - 1,
            if kind == "wor" { "wand" } else { "wire" },
        );
        for i in 0..n {
            s.push_str(&format!("l u{i} (all, all[{i}]);\n"));
        }
        s.push_str("endmodule\n");
        let e = elab(&s);
        assert_eq!(e.codes(), codes, "{kind}");
        assert_eq!(e.d().drivers.classes.len(), n);
    }
    let mut s = format!(
        "module l (output [7:0] q); endmodule\nmodule top; integer i; reg [7:0] m [0:{n}];\n"
    );
    for i in 0..n {
        s.push_str(&format!("l u{i} (m[{i}]);\n"));
    }
    s.push_str(&format!("initial m[{n}][i] = 0;\nendmodule\n"));
    elab(&s).assert_clean();
}

/// §10.3.3、§6.7: 代入のある宣言子の遅延はそのドライバのもの、無い宣言子ではネットの遅延。`trireg` の 3 番目
/// (§28.16.2) は代入があっても減衰時間。
#[test]
fn net_declaration_assignment_delays() {
    let e = elab(
        "module top; reg a; wire #5 w = a, x; trireg #(1, 2, 9) t = a, u; trireg #3 v = a;\n\
         endmodule\n",
    );
    let d = e.assert_clean();
    let nets: Vec<Vec<Option<i64>>> = d.drivers.delays[d.insts[e.inst("top")].spec]
        .nets
        .iter()
        .map(|(_, v)| v.values.iter().map(|v| v.to_i64()).collect())
        .collect();
    let all = |v: &[i64]| -> Vec<Option<i64>> { v.iter().map(|x| Some(*x)).collect() };
    // x、t (減衰だけ)、u の順。w と v には無い。
    assert_eq!(nets, [all(&[5]), all(&[0, 0, 9]), all(&[1, 2, 9])]);
    let n = |net: &str| drivers(&e, "top", net)[0].delay.map(|d| d.values().count());
    assert_eq!((n("w"), n("t"), n("v")), (Some(1), Some(2), Some(1)));
}

/// §10.3.2、§11.2.1、§13.4.3: 駆動するビットは定数関数込みで決める。
#[test]
fn constant_function_selects_in_drivers() {
    let e = elab(
        "module top; wire [7:0] v; wire m [0:3];\n\
           function integer f(input integer n); f = n * 2; endfunction\n\
           assign v[f(3)] = 1; assign v[f(1) +: 2] = 1; assign m[f(1)] = 1; pullup (v[f(0)]);\n\
         endmodule\n",
    );
    e.assert_clean();
    let mut bits: Vec<_> = drivers(&e, "top", "v").iter().map(|d| d.bits).collect();
    bits.sort_unstable();
    assert_eq!(bits, [Some((0, 1)), Some((2, 2)), Some((6, 1))]);
    assert_eq!(drivers(&e, "top", "m")[0].elem, Some(2));
}
