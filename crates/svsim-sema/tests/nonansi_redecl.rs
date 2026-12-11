//! 非 ANSI のポート宣言・旧形式の引数と、それに続く変数の宣言の組み合わせ (M1-T27)。
//!
//! - モジュール: IEEE 1800-2023 §23.2.2.1 / 1364-2005 §12.3.3。型 (ネット型・変数の型) を書かない
//!   方向の宣言は、同じ名前のネット・変数の宣言とどちらの順でも 1 つにまとまる。範囲は両方に
//!   あれば一致 (`SM0111`)。入力ポートを変数で宣言し直す `input a; reg a;` は SV の変数の入力
//!   ポート (§23.2.2.3) なので `UN0216` (M3)。
//! - 関数・タスクの旧形式の引数 (1364-2005 §10.2.1/§10.4.1、1800-2023 §13.3/§13.4): モジュールと
//!   同じ規則でまとめる。タスク・関数の引数はもともと変数なので、入力でも良い。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_sema::hir::{DeclRole, PortDir, SubrId};

/// タスク `t` の宣言部分 `body` のモジュール。
fn task_src(body: &str) -> String {
    format!("module m;\n task t;\n {body}\n begin end\n endtask\nendmodule\n")
}

/// lowering と型検査の両方の診断のコード (エラーと警告)。
fn all_codes(src: &str) -> Vec<&'static str> {
    let l = lower(src);
    let mut c = l.codes();
    if l.errors().is_empty() {
        with_typeck(&l, "m", |cx| c.extend(ty_codes(cx)));
    }
    c
}

/// 引数 `n` の幅・符号・実数か (型検査の結果)。
fn arg_type(src: &str, n: &str) -> svsim_mir::VType {
    let l = lower(src);
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        assert!(ty_codes(cx).is_empty(), "{src}: {:?}", ty_codes(cx));
        let (d, _) = l.decl(l.module("m"), n);
        cx.decl_type(d).vtype
    })
}

/// §13.3/§13.4: 型の無い方向の宣言 + 変数の宣言 (どちらの順でも) は 1 つの引数。
#[test]
fn subr_arg_redeclared_as_variable() {
    for (body, width, signed) in [
        ("input x; reg [7:0] x;", Some(8), false),
        ("reg [7:0] x; input x;", Some(8), false),
        ("input [7:0] x; reg [7:0] x;", Some(8), false),
        ("reg [7:0] x; input [7:0] x;", Some(8), false),
        ("input x; integer x;", Some(32), true),
        ("integer x; input x;", Some(32), true),
        ("input x; time x;", Some(64), false),
        ("output x; reg [3:0] x;", Some(4), false),
        ("inout x; reg [3:0] x;", Some(4), false),
        // §23.2.2.1 と同じ: どちらかが signed なら signed。
        ("input signed [7:0] x; reg [7:0] x;", Some(8), true),
        ("input [7:0] x; reg signed [7:0] x;", Some(8), true),
    ] {
        let src = task_src(body);
        let t = arg_type(&src, "x");
        assert_eq!(t.width(), width, "{body}");
        assert_eq!(t.is_signed(), signed, "{body}");
    }
    for body in [
        "input x; real x;",
        "real x; input x;",
        "input x; realtime x;",
    ] {
        let src = task_src(body);
        assert_eq!(arg_type(&src, "x"), svsim_mir::VType::Real, "{body}");
    }
}

/// まとめた引数は引数の並びに 1 回だけ、方向の宣言の順に並ぶ。
#[test]
fn subr_merged_arg_order_and_role() {
    let src = "module m;\n\
               task t; reg [3:0] b; input a; output b; integer a; begin end endtask\n\
               function integer f; input v; integer v; f = v; endfunction\n\
               endmodule\n";
    let l = lower(src);
    l.assert_clean();
    let m = l.module("m");
    let t = &m.subrs[SubrId::from_u32(0)];
    let names: Vec<&str> = t.args.iter().map(|d| l.name(m.decls[*d].name)).collect();
    assert_eq!(names, vec!["a", "b"]);
    let dirs: Vec<PortDir> = t
        .args
        .iter()
        .map(|d| match m.decls[*d].role {
            DeclRole::SubrArg { dir, .. } => dir,
            _ => panic!("not an argument"),
        })
        .collect();
    assert_eq!(dirs, vec![PortDir::Input, PortDir::Output]);
    let f = &m.subrs[SubrId::from_u32(1)];
    assert_eq!(f.args.len(), 1);
    with_typeck(&l, "m", |cx| {
        assert!(ty_codes(cx).is_empty());
        let sig = cx.subr_sig(SubrId::from_u32(0));
        let w: Vec<Option<u32>> = sig.args.iter().map(|(_, t)| t.width()).collect();
        assert_eq!(w, vec![Some(32), Some(4)]);
        let sig = cx.subr_sig(SubrId::from_u32(1));
        assert_eq!(sig.args[0].1.width(), Some(32));
    });
}

