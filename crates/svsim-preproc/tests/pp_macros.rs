//! マクロ: `` `define``/`` `undef``/`` `undefineall`` (IEEE 1800-2023 §22.5.1〜§22.5.3)。
//! 細部は sv-tests の chapter-22 (22.5.1 系 26 件) を手がかりにした (ケース名をコメントに書く)。

mod common;
use common::*;

use svsim_preproc::PreprocOptions;

/// §22.5.1: 引数なしのマクロ。
#[test]
fn object_like_22_5_1() {
    assert_eq!(
        ok("`define W 8\nreg [`W-1:0] r;\n"),
        "reg [ 8 - 1 : 0 ] r ;"
    );
    // 22.5.1--define_expansion_19
    assert_eq!(
        ok("`define wordsize 8\nlogic [1:`wordsize] data;\n"),
        "logic [ 1 : 8 ] data ;"
    );
    // 本体が空
    assert_eq!(ok("`define E\na `E b\n"), "a b");
}

/// §22.5.1: 行の継続 `\` で本体が次の行に続く。改行は本体に残らない。
#[test]
fn line_continuation_22_5_1() {
    assert_eq!(ok("`define M a \\\n + b\nx = `M;\n"), "x = a + b ;");
    // \r\n の継続
    assert_eq!(ok("`define M a \\\r\n + b\r\nx = `M;\r\n"), "x = a + b ;");
}

/// §22.5.1: 1 行注釈は本体に含まれない。
#[test]
fn comment_not_in_body_22_5_1() {
    assert_eq!(ok("`define A 1 // one\nx = `A;\n"), "x = 1 ;");
    assert_eq!(ok("`define A 1 /* c */ + 2\nx = `A;\n"), "x = 1 + 2 ;");
}

/// §22.5.1: 引数付きのマクロ (sv-tests 22.5.1--define_expansion_1〜5)。
#[test]
fn function_like_22_5_1() {
    let d = "`define D(x,y) initial $display(\"start\", x , y, \"end\");\n";
    assert_eq!(
        ok(&format!("{d}`D( \"msg1\" , \"msg2\" )\n")),
        "initial $display ( \"start\" , \"msg1\" , \"msg2\" , \"end\" ) ;"
    );
    assert_eq!(
        ok(&format!("{d}`D( \" msg1\", )\n")),
        "initial $display ( \"start\" , \" msg1\" , , \"end\" ) ;"
    );
    assert_eq!(
        ok(&format!("{d}`D(, \"msg2 \")\n")),
        "initial $display ( \"start\" , , \"msg2 \" , \"end\" ) ;"
    );
    assert_eq!(
        ok(&format!("{d}`D(,)\n")),
        "initial $display ( \"start\" , , , \"end\" ) ;"
    );
    assert_eq!(
        ok(&format!("{d}`D(  ,  )\n")),
        "initial $display ( \"start\" , , , \"end\" ) ;"
    );
}

