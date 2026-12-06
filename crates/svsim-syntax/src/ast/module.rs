//! 最上位・モジュール・ポート・インスタンス・generate・関数・タスクの型付きビュー (M1-T6b)。
//!
//! 子の並びは `syntax_kind.rs` の doc (IEEE 1800-2023 §23、§27〜§30、Annex A.1〜A.4) と、
//! `parser/module.rs` の doc の「木の形の補足」。
//!
//! 誤りのある木では `None` や空の列を返す (panic しない)。位置で決まる子の式 (`NetAssign` の左辺・
//! 右辺など) は、`Error`・`Unsupported` のノードも 1 つの位置として数える (右辺が左辺に見えないように)。

use super::expr::{DataType, Delay, Expr, GenvarDecl, NetDecl, ParamDecl, Range, VarDecl};
use super::stmt::{Stmt, VariableAssign, child_stmts};
use super::{AstNode, ast_node, children_as, ident_token};
use crate::cst::{NodeRef, TokenRef};
use crate::keywords::Keyword;
use crate::syntax_kind::SyntaxKind;
use crate::token::{Punct, TokenKind};

/// 式の位置を占める子 (式のノードと、`Error`・`Unsupported` のノード)。式でないものは `None`。
fn expr_slots<'t>(n: NodeRef<'t>) -> impl Iterator<Item = Option<Expr<'t>>> + 't {
    n.child_nodes()
        .filter(|c| c.kind().is_expr() || c.kind().is_error())
        .map(Expr::cast)
}

/// `i` 番目 (0 始まり) の式の位置の子。
fn nth_expr(n: NodeRef<'_>, i: usize) -> Option<Expr<'_>> {
    expr_slots(n).nth(i).flatten()
}

/// 子のトークンのうち、`pred` に合う最初のキーワード。
fn keyword_where(n: NodeRef<'_>, pred: impl Fn(Keyword) -> bool) -> Option<Keyword> {
    n.child_tokens()
        .find_map(|t| t.kind().keyword().filter(|&k| pred(k)))
}

/// 子の記号 `p` があれば `true`。
fn has_punct(n: NodeRef<'_>, p: Punct) -> bool {
    n.child_tokens().any(|t| t.kind() == TokenKind::Punct(p))
}

/// SystemVerilog の構文でパーサが `UN` を出した子 (`Unsupported`) を持てば `true`。
fn has_unsupported(n: NodeRef<'_>) -> bool {
    n.child_of_kind(SyntaxKind::Unsupported).is_some()
}

/// ポートの方向 (§23.2.2、A.2.1.2)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    /// `input`
    Input,
    /// `output`
    Output,
    /// `inout`
    Inout,
}

/// 子のトークンの方向のキーワード。
fn direction_of(n: NodeRef<'_>) -> Option<Direction> {
    n.child_tokens().find_map(|t| match t.kind() {
        TokenKind::Kw(Keyword::Input) => Some(Direction::Input),
        TokenKind::Kw(Keyword::Output) => Some(Direction::Output),
        TokenKind::Kw(Keyword::Inout) => Some(Direction::Inout),
        _ => None,
    })
}

/// 子のトークンのネット型のキーワード (`wire`、`tri` 等。§6.7)。
fn net_type_of(n: NodeRef<'_>) -> Option<Keyword> {
    n.child_tokens()
        .find(|t| crate::parser::types::is_net_type(t.kind()))
        .and_then(|t| t.kind().keyword())
}

// ------------------------------------------------------------------------------------------------
// 最上位とモジュール (§23.2)
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// ファイル全体 (`SourceText`)。
    SourceText
);
impl<'t> SourceText<'t> {
    /// モジュールの宣言を順に。
    pub fn modules(self) -> impl Iterator<Item = ModuleDecl<'t>> + 't {
        children_as(self.0, SyntaxKind::ModuleDecl)
    }
    /// 未対応 (`UN0001`) として読み飛ばした最上位の項目 (UDP・`config`・SystemVerilog の構文) を順に。
    pub fn unsupported(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        self.0.children_of_kind(SyntaxKind::Unsupported)
    }
}

