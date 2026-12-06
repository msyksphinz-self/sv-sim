//! 文とタイミング制御の型付きビュー (M1-T6a)。
//!
//! 子の並びは `syntax_kind.rs` の doc と `parser/stmt.rs` の doc (IEEE 1800-2023 §9〜§13、Annex A.6)。
//!
//! 位置で決まる子 (`if` の真・偽の文、代入の左辺・右辺など) は、`Error`・`Unsupported` のノードも
//! 1 つの位置として数える (誤りのある木で、別の位置の子が見えることが無いように)。そのような位置の
//! accessor は `None` を返す。

use super::expr::{Expr, child_exprs};
use super::{AstNode, ast_node, children_as, ident_token};
use crate::cst::{ElementRef, NodeRef, TokenRef};
use crate::keywords::Keyword;
use crate::syntax_kind::SyntaxKind;
use crate::token::{Punct, TokenKind};

/// 文のノード (種類は [`SyntaxKind::is_stmt`])。種類ごとの細かい見方は [`Stmt::view`] で。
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

/// 文の種類ごとのビュー ([`Stmt::view`])。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StmtView<'t> {
    /// `;`
    Null(NullStmt<'t>),
    /// `a = b;`
    BlockingAssign(BlockingAssignStmt<'t>),
    /// `a <= b;`
    NonblockingAssign(NonblockingAssignStmt<'t>),
    /// `assign a = b;` (手続きの中)
    ProcAssign(ProcAssignStmt<'t>),
    /// `deassign a;`
    Deassign(DeassignStmt<'t>),
    /// `force a = b;`
    Force(ForceStmt<'t>),
    /// `release a;`
    Release(ReleaseStmt<'t>),
    /// `begin ... end`
    Seq(SeqBlock<'t>),
    /// `fork ... join`
    Par(ParBlock<'t>),
    /// `if`
    If(IfStmt<'t>),
    /// `case`/`casez`/`casex`
    Case(CaseStmt<'t>),
    /// `for`
    For(ForStmt<'t>),
    /// `while`
    While(WhileStmt<'t>),
    /// `repeat`
    Repeat(RepeatStmt<'t>),
    /// `forever`
    Forever(ForeverStmt<'t>),
    /// `#d s`、`@(...) s`
    TimingControl(TimingControlStmt<'t>),
    /// `wait (c) s`
    Wait(WaitStmt<'t>),
    /// `-> ev;`
    EventTrigger(EventTriggerStmt<'t>),
    /// `disable blk;`
    Disable(DisableStmt<'t>),
    /// `t(a);`、`$display(...);`
    Call(CallStmt<'t>),
}

impl<'t> Stmt<'t> {
    /// 種類。
    pub fn kind(self) -> SyntaxKind {
        self.0.kind()
    }

    /// 種類ごとのビュー。
    pub fn view(self) -> StmtView<'t> {
        let n = self.0;
        match n.kind() {
            SyntaxKind::NullStmt => StmtView::Null(NullStmt(n)),
            SyntaxKind::BlockingAssignStmt => StmtView::BlockingAssign(BlockingAssignStmt(n)),
            SyntaxKind::NonblockingAssignStmt => {
                StmtView::NonblockingAssign(NonblockingAssignStmt(n))
            }
            SyntaxKind::ProcAssignStmt => StmtView::ProcAssign(ProcAssignStmt(n)),
            SyntaxKind::DeassignStmt => StmtView::Deassign(DeassignStmt(n)),
            SyntaxKind::ForceStmt => StmtView::Force(ForceStmt(n)),
            SyntaxKind::ReleaseStmt => StmtView::Release(ReleaseStmt(n)),
            SyntaxKind::SeqBlock => StmtView::Seq(SeqBlock(n)),
            SyntaxKind::ParBlock => StmtView::Par(ParBlock(n)),
            SyntaxKind::IfStmt => StmtView::If(IfStmt(n)),
            SyntaxKind::CaseStmt => StmtView::Case(CaseStmt(n)),
            SyntaxKind::ForStmt => StmtView::For(ForStmt(n)),
            SyntaxKind::WhileStmt => StmtView::While(WhileStmt(n)),
            SyntaxKind::RepeatStmt => StmtView::Repeat(RepeatStmt(n)),
            SyntaxKind::ForeverStmt => StmtView::Forever(ForeverStmt(n)),
            SyntaxKind::TimingControlStmt => StmtView::TimingControl(TimingControlStmt(n)),
            SyntaxKind::WaitStmt => StmtView::Wait(WaitStmt(n)),
            SyntaxKind::EventTriggerStmt => StmtView::EventTrigger(EventTriggerStmt(n)),
            SyntaxKind::DisableStmt => StmtView::Disable(DisableStmt(n)),
            SyntaxKind::CallStmt => StmtView::Call(CallStmt(n)),
            k => unreachable!("Stmt holds a non-statement node {k}"),
        }
    }
}

/// 子の文を順に (`Error`・`Unsupported` は飛ばす)。
pub fn child_stmts<'t>(n: NodeRef<'t>) -> impl Iterator<Item = Stmt<'t>> + 't {
    n.child_nodes().filter_map(Stmt::cast)
}

// ------------------------------------------------------------------------------------------------
// 補助
// ------------------------------------------------------------------------------------------------

/// 文の位置を占める子 (文のノードと `Error`・`Unsupported`) なら `true`。
fn is_stmt_slot(n: NodeRef<'_>) -> bool {
    n.kind().is_stmt() || n.kind().is_error()
}

/// 式の位置を占める子 (式のノードと `Error`・`Unsupported`) なら `true`。
fn is_expr_slot(n: NodeRef<'_>) -> bool {
    n.kind().is_expr() || n.kind().is_error()
}

/// 最後の子ノード (本体の文。パーサは本体の文を必ず最後の子として 1 つ作る)。
fn body_slot(n: NodeRef<'_>) -> Option<Stmt<'_>> {
    n.child_nodes()
        .last()
        .filter(|c| is_stmt_slot(*c))
        .and_then(Stmt::cast)
}

/// 記号 `p` の子のトークンがあれば、その後の最初の子ノードで `pred` を満たすもの。
fn node_after_punct<'t>(
    n: NodeRef<'t>,
    p: Punct,
    pred: impl Fn(NodeRef<'t>) -> bool,
) -> Option<NodeRef<'t>> {
    let mut seen = false;
    for el in n.children() {
        match el {
            ElementRef::Token(t) if t.kind() == TokenKind::Punct(p) => seen = true,
            ElementRef::Node(c) if seen && pred(c) => return Some(c),
            _ => {}
        }
    }
    None
}

/// 括弧の中の式 (`if (c)`、`while (c)`、`repeat (n)`、`wait (c)`、`case (e)`)。
/// 最初の `)` より前の、属性でない最初の子ノード (本体の文は除く)。
fn paren_expr<'t>(n: NodeRef<'t>) -> Option<Expr<'t>> {
    let last = n.child_nodes().last();
    for el in n.children() {
        match el {
            ElementRef::Token(t) if t.kind() == TokenKind::Punct(Punct::RParen) => return None,
            ElementRef::Node(c) if c.kind() != SyntaxKind::Attribute => {
                if Some(c) == last {
                    // `)` も式も無く、本体の文まで来た。
                    return None;
                }
                return Expr::cast(c);
            }
            _ => {}
        }
    }
    None
}

/// 最初の式の位置の子 (属性は飛ばす)。
fn first_expr_slot(n: NodeRef<'_>) -> Option<Expr<'_>> {
    n.child_nodes()
        .find(|c| is_expr_slot(*c))
        .and_then(Expr::cast)
}

/// 代入内のタイミング制御 (`Delay`・`EventControl`・`ImplicitEventControl`・`RepeatEventControl`) の子。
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

/// `=`/`<=` の後の、タイミング制御でない最初の式の位置の子 (代入の右辺)。
fn rhs_after(n: NodeRef<'_>, op: Punct) -> Option<Expr<'_>> {
    node_after_punct(n, op, is_expr_slot).and_then(Expr::cast)
}

// ------------------------------------------------------------------------------------------------
// 代入
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// 空の文 `;` (`NullStmt`、A.6.4 statement_or_null)。
    NullStmt
);

ast_node!(
    /// ブロッキング代入 `a = [timing] b;` (`BlockingAssignStmt`、§10.4.1)。
    BlockingAssignStmt
);
impl<'t> BlockingAssignStmt<'t> {
    /// 左辺。
    pub fn lhs(self) -> Option<Expr<'t>> {
        first_expr_slot(self.0)
    }
    /// 代入内のタイミング制御 (§9.4.5)。`Delay`・`EventControl`・`ImplicitEventControl`・
    /// `RepeatEventControl` のノード。
    pub fn intra_timing(self) -> Option<NodeRef<'t>> {
        timing_child(self.0)
    }
    /// 右辺。
    pub fn rhs(self) -> Option<Expr<'t>> {
        rhs_after(self.0, Punct::Eq)
    }
}

ast_node!(
    /// ノンブロッキング代入 `a <= [timing] b;` (`NonblockingAssignStmt`、§10.4.2)。
    NonblockingAssignStmt
);
impl<'t> NonblockingAssignStmt<'t> {
    /// 左辺。
    pub fn lhs(self) -> Option<Expr<'t>> {
        first_expr_slot(self.0)
    }
    /// 代入内のタイミング制御 (§9.4.5)。
    pub fn intra_timing(self) -> Option<NodeRef<'t>> {
        timing_child(self.0)
    }
    /// 右辺。
    pub fn rhs(self) -> Option<Expr<'t>> {
        rhs_after(self.0, Punct::LtEq)
    }
}

ast_node!(
    /// `for` の初期化・更新、手続き的連続代入の代入 `a = b` (`VariableAssign`、A.6.2)。
    VariableAssign
);
impl<'t> VariableAssign<'t> {
    /// 左辺。
    pub fn lhs(self) -> Option<Expr<'t>> {
        first_expr_slot(self.0)
    }
    /// 右辺。
    pub fn rhs(self) -> Option<Expr<'t>> {
        rhs_after(self.0, Punct::Eq)
    }
}

ast_node!(
    /// 手続き的連続代入 `assign a = b;` (`ProcAssignStmt`、§10.6.1)。構文のみ (M2)。
    ProcAssignStmt
);
impl<'t> ProcAssignStmt<'t> {
    /// 代入。
    pub fn assign(self) -> Option<VariableAssign<'t>> {
        children_as(self.0, SyntaxKind::VariableAssign).next()
    }
}

ast_node!(
    /// `force a = b;` (`ForceStmt`、§10.6.2)。構文のみ (M2)。
    ForceStmt
);
impl<'t> ForceStmt<'t> {
    /// 代入。
    pub fn assign(self) -> Option<VariableAssign<'t>> {
        children_as(self.0, SyntaxKind::VariableAssign).next()
    }
}

ast_node!(
    /// `deassign a;` (`DeassignStmt`、§10.6.1)。構文のみ (M2)。
    DeassignStmt
);
impl<'t> DeassignStmt<'t> {
    /// 対象。
    pub fn target(self) -> Option<Expr<'t>> {
        first_expr_slot(self.0)
    }
}

ast_node!(
    /// `release a;` (`ReleaseStmt`、§10.6.2)。構文のみ (M2)。
    ReleaseStmt
);
impl<'t> ReleaseStmt<'t> {
    /// 対象。
    pub fn target(self) -> Option<Expr<'t>> {
        first_expr_slot(self.0)
    }
}

// ------------------------------------------------------------------------------------------------
// ブロック
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// 順次ブロック `begin [: name] {decl} {stmt} end` (`SeqBlock`、§9.3.1)。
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
    /// 局所の宣言を順に (`VarDecl`・`ParamDecl`)。
    pub fn decls(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        self.0.child_nodes().filter(|n| n.kind().is_decl())
    }
}

ast_node!(
    /// 並列ブロック `fork [: name] {decl} {stmt} join` (`ParBlock`、§9.3.2)。
    ParBlock
);
impl<'t> ParBlock<'t> {
    /// ブロックの名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// 文を順に (各文が子のプロセスになる)。
    pub fn stmts(self) -> impl Iterator<Item = Stmt<'t>> + 't {
        child_stmts(self.0)
    }
    /// 局所の宣言を順に。
    pub fn decls(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        self.0.child_nodes().filter(|n| n.kind().is_decl())
    }
}

// ------------------------------------------------------------------------------------------------
// 条件と case
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// `if (c) s [else s]` (`IfStmt`、§12.4)。
    IfStmt
);
impl<'t> IfStmt<'t> {
    /// 条件。
    pub fn cond(self) -> Option<Expr<'t>> {
        paren_expr(self.0)
    }
    /// `else` のトークン。
    fn else_token(self) -> Option<TokenRef<'t>> {
        self.0.token_of_kind(TokenKind::Kw(Keyword::Else))
    }
    /// 真のときの文 (`else` の直前、`else` が無ければ最後の子)。
    pub fn then_stmt(self) -> Option<Stmt<'t>> {
        let Some(e) = self.else_token() else {
            return body_slot(self.0);
        };
        let mut last = None;
        for el in self.0.children() {
            match el {
                ElementRef::Token(t) if t == e => break,
                ElementRef::Node(c) => last = Some(c),
                _ => {}
            }
        }
        last.filter(|c| is_stmt_slot(*c)).and_then(Stmt::cast)
    }
    /// 偽のときの文。
    pub fn else_stmt(self) -> Option<Stmt<'t>> {
        self.else_token()?;
        body_slot(self.0)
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
    /// キーワードの種類 (`Case`・`Casez`・`Casex`)。
    pub fn case_kind(self) -> Option<Keyword> {
        self.keyword().and_then(|t| t.kind().keyword())
    }
    /// 選択の式。
    pub fn selector(self) -> Option<Expr<'t>> {
        let first = self
            .0
            .child_nodes()
            .find(|c| c.kind() != SyntaxKind::Attribute)?;
        if first.kind() == SyntaxKind::CaseItem {
            return None;
        }
        Expr::cast(first)
    }
    /// 項目を順に。
    pub fn items(self) -> impl Iterator<Item = CaseItem<'t>> + 't {
        children_as(self.0, SyntaxKind::CaseItem)
    }
}

