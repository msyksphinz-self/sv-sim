//! パーサの基盤 (parser/mod.rs) のテスト (plan.md §3.4, §3.5、M1-T4)。
//!
//! 本物の文法 (T5/T6) はまだ無いので、公開の [`Parser`] API の上に小さな文法 (`mini`) を組んで、
//! イベント方式の構築・期待と挿入・回復・連鎖の抑制・エラーの上限・燃料・入れ子の深さ (R-7)・
//! 式の木の深さ (N-5) を確かめる。`mini` は再帰の形 (文 → if/begin → 文、式 → Pratt → 単項 →
//! 後置 → 一次 → 括弧 → 式) を本物の再帰下降に似せてあり、`max_nesting` の既定値を決める
//! 2 MiB のスレッドのテストにも使う。

use svsim_common::diag::{DiagSink, Diagnostic};
use svsim_common::source::{FileId, FileOrigin, SourceMap};
use svsim_syntax::cst::SyntaxTree;
use svsim_syntax::keywords::{Keyword, KeywordVersion};
use svsim_syntax::lexer::lex_file;
use svsim_syntax::parser::{
    self, CompletedExpr, ParseOptions, Parser, PreprocessedTokens, TokenSet, parse_with, sync,
};
use svsim_syntax::syntax_kind::SyntaxKind;
use svsim_syntax::token::{Punct, TokenKind, TokenStream};

// ------------------------------------------------------------------------------------------------
// 小さな文法
// ------------------------------------------------------------------------------------------------

mod mini {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// スタックの使用量の計測用: 見た中で最も低いスタックの番地。
    pub static LOW_WATER: AtomicUsize = AtomicUsize::new(usize::MAX);

    #[inline(always)]
    fn probe() {
        let x = 0u8;
        let addr = std::ptr::addr_of!(x) as usize;
        LOW_WATER.fetch_min(addr, Ordering::Relaxed);
    }

    const STMT_STOP: TokenSet = sync::STMT_START.union(sync::BLOCK_END);

    /// file := { stmt }
    pub fn file(p: &mut Parser<'_>) {
        while !p.at_eof() {
            if p.at_set(sync::BLOCK_END) {
                p.err_and_bump("unexpected block end");
                continue;
            }
            stmt(p);
        }
    }

    /// stmt := begin-block | if | ';' | 'always_ff' (UN) | lvalue '=' expr ';'
    pub fn stmt(p: &mut Parser<'_>) {
        probe();
        if p.at_kw(Keyword::Begin) {
            let _ = p.nested(block);
        } else if p.at_kw(Keyword::If) {
            let _ = p.nested(if_stmt);
        } else if p.at_punct(Punct::Semi) {
            let m = p.start();
            p.bump();
            m.complete(p, SyntaxKind::NullStmt);
        } else if p.at_kw(Keyword::AlwaysFf) {
            p.unsupported("`always_ff`", "M3", STMT_STOP, sync::SEMI);
        } else if p.at_ident() {
            let m = p.start();
            let _ = postfix(p);
            p.expect_punct(Punct::Eq);
            if expr(p).is_none() {
                p.skip_until(STMT_STOP, sync::SEMI);
                m.complete(p, SyntaxKind::BlockingAssignStmt);
                return;
            }
            p.expect_punct(Punct::Semi);
            m.complete(p, SyntaxKind::BlockingAssignStmt);
        } else {
            let before = p.token_pos();
            p.err_recover("expected a statement", STMT_STOP, sync::SEMI);
            if p.token_pos() == before && !p.at_eof() && !p.at_set(sync::BLOCK_END) {
                p.err_and_bump("expected a statement");
            }
        }
    }

    fn block(p: &mut Parser<'_>) {
        let m = p.start();
        p.bump(); // begin
        while !p.at_eof() && !p.at_kw(Keyword::End) {
            stmt(p);
        }
        p.expect_kw(Keyword::End);
        m.complete(p, SyntaxKind::SeqBlock);
    }