ast_node!(
    /// モジュールの宣言 (`ModuleDecl`、§23.2)。
    ModuleDecl
);
impl<'t> ModuleDecl<'t> {
    /// `macromodule` で宣言したなら `true` (§23.2。意味は `module` と同じ)。
    pub fn is_macromodule(self) -> bool {
        self.0
            .child_tokens()
            .next()
            .is_some_and(|t| t.kind() == TokenKind::Kw(Keyword::Macromodule))
    }
    /// モジュールの名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// ヘッダのパラメータの並び。
    pub fn param_ports(self) -> Option<ParamPortList<'t>> {
        children_as(self.0, SyntaxKind::ParamPortList).next()
    }
    /// ポートの並び。
    pub fn ports(self) -> Option<PortList<'t>> {
        children_as(self.0, SyntaxKind::PortList).next()
    }
    /// モジュール項目を順に ([`SyntaxKind::is_module_item`] のノード。`Error` 等は含まない)。
    pub fn items(self) -> impl Iterator<Item = ModuleItem<'t>> + 't {
        self.0.child_nodes().filter_map(ModuleItem::cast)
    }
    /// SystemVerilog の寿命・終わりのラベル (`UN`) を持てば `true`。
    pub fn has_unsupported(self) -> bool {
        has_unsupported(self.0)
    }
}