ast_node!(
    /// case の項目 (`CaseItem`、A.6.7 case_item)。
    CaseItem
);
impl<'t> CaseItem<'t> {
    /// `default` の項目なら `true`。
    pub fn is_default(self) -> bool {
        self.0
            .token_of_kind(TokenKind::Kw(Keyword::Default))
            .is_some()
    }
    /// ラベルの式を順に。
    pub fn labels(self) -> impl Iterator<Item = Expr<'t>> + 't {
        child_exprs(self.0)
    }
    /// 文 (最後の子)。
    pub fn stmt(self) -> Option<Stmt<'t>> {
        body_slot(self.0)
    }
}

// ------------------------------------------------------------------------------------------------
// ループ
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// `for (init; cond; step) s` (`ForStmt`、§12.7.1)。
    ForStmt
);
impl<'t> ForStmt<'t> {
    /// `;` で区切った括弧の中の `i` 番目 (0: 初期化、1: 条件、2: 更新) の部分の最初の子ノード。
    fn part(self, i: usize) -> Option<NodeRef<'t>> {
        let mut semis = 0;
        let mut open = false;
        for el in self.0.children() {
            match el {
                ElementRef::Token(t) => match t.kind() {
                    TokenKind::Punct(Punct::LParen) => open = true,
                    TokenKind::Punct(Punct::Semi) => semis += 1,
                    TokenKind::Punct(Punct::RParen) => return None,
                    _ => {}
                },
                ElementRef::Node(c) if open && semis == i => return Some(c),
                _ => {}
            }
        }
        None
    }
    /// 初期化の代入。
    pub fn init(self) -> Option<VariableAssign<'t>> {
        self.part(0).and_then(VariableAssign::cast)
    }
    /// 条件。
    pub fn cond(self) -> Option<Expr<'t>> {
        self.part(1).and_then(Expr::cast)
    }
    /// 更新の代入。
    pub fn step(self) -> Option<VariableAssign<'t>> {
        self.part(2).and_then(VariableAssign::cast)
    }
    /// 本体の文。
    pub fn body(self) -> Option<Stmt<'t>> {
        body_slot(self.0)
    }
}

