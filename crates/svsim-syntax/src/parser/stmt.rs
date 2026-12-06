//! 文とタイミング制御のパース (IEEE 1800-2023 §9, §10.4, §10.6, §12, §13, §15.5、M1-T6a)。
//!
//! 文法は Annex A.6 の Verilog (1364-2005) の部分:
//! - A.6.4 statement_or_null / statement_item: 代入 (§10.4)、手続き的連続代入 (§10.6)、`if` (§12.4)、
//!   `case`/`casez`/`casex` (§12.5)、ループ (§12.7)、ブロック (§9.3)、タイミング制御付きの文 (§9.4)、
//!   `wait` (§9.4.3)、`disable` (§9.6.2)、名前付きイベントの起動 `->` (§15.5.1)、
//!   サブルーチン呼び出し (§13、A.6.9)。
//! - A.6.5 タイミング制御: `#delay` (§9.4.1)、`@(...)`/`@name`/`@*`/`@(*)` (§9.4.2)、
//!   代入内の `repeat (n) @(...)` (§9.4.5)。
//!
//! # 木の形
//! 子の並びは `syntax_kind.rs` の各列挙子の doc のとおり。補足:
//! - 文の前置の属性 `(* ... *)` (§5.12、A.6.4 の `{attribute_instance}`) はその文のノードの先頭の子。
//! - `@*`、`@(*)`、`@( * )`、`@ (*)` はすべて `ImplicitEventControl` (§9.4.2.2)。`@` の直後の
//!   `(` `*` `)` は属性にしない (R-6)。
//! - `@(...)` の項目は、辺の指定が無くても `EventExpr` で包む (`@(a, b)` は `EventExpr` 2 つ)。
//!   `@ev`・`@a.b` は `EventControl` の子が `NameExpr`/`HierNameExpr` (`EventExpr` で包まない)。
//! - 代入内のタイミング制御は `Delay`・`EventControl`・`ImplicitEventControl`・`RepeatEventControl`。
//!   ノンブロッキング代入の代入内イベント制御・`repeat` の形も構文としては受ける
//!   (実行しないものの `UN` は sema/mirgen が出す。plan.md §1.3、N-11)。
//!
//! # SystemVerilog の構文 (`UN0001`、M3 以降)
//! - 文の頭の SystemVerilog のキーワード (`return`・`break`・`continue`・`do`・`foreach`・`assert` 等、
//!   `void'(...)`、`##`、`@@`、`->>`、前置の `++`/`--`) は、文 1 つ分を `Unsupported` ノードにする。
//! - 文のラベル `name: stmt` と、`unique`/`unique0`/`priority` の付いた `if`/`case` は、中の文を普通に
//!   読み、全体を `Unsupported` ノードで包む (後続の回復をよくするため)。
//! - `fork ... join_any`/`join_none` (M7) は `ParBlock` のまま、閉じのキーワードを `Unsupported` ノードにする。
//!   `end : name` のラベルも `Unsupported` ノード (ブロックの子)。
//! - 名前の無いブロックの中の宣言 (1364-2005 では名前付きブロックだけに書ける、A.6.3) は
//!   宣言を `Unsupported` ノードで包む。
//! - 利用者定義の型の変数の宣言 `T x;` (§6.18。`Ident Ident` で始まり `;`・`=`・`,` が続く) は
//!   宣言 1 つを `Unsupported` ノードにする (ブロック、関数・タスクの本体)。
//! - 代入演算子 `a += b;`、後置の `a++;` は文全体を `Unsupported` にする。
//! - `for` の中の SystemVerilog の形 (初期化での宣言、複数の初期化・更新、空の部分、`i++`) は
//!   その部分を `Unsupported` ノードにする。
//!
//! # 入れ子の深さ
//! 本体に文を持つ文 (ブロック、`if`、`case`、ループ、タイミング制御付きの文、`wait`、ラベル付きの文) を
//! 1 段ごとに [`Parser::nested`] で包む (`max_nesting`、R-7)。単純な文 (代入・呼び出し 等) は数えない。
//! 上限を超えた文は `nested` が `Error` ノードにする (`SY0003`。`if` なら続く `else` の枝も含める)。
//! `else if` の連鎖 (§12.4 if-else-if) は連鎖全体で 1 段に数える (`if_body` がループで読む。
//! 木は入れ子の `IfStmt` のまま)。
//!
//! 再帰の経路 (`statement` → `stmt_after_attrs` → `compound` → `nested` → 各文の本体 → `statement`) の
//! フレームを小さく保つため、各文の本体とまれな経路は `#[inline(never)]` の別関数に出してある。

use super::{CompletedMarker, Marker, Parser, TokenSet, attr, expr, is_assign_op, sync, types};
use crate::keywords::Keyword;
use crate::syntax_kind::SyntaxKind;
use crate::token::{Punct, TokenFlags, TokenKind};

// ------------------------------------------------------------------------------------------------
// 同期集合
// ------------------------------------------------------------------------------------------------

/// モジュール項目だけを始めるキーワード (文・ブロックの中の宣言にはならないもの)。
/// ブロックの中でこれを見たら、ブロックの閉じ忘れとして扱う。
const ITEM_ONLY: TokenSet = TokenSet::keywords(&[
    Keyword::Initial,
    Keyword::Always,
    Keyword::AlwaysFf,
    Keyword::AlwaysComb,
    Keyword::AlwaysLatch,
    Keyword::Final,
    Keyword::Function,
    Keyword::Task,
    Keyword::Generate,
    Keyword::Defparam,
    Keyword::Specify,
    Keyword::Specparam,
    Keyword::Input,
    Keyword::Output,
    Keyword::Inout,
]);

/// ブロック・`case` の項目の並びを終える位置 (この手前で止まる)。
const BLOCK_STOP: TokenSet = sync::BLOCK_END.union(sync::TOP_START).union(ITEM_ONLY);

/// ブロックの中の宣言を始めるキーワード (回復で止まる位置に使う)。
const DECL_KW: TokenSet = TokenSet::keywords(&[
    Keyword::Reg,
    Keyword::Integer,
    Keyword::Time,
    Keyword::Real,
    Keyword::Realtime,
    Keyword::Event,
    Keyword::Parameter,
    Keyword::Localparam,
]);

