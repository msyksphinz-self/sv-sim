//! 文とタイミング制御のパースのテスト (IEEE 1800-2023 §9〜§13、§15.5、Annex A.6、M1-T6a、
//! test-plan M1-TC25)。
//!
//! ゴールドは CST の S 式 (`SyntaxTree::to_sexpr`)。文法は `parser::stmt::statement` を
//! ファイルの終わりまで繰り返す小さな文法で試す (モジュールのパーサ T6b とは独立)。

mod common;

use common::*;
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::expr::Expr;
use svsim_syntax::ast::stmt::{
    BlockingAssignStmt, CaseStmt, EdgeKind, EventControl, ForStmt, IfStmt, NonblockingAssignStmt,
    ParBlock, RepeatEventControl, SeqBlock, Stmt, StmtView, TimingControlStmt, WaitStmt,
};
use svsim_syntax::keywords::{Keyword, KeywordVersion};
use svsim_syntax::parser::{ParseOptions, Parser, stmt};
use svsim_syntax::syntax_kind::SyntaxKind;

// ------------------------------------------------------------------------------------------------
// 補助
// ------------------------------------------------------------------------------------------------

/// 文の並びの文法 (進まなければ 1 トークン読み飛ばす)。
fn stmts_grammar(p: &mut Parser<'_>) {
    while !p.at_eof() {
        let before = p.token_pos();
        stmt::statement(p);
        if p.token_pos() == before {
            p.err_and_bump("test grammar: no progress");
        }
    }
}

/// 文の並びとしてパースする (ロスレスを確かめる)。
fn parse_stmts_opts(src: &str, ver: KeywordVersion, opts: &ParseOptions) -> Parsed {
    let out = parse(src, ver, opts, stmts_grammar);
    out.assert_lossless(src);
    out
}

/// 文の並びとしてパースする。
fn parse_stmts(src: &str, ver: KeywordVersion) -> Parsed {
    parse_stmts_opts(src, ver, &ParseOptions::default())
}

/// 文 1 つの S 式 (Verilog のキーワード表。診断が無く、ノードが 1 つで、誤りが無いこと)。
fn gold(src: &str) -> String {
    gold_ver(src, V)
}

/// [`gold`] のキーワード表を選べる版。
fn gold_ver(src: &str, ver: KeywordVersion) -> String {
    let out = parse_stmts(src, ver);
    assert!(out.diags.is_empty(), "{src:?}: {:?}", out.diags);
    let nodes: Vec<_> = out.tree.root().child_nodes().collect();
    assert_eq!(nodes.len(), 1, "{src:?}: {}", out.sexpr());
    assert!(!nodes[0].has_error(), "{src:?}: {}", out.sexpr());
    out.tree.to_sexpr(nodes[0].id())
}

/// 最初の文のビュー。
fn first_stmt(out: &Parsed) -> Stmt<'_> {
    Stmt::cast(out.first()).expect("first node is a statement")
}

/// 綴り (トークンを空白なしで連結)。
fn text(out: &Parsed, e: Option<Expr<'_>>) -> String {
    e.map_or("<none>".into(), |e| out.tok_text(e.syntax()))
}

const ASSIGN_1: &str = "(BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')";

// ------------------------------------------------------------------------------------------------
// 代入 (§10.4) と代入内のタイミング制御 (§9.4.5)
// ------------------------------------------------------------------------------------------------

#[test]
fn tc25_assignments_gold() {
    let cases = [
        // §10.4.1 ブロッキング代入
        ("a = 1;", ASSIGN_1.to_string()),
        // §10.4.2 ノンブロッキング代入 (文の位置の `<=` は代入、plan §3.5)
        (
            "a <= b;",
            "(NonblockingAssignStmt (NameExpr Ident) '<=' (NameExpr Ident) ';')".into(),
        ),
        // 左辺の選択・連結 (A.8.5 variable_lvalue)
        (
            "a[3:0] <= b;",
            "(NonblockingAssignStmt (PartSelectExpr (NameExpr Ident) '[' (LiteralExpr UnsizedDecimal) \
             ':' (LiteralExpr UnsizedDecimal) ']') '<=' (NameExpr Ident) ';')"
                .into(),
        ),
        (
            "{c, s} = a + b;",
            "(BlockingAssignStmt (ConcatExpr '{' (NameExpr Ident) ',' (NameExpr Ident) '}') '=' \
             (BinaryExpr (NameExpr Ident) '+' (NameExpr Ident)) ';')"
                .into(),
        ),
        (
            "m[i][j] = 0;",
            "(BlockingAssignStmt (IndexExpr (IndexExpr (NameExpr Ident) '[' (NameExpr Ident) ']') \
             '[' (NameExpr Ident) ']') '=' (LiteralExpr UnsizedDecimal) ';')"
                .into(),
        ),
        (
            "tb.dut.cnt = 0;",
            "(BlockingAssignStmt (HierNameExpr Ident '.' Ident '.' Ident) '=' (LiteralExpr UnsizedDecimal) ';')"
                .into(),
        ),
        // 右辺の `<=` は比較 (§11.4.4)
        (
            "a = b <= c;",
            "(BlockingAssignStmt (NameExpr Ident) '=' (BinaryExpr (NameExpr Ident) '<=' (NameExpr Ident)) ';')"
                .into(),
        ),
        (
            "a <= b <= c;",
            "(NonblockingAssignStmt (NameExpr Ident) '<=' (BinaryExpr (NameExpr Ident) '<=' (NameExpr Ident)) ';')"
                .into(),
        ),
    ];
    for (src, want) in cases {
        assert_eq!(gold(src), want, "{src}");
    }
}

#[test]
fn tc25_intra_assignment_timing_gold() {
    // §9.4.5 代入内のタイミング制御 (A.6.5 delay_or_event_control)
    let cases = [
        (
            "a = #5 b;",
            "(BlockingAssignStmt (NameExpr Ident) '=' (Delay '#' (LiteralExpr UnsizedDecimal)) (NameExpr Ident) ';')",
        ),
        (
            "a <= #5 b;",
            "(NonblockingAssignStmt (NameExpr Ident) '<=' (Delay '#' (LiteralExpr UnsizedDecimal)) (NameExpr Ident) ';')",
        ),
        (
            "a = @(posedge clk) b;",
            "(BlockingAssignStmt (NameExpr Ident) '=' (EventControl '@' '(' (EventExpr posedge (NameExpr Ident)) ')') \
             (NameExpr Ident) ';')",
        ),
        // ノンブロッキングの代入内イベント制御も構文としては受ける (UN は後段、plan §1.3 N-11)
        (
            "a <= @(posedge clk) b;",
            "(NonblockingAssignStmt (NameExpr Ident) '<=' (EventControl '@' '(' (EventExpr posedge (NameExpr Ident)) ')') \
             (NameExpr Ident) ';')",
        ),
        (
            "a = repeat (2) @(posedge clk) b;",
            "(BlockingAssignStmt (NameExpr Ident) '=' (RepeatEventControl repeat '(' (LiteralExpr UnsizedDecimal) ')' \
             (EventControl '@' '(' (EventExpr posedge (NameExpr Ident)) ')')) (NameExpr Ident) ';')",
        ),
        (
            "a <= #(1:2:3) b;",
            "(NonblockingAssignStmt (NameExpr Ident) '<=' (Delay '#' '(' (MinTypMaxExpr (LiteralExpr UnsizedDecimal) ':' \
             (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal)) ')') (NameExpr Ident) ';')",
        ),
        (
            "a = @ev b;",
            "(BlockingAssignStmt (NameExpr Ident) '=' (EventControl '@' (NameExpr Ident)) (NameExpr Ident) ';')",
        ),
    ];
    for (src, want) in cases {
        assert_eq!(gold(src), want, "{src}");
    }
}

