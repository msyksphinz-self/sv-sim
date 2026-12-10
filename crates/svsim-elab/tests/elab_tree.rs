//! インスタンス木・トップ・パラメータ・特殊化・ポートの接続 (IEEE 1800-2023 §23.3、§23.10、
//! plan.md §4.5、test-plan TC44)。

mod common;

use common::*;
use svsim_elab::{ElabOptions, SpecId};
use svsim_sema::hir::PortDir;

/// §23.3.1: `--top` が無ければ、どこからもインスタンス化されないモジュールが全部トップ (名前のバイト順)。
#[test]
fn tops_are_uninstantiated_modules_in_name_order() {
    let e = elab(
        "module b; c u(); endmodule\n\
         module c; endmodule\n\
         module a; endmodule\n",
    );
    let d = e.assert_clean();
    let tops: Vec<&str> = d
        .tops
        .iter()
        .map(|t| d.insts[*t].hier_name.as_str())
        .collect();
    assert_eq!(tops, ["a", "b"]);
    assert_eq!(e.hier_names(), ["a", "b", "b.u"]);
}

/// §23.3.1: `--top b` なら `b` だけ。指定の順に並ぶ。
#[test]
fn explicit_tops() {
    let src = "module b; endmodule\nmodule a; endmodule\nmodule z; endmodule\n";
    let e = elab_opts(
        src,
        &ElabOptions {
            tops: vec!["b".into()],
            ..ElabOptions::default()
        },
    );
    assert_eq!(e.hier_names(), ["b"]);
    let e = elab_opts(
        src,
        &ElabOptions {
            tops: vec!["z".into(), "a".into()],
            ..ElabOptions::default()
        },
    );
    assert_eq!(e.hier_names(), ["z", "a"]);
}

/// §23.3.1: `--top` の名前が無ければ `EL0004`。
#[test]
fn missing_top_is_el0004() {
    let e = elab_opts(
        "module a; endmodule\n",
        &ElabOptions {
            tops: vec!["nope".into()],
            ..ElabOptions::default()
        },
    );
    e.assert_has("EL0004");
    assert!(e.design.is_none());
}

/// 空の設計は `EL0005`。
#[test]
fn empty_design_is_el0005() {
    let e = elab("");
    e.assert_has("EL0005");
    assert!(e.design.is_none());
}

/// インスタンスは前順 (DFS) で番号が付き、子はモジュールの中の出現順 (plan.md §4.5)。
#[test]
fn instances_are_numbered_in_preorder() {
    let e = elab(
        "module leaf; endmodule\n\
         module mid; leaf l1(); leaf l2(); endmodule\n\
         module top; mid m1(); leaf x(); mid m2(); endmodule\n",
    );
    e.assert_clean();
    assert_eq!(
        e.hier_names(),
        [
            "top",
            "top.m1",
            "top.m1.l1",
            "top.m1.l2",
            "top.x",
            "top.m2",
            "top.m2.l1",
            "top.m2.l2"
        ]
    );
    let d = e.d();
    let m2 = e.inst("top.m2");
    assert_eq!(d.insts[m2].depth, 1);
    assert_eq!(d.insts[m2].def, Some(2));
    assert_eq!(d.insts[m2].parent, Some(e.inst("top")));
    assert_eq!(d.child(m2, 1), e.inst("top.m2.l2"));
    assert_eq!(d.insts[e.inst("top")].children.len(), 3);
}

/// §23.3: 未定義のモジュールは `EL0001`。
#[test]
fn undefined_module_is_el0001() {
    let e = elab("module top; nosuch u(); endmodule\n");
    e.assert_has("EL0001");
    assert!(e.design.is_none());
}