/// 文の中の回復で止まる位置 (この手前で止まる)。`else` は `if` の続きなので止まる。
const STMT_STOP: TokenSet = BLOCK_STOP
    .union(sync::STMT_START)
    .union(DECL_KW)
    .with(TokenKind::Kw(Keyword::Else));

/// 括弧の中の式 (`if (...)` 等) の回復で止まる位置。
const COND_STOP: TokenSet = STMT_STOP.union(TokenSet::puncts(&[Punct::RParen, Punct::Semi]));

/// イベント式の項目の回復で止まる位置。
const EVENT_STOP: TokenSet = COND_STOP
    .union(TokenSet::puncts(&[Punct::Comma]))
    .with(TokenKind::Kw(Keyword::Or));

/// `case` の項目のラベルの回復で止まる位置。
const LABEL_STOP: TokenSet =
    STMT_STOP.union(TokenSet::puncts(&[Punct::Colon, Punct::Comma, Punct::Semi]));

/// `for` の括弧の中の回復で止まる位置。
const FOR_STOP: TokenSet = STMT_STOP.union(TokenSet::puncts(&[Punct::Semi, Punct::RParen]));

// ------------------------------------------------------------------------------------------------
// 入口
// ------------------------------------------------------------------------------------------------

/// 文を始める (Verilog の) キーワードなら `true` (A.6.4 statement_item)。
fn is_stmt_keyword(k: Keyword) -> bool {
    use Keyword as K;
    matches!(
        k,
        K::Begin
            | K::Fork
            | K::If
            | K::Case
            | K::Casez
            | K::Casex
            | K::For
            | K::While
            | K::Repeat
            | K::Forever
            | K::Wait
            | K::Disable
            | K::Assign
            | K::Deassign
            | K::Force
            | K::Release
    )
}

/// 文の頭に来て `UN` で回復する SystemVerilog のキーワードなら `true`。
fn is_sv_stmt_keyword(k: Keyword) -> bool {
    use Keyword as K;
    matches!(
        k,
        K::Return
            | K::Break
            | K::Continue
            | K::Do
            | K::Foreach
            | K::Assert
            | K::Assume
            | K::Cover
            | K::Restrict
            | K::Expect
            | K::Randcase
            | K::Randsequence
            | K::Void
            | K::WaitOrder
            | K::Unique
            | K::Unique0
            | K::Priority
    )
}

/// 次のトークンが文 (statement_or_null。属性 `(*`、`;` を含む) を始めうるなら `true`。
///
/// 識別子 (代入・呼び出し)、システム名、`{` (連結の左辺)、`;`、`#`、`@`、`->`、属性 `(*`、
/// 文のキーワード (`begin`・`if`・`assign` 等)、および `UN` で回復する SystemVerilog の文の始まり
/// (`return`、`##`、`++` 等)。宣言のキーワード (`reg` 等) とブロックの終わりは含まない。
/// `assign` はモジュール項目 (連続代入) と区別しないので、呼び出し側が文脈で判断する。
pub fn at_stmt_start(p: &Parser<'_>) -> bool {
    match p.current() {
        TokenKind::Ident | TokenKind::EscapedIdent | TokenKind::SystemIdent => true,
        TokenKind::Punct(
            Punct::Semi
            | Punct::LBrace
            | Punct::ApostropheLBrace
            | Punct::Hash
            | Punct::HashHash
            | Punct::At
            | Punct::AtAt
            | Punct::MinusGt
            | Punct::MinusGtGt
            | Punct::PlusPlus
            | Punct::MinusMinus,
        ) => true,
        TokenKind::Punct(Punct::LParen) => attr::at_attribute(p),
        TokenKind::Kw(k) => is_stmt_keyword(k) || is_sv_stmt_keyword(k),
        _ => false,
    }
}

/// 文 1 つ (A.6.4 statement_or_null。前置の属性を含む) を読み、そのノードを返す。
///
/// 必ずノードを 1 つ返す。文を始められないトークンなら `SY0001` を出して回復し、`Error` ノードを返す
/// (同期集合のトークン (`end`・`else`・`endmodule`・`reg` 等) の手前なら何も消費しない空の `Error` も
/// ありうる。ループで呼ぶ側は進んだことを確かめること)。
/// `initial`・`always`・関数・タスクの本体 (module.rs) から呼ぶ。
pub fn statement(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    let has_attrs = attr::attributes(p) > 0;
    stmt_after_attrs(p, m, has_attrs)
}

/// 属性を読んだ後の文。`m` は属性の前で開いたマーカ (文のノードになる)。
/// 関数・タスクの本体 (module.rs) も、属性を読んでから宣言か文かを決めるのでこれを呼ぶ。
pub(super) fn stmt_after_attrs(p: &mut Parser<'_>, m: Marker, has_attrs: bool) -> CompletedMarker {
    use Keyword as K;
    match p.current() {
        TokenKind::Punct(Punct::Semi) => {
            // A.6.4 statement_or_null ::= {attribute_instance} ;
            p.bump();
            m.complete(p, SyntaxKind::NullStmt)
        }
        TokenKind::Ident | TokenKind::EscapedIdent
            if p.nth_at(1, TokenKind::Punct(Punct::Colon)) =>
        {
            compound(p, m, has_attrs, labeled_body)
        }
        TokenKind::Ident
        | TokenKind::EscapedIdent
        | TokenKind::SystemIdent
        | TokenKind::Punct(Punct::LBrace | Punct::ApostropheLBrace) => assign_or_call(p, m),
        TokenKind::Punct(Punct::Hash | Punct::At) => compound(p, m, has_attrs, timing_body),
        TokenKind::Punct(Punct::MinusGt) => simple(p, m, trigger_body),
        TokenKind::Kw(K::Begin) => compound(p, m, has_attrs, seq_block_body),
        TokenKind::Kw(K::Fork) => compound(p, m, has_attrs, par_block_body),
        TokenKind::Kw(K::If) => compound(p, m, has_attrs, if_body),
        TokenKind::Kw(K::Case | K::Casez | K::Casex) => compound(p, m, has_attrs, case_body),
        TokenKind::Kw(K::For) => compound(p, m, has_attrs, for_body),
        TokenKind::Kw(K::While) => compound(p, m, has_attrs, while_body),
        TokenKind::Kw(K::Repeat) => compound(p, m, has_attrs, repeat_body),
        TokenKind::Kw(K::Forever) => compound(p, m, has_attrs, forever_body),
        TokenKind::Kw(K::Wait) => compound(p, m, has_attrs, wait_body),
        TokenKind::Kw(K::Disable) => simple(p, m, disable_body),
        TokenKind::Kw(K::Assign | K::Force) => simple(p, m, assign_force_body),
        TokenKind::Kw(K::Deassign | K::Release) => simple(p, m, deassign_release_body),
        _ => other_stmt(p, m, has_attrs),
    }
}

