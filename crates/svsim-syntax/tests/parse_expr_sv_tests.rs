//! sv-tests の chapter-11 (式) を、M1-T5 の式・宣言のパーサで読む確認 (M1-T5、plan §13.3 T5)。
//!
//! sv-tests はリポジトリに取り込まない (CLAUDE.md §3)。環境変数 `SVSIM_SV_TESTS_DIR` に
//! sv-tests の `tests` ディレクトリを渡したときだけ動く `#[ignore]` のテスト:
//!
//! ```text
//! SVSIM_SV_TESTS_DIR=/path/to/sv-tests/tests cargo test -p svsim-syntax \
//!     --test parse_expr_sv_tests -- --ignored --nocapture
//! ```
//!
//! プリプロセッサとモジュール・文のパーサ (M1-T3/T6a/T6b) はまだ無いので、指令・マクロを含まない
//! ファイルだけを字句解析して、テストの中の小さなモジュール・文の文法 (`mini`) から
//! `parser::{expr, types, attr}` を呼ぶ。`mini` は確認用の近似で、本物の文法ではない。

mod common;

use common::*;
use svsim_syntax::keywords::Keyword as K;
use svsim_syntax::parser::{ParseOptions, Parser, attr, expr, types};
use svsim_syntax::syntax_kind::SyntaxKind;
use svsim_syntax::token::{Punct as P, TokenKind};

mod mini {
    use super::*;

    pub fn file(p: &mut Parser<'_>) {
        while !p.at_eof() {
            if p.at_kw(K::Module) {
                module(p);
            } else {
                p.err_and_bump("mini: expected `module`");
            }
        }
    }

    fn module(p: &mut Parser<'_>) {
        let m = p.start();
        p.bump();
        p.expect_ident();
        types::param_port_list(p);
        if p.at_punct(P::LParen) {
            p.skip_balanced();
        }
        p.expect_punct(P::Semi);
        while !p.at_eof() && !p.at_kw(K::Endmodule) {
            let before = p.token_pos();
            item(p);
            if p.token_pos() == before {
                p.err_and_bump("mini: no progress");
            }
        }
        p.expect_kw(K::Endmodule);
        m.complete(p, SyntaxKind::ModuleDecl);
    }

    fn item(p: &mut Parser<'_>) {
        let m = p.start();
        attr::attributes(p);
        if types::at_decl_start(p) {
            types::decl(p, m);
        } else if p.at_kw(K::Initial) || p.at_kw(K::Always) {
            p.bump();
            stmt(p);
            m.complete(p, SyntaxKind::InitialConstruct);
        } else if p.at_kw(K::Assign) {
            p.bump();
            expr::delay(p);
            loop {
                let a = p.start();
                let _ = expr::lvalue(p);
                p.expect_punct(P::Eq);
                let _ = expr::expr(p);
                a.complete(p, SyntaxKind::NetAssign);
                if !p.eat_punct(P::Comma) {
                    break;
                }
            }
            p.expect_punct(P::Semi);
            m.complete(p, SyntaxKind::ContinuousAssign);
        } else if p.at_kw(K::Function) || p.at_kw(K::Task) {
            let end = if p.at_kw(K::Function) {
                K::Endfunction
            } else {
                K::Endtask
            };
            while !p.at_eof() && !p.at_kw(end) {
                p.bump();
            }
            p.bump();
            m.complete(p, SyntaxKind::FunctionDecl);
        } else {
            m.abandon(p);
            p.unsupported(
                "mini: module item",
                "-",
                svsim_syntax::parser::sync::ITEM_START,
                svsim_syntax::parser::sync::SEMI,
            );
        }
    }

