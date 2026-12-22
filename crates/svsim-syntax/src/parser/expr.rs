//! 式、範囲、リテラル、連結、呼び出し、min:typ:max、遅延のパース (IEEE 1800-2023 §11、M1-T5)。
//!
//! 式は Pratt で読み、優先順位と結合性は §11.3.2 Table 11-2 (plan.md §3.5):
//!
//! | 結合力 | 演算子 | 結合性 |
//! |---|---|---|
//! | (最強) | 単項 `+ - ! ~ & ~& \| ~\| ^ ~^ ^~` | — |
//! | 13 | `**` | 左 |
//! | 12 | `* / %` | 左 |
//! | 11 | `+ -` (2 項) | 左 |
//! | 10 | `<< >> <<< >>>` | 左 |
//! | 9 | `< <= > >=` (SV: `inside` `dist`) | 左 |
//! | 8 | `== != === !==` (SV: `==?` `!=?`) | 左 |
//! | 7 | `&` | 左 |
//! | 6 | `^ ~^ ^~` | 左 |
//! | 5 | `\|` | 左 |
//! | 4 | `&&` | 左 |
//! | 3 | `\|\|` | 左 |
//! | 2 | `?:` | 右 |
//! | 1 | (SV) `->` `<->`、代入演算子 `+=` 等 | 右 |
//!
//! `**` の結合性: 1800-2023 Table 11-2 は `**` を「左」とする (1364-2005 §5.1.2 も「条件演算子以外は
//! すべて左から右」)。sv-tests (chapter-11 と生成テンプレート) には `**` を 2 つ以上並べたケースが無く、
//! コーパスでは確認できなかった (M1-T5 の報告)。ここでは規格の表どおり左結合にする。
//! 単項演算子は `**` より強い (Table 11-2 で単項が最上位) ので `-a ** b` は `(-a) ** b`。
//!
//! # 深さ
//! 式のノードは [`Parser::complete_expr`] で閉じ、木の深さ (`max_expr_depth`、N-5) を数える。
//! 左結合の連鎖 `a+b+c+…` と単項の連鎖 `~~~…a`、条件演算子の右結合の連鎖 `a?b:c?d:…` は
//! Rust の再帰を使わずにループで組み立てるので、連鎖が長くても `max_nesting` には数えず、
//! 木の深さ (`max_expr_depth`) だけで制限する。
//! 括弧・連結・選択 `[`・引数の並び・属性・条件演算子の真の枝など、構文の入れ子 1 段ごとに
//! [`Parser::nested`] で包む (`max_nesting`、R-7)。
//!
//! 1 段あたりのスタックの使用量 (M1-T5 の実測、debug ビルド、2 MiB のスレッドで落ちる段数から逆算):
//! 括弧・連結で約 2.1〜2.3 KiB、選択・呼び出しで約 2.3〜2.6 KiB (`max_nesting` 512 段で約 1.3 MiB)。
//! 再帰の経路 (`primary` → `paren` 等 → `nested` → `expr_bp` → `unary` → `postfix_expr` → `primary`) の
//! フレームを小さく保つため、まれな経路 (SystemVerilog の `UN`、誤り、条件演算子・2 項演算の処理) は
//! `#[inline(never)]` の別関数に出してある。
//!
//! # SystemVerilog の式
//! `++`/`--`、代入演算子、`==?`/`!=?`、`inside`/`dist`、`->`/`<->`、キャスト `T'(x)`、
//! 代入パターン `'{...}`、ストリーミング連結 `{<<{...}}`、`$`、`null`、`::`、`'0` 等は
//! `UN0001` を出し、`Unsupported` ノードにして続ける (plan.md §3.5。M3 で対応)。
//! 2 項演算子の形のもの (`a ==? b`) は `Expr op Expr` を子に持つ `Unsupported` ノードになる。

use svsim_common::diag::{Diagnostic, Label};

use super::{CompletedExpr, CompletedMarker, Parser, TokenSet, UN0001, attr, sync};
use crate::keywords::Keyword;
use crate::syntax_kind::SyntaxKind;
use crate::token::{Punct, TokenKind};

/// 式の並び (引数・連結の要素) の回復で止まる位置。
const LIST_STOP: TokenSet = TokenSet::puncts(&[
    Punct::Comma,
    Punct::RParen,
    Punct::RBracket,
    Punct::RBrace,
    Punct::Semi,
])
.union(sync::BLOCK_END)
.union(sync::TOP_START);

/// 呼び出しの引数の並びの回復で止まる位置 ([`LIST_STOP`] にモジュール項目の始まりを加えたもの)。
const ARG_STOP: TokenSet = LIST_STOP.union(sync::ITEM_START);

/// 選択 `[...]` の中の回復で止まる位置。
const SELECT_STOP: TokenSet = TokenSet::puncts(&[Punct::RBracket, Punct::RParen, Punct::Semi])
    .union(sync::BLOCK_END)
    .union(sync::TOP_START);

/// 条件演算子の結合力。
const COND_BP: u8 = 2;

/// 単項演算子 (§11.4、A.8.6 unary_operator) なら `true`。
fn is_unary_op(k: TokenKind) -> bool {
    matches!(
        k,
        TokenKind::Punct(
            Punct::Plus
                | Punct::Minus
                | Punct::Bang
                | Punct::Tilde
                | Punct::Amp
                | Punct::TildeAmp
                | Punct::Pipe
                | Punct::TildePipe
                | Punct::Caret
                | Punct::TildeCaret
                | Punct::CaretTilde
        )
    )
}

/// 式の位置で SystemVerilog の構文を始めるキーワード (型名のキャスト、`null` 等)。
fn is_sv_expr_keyword(k: Keyword) -> bool {
    use Keyword as K;
    matches!(
        k,
        K::Logic
            | K::Bit
            | K::Byte
            | K::Shortint
            | K::Int
            | K::Longint
            | K::Shortreal
            | K::String
            | K::Chandle
            | K::Void
            | K::Const
            | K::Type
            | K::Null
            | K::This
            | K::Super
            | K::New
            | K::Tagged
            | K::Local
    )
}

