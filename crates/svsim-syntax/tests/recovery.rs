//! エラー回復のゴールド (plan.md §3.5 回復 1〜4、test-plan M1-TC28 / S-4、M1-T6c)。
//!
//! すべてモジュールの文脈 (`parse_file`) で、典型的な誤りごとに**診断のゴールド** (コード・重大度・
//! 行:列) と **CST のゴールド** (根の子ノードの S 式) を固定する。各入力は誤りの後に正しい項目・文
//! (多くは `wire w;`) を置き、それが CST に正しいノードとして残ることを見る。全入力でロスレス (S-3)。
//!
//! CST のゴールドの略記 ([`expand`]): `$I` = `(NameExpr Ident)`、`$N` = `(LiteralExpr UnsizedDecimal)`、
//! `$W` = `(NetDecl wire (Declarator Ident) ';')`、`$B1` = `(BlockingAssignStmt $I '=' $N ';')`、
//! `$BI` = `(BlockingAssignStmt $I '=' $I ';')`、`$E` = `(EventControl '@' '(' (EventExpr posedge $I) ')')`。
//!
//! test-plan TC28 の 22 項目との対応は各ケースの `tc` に書く。21 (マクロ展開の中の構文エラーの注記) は
//! プリプロセッサ (svsim-preproc) が要るので svsim-syntax の単体テストにできない (driver の結合テスト、
//! M1-T7)。20 (誤り 150 個) は [`error_limit_in_module`] で見る。

mod common;

use common::*;
use svsim_common::diag::{DiagSink, Severity};
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::lexer::lex_file;
use svsim_syntax::parser::{ParseOptions, PreprocessedTokens, parse_file};

// ------------------------------------------------------------------------------------------------
// 補助
// ------------------------------------------------------------------------------------------------

/// ゴールドの略記を展開する。
fn expand(s: &str) -> String {
    s.replace("$B1", "(BlockingAssignStmt $I '=' $N ';')")
        .replace("$BI", "(BlockingAssignStmt $I '=' $I ';')")
        .replace("$W", "(NetDecl wire (Declarator Ident) ';')")
        .replace("$E", "(EventControl '@' '(' (EventExpr posedge $I) ')')")
        .replace("$I", "(NameExpr Ident)")
        .replace("$N", "(LiteralExpr UnsizedDecimal)")
}

/// 展開の逆 (失敗の表示で、ゴールドに貼れる形にする)。
fn abbreviate(s: &str) -> String {
    s.replace("(NameExpr Ident)", "$I")
        .replace("(LiteralExpr UnsizedDecimal)", "$N")
        .replace("(BlockingAssignStmt $I '=' $N ';')", "$B1")
        .replace("(BlockingAssignStmt $I '=' $I ';')", "$BI")
        .replace("(NetDecl wire (Declarator Ident) ';')", "$W")
        .replace("(EventControl '@' '(' (EventExpr posedge $I) ')')", "$E")
}

/// 字句解析 (字句の診断も集める) とパースの結果。
struct Out {
    /// `コード 重大度 行:列` の並び (字句解析の診断が先)。
    diags: Vec<String>,
    /// 根の子ノードの S 式 (Eof を除く)。
    cst: String,
    /// SY0002 の診断がすべて fix-it を持てば `true`。
    fixits_ok: bool,
}

/// `src` をファイル全体として字句解析・パースする。ロスレスを確かめる。
fn run(src: &str, ver: KeywordVersion) -> Out {
    let mut sm = SourceMap::new();
    let f = sm.add_file(
        FileOrigin::Virtual { name: "t.v".into() },
        src.as_bytes().to_vec(),
    );
    let mut d = DiagSink::new();
    let ts = lex_file(src.as_bytes(), f, Some(ver), &mut d);
    let tree = parse_file(
        PreprocessedTokens {
            file: f,
            tokens: &ts,
        },
        &ParseOptions {
            keyword_version: ver,
            ..ParseOptions::default()
        },
        &mut d,
    );
    assert_eq!(
        tree.text_of(tree.root_id(), &sm),
        src.as_bytes(),
        "lossless: {src:?}"
    );
    let diags = d
        .diagnostics()
        .iter()
        .map(|x| {
            let sev = match x.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
                Severity::Note => "note",
                Severity::Help => "help",
            };
            let pos = x
                .labels
                .iter()
                .find(|l| l.primary)
                .map(|l| {
                    let lc = sm.line_col(l.span.file, l.span.lo);
                    format!("{}:{}", lc.line, lc.col)
                })
                .unwrap_or_else(|| "-".into());
            format!("{} {sev} {pos}", x.code.map_or("-", |c| c.0))
        })
        .collect();
    let fixits_ok = d
        .diagnostics()
        .iter()
        .filter(|x| x.code.is_some_and(|c| c.0 == "SY0002"))
        .all(|x| !x.fixits.is_empty());
    let cst = tree
        .root()
        .child_nodes()
        .map(|n| tree.to_sexpr(n.id()))
        .collect::<Vec<_>>()
        .join(" ");
    Out {
        diags,
        cst,
        fixits_ok,
    }
}

