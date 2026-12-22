//! M1-T14b: 局所番号の規則 (plan.md §5.1)、ポートコラプス (§23.3.3、plan.md §5.6、R-22)、階層参照
//! (`inst_slots`/`inst_refs`、M1-T24)、初期化 (§5.5、§6.8、R-26)、`proc_insts` (§6.5 規則 1)、
//! `static_sens`、VCD の宣言の情報 (plan.md §6.7)、配置の溢れ (R-24)。

mod design_util;

use design_util::*;
use svsim_common::Idx;
use svsim_elab::SiteKey;
use svsim_mir::{
    InitAction, InitFill, InstTarget, ProcKind, SignalKind, VType, VarDecl, VcdVarType,
};
use svsim_mirgen::design::{FuncSource, ProcSource};
use svsim_mirgen::slots::{SiteRes, SlotOrigin};
use svsim_sema::hir::ExprKind;
use svsim_sema::typeck::ConvKind;

/// 規則 (1) 宣言順、(2) static なサブルーチンを SubrId 順 × 宣言順、automatic は番号なし、
/// (3) 階層参照 (値の位置だけ)。
#[test]
fn numbering_rules_5_1() {
    let g = gen_src(
        "module sub; reg [3:0] q; endmodule
         module top;
           reg a;
           function [7:0] f(input [7:0] x); reg [7:0] t; begin t = x; f = t; end endfunction
           task automatic at(input [3:0] y); reg [3:0] z; z = y; endtask
           wire w;
           sub u();
           initial begin : blk reg b; b = u.q[0]; a = u.q[1]; end
         endmodule",
    );
    g.assert_verified();
    let top = g.inst("top");
    let map = &g.g().maps[g.d().insts[top].spec];
    let name = |o: &SlotOrigin| match *o {
        SlotOrigin::Decl(d) => {
            let e = g.e();
            g.s(e.hir.modules[map.module].decls[d].name).to_owned()
        }
        SlotOrigin::Hier(k) => format!("hier{k}"),
        SlotOrigin::Port { decl, .. } => format!("port{}", decl.index()),
        SlotOrigin::Drive(_, leaf) => format!("drive{leaf}"),
        SlotOrigin::GateInput { gate, term } => format!("gate{gate}.{term}"),
    };
    let names: Vec<String> = map.slots.iter().map(name).collect();
    // (1) a, w, b (モジュールとプロセスの名前付きブロック)、(2) f の f (戻り値), x, t (HIR の宣言順)、
    // (3) u.q の 2 か所 (同じ解決先でも位置ごと)。automatic の at の y, z は番号なし。
    assert_eq!(
        names,
        ["a", "w", "b", "f", "x", "t", "hier0", "hier1"],
        "{names:?}"
    );
    assert_eq!(map.n_decl_slots, 6);
    let d = g.d();
    assert_eq!(d.specs[d.insts[top].spec].n_slots, 8);
    // 規則 (3) のスロットは相手の実体を指す。
    let q = g.sig("top.u", "q");
    assert_eq!(d.slot(top, svsim_mir::LocalSigId::new(6)).sig, q);
    assert_eq!(d.slot(top, svsim_mir::LocalSigId::new(7)).sig, q);
    // static の関数の変数は SubrStatic、automatic の引数は Auto の置き場所。
    assert_eq!(d.signals[g.sig("top", "t")].kind, SignalKind::SubrStatic);
    let at = d
        .funcs
        .iter()
        .find(|f| f.lifetime == svsim_mir::Lifetime::Automatic)
        .unwrap();
    assert!(matches!(
        at.params[0].place,
        svsim_mir::ParamPlace::Auto(a) if a.index() == 0
    ));
    assert_eq!(at.body.autos.len(), 1);
}

