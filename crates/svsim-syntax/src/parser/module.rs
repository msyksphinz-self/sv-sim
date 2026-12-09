//! 最上位、モジュール、ポート、インスタンスとその配列、generate、ゲート、関数・タスク、
//! specify/specparam の読み飛ばしのパース (IEEE 1800-2023 §23, §27〜§30、M1-T6b)。
//!
//! モジュール項目の中の文は [`super::stmt::statement`] を、宣言は [`super::types::decl`] を呼ぶ。
//!
//! # 扱う構文 (plan.md §1.3)
//! | 構文 | 条 | ノード | M1 の扱い |
//! |---|---|---|---|
//! | `module`/`macromodule` | §23.2 | `ModuleDecl` | 実行 |
//! | ヘッダのパラメータ `#(...)` | §23.2, A.1.3 | `ParamPortList` (types.rs) | 実行 |
//! | ANSI ポート `(input wire [7:0] a, ...)` | §23.2.2.2 | `PortList` / `AnsiPort` | 実行 |
//! | 非 ANSI ポート `(a, .b(c), {d, e})` と本体の `input a;` | §23.2.2.1 | `PortList` / `Port` / `PortDecl` | 実行 |
//! | `assign` | §10.3 | `ContinuousAssign` / `NetAssign` | 実行 |
//! | `initial` / `always` | §9.2 | `InitialConstruct` / `AlwaysConstruct` | 実行 |
//! | インスタンス (順序・名前付きの接続、`#(...)`) | §23.3, §23.10.2 | `ModuleInstantiation` / `HierInstance` | 実行 |
//! | インスタンスの配列 `u[3:0]` | §23.3.3.5 | `InstanceArray` | 構文のみ (M2) |
//! | `function` / `task` | §13.3, §13.4 | `FunctionDecl` / `TaskDecl` | 実行 |
//! | `generate`、ループ・条件・case の generate | §27 | `GenerateRegion` 等 | 構文のみ (M2) |
//! | ゲート | §28 | `GateInstantiation` / `GateInstance` | 構文のみ (M2) |
//! | `defparam` | §23.10.1 | `Defparam` | 構文のみ (M2) |
//! | `specify ... endspecify` / `specparam` | §30, §30.4 | `SpecifyBlock` / `Specparam` | 読み飛ばして無視 |
//! | UDP (`primitive`)、`config` | §29, §33 | `Unsupported` (`UN0001`) | 未対応 |
//! | SystemVerilog の項目 (`package`、`class`、`always_ff` 等) | — | `Unsupported` (`UN0001`) | 未対応 (M3 以降) |
//!
//! # 木の形
//! 子の並びは `syntax_kind.rs` の各列挙子の doc のとおり (T6b で生じた差は M1-T6c で doc に反映した:
//! UDP の形の `ModuleInstantiation` の強度・遅延と `HierInstance` の名前の省略、`AnsiPort` の初期値、
//! generate の空の本体の `';'`、ゲートの強度 1 個、SystemVerilog の部分の `Unsupported` 等)。
//!
//! # 1364-2005 の文法との差の扱い (M1-T6ab-fix)
//! - 裸の `begin ... end` は generate の構文の本体と `generate ... endgenerate` の中 (1364-2001 互換) でだけ
//!   `GenerateBlock`。モジュール直下などでは `SY0001` ([`module_item`])。領域の入れ子は `SY0001`。
//! - `for (genvar i = 0; ...)` の `genvar` は SystemVerilog (`UN0001`、`Unsupported` の子)。
//! - 関数・タスクの本体 (`tf_body`): ネット・`genvar` の宣言と文の後の宣言は `SY0001`。2 つ目以降の文、
//!   文の無い本体、利用者定義の型の宣言、`automatic`/`static`/`const`、関数の空の `()` は `UN0001`。
//! - 空の項目 `;` (最上位・モジュール項目・generate の項目の位置) は 1800-2023 では合法 (A.1.11)、
//!   1364-2005 には無い。キーワード表が SystemVerilog なら診断なし、Verilog なら警告 `SY0007` で受理する
//!   (`empty_item`、M1-T6d)。

use svsim_common::diag::{Diagnostic, Label};

use super::{
    CompletedMarker, Marker, Parser, TokenSet, attr, expr, is_assign_op, skip_brackets_ahead, stmt,
    sync, types,
};
use crate::keywords::Keyword as K;
use crate::syntax_kind::SyntaxKind as S;
use crate::token::{Punct, TokenFlags, TokenKind};

// ------------------------------------------------------------------------------------------------
// 同期集合
// ------------------------------------------------------------------------------------------------

/// モジュールの本体を読むのをやめる位置 (`endmodule` の書き忘れの回復)。入れ子のモジュール
/// (§23.4) は SystemVerilog なので、`module` が来たら前のモジュールが閉じていないとみなす。
const TOP_RESTART: TokenSet = TokenSet::keywords(&[
    K::Module,
    K::Macromodule,
    K::Primitive,
    K::Config,
    K::Package,
    K::Endmodule,
]);

/// モジュール項目の中の回復で止まる位置 (この手前で止まる)。
const ITEM_STOP: TokenSet = sync::ITEM_START
    .union(sync::BLOCK_END)
    .union(sync::TOP_START)
    .union(TokenSet::keywords(&[K::Begin, K::If, K::For, K::Case]));

/// 並び (ポート・接続) の項目の中の回復で止まる位置。
const LIST_STOP: TokenSet = ITEM_STOP.union(TokenSet::puncts(&[
    Punct::Comma,
    Punct::RParen,
    Punct::Semi,
]));

/// generate の領域の項目の並びの終わり。
const REGION_END: TokenSet = TOP_RESTART.union(TokenSet::keywords(&[K::Endgenerate]));

/// generate のブロックの項目の並びの終わり。
const BLOCK_END: TokenSet = REGION_END.union(TokenSet::keywords(&[K::End]));

/// 関数・タスクの本体を読むのをやめる位置 (終わりのキーワードの書き忘れの回復)。
///
/// ネット型 (`wire` 等) も含む: 関数・タスクの本体にネットは宣言できない (1364-2005 A.2.6/A.2.7、
/// 1800-2023 A.2.7) ので、本体の文の後のネット宣言は終わりのキーワードの書き忘れとみなす。
/// ただし最初の文より前のネット宣言は、本体の中の誤った宣言として `SY0001` にする ([`tf_body`])。
const TF_BODY_STOP: TokenSet = TOP_RESTART
    .union(sync::BLOCK_END)
    .union(TokenSet::keywords(&[
        K::Function,
        K::Task,
        K::Initial,
        K::Always,
        // ネット型 (types::is_net_type と同じ)
        K::Wire,
        K::Tri,
        K::Wand,
        K::Wor,
        K::Tri0,
        K::Tri1,
        K::Trireg,
        K::Supply0,
        K::Supply1,
        K::Triand,
        K::Trior,
        K::Uwire,
    ]));

// ------------------------------------------------------------------------------------------------
// トークンの分類
// ------------------------------------------------------------------------------------------------

/// ポートの方向 `input output inout` (§23.2.2、A.2.1.2)。`ref` (SystemVerilog) は含まない。
fn is_direction(k: TokenKind) -> bool {
    matches!(k, TokenKind::Kw(K::Input | K::Output | K::Inout))
}

/// 識別子 (単純・エスケープ)。
fn is_ident(k: TokenKind) -> bool {
    matches!(k, TokenKind::Ident | TokenKind::EscapedIdent)
}

/// ゲートのキーワード (§28、A.3.1 gate_instantiation)。
fn is_gate_kw(k: TokenKind) -> bool {
    matches!(
        k,
        TokenKind::Kw(
            K::And
                | K::Nand
                | K::Or
                | K::Nor
                | K::Xor
                | K::Xnor
                | K::Buf
                | K::Not
                | K::Bufif0
                | K::Bufif1
                | K::Notif0
                | K::Notif1
                | K::Pullup
                | K::Pulldown
                | K::Nmos
                | K::Pmos
                | K::Cmos
                | K::Rnmos
                | K::Rpmos
                | K::Rcmos
                | K::Tran
                | K::Rtran
                | K::Tranif0
                | K::Tranif1
                | K::Rtranif0
                | K::Rtranif1
        )
    )
}

