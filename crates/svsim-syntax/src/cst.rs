//! ロスレスの CST `SyntaxTree` とイベント方式の構築 (plan.md §3.4、M1-T4)。
//!
//! # 形
//! - 木は**ファイルごとのフラットな表**: ノードの表、子の表 ([`Element`] の配列)、トークンの表、
//!   トリビアの表。ポインタを持たないので `Send` で、ファイル単位の並列パースとキャッシュ (M10) に向く。
//!   木の破棄も再帰しない (深い木でもスタックを使わない)。
//! - トークンは入力の [`TokenStream`] の全トークンを同じ順に持つ。[`TokenId`] は
//!   **`TokenStream` の添字と同じ** (プリプロセッサの「トークン位置 → 指令の状態」の表をそのまま引ける)。
//! - トリビアは木の子にしない。トークンの先行トリビア ([`Token::leading`]) として持つ。
//! - ノードの子孫のトークンは、トークンの表の**連続した範囲**になる (トークンを入力の順に付けるため)。
//!   [`SyntaxTree::text_of`] (ロスレスの再構成) はこの範囲をなめるだけで、木をたどらない。
//!
//! # 構築
//! [`SyntaxTreeBuilder`] に `start_node` / `token` / `finish_node` を順に送る。パーサはこれを直接
//! 呼ばず、イベント列 (Pratt 用の「前に遡って包む」マーカを含む) を作ってから一括で送る
//! (`parser/mod.rs`)。
//!
//! # ゴールド用の文字列化 (test-plan §3.1)
//! [`SyntaxTree::to_sexpr`] (1 行) と [`SyntaxTree::dump`] (字下げ付き) は、ノードを `(Kind ...)`、
//! トークンを種類だけ (キーワードは綴り `module`、記号は引用符付き `';'`、それ以外は種類名 `Ident`)
//! で書く。トリビアは含めない。`Error` ノードと、読み飛ばしたトークンも含める。

use std::borrow::Cow;
use std::fmt::{self, Write as _};

use svsim_common::index::{Idx, IndexVec};
use svsim_common::source::{FileId, SourceMap, Span};

use crate::syntax_kind::SyntaxKind;
use crate::token::{Token, TokenKind, TokenStream};
use crate::trivia::Trivia;

svsim_common::define_index! {
    /// CST のノードの ID ([`SyntaxTree`] のノードの表の添字)。
    pub struct NodeId;
}

svsim_common::define_index! {
    /// CST のトークンの ID。入力の [`TokenStream`] の添字と同じ。
    pub struct TokenId;
}

/// ノードの子 1 個。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Element {
    /// 子ノード。
    Node(NodeId),
    /// トークン。
    Token(TokenId),
}

/// ノード 1 個。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Node {
    /// 種類。
    pub kind: SyntaxKind,
    /// 子の表の範囲 `[lo, hi)`。
    children: (u32, u32),
    /// 子孫のトークンの範囲 `[lo, hi)` (トークンの表の添字)。トークンの無いノードは `lo == hi`。
    tokens: (u32, u32),
}

/// ロスレスの CST (1 ファイル分)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SyntaxTree {
    /// パースしたファイル (コマンドラインのファイル)。include したファイルのトークンも木に含まれる。
    pub file: FileId,
    tokens: IndexVec<TokenId, Token>,
    trivia: Vec<Trivia>,
    nodes: IndexVec<NodeId, Node>,
    children: Vec<Element>,
    root: NodeId,
}