    fn if_stmt(p: &mut Parser<'_>) {
        let m = p.start();
        p.bump(); // if
        p.expect_punct(Punct::LParen);
        let _ = expr(p);
        p.expect_punct(Punct::RParen);
        stmt(p);
        if p.eat_kw(Keyword::Else) {
            stmt(p);
        }
        m.complete(p, SyntaxKind::IfStmt);
    }

    pub fn expr(p: &mut Parser<'_>) -> Option<CompletedExpr> {
        expr_bp(p, 0)
    }

    fn infix_bp(k: TokenKind) -> Option<u8> {
        match k {
            TokenKind::Punct(Punct::Plus | Punct::Minus) => Some(1),
            TokenKind::Punct(Punct::Star) => Some(2),
            _ => None,
        }
    }

    fn expr_bp(p: &mut Parser<'_>, min: u8) -> Option<CompletedExpr> {
        let mut lhs = unary(p)?;
        while let Some(bp) = infix_bp(p.current()) {
            if bp < min {
                break;
            }
            let m = lhs.precede(p);
            p.bump();
            let rhs = expr_bp(p, bp + 1);
            let d = lhs.depth.max(rhs.map_or(0, |r| r.depth));
            lhs = p.complete_expr(m, SyntaxKind::BinaryExpr, d);
        }
        Some(lhs)
    }

    fn unary(p: &mut Parser<'_>) -> Option<CompletedExpr> {
        if p.at_punct(Punct::Minus) {
            let m = p.start();
            p.bump();
            let e = unary(p);
            return Some(p.complete_expr(m, SyntaxKind::UnaryExpr, e.map_or(0, |e| e.depth)));
        }
        postfix(p)
    }

    fn postfix(p: &mut Parser<'_>) -> Option<CompletedExpr> {
        let mut e = primary(p)?;
        while p.at_punct(Punct::LBracket) {
            let m = e.precede(p);
            p.bump();
            let i = expr(p);
            p.expect_punct(Punct::RBracket);
            e = p.complete_expr(
                m,
                SyntaxKind::IndexExpr,
                e.depth.max(i.map_or(0, |i| i.depth)),
            );
        }
        Some(e)
    }

    fn primary(p: &mut Parser<'_>) -> Option<CompletedExpr> {
        probe();
        match p.current() {
            TokenKind::Ident | TokenKind::EscapedIdent => {
                let m = p.start();
                p.bump();
                Some(p.complete_expr(m, SyntaxKind::NameExpr, 0))
            }
            TokenKind::UnsizedDecimal => {
                let m = p.start();
                p.bump();
                Some(p.complete_expr(m, SyntaxKind::LiteralExpr, 0))
            }
            TokenKind::Punct(Punct::LParen) => match p.nested(paren) {
                Ok(e) => Some(e),
                Err(cm) => Some(CompletedExpr {
                    marker: cm,
                    depth: 1,
                }),
            },
            _ => {
                p.error("expected an expression");
                None
            }
        }
    }

    fn paren(p: &mut Parser<'_>) -> CompletedExpr {
        let m = p.start();
        p.bump();
        let e = expr(p);
        p.expect_punct(Punct::RParen);
        p.complete_expr(m, SyntaxKind::ParenExpr, e.map_or(0, |e| e.depth))
    }
}

// ------------------------------------------------------------------------------------------------
// 補助
// ------------------------------------------------------------------------------------------------

struct Parsed {
    sm: SourceMap,
    tree: SyntaxTree,
    diags: Vec<Diagnostic>,
}

impl Parsed {
    fn codes(&self) -> Vec<&'static str> {
        self.diags
            .iter()
            .map(|d| d.code.map_or("-", |c| c.0))
            .collect()
    }

    fn sexpr(&self) -> String {
        self.tree.to_sexpr(self.tree.root_id())
    }

    fn count(&self, kind: SyntaxKind) -> usize {
        self.tree
            .root()
            .descendants()
            .filter(|n| n.kind() == kind)
            .count()
    }
}

fn lex(src: &[u8]) -> (SourceMap, FileId, TokenStream) {
    let mut sm = SourceMap::new();
    let f = sm.add_file(FileOrigin::Virtual { name: "t.v".into() }, src.to_vec());
    let mut d = DiagSink::new();
    let ts = lex_file(src, f, Some(KeywordVersion::V1800_2023), &mut d);
    (sm, f, ts)
}

