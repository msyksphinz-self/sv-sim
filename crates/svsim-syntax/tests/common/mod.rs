//! parse_expr / parse_decl / parse_attr のテストの補助 (M1-T5)。
//!
//! プリプロセッサを通さず、字句解析の結果を `parser::parse_with` に渡して部分的な文法を試す。

#![allow(dead_code)]

use svsim_common::diag::{DiagSink, Diagnostic};
use svsim_common::source::{FileId, FileOrigin, SourceMap};
use svsim_syntax::ast::AstNode;
use svsim_syntax::ast::expr::Expr;
use svsim_syntax::cst::{NodeRef, SyntaxTree};
use svsim_syntax::keywords::KeywordVersion;
use svsim_syntax::lexer::lex_file;
use svsim_syntax::parser::{ParseOptions, Parser, PreprocessedTokens, parse_with};
use svsim_syntax::syntax_kind::SyntaxKind;
use svsim_syntax::token::TokenStream;

/// Verilog (1364-2005) のキーワード表。
pub const V: KeywordVersion = KeywordVersion::V1364_2005;
/// SystemVerilog (1800-2023) のキーワード表。
pub const SV: KeywordVersion = KeywordVersion::V1800_2023;

/// パースの結果。
pub struct Parsed {
    pub sm: SourceMap,
    pub file: FileId,
    pub tree: SyntaxTree,
    pub diags: Vec<Diagnostic>,
}

impl Parsed {
    /// 診断のコードの並び。
    pub fn codes(&self) -> Vec<&'static str> {
        self.diags
            .iter()
            .map(|d| d.code.map_or("-", |c| c.0))
            .collect()
    }

    /// 根の子ノード (最後の Eof を除く) の S 式を空白区切りで。
    pub fn items(&self) -> String {
        self.tree
            .root()
            .child_nodes()
            .map(|n| self.tree.to_sexpr(n.id()))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// 根の S 式。
    pub fn sexpr(&self) -> String {
        self.tree.to_sexpr(self.tree.root_id())
    }

    /// 最初の子ノード。
    pub fn first(&self) -> NodeRef<'_> {
        self.tree.root().child_nodes().next().expect("no node")
    }

    /// 木の全テキストが入力と一致すること (ロスレス)。
    pub fn assert_lossless(&self, src: &str) {
        assert_eq!(
            self.tree.text_of(self.tree.root_id(), &self.sm),
            src.as_bytes(),
            "lossless"
        );
    }

    /// ノードの綴り (トークンを空白なしで連結)。
    pub fn tok_text(&self, n: NodeRef<'_>) -> String {
        n.tokens()
            .map(|t| String::from_utf8_lossy(t.text(&self.sm)).into_owned())
            .collect::<Vec<_>>()
            .join("")
    }

    /// 式の木を括弧付きの文字列にする (優先順位のテスト用)。
    /// 2 項 `(l op r)`、単項 `(op x)`、条件 `(c ? t : e)`、それ以外は綴り。
    pub fn bracket(&self, n: NodeRef<'_>) -> String {
        match Expr::cast(n) {
            Some(Expr::Binary(b)) => format!(
                "({} {} {})",
                b.lhs().map_or("?".into(), |e| self.bracket(e.syntax())),
                b.op()
                    .map_or("?".into(), |t| String::from_utf8_lossy(t.text(&self.sm))
                        .into_owned()),
                b.rhs().map_or("?".into(), |e| self.bracket(e.syntax())),
            ),
            Some(Expr::Unary(u)) => format!(
                "({}{})",
                u.op()
                    .map_or("?".into(), |t| String::from_utf8_lossy(t.text(&self.sm))
                        .into_owned()),
                u.operand().map_or("?".into(), |e| self.bracket(e.syntax())),
            ),
            Some(Expr::Cond(c)) => format!(
                "({} ? {} : {})",
                c.cond().map_or("?".into(), |e| self.bracket(e.syntax())),
                c.then_expr()
                    .map_or("?".into(), |e| self.bracket(e.syntax())),
                c.else_expr()
                    .map_or("?".into(), |e| self.bracket(e.syntax())),
            ),
            _ => self.tok_text(n),
        }
    }
}