/// モジュール項目 (A.1.4 module_item。generate の中の項目も同じ)。種類は [`SyntaxKind::is_module_item`]。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModuleItem<'t> {
    /// ネットの宣言
    NetDecl(NetDecl<'t>),
    /// 変数の宣言
    VarDecl(VarDecl<'t>),
    /// `parameter`/`localparam`
    ParamDecl(ParamDecl<'t>),
    /// `genvar`
    GenvarDecl(GenvarDecl<'t>),
    /// `specparam` (読み飛ばし)
    Specparam(Specparam<'t>),
    /// 本体のポート宣言
    PortDecl(PortDecl<'t>),
    /// `assign`
    ContinuousAssign(ContinuousAssign<'t>),
    /// `initial`
    Initial(InitialConstruct<'t>),
    /// `always`
    Always(AlwaysConstruct<'t>),
    /// モジュールのインスタンス化
    ModuleInstantiation(ModuleInstantiation<'t>),
    /// ゲートのインスタンス化
    GateInstantiation(GateInstantiation<'t>),
    /// `defparam`
    Defparam(Defparam<'t>),
    /// `specify ... endspecify` (読み飛ばし)
    SpecifyBlock(SpecifyBlock<'t>),
    /// `generate ... endgenerate`
    GenerateRegion(GenerateRegion<'t>),
    /// ループの generate
    LoopGenerate(LoopGenerate<'t>),
    /// 条件の generate
    IfGenerate(IfGenerate<'t>),
    /// case の generate
    CaseGenerate(CaseGenerate<'t>),
    /// generate のブロック
    GenerateBlock(GenerateBlock<'t>),
    /// 関数
    FunctionDecl(FunctionDecl<'t>),
    /// タスク
    TaskDecl(TaskDecl<'t>),
}

impl<'t> AstNode<'t> for ModuleItem<'t> {
    fn cast(node: NodeRef<'t>) -> Option<Self> {
        use SyntaxKind as S;
        Some(match node.kind() {
            S::NetDecl => ModuleItem::NetDecl(NetDecl::cast(node)?),
            S::VarDecl => ModuleItem::VarDecl(VarDecl::cast(node)?),
            S::ParamDecl => ModuleItem::ParamDecl(ParamDecl::cast(node)?),
            S::GenvarDecl => ModuleItem::GenvarDecl(GenvarDecl::cast(node)?),
            S::Specparam => ModuleItem::Specparam(Specparam(node)),
            S::PortDecl => ModuleItem::PortDecl(PortDecl(node)),
            S::ContinuousAssign => ModuleItem::ContinuousAssign(ContinuousAssign(node)),
            S::InitialConstruct => ModuleItem::Initial(InitialConstruct(node)),
            S::AlwaysConstruct => ModuleItem::Always(AlwaysConstruct(node)),
            S::ModuleInstantiation => ModuleItem::ModuleInstantiation(ModuleInstantiation(node)),
            S::GateInstantiation => ModuleItem::GateInstantiation(GateInstantiation(node)),
            S::Defparam => ModuleItem::Defparam(Defparam(node)),
            S::SpecifyBlock => ModuleItem::SpecifyBlock(SpecifyBlock(node)),
            S::GenerateRegion => ModuleItem::GenerateRegion(GenerateRegion(node)),
            S::LoopGenerate => ModuleItem::LoopGenerate(LoopGenerate(node)),
            S::IfGenerate => ModuleItem::IfGenerate(IfGenerate(node)),
            S::CaseGenerate => ModuleItem::CaseGenerate(CaseGenerate(node)),
            S::GenerateBlock => ModuleItem::GenerateBlock(GenerateBlock(node)),
            S::FunctionDecl => ModuleItem::FunctionDecl(FunctionDecl(node)),
            S::TaskDecl => ModuleItem::TaskDecl(TaskDecl(node)),
            _ => return None,
        })
    }

    fn syntax(self) -> NodeRef<'t> {
        match self {
            ModuleItem::NetDecl(x) => x.syntax(),
            ModuleItem::VarDecl(x) => x.syntax(),
            ModuleItem::ParamDecl(x) => x.syntax(),
            ModuleItem::GenvarDecl(x) => x.syntax(),
            ModuleItem::Specparam(x) => x.0,
            ModuleItem::PortDecl(x) => x.0,
            ModuleItem::ContinuousAssign(x) => x.0,
            ModuleItem::Initial(x) => x.0,
            ModuleItem::Always(x) => x.0,
            ModuleItem::ModuleInstantiation(x) => x.0,
            ModuleItem::GateInstantiation(x) => x.0,
            ModuleItem::Defparam(x) => x.0,
            ModuleItem::SpecifyBlock(x) => x.0,
            ModuleItem::GenerateRegion(x) => x.0,
            ModuleItem::LoopGenerate(x) => x.0,
            ModuleItem::IfGenerate(x) => x.0,
            ModuleItem::CaseGenerate(x) => x.0,
            ModuleItem::GenerateBlock(x) => x.0,
            ModuleItem::FunctionDecl(x) => x.0,
            ModuleItem::TaskDecl(x) => x.0,
        }
    }
}

impl<'t> ModuleItem<'t> {
    /// 種類。
    pub fn kind(self) -> SyntaxKind {
        self.syntax().kind()
    }
}

/// 子のモジュール項目を順に。
fn child_items<'t>(n: NodeRef<'t>) -> impl Iterator<Item = ModuleItem<'t>> + 't {
    n.child_nodes().filter_map(ModuleItem::cast)
}

ast_node!(
    /// ヘッダのパラメータの並び `#(parameter W = 8, ...)` (`ParamPortList`、A.1.3)。
    ParamPortList
);
impl<'t> ParamPortList<'t> {
    /// パラメータの宣言を順に (キーワードを省いた続きの項目は直前の宣言の `Declarator`)。
    pub fn decls(self) -> impl Iterator<Item = ParamDecl<'t>> + 't {
        children_as(self.0, SyntaxKind::ParamDecl)
    }
}

ast_node!(
    /// ポートの並び `( ... )` (`PortList`、A.1.3)。
    PortList
);
impl<'t> PortList<'t> {
    /// ANSI 形式 (§23.2.2.2) なら `true` (項目が `AnsiPort`)。`()` は `false`。
    pub fn is_ansi(self) -> bool {
        self.0.child_of_kind(SyntaxKind::AnsiPort).is_some()
    }
    /// ANSI 形式のポートを順に。
    pub fn ansi_ports(self) -> impl Iterator<Item = AnsiPort<'t>> + 't {
        children_as(self.0, SyntaxKind::AnsiPort)
    }
    /// 非 ANSI 形式のポートを順に (空のポート `(a, , b)` を含む)。
    pub fn ports(self) -> impl Iterator<Item = Port<'t>> + 't {
        children_as(self.0, SyntaxKind::Port)
    }
}

ast_node!(
    /// ANSI 形式のポート `input wire [7:0] a` (`AnsiPort`、§23.2.2.2)。
    AnsiPort
);
impl<'t> AnsiPort<'t> {
    /// 方向。省いたもの (`, b`) は `None` (前のポートを引き継ぐ。§23.2.2.3)。
    pub fn direction(self) -> Option<Direction> {
        direction_of(self.0)
    }
    /// ネット型のキーワード (`wire` 等)。
    pub fn net_type(self) -> Option<Keyword> {
        net_type_of(self.0)
    }
    /// 型の部分 (`reg [7:0]`、`signed [3:0]` 等)。
    pub fn data_type(self) -> Option<DataType<'t>> {
        children_as(self.0, SyntaxKind::DataType).next()
    }
    /// ポートの名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// unpacked 次元を順に。
    pub fn dims(self) -> impl Iterator<Item = Range<'t>> + 't {
        children_as(self.0, SyntaxKind::Range)
    }
    /// 初期値 `output reg a = 0` (1364-2005 A.2.1.2)。
    pub fn init(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// SystemVerilog の構文 (`UN`) を含めば `true`。
    pub fn has_unsupported(self) -> bool {
        has_unsupported(self.0)
    }
}

ast_node!(
    /// 非 ANSI 形式のポート `a`、`a[3:0]`、`{a, b}`、`.a(b)` (`Port`、§23.2.2.1)。
    Port
);
impl<'t> Port<'t> {
    /// 明示的な名前 (`.a(b)` の `a`)。
    pub fn explicit_name(self) -> Option<TokenRef<'t>> {
        if has_punct(self.0, Punct::Dot) {
            ident_token(self.0)
        } else {
            None
        }
    }
    /// ポートの式 (`a`、`{a, b}`、`.a(b)` の `b`)。空のポートは `None`。
    pub fn expr(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
}

ast_node!(
    /// 本体のポート宣言 `input [7:0] a, b;` (`PortDecl`、§23.2.2.1。関数・タスクの旧形式の引数も)。
    PortDecl
);
impl<'t> PortDecl<'t> {
    /// 方向。
    pub fn direction(self) -> Option<Direction> {
        direction_of(self.0)
    }
    /// ネット型のキーワード (`wire` 等)。
    pub fn net_type(self) -> Option<Keyword> {
        net_type_of(self.0)
    }
    /// 型の部分。
    pub fn data_type(self) -> Option<DataType<'t>> {
        children_as(self.0, SyntaxKind::DataType).next()
    }
    /// 宣言子を順に。
    pub fn declarators(self) -> impl Iterator<Item = Declarator<'t>> + 't {
        children_as(self.0, SyntaxKind::Declarator)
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
    pub fn dims(self) -> impl Iterator<Item = Range<'t>> + 't {
        children_as(self.0, SyntaxKind::Range)
    }
    /// 初期値・パラメータの値。
    pub fn init(self) -> Option<Expr<'t>> {
        super::expr::child_exprs(self.0).next()
    }
}

// ------------------------------------------------------------------------------------------------
// 項目
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// `specparam` の宣言 (`Specparam`、§30.4)。中身は読み飛ばしたトークン (意味を持たない)。
    Specparam
);

ast_node!(
    /// `specify ... endspecify` (`SpecifyBlock`、§30)。中身は読み飛ばしたトークン (意味を持たない)。
    SpecifyBlock
);

ast_node!(
    /// 連続代入 `assign #1 a = b, c = d;` (`ContinuousAssign`、§10.3)。
    ContinuousAssign
);
impl<'t> ContinuousAssign<'t> {
    /// 駆動強度 (`DriveStrength`)。
    pub fn strength(self) -> Option<NodeRef<'t>> {
        self.0.child_of_kind(SyntaxKind::DriveStrength)
    }
    /// 遅延。
    pub fn delay(self) -> Option<Delay<'t>> {
        children_as(self.0, SyntaxKind::Delay).next()
    }
    /// 代入を順に。
    pub fn assigns(self) -> impl Iterator<Item = NetAssign<'t>> + 't {
        children_as(self.0, SyntaxKind::NetAssign)
    }
}

ast_node!(
    /// 連続代入の 1 項目 `a = b` (`NetAssign`、A.6.1 net_assignment)。
    NetAssign
);
impl<'t> NetAssign<'t> {
    /// 左辺。
    pub fn lhs(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 右辺。
    pub fn rhs(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 1)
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
    /// `defparam u.W = 4, v.X = 1;` (`Defparam`、§23.10.1。構文のみ、M2)。
    Defparam
);
impl<'t> Defparam<'t> {
    /// 項目を順に。
    pub fn assigns(self) -> impl Iterator<Item = DefparamAssign<'t>> + 't {
        children_as(self.0, SyntaxKind::DefparamAssign)
    }
}

ast_node!(
    /// `defparam` の 1 項目 `u.W = 4` (`DefparamAssign`)。
    DefparamAssign
);
impl<'t> DefparamAssign<'t> {
    /// 左辺 (階層名)。
    pub fn lhs(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 値。
    pub fn rhs(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 1)
    }
}

// ------------------------------------------------------------------------------------------------
// インスタンス (§23.3) とゲート (§28)
// ------------------------------------------------------------------------------------------------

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
    pub fn param_values(self) -> Option<ParamValueAssign<'t>> {
        children_as(self.0, SyntaxKind::ParamValueAssign).next()
    }
    /// 遅延 `foo #5 u (...)` (UDP のインスタンスの形。モジュールなら sema が誤りにする)。
    pub fn delay(self) -> Option<Delay<'t>> {
        children_as(self.0, SyntaxKind::Delay).next()
    }
    /// 駆動強度 (UDP のインスタンスの形)。
    pub fn strength(self) -> Option<NodeRef<'t>> {
        self.0.child_of_kind(SyntaxKind::DriveStrength)
    }
    /// インスタンスを順に。
    pub fn instances(self) -> impl Iterator<Item = HierInstance<'t>> + 't {
        children_as(self.0, SyntaxKind::HierInstance)
    }
}

ast_node!(
    /// パラメータの上書き `#(4)`、`#(.W(4))` (`ParamValueAssign`、§23.10.2)。
    ParamValueAssign
);
impl<'t> ParamValueAssign<'t> {
    /// 接続を順に。
    pub fn connections(self) -> impl Iterator<Item = Connection<'t>> + 't {
        child_connections(self.0)
    }
}

ast_node!(
    /// 1 つのインスタンス (`HierInstance`)。
    HierInstance
);
impl<'t> HierInstance<'t> {
    /// インスタンスの名前 (UDP のインスタンスでは省略されうる)。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// インスタンスの配列の次元 (§23.3.3.5。構文のみ、M2)。
    pub fn array(self) -> Option<InstanceArray<'t>> {
        children_as(self.0, SyntaxKind::InstanceArray).next()
    }
    /// 接続を順に (`()` は 0 個、`(a, , b)` の空の接続を含む)。
    pub fn connections(self) -> impl Iterator<Item = Connection<'t>> + 't {
        child_connections(self.0)
    }
}

ast_node!(
    /// インスタンスの配列の次元 `[3:0]` (`InstanceArray`、§23.3.3.5)。
    InstanceArray
);
impl<'t> InstanceArray<'t> {
    /// 次元を順に。
    pub fn ranges(self) -> impl Iterator<Item = Range<'t>> + 't {
        children_as(self.0, SyntaxKind::Range)
    }
}

/// 接続 (ポートの接続、パラメータの値)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Connection<'t> {
    /// 位置指定 `a`、空 ``
    Ordered(OrderedConnection<'t>),
    /// 名前付き `.a(x)`
    Named(NamedConnection<'t>),
}

impl<'t> AstNode<'t> for Connection<'t> {
    fn cast(node: NodeRef<'t>) -> Option<Self> {
        match node.kind() {
            SyntaxKind::OrderedConnection => Some(Connection::Ordered(OrderedConnection(node))),
            SyntaxKind::NamedConnection => Some(Connection::Named(NamedConnection(node))),
            _ => None,
        }
    }
    fn syntax(self) -> NodeRef<'t> {
        match self {
            Connection::Ordered(c) => c.0,
            Connection::Named(c) => c.0,
        }
    }
}

/// 子の接続を順に。
fn child_connections<'t>(n: NodeRef<'t>) -> impl Iterator<Item = Connection<'t>> + 't {
    n.child_nodes().filter_map(Connection::cast)
}

ast_node!(
    /// 位置指定の接続 (`OrderedConnection`)。
    OrderedConnection
);
impl<'t> OrderedConnection<'t> {
    /// 式。空の接続は `None`。
    pub fn expr(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 空の接続 (`u(a, , b)` の 2 番目) なら `true`。
    pub fn is_empty(self) -> bool {
        expr_slots(self.0).next().is_none()
    }
}

ast_node!(
    /// 名前付きの接続 `.a(x)`、`.a()` (`NamedConnection`)。
    NamedConnection
);
impl<'t> NamedConnection<'t> {
    /// ポート・パラメータの名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// 式 (`.a()` は `None`)。
    pub fn expr(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// SystemVerilog の `.*`・`.a` (`UN`) なら `true`。
    pub fn is_unsupported(self) -> bool {
        has_unsupported(self.0)
    }
}

ast_node!(
    /// ゲートのインスタンス化 `and #5 g1 (y, a, b);` (`GateInstantiation`、§28。構文のみ、M2)。
    GateInstantiation
);
impl<'t> GateInstantiation<'t> {
    /// ゲートのキーワード (`and`、`bufif0` 等)。
    pub fn gate(self) -> Option<Keyword> {
        self.0
            .child_tokens()
            .next()
            .and_then(|t| t.kind().keyword())
    }
    /// 駆動強度。
    pub fn strength(self) -> Option<NodeRef<'t>> {
        self.0.child_of_kind(SyntaxKind::DriveStrength)
    }
    /// 遅延。
    pub fn delay(self) -> Option<Delay<'t>> {
        children_as(self.0, SyntaxKind::Delay).next()
    }
    /// インスタンスを順に。
    pub fn instances(self) -> impl Iterator<Item = GateInstance<'t>> + 't {
        children_as(self.0, SyntaxKind::GateInstance)
    }
}

ast_node!(
    /// ゲートの 1 インスタンス `g1 (y, a, b)` (`GateInstance`)。
    GateInstance
);
impl<'t> GateInstance<'t> {
    /// 名前 (省略可)。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// インスタンスの配列の次元。
    pub fn array(self) -> Option<InstanceArray<'t>> {
        children_as(self.0, SyntaxKind::InstanceArray).next()
    }
    /// 端子の式を順に (誤りの位置は `None`)。
    pub fn terminals(self) -> impl Iterator<Item = Option<Expr<'t>>> + 't {
        expr_slots(self.0)
    }
}

// ------------------------------------------------------------------------------------------------
// generate (§27。構文のみ、M2)
// ------------------------------------------------------------------------------------------------

ast_node!(
    /// `generate ... endgenerate` (`GenerateRegion`、§27.3)。
    GenerateRegion
);
impl<'t> GenerateRegion<'t> {
    /// 項目を順に。
    pub fn items(self) -> impl Iterator<Item = ModuleItem<'t>> + 't {
        child_items(self.0)
    }
}

ast_node!(
    /// generate のブロック `begin : name ... end` (`GenerateBlock`、§27.3)。
    GenerateBlock
);
impl<'t> GenerateBlock<'t> {
    /// ブロックの名前。
    pub fn label(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// 項目を順に。
    pub fn items(self) -> impl Iterator<Item = ModuleItem<'t>> + 't {
        child_items(self.0)
    }
}

ast_node!(
    /// ループの generate (`LoopGenerate`、§27.4)。
    LoopGenerate
);
impl<'t> LoopGenerate<'t> {
    /// `for (genvar i = 0; ...)` の `genvar` があれば `true`。この形は SystemVerilog なので
    /// (1364-2005 A.4.2)、パーサは `genvar` を `Unsupported` の子にして `UN0001` を出している。
    pub fn declares_genvar(self) -> bool {
        self.0.children_of_kind(SyntaxKind::Unsupported).any(|u| {
            u.child_tokens()
                .any(|t| t.kind() == TokenKind::Kw(Keyword::Genvar))
        })
    }
    /// 初期化の代入。
    pub fn init(self) -> Option<VariableAssign<'t>> {
        children_as(self.0, SyntaxKind::VariableAssign).next()
    }
    /// 条件。
    pub fn cond(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 更新の代入。
    pub fn step(self) -> Option<VariableAssign<'t>> {
        children_as(self.0, SyntaxKind::VariableAssign).nth(1)
    }
    /// 本体 (空の `;` は `None`)。
    pub fn body(self) -> Option<ModuleItem<'t>> {
        child_items(self.0).next()
    }
}

ast_node!(
    /// 条件の generate `if (c) ... else ...` (`IfGenerate`、§27.5)。
    IfGenerate
);
impl<'t> IfGenerate<'t> {
    /// 条件。
    pub fn cond(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 真の枝 (空の `;` は `None`)。
    pub fn then_item(self) -> Option<ModuleItem<'t>> {
        self.branch(false)
    }
    /// 偽の枝 (無い・空の `;` は `None`)。
    pub fn else_item(self) -> Option<ModuleItem<'t>> {
        self.branch(true)
    }
    /// `else` の前 (`false`) と後 (`true`) の枝。
    fn branch(self, after_else: bool) -> Option<ModuleItem<'t>> {
        let mut seen_else = false;
        for c in self.0.children() {
            if let Some(t) = c.into_token() {
                if t.kind() == TokenKind::Kw(Keyword::Else) {
                    seen_else = true;
                }
                continue;
            }
            if seen_else != after_else {
                continue;
            }
            if let Some(item) = c.into_node().and_then(ModuleItem::cast) {
                return Some(item);
            }
        }
        None
    }
}

ast_node!(
    /// case の generate (`CaseGenerate`、§27.5)。
    CaseGenerate
);
impl<'t> CaseGenerate<'t> {
    /// case の式。
    pub fn expr(self) -> Option<Expr<'t>> {
        nth_expr(self.0, 0)
    }
    /// 項目を順に。
    pub fn items(self) -> impl Iterator<Item = CaseGenerateItem<'t>> + 't {
        children_as(self.0, SyntaxKind::CaseGenerateItem)
    }
}

ast_node!(
    /// case の generate の項目 (`CaseGenerateItem`)。
    CaseGenerateItem
);
impl<'t> CaseGenerateItem<'t> {
    /// `default` の項目なら `true`。
    pub fn is_default(self) -> bool {
        self.0
            .child_tokens()
            .any(|t| t.kind() == TokenKind::Kw(Keyword::Default))
    }
    /// ラベルの式を順に。
    pub fn labels(self) -> impl Iterator<Item = Expr<'t>> + 't {
        super::expr::child_exprs(self.0)
    }
    /// 本体 (空の `;` は `None`)。
    pub fn body(self) -> Option<ModuleItem<'t>> {
        child_items(self.0).next()
    }
}