/// 強度のキーワード (§28.11、A.2.2.2 strength0 / strength1)。stmt.rs も使う。
pub(super) fn is_strength_kw(k: TokenKind) -> bool {
    matches!(
        k,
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

/// 宣言を始めるキーワード ([`types::at_decl_start`] と同じ分類を、先読みしたトークンに使う版)。
/// ポートの方向は含まない。
fn is_decl_kw(k: TokenKind) -> bool {
    types::is_net_type(k)
        || matches!(
            k,
            TokenKind::Kw(
                K::Reg
                    | K::Integer
                    | K::Time
                    | K::Real
                    | K::Realtime
                    | K::Event
                    | K::Parameter
                    | K::Localparam
                    | K::Genvar
                    // SystemVerilog (types.rs が UN にする)
                    | K::Logic
                    | K::Bit
                    | K::Byte
                    | K::Shortint
                    | K::Int
                    | K::Longint
                    | K::Shortreal
                    | K::String
                    | K::Chandle
                    | K::Typedef
                    | K::Struct
                    | K::Union
                    | K::Enum
                    | K::Var
                    | K::Nettype
                    | K::Interconnect
            )
        )
}

/// ANSI 形式のポートの並びを始めるトークンなら `true` (§23.2.2.2)。方向・ネット型・変数の型・
/// SystemVerilog の型と、`型名 名前` (SystemVerilog のインタフェースのポート・利用者定義の型)。
fn is_ansi_start(p: &Parser<'_>, n: usize) -> bool {
    let k = p.nth(n);
    is_direction(k)
        || is_decl_kw(k)
        || matches!(
            k,
            TokenKind::Kw(K::Ref | K::Interface | K::Signed | K::Unsigned)
                | TokenKind::Punct(Punct::LBracket)
        )
        || (is_ident(k)
            && (is_ident(p.nth(n + 1)) || p.nth_at(n + 1, TokenKind::Punct(Punct::Dot))))
}

/// 次から始まる属性 `(* ... *)` の並びを先読みで飛ばし、その後のトークンの位置 (0 = 次) を返す。
/// 属性が閉じていなければ 0 (呼び出し側は属性が無いものとして扱い、属性のパースが誤りを出す)。
fn skip_attrs_ahead(p: &Parser<'_>) -> usize {
    let mut n = 0;
    while p.nth_at(n, TokenKind::Punct(Punct::LParen))
        && p.nth_at(n + 1, TokenKind::Punct(Punct::Star))
        && !p.nth_at(n + 2, TokenKind::Punct(Punct::RParen))
    {
        let mut i = n + 2;
        loop {
            match p.nth(i) {
                TokenKind::Eof => return 0,
                TokenKind::Punct(Punct::Semi) => return 0,
                TokenKind::Punct(Punct::Star)
                    if p.nth_at(i + 1, TokenKind::Punct(Punct::RParen)) =>
                {
                    break;
                }
                _ => i += 1,
            }
        }
        n = i + 2;
    }
    n
}

// ------------------------------------------------------------------------------------------------
// 共通の部品
// ------------------------------------------------------------------------------------------------

/// `UN0001` を出し、次のトークン 1 個を `Unsupported` ノードにする。
#[inline(never)]
fn unsupported_token(p: &mut Parser<'_>, what: &str, milestone: &str) {
    let u = p.start();
    expr::unsupported_diag(p, what, milestone);
    p.bump();
    u.complete(p, S::Unsupported);
}

/// SystemVerilog の終わりのラベル `endmodule : m` (§23.2 等)。あれば `UN0001` を出して `Unsupported` にする。
fn end_label(p: &mut Parser<'_>) {
    if !p.at_punct(Punct::Colon) {
        return;
    }
    let u = p.start();
    expr::unsupported_diag(p, "SystemVerilog end label `: name`", "M3");
    p.bump();
    if p.at_ident() {
        p.bump();
    }
    u.complete(p, S::Unsupported);
}

/// 項目の終わりの `;`。無ければ、次が行頭・同期点・ファイルの終わりなら挿入したことにし
/// (`SY0002`)、それ以外は `;` まで読み飛ばす (`SY0001`)。
fn end_semi(p: &mut Parser<'_>) {
    if p.eat_punct(Punct::Semi) {
        return;
    }
    if p.at_eof() || p.at_set(ITEM_STOP) || p.nth_flags(0).contains(TokenFlags::AT_LINE_START) {
        p.expect_punct(Punct::Semi);
    } else {
        p.err_recover("expected `,` or `;`", ITEM_STOP, sync::SEMI);
    }
}

/// `m` を開いた項目を誤りとして閉じる: `SY0001` を出し、少なくとも 1 トークン、`;` (含む) か
/// モジュール項目の始まり (含まない) までを `m` の子にして `Error` で閉じる。
#[inline(never)]
fn error_item(p: &mut Parser<'_>, m: Marker, msg: String) -> CompletedMarker {
    p.error(msg);
    let first = p.current();
    p.bump_raw();
    if first != TokenKind::Punct(Punct::Semi) {
        while !p.at_eof() && !p.at_set(ITEM_STOP) {
            let k = p.current();
            p.bump_raw();
            if k == TokenKind::Punct(Punct::Semi) {
                break;
            }
        }
    }
    m.complete(p, S::Error)
}

/// `UN0001` を出して、`m` を開いた構文を `end_kw` (含む) まで読み飛ばし、`Unsupported` で閉じる。
/// `end_kw` の前にモジュールの始まり (`module` 等、[`TOP_RESTART`]) が来たらその手前で止まる。
/// 終わりのキーワードは正常な消費として読む (続く項目の誤りを報告できるように。回復 3)。
#[inline(never)]
fn unsupported_until(
    p: &mut Parser<'_>,
    m: Marker,
    what: &str,
    milestone: &str,
    end_kw: K,
) -> CompletedMarker {
    expr::unsupported_diag(p, what, milestone);
    p.bump_raw(); // 始まりのキーワード
    while !p.at_eof() {
        if p.at_kw(end_kw) {
            p.bump();
            if p.at_punct(Punct::Colon) && is_ident(p.nth(1)) {
                p.bump();
                p.bump();
            }
            break;
        }
        if p.at_set(TOP_RESTART) {
            break;
        }
        p.bump_raw();
    }
    m.complete(p, S::Unsupported)
}

/// `UN0001` を出して、`m` を開いた構文を文 1 つ分 ([`Parser::skip_balanced`]。`else` が続けば
/// その枝も) 読み飛ばし、`Unsupported` で閉じる。
#[inline(never)]
fn unsupported_stmt_like(
    p: &mut Parser<'_>,
    m: Marker,
    what: &str,
    milestone: &str,
) -> CompletedMarker {
    expr::unsupported_diag(p, what, milestone);
    p.bump_raw();
    p.skip_balanced();
    while p.at_kw(K::Else) {
        p.bump_raw();
        p.skip_balanced();
    }
    // 未対応の構文 1 つを読み終えたので、続く項目の誤り・未対応は報告する (回復 3 の「回復」ではない)。
    p.end_recovery();
    m.complete(p, S::Unsupported)
}

/// 並び (ポート・接続・引数) の項目の後の誤りの回復: `SY0001` を出し、括弧の組を対応をとって
/// 読み飛ばしながら、深さ 0 の `,`・`)`・`;`・項目の始まりの手前までを `Error` にする
/// (`.a(x) .b(y)` の `.b(y)` の `)` で止まらないように)。
#[inline(never)]
fn recover_in_list(p: &mut Parser<'_>, msg: &str) {
    p.error(msg);
    if p.at_eof() || p.at_set(LIST_STOP) {
        return;
    }
    let m = p.start();
    while !p.at_eof() && !p.at_set(LIST_STOP) {
        let before = p.token_pos();
        expr::skip_group(p);
        if p.token_pos() == before {
            p.bump_raw();
        }
    }
    m.complete(p, S::Error);
}

/// 並び (ポート・接続・引数) の項目の後で、閉じの `)` が抜けたとみなす位置なら `true`: `)` 自身、
/// ファイルの終わり、`;`、モジュール項目の始まり等 ([`LIST_STOP`] のうち `,` 以外)。呼び出し側は
/// ループを抜けて `)` を期待し、無ければ挿入したことにする (`SY0002`、plan.md §3.5 回復 1。M1-T6c)。
fn at_list_close(p: &Parser<'_>) -> bool {
    p.at_punct(Punct::RParen) || p.at_eof() || (p.at_set(LIST_STOP) && !p.at_punct(Punct::Comma))
}

/// 宣言子 1 つ (A.2.4): `Ident {Range} ['=' Expr]`。
fn declarator(p: &mut Parser<'_>) {
    let m = p.start();
    if p.expect_ident() {
        while expr::range(p).is_some() {}
        if p.eat_punct(Punct::Eq) && expr::expr(p).is_none() {
            p.skip_until(LIST_STOP, TokenSet::EMPTY);
        }
    }
    m.complete(p, S::Declarator);
}

/// 括弧の中の式 `( Expr )` (generate の条件・case の式)。括弧はこの関数を呼んだノードの子になる。
fn paren_cond(p: &mut Parser<'_>) {
    if !p.expect_punct(Punct::LParen) {
        return;
    }
    if expr::expr(p).is_none() {
        p.skip_until(
            ITEM_STOP.union(TokenSet::puncts(&[Punct::RParen, Punct::Semi])),
            TokenSet::EMPTY,
        );
    }
    p.expect_punct(Punct::RParen);
}

// ------------------------------------------------------------------------------------------------
// 最上位 (A.1.2 description)
// ------------------------------------------------------------------------------------------------

/// 最上位の項目 1 つ (A.1.2 description) を読み、今のノード (`SourceText`) の子にする:
/// `ModuleDecl`、未対応の構文 (UDP・`config`・SystemVerilog の `package` 等。`UN0001` と `Unsupported`)、
/// それ以外 (`SY0001` と回復。次の最上位の項目の始まりまでを `Error` にする)。
///
/// ファイルの終わりでは呼ばない ([`super::parse_file`] が保証する)。トークンを 1 つ以上消費する。
pub fn description(p: &mut Parser<'_>) {
    let m = p.start();
    attr::attributes(p);
    let k = p.current();
    match k {
        // 空の項目 `;` (1800-2023 A.1.2 description ::= {attribute_instance} package_item、
        // A.1.11 package_item ::= package_or_generate_item_declaration ::= ... | `;`)。
        TokenKind::Punct(Punct::Semi) => empty_item(p, m),
        TokenKind::Kw(K::Module | K::Macromodule) => {
            module_decl(p, m);
        }
        // §29 UDP、§33 config: M1 では未対応 (plan.md §1.3)。
        TokenKind::Kw(K::Primitive) => {
            unsupported_until(
                p,
                m,
                "user-defined primitive (UDP)",
                "a later milestone",
                K::Endprimitive,
            );
        }
        TokenKind::Kw(K::Config) => {
            unsupported_until(
                p,
                m,
                "configuration (`config`)",
                "a later milestone",
                K::Endconfig,
            );
        }
        // SystemVerilog の設計単位 (§3.3〜§3.9、§8、§17、§26)。
        TokenKind::Kw(K::Package) => {
            unsupported_until(p, m, "SystemVerilog `package`", "M3", K::Endpackage);
        }
        TokenKind::Kw(K::Interface) => {
            unsupported_until(p, m, "SystemVerilog `interface`", "M3", K::Endinterface);
        }
        TokenKind::Kw(K::Program) => {
            unsupported_until(p, m, "SystemVerilog `program`", "M3", K::Endprogram);
        }
        TokenKind::Kw(K::Class) => {
            unsupported_until(p, m, "SystemVerilog `class`", "M3", K::Endclass);
        }
        TokenKind::Kw(K::Checker) => {
            unsupported_until(p, m, "SystemVerilog `checker`", "M3", K::Endchecker);
        }
        TokenKind::Kw(K::Virtual) if p.nth_at(1, TokenKind::Kw(K::Class)) => {
            unsupported_until(p, m, "SystemVerilog `class`", "M3", K::Endclass);
        }
        TokenKind::Kw(K::Virtual) if p.nth_at(1, TokenKind::Kw(K::Interface)) => {
            unsupported_until(p, m, "SystemVerilog `interface`", "M3", K::Endinterface);
        }
        TokenKind::Kw(K::Function) => {
            unsupported_until(
                p,
                m,
                "SystemVerilog compilation-unit `function`",
                "M3",
                K::Endfunction,
            );
        }
        TokenKind::Kw(K::Task) => {
            unsupported_until(
                p,
                m,
                "SystemVerilog compilation-unit `task`",
                "M3",
                K::Endtask,
            );
        }
        TokenKind::Kw(
            K::Typedef | K::Import | K::Export | K::Timeunit | K::Timeprecision | K::Bind | K::Let,
        ) => {
            unsupported_stmt_like(p, m, "SystemVerilog compilation-unit item", "M3");
        }
        // §33.3 ライブラリのマップファイルの宣言 (config と同じく未対応)。
        TokenKind::Kw(K::Library | K::Include) => {
            unsupported_stmt_like(p, m, "library map declaration", "a later milestone");
        }
        _ if is_decl_kw(k) => {
            unsupported_stmt_like(p, m, "SystemVerilog compilation-unit declaration", "M3");
        }
        _ => {
            // 最上位に書けないもの: 次の最上位の項目の始まりまでを Error にする (回復 2)。
            if p.at_eof() {
                // 属性だけで終わったファイル。
                p.error("expected a module after the attribute");
                m.complete(p, S::Error);
                return;
            }
            let found = super::describe_kind(k);
            p.error(format!("expected `module`, found {found}"));
            p.bump();
            while !p.at_eof() && !p.at_set(sync::TOP_START) {
                p.bump();
            }
            m.complete(p, S::Error);
        }
    }
}

// ------------------------------------------------------------------------------------------------
// モジュール (§23.2)
// ------------------------------------------------------------------------------------------------

/// モジュールの宣言 (§23.2、A.1.2 module_declaration):
/// `('module' | 'macromodule') Ident [ParamPortList] [PortList] ';' {ModuleItem} 'endmodule'`。
fn module_decl(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // module | macromodule
    if matches!(p.current(), TokenKind::Kw(K::Static | K::Automatic)) {
        // §23.2 module の寿命 (SystemVerilog)。
        unsupported_token(p, "SystemVerilog module lifetime", "M3");
    }
    p.expect_ident();
    types::param_port_list(p);
    if p.at_punct(Punct::LParen) {
        port_list(p);
    }
    if !p.eat_punct(Punct::Semi) {
        if p.at_eof() || p.at_set(ITEM_STOP) || p.nth_flags(0).contains(TokenFlags::AT_LINE_START) {
            p.expect_punct(Punct::Semi);
        } else {
            p.err_recover(
                "expected `;` after the module header",
                ITEM_STOP,
                sync::SEMI,
            );
        }
    }
    item_list(p, TOP_RESTART);
    p.expect_kw(K::Endmodule);
    end_label(p);
    m.complete(p, S::ModuleDecl)
}

/// モジュール項目の並び。`stop` のトークン (この手前) かファイルの終わりで止まる。
fn item_list(p: &mut Parser<'_>, stop: TokenSet) {
    while !p.at_eof() && !p.at_set(stop) {
        let before = p.token_pos();
        module_item(p);
        if p.token_pos() == before {
            p.err_and_bump("expected a module item");
        }
    }
}

/// ポートの並び `( ... )` (A.1.3 list_of_ports / list_of_port_declarations) を `PortList` にする。
/// 次が `(` のときに呼ぶ。
///
/// 最初の項目が方向・型で始まれば ANSI 形式 (§23.2.2.2、全項目を `AnsiPort`)、そうでなければ
/// 非 ANSI 形式 (§23.2.2.1、全項目を `Port`)。`()` は項目 0 個。
pub fn port_list(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    let _ = p.nested(|p| {
        p.bump(); // (
        if p.eat_punct(Punct::RParen) {
            return;
        }
        let ansi = is_ansi_start(p, skip_attrs_ahead(p));
        loop {
            if ansi {
                ansi_port(p);
            } else {
                port(p);
            }
            if p.eat_punct(Punct::Comma) {
                continue;
            }
            if ansi && is_direction(p.current()) {
                // `(input a output b)`: `,` の書き忘れ。挿入したことにして次のポートを読む。
                p.expect_punct(Punct::Comma);
                continue;
            }
            if at_list_close(p) {
                break;
            }
            recover_in_list(p, "expected `,` or `)` in the port list");
            if !p.eat_punct(Punct::Comma) {
                break;
            }
        }
        p.expect_punct(Punct::RParen);
    });
    m.complete(p, S::PortList)
}

/// ANSI 形式のポート (A.1.3 ansi_port_declaration):
/// `{Attribute} [direction] [net_type] [DataType] Ident {Range} ['=' Expr]`。
fn ansi_port(p: &mut Parser<'_>) {
    let m = p.start();
    attr::attributes(p);
    if is_direction(p.current()) {
        p.bump();
    } else if p.at_kw(K::Ref) {
        unsupported_token(p, "SystemVerilog `ref` port", "M3");
    }
    if types::is_net_type(p.current()) {
        p.bump();
    } else if p.at_kw(K::Var) {
        unsupported_token(p, "SystemVerilog `var` port", "M3");
    }
    if p.at_kw(K::Interface)
        || (p.at_ident() && (is_ident(p.nth(1)) || p.nth_at(1, TokenKind::Punct(Punct::Dot))))
    {
        // §25.5 インタフェースのポート、§6.18 利用者定義の型 (SystemVerilog)。
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog interface port or user-defined type", "M3");
        p.bump();
        if p.at_punct(Punct::Dot) {
            p.bump();
            if p.at_ident() {
                p.bump();
            }
        }
        u.complete(p, S::Unsupported);
    } else {
        types::data_type_or_implicit(p);
    }
    if p.at_punct(Punct::Dot) {
        // §23.2.2.2 の明示的なポート `.a(b)` (SystemVerilog)。
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog explicit ANSI port `.name(expr)`", "M3");
        while !p.at_eof() && !p.at_set(LIST_STOP) {
            if p.at_punct(Punct::LParen) {
                expr::skip_group(p);
            } else {
                p.bump();
            }
        }
        u.complete(p, S::Unsupported);
        m.complete(p, S::AnsiPort);
        return;
    }
    if p.expect_ident() {
        while expr::range(p).is_some() {}
        if p.eat_punct(Punct::Eq) && expr::expr(p).is_none() {
            p.skip_until(LIST_STOP, TokenSet::EMPTY);
        }
    }
    m.complete(p, S::AnsiPort);
}

/// 非 ANSI 形式のポート (A.1.3 port): `[Expr]` または `'.' Ident '(' [Expr] ')'`。
/// 式は port_expression (`a`、`a[3:0]`、`{a, b}`) を式として読む (形の検査は sema)。
fn port(p: &mut Parser<'_>) {
    let m = p.start();
    if p.at_punct(Punct::Dot) {
        p.bump();
        p.expect_port_name();
        if p.expect_punct(Punct::LParen) {
            if !p.at_punct(Punct::RParen) && expr::expr(p).is_none() {
                p.skip_until(LIST_STOP, TokenSet::EMPTY);
            }
            p.expect_punct(Punct::RParen);
        }
    } else if !p.at_punct(Punct::Comma) && !p.at_punct(Punct::RParen) && expr::expr(p).is_none() {
        p.skip_until(LIST_STOP, TokenSet::EMPTY);
    }
    m.complete(p, S::Port);
}

// ------------------------------------------------------------------------------------------------
// モジュール項目 (A.1.4)
// ------------------------------------------------------------------------------------------------

/// モジュール項目 1 つ (A.1.4 module_item。前置の属性を含む) を読み、今のノードの子にする。
///
/// generate の領域・ブロックの中の項目 (A.4.2 generate_item) もこれで読む (ループ・条件・case の
/// generate を含む)。トークンを 1 つも消費しないことはない (読めないトークンは `SY0001` を出して
/// `Error` にする)。ファイルの終わりでは呼ばない。
///
/// 裸の `begin ... end` (generate のブロック) は、generate の構文の本体 (`generate_item`) と
/// generate の領域 (`generate ... endgenerate`) の中でだけ `GenerateBlock` として受ける。領域の中の
/// 裸のブロックは 1364-2005/1800-2023 の文法 (A.4.2) には無いが、1364-2001 (generate_item に
/// generate_block を含む) との互換のため受理する。それ以外 (モジュール直下、領域の外の
/// generate のブロックの項目) の裸の `begin` は `SY0001` (ブロックを読んで `Error` で包む)。
pub fn module_item(p: &mut Parser<'_>) {
    item(p, false);
}

/// [`module_item`] の本体。`generate_body` なら generate の構文の本体 (裸の `begin` を受ける)。
fn item(p: &mut Parser<'_>, generate_body: bool) {
    let m = p.start();
    attr::attributes(p);
    let k = p.current();
    match k {
        // 空の項目 `;` (1800-2023 A.1.4 module_item → non_port_module_item → module_or_generate_item →
        // module_common_item → module_or_generate_item_declaration → A.1.11
        // package_or_generate_item_declaration の `;`。generate の項目 (A.4.2 generate_item) も同じ)。
        TokenKind::Punct(Punct::Semi) => empty_item(p, m),
        TokenKind::Kw(K::Input | K::Output | K::Inout) => {
            port_decl(p, m);
        }
        TokenKind::Kw(K::Specparam) => {
            specparam(p, m);
        }
        TokenKind::Kw(K::Specify) => {
            specify_block(p, m);
        }
        TokenKind::Kw(K::Assign) => {
            continuous_assign(p, m);
        }
        TokenKind::Kw(K::Initial) => {
            // §9.2.1 initial_construct ::= initial statement_or_null
            p.bump();
            stmt::statement(p);
            m.complete(p, S::InitialConstruct);
        }
        TokenKind::Kw(K::Always) => {
            // §9.2.2 always_construct ::= always statement
            p.bump();
            stmt::statement(p);
            m.complete(p, S::AlwaysConstruct);
        }
        TokenKind::Kw(K::Function) => {
            function_decl(p, m);
        }
        TokenKind::Kw(K::Task) => {
            task_decl(p, m);
        }
        TokenKind::Kw(K::Generate) => {
            generate_region(p, m);
        }
        TokenKind::Kw(K::For) => {
            loop_generate(p, m);
        }
        TokenKind::Kw(K::If) => {
            if_generate(p, m);
        }
        TokenKind::Kw(K::Case) => {
            case_generate(p, m);
        }
        TokenKind::Kw(K::Begin) => {
            if generate_body || p.in_generate_region() {
                generate_block(p, m);
            } else {
                bare_begin(p, m);
            }
        }
        TokenKind::Kw(K::Defparam) => {
            defparam(p, m);
        }
        TokenKind::Ident | TokenKind::EscapedIdent => {
            ident_item(p, m);
        }
        _ if is_gate_kw(k) => {
            gate_instantiation(p, m);
        }
        _ if types::at_decl_start(p) => {
            types::decl(p, m);
        }
        _ => {
            other_item(p, m);
        }
    }
}

/// 空の項目 `;` (最上位・モジュール項目・generate の項目の位置。M1-T6d)。
///
/// IEEE 1800-2023 では合法 (A.1.11 package_or_generate_item_declaration の `;`。最上位は A.1.2
/// description の package_item、モジュール項目は A.1.4 の module_common_item を経由する)。
/// 1364-2005 の文法 (A.1.3 description、A.1.5 module_item / module_or_generate_item) には無いが、
/// 主要なツールは受理する (VCS 互換、V-48)。キーワード表が SystemVerilog なら診断なし、Verilog なら
/// 警告 `SY0007` を出して受理する ([`super::ParseOptions::keyword_version`])。
///
/// ノードは作らない: `;` のトークン (と前置の属性のノード) をそのまま今のノードの子にする
/// (ロスレス。generate の空の本体の `';'` と同じ扱い。AST の項目の列挙には現れない)。
fn empty_item(p: &mut Parser<'_>, m: Marker) {
    if !p.options().keyword_version.is_systemverilog() {
        let d = Diagnostic::warning(
            "empty item `;` is not allowed by IEEE 1364-2005 (accepted as in SystemVerilog)",
        )
        .with_code(super::SY0007)
        .with_label(Label::primary(p.current_span(), "remove this `;`"));
        p.emit_warning(d);
    }
    m.abandon(p);
    p.bump(); // ;
}

/// モジュール項目のうち、SystemVerilog の構文 (`UN0001`) と誤り (`SY0001`)。
#[inline(never)]
fn other_item(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    let k = p.current();
    let TokenKind::Kw(kw) = k else {
        if p.at_eof() {
            p.error("expected a module item after the attribute");
            return m.complete(p, S::Error);
        }
        let found = super::describe_kind(k);
        return error_item(p, m, format!("expected a module item, found {found}"));
    };
    let name = kw.as_str();
    match kw {
        // §9.2.2.2〜§9.2.2.4、§9.2.3 (SystemVerilog の手続き)
        K::AlwaysComb | K::AlwaysFf | K::AlwaysLatch | K::Final => {
            unsupported_stmt_like(p, m, &format!("SystemVerilog `{name}`"), "M3")
        }
        K::Class => unsupported_until(p, m, "SystemVerilog `class`", "M3", K::Endclass),
        K::Interface => unsupported_until(p, m, "SystemVerilog `interface`", "M3", K::Endinterface),
        K::Program => unsupported_until(p, m, "SystemVerilog `program`", "M3", K::Endprogram),
        K::Checker => unsupported_until(p, m, "SystemVerilog `checker`", "M3", K::Endchecker),
        K::Covergroup => unsupported_until(p, m, "SystemVerilog `covergroup`", "M3", K::Endgroup),
        K::Property => unsupported_until(p, m, "SystemVerilog `property`", "M3", K::Endproperty),
        K::Sequence => unsupported_until(p, m, "SystemVerilog `sequence`", "M3", K::Endsequence),
        K::Clocking => unsupported_until(p, m, "SystemVerilog `clocking`", "M3", K::Endclocking),
        K::Default if p.nth_at(1, TokenKind::Kw(K::Clocking)) => {
            unsupported_until(p, m, "SystemVerilog `clocking`", "M3", K::Endclocking)
        }
        K::Virtual if p.nth_at(1, TokenKind::Kw(K::Class)) => {
            unsupported_until(p, m, "SystemVerilog `class`", "M3", K::Endclass)
        }
        K::Modport
        | K::Import
        | K::Export
        | K::Assert
        | K::Assume
        | K::Cover
        | K::Restrict
        | K::Bind
        | K::Let
        | K::Alias
        | K::Timeunit
        | K::Timeprecision
        | K::Default
        | K::Virtual
        | K::Const
        | K::Static
        | K::Automatic
        | K::Rand
        | K::Ref
        | K::Constraint
        | K::Unique
        | K::Unique0
        | K::Priority
        | K::Global => unsupported_stmt_like(p, m, &format!("SystemVerilog `{name}`"), "M3"),
        _ => error_item(p, m, format!("expected a module item, found `{name}`")),
    }
}

/// 識別子で始まるモジュール項目: モジュールのインスタンス化 (§23.3)、または SystemVerilog の構文。
fn ident_item(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    let k1 = p.nth(1);
    match k1 {
        // `foo #(...) u (...)`、`foo #5 u (...)` (UDP の遅延)、`foo (strong0, weak1) u (...)`、
        // `foo (a, b)` (名前なしの UDP のインスタンス)
        TokenKind::Punct(Punct::Hash | Punct::LParen) => module_instantiation(p, m),
        TokenKind::Ident | TokenKind::EscapedIdent => {
            // `foo u (...)`、`foo u [3:0] (...)` はインスタンス。`T x;`、`T x = 1;` は
            // SystemVerilog の利用者定義の型の宣言 (§6.18)。
            let n = skip_brackets_ahead(p, 2);
            if p.nth_at(n, TokenKind::Punct(Punct::LParen)) {
                module_instantiation(p, m)
            } else {
                unsupported_stmt_like(p, m, "SystemVerilog user-defined type declaration", "M3")
            }
        }
        // `T [3:0] x;` (packed の次元付きの利用者定義の型、§6.18。Verilog のキーワード表で読んだ
        // `logic [3:0] x;` もこの形)。インスタンスの名前の前に `[` は来ない (A.4.1.1)。
        TokenKind::Punct(Punct::LBracket) if stmt::at_user_type_decl(p) => {
            stmt::user_type_decl(p, m)
        }
        // `pkg::T x;`、`intf.mp x;` 等 (SystemVerilog)。
        TokenKind::Punct(Punct::ColonColon) => {
            unsupported_stmt_like(p, m, "SystemVerilog package scope", "M3")
        }
        // `lbl : begin ... end` (SystemVerilog の generate のブロックの前置ラベル)
        TokenKind::Punct(Punct::Colon) => {
            unsupported_stmt_like(p, m, "SystemVerilog labeled generate block", "M3")
        }
        _ => error_item(
            p,
            m,
            "expected a module item; statements must be inside `initial` or `always`".to_string(),
        ),
    }
}

/// 本体のポート宣言 (§23.2.2.1、A.2.1.2。関数・タスクの旧形式の引数宣言 A.2.7 tf_item_declaration も):
/// `direction [net_type] [DataType] Declarator {',' Declarator} ';'`。
///
/// 型の位置の識別子 (`input foo_t a;`、1800-2023 A.2.1.2 の net_port_type / variable_port_type、
/// A.2.7 tf_port_declaration の data_type の type_identifier) は SystemVerilog の利用者定義の型
/// (§6.18) なので `UN0001` (その識別子を `Unsupported` にして、宣言子は普通に読む)。
fn port_decl(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // input | output | inout
    if types::is_net_type(p.current()) {
        p.bump();
    } else if p.at_kw(K::Var) {
        unsupported_token(p, "SystemVerilog `var` port", "M3");
    }
    if p.at_ident() && is_ident(p.nth(1)) {
        unsupported_token(p, "SystemVerilog user-defined port type", "M3");
    } else {
        types::data_type_or_implicit(p);
    }
    declarator(p);
    while p.eat_punct(Punct::Comma) {
        declarator(p);
    }
    end_semi(p);
    m.complete(p, S::PortDecl)
}

/// `specparam` の宣言 (§30.4、A.2.1.1 specparam_declaration)。中身は読まずに `;` までを
/// `Specparam` ノードにする (plan.md §1.3: 読み飛ばして無視)。
fn specparam(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // specparam
    while !p.at_eof() && !p.at_punct(Punct::Semi) && !p.at_set(ITEM_STOP) {
        p.bump();
    }
    p.expect_punct(Punct::Semi);
    m.complete(p, S::Specparam)
}

/// `specify ... endspecify` (§30、A.7.1 specify_block)。中身は読まずに `SpecifyBlock` ノードにする
/// (plan.md §1.3: 読み飛ばして無視)。`endspecify` が無ければ `endmodule` 等の手前で止まり `SY0002`。
fn specify_block(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // specify
    while !p.at_eof() && !p.at_kw(K::Endspecify) && !p.at_set(TOP_RESTART) {
        p.bump();
    }
    p.expect_kw(K::Endspecify);
    m.complete(p, S::SpecifyBlock)
}

/// 連続代入 (§10.3、A.6.1 continuous_assign):
/// `'assign' [DriveStrength] [Delay] NetAssign {',' NetAssign} ';'`。
fn continuous_assign(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // assign
    if p.at_punct(Punct::LParen) && is_strength_kw(p.nth(1)) {
        types::drive_strength(p);
    }
    expr::delay(p);
    loop {
        // A.6.1 net_assignment ::= net_lvalue = expression
        let a = p.start();
        if expr::lvalue(p).is_none() {
            p.skip_until(LIST_STOP.with(TokenKind::Punct(Punct::Eq)), TokenSet::EMPTY);
        }
        if p.expect_punct(Punct::Eq) && expr::expr(p).is_none() {
            p.skip_until(LIST_STOP, TokenSet::EMPTY);
        }
        a.complete(p, S::NetAssign);
        if !p.eat_punct(Punct::Comma) {
            break;
        }
    }
    end_semi(p);
    m.complete(p, S::ContinuousAssign)
}

/// `defparam` (§23.10.1、A.2.1.1 defparam_assignment):
/// `'defparam' DefparamAssign {',' DefparamAssign} ';'`。`DefparamAssign` は `Expr '=' Expr`
/// (右辺は constant_mintypmax_expression)。
fn defparam(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // defparam
    loop {
        let a = p.start();
        if expr::lvalue(p).is_none() {
            p.skip_until(LIST_STOP.with(TokenKind::Punct(Punct::Eq)), TokenSet::EMPTY);
        }
        if p.expect_punct(Punct::Eq) && expr::mintypmax_expr(p).is_none() {
            p.skip_until(LIST_STOP, TokenSet::EMPTY);
        }
        a.complete(p, S::DefparamAssign);
        if !p.eat_punct(Punct::Comma) {
            break;
        }
    }
    end_semi(p);
    m.complete(p, S::Defparam)
}

// ------------------------------------------------------------------------------------------------
// インスタンス (§23.3) とゲート (§28)
// ------------------------------------------------------------------------------------------------

/// モジュールのインスタンス化 (§23.3、A.4.1.1 module_instantiation。UDP のインスタンス A.5.4 も同じ形):
/// `Ident [DriveStrength] [ParamValueAssign | Delay] HierInstance {',' HierInstance} ';'`。
fn module_instantiation(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // モジュール名
    if p.at_punct(Punct::LParen) && is_strength_kw(p.nth(1)) {
        types::drive_strength(p);
    }
    if p.at_punct(Punct::Hash) {
        if p.nth_at(1, TokenKind::Punct(Punct::LParen)) {
            param_value_assign(p);
        } else {
            // `foo #5 u (...)`: UDP のインスタンスの遅延 (A.5.4 delay2)。
            expr::delay(p);
        }
    }
    loop {
        hier_instance(p);
        if !p.eat_punct(Punct::Comma) {
            break;
        }
    }
    end_semi(p);
    m.complete(p, S::ModuleInstantiation)
}

/// パラメータの上書き `#(4)`、`#(.W(4))` (§23.10.2、A.4.1.1 parameter_value_assignment):
/// `'#' '(' [Connection {',' Connection}] ')'`。
fn param_value_assign(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    p.bump(); // #
    connection_list(p, true);
    m.complete(p, S::ParamValueAssign)
}

/// 1 つのインスタンス (A.4.1.1 hierarchical_instance):
/// `[Ident [InstanceArray]] '(' [Connection {',' Connection}] ')'`。
fn hier_instance(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    if p.at_ident() {
        p.bump();
        instance_array(p);
    }
    if p.at_punct(Punct::LParen) {
        connection_list(p, false);
    } else {
        p.expect_punct(Punct::LParen);
    }
    m.complete(p, S::HierInstance)
}

/// インスタンスの配列の次元 `[3:0]` (§23.3.3.5、§28.3.5)。次が `[` でなければ何もしない。
fn instance_array(p: &mut Parser<'_>) {
    if !p.at_punct(Punct::LBracket) {
        return;
    }
    let m = p.start();
    while expr::range(p).is_some() {}
    m.complete(p, S::InstanceArray);
}

/// 接続の並び `( [Connection {',' Connection}] )`。括弧はこの関数を呼んだノードの子になる。
/// `param` ならパラメータの値 (min:typ:max を許す)、そうでなければポートの接続。
fn connection_list(p: &mut Parser<'_>, param: bool) {
    if !p.expect_punct(Punct::LParen) {
        return;
    }
    let _ = p.nested(|p| {
        if p.eat_punct(Punct::RParen) {
            return;
        }
        loop {
            connection(p, param);
            if p.eat_punct(Punct::Comma) {
                continue;
            }
            if p.at_punct(Punct::Dot) {
                // `(.a(x) .b(y))`: `,` の書き忘れ。挿入したことにして次の接続を読む (ANSI ポートと同じ)。
                p.expect_punct(Punct::Comma);
                continue;
            }
            if at_list_close(p) {
                break;
            }
            recover_in_list(p, "expected `,` or `)`");
            if !p.eat_punct(Punct::Comma) {
                break;
            }
        }
        p.expect_punct(Punct::RParen);
    });
}

/// 接続 1 つ (A.4.1.1 ordered_port_connection / named_port_connection /
/// ordered_parameter_assignment / named_parameter_assignment):
/// - `{Attribute} [Expr]` → `OrderedConnection` (空の接続は子なし)
/// - `{Attribute} '.' Ident '(' [Expr] ')'` → `NamedConnection`
/// - `.*`、`.a` (括弧なし) は SystemVerilog (§23.3.2.3, §23.3.2.4) なので `UN0001` と `Unsupported`。
fn connection(p: &mut Parser<'_>, param: bool) {
    let m = p.start();
    attr::attributes(p);
    if p.at_punct(Punct::Dot) {
        if p.nth_at(1, TokenKind::Punct(Punct::Star)) {
            let u = p.start();
            expr::unsupported_diag(p, "SystemVerilog wildcard port connection `.*`", "M3");
            p.bump();
            p.bump();
            u.complete(p, S::Unsupported);
            m.complete(p, S::NamedConnection);
            return;
        }
        if is_ident(p.nth(1)) && !p.nth_at(2, TokenKind::Punct(Punct::LParen)) {
            let u = p.start();
            expr::unsupported_diag(
                p,
                "SystemVerilog implicit named port connection `.name`",
                "M3",
            );
            p.bump();
            p.bump();
            u.complete(p, S::Unsupported);
            m.complete(p, S::NamedConnection);
            return;
        }
        p.bump(); // .
        p.expect_port_name();
        if p.expect_punct(Punct::LParen) {
            let _ = p.nested(|p| {
                if !p.at_punct(Punct::RParen) {
                    let e = if param {
                        expr::mintypmax_expr(p)
                    } else {
                        expr::expr(p)
                    };
                    if e.is_none() {
                        p.skip_until(LIST_STOP, TokenSet::EMPTY);
                    }
                }
                p.expect_punct(Punct::RParen);
            });
        }
        m.complete(p, S::NamedConnection);
        return;
    }
    if !p.at_punct(Punct::Comma) && !p.at_punct(Punct::RParen) {
        let e = if param {
            expr::mintypmax_expr(p)
        } else {
            expr::expr(p)
        };
        if e.is_none() {
            p.skip_until(LIST_STOP, TokenSet::EMPTY);
        }
    }
    m.complete(p, S::OrderedConnection);
}

/// ゲートのインスタンス化 (§28、A.3.1 gate_instantiation。構文のみ、M2):
/// `gate_kw [DriveStrength] [Delay] GateInstance {',' GateInstance} ';'`。
fn gate_instantiation(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // ゲートのキーワード
    if p.at_punct(Punct::LParen) && is_strength_kw(p.nth(1)) {
        gate_strength(p);
    }
    expr::delay(p);
    loop {
        gate_instance(p);
        if !p.eat_punct(Punct::Comma) {
            break;
        }
    }
    end_semi(p);
    m.complete(p, S::GateInstantiation)
}

/// ゲートの強度 `(strong0, weak1)`、`(pull1)` (§28.11、A.3.1 drive_strength / pullup_strength) を
/// `DriveStrength` にする。次が `(` で、その次が強度のキーワードのときに呼ぶ。
fn gate_strength(p: &mut Parser<'_>) {
    let m = p.start();
    p.bump(); // (
    loop {
        if is_strength_kw(p.current()) {
            p.bump();
        } else {
            let found = super::describe_kind(p.current());
            p.error(format!("expected a drive strength, found {found}"));
            p.skip_until(
                ITEM_STOP.union(TokenSet::puncts(&[Punct::RParen, Punct::Semi])),
                TokenSet::EMPTY,
            );
            break;
        }
        if !p.eat_punct(Punct::Comma) {
            break;
        }
    }
    p.expect_punct(Punct::RParen);
    m.complete(p, S::DriveStrength);
}

/// ゲートの 1 インスタンス (A.3.1): `[Ident [InstanceArray]] '(' Expr {',' Expr} ')'`。
fn gate_instance(p: &mut Parser<'_>) {
    let m = p.start();
    if p.at_ident() {
        p.bump();
        instance_array(p);
    }
    if p.expect_punct(Punct::LParen) {
        let _ = p.nested(|p| {
            loop {
                if expr::expr(p).is_none() {
                    p.skip_until(LIST_STOP, TokenSet::EMPTY);
                }
                if !p.eat_punct(Punct::Comma) {
                    break;
                }
            }
            p.expect_punct(Punct::RParen);
        });
    }
    m.complete(p, S::GateInstance);
}

// ------------------------------------------------------------------------------------------------
// generate (§27、構文のみ M2)
// ------------------------------------------------------------------------------------------------

/// `nested` で包んだ構文を閉じる: 入れ子の上限を超えた (`Err`) なら `m` を `Error` で閉じる。
fn complete_nested<T>(
    p: &mut Parser<'_>,
    m: Marker,
    r: Result<T, CompletedMarker>,
    kind: S,
) -> CompletedMarker {
    match r {
        Ok(_) => m.complete(p, kind),
        Err(_) => m.complete(p, S::Error),
    }
}

/// `generate ... endgenerate` (§27.3、A.4.2 generate_region): `'generate' {ModuleItem} 'endgenerate'`。
///
/// 領域の中の `generate` (領域の入れ子) は書けない (1364-2005 §12.4、1800-2023 A.4.2 の generate_item に
/// generate_region は無い)。`SY0001` を出し、内側の領域を読んで `Error` で包む。
fn generate_region(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    if p.in_generate_region() {
        p.error("generate regions cannot be nested");
        let inner = p.start();
        generate_region_inner(p, inner);
        return m.complete(p, S::Error);
    }
    let prev = p.set_in_generate_region(true);
    let cm = generate_region_inner(p, m);
    p.set_in_generate_region(prev);
    cm
}

/// [`generate_region`] の中身 (入れ子の検査の後)。
fn generate_region_inner(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    let r = p.nested(|p| {
        p.bump(); // generate
        item_list(p, REGION_END);
        p.expect_kw(K::Endgenerate);
    });
    complete_nested(p, m, r, S::GenerateRegion)
}

/// generate の構文の本体でも generate の領域の中でもない裸の `begin` (モジュール直下など)。
/// 1364-2005/1800-2023 では書けない (A.1.4 module_item、A.4.2)。`SY0001` を出し、
/// generate のブロックとして読んで `Error` で包む。
#[inline(never)]
fn bare_begin(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.error(
        "a bare `begin ... end` is not allowed here; use it as the body of a generate construct \
         or inside `generate ... endgenerate`",
    );
    let inner = p.start();
    generate_block(p, inner);
    m.complete(p, S::Error)
}

/// generate の本体 1 つ (A.4.2 generate_block。1364-2005 generate_block_or_null):
/// `;` (空。今のノードの子のトークン) か、モジュール項目 1 つ (`begin ... end` を含む)。
fn generate_item(p: &mut Parser<'_>) {
    if p.eat_punct(Punct::Semi) {
        return;
    }
    if p.at_eof() || p.at_set(sync::BLOCK_END.union(sync::TOP_START)) || p.at_kw(K::Else) {
        let found = super::describe_kind(p.current());
        p.error(format!("expected a generate item, found {found}"));
        return;
    }
    item(p, true);
}

/// 名前付き・名前なしの generate のブロック (§27.3、A.4.2 generate_block):
/// `'begin' [':' Ident] {ModuleItem} 'end'`。
fn generate_block(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    let r = p.nested(|p| {
        p.bump(); // begin
        if p.eat_punct(Punct::Colon) {
            p.expect_ident();
        }
        item_list(p, BLOCK_END);
        p.expect_kw(K::End);
        end_label(p);
    });
    complete_nested(p, m, r, S::GenerateBlock)
}

/// 条件の generate (§27.5、A.4.2 if_generate_construct):
/// `'if' '(' Expr ')' GenerateItem ['else' GenerateItem]`。
fn if_generate(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    let r = p.nested(|p| {
        p.bump(); // if
        paren_cond(p);
        generate_item(p);
        if p.eat_kw(K::Else) {
            generate_item(p);
        }
    });
    complete_nested(p, m, r, S::IfGenerate)
}

/// ループの generate (§27.4、A.4.2 loop_generate_construct):
/// `'for' '(' ['genvar'] VariableAssign ';' Expr ';' VariableAssign ')' GenerateItem`。
fn loop_generate(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    let r = p.nested(|p| {
        p.bump(); // for
        if p.expect_punct(Punct::LParen) {
            if loop_header(p).is_none() {
                p.skip_until(
                    ITEM_STOP.union(TokenSet::puncts(&[Punct::RParen])),
                    TokenSet::EMPTY,
                );
            }
            p.expect_punct(Punct::RParen);
        }
        generate_item(p);
    });
    complete_nested(p, m, r, S::LoopGenerate)
}

/// ループの generate の `(` と `)` の間。途中で誤りがあれば `None` (診断は出してある)。
fn loop_header(p: &mut Parser<'_>) -> Option<()> {
    // 1800-2023 A.4.2 genvar_initialization ::= [genvar] genvar_identifier = constant_expression。
    // 1364-2005 A.4.2 genvar_initialization に `genvar` は無い (SystemVerilog、UN0001)。
    if p.at_kw(K::Genvar) {
        unsupported_token(p, "SystemVerilog `genvar` in a loop generate", "M3");
    }
    variable_assign(p)?;
    p.expect_punct(Punct::Semi).then_some(())?;
    expr::expr(p)?;
    p.expect_punct(Punct::Semi).then_some(())?;
    variable_assign(p)?;
    Some(())
}

/// `i = 0` (A.4.2 genvar_initialization / genvar_iteration) を `VariableAssign` にする。
/// SystemVerilog の `i++`・`i += 1` (genvar_iteration の代入演算子・増減) は `UN0001`。
fn variable_assign(p: &mut Parser<'_>) -> Option<()> {
    let m = p.start();
    let lhs = expr::lvalue(p);
    let ok = match lhs {
        None => false,
        Some(_) if p.at_punct(Punct::Eq) => {
            p.bump();
            expr::expr(p).is_some()
        }
        // `i++` は lvalue の後置として Unsupported になっている。
        Some(e) if e.marker.kind() == S::Unsupported => true,
        Some(_) if is_assign_op(p.current()) => {
            unsupported_token(p, "SystemVerilog assignment operator", "M3");
            expr::expr(p).is_some()
        }
        Some(_) => p.expect_punct(Punct::Eq),
    };
    m.complete(p, S::VariableAssign);
    ok.then_some(())
}

/// case の generate (§27.5、A.4.2 case_generate_construct):
/// `'case' '(' Expr ')' {CaseGenerateItem} 'endcase'`。
fn case_generate(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    let r = p.nested(|p| {
        p.bump(); // case
        paren_cond(p);
        let stop = TOP_RESTART.union(TokenSet::keywords(&[K::Endcase, K::Endgenerate, K::End]));
        while !p.at_eof() && !p.at_set(stop) {
            let before = p.token_pos();
            case_generate_item(p);
            if p.token_pos() == before {
                p.err_and_bump("expected a case generate item");
            }
        }
        p.expect_kw(K::Endcase);
    });
    complete_nested(p, m, r, S::CaseGenerate)
}

/// case の generate の項目 (A.4.2 case_generate_item):
/// `(Expr {',' Expr} | 'default') [':'] GenerateItem` (`default` の後の `:` は省略可)。
fn case_generate_item(p: &mut Parser<'_>) {
    let m = p.start();
    if p.eat_kw(K::Default) {
        p.eat_punct(Punct::Colon);
    } else {
        loop {
            if expr::expr(p).is_none() {
                p.skip_until(
                    ITEM_STOP.union(TokenSet::puncts(&[Punct::Colon, Punct::Comma])),
                    TokenSet::EMPTY,
                );
            }
            if !p.eat_punct(Punct::Comma) {
                break;
            }
        }
        p.expect_punct(Punct::Colon);
    }
    generate_item(p);
    m.complete(p, S::CaseGenerateItem);
}

// ------------------------------------------------------------------------------------------------
// 関数・タスク (§13)
// ------------------------------------------------------------------------------------------------

/// 関数・タスクの寿命 `automatic` (§13.4.2)。`static` は SystemVerilog (`UN0001`)。
fn lifetime(p: &mut Parser<'_>) {
    if !p.eat_kw(K::Automatic) && p.at_kw(K::Static) {
        unsupported_token(p, "SystemVerilog `static` lifetime", "M3");
    }
}

/// 関数の宣言 (§13.4、A.2.6 function_declaration):
/// `'function' ['automatic'] [DataType] Ident [TfPortList] ';' {item} {Stmt} 'endfunction'`。
fn function_decl(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // function
    lifetime(p);
    if p.at_kw(K::Void) {
        unsupported_token(p, "SystemVerilog `void` function", "M3");
    } else if p.at_ident()
        && (is_ident(p.nth(1)) || p.nth_at(1, TokenKind::Punct(Punct::ColonColon)))
    {
        // §13.4 利用者定義の型の戻り値、クラスの外の定義 `C::f` (SystemVerilog)。
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog function return type or scope", "M3");
        p.bump();
        if p.at_punct(Punct::ColonColon) {
            p.bump();
        }
        u.complete(p, S::Unsupported);
    } else {
        types::data_type_or_implicit(p);
    }
    tf_header_rest(p, true);
    tf_body(p, K::Endfunction);
    p.expect_kw(K::Endfunction);
    end_label(p);
    m.complete(p, S::FunctionDecl)
}

/// タスクの宣言 (§13.3、A.2.7 task_declaration):
/// `'task' ['automatic'] Ident [TfPortList] ';' {item} {Stmt} 'endtask'`。
fn task_decl(p: &mut Parser<'_>, m: Marker) -> CompletedMarker {
    p.bump(); // task
    lifetime(p);
    tf_header_rest(p, false);
    tf_body(p, K::Endtask);
    p.expect_kw(K::Endtask);
    end_label(p);
    m.complete(p, S::TaskDecl)
}

/// 関数・タスクのヘッダの名前から `;` まで: `Ident [TfPortList] ';'`。`function` なら `is_function`。
///
/// 関数の空の引数の並び `function f();` は SystemVerilog (1364-2005 A.2.6 function_port_list は
/// 1 個以上。タスクの `task t();` は 1364-2005 A.2.7 で書ける)。`UN0001` を出して `TfPortList` を
/// `Unsupported` で包む。
fn tf_header_rest(p: &mut Parser<'_>, is_function: bool) {
    p.expect_ident();
    if p.at_punct(Punct::LParen) {
        let empty = p.nth_at(1, TokenKind::Punct(Punct::RParen));
        if is_function && empty {
            expr::unsupported_diag(
                p,
                "SystemVerilog function with an empty argument list",
                "M3",
            );
        }
        let cm = tf_port_list(p);
        if is_function && empty {
            cm.precede(p).complete(p, S::Unsupported);
        }
    }
    if !p.eat_punct(Punct::Semi) {
        if p.at_eof() || p.nth_flags(0).contains(TokenFlags::AT_LINE_START) {
            p.expect_punct(Punct::Semi);
        } else {
            p.err_recover(
                "expected `;` after the function or task header",
                TF_BODY_STOP.union(ITEM_STOP),
                sync::SEMI,
            );
        }
    }
}

/// 関数・タスクの ANSI 形式の引数の並び (A.2.7 tf_port_list): `'(' [TfPortItem {',' TfPortItem}] ')'`。
fn tf_port_list(p: &mut Parser<'_>) -> CompletedMarker {
    let m = p.start();
    let _ = p.nested(|p| {
        p.bump(); // (
        if p.eat_punct(Punct::RParen) {
            return;
        }
        loop {
            tf_port_item(p);
            if p.eat_punct(Punct::Comma) {
                continue;
            }
            if is_direction(p.current()) {
                // `(input a output b)`: `,` の書き忘れ。挿入したことにして次の引数を読む。
                p.expect_punct(Punct::Comma);
                continue;
            }
            if at_list_close(p) {
                break;
            }
            recover_in_list(p, "expected `,` or `)`");
            if !p.eat_punct(Punct::Comma) {
                break;
            }
        }
        p.expect_punct(Punct::RParen);
    });
    m.complete(p, S::TfPortList)
}

/// 引数 1 個 (A.2.7 tf_port_item): `{Attribute} [direction] [DataType] Ident {Range}`。
/// `ref`・`var`・利用者定義の型・既定値 `= expr` は SystemVerilog (`UN0001`)。
fn tf_port_item(p: &mut Parser<'_>) {
    let m = p.start();
    attr::attributes(p);
    if is_direction(p.current()) {
        p.bump();
    } else if p.at_kw(K::Ref) || (p.at_kw(K::Const) && p.nth_at(1, TokenKind::Kw(K::Ref))) {
        let u = p.start();
        expr::unsupported_diag(p, "SystemVerilog `ref` argument", "M3");
        if p.at_kw(K::Const) {
            p.bump();
        }
        p.bump();
        u.complete(p, S::Unsupported);
    }
    if p.at_kw(K::Var) {
        unsupported_token(p, "SystemVerilog `var` argument", "M3");
    }
    if p.at_ident() && is_ident(p.nth(1)) {
        unsupported_token(p, "SystemVerilog user-defined argument type", "M3");
    } else {
        types::data_type_or_implicit(p);
    }
    if p.expect_ident() {
        while expr::range(p).is_some() {}
        if p.at_punct(Punct::Eq) {
            // §13.5.3 引数の既定値 (SystemVerilog)。
            let u = p.start();
            expr::unsupported_diag(p, "SystemVerilog default argument value", "M3");
            p.bump();
            if expr::expr(p).is_none() {
                p.skip_until(LIST_STOP, TokenSet::EMPTY);
            }
            u.complete(p, S::Unsupported);
        }
    }
    m.complete(p, S::TfPortItem);
}

/// 関数・タスクの本体 (1364-2005 A.2.6 function_declaration / A.2.7 task_declaration):
/// 宣言 (`PortDecl`・`VarDecl`・`ParamDecl` 等) の並びの後に文 1 つ。
///
/// - 宣言は [`stmt::block_decl`] で読む (名前付きのブロックと同じ規則): 文の後の宣言と、ネット・
///   `genvar` の宣言は `SY0001` (`Error` で包む)。`automatic`/`static`/`const` は `UN0001`。
///   引数の宣言 (`input` 等) も文の後なら `SY0001`。
/// - SystemVerilog の形は `UN0001`: 利用者定義の型の宣言 `T x;`、2 つ目以降の文 (1800 §13.3/§13.4 は
///   文の並びを許す。2 つ目以降の文を 1 つずつ `Unsupported` で包み、診断は最初の 1 件)、
///   文の無い本体 (`task t; endtask`。空の `Unsupported` ノードを置く)。
/// - 最初の文の後のネット宣言 (と [`TF_BODY_STOP`] の他のトークン) で止まる (終わりのキーワードの
///   書き忘れの回復。呼び出し側が `SY0002` を出す)。
fn tf_body(p: &mut Parser<'_>, end_kw: K) {
    let mut stmts = 0u32;
    loop {
        if p.at_eof() || p.at_kw(end_kw) {
            break;
        }
        if p.at_set(TF_BODY_STOP) && !(stmts == 0 && types::is_net_type(p.current())) {
            break;
        }
        if stmt::at_continuous_only_assign(p) {
            // 連続代入にしかならない `assign` (強度・遅延・複数の代入) は本体の文になれないので、
            // 終わりのキーワードの書き忘れとみなす (普通の `assign a = b;` は手続き的連続代入として
            // 本体の文に読む。§10.6.1。M1-T6c)。
            break;
        }
        let before = p.token_pos();
        let m = p.start();
        let has_attrs = attr::attributes(p) > 0;
        if is_direction(p.current()) {
            if stmts > 0 {
                p.error("declarations must come before the statements");
                let inner = p.start();
                port_decl(p, inner);
                m.complete(p, S::Error);
            } else {
                port_decl(p, m);
            }
        } else if stmt::at_block_decl_start(p) {
            stmt::block_decl(p, m, true, stmts > 0);
        } else if stmt::at_user_type_decl(p) {
            stmt::user_type_decl(p, m);
        } else if has_attrs || stmt::at_stmt_start(p) {
            if stmts == 1 {
                expr::unsupported_diag(
                    p,
                    "SystemVerilog function or task body with more than one statement",
                    "M3",
                );
            }
            let cm = stmt::stmt_after_attrs(p, m, has_attrs);
            if stmts >= 1 {
                cm.precede(p).complete(p, S::Unsupported);
            }
            stmts += 1;
        } else {
            m.abandon(p);
            let found = super::describe_kind(p.current());
            p.err_recover(
                format!("expected a statement or a declaration, found {found}"),
                TF_BODY_STOP.union(sync::STMT_START),
                sync::SEMI,
            );
        }
        if p.token_pos() == before {
            p.err_and_bump("expected a statement or a declaration");
        }
    }
    if stmts == 0 && p.at_kw(end_kw) {
        // 1364-2005 A.2.6/A.2.7 は文 (function_statement / statement_or_null) が 1 つ必要。
        let u = p.start();
        expr::unsupported_diag(
            p,
            "SystemVerilog function or task body without a statement",
            "M3",
        );
        u.complete(p, S::Unsupported);
    }
}
