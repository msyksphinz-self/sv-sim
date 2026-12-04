//! 診断表示のゴールデンテスト (plan.md §4.2、受け入れ基準 C-2、タスク M0-T10)。
//!
//! ソースの例は IEEE 1800-2023 の構文 (§23.2 モジュール定義、§10.3 連続代入) を使う。

use serde_json::json;
use svsim_common::diag::{
    DiagCode, Diagnostic, FixIt, JSON_SCHEMA_VERSION, Label, MAX_EXPANSION_NOTES, Severity,
    macro_expansion_note, render_human, render_json,
};
use svsim_common::source::{FileId, FileOrigin, SourceMap, Span};

/// 行の先頭オフセット: 1 行目 0、2 行目 12、3 行目 26、4 行目 42、5 行目 59。
const TOP: &str =
    "module top;\n  logic a, b;\n  assign a = c;\n  assign b = a +\n    1;\nendmodule\n";
/// 3 行目の `a` (左辺) と `c`。
const A_LHS: u32 = 26 + 9;
const C_USE: u32 = 26 + 13;

fn setup() -> (SourceMap, FileId, FileId) {
    let mut sm = SourceMap::new();
    let top = sm.add_file(
        FileOrigin::Disk("rtl/top.sv".into()),
        TOP.as_bytes().to_vec(),
    );
    let inc = sm.add_file(
        FileOrigin::Include {
            path: "rtl/defs.svh".into(),
            from: Span::new(top, 0, 0),
        },
        b"`define W 8\r\nlogic c;\r\n".to_vec(),
    );
    (sm, top, inc)
}

/// 主ラベル + 同じ行の副ラベル + 別ファイルの副ラベル + 注記 + fix-it。
fn full_diag(top: FileId, inc: FileId) -> Diagnostic {
    Diagnostic::error("`c` is used before its declaration")
        .with_code(DiagCode("E0102"))
        .with_label(Label::primary(
            Span::new(top, C_USE, C_USE + 1),
            "used here",
        ))
        .with_label(Label::secondary(
            Span::new(top, A_LHS, A_LHS + 1),
            "assigned to this",
        ))
        // defs.svh の 2 行目 (CRLF の後ろ、オフセット 13) の `c` (13 + 6 = 19)
        .with_label(Label::secondary(Span::new(inc, 19, 20), "declared here"))
        .with_note("IEEE 1800-2023 §6.18: declare before use")
        .with_fixit(FixIt {
            span: Span::new(top, 12, 12),
            replacement: "  logic c;\n".into(),
            message: "declare `c` first".into(),
        })
}

/// 4 行目の `a +` から 5 行目の `1` まで。
fn multiline_span(top: FileId) -> Span {
    let lo = TOP.find("a +").unwrap() as u32;
    let hi = TOP.find("1;").unwrap() as u32 + 1;
    Span::new(top, lo, hi)
}

#[test]
fn json_full() {
    let (sm, top, inc) = setup();
    let d = full_diag(top, inc);
    assert_eq!(JSON_SCHEMA_VERSION, 1);
    assert_eq!(
        render_json(&sm, &d),
        json!({
            "version": 1,
            "severity": "error",
            "code": "E0102",
            "message": "`c` is used before its declaration",
            "labels": [
                {"file": "rtl/top.sv", "line": 3, "col": 14, "end_line": 3, "end_col": 15,
                 "message": "used here", "primary": true},
                {"file": "rtl/top.sv", "line": 3, "col": 10, "end_line": 3, "end_col": 11,
                 "message": "assigned to this", "primary": false},
                {"file": "rtl/defs.svh", "line": 2, "col": 7, "end_line": 2, "end_col": 8,
                 "message": "declared here", "primary": false},
            ],
            "notes": ["IEEE 1800-2023 §6.18: declare before use"],
            "fixits": [
                {"file": "rtl/top.sv", "line": 2, "col": 1, "end_line": 2, "end_col": 1,
                 "replacement": "  logic c;\n", "message": "declare `c` first"},
            ],
        })
    );
}

