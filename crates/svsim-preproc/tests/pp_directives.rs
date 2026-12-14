//! その他の指令 (IEEE 1800-2023 §22.3、§22.7〜§22.13)。

mod common;
use common::*;

use svsim_preproc::{DefaultNettype, DirectiveState, TimeUnit, UnconnectedDrive};

/// トークン `word` (最初に出てくるもの) の位置の指令の状態。
fn state_at(r: &Run, word: &str) -> DirectiveState {
    let ts = &r.outs[0].tokens;
    let i = ts
        .tokens()
        .iter()
        .position(|t| r.sm.snippet(t.span) == word.as_bytes())
        .unwrap_or_else(|| panic!("token {word} not found"));
    *r.outs[0].directive_state.at(i)
}

/// §22.7: `` `timescale`` の記録 (数と単位の間の空白はあってもなくてもよい)。
#[test]
fn timescale_22_7() {
    let r = pp(
        "`timescale 1ns/1ps\nmodule a; endmodule\n`timescale 10 us / 100 ns\nmodule b; endmodule\n`timescale 100 ps / 1 fs\nmodule c; endmodule\n",
    );
    assert!(r.codes().is_empty(), "{}", r.rendered());
    r.assert_lossless();
    let a = state_at(&r, "a").timescale.unwrap();
    assert_eq!(a.to_string(), "1ns/1ps");
    assert_eq!(a.unit.unit, TimeUnit::Ns);
    assert_eq!(
        state_at(&r, "b").timescale.unwrap().to_string(),
        "10us/100ns"
    );
    assert_eq!(
        state_at(&r, "c").timescale.unwrap().to_string(),
        "100ps/1fs"
    );
    // 指令の前は未指定
    let r = pp("module a; endmodule\n`timescale 1s/1ms\n");
    assert_eq!(state_at(&r, "a").timescale, None);
    assert_eq!(
        r.outs[0]
            .directive_state
            .last()
            .timescale
            .unwrap()
            .to_string(),
        "1s/1ms"
    );
}

/// §22.7: 不正な `` `timescale`` (sv-tests 22.7--timescale-basic-3、-4。プリプロセッサで検出する。
/// STATUS の M1-TP Q-1 の決定)。
#[test]
fn timescale_errors_22_7() {
    assert_eq!(pp("`timescale 9 ns / 1 ps\n").errors(), ["PP0018"]);
    assert_eq!(pp("`timescale 1 ns / 10 ns\n").errors(), ["PP0018"]);
    assert_eq!(pp("`timescale 1 ns\n").errors(), ["PP0018"]);
    assert_eq!(pp("`timescale 1 sec / 1 ps\n").errors(), ["PP0018"]);
    assert_eq!(pp("`timescale 1.0ns / 1ps\n").errors(), ["PP0018"]);
    assert_eq!(pp("`timescale\n").errors(), ["PP0018"]);
    // 精度と単位が同じは可
    assert!(pp("`timescale 1ns/1ns\n").codes().is_empty());
}

/// §22.3: `` `resetall`` は指令の状態を既定に戻し、マクロは消さない (sv-tests 22.5.1--define_and_resetall、
/// 22.7--timescale-reset)。
#[test]
fn resetall_22_3() {
    let r = pp(
        "`timescale 1ns/1ps\n`default_nettype none\n`celldefine\n`unconnected_drive pull1\n`define M 5\n`resetall\nx `M\n",
    );
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(state_at(&r, "x"), DirectiveState::default());
    assert_eq!(r.out(), "x 5");
    r.assert_lossless();
}