impl SyntaxTree {
    /// 根のノード。
    pub fn root(&self) -> NodeRef<'_> {
        self.node(self.root)
    }

    /// 根のノードの ID。
    pub fn root_id(&self) -> NodeId {
        self.root
    }

    /// ノード `id` のビュー。
    pub fn node(&self, id: NodeId) -> NodeRef<'_> {
        NodeRef { tree: self, id }
    }

    /// トークン `id` のビュー。
    pub fn token(&self, id: TokenId) -> TokenRef<'_> {
        TokenRef { tree: self, id }
    }

    /// ノード `id` の種類。
    pub fn kind(&self, id: NodeId) -> SyntaxKind {
        self.nodes[id].kind
    }

    /// ノード `id` の子。
    pub fn children(&self, id: NodeId) -> &[Element] {
        let (lo, hi) = self.nodes[id].children;
        &self.children[lo as usize..hi as usize]
    }

    /// ノードの個数。
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// 全トークン (入力の [`TokenStream`] と同じ順。最後は普通 [`TokenKind::Eof`])。
    pub fn tokens(&self) -> &[Token] {
        self.tokens.as_slice()
    }

    /// 全トリビア ([`Token::leading`] はこの配列の範囲)。
    pub fn trivia(&self) -> &[Trivia] {
        &self.trivia
    }

    /// トークン `id` の先行トリビア。
    pub fn leading_trivia(&self, id: TokenId) -> &[Trivia] {
        &self.trivia[self.tokens[id].leading.range()]
    }

    /// ノード `id` の子孫のトークンの範囲 (トークンの表の添字。入力の順に連続している)。
    pub fn token_range(&self, id: NodeId) -> std::ops::Range<usize> {
        let (lo, hi) = self.nodes[id].tokens;
        lo as usize..hi as usize
    }

    /// ノード `n` のロスレスの再構成: 子孫のトークンについて、木のファイル ([`SyntaxTree::file`])
    /// 由来で展開外の先行トリビアと綴りを順に並べたもの (plan.md §3.2 の規則)。
    ///
    /// 根に使うと、ファイルの元のバイト列に一致する (受け入れ基準 S-3)。
    /// 途中のノードでは、最初のトークンの先行トリビアも含む。
    ///
    /// # Panics
    /// トークン・トリビアの span が `sm` のファイルの範囲外のとき。
    pub fn text_of(&self, n: NodeId, sm: &SourceMap) -> Vec<u8> {
        self.text_of_in(n, self.file, sm)
    }

    /// [`SyntaxTree::text_of`] の、ファイルを指定する版。include したファイル `file` の再構成に使う。
    ///
    /// # Panics
    /// トークン・トリビアの span が `sm` のファイルの範囲外のとき。
    pub fn text_of_in(&self, n: NodeId, file: FileId, sm: &SourceMap) -> Vec<u8> {
        let mut out = Vec::new();
        for tok in &self.tokens.as_slice()[self.token_range(n)] {
            for t in &self.trivia[tok.leading.range()] {
                if t.span.file == file && t.expn.is_none() {
                    out.extend_from_slice(sm.snippet(t.span));
                }
            }
            if tok.span.file == file && tok.expn.is_none() {
                out.extend_from_slice(sm.snippet(tok.span));
            }
        }
        out
    }

    /// ノードの位置 (診断用): 最初のトークンの始まりから最後のトークンの終わりまで。
    /// 両端のトークンが別のファイル (マクロ展開・include) にあれば最初のトークンの span。
    /// トークンの無いノードは `None`。トリビアは含めない。
    pub fn node_span(&self, n: NodeId) -> Option<Span> {
        let r = self.token_range(n);
        if r.is_empty() {
            return None;
        }
        let toks = self.tokens.as_slice();
        let first = toks[r.start].span;
        // 末尾の Eof (綴りが空) は位置に含めない。
        let mut last_i = r.end - 1;
        if toks[last_i].kind == TokenKind::Eof && last_i > r.start {
            last_i -= 1;
        }
        let last = toks[last_i].span;
        if last.file == first.file && last.hi >= first.lo {
            Some(Span::new(first.file, first.lo, last.hi))
        } else {
            Some(first)
        }
    }

    /// ゴールド用の 1 行の文字列 `(Kind tok (Kind ...) ...)`。トリビアは含めない (モジュールの doc)。
    pub fn to_sexpr(&self, n: NodeId) -> String {
        let mut out = String::new();
        // (ノード, 次に見る子の添字)
        let mut stack: Vec<(NodeId, usize)> = vec![(n, 0)];
        out.push('(');
        out.push_str(self.kind(n).name());
        while let Some(top) = stack.last_mut() {
            let (id, i) = *top;
            let ch = self.children(id);
            if i == ch.len() {
                out.push(')');
                stack.pop();
                continue;
            }
            top.1 += 1;
            out.push(' ');
            match ch[i] {
                Element::Token(t) => out.push_str(&token_label(&self.tokens[t], None)),
                Element::Node(c) => {
                    out.push('(');
                    out.push_str(self.kind(c).name());
                    stack.push((c, 0));
                }
            }
        }
        out
    }

    /// ゴールド用の字下げ付きの文字列。
    ///
    /// 規則: ノードは新しい行に `(Kind` で始め、トークンは同じ行に空白区切りで続ける。子ノードは
    /// 字下げを 2 増やした新しい行に書き、子ノードの後のトークンは子と同じ字下げの新しい行から書く。
    /// `)` は最後の行の末尾に付ける。末尾に改行を 1 つ付ける。
    ///
    /// `sm` を渡すと、識別子・リテラル等のトークンに綴りを `Ident("foo")` の形で付ける
    /// (`svsim parse --dump-cst` 用。ゴールドには使わない)。
    pub fn dump(&self, n: NodeId, sm: Option<&SourceMap>) -> String {
        struct Frame {
            id: NodeId,
            next: usize,
            indent: usize,
            after_node: bool,
        }
        let mut out = String::new();
        let mut stack = vec![Frame {
            id: n,
            next: 0,
            indent: 0,
            after_node: false,
        }];
        out.push('(');
        out.push_str(self.kind(n).name());
        while let Some(top) = stack.last_mut() {
            let ch = self.children(top.id);
            if top.next == ch.len() {
                out.push(')');
                stack.pop();
                continue;
            }
            let e = ch[top.next];
            top.next += 1;
            let child_indent = top.indent + 2;
            match e {
                Element::Token(t) => {
                    if top.after_node {
                        out.push('\n');
                        push_indent(&mut out, child_indent);
                        top.after_node = false;
                    } else {
                        out.push(' ');
                    }
                    out.push_str(&token_label(&self.tokens[t], sm));
                }
                Element::Node(c) => {
                    top.after_node = true;
                    out.push('\n');
                    push_indent(&mut out, child_indent);
                    out.push('(');
                    out.push_str(self.kind(c).name());
                    stack.push(Frame {
                        id: c,
                        next: 0,
                        indent: child_indent,
                        after_node: false,
                    });
                }
            }
        }
        out.push('\n');
        out
    }
}

