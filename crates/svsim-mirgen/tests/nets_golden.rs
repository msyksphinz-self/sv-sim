//! 解決単位を作る/作らないのゴールド (M2-TC40、M2 plan.md §4.2、CR-10) と、局所番号の規則 (5) (M2-TC41、
//! §4.3)。TC40 の 10 (`tran`) は M2-T14b の残り。

mod design_util;

use design_util::*;
use svsim_common::Idx;
use svsim_mir::{
    BitSel, DelaySpec, GateOut, InitAction, Inst, InstId, LocalSigId, ResKind, ResMode, SlotFormat,
    StoreKind,
};

/// 単位・枠の要約: `種別 解き方 [信号[要素][先頭のビット +: 幅]] 枠:枠の先頭のビット[>単位のビット+:幅] 遅延`
/// (`>` 以下は、タップが単位の一部だけのとき)。
fn units(g: &Gen) -> Vec<String> {
    let d = g.d();
    let n = &d.nets;
    n.units
        .iter()
        .map(|u| {
            let mode = match u.mode {
                ResMode::Res4 { s } => format!("Res4({s:?})"),
                ResMode::Strength => "Strength".to_owned(),
            };
            assert_eq!(u.mode == ResMode::Strength, u.strength_off.is_some());
            let ms: Vec<String> = n.members[u.members.start as usize..u.members.end as usize]
                .iter()
                .map(|m| {
                    let e = m.elem.map(|e| format!("[{e}]")).unwrap_or_default();
                    let name = g.s(d.signals[m.sig].name);
                    format!("{name}{e}[{}+:{}]", m.bit_lo, u.width)
                })
                .collect();
            let ts: Vec<String> = n.taps[u.taps.start as usize..u.taps.end as usize]
                .iter()
                .map(|t| {
                    let c = n.slots[t.slot].constant.is_some();
                    let k = if c { "c" } else { "d" };
                    let part = if (t.unit_bit_lo, t.width) == (0, u.width) {
                        String::new()
                    } else {
                        format!(">{}+:{}", t.unit_bit_lo, t.width)
                    };
                    format!("{k}{}:{}{part}", t.slot.as_u32(), t.slot_bit_lo)
                })
                .collect();
            let dl = u
                .delay
                .map(|x| format!(" #({},{},{:?})", x.rise, x.fall, x.turnoff))
                .unwrap_or_default();
            let dc = u.decay.map(|x| format!(" decay={x}")).unwrap_or_default();
            format!(
                "{:?} {mode} {} <- {}{dl}{dc}",
                u.kind,
                ms.join(" "),
                ts.join(" ")
            )
        })
        .collect()
}

fn check(body: &str, want: &[&str]) -> Gen {
    let g = gen_full(&format!(
        "module top; reg a, b, c; reg [7:0] p, q; {body} endmodule\n"
    ));
    g.assert_verified();
    let got = units(&g);
    assert_eq!(got, want, "{body}");
    g
}

/// TC40 の 1 (CR-10): M1 の設計集には単位も枠も無い。
#[test]
fn m1_designs_have_no_units() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/designs");
    let mut n = 0;
    for e in std::fs::read_dir(&root).unwrap() {
        let p = e.unwrap().path();
        let (dir, top) = (p.file_name().unwrap().to_string_lossy(), p.join("top.v"));
        if dir.starts_with("m2a_") || !top.is_file() {
            continue;
        }
        // 複数のファイルの設計・`include` のある設計は、ここでは飛ばす (design_designs.rs が検証する)。
        let g = gen_src(&std::fs::read_to_string(top).unwrap());
        if g.gen_.is_some() {
            let t = &g.d().nets;
            assert!(t.units.is_empty() && t.slots.is_empty(), "{dir}");
            n += 1;
        }
    }
    assert!(n >= 30, "{n}");
}

/// TC40 の 2・3 (§4.2、R-7): 1 つのドライバか、重ならないドライバだけなら直接書く。
#[test]
fn single_or_disjoint_drivers_are_direct() {
    for body in [
        "wire w; assign w = a;",
        "wire [7:0] w; assign w[3:0] = p[3:0]; assign w[7:4] = q[3:0];",
        "wand w; assign w = a;",
        // 強度の既定 (strong0, strong1) を書いたもの、0 の遅延 (m-9)。
        "wire w; assign (strong0, strong1) w = a;",
        "wire #0 w; assign w = a;",
    ] {
        let g = check(body, &[]);
        assert!(g.d().nets.slots.is_empty(), "{body}");
        assert_eq!(g.d().signals[g.sig("top", "w")].store, StoreKind::Plain);
    }
}

