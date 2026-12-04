//! 最上位・モジュール・宣言の型付きビュー (M1-T6b。M1-T4 では基本の accessor だけ)。
//!
//! 子の並びは `syntax_kind.rs` の doc (IEEE 1800-2023 §23、Annex A.1〜A.4)。

use super::stmt::{Stmt, child_stmts};
use super::{ast_node, children_as, ident_token};
use crate::cst::{NodeRef, TokenRef};
use crate::syntax_kind::SyntaxKind;

ast_node!(
    /// ファイル全体 (`SourceText`)。
    SourceText
);
impl<'t> SourceText<'t> {
    /// モジュールの宣言を順に。
    pub fn modules(self) -> impl Iterator<Item = ModuleDecl<'t>> + 't {
        children_as(self.0, SyntaxKind::ModuleDecl)
    }
}

ast_node!(
    /// モジュールの宣言 (`ModuleDecl`、§23.2)。
    ModuleDecl
);
impl<'t> ModuleDecl<'t> {
    /// モジュールの名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// ヘッダのパラメータの並び。
    pub fn param_ports(self) -> Option<NodeRef<'t>> {
        self.0.child_of_kind(SyntaxKind::ParamPortList)
    }
    /// ポートの並び。
    pub fn ports(self) -> Option<NodeRef<'t>> {
        self.0.child_of_kind(SyntaxKind::PortList)
    }
    /// モジュール項目を順に ([`SyntaxKind::is_module_item`] のノード。`Error` 等は含まない)。
    pub fn items(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        self.0.child_nodes().filter(|n| n.kind().is_module_item())
    }
}

ast_node!(
    /// `initial` (`InitialConstruct`、§9.2.1)。
    InitialConstruct
);
impl<'t> InitialConstruct<'t> {
    /// 本体の文。
    pub fn body(self) -> Option<Stmt<'t>> {
        child_stmts(self.0).next()
    }
}

ast_node!(
    /// `always` (`AlwaysConstruct`、§9.2.2)。
    AlwaysConstruct
);
impl<'t> AlwaysConstruct<'t> {
    /// 本体の文。
    pub fn body(self) -> Option<Stmt<'t>> {
        child_stmts(self.0).next()
    }
}

ast_node!(
    /// モジュールのインスタンス化 (`ModuleInstantiation`、§23.3)。
    ModuleInstantiation
);
impl<'t> ModuleInstantiation<'t> {
    /// モジュールの名前。
    pub fn module_name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// パラメータの上書き。
    pub fn param_values(self) -> Option<NodeRef<'t>> {
        self.0.child_of_kind(SyntaxKind::ParamValueAssign)
    }
    /// インスタンスを順に。
    pub fn instances(self) -> impl Iterator<Item = HierInstance<'t>> + 't {
        children_as(self.0, SyntaxKind::HierInstance)
    }
}

ast_node!(
    /// 1 つのインスタンス (`HierInstance`)。
    HierInstance
);
impl<'t> HierInstance<'t> {
    /// インスタンスの名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// インスタンスの配列の次元 (§23.3.3.5。あれば `UN`、M2)。
    pub fn array(self) -> Option<NodeRef<'t>> {
        self.0.child_of_kind(SyntaxKind::InstanceArray)
    }
    /// 接続 (`OrderedConnection`・`NamedConnection`) を順に。
    pub fn connections(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        self.0.child_nodes().filter(|n| {
            matches!(
                n.kind(),
                SyntaxKind::OrderedConnection | SyntaxKind::NamedConnection
            )
        })
    }
}

ast_node!(
    /// 関数の宣言 (`FunctionDecl`、§13.4)。
    FunctionDecl
);
impl<'t> FunctionDecl<'t> {
    /// 関数の名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// `automatic` なら `true`。
    pub fn is_automatic(self) -> bool {
        self.0
            .token_of_kind(crate::token::TokenKind::Kw(
                crate::keywords::Keyword::Automatic,
            ))
            .is_some()
    }
    /// 戻り値の型。
    pub fn return_type(self) -> Option<NodeRef<'t>> {
        self.0.child_of_kind(SyntaxKind::DataType)
    }
    /// 本体の文を順に。
    pub fn stmts(self) -> impl Iterator<Item = Stmt<'t>> + 't {
        child_stmts(self.0)
    }
}

ast_node!(
    /// タスクの宣言 (`TaskDecl`、§13.3)。
    TaskDecl
);
impl<'t> TaskDecl<'t> {
    /// タスクの名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// `automatic` なら `true`。
    pub fn is_automatic(self) -> bool {
        self.0
            .token_of_kind(crate::token::TokenKind::Kw(
                crate::keywords::Keyword::Automatic,
            ))
            .is_some()
    }
    /// 本体の文を順に。
    pub fn stmts(self) -> impl Iterator<Item = Stmt<'t>> + 't {
        child_stmts(self.0)
    }
}

ast_node!(
    /// 宣言の 1 項目 (`Declarator`)。
    Declarator
);
impl<'t> Declarator<'t> {
    /// 名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// unpacked 次元 (`Range`) を順に。
    pub fn dims(self) -> impl Iterator<Item = super::expr::Range<'t>> + 't {
        children_as(self.0, SyntaxKind::Range)
    }
    /// 初期値・パラメータの値。
    pub fn init(self) -> Option<super::expr::Expr<'t>> {
        super::expr::child_exprs(self.0).next()
    }
}