/// 中置の演算子の種類。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Infix {
    /// Verilog の 2 項演算子 (左結合)。
    Binary,
    /// 条件演算子 `?:` (右結合)。
    Cond,
    /// SystemVerilog の 2 項演算子 (左結合、`UN`)。
    SvLeft(&'static str),
    /// SystemVerilog の右結合の演算子 (代入演算子、`->`、`<->`。`UN`)。
    SvRight(&'static str),
}

/// 次のトークンが中置の演算子なら、その種類と結合力 (モジュールの doc の表)。
fn infix_op(p: &Parser<'_>) -> Option<(Infix, u8)> {
    use Punct as P;
    let k = p.current();
    let r = match k {
        TokenKind::Punct(pu) => match pu {
            P::Question => (Infix::Cond, COND_BP),
            P::PipePipe => (Infix::Binary, 3),
            P::AmpAmp => (Infix::Binary, 4),
            P::Pipe => (Infix::Binary, 5),
            P::Caret | P::TildeCaret | P::CaretTilde => (Infix::Binary, 6),
            P::Amp => (Infix::Binary, 7),
            P::EqEq | P::BangEq | P::EqEqEq | P::BangEqEq => (Infix::Binary, 8),
            P::EqEqQuestion | P::BangEqQuestion => (Infix::SvLeft("wildcard equality operator"), 8),
            P::Lt | P::LtEq | P::Gt | P::GtEq => (Infix::Binary, 9),
            P::Shl | P::Shr | P::AShl | P::AShr => (Infix::Binary, 10),
            P::Plus | P::Minus => (Infix::Binary, 11),
            // `*` の直後が `)` なら属性の終わり `*)` (§5.12)。`a * )` は式として正しくないので、
            // どの位置でも演算子にしない。
            P::Star if p.nth_at(1, TokenKind::Punct(P::RParen)) => return None,
            P::Star | P::Slash | P::Percent => (Infix::Binary, 12),
            P::StarStar => (Infix::Binary, 13),
            P::MinusGt | P::LtMinusGt => (Infix::SvRight("implication operator"), 1),
            P::PlusEq
            | P::MinusEq
            | P::StarEq
            | P::SlashEq
            | P::PercentEq
            | P::AmpEq
            | P::PipeEq
            | P::CaretEq
            | P::ShlEq
            | P::ShrEq
            | P::AShlEq
            | P::AShrEq => (Infix::SvRight("assignment operator"), 1),
            _ => return None,
        },
        TokenKind::Kw(Keyword::Inside) => (Infix::SvLeft("`inside` operator"), 9),
        TokenKind::Kw(Keyword::Dist) => (Infix::SvLeft("`dist` operator"), 9),
        _ => return None,
    };
    Some(r)
}

/// `UN0001` (「`what` は `milestone` で対応」) を次のトークンの位置に出す。
pub(crate) fn unsupported_diag(p: &mut Parser<'_>, what: &str, milestone: &str) {
    let d = Diagnostic::error(format!(
        "{what} is not supported yet (planned for {milestone})"
    ))
    .with_code(UN0001)
    .with_label(Label::primary(p.current_span(), ""));
    p.emit_error(d);
}

/// 開き記号なら `true` (`( [ { '{`)。
fn is_group_open(k: TokenKind) -> bool {
    matches!(
        k,
        TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace | Punct::ApostropheLBrace)
    )
}

/// 括弧の組 1 つ (`( [ { '{` で始まり、対応する閉じまで) を今のノードの子として読み飛ばす。
/// 深さ 0 に戻る前に `;`・ブロックの終わり・最上位の項目の始まりが来たら、その手前で止まる
/// (閉じ忘れでファイルの残りを飲み込まないため)。
pub(crate) fn skip_group(p: &mut Parser<'_>) {
    let stop = TokenSet::puncts(&[Punct::Semi])
        .union(sync::BLOCK_END)
        .union(sync::TOP_START);
    let mut depth: u32 = 0;
    while !p.at_eof() {
        let k = p.current();
        if is_group_open(k) {
            depth += 1;
        } else if matches!(
            k,
            TokenKind::Punct(Punct::RParen | Punct::RBracket | Punct::RBrace)
        ) {
            if depth == 0 {
                return;
            }
            depth -= 1;
            p.bump();
            if depth == 0 {
                return;
            }
            continue;
        } else if p.at_set(stop) {
            return;
        }
        p.bump();
        if depth == 0 {
            return;
        }
    }
}

/// 次のトークンが式を始められるなら `true` (識別子、リテラル、`(`、`{`、単項演算子、システム名 等。
/// `UN` で回復する SystemVerilog の式の始まりを含む)。
pub fn at_expr_start(p: &Parser<'_>) -> bool {
    let k = p.current();
    match k {
        TokenKind::Ident
        | TokenKind::EscapedIdent
        | TokenKind::SystemIdent
        | TokenKind::IntSize
        | TokenKind::IntBase
        | TokenKind::UnsizedDecimal
        | TokenKind::RealLit
        | TokenKind::TimeLit
        | TokenKind::StringLit
        | TokenKind::UnbasedUnsized => true,
        TokenKind::Punct(
            Punct::LParen
            | Punct::LBrace
            | Punct::ApostropheLBrace
            | Punct::Dollar
            | Punct::PlusPlus
            | Punct::MinusMinus,
        ) => true,
        TokenKind::Kw(kw) => is_sv_expr_keyword(kw),
        _ => is_unary_op(k),
    }
}

/// 式 (A.8.3 expression。条件演算子 `?:` を含む) を 1 つ読む。
///
/// 次のトークンが式を始められなければ `SY0001` を出して `None` を返す (何も消費しない。
/// 回復は呼び出し側)。`<=` は比較として読む (文の位置のノンブロッキング代入は stmt.rs が
/// [`lvalue`] の後で判定する)。
pub fn expr(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    expr_bp(p, 1)
}

/// `CompletedMarker` を深さ 1 の式として扱う (入れ子の上限で `Error` にしたもの等)。
fn as_expr(marker: CompletedMarker) -> CompletedExpr {
    CompletedExpr { marker, depth: 1 }
}

/// `p.nested` の結果を式にする。
fn flatten_nested(r: Result<Option<CompletedExpr>, CompletedMarker>) -> Option<CompletedExpr> {
    match r {
        Ok(e) => e,
        Err(cm) => Some(as_expr(cm)),
    }
}