fn push_indent(out: &mut String, n: usize) {
    out.extend(std::iter::repeat_n(' ', n));
}

/// トークンの種類のゴールド用の表記 (モジュールの doc)。`sm` があれば綴りを付ける。
pub fn token_label<'a>(tok: &Token, sm: Option<&SourceMap>) -> Cow<'a, str> {
    let base: Cow<'a, str> = match tok.kind {
        TokenKind::Kw(k) => Cow::Borrowed(k.as_str()),
        TokenKind::Punct(p) => Cow::Owned(format!("'{}'", p.as_str())),
        other => Cow::Borrowed(token_kind_name(other)),
    };
    match (sm, tok.kind) {
        (Some(sm), k) if !matches!(k, TokenKind::Kw(_) | TokenKind::Punct(_) | TokenKind::Eof) => {
            let text = String::from_utf8_lossy(sm.snippet(tok.span));
            let mut s = base.into_owned();
            let _ = write!(s, "({text:?})");
            Cow::Owned(s)
        }
        _ => base,
    }
}

/// キーワード・記号以外のトークンの種類の名前。
fn token_kind_name(k: TokenKind) -> &'static str {
    match k {
        TokenKind::Ident => "Ident",
        TokenKind::EscapedIdent => "EscapedIdent",
        TokenKind::SystemIdent => "SystemIdent",
        TokenKind::Kw(_) => "Kw",
        TokenKind::IntSize => "IntSize",
        TokenKind::IntBase => "IntBase",
        TokenKind::IntDigits => "IntDigits",
        TokenKind::UnbasedUnsized => "UnbasedUnsized",
        TokenKind::UnsizedDecimal => "UnsizedDecimal",
        TokenKind::RealLit => "RealLit",
        TokenKind::TimeLit => "TimeLit",
        TokenKind::StringLit => "StringLit",
        TokenKind::Punct(_) => "Punct",
        TokenKind::Directive => "Directive",
        TokenKind::MacroUsage => "MacroUsage",
        TokenKind::Unknown => "Unknown",
        TokenKind::Eof => "Eof",
    }
}