fn run_with(src: &[u8], opts: &ParseOptions, grammar: impl FnOnce(&mut Parser<'_>)) -> Parsed {
    let (sm, f, ts) = lex(src);
    let mut d = DiagSink::new();
    let tree = parse_with(
        PreprocessedTokens {
            file: f,
            tokens: &ts,
        },
        opts,
        &mut d,
        grammar,
    );
    // ロスレス (S-3): どの入力・どの打ち切りでも、根から元のバイト列に戻る。
    assert_eq!(tree.text_of(tree.root_id(), &sm), src, "lossless");
    assert_eq!(tree.tokens().len(), ts.len());
    assert_eq!(
        tree.root().last_token().map(|t| t.kind()),
        Some(TokenKind::Eof)
    );
    Parsed {
        sm,
        tree,
        diags: d.diagnostics().to_vec(),
    }
}

fn run(src: &str) -> Parsed {
    run_with(src.as_bytes(), &ParseOptions::default(), mini::file)
}

/// 2 MiB のスタックのスレッドで実行する (cargo test の既定と同じ大きさ。R-7)。
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("thread panicked")
}

// ------------------------------------------------------------------------------------------------
// 構築とロスレス
// ------------------------------------------------------------------------------------------------

#[test]
fn builds_tree_with_precede_and_trivia() {
    let p = run("// head\nx = a + b * (c - 1);\n/* tail */\n");
    assert!(p.diags.is_empty(), "{:?}", p.diags);
    assert_eq!(
        p.sexpr(),
        "(SourceText (BlockingAssignStmt (NameExpr Ident) '=' (BinaryExpr (NameExpr Ident) '+' \
         (BinaryExpr (NameExpr Ident) '*' (ParenExpr '(' (BinaryExpr (NameExpr Ident) '-' \
         (LiteralExpr UnsizedDecimal)) ')'))) ';') Eof)"
    );
    // 途中のノードの再構成と位置。
    let stmt = p.tree.root().child_nodes().next().unwrap();
    assert_eq!(stmt.text(&p.sm), b"// head\nx = a + b * (c - 1);");
    assert_eq!(p.sm.snippet(stmt.span().unwrap()), b"x = a + b * (c - 1);");
}

#[test]
fn dump_is_indented() {
    let p = run("begin x = 1; end");
    assert_eq!(
        p.tree.dump(p.tree.root_id(), None),
        "(SourceText\n\
         \x20 (SeqBlock begin\n\
         \x20   (BlockingAssignStmt\n\
         \x20     (NameExpr Ident)\n\
         \x20     '='\n\
         \x20     (LiteralExpr UnsizedDecimal)\n\
         \x20     ';')\n\
         \x20   end)\n\
         \x20 Eof)\n"
    );
}

#[test]
fn empty_file() {
    let p = run("");
    assert!(p.diags.is_empty());
    assert_eq!(p.sexpr(), "(SourceText Eof)");
    let p = run("  // only trivia\n");
    assert_eq!(p.sexpr(), "(SourceText Eof)");
}

// ------------------------------------------------------------------------------------------------
// 期待・回復 (plan.md §3.5 回復 1〜3)
// ------------------------------------------------------------------------------------------------

/// 回復 1: 閉じ記号 `;` が無ければ挿入したことにして続ける (fix-it 付きの SY0002)。
#[test]
fn missing_semicolon_is_inserted() {
    let src = "x = 1\ny = 2;";
    let p = run(src);
    assert_eq!(p.codes(), ["SY0002"]);
    let d = &p.diags[0];
    let fx = &d.fixits[0];
    assert_eq!(fx.replacement, ";");
    // 挿入位置は `1` の直後 (長さ 0)。
    assert_eq!((fx.span.lo, fx.span.hi), (5, 5));
    assert_eq!(d.primary_span().unwrap().lo, 5);
    // 後続の文は正しく読める。
    assert_eq!(p.count(SyntaxKind::BlockingAssignStmt), 2);
    assert_eq!(p.count(SyntaxKind::Error), 0);
}

