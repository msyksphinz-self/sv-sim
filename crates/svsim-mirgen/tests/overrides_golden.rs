//! 上書き (`force`/`release`、手続きの `assign`/`deassign`。IEEE 1800-2023 §10.6) の MIR (M2-TC35、TC40 の 11、
//! M2 plan.md §5.1) と、`%v` の引数 (§21.2.1.5、§3.7)。

mod design_util;

use design_util::*;
use svsim_common::Idx;
use svsim_mir::{
    BitSel, FuncKind, Inst, MirSpecId, OverrideSite, ProcKind, ResMode, SignalKind, StoreKind,
    SysArg, SysArgSlot, Terminator,
};

fn gen_ok(src: &str) -> Gen {
    let g = gen_full(src);
    g.assert_verified();
    g
}

fn sites(g: &Gen, hier: &str) -> Vec<OverrideSite> {
    let spec = g.d().insts[g.inst(hier)].spec;
    g.d().specs[spec].overrides.iter().cloned().collect()
}

fn run(src: &str) -> Vec<String> {
    let (out, _) = run_design(&gen_ok(src), &[]);
    let l = out.lines().filter(|l| !l.starts_with("$finish"));
    l.map(str::to_owned).collect()
}

/// TC35 の 1 (m-18): 右辺が信号を読まなければ追従の本体を作らない。読めば、入口が `WaitEvent` だけの本体。
#[test]
fn followers_only_for_signal_operands() {
    let g = gen_ok(
        "module top; wire w; reg [3:0] a; reg r; initial begin\n\
           force w = 1'b1; force w = a[1] ^ r; release w; assign r = 0; deassign r; end endmodule\n",
    );
    let s = sites(&g, "top");
    assert_eq!(
        s.iter().map(|x| x.body.is_some()).collect::<Vec<_>>(),
        [false, true, false, false, false]
    );
    let d = g.d();
    let p = &d.procs[s[1].body.unwrap()];
    assert!(matches!(p.kind, ProcKind::Override { site } if site.index() == 1));
    let e = &p.body.blocks[p.body.entry];
    assert!(e.insts.is_empty());
    assert!(matches!(e.term, Terminator::WaitEvent { sens, .. } if Some(sens) == s[1].sens));
    let mut read: Vec<_> = d.sens[s[1].sens.unwrap()]
        .items
        .iter()
        .map(|i| i.slot)
        .collect();
    read.sort_unstable();
    assert_eq!(read, [g.slot("top", "a"), g.slot("top", "r")]);
    let writes = p.body.blocks.iter().flat_map(|b| &b.insts);
    let writes = writes.filter(|i| matches!(i, Inst::OverrideWrite { .. }));
    assert_eq!(writes.count(), 1);
    // 追従は時刻 0 には起動しない。
    assert!(d.proc_insts.iter().all(|x| x.proc != s[1].body.unwrap()));
}

/// TC40 の 11 (§4.2 の 6、V-90): 対象のネットは単位にし、単位を共有する相手も `Overridable`。
#[test]
fn targets_are_units_and_overridable() {
    let g = gen_ok(
        "module c(inout p, input q); endmodule\n\
         module top; reg a; wire w, k; wire [1:0] v; wire #2 n; assign w = a, n = a;\n\
           c u(.p(v[1]), .q(k)); initial begin force w = 1; force u.p = 0; release n; end endmodule\n",
    );
    let store = |h: &str, n: &str| g.d().signals[g.sig(h, n)].store;
    assert_eq!(store("top", "w"), StoreKind::Overridable);
    assert_eq!(store("top", "v"), StoreKind::Overridable);
    assert_eq!(store("top.u", "p"), StoreKind::Overridable);
    assert_eq!(store("top", "n"), StoreKind::Overridable);
    assert_eq!(store("top", "k"), StoreKind::Plain);
    let units = &g.d().nets.units;
    assert_eq!(units.len(), 3);
    // 遅延のある単位は強度で解く (M2-T10 のレビューの決定 (2))。
    for u in units.iter() {
        assert_eq!(u.mode == ResMode::Strength, u.delay.is_some());
    }
}

/// 先の対象と単位を共有する信号が、それ自身も別の単位で対象になる形 (その単位の相手も `Overridable`)。
#[test]
fn a_shared_signal_that_is_also_a_target() {
    let g = gen_ok(
        "module c(inout p); endmodule\n\
         module top; wire [1:0] v; c a(v[0]), b(v[1]);\n\
           initial begin force a.p = 1; force v[1] = 0; end endmodule\n",
    );
    for (h, n) in [("top", "v"), ("top.a", "p"), ("top.b", "p")] {
        let s = &g.d().signals[g.sig(h, n)];
        assert_eq!(s.store, StoreKind::Overridable, "{h}.{n}");
    }
}