/// §23.3.3、plan.md §5.6: 同じ幅のネットはコラプスし、子の名前は別名に残る。符号の違いはよい (R-22)。
#[test]
fn port_collapse_and_aliases() {
    let g = gen_src(
        "module c(input signed [7:0] i, output reg [7:0] o); always @(i) o = i; endmodule
         module top; wire [7:0] a; wire [7:0] b; c u(.i(a), .o(b)); endmodule",
    );
    g.assert_verified();
    let d = g.d();
    let a = g.sig("top", "a");
    let b = g.sig("top", "b");
    assert_eq!(g.sig("top.u", "i"), a);
    assert_eq!(g.sig("top.u", "o"), b);
    let u = g.inst("top.u");
    let al = &d.signals[b].aliases;
    assert_eq!(al.len(), 1);
    assert_eq!((al[0].inst, g.s(al[0].name)), (u, "o"));
    // 別名は子の宣言 (output reg)、本体は親の宣言 (wire)。plan.md §6.7。
    assert_eq!(
        al[0].decl,
        Some(VarDecl {
            var_type: VcdVarType::Reg,
            range: Some((7, 0))
        })
    );
    assert_eq!(d.signals[b].decl.unwrap().var_type, VcdVarType::Wire);
    // 信号は 2 個だけ (別の信号を作らない)。ポート接続のプロセスも無い。
    assert_eq!(d.signals.len(), 2);
    assert!(
        !d.procs
            .iter()
            .any(|p| matches!(p.kind, ProcKind::PortConn { .. }))
    );
    // 親の信号の型は親の宣言 (符号なし)、子は自分の宣言の型で読む (R-22)。
    assert_eq!(d.signals[a].ty, VType::int(8, false, true));
}

/// 幅の違い・式の接続はコラプスせず PortConn。出力ポートはポートの型 → 接続先の幅の変換 (§23.3.3)。
#[test]
fn port_conn_when_not_collapsible() {
    let g = gen_src(
        "module c(input [7:0] i, output signed [3:0] o); assign o = i[3:0]; endmodule
         module top; reg [3:0] n; reg [7:0] m; wire [7:0] y; wire [1:0] z;
           c u1(.i(n), .o(y));
           c u2(.i(m + 1), .o(z));
         endmodule",
    );
    g.assert_verified();
    let d = g.d();
    let gen_ = g.g();
    let pcs: Vec<_> = gen_
        .proc_src
        .iter()
        .filter_map(|s| match s {
            ProcSource::PortConn(pc) => Some(pc),
            _ => None,
        })
        .collect();
    assert_eq!(pcs.len(), 4);
    // u1.o (4 ビット符号付き) → y (8 ビット): 符号拡張。u2.o → z (2 ビット): 切り詰め。
    let outs: Vec<_> = pcs
        .iter()
        .filter(|p| p.dir == svsim_sema::hir::PortDir::Output)
        .map(|p| p.out_conv.clone())
        .collect();
    assert_eq!(
        outs,
        vec![
            vec![(
                ConvKind::Extend { signed: true },
                VType::int(8, false, true)
            )],
            vec![(ConvKind::Truncate, VType::int(2, false, true))]
        ]
    );
    // 子のポートの信号は親の特殊化の規則 (4) の局所番号で指し、子の実体を写す。
    let top = g.inst("top");
    let map = &gen_.maps[d.insts[top].spec];
    for pc in &pcs {
        for &(decl, slot) in &pc.child_slots {
            assert!(
                matches!(map.slots[slot.index()], SlotOrigin::Port { decl: x, .. } if x == decl)
            );
            let child = g.e().insts[top].children[pc.def as usize];
            let want = d.slot(
                child,
                gen_.maps[d.insts[child].spec].decl_slot(decl).unwrap(),
            );
            assert_eq!(d.slot(top, slot), want);
        }
    }
    // 子のポートは別の信号 (コラプスしない)。
    assert_ne!(g.sig("top.u1", "i"), g.sig("top", "n"));
    // 入力の接続 m + 1 の感度は m。static_sens は m → その PortConn の実体。
    let m = g.sig("top", "m");
    let pis = d.static_sens.get(m);
    assert_eq!(pis.len(), 1);
    assert!(matches!(
        d.procs[d.proc_insts[pis[0]].proc].kind,
        ProcKind::PortConn { .. }
    ));
}