/// ゴールド 1 件。
struct Case {
    /// test-plan TC28 の項目番号 (0 は TC28 の表に無い追加分)。
    tc: u32,
    /// 誤りの種類。
    name: &'static str,
    /// キーワード表。
    ver: KeywordVersion,
    /// 入力。
    src: &'static str,
    /// 診断のゴールド (`コード 重大度 行:列`)。
    diags: &'static [&'static str],
    /// CST のゴールド (根の子ノードの S 式。[`expand`] の略記を使う)。
    cst: &'static str,
}

/// ゴールドを全部確かめ、食い違いをまとめて報告する。
fn check(cases: &[Case]) {
    let mut bad = Vec::new();
    for c in cases {
        let out = run(c.src, c.ver);
        let want_cst = expand(c.cst);
        if out.diags != c.diags || out.cst != want_cst || !out.fixits_ok {
            bad.push(format!(
                "[TC28-{} {}] {:?}\n  diags: {:?}\n  want:  {:?}\n  cst:   {}\n  want:  {}\n  fixits_ok: {}",
                c.tc,
                c.name,
                c.src,
                out.diags,
                c.diags,
                abbreviate(&out.cst),
                c.cst,
                out.fixits_ok
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "{} case(s) differ:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

// ------------------------------------------------------------------------------------------------
// ゴールド
// ------------------------------------------------------------------------------------------------

/// `;` の欠落 (回復 1: 行頭・同期点なら挿入扱いの SY0002、それ以外は `;` まで読み飛ばす SY0001)。
#[test]
fn recovery_missing_semicolon() {
    check(&[
        Case {
            tc: 1,
            name: "statement `;` missing before the next line",
            ver: V,
            src: "module m;\ninitial begin\n  a = b\n  c = d;\nend\nendmodule\n",
            diags: &["SY0002 error 3:8"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin (BlockingAssignStmt $I '=' $I) $BI end)) endmodule)",
        },
        Case {
            tc: 1,
            name: "three statements without `;`",
            ver: V,
            src: "module m;\ninitial begin\n  a = 1\n  b = 2\n  c = 3\nend\nwire w;\nendmodule\n",
            diags: &["SY0002 error 3:8", "SY0002 error 4:8", "SY0002 error 5:8"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin (BlockingAssignStmt $I '=' $N) (BlockingAssignStmt $I '=' $N) (BlockingAssignStmt $I '=' $N) end)) $W endmodule)",
        },
        Case {
            tc: 1,
            name: "statement `;` missing in the middle of a line",
            ver: V,
            src: "module m;\ninitial begin a = 1 b = 2; c = 3; end\nwire w;\nendmodule\n",
            diags: &["SY0001 error 2:21"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin (BlockingAssignStmt $I '=' $N (Error Ident '=' UnsizedDecimal ';')) $B1 end)) $W endmodule)",
        },
        Case {
            tc: 1,
            name: "module item `;` missing",
            ver: V,
            src: "module m(a)\n  input a;\n  wire w\n  assign w = a;\nendmodule\n",
            diags: &["SY0002 error 1:12", "SY0002 error 3:9"],
            cst: "(ModuleDecl module Ident (PortList '(' (Port $I) ')') (PortDecl input (Declarator Ident) ';') (NetDecl wire (Declarator Ident)) (ContinuousAssign assign (NetAssign $I '=' $I) ';') endmodule)",
        },
    ]);
}