/// 回復 2: 同期集合まで読み飛ばして `Error` ノードにし、後続を正しく読む。
#[test]
fn skip_to_sync_set() {
    let p = run("x = 1; ) ] ; y = 2;");
    assert_eq!(p.codes(), ["SY0001"]);
    assert_eq!(
        p.sexpr(),
        "(SourceText (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';') \
         (Error ')' ']' ';') (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';') Eof)"
    );
}

/// 回復 3: 回復の後、トークンを 1 つ正常に消費するまで新しい構文エラーを出さない。
#[test]
fn cascading_errors_are_suppressed() {
    // `)` で SY0001、読み飛ばしの `;` は正常な消費ではないので、続く `]` は報告しない。
    let p = run(") ; ] ; x = 1; ] ;");
    assert_eq!(p.codes(), ["SY0001", "SY0001"]);
    // 2 件目は `x = 1;` を正常に読んだ後の `]`。
    assert_eq!(p.diags[1].primary_span().unwrap().lo, 15);
}

/// 期待したキーワードの閉じ記号 (`end`) の欠落も挿入扱い。
#[test]
fn missing_end_is_inserted() {
    let p = run("begin x = 1;");
    assert_eq!(p.codes(), ["SY0002"]);
    assert_eq!(p.diags[0].fixits[0].replacement, "end");
    assert_eq!(p.count(SyntaxKind::SeqBlock), 1);
}

/// 未対応の構文は UN0001 と `Unsupported` ノード。後続は正しく読む。
#[test]
fn unsupported_construct() {
    let p = run("always_ff x <= y; z = 1;");
    assert_eq!(p.codes(), ["UN0001"]);
    assert_eq!(
        p.sexpr(),
        "(SourceText (Unsupported always_ff Ident '<=' Ident ';') \
         (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';') Eof)"
    );
    assert!(p.tree.root().has_error());
}

/// 文法が読み残したトークンは `Error` にまとめて SY0001 (Eof は根の最後の子のまま)。
#[test]
fn leftover_tokens_are_attached() {
    let p = run_with(b"a b c", &ParseOptions::default(), |_p| {});
    assert_eq!(p.codes(), ["SY0001"]);
    assert_eq!(p.sexpr(), "(SourceText (Error Ident Ident Ident) Eof)");
}

// ------------------------------------------------------------------------------------------------
// 上限 (エラー数・燃料)
// ------------------------------------------------------------------------------------------------

/// plan.md §3.5 回復 4、test-plan TC29 (a): 150 個の誤り → SY 100 件 + 打ち切り SY0005 1 件。
#[test]
fn error_limit_per_file() {
    let src = "@ ; x = 1 ;\n".repeat(150);
    let p = run(&src);
    let codes = p.codes();
    assert_eq!(codes.len(), 101);
    assert!(codes[..100].iter().all(|c| *c == "SY0001"));
    assert_eq!(codes[100], "SY0005");
    // 打ち切りの後の残りは Error ノードにまとめて木に残る (run_with でロスレスを検査済み)。
    let last = p.tree.root().child_nodes().last().unwrap();
    assert_eq!(last.kind(), SyntaxKind::Error);
}

/// ちょうど上限の件数なら打ち切らない。
#[test]
fn error_limit_exactly() {
    let opts = ParseOptions {
        max_errors_per_file: 3,
        ..ParseOptions::default()
    };
    let p = run_with(b"@; x=1; @; x=1; @; x=1;", &opts, mini::file);
    assert_eq!(p.codes(), ["SY0001"; 3]);
    let p = run_with(b"@; x=1; @; x=1; @; x=1; @; x=1;", &opts, mini::file);
    assert_eq!(p.codes(), ["SY0001", "SY0001", "SY0001", "SY0005"]);
}