/// 再帰的なインスタンス化は `EL0002` で止まる (TC44)。
#[test]
fn recursive_instantiation_is_el0002() {
    let e = elab("module m; m u(); endmodule\n");
    e.assert_has("EL0002");
    assert!(e.design.is_none());
    let e = elab(
        "module a; b u(); endmodule\nmodule b; a u(); endmodule\nmodule tb; a x(); endmodule\n",
    );
    e.assert_has("EL0002");
    // パラメータを変えながらの再帰も (generate の無い M1 では) 止まる。
    let e = elab(
        "module m #(parameter N = 3); m #(N - 1) u(); endmodule\nmodule tb; m x(); endmodule\n",
    );
    e.assert_has("EL0002");
}

/// 燃料: インスタンスの数が上限を超えたら `EL0003`。
#[test]
fn instance_fuel() {
    let src = "module l; endmodule\nmodule t; l a(); l b(); l c(); l d(); endmodule\n";
    let e = elab_opts(
        src,
        &ElabOptions {
            fuel: 3,
            ..ElabOptions::default()
        },
    );
    e.assert_has("EL0003");
    assert!(e.design.is_none());
    let e = elab_opts(
        src,
        &ElabOptions {
            fuel: 5,
            ..ElabOptions::default()
        },
    );
    e.assert_clean();
}

/// §23.10.2: 上書き後の値で既定値の式を評価する (`B = A * 2` → 6。TC44)。
#[test]
fn param_override_then_defaults() {
    let e = elab(
        "module m #(parameter A = 1, parameter B = A * 2) (); endmodule\n\
         module top; m #(.A(3)) u1(); m u2(); m #(5) u3(); m #(4, 1) u4(); endmodule\n",
    );
    e.assert_clean();
    assert_eq!(e.param(e.inst("top.u1"), "B"), 6);
    assert_eq!(e.param(e.inst("top.u2"), "B"), 2);
    assert_eq!(e.param(e.inst("top.u3"), "A"), 5);
    assert_eq!(e.param(e.inst("top.u3"), "B"), 10);
    assert_eq!(e.param(e.inst("top.u4"), "B"), 1);
}

/// §23.10.2: 上書きの式は親の文脈 (親のパラメータ) で評価する。本体の `parameter` (旧形式) も上書きできる。
#[test]
fn param_override_uses_parent_context() {
    let e = elab(
        "module m; parameter W = 1; reg [W-1:0] r; endmodule\n\
         module top #(parameter P = 3); m #(P + 1) u(); endmodule\n",
    );
    e.assert_clean();
    let u = e.inst("top.u");
    assert_eq!(e.param(u, "W"), 4);
    let r = e.decl(u, "r");
    assert_eq!(
        e.d().spec_of(u).typed.decl_type(r).vtype.width(),
        Some(4),
        "§6.20.2: the range uses the overridden value"
    );
}

/// §6.20.1、§23.10.2: `localparam` は上書きできない (TC44)。無い名前・多すぎる位置指定も `EL0006`。
#[test]
fn param_override_errors() {
    let e = elab(
        "module m #(parameter A = 1) (); localparam L = 2; endmodule\n\
         module top; m #(.L(3)) u(); endmodule\n",
    );
    e.assert_has("EL0006");
    let e =
        elab("module m #(parameter A = 1) (); endmodule\nmodule top; m #(.Z(3)) u(); endmodule\n");
    e.assert_has("EL0006");
    let e =
        elab("module m #(parameter A = 1) (); endmodule\nmodule top; m #(1, 2) u(); endmodule\n");
    e.assert_has("EL0006");
    // §6.20.1: パラメータの並びがあるとき、本体の parameter は localparam。
    let e = elab(
        "module m #(parameter A = 1) (); parameter B = 2; endmodule\n\
         module top; m #(.B(3)) u(); endmodule\n",
    );
    e.assert_has("EL0006");
    // 定数でない上書き。
    let e = elab(
        "module m #(parameter A = 1) (); endmodule\n\
         module top; reg r; m #(r) u(); endmodule\n",
    );
    e.assert_has("EL0006");
}

