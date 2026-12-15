//! M2-T5-fix (m-5): 一時的なガード `UN0499` (`design.rs` の `m2a_not_wired_guard`)。
//! sema が通す M2a の構文のうち、まだ実行しないものを mirgen が止めること。`%v` (強度の表示、
//! IEEE 1800-2023 §21.2.1.5) は sema では診断なしで、mirgen で `UN0499` になる (T3a/T14b/T16a で
//! `%v` を実装したらこのテストの期待を変える)。

mod design_util;

use design_util::*;
use svsim_common::diag::Severity;

fn errors(ds: &[svsim_common::diag::Diagnostic]) -> Vec<&'static str> {
    ds.iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.code.map_or("-", |c| c.0))
        .collect()
}

/// `%v` は sema・エラボを通り、mirgen のガードで UN0499 (§21.2.1.5)。
#[test]
fn percent_v_is_guarded() {
    for src in [
        "module top; wire w; initial $display(\"%v\", w); endmodule\n",
        "module top; wire [1:0] w; initial $strobe(\"x=%b %v\", w, w); endmodule\n",
        "module top; wire w; initial $monitor(\"%V\", w); endmodule\n",
    ] {
        let g = gen_src(src);
        assert!(errors(&g.front_diags).is_empty(), "{src}\n{}", g.dump());
        assert!(g.gen_.is_none(), "{src}");
        assert_eq!(errors(&g.gen_diags), vec!["UN0499"], "{src}\n{}", g.dump());
    }
}

/// `%v` の無い書式・`%%v` (文字の `%v`)・書式でない引数は止めない。
#[test]
fn no_percent_v_passes() {
    for src in [
        "module top; wire w; initial $display(\"%b\", w); endmodule\n",
        "module top; initial $display(\"100%%v\"); endmodule\n",
        "module top; reg [8*4:1] s; initial begin s = \"%v\"; $display(s); end endmodule\n",
    ] {
        let g = gen_src(src);
        assert!(errors(&g.front_diags).is_empty(), "{src}\n{}", g.dump());
        assert!(errors(&g.gen_diags).is_empty(), "{src}\n{}", g.dump());
        assert!(g.gen_.is_some(), "{src}");
    }
}