ast_node!(
    /// `while (c) s` (`WhileStmt`、§12.7.3)。
    WhileStmt
);
impl<'t> WhileStmt<'t> {
    /// 条件。
    pub fn cond(self) -> Option<Expr<'t>> {
        paren_expr(self.0)
    }
    /// 本体の文。
    pub fn body(self) -> Option<Stmt<'t>> {
        body_slot(self.0)
    }
}

ast_node!(
    /// `repeat (n) s` (`RepeatStmt`、§12.7.2)。
    RepeatStmt
);
impl<'t> RepeatStmt<'t> {
    /// 回数。
    pub fn count(self) -> Option<Expr<'t>> {
        paren_expr(self.0)
    }
    /// 本体の文。
    pub fn body(self) -> Option<Stmt<'t>> {
        body_slot(self.0)
    }
}

ast_node!(
    /// `forever s` (`ForeverStmt`、§12.7.2)。
    ForeverStmt
);
impl<'t> ForeverStmt<'t> {
    /// 本体の文。
    pub fn body(self) -> Option<Stmt<'t>> {
        body_slot(self.0)
    }
}

// ------------------------------------------------------------------------------------------------
// タイミング制御
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// タイミング制御付きの文 `#d s`、`@(...) s` (`TimingControlStmt`、§9.4)。
    TimingControlStmt
);
impl<'t> TimingControlStmt<'t> {
    /// タイミング制御 (`Delay`・`EventControl`・`ImplicitEventControl`)。
    pub fn control(self) -> Option<NodeRef<'t>> {
        timing_child(self.0)
    }
    /// 文。
    pub fn stmt(self) -> Option<Stmt<'t>> {
        let n = self.0.child_nodes().last()?;
        if timing_child(self.0) == Some(n) {
            return None;
        }
        Some(n).filter(|c| is_stmt_slot(*c)).and_then(Stmt::cast)
    }
}