/// 本体に文を持つ文 (入れ子 1 段、R-7)。`f` は文の中身を読んで種類を返す。
/// 入れ子の上限を超えたら `nested` が作った `Error` ノードを返す (属性があればそれも `Error` で包む)。
fn compound(
    p: &mut Parser<'_>,
    m: Marker,
    has_attrs: bool,
    f: fn(&mut Parser<'_>) -> SyntaxKind,
) -> CompletedMarker {
    match p.nested(f) {
        Ok(kind) => m.complete(p, kind),
        Err(cm) => {
            if has_attrs {
                m.complete(p, SyntaxKind::Error)
            } else {
                m.abandon(p);
                cm
            }
        }
    }
}

/// 入れ子に数えない単純な文。
fn simple(p: &mut Parser<'_>, m: Marker, f: fn(&mut Parser<'_>) -> SyntaxKind) -> CompletedMarker {
    let kind = f(p);
    m.complete(p, kind)
}

/// 文の終わりの `;`。無ければ、次が行頭・同期点・ファイルの終わりなら挿入したことにし
/// (`SY0002`、plan.md §3.5 回復 1)、それ以外は `;` まで読み飛ばす (`SY0001`、回復 2)。
fn end_stmt(p: &mut Parser<'_>) {
    if p.eat_punct(Punct::Semi) {
        return;
    }
    if p.at_eof() || p.at_set(STMT_STOP) || p.nth_flags(0).contains(TokenFlags::AT_LINE_START) {
        p.expect_punct(Punct::Semi);
    } else {
        p.err_recover("expected `;`", STMT_STOP, sync::SEMI);
    }
}

/// 括弧の中の式 `( Expr )` (`if`・`while`・`repeat`・`wait`・`case`)。
fn paren_expr(p: &mut Parser<'_>) {
    p.expect_punct(Punct::LParen);
    let e = expr::expr(p);
    if e.is_none() {
        p.skip_until(COND_STOP, TokenSet::EMPTY);
    } else if !p.at_punct(Punct::RParen) && !p.at_eof() && !p.at_set(COND_STOP) {
        p.err_recover("expected `)`", COND_STOP, TokenSet::EMPTY);
    }
    p.expect_punct(Punct::RParen);
}

// ------------------------------------------------------------------------------------------------
// 代入と呼び出し (§10.4、§13、A.6.2、A.6.9)
// ------------------------------------------------------------------------------------------------

/// 左辺で始まる文: ブロッキング代入 `lv = [timing] e;` (§10.4.1)、ノンブロッキング代入
/// `lv <= [timing] e;` (§10.4.2)、サブルーチン呼び出しの文 `t(a);`、`t;`、`$display(...);` (A.6.9)。
#[inline(never)]
fn assign_or_call(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    let Some(lhs) = expr::lvalue(p) else {
        p.skip_until(STMT_STOP, sync::SEMI);
        return m.complete(p, SyntaxKind::Error);
    };
    let lhs_kind = lhs.marker.kind();
    let kind = match p.current() {
        TokenKind::Punct(Punct::Eq) => {
            p.bump();
            assign_rhs(p);
            SyntaxKind::BlockingAssignStmt
        }
        TokenKind::Punct(Punct::LtEq) => {
            p.bump();
            assign_rhs(p);
            SyntaxKind::NonblockingAssignStmt
        }
        k if is_assign_op(k) => {
            // §11.4.1 代入演算子 (SystemVerilog)。
            expr::unsupported_diag(p, "SystemVerilog assignment operator", "M3");
            p.bump();
            assign_rhs(p);
            SyntaxKind::Unsupported
        }
        _ if lhs_kind == SyntaxKind::Unsupported => {
            // `a++;` 等 (診断は式のパーサが出した)。
            end_stmt(p);
            SyntaxKind::Unsupported
        }
        _ if matches!(
            lhs_kind,
            SyntaxKind::CallExpr
                | SyntaxKind::SystemCallExpr
                | SyntaxKind::NameExpr
                | SyntaxKind::HierNameExpr
        ) =>
        {
            // A.6.9 subroutine_call_statement ::= subroutine_call ;
            end_stmt(p);
            SyntaxKind::CallStmt
        }
        k => {
            let found = super::describe_kind(k);
            p.error(format!("expected `=` or `<=`, found {found}"));
            // `;` ならこの文の終わりとして読む (それ以外は `;` まで読み飛ばす。診断は回復中なので出ない)。
            end_stmt(p);
            SyntaxKind::Error
        }
    };
    m.complete(p, kind)
}

/// 代入の `=`/`<=` の後: `[delay_or_event_control] expression ;` (A.6.2)。
fn assign_rhs(p: &mut Parser<'_>) {
    intra_timing(p);
    if expr::expr(p).is_none() {
        p.skip_until(
            STMT_STOP.with(TokenKind::Punct(Punct::Semi)),
            TokenSet::EMPTY,
        );
    }
    end_stmt(p);
}