/// 保留中の条件演算子 (`a ? b :` まで読んだもの) を内側から閉じる。
fn fold_conds(
    p: &mut Parser<'_>,
    pending: &mut Vec<(super::Marker, u32)>,
    mut cur: Option<CompletedExpr>,
) -> Option<CompletedExpr> {
    while let Some((m, d)) = pending.pop() {
        let cd = d.max(cur.map_or(0, |e| e.depth));
        cur = Some(p.complete_expr(m, SyntaxKind::CondExpr, cd));
    }
    cur
}

/// Pratt のループ。結合力が `min_bp` 以上の中置の演算子を読む。
///
/// 左結合の連鎖はループで左辺を包み直す (再帰しない)。右辺は結合力 + 1 で再帰するが、その深さは
/// 優先順位の段数で抑えられる。条件演算子の偽の枝 (右結合) は `pending` に積んでループを続ける
/// (再帰しない)。
///
/// この関数は括弧・連結・選択の入れ子 1 段ごとに 1 回スタックに積まれるので、フレームを小さく保つ
/// (各演算子の処理は `#[inline(never)]` の別関数に出す。mod.rs の「1 段あたり 3 KiB」の約束)。
fn expr_bp(p: &mut Parser<'_>, min_bp: u8) -> Option<CompletedExpr> {
    let mut lhs = unary(p)?;
    let mut pending: Vec<(super::Marker, u32)> = Vec::new();
    while let Some((kind, bp)) = infix_op(p) {
        let cur_min = if pending.is_empty() {
            min_bp
        } else {
            min_bp.max(COND_BP)
        };
        if bp < cur_min {
            if pending.is_empty() {
                break;
            }
            // 条件演算子の偽の枝はここまで。閉じてから、より弱い演算子を続ける。
            lhs = fold_conds(p, &mut pending, Some(lhs)).expect("non-empty");
            continue;
        }
        lhs = match kind {
            Infix::Cond => match cond_op(p, lhs, &mut pending) {
                Ok(e) => e,
                Err(e) => return e,
            },
            Infix::Binary => binary_op(p, lhs, bp, SyntaxKind::BinaryExpr),
            Infix::SvLeft(what) => {
                sv_op_diag(p, what);
                binary_op(p, lhs, bp, SyntaxKind::Unsupported)
            }
            Infix::SvRight(what) => sv_right_op(p, lhs, bp, what),
        };
    }
    fold_conds(p, &mut pending, Some(lhs))
}

/// 条件演算子の `? then :` まで (§11.4.11: `cond '?' {attribute_instance} expr ':' expr`) を読み、
/// 偽の枝の最初の単項式を返す (条件演算子のノードは `pending` に積む)。
/// `:` が無ければその場で閉じた `CondExpr` を、偽の枝が無ければ `Err` で式全体を返す。
#[inline(never)]
fn cond_op(
    p: &mut Parser<'_>,
    lhs: CompletedExpr,
    pending: &mut Vec<(super::Marker, u32)>,
) -> Result<CompletedExpr, Option<CompletedExpr>> {
    let m = lhs.precede(p);
    p.bump(); // ?
    attr::attributes(p);
    let then = flatten_nested(p.nested(|p| expr_bp(p, 1)));
    let d = lhs.depth.max(then.map_or(0, |e| e.depth));
    if !p.expect_punct(Punct::Colon) {
        return Ok(p.complete_expr(m, SyntaxKind::CondExpr, d));
    }
    pending.push((m, d));
    match unary(p) {
        Some(e) => Ok(e),
        None => Err(fold_conds(p, pending, None)),
    }
}

/// 左結合の 2 項演算 (A.8.3 `expression binary_operator {attribute_instance} expression`)。
#[inline(never)]
fn binary_op(p: &mut Parser<'_>, lhs: CompletedExpr, bp: u8, node: SyntaxKind) -> CompletedExpr {
    let m = lhs.precede(p);
    p.bump();
    attr::attributes(p);
    let rhs = expr_bp(p, bp + 1);
    let d = lhs.depth.max(rhs.map_or(0, |e| e.depth));
    p.complete_expr(m, node, d)
}

/// SystemVerilog の演算子の `UN0001`。
#[inline(never)]
fn sv_op_diag(p: &mut Parser<'_>, what: &str) {
    unsupported_diag(p, &format!("SystemVerilog {what}"), "M3");
}

/// SystemVerilog の右結合の演算子 (代入演算子、`->`、`<->`)。`Unsupported` ノードにする。
#[inline(never)]
fn sv_right_op(p: &mut Parser<'_>, lhs: CompletedExpr, bp: u8, what: &str) -> CompletedExpr {
    let m = lhs.precede(p);
    sv_op_diag(p, what);
    p.bump();
    let rhs = flatten_nested(p.nested(|p| expr_bp(p, bp)));
    let d = lhs.depth.max(rhs.map_or(0, |e| e.depth));
    p.complete_expr(m, SyntaxKind::Unsupported, d)
}

/// 単項演算 (§11.4、A.8.3 `unary_operator {attribute_instance} primary`)。
/// 演算子の連鎖はループで読み、内側から閉じる (再帰しない)。
fn unary(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    let k = p.current();
    if is_unary_op(k) || matches!(k, TokenKind::Punct(Punct::PlusPlus | Punct::MinusMinus)) {
        unary_ops(p)
    } else {
        postfix_expr(p)
    }
}

/// 単項演算子の並びとその被演算子。
#[inline(never)]
fn unary_ops(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    let mut ops: Vec<(super::Marker, SyntaxKind)> = Vec::new();
    loop {
        let k = p.current();
        if is_unary_op(k) {
            let m = p.start();
            p.bump();
            attr::attributes(p);
            ops.push((m, SyntaxKind::UnaryExpr));
        } else if matches!(k, TokenKind::Punct(Punct::PlusPlus | Punct::MinusMinus)) {
            ops.push((sv_prefix_incdec(p), SyntaxKind::Unsupported));
        } else {
            break;
        }
    }
    let mut e = postfix_expr(p);
    if e.is_none() && ops.is_empty() {
        return None;
    }
    while let Some((m, kind)) = ops.pop() {
        let d = e.map_or(0, |e| e.depth);
        e = Some(p.complete_expr(m, kind, d));
    }
    e
}