ast_node!(
    /// イベント制御 `@(...)`、`@ev` (`EventControl`、§9.4.2)。
    EventControl
);
impl<'t> EventControl<'t> {
    /// イベント式の項目を順に (`@(...)` の形。`or` と `,` は同じ意味、§9.4.2.1)。
    pub fn events(self) -> impl Iterator<Item = EventExpr<'t>> + 't {
        children_as(self.0, SyntaxKind::EventExpr)
    }
    /// `@ev`・`@a.b` の形の名前付きイベント (§15.5.2)。
    pub fn named_event(self) -> Option<Expr<'t>> {
        child_exprs(self.0).next()
    }
}

ast_node!(
    /// 暗黙のイベント制御 `@*`、`@(*)` (`ImplicitEventControl`、§9.4.2.2)。
    ImplicitEventControl
);

/// イベント式の辺の指定 (§9.4.2)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EdgeKind {
    /// 指定なし (値の変化)。
    Any,
    /// `posedge`
    Posedge,
    /// `negedge`
    Negedge,
    /// `edge` (SystemVerilog。パーサが `UN` を出す)。
    Edge,
}

ast_node!(
    /// イベント式の 1 項目 `[posedge | negedge] e` (`EventExpr`、A.6.5 event_expression)。
    EventExpr
);
impl<'t> EventExpr<'t> {
    /// 辺の指定。
    pub fn edge(self) -> EdgeKind {
        match self.0.child_tokens().next().map(|t| t.kind()) {
            Some(TokenKind::Kw(Keyword::Posedge)) => EdgeKind::Posedge,
            Some(TokenKind::Kw(Keyword::Negedge)) => EdgeKind::Negedge,
            Some(TokenKind::Kw(Keyword::Edge)) => EdgeKind::Edge,
            _ => EdgeKind::Any,
        }
    }
    /// 式。
    pub fn expr(self) -> Option<Expr<'t>> {
        first_expr_slot(self.0)
    }
}

