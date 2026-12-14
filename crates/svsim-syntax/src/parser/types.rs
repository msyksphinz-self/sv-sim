//! データ型、ネット型、宣言、パラメータのパース (IEEE 1800-2023 §6、M1-T5)。
//!
//! - ネットの宣言 (§6.7、A.2.1.3 net_declaration): `NetDecl`。`wire`/`tri` 以外のネット型、強度、
//!   `vectored`/`scalared` は構文のみ (sema が `UN`、M2)。
//! - 変数の宣言 (§6.8): `reg`/`integer`/`time`/`real`/`realtime`/`event` の `VarDecl`。
//! - パラメータ (§6.20): `parameter`/`localparam` の `ParamDecl`、ヘッダの `ParamPortList`。
//! - `genvar` (§27.4): `GenvarDecl` (構文のみ)。
//! - `specparam` は M1-T6b (module.rs) が扱う。
//!
//! SystemVerilog の型:
//! - 単純な型キーワード (`logic`、`bit`、`int` 等、§6.11) は `UN0001` を出し、そのキーワードだけを
//!   `DataType` の中の `Unsupported` ノードにして、残り (符号・範囲・宣言子) を普通に読む
//!   (`logic [7:0] a;` は `VarDecl` になり、後続の宣言も正しく読める)。
//! - `typedef`・`struct`・`enum` 等の複合の構文は `UN0001` を出し、宣言 1 つ分 (`;` まで、括弧の対応を
//!   とる) を `Unsupported` ノードにする。

use super::{CompletedMarker, Marker, Parser, TokenSet, expr, sync};
use crate::keywords::Keyword;
use crate::syntax_kind::SyntaxKind;
use crate::token::{Punct, TokenKind};

/// 宣言の中の回復で止まる位置 (この手前で止まる)。
const DECL_STOP: TokenSet = sync::BLOCK_END
    .union(sync::TOP_START)
    .union(sync::ITEM_START)
    .union(sync::STMT_START);

/// ネット型のキーワード (`wire tri wand wor tri0 tri1 trireg supply0 supply1 triand trior uwire`、§6.7) なら `true`。
pub fn is_net_type(kind: TokenKind) -> bool {
    use Keyword as K;
    matches!(
        kind,
        TokenKind::Kw(
            K::Wire
                | K::Tri
                | K::Wand
                | K::Wor
                | K::Tri0
                | K::Tri1
                | K::Trireg
                | K::Supply0
                | K::Supply1
                | K::Triand
                | K::Trior
                | K::Uwire
        )
    )
}

/// Verilog の変数の型キーワード (`reg integer time real realtime event`、§6.8、§6.11、§6.12、§15.5)。
pub(super) fn is_var_type_kw(kind: TokenKind) -> bool {
    use Keyword as K;
    matches!(
        kind,
        TokenKind::Kw(K::Reg | K::Integer | K::Time | K::Real | K::Realtime | K::Event)
    )
}

/// SystemVerilog の単純な型キーワード (§6.11 の整数型、§6.12 `shortreal`、§6.16 `string`、§6.14 `chandle`)。
/// `DataType` の中で `UN` にして、その後の範囲・宣言子は普通に読む。
pub(super) fn is_sv_simple_type_kw(kind: TokenKind) -> bool {
    use Keyword as K;
    matches!(
        kind,
        TokenKind::Kw(
            K::Logic
                | K::Bit
                | K::Byte
                | K::Shortint
                | K::Int
                | K::Longint
                | K::Shortreal
                | K::String
                | K::Chandle
        )
    )
}

/// SystemVerilog の複合の宣言を始めるキーワード (宣言 1 つ分を `Unsupported` にする)。
fn is_sv_complex_decl_kw(kind: TokenKind) -> bool {
    use Keyword as K;
    matches!(
        kind,
        TokenKind::Kw(
            K::Typedef | K::Struct | K::Union | K::Enum | K::Var | K::Nettype | K::Interconnect
        )
    )
}

/// 強度のキーワード (§28.11、A.2.2.2 strength0 / strength1)。
fn is_drive_strength_kw(kind: TokenKind) -> bool {
    use Keyword as K;
    matches!(
        kind,
        TokenKind::Kw(
            K::Supply0
                | K::Strong0
                | K::Pull0
                | K::Weak0
                | K::Highz0
                | K::Supply1
                | K::Strong1
                | K::Pull1
                | K::Weak1
                | K::Highz1
        )
    )
}

/// 電荷強度のキーワード (§28.11、A.2.2.2 charge_strength)。
fn is_charge_strength_kw(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Kw(Keyword::Small | Keyword::Medium | Keyword::Large)
    )
}