#[test]
fn json_multiline_span() {
    let (sm, top, _) = setup();
    let d = Diagnostic::new(Severity::Warning, "width mismatch")
        .with_label(Label::primary(multiline_span(top), "33-bit expression"));
    assert_eq!(
        render_json(&sm, &d),
        json!({
            "version": 1, "severity": "warning", "code": null, "message": "width mismatch",
            "labels": [{"file": "rtl/top.sv", "line": 4, "col": 14, "end_line": 5, "end_col": 6,
                        "message": "33-bit expression", "primary": true}],
            "notes": [], "fixits": [],
        })
    );
}

#[test]
fn json_round_trips_through_text() {
    let (sm, top, inc) = setup();
    let v = render_json(&sm, &full_diag(top, inc));
    let s = serde_json::to_string(&v).unwrap();
    let back: serde_json::Value = serde_json::from_str(&s).unwrap();
    assert_eq!(back, v);
}

#[test]
fn human_full() {
    let (sm, top, inc) = setup();
    let d = full_diag(top, inc);
    let expected = "\
error[E0102]: `c` is used before its declaration
 --> rtl/top.sv:3:14
  |
3 |   assign a = c;
  |          - assigned to this
  |              ^ used here
 ::: rtl/defs.svh:2:7
2 | logic c;
  |       - declared here
  |
  = note: IEEE 1800-2023 §6.18: declare before use
";
    assert_eq!(render_human(&sm, &d), expected);
}

/// 複数行の span は開始行と終了行を表示する。
///
/// ゴールドの変更 (M1-T22): M0 は開始行だけを表示していた (旧名
/// `human_multiline_span_shows_start_line_only`)。M1 plan.md §3.3 の `render_human` の拡張で、
/// 終了行 (行頭の空白の後ろから終了位置まで) も表示し、メッセージを終了行に移した。
#[test]
fn human_multiline_span_shows_start_and_end_lines() {
    let (sm, top, _) = setup();
    let d = Diagnostic::new(Severity::Warning, "width mismatch")
        .with_label(Label::primary(multiline_span(top), "33-bit expression"));
    let expected = "\
warning: width mismatch
 --> rtl/top.sv:4:14
  |
4 |   assign b = a +
  |              ^^^
5 |     1;
  |     ^ 33-bit expression
";
    assert_eq!(render_human(&sm, &d), expected);
}

#[test]
fn human_tab_and_wide_gutter() {
    let mut sm = SourceMap::new();
    let mut text = "\n".repeat(99);
    text.push_str("\twire [7:0] bus;\n");
    let f = sm.add_file(FileOrigin::Disk("w.sv".into()), text.into_bytes());
    let lo = 99 + "\twire [7:0] ".len() as u32;
    let d = Diagnostic::new(Severity::Note, "net declared")
        .with_label(Label::primary(Span::new(f, lo, lo + 3), ""))
        .with_note("first")
        .with_note("second");
    let expected = "\
note: net declared
   --> w.sv:100:13
    |
100 |     wire [7:0] bus;
    |                ^^^
    |
    = note: first
    = note: second
";
    assert_eq!(render_human(&sm, &d), expected);
}

#[test]
fn human_empty_span_at_eof() {
    let mut sm = SourceMap::new();
    let f = sm.add_file(FileOrigin::Disk("e.sv".into()), b"module m".to_vec());
    let d =
        Diagnostic::error("expected `;`").with_label(Label::primary(Span::new(f, 8, 8), "here"));
    let expected = "\
error: expected `;`
 --> e.sv:1:9
  |
1 | module m
  |         ^ here
";
    assert_eq!(render_human(&sm, &d), expected);
}