// ------------------------------------------------------------------------------------------------
// 関数・タスク (§13)
// ------------------------------------------------------------------------------------------------

/// 関数・タスクの宣言の子の、本体の宣言 ([`SyntaxKind::is_decl`] のノード。旧形式の引数の
/// `PortDecl` を含む)。
fn tf_decls<'t>(n: NodeRef<'t>) -> impl Iterator<Item = NodeRef<'t>> + 't {
    n.child_nodes().filter(|c| c.kind().is_decl())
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
        keyword_where(self.0, |k| k == Keyword::Automatic).is_some()
    }
    /// 戻り値の型 (`[7:0]`、`integer`、`signed [3:0]` 等。書いていなければ `None` = 1 ビット)。
    pub fn return_type(self) -> Option<DataType<'t>> {
        children_as(self.0, SyntaxKind::DataType).next()
    }
    /// ANSI 形式の引数の並び。
    pub fn ports(self) -> Option<TfPortList<'t>> {
        children_as(self.0, SyntaxKind::TfPortList).next()
    }
    /// 本体の宣言を順に (旧形式の引数の `PortDecl` を含む)。
    pub fn decls(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        tf_decls(self.0)
    }
    /// 本体の文を順に。
    pub fn stmts(self) -> impl Iterator<Item = Stmt<'t>> + 't {
        child_stmts(self.0)
    }
    /// SystemVerilog の構文 (`UN`) を含めば `true`。
    pub fn has_unsupported(self) -> bool {
        has_unsupported(self.0)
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
        keyword_where(self.0, |k| k == Keyword::Automatic).is_some()
    }
    /// ANSI 形式の引数の並び。
    pub fn ports(self) -> Option<TfPortList<'t>> {
        children_as(self.0, SyntaxKind::TfPortList).next()
    }
    /// 本体の宣言を順に (旧形式の引数の `PortDecl` を含む)。
    pub fn decls(self) -> impl Iterator<Item = NodeRef<'t>> + 't {
        tf_decls(self.0)
    }
    /// 本体の文を順に。
    pub fn stmts(self) -> impl Iterator<Item = Stmt<'t>> + 't {
        child_stmts(self.0)
    }
    /// SystemVerilog の構文 (`UN`) を含めば `true`。
    pub fn has_unsupported(self) -> bool {
        has_unsupported(self.0)
    }
}