/// 次のトークンが宣言 (ネット・変数・`parameter`/`localparam`・`genvar`・`event`、
/// および `UN` で回復する SystemVerilog の型) を始めるなら `true`。ポート宣言 (`input` 等) と
/// `specparam` は含まない (module.rs が扱う)。
pub fn at_decl_start(p: &Parser<'_>) -> bool {
    let k = p.current();
    is_net_type(k)
        || is_var_type_kw(k)
        || is_sv_simple_type_kw(k)
        || is_sv_complex_decl_kw(k)
        || matches!(
            k,
            TokenKind::Kw(Keyword::Parameter | Keyword::Localparam | Keyword::Genvar)
        )
}

/// 宣言 1 つ (`NetDecl`・`VarDecl`・`ParamDecl`・`GenvarDecl`、末尾の `;` を含む) を読み、
/// `m` をその種類で閉じる。`m` は呼び出し側が属性の前で開いたマーカ (parser/mod.rs の doc)。
/// [`at_decl_start`] が `true` のときに呼ぶ。
///
/// SystemVerilog の複合の宣言 (`typedef` 等) は `m` を `Unsupported` で閉じる (`UN0001`)。
/// [`at_decl_start`] が `false` のトークンで呼ばれたら `SY0001` を出し、`;` まで読み飛ばして
/// `m` を `Error` で閉じる。
pub fn decl(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    let k = p.current();
    if matches!(k, TokenKind::Kw(Keyword::Parameter | Keyword::Localparam)) {
        param_decl(p, true);
        end_decl(p);
        return m.complete(p, SyntaxKind::ParamDecl);
    }
    if is_net_type(k) {
        net_decl(p);
        return m.complete(p, SyntaxKind::NetDecl);
    }
    if is_var_type_kw(k) || is_sv_simple_type_kw(k) {
        // A.2.1.3 data_declaration (Verilog の部分): data_type list_of_variable_decl_assignments ;
        data_type_or_implicit(p);
        declarators(p, false);
        end_decl(p);
        return m.complete(p, SyntaxKind::VarDecl);
    }
    if k == TokenKind::Kw(Keyword::Genvar) {
        // §27.4 genvar_declaration ::= genvar list_of_genvar_identifiers ;
        p.bump();
        p.expect_ident();
        while p.eat_punct(Punct::Comma) {
            p.expect_ident();
        }
        end_decl(p);
        return m.complete(p, SyntaxKind::GenvarDecl);
    }
    if is_sv_complex_decl_kw(k) {
        let kw = k.keyword().map_or("", |k| k.as_str());
        expr::unsupported_diag(p, &format!("SystemVerilog declaration `{kw}`"), "M3");
        p.skip_balanced();
        return m.complete(p, SyntaxKind::Unsupported);
    }
    p.error(format!(
        "expected a declaration, found {}",
        super::describe_kind(k)
    ));
    p.skip_until(DECL_STOP, sync::SEMI);
    m.complete(p, SyntaxKind::Error)
}

/// 宣言の終わりの `;`。無ければ、次が行頭・同期点・ファイルの終わりなら挿入したことにし
/// (`SY0002`)、それ以外は `;` まで読み飛ばす (`SY0001`)。
fn end_decl(p: &mut Parser<'_>) {
    if p.eat_punct(Punct::Semi) {
        return;
    }
    use crate::token::TokenFlags;
    if p.at_eof() || p.at_set(DECL_STOP) || p.nth_flags(0).contains(TokenFlags::AT_LINE_START) {
        p.expect_punct(Punct::Semi);
    } else {
        p.err_recover("expected `,` or `;`", DECL_STOP, sync::SEMI);
    }
}

/// 宣言子の並び `Declarator {',' Declarator}`。`param` なら初期化子を min:typ:max で読む
/// (A.2.4 param_assignment の constant_mintypmax_expression)。
fn declarators(p: &mut Parser<'_>, param: bool) {
    declarator(p, param);
    while p.eat_punct(Punct::Comma) {
        declarator(p, param);
    }
}

/// 宣言子 1 つ (A.2.4 net_decl_assignment / variable_decl_assignment / param_assignment):
/// `Ident {Range} ['=' Expr]`。
fn declarator(p: &mut Parser<'_>, param: bool) -> CompletedMarker {
    let m = p.start();
    if p.expect_ident() {
        while expr::range(p).is_some() {}
        if p.eat_punct(Punct::Eq) {
            let e = if param {
                expr::mintypmax_expr(p)
            } else {
                expr::expr(p)
            };
            if e.is_none() {
                p.skip_until(
                    DECL_STOP.union(TokenSet::puncts(&[
                        Punct::Comma,
                        Punct::Semi,
                        Punct::RParen,
                    ])),
                    TokenSet::EMPTY,
                );
            }
        }
    }
    m.complete(p, SyntaxKind::Declarator)
}