/// ゴールドの変更 (M1-T22): 全角文字 (`注`、`意`) を表示幅 2 として数えるようにしたため、
/// 印の位置が 2 桁右に移った (M0 は 1 文字 = 1 桁)。ヘッダの列 (1:8) は文字単位のまま。
#[test]
fn human_utf8_and_invalid_bytes() {
    let mut sm = SourceMap::new();
    // コメント中の日本語と不正なバイト (\xff) の後ろの識別子
    let bytes = b"// \xe6\xb3\xa8\xe6\x84\x8f\xff y;\n".to_vec();
    let lo = bytes.len() as u32 - 3; // `y`
    let f = sm.add_file(FileOrigin::Disk("u.sv".into()), bytes);
    let d = Diagnostic::error("e").with_label(Label::primary(Span::new(f, lo, lo + 1), ""));
    let expected = "\
error: e
 --> u.sv:1:8
  |
1 | // 注意\u{fffd} y;
  |          ^
";
    assert_eq!(render_human(&sm, &d), expected);
}

// ===========================================================================
// test-plan M0-TC63 / M0-TC64 の `a.sv` の例 (期待値は test-plan の表をそのまま写したもの)
// ===========================================================================

/// `a.sv` の行の先頭オフセット: 1 行目 0、2 行目 10、3 行目 19。
const A_SV: &str = "module m;\n  wire w\nendmodule\n";

fn a_sv() -> (SourceMap, FileId) {
    let mut sm = SourceMap::new();
    let f = sm.add_file(FileOrigin::Disk("a.sv".into()), A_SV.as_bytes().to_vec());
    (sm, f)
}

/// TC63 の入力: 主ラベル (2 行目の `w`)、副ラベル (`wire`)、複数行の副ラベル、注記、fix-it。
fn a_sv_diag(f: FileId) -> Diagnostic {
    Diagnostic::error("expected ';'")
        .with_code(DiagCode("E0001"))
        .with_label(Label::primary(Span::new(f, 17, 18), "here"))
        .with_label(Label::secondary(Span::new(f, 12, 16), "declaration"))
        .with_label(Label::secondary(Span::new(f, 10, 28), "scope"))
        .with_note("note one")
        .with_fixit(FixIt {
            span: Span::new(f, 18, 18),
            replacement: ";".into(),
            message: "insert ';'".into(),
        })
}

/// TC63 (C-2, 決定 Q-13): `end_line`/`end_col` は `hi` (排他) の位置、`severity` は小文字、
/// ラベルと fix-it は発行順。
#[test]
fn tc63_json_a_sv() {
    let (sm, f) = a_sv();
    let d = a_sv_diag(f);
    let expected = json!({
        "version": 1, "severity": "error", "code": "E0001", "message": "expected ';'",
        "labels": [
            {"file": "a.sv", "line": 2, "col": 8, "end_line": 2, "end_col": 9,
             "message": "here", "primary": true},
            {"file": "a.sv", "line": 2, "col": 3, "end_line": 2, "end_col": 7,
             "message": "declaration", "primary": false},
            {"file": "a.sv", "line": 2, "col": 1, "end_line": 3, "end_col": 10,
             "message": "scope", "primary": false},
        ],
        "notes": ["note one"],
        "fixits": [
            {"file": "a.sv", "line": 2, "col": 9, "end_line": 2, "end_col": 9,
             "replacement": ";", "message": "insert ';'"},
        ],
    });
    let v = render_json(&sm, &d);
    assert_eq!(v, expected);
    // 決定性: 2 回呼んで同じ JSON 文字列。文字列から読み戻すと同じ値。
    let s1 = serde_json::to_string(&v).unwrap();
    let s2 = serde_json::to_string(&render_json(&sm, &d)).unwrap();
    assert_eq!(s1, s2);
    let back: serde_json::Value = serde_json::from_str(&s1).unwrap();
    assert_eq!(back, expected);
}

/// TC63: code が無い診断は `"code": null`、注記と fix-it が無ければ空の配列。
#[test]
fn tc63_json_a_sv_without_code_notes_fixits() {
    let (sm, f) = a_sv();
    let d = Diagnostic::error("expected ';'").with_label(Label::primary(Span::new(f, 17, 18), ""));
    assert_eq!(
        render_json(&sm, &d),
        json!({
            "version": 1, "severity": "error", "code": null, "message": "expected ';'",
            "labels": [{"file": "a.sv", "line": 2, "col": 8, "end_line": 2, "end_col": 9,
                        "message": "", "primary": true}],
            "notes": [], "fixits": [],
        })
    );
}