/// §22.5.1: 既定値 (LRM の MACRO1〜MACRO3 の例。sv-tests 22.5.1--define_expansion_9〜17)。
#[test]
fn default_arguments_22_5_1() {
    let m1 = "`define MACRO1(a=5,b=\"B\",c) $display(a,,b,,c);\n";
    assert_eq!(
        ok(&format!("{m1}`MACRO1 ( , 2, 3 )\n")),
        "$display ( 5 , , 2 , , 3 ) ;"
    );
    assert_eq!(
        ok(&format!("{m1}`MACRO1 ( 1 , , 3 )\n")),
        "$display ( 1 , , \"B\" , , 3 ) ;"
    );
    assert_eq!(
        ok(&format!("{m1}`MACRO1 ( , 2, )\n")),
        "$display ( 5 , , 2 , , ) ;"
    );
    let m2 = "`define MACRO2(a=5, b, c=\"C\") $display(a,,b,,c);\n";
    assert_eq!(
        ok(&format!("{m2}`MACRO2 (1, , 3)\n")),
        "$display ( 1 , , , , 3 ) ;"
    );
    assert_eq!(
        ok(&format!("{m2}`MACRO2 (, 2, )\n")),
        "$display ( 5 , , 2 , , \"C\" ) ;"
    );
    assert_eq!(
        ok(&format!("{m2}`MACRO2 (, 2)\n")),
        "$display ( 5 , , 2 , , \"C\" ) ;"
    );
    let m3 = "`define MACRO3(a=5, b=0, c=\"C\") $display(a,,b,,c);\n";
    assert_eq!(
        ok(&format!("{m3}`MACRO3 ( 1 )\n")),
        "$display ( 1 , , 0 , , \"C\" ) ;"
    );
    assert_eq!(
        ok(&format!("{m3}`MACRO3 ( )\n")),
        "$display ( 5 , , 0 , , \"C\" ) ;"
    );
    // 空の既定値 `a=`
    assert_eq!(ok("`define E(a=) [a]\n`E()\n"), "[ ]");
    // 既定値の中の括弧のコンマ
    assert_eq!(ok("`define F(a=f(1,2)) a\n`F()\n"), "f ( 1 , 2 )");
}

/// §22.5.1: 引数の数の誤り (sv-tests 22.5.1--define_expansion_6、_7、_8、_12、_18)。
#[test]
fn argument_count_errors_22_5_1() {
    let d = "`define D(x,y) initial $display(\"start\", x , y, \"end\");\n";
    // 足りない (既定値なし)
    assert_eq!(pp(&format!("{d}`D(\"msg1\")\n")).errors(), ["PP0003"]);
    assert_eq!(pp(&format!("{d}`D()\n")).errors(), ["PP0003"]);
    // 多すぎる
    assert_eq!(pp(&format!("{d}`D(,,)\n")).errors(), ["PP0002"]);
    let m1 = "`define MACRO1(a=5,b=\"B\",c) $display(a,,b,,c);\n";
    assert_eq!(pp(&format!("{m1}`MACRO1 ( 1 )\n")).errors(), ["PP0003"]);
    // 引数付きのマクロは括弧が必須 (既定値が全部あっても)
    let m3 = "`define MACRO3(a=5, b=0, c=\"C\") $display(a,,b,,c);\n";
    let r = pp(&format!("{m3}module top ();\n`MACRO3\nendmodule\n"));
    assert_eq!(r.errors(), ["PP0004"]);
    r.assert_lossless();
    // 閉じていない実引数の並び
    let r = pp(&format!("{d}`D(a, b\n"));
    assert_eq!(r.errors(), ["PP0005"]);
    r.assert_lossless();
}

/// §22.5.1: 実引数の中の括弧・`{}`・`[]`・文字列のコンマは区切りにならない。
#[test]
fn argument_grouping_22_5_1() {
    let f = "`define F(x,y) x+y\n";
    assert_eq!(
        ok(&format!("{f}`F((a,b), \"c,d\")\n")),
        "( a , b ) + \"c,d\""
    );
    assert_eq!(
        ok(&format!("{f}`F({{a,b}}, c[1,2])\n")),
        "{ a , b } + c [ 1 , 2 ]"
    );
    // 実引数は複数行にまたがってよい
    assert_eq!(ok(&format!("{f}`F(a,\n   b)\n")), "a + b");
    // 名前と `(` の間に空白・改行があってよい (22.5.1--define_expansion_9)
    assert_eq!(ok(&format!("{f}`F\n(a, b)\n")), "a + b");
}

/// §22.5.1: 仮引数の `(` は名前の直後 (空白があれば本体の一部)。
#[test]
fn formal_list_needs_no_space_22_5_1() {
    // `define max(a,b)((a) > (b) ? (a) : (b))  (22.5.1--define_expansion_22)
    assert_eq!(
        ok("`define max(a,b)((a) > (b) ? (a) : (b))\nx = `max(p, q);\n"),
        "x = ( ( p ) > ( q ) ? ( p ) : ( q ) ) ;"
    );
    // 空白の後の括弧は本体
    assert_eq!(ok("`define P (a)\n`P\n"), "( a )");
}