/// 代入内のタイミング制御 (§9.4.5、A.6.5 delay_or_event_control):
/// `#d`、`@(...)`、`@*`、`repeat (n) @(...)`。無ければ何もしない。
fn intra_timing(p: &mut Parser<'_>) {
    match p.current() {
        TokenKind::Punct(Punct::Hash) => {
            expr::delay(p);
        }
        TokenKind::Punct(Punct::At) => {
            event_control(p);
        }
        TokenKind::Kw(Keyword::Repeat) => {
            // repeat ( expression ) event_control
            let m = p.start();
            p.bump();
            paren_expr(p);
            if p.at_punct(Punct::At) {
                event_control(p);
            } else {
                let found = super::describe_kind(p.current());
                p.error(format!("expected `@` after `repeat (...)`, found {found}"));
            }
            m.complete(p, SyntaxKind::RepeatEventControl);
        }
        _ => {}
    }
}

/// `for` の初期化・更新、手続き的連続代入の代入 `lv = e` (A.6.2 variable_assignment) を
/// `VariableAssign` ノードにする。SystemVerilog の形 (`i++`、`++i`、`i += 1`) は `Unsupported`。
fn variable_assign(p: &mut Parser<'_>, stop: TokenSet) -> CompletedMarker {
    let m = p.start();
    if matches!(
        p.current(),
        TokenKind::Punct(Punct::PlusPlus | Punct::MinusMinus)
    ) {
        // 前置の `++i` (診断は式のパーサが出す)。
        let _ = expr::expr(p);
        return m.complete(p, SyntaxKind::Unsupported);
    }
    let Some(lhs) = expr::lvalue(p) else {
        p.skip_until(stop, TokenSet::EMPTY);
        return m.complete(p, SyntaxKind::Error);
    };
    if is_assign_op(p.current()) {
        expr::unsupported_diag(p, "SystemVerilog assignment operator", "M3");
        p.bump();
        if expr::expr(p).is_none() {
            p.skip_until(stop, TokenSet::EMPTY);
        }
        return m.complete(p, SyntaxKind::Unsupported);
    }
    if lhs.marker.kind() == SyntaxKind::Unsupported && !p.at_punct(Punct::Eq) {
        // 後置の `i++`。
        return m.complete(p, SyntaxKind::Unsupported);
    }
    if !p.expect_punct(Punct::Eq) {
        p.skip_until(stop, TokenSet::EMPTY);
        return m.complete(p, SyntaxKind::VariableAssign);
    }
    if expr::expr(p).is_none() {
        p.skip_until(stop, TokenSet::EMPTY);
    }
    m.complete(p, SyntaxKind::VariableAssign)
}

/// `assign lv = e;` (§10.6.1) と `force lv = e;` (§10.6.2)。構文のみ (M2)。
fn assign_force_body(p: &mut Parser<'_>) -> SyntaxKind {
    let kind = if p.at_kw(Keyword::Assign) {
        SyntaxKind::ProcAssignStmt
    } else {
        SyntaxKind::ForceStmt
    };
    p.bump();
    variable_assign(p, STMT_STOP.with(TokenKind::Punct(Punct::Semi)));
    end_stmt(p);
    kind
}

/// `deassign lv;` (§10.6.1) と `release lv;` (§10.6.2)。構文のみ (M2)。
fn deassign_release_body(p: &mut Parser<'_>) -> SyntaxKind {
    let kind = if p.at_kw(Keyword::Deassign) {
        SyntaxKind::DeassignStmt
    } else {
        SyntaxKind::ReleaseStmt
    };
    p.bump();
    target_and_semi(p);
    kind
}

/// `disable name;` (§9.6.2)。構文のみ (M2)。`disable fork;` (§9.6.3) は SystemVerilog。
fn disable_body(p: &mut Parser<'_>) -> SyntaxKind {
    if p.nth_at(1, TokenKind::Kw(Keyword::Fork)) {
        expr::unsupported_diag(p, "SystemVerilog `disable fork`", "M7");
        p.bump();
        p.bump();
        end_stmt(p);
        return SyntaxKind::Unsupported;
    }
    p.bump();
    target_and_semi(p);
    SyntaxKind::DisableStmt
}

/// `-> ev;` (§15.5.1)。
fn trigger_body(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump();
    target_and_semi(p);
    SyntaxKind::EventTriggerStmt
}

/// 対象 (左辺・名前) と `;`。
fn target_and_semi(p: &mut Parser<'_>) {
    if expr::lvalue(p).is_none() {
        p.skip_until(
            STMT_STOP.with(TokenKind::Punct(Punct::Semi)),
            TokenSet::EMPTY,
        );
    }
    end_stmt(p);
}

// ------------------------------------------------------------------------------------------------
// タイミング制御 (§9.4、A.6.5)
// ------------------------------------------------------------------------------------------------

/// タイミング制御付きの文 `#d stmt`、`@(...) stmt` (A.6.5 procedural_timing_control_statement)。
#[inline(never)]
fn timing_body(p: &mut Parser<'_>) -> SyntaxKind {
    if p.at_punct(Punct::Hash) {
        expr::delay(p);
    } else {
        event_control(p);
    }
    statement(p);
    SyntaxKind::TimingControlStmt
}

/// イベント制御 (§9.4.2、A.6.5 event_control) を読む。次が `@` のときに呼ぶ。
///
/// - `@*`、`@(*)` (`(` `*` `)` の間の空白は問わない) → `ImplicitEventControl` (§9.4.2.2。属性にしない)。
/// - `@( event_expression )` → `EventControl` (項目は `EventExpr`、区切りは `or` か `,`)。
/// - `@name`、`@a.b` → `EventControl` (子は `NameExpr`/`HierNameExpr`)。
pub fn event_control(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    p.bump(); // @
    if p.at_punct(Punct::Star) {
        p.bump();
        return m.complete(p, SyntaxKind::ImplicitEventControl);
    }
    if p.at_punct(Punct::LParen)
        && p.nth_at(1, TokenKind::Punct(Punct::Star))
        && p.nth_at(2, TokenKind::Punct(Punct::RParen))
    {
        p.bump();
        p.bump();
        p.bump();
        return m.complete(p, SyntaxKind::ImplicitEventControl);
    }
    match p.current() {
        TokenKind::Punct(Punct::LParen) => {
            p.bump();
            loop {
                event_expr(p);
                if !(p.eat_kw(Keyword::Or) || p.eat_punct(Punct::Comma)) {
                    break;
                }
            }
            if !p.at_punct(Punct::RParen) && !p.at_eof() && !p.at_set(COND_STOP) {
                p.err_recover("expected `)`, `or` or `,`", COND_STOP, TokenSet::EMPTY);
            }
            p.expect_punct(Punct::RParen);
        }
        TokenKind::Ident | TokenKind::EscapedIdent => {
            event_name(p);
        }
        k => {
            let found = super::describe_kind(k);
            p.error(format!(
                "expected an event expression after `@`, found {found}"
            ));
        }
    }
    m.complete(p, SyntaxKind::EventControl)
}