/// 下向きの階層参照 (M1-T24): 呼び出し・スコープ・信号の引数。自分自身の名前は Same。
#[test]
fn hier_refs_and_inst_refs() {
    let g = gen_src(
        "module sub; reg [3:0] q; task t; q = 0; endtask initial begin : blk end endmodule
         module top; sub u1(); sub u2();
           initial begin
             u1.t; u2.t;
             $dumpvars(1, top.u1);
             $dumpvars(1, u2.q);
             $dumpvars(1, top);
             $printtimescale(u1.blk);
           end
         endmodule",
    );
    g.assert_verified();
    let d = g.d();
    let gen_ = g.g();
    let top = g.inst("top");
    let (u1, u2) = (g.inst("top.u1"), g.inst("top.u2"));
    let map = &gen_.maps[d.insts[top].spec];
    let mut calls = Vec::new();
    let mut scopes = Vec::new();
    let mut sigs = Vec::new();
    for r in &map.sites {
        match *r {
            SiteRes::Call { target, func } => calls.push((target, func)),
            SiteRes::Scope(s) => scopes.push(s),
            SiteRes::Sig(s) => sigs.push(s),
            SiteRes::Slot(_) => panic!("no value sites here"),
            SiteRes::Unresolved => panic!("unresolved"),
        }
    }
    assert_eq!(calls.len(), 2);
    let tgt = |t: InstTarget| d.resolve_inst(top, t);
    assert_eq!(tgt(calls[0].0), u1);
    assert_eq!(tgt(calls[1].0), u2);
    // 呼び出し先は相手の特殊化の関数 (u1, u2 は同じ特殊化)。
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        gen_.func_src[calls[0].1],
        FuncSource::Subr(svsim_sema::hir::SubrId::new(0))
    );
    // スコープ: top.u1 (モジュール)、top (自分 = Same)、u1.blk (名前付きブロック)。
    assert_eq!(scopes.len(), 3);
    let sub_spec = d.insts[u1].spec;
    let root = |i| d.specs[d.insts[i].spec].root_scope;
    let in_order: Vec<_> = scopes.iter().map(|s| (tgt(s.inst), s.scope)).collect();
    assert!(in_order.contains(&(u1, root(u1))));
    assert!(
        scopes
            .iter()
            .any(|s| s.inst == InstTarget::Same && s.scope == root(top))
    );
    assert!(scopes.iter().any(|s| tgt(s.inst) == u1
        && d.scopes[s.scope].kind == svsim_mir::ScopeKind::Block
        && d.scopes[s.scope].spec == sub_spec));
    // 信号の引数は相手の特殊化の局所番号 (規則 (3) のスロットを使わない)。
    assert_eq!(sigs.len(), 1);
    assert_eq!(tgt(sigs[0].inst), u2);
    assert_eq!(sigs[0].slot, g.slot("top.u2", "q"));
    assert_eq!(d.specs[d.insts[top].spec].n_slots, 0);
    // 自分自身を指す 1 つ以外は InstRefId を持つ。
    assert_eq!(d.specs[d.insts[top].spec].n_refs, 5);
}