/// 前置の `++`/`--` (SystemVerilog) の `UN0001` を出して演算子を読み、閉じていないマーカを返す。
#[inline(never)]
fn sv_prefix_incdec(p: &mut Parser<'_>) -> super::Marker {
    let m = p.start();
    unsupported_diag(p, "SystemVerilog increment/decrement operator", "M3");
    p.bump();
    m
}

/// 一次式と、それに続く選択 `[...]` (§11.5.1、§11.5.2)。SystemVerilog の後置 (`++`、キャスト `'`、
/// メンバ `.x`、`::`) は `UN` にする。
fn postfix_expr(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    let mut e = primary(p)?;
    loop {
        e = match p.current() {
            TokenKind::Punct(Punct::LBracket) => select(p, e),
            TokenKind::Punct(
                Punct::PlusPlus
                | Punct::MinusMinus
                | Punct::Apostrophe
                | Punct::Dot
                | Punct::ColonColon,
            ) => sv_postfix(p, e),
            _ => break,
        };
    }
    Some(e)
}

/// SystemVerilog の後置 (`++`/`--`、キャスト `'`、メンバ・スコープ `.x`/`::x`) を `Unsupported` にする。
#[inline(never)]
fn sv_postfix(p: &mut Parser<'_>, e: CompletedExpr) -> CompletedExpr {
    let m = e.precede(p);
    match p.current() {
        TokenKind::Punct(Punct::PlusPlus | Punct::MinusMinus) => {
            unsupported_diag(p, "SystemVerilog increment/decrement operator", "M3");
            p.bump();
        }
        TokenKind::Punct(Punct::Apostrophe) => {
            // §6.24 キャスト `T'(x)`、`8'(x)`。
            unsupported_diag(p, "SystemVerilog cast", "M3");
            p.bump();
            if is_group_open(p.current()) {
                skip_group(p);
            }
        }
        k => {
            // 名前の直後の `.` は name_or_call が階層名として読む。ここに来るのは選択・呼び出しの
            // 後の `.` (`u[1].x`、M2) か、`::` (パッケージのスコープ、M3)。
            if k == TokenKind::Punct(Punct::ColonColon) {
                unsupported_diag(p, "SystemVerilog scope resolution `::`", "M3");
            } else {
                unsupported_diag(p, "hierarchical name with a select or member access", "M2");
            }
            p.bump();
            if matches!(
                p.current(),
                TokenKind::Ident | TokenKind::EscapedIdent | TokenKind::SystemIdent
            ) {
                p.bump();
                // `pkg::f(x)`、`obj.method(x)` の引数
                if p.at_punct(Punct::LParen) {
                    arg_list(p, false);
                }
            }
        }
    }
    p.complete_expr(m, SyntaxKind::Unsupported, e.depth)
}

/// ビット選択・部分選択 (§11.5.1): `e [ i ]`、`e [ m : l ]`、`e [ i +: w ]`、`e [ i -: w ]`。
fn select(p: &mut Parser<'_>, base: CompletedExpr) -> CompletedExpr {
    let m = base.precede(p);
    let r = p.nested(|p| {
        p.bump(); // [
        let a = expr(p);
        let mut d = a.map_or(0, |e| e.depth);
        let mut kind = SyntaxKind::IndexExpr;
        if a.is_none() {
            p.skip_until(
                SELECT_STOP.union(TokenSet::puncts(&[
                    Punct::Colon,
                    Punct::PlusColon,
                    Punct::MinusColon,
                ])),
                TokenSet::EMPTY,
            );
        }
        if matches!(
            p.current(),
            TokenKind::Punct(Punct::Colon | Punct::PlusColon | Punct::MinusColon)
        ) {
            p.bump();
            kind = SyntaxKind::PartSelectExpr;
            let b = expr(p);
            d = d.max(b.map_or(0, |e| e.depth));
            if b.is_none() {
                p.skip_until(SELECT_STOP, TokenSet::EMPTY);
            }
        } else if a.is_some() && !p.at_eof() && !p.at_set(SELECT_STOP) {
            // `a[1 2]` 等。
            p.err_recover("expected `]`", SELECT_STOP, TokenSet::EMPTY);
        }
        p.expect_punct(Punct::RBracket);
        (kind, d)
    });
    match r {
        Ok((kind, d)) => p.complete_expr(m, kind, base.depth.max(d)),
        Err(_) => p.complete_expr(m, SyntaxKind::IndexExpr, base.depth.max(1)),
    }
}

/// 一次式 (A.8.4 primary)。
fn primary(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    match p.current() {
        TokenKind::Ident | TokenKind::EscapedIdent => Some(name_or_call(p)),
        TokenKind::SystemIdent => Some(system_call(p)),
        TokenKind::IntSize
        | TokenKind::IntBase
        | TokenKind::UnsizedDecimal
        | TokenKind::RealLit
        | TokenKind::TimeLit
        | TokenKind::StringLit
        | TokenKind::UnbasedUnsized => Some(literal(p)),
        TokenKind::Punct(Punct::LParen) => Some(paren(p)),
        TokenKind::Punct(Punct::LBrace) => Some(concat(p)),
        _ => primary_other(p),
    }
}

/// 一次式のうち、SystemVerilog の構文 (`UN`) と誤り。
#[inline(never)]
fn primary_other(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    let k = p.current();
    if at_split_base(p) {
        return Some(literal(p));
    }
    match k {
        TokenKind::Punct(Punct::ApostropheLBrace) => {
            // §10.9 代入パターン。
            let m = p.start();
            unsupported_diag(p, "SystemVerilog assignment pattern `'{...}`", "M3");
            skip_group(p);
            Some(p.complete_expr(m, SyntaxKind::Unsupported, 0))
        }
        TokenKind::Punct(Punct::Dollar) => {
            let m = p.start();
            unsupported_diag(p, "SystemVerilog `$` in an expression", "M3");
            p.bump();
            Some(p.complete_expr(m, SyntaxKind::Unsupported, 0))
        }
        TokenKind::Kw(kw)
            if is_sv_expr_keyword(kw) || p.nth_at(1, TokenKind::Punct(Punct::Apostrophe)) =>
        {
            // 型名のキャスト `int'(x)`、`signed'(x)`、`null` 等 (§6.24 ほか)。
            let m = p.start();
            unsupported_diag(
                p,
                &format!("SystemVerilog expression starting with `{}`", kw.as_str()),
                "M3",
            );
            p.bump();
            if kw == Keyword::Tagged {
                // §11.9 `tagged Member [primary]`
                if p.at_ident() {
                    p.bump();
                }
                if is_group_open(p.current()) {
                    skip_group(p);
                }
            } else if p.eat_punct(Punct::Apostrophe) && is_group_open(p.current()) {
                skip_group(p);
            }
            Some(p.complete_expr(m, SyntaxKind::Unsupported, 0))
        }
        _ => {
            let found = super::describe_kind(k);
            p.error(format!("expected an expression, found {found}"));
            None
        }
    }
}

