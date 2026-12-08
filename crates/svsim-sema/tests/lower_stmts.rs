//! 文の変換、else-if の連鎖、関数・タスクの検査、automatic 変数の制限 (M1-T10、plan.md §4.4、
//! R-17、N-2、test-plan TC60/TC61)。

#[path = "lower_common/mod.rs"]
mod common;

use common::*;
use svsim_sema::hir::*;

fn body_of_first_proc(m: &ModuleDef) -> &StmtKind {
    &st(m, m.procs[0].body).kind
}

/// §12.4: if / else if / else の連鎖は arms に平らに並ぶ。
#[test]
fn else_if_chain_is_flat_12_4() {
    let l = lower(
        "module m; reg [1:0] s; reg y;\n\
         always @* if (s == 0) y = 0; else if (s == 1) y = 1; else if (s == 2) y = 0; else y = 1;\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    let StmtKind::Timed { control, body } = body_of_first_proc(m) else {
        panic!()
    };
    assert_eq!(*control, Timing::Implicit);
    match &st(m, *body).kind {
        StmtKind::If { arms, else_stmt } => {
            assert_eq!(arms.len(), 3);
            assert!(else_stmt.is_some());
            for a in arms {
                assert!(matches!(st(m, a.body).kind, StmtKind::Assign { .. }));
            }
        }
        k => panic!("{k:?}"),
    }
    // else の中が begin で包まれていれば連鎖ではない。
    let l =
        lower("module m; reg a; initial if (a) a = 0; else begin if (a) a = 1; end endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    let StmtKind::If { arms, else_stmt } = body_of_first_proc(m) else {
        panic!()
    };
    assert_eq!(arms.len(), 1);
    assert!(matches!(
        st(m, else_stmt.unwrap()).kind,
        StmtKind::Block { .. }
    ));
}

/// STATUS 2026-12-06 の申し送り: 10 万本の else-if の連鎖を cargo test の既定のスタックで変換できる
/// (CST では 10 万段の IfStmt の入れ子。HIR では arms の長さ 10 万)。
#[test]
fn hundred_thousand_else_if_chain() {
    const N: usize = 100_000;
    let mut src = String::with_capacity(N * 40);
    src.push_str("module m; integer i; reg r;\ninitial\n");
    for k in 0..N {
        if k > 0 {
            src.push_str("else ");
        }
        src.push_str(&format!("if (i == {k}) r = 1;\n"));
    }
    src.push_str("else r = 0;\nendmodule\n");
    let l = lower(&src);
    l.assert_clean();
    let m = l.module("m");
    match body_of_first_proc(m) {
        StmtKind::If { arms, else_stmt } => {
            assert_eq!(arms.len(), N);
            assert!(else_stmt.is_some());
        }
        k => panic!("{k:?}"),
    }
}

/// パーサの入れ子の上限 (max_nesting 512) に近い入れ子の begin を、既定のスタックで変換できる (R-7)。
#[test]
fn deep_nested_blocks() {
    const N: usize = 510;
    let mut src = String::from("module m; reg r; initial ");
    for _ in 0..N {
        src.push_str("begin ");
    }
    src.push_str("r = 1;");
    for _ in 0..N {
        src.push_str(" end");
    }
    src.push_str(" endmodule\n");
    let l = lower(&src);
    l.assert_clean();
    // then 側の if の入れ子と、タイミング制御の入れ子 (else-if と違い、これは入れ子の深さに数える)。
    let mut src = String::from("module m; reg r; initial ");
    for k in 0..N {
        src.push_str(if k % 2 == 0 { "if (r) " } else { "#1 " });
    }
    src.push_str("r = 1; endmodule\n");
    let l = lower(&src);
    l.assert_clean();
}

