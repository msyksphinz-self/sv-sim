//! M1-T12-fix の sema 側の回帰テスト: 配列要素の定数式の添字の畳み込み (§11.5.2)、no-op の
//! システムタスクの引数を型付けしないこと (PLAN §10.4)。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_sema::hir::ExprKind;
use svsim_sema::typeck::{SelectKind, TExprKind};

/// 配列要素の添字の種類を、HIR の添字の式の出現順に集める (`Const` なら値の種類だけ)。
fn elem_index_kinds(src: &str) -> Vec<&'static str> {
    let l = lower(src);
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let mut out = Vec::new();
        for t in cx.texprs.iter() {
            if let TExprKind::Select {
                sel: SelectKind::Elem { index },
                ..
            } = t.kind
            {
                out.push(match cx.texprs[index].kind {
                    TExprKind::Const(_) => "const",
                    _ => "dyn",
                });
            }
        }
        assert!(ty_codes(cx).is_empty(), "{:?}", ty_codes(cx));
        out
    })
}

/// §11.5.2 (M1-T12-fix M-2): 定数式の添字 (`m[I-1]`) は定数に畳み込む。変数の添字は畳まない。
#[test]
fn constant_element_index_is_folded() {
    let k = elem_index_kinds(
        "module m; localparam I = 1; reg [7:0] a [0:3]; reg [1:0] j; reg [7:0] x;\n\
         initial begin x = a[I-1]; a[I+1] = x; x = a[j]; end endmodule",
    );
    assert_eq!(k, ["const", "const", "dyn"]);
}

/// 副作用を含む添字 (`$random`) は畳まない (`probe` と同じ規則)。値が X を含む定数式も畳まない。
#[test]
fn effectful_or_unknown_index_is_not_folded() {
    let k = elem_index_kinds(
        "module m; localparam I = 1; reg [7:0] a [0:3]; reg [7:0] x;\n\
         initial begin x = a[$random % 4]; x = a[I + 2'bx0]; end endmodule",
    );
    assert_eq!(k, ["dyn", "dyn"]);
}

/// 畳んだ定数の値は添字の値 (宣言の範囲の値のまま。正規化は `ArrayLayout`)。
#[test]
fn folded_index_value() {
    let l = lower("module m; localparam B = 3; reg r [2:5]; reg x; initial x = r[B+1]; endmodule");
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        let v: Vec<i64> = cx
            .texprs
            .iter()
            .filter_map(|t| match t.kind {
                TExprKind::Select {
                    sel: SelectKind::Elem { index },
                    ..
                } => match cx.texprs[index].kind {
                    TExprKind::Const(c) => cx.consts[c].to_i64(),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(v, [4]);
    });
}

/// PLAN §10.4 (M1-T12-fix 10): no-op のシステムタスク (`$fsdbDumpvars`) の引数は値として型付けしない
/// (階層名・インスタンス名があっても `SM0114` を出さない)。
#[test]
fn noop_task_args_are_not_typed() {
    let l = lower(
        "module leaf; endmodule\n\
         module m; leaf u(); initial begin $fsdbDumpvars(0, m); $fsdbDumpvars(0, m.u); $fsdbDumpvars(0, u); end endmodule",
    );
    l.assert_clean();
    with_typeck(&l, "m", |cx| {
        assert!(ty_codes(cx).is_empty(), "{:?}", ty_codes(cx));
        let m = cx.module;
        for (e, x) in m.exprs.iter_enumerated() {
            if matches!(x.kind, ExprKind::HierName(_)) {
                assert!(cx.root(e).is_none());
            }
        }
    });
}