/// リテラル (§5.7〜§5.9): `UnsizedDecimal`、`RealLit`、`StringLit`、`TimeLit`、`UnbasedUnsized`、
/// 基数付きの数値 `[size] base digits` (§5.7.1。lexer が 2〜3 トークンに切る)。
///
/// 基数付きの数値の部品は、マクロ展開でできたものも受ける:
/// - サイズの位置の `UnsizedDecimal` (`` `W'hFF`` の展開。直後が `IntBase` のとき)。
/// - 数字の位置の `Ident`・`UnsizedDecimal` など (`` 8'h`V`` の展開。lexer は基数の直後でないので
///   `IntDigits` にしない)。`1F` は `1` と `F`、`10xz` は `10` と `xz` のように複数のトークンになる
///   ([`based_digits`])。
/// - `'` の後ろの基数 (`` 4'`B`` の展開。`B` は `b1010`、`h` など)。`'` と `Ident` になる ([`split_base`])。
///
/// 部品のつなぎ合わせと値の検査は sema が行う (余ったトークンは誤りにする)。
fn literal(p: &mut Parser<'_>) -> CompletedExpr {
    let m = p.start();
    match p.current() {
        TokenKind::IntSize => {
            p.bump();
            if p.at(TokenKind::IntBase) {
                p.bump();
                based_digits(p);
            } else {
                let found = super::describe_kind(p.current());
                p.error(format!("expected a base (`'b`, `'h`, ...), found {found}"));
            }
        }
        TokenKind::UnsizedDecimal => {
            p.bump();
            if p.at(TokenKind::IntBase) {
                p.bump();
                based_digits(p);
            } else if at_split_base(p) {
                split_base(p);
            }
        }
        TokenKind::Punct(Punct::Apostrophe) => split_base(p),
        TokenKind::IntBase => {
            p.bump();
            based_digits(p);
        }
        TokenKind::UnbasedUnsized => {
            // §5.7.1 の `'0 '1 'x 'z` は SystemVerilog。
            unsupported_diag(p, "SystemVerilog unbased unsized literal", "M3");
            p.bump();
        }
        _ => p.bump(), // RealLit / StringLit / TimeLit
    }
    p.complete_expr(m, SyntaxKind::LiteralExpr, 0)
}

/// 基数付きの数値の桁になりうるトークン。lexer が `IntDigits` にしたもの以外は、マクロ展開由来 (`ff`・`x` は
/// `Ident`、`10` は `UnsizedDecimal`、`1e5` は `RealLit`、`1s` は `TimeLit`、`?` は記号)。
fn is_digits_kind(k: TokenKind) -> bool {
    matches!(
        k,
        TokenKind::IntDigits
            | TokenKind::Ident
            | TokenKind::UnsizedDecimal
            | TokenKind::RealLit
            | TokenKind::TimeLit
            | TokenKind::Punct(Punct::Question)
    )
}

/// 基数の後の数字。
fn based_digits(p: &mut Parser<'_>) {
    if is_digits_kind(p.current()) {
        p.bump();
        glued_digits(p);
    } else {
        let found = super::describe_kind(p.current());
        p.error(format!("expected digits after the base, found {found}"));
    }
}

/// 空白を挟まずに続く桁のトークンを全部読む (1 つの桁の並びが、マクロ展開で複数のトークンになったもの)。
/// `?` は条件演算子かもしれないので、同じテキストの中で続いているときだけ桁とみなす。
fn glued_digits(p: &mut Parser<'_>) {
    while is_digits_kind(p.current()) && p.nth_glued(0) {
        if p.at_punct(Punct::Question) {
            let next = p.current_span();
            if !p
                .prev_span()
                .is_some_and(|s| s.file == next.file && s.hi == next.lo)
            {
                break;
            }
        }
        p.bump();
    }
}

/// 次が `'` とそれに空白なしで続く `Ident` か (`` 4'`B`` の展開)。それ以外の `'` はキャスト (§6.24)。
fn at_split_base(p: &Parser<'_>) -> bool {
    p.at_punct(Punct::Apostrophe) && p.nth_at(1, TokenKind::Ident) && p.nth_glued(1)
}

/// `'` と、マクロ展開でできた基数 (と桁)。基数だけのとき (`b`、`sh`) は、後ろの桁の前に空白があってよい。
fn split_base(p: &mut Parser<'_>) {
    p.bump(); // '
    let first = p.current_span();
    p.bump(); // Ident
    glued_digits(p);
    if p.prev_span() != Some(first) || !is_digits_kind(p.current()) {
        return;
    }
    // 2 文字は `sb` か `b1` で、綴りを見ないと分からない。`?` は `b1 ? x : y` の条件演算子とみなす
    // (`sb ?` なら桁が無いので sema が誤りにする)。
    let len = first.hi - first.lo;
    if len == 1 || (len == 2 && !p.at_punct(Punct::Question)) {
        based_digits(p);
    }
}

/// 名前・階層名 (§23.6) と、それに続く関数呼び出し (§13.4) `f(a)`、`f (* attr *) (a)`。
fn name_or_call(p: &mut Parser<'_>) -> CompletedExpr {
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
    let name = p.complete_expr(m, kind, 0);
    if !(p.at_punct(Punct::LParen) || attr::at_attribute(p)) {
        return name;
    }
    // A.8.2 tf_call: hierarchical_tf_identifier {attribute_instance} [( list_of_arguments )]
    let m = name.precede(p);
    attr::attributes(p);
    let d = if p.at_punct(Punct::LParen) {
        arg_list(p, false)
    } else {
        p.error("expected `(` after the attributes of a function call");
        0
    };
    p.complete_expr(m, SyntaxKind::CallExpr, name.depth.max(d))
}

