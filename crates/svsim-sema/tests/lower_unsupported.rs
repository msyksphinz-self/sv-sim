//! 「構文のみ」の構文の `UN` 診断 (受け入れ基準 B-7、test-plan TC60、plan.md §1.3)。
//!
//! 各入力で、最初のエラー診断が `UN` コードで、メッセージに回す先のマイルストーンが書かれている。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_common::diag::Severity;

/// (説明, モジュールの本体, 期待するコード, 回す先)
const CASES: &[(&str, &str, &str, &str)] = &[
    // §6.7 ネットの型 (M2)
    ("wand", "wand w;", "UN0201", "M2"),
    ("wor", "wor w;", "UN0201", "M2"),
    ("tri0", "tri0 w;", "UN0201", "M2"),
    ("tri1", "tri1 w;", "UN0201", "M2"),
    ("trireg", "trireg w;", "UN0201", "M2"),
    ("supply0", "supply0 w;", "UN0201", "M2"),
    ("supply1", "supply1 w;", "UN0201", "M2"),
    ("triand", "triand w;", "UN0201", "M2"),
    ("trior", "trior w;", "UN0201", "M2"),
    ("uwire", "uwire w;", "UN0201", "M2"),
    // §28.11 強度、§6.7/§10.3.3 遅延 (M2)
    (
        "net strength",
        "wire (strong0, weak1) w = 1'b0;",
        "UN0202",
        "M2",
    ),
    (
        "assign strength",
        "wire w; assign (strong0, strong1) w = 1'b0;",
        "UN0202",
        "M2",
    ),
    ("net delay", "wire #5 w;", "UN0203", "M2"),
    (
        "assign delay",
        "wire w; assign #5 w = 1'b0;",
        "UN0203",
        "M2",
    ),
    // §23.3.3.5 インスタンスの配列 (M2)
    ("instance array", "c u[3:0] ();", "UN0204", "M2"),
    // §23.10.1 defparam (M2)
    ("defparam", "c u(); defparam u.P = 2;", "UN0205", "M2"),
    // §27 generate (M2)
    (
        "generate region",
        "generate wire g; endgenerate",
        "UN0206",
        "M2",
    ),
    ("genvar", "genvar i;", "UN0206", "M2"),
    (
        "loop generate",
        "genvar i; for (i = 0; i < 2; i = i + 1) begin : g end",
        "UN0206",
        "M2",
    ),
    (
        "if generate",
        "parameter P = 1; if (P) begin : g end",
        "UN0206",
        "M2",
    ),
    (
        "case generate",
        "parameter P = 1; case (P) 1: begin : g end endcase",
        "UN0206",
        "M2",
    ),
    // §28 ゲート (M2)
    (
        "and gate",
        "wire y, a, b; and g1 (y, a, b);",
        "UN0207",
        "M2",
    ),
    ("buf gate", "wire y, a; buf (y, a);", "UN0207", "M2"),
    // §10.6 手続き的連続代入 (M2)
    (
        "proc assign",
        "reg r; initial assign r = 1;",
        "UN0208",
        "M2",
    ),
    ("deassign", "reg r; initial deassign r;", "UN0208", "M2"),
    ("force", "reg r; initial force r = 1;", "UN0208", "M2"),
    ("release", "reg r; initial release r;", "UN0208", "M2"),
    // §9.6.2 disable (M2)
    (
        "disable",
        "initial begin : b disable b; end",
        "UN0209",
        "M2",
    ),
    // §9.4.5 代入内イベント制御 (N-11、M2)
    (
        "nba intra event",
        "reg a, b, c; initial a <= @(posedge c) b;",
        "UN0210",
        "M2",
    ),
    (
        "repeat intra event",
        "reg a, b, c; initial a = repeat (2) @(posedge c) b;",
        "UN0210",
        "M2",
    ),
    // §23.2.2 inout ポート (M2)
    ("inout ANSI", "", "UN0211", "M2"),
    // N-2 automatic 変数の変化待ち (M3/M7)
    (
        "auto wait",
        "task automatic t; reg x; wait (x); endtask",
        "UN0212",
        "M3/M7",
    ),
    // `default_nettype が M2 のネット型 (M1-T10-fix major 3)。暗黙のネットと型の無いポート。
    (
        "default_nettype wand (implicit)",
        "`default_nettype wand\nmodule m; assign w = 1'b0;",
        "UN0201",
        "M2",
    ),
    (
        "default_nettype tri0 (port)",
        "`default_nettype tri0\nmodule m(input a);",
        "UN0201",
        "M2",
    ),
    // 未対応のシステムタスク (M2)
    (
        "$fopen",
        "integer f; initial f = $fopen(\"a\");",
        "UN0213",
        "M2",
    ),
    ("$fdisplay", "initial $fdisplay(1, \"a\");", "UN0213", "M2"),
    ("$fclose", "initial $fclose(1);", "UN0213", "M2"),
];