/// 終わりのキーワード (`end`・`endmodule`・`endcase`・`endfunction`・`endtask`・`endgenerate`) の欠落。
#[test]
fn recovery_missing_end_keywords() {
    check(&[
        Case {
            tc: 2,
            name: "`end` missing before `endmodule`",
            ver: V,
            src: "module m;\ninitial begin\n  a = 1;\nendmodule\n",
            diags: &["SY0002 error 3:9"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin $B1)) endmodule)",
        },
        Case {
            tc: 2,
            name: "`end` missing before the next module item",
            ver: V,
            src: "module m;\ninitial begin\n  a = 1;\nalways @(posedge c) b = 1;\nendmodule\n",
            diags: &["SY0002 error 3:9"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin $B1)) (AlwaysConstruct always (TimingControlStmt $E $B1)) endmodule)",
        },
        Case {
            tc: 22,
            name: "`endmodule` inside nested `begin`",
            ver: V,
            src: "module m;\ninitial begin\n  begin\n    begin\n      a = 1;\nendmodule\nmodule n;\nendmodule\n",
            diags: &["SY0002 error 5:13"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin (SeqBlock begin (SeqBlock begin $B1)))) endmodule) (ModuleDecl module Ident ';' endmodule)",
        },
        Case {
            tc: 3,
            name: "`endmodule` missing at the end of the file",
            ver: V,
            src: "module m;\nwire w;\n",
            diags: &["SY0002 error 2:8"],
            cst: "(ModuleDecl module Ident ';' $W)",
        },
        Case {
            tc: 3,
            name: "`endmodule` missing before the next module",
            ver: V,
            src: "module a;\nwire w;\nmodule b;\nwire w;\nendmodule\n",
            diags: &["SY0002 error 2:8"],
            cst: "(ModuleDecl module Ident ';' $W) (ModuleDecl module Ident ';' $W endmodule)",
        },
        Case {
            tc: 4,
            name: "`endcase` missing before `end`",
            ver: V,
            src: "module m;\ninitial begin\n  case (s)\n    1: a = 1;\nend\nwire w;\nendmodule\n",
            diags: &["SY0002 error 4:14"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin (CaseStmt case '(' $I ')' (CaseItem $N ':' $B1)) end)) $W endmodule)",
        },
        Case {
            tc: 4,
            name: "`endfunction` missing before `always`",
            ver: V,
            src: "module m;\nfunction f;\n  input a;\n  f = a;\nalways @(posedge c) b = 1;\nendmodule\n",
            diags: &["SY0002 error 4:9"],
            cst: "(ModuleDecl module Ident ';' (FunctionDecl function Ident ';' (PortDecl input (Declarator Ident) ';') $BI) (AlwaysConstruct always (TimingControlStmt $E $B1)) endmodule)",
        },
        Case {
            tc: 4,
            name: "`endtask` missing before `initial`",
            ver: V,
            src: "module m;\ntask t;\n  a = 1;\ninitial b = 1;\nendmodule\n",
            diags: &["SY0002 error 3:9"],
            cst: "(ModuleDecl module Ident ';' (TaskDecl task Ident ';' $B1) (InitialConstruct initial $B1) endmodule)",
        },
        Case {
            tc: 4,
            name: "`endtask` missing before a net declaration",
            ver: V,
            src: "module m;\ntask t;\n  input a;\n  r = a;\nwire w;\nendmodule\n",
            diags: &["SY0002 error 4:9"],
            cst: "(ModuleDecl module Ident ';' (TaskDecl task Ident ';' (PortDecl input (Declarator Ident) ';') $BI) $W endmodule)",
        },
        Case {
            tc: 4,
            name: "`endgenerate` missing",
            ver: V,
            src: "module m;\ngenerate\n  wire v;\nendmodule\nmodule n;\nwire w;\nendmodule\n",
            diags: &["SY0002 error 3:10"],
            cst: "(ModuleDecl module Ident ';' (GenerateRegion generate $W) endmodule) (ModuleDecl module Ident ';' $W endmodule)",
        },
    ]);
}

