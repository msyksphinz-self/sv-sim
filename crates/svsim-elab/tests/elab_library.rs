//! `-y`/`-v` のモジュール解決のフック (plan.md §4.5 段階 1、R-23)。

mod common;

use common::*;
use svsim_common::source::SourceMap;
use svsim_elab::ElabOptions;

fn lib(entries: &[(&str, &str)]) -> MapResolver {
    MapResolver {
        sm: SourceMap::new(),
        lib: entries
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect(),
        asked: Vec::new(),
    }
}

/// HIR に無いモジュールはフックで探して足す。足したモジュールの中のインスタンスもたどる。
/// フックで読んだモジュールはトップにしない。
#[test]
fn resolves_missing_modules_through_hook() {
    let mut r = lib(&[
        (
            "adder",
            "module adder; leaf l(); endmodule\nmodule spare; endmodule\n",
        ),
        ("leaf", "module leaf; endmodule\n"),
    ]);
    let e = elab_with(
        &[("t.v", "module top; adder a(); endmodule\n")],
        &ElabOptions::default(),
        &mut r,
    );
    e.assert_clean();
    assert_eq!(e.hier_names(), ["top", "top.a", "top.a.l"]);
    assert_eq!(r.asked, ["adder", "leaf"]);
}

/// 見つからなければ `EL0001`。同じ名前は 1 回しか探さない。
#[test]
fn unresolved_module() {
    let mut r = lib(&[]);
    let e = elab_with(
        &[("t.v", "module top; nosuch a(); nosuch b(); endmodule\n")],
        &ElabOptions::default(),
        &mut r,
    );
    e.assert_has("EL0001");
    assert_eq!(r.asked, ["nosuch"]);
}

/// `--top` の名前もフックで探す。
#[test]
fn top_from_library() {
    let mut r = lib(&[("libtop", "module libtop; endmodule\n")]);
    let e = elab_with(
        &[("t.v", "module other; endmodule\n")],
        &ElabOptions {
            tops: vec!["libtop".into()],
            ..ElabOptions::default()
        },
        &mut r,
    );
    e.assert_clean();
    assert_eq!(e.hier_names(), ["libtop"]);
}

/// フックで後から足したモジュールのインスタンスも UDP の形 (名前なし) を検査する (`SM0011`、
/// §23.3、A.4.1.1。STATUS「T12 への申し送り」)。
#[test]
fn instance_form_checked_for_library_modules() {
    let mut r = lib(&[("lcell", "module lcell (input a); endmodule\n")]);
    let e = elab_with(
        &[("t.v", "module top; wire w; lcell (w); endmodule\n")],
        &ElabOptions::default(),
        &mut r,
    );
    assert!(
        e.diags
            .iter()
            .chain(&e.front_diags)
            .any(|d| d.code.map(|c| c.0) == Some("SM0011")),
        "{}",
        e.dump()
    );
    assert!(e.design.is_none());
}

/// nit: `-v` のファイルの使われないモジュールからのインスタンス化はトップの判定に数えない
/// (`spare` が `top` をインスタンス化していても `top` はトップ)。
#[test]
fn unused_library_modules_do_not_hide_tops() {
    let mut r = lib(&[(
        "leaf",
        "module leaf; endmodule\nmodule spare; top t(); endmodule\n",
    )]);
    let e = elab_with(
        &[("t.v", "module top; leaf l(); endmodule\n")],
        &ElabOptions::default(),
        &mut r,
    );
    e.assert_clean();
    assert_eq!(e.hier_names(), ["top", "top.l"]);
}