#[test]
fn assignment_views() {
    let out = parse_stmts("q <= #1 {a, b};", V);
    assert!(out.diags.is_empty());
    let StmtView::NonblockingAssign(s) = first_stmt(&out).view() else {
        panic!("{}", out.sexpr())
    };
    assert_eq!(text(&out, s.lhs()), "q");
    assert_eq!(text(&out, s.rhs()), "{a,b}");
    assert_eq!(s.intra_timing().unwrap().kind(), SyntaxKind::Delay);

    let out = parse_stmts("x = repeat (3) @(negedge c) y;", V);
    let s = BlockingAssignStmt::cast(out.first()).unwrap();
    assert_eq!(text(&out, s.lhs()), "x");
    assert_eq!(text(&out, s.rhs()), "y");
    let r = RepeatEventControl::cast(s.intra_timing().unwrap()).unwrap();
    assert_eq!(text(&out, r.count()), "3");
    let ev = EventControl::cast(r.event().unwrap()).unwrap();
    assert_eq!(
        ev.events().map(|e| e.edge()).collect::<Vec<_>>(),
        [EdgeKind::Negedge]
    );

    // 左辺が誤りでも右辺を左辺と取り違えない。
    let out = parse_stmts("x <= ;", V);
    let s = NonblockingAssignStmt::cast(out.first()).unwrap();
    assert_eq!(text(&out, s.lhs()), "x");
    assert!(s.rhs().is_none());
}

// ------------------------------------------------------------------------------------------------
// ブロック (§9.3)
// ------------------------------------------------------------------------------------------------

#[test]
fn tc25_blocks_gold() {
    let cases = [
        // §9.3.1 名前付きブロックと局所の宣言 (A.6.3: 宣言は名前付きブロックに書ける)
        (
            "begin : blk reg t; integer i; t = 1; end",
            "(SeqBlock begin ':' Ident (VarDecl (DataType reg) (Declarator Ident) ';') \
             (VarDecl (DataType integer) (Declarator Ident) ';') (BlockingAssignStmt (NameExpr Ident) '=' \
             (LiteralExpr UnsizedDecimal) ';') end)"
                .to_string(),
        ),
        ("begin end", "(SeqBlock begin end)".into()),
        (
            "begin a = 1; a = 1; end",
            format!("(SeqBlock begin {ASSIGN_1} {ASSIGN_1} end)"),
        ),
        // §9.3.2 並列ブロック
        (
            "fork a = 1; #1 a = 1; join",
            format!(
                "(ParBlock fork {ASSIGN_1} (TimingControlStmt (Delay '#' (LiteralExpr UnsizedDecimal)) \
                 {ASSIGN_1}) join)"
            ),
        ),
        (
            "fork : f begin a = 1; end join",
            format!("(ParBlock fork ':' Ident (SeqBlock begin {ASSIGN_1} end) join)"),
        ),
        (
            "begin : b parameter P = 1; localparam Q = 2; end",
            "(SeqBlock begin ':' Ident (ParamDecl parameter (Declarator Ident '=' (LiteralExpr UnsizedDecimal)) ';') \
             (ParamDecl localparam (Declarator Ident '=' (LiteralExpr UnsizedDecimal)) ';') end)"
                .into(),
        ),
        (
            "begin : b event e; real r; time t; realtime rt; end",
            "(SeqBlock begin ':' Ident (VarDecl (DataType event) (Declarator Ident) ';') \
             (VarDecl (DataType real) (Declarator Ident) ';') (VarDecl (DataType time) (Declarator Ident) ';') \
             (VarDecl (DataType realtime) (Declarator Ident) ';') end)"
                .into(),
        ),
        // 属性付きの宣言 (A.2.8 block_item_declaration の {attribute_instance})
        (
            "begin : b (* keep *) reg r; end",
            "(SeqBlock begin ':' Ident (VarDecl (Attribute '(' '*' (AttrSpec Ident) '*' ')') (DataType reg) \
             (Declarator Ident) ';') end)"
                .into(),
        ),
    ];
    for (src, want) in cases {
        assert_eq!(gold(src), want, "{src}");
    }
}

#[test]
fn block_views() {
    let out = parse_stmts("begin : blk reg t; t = 1; t = 2; end", V);
    let b = SeqBlock::cast(out.first()).unwrap();
    assert_eq!(
        out.tok_text(out.first()).len(),
        "begin:blkregt;t=1;t=2;end".len()
    );
    assert_eq!(
        b.name().map(|t| t.text(&out.sm).to_vec()),
        Some(b"blk".to_vec())
    );
    assert_eq!(b.decls().count(), 1);
    assert_eq!(b.stmts().count(), 2);

    let out = parse_stmts("fork a = 1; b = 2; join", V);
    let f = ParBlock::cast(out.first()).unwrap();
    assert!(f.name().is_none());
    assert_eq!(f.stmts().count(), 2);
    assert_eq!(f.decls().count(), 0);
}

// ------------------------------------------------------------------------------------------------
// if / case (§12.4、§12.5)
// ------------------------------------------------------------------------------------------------

#[test]
fn tc25_if_gold() {
    assert_eq!(
        gold("if (a) a = 1;"),
        format!("(IfStmt if '(' (NameExpr Ident) ')' {ASSIGN_1})")
    );
    // if/else の連鎖
    assert_eq!(
        gold("if (a) a = 1; else if (b) a = 1; else a = 1;"),
        format!(
            "(IfStmt if '(' (NameExpr Ident) ')' {ASSIGN_1} else (IfStmt if '(' (NameExpr Ident) ')' \
             {ASSIGN_1} else {ASSIGN_1}))"
        )
    );
    // §12.4: else は近い方の if に付く
    assert_eq!(
        gold("if (a) if (b) a = 1; else a = 1;"),
        format!(
            "(IfStmt if '(' (NameExpr Ident) ')' (IfStmt if '(' (NameExpr Ident) ')' {ASSIGN_1} else \
             {ASSIGN_1}))"
        )
    );
    // 本体が空の文・ブロック
    assert_eq!(
        gold("if (a <= b) ; else begin end"),
        "(IfStmt if '(' (BinaryExpr (NameExpr Ident) '<=' (NameExpr Ident)) ')' (NullStmt ';') else \
         (SeqBlock begin end))"
    );
}

#[test]
fn if_views() {
    let out = parse_stmts("if (a == 1) x = 1; else y = 2;", V);
    let s = IfStmt::cast(out.first()).unwrap();
    assert_eq!(text(&out, s.cond()), "a==1");
    let t = s.then_stmt().unwrap();
    let e = s.else_stmt().unwrap();
    assert_eq!(out.tok_text(t.syntax()), "x=1;");
    assert_eq!(out.tok_text(e.syntax()), "y=2;");

    let out = parse_stmts("if (c) begin end", V);
    let s = IfStmt::cast(out.first()).unwrap();
    assert_eq!(s.then_stmt().unwrap().kind(), SyntaxKind::SeqBlock);
    assert!(s.else_stmt().is_none());
}

#[test]
fn tc25_case_gold() {
    // §12.5 case、複数ラベル、default (`:` 省略可、A.6.7)
    assert_eq!(
        gold("case (s) 0, 1: a = 1; 2: ; default a = 1; endcase"),
        format!(
            "(CaseStmt case '(' (NameExpr Ident) ')' (CaseItem (LiteralExpr UnsizedDecimal) ',' \
             (LiteralExpr UnsizedDecimal) ':' {ASSIGN_1}) (CaseItem (LiteralExpr UnsizedDecimal) ':' (NullStmt ';')) \
             (CaseItem default {ASSIGN_1}) endcase)"
        )
    );
    // §12.5.1 casez / casex。default なし
    assert_eq!(
        gold("casez (op) 4'b1??0: a = 1; endcase"),
        format!(
            "(CaseStmt casez '(' (NameExpr Ident) ')' (CaseItem (LiteralExpr IntSize IntBase IntDigits) ':' \
             {ASSIGN_1}) endcase)"
        )
    );
    assert_eq!(
        gold("casex (op) default: begin end endcase"),
        "(CaseStmt casex '(' (NameExpr Ident) ')' (CaseItem default ':' (SeqBlock begin end)) endcase)"
    );
    // 属性付きの case (§5.12、TC25)
    assert_eq!(
        gold("(* full_case, parallel_case *) case (a) 1: ; endcase"),
        "(CaseStmt (Attribute '(' '*' (AttrSpec Ident) ',' (AttrSpec Ident) '*' ')') case '(' (NameExpr Ident) ')' \
         (CaseItem (LiteralExpr UnsizedDecimal) ':' (NullStmt ';')) endcase)"
    );
}