/// TC40 の 4〜7・9 (§4.2 の条件 1〜4、§3.4)。
#[test]
fn units_by_condition() {
    check(
        "wire w; assign w = a; assign w = b;",
        &["Wire Res4(Strong) w[0+:1] <- d0:0 d1:0"],
    );
    check(
        "tri0 t; assign t = a;",
        &["Tri0 Res4(Strong) t[0+:1] <- d0:0"],
    );
    check("supply0 s;", &["Supply0 Strength s[0+:1] <- "]);
    check(
        "wire w; assign (weak0, weak1) w = a;",
        &["Wire Res4(Weak) w[0+:1] <- d0:0"],
    );
    check(
        "wire #3 w; assign w = a;",
        &["Wire Res4(Strong) w[0+:1] <- d0:0 #(3,3,None)"],
    );
    // 強度の違うドライバ、0 側と 1 側の違う強度、弱い tri1、遅延のある tri0 は強度で解く (§3.4)。
    check(
        "wire w; assign (weak0, weak1) w = a; assign w = b;",
        &["Wire Strength w[0+:1] <- d0:0 d1:0"],
    );
    check(
        "wire w; assign (strong0, highz1) w = a;",
        &["Wire Strength w[0+:1] <- d0:0"],
    );
    check(
        "tri1 t; assign (weak0, weak1) t = a;",
        &["Tri1 Strength t[0+:1] <- d0:0"],
    );
    check(
        "tri0 #(1,2) t; assign t = a;",
        &["Tri0 Strength t[0+:1] <- d0:0 #(1,2,None)"],
    );
}

/// §6.6.4、§28.16.2: `trireg` の 3 番目の遅延は減衰時間、電荷強度の既定は medium。
#[test]
fn trireg_charge_and_decay() {
    check(
        "trireg (small) #(1,2,30) t; assign t = a; trireg u;",
        &[
            "Trireg { charge: Small } Strength t[0+:1] <- d0:0 #(1,2,None) decay=30",
            "Trireg { charge: Medium } Strength u[0+:1] <- ",
        ],
    );
}

/// TC40 の 12: ビットごとに必要な所だけ。1 つのドライバの触る範囲は一緒に枠へ移る (R-7 (c))。
#[test]
fn only_the_contended_bits() {
    let g = check(
        "wire [1023:0] n; assign n[1023] = a; assign n[1023] = b; assign n[7:0] = p;",
        &["Wire Res4(Strong) n[1023+:1] <- d0:0 d1:0"],
    );
    let (d, n) = (g.d(), g.sig("top", "n"));
    assert_eq!(d.nets.sig_segs.len(), 1);
    // 初期値 (§4.12 の 1): 直接書くビットは X、ほかは Z。
    assert!(
        d.init
            .iter()
            .any(|i| matches!(i, InitAction::Const { sig, .. } if *sig == n))
    );
    check(
        "wire [7:0] w; assign w[5:0] = p[5:0]; assign w[7:4] = q[3:0];",
        &[
            "Wire Res4(Strong) w[0+:4] <- d0:0",
            "Wire Res4(Strong) w[4+:2] <- d0:4 d1:0",
            "Wire Res4(Strong) w[6+:2] <- d1:2",
        ],
    );
}

/// TC40 の 13: 配列は要素ごと。枠は要素 1 個の大きさで、規則 (5) の `SlotEntry.off` は書く要素の先頭を指す。
#[test]
fn array_element_units() {
    let g = check(
        "wire [7:0] m [0:15]; assign m[5] = p; assign m[5] = q; assign m[9] = p;",
        &["Wire Res4(Strong) m[5][0+:8] <- d0:0 d1:0"],
    );
    let d = g.d();
    let m = g.sig("top", "m");
    for s in d.nets.slots.iter() {
        let x = &d.signals[s.sig];
        assert_eq!((s.target, s.elem), (m, Some(5)));
        assert_eq!((x.ty, x.storage.array.is_none()), (d.signals[m].ty, true));
    }
    let ds: Vec<_> = drive_entries(&g, "top");
    assert_eq!(ds.len(), 3);
    assert_eq!(ds[0].sig, d.nets.slots.iter().next().unwrap().sig);
    // m[9] は直接。要素 9 の先頭。
    let base = d.signals[m].storage.off;
    let step = d.signals[m].ty.storage_words();
    assert_eq!((ds[2].sig, ds[2].off.0), (m, base.0 + 9 * step));
}