/// §12.5: case の項目と default。default が 2 つなら SM0013。
#[test]
fn case_12_5() {
    let l = lower(
        "module m; reg [1:0] s; reg y;\n\
         always @(s) casez (s) 2'b0?: y = 0; 2'b10, 2'b11: y = 1; default: y = 0; endcase\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    let StmtKind::Timed { body, .. } = body_of_first_proc(m) else {
        panic!()
    };
    match &st(m, *body).kind {
        StmtKind::Case { kind, items, .. } => {
            assert_eq!(*kind, CaseKind::Casez);
            assert_eq!(items.len(), 3);
            assert_eq!(items[1].labels.len(), 2);
            assert!(items[2].is_default && items[2].labels.is_empty());
        }
        k => panic!("{k:?}"),
    }
    let l = lower(
        "module m; reg s, y; always @(s) case (s) default: y = 0; default: y = 1; endcase endmodule\n",
    );
    assert_eq!(l.errors(), vec!["SM0013"]);
}

/// §12.7: ループ。
#[test]
fn loops_12_7() {
    let l = lower(
        "module m; integer i; reg [7:0] r;\n\
         initial begin\n\
           for (i = 0; i < 8; i = i + 1) r[i] = 1'b0;\n\
           while (i > 0) i = i - 1;\n\
           repeat (3) #1 r = r + 1;\n\
           forever #5 r = ~r;\n\
         end\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    let StmtKind::Block { stmts, par, scope } = body_of_first_proc(m) else {
        panic!()
    };
    assert!(!par && scope.is_none());
    assert!(matches!(st(m, stmts[0]).kind, StmtKind::For { .. }));
    if let StmtKind::For { init, step, .. } = st(m, stmts[0]).kind {
        assert!(matches!(st(m, init).kind, StmtKind::Assign { .. }));
        assert!(matches!(st(m, step).kind, StmtKind::Assign { .. }));
    }
    assert!(matches!(st(m, stmts[1]).kind, StmtKind::While { .. }));
    assert!(matches!(st(m, stmts[2]).kind, StmtKind::Repeat { .. }));
    assert!(matches!(st(m, stmts[3]).kind, StmtKind::Forever { .. }));
}

/// §9.4: 遅延、イベント制御、代入内のタイミング、名前付きイベント、wait。
#[test]
fn timing_9_4() {
    let l = lower(
        "module m; reg clk, rst, a, b; event ev;\n\
         initial begin\n\
           #(1:2:3) a = 0;\n\
           @(posedge clk or negedge rst) a = 1;\n\
           @(a, b) b = 0;\n\
           @ev;\n\
           -> ev;\n\
           a = #5 b;\n\
           a <= #5 b;\n\
           b = @(posedge clk) a;\n\
           wait (a) b = 1;\n\
         end\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    let StmtKind::Block { stmts, .. } = body_of_first_proc(m) else {
        panic!()
    };
    match &st(m, stmts[0]).kind {
        StmtKind::Timed {
            control: Timing::Delay(e),
            ..
        } => assert!(matches!(ek(m, *e), ExprKind::MinTypMax { .. })),
        k => panic!("{k:?}"),
    }
    match &st(m, stmts[1]).kind {
        StmtKind::Timed {
            control: Timing::Event(items),
            ..
        } => {
            assert_eq!(
                items.iter().map(|i| i.edge).collect::<Vec<_>>(),
                vec![Edge::Pos, Edge::Neg]
            );
        }
        k => panic!("{k:?}"),
    }
    match &st(m, stmts[3]).kind {
        StmtKind::Timed {
            control: Timing::Event(items),
            body,
        } => {
            assert_eq!(items.len(), 1);
            assert_eq!(st(m, *body).kind, StmtKind::Null);
        }
        k => panic!("{k:?}"),
    }
    assert!(matches!(st(m, stmts[4]).kind, StmtKind::Trigger { .. }));
    assert!(matches!(
        st(m, stmts[6]).kind,
        StmtKind::Assign {
            nonblocking: true,
            timing: Some(Timing::Delay(_)),
            ..
        }
    ));
    assert!(matches!(
        st(m, stmts[7]).kind,
        StmtKind::Assign {
            timing: Some(Timing::Event(_)),
            ..
        }
    ));
    assert!(matches!(st(m, stmts[8]).kind, StmtKind::Wait { .. }));
}

/// §9.4.1: 手続きの遅延の値は 1 つ (SM0014)。
#[test]
fn procedural_delay_one_value() {
    let l = lower("module m; reg a; initial #(1, 2) a = 1; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0014"]);
}