/// システムタスク・関数の呼び出し `$f`、`$f(a, , b)` (§20, §21、A.8.2 system_tf_call)。
///
/// 最初の引数がデータ型 (`$bits(integer)`、`$bits(logic [3:0])`。1800-2023 A.8.2
/// `system_tf_identifier ( data_type [, expression] )`、§20.6.2) なら SystemVerilog (`UN0001`)。
fn system_call(p: &mut Parser<'_>) -> CompletedExpr {
    let m = p.start();
    p.bump();
    let d = if p.at_punct(Punct::LParen) {
        arg_list(p, true)
    } else {
        0
    };
    p.complete_expr(m, SyntaxKind::SystemCallExpr, d)
}

/// 引数の並び `( a, , b )` (A.8.2 list_of_arguments) を `ArgList` にする。引数の深さの最大を返す。
///
/// 空の引数は `EmptyArg` (子なし)。`()` は引数 0 個。名前付きの引数 `.a(x)` は SystemVerilog (`UN`)。
/// `system` (システムタスク・関数の呼び出し) なら、最初の引数のデータ型を `Unsupported` にする
/// ([`system_call`])。
fn arg_list(p: &mut Parser<'_>, system: bool) -> u32 {
    let m = p.start();
    let r = p.nested(|p| {
        p.bump(); // (
        let mut depth = 0;
        if p.eat_punct(Punct::RParen) {
            return depth;
        }
        let mut first = true;
        loop {
            if system && first && at_type_arg(p) {
                type_arg(p);
            } else if p.at_punct(Punct::Comma) || p.at_punct(Punct::RParen) {
                let e = p.start();
                e.complete(p, SyntaxKind::EmptyArg);
            } else if p.at_punct(Punct::Dot) {
                // §13.5.4 名前による引数の結び付け。
                let u = p.start();
                unsupported_diag(p, "SystemVerilog named argument", "M3");
                p.bump();
                if p.at_ident() {
                    p.bump();
                }
                if p.at_punct(Punct::LParen) {
                    skip_group(p);
                }
                u.complete(p, SyntaxKind::Unsupported);
            } else if let Some(e) = expr(p) {
                depth = depth.max(e.depth);
                if !p.at_eof() && !p.at_set(ARG_STOP) {
                    // `f(a b)` 等。閉じ記号・同期点 (モジュール項目の始まりを含む)・ファイルの終わりなら、
                    // 下の `)` の期待に任せる (挿入扱い、SY0002。module.rs の at_list_close と同じ。
                    // 閉じない文字列の後で次の行の項目を飲み込まないように、M1-T6c)。
                    p.err_recover("expected `,` or `)`", ARG_STOP, TokenSet::EMPTY);
                }
            } else {
                p.skip_until(ARG_STOP, TokenSet::EMPTY);
            }
            first = false;
            if !p.eat_punct(Punct::Comma) {
                break;
            }
        }
        p.expect_punct(Punct::RParen);
        depth
    });
    let d = r.unwrap_or(1);
    m.complete(p, SyntaxKind::ArgList);
    d
}

/// システム関数の最初の引数がデータ型 (A.8.2 system_tf_call の `data_type`) を始めるなら `true`。
/// 型のキーワード (Verilog の変数型 `reg integer time real realtime event`、SystemVerilog の型) で、
/// キャスト `integer'(x)` (§6.24.1) でないもの。式としては読めないので、ここで分ける。
fn at_type_arg(p: &Parser<'_>) -> bool {
    use Keyword as K;
    let k = p.current();
    let is_type_kw = super::types::is_var_type_kw(k)
        || super::types::is_sv_simple_type_kw(k)
        || matches!(k, TokenKind::Kw(K::Struct | K::Union | K::Enum));
    is_type_kw && !p.nth_at(1, TokenKind::Punct(Punct::Apostrophe))
}

/// システム関数のデータ型の引数 (1800-2023 A.8.2、§20.6.2 `$bits(integer)` 等) を `UN0001` にして、
/// 次の `,`・`)` (括弧の外) までを `Unsupported` ノードにする。
fn type_arg(p: &mut Parser<'_>) {
    let u = p.start();
    unsupported_diag(
        p,
        "SystemVerilog data type argument of a system function",
        "M3",
    );
    p.bump(); // 型のキーワード (`reg` 等は ARG_STOP のモジュール項目の始まりに入るので先に消費する)
    while !p.at_eof() && !p.at_set(ARG_STOP) {
        if is_group_open(p.current()) {
            skip_group(p);
        } else {
            p.bump();
        }
    }
    u.complete(p, SyntaxKind::Unsupported);
}

/// 括弧の式 `( e )`、`( a : b : c )` (A.8.4、§11.11)。
fn paren(p: &mut Parser<'_>) -> CompletedExpr {
    let m = p.start();
    let r = p.nested(|p| {
        p.bump(); // (
        let mut inner = mintypmax_expr(p);
        if inner.is_none() {
            p.skip_until(LIST_STOP, TokenSet::EMPTY);
        }
        if let Some(lhs) = inner
            && p.at_punct(Punct::Eq)
        {
            inner = Some(assign_in_paren(p, lhs));
        }
        p.expect_punct(Punct::RParen);
        inner.map_or(0, |e| e.depth)
    });
    match r {
        Ok(d) => p.complete_expr(m, SyntaxKind::ParenExpr, d),
        Err(cm) => {
            m.abandon(p);
            as_expr(cm)
        }
    }
}

/// §11.3.6 括弧の中の代入 `(a = b)` (SystemVerilog) を `Unsupported` にする。
#[inline(never)]
fn assign_in_paren(p: &mut Parser<'_>, lhs: CompletedExpr) -> CompletedExpr {
    let u = lhs.precede(p);
    unsupported_diag(p, "SystemVerilog assignment in an expression", "M3");
    p.bump();
    let rhs = expr(p);
    let d = lhs.depth.max(rhs.map_or(0, |e| e.depth));
    p.complete_expr(u, SyntaxKind::Unsupported, d)
}