#[test]
fn case_views() {
    let out = parse_stmts("casez (x + 1) 1, 2: a = 1; default: b = 2; endcase", V);
    let c = CaseStmt::cast(out.first()).unwrap();
    assert_eq!(c.case_kind(), Some(Keyword::Casez));
    assert_eq!(text(&out, c.selector()), "x+1");
    let items: Vec<_> = c.items().collect();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].labels().count(), 2);
    assert!(!items[0].is_default());
    assert_eq!(out.tok_text(items[0].stmt().unwrap().syntax()), "a=1;");
    assert!(items[1].is_default());
    assert_eq!(items[1].labels().count(), 0);
    assert_eq!(out.tok_text(items[1].stmt().unwrap().syntax()), "b=2;");

    // 属性があっても選択の式を取れる。
    let out = parse_stmts("(* full_case *) case (s) 1: ; endcase", V);
    let c = CaseStmt::cast(out.first()).unwrap();
    assert_eq!(c.case_kind(), Some(Keyword::Case));
    assert_eq!(text(&out, c.selector()), "s");
}

// ------------------------------------------------------------------------------------------------
// ループ (§12.7)
// ------------------------------------------------------------------------------------------------

#[test]
fn tc25_loops_gold() {
    assert_eq!(
        gold("for (i = 0; i < 4; i = i + 1) m[i] = 0;"),
        "(ForStmt for '(' (VariableAssign (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal)) ';' \
         (BinaryExpr (NameExpr Ident) '<' (LiteralExpr UnsizedDecimal)) ';' (VariableAssign (NameExpr Ident) '=' \
         (BinaryExpr (NameExpr Ident) '+' (LiteralExpr UnsizedDecimal))) ')' (BlockingAssignStmt (IndexExpr \
         (NameExpr Ident) '[' (NameExpr Ident) ']') '=' (LiteralExpr UnsizedDecimal) ';'))"
    );
    assert_eq!(
        gold("while (a) a = 1;"),
        format!("(WhileStmt while '(' (NameExpr Ident) ')' {ASSIGN_1})")
    );
    assert_eq!(
        gold("repeat (3) @(posedge clk);"),
        "(RepeatStmt repeat '(' (LiteralExpr UnsizedDecimal) ')' (TimingControlStmt (EventControl '@' '(' \
         (EventExpr posedge (NameExpr Ident)) ')') (NullStmt ';')))"
    );
    assert_eq!(
        gold("forever #5 clk = ~clk;"),
        "(ForeverStmt forever (TimingControlStmt (Delay '#' (LiteralExpr UnsizedDecimal)) (BlockingAssignStmt \
         (NameExpr Ident) '=' (UnaryExpr '~' (NameExpr Ident)) ';')))"
    );
}

#[test]
fn loop_views() {
    let out = parse_stmts("for (i = 0; i < n; i = i + 2) x = i;", V);
    let f = ForStmt::cast(out.first()).unwrap();
    let init = f.init().unwrap();
    assert_eq!(text(&out, init.lhs()), "i");
    assert_eq!(text(&out, init.rhs()), "0");
    assert_eq!(text(&out, f.cond()), "i<n");
    let step = f.step().unwrap();
    assert_eq!(text(&out, step.rhs()), "i+2");
    assert_eq!(out.tok_text(f.body().unwrap().syntax()), "x=i;");

    for (src, count) in [("repeat (n + 1) ;", "n+1"), ("while (a) ;", "a")] {
        let out = parse_stmts(src, V);
        match first_stmt(&out).view() {
            StmtView::Repeat(r) => {
                assert_eq!(text(&out, r.count()), count);
                assert_eq!(r.body().unwrap().kind(), SyntaxKind::NullStmt);
            }
            StmtView::While(w) => {
                assert_eq!(text(&out, w.cond()), count);
                assert_eq!(w.body().unwrap().kind(), SyntaxKind::NullStmt);
            }
            v => panic!("{v:?}"),
        }
    }
    let out = parse_stmts("forever begin end", V);
    let StmtView::Forever(f) = first_stmt(&out).view() else {
        panic!()
    };
    assert_eq!(f.body().unwrap().kind(), SyntaxKind::SeqBlock);
}

// ------------------------------------------------------------------------------------------------
// タイミング制御 (§9.4)
// ------------------------------------------------------------------------------------------------

#[test]
fn tc25_delay_control_gold() {
    // §9.4.1 遅延制御
    let cases = [
        (
            "#5 a = 1;",
            format!("(TimingControlStmt (Delay '#' (LiteralExpr UnsizedDecimal)) {ASSIGN_1})"),
        ),
        (
            "#(d) ;",
            "(TimingControlStmt (Delay '#' '(' (NameExpr Ident) ')') (NullStmt ';'))".into(),
        ),
        (
            "#1.5 ;",
            "(TimingControlStmt (Delay '#' (LiteralExpr RealLit)) (NullStmt ';'))".into(),
        ),
        (
            "#1ns ;",
            "(TimingControlStmt (Delay '#' (LiteralExpr TimeLit)) (NullStmt ';'))".into(),
        ),
        (
            "#(1:2:3) ;",
            "(TimingControlStmt (Delay '#' '(' (MinTypMaxExpr (LiteralExpr UnsizedDecimal) ':' \
             (LiteralExpr UnsizedDecimal) ':' (LiteralExpr UnsizedDecimal)) ')') (NullStmt ';'))"
                .into(),
        ),
        (
            "#d $display(a);",
            "(TimingControlStmt (Delay '#' (NameExpr Ident)) (CallStmt (SystemCallExpr SystemIdent (ArgList '(' \
             (NameExpr Ident) ')')) ';'))"
                .into(),
        ),
        // 入れ子のタイミング制御
        (
            "#1 @(a) #2 ;",
            "(TimingControlStmt (Delay '#' (LiteralExpr UnsizedDecimal)) (TimingControlStmt (EventControl '@' '(' \
             (EventExpr (NameExpr Ident)) ')') (TimingControlStmt (Delay '#' (LiteralExpr UnsizedDecimal)) \
             (NullStmt ';'))))"
                .into(),
        ),
    ];
    for (src, want) in cases {
        assert_eq!(gold(src), want, "{src}");
    }
}

#[test]
fn tc25_event_control_gold() {
    // §9.4.2 イベント制御
    let cases = [
        (
            "@(posedge clk or negedge rst) ;",
            "(TimingControlStmt (EventControl '@' '(' (EventExpr posedge (NameExpr Ident)) or (EventExpr negedge \
             (NameExpr Ident)) ')') (NullStmt ';'))",
        ),
        // §9.4.2.1 `,` は `or` と同じ
        (
            "@(a, b) ;",
            "(TimingControlStmt (EventControl '@' '(' (EventExpr (NameExpr Ident)) ',' (EventExpr (NameExpr Ident)) \
             ')') (NullStmt ';'))",
        ),
        // 一般の式
        (
            "@(a + b) ;",
            "(TimingControlStmt (EventControl '@' '(' (EventExpr (BinaryExpr (NameExpr Ident) '+' (NameExpr Ident))) \
             ')') (NullStmt ';'))",
        ),
        (
            "@(posedge a[i]) ;",
            "(TimingControlStmt (EventControl '@' '(' (EventExpr posedge (IndexExpr (NameExpr Ident) '[' \
             (NameExpr Ident) ']')) ')') (NullStmt ';'))",
        ),
        // §15.5.2 名前付きイベント
        (
            "@ev ;",
            "(TimingControlStmt (EventControl '@' (NameExpr Ident)) (NullStmt ';'))",
        ),
        (
            "@ tb.ev ;",
            "(TimingControlStmt (EventControl '@' (HierNameExpr Ident '.' Ident)) (NullStmt ';'))",
        ),
        (
            "@(ev) ;",
            "(TimingControlStmt (EventControl '@' '(' (EventExpr (NameExpr Ident)) ')') (NullStmt ';'))",
        ),
    ];
    for (src, want) in cases {
        assert_eq!(gold(src), want, "{src}");
    }
}