/// 字句解析する。
pub fn lex(src: &str, ver: KeywordVersion) -> (SourceMap, FileId, TokenStream) {
    let mut sm = SourceMap::new();
    let f = sm.add_file(
        FileOrigin::Virtual { name: "t.v".into() },
        src.as_bytes().to_vec(),
    );
    let mut d = DiagSink::new();
    let ts = lex_file(src.as_bytes(), f, Some(ver), &mut d);
    assert!(d.is_empty(), "lexer diagnostics for {src:?}");
    (sm, f, ts)
}

/// トークン列を `grammar` でパースする。
pub fn parse_tokens(
    sm: SourceMap,
    file: FileId,
    ts: &TokenStream,
    opts: &ParseOptions,
    grammar: impl FnOnce(&mut Parser<'_>),
) -> Parsed {
    let mut d = DiagSink::new();
    let tree = parse_with(
        PreprocessedTokens { file, tokens: ts },
        opts,
        &mut d,
        grammar,
    );
    Parsed {
        sm,
        file,
        tree,
        diags: d.diagnostics().to_vec(),
    }
}

/// `src` を `grammar` でパースする。
pub fn parse(
    src: &str,
    ver: KeywordVersion,
    opts: &ParseOptions,
    grammar: impl FnOnce(&mut Parser<'_>),
) -> Parsed {
    let (sm, f, ts) = lex(src, ver);
    parse_tokens(sm, f, &ts, opts, grammar)
}

/// 式 1 つとしてパースする (Verilog のキーワード表)。
pub fn parse_expr(src: &str) -> Parsed {
    parse_expr_ver(src, V)
}

/// 式 1 つとしてパースする。
pub fn parse_expr_ver(src: &str, ver: KeywordVersion) -> Parsed {
    let out = parse(src, ver, &ParseOptions::default(), |p| {
        let _ = svsim_syntax::parser::expr::expr(p);
    });
    out.assert_lossless(src);
    out
}

/// 式 1 つの S 式 (診断が無く、読み残しも無いこと)。
pub fn expr_gold(src: &str) -> String {
    let out = parse_expr(src);
    assert!(out.diags.is_empty(), "{src:?}: {:?}", out.diags);
    let nodes: Vec<_> = out.tree.root().child_nodes().collect();
    assert_eq!(nodes.len(), 1, "{src:?}: {}", out.sexpr());
    assert!(!nodes[0].has_error(), "{src:?}: {}", out.sexpr());
    out.tree.to_sexpr(nodes[0].id())
}

/// 式 1 つを括弧付きの文字列にする (診断が無いこと)。
pub fn expr_bracket(src: &str) -> String {
    let out = parse_expr(src);
    assert!(out.diags.is_empty(), "{src:?}: {:?}", out.diags);
    let n = out.first();
    assert!(n.kind().is_expr(), "{src:?}: {}", out.sexpr());
    out.bracket(n)
}

/// 宣言の並びとしてパースする (属性を前置してよい)。
pub fn parse_decls(src: &str, ver: KeywordVersion) -> Parsed {
    let out = parse(src, ver, &ParseOptions::default(), |p| {
        use svsim_syntax::parser::{attr, types};
        while !p.at_eof() {
            let m = p.start();
            attr::attributes(p);
            if types::at_decl_start(p) {
                types::decl(p, m);
            } else {
                m.abandon(p);
                p.err_and_bump("test grammar: expected a declaration");
            }
        }
    });
    out.assert_lossless(src);
    out
}

/// 種類 `kind` のノードを木から全部集める。
pub fn find_all(tree: &SyntaxTree, kind: SyntaxKind) -> Vec<NodeRef<'_>> {
    tree.root()
        .descendants()
        .filter(|n| n.kind() == kind)
        .collect()
}