/// インスタンスの規則 (5) の局所番号の実体。
fn drive_entries(g: &Gen, hier: &str) -> Vec<svsim_mir::SlotEntry> {
    let i: InstId = g.inst(hier);
    let map = &g.g().maps[g.d().insts[i].spec];
    map.slots
        .iter()
        .enumerate()
        .filter(|(_, o)| matches!(o, svsim_mirgen::slots::SlotOrigin::Drive(..)))
        .map(|(k, _)| g.d().slot(i, LocalSigId::new(k)))
        .collect()
}

/// TC40 の 15 (§4.6): `pullup` は強度の面を持つ定数の枠。
#[test]
fn pullup_is_a_constant_slot() {
    let g = check(
        "wire w; pullup (w); assign w = a;",
        &["Wire Strength w[0+:1] <- c0:0 d1:0"],
    );
    let s = g.d().nets.slots.iter().next().unwrap();
    assert_eq!(s.format, SlotFormat::Strength);
    assert!(s.strength_off.is_some());
}

/// 配列の全要素が要る種別 (`tri1`) は要素ごとに単位を作る。
#[test]
fn array_of_tri1_expands() {
    let g = check(
        "tri1 [1:0] m [0:3]; assign m[2] = p[1:0];",
        &[
            "Tri1 Res4(Strong) m[2][0+:2] <- d0:0",
            "Tri1 Res4(Strong) m[0][0+:2] <- ",
            "Tri1 Res4(Strong) m[1][0+:2] <- ",
            "Tri1 Res4(Strong) m[3][0+:2] <- ",
        ],
    );
    assert!(g.d().nets.units.iter().all(|u| u.kind == ResKind::Tri1));
}

/// §10.3.3: 遅延のあるベクタは、ドライバが分かれていても 1 つの単位 (遅延をネット全体の値で選ぶため)。
#[test]
fn delayed_vector_is_one_unit() {
    check(
        "wire [7:0] #(2,3) w; assign w[3:0] = p[3:0]; assign w[7:4] = q[3:0];",
        &["Wire Res4(Strong) w[0+:8] <- d0:0>0+:4 d1:0>4+:4 #(2,3,None)"],
    );
}

/// §23.3.3、§4.5: 部分選択の接続は 1 つの複数メンバの単位で、`PortConn` を作らない。
#[test]
fn alias_port_makes_one_unit() {
    let g = gen_full(
        "module c(output [1:0] o); assign o = 2'b10; endmodule\n\
         module top; wire [7:0] w; c u(.o(w[5:4])); endmodule\n",
    );
    g.assert_verified();
    assert_eq!(
        units(&g),
        ["Wire Res4(Strong) w[4+:2] o[0+:2] <- d0:0"],
        "{}",
        g.dump()
    );
    assert!(
        !g.d()
            .procs
            .iter()
            .any(|p| matches!(p.kind, svsim_mir::ProcKind::PortConn { .. }))
    );
}