/// §9.3.2: fork/join と名前付きの fork。
#[test]
fn fork_join_9_3_2() {
    let l =
        lower("module m; reg a, b; initial fork : f reg t; #1 a = 1; #2 b = 1; join endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    match body_of_first_proc(m) {
        StmtKind::Block { scope, par, stmts } => {
            assert!(*par);
            assert_eq!(stmts.len(), 2);
            assert_eq!(
                m.scopes[scope.unwrap()].kind,
                ScopeKind::Block { fork: true }
            );
        }
        k => panic!("{k:?}"),
    }
}

/// §13.4.4: 関数の中のタイミング制御 (SM0016) とタスク呼び出し (SM0017)。
#[test]
fn function_restrictions_13_4_4() {
    for body in ["#1 f = a;", "@(a) f = a;", "wait (a) f = a;", "f = #1 a;"] {
        let l = lower(&format!(
            "module m; reg a; function f(input x); {body} endfunction endmodule\n"
        ));
        assert_eq!(l.errors(), vec!["SM0016"], "{body}");
    }
    let l = lower("module m; reg a; function f(input x); fork f = x; join endfunction endmodule\n");
    assert_eq!(l.errors(), vec!["SM0016"]);
    let l = lower(
        "module m; task t; ; endtask function f(input x); begin t; f = x; end endfunction endmodule\n",
    );
    assert_eq!(l.errors(), vec!["SM0017"]);
    // タスクの中のタイミング制御は良い。
    let l = lower("module m; reg a; task t; #1 a = 1; endtask endmodule\n");
    l.assert_clean();
}

/// 1364-2005 A.2.6、§10.4.1: 入力の無い関数、本体が `;` だけの関数、output 引数の関数は
/// SystemVerilog の形なので UN0214 (M3)。STATUS 2026-12-06 の申し送り。
#[test]
fn function_forms_sv_only() {
    let l = lower("module m; function f; reg r; f = 1; endfunction endmodule\n");
    assert_eq!(l.errors(), vec!["UN0214"]);
    assert!(l.diags[0].message.contains("M3"));
    let l = lower("module m; function f; input x; ; endfunction endmodule\n");
    assert_eq!(l.errors(), vec!["UN0214"]);
    let l = lower("module m; function f(input x, output y); f = x; endfunction endmodule\n");
    assert_eq!(l.errors(), vec!["UN0214"]);
    // タスクは引数 0 個・本体 `;` でよい (1364-2005 A.2.7)。
    let l = lower("module m; task t; ; endtask endmodule\n");
    l.assert_clean();
}

/// §13: 呼び出しの取り違え。
#[test]
fn call_kinds() {
    // タスクを式で呼ぶ → SM0009。
    let l = lower("module m; reg a; task t; ; endtask initial a = t(1); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0009"]);
    // 関数を文として呼ぶ → SystemVerilog (UN0214)。
    let l = lower("module m; function f(input x); f = x; endfunction initial f(1); endmodule\n");
    assert_eq!(l.errors(), vec!["UN0214"]);
    // 空の引数 → SM0020。
    let l = lower("module m; task t(input a, input b); ; endtask initial t(1, ); endmodule\n");
    assert!(l.errors().contains(&"SM0020"), "{}", l.dump_diags());
    // タスク呼び出しの文。
    let l = lower("module m; task t(input a); ; endtask initial t(1); endmodule\n");
    l.assert_clean();
    let m = l.module("m");
    assert!(matches!(
        body_of_first_proc(m),
        StmtKind::TaskCall {
            callee: Callee::Subr(_),
            ..
        }
    ));
}