/// `@` の直後の名前 `ev`、`a.b.ev` (A.6.5 hierarchical_event_identifier) を
/// `NameExpr`/`HierNameExpr` にする (関数呼び出しとしては読まない)。
fn event_name(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump();
    let mut hier = false;
    while p.at_punct(Punct::Dot) && matches!(p.nth(1), TokenKind::Ident | TokenKind::EscapedIdent) {
        p.bump();
        p.bump();
        hier = true;
    }
    let kind = if hier {
        SyntaxKind::HierNameExpr
    } else {
        SyntaxKind::NameExpr
    };
    p.complete_expr(m, kind, 0);
}

/// イベント式の 1 項目 `[posedge | negedge | edge] expression [iff expression]` (A.6.5 event_expression)
/// を `EventExpr` にする。`edge` (1800-2005 以降) と `iff` は SystemVerilog (`UN`)。
fn event_expr(p: &mut Parser<'_>) {
    let m = p.start();
    match p.current() {
        TokenKind::Kw(Keyword::Posedge | Keyword::Negedge) => p.bump(),
        TokenKind::Kw(Keyword::Edge) => {
            expr::unsupported_diag(p, "SystemVerilog `edge` event", "M3");
            p.bump();
        }
        _ => {}
    }
    if expr::expr(p).is_none() {
        p.skip_until(EVENT_STOP, TokenSet::EMPTY);
    }
    if p.at_kw(Keyword::Iff) {
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog `iff` in an event expression", "M3");
        p.bump();
        if expr::expr(p).is_none() {
            p.skip_until(EVENT_STOP, TokenSet::EMPTY);
        }
        u.complete(p, SyntaxKind::Unsupported);
    }
    m.complete(p, SyntaxKind::EventExpr);
}

/// `wait (c) stmt` (§9.4.3)。`wait fork;` (§9.6.1) は SystemVerilog。
#[inline(never)]
fn wait_body(p: &mut Parser<'_>) -> SyntaxKind {
    if p.nth_at(1, TokenKind::Kw(Keyword::Fork)) {
        expr::unsupported_diag(p, "SystemVerilog `wait fork`", "M7");
        p.bump();
        p.bump();
        end_stmt(p);
        return SyntaxKind::Unsupported;
    }
    p.bump();
    paren_expr(p);
    statement(p);
    SyntaxKind::WaitStmt
}

// ------------------------------------------------------------------------------------------------
// 条件と case (§12.4、§12.5)
// ------------------------------------------------------------------------------------------------

/// `if (c) s [else s]` (§12.4)。`else` は近い方の `if` に付く (§12.4 の曖昧さの解消)。
///
/// `else if` の連鎖 (§12.4 if-else-if) は再帰せずループで読み、入れ子の深さ (`max_nesting`) に
/// 数えない (長い連鎖で SY0003 にならないように)。木の形は再帰で読んだ場合と同じく、`else` の後の
/// `if` を入れ子の `IfStmt` にする (開いたマーカを積んで、最後に内側から閉じる)。
/// `else` と `if` の間に属性がある形 (`else (* a *) if`) は普通の文として再帰で読む。
#[inline(never)]
fn if_body(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(); // if
    paren_expr(p);
    statement(p);
    let mut chain: Vec<Marker> = Vec::new();
    while p.eat_kw(Keyword::Else) {
        if !p.at_kw(Keyword::If) {
            statement(p);
            break;
        }
        // else if: 内側の IfStmt を開き、同じ深さで続きを読む。
        chain.push(p.start());
        p.bump(); // if
        paren_expr(p);
        statement(p);
    }
    while let Some(m) = chain.pop() {
        m.complete(p, SyntaxKind::IfStmt);
    }
    SyntaxKind::IfStmt
}

/// `case`/`casez`/`casex` (§12.5、A.6.7 case_statement)。項目は 1 つ以上 (A.6.7)。
/// `case (...) inside`/`matches` (§12.5.4、§12.6) は SystemVerilog。
#[inline(never)]
fn case_body(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(); // case / casez / casex
    paren_expr(p);
    if matches!(
        p.current(),
        TokenKind::Kw(Keyword::Inside | Keyword::Matches)
    ) {
        sv_case_rest(p);
        return SyntaxKind::Unsupported;
    }
    let mut items = 0u32;
    while !p.at_eof() && !p.at_set(BLOCK_STOP) && !at_continuous_only_assign(p) {
        let before = p.token_pos();
        case_item(p);
        items += 1;
        if p.token_pos() == before {
            p.err_and_bump("expected a case item");
        }
    }
    if items == 0 && p.at_kw(Keyword::Endcase) {
        p.error("a case statement needs at least one case item");
    }
    p.expect_kw(Keyword::Endcase);
    SyntaxKind::CaseStmt
}

/// `case (...) inside`/`matches` の残り: `UN0001` を出して `endcase` まで読む。
#[inline(never)]
fn sv_case_rest(p: &mut Parser<'_>) {
    expr::unsupported_diag(p, "SystemVerilog `case ... inside`/`matches`", "M3");
    let m = p.start();
    while !p.at_eof() && !p.at_kw(Keyword::Endcase) {
        let before = p.token_pos();
        p.skip_balanced();
        if p.token_pos() == before {
            break;
        }
    }
    m.complete(p, SyntaxKind::Unsupported);
    p.expect_kw(Keyword::Endcase);
}