// ------------------------------------------------------------------------------------------------
// ビュー
// ------------------------------------------------------------------------------------------------

/// ノードのビュー (木への参照と ID)。型付きのビュー (`ast`) はこれを包む。
#[derive(Clone, Copy)]
pub struct NodeRef<'t> {
    tree: &'t SyntaxTree,
    id: NodeId,
}

impl PartialEq for NodeRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.tree, other.tree) && self.id == other.id
    }
}

impl Eq for NodeRef<'_> {}

impl fmt::Debug for NodeRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.kind(), self.id.index())
    }
}

impl<'t> NodeRef<'t> {
    /// 木。
    pub fn tree(self) -> &'t SyntaxTree {
        self.tree
    }

    /// ID。
    pub fn id(self) -> NodeId {
        self.id
    }

    /// 種類。
    pub fn kind(self) -> SyntaxKind {
        self.tree.kind(self.id)
    }

    /// 子 (ノードとトークン) を順に。
    pub fn children(self) -> impl DoubleEndedIterator<Item = ElementRef<'t>> + ExactSizeIterator {
        let tree = self.tree;
        tree.children(self.id).iter().map(move |e| match *e {
            Element::Node(id) => ElementRef::Node(NodeRef { tree, id }),
            Element::Token(id) => ElementRef::Token(TokenRef { tree, id }),
        })
    }

    /// 子ノードを順に。
    pub fn child_nodes(self) -> impl DoubleEndedIterator<Item = NodeRef<'t>> {
        self.children().filter_map(ElementRef::into_node)
    }

    /// 子のトークンを順に (子孫のトークンは含まない)。
    pub fn child_tokens(self) -> impl DoubleEndedIterator<Item = TokenRef<'t>> {
        self.children().filter_map(ElementRef::into_token)
    }

    /// 種類が `kind` の最初の子ノード。
    pub fn child_of_kind(self, kind: SyntaxKind) -> Option<NodeRef<'t>> {
        self.child_nodes().find(|n| n.kind() == kind)
    }

    /// 種類が `kind` の子ノードを順に。
    pub fn children_of_kind(self, kind: SyntaxKind) -> impl Iterator<Item = NodeRef<'t>> {
        self.child_nodes().filter(move |n| n.kind() == kind)
    }

    /// 種類が `kind` の最初の子のトークン。
    pub fn token_of_kind(self, kind: TokenKind) -> Option<TokenRef<'t>> {
        self.child_tokens().find(|t| t.kind() == kind)
    }

    /// 子孫のトークンを入力の順に。
    pub fn tokens(self) -> impl DoubleEndedIterator<Item = TokenRef<'t>> + ExactSizeIterator {
        let tree = self.tree;
        tree.token_range(self.id).map(move |i| TokenRef {
            tree,
            id: TokenId::new(i),
        })
    }

    /// 最初の子孫のトークン。
    pub fn first_token(self) -> Option<TokenRef<'t>> {
        self.tokens().next()
    }

    /// 最後の子孫のトークン。
    pub fn last_token(self) -> Option<TokenRef<'t>> {
        self.tokens().next_back()
    }

    /// 子孫のノード (自分を含む) を前順 (preorder) に。再帰しない。
    pub fn descendants(self) -> Descendants<'t> {
        Descendants {
            tree: self.tree,
            stack: vec![self.id],
        }
    }

    /// 位置 ([`SyntaxTree::node_span`])。
    pub fn span(self) -> Option<Span> {
        self.tree.node_span(self.id)
    }

    /// ロスレスの再構成 ([`SyntaxTree::text_of`])。
    pub fn text(self, sm: &SourceMap) -> Vec<u8> {
        self.tree.text_of(self.id, sm)
    }

    /// 子孫に `Error`・`Unsupported` のノードがあれば `true` (自分を含む)。
    pub fn has_error(self) -> bool {
        self.descendants().any(|n| n.kind().is_error())
    }
}