/// R-17 (§6.21、記憶): automatic 変数をノンブロッキング代入の左辺、$strobe/$monitor の引数に
/// 使えない (SM0015)。
#[test]
fn automatic_restrictions_r17() {
    let l = lower("module m; task automatic t; reg [3:0] v; v <= 1; endtask endmodule\n");
    assert_eq!(l.errors(), vec!["SM0015"]);
    let l =
        lower("module m; task automatic t(input [3:0] v); $strobe(\"%d\", v); endtask endmodule\n");
    assert_eq!(l.errors(), vec!["SM0015"]);
    let l =
        lower("module m; task automatic t(input [3:0] v); $monitor(v + 1); endtask endmodule\n");
    assert_eq!(l.errors(), vec!["SM0015"]);
    // static のタスクなら良い。automatic の値で static の配列の添字を作るのも良い。
    let l = lower(
        "module m; reg [3:0] mem [0:3]; task t(input [1:0] i); begin mem[i] <= 1; $strobe(i); end endtask\n\
         task automatic u(input [1:0] i); mem[i] <= 2; endtask endmodule\n",
    );
    l.assert_clean();
}

/// N-2 (Q2-1): automatic 変数の変化待ち (イベント式、wait の条件、@* の対象) は UN0212 (M3/M7)。
#[test]
fn automatic_wait_is_unsupported_n2() {
    let cases = [
        "task automatic t; reg x; @(x); endtask",
        "task automatic t(input x); @(posedge x); endtask",
        "task automatic t; reg x; wait (x); endtask",
        "task automatic t; reg x, y; @* y = x; endtask",
        "task automatic t; reg x, y; y = @(x) 1; endtask",
        "task automatic t; event e; @e; endtask",
        // fork の子から見た親の automatic 変数。
        "task automatic t; reg d; fork wait (d); d = 1; join endtask",
    ];
    for c in cases {
        let l = lower(&format!("module m; {c} endmodule\n"));
        assert_eq!(l.errors(), vec!["UN0212"], "{c}");
        assert!(l.diags[0].message.contains("M3/M7"));
    }
    // static の変数を待つのは良い (automatic のタスクの中でも)。
    let l =
        lower("module m; reg clk; task automatic t(input n); @(posedge clk); endtask endmodule\n");
    l.assert_clean();
}

/// §10.3、§10.4: 手続きでネットに代入、連続代入で変数に代入は SM0018。
#[test]
fn assignment_targets_10_3_10_4() {
    let l = lower("module m; wire w; initial w = 1; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0018"]);
    let l = lower("module m; reg r; assign r = 1; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0018"]);
    let l = lower("module m; parameter P = 1; initial P = 2; endmodule\n");
    assert_eq!(l.errors(), vec!["SM0018"]);
    let l = lower("module m; reg a; initial a + 1 = 2; endmodule\n");
    // パーサが受け付けない形かもしれないので、エラーが出ることだけを見る。
    assert!(!l.errors().is_empty());
    let l = lower("module m; reg [3:0] r; reg b; initial {r[1:0], b} = 3'b101; endmodule\n");
    l.assert_clean();
}

/// §20/§21: システムタスク・関数の表 (svsim-mir) で解決する。
#[test]
fn system_tasks_and_functions() {
    let l = lower(
        "module tb; reg [31:0] r; integer s;\n\
         initial begin $display(\"%d\", r); r = $random(s); $dumpvars(0, tb); $finish; end\n\
         endmodule\n",
    );
    l.assert_clean();
    let m = l.module("tb");
    let StmtKind::Block { stmts, .. } = body_of_first_proc(m) else {
        panic!()
    };
    match &st(m, stmts[0]).kind {
        StmtKind::SysTask { task, args } => {
            assert_eq!(*task, svsim_mir::SysTaskId::Display);
            assert_eq!(args.len(), 2);
            assert!(matches!(ek(m, args[0].unwrap()), ExprKind::StrLit(_)));
        }
        k => panic!("{k:?}"),
    }
    match &st(m, stmts[2]).kind {
        StmtKind::SysTask { args, .. } => {
            // スコープ引数の `tb` はエラボに回す。
            assert!(matches!(ek(m, args[1].unwrap()), ExprKind::HierName(_)));
        }
        k => panic!("{k:?}"),
    }
    // 未対応・未知のもの (UN0213)。
    let l = lower("module m; integer f; initial f = $fopen(\"x\"); endmodule\n");
    assert_eq!(l.errors(), vec!["UN0213"]);
    assert!(l.diags[0].message.contains("M2"));
    let l = lower("module m; initial $fdisplay(1, \"x\"); endmodule\n");
    assert_eq!(l.errors(), vec!["UN0213"]);
    let l = lower("module m; initial $no_such_task; endmodule\n");
    assert_eq!(l.errors(), vec!["UN0213"]);
    // 取り違え・個数。
    let l = lower("module m; reg a; initial a = $display(1); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0009"]);
    let l = lower("module m; initial $finish(1, 2); endmodule\n");
    assert_eq!(l.errors(), vec!["SM0019"]);
    // 関数を文として呼ぶのは警告 (SM0021)。
    let l = lower("module m; initial $random; endmodule\n");
    assert!(l.errors().is_empty());
    l.assert_has("SM0021");
}