#[test]
fn syntax_only_constructs_are_un_b7() {
    for (what, body, code, until) in CASES {
        let src = if *what == "inout ANSI" {
            "module m(inout wire p); endmodule\nmodule c; parameter P = 1; endmodule\n".to_owned()
        } else if body.starts_with('`') {
            // 指令とモジュールの頭を本体に含むもの。
            format!(
                "{body} endmodule\n`default_nettype wire\nmodule c; parameter P = 1; endmodule\n"
            )
        } else {
            format!("module m; {body} endmodule\nmodule c; parameter P = 1; endmodule\n")
        };
        let l = lower(&src);
        let first = l
            .diags
            .iter()
            .find(|d| d.severity == Severity::Error)
            .unwrap_or_else(|| panic!("{what}: no error"));
        assert_eq!(
            first.code.map(|c| c.0),
            Some(*code),
            "{what}:\n{}",
            l.dump_diags()
        );
        assert!(
            first.message.contains(until),
            "{what}: message `{}` lacks {until}",
            first.message
        );
    }
}

/// 非 ANSI の inout も同じ。task の inout 引数は M1 で実行する (UN にしない)。
#[test]
fn inout_ports() {
    let l = lower("module m(p); inout p; endmodule\n");
    assert_eq!(l.errors(), vec!["UN0211"]);
    let l = lower("module m; reg r; task t(inout x); x = ~x; endtask endmodule\n");
    l.assert_clean();
}

/// specify/specparam は読み飛ばして無視する (診断なし。plan.md §1.3)。
#[test]
fn specify_is_ignored() {
    let l = lower("module m; specparam d = 1; specify endspecify endmodule\n");
    l.assert_clean();
}

/// SystemVerilog の型・構文 (パーサが UN0001 を出したもの) で sema が診断を重ねない。
#[test]
fn no_duplicate_diag_after_parser_un() {
    let l = lower("module m; logic a; initial a = 1; endmodule\n");
    let un: Vec<_> = l
        .codes()
        .into_iter()
        .filter(|c| c.starts_with("UN"))
        .collect();
    assert!(!un.is_empty(), "{}", l.dump_diags());
    assert_eq!(l.errors()[0], "UN0001", "{}", l.dump_diags());
}

/// `default_nettype が M2 のネット型のとき、UN0201 はモジュールに 1 回だけ。
#[test]
fn default_nettype_un_once_per_module() {
    let l = lower(
        "`default_nettype wand\nmodule m(input a, input b); assign w = a; assign v = b; endmodule\n\
         module n; assign z = 1'b0; endmodule\n",
    );
    let n = l.codes().iter().filter(|c| **c == "UN0201").count();
    assert_eq!(n, 2, "{}", l.dump_diags());
}

/// §6.20.5、§30 (M1-T30 M-d): 読み飛ばした `specparam` (モジュール項目・specify の中) の名前を
/// 参照したら、未宣言 (SM0001) ではなく未対応 (UN0220)。
#[test]
fn specparam_reference_is_unsupported() {
    let l = lower(
        "module m; specify specparam Tdelay = 5, Tw = 2; endspecify\n\
         initial #(Tdelay) $display(Tw); endmodule\n",
    );
    assert_eq!(l.errors(), vec!["UN0220", "UN0220"]);
    let l = lower("module m; specparam [3:0] d = 1; initial $display(d); endmodule\n");
    assert_eq!(l.errors(), vec!["UN0220"]);
    // §6.20.5 (表 6-11): パラメータには specparam を代入できない → SM0024 (未対応ではなく誤り)
    let l = lower("module m; specparam d = 50; parameter p = d + 2; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0024"]);
    let l = lower("module m #(parameter p = d); specparam d = 1; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0024"]);
    // specparam でない未宣言の名前は従来どおり SM0001
    let l = lower("module m; specify specparam T = 1; endspecify initial $display(x); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0001"]);
}