/// case の項目 (A.6.7 case_item): `expr {, expr} : stmt` または `default [:] stmt`。
fn case_item(p: &mut Parser<'_>) {
    let m = p.start();
    if p.eat_kw(Keyword::Default) {
        p.eat_punct(Punct::Colon);
    } else {
        loop {
            if expr::expr(p).is_none() {
                p.skip_until(LABEL_STOP, TokenSet::EMPTY);
            }
            if !p.eat_punct(Punct::Comma) {
                break;
            }
        }
        if !p.eat_punct(Punct::Colon) {
            let found = super::describe_kind(p.current());
            p.error(format!(
                "expected `:` after the case item labels, found {found}"
            ));
            if !at_stmt_start(p) {
                p.skip_until(LABEL_STOP, sync::SEMI);
                if !p.eat_punct(Punct::Colon) {
                    m.complete(p, SyntaxKind::CaseItem);
                    return;
                }
            }
        }
    }
    statement(p);
    m.complete(p, SyntaxKind::CaseItem);
}

// ------------------------------------------------------------------------------------------------
// ループ (§12.7)
// ------------------------------------------------------------------------------------------------

/// `for (init; cond; step) stmt` (§12.7.1、A.6.8)。
#[inline(never)]
fn for_body(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump(); // for
    p.expect_punct(Punct::LParen);
    for_init(p);
    p.expect_punct(Punct::Semi);
    // 条件
    if p.at_punct(Punct::Semi) {
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog `for` without a condition", "M3");
        u.complete(p, SyntaxKind::Unsupported);
    } else if expr::expr(p).is_none() {
        p.skip_until(FOR_STOP, TokenSet::EMPTY);
    }
    p.expect_punct(Punct::Semi);
    for_step(p);
    if !p.at_punct(Punct::RParen) && !p.at_eof() && !p.at_set(STMT_STOP) {
        p.err_recover("expected `)`", FOR_STOP, TokenSet::EMPTY);
    }
    p.expect_punct(Punct::RParen);
    statement(p);
    SyntaxKind::ForStmt
}

/// `for` の初期化 (1364-2005 A.6.8: variable_assignment 1 つ)。SystemVerilog の宣言付き・複数・空は `UN`。
fn for_init(p: &mut Parser<'_>) {
    let k = p.current();
    if k == TokenKind::Punct(Punct::Semi) {
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog `for` without an initialization", "M3");
        u.complete(p, SyntaxKind::Unsupported);
        return;
    }
    // 型のキーワード (`int`、`integer`、`reg`、`logic` 等) で始まる宣言 (§12.7.1)。
    let is_decl = matches!(
        k,
        TokenKind::Kw(Keyword::Var | Keyword::Automatic | Keyword::Static)
    ) || types::at_decl_start(p);
    if is_decl {
        p.unsupported(
            "SystemVerilog declaration in a `for` initialization",
            "M3",
            FOR_STOP,
            TokenSet::EMPTY,
        );
        return;
    }
    let stop = FOR_STOP.with(TokenKind::Punct(Punct::Comma));
    variable_assign(p, stop);
    sv_more_assigns(p, stop);
}

/// `for` の更新 (1364-2005: variable_assignment 1 つ)。SystemVerilog の `i++`・複数・空は `UN`。
fn for_step(p: &mut Parser<'_>) {
    if p.at_punct(Punct::RParen) {
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog `for` without a step", "M3");
        u.complete(p, SyntaxKind::Unsupported);
        return;
    }
    let stop = FOR_STOP.with(TokenKind::Punct(Punct::Comma));
    variable_assign(p, stop);
    sv_more_assigns(p, stop);
}

/// `for` の初期化・更新の 2 つ目以降の代入 (`, j = 0`) は SystemVerilog (§12.7.1)。
fn sv_more_assigns(p: &mut Parser<'_>, stop: TokenSet) {
    if !p.at_punct(Punct::Comma) {
        return;
    }
    let u = p.start();
    expr::unsupported_diag(
        p,
        "SystemVerilog multiple assignments in a `for` loop",
        "M3",
    );
    while p.eat_punct(Punct::Comma) {
        variable_assign(p, stop);
    }
    u.complete(p, SyntaxKind::Unsupported);
}

/// `while (c) stmt` (§12.7.3)。
#[inline(never)]
fn while_body(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump();
    paren_expr(p);
    statement(p);
    SyntaxKind::WhileStmt
}

/// `repeat (n) stmt` (§12.7.2)。
#[inline(never)]
fn repeat_body(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump();
    paren_expr(p);
    statement(p);
    SyntaxKind::RepeatStmt
}

/// `forever stmt` (§12.7.2)。
#[inline(never)]
fn forever_body(p: &mut Parser<'_>) -> SyntaxKind {
    p.bump();
    statement(p);
    SyntaxKind::ForeverStmt
}

// ------------------------------------------------------------------------------------------------
// ブロック (§9.3)
// ------------------------------------------------------------------------------------------------

/// `begin [: name] {decl} {stmt} end` (§9.3.1、A.6.3 seq_block)。
#[inline(never)]
fn seq_block_body(p: &mut Parser<'_>) -> SyntaxKind {
    block_body(p, false);
    SyntaxKind::SeqBlock
}

/// `fork [: name] {decl} {stmt} join` (§9.3.2、A.6.3 par_block)。
#[inline(never)]
fn par_block_body(p: &mut Parser<'_>) -> SyntaxKind {
    block_body(p, true);
    SyntaxKind::ParBlock
}