/// §5.7: リテラルの綴りを残す (値は T11)。
#[test]
fn literals_5_7() {
    let l = lower(
        "module m; reg [7:0] a; real r; initial begin a = 8'shF0; a = 12; r = 1_0.5e1; end endmodule\n",
    );
    l.assert_clean();
    let m = l.module("m");
    let mut based = false;
    let mut dec = false;
    let mut real = false;
    for e in m.exprs.iter() {
        match &e.kind {
            ExprKind::IntLit(b) => match &**b {
                IntLit::Based { size, base, digits } => {
                    assert_eq!(size.as_deref(), Some("8"));
                    assert_eq!(&**base, "'sh");
                    assert_eq!(&**digits, "F0");
                    based = true;
                }
                IntLit::Decimal(d) => dec |= &**d == "12",
            },
            ExprKind::RealLit { value, text } => {
                assert_eq!(*value, 105.0);
                assert_eq!(&**text, "1_0.5e1");
                real = true;
            }
            _ => {}
        }
    }
    assert!(based && dec && real);
}

/// §6.7 (M1-T10-fix minor 5): ネットに変数の型は SM0023。
#[test]
fn net_with_variable_type() {
    for src in [
        "module m; wire real w; endmodule\n",
        "module m; wire integer w; endmodule\n",
        "module m(input wire integer a); endmodule\n",
    ] {
        let l = lower(src);
        assert!(l.errors().contains(&"SM0023"), "{src}\n{}", l.dump_diags());
    }
}

/// §13.3、§10.4 (M1-T10-fix minor 8): タスクの output/inout の実引数は左辺として正しいこと (SM0018)。
#[test]
fn task_output_args_are_lvalues() {
    let t = "task t(input a, output b, inout c); begin b = a; c = a; end endtask";
    let l = lower(&format!(
        "module m; reg r, s; wire w; {t} initial t(w, r, s); endmodule\n"
    ));
    l.assert_clean();
    let l = lower(&format!(
        "module m; reg r; wire w; {t} initial t(r, w, r); endmodule\n"
    ));
    assert_eq!(l.errors(), vec!["SM0018"]);
    let l = lower(&format!(
        "module m; reg r; {t} initial t(r, r + 1, r); endmodule\n"
    ));
    assert_eq!(l.errors(), vec!["SM0018"]);
}

/// 1364-2005 §10.4.4、マネージャ決定 2026-12-07 (M1-T10-fix minor 9): 関数の中のノンブロッキング代入と
/// `->` は UN0217 (M3)。
#[test]
fn nba_and_trigger_in_function() {
    let l = lower(
        "module m; reg r; function f(input x); begin r <= x; f = x; end endfunction endmodule\n",
    );
    assert_eq!(l.errors(), vec!["UN0217"]);
    let l = lower(
        "module m; event e; function f(input x); begin -> e; f = x; end endfunction endmodule\n",
    );
    assert_eq!(l.errors(), vec!["UN0217"]);
    // タスクの中は良い。
    let l = lower("module m; reg r; event e; task t; begin r <= 1; -> e; end endtask endmodule\n");
    l.assert_clean();
}

/// M1-T10-fix nit: `unsigned` (SystemVerilog) は UN0215。
#[test]
fn unsigned_is_sv() {
    let l = lower("module m; reg unsigned [3:0] r; endmodule\n");
    assert!(l.errors().contains(&"UN0215"), "{}", l.dump_diags());
}