/// 前順の子孫の列 ([`NodeRef::descendants`])。
pub struct Descendants<'t> {
    tree: &'t SyntaxTree,
    stack: Vec<NodeId>,
}

impl<'t> Iterator for Descendants<'t> {
    type Item = NodeRef<'t>;

    fn next(&mut self) -> Option<NodeRef<'t>> {
        let id = self.stack.pop()?;
        for e in self.tree.children(id).iter().rev() {
            if let Element::Node(c) = *e {
                self.stack.push(c);
            }
        }
        Some(NodeRef {
            tree: self.tree,
            id,
        })
    }
}

/// トークンのビュー。
#[derive(Clone, Copy)]
pub struct TokenRef<'t> {
    tree: &'t SyntaxTree,
    id: TokenId,
}

impl PartialEq for TokenRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.tree, other.tree) && self.id == other.id
    }
}

impl Eq for TokenRef<'_> {}

impl fmt::Debug for TokenRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", token_label(self.token(), None), self.id.index())
    }
}

impl<'t> TokenRef<'t> {
    /// ID ([`TokenStream`] の添字と同じ)。
    pub fn id(self) -> TokenId {
        self.id
    }

    /// トークン。
    pub fn token(self) -> &'t Token {
        &self.tree.tokens[self.id]
    }

    /// 種類。
    pub fn kind(self) -> TokenKind {
        self.token().kind
    }

    /// 綴りの位置。
    pub fn span(self) -> Span {
        self.token().span
    }

    /// 先行トリビア。
    pub fn leading_trivia(self) -> &'t [Trivia] {
        self.tree.leading_trivia(self.id)
    }

    /// 綴り。
    ///
    /// # Panics
    /// span が `sm` のファイルの範囲外のとき。
    pub fn text(self, sm: &SourceMap) -> &[u8] {
        sm.snippet(self.span())
    }
}

/// 子 1 個のビュー。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ElementRef<'t> {
    /// ノード。
    Node(NodeRef<'t>),
    /// トークン。
    Token(TokenRef<'t>),
}

impl<'t> ElementRef<'t> {
    /// ノードなら `Some`。
    pub fn into_node(self) -> Option<NodeRef<'t>> {
        match self {
            ElementRef::Node(n) => Some(n),
            ElementRef::Token(_) => None,
        }
    }

    /// トークンなら `Some`。
    pub fn into_token(self) -> Option<TokenRef<'t>> {
        match self {
            ElementRef::Token(t) => Some(t),
            ElementRef::Node(_) => None,
        }
    }
}

// ------------------------------------------------------------------------------------------------
// 構築
// ------------------------------------------------------------------------------------------------