ast_node!(
    /// 代入内の `repeat (n) @(...)` (`RepeatEventControl`、§9.4.5)。
    RepeatEventControl
);
impl<'t> RepeatEventControl<'t> {
    /// 回数。
    pub fn count(self) -> Option<Expr<'t>> {
        paren_expr(self.0)
    }
    /// イベント制御 (`EventControl` か `ImplicitEventControl`)。
    pub fn event(self) -> Option<NodeRef<'t>> {
        self.0.child_nodes().find(|c| {
            matches!(
                c.kind(),
                SyntaxKind::EventControl | SyntaxKind::ImplicitEventControl
            )
        })
    }
}

ast_node!(
    /// `wait (c) s` (`WaitStmt`、§9.4.3)。
    WaitStmt
);
impl<'t> WaitStmt<'t> {
    /// 条件。
    pub fn cond(self) -> Option<Expr<'t>> {
        paren_expr(self.0)
    }
    /// 文。
    pub fn body(self) -> Option<Stmt<'t>> {
        body_slot(self.0)
    }
}

// ------------------------------------------------------------------------------------------------
// その他
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// 名前付きイベントの起動 `-> ev;` (`EventTriggerStmt`、§15.5.1)。
    EventTriggerStmt
);
impl<'t> EventTriggerStmt<'t> {
    /// 起動するイベント。
    pub fn target(self) -> Option<Expr<'t>> {
        first_expr_slot(self.0)
    }
}