/// ブロックの中身。`par` なら `fork ... join`。
fn block_body(p: &mut Parser<'_>, par: bool) {
    p.bump(); // begin / fork
    let named = if p.eat_punct(Punct::Colon) {
        p.expect_ident();
        true
    } else {
        false
    };
    let mut seen_stmt = false;
    loop {
        if p.at_eof()
            || p.at_set(BLOCK_STOP)
            || (par && p.at_kw(Keyword::JoinAny))
            || (par && p.at_kw(Keyword::JoinNone))
            || at_continuous_only_assign(p)
        {
            break;
        }
        let before = p.token_pos();
        let m = p.start();
        let has_attrs = attr::attributes(p) > 0;
        if at_block_decl_start(p) {
            block_decl(p, m, named, seen_stmt);
        } else if at_user_type_decl(p) {
            user_type_decl(p, m);
        } else {
            stmt_after_attrs(p, m, has_attrs);
            seen_stmt = true;
        }
        if p.token_pos() == before {
            p.err_and_bump("expected a statement");
        }
    }
    if !par {
        p.expect_kw(Keyword::End);
    } else if p.at_kw(Keyword::JoinAny) || p.at_kw(Keyword::JoinNone) {
        // §9.3.2 join_any / join_none (M7)。
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog `join_any`/`join_none`", "M7");
        p.bump();
        u.complete(p, SyntaxKind::Unsupported);
    } else {
        p.expect_kw(Keyword::Join);
    }
    if p.at_punct(Punct::Colon) {
        // §9.3.4 `end : name` (SystemVerilog)。
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog block end label", "M3");
        p.bump();
        p.expect_ident();
        u.complete(p, SyntaxKind::Unsupported);
    }
}

/// 連続代入 (§10.3、A.6.1 continuous_assign) にしかならない `assign` で始まるなら `true`。
///
/// 手続き的連続代入 (§10.6.1、A.6.2 procedural_continuous_assignment ::= assign variable_assignment) は
/// 駆動強度・遅延を持てず、代入も 1 つだけなので、次のどれかなら文ではなくモジュール項目である:
/// - `assign (strong0, ...)` (駆動強度)、
/// - `assign #...` (遅延)、
/// - `assign a = b, c = d;` (`;` までの間に括弧の外の `,` がある。先読みは [`ASSIGN_LOOKAHEAD`] 個まで)。
///
/// 文の並び (ブロック、`case` の項目、関数・タスクの本体) を読むループが、閉じのキーワード
/// (`end`・`endcase`・`endtask`・`endfunction`) の書き忘れとみなしてそこで止まるのに使う (M1-T6c)。
/// 普通の `assign a = b;` は行頭であっても文として読む (手続き的連続代入として合法なので)。
pub(super) fn at_continuous_only_assign(p: &Parser<'_>) -> bool {
    if !p.at_kw(Keyword::Assign) {
        return false;
    }
    match p.nth(1) {
        TokenKind::Punct(Punct::Hash) => return true,
        TokenKind::Punct(Punct::LParen) if super::module::is_strength_kw(p.nth(2)) => return true,
        _ => {}
    }
    let mut depth = 0u32;
    for n in 1..=ASSIGN_LOOKAHEAD {
        match p.nth(n) {
            TokenKind::Eof | TokenKind::Punct(Punct::Semi) => return false,
            TokenKind::Punct(
                Punct::LParen | Punct::LBracket | Punct::LBrace | Punct::ApostropheLBrace,
            ) => depth += 1,
            TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace) => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            TokenKind::Punct(Punct::Comma) if depth == 0 => return true,
            k if BLOCK_STOP.contains(k) => return false,
            _ => {}
        }
    }
    false
}

/// [`at_continuous_only_assign`] の `,` を探す先読みの上限 (トークン数)。
const ASSIGN_LOOKAHEAD: usize = 64;

/// ブロック・関数・タスクの本体の宣言を始めるなら `true` (`UN` で回復するものを含む)。
/// 関数・タスクの本体 (module.rs) からも使う。
pub(super) fn at_block_decl_start(p: &Parser<'_>) -> bool {
    types::at_decl_start(p)
        || matches!(
            p.current(),
            TokenKind::Kw(Keyword::Automatic | Keyword::Static | Keyword::Const)
        )
}

/// 手続きの中 (ブロック・関数・タスクの本体) に書けない宣言 (ネット・`genvar`) を始めるなら `true`
/// (1364-2005 A.2.8 block_item_declaration、A.2.6/A.2.7 function/task_item_declaration、
/// 1800-2023 A.2.8)。
pub(super) fn is_non_procedural_decl(k: TokenKind) -> bool {
    types::is_net_type(k) || k == TokenKind::Kw(Keyword::Genvar)
}

/// ブロックの中の宣言 (A.2.8 block_item_declaration)。`m` は属性の前で開いたマーカ。
/// 関数・タスクの本体 (A.2.6 function_item_declaration、A.2.7 task_item_declaration) の宣言も
/// これで読む (`named == true`)。
///
/// - 文の後の宣言は誤り (A.6.3、A.2.6、A.2.7: 宣言は文より前)。`SY0001` を出して `Error` で包む。
/// - ネット・`genvar` の宣言は書けない。`SY0001` を出して `Error` で包む。
/// - `automatic`/`static`/`const` で始まる宣言は SystemVerilog (`UN`)。
/// - 名前の無いブロックの中の宣言は SystemVerilog (1364-2005 A.6.3。`UN` を出して `Unsupported` で包む)。
#[inline(never)]
pub(super) fn block_decl(p: &mut Parser<'_>, m: Marker, named: bool, seen_stmt: bool) {
    let k = p.current();
    if seen_stmt {
        p.error("declarations must come before the statements");
        let inner = p.start();
        types::decl(p, inner);
        m.complete(p, SyntaxKind::Error);
    } else if is_non_procedural_decl(k) {
        p.error(format!(
            "{} declarations are not allowed in a procedural block, function or task",
            super::describe_kind(k)
        ));
        let inner = p.start();
        types::decl(p, inner);
        m.complete(p, SyntaxKind::Error);
    } else if matches!(
        k,
        TokenKind::Kw(Keyword::Automatic | Keyword::Static | Keyword::Const)
    ) {
        expr::unsupported_diag(p, "SystemVerilog variable lifetime or `const`", "M3");
        p.skip_balanced();
        m.complete(p, SyntaxKind::Unsupported);
    } else if !named && DECL_KW.contains(k) {
        expr::unsupported_diag(p, "SystemVerilog declaration in an unnamed block", "M3");
        let inner = p.start();
        types::decl(p, inner);
        m.complete(p, SyntaxKind::Unsupported);
    } else {
        types::decl(p, m);
    }
}