/// §22.5.1: 置換は識別子単位で、文字列の中は置換しない。マクロの使用も文字列の中では展開しない
/// (sv-tests 22.5.1--define_expansion_24)。
#[test]
fn no_substitution_in_strings_22_5_1() {
    let src = "`define HI Hello\n`define LO \"`HI, world\"\n`define H(x) \"Hello, x\"\n\
               $display(\"`HI, world\");\n$display(`LO);\n$display(`H(world));\n";
    assert_eq!(
        ok(src),
        "$display ( \"`HI, world\" ) ; $display ( \"`HI, world\" ) ; $display ( \"Hello, x\" ) ;"
    );
}

/// §22.5.1: 文字列化 `` `" `` と `` `\`" `` (LRM の msg の例。sv-tests 22.5.1--define_expansion_25)。
#[test]
fn stringification_22_5_1() {
    let r = pp("`define msg(x,y) `\"x: `\\`\"y`\\`\"`\"\n$display(`msg(left side,right side));\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "$display ( \"left side: \\\"right side\\\"\" ) ;");
    r.assert_lossless();
    // 文字列化の結果は 1 個の文字列リテラル
    let r = pp("`define S(x) `\"x`\"\n`S(abc)\n");
    assert_eq!(r.out(), "\"abc\"");
    assert_eq!(r.kinds(0), [svsim_syntax::token::TokenKind::StringLit]);
    // 文字列化の中の埋め込みマクロは展開する
    assert_eq!(ok("`define W 8\n`define S `\"w=`W`\"\n`S\n"), "\"w=8\"");
    // 閉じていない `"
    let r = pp("`define S(x) `\"x\n`S(a)\n");
    assert_eq!(r.errors(), ["PP0026"]);
}

/// §22.5.1: トークンの連結 ` `` ` (LRM の append の例。sv-tests 22.5.1--define_expansion_26)。
#[test]
fn token_pasting_22_5_1() {
    let r = pp("`define append(f) f``_master\n$display(`append(clock));\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "$display ( clock_master ) ;");
    assert_eq!(r.kinds(0)[2], svsim_syntax::token::TokenKind::Ident);
    r.assert_lossless();
    // 連鎖
    assert_eq!(ok("`define C3(a,b,c) a``b``c\n`C3(x,y,z)\n"), "xyz");
    // 空の実引数との連結は相手のまま
    assert_eq!(ok("`define C(a,b) [a``b]\n`C(,q) `C(p,)\n"), "[ q ] [ p ]");
    // 連結で数をつくる
    assert_eq!(ok("`define N(a,b) a``b\nx = `N(1,2);\n"), "x = 12 ;");
    // 連結でマクロの使用をつくる (作った綴りを読み直して展開する)
    assert_eq!(
        ok("`define FOO_1 one\n`define SEL(n) `FOO_``n\n`SEL(1)\n"),
        "one"
    );
    // 文字列化の中の連結
    assert_eq!(ok("`define S(x) `\"x``_m`\"\n`S(a)\n"), "\"a_m\"");
}

/// §22.5.1: 入れ子のマクロ (展開は使用時) と、実引数の中のマクロ。
#[test]
fn nested_macros_22_5_1() {
    assert_eq!(ok("`define A `B\n`define B 1\nx = `A;\n"), "x = 1 ;");
    assert_eq!(ok("`define W 8\n`define F(x,y) x+y\n`F(`W, 1)\n"), "8 + 1");
    // 実引数に引数付きマクロ
    assert_eq!(
        ok("`define F(x,y) x+y\n`define G(a) (a)\n`F(`G(1), `G((2,3)))\n"),
        "( 1 ) + ( ( 2 , 3 ) )"
    );
    // 本体が別のマクロを引数付きで使う
    assert_eq!(
        ok("`define INNER(a) [a]\n`define OUTER(b) `INNER(b) `INNER(b+1)\n`OUTER(z)\n"),
        "[ z ] [ z + 1 ]"
    );
}

/// §22.5.1: 指令の名前はマクロ名にできない (sv-tests 22.5.1--define_expansion_23)。
#[test]
fn directive_name_is_reserved_22_5_1() {
    let r = pp("`define define \"illegal\"\n");
    assert_eq!(r.errors(), ["PP0008"]);
    r.assert_lossless();
    assert_eq!(pp("`define timescale 1\n").errors(), ["PP0008"]);
    assert_eq!(pp("`define __LINE__ 1\n").errors(), ["PP0008"]);
}

/// §22.5.1: マクロの本体を文字列リテラルの途中で分けられない (sv-tests 22.5.1--define_expansion_21)。
#[test]
fn split_string_literal_22_5_1() {
    let r = pp("`define first_half \"start of string\n$display(`first_half end of string\");\n");
    assert!(r.errors().contains(&"LX0002"), "{:?}", r.errors());
    r.assert_lossless();
}

/// §22.5.1: 再定義は後の定義が有効 (内容が違えば警告)。定義はファイルをまたいで有効 (§3.12.1)。
#[test]
fn redefinition_and_across_files_22_5_1() {
    let r = pp("`define A 1\n`define A 2\n`A\n");
    assert_eq!(r.out(), "2");
    assert_eq!(r.codes(), ["PP0010"]);
    assert_eq!(r.diags[0].severity, svsim_common::diag::Severity::Warning);
    // 同じ内容の再定義は警告しない
    assert!(pp("`define A 1\n`define A  1\n").codes().is_empty());
    let r = run_files(&[("a.sv", "`define X 7\n"), ("b.sv", "x = `X;\n")]);
    assert!(r.codes().is_empty());
    assert_eq!(r.spell(1), "x = 7 ;");
    r.assert_lossless();
}

/// §22.5.1: `` `define`` の形の誤り。
#[test]
fn malformed_define_22_5_1() {
    assert_eq!(pp("`define\n").errors(), ["PP0009"]);
    assert_eq!(pp("`define 1 x\n").errors(), ["PP0009"]);
    assert_eq!(pp("`define F(a,a) a\n").errors(), ["PP0009"]);
    assert_eq!(pp("`define F(a\n").errors(), ["PP0009"]);
    assert_eq!(pp("`define F(a b) a\n").errors(), ["PP0009"]);
    let r = pp("`define F(1) a\nx\n");
    assert_eq!(r.errors(), ["PP0009"]);
    assert_eq!(r.out(), "x");
    r.assert_lossless();
}

/// §22.5.2: `` `undef``。未定義の名前の `` `undef`` は誤りではない (sv-tests 22.5.2--undef-nonexisting)。
#[test]
fn undef_22_5_2() {
    let r = pp("`define W 8\n`undef W\n`W\n");
    assert_eq!(r.errors(), ["PP0001"]);
    r.assert_lossless();
    assert!(pp("`undef FOO\n`undef BAR\n").codes().is_empty());
    assert_eq!(pp("`undef\n").errors(), ["PP0027"]);
    // 22.5.2--undef-basic
    assert!(pp("`define FOO \"foo\"\n`undef FOO\n").codes().is_empty());
}

/// §22.5.3: `` `undefineall`` (sv-tests 22.5.3--undefineall-and-redefine)。
#[test]
fn undefineall_22_5_3() {
    let r = pp("`define FOO \"foo\"\n`undefineall\n`FOO\n");
    assert_eq!(r.errors(), ["PP0001"]);
    assert_eq!(
        ok(
            "`define FOO \"foo\"\n`undefineall\n`define FOO 5\n`FOO\n`undefineall\n`define FOO(x,y) (x + y)\n`FOO(1,2)\n"
        ),
        "5 ( 1 + 2 )"
    );
    let r = pp("`define A 1\n`define B 2\n`undefineall\n");
    assert!(r.state.macros.is_empty());
}

/// §22.5.1: コマンドラインの `+define+` (仮想ファイル `<command line>`)。
#[test]
fn command_line_defines() {
    let opts = PreprocOptions {
        defines: vec![("A".into(), Some("3".into())), ("B".into(), None)],
        ..PreprocOptions::default()
    };
    let r = run_files_with(&[("t.sv", "`A `ifdef B yes `endif\n")], opts);
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "3 yes");
    r.assert_lossless();
    // コマンドラインの定義の本体のキーワードは使用位置の表で決める
    let opts = PreprocOptions {
        defines: vec![("T".into(), Some("logic".into()))],
        ..PreprocOptions::default()
    };
    let r = run_files_with(&[("a.sv", "`T\n"), ("b.v", "`T\n")], opts);
    assert!(matches!(
        r.kinds(0)[0],
        svsim_syntax::token::TokenKind::Kw(_)
    ));
    assert_eq!(r.kinds(1)[0], svsim_syntax::token::TokenKind::Ident);
}

/// §22.5.1: エスケープ識別子のマクロ名。
#[test]
fn escaped_macro_name_22_5_1() {
    assert_eq!(ok("`define \\m+ 1\nx = `\\m+ ;\n"), "x = 1 ;");
}

/// マクロ本体の中の指令は展開の結果の中で処理する (plan.md §3.2 R-15、test-plan TC10)。
#[test]
fn directives_in_macro_body() {
    let d = "`define D `ifdef X 1 `else 0 `endif\n";
    assert_eq!(ok(&format!("{d}`D\n")), "0");
    assert_eq!(ok(&format!("`define X\n{d}`D\n")), "1");
    // 本体の中の `define (定義は展開の残り全部)
    assert_eq!(ok("`define DEF(n,v) `define n v\n`DEF(Q, 42)\n`Q\n"), "42");
    // 本体の中の `timescale
    let r = pp("`define T `timescale 1ns/1ps\n`T\nmodule m; endmodule\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    let ts = r.outs[0].directive_state.at(0).timescale;
    assert_eq!(ts.map(|t| t.to_string()), Some("1ns/1ps".to_string()));
    r.assert_lossless();
    // 本体の中の `include (sv-tests 22.4--include_via_define の形)。ファイルが無いので PP0016。
    let r = pp("`define DO_INCLUDE(FN) `include FN\n`DO_INCLUDE(\"no_such_file.vh\")\n");
    assert_eq!(r.errors(), ["PP0016"]);
}

/// 未定義のマクロ (PP0001) の後もトークンは続く。
#[test]
fn undefined_macro_continues() {
    let r = pp("a `NOPE b\n");
    assert_eq!(r.errors(), ["PP0001"]);
    assert_eq!(r.out(), "a b");
    r.assert_lossless();
}

/// §20.14: カバレッジ制御の定義済みマクロ `SV_COV_*` (値は記憶ベース、VCS 確認候補)。
#[test]
fn predefined_coverage_macros_20_14() {
    assert_eq!(
        ok("`SV_COV_START `SV_COV_STOP `SV_COV_RESET `SV_COV_CHECK\n"),
        "0 1 2 3"
    );
    assert_eq!(ok("`SV_COV_MODULE `SV_COV_HIER\n"), "10 11");
    assert_eq!(
        ok("`SV_COV_ASSERTION `SV_COV_FSM_STATE `SV_COV_STATEMENT `SV_COV_TOGGLE\n"),
        "20 21 22 23"
    );
    assert_eq!(
        ok("`SV_COV_OVERFLOW `SV_COV_ERROR `SV_COV_NOCOV `SV_COV_OK `SV_COV_PARTIAL\n"),
        "- 2 - 1 0 1 2"
    );
    assert_eq!(svsim_preproc::PREDEFINED_COVERAGE_MACROS.len(), 15);
    // `ifdef で見える
    assert_eq!(ok("`ifdef SV_COV_OK\ny\n`endif\n"), "y");
    // sv-tests 20.14--coverage の形: 未定義マクロのエラーにならない
    let r = pp("i = $coverage_control(`SV_COV_CHECK, `SV_COV_TOGGLE, `SV_COV_HIER, $root);\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "i = $coverage_control ( 3 , 23 , 11 , $root ) ;");
    r.assert_lossless();
}

/// §20.14 の定義済みマクロは普通のテキストマクロとして扱う: `` `undef`` で消せ、`` `define`` で上書きでき
/// (内容が違えば PP0010 の警告)、`` `undefineall`` (§22.5.3) でも消える。`` `resetall`` (§22.3) は
/// マクロに影響しない。(規格に明記なし。VCS 確認候補)
#[test]
fn predefined_coverage_macros_override() {
    let r = pp("`undef SV_COV_OK\n`SV_COV_OK\n");
    assert_eq!(r.errors(), ["PP0001"]);
    let r = pp("`define SV_COV_OK 7\n`SV_COV_OK\n");
    assert_eq!(r.codes(), ["PP0010"]);
    assert_eq!(r.out(), "7");
    // 同じ内容の再定義は警告なし
    assert!(pp("`define SV_COV_OK 1\n").codes().is_empty());
    assert_eq!(pp("`undefineall\n`SV_COV_OK\n").errors(), ["PP0001"]);
    assert_eq!(ok("`resetall\n`SV_COV_OK\n"), "1");
    // コマンドラインの +define+ で上書きできる
    let opts = PreprocOptions {
        defines: vec![("SV_COV_OK".into(), Some("9".into()))],
        ..PreprocOptions::default()
    };
    let r = run_files_with(&[("a.sv", "`SV_COV_OK\n")], opts);
    assert_eq!(r.out(), "9");
}

/// §5.7.1、§22.5.1: 基数の後ろの仮引数は、間に空白があれば (`8'h v`) 置き換える。仮引数の名前が 16 進の
/// 桁 (`a`) や x でも同じ。空白の無い `8'hv` は 1 つの数値の一部なので置き換えない。
#[test]
fn formal_after_a_based_number_base_5_7_1() {
    assert_eq!(ok("`define H(v) 8'h v\nx = `H(1f);\n"), "x = 8 'h 1 f ;");
    assert_eq!(ok("`define H(a) 8'h a\nx = `H(35);\n"), "x = 8 'h 35 ;");
    assert_eq!(ok("`define H(a) 8'ha\nx = `H(35);\n"), "x = 8 'h a ;");
}

/// §22.5.1 (` `` `)、§5.7.1: 貼り付けた桁は、複数のトークンに切れていても 1 つの桁の並びになる。
#[test]
fn paste_joins_all_digits_after_a_base_5_7_1() {
    assert_eq!(ok("`define P(v) 8'h``v\nx = `P(1f);\n"), "x = 8 'h 1f ;");
    assert_eq!(ok("`define P(v) 4'b``v\nx = `P(1?0);\n"), "x = 4 'b 1?0 ;");
}

/// `svsim preprocess` の出力では、分かれた桁の間に空白を入れず、条件演算子の `?` の前には入れる (§5.7.1)。
#[test]
fn rendered_split_digits_stay_one_number_5_7_1() {
    let text = |src: &str| {
        let r = run_files_with(&[("t.v", src)], PreprocOptions::default());
        assert!(r.errors().is_empty(), "{}", r.rendered());
        svsim_preproc::render_text(&r.sm, &r.outs[0])
            .trim()
            .to_string()
    };
    assert_eq!(text("`define V 1F\nx = 8'h`V;\n"), "x = 8'h1F;");
    assert_eq!(text("`define B b\nx = 8'`B 10xz;\n"), "x = 8'b 10xz;");
    assert_eq!(text("`define V 1\nx = 4'h`V?5:6;\n"), "x = 4'h1 ?5:6;");
}