ast_node!(
    /// `disable blk;` (`DisableStmt`、§9.6.2)。構文のみ (M2)。
    DisableStmt
);
impl<'t> DisableStmt<'t> {
    /// 対象のブロック・タスク。
    pub fn target(self) -> Option<Expr<'t>> {
        first_expr_slot(self.0)
    }
}

ast_node!(
    /// サブルーチン呼び出しの文 `t(a);`、`t;`、`$display(...);` (`CallStmt`、A.6.9)。
    CallStmt
);
impl<'t> CallStmt<'t> {
    /// 呼び出しの式 (`CallExpr`・`SystemCallExpr`・`NameExpr`・`HierNameExpr`)。
    pub fn call(self) -> Option<Expr<'t>> {
        first_expr_slot(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cst::SyntaxTreeBuilder;
    use crate::keywords::KeywordVersion;
    use crate::lexer::lex_file;
    use svsim_common::diag::DiagSink;
    use svsim_common::source::{FileOrigin, SourceMap};

    /// [`Stmt::cast`] が受ける種類 (`SyntaxKind::is_stmt`) と [`Stmt::view`] が扱う種類が一致する
    /// (`view` の `unreachable!` に届かない)。全種類のノードを 1 つずつ並べた木で確かめる。
    #[test]
    fn view_covers_exactly_is_stmt() {
        let mut sm = SourceMap::new();
        let f = sm.add_file(FileOrigin::Virtual { name: "t.v".into() }, Vec::new());
        let mut d = DiagSink::new();
        let ts = lex_file(b"", f, Some(KeywordVersion::V1364_2005), &mut d);
        let mut b = SyntaxTreeBuilder::new(f, &ts);
        b.start_node(SyntaxKind::SourceText);
        for &k in SyntaxKind::ALL {
            b.start_node(k);
            b.finish_node();
        }
        while b.remaining_tokens() > 0 {
            b.token();
        }
        b.finish_node();
        let t = b.finish();
        let mut n_stmt = 0;
        for (node, &k) in t.root().child_nodes().zip(SyntaxKind::ALL) {
            assert_eq!(node.kind(), k);
            match Stmt::cast(node) {
                Some(s) => {
                    assert!(k.is_stmt(), "{k}");
                    // 種類ごとのビューが panic せず、同じノードを指す。
                    let v = s.view();
                    let inner = match v {
                        StmtView::Null(x) => x.syntax(),
                        StmtView::BlockingAssign(x) => x.syntax(),
                        StmtView::NonblockingAssign(x) => x.syntax(),
                        StmtView::ProcAssign(x) => x.syntax(),
                        StmtView::Deassign(x) => x.syntax(),
                        StmtView::Force(x) => x.syntax(),
                        StmtView::Release(x) => x.syntax(),
                        StmtView::Seq(x) => x.syntax(),
                        StmtView::Par(x) => x.syntax(),
                        StmtView::If(x) => x.syntax(),
                        StmtView::Case(x) => x.syntax(),
                        StmtView::For(x) => x.syntax(),
                        StmtView::While(x) => x.syntax(),
                        StmtView::Repeat(x) => x.syntax(),
                        StmtView::Forever(x) => x.syntax(),
                        StmtView::TimingControl(x) => x.syntax(),
                        StmtView::Wait(x) => x.syntax(),
                        StmtView::EventTrigger(x) => x.syntax(),
                        StmtView::Disable(x) => x.syntax(),
                        StmtView::Call(x) => x.syntax(),
                    };
                    assert_eq!(inner, node);
                    assert_eq!(inner.kind(), k);
                    n_stmt += 1;
                }
                None => assert!(!k.is_stmt(), "{k}"),
            }
        }
        assert_eq!(
            n_stmt,
            SyntaxKind::ALL.iter().filter(|k| k.is_stmt()).count()
        );
        assert!(n_stmt > 0);
    }
}