/// `endtask`/`endfunction` の書き忘れの後の `assign` (M1-T6c で決めた規則。`stmt::at_continuous_only_assign`):
/// 駆動強度・遅延・複数の代入を持つ `assign` は連続代入 (§10.3) にしかならないので、本体の文として読まずに
/// 止まる。普通の `assign a = b;` は手続き的連続代入 (§10.6.1) として本体の文に読む (行頭でも)。
#[test]
fn recovery_missing_endtask_before_assign() {
    check(&[
        Case {
            tc: 4,
            name: "`endtask` missing before `assign #1`",
            ver: V,
            src: "module m;\ntask t;\n  a = 1;\nassign #1 w = a;\nendmodule\n",
            diags: &["SY0002 error 3:9"],
            cst: "(ModuleDecl module Ident ';' (TaskDecl task Ident ';' $B1) (ContinuousAssign assign (Delay '#' $N) (NetAssign $I '=' $I) ';') endmodule)",
        },
        Case {
            tc: 4,
            name: "`endfunction` missing before `assign (strong0, weak1)`",
            ver: V,
            src: "module m;\nfunction f;\n  input a;\n  f = a;\nassign (strong0, weak1) w = a;\nendmodule\n",
            diags: &["SY0002 error 4:9"],
            cst: "(ModuleDecl module Ident ';' (FunctionDecl function Ident ';' (PortDecl input (Declarator Ident) ';') $BI) (ContinuousAssign assign (DriveStrength '(' strong0 ',' weak1 ')') (NetAssign $I '=' $I) ';') endmodule)",
        },
        Case {
            tc: 4,
            name: "`endtask` missing before `assign a = b, c = d;`",
            ver: V,
            src: "module m;\ntask t;\n  a = 1;\nassign w = a, v = b;\nendmodule\n",
            diags: &["SY0002 error 3:9"],
            cst: "(ModuleDecl module Ident ';' (TaskDecl task Ident ';' $B1) (ContinuousAssign assign (NetAssign $I '=' $I) ',' (NetAssign $I '=' $I) ';') endmodule)",
        },
        Case {
            tc: 4,
            name: "`endtask` missing before a plain `assign` (read as a procedural assign)",
            ver: V,
            src: "module m;\ntask t;\n  a = 1;\nassign w = a;\nendmodule\n",
            diags: &["UN0001 error 4:1", "SY0002 error 4:14"],
            cst: "(ModuleDecl module Ident ';' (TaskDecl task Ident ';' $B1 (Unsupported (ProcAssignStmt assign (VariableAssign $I '=' $I) ';'))) endmodule)",
        },
        Case {
            tc: 0,
            name: "`end` missing before `assign #1`",
            ver: V,
            src: "module m;\ninitial begin\n  a = 1;\nassign #2 w = a;\nendmodule\n",
            diags: &["SY0002 error 3:9"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin $B1)) (ContinuousAssign assign (Delay '#' $N) (NetAssign $I '=' $I) ';') endmodule)",
        },
        Case {
            tc: 0,
            name: "procedural assign with an assignment pattern stays in the block",
            ver: SV,
            src: "module m;\ninitial begin assign a = '{1, 2}; b = 1; end\nwire w;\nendmodule\n",
            diags: &["UN0001 error 2:26"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin (ProcAssignStmt assign (VariableAssign $I '=' (Unsupported ''{' UnsizedDecimal ',' UnsizedDecimal '}')) ';') $B1 end)) $W endmodule)",
        },
        Case {
            tc: 0,
            name: "procedural assign with a concatenation stays in the task",
            ver: V,
            src: "module m;\ntask t;\n  assign {x, y} = a;\nendtask\nendmodule\n",
            diags: &[],
            cst: "(ModuleDecl module Ident ';' (TaskDecl task Ident ';' (ProcAssignStmt assign (VariableAssign (ConcatExpr '{' $I ',' $I '}') '=' $I) ';') endtask) endmodule)",
        },
    ]);
}

/// 誤ったキーワード (別の構文の終わり、キーワードを識別子に)。
#[test]
fn recovery_wrong_keywords() {
    check(&[
        Case {
            tc: 4,
            name: "`case` closed by `end`",
            ver: V,
            src: "module m;\ninitial\n  case (s)\n    1: a = 1;\n  end\nwire w;\nendmodule\n",
            diags: &["SY0002 error 4:14"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (CaseStmt case '(' $I ')' (CaseItem $N ':' $B1))) (Error end) $W endmodule)",
        },
        Case {
            tc: 4,
            name: "`task` closed by `endfunction`",
            ver: V,
            src: "module m;\ntask t;\n  a = 1;\nendfunction\nwire w;\nendmodule\n",
            diags: &["SY0002 error 3:9"],
            cst: "(ModuleDecl module Ident ';' (TaskDecl task Ident ';' $B1) (Error endfunction) $W endmodule)",
        },
        Case {
            tc: 8,
            name: "keyword `module` as a variable name",
            ver: V,
            src: "module m;\nreg module;\nwire w;\nendmodule\n",
            diags: &["SY0001 error 2:5"],
            cst: "(ModuleDecl module Ident ';' (VarDecl (DataType reg) (Declarator (Error module)) ';') $W endmodule)",
        },
        Case {
            tc: 8,
            name: "keyword `begin` as a port name",
            ver: V,
            src: "module m(input begin, output b);\nwire w;\nendmodule\n",
            diags: &["SY0001 error 1:16"],
            cst: "(ModuleDecl module Ident (PortList '(' (AnsiPort input (Error begin)) ',' (AnsiPort output Ident) ')') ';' $W endmodule)",
        },
        Case {
            tc: 15,
            name: "duplicate `else`",
            ver: V,
            src: "module m;\ninitial\n  if (a) x = 1;\n  else x = 2;\n  else x = 3;\nwire w;\nendmodule\n",
            diags: &["SY0001 error 5:3"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (IfStmt if '(' $I ')' $B1 else $B1)) (Error else Ident '=' UnsizedDecimal ';') $W endmodule)",
        },
        Case {
            tc: 0,
            name: "`begin` missing (second statement of `initial`)",
            ver: V,
            src: "module m;\ninitial\n  a = 1;\n  b = 2;\nend\nwire w;\nendmodule\n",
            diags: &["SY0001 error 4:3"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial $B1) (Error Ident '=' UnsizedDecimal ';') (Error end) $W endmodule)",
        },
    ]);
}

