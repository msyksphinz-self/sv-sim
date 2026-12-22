//! M1-T11-fix の修正の回帰テスト (パラメータの循環、副作用のある添字、出力ポートの左辺値、範囲・幅の
//! 桁あふれ、連結のサイズなし定数、定数関数の診断、lint、書式の警告、遅延の `IntSize`)。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_common::diag::Severity;
use svsim_sema::consteval::{ConstValue, eval_const};

fn codes_of(src: &str) -> Vec<&'static str> {
    let l = lower(src);
    with_typeck(&l, "m", |cx| ty_codes(cx))
}

/// M-1: 定数関数を経由したパラメータの循環は SM0116 を 1 回。型と値の幅がそろう (§6.20.2)。
#[test]
fn parameter_cycle_through_function() {
    let src = "module m; parameter A = f(1); \
               function integer f(input integer x); f = A + x; endfunction endmodule";
    let l = lower(src);
    with_typeck(&l, "m", |cx| {
        assert_eq!(ty_codes(cx), vec!["SM0116"]);
        let (d, _) = l.decl(l.module("m"), "A");
        let t = cx.decl_type(d).vtype;
        let v = cx.param_value(d);
        assert_eq!(v.natural_type().width(), t.width());
        // 関数の本体の中の A の参照も型と値がそろう。
        for (i, x) in cx.texprs.iter_enumerated() {
            if let svsim_sema::typeck::TExprKind::Const(c) = x.kind
                && let ConstValue::Int { v, .. } = &cx.consts[c]
            {
                assert_eq!(Some(v.width()), x.ty.width(), "{i:?}");
            }
        }
    });
    // 直接の循環 (前方参照は T10 の SM0002 になるので、範囲付きで自分を参照する形)。
    let l = lower(
        "module m; parameter [7:0] B = g(0); function [7:0] g(input integer x); g = B; endfunction endmodule",
    );
    with_typeck(&l, "m", |cx| {
        assert_eq!(ty_codes(cx), vec!["SM0116"]);
        let (d, _) = l.decl(l.module("m"), "B");
        assert_eq!(cx.param_value(d).natural_type().width(), Some(8));
        assert_eq!(cx.decl_type(d).vtype.width(), Some(8));
    });
}

/// M-2: 副作用のある関数呼び出しを含む添字は畳み込まない (動的な選択のまま)。
#[test]
fn index_with_side_effects_not_folded() {
    let src = "module m; reg [7:0] a; reg y;
        function integer f(input integer x); begin $display(\"called\"); f = x; end endfunction
        initial y = a[f(3)]; endmodule";
    let l = lower(src);
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let r = *stmt_roots(cx).last().unwrap();
        let s = texpr_str(cx, &l.interner, r);
        assert!(s.starts_with("dsel+1"), "{s}");
        assert!(cx.texpr(r).effects);
    });
}

/// M-3: 出力・双方向ポートに左辺値でない式をつなぐと SM0018 (§23.3.3)。
#[test]
fn output_port_needs_lvalue() {
    use svsim_mir::VType;
    use svsim_sema::hir::{Conns, PortDir};
    use svsim_sema::typeck::typeck_port_conn;
    let l = lower(
        "module s(output [7:0] z, inout [7:0] q); endmodule
         module m; reg [7:0] a, b; wire [7:0] w; s u1(a + b, 3); s u2(w, {w[3:0], w[7:4]}); endmodule",
    );
    with_typeck(&l, "m", |cx| {
        let p8 = VType::int(8, false, true);
        for (k, inst) in cx.module.instances.clone().iter().enumerate() {
            let Conns::Ordered(c) = &inst.ports else {
                panic!()
            };
            let _ = typeck_port_conn(cx, c[0].unwrap(), p8, PortDir::Output);
            let _ = typeck_port_conn(cx, c[1].unwrap(), p8, PortDir::Inout);
            let n = ty_codes(cx).iter().filter(|c| **c == "SM0018").count();
            // u1 の 2 つ (`a + b`、`3`) だけ。u2 (ネット、選択の連結) は良い。
            assert_eq!(n, 2, "after instance {k}");
        }
    });
}

/// 5: 範囲・部分選択の幅の桁あふれは SM0106。
#[test]
fn width_overflow() {
    let c = codes_of("module m; reg [9223372036854775807:-9223372036854775808] q; endmodule");
    assert!(c.contains(&"SM0106"), "{c:?}");
    let c = codes_of(
        "module m; reg [7:0] d; reg y; \
         initial y = d[64'sh7fff_ffff_ffff_ffff:-64'sh7fff_ffff_ffff_ffff]; endmodule",
    );
    assert!(c.contains(&"SM0106"), "{c:?}");
}

