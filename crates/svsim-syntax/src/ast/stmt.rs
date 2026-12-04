//! 文の型付きビュー (M1-T6a。M1-T4 では基本の accessor だけ)。
//!
//! 子の並びは `syntax_kind.rs` の doc (IEEE 1800-2023 §9〜§12、Annex A.6)。

use super::expr::{Expr, child_exprs};
use super::{AstNode, ast_node, ident_token};
use crate::cst::{NodeRef, TokenRef};
use crate::syntax_kind::SyntaxKind;

/// 文のノード (種類は [`SyntaxKind::is_stmt`])。種類ごとの細かい見方は各構造体で。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stmt<'t>(NodeRef<'t>);

impl<'t> AstNode<'t> for Stmt<'t> {
    fn cast(node: NodeRef<'t>) -> Option<Self> {
        node.kind().is_stmt().then_some(Stmt(node))
    }
    fn syntax(self) -> NodeRef<'t> {
        self.0
    }
}

impl<'t> Stmt<'t> {
    /// 種類。
    pub fn kind(self) -> SyntaxKind {
        self.0.kind()
    }
}

/// 子の文を順に。
pub fn child_stmts<'t>(n: NodeRef<'t>) -> impl Iterator<Item = Stmt<'t>> + 't {
    n.child_nodes().filter_map(Stmt::cast)
}

/// 代入内のタイミング制御 (`Delay`・`EventControl`・`RepeatEventControl`) の子。
fn timing_child(n: NodeRef<'_>) -> Option<NodeRef<'_>> {
    n.child_nodes().find(|c| {
        matches!(
            c.kind(),
            SyntaxKind::Delay
                | SyntaxKind::EventControl
                | SyntaxKind::ImplicitEventControl
                | SyntaxKind::RepeatEventControl
        )
    })
}

ast_node!(
    /// ブロッキング代入 (`BlockingAssignStmt`、§10.4.1)。
    BlockingAssignStmt
);
impl<'t> BlockingAssignStmt<'t> {
    /// 左辺。
    pub fn lhs(self) -> Option<Expr<'t>> {
        child_exprs(self.0).next()
    }
    /// 代入内のタイミング制御 (§9.4.5)。
    pub fn intra_timing(self) -> Option<NodeRef<'t>> {
        timing_child(self.0)
    }
    /// 右辺。
    pub fn rhs(self) -> Option<Expr<'t>> {
        child_exprs(self.0).nth(1)
    }
}

ast_node!(
    /// ノンブロッキング代入 (`NonblockingAssignStmt`、§10.4.2)。
    NonblockingAssignStmt
);
impl<'t> NonblockingAssignStmt<'t> {
    /// 左辺。
    pub fn lhs(self) -> Option<Expr<'t>> {
        child_exprs(self.0).next()
    }
    /// 代入内のタイミング制御 (§9.4.5)。
    pub fn intra_timing(self) -> Option<NodeRef<'t>> {
        timing_child(self.0)
    }
    /// 右辺。
    pub fn rhs(self) -> Option<Expr<'t>> {
        child_exprs(self.0).nth(1)
    }
}

ast_node!(
    /// 順次ブロック (`SeqBlock`、§9.3.1)。
    SeqBlock
);
impl<'t> SeqBlock<'t> {
    /// ブロックの名前 (`begin : name`)。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// 文を順に。
    pub fn stmts(self) -> impl Iterator<Item = Stmt<'t>> + 't {
        child_stmts(self.0)
    }
    /// 局所の宣言を順に。
    pub fn decls(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        self.0.child_nodes().filter(|n| n.kind().is_decl())
    }
}

ast_node!(
    /// 並列ブロック (`ParBlock`、§9.3.2)。
    ParBlock
);
impl<'t> ParBlock<'t> {
    /// ブロックの名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// 文を順に。
    pub fn stmts(self) -> impl Iterator<Item = Stmt<'t>> + 't {
        child_stmts(self.0)
    }
}

ast_node!(
    /// `if` (`IfStmt`、§12.4)。
    IfStmt
);
impl<'t> IfStmt<'t> {
    /// 条件。
    pub fn cond(self) -> Option<Expr<'t>> {
        child_exprs(self.0).next()
    }
    /// 真のときの文。
    pub fn then_stmt(self) -> Option<Stmt<'t>> {
        child_stmts(self.0).next()
    }
    /// 偽のときの文。
    pub fn else_stmt(self) -> Option<Stmt<'t>> {
        child_stmts(self.0).nth(1)
    }
}

ast_node!(
    /// `case`/`casez`/`casex` (`CaseStmt`、§12.5)。
    CaseStmt
);
impl<'t> CaseStmt<'t> {
    /// `case`・`casez`・`casex` のキーワード。
    pub fn keyword(self) -> Option<TokenRef<'t>> {
        self.0.child_tokens().next()
    }
    /// 選択の式。
    pub fn selector(self) -> Option<Expr<'t>> {
        child_exprs(self.0).next()
    }
    /// 項目を順に。
    pub fn items(self) -> impl Iterator<Item = CaseItem<'t>> + 't {
        super::children_as(self.0, SyntaxKind::CaseItem)
    }
}

ast_node!(
    /// case の項目 (`CaseItem`)。
    CaseItem
);
impl<'t> CaseItem<'t> {
    /// `default` の項目なら `true`。
    pub fn is_default(self) -> bool {
        self.0
            .token_of_kind(crate::token::TokenKind::Kw(
                crate::keywords::Keyword::Default,
            ))
            .is_some()
    }
    /// ラベルの式を順に。
    pub fn labels(self) -> impl Iterator<Item = Expr<'t>> + 't {
        child_exprs(self.0)
    }
    /// 文。
    pub fn stmt(self) -> Option<Stmt<'t>> {
        child_stmts(self.0).next()
    }
}

ast_node!(
    /// タイミング制御付きの文 (`TimingControlStmt`、§9.4)。
    TimingControlStmt
);
impl<'t> TimingControlStmt<'t> {
    /// タイミング制御 (`Delay`・`EventControl`・`ImplicitEventControl`)。
    pub fn control(self) -> Option<NodeRef<'t>> {
        timing_child(self.0)
    }
    /// 文。
    pub fn stmt(self) -> Option<Stmt<'t>> {
        child_stmts(self.0).next()
    }
}

ast_node!(
    /// サブルーチン呼び出しの文 (`CallStmt`)。
    CallStmt
);
impl<'t> CallStmt<'t> {
    /// 呼び出しの式 (`CallExpr`・`SystemCallExpr`・`NameExpr`・`HierNameExpr`)。
    pub fn call(self) -> Option<Expr<'t>> {
        child_exprs(self.0).next()
    }
}