/// [`SyntaxTree`] を組み立てる。`start_node` / `token` / `finish_node` を入力の順に呼ぶ。
///
/// トークンは入力の [`TokenStream`] の先頭から順に 1 つずつ付ける (飛ばせない)。
/// 最後は根のノード 1 つだけが残り、全トークンを付け終えている必要がある。
#[derive(Debug)]
pub struct SyntaxTreeBuilder {
    file: FileId,
    tokens: Vec<Token>,
    trivia: Vec<Trivia>,
    next_token: u32,
    nodes: IndexVec<NodeId, Node>,
    children: Vec<Element>,
    /// 開いているノード: (種類、`pending` の開始位置、最初のトークンの添字)。
    stack: Vec<(SyntaxKind, usize, u32)>,
    /// 閉じる前のノードの子。
    pending: Vec<Element>,
}

impl SyntaxTreeBuilder {
    /// ファイル `file` のトークン列 `stream` から組み立てを始める (トークンとトリビアを写す)。
    ///
    /// # Panics
    /// トークンの個数が `u32` に収まらないとき。
    pub fn new(file: FileId, stream: &TokenStream) -> Self {
        assert!(u32::try_from(stream.len()).is_ok(), "too many tokens");
        SyntaxTreeBuilder {
            file,
            tokens: stream.tokens().to_vec(),
            trivia: stream.trivia().to_vec(),
            next_token: 0,
            nodes: IndexVec::new(),
            children: Vec::new(),
            stack: Vec::new(),
            pending: Vec::new(),
        }
    }

    /// まだ付けていないトークンの個数。
    pub fn remaining_tokens(&self) -> usize {
        self.tokens.len() - self.next_token as usize
    }

    /// ノードを開く。
    pub fn start_node(&mut self, kind: SyntaxKind) {
        self.stack.push((kind, self.pending.len(), self.next_token));
    }

    /// 次のトークンを、開いているノードの子にする。
    ///
    /// # Panics
    /// 開いているノードが無いとき、またはトークンが残っていないとき。
    pub fn token(&mut self) {
        assert!(!self.stack.is_empty(), "token outside of any node");
        assert!(
            (self.next_token as usize) < self.tokens.len(),
            "no more tokens"
        );
        self.pending
            .push(Element::Token(TokenId::from_u32(self.next_token)));
        self.next_token += 1;
    }

    /// 開いているノードを閉じる。
    ///
    /// # Panics
    /// 開いているノードが無いとき。
    pub fn finish_node(&mut self) {
        let (kind, start, first_tok) = self.stack.pop().expect("finish_node without start");
        let lo = u32::try_from(self.children.len()).expect("too many CST elements");
        self.children.extend(self.pending.drain(start..));
        let hi = u32::try_from(self.children.len()).expect("too many CST elements");
        let id = self.nodes.push(Node {
            kind,
            children: (lo, hi),
            tokens: (first_tok, self.next_token),
        });
        self.pending.push(Element::Node(id));
    }