/// TC64 の追加ゴールデン 1: 主ラベル `here` + 同じ行の副ラベル `declaration` + 注記 (規則 1〜5, 8)。
#[test]
fn tc64_human_a_sv_primary_secondary_note() {
    let (sm, f) = a_sv();
    let d = Diagnostic::error("expected ';'")
        .with_code(DiagCode("E0001"))
        .with_label(Label::primary(Span::new(f, 17, 18), "here"))
        .with_label(Label::secondary(Span::new(f, 12, 16), "declaration"))
        .with_note("note one");
    let expected = "\
error[E0001]: expected ';'
 --> a.sv:2:8
  |
2 |   wire w
  |   ---- declaration
  |        ^ here
  |
  = note: note one
";
    assert_eq!(render_human(&sm, &d), expected);
}

/// TC64 の追加ゴールデン 2: 複数行の主ラベル (規則 6)。
///
/// ゴールドの変更 (M1-T22): M0 の規則 6 は「開始行だけを、開始位置から行末まで」だった。
/// M1 plan.md §3.3 の拡張で、終了行 (`endmodule` の終了位置まで) も表示し、メッセージを終了行に
/// 移した。test-plan M0-TC64 の期待値とは異なる (M1 の test-plan で更新が必要)。
#[test]
fn tc64_human_a_sv_multiline_primary() {
    let (sm, f) = a_sv();
    let d = Diagnostic::error("in scope").with_label(Label::primary(Span::new(f, 10, 28), "scope"));
    let expected = "\
error: in scope
 --> a.sv:2:1
  |
2 |   wire w
  | ^^^^^^^^
3 | endmodule
  | ^^^^^^^^^ scope
";
    assert_eq!(render_human(&sm, &d), expected);
}

/// TC64 の追加ゴールデン 3: マルチバイト文字の後ろの列は文字単位 (`あ` は 3 バイトで 1 文字、規則 5)。
/// message が空なら印の後ろに空白を付けない。
///
/// ゴールドの変更 (M1-T22): `あ` (East Asian Width W) を表示幅 2 として数えるようにしたため、
/// 印が 1 桁右に移った。ヘッダの列 (1:9) は文字単位のまま (規則 5 は変わらない)。
/// test-plan M0-TC64 の期待値とは異なる (M1 の test-plan で更新が必要)。
#[test]
fn tc64_human_multibyte_column() {
    let mut sm = SourceMap::new();
    let f = sm.add_file(
        FileOrigin::Disk("m.sv".into()),
        "  wire あw\n".as_bytes().to_vec(),
    );
    let d = Diagnostic::error("e").with_label(Label::primary(Span::new(f, 10, 11), ""));
    let expected = "\
error: e
 --> m.sv:1:9
  |
1 |   wire あw
  |          ^
";
    assert_eq!(render_human(&sm, &d), expected);
}

// ===========================================================================
// M1-T22: render_human の拡張 (M1 plan.md §3.3)
// ===========================================================================

/// 3 行以上にまたがる span は間を `...` で省略する。行番号の桁数は終了行も数える (9 → 11 行目)。
/// 同じ終了行の別のラベルは、その行を再表示せずに印の行だけを足す。
#[test]
fn human_multiline_elided_and_gutter_from_end_line() {
    let mut sm = SourceMap::new();
    // 8 行の空行の後ろに、9 行目 `begin`、10 行目 `  x = 1;`、11 行目 `end`
    let text = format!("{}begin\n  x = 1;\nend\n", "\n".repeat(8));
    let f = sm.add_file(FileOrigin::Disk("b.sv".into()), text.into_bytes());
    let begin = 8u32;
    let end_kw = 8 + 6 + 9; // `end` の位置
    let d = Diagnostic::error("unterminated block")
        .with_label(Label::primary(
            Span::new(f, begin, end_kw + 3),
            "this block",
        ))
        .with_label(Label::secondary(
            Span::new(f, end_kw, end_kw + 3),
            "closed here",
        ));
    let expected = "\
error: unterminated block
  --> b.sv:9:1
   |
 9 | begin
   | ^^^^^
   | ...
11 | end
   | ^^^ this block
   | --- closed here
";
    assert_eq!(render_human(&sm, &d), expected);
}