/// §10.6.2: 連結・部分選択・配列の要素の対象。添字の列は位置が持つ。
#[test]
fn concatenated_targets() {
    let g = gen_ok(
        "module top; wire [7:0] v; wire [3:0] m [0:3]; reg r; reg signed [3:0] s;\n\
           initial force {v[6:3], m[2], r} = s; endmodule\n",
    );
    let s = &sites(&g, "top")[0];
    assert_eq!(s.targets.len(), 3);
    assert_eq!(s.targets[0].sel.bits, BitSel::Const { lo: 3, width: 4 });
    assert_eq!(s.args.len(), 1);
    // 右辺は左辺の幅 (9) まで符号拡張して (§10.7) 渡す。
    let v = &g.d().procs[s.body.unwrap()].body.temps;
    assert!(v.iter().any(|t| t.ty.width() == Some(9)));
    let l = run(
        "module top; wire [7:0] v; wire [3:0] m [0:3]; wire r; reg signed [3:0] s;\n\
           initial begin force {v[6:3], m[2], r} = s; s = -2;\n\
             #1 $display(\"%b %b %b\", v, m[2], r); end endmodule\n",
    );
    assert_eq!(l, ["z1111zzz 1111 0"]);
}

/// TC35 の 2 (R-8): 上書きの状態はインスタンスごと。
#[test]
fn instances_are_independent() {
    let l = run(
        "module two(input a, output y); assign y = a; reg k; initial k = 0;\n\
           task go; force y = k; endtask task un; release y; endtask endmodule\n\
         module top; wire ya, yb; two t1(1'b1, ya); two t2(1'b1, yb);\n\
           initial begin #1 t1.go; t2.go; t2.un; #1 $display(\"%b%b\", ya, yb);\n\
             t1.k = 1; t2.k = 1; #1 $display(\"%b%b\", ya, yb);\n\
             t1.k = 0; t2.k = 0; #1 $display(\"%b%b\", ya, yb);\n\
             t1.un; #1 $display(\"%b%b\", ya, yb); end endmodule\n",
    );
    assert_eq!(l, ["01", "11", "01", "11"]);
}

/// TC34 (m-21、R-4、§10.6.2): 出力ポートが駆動する変数の `force`。解放するとドライバの値に戻る。一部のビットだけを
/// 駆動する形と、変数につながるネットの側への `force` も。
#[test]
fn variables_with_a_continuous_driver() {
    let src = "module drv(output o); reg q; assign o = q; initial q = 1; endmodule\n\
               module top; reg v; reg [2:0] w; drv d(.o(v)), e(.o(w[1]));\n\
                 initial begin w[0] = 0; w[2] = 0; #1 force v = 0; force w = 3'b101;\n\
                   #1 $display(\"%b%b %b%b\", v, d.o, w, e.o);\n\
                   d.q = 0; d.q = 1; release v; release w; $display(\"%b %b\", v, w);\n\
                   force d.o = 0; #1 $display(\"%b%b\", v, d.o); release d.o;\n\
                   #1 $display(\"%b%b\", v, d.o); end endmodule\n";
    let g = gen_ok(src);
    let v = g.sig("top", "v");
    assert_ne!(v, g.sig("top.d", "o"));
    let s = &g.d().signals[v];
    assert_eq!((s.kind, s.store), (SignalKind::Var, StoreKind::Overridable));
    assert!(s.net.is_some());
    // w[0]・w[2] は変数なので、解放しても上書きの値のまま [要VCS確認 V-91]。
    assert_eq!(run(src), ["01 1011", "1 111", "00", "11"]);
}

/// 変数とつながるネットの `force`・変数の `force` は、相手の側の宣言を上書きしない (入力は代入で伝わる)。
#[test]
fn collapsed_variable_ports_are_split() {
    let l = run(
        "module c(input i, output reg r); always @(i) r = i; endmodule\n\
         module top; reg p; wire r; c u(p, r); initial begin p = 1; #1 force u.i = 0;\n\
           #1 $display(\"%b%b%b\", p, u.i, r); release u.i; #1 $display(\"%b%b%b\", p, u.i, r);\n\
           force r = 0; #1 $display(\"%b%b\", r, u.r); release r; #1 $display(\"%b%b\", r, u.r);\n\
           force u.r = 1'bz; #1 $display(\"%b%b\", r, u.r); end endmodule\n",
    );
    assert_eq!(l, ["100", "111", "01", "11", "zz"]);
}