/// §9.4.2.2: `@*`、`@(*)`、`@( * )`、`@ (*)` はすべて `ImplicitEventControl` で、`Attribute` にならない (R-6)。
#[test]
fn tc25_implicit_event_control_is_not_an_attribute() {
    for src in [
        "@* a = 1;",
        "@(*) a = 1;",
        "@( * ) a = 1;",
        "@ (*) a = 1;",
        "@\n(\n*\n)\na = 1;",
    ] {
        let s = gold(src);
        assert!(
            s.starts_with("(TimingControlStmt (ImplicitEventControl '@'"),
            "{src}: {s}"
        );
        assert!(!s.contains("Attribute"), "{src}: {s}");
        assert!(s.ends_with(&format!("{ASSIGN_1})")), "{src}: {s}");
    }
    assert_eq!(
        gold("@* ;"),
        "(TimingControlStmt (ImplicitEventControl '@' '*') (NullStmt ';'))"
    );
    assert_eq!(
        gold("@(*) ;"),
        "(TimingControlStmt (ImplicitEventControl '@' '(' '*' ')') (NullStmt ';'))"
    );
    // 属性と `@(*)` が並んでも区別する (`(* a *)` は属性、`@(*)` はイベント制御)。
    assert_eq!(
        gold("(* a *) @(*) (* b *) ;"),
        "(TimingControlStmt (Attribute '(' '*' (AttrSpec Ident) '*' ')') (ImplicitEventControl '@' '(' '*' ')') \
         (NullStmt (Attribute '(' '*' (AttrSpec Ident) '*' ')') ';'))"
    );
    // 代入内の `@*` (A.6.5 event_control は `@*` を含む)
    assert_eq!(
        gold("a = @* b;"),
        "(BlockingAssignStmt (NameExpr Ident) '=' (ImplicitEventControl '@' '*') (NameExpr Ident) ';')"
    );
}

#[test]
fn timing_views() {
    let out = parse_stmts("@(posedge clk or negedge rst, en) q <= d;", V);
    let t = TimingControlStmt::cast(out.first()).unwrap();
    let ev = EventControl::cast(t.control().unwrap()).unwrap();
    let edges: Vec<_> = ev.events().map(|e| e.edge()).collect();
    assert_eq!(edges, [EdgeKind::Posedge, EdgeKind::Negedge, EdgeKind::Any]);
    let exprs: Vec<_> = ev.events().map(|e| text(&out, e.expr())).collect();
    assert_eq!(exprs, ["clk", "rst", "en"]);
    assert!(ev.named_event().is_none());
    assert_eq!(t.stmt().unwrap().kind(), SyntaxKind::NonblockingAssignStmt);

    let out = parse_stmts("@e;", V);
    let t = TimingControlStmt::cast(out.first()).unwrap();
    let ev = EventControl::cast(t.control().unwrap()).unwrap();
    assert_eq!(text(&out, ev.named_event()), "e");
    assert_eq!(ev.events().count(), 0);
    assert_eq!(t.stmt().unwrap().kind(), SyntaxKind::NullStmt);

    let out = parse_stmts("wait (ready == 1) go = 1;", V);
    let w = WaitStmt::cast(out.first()).unwrap();
    assert_eq!(text(&out, w.cond()), "ready==1");
    assert_eq!(w.body().unwrap().kind(), SyntaxKind::BlockingAssignStmt);
}

#[test]
fn tc25_wait_trigger_gold() {
    // §9.4.3 wait
    assert_eq!(
        gold("wait (x) ;"),
        "(WaitStmt wait '(' (NameExpr Ident) ')' (NullStmt ';'))"
    );
    assert_eq!(
        gold("wait (a && b) a = 1;"),
        format!(
            "(WaitStmt wait '(' (BinaryExpr (NameExpr Ident) '&&' (NameExpr Ident)) ')' {ASSIGN_1})"
        )
    );
    // §15.5.1 名前付きイベントの起動
    assert_eq!(
        gold("-> ev;"),
        "(EventTriggerStmt '->' (NameExpr Ident) ';')"
    );
    assert_eq!(
        gold("->top.u.ev;"),
        "(EventTriggerStmt '->' (HierNameExpr Ident '.' Ident '.' Ident) ';')"
    );
}

// ------------------------------------------------------------------------------------------------
// 呼び出し (§13、A.6.9) と構文のみの文 (§9.6.2、§10.6)
// ------------------------------------------------------------------------------------------------

#[test]
fn tc25_calls_gold() {
    let cases = [
        (
            "t(a, b);",
            "(CallStmt (CallExpr (NameExpr Ident) (ArgList '(' (NameExpr Ident) ',' (NameExpr Ident) ')')) ';')",
        ),
        (
            "tb.dut.drive(1);",
            "(CallStmt (CallExpr (HierNameExpr Ident '.' Ident '.' Ident) (ArgList '(' (LiteralExpr UnsizedDecimal) \
             ')')) ';')",
        ),
        // 引数の無いタスク呼び出し
        ("t;", "(CallStmt (NameExpr Ident) ';')"),
        ("u.t;", "(CallStmt (HierNameExpr Ident '.' Ident) ';')"),
        // システムタスク (§20、§21)
        (
            "$display(\"%d\", a);",
            "(CallStmt (SystemCallExpr SystemIdent (ArgList '(' (LiteralExpr StringLit) ',' (NameExpr Ident) ')')) ';')",
        ),
        ("$finish;", "(CallStmt (SystemCallExpr SystemIdent) ';')"),
        (
            "$display(a,,b);",
            "(CallStmt (SystemCallExpr SystemIdent (ArgList '(' (NameExpr Ident) ',' EmptyArg ',' (NameExpr Ident) \
             ')')) ';')",
        ),
    ];
    for (src, want) in cases {
        let got = gold(src);
        // EmptyArg は子なしのノード
        let want = want.replace("EmptyArg", "(EmptyArg)");
        assert_eq!(got, want, "{src}");
    }
    let out = parse_stmts("$write(a);", V);
    let StmtView::Call(c) = first_stmt(&out).view() else {
        panic!()
    };
    assert_eq!(
        c.call().unwrap().syntax().kind(),
        SyntaxKind::SystemCallExpr
    );
}

#[test]
fn tc25_syntax_only_statements_gold() {
    // 構文のみ (M2): SY を出さない (UN は sema、TC60)
    let cases = [
        ("disable blk;", "(DisableStmt disable (NameExpr Ident) ';')"),
        (
            "disable top.u.blk;",
            "(DisableStmt disable (HierNameExpr Ident '.' Ident '.' Ident) ';')",
        ),
        (
            "assign a = b;",
            "(ProcAssignStmt assign (VariableAssign (NameExpr Ident) '=' (NameExpr Ident)) ';')",
        ),
        (
            "deassign a;",
            "(DeassignStmt deassign (NameExpr Ident) ';')",
        ),
        (
            "force a = 1;",
            "(ForceStmt force (VariableAssign (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal)) ';')",
        ),
        (
            "force top.u.w[0] = 1;",
            "(ForceStmt force (VariableAssign (IndexExpr (HierNameExpr Ident '.' Ident '.' Ident) '[' \
             (LiteralExpr UnsizedDecimal) ']') '=' (LiteralExpr UnsizedDecimal)) ';')",
        ),
        ("release a;", "(ReleaseStmt release (NameExpr Ident) ';')"),
    ];
    for (src, want) in cases {
        assert_eq!(gold(src), want, "{src}");
    }
    for src in [
        "disable b;",
        "assign a = b;",
        "deassign a;",
        "force a = 1;",
        "release a;",
    ] {
        let out = parse_stmts(src, V);
        let v = first_stmt(&out).view();
        let ok = match v {
            StmtView::Disable(d) => text(&out, d.target()) == "b",
            StmtView::ProcAssign(a) => text(&out, a.assign().unwrap().rhs()) == "b",
            StmtView::Deassign(d) => text(&out, d.target()) == "a",
            StmtView::Force(f) => text(&out, f.assign().unwrap().lhs()) == "a",
            StmtView::Release(r) => text(&out, r.target()) == "a",
            _ => false,
        };
        assert!(ok, "{src}: {v:?}");
    }
}