/// 連結 `{a, b}` (§11.4.12) と複製 `{n{a, b}}` (§11.4.12.1)。
fn concat(p: &mut Parser<'_>) -> CompletedExpr {
    let m = p.start();
    let r = p.nested(|p| {
        p.bump(); // {
        if matches!(
            p.current(),
            TokenKind::Punct(Punct::Shl | Punct::Shr | Punct::RBrace)
        ) {
            sv_concat_rest(p);
            return (SyntaxKind::Unsupported, 0);
        }
        let first = expr(p);
        let mut d = first.map_or(0, |e| e.depth);
        if first.is_some() && p.at_punct(Punct::LBrace) {
            // multiple_concatenation ::= { expression concatenation }
            let inner = p.nested(concat_only);
            let id = match inner {
                Ok(e) => e.depth,
                Err(_) => 1,
            };
            d = d.max(id);
            p.expect_punct(Punct::RBrace);
            return (SyntaxKind::ReplicateExpr, d);
        }
        if first.is_none() {
            p.skip_until(LIST_STOP, TokenSet::EMPTY);
        }
        d = d.max(concat_rest(p));
        p.expect_punct(Punct::RBrace);
        (SyntaxKind::ConcatExpr, d)
    });
    match r {
        Ok((kind, d)) => p.complete_expr(m, kind, d),
        Err(cm) => {
            m.abandon(p);
            as_expr(cm)
        }
    }
}

/// `{` の後が `<<`/`>>` (§11.4.14 ストリーミング連結) か `}` (§7.10 空のキュー `{}`) のとき、
/// `UN0001` を出して対応する `}` まで読む。
#[inline(never)]
fn sv_concat_rest(p: &mut Parser<'_>) {
    if p.at_punct(Punct::RBrace) {
        unsupported_diag(p, "SystemVerilog empty concatenation `{}`", "M3");
        p.bump();
        return;
    }
    unsupported_diag(p, "SystemVerilog streaming concatenation", "M3");
    let mut depth: u32 = 1;
    while !p.at_eof() && !p.at_set(sync::BLOCK_END.union(sync::SEMI)) {
        match p.current() {
            TokenKind::Punct(Punct::LBrace | Punct::ApostropheLBrace) => depth += 1,
            TokenKind::Punct(Punct::RBrace) => depth -= 1,
            _ => {}
        }
        p.bump();
        if depth == 0 {
            break;
        }
    }
}

/// 複製の中の連結 `{ e {, e} }` (A.8.1 concatenation。複製は許さない)。
fn concat_only(p: &mut Parser<'_>) -> CompletedExpr {
    let m = p.start();
    p.bump(); // {
    let first = expr(p);
    let mut d = first.map_or(0, |e| e.depth);
    if first.is_none() {
        p.skip_until(LIST_STOP, TokenSet::EMPTY);
    }
    d = d.max(concat_rest(p));
    p.expect_punct(Punct::RBrace);
    p.complete_expr(m, SyntaxKind::ConcatExpr, d)
}

/// 連結の 2 番目以降の要素 `{, e}`。要素の深さの最大を返す。
fn concat_rest(p: &mut Parser<'_>) -> u32 {
    let mut d = 0;
    loop {
        if !p.at_punct(Punct::Comma) {
            if !p.at_punct(Punct::RBrace) && !p.at_set(LIST_STOP) && !p.at_eof() {
                p.err_recover("expected `,` or `}`", LIST_STOP, TokenSet::EMPTY);
                if p.at_punct(Punct::Comma) {
                    continue;
                }
            }
            return d;
        }
        p.bump();
        match expr(p) {
            Some(e) => d = d.max(e.depth),
            None => {
                p.skip_until(LIST_STOP, TokenSet::EMPTY);
            }
        }
    }
}

/// min:typ:max 式 (§11.11、A.8.3 mintypmax_expression) を読む: `a` または `a : b : c`
/// (`MinTypMaxExpr`)。遅延の値・ポートの接続・パラメータの値の位置で使う。括弧の中の
/// `(a:b:c)` は [`expr`] が `ParenExpr` の中に `MinTypMaxExpr` として読む。
///
/// 失敗時の扱いは [`expr`] と同じ。
pub fn mintypmax_expr(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    let e = expr_bp(p, 1)?;
    if !p.at_punct(Punct::Colon) {
        return Some(e);
    }
    Some(mintypmax_rest(p, e))
}

/// min:typ:max の `: typ : max` の部分。
#[inline(never)]
fn mintypmax_rest(p: &mut Parser<'_>, e: CompletedExpr) -> CompletedExpr {
    let m = e.precede(p);
    p.bump(); // :
    let typ = expr(p);
    let mut d = e.depth.max(typ.map_or(0, |e| e.depth));
    if typ.is_some() && p.expect_punct(Punct::Colon) {
        let max = expr(p);
        d = d.max(max.map_or(0, |e| e.depth));
    }
    p.complete_expr(m, SyntaxKind::MinTypMaxExpr, d)
}

/// 左辺と、文の位置の呼び出し (A.8.5 variable_lvalue / net_lvalue と A.8.2 の呼び出し) を読む:
/// 名前・階層名とその選択 (`a[3]`、`m[1][2][3:0]`、`a[i+:4]`)、連結 `{a, b}`、
/// 関数・タスクの呼び出し `t(a)`、`tb.dut.drive(1)`、`$display(...)`。2 項演算子は読まない
/// (`a <= b` の `<=` の手前で止まる)。
///
/// 文の位置で、続くトークン (`=`、`<=`、`;`) を見て代入か呼び出しの文かを決めるのに使う (stmt.rs)。
/// 失敗時の扱いは [`expr`] と同じ。
pub fn lvalue(p: &mut Parser<'_>) -> Option<CompletedExpr> {
    match p.current() {
        TokenKind::Ident
        | TokenKind::EscapedIdent
        | TokenKind::SystemIdent
        | TokenKind::Punct(Punct::LBrace | Punct::ApostropheLBrace) => postfix_expr(p),
        k => {
            let found = super::describe_kind(k);
            p.error(format!(
                "expected a variable, a concatenation or a call, found {found}"
            ));
            None
        }
    }
}