    fn stmt(p: &mut Parser<'_>) {
        let m = p.start();
        attr::attributes(p);
        let k = p.current();
        match k {
            TokenKind::Kw(K::Begin) | TokenKind::Kw(K::Fork) => {
                let end = if k == TokenKind::Kw(K::Begin) {
                    K::End
                } else {
                    K::Join
                };
                p.bump();
                if p.eat_punct(P::Colon) {
                    p.expect_ident();
                }
                while !p.at_eof() && !p.at_kw(end) && !p.at_kw(K::Endmodule) {
                    let before = p.token_pos();
                    if types::at_decl_start(p) {
                        let d = p.start();
                        types::decl(p, d);
                    } else {
                        stmt(p);
                    }
                    if p.token_pos() == before {
                        p.err_and_bump("mini: no progress");
                    }
                }
                p.expect_kw(end);
                m.complete(p, SyntaxKind::SeqBlock);
            }
            TokenKind::Kw(K::If) => {
                p.bump();
                paren_expr(p);
                stmt(p);
                if p.eat_kw(K::Else) {
                    stmt(p);
                }
                m.complete(p, SyntaxKind::IfStmt);
            }
            TokenKind::Kw(K::While) | TokenKind::Kw(K::Repeat) | TokenKind::Kw(K::Wait) => {
                p.bump();
                paren_expr(p);
                stmt(p);
                m.complete(p, SyntaxKind::WhileStmt);
            }
            TokenKind::Kw(K::Forever) => {
                p.bump();
                stmt(p);
                m.complete(p, SyntaxKind::ForeverStmt);
            }
            TokenKind::Kw(K::For) => {
                p.bump();
                p.expect_punct(P::LParen);
                var_assign(p);
                p.expect_punct(P::Semi);
                let _ = expr::expr(p);
                p.expect_punct(P::Semi);
                var_assign(p);
                p.expect_punct(P::RParen);
                stmt(p);
                m.complete(p, SyntaxKind::ForStmt);
            }
            TokenKind::Kw(K::Case) | TokenKind::Kw(K::Casez) | TokenKind::Kw(K::Casex) => {
                p.bump();
                paren_expr(p);
                while !p.at_eof() && !p.at_kw(K::Endcase) {
                    let it = p.start();
                    if p.eat_kw(K::Default) {
                        p.eat_punct(P::Colon);
                    } else {
                        loop {
                            if expr::expr(p).is_none() {
                                p.bump();
                            }
                            if !p.eat_punct(P::Comma) {
                                break;
                            }
                        }
                        p.expect_punct(P::Colon);
                    }
                    stmt(p);
                    it.complete(p, SyntaxKind::CaseItem);
                }
                p.expect_kw(K::Endcase);
                m.complete(p, SyntaxKind::CaseStmt);
            }
            TokenKind::Punct(P::Hash) => {
                expr::delay(p);
                stmt(p);
                m.complete(p, SyntaxKind::TimingControlStmt);
            }
            TokenKind::Punct(P::At) => {
                p.bump();
                if p.at_punct(P::LParen) {
                    p.skip_balanced();
                } else if !p.eat_punct(P::Star) {
                    let _ = expr::lvalue(p);
                }
                stmt(p);
                m.complete(p, SyntaxKind::TimingControlStmt);
            }
            TokenKind::Punct(P::Semi) => {
                p.bump();
                m.complete(p, SyntaxKind::NullStmt);
            }
            TokenKind::Punct(P::MinusGt) => {
                p.bump();
                let _ = expr::expr(p);
                p.expect_punct(P::Semi);
                m.complete(p, SyntaxKind::EventTriggerStmt);
            }
            _ => {
                if expr::lvalue(p).is_none() {
                    p.skip_until(
                        svsim_syntax::parser::sync::BLOCK_END,
                        svsim_syntax::parser::sync::SEMI,
                    );
                    m.complete(p, SyntaxKind::Error);
                    return;
                }
                let kind = if p.eat_punct(P::Eq) {
                    SyntaxKind::BlockingAssignStmt
                } else if p.eat_punct(P::LtEq) {
                    SyntaxKind::NonblockingAssignStmt
                } else {
                    SyntaxKind::CallStmt
                };
                if kind != SyntaxKind::CallStmt {
                    expr::delay(p);
                    let _ = expr::expr(p);
                }
                p.expect_punct(P::Semi);
                m.complete(p, kind);
            }
        }
    }