/// plan.md §5.1 R-3: パラメータ値の列が同じインスタンスは特殊化を共有する (TC44)。
#[test]
fn specializations_are_shared() {
    let e = elab(
        "module m #(parameter A = 1) (); endmodule\n\
         module top; m u1(); m #(1) u2(); m #(.A(2)) u3(); m #(2) u4(); endmodule\n",
    );
    let d = e.assert_clean();
    let s = |n: &str| d.insts[e.inst(n)].spec;
    assert_eq!(s("top.u1"), s("top.u2"));
    assert_eq!(s("top.u3"), s("top.u4"));
    assert_ne!(s("top.u1"), s("top.u3"));
    // top と m の 2 種類。
    assert_eq!(d.specs.len(), 3);
    assert_eq!(d.specs[s("top.u1")].insts.len(), 2);
}

/// 同じパラメータ値のインスタンス 1 万個 → 特殊化 1 個 (TC44)。
#[test]
fn ten_thousand_instances_one_spec() {
    let mut src = String::from("module leaf; reg r; endmodule\nmodule row;\n");
    for i in 0..100 {
        src.push_str(&format!("  leaf l{i}();\n"));
    }
    src.push_str("endmodule\nmodule top;\n");
    for i in 0..100 {
        src.push_str(&format!("  row r{i}();\n"));
    }
    src.push_str("endmodule\n");
    let e = elab(&src);
    let d = e.assert_clean();
    assert_eq!(d.insts.len(), 1 + 100 + 10_000);
    assert_eq!(d.specs.len(), 3);
    let leaf = d.insts[e.inst("top.r99.l99")].spec;
    assert_eq!(d.specs[leaf].insts.len(), 10_000);
    assert_eq!(leaf, SpecId::from_u32(2));
}

/// 段階 2 の型検査の診断は、同じモジュールの特殊化が 2 つあっても同じものは 1 回 (lib.rs の doc)。
#[test]
fn body_diagnostics_once_per_module() {
    let e = elab(
        "module m #(parameter A = 1) (); reg [7:0] r; initial $display(\"%d %d\", r); endmodule\n\
         module top; m #(1) u1(); m #(2) u2(); endmodule\n",
    );
    // SM0113 (書式と引数の数の不一致、警告。M1-T11-fix 以降は既定で出る。SM0122 は lint のときだけ)
    assert_eq!(
        e.codes().iter().filter(|c| **c == "SM0113").count(),
        1,
        "{}",
        e.dump()
    );
    assert!(e.design.is_some(), "warnings only");
}

/// §23.3.2: 位置指定と名前付きの接続。接続の無いポートは `expr: None`。
#[test]
fn port_binding() {
    let e = elab(
        "module m (input a, input [3:0] b, output y); assign y = a; endmodule\n\
         module top; wire w1, w2, y1, y2; wire [3:0] v;\n\
           m u1 (w1, v, y1);\n\
           m u2 (.y(y2), .a(w2));\n\
         endmodule\n",
    );
    let d = e.assert_clean();
    let top = e.inst("top");
    let c1 = d.port_conns(top, 0);
    assert_eq!(c1.len(), 3);
    assert!(c1.iter().all(|c| c.expr.is_some()));
    assert_eq!(c1[2].dir, PortDir::Output);
    let c2 = d.port_conns(top, 1);
    assert!(c2[0].expr.is_some() && c2[1].expr.is_none() && c2[2].expr.is_some());
    // 型付きの木は親の特殊化にある。
    let sp = d.spec_of(top);
    assert!(sp.typed.root(c2[0].expr.unwrap()).is_some());
    // ポートの型は子の特殊化の宣言の型。
    let u1 = d.spec_of(e.inst("top.u1"));
    assert_eq!(u1.ports[1].ty.width(), Some(4));
}