/// 括弧の不一致。
#[test]
fn recovery_mismatched_brackets() {
    check(&[
        Case {
            tc: 5,
            name: "unclosed `(` in an `if` condition",
            ver: V,
            src: "module m;\ninitial if (a b = 1;\nwire w;\nendmodule\n",
            diags: &["SY0001 error 2:15"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (IfStmt if '(' $I (Error Ident '=' UnsizedDecimal) (NullStmt ';'))) $W endmodule)",
        },
        Case {
            tc: 6,
            name: "extra `)`",
            ver: V,
            src: "module m;\ninitial a = (b + c));\nwire w;\nendmodule\n",
            diags: &["SY0001 error 2:20"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (BlockingAssignStmt $I '=' (ParenExpr '(' (BinaryExpr $I '+' $I) ')') (Error ')' ';'))) $W endmodule)",
        },
        Case {
            tc: 6,
            name: "extra `)` as a module item",
            ver: V,
            src: "module m;\n) ;\nwire w;\nendmodule\n",
            diags: &["SY0001 error 2:1"],
            cst: "(ModuleDecl module Ident ';' (Error ')' ';') $W endmodule)",
        },
        Case {
            tc: 0,
            name: "port list `)` missing before `;`",
            ver: V,
            src: "module m(input a, output b;\nwire w;\nendmodule\n",
            diags: &["SY0002 error 1:27"],
            cst: "(ModuleDecl module Ident (PortList '(' (AnsiPort input Ident) ',' (AnsiPort output Ident)) ';' $W endmodule)",
        },
        Case {
            tc: 0,
            name: "`,` missing between ANSI ports",
            ver: V,
            src: "module m(input a output b);\nwire w;\nendmodule\n",
            diags: &["SY0001 error 1:18"],
            cst: "(ModuleDecl module Ident (PortList '(' (AnsiPort input Ident) (AnsiPort output Ident) ')') ';' $W endmodule)",
        },
        Case {
            tc: 0,
            name: "instance connection `)` missing before `;`",
            ver: V,
            src: "module m;\nfoo u (.a(x), .b(y);\nwire w;\nendmodule\n",
            diags: &["SY0002 error 2:20"],
            cst: "(ModuleDecl module Ident ';' (ModuleInstantiation Ident (HierInstance Ident '(' (NamedConnection '.' Ident '(' $I ')') ',' (NamedConnection '.' Ident '(' $I ')')) ';') $W endmodule)",
        },
        Case {
            tc: 5,
            name: "call `)` missing before the next module item",
            ver: V,
            src: "module m;\ninitial f(a\nwire w;\nendmodule\n",
            diags: &["SY0002 error 2:12"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (CallStmt (CallExpr $I (ArgList '(' $I)))) $W endmodule)",
        },
        Case {
            tc: 8,
            name: "keyword `begin` as a named connection",
            ver: V,
            src: "module m;\nfoo u (.begin(x), .b(y));\nfoo v (.a(x));\nendmodule\n",
            diags: &["SY0001 error 2:9"],
            cst: "(ModuleDecl module Ident ';' (ModuleInstantiation Ident (HierInstance Ident '(' (NamedConnection '.' (Error begin) '(' $I ')') ',' (NamedConnection '.' Ident '(' $I ')') ')') ';') (ModuleInstantiation Ident (HierInstance Ident '(' (NamedConnection '.' Ident '(' $I ')') ')') ';') endmodule)",
        },
        Case {
            tc: 13,
            name: "port declaration `]` missing",
            ver: V,
            src: "module m;\ninput [7:0 a;\nwire w;\nendmodule\n",
            diags: &["SY0002 error 2:11"],
            cst: "(ModuleDecl module Ident ';' (PortDecl input (DataType (Range '[' $N ':' $N)) (Declarator Ident) ';') $W endmodule)",
        },
        Case {
            tc: 14,
            name: "instance connection `,` missing",
            ver: V,
            src: "module m;\nfoo u (.a(x) .b(y));\nwire w;\nendmodule\n",
            diags: &["SY0001 error 2:14"],
            cst: "(ModuleDecl module Ident ';' (ModuleInstantiation Ident (HierInstance Ident '(' (NamedConnection '.' Ident '(' $I ')') (NamedConnection '.' Ident '(' $I ')') ')') ';') $W endmodule)",
        },
    ]);
}