/// 燃料切れ: SY0006 を 1 件出して打ち切り、残りは Error ノード。panic しない。
#[test]
fn fuel_exhaustion() {
    let src = "x = a + b;\n".repeat(1000);
    let opts = ParseOptions {
        fuel: 500,
        ..ParseOptions::default()
    };
    let p = run_with(src.as_bytes(), &opts, mini::file);
    assert_eq!(p.codes(), ["SY0006"]);
    let last = p.tree.root().child_nodes().last().unwrap();
    assert_eq!(last.kind(), SyntaxKind::Error);
    // 既定の燃料なら通る。
    let p = run(&src);
    assert!(p.diags.is_empty());
}

/// 進まないループ (文法の不具合) も打ち切る (SY0006)。
#[test]
fn stall_detection() {
    let p = run_with(b"x y z", &ParseOptions::default(), |p| {
        while !p.at_eof() {
            let _ = p.at_punct(Punct::Semi);
        }
    });
    assert_eq!(p.codes(), ["SY0006"]);
    assert_eq!(p.sexpr(), "(SourceText (Error Ident Ident Ident) Eof)");
}

// ------------------------------------------------------------------------------------------------
// 式の木の深さ (N-5)
// ------------------------------------------------------------------------------------------------

fn chain(n: usize) -> String {
    let mut s = String::from("x = a");
    for _ in 1..n {
        s.push_str(" + a");
    }
    s.push_str(";\n");
    s
}

/// 左結合の連鎖 `a+a+…+a` (n 項) の木の深さは n。上限ちょうどは通り、+1 で SY0004 が 1 件。
#[test]
fn expr_depth_limit() {
    let max = ParseOptions::DEFAULT_MAX_EXPR_DEPTH as usize;
    let p = on_small_stack(move || run(&chain(max)).codes());
    assert!(p.is_empty(), "{p:?}");
    let p = on_small_stack(move || {
        let p = run(&chain(max + 1));
        (
            p.codes(),
            p.count(SyntaxKind::Error),
            p.count(SyntaxKind::BinaryExpr),
        )
    });
    assert_eq!(p.0, ["SY0004"]);
    // 最も外側の 2 項演算 (深さ max+1) だけが Error になる。
    assert_eq!(p.1, 1);
    assert_eq!(p.2, max - 1);
}

/// 10 万項の連鎖でも診断は 1 件で、正常に終わる (S-7、TC33)。超えた後の外側も Error。
#[test]
fn expr_depth_huge_chain() {
    let max = ParseOptions::DEFAULT_MAX_EXPR_DEPTH as usize;
    let (codes, errors) = on_small_stack(move || {
        let p = run(&chain(100_000));
        (p.codes(), p.count(SyntaxKind::Error))
    });
    assert_eq!(codes, ["SY0004"]);
    assert_eq!(errors, 100_000 - max);
}

/// 深さは括弧も数える (葉 1、括弧 1 段 +1)。
#[test]
fn expr_depth_counts_parens() {
    let opts = ParseOptions {
        max_expr_depth: 4,
        ..ParseOptions::default()
    };
    // ((a)) + b: a=1, (a)=2, ((a))=3, + =4 → ちょうど。
    let p = run_with(b"x = ((a)) + b;", &opts, mini::file);
    assert!(p.diags.is_empty(), "{:?}", p.diags);
    let p = run_with(b"x = (((a))) + b;", &opts, mini::file);
    assert_eq!(p.codes(), ["SY0004"]);
}

// ------------------------------------------------------------------------------------------------
// 入れ子の深さ (R-7、S-7、TC32)
// ------------------------------------------------------------------------------------------------

fn parens(n: usize) -> String {
    format!("x = {}a{};\n", "(".repeat(n), ")".repeat(n))
}

fn begins(n: usize) -> String {
    format!("{}x = 1;{}\ny = 2;\n", "begin ".repeat(n), " end".repeat(n))
}

fn ifs(n: usize) -> String {
    format!("{}x = 1;\ny = 2;\n", "if (a) ".repeat(n))
}

fn nesting_codes(src: String) -> Vec<&'static str> {
    on_small_stack(move || run(&src).codes())
}