/// §22.3: 設計要素の中の `` `resetall`` は誤り (sv-tests 22.3--resetall_illegal)。
#[test]
fn resetall_inside_design_element_22_3() {
    let r = pp("`resetall\nmodule top ();\n`resetall\nendmodule\n");
    assert_eq!(r.errors(), ["PP0021"]);
    r.assert_lossless();
    // 設計要素の後は可
    assert!(
        pp("module a; endmodule\n`resetall\npackage p; endpackage\n`resetall\n")
            .codes()
            .is_empty()
    );
    // `interface class`、`virtual interface`、ポートの `interface` は設計要素の外の判断を狂わせない
    assert!(
        pp("interface class C; endclass\n`resetall\n")
            .codes()
            .is_empty()
    );
    assert!(
        pp("module m(interface i); virtual interface I v; endmodule\n`resetall\n")
            .codes()
            .is_empty()
    );
    // 1364 のファイル (`.v`) でも検出する
    let r = run_files(&[("t.v", "module m;\n`resetall\nendmodule\n")]);
    assert_eq!(r.errors(), ["PP0021"]);
}

/// §22.8: `` `default_nettype`` (sv-tests 22.8--default_nettype-redefinition)。
#[test]
fn default_nettype_22_8() {
    let mut src = String::new();
    for v in [
        "wire", "tri", "tri0", "tri1", "wand", "triand", "wor", "trior", "trireg", "uwire",
    ] {
        src.push_str(&format!("`default_nettype {v}\n"));
    }
    src.push_str("`default_nettype none\nx\n");
    let r = pp(&src);
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(state_at(&r, "x").default_nettype, DefaultNettype::None);
    assert_eq!(pp("`default_nettype reg\n").errors(), ["PP0019"]);
    assert_eq!(pp("`default_nettype\n").errors(), ["PP0019"]);
}

/// §22.9: `` `unconnected_drive`` (sv-tests 22.9 の 5 件)。
#[test]
fn unconnected_drive_22_9() {
    let r =
        pp("`unconnected_drive pull1\na\n`nounconnected_drive\nb\n`unconnected_drive pull0\nc\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(
        state_at(&r, "a").unconnected_drive,
        Some(UnconnectedDrive::Pull1)
    );
    assert_eq!(state_at(&r, "b").unconnected_drive, None);
    assert_eq!(
        state_at(&r, "c").unconnected_drive,
        Some(UnconnectedDrive::Pull0)
    );
    assert_eq!(
        pp("`unconnected_drive\n`nounconnected_drive\n").errors(),
        ["PP0020"]
    );
    assert_eq!(
        pp("`unconnected_drive pull2\n`nounconnected_drive\n").errors(),
        ["PP0020"]
    );
    let r = pp("`unconnected_drive pull0\n`nounconnected_drive pull0\n");
    assert_eq!(r.errors(), ["PP0020"]);
    r.assert_lossless();
}

/// §22.10: `` `celldefine``/`` `endcelldefine``。
#[test]
fn celldefine_22_10() {
    let r = pp("a\n`celldefine\nb\n`endcelldefine\nc\n");
    assert!(r.codes().is_empty());
    assert!(!state_at(&r, "a").celldefine);
    assert!(state_at(&r, "b").celldefine);
    assert!(!state_at(&r, "c").celldefine);
}

/// §22.11: `` `pragma`` は構文を検査して記録するだけ (sv-tests 22.11 の 6 件)。
#[test]
fn pragma_22_11() {
    let r = pp(
        "`pragma foo something, somethingelse = 7, \"abcdef\", ( hello, ( \"world\", pr = 4, \"gm\" ) ), a\nx\n",
    );
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "x");
    assert_eq!(r.outs[0].pragmas.len(), 1);
    assert_eq!(r.outs[0].pragmas[0].name, "foo");
    assert_eq!(r.outs[0].pragmas[0].token_index, 0);
    r.assert_lossless();
    assert!(pp("`pragma pragma_number 123\n").codes().is_empty());
    assert_eq!(pp("`pragma\n").errors(), ["PP0022"]);
    assert_eq!(pp("`pragma p (a\n").errors(), ["PP0022"]);
}