/// 不正なトークン・被演算子の欠落・項目の位置の誤り。
#[test]
fn recovery_bad_tokens_and_positions() {
    check(&[
        Case {
            tc: 7,
            name: "invalid token in an expression",
            ver: V,
            src: "module m;\ninitial a = b @@ c;\nwire w;\nendmodule\n",
            diags: &["SY0001 error 2:15"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (BlockingAssignStmt $I '=' $I (Error '@@' Ident ';'))) $W endmodule)",
        },
        Case {
            tc: 11,
            name: "operand missing after an operator",
            ver: V,
            src: "module m;\ninitial a = b + ;\nwire w;\nendmodule\n",
            diags: &["SY0001 error 2:17"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (BlockingAssignStmt $I '=' (BinaryExpr $I '+') ';')) $W endmodule)",
        },
        Case {
            tc: 12,
            name: "`:` missing after a case item label",
            ver: V,
            src: "module m;\ninitial\n  case (s)\n    1 a = 1;\n    2: a = 2;\n  endcase\nwire w;\nendmodule\n",
            diags: &["SY0001 error 4:7"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (CaseStmt case '(' $I ')' (CaseItem $N $B1) (CaseItem $N ':' $B1) endcase)) $W endmodule)",
        },
        Case {
            tc: 16,
            name: "statement outside a module",
            ver: V,
            src: "a = 1;\nmodule m;\nwire w;\nendmodule\n",
            diags: &["SY0001 error 1:1"],
            cst: "(Error Ident '=' UnsizedDecimal ';') (ModuleDecl module Ident ';' $W endmodule)",
        },
        Case {
            tc: 0,
            name: "statement in a module body",
            ver: V,
            src: "module m;\n  x = 1;\n  wire w;\nendmodule\n",
            diags: &["SY0001 error 2:3"],
            cst: "(ModuleDecl module Ident ';' (Error Ident '=' UnsizedDecimal ';') $W endmodule)",
        },
        Case {
            tc: 19,
            name: "three errors without a good token in between (one diagnostic)",
            ver: V,
            src: "module m;\ninitial a = ) ] };\nwire w;\nendmodule\n",
            diags: &["SY0001 error 2:13"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (BlockingAssignStmt $I '=' (Error ')' ']' '}') ';')) $W endmodule)",
        },
        Case {
            tc: 19,
            name: "three errors on separate statements (three diagnostics)",
            ver: V,
            src: "module m;\ninitial begin\n  a = ;\n  b = ) ;\n  c = ] ;\n  d = 1;\nend\nendmodule\n",
            diags: &["SY0001 error 3:7", "SY0001 error 4:7", "SY0001 error 5:7"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin (BlockingAssignStmt $I '=' ';') (BlockingAssignStmt $I '=' (Error ')') ';') (BlockingAssignStmt $I '=' (Error ']') ';') $B1 end)) endmodule)",
        },
    ]);
}