/// 文の位置の SystemVerilog の利用者定義の型の変数の宣言 (§6.18、A.2.1.3 data_declaration):
/// `T x;`、`T x = 1;`、`T x, y;`、`T [3:0] x [0:1];` (識別子 2 つ。1 つ目の後と 2 つ目の後に `[...]`
/// があってよく、その後が `;`・`=`・`,`) なら `true`。Verilog の文は識別子 2 つで始まらない。
pub(super) fn at_user_type_decl(p: &Parser<'_>) -> bool {
    if !p.at_ident() {
        return false;
    }
    let n = super::skip_brackets_ahead(p, 1);
    if !matches!(p.nth(n), TokenKind::Ident | TokenKind::EscapedIdent) {
        return false;
    }
    let n = super::skip_brackets_ahead(p, n + 1);
    matches!(
        p.nth(n),
        TokenKind::Punct(Punct::Semi | Punct::Eq | Punct::Comma)
    )
}

/// [`at_user_type_decl`] の宣言: `UN0001` を出して `;` まで読み、`m` を `Unsupported` で閉じる。
/// 宣言ごとに `UN0001` を出す (モジュール直下の `T x;` と同じ)。モジュール直下の `T [3:0] x;`
/// (module.rs の `ident_item`) もこれで読む。
#[inline(never)]
pub(super) fn user_type_decl(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    expr::unsupported_diag(p, "SystemVerilog user-defined type declaration", "M3");
    // `T [3:0] x [0:1];` も `;` まで読む (先頭が開き記号でないので `[...]` の後で止まらない)。
    p.skip_balanced();
    // 宣言 1 つを読み終えたので、続く誤り・未対応は報告する (module.rs の unsupported_stmt_like と同じ)。
    p.end_recovery();
    m.complete(p, SyntaxKind::Unsupported)
}

// ------------------------------------------------------------------------------------------------
// SystemVerilog の文と誤り
// ------------------------------------------------------------------------------------------------

/// ラベル付きの文 `name: stmt` (§9.3.5 文のラベル、SystemVerilog)。中の文を読んで全体を `Unsupported` にする。
#[inline(never)]
fn labeled_body(p: &mut Parser<'_>) -> SyntaxKind {
    expr::unsupported_diag(p, "SystemVerilog statement label", "M3");
    p.bump(); // name
    p.bump(); // :
    statement(p);
    SyntaxKind::Unsupported
}

/// どの文の始まりでもないトークン: SystemVerilog の文 (`UN`) か誤り (`SY0001`)。
#[inline(never)]
fn other_stmt(p: &mut Parser<'_>, m: Marker, has_attrs: bool) -> CompletedMarker {
    use Keyword as K;
    let k = p.current();
    match k {
        TokenKind::Kw(K::Unique | K::Unique0 | K::Priority) => {
            // §12.4.2、§12.5.3 unique/unique0/priority の if/case。中の文を読んで包む。
            let kw = k.keyword().map_or("", |k| k.as_str());
            expr::unsupported_diag(p, &format!("SystemVerilog `{kw}`"), "M3");
            p.bump();
            if matches!(
                p.current(),
                TokenKind::Kw(K::If | K::Case | K::Casez | K::Casex)
            ) {
                statement(p);
            } else {
                p.skip_balanced();
            }
            m.complete(p, SyntaxKind::Unsupported)
        }
        TokenKind::Kw(kw) if is_sv_stmt_keyword(kw) => {
            expr::unsupported_diag(
                p,
                &format!("SystemVerilog statement `{}`", kw.as_str()),
                "M3",
            );
            sv_skip_stmt(p, kw);
            m.complete(p, SyntaxKind::Unsupported)
        }
        TokenKind::Punct(Punct::HashHash | Punct::AtAt | Punct::MinusGtGt) => {
            // §14.11 サイクル遅延 `##`、§16 `@@`、§15.5.2 ノンブロッキングの起動 `->>`。
            let what = match k {
                TokenKind::Punct(Punct::HashHash) => "SystemVerilog cycle delay `##`",
                TokenKind::Punct(Punct::AtAt) => "SystemVerilog `@@`",
                _ => "SystemVerilog nonblocking event trigger `->>`",
            };
            expr::unsupported_diag(p, what, "M3");
            p.skip_balanced();
            m.complete(p, SyntaxKind::Unsupported)
        }
        TokenKind::Punct(Punct::PlusPlus | Punct::MinusMinus) => {
            // 前置の `++i;` (§11.4.2。診断は式のパーサが出す)。
            let _ = expr::expr(p);
            end_stmt(p);
            m.complete(p, SyntaxKind::Unsupported)
        }
        _ => {
            let found = super::describe_kind(k);
            p.error(format!("expected a statement, found {found}"));
            if p.at_eof() || p.at_set(STMT_STOP) {
                return m.complete(p, SyntaxKind::Error);
            }
            if has_attrs {
                p.skip_until(STMT_STOP, sync::SEMI);
                return m.complete(p, SyntaxKind::Error);
            }
            m.abandon(p);
            match p.skip_until(STMT_STOP, sync::SEMI) {
                Some(cm) => cm,
                None => {
                    let e = p.start();
                    e.complete(p, SyntaxKind::Error)
                }
            }
        }
    }
}

/// SystemVerilog の文 1 つ分を読み飛ばす (今のノードの子にする)。
fn sv_skip_stmt(p: &mut Parser<'_>, kw: Keyword) {
    match kw {
        Keyword::Randcase | Keyword::Randsequence => {
            // `randcase ... endcase`、`randsequence (...) ... endsequence`
            let end = if kw == Keyword::Randcase {
                Keyword::Endcase
            } else {
                Keyword::Endsequence
            };
            while !p.at_eof() && !p.at_kw(end) && !p.at_set(sync::TOP_START) {
                let before = p.token_pos();
                p.skip_balanced();
                if p.token_pos() == before {
                    break;
                }
            }
            if p.at_kw(end) {
                p.bump();
            }
        }
        Keyword::Do => {
            // `do stmt while (c);` (§12.7.5)
            p.skip_balanced();
            if p.at_kw(Keyword::While) {
                p.skip_balanced();
            }
        }
        _ => p.skip_balanced(),
    }
}
