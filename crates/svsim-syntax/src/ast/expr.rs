//! 式・範囲・遅延・型・宣言 (M1-T5 が作るノード) の型付きビュー。
//!
//! 子の並びは `syntax_kind.rs` の doc (IEEE 1800-2023 §11、Annex A.8、§6、Annex A.2)。
//!
//! 位置で決まる子の式 (`BinaryExpr` の左辺・右辺など) は、`Error`・`Unsupported` のノードも
//! 1 つの位置として数える (誤りのある木で、右辺が左辺として見えることが無いように)。そのような
//! 位置の accessor は `None` を返す。

use super::{AstNode, ast_node, children_as, ident_token};
use crate::cst::{NodeRef, TokenRef};
use crate::keywords::Keyword;
use crate::syntax_kind::SyntaxKind;
use crate::token::{Punct, TokenKind};

/// 式のノード (種類は [`SyntaxKind::is_expr`])。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Expr<'t> {
    /// `a`
    Name(NameExpr<'t>),
    /// `a.b.c`
    HierName(HierNameExpr<'t>),
    /// リテラル
    Literal(LiteralExpr<'t>),
    /// `( e )`
    Paren(ParenExpr<'t>),
    /// `a : b : c`
    MinTypMax(MinTypMaxExpr<'t>),
    /// 単項演算
    Unary(UnaryExpr<'t>),
    /// 2 項演算
    Binary(BinaryExpr<'t>),
    /// `a ? b : c`
    Cond(CondExpr<'t>),
    /// `{a, b}`
    Concat(ConcatExpr<'t>),
    /// `{n{a}}`
    Replicate(ReplicateExpr<'t>),
    /// `a[i]`
    Index(IndexExpr<'t>),
    /// `a[m:l]`、`a[i+:w]`、`a[i-:w]`
    PartSelect(PartSelectExpr<'t>),
    /// `f(a)`
    Call(CallExpr<'t>),
    /// `$f(a)`
    SystemCall(SystemCallExpr<'t>),
}

impl<'t> AstNode<'t> for Expr<'t> {
    fn cast(node: NodeRef<'t>) -> Option<Self> {
        Some(match node.kind() {
            SyntaxKind::NameExpr => Expr::Name(NameExpr(node)),
            SyntaxKind::HierNameExpr => Expr::HierName(HierNameExpr(node)),
            SyntaxKind::LiteralExpr => Expr::Literal(LiteralExpr(node)),
            SyntaxKind::ParenExpr => Expr::Paren(ParenExpr(node)),
            SyntaxKind::MinTypMaxExpr => Expr::MinTypMax(MinTypMaxExpr(node)),
            SyntaxKind::UnaryExpr => Expr::Unary(UnaryExpr(node)),
            SyntaxKind::BinaryExpr => Expr::Binary(BinaryExpr(node)),
            SyntaxKind::CondExpr => Expr::Cond(CondExpr(node)),
            SyntaxKind::ConcatExpr => Expr::Concat(ConcatExpr(node)),
            SyntaxKind::ReplicateExpr => Expr::Replicate(ReplicateExpr(node)),
            SyntaxKind::IndexExpr => Expr::Index(IndexExpr(node)),
            SyntaxKind::PartSelectExpr => Expr::PartSelect(PartSelectExpr(node)),
            SyntaxKind::CallExpr => Expr::Call(CallExpr(node)),
            SyntaxKind::SystemCallExpr => Expr::SystemCall(SystemCallExpr(node)),
            _ => return None,
        })
    }

    fn syntax(self) -> NodeRef<'t> {
        match self {
            Expr::Name(e) => e.0,
            Expr::HierName(e) => e.0,
            Expr::Literal(e) => e.0,
            Expr::Paren(e) => e.0,
            Expr::MinTypMax(e) => e.0,
            Expr::Unary(e) => e.0,
            Expr::Binary(e) => e.0,
            Expr::Cond(e) => e.0,
            Expr::Concat(e) => e.0,
            Expr::Replicate(e) => e.0,
            Expr::Index(e) => e.0,
            Expr::PartSelect(e) => e.0,
            Expr::Call(e) => e.0,
            Expr::SystemCall(e) => e.0,
        }
    }
}

/// 子の式を順に (`Attribute`・`Error` 等の式でないノードは飛ばす)。
pub fn child_exprs<'t>(n: NodeRef<'t>) -> impl Iterator<Item = Expr<'t>> + 't {
    n.child_nodes().filter_map(Expr::cast)
}

/// 式の位置を占める子 (式のノードと、`Error`・`Unsupported` のノード)。式でないものは `None`。
fn expr_slots<'t>(n: NodeRef<'t>) -> impl Iterator<Item = Option<Expr<'t>>> + 't {
    n.child_nodes()
        .filter(|c| c.kind().is_expr() || c.kind().is_error())
        .map(Expr::cast)
}

/// `i` 番目 (0 始まり) の式の位置の子 ([`expr_slots`])。
fn nth_expr(n: NodeRef<'_>, i: usize) -> Option<Expr<'_>> {
    expr_slots(n).nth(i).flatten()
}

/// 最初の子のトークン (演算子など)。
fn first_token(n: NodeRef<'_>) -> Option<TokenRef<'_>> {
    n.child_tokens().next()
}

ast_node!(
    /// 単純識別子の参照 (`NameExpr`)。
    NameExpr
);
impl<'t> NameExpr<'t> {
    /// 識別子。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
}

ast_node!(
    /// 階層名 (`HierNameExpr`、§23.6)。
    HierNameExpr
);
impl<'t> HierNameExpr<'t> {
    /// 要素の識別子を順に。
    pub fn segments(self) -> impl Iterator<Item = TokenRef<'t>> {
        self.0
            .child_tokens()
            .filter(|t| matches!(t.kind(), TokenKind::Ident | TokenKind::EscapedIdent))
    }
}

ast_node!(
    /// リテラル (`LiteralExpr`、§5.7〜§5.9)。
    LiteralExpr
);
impl<'t> LiteralExpr<'t> {
    /// リテラルのトークン (基数付きの数値は 2〜3 個。マクロ展開で部品が分かれればもっと多い)。
    pub fn tokens(self) -> impl Iterator<Item = TokenRef<'t>> {
        self.0.child_tokens()
    }
    /// 基数付きの数値 (`[size] base digits`、§5.7.1) なら `true`。
    pub fn is_based(self) -> bool {
        self.tokens().any(|t| {
            matches!(
                t.kind(),
                TokenKind::IntBase | TokenKind::Punct(Punct::Apostrophe)
            )
        })
    }
}

ast_node!(
    /// 括弧 (`ParenExpr`)。
    ParenExpr
);
impl<'t> ParenExpr<'t> {
    /// 中身。
    pub fn inner(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
}

ast_node!(
    /// min:typ:max (`MinTypMaxExpr`、§11.11)。
    MinTypMaxExpr
);
impl<'t> MinTypMaxExpr<'t> {
    /// min。
    pub fn min(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// typ。
    pub fn typ(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 1)
    }
    /// max。
    pub fn max(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 2)
    }
}

ast_node!(
    /// 単項演算 (`UnaryExpr`、§11.4)。
    UnaryExpr
);
impl<'t> UnaryExpr<'t> {
    /// 演算子のトークン。
    pub fn op(self) -> Option<TokenRef<'t>> {
        first_token(self.0)
    }
    /// 演算子の記号。
    pub fn op_punct(self) -> Option<Punct> {
        self.op().and_then(|t| t.kind().punct())
    }
    /// 被演算子。
    pub fn operand(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
}

ast_node!(
    /// 2 項演算 (`BinaryExpr`、§11.4)。
    BinaryExpr
);
impl<'t> BinaryExpr<'t> {
    /// 左辺。
    pub fn lhs(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 演算子のトークン。
    pub fn op(self) -> Option<TokenRef<'t>> {
        first_token(self.0)
    }
    /// 演算子の記号。
    pub fn op_punct(self) -> Option<Punct> {
        self.op().and_then(|t| t.kind().punct())
    }
    /// 右辺。
    pub fn rhs(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 1)
    }
}

ast_node!(
    /// 条件演算子 (`CondExpr`、§11.4.11)。
    CondExpr
);
impl<'t> CondExpr<'t> {
    /// 条件。
    pub fn cond(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 真のとき。
    pub fn then_expr(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 1)
    }
    /// 偽のとき。
    pub fn else_expr(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 2)
    }
}

ast_node!(
    /// 連結 (`ConcatExpr`、§11.4.12)。
    ConcatExpr
);
impl<'t> ConcatExpr<'t> {
    /// 要素を順に。
    pub fn items(self) -> impl Iterator<Item = Expr<'t>> + 't {
        child_exprs(self.0)
    }
}

ast_node!(
    /// 複製 (`ReplicateExpr`、§11.4.12.1)。
    ReplicateExpr
);
impl<'t> ReplicateExpr<'t> {
    /// 回数。
    pub fn count(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 複製する連結。
    pub fn concat(self) -> Option<ConcatExpr<'t>> {
        self.0
            .child_of_kind(SyntaxKind::ConcatExpr)
            .and_then(ConcatExpr::cast)
    }
}

ast_node!(
    /// ビット選択・配列要素 (`IndexExpr`、§11.5.1, §11.5.2)。
    IndexExpr
);
impl<'t> IndexExpr<'t> {
    /// 選択される式。
    pub fn base(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 添字。
    pub fn index(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 1)
    }
}

ast_node!(
    /// 部分選択 (`PartSelectExpr`、§11.5.1)。
    PartSelectExpr
);
impl<'t> PartSelectExpr<'t> {
    /// 選択される式。
    pub fn base(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 区切りのトークン (`:`、`+:`、`-:`)。
    pub fn op(self) -> Option<TokenRef<'t>> {
        self.0.child_tokens().find(|t| {
            matches!(
                t.kind(),
                TokenKind::Punct(Punct::Colon | Punct::PlusColon | Punct::MinusColon)
            )
        })
    }
    /// 左 (`m` または `i`)。
    pub fn left(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 1)
    }
    /// 右 (`l` または `w`)。
    pub fn right(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 2)
    }
}

ast_node!(
    /// 関数呼び出し (`CallExpr`、§13.4)。
    CallExpr
);
impl<'t> CallExpr<'t> {
    /// 呼ぶ名前 (`NameExpr` か `HierNameExpr`)。
    pub fn callee(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 引数の並び。
    pub fn args(self) -> Option<ArgList<'t>> {
        self.0
            .child_of_kind(SyntaxKind::ArgList)
            .and_then(ArgList::cast)
    }
}

ast_node!(
    /// システムタスク・関数の呼び出し (`SystemCallExpr`)。
    SystemCallExpr
);
impl<'t> SystemCallExpr<'t> {
    /// 名前のトークン (`$display` 等)。
    pub fn name(self) -> Option<TokenRef<'t>> {
        self.0.token_of_kind(TokenKind::SystemIdent)
    }
    /// 引数の並び (括弧が無ければ `None`)。
    pub fn args(self) -> Option<ArgList<'t>> {
        self.0
            .child_of_kind(SyntaxKind::ArgList)
            .and_then(ArgList::cast)
    }
}

ast_node!(
    /// 引数の並び (`ArgList`)。
    ArgList
);
impl<'t> ArgList<'t> {
    /// 引数を順に。空の引数 (`EmptyArg`) と、誤り・未対応の引数 (`Error`・`Unsupported`) は `None`。
    pub fn args(self) -> impl Iterator<Item = Option<Expr<'t>>> + 't {
        self.0
            .child_nodes()
            .filter(|n| {
                n.kind().is_expr() || n.kind().is_error() || n.kind() == SyntaxKind::EmptyArg
            })
            .map(Expr::cast)
    }
    /// 引数の個数 (空の引数を含む。`()` は 0)。
    pub fn len(self) -> usize {
        self.args().count()
    }
    /// 引数が無い (`()`) なら `true`。
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }
}

ast_node!(
    /// 範囲 `[msb : lsb]` (`Range`)。
    Range
);
impl<'t> Range<'t> {
    /// 左 (msb)。
    pub fn left(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 右 (lsb)。
    pub fn right(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 1)
    }
}

// ------------------------------------------------------------------------------------------------
// 遅延・属性 (M1-T5)
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// 遅延 `#5`、`#d`、`#(1:2:3)`、`#(1, 2, 3)` (`Delay`、§9.4.1、A.2.2.3)。
    Delay
);
impl<'t> Delay<'t> {
    /// 遅延の値を順に (`#5` は 1 個、`#(r, f, z)` は 3 個。min:typ:max は `MinTypMaxExpr`)。
    /// 誤り・未対応の値は `None`。
    pub fn values(self) -> impl Iterator<Item = Option<Expr<'t>>> + 't {
        expr_slots(self.0)
    }
    /// 括弧付き (`#( ... )`) なら `true`。
    pub fn is_parenthesized(self) -> bool {
        self.0
            .child_tokens()
            .any(|t| t.kind() == TokenKind::Punct(Punct::LParen))
    }
}

ast_node!(
    /// 属性 `(* a, b = 1 *)` (`Attribute`、§5.12)。意味は持たない (R-6)。
    Attribute
);
impl<'t> Attribute<'t> {
    /// 項目を順に。
    pub fn specs(self) -> impl Iterator<Item = AttrSpec<'t>> + 't {
        children_as(self.0, SyntaxKind::AttrSpec)
    }
}

ast_node!(
    /// 属性の 1 項目 `name [= value]` (`AttrSpec`、A.9.1)。
    AttrSpec
);
impl<'t> AttrSpec<'t> {
    /// 名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// 値 (無ければ `None`)。
    pub fn value(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
}

// ------------------------------------------------------------------------------------------------
// 型と宣言 (M1-T5。宣言子 `Declarator` のビューは module.rs)
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// 型の部分 `reg signed [7:0]`、`[3:0]`、`integer` (`DataType`、A.2.2.1)。
    DataType
);
impl<'t> DataType<'t> {
    /// 型のキーワード (`reg integer time real realtime event`)。暗黙の型なら `None`。
    pub fn keyword(self) -> Option<Keyword> {
        self.0.child_tokens().find_map(|t| match t.kind() {
            TokenKind::Kw(
                k @ (Keyword::Reg
                | Keyword::Integer
                | Keyword::Time
                | Keyword::Real
                | Keyword::Realtime
                | Keyword::Event),
            ) => Some(k),
            _ => None,
        })
    }
    /// `signed` なら `Some(true)`、`unsigned` なら `Some(false)`、書いていなければ `None`。
    pub fn signing(self) -> Option<bool> {
        self.0.child_tokens().find_map(|t| match t.kind() {
            TokenKind::Kw(Keyword::Signed) => Some(true),
            TokenKind::Kw(Keyword::Unsigned) => Some(false),
            _ => None,
        })
    }
    /// packed の次元を順に。
    pub fn ranges(self) -> impl Iterator<Item = Range<'t>> + 't {
        children_as(self.0, SyntaxKind::Range)
    }
    /// SystemVerilog の型キーワード (`logic` 等) を含み、パーサが `UN` を出したものなら `true`。
    pub fn is_unsupported(self) -> bool {
        self.0.child_of_kind(SyntaxKind::Unsupported).is_some()
    }
}

/// 宣言子 (`Declarator`) のノードを順に。
fn declarator_nodes<'t>(n: NodeRef<'t>) -> impl Iterator<Item = NodeRef<'t>> + 't {
    n.children_of_kind(SyntaxKind::Declarator)
}