/// ファイルが途中で終わる。
#[test]
fn recovery_truncated_file() {
    check(&[
        Case {
            tc: 9,
            name: "file ends in an expression",
            ver: V,
            src: "module m;\nassign a = b +",
            diags: &["SY0001 error 2:15"],
            cst: "(ModuleDecl module Ident ';' (ContinuousAssign assign (NetAssign $I '=' (BinaryExpr $I '+'))))",
        },
        Case {
            tc: 10,
            name: "file ends in a port list",
            ver: V,
            src: "module m(input a,",
            diags: &["SY0001 error 1:18"],
            cst: "(ModuleDecl module Ident (PortList '(' (AnsiPort input Ident) ',' (AnsiPort)))",
        },
        Case {
            tc: 10,
            name: "file ends in an instance",
            ver: V,
            src: "module m;\nfoo u (.a(x",
            diags: &["SY0002 error 2:12"],
            cst: "(ModuleDecl module Ident ';' (ModuleInstantiation Ident (HierInstance Ident '(' (NamedConnection '.' Ident '(' $I))))",
        },
    ]);
}

/// 字句の誤り (`LX`) の後の回復。
#[test]
fn recovery_after_lexer_errors() {
    check(&[
        Case {
            tc: 17,
            name: "unterminated block comment",
            ver: V,
            src: "module m;\n/* never closed\nwire w;\nendmodule\n",
            diags: &["LX0001 error 2:1", "SY0002 error 1:10"],
            cst: "(ModuleDecl module Ident ';')",
        },
        Case {
            tc: 17,
            name: "unterminated string",
            ver: V,
            src: "module m;\ninitial $display(\"abc);\nwire w;\nendmodule\nmodule n;\nwire w;\nendmodule\n",
            diags: &["LX0002 error 2:18", "SY0002 error 2:24"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (CallStmt (SystemCallExpr SystemIdent (ArgList '(' (LiteralExpr StringLit))))) $W endmodule) (ModuleDecl module Ident ';' $W endmodule)",
        },
    ]);
}