/// §5.5、§6.8、R-26: 既定の初期値、定数の初期化子、畳めない初期化子、ネット宣言の代入。
#[test]
fn init_actions_5_5() {
    let g = gen_src(
        "module top; reg [7:0] a = 8'h5a; integer i = -1; real r = 2; reg x; wire w; wire v = x;
           reg [7:0] b = a + 1; event e; endmodule",
    );
    g.assert_verified();
    let d = g.d();
    let fill = |n: &str| {
        let s = g.sig("top", n);
        d.init.iter().find_map(|a| match *a {
            InitAction::Fill { sig, value } if sig == s => Some(value),
            _ => None,
        })
    };
    assert_eq!(fill("a"), Some(InitFill::X));
    assert_eq!(fill("x"), Some(InitFill::X));
    assert_eq!(fill("w"), Some(InitFill::Z)); // ドライバの無いネット
    assert_eq!(fill("v"), Some(InitFill::X)); // ネット宣言の代入がある
    assert_eq!(fill("r"), None);
    assert_eq!(fill("e"), None);
    // 全 Fill は初期化子より先。
    let first_other = d
        .init
        .iter()
        .position(|a| !matches!(a, InitAction::Fill { .. }))
        .unwrap();
    assert!(
        d.init[first_other..]
            .iter()
            .all(|a| !matches!(a, InitAction::Fill { .. }))
    );
    let a = g.sig("top", "a");
    let c = d
        .init
        .iter()
        .find_map(|x| match *x {
            InitAction::Const { sig, value, .. } if sig == a => Some(value),
            _ => None,
        })
        .unwrap();
    assert_eq!(d.consts.words(c), &[0x5a, 0]);
    let r = g.sig("top", "r");
    let rc = d
        .init
        .iter()
        .find_map(|x| match *x {
            InitAction::Const { sig, value, .. } if sig == r => Some(value),
            _ => None,
        })
        .unwrap();
    assert_eq!(d.consts.real(rc), Some(2.0));
    // `-1` (定数式) は定数評価で畳む (M1-T14b-fix)。
    let i = g.sig("top", "i");
    let ic = d
        .init
        .iter()
        .find_map(|x| match *x {
            InitAction::Const { sig, value, .. } if sig == i => Some(value),
            _ => None,
        })
        .unwrap();
    assert_eq!(d.consts.words(ic), &[0xffff_ffff, 0]);
    // 信号を読む `a + 1` は関数で実行する。
    let runs: Vec<_> = d
        .init
        .iter()
        .filter_map(|x| match *x {
            InitAction::Run { func, .. } => Some(g.g().func_src[func]),
            _ => None,
        })
        .collect();
    assert_eq!(runs.len(), 1);
    assert!(
        runs.iter()
            .all(|s| matches!(s, FuncSource::InitExpr { .. }))
    );
    // ネット宣言の代入は連続代入のプロセス (初期化子ではない)。
    assert!(
        g.g()
            .proc_src
            .iter()
            .any(|s| matches!(s, ProcSource::NetDeclAssign { .. }))
    );
}