ast_node!(
    /// ネットの宣言 `wire [3:0] w = a, x;` (`NetDecl`、§6.7)。
    NetDecl
);
impl<'t> NetDecl<'t> {
    /// ネット型のキーワード (`wire`、`tri`、`wand` 等)。
    pub fn net_type(self) -> Option<Keyword> {
        self.0
            .child_tokens()
            .next()
            .and_then(|t| t.kind().keyword())
    }
    /// 駆動強度 (`DriveStrength`) または電荷強度 (`ChargeStrength`) のノード。
    pub fn strength(self) -> Option<NodeRef<'t>> {
        self.0.child_nodes().find(|c| {
            matches!(
                c.kind(),
                SyntaxKind::DriveStrength | SyntaxKind::ChargeStrength
            )
        })
    }
    /// `vectored`/`scalared` のキーワード。
    pub fn vectored_or_scalared(self) -> Option<Keyword> {
        self.0.child_tokens().find_map(|t| match t.kind() {
            TokenKind::Kw(k @ (Keyword::Vectored | Keyword::Scalared)) => Some(k),
            _ => None,
        })
    }
    /// 型の部分。
    pub fn data_type(self) -> Option<DataType<'t>> {
        children_as(self.0, SyntaxKind::DataType).next()
    }
    /// ネット遅延。
    pub fn delay(self) -> Option<Delay<'t>> {
        children_as(self.0, SyntaxKind::Delay).next()
    }
    /// 宣言子 (`Declarator`) を順に。
    pub fn declarators(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        declarator_nodes(self.0)
    }
}