    fn var_assign(p: &mut Parser<'_>) {
        let m = p.start();
        let _ = expr::lvalue(p);
        p.expect_punct(P::Eq);
        let _ = expr::expr(p);
        m.complete(p, SyntaxKind::VariableAssign);
    }

    fn paren_expr(p: &mut Parser<'_>) {
        p.expect_punct(P::LParen);
        let _ = expr::expr(p);
        p.expect_punct(P::RParen);
    }
}

/// 字句解析 (LX 診断があっても続ける)。
fn lex_lenient(
    src: &str,
    ver: svsim_syntax::keywords::KeywordVersion,
) -> (
    svsim_common::source::SourceMap,
    svsim_common::source::FileId,
    svsim_syntax::token::TokenStream,
) {
    let mut sm = svsim_common::source::SourceMap::new();
    let f = sm.add_file(
        svsim_common::source::FileOrigin::Virtual {
            name: "t.sv".into(),
        },
        src.as_bytes().to_vec(),
    );
    let mut d = svsim_common::diag::DiagSink::new();
    let ts = svsim_syntax::lexer::lex_file(src.as_bytes(), f, Some(ver), &mut d);
    (sm, f, ts)
}

#[test]
#[ignore = "needs SVSIM_SV_TESTS_DIR (sv-tests checkout)"]
fn sv_tests_chapter_11() {
    let Ok(dir) = std::env::var("SVSIM_SV_TESTS_DIR") else {
        eprintln!("SVSIM_SV_TESTS_DIR is not set; skipped");
        return;
    };
    // `SVSIM_SV_TESTS_ALL` があれば全章 (panic とロスレスの確認用)。
    let all = std::env::var_os("SVSIM_SV_TESTS_ALL").is_some();
    let root = std::path::Path::new(&dir);
    let mut files: Vec<_> = Vec::new();
    let mut dirs = if all {
        vec![root.to_path_buf()]
    } else {
        vec![root.join("chapter-11")]
    };
    while let Some(d) = dirs.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "sv" || x == "v") {
                files.push(path);
            }
        }
    }
    files.sort();
    let (mut clean, mut un_only, mut sy, mut skipped) = (0, 0, 0, 0);
    for path in &files {
        let Ok(src) = std::fs::read_to_string(path) else {
            skipped += 1;
            continue;
        };
        let ver = if path.extension().is_some_and(|x| x == "sv") {
            SV
        } else {
            V
        };
        let (sm, f, ts) = lex_lenient(&src, ver);
        if ts
            .tokens()
            .iter()
            .any(|t| matches!(t.kind, TokenKind::Directive | TokenKind::MacroUsage))
        {
            skipped += 1;
            continue;
        }
        let out = parse_tokens(sm, f, &ts, &ParseOptions::default(), mini::file);
        out.assert_lossless(&src);
        let codes = out.codes();
        let name = path.file_name().unwrap().to_string_lossy();
        if codes.is_empty() {
            clean += 1;
            if !all {
                println!("ok      {name}");
            }
        } else if codes.iter().all(|c| c.starts_with("UN")) {
            un_only += 1;
            if !all {
                let msgs: Vec<_> = out.diags.iter().map(|d| d.message.as_str()).collect();
                println!("UN      {name}: {msgs:?}");
            }
        } else {
            sy += 1;
            let d = out
                .diags
                .iter()
                .find(|d| d.code.is_some_and(|c| c.0.starts_with("SY")));
            let msg = d.map_or(String::new(), |d| {
                let pos = d
                    .primary_span()
                    .map(|s| {
                        String::from_utf8_lossy(&src.as_bytes()[s.lo as usize..])
                            .chars()
                            .take(30)
                            .collect::<String>()
                    })
                    .unwrap_or_default();
                format!("{} at {pos:?}", d.message)
            });
            println!("SY      {name}: {codes:?} {msg}");
        }
    }
    println!(
        "{}: {} files, clean {clean}, UN only {un_only}, SY {sy}, skipped (directives) {skipped}",
        if all { "all" } else { "chapter-11" },
        files.len()
    );
}