    /// 組み立てを終える。
    ///
    /// # Panics
    /// 開いたままのノードがあるとき、最上位のノードがちょうど 1 つでないとき、
    /// またはトークンが残っているとき (ロスレスの保証)。
    pub fn finish(self) -> SyntaxTree {
        assert!(self.stack.is_empty(), "unclosed CST node");
        assert_eq!(
            self.next_token as usize,
            self.tokens.len(),
            "tokens not attached to the CST"
        );
        let root = match self.pending.as_slice() {
            [Element::Node(id)] => *id,
            _ => panic!("CST must have exactly one root node"),
        };
        SyntaxTree {
            file: self.file,
            tokens: IndexVec::from_raw(self.tokens),
            trivia: self.trivia,
            nodes: self.nodes,
            children: self.children,
            root,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keywords::KeywordVersion;
    use crate::lexer::lex_file;
    use svsim_common::diag::DiagSink;
    use svsim_common::source::FileOrigin;

    fn setup(src: &str) -> (SourceMap, FileId, TokenStream) {
        let mut sm = SourceMap::new();
        let f = sm.add_file(
            FileOrigin::Virtual { name: "t.v".into() },
            src.as_bytes().to_vec(),
        );
        let mut d = DiagSink::new();
        let ts = lex_file(src.as_bytes(), f, Some(KeywordVersion::V1364_2005), &mut d);
        (sm, f, ts)
    }

    /// `module m; endmodule` を手で組む。
    fn build_module(src: &str) -> (SourceMap, SyntaxTree) {
        let (sm, f, ts) = setup(src);
        let mut b = SyntaxTreeBuilder::new(f, &ts);
        b.start_node(SyntaxKind::SourceText);
        b.start_node(SyntaxKind::ModuleDecl);
        for _ in 0..4 {
            b.token();
        }
        b.finish_node();
        b.token(); // Eof
        b.finish_node();
        (sm, b.finish())
    }

    #[test]
    fn builder_and_views() {
        let src = "// c\nmodule m ; endmodule\n";
        let (sm, t) = build_module(src);
        assert_eq!(t.root().kind(), SyntaxKind::SourceText);
        assert_eq!(t.text_of(t.root_id(), &sm), src.as_bytes());
        let m = t.root().child_of_kind(SyntaxKind::ModuleDecl).unwrap();
        assert_eq!(m.tokens().len(), 4);
        assert_eq!(m.first_token().unwrap().text(&sm), b"module");
        assert_eq!(m.last_token().unwrap().text(&sm), b"endmodule");
        assert_eq!(m.text(&sm), b"// c\nmodule m ; endmodule");
        let sp = m.span().unwrap();
        assert_eq!(sm.snippet(sp), b"module m ; endmodule");
        // 根の位置は末尾の Eof を除く。
        assert_eq!(
            sm.snippet(t.root().span().unwrap()),
            b"module m ; endmodule"
        );
        assert_eq!(t.root().descendants().count(), 2);
        assert!(!t.root().has_error());
        assert_eq!(
            t.root().child_tokens().last().unwrap().kind(),
            TokenKind::Eof
        );
    }

    #[test]
    fn sexpr_and_dump() {
        let (sm, t) = build_module("module m ; endmodule");
        assert_eq!(
            t.to_sexpr(t.root_id()),
            "(SourceText (ModuleDecl module Ident ';' endmodule) Eof)"
        );
        assert_eq!(
            t.dump(t.root_id(), None),
            "(SourceText\n  (ModuleDecl module Ident ';' endmodule)\n  Eof)\n"
        );
        assert_eq!(
            t.dump(t.root_id(), Some(&sm)),
            "(SourceText\n  (ModuleDecl module Ident(\"m\") ';' endmodule)\n  Eof)\n"
        );
    }

    #[test]
    fn empty_node_has_no_span() {
        let (_sm, f, ts) = setup("");
        let mut b = SyntaxTreeBuilder::new(f, &ts);
        b.start_node(SyntaxKind::SourceText);
        b.start_node(SyntaxKind::Error);
        b.finish_node();
        b.token();
        b.finish_node();
        let t = b.finish();
        let e = t.root().child_nodes().next().unwrap();
        assert_eq!(e.span(), None);
        assert!(t.root().has_error());
        assert_eq!(t.to_sexpr(t.root_id()), "(SourceText (Error) Eof)");
    }

    #[test]
    #[should_panic(expected = "tokens not attached")]
    fn builder_rejects_lost_tokens() {
        let (_sm, f, ts) = setup("a");
        let mut b = SyntaxTreeBuilder::new(f, &ts);
        b.start_node(SyntaxKind::SourceText);
        b.finish_node();
        let _ = b.finish();
    }

    #[test]
    fn tree_is_send_and_sync() {
        fn check<T: Send + Sync>() {}
        check::<SyntaxTree>();
    }
}