ast_node!(
    /// 関数・タスクの ANSI 形式の引数の並び (`TfPortList`、A.2.7)。
    TfPortList
);
impl<'t> TfPortList<'t> {
    /// 引数を順に。
    pub fn items(self) -> impl Iterator<Item = TfPortItem<'t>> + 't {
        children_as(self.0, SyntaxKind::TfPortItem)
    }
}

ast_node!(
    /// 引数 1 個 `input [7:0] a` (`TfPortItem`、A.2.7)。
    TfPortItem
);
impl<'t> TfPortItem<'t> {
    /// 方向 (省いたものは `None`。§13.3: 前の引数を引き継ぎ、最初なら `input`)。
    pub fn direction(self) -> Option<Direction> {
        direction_of(self.0)
    }
    /// 型の部分。
    pub fn data_type(self) -> Option<DataType<'t>> {
        children_as(self.0, SyntaxKind::DataType).next()
    }
    /// 名前。
    pub fn name(self) -> Option<TokenRef<'t>> {
        ident_token(self.0)
    }
    /// unpacked 次元を順に。
    pub fn dims(self) -> impl Iterator<Item = Range<'t>> + 't {
        children_as(self.0, SyntaxKind::Range)
    }
    /// SystemVerilog の構文 (`UN`) を含めば `true`。
    pub fn has_unsupported(self) -> bool {
        has_unsupported(self.0)
    }
}