/// `max_nesting` ちょうどの入れ子 (括弧・begin・if) が 2 MiB のスレッドで診断なしに通る。
/// これで既定値 [`ParseOptions::DEFAULT_MAX_NESTING`] を決めた (R-7、plan.md §13.3 T4)。
#[test]
fn nesting_exactly_at_limit_on_2mib_stack() {
    let n = ParseOptions::DEFAULT_MAX_NESTING as usize;
    assert_eq!(nesting_codes(parens(n)), Vec::<&str>::new());
    assert_eq!(nesting_codes(begins(n)), Vec::<&str>::new());
    assert_eq!(nesting_codes(ifs(n)), Vec::<&str>::new());
}

/// `max_nesting + 1` 段は SY0003 が 1 件。
#[test]
fn nesting_one_over_limit() {
    let n = ParseOptions::DEFAULT_MAX_NESTING as usize + 1;
    assert_eq!(nesting_codes(parens(n)), ["SY0003"]);
    assert_eq!(nesting_codes(begins(n)), ["SY0003"]);
    assert_eq!(nesting_codes(ifs(n)), ["SY0003"]);
}

/// 10 万段の入れ子でも SY0003 が 1 件で正常に終わり、後続の文は正しく読める (S-7)。
#[test]
fn nesting_100k() {
    for src in [parens(100_000), begins(100_000), ifs(100_000)] {
        let (codes, last) = on_small_stack(move || {
            let p = run(&src);
            let last = p
                .tree
                .root()
                .child_nodes()
                .last()
                .map(|n| p.tree.to_sexpr(n.id()));
            (p.codes(), last)
        });
        assert_eq!(codes, ["SY0003"]);
        // 最後の文 (括弧は x = ...; 全体、begin/if は y = 2;) が Error でない。
        let last = last.unwrap();
        assert!(last.starts_with("(BlockingAssignStmt"), "{last}");
    }
}

/// 上限を超えた構文は閉じ記号まで `Error` になり、外側は正常に閉じる。
#[test]
fn too_deep_construct_becomes_error() {
    let opts = ParseOptions {
        max_nesting: 2,
        ..ParseOptions::default()
    };
    let p = run_with(b"x = (((a + b)));", &opts, mini::file);
    assert_eq!(p.codes(), ["SY0003"]);
    assert_eq!(
        p.sexpr(),
        "(SourceText (BlockingAssignStmt (NameExpr Ident) '=' (ParenExpr '(' (ParenExpr '(' \
         (Error '(' Ident '+' Ident ')') ')') ')') ';') Eof)"
    );
    let p = run_with(
        b"if (a) if (b) if (c) begin x = 1; end else y = 2; z = 3;",
        &opts,
        mini::file,
    );
    assert_eq!(p.codes(), ["SY0003"]);
    assert!(p.sexpr().ends_with(
        "(Error if '(' Ident ')' begin Ident '=' UnsizedDecimal ';' end else Ident '=' UnsizedDecimal ';'))) \
         (BlockingAssignStmt (NameExpr Ident) '=' (LiteralExpr UnsizedDecimal) ';') Eof)"
    ), "{}", p.sexpr());
}

/// スタックの使用量の計測 (既定値を決めるための記録用。`cargo test -- --ignored --nocapture`)。
#[test]
#[ignore]
fn measure_stack_per_level() {
    use std::sync::atomic::Ordering;
    for (name, make) in [
        ("parens", parens as fn(usize) -> String),
        ("begins", begins),
        ("ifs", ifs),
    ] {
        let n = 400;
        let per = on_small_stack(move || {
            let top = {
                let x = 0u8;
                std::ptr::addr_of!(x) as usize
            };
            mini::LOW_WATER.store(usize::MAX, Ordering::Relaxed);
            let p = run(&make(n));
            assert!(p.diags.is_empty());
            (top - mini::LOW_WATER.load(Ordering::Relaxed)) / n
        });
        println!("{name}: ~{per} bytes per nesting level");
    }
}

/// 診断コードの表 (codes.rs に移すまでの仮の表) の形。
#[test]
fn parser_codes_table() {
    assert!(parser::CODES.iter().any(|c| c.0 == "SY0003"));
    assert!(parser::CODES.iter().any(|c| c.0 == "UN0001"));
}