ast_node!(
    /// 変数の宣言 `reg [7:0] a, b = 1;` (`VarDecl`、§6.8)。
    VarDecl
);
impl<'t> VarDecl<'t> {
    /// 型の部分。
    pub fn data_type(self) -> Option<DataType<'t>> {
        children_as(self.0, SyntaxKind::DataType).next()
    }
    /// 宣言子 (`Declarator`) を順に。
    pub fn declarators(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        declarator_nodes(self.0)
    }
}

ast_node!(
    /// パラメータの宣言 `parameter W = 8, D = W*2;` (`ParamDecl`、§6.20)。
    ParamDecl
);
impl<'t> ParamDecl<'t> {
    /// `localparam` なら `true` (`parameter`、またはヘッダでキーワードを省いたものは `false`)。
    pub fn is_local(self) -> bool {
        self.0
            .child_tokens()
            .any(|t| t.kind() == TokenKind::Kw(Keyword::Localparam))
    }
    /// 型の部分。
    pub fn data_type(self) -> Option<DataType<'t>> {
        children_as(self.0, SyntaxKind::DataType).next()
    }
    /// 宣言子 (`Declarator`) を順に。
    pub fn declarators(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        declarator_nodes(self.0)
    }
}

ast_node!(
    /// `genvar i, j;` (`GenvarDecl`、§27.4)。
    GenvarDecl
);
impl<'t> GenvarDecl<'t> {
    /// 名前を順に。
    pub fn names(self) -> impl Iterator<Item = TokenRef<'t>> + 't {
        self.0
            .child_tokens()
            .filter(|t| matches!(t.kind(), TokenKind::Ident | TokenKind::EscapedIdent))
    }
}