/// §6.5 規則 1: 連続代入・ポート接続 (前順 × ソース順) の後に initial/always (前順 × ソース順)。
/// static_sens は読む信号 → 連続代入の実体。
#[test]
fn proc_insts_order_and_static_sens() {
    let g = gen_src(
        "module c(input [1:0] i); wire q; initial ; assign q = i[0]; endmodule
         module top; reg [1:0] a, b; wire y; initial ; c u(.i(a + b)); assign y = a & b[0];
           always @(a) ; endmodule",
    );
    g.assert_verified();
    let d = g.d();
    let kinds: Vec<(String, &'static str)> = d
        .proc_insts
        .iter()
        .map(|pi| {
            let k = match d.procs[pi.proc].kind {
                ProcKind::ContAssign { .. } => "ca",
                ProcKind::PortConn { .. } => "pc",
                ProcKind::Initial => "init",
                ProcKind::Always => "always",
                ProcKind::ForkChild { .. } => "fork",
                ProcKind::Override { .. } => "override",
            };
            (g.e().insts[pi.inst].hier_name.clone(), k)
        })
        .collect();
    let want = [
        ("top", "pc"),
        ("top", "ca"),
        ("top.u", "ca"),
        ("top", "init"),
        ("top", "always"),
        ("top.u", "init"),
    ];
    let got: Vec<(&str, &str)> = kinds.iter().map(|(a, b)| (a.as_str(), *b)).collect();
    assert_eq!(got, want);
    let a = g.sig("top", "a");
    let b = g.sig("top", "b");
    assert_eq!(d.static_sens.get(a).len(), 2); // ポート接続と assign
    assert_eq!(d.static_sens.get(b).len(), 2);
    assert_eq!(d.static_sens.get(g.sig("top", "y")).len(), 0);
    // 子の assign は子のポートの信号 i を読む。
    assert_eq!(d.static_sens.get(g.sig("top.u", "i")).len(), 1);
    // ドライバ: y は連続代入 1 個。
    let y = g.sig("top", "y");
    assert_eq!(d.signals[y].drivers.len(), 1);
    assert_eq!(
        d.drivers[d.signals[y].drivers[0]].kind,
        svsim_mir::DriverKind::ContAssign
    );
}

/// R-3: 同じパラメータ値のインスタンスは特殊化 1 個、`inst_slots` はインスタンスの数 × 信号の数。
#[test]
fn shared_specialization() {
    let mut src = String::from(
        "module leaf #(parameter W = 4); reg [W-1:0] r; wire [W-1:0] w; initial r = 0; endmodule\nmodule top;\n",
    );
    for i in 0..100 {
        src.push_str(&format!("leaf l{i}();\n"));
    }
    src.push_str("leaf #(8) big();\nendmodule\n");
    let g = gen_src(&src);
    g.assert_verified();
    let d = g.d();
    assert_eq!(d.specs.len(), 3);
    assert_eq!(d.inst_slots.len(), 101 * 2);
    // 本体は特殊化ごと (leaf の initial は 2 個)、実体はインスタンスごと。
    assert_eq!(d.procs.len(), 2);
    assert_eq!(d.proc_insts.len(), 101);
}

/// R-24: 配置がアリーナ (u32 ワード) を溢れたら EL0401 (panic しない)。
#[test]
fn huge_array_is_el0401() {
    let g = gen_src("module top; reg [127:0] m [0:2147483647]; endmodule");
    assert!(g.front_ok(), "{}", g.dump());
    // 2^31 要素 × 4 ワード = 2^33 ワード。
    assert!(g.gen_.is_none());
    assert!(
        g.gen_diags
            .iter()
            .any(|x| x.code.map(|c| c.0) == Some("EL0401")),
        "{}",
        g.dump()
    );
}

/// plan.md §6.7 の表: integer/time/real/event の宣言の情報。
#[test]
fn var_decls_of_signals() {
    let g = gen_src(
        "module top; integer i; time t; realtime rt; event e; reg [0:3] r; wire s; endmodule",
    );
    g.assert_verified();
    let d = g.d();
    let dc = |n: &str| d.signals[g.sig("top", n)].decl.unwrap();
    assert_eq!(
        (dc("i").var_type, dc("i").range),
        (VcdVarType::Integer, Some((31, 0)))
    );
    assert_eq!(
        (dc("t").var_type, dc("t").range),
        (VcdVarType::Time, Some((63, 0)))
    );
    assert_eq!(
        (dc("rt").var_type, dc("rt").range),
        (VcdVarType::Realtime, None)
    );
    assert_eq!((dc("e").var_type, dc("e").range), (VcdVarType::Event, None));
    assert_eq!(
        (dc("r").var_type, dc("r").range),
        (VcdVarType::Reg, Some((0, 3)))
    );
    assert_eq!((dc("s").var_type, dc("s").range), (VcdVarType::Wire, None));
}

/// 値の位置の階層参照の局所番号は `site_index` で引ける (T14c が使う)。
#[test]
fn value_sites_lookup() {
    let g = gen_src("module sub; reg q; endmodule module top; sub u(); initial u.q = 1; endmodule");
    g.assert_verified();
    let e = g.e();
    let top = g.inst("top");
    let sp = e.spec_of(top);
    let m = &e.hir.modules[sp.module];
    let (hexpr, _) = m
        .exprs
        .iter_enumerated()
        .find(|(_, x)| matches!(x.kind, ExprKind::HierName(_)))
        .unwrap();
    let k = sp.site_index[&SiteKey::Expr(hexpr)];
    let map = &g.g().maps[g.d().insts[top].spec];
    let SiteRes::Slot(s) = map.sites[k as usize] else {
        panic!()
    };
    assert_eq!(g.d().slot(top, s).sig, g.sig("top.u", "q"));
}

/// R-24: 1 個ずつは収まるが合計でアリーナを溢れたら EL0402。
#[test]
fn arena_overflow_is_el0402() {
    let g = gen_src(
        "module top; reg [127:0] m1 [0:536870911]; reg [127:0] m2 [0:536870911]; endmodule",
    );
    assert!(g.front_ok(), "{}", g.dump());
    assert!(g.gen_.is_none());
    assert!(
        g.gen_diags
            .iter()
            .any(|x| x.code.map(|c| c.0) == Some("EL0402")),
        "{}",
        g.dump()
    );
}