/// 範囲 `[msb : lsb]` (A.2.5 packed_dimension / unpacked_dimension) を `Range` ノードにする。
/// 次が `[` でなければ何もせず `None`。
///
/// SystemVerilog の次元 (`[size]`、`[]`、`[$]`、`[*]`、`[type]`) は `UN0001` を出して `Range` のまま閉じる
/// (`[size]` は子が `'[' Expr ']'`)。
pub fn range(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    if !p.at_punct(Punct::LBracket) {
        return None;
    }
    let m = p.start();
    let _ = p.nested(|p| {
        p.bump(); // [
        if matches!(
            p.current(),
            TokenKind::Punct(Punct::RBracket | Punct::Dollar | Punct::Star)
        ) || p.current().keyword().is_some_and(|k| {
            // §7.8 連想配列のインデックスの型 `[integer]`、`[string]`
            is_sv_expr_keyword(k) || matches!(k, Keyword::Integer | Keyword::Time | Keyword::Real)
        }) {
            unsupported_diag(
                p,
                "SystemVerilog unsized, queue or associative dimension",
                "M3",
            );
            p.skip_until(SELECT_STOP, TokenSet::EMPTY);
            p.expect_punct(Punct::RBracket);
            return;
        }
        let a = expr(p);
        if a.is_none() {
            p.skip_until(
                SELECT_STOP.with(TokenKind::Punct(Punct::Colon)),
                TokenSet::EMPTY,
            );
        }
        if p.eat_punct(Punct::Colon) {
            if expr(p).is_none() {
                p.skip_until(SELECT_STOP, TokenSet::EMPTY);
            }
        } else if a.is_some() && p.at_punct(Punct::RBracket) {
            // §7.4.2 `[size]` (C 形式の unpacked 次元) は SystemVerilog。
            unsupported_diag(p, "SystemVerilog unpacked dimension `[size]`", "M3");
        } else if a.is_some() && !p.at_eof() && !p.at_set(SELECT_STOP) {
            p.err_recover("expected `:` or `]`", SELECT_STOP, TokenSet::EMPTY);
        }
        p.expect_punct(Punct::RBracket);
    });
    Some(m.complete(p, SyntaxKind::Range))
}

/// 遅延 `#5`、`#d`、`#(1:2:3)`、`#(1, 2, 3)`、`#1.5`、`#1ns` (§9.4.1、A.2.2.3 delay3/delay2/delay_value)
/// を `Delay` ノードにする。次が `#` でなければ何もせず `None`。文・ネットの宣言・連続代入・ゲート・
/// 代入内の遅延で使う。
///
/// 子: `'#'` の後に `LiteralExpr` (数値・実数・時間リテラル)、`NameExpr`、または
/// `'(' MinTypMaxExpr-or-Expr {',' MinTypMaxExpr-or-Expr} ')'` (括弧はこのノードの直接の子)。
pub fn delay(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    if !p.at_punct(Punct::Hash) {
        return None;
    }
    let m = p.start();
    p.bump(); // #
    match p.current() {
        TokenKind::UnsizedDecimal | TokenKind::IntSize => {
            // A.2.2.3 delay_value の数値は unsigned_number だけ (基数付きの数値は無い)。`#1 'h5` は
            // 遅延 `1` の後に式 `'h5` が続くと読む (lexer はサイズと `'` の間の空白を許すので
            // `1` を `IntSize` にするが、ここではサイズにしない。§5.7.1、A.8.7)。`#4'd5` も同じ。
            let n = p.start();
            p.bump();
            p.complete_expr(n, SyntaxKind::LiteralExpr, 0);
        }
        TokenKind::RealLit | TokenKind::TimeLit | TokenKind::IntBase => {
            literal(p);
        }
        TokenKind::Ident | TokenKind::EscapedIdent => {
            let n = p.start();
            p.bump();
            p.complete_expr(n, SyntaxKind::NameExpr, 0);
        }
        TokenKind::Punct(Punct::LParen) => {
            let _ = p.nested(|p| {
                p.bump(); // (
                loop {
                    if mintypmax_expr(p).is_none() {
                        p.skip_until(LIST_STOP, TokenSet::EMPTY);
                    }
                    if !p.eat_punct(Punct::Comma) {
                        break;
                    }
                }
                p.expect_punct(Punct::RParen);
            });
        }
        k => {
            let found = super::describe_kind(k);
            p.error(format!("expected a delay value, found {found}"));
        }
    }
    Some(m.complete(p, SyntaxKind::Delay))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keywords::KeywordVersion;
    use crate::lexer::lex_file;
    use crate::parser::{ParseOptions, PreprocessedTokens, parse_with};
    use svsim_common::diag::DiagSink;
    use svsim_common::source::{FileOrigin, SourceMap};

    fn sexpr(src: &str) -> (String, usize) {
        let mut sm = SourceMap::new();
        let f = sm.add_file(
            FileOrigin::Virtual { name: "t.v".into() },
            src.as_bytes().to_vec(),
        );
        let mut d = DiagSink::new();
        let ts = lex_file(src.as_bytes(), f, Some(KeywordVersion::V1364_2005), &mut d);
        let t = parse_with(
            PreprocessedTokens {
                file: f,
                tokens: &ts,
            },
            &ParseOptions::default(),
            &mut d,
            |p| {
                let _ = expr(p);
            },
        );
        (t.to_sexpr(t.root_id()), d.len())
    }

    #[test]
    fn infix_table_star_before_rparen_is_not_an_operator() {
        // §5.12: `*)` は属性の終わり。
        let (s, n) = sexpr("a *)");
        assert!(s.starts_with("(SourceText (NameExpr Ident) (Error"), "{s}");
        assert_eq!(n, 1);
    }

    #[test]
    fn unary_chain_is_iterative() {
        // 単項の連鎖は再帰しない (深さ 5000 でもスタックを使わない)。§11.4
        let src = format!("{}a", "~".repeat(5000));
        let (s, n) = sexpr(&src);
        assert!(s.contains("Error"));
        assert_eq!(n, 1, "SY0004 1 件");
    }
}