/// SystemVerilog の構文の混在 (`UN0001` で回復し、後続の Verilog を正しく読む)。
#[test]
fn recovery_mixed_systemverilog() {
    check(&[
        Case {
            tc: 18,
            name: "`always_ff` then Verilog `always` (SystemVerilog keywords)",
            ver: SV,
            src: "module m;\nalways_ff @(posedge c) q <= d;\nalways @(posedge c) r <= d;\nendmodule\n",
            diags: &["UN0001 error 2:1"],
            cst: "(ModuleDecl module Ident ';' (Unsupported always_ff '@' '(' posedge Ident ')' Ident '<=' Ident ';') (AlwaysConstruct always (TimingControlStmt $E (NonblockingAssignStmt $I '<=' $I ';'))) endmodule)",
        },
        Case {
            tc: 18,
            name: "`always_ff` in a Verilog file (an identifier there)",
            ver: V,
            src: "module m;\nalways_ff @(posedge c) q <= d;\nalways @(posedge c) r <= d;\nendmodule\n",
            diags: &["SY0001 error 2:1"],
            cst: "(ModuleDecl module Ident ';' (Error Ident '@' '(' posedge Ident ')' Ident '<=' Ident ';') (AlwaysConstruct always (TimingControlStmt $E (NonblockingAssignStmt $I '<=' $I ';'))) endmodule)",
        },
        Case {
            tc: 0,
            name: "`logic [3:0] x;` in a Verilog file",
            ver: V,
            src: "module m;\nlogic [3:0] x;\nwire w;\nendmodule\n",
            diags: &["UN0001 error 2:1"],
            cst: "(ModuleDecl module Ident ';' (Unsupported Ident '[' UnsizedDecimal ':' UnsizedDecimal ']' Ident ';') $W endmodule)",
        },
        Case {
            tc: 0,
            name: "`logic` declaration (SystemVerilog keywords)",
            ver: SV,
            src: "module m;\nlogic [3:0] x;\nwire w;\nendmodule\n",
            diags: &["UN0001 error 2:1"],
            cst: "(ModuleDecl module Ident ';' (VarDecl (DataType (Unsupported logic) (Range '[' $N ':' $N ']')) (Declarator Ident) ';') $W endmodule)",
        },
        Case {
            tc: 0,
            name: "SystemVerilog operators in statements",
            ver: SV,
            src: "module m;\ninitial begin\n  i++;\n  x += 2;\n  y = 1;\nend\nendmodule\n",
            diags: &["UN0001 error 3:4", "UN0001 error 4:5"],
            cst: "(ModuleDecl module Ident ';' (InitialConstruct initial (SeqBlock begin (Unsupported (Unsupported $I '++') ';') (Unsupported $I '+=' $N ';') $B1 end)) endmodule)",
        },
        Case {
            tc: 0,
            name: "SystemVerilog function (`int`, `return`)",
            ver: SV,
            src: "module m;\nfunction int f(input int a);\n  return a + 1;\nendfunction\nwire w;\nendmodule\n",
            diags: &["UN0001 error 2:10", "UN0001 error 2:22", "UN0001 error 3:3"],
            cst: "(ModuleDecl module Ident ';' (FunctionDecl function (DataType (Unsupported int)) Ident (TfPortList '(' (TfPortItem input (DataType (Unsupported int)) Ident) ')') ';' (Unsupported return Ident '+' UnsizedDecimal ';') endfunction) $W endmodule)",
        },
        Case {
            tc: 0,
            name: "`typedef` in a module",
            ver: SV,
            src: "module m;\ntypedef enum {A, B} e_t;\nwire w;\nendmodule\n",
            diags: &["UN0001 error 2:1"],
            cst: "(ModuleDecl module Ident ';' (Unsupported typedef enum '{' Ident ',' Ident '}' Ident ';') $W endmodule)",
        },
        Case {
            tc: 0,
            name: "SystemVerilog `package` before a module",
            ver: SV,
            src: "package p;\n  int x;\nendpackage\nmodule m;\nwire w;\nendmodule\n",
            diags: &["UN0001 error 1:1"],
            cst: "(Unsupported package Ident ';' int Ident ';' endpackage) (ModuleDecl module Ident ';' $W endmodule)",
        },
    ]);
}

// ------------------------------------------------------------------------------------------------
// 件数の上限 (回復 4、TC28-20 / TC29 (a))
// ------------------------------------------------------------------------------------------------

/// 1 ファイルに構文エラー 150 個 (誤りの間に正しい項目を挟む): SY 100 件 + 打ち切りの SY0005 1 件。
/// panic せずロスレス。
#[test]
fn error_limit_in_module() {
    let mut src = String::from("module m;\n");
    for _ in 0..150 {
        src.push_str("  x = 1;\n  wire w;\n");
    }
    src.push_str("endmodule\n");
    let out = run(&src, V);
    assert_eq!(out.diags.len(), 101, "{:?}", out.diags);
    assert!(
        out.diags[..100]
            .iter()
            .all(|d| d.starts_with("SY0001 error"))
    );
    // 101 個目の誤り (行 2 + 2 * 100) の位置で打ち切る。
    assert_eq!(out.diags[100], "SY0005 error 202:3");
}

/// 正しい項目を挟まずに続く誤りは、回復 3 (正常な消費があるまで新しい構文エラーを出さない) により
/// 1 件にまとまる (モジュール直下の文が 150 個続いても診断は 1 件)。
#[test]
fn consecutive_bad_items_report_once() {
    let mut src = String::from("module m;\n");
    for _ in 0..150 {
        src.push_str("  x = 1;\n");
    }
    src.push_str("  wire w;\nendmodule\n");
    let out = run(&src, V);
    assert_eq!(out.diags, ["SY0001 error 2:3"]);
    assert!(out.cst.ends_with(&expand("$W endmodule)")), "{}", out.cst);
}