/// TC41 (§4.3): 本体を共有する 2 つのインスタンスで、片方だけが多重ドライバ。駆動の位置は片方がネット、
/// もう片方が枠を指し、読む側 (規則 (1)) はどちらも解決した後のネットを指す。
#[test]
fn shared_body_with_one_contended_instance() {
    let g = gen_full(
        "module leaf(output o, input a, output r); assign o = a; assign r = o; endmodule\n\
         module top; reg a; wire p, q, x, y; leaf u1(p, a, x); leaf u2(q, a, y);\n\
           assign q = 1'b0;\n\
           initial begin a = 1; #1 $display(\"%b%b%b%b\", p, x, q, y); end endmodule\n",
    );
    g.assert_verified();
    let d = g.d();
    assert_eq!(
        d.insts[g.inst("top.u1")].spec,
        d.insts[g.inst("top.u2")].spec
    );
    let kind = |e: svsim_mir::SlotEntry| d.signals[e.sig].store;
    let (e1, e2) = (drive_entries(&g, "top.u1"), drive_entries(&g, "top.u2"));
    assert_eq!(e1[0].sig, g.sig("top", "p"));
    assert!(matches!(kind(e2[0]), StoreKind::DriverSlot(_)));
    assert_eq!(g.sig("top.u2", "o"), g.sig("top", "q"));
    let (out, _) = run_design(&g, &[]);
    assert_eq!(out.lines().next(), Some("11xx"));
}

/// R-4 (§4.5 の判定の順序): 変数とつながる側のネットが単位を要るなら連続代入、要らなければまとめる。
#[test]
fn variable_port_is_collapsed_only_without_a_unit() {
    let src = |pull: &str| {
        format!(
            "module c(input i); {pull} endmodule\n\
             module top; reg r; c u(.i(r)); endmodule\n"
        )
    };
    let g = gen_full(&src(""));
    g.assert_verified();
    assert_eq!(g.sig("top.u", "i"), g.sig("top", "r"));
    let g = gen_full(&src("pullup (i);"));
    g.assert_verified();
    assert_ne!(g.sig("top.u", "i"), g.sig("top", "r"));
    assert_eq!(units(&g).len(), 1);
}

/// §10.3.2 (表 10-1): 連続代入の左辺は定数の選択だけ。どのビットのドライバか決まらない形は EL0407。
#[test]
fn dynamic_select_on_a_resolved_net_is_el0407() {
    for body in [
        "wire [3:0] w; integer i; assign w[i] = a; assign w = 4'h0;",
        "wire m [0:3]; integer i; assign m[i] = a;",
        "wire [3:0] w; integer i; assign #1 w[i] = a;",
    ] {
        let g = gen_src(&format!("module top; reg a; {body} endmodule\n"));
        assert!(g.front_ok(), "{}", g.dump());
        let codes: Vec<_> = g.gen_diags.iter().map(|d| d.code.unwrap().0).collect();
        assert_eq!(codes, ["EL0407"], "{body}");
    }
}

/// §4.3 の規則 (5): 連続代入・ポート接続の本体の書き込みは要素の選択を持たない (要素は `SlotEntry.off`)。
/// 定数関数の添字 (§11.2.1) も同じ。
#[test]
fn continuous_stores_have_no_element_select() {
    let g = gen_full(
        "module c(output [3:0] o); assign o = 1; endmodule\n\
         module top; wire [7:0] m [0:4]; wire t [0:1][0:1]; reg a;\n\
           function integer f(input integer n); f = n + 1; endfunction\n\
           assign m[0] = a; assign #1 m[f(0)] = a; assign {m[f(1)], t[f(0)][0]} = {8'h1, a};\n\
           c u(m[f(2)]); assign m[f(3)][f(4)] = a; endmodule\n",
    );
    g.assert_verified();
    let mut n = 0;
    for p in g.d().procs.iter() {
        if !matches!(
            p.kind,
            svsim_mir::ProcKind::ContAssign { .. } | svsim_mir::ProcKind::PortConn { .. }
        ) {
            continue;
        }
        for i in p.body.blocks.iter().flat_map(|b| &b.insts) {
            match i {
                Inst::Store { dst, .. } | Inst::DriveDelayed { dst, .. } => {
                    assert!(dst.sel.elem.is_none(), "{i:?}");
                    n += 1;
                }
                Inst::DrivePart { .. } => n += 1,
                _ => {}
            }
        }
    }
    assert_eq!(n, 7);
}