/// §23.3.2: 無い名前のポート・多すぎる位置指定は `EL0007`。§23.3.3: 出力ポートの接続の階層名が
/// イベントを指すのは `EL0010` (左辺値でない式 `.y(a & b)` は型検査の `SM0018`。M1-T11-fix の
/// `typeck_port_conn` が出すのでエラボは重ねて出さない)。
#[test]
fn port_binding_errors() {
    let m = "module m (input a, output y); assign y = a; endmodule\n";
    let e = elab(&format!(
        "{m}module top; wire w; m u (.a(w), .z(w)); endmodule\n"
    ));
    e.assert_has("EL0007");
    let e = elab(&format!(
        "{m}module top; wire w; m u (w, w, w); endmodule\n"
    ));
    e.assert_has("EL0007");
    let e = elab(&format!(
        "{m}module ev; event e; endmodule\n\
         module top; wire a; ev x(); m u (.a(a), .y(x.e)); endmodule\n"
    ));
    e.assert_has("EL0010");
    assert!(e.design.is_none());
    // ポートの無いモジュールの `()` は誤りではない。
    let e = elab("module n; endmodule\nmodule top; n u(); endmodule\n");
    e.assert_clean();
}

/// §23.3.3: ポートの幅の違いは警告 (`SM0123`、暫定 [V-30])。設計はできる。
#[test]
fn port_width_mismatch_warns() {
    let e = elab(
        "module m (input [7:0] a); endmodule\n\
         module top; wire [3:0] n; wire [15:0] w; m u1 (.a(n)); m u2 (.a(w)); endmodule\n",
    );
    assert_eq!(
        e.codes().iter().filter(|c| **c == "SM0123").count(),
        2,
        "{}",
        e.dump()
    );
    assert!(e.design.is_some());
}

/// `elaborate` (`Arc<Hir>` を受け取る版) も同じ結果を返す。
#[test]
fn elaborate_arc_api() {
    let e = elab_arc(
        "module leaf; endmodule\nmodule top; leaf u(); endmodule\n",
        &ElabOptions::default(),
    );
    assert_eq!(e.hier_names(), ["top", "top.u"]);
}