/// ネットの宣言の `;` まで (§6.7、A.2.1.3 net_declaration の Verilog の部分):
/// `net_type [drive_strength | charge_strength] [vectored | scalared] [DataType] [delay3]
/// list_of_net_decl_assignments ;`。
fn net_decl(p: &mut Parser<'_>) {
    p.bump(); // net_type
    if p.at_punct(Punct::LParen) {
        let k1 = p.nth(1);
        if is_charge_strength_kw(k1) {
            // §28.11 charge_strength ::= ( small | medium | large )
            let s = p.start();
            p.bump();
            p.bump();
            p.expect_punct(Punct::RParen);
            s.complete(p, SyntaxKind::ChargeStrength);
        } else if is_drive_strength_kw(k1) {
            drive_strength(p);
        }
    }
    if !p.eat_kw(Keyword::Vectored) {
        p.eat_kw(Keyword::Scalared);
    }
    data_type_or_implicit(p);
    expr::delay(p);
    declarators(p, false);
    end_decl(p);
}

/// 駆動強度 `( strength0 , strength1 )` (§28.11、A.2.2.2 drive_strength) を `DriveStrength` にする。
/// 次が `(` で、その次が強度のキーワードのときに呼ぶ。
pub(crate) fn drive_strength(p: &mut Parser<'_>) -> CompletedMarker {
    let s = p.start();
    p.bump(); // (
    for i in 0..2 {
        if is_drive_strength_kw(p.current()) {
            p.bump();
        } else {
            let found = super::describe_kind(p.current());
            p.error(format!("expected a drive strength, found {found}"));
            break;
        }
        if i == 0 && !p.expect_punct(Punct::Comma) {
            break;
        }
    }
    if !p.at_punct(Punct::RParen) {
        p.skip_until(
            DECL_STOP.union(TokenSet::puncts(&[Punct::RParen, Punct::Semi])),
            TokenSet::EMPTY,
        );
    }
    p.expect_punct(Punct::RParen);
    s.complete(p, SyntaxKind::DriveStrength)
}

/// 型の部分 (`DataType` ノード) を読む: `[reg|integer|time|real|realtime|event] [signed|unsigned] {Range}`。
/// 何も無ければ (暗黙の型で符号も範囲も無い) 何もせず `None`。ポート・関数の戻り値・宣言で使う。
/// ネット型のキーワードは読まない (呼び出し側が [`is_net_type`] で見て消費する)。
///
/// SystemVerilog の単純な型キーワード (`logic`、`bit`、`int` 等) は `UN0001` を出して、その 1 トークンを
/// `DataType` の子の `Unsupported` ノードにし、続く符号・範囲は普通に読む。
pub fn data_type_or_implicit(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    let k = p.current();
    let sign = |k: TokenKind| matches!(k, TokenKind::Kw(Keyword::Signed | Keyword::Unsigned));
    if !(is_var_type_kw(k)
        || is_sv_simple_type_kw(k)
        || sign(k)
        || k == TokenKind::Punct(Punct::LBracket))
    {
        return None;
    }
    let m = p.start();
    if is_var_type_kw(k) {
        p.bump();
    } else if is_sv_simple_type_kw(k) {
        let kw = k.keyword().map_or("", |k| k.as_str());
        let u = p.start();
        expr::unsupported_diag(p, &format!("SystemVerilog data type `{kw}`"), "M3");
        p.bump();
        u.complete(p, SyntaxKind::Unsupported);
    }
    if sign(p.current()) {
        p.bump();
    }
    while expr::range(p).is_some() {}
    Some(m.complete(p, SyntaxKind::DataType))
}