/// 重複は SM0003: 方向の宣言の重複、変数の宣言の重複、型を書いた方向の宣言との組み合わせ
/// (1364-2005 §12.3.3「型を含むポート宣言は完全な宣言」と同じ規則)。
#[test]
fn subr_arg_duplicates() {
    for body in [
        "input x; input x;",
        "input x; reg x; reg x;",
        "output x; reg x; reg x;",
        "integer x; input integer x;",
        "input integer x; integer x;",
        "output real x; real x;",
        "real x; output real x;",
        "output real x; integer x;",
        "real x; output integer x;",
        "integer x; input x; input x;",
        "input integer x; input integer x;",
        "input reg x; reg x;",
        "input x; event x;",
    ] {
        let l = lower(&task_src(body));
        assert_eq!(l.errors(), vec!["SM0003"], "{body}");
    }
    // ANSI の引数は宣言し直せない。
    let l = lower("module m; task t(input x); reg x; begin end endtask endmodule\n");
    assert_eq!(l.errors(), vec!["SM0003"]);
}

/// 範囲の整合 (§23.2.2.1 と同じ): 両方に範囲があれば一致 (SM0111)、範囲を integer/time/real に
/// 付けることになる組み合わせは SM0115。片方だけの範囲はその範囲 (モジュールと同じ暫定)。
#[test]
fn subr_arg_range_rules() {
    assert_eq!(
        all_codes(&task_src("input [7:0] x; reg [3:0] x;")),
        vec!["SM0111"]
    );
    assert_eq!(
        all_codes(&task_src("reg [3:0] x; input [7:0] x;")),
        vec!["SM0111"]
    );
    for body in [
        "input [31:0] x; integer x;",
        "input [63:0] x; time x;",
        "input [3:0] x; real x;",
    ] {
        assert_eq!(all_codes(&task_src(body)), vec!["SM0115"], "{body}");
    }
    assert_eq!(
        arg_type(&task_src("input [7:0] x; reg x;"), "x").width(),
        Some(8)
    );
}

/// モジュール (§23.2.2.1、1364-2005 §12.3.3): 出力ポートは変数で宣言し直してよい。入力・双方向
/// ポートを変数で宣言し直すのは 1364-2005 では不可 (入力・双方向ポートはネット。1364-2005
/// §12.3.9.1)、SV では変数の入力ポート (§23.2.2.3) なので UN0216 (M3)。
#[test]
fn module_port_redeclared_as_variable() {
    for src in [
        "module m(q); output q; integer q; endmodule\n",
        "module m(q); integer q; output q; endmodule\n",
        "module m(q); output q; time q; endmodule\n",
        "module m(q); output [7:0] q; reg [7:0] q; endmodule\n",
        "module m(q); input q; wire [3:0] q; endmodule\n",
    ] {
        lower(src).assert_clean();
    }
    for src in [
        "module m(a); input a; integer a; endmodule\n",
        "module m(a); input a; reg [7:0] a; endmodule\n",
        "module m(a); time a; input a; endmodule\n",
    ] {
        assert_eq!(lower(src).errors(), vec!["UN0216"], "{src}");
    }
    for src in [
        "module m(x); input x; input x; endmodule\n",
        "module m(x); output x; reg x; reg x; endmodule\n",
        "module m(x); output integer x; integer x; endmodule\n",
    ] {
        assert_eq!(lower(src).errors(), vec!["SM0003"], "{src}");
    }
    assert_eq!(
        all_codes("module m(q); output [31:0] q; integer q; endmodule\n"),
        vec!["SM0115"]
    );
}