#[test]
fn tc25_attributes_on_statements() {
    // §5.12 / A.6.4: 文の前置の属性は文のノードの先頭の子
    assert_eq!(
        gold("(* foo *) begin end"),
        "(SeqBlock (Attribute '(' '*' (AttrSpec Ident) '*' ')') begin end)"
    );
    assert_eq!(
        gold("(* a = 1 *) x = 1;"),
        "(BlockingAssignStmt (Attribute '(' '*' (AttrSpec Ident '=' (LiteralExpr UnsizedDecimal)) '*' ')') \
         (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')"
    );
    assert_eq!(
        gold("(* a *) (* b *) ;"),
        "(NullStmt (Attribute '(' '*' (AttrSpec Ident) '*' ')') (Attribute '(' '*' (AttrSpec Ident) '*' ')') ';')"
    );
    // 属性があっても accessor は正しく読める。
    let out = parse_stmts("(* a *) if (c) x = 1; else y = 1;", V);
    let s = IfStmt::cast(out.first()).unwrap();
    assert_eq!(text(&out, s.cond()), "c");
    assert_eq!(out.tok_text(s.then_stmt().unwrap().syntax()), "x=1;");
}

/// `(*)` は属性ではない (A.9.1 は attr_spec を 1 つ以上要求)。文の位置では誤り (panic しない)。
#[test]
fn lone_star_paren_is_not_an_attribute() {
    let out = parse_stmts("(*) ;\na = 1;", V);
    assert_eq!(out.codes(), ["SY0001"]);
    assert!(!out.sexpr().contains("Attribute"), "{}", out.sexpr());
    // `;` まで読み飛ばし、後続の文は読める。
    assert_eq!(out.items(), format!("(Error '(' '*' ')' ';') {ASSIGN_1}"));
}

#[test]
fn at_stmt_start_classification() {
    let yes = [
        "a", "\\a ", "$display", "{a}", ";", "#1", "@(a)", "-> e", "(* a *)", "begin", "fork",
        "if", "case", "casez", "casex", "for", "while", "repeat", "forever", "wait", "disable",
        "assign", "deassign", "force", "release",
    ];
    let no = [
        "end",
        "join",
        "endcase",
        "endmodule",
        "reg",
        "wire",
        "integer",
        "else",
        "(*)",
        "(a)",
        "1",
        ")",
        "initial",
        "always",
        "module",
    ];
    for (srcs, want) in [(&yes[..], true), (&no[..], false)] {
        for src in srcs {
            let mut got = None;
            let _ = parse(src, V, &ParseOptions::default(), |p| {
                got = Some(stmt::at_stmt_start(p));
                while !p.at_eof() {
                    p.bump();
                }
            });
            assert_eq!(got, Some(want), "{src}");
        }
    }
    // SystemVerilog の文の始まり (UN で回復する) も文の始まり。
    for src in ["return", "unique", "do", "##1", "++i", "void"] {
        let mut got = None;
        let _ = parse(src, SV, &ParseOptions::default(), |p| {
            got = Some(stmt::at_stmt_start(p));
            while !p.at_eof() {
                p.bump();
            }
        });
        assert_eq!(got, Some(true), "{src}");
    }
}