/// §22.11 / §34: `` `pragma protect`` は、暗号化エンベロープ (IEEE 1735) だけ UN0101 (エラー)。
/// それ以外は PP0029 (警告) 1 件で無視する (STATUS 決定事項ログ M1-T3)。
#[test]
fn pragma_protect_22_11() {
    // sv-tests 5.6.4--compiler-directives-pragma: エラーにならない (警告 2 件だけ)
    let r = pp(
        "module ts();\n`pragma protect\n  wire protected_wire;\n`pragma protect end\nendmodule\n",
    );
    assert!(r.errors().is_empty(), "{}", r.rendered());
    assert_eq!(r.codes(), ["PP0029", "PP0029"]);
    assert_eq!(r.out(), "module ts ( ) ; wire protected_wire ; endmodule");
    r.assert_lossless();
    // 暗号化前の入力の目印は警告だけ
    assert_eq!(pp("`pragma protect begin\n").codes(), ["PP0029"]);
    assert_eq!(
        pp("`pragma protect encoding=(enctype=\"base64\")\n").codes(),
        ["PP0029"]
    );
    // 暗号化エンベロープは UN0101 (1 指令につき 1 件)
    assert_eq!(pp("`pragma protect begin_protected\n").codes(), ["UN0101"]);
    assert_eq!(pp("`pragma protect end_protected\n").codes(), ["UN0101"]);
    assert_eq!(pp("`pragma protect data_block\n").codes(), ["UN0101"]);
    assert_eq!(
        pp("`pragma protect key_keyowner=\"a\", key_block\n").codes(),
        ["UN0101"]
    );
    assert_eq!(
        pp("`pragma protect encoding=(enctype=\"base64\", line_length=76, bytes=16), digest_block\n")
            .codes(),
        ["UN0101"]
    );
    // 記録は従来どおり残る
    let r = pp("`pragma protect begin_protected\n");
    assert_eq!(r.outs[0].pragmas.len(), 1);
    assert_eq!(r.outs[0].pragmas[0].name, "protect");
}

/// §22.12: `` `line`` は次の行の位置を付け替える。`` `__LINE__``/`` `__FILE__`` にも効く。
#[test]
fn line_22_12() {
    let r = pp("a\n`line 100 \"foo.v\" 0\n`__LINE__ `__FILE__\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "a 100 \"foo.v\"");
    r.assert_lossless();
    // 付け替えた位置が診断に出る
    let r = pp("`line 100 \"foo.v\" 0\n`NOPE\n");
    let sp = r.diags[0].primary_span().unwrap();
    assert_eq!(
        r.sm.presented_location(sp.file, sp.lo).to_string(),
        "foo.v:100:1 (t.sv:2:1)"
    );
    // sv-tests 22.12--line-complex
    assert!(pp("`line 1 \"somefile\" 2\n`line 123 \"someother\" 1\n`line 8273 \"somefile\" 0\n`resetall\n`line 5 \"foo\" 2\n").codes().is_empty());
}

/// §22.12: 不正な `` `line`` (sv-tests 22.12--line-illegal-1〜5)。
#[test]
fn line_errors_22_12() {
    for src in [
        "`line 1 \"somefile\" 3\n",
        "`line 1 somefile 2\n",
        "`line -12 \"somefile\" 3\n",
        "`line 1 \"somefile\"\n",
        "`line 1\n",
        "`line 0 \"f\" 0\n",
    ] {
        let r = pp(src);
        assert_eq!(r.errors(), ["PP0023"], "{src}");
        r.assert_lossless();
    }
}

/// §22.13: `` `__FILE__`` と `` `__LINE__``。マクロの中では最上位の使用位置。
#[test]
fn file_and_line_22_13() {
    assert_eq!(ok("\n\n`__LINE__\n"), "3");
    assert_eq!(ok("`__FILE__\n"), "\"t.sv\"");
    assert_eq!(ok("`define L `__LINE__\n\n`L\n"), "3");
    // 文字列化の中
    assert_eq!(ok("`define S `\"line `__LINE__`\"\n`S\n"), "\"line 2\"");
    let r = pp("`__LINE__\n");
    assert_eq!(r.kinds(0), [svsim_syntax::token::TokenKind::UnsizedDecimal]);
}