/// 動かせない対象は `UN0409` (静的なタスクの変数)。
#[test]
fn static_task_variables_are_unsupported() {
    let g = gen_src(
        "module top; task t; reg x; begin assign x = 1; deassign x; end endtask endmodule\n",
    );
    assert!(g.gen_.is_none());
    let c: Vec<_> = g.gen_diags.iter().map(|d| d.code.unwrap().0).collect();
    assert_eq!(c, ["UN0409", "UN0409"], "{}", g.dump());
}

/// §21.2.1.5、R-3: `%v` に当たる信号・定数の選択だけが強度付きの場所になる。式と、ほかの変換の引数は値。
#[test]
fn strength_arguments() {
    let mut g = gen_src(
        "module c; wire n; endmodule\n\
         module top; wire [3:0] w; wire a; integer i; c u();\n\
           initial begin $display(\"%b %v %v %v %v\", a, a, w[2:1], u.n, a & w[0], , \"%v\", w[i]);\n\
             $strobe(\"%v %b\", w, a); end endmodule\n",
    );
    g.gen_bodies().unwrap();
    g.assert_verified();
    let d = g.d();
    let top = d.insts[g.inst("top")].spec;
    assert_eq!(top, MirSpecId::new(top.index()));
    let kinds: Vec<&str> = d
        .procs
        .iter()
        .flat_map(|p| &p.body.sys_args)
        .map(|a| match a {
            SysArg::StrengthOf { .. } => "s",
            SysArg::Val(_) => "v",
            SysArg::Str(_) => "t",
            _ => "-",
        })
        .collect();
    assert_eq!(kinds, ["t", "v", "s", "s", "s", "v", "-", "t", "v"]);
    let strobe = d.funcs.iter().find_map(|f| match &f.kind {
        FuncKind::SysArgs { args, .. } => Some(args),
        _ => None,
    });
    let strobe = strobe.unwrap();
    assert!(matches!(strobe[1], SysArgSlot::StrengthOf { .. }));
    assert!(matches!(strobe[2], SysArgSlot::Val { .. }));
}

/// §21.2.1.5: ネットの定数でない選択の `%v` は strong と出るので警告 `EL0409`。変数 (strong が正しい) と、
/// `%v` でない変換・定数の選択には出さない。
#[test]
fn dynamic_strength_select_warns() {
    let warnings = |body: &str| {
        let mut g = gen_src(&format!(
            "module c; wire [3:0] n; reg [3:0] r; endmodule\n\
             module top; wire [3:0] w; wire m [3:0]; reg [3:0] r; integer i; c u();\n\
               initial begin {body} end endmodule\n"
        ));
        let d = g.gen_bodies().unwrap();
        g.assert_verified();
        let c: Vec<_> = d.iter().map(|d| d.code.unwrap().0).collect();
        c
    };
    for one in [
        "$display(\"%v\", w[i]);",
        "$display(\"%b %v\", w[i], w[i+:2]);",
        "$display(\"%v\", m[i]);",
        "$display(\"%v\", u.n[i]);",
        "$strobe(\"%v\", w[i]);",
    ] {
        assert_eq!(warnings(one), ["EL0409"], "{one}");
    }
    let none = "$display(\"%v %b %v %v %v\", w[1], w[i], m[2], r[i], u.r[i]);";
    assert!(warnings(none).is_empty());
}

/// §10.6.2、V-90: 1 ビットにつながる多くの別名がそれぞれ `force` の対象でも、全部を `Overridable` にする
/// (単位のメンバをたどるのは 1 回。以前は個数の 2 乗の時間がかかった)。
#[test]
fn many_targets_on_one_unit() {
    let n = 3_000;
    let insts: String = (0..n).map(|i| format!("  c u{i}(b[0]);\n")).collect();
    let g = gen_src(&format!(
        "module c(inout p); initial #5 force p = 0; endmodule\n\
         module top; wire [1:0] b;\n{insts}endmodule\n"
    ));
    let store = |h: &str, n: &str| g.d().signals[g.sig(h, n)].store;
    assert_eq!(store("top", "b"), StoreKind::Overridable);
    for i in [0, 1, n / 2, n - 1] {
        assert_eq!(store(&format!("top.u{i}"), "p"), StoreKind::Overridable);
    }
}