/// インスタンス木の深さに比例して Rust のスタックを使わない (作業用の列で前順に作る)。
/// 深さ 3000 の木 (各段に下向きの階層参照あり) を、小さなスタック (256 KiB) のスレッドでエラボする
/// (パースと lowering は大きなスタックで先に済ませる)。
#[test]
fn deep_instance_tree_uses_no_recursion() {
    const N: usize = 3000;
    let mut src = String::new();
    for i in 0..N - 1 {
        src.push_str(&format!(
            "module m{i}; reg r; m{} u(); initial u.r = 1; endmodule\n",
            i + 1
        ));
    }
    src.push_str(&format!("module m{}; reg r; endmodule\n", N - 1));
    let (interner, hir) = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || lower_only(&src))
        .unwrap()
        .join()
        .unwrap();
    let (n, depth) = std::thread::Builder::new()
        .stack_size(256 << 10)
        .spawn(move || {
            let mut ds = svsim_common::diag::DiagSink::new();
            let d = svsim_elab::elaborate(
                std::sync::Arc::new(hir),
                &interner,
                &ElabOptions::default(),
                &mut ds,
            )
            .expect("design");
            assert!(ds.is_empty());
            (d.insts.len(), d.insts.iter().map(|i| i.depth).max())
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(n, N);
    assert_eq!(depth, Some(N as u32 - 1));
}

/// §6.20.2、§10.8 (M1-T12-fix M-1): 型・範囲のあるパラメータの上書きの式は、パラメータの型への代入
/// として親の文脈で評価する (`8'hFF + 8'h01` を 9 ビットで計算して 256)。型の無いパラメータは自己決定
/// (8 ビットで桁あふれして 0)。[要VCS確認 V-56]
#[test]
fn typed_param_override_uses_param_type() {
    let e = elab(
        "module c #(parameter [8:0] P = 0, parameter Q = 0) (); endmodule\n\
         module top; c #(.P(8'hFF + 8'h01), .Q(8'hFF + 8'h01)) u(); endmodule\n",
    );
    e.assert_clean();
    let u = e.inst("top.u");
    assert_eq!(e.param(u, "P"), 256);
    assert_eq!(e.param(u, "Q"), 0);
    // 前のパラメータの上書きが後のパラメータの型に効く (`[W:0]` の W を上書き)。
    let e = elab(
        "module c #(parameter W = 3, parameter [W:0] P = 0) (); endmodule\n\
         module top; c #(.W(8), .P(8'hFF + 8'h01)) u(); endmodule\n",
    );
    e.assert_clean();
    assert_eq!(e.param(e.inst("top.u"), "P"), 256);
    // 位置指定でも同じ。
    let e = elab(
        "module c #(parameter [8:0] P = 0) (); endmodule\n\
         module top; c #(8'hFF + 8'h01) u(); endmodule\n",
    );
    e.assert_clean();
    assert_eq!(e.param(e.inst("top.u"), "P"), 256);
}

/// §6.20.2、§6.12.1 (m-7): 実数を integer のパラメータに上書きすると丸める (2.5 → 3)。
#[test]
fn real_override_of_integer_param() {
    let e = elab(
        "module c #(parameter integer N = 0) (); endmodule\n\
         module top; c #(2.5) u(); endmodule\n",
    );
    e.assert_clean();
    assert_eq!(e.param(e.inst("top.u"), "N"), 3);
}

/// §6.20.2 (m-7): 型の無いパラメータは値の型を持つので、`#(4'd1)` と `#(1)` は別の特殊化。
#[test]
fn untyped_param_type_distinguishes_specs() {
    let e = elab(
        "module c #(parameter P = 0) (); endmodule\n\
         module top; c #(4'd1) a(); c #(1) b(); c #(4'd1) x(); endmodule\n",
    );
    let d = e.assert_clean();
    let s = |n: &str| d.insts[e.inst(n)].spec;
    assert_ne!(s("top.a"), s("top.b"));
    assert_eq!(s("top.a"), s("top.x"));
}

/// §23.10.2.1、§6.20.1 (m-7): パラメータの並びが無いモジュールでは、本体の `parameter` を宣言順に
/// 位置指定で上書きする (`localparam` は数えない)。
#[test]
fn positional_override_of_body_params() {
    let e = elab(
        "module c; parameter A = 1; localparam L = 2; parameter B = 3; endmodule\n\
         module top; c #(10, 20) u(); endmodule\n",
    );
    e.assert_clean();
    let u = e.inst("top.u");
    assert_eq!(e.param(u, "A"), 10);
    assert_eq!(e.param(u, "L"), 2);
    assert_eq!(e.param(u, "B"), 20);
}

/// m-2: 相互再帰だけの設計 (トップが 0 個) は、インスタンス化の閉路を `EL0002` で報告する。
#[test]
fn mutual_recursion_without_tops_is_el0002() {
    let e = elab("module a; b u(); endmodule\nmodule b; a u(); endmodule\n");
    e.assert_has("EL0002");
    assert!(!e.codes().contains(&"EL0005"), "{}", e.dump());
    assert!(
        e.diags
            .iter()
            .any(|d| d.message.contains("a -> b -> a") || d.message.contains("b -> a -> b")),
        "{}",
        e.dump()
    );
}

/// nit: 空のポート (`module m(a, , b)`) に式をつなぐと警告 `EL0012`。
#[test]
fn empty_port_connection_warns() {
    let e = elab(
        "module m (a, , b); input a, b; endmodule\n\
         module top; wire x, y, z; m u (x, y, z); endmodule\n",
    );
    e.assert_has("EL0012");
    assert!(e.design.is_some());
}
