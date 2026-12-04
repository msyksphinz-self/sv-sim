//! CST の型付きビュー (plan.md §3.4、M1-T4〜T6b。rust-analyzer 風)。
//!
//! 各ビューは [`NodeRef`] を包むだけの `Copy` な値で、手書きの accessor を種類ごとに置く。
//! accessor は `syntax_kind.rs` の doc に書いた子の並びに従う。誤りのある木では `None` や
//! 空の列を返す (panic しない)。
//!
//! - [`expr`] (M1-T5): 式、範囲。
//! - [`stmt`] (M1-T6a): 文、タイミング制御。
//! - [`module`] (M1-T6b): 最上位、モジュール、宣言、ポート、インスタンス、関数・タスク。
//!
//! M1-T4 では、木の形の約束 (syntax_kind.rs) から決まる基本の accessor だけを置く。
//! 担当タスクが文法を実装するときに、形に合わせて足し・直してよい。

pub mod expr;
pub mod module;
pub mod stmt;

use crate::cst::{NodeRef, TokenRef};
use crate::syntax_kind::SyntaxKind;
use crate::token::TokenKind;

/// 型付きのビュー。
pub trait AstNode<'t>: Sized + Copy {
    /// 種類が合えば包む。
    fn cast(node: NodeRef<'t>) -> Option<Self>;
    /// 包んでいるノード。
    fn syntax(self) -> NodeRef<'t>;
}

/// 種類 1 つに対応するビューの構造体を定義する。
macro_rules! ast_node {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub struct $name<'t>(crate::cst::NodeRef<'t>);

        impl<'t> crate::ast::AstNode<'t> for $name<'t> {
            fn cast(node: crate::cst::NodeRef<'t>) -> Option<Self> {
                (node.kind() == crate::syntax_kind::SyntaxKind::$name).then_some($name(node))
            }
            fn syntax(self) -> crate::cst::NodeRef<'t> {
                self.0
            }
        }
    };
}
pub(crate) use ast_node;

/// 最初の識別子 (単純・エスケープ) の子のトークン。
pub(crate) fn ident_token(n: NodeRef<'_>) -> Option<TokenRef<'_>> {
    n.child_tokens()
        .find(|t| matches!(t.kind(), TokenKind::Ident | TokenKind::EscapedIdent))
}

/// 種類が `kind` の子ノードを `A` に変換して並べる。
pub(crate) fn children_as<'t, A: AstNode<'t> + 't>(
    n: NodeRef<'t>,
    kind: SyntaxKind,
) -> impl Iterator<Item = A> + 't {
    n.children_of_kind(kind).filter_map(A::cast)
}