/// 改行で終わる span (終了位置が次の行の行頭) は、その改行の行を終了行とする。
/// 1 行に収まるなら単一行の表示 (行末まで)。
#[test]
fn human_span_ending_with_newline() {
    let (sm, f) = a_sv();
    // `module m;\n` (0..10) と `module m;\n  wire w\n` (0..19)
    let d = Diagnostic::error("e").with_label(Label::primary(Span::new(f, 0, 10), "line"));
    assert_eq!(
        render_human(&sm, &d),
        "error: e\n --> a.sv:1:1\n  |\n1 | module m;\n  | ^^^^^^^^^ line\n"
    );
    let d = Diagnostic::error("e").with_label(Label::primary(Span::new(f, 0, 19), "two"));
    let expected = "\
error: e
 --> a.sv:1:1
  |
1 | module m;
  | ^^^^^^^^^
2 |   wire w
  |   ^^^^^^ two
";
    assert_eq!(render_human(&sm, &d), expected);
}

/// 全角文字を含む span の印の幅は表示幅 (`信号` は 4 桁)。
#[test]
fn human_wide_chars_underline_width() {
    let mut sm = SourceMap::new();
    let text = "$display(\"信号=%d\", x);\n";
    let f = sm.add_file(FileOrigin::Disk("w.sv".into()), text.as_bytes().to_vec());
    let lo = text.find('信').unwrap() as u32;
    let hi = text.find('=').unwrap() as u32;
    let x = text.find("x)").unwrap() as u32;
    let d = Diagnostic::warning("w")
        .with_label(Label::secondary(Span::new(f, lo, hi), "label"))
        .with_label(Label::primary(Span::new(f, x, x + 1), "arg"));
    let expected = "\
warning: w
 --> w.sv:1:19
  |
1 | $display(\"信号=%d\", x);
  |           ---- label
  |                     ^ arg
";
    assert_eq!(render_human(&sm, &d), expected);
}

/// §22.12 `` `line``: 位置の表示 (`-->`、`:::`) は付け替えを反映し、物理的な位置を括弧で付ける。
/// ソース行の行番号は物理的なもの。JSON (render_json) は物理的な位置のまま。
#[test]
fn human_line_directive_22_12() {
    let mut sm = SourceMap::new();
    let text = b"`line 20 \"orig.v\" 0\nmodule m;\n  wire w\nendmodule\n".to_vec();
    let f = sm.add_file(FileOrigin::Disk("gen.sv".into()), text);
    let other = sm.add_file(FileOrigin::Disk("o.sv".into()), b"wire w;\n".to_vec());
    sm.add_line_directive(Span::new(f, 0, 19), 20, "orig.v", 0);
    let w = 20 + 10 + 7; // 3 行目の `w`
    let d = Diagnostic::error("expected `;`")
        .with_label(Label::primary(Span::new(f, w, w + 1), "here"))
        .with_label(Label::secondary(Span::new(other, 5, 6), "also"));
    let expected = "\
error: expected `;`
 --> orig.v:21:8 (gen.sv:3:8)
  |
3 |   wire w
  |        ^ here
 ::: o.sv:1:6
1 | wire w;
  |      - also
";
    assert_eq!(render_human(&sm, &d), expected);
    let v = render_json(&sm, &d);
    assert_eq!(v["labels"][0]["line"], 3);
    assert_eq!(v["labels"][0]["file"], "gen.sv");
}

/// 展開の仮想ファイルを `depth` 段入れ子にする。各段は 1 つ外側の仮想ファイルの中 (の 1 行目) から
/// 使われ、最も外側は `call` から使われる。最も内側の仮想ファイルの ID を返す。
fn nested_expansions(sm: &mut SourceMap, call: Span, def: Span, depth: usize) -> FileId {
    let mut site = call;
    let mut file = call.file;
    for _ in 0..depth {
        file = sm.add_file(
            FileOrigin::MacroExpansion {
                call_site: site,
                def_site: def,
            },
            Vec::new(),
        );
        site = sm.append_line(file, b"a_b");
    }
    file
}

/// §22.5.1 のマクロ展開 (R-16 の仮想ファイル) の中の主ラベルには、展開の注記を内側から付ける。
/// 展開の注記は利用者の注記より前。
#[test]
fn human_macro_expansion_notes() {
    let mut sm = SourceMap::new();
    let src = "`define CAT(a,b) a``_``b\nmodule m;\n  wire `CAT(a,b);\nendmodule\n";
    let top = sm.add_file(FileOrigin::Disk("m.sv".into()), src.as_bytes().to_vec());
    let call_lo = src.find("`CAT(a").unwrap() as u32;
    let call = Span::new(top, call_lo, call_lo + 9);
    let def = Span::new(top, 8, 11); // `CAT`
    let v = nested_expansions(&mut sm, call, def, 2);
    let d = Diagnostic::error("redeclared")
        .with_label(Label::primary(Span::new(v, 0, 3), "this name"))
        .with_note("user note");
    let expected = "\
error: redeclared
 --> <macro expansion>:1:1
  |
1 | a_b
  | ^^^ this name
  |
  = note: in this macro expansion (used at <macro expansion>:1:1, defined at m.sv:1:9)
  = note: in this macro expansion (used at m.sv:3:8, defined at m.sv:1:9)
  = note: user note
";
    assert_eq!(render_human(&sm, &d), expected);
    // プリプロセッサが展開表から作る注記 (名前付き)
    assert_eq!(
        macro_expansion_note(&sm, Some("CAT"), call, def),
        "in expansion of macro `CAT` (used at m.sv:3:8, defined at m.sv:1:9)"
    );
}

/// 展開の注記は最大 8 段 (M1 plan.md §3.3)。それより深い分は件数の注記にまとめる。
#[test]
fn human_macro_expansion_notes_are_capped() {
    let mut sm = SourceMap::new();
    let top = sm.add_file(FileOrigin::Disk("m.sv".into()), b"`A\n".to_vec());
    let call = Span::new(top, 0, 2);
    let v = nested_expansions(&mut sm, call, call, MAX_EXPANSION_NOTES + 3);
    let d = Diagnostic::error("deep").with_label(Label::primary(Span::new(v, 0, 1), ""));
    let out = render_human(&sm, &d);
    let notes: Vec<&str> = out.lines().filter(|l| l.contains("= note:")).collect();
    assert_eq!(notes.len(), MAX_EXPANSION_NOTES + 1, "{out}");
    assert!(
        notes[..MAX_EXPANSION_NOTES]
            .iter()
            .all(|n| n.contains("in this macro expansion (used at <macro expansion>:1:1")),
        "{out}"
    );
    assert_eq!(
        notes[MAX_EXPANSION_NOTES],
        "  = note: ... and 3 more macro expansions"
    );
}

/// 副ラベルだけが展開の中にあっても、展開の注記は付けない (主ラベルの位置で決める)。
#[test]
fn human_expansion_notes_only_for_primary() {
    let mut sm = SourceMap::new();
    let top = sm.add_file(FileOrigin::Disk("m.sv".into()), b"`A x\n".to_vec());
    let call = Span::new(top, 0, 2);
    let v = nested_expansions(&mut sm, call, call, 1);
    let d = Diagnostic::error("e")
        .with_label(Label::primary(Span::new(top, 3, 4), ""))
        .with_label(Label::secondary(Span::new(v, 0, 3), "from here"));
    let out = render_human(&sm, &d);
    assert!(!out.contains("= note"), "{out}");
    assert!(out.contains(" ::: <macro expansion>:1:1\n"), "{out}");
}