/// 文の並び (initial の本体を想定した小さなテストベンチ) が診断なしに読める。
#[test]
fn testbench_like_sequence() {
    let src = "\
begin : tb
  integer i;
  reg [7:0] mem [0:3];
  clk = 0; rst = 1;
  #10 rst = 0;
  for (i = 0; i < 4; i = i + 1) begin
    @(posedge clk) mem[i] <= i;
  end
  fork
    begin #5 -> done; end
    wait (done_flag) $display(\"done %0d\", $time);
  join
  case (state)
    2'b00, 2'b01: state = 2'b10;
    default: ;
  endcase
  if (err) $display(\"err\"); else if (warn) begin $display(\"warn\"); end
  repeat (2) @(negedge clk);
  q = #1 d;
  $finish;
end
";
    let out = parse_stmts(src, V);
    assert!(out.diags.is_empty(), "{:?}", out.diags);
    assert!(!out.first().has_error(), "{}", out.sexpr());
    let b = SeqBlock::cast(out.first()).unwrap();
    assert_eq!(b.decls().count(), 2);
    assert_eq!(b.stmts().count(), 10);
}

// ------------------------------------------------------------------------------------------------
// SystemVerilog の文 (UN0001 と回復)
// ------------------------------------------------------------------------------------------------

#[test]
fn sv_statements_are_unsupported_and_recover() {
    // (入力, 最初の文の S 式)。どれも UN0001 が 1 件で、後続の `a = 1;` が正しく読める。
    let cases = [
        ("return x;", "(Unsupported return Ident ';')"),
        ("break;", "(Unsupported break ';')"),
        (
            "do x = x + 1; while (x < 3);",
            "(Unsupported do Ident '=' Ident '+' UnsizedDecimal ';' while '(' Ident '<' UnsizedDecimal ')' ';')",
        ),
        (
            "foreach (m[i]) m[i] = 0;",
            "(Unsupported foreach '(' Ident '[' Ident ']' ')' Ident '[' Ident ']' '=' UnsizedDecimal ';')",
        ),
        (
            "void'(f(x));",
            "(Unsupported void ''' '(' Ident '(' Ident ')' ')' ';')",
        ),
        (
            "##1 x = 1;",
            "(Unsupported '##' UnsizedDecimal Ident '=' UnsizedDecimal ';')",
        ),
        ("->> ev;", "(Unsupported '->>' Ident ';')"),
        ("wait fork;", "(Unsupported wait fork ';')"),
        ("disable fork;", "(Unsupported disable fork ';')"),
        (
            "x += 1;",
            "(Unsupported (NameExpr Ident) '+=' (LiteralExpr UnsizedDecimal) ';')",
        ),
        (
            "x++;",
            "(Unsupported (Unsupported (NameExpr Ident) '++') ';')",
        ),
        (
            "++x;",
            "(Unsupported (Unsupported '++' (NameExpr Ident)) ';')",
        ),
        (
            "randcase 1: x = 1; 2: x = 2; endcase",
            "(Unsupported randcase UnsizedDecimal ':' Ident '=' UnsizedDecimal ';' UnsizedDecimal ':' Ident '=' \
             UnsizedDecimal ';' endcase)",
        ),
        (
            "assert (x) else $error(\"e\");",
            "(Unsupported assert '(' Ident ')' else SystemIdent '(' StringLit ')' ';')",
        ),
        // §9.3.5 文のラベル、§12.4.2 unique-if、§12.5.3 priority-case: 中の文は普通に読む
        (
            "lbl: a = 1;",
            "(Unsupported Ident ':' (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';'))",
        ),
        (
            "unique if (a) x = 1; else y = 1;",
            "(Unsupported unique (IfStmt if '(' (NameExpr Ident) ')' (BlockingAssignStmt (NameExpr Ident) '=' \
             (LiteralExpr UnsizedDecimal) ';') else (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr \
             UnsizedDecimal) ';')))",
        ),
        (
            "priority case (a) 1: ; endcase",
            "(Unsupported priority (CaseStmt case '(' (NameExpr Ident) ')' (CaseItem (LiteralExpr UnsizedDecimal) ':' \
             (NullStmt ';')) endcase))",
        ),
        (
            "case (a) inside [1:2]: x = 1; endcase",
            "(Unsupported case '(' (NameExpr Ident) ')' (Unsupported inside '[' UnsizedDecimal ':' UnsizedDecimal ']' \
             ':' Ident '=' UnsizedDecimal ';') endcase)",
        ),
        // §9.3.2 join_any / join_none (M7)、§9.3.4 ブロックの終わりのラベル
        (
            "fork a = 1; join_none",
            "(ParBlock fork (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';') \
             (Unsupported join_none))",
        ),
        (
            "begin : b end : b",
            "(SeqBlock begin ':' Ident end (Unsupported ':' Ident))",
        ),
        // 名前の無いブロックの中の宣言 (1364-2005 A.6.3 では名前付きブロックだけ)
        (
            "begin reg r; end",
            "(SeqBlock begin (Unsupported (VarDecl (DataType reg) (Declarator Ident) ';')) end)",
        ),
        (
            "begin : b automatic int x = 1; end",
            "(SeqBlock begin ':' Ident (Unsupported automatic int Ident '=' UnsizedDecimal ';') end)",
        ),
        // §6.18 利用者定義の型の変数の宣言 (`Ident Ident`、間と後に `[...]` があってよい。M1-T6ab-fix m-1)
        (
            "begin : b my_t x; end",
            "(SeqBlock begin ':' Ident (Unsupported Ident Ident ';') end)",
        ),
        (
            "begin my_t [3:0] x = 1, y; end",
            "(SeqBlock begin (Unsupported Ident '[' UnsizedDecimal ':' UnsizedDecimal ']' Ident '=' UnsizedDecimal \
             ',' Ident ';') end)",
        ),
        (
            "begin : b my_t x [0:1]; x[0] = 1; end",
            "(SeqBlock begin ':' Ident (Unsupported Ident Ident '[' UnsizedDecimal ':' UnsizedDecimal ']' ';') \
             (BlockingAssignStmt (IndexExpr (NameExpr Ident) '[' (LiteralExpr UnsizedDecimal) ']') '=' \
             (LiteralExpr UnsizedDecimal) ';') end)",
        ),
        // §9.4.2 の `iff` と `edge` (1800 で追加)
        (
            "@(posedge clk iff en) ;",
            "(TimingControlStmt (EventControl '@' '(' (EventExpr posedge (NameExpr Ident) (Unsupported iff \
             (NameExpr Ident))) ')') (NullStmt ';'))",
        ),
        (
            "@(edge clk) ;",
            "(TimingControlStmt (EventControl '@' '(' (EventExpr edge (NameExpr Ident)) ')') (NullStmt ';'))",
        ),
    ];
    for (src, want) in cases {
        let full = format!("{src}\na = 1;");
        let out = parse_stmts(&full, SV);
        assert_eq!(out.codes(), ["UN0001"], "{src}: {}", out.sexpr());
        let nodes: Vec<_> = out.tree.root().child_nodes().collect();
        assert_eq!(nodes.len(), 2, "{src}: {}", out.sexpr());
        assert_eq!(out.tree.to_sexpr(nodes[0].id()), want, "{src}");
        assert_eq!(out.tree.to_sexpr(nodes[1].id()), ASSIGN_1, "{src}");
    }
}

/// 利用者定義の型の宣言は 1 つずつ UN0001 になる。`Ident Ident` の後が `;`・`=`・`,` でなければ
/// 宣言とみなさない (Verilog の誤りとして SY0001)。M1-T6ab-fix m-1。
#[test]
fn user_type_declarations_in_blocks() {
    let out = parse_stmts("begin : b my_t x; your_t y = 0; x = 1; end", SV);
    assert_eq!(out.codes(), ["UN0001", "UN0001"], "{}", out.sexpr());
    let b = SeqBlock::cast(out.first()).unwrap();
    assert_eq!(b.stmts().count(), 1);
    // `a b c;` は宣言の形ではない
    let out = parse_stmts("begin a b c; end", V);
    assert_eq!(out.codes(), ["SY0001"], "{}", out.sexpr());
}

#[test]
fn sv_for_loop_parts_are_unsupported() {
    // §12.7.1 の SystemVerilog の形: 初期化での宣言、`i++`、複数の代入、空の部分
    let out = parse_stmts("for (int i = 0; i < 4; i++) x = i;", SV);
    assert_eq!(out.codes(), ["UN0001", "UN0001"], "{}", out.sexpr());
    assert_eq!(
        out.items(),
        "(ForStmt for '(' (Unsupported int Ident '=' UnsizedDecimal) ';' (BinaryExpr (NameExpr Ident) '<' \
         (LiteralExpr UnsizedDecimal)) ';' (Unsupported (Unsupported (NameExpr Ident) '++')) ')' \
         (BlockingAssignStmt (NameExpr Ident) '=' (NameExpr Ident) ';'))"
    );
    let out = parse_stmts("for (i = 0, j = 0; i < 4; i = i + 1, j = j + 1) ;", SV);
    assert_eq!(out.codes(), ["UN0001", "UN0001"], "{}", out.sexpr());
    assert_eq!(super_count(&out, SyntaxKind::VariableAssign), 4);
    let out = parse_stmts("for (;;) ;", SV);
    assert_eq!(
        out.codes(),
        ["UN0001", "UN0001", "UN0001"],
        "{}",
        out.sexpr()
    );
    assert_eq!(
        out.items(),
        "(ForStmt for '(' (Unsupported) ';' (Unsupported) ';' (Unsupported) ')' (NullStmt ';'))"
    );
    let out = parse_stmts("for (i = 0; i < 4; i += 1) ;", SV);
    assert_eq!(out.codes(), ["UN0001"], "{}", out.sexpr());
}

fn super_count(out: &Parsed, kind: SyntaxKind) -> usize {
    find_all(&out.tree, kind).len()
}

// ------------------------------------------------------------------------------------------------
// 誤りと回復 (§3.5 回復 1〜3)
// ------------------------------------------------------------------------------------------------

/// (入力, 期待する診断コード, 期待する根の子の S 式)。誤りの後の正しい文が CST に残ることを見る。
#[test]
fn error_recovery_gold() {
    let cases: &[(&str, &[&str], &str)] = &[
        // 回復 1: 文末の `;` の欠落 (行頭なら挿入扱い、SY0002)
        (
            "a = 1\na = 1;",
            &["SY0002"],
            "(BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal)) \
             (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')",
        ),
        // 回復 2: 余分なトークンは `;` まで読み飛ばす
        (
            "begin a = 1 b c; a = 1; end",
            &["SY0001"],
            "(SeqBlock begin (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) (Error Ident Ident ';')) \
             (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';') end)",
        ),
        // `end` の欠落 (挿入扱い)
        (
            "begin a = 1;",
            &["SY0002"],
            "(SeqBlock begin (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';'))",
        ),
        // ブロックの閉じ忘れの後にモジュール項目 (`always`) が来たら、そこでブロックを閉じる
        (
            "begin a = 1; always",
            &["SY0002"],
            "(SeqBlock begin (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')) (Error) \
             (Error always)",
        ),
        // `join` の欠落
        (
            "fork a = 1; end",
            &["SY0002"],
            "(ParBlock fork (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')) (Error) (Error end)",
        ),
        // `endcase` の欠落
        (
            "begin case (a) 1: ; end",
            &["SY0002"],
            "(SeqBlock begin (CaseStmt case '(' (NameExpr Ident) ')' (CaseItem (LiteralExpr UnsizedDecimal) ':' \
             (NullStmt ';'))) end)",
        ),
        // 条件の `)` の前の余分なトークン
        (
            "if (a b) a = 1; a = 1;",
            &["SY0001"],
            "(IfStmt if '(' (NameExpr Ident) (Error Ident) ')' (BlockingAssignStmt (NameExpr Ident) '=' \
             (LiteralExpr UnsizedDecimal) ';')) (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')",
        ),
        // `(` の欠落
        (
            "if a) a = 1;",
            &["SY0001"],
            "(IfStmt if (NameExpr Ident) ')' (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';'))",
        ),
        // 条件の欠落
        (
            "while () a = 1;",
            &["SY0001"],
            "(WhileStmt while '(' ')' (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';'))",
        ),
        // case の項目の `:` の欠落 (文が続くなら挿入したことにして読む)
        (
            "case (s) 1 a = 1; 2: a = 1; endcase",
            &["SY0001"],
            "(CaseStmt case '(' (NameExpr Ident) ')' (CaseItem (LiteralExpr UnsizedDecimal) (BlockingAssignStmt \
             (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')) (CaseItem (LiteralExpr UnsizedDecimal) ':' \
             (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')) endcase)",
        ),
        // A.6.7: case の項目は 1 つ以上
        (
            "case (s) endcase",
            &["SY0001"],
            "(CaseStmt case '(' (NameExpr Ident) ')' endcase)",
        ),
        // A.6.3: 宣言は文より前
        (
            "begin : b a = 1; reg r; end",
            &["SY0001"],
            "(SeqBlock begin ':' Ident (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';') \
             (Error (VarDecl (DataType reg) (Declarator Ident) ';')) end)",
        ),
        // ネットの宣言はブロックに書けない (A.2.8 block_item_declaration に無い)
        (
            "begin : b wire w; end",
            &["SY0001"],
            "(SeqBlock begin ':' Ident (Error (NetDecl wire (Declarator Ident) ';')) end)",
        ),
        // 代入でも呼び出しでもない左辺
        (
            "a[0]; a = 1;",
            &["SY0001"],
            "(Error (IndexExpr (NameExpr Ident) '[' (LiteralExpr UnsizedDecimal) ']') ';') \
             (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')",
        ),
        // 名前の後の余分なトークン: 引数の無いタスク呼び出しの `;` の後の誤りとして読み飛ばす
        (
            "a == 1; a = 1;",
            &["SY0001"],
            "(CallStmt (NameExpr Ident) (Error '==' UnsizedDecimal ';')) \
             (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')",
        ),
        // 文を始められないトークン
        (
            ") a = 1;",
            &["SY0001"],
            "(Error ')' Ident '=' UnsizedDecimal ';')",
        ),
        (
            "1 + 2; a = 1;",
            &["SY0001"],
            "(Error UnsizedDecimal '+' UnsizedDecimal ';') (BlockingAssignStmt (NameExpr Ident) '=' \
             (LiteralExpr UnsizedDecimal) ';')",
        ),
        // 対応する if の無い else (ブロックの中では 1 トークン読み飛ばして続ける)
        (
            "begin else a = 1; end",
            &["SY0001"],
            "(SeqBlock begin (Error) (Error else) (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) \
             ';') end)",
        ),
        // `@` の後にイベントが無い
        (
            "@ ; a = 1;",
            &["SY0001"],
            "(TimingControlStmt (EventControl '@') (NullStmt ';')) (BlockingAssignStmt (NameExpr Ident) '=' \
             (LiteralExpr UnsizedDecimal) ';')",
        ),
        // イベント式の閉じ忘れ
        (
            "@(posedge clk a = 1;",
            &["SY0001"],
            "(TimingControlStmt (EventControl '@' '(' (EventExpr posedge (NameExpr Ident)) (Error Ident '=' \
             UnsizedDecimal)) (NullStmt ';'))",
        ),
        // 代入内の repeat の後に `@` が無い
        (
            "a = repeat (2) b;",
            &["SY0001"],
            "(BlockingAssignStmt (NameExpr Ident) '=' (RepeatEventControl repeat '(' (LiteralExpr UnsizedDecimal) ')') \
             (NameExpr Ident) ';')",
        ),
        // for の `;` の欠落
        (
            "for (i = 0 i < 4; i = i + 1) ;",
            &["SY0002"],
            "(ForStmt for '(' (VariableAssign (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal)) (BinaryExpr \
             (NameExpr Ident) '<' (LiteralExpr UnsizedDecimal)) ';' (VariableAssign (NameExpr Ident) '=' (BinaryExpr \
             (NameExpr Ident) '+' (LiteralExpr UnsizedDecimal))) ')' (NullStmt ';'))",
        ),
    ];
    let mut bad = Vec::new();
    for (src, codes, want) in cases {
        let out = parse_stmts(src, V);
        if out.codes() != *codes || out.items() != *want {
            bad.push(format!(
                "{src:?}\n  codes: {:?} (want {codes:?})\n  got:  {}\n  want: {want}",
                out.codes(),
                out.items()
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// 回復 1 の診断は fix-it 付き。
#[test]
fn missing_semicolon_has_fixit() {
    let out = parse_stmts("a = 1\nb = 2;", V);
    assert_eq!(out.codes(), ["SY0002"]);
    let d = &out.diags[0];
    assert_eq!(d.fixits.len(), 1, "{d:?}");
    assert_eq!(d.fixits[0].replacement, ";");
}

/// `statement` は同期点 (`end` 等) では何も消費せず、空の `Error` を返す (doc の約束)。
#[test]
fn statement_at_sync_point_returns_empty_error() {
    for src in ["end", "endmodule", "else", "reg r;"] {
        let mut kind = None;
        let mut consumed = None;
        let out = parse(src, V, &ParseOptions::default(), |p| {
            let before = p.token_pos();
            let cm = stmt::statement(p);
            kind = Some(cm.kind());
            consumed = Some(p.token_pos() != before);
            while !p.at_eof() {
                p.bump();
            }
        });
        assert_eq!(kind, Some(SyntaxKind::Error), "{src}");
        assert_eq!(consumed, Some(false), "{src}");
        assert_eq!(out.codes(), ["SY0001"], "{src}");
    }
}

/// 連鎖する誤りは 1 件にまとめる (回復 3)。
#[test]
fn cascading_errors_are_suppressed() {
    let out = parse_stmts("begin ) ) ) a = 1; end", V);
    assert_eq!(out.codes(), ["SY0001"], "{}", out.sexpr());
    let out = parse_stmts("a = ) ] } 1; b = 2;", V);
    assert_eq!(out.codes(), ["SY0001"], "{}", out.sexpr());
    assert!(
        out.items().ends_with(
            "(BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')"
        )
    );
}

/// 壊れた入力でも panic せず、全トークンが木に残る (ロスレス)。
#[test]
fn garbage_does_not_panic() {
    let srcs = [
        "begin",
        "fork",
        "if",
        "if (",
        "case",
        "case (a",
        "for",
        "for (",
        "for (i",
        "for (i =",
        "for (i = 0;",
        "for (i = 0; i",
        "for (i = 0; i < 1; i",
        "while",
        "repeat (",
        "forever",
        "wait",
        "wait (",
        "@",
        "@(",
        "@(posedge",
        "#",
        "#(",
        "->",
        "disable",
        "assign",
        "force a",
        "a =",
        "a <=",
        "a = #",
        "a = @",
        "a = repeat",
        "a = repeat (",
        "(*",
        "(* a",
        "(* a *)",
        "begin : ",
        "fork :",
        "case (a) default",
        "case (a) 1",
        "case (a) 1,",
        "end end end",
        "join",
        "begin end end",
        "@*",
        "@(*",
        "@(* a *)",
        "#1 #2 #3",
        "{a, b",
        "{a, b} <",
    ];
    for src in srcs {
        for ver in [V, SV] {
            let out = parse_stmts(src, ver);
            assert!(
                !out.diags.is_empty() || !out.sexpr().contains("Error"),
                "{src}"
            );
        }
    }
}

/// 1 ファイルの構文エラーの上限で打ち切る (plan §3.5 回復 4)。
#[test]
fn error_limit_applies_to_statements() {
    let src = "begin a[0]; end\n".repeat(150);
    let out = parse_stmts(&src, V);
    let codes = out.codes();
    assert_eq!(codes.len(), 101, "{codes:?}");
    assert_eq!(codes.last(), Some(&"SY0005"));
}

// ------------------------------------------------------------------------------------------------
// 入れ子の深さ (R-7、S-7)
// ------------------------------------------------------------------------------------------------

/// 2 MiB のスタックのスレッドで実行する (cargo test の既定と同じ大きさ。R-7)。
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("thread panicked")
}

/// 入れ子の形。`n` 段の入れ子の中に `x = 1;` を置き、外に `y = 2;` を続ける。
fn nested_src(kind: &str, n: usize) -> String {
    let (open, close) = match kind {
        "begin" => ("begin ", " end"),
        "fork" => ("fork ", " join"),
        "if" => ("if (a) ", ""),
        "ifelse" => ("if (a) ; else ", ""),
        "while" => ("while (a) ", ""),
        "for" => ("for (i = 0; i < 1; i = i + 1) ", ""),
        "repeat" => ("repeat (2) ", ""),
        "forever" => ("forever ", ""),
        "delay" => ("#1 ", ""),
        "event" => ("@(posedge c) ", ""),
        "wait" => ("wait (a) ", ""),
        "case" => ("case (a) 1: ", " endcase"),
        "attr" => ("(* a *) begin ", " end"),
        "mixed" => ("begin if (a) #1 ", " end"),
        _ => unreachable!(),
    };
    // mixed は 1 回で 3 段
    format!("{}x = 1;{}\ny = 2;\n", open.repeat(n), close.repeat(n))
}

/// 入れ子に数える形。`ifelse` (`else if` の連鎖) は入れ子に数えない (§12.4。M1-T6ab-fix M-1) ので
/// ここに入れず、[`else_if_chain_is_not_nesting`] で見る。
const NEST_KINDS: [&str; 13] = [
    "begin", "fork", "if", "while", "for", "repeat", "forever", "delay", "event", "wait", "case",
    "attr", "mixed",
];

/// 1 回の繰り返しで増える段数。
fn levels_per_repeat(kind: &str) -> usize {
    if kind == "mixed" { 3 } else { 1 }
}

fn nesting_codes(src: String) -> Vec<&'static str> {
    on_small_stack(move || parse_stmts(&src, V).codes())
}

/// `max_nesting` ちょうどの文・ブロックの入れ子が 2 MiB のスレッドで診断なしに通る (R-7、TC32)。
#[test]
fn nesting_exactly_at_limit_on_2mib_stack() {
    let max = ParseOptions::DEFAULT_MAX_NESTING as usize;
    for kind in NEST_KINDS {
        let n = max / levels_per_repeat(kind);
        assert_eq!(
            nesting_codes(nested_src(kind, n)),
            Vec::<&str>::new(),
            "{kind}"
        );
    }
}

/// `max_nesting + 1` 段は SY0003 が 1 件で、後続の文は正しく読める。
#[test]
fn nesting_one_over_limit() {
    let max = ParseOptions::DEFAULT_MAX_NESTING as usize;
    for kind in NEST_KINDS {
        let n = max / levels_per_repeat(kind) + 1;
        let (codes, last) = on_small_stack(move || {
            let out = parse_stmts(&nested_src(kind, n), V);
            let last = out
                .tree
                .root()
                .child_nodes()
                .last()
                .map(|n| out.tree.to_sexpr(n.id()));
            (out.codes(), last)
        });
        assert_eq!(codes, ["SY0003"], "{kind}");
        assert_eq!(
            last.as_deref(),
            Some("(BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')"),
            "{kind}"
        );
    }
}

/// 10 万段の入れ子でも SY0003 が 1 件で正常に終わる (S-7)。
#[test]
fn nesting_100k() {
    for kind in ["begin", "if", "delay", "mixed"] {
        let codes = nesting_codes(nested_src(kind, 100_000));
        assert_eq!(codes, ["SY0003"], "{kind}");
    }
}

/// `else if` の連鎖 (§12.4 if-else-if) は入れ子に数えないので、`max_nesting` より長くても
/// 診断なしに通り、木は入れ子の `IfStmt` になる (2 MiB のスタック。M1-T6ab-fix M-1)。
#[test]
fn else_if_chain_is_not_nesting() {
    let max = ParseOptions::DEFAULT_MAX_NESTING as usize;
    for n in [max + 1, 2000, 100_000] {
        let (codes, depth, last) = on_small_stack(move || {
            let src = format!("if (a) x = 1;{}\ny = 2;\n", " else if (b) x = 1;".repeat(n));
            let out = parse_stmts(&src, V);
            // else の枝をたどって IfStmt の連鎖の長さを数える (ビューは再帰しない)。
            let mut depth = 0usize;
            let mut cur = IfStmt::cast(out.first());
            while let Some(s) = cur {
                depth += 1;
                assert_eq!(text(&out, s.cond()).len(), 1);
                assert!(s.then_stmt().is_some());
                cur = s.else_stmt().and_then(|e| IfStmt::cast(e.syntax()));
            }
            let last = out
                .tree
                .root()
                .child_nodes()
                .last()
                .map(|n| out.tree.to_sexpr(n.id()));
            (out.codes(), depth, last)
        });
        assert_eq!(codes, Vec::<&str>::new(), "{n}");
        assert_eq!(depth, n + 1, "{n}");
        assert_eq!(
            last.as_deref(),
            Some("(BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')"),
            "{n}"
        );
    }
    // 連鎖の途中の `if` の then 側は普通に入れ子に数える (上限ちょうどまでは通る)。
    let at_limit = |k: usize| {
        format!(
            "if (a) ; else if (b) {}x = 1;{}\n",
            "begin ".repeat(k),
            " end".repeat(k)
        )
    };
    assert_eq!(nesting_codes(at_limit(max - 1)), Vec::<&str>::new());
    assert_eq!(nesting_codes(at_limit(max)), ["SY0003"]);
}

/// `if` の then 側の入れ子が上限を超えたら、超えた `if` の後に続く `else` の枝も同じ `Error` に
/// 読み込み、SY0003 は 1 件だけ (`else` が外に残って SY0001 が連鎖しない。M1-T6ab-fix M-1 (b))。
#[test]
fn if_then_overflow_swallows_else_branches() {
    let max = ParseOptions::DEFAULT_MAX_NESTING as usize;
    for n in [max + 1, max + 10, 5000] {
        let (codes, last) = on_small_stack(move || {
            let src = format!(
                "{}x = 1;{}\ny = 2;\n",
                "if (a) ".repeat(n),
                " else y = 0;".repeat(n)
            );
            let out = parse_stmts(&src, V);
            let last = out
                .tree
                .root()
                .child_nodes()
                .last()
                .map(|n| out.tree.to_sexpr(n.id()));
            (out.codes(), last)
        });
        assert_eq!(codes, ["SY0003"], "{n}");
        assert_eq!(
            last.as_deref(),
            Some("(BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')"),
            "{n}"
        );
    }
    // 小さな上限で木の形を固定する: 超えた `if` の `else` の枝 (begin ... end と else-if の続き) も Error の中。
    let opts = ParseOptions {
        max_nesting: 1,
        ..ParseOptions::default()
    };
    let out = parse_stmts_opts(
        "if (a) if (b) begin x = 1; end else if (c) x = 2; else x = 3; y = 4;",
        V,
        &opts,
    );
    assert_eq!(out.codes(), ["SY0003"]);
    assert_eq!(
        out.items(),
        "(IfStmt if '(' (NameExpr Ident) ')' (Error if '(' Ident ')' begin Ident '=' UnsizedDecimal ';' \
         end else if '(' Ident ')' Ident '=' UnsizedDecimal ';' else Ident '=' UnsizedDecimal ';')) \
         (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')"
    );
}

/// 上限を超えた文は `Error` になり、外側は正常に閉じる。
#[test]
fn too_deep_statement_becomes_error() {
    let opts = ParseOptions {
        max_nesting: 2,
        ..ParseOptions::default()
    };
    let out = parse_stmts_opts("begin begin begin x = 1; end end end y = 2;", V, &opts);
    assert_eq!(out.codes(), ["SY0003"]);
    assert_eq!(
        out.items(),
        "(SeqBlock begin (SeqBlock begin (Error begin Ident '=' UnsizedDecimal ';' end) end) end) \
         (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';')"
    );
    // 属性付きの文が上限を超えたら、属性ごと Error で包む (属性の中身も同じ深さで上限を超えるので
    // Error になる。診断は最初の 1 件だけ)。
    let out = parse_stmts_opts("begin begin (* a *) if (c) x = 1; end end", V, &opts);
    assert_eq!(out.codes(), ["SY0003"]);
    assert_eq!(
        out.items(),
        "(SeqBlock begin (SeqBlock begin (Error (Attribute (Error '(' '*' Ident '*' ')')) (Error if '(' Ident ')' \
         Ident '=' UnsizedDecimal ';')) end) end)"
    );
}

/// スタックの余裕の確認 (記録用。`STACK_KB=<KiB> KIND=<種類> cargo test -p svsim-syntax --test parse_stmt
/// stack_probe -- --ignored`)。`max_nesting` ちょうどの入れ子を指定の大きさのスタックでパースする。
/// 溢れるとプロセスが abort するので、大きさを変えて手で実行する。
#[test]
#[ignore]
fn stack_probe() {
    let kb: usize = std::env::var("STACK_KB").map_or(2048, |s| s.parse().unwrap());
    let kind = std::env::var("KIND").unwrap_or_else(|_| "begin".into());
    let kind: &'static str = NEST_KINDS.iter().find(|k| **k == kind).unwrap();
    let n = ParseOptions::DEFAULT_MAX_NESTING as usize / levels_per_repeat(kind);
    let src = nested_src(kind, n);
    let codes = std::thread::Builder::new()
        .stack_size(kb << 10)
        .spawn(move || parse_stmts(&src, V).codes())
        .unwrap()
        .join()
        .unwrap();
    assert!(codes.is_empty(), "{codes:?}");
}