/// §4.3: 1 つの特殊化のインスタンスで駆動の位置の形が食い違えば、最初のインスタンスに合わせず内部エラーにする
/// (今のエラボは作らないので、ドライバの表を書き換えて確かめる)。
#[test]
fn inconsistent_drive_shapes_are_an_internal_error() {
    let src = "module c(input a); wire [3:0] w; wire m [0:1]; assign w[2] = a; assign m[1] = a;\n\
               endmodule\n\
               module top; reg a; c u1(a); c u2(a); endmodule\n";
    let mut g = gen_src(src);
    let u2 = g.inst("top.u2");
    let base = g.design.take().unwrap();
    let run = |edit: &dyn Fn(&mut svsim_elab::Driver)| {
        let mut e = base.clone();
        e.drivers
            .drivers
            .iter_mut()
            .filter(|d| d.inst == u2 && matches!(d.kind, svsim_elab::DriverKind::ContAssign(_)))
            .for_each(edit);
        let mut ds = svsim_common::diag::DiagSink::new();
        let mut names = g.interner.clone();
        let r = svsim_mirgen::design::generate_instances(&e, &mut names, &mut ds);
        let codes: Vec<_> = ds.into_sorted().iter().map(|d| d.code.unwrap().0).collect();
        assert_eq!(r.is_none(), !codes.is_empty());
        codes
    };
    assert!(run(&|_| ()).is_empty());
    // 何も書かない (`Discard`) と、要素の決まらない (`Keep`) インスタンス。
    assert_eq!(run(&|d| d.bits = d.bits.map(|_| (0, 0))), ["EL0408"]);
    assert_eq!(run(&|d| d.elem = None), ["EL0408"]);
}

/// 枠の幅と `DrivePart` の要約: 枠ごとの (対象の先頭のビット, 幅) と、本体の `DrivePart` の幅。
fn narrow(g: &Gen) -> (Vec<(u32, u32)>, Vec<u32>) {
    let d = g.d();
    let slots = d.nets.slots.iter();
    let slots = slots.map(|s| (s.bit_lo, d.signals[s.sig].ty.width().unwrap()));
    let insts = d.procs.iter().flat_map(|p| p.body.blocks.iter());
    let parts = insts.flat_map(|b| &b.insts).filter_map(|i| match i {
        Inst::DrivePart { width, .. } => Some(*width),
        _ => None,
    });
    (slots.collect(), parts.collect())
}

/// M2-T14a-slot: 枠は駆動するビットの幅だけ。1 本のバスを N 個の出力ポートで分けて駆動しても O(N)。
#[test]
fn slots_have_the_width_of_the_driven_bits() {
    let words = |n: u32| {
        let ffs: String = (0..n)
            .map(|i| format!("ff u{i}(c, n[{}:{}]);\n", 4 * i + 3, 4 * i))
            .collect();
        let g = gen_full(&format!(
            "module ff(input c, output reg [3:0] q); always @(posedge c) q <= 1; endmodule\n\
             module top; reg c; wire [{}:0] n; {ffs} assign n[0] = 1'b1; endmodule\n",
            4 * n - 1
        ));
        g.assert_verified();
        let (slots, _) = narrow(&g);
        assert!(slots.iter().all(|s| s.1 <= 4), "{slots:?}");
        g.d().layout.len_words()
    };
    let (a, b) = (words(16), words(128));
    assert!(b <= 8 * a, "{a} -> {b} words");
}

/// M2-T14a-slot: 同じ特殊化で、枠に書くインスタンスと、直接 (対象の途中のビットに) 書くインスタンス。位置は
/// `NetTable.drives` だけにあり、どのインスタンスも同じ直接の位置なら普通の定数の選択のまま。
#[test]
fn drive_positions_differ_between_instances() {
    let leaf = "module leaf(output [7:0] o, input a); assign o[2:1] = {a, a}; endmodule\n";
    let g = gen_full(&format!(
        "{leaf}module top; reg a; wire [7:0] p, q; leaf u1(p, a); leaf u2(q, a);\n\
           assign q[1] = 1'b0;\n\
           initial begin a = 1; #1 $display(\"%b %b\", p, q); end endmodule\n"
    ));
    g.assert_verified();
    assert_eq!(narrow(&g), (vec![(1, 1), (1, 2)], vec![1, 2]));
    let pos = |h: &str| g.d().nets.drives.of(g.inst(h)).to_vec();
    assert_eq!((pos("top.u1"), pos("top.u2")), (vec![1], vec![0]));
    let (out, _) = run_design(&g, &[]);
    assert_eq!(out.lines().next(), Some("zzzzz11z zzzzz1xz"));

    let g = gen_full(&format!(
        "{leaf}module top; reg a; wire [7:0] p, q; leaf u1(p, a); leaf u2(q, a); endmodule\n"
    ));
    g.assert_verified();
    assert!(narrow(&g) == (vec![], vec![]) && g.d().nets.is_empty());
    let stores = g.d().procs.iter().flat_map(|p| p.body.blocks.iter());
    let n = stores
        .flat_map(|b| &b.insts)
        .filter(|i| {
            matches!(i, Inst::Store { dst, .. }
            if dst.sel.bits == BitSel::Const { lo: 1, width: 2 })
        })
        .count();
    assert_eq!(n, 1);
}

