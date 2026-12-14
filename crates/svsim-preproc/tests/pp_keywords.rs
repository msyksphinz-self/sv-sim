//! `` `begin_keywords``/`` `end_keywords`` とキーワード化の時期 (IEEE 1800-2023 §22.14、plan.md §3.1 Q-1、
//! [要VCS確認 V-37])。

mod common;
use common::*;

use svsim_syntax::keywords::Keyword;
use svsim_syntax::token::TokenKind;

fn is_kw(k: TokenKind, kw: Keyword) -> bool {
    k == TokenKind::Kw(kw)
}

/// §22.14: `` `begin_keywords "1364-2005"`` の区間では 1364-2005 の表。
#[test]
fn begin_end_keywords_22_14() {
    let r = pp("`begin_keywords \"1364-2005\"\nreg logic;\n`end_keywords\nlogic x;\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    let k = r.kinds(0);
    assert!(is_kw(k[0], Keyword::Reg));
    assert_eq!(k[1], TokenKind::Ident); // logic は 1364-2005 では識別子
    assert!(is_kw(k[3], Keyword::Logic));
    r.assert_lossless();
}

/// §22.14: 入れ子 3 段 (2005 → 1364-1995 → 1800-2009) と、版の境界の語。
#[test]
fn nested_versions_22_14() {
    let src = "`begin_keywords \"1364-2005\"\nuwire generate\n\
               `begin_keywords \"1364-1995\"\nuwire generate\n\
               `begin_keywords \"1800-2009\"\nuwire checker soft\n\
               `end_keywords\nchecker\n`end_keywords\ngenerate\n`end_keywords\n";
    let r = pp(src);
    assert!(r.codes().is_empty(), "{}", r.rendered());
    let k = r.kinds(0);
    // 1364-2005: uwire, generate はキーワード
    assert!(is_kw(k[0], Keyword::Uwire));
    assert!(is_kw(k[1], Keyword::Generate));
    // 1364-1995: どちらも識別子
    assert_eq!(k[2], TokenKind::Ident);
    assert_eq!(k[3], TokenKind::Ident);
    // 1800-2009: checker はキーワード、soft (1800-2012) は識別子
    assert!(is_kw(k[4], Keyword::Uwire));
    assert!(is_kw(k[5], Keyword::Checker));
    assert_eq!(k[6], TokenKind::Ident);
    // 1364-1995 に戻る
    assert_eq!(k[7], TokenKind::Ident);
    // 1364-2005 に戻る
    assert!(is_kw(k[8], Keyword::Generate));
}

/// §22.14: 誤り (対応しない `` `end_keywords``、不正な版)。
#[test]
fn keyword_errors_22_14() {
    assert_eq!(pp("`end_keywords\n").errors(), ["PP0025"]);
    assert_eq!(pp("`begin_keywords \"1364-2099\"\n").errors(), ["PP0024"]);
    assert_eq!(pp("`begin_keywords 1800\n").errors(), ["PP0024"]);
    assert_eq!(pp("`begin_keywords\n").errors(), ["PP0024"]);
}

/// 既定の表 (U-3): `.sv` は 1800-2023、`.v` は 1364-2005。
#[test]
fn default_table_by_extension() {
    let r = run_files(&[("a.sv", "logic\n"), ("b.v", "logic\n")]);
    assert!(is_kw(r.kinds(0)[0], Keyword::Logic));
    assert_eq!(r.kinds(1)[0], TokenKind::Ident);
}

/// Q-1 (暫定 [V-37]): マクロ本体のトークンは**定義時**の表でキーワードにする。
#[test]
fn macro_body_uses_definition_table_q1() {
    // 1364-2005 の区間で定義 → 1800 の区間で使う: 識別子のまま
    let r = pp("`begin_keywords \"1364-2005\"\n`define L logic\n`end_keywords\n`L x;\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.kinds(0)[0], TokenKind::Ident);
    // 逆: 1800 の区間で定義 → 1364-2005 の区間で使う: キーワードのまま
    let r = pp("`define L logic\n`begin_keywords \"1364-2005\"\n`L x;\n`end_keywords\n");
    assert!(is_kw(r.kinds(0)[0], Keyword::Logic));
    // ファイルをまたいでも同じ (.v で定義、.sv で使う)
    let r = run_files(&[("a.v", "`define L logic\n"), ("b.sv", "`L\n")]);
    assert_eq!(r.kinds(1)[0], TokenKind::Ident);
}

/// Q-1 (暫定 [V-37]): 実引数のトークンは使用位置の表 (ファイルの本文のトークンなので)。
#[test]
fn macro_arguments_use_usage_table_q1() {
    let r = pp("`begin_keywords \"1364-2005\"\n`define ID(a) a\n`end_keywords\n`ID(logic)\n");
    assert!(is_kw(r.kinds(0)[0], Keyword::Logic));
}

/// Q-1 (暫定 [V-37]): 連結で作った綴りは使用位置の表。
#[test]
fn pasted_tokens_use_usage_table_q1() {
    let r = pp("`begin_keywords \"1364-2005\"\n`define C(a,b) a``b\n`end_keywords\n`C(lo,gic)\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert!(is_kw(r.kinds(0)[0], Keyword::Logic));
    let r = pp("`define C(a,b) a``b\n`begin_keywords \"1364-2005\"\n`C(lo,gic)\n`end_keywords\n");
    assert_eq!(r.kinds(0)[0], TokenKind::Ident);
}

/// §22.14 (M1-T30 P-a): `` `begin_keywords`` の版の文字列は、改行とコメントを越えて読む。
#[test]
fn begin_keywords_arg_across_lines_22_14() {
    let r = pp(
        "`begin_keywords // c\n/* c */ \"1364-2005\"\nlogic\n`end_keywords\n\
                `begin_keywords/*\n c */\"1364-2005\"/*\n c */\nlogic\n`end_keywords\n",
    );
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert!(
        r.kinds(0)
            .iter()
            .all(|k| *k == TokenKind::Ident || *k == TokenKind::Eof),
        "{:?}",
        r.kinds(0)
    );
    r.assert_lossless();
}