/// 6: 連結の中のサイズなし定数は SM0117 (§11.4.12、[要VCS確認 V-54])。
#[test]
fn unsized_constant_in_concat() {
    assert_eq!(
        codes_of("module m; reg [7:0] a; reg [40:0] y; initial y = {1, a}; endmodule"),
        vec!["SM0117"]
    );
    assert_eq!(
        codes_of("module m; reg [7:0] a; reg [40:0] y; initial y = {2{'hf}}; endmodule"),
        vec!["SM0117"]
    );
    assert!(
        codes_of("module m; reg [7:0] a; reg [40:0] y; initial y = {1'b1, a}; endmodule")
            .is_empty()
    );
}

/// 7: 64 ビットを超える範囲の値は SM0108。
#[test]
fn range_too_large() {
    assert_eq!(
        codes_of("module m; reg [\"abcdefghi\":0] q; endmodule"),
        vec!["SM0108"]
    );
}

/// 8: T10 が診断した関数 (中にタイミング制御) を定数文脈で呼んでも SM0108 を重ねない。
#[test]
fn no_duplicate_for_t10_errors() {
    let l = lower(
        "module m; function integer f(input integer x); begin #1 f = x; end endfunction \
         parameter P = f(1); endmodule",
    );
    assert!(l.codes().contains(&"SM0016"), "{}", l.dump_diags());
    with_typeck(&l, "m", |cx| {
        assert!(ty_codes(cx).is_empty(), "{:?}", ty_codes(cx))
    });
}

/// 9: 定数関数の局所の unpacked 配列は UN0219 (M3)。
#[test]
fn local_array_in_constant_function() {
    assert_eq!(
        codes_of(
            "module m; function integer f(input integer x); reg [7:0] t [0:3]; f = x; endfunction \
             parameter P = f(1); endmodule"
        ),
        vec!["UN0219"]
    );
}

/// 11: 書式の誤りは警告 (SM0113、[要VCS確認 V-53])。
#[test]
fn format_error_is_warning() {
    let l = lower("module m; reg [7:0] a; initial $display(\"%d %d\", a); endmodule");
    with_typeck(&l, "m", |cx| {
        let d = &cx.diagnostics()[0];
        assert_eq!(d.code.unwrap().0, "SM0113");
        assert_eq!(d.severity, Severity::Warning);
    });
}

/// T6e: 遅延の直下の `IntSize` 1 トークン (`#1 'h5` の `1`) は 10 進の符号なし整数 (A.8.7)。
#[test]
fn delay_int_size_literal() {
    let l = lower("module m; reg [7:0] r; initial r = #1 'h5; endmodule");
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        assert!(ty_codes(cx).is_empty());
        let m = cx.module;
        let (delay, rhs) = m
            .stmts
            .iter()
            .find_map(|s| match &s.kind {
                svsim_sema::hir::StmtKind::Assign {
                    rhs,
                    timing: Some(svsim_sema::hir::Timing::Delay(d)),
                    ..
                } => Some((*d, *rhs)),
                _ => None,
            })
            .unwrap();
        let d = cx.root(delay).unwrap();
        assert_eq!(texpr_str(cx, &l.interner, d), "c:u32");
        assert_eq!(eval_const(cx, d).unwrap().to_i64(), Some(1));
        let r = cx.root(rhs).unwrap();
        assert_eq!(eval_const(cx, r).unwrap().to_i64(), Some(5));
    });
}

/// §11.5.1、§11.2.1、§13.4.3: 部分選択の両端と幅は定数式なので、定数関数を呼べる (実行時には評価しない)。
/// 信号を読む関数は定数でない (SM0104)。
#[test]
fn part_select_bounds_may_call_constant_functions() {
    let src = |body: &str| {
        format!(
            "module m; wire [7:0] v; reg [7:0] y; integer i;
             function integer f(input integer x); f = x + 1; endfunction
             function integer g(input integer x); g = x + i; endfunction
             {body} endmodule"
        )
    };
    for ok in [
        "assign v[f(2):f(0)] = 0;",
        "assign v[1 +: f(2)] = 0;",
        "initial y = v[f(6) -: f(1)];",
    ] {
        assert!(codes_of(&src(ok)).is_empty(), "{ok}");
    }
    for bad in ["assign v[g(2):0] = 0;", "initial y = v[1 +: g(1)];"] {
        assert_eq!(codes_of(&src(bad)), ["SM0104"], "{bad}");
    }
}