/// §11.5.1: 範囲をはみ出す選択のはみ出したビットは捨てる。枠には中のビットだけが入る。
#[test]
fn out_of_range_bits_are_discarded() {
    let g = gen_full(
        "module top; reg [3:0] v; wire [7:0] w, x; assign w[9:6] = v; assign w[7] = 1'b0;\n\
           assign #1 x[1:-2] = v; assign x[0] = 1'bz;\n\
           initial begin v = 4'b0110; #2 $display(\"%b %b\", w, x); end endmodule\n",
    );
    g.assert_verified();
    let (slots, _) = narrow(&g);
    assert_eq!(slots, [(6, 2), (7, 1), (0, 2), (0, 1)]);
    let (out, _) = run_design(&g, &[]);
    assert_eq!(out.lines().next(), Some("x0zzzzzz zzzzzz01"));
}

/// §4.6: `pullup` の定数は同じ幅・値で共有し、X の枠は定数を持たない。
#[test]
fn slot_initial_values_are_shared() {
    let n = |k: usize| {
        let pulls: String = (0..k).map(|i| format!("pullup (w[{i}]);")).collect();
        let g = gen_full(&format!(
            "module top; reg a; wire [63:0] w; {pulls} assign w = {{64{{a}}}}; endmodule\n"
        ));
        g.assert_verified();
        let d = g.d();
        let slots: Vec<_> = d.nets.slots.iter().map(|s| (s.sig, s.constant)).collect();
        let cs: std::collections::BTreeSet<_> = slots.iter().filter_map(|s| s.1).collect();
        assert_eq!((slots.len(), cs.len()), (k + 1, 1));
        for i in d.init.iter() {
            if let InitAction::Const { sig, .. } = i {
                assert!(slots.iter().all(|s| s.0 != *sig || s.1.is_some()));
            }
        }
    };
    n(1);
    n(20);
}

/// ゲートの要約: `種類 出力... <- 入力...`。端子は `名前[要素].ビット` で、枠なら `>d番号`、強度付きの読みは `!`。
fn gates(g: &Gen) -> Vec<String> {
    let d = g.d();
    let n = &d.nets;
    n.gates
        .indices()
        .map(|k| {
            let pin = |p: &svsim_mir::GatePin| {
                let e = p.elem.map(|e| format!("[{e}]")).unwrap_or_default();
                let o = match p.out {
                    Some(GateOut::Slot(s)) => format!(">d{}", s.as_u32()),
                    _ => String::new(),
                };
                let r = if p.reads_strength { "!" } else { "" };
                format!("{}{e}.{}{o}{r}", g.s(d.signals[p.sig].name), p.bit)
            };
            let (outs, ins): (Vec<_>, Vec<_>) = n.pins(k).iter().partition(|p| p.out.is_some());
            let list =
                |v: Vec<&svsim_mir::GatePin>| v.into_iter().map(pin).collect::<Vec<_>>().join(" ");
            format!("{} {} <- {}", n.gates[k].kind.name(), list(outs), list(ins))
        })
        .collect()
}