/// Annex E の任意の指令は受け付けて無視する。
#[test]
fn annex_e_directives() {
    assert_eq!(
        ok(
            "`default_decay_time 100\n`default_trireg_strength 30\n`delay_mode_zero\n`delay_mode_unit\nx\n"
        ),
        "x"
    );
}

/// 状態はファイルをまたいで引き継ぐ (§3.12.1)。
#[test]
fn state_across_files() {
    let r = run_files(&[("a.sv", "`timescale 1ns/1ps\n"), ("b.sv", "x\n")]);
    assert_eq!(
        r.outs[1]
            .directive_state
            .at(0)
            .timescale
            .unwrap()
            .to_string(),
        "1ns/1ps"
    );
    assert_eq!(
        r.state.directive_state.timescale.unwrap().to_string(),
        "1ns/1ps"
    );
}

/// マクロ本体専用の記号はマクロの外では誤り (§22.5.1)。
#[test]
fn macro_only_tokens_outside_macro() {
    let r = pp("a `` b `\" c\n");
    assert_eq!(r.errors(), ["PP0026", "PP0026"]);
    assert_eq!(r.out(), "a b c");
    r.assert_lossless();
}

/// §22 (M1-T30 P-a): 行の制約の無い指令の引数は、改行と (複数行の) コメントを越えて読む
/// (指令名と引数の間は空白 (改行を含む。§5.3) とコメント (§5.4) で区切られるだけ)。
#[test]
fn directive_args_across_lines_22() {
    // §22.8 `default_nettype
    let r = pp(
        "/* c */ `default_nettype /* c */ // c\n/* c */ tri0 /* c */ // c\na\n\
                `default_nettype/*\n c */\n/* c */none/*\n c */\nb\n",
    );
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(state_at(&r, "a").default_nettype, DefaultNettype::Tri0);
    assert_eq!(state_at(&r, "b").default_nettype, DefaultNettype::None);
    r.assert_lossless();
    // §22.9 `unconnected_drive
    let r = pp("`unconnected_drive/*\n c */\npull1/*\n c */\na\n`nounconnected_drive\nb\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(
        state_at(&r, "a").unconnected_drive,
        Some(UnconnectedDrive::Pull1)
    );
    assert_eq!(state_at(&r, "b").unconnected_drive, None);
    r.assert_lossless();
    // §22.7 `timescale
    let r = pp("`timescale 1ns // c\n/ /* c */\n1ps\na\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(state_at(&r, "a").timescale.unwrap().to_string(), "1ns/1ps");
    r.assert_lossless();
    // §22.5.2 `undef、§22.6 `ifdef
    let r = pp("`define M 1\n`undef // c\nM\n`ifdef /* c */\nM\nyes\n`else\nno\n`endif\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out().split_whitespace().collect::<Vec<_>>(), ["no"]);
    r.assert_lossless();
    // 引数の無い指令の誤りは今までどおり (次の行の語が引数として正しくなければ読まない)。
    let r = pp("`default_nettype\nmodule m; endmodule\n");
    assert_eq!(r.errors(), ["PP0019"]);
    assert!(r.out().contains("module m"), "{}", r.out());
}

/// §22.4、§22.5.1: `` `include`` と `` `define`` は従来どおり行で区切る (引数は次の行に渡らない)。
#[test]
fn line_bound_directives_stay_on_line_22() {
    // `define の本体は行末で終わる (次の行は本体ではない)
    let r = pp("`define E\nx\n`E y\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out().split_whitespace().collect::<Vec<_>>(), ["x", "y"]);
    // `include の名前が次の行にあるのは誤り
    assert!(!pp("`include\n\"a.vh\"\n").errors().is_empty());
}