/// パラメータの宣言の本体 (`;` を除く): `('parameter' | 'localparam') [DataType] Declarator {',' Declarator}`。
///
/// `body` が `false` (ヘッダの `#(...)` の中) なら、`,` の後が `parameter`/`localparam` のときは
/// そこで止まる (次の `ParamDecl` になる)。キーワードの無い項目 (`#(W = 8)`、1800-2023 A.1.3 の
/// list_of_param_assignments) も読む (そのときは子にキーワードが無い)。
fn param_decl(p: &mut Parser<'_>, body: bool) {
    if matches!(
        p.current(),
        TokenKind::Kw(Keyword::Parameter | Keyword::Localparam)
    ) {
        p.bump();
    }
    if p.at_kw(Keyword::Type) {
        // §6.20.3 型パラメータ。
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog type parameter", "M3");
        p.bump();
        // `type T = int` の `int` 等は型のキーワードなので、項目の区切りだけで止める。
        p.skip_until(
            sync::BLOCK_END
                .union(sync::TOP_START)
                .union(TokenSet::puncts(&[
                    Punct::Comma,
                    Punct::Semi,
                    Punct::RParen,
                ])),
            TokenSet::EMPTY,
        );
        u.complete(p, SyntaxKind::Unsupported);
        return;
    }
    data_type_or_implicit(p);
    declarator(p, true);
    loop {
        if !p.at_punct(Punct::Comma) {
            break;
        }
        if !body && !matches!(p.nth(1), TokenKind::Ident | TokenKind::EscapedIdent) {
            break;
        }
        p.bump();
        declarator(p, true);
    }
}

/// モジュールのヘッダのパラメータの並び `#( parameter W = 8, ... )` (A.1.3) を `ParamPortList` ノードにする。
/// 次が `#` でなければ何もせず `None`。
///
/// 子: `'#' '(' [ParamDecl {',' ParamDecl}] ')'`。`parameter` を省いた続きの項目
/// (`#(parameter A = 1, B = 2)` の `B = 2`) は `Declarator` として直前の `ParamDecl` に入れる。
/// 先頭の項目のキーワードの省略 (`#(W = 8)`) と空の並び `#()` は 1800-2023 A.1.3 に従って受ける。
/// キーワードを省いた項目に暗黙の型 (`#([7:0] W = 8)`、`#(signed W = 8)`) を書くのは誤り (`SY0001`。A.1.3)。
pub fn param_port_list(p: &mut Parser<'_>) -> Option<CompletedMarker> {
    if !p.at_punct(Punct::Hash) {
        return None;
    }
    let m = p.start();
    p.bump(); // #
    if !p.at_punct(Punct::LParen) {
        p.expect_punct(Punct::LParen);
        return Some(m.complete(p, SyntaxKind::ParamPortList));
    }
    let _ = p.nested(|p| {
        p.bump(); // (
        if p.eat_punct(Punct::RParen) {
            return;
        }
        let item_stop = DECL_STOP.union(TokenSet::puncts(&[
            Punct::Comma,
            Punct::RParen,
            Punct::Semi,
        ]));
        loop {
            let k = p.current();
            if matches!(k, TokenKind::Kw(Keyword::Parameter | Keyword::Localparam))
                || p.at_ident()
                || is_var_type_kw(k)
                || is_sv_simple_type_kw(k)
                || matches!(
                    k,
                    TokenKind::Kw(Keyword::Signed | Keyword::Unsigned | Keyword::Type)
                )
                || k == TokenKind::Punct(Punct::LBracket)
            {
                if matches!(
                    k,
                    TokenKind::Kw(Keyword::Signed | Keyword::Unsigned)
                        | TokenKind::Punct(Punct::LBracket)
                ) {
                    // A.1.3: `parameter`/`localparam` を省いた要素は `data_type list_of_param_assignments`
                    // (または先頭の `list_of_param_assignments`) で、暗黙の型 (`implicit_data_type`:
                    // 符号と範囲だけ) は書けない (`parameter` の後の `data_type_or_implicit` だけが許す)。
                    // 誤りを出し、回復のため同じ形で読む。
                    p.error(format!(
                        "a parameter port declaration without `parameter` or `localparam` needs an explicit data type; found {} (implicit type; IEEE 1800-2023 A.1.3, §6.20.1)",
                        super::describe_kind(k)
                    ));
                }
                let d = p.start();
                param_decl(p, false);
                d.complete(p, SyntaxKind::ParamDecl);
            } else {
                p.err_recover(
                    format!(
                        "expected a parameter declaration, found {}",
                        super::describe_kind(k)
                    ),
                    item_stop,
                    TokenSet::EMPTY,
                );
            }
            if !p.at_punct(Punct::Comma) && !p.at_punct(Punct::RParen) && !p.at_eof() {
                p.err_recover("expected `,` or `)`", item_stop, TokenSet::EMPTY);
            }
            if !p.eat_punct(Punct::Comma) {
                break;
            }
        }
        p.expect_punct(Punct::RParen);
    });
    Some(m.complete(p, SyntaxKind::ParamPortList))
}