/// TC40 の 14 (§4.2、§4.10): 既定の強度の n 入力ゲートと buf/not は、ドライバが 1 つなら直接書く。0 の遅延は無いのと
/// 同じ (m-9)。
#[test]
fn plain_gates_write_directly() {
    let g = check("wire y; and #0 g(y, a, b);", &[]);
    assert_eq!(gates(&g), ["and y.0 <- a.0 b.0"]);
    let n = &g.d().nets;
    assert_eq!(n.gates.iter().next().unwrap().delay, None);
    assert_eq!(n.gate_sens.get(g.sig("top", "a")).items.len(), 1);
    assert!(n.gate_sens.get(g.sig("top", "y")).is_empty());
    assert!(n.gate_strength_sens.is_empty());
    let g = check("wire [3:0] y; not #(2, 3) (y[1], y[3], p[5]);", &[]);
    assert_eq!(gates(&g), ["not y.1 y.3 <- p.5"]);
    let d = g.d().nets.gates.iter().next().unwrap().delay;
    let want = DelaySpec {
        rise: 2,
        fall: 3,
        turnoff: None,
    };
    assert_eq!(d, Some(want));
}

/// M2-T11c: 感度の表は、読む (信号, 要素, ビット) ごとにそのビットのゲートだけを持つ。
#[test]
fn gate_sensitivity_is_per_bit() {
    use svsim_mir::net::sens_pos;
    let g = check(
        "wire [3:0] y; wire [3:0] m [0:1]; and (y[0], p[5], p[1]); not (y[1], p[5]); buf (y[2], m[1][3]);",
        &[],
    );
    g.assert_verified();
    let t = &g.d().nets.gate_sens;
    let at = |n: &str| {
        let l = t.get(g.sig("top", n));
        let l = l.at.iter().zip(l.items);
        l.map(|(&p, g)| (p, g.as_u32())).collect::<Vec<_>>()
    };
    assert_eq!(at("p"), [(1, 0), (5, 0), (5, 1)]);
    assert_eq!(at("m"), [(sens_pos(Some(1), 3), 2)]);
}

/// TC40 の 8 (§4.2 の 3、V-120): z/L/H を出しうるゲートは 1 つでも強度の枠 (1 ビット) に書く。既定でない強度の
/// ゲートは 4 値の枠。
#[test]
fn gates_with_driver_slots() {
    let g = check(
        "wire [7:0] w; wire d, e; bufif1 (w[3], d, e);",
        &["Wire Strength w[3+:1] <- d0:0"],
    );
    assert_eq!(gates(&g), ["bufif1 w.3>d0 <- d.0 e.0"]);
    let s = g.d().nets.slots.iter().next().unwrap();
    assert_eq!((s.format, s.bit_lo), (SlotFormat::Strength, 3));
    assert_eq!(g.d().signals[s.sig].ty.width(), Some(1));
    let g = check(
        "wire w; and (pull0, weak1) (w, a, b);",
        &["Wire Strength w[0+:1] <- d0:0"],
    );
    let s = g.d().nets.slots.iter().next().unwrap();
    assert_eq!(s.format, SlotFormat::Value4);
    // MOS のデータは強度付きで読む (R-2)。
    let g = check(
        "wire w, t; pullup (t); cmos (w, t, a, b);",
        &[
            "Wire Strength w[0+:1] <- d0:0",
            "Wire Strength t[0+:1] <- c1:0",
        ],
    );
    assert_eq!(gates(&g), ["cmos w.0>d0 <- t.0! a.0 b.0"]);
    assert_eq!(
        g.d()
            .nets
            .gate_strength_sens
            .get(g.sig("top", "t"))
            .items
            .len(),
        1
    );
    // 同じネットの 2 つの出力 (§28.5)。
    let g = check(
        "wire w; buf (w, w, a);",
        &["Wire Res4(Strong) w[0+:1] <- d0:0 d1:0"],
    );
    assert_eq!(gates(&g), ["buf w.0>d0 w.0>d1 <- a.0"]);
}

/// §4.10、規則 (6): 入力の式は隠れたネット、定数は値ごとに 1 つ。出力が範囲外だけのゲートは作らない (§11.5.1)。
#[test]
fn hidden_gate_inputs() {
    let g = check(
        "wire [1:0] y; and (y[0], a & b, 1'b1, c), (y[1], 1'b1, {a, b}); buf (y[2], a);",
        &[],
    );
    assert_eq!(
        gates(&g),
        [
            "and y.0 <- $gate0$in1.0 $const1.0 c.0",
            "and y.1 <- $const1.0 b.0"
        ]
    );
    let hidden = g.d().signals.iter();
    let hidden = hidden.filter(|s| s.kind == svsim_mir::SignalKind::Hidden);
    assert_eq!(hidden.count(), 2);
}
