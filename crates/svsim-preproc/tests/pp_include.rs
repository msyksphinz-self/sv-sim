//! `` `include`` (IEEE 1800-2023 §22.4、plan.md §3.2 R-9 / V-36)。

mod common;
use common::*;

use std::fs;
use std::path::Path;

use svsim_common::diag::DiagSink;
use svsim_common::source::{FileOrigin, SourceMap};
use svsim_preproc::{PreprocOptions, Preprocessor, render_include_trace, render_spellings};
use svsim_syntax::token::TokenFlags;

/// ディスク上のファイルを処理する。
fn run_disk(path: &Path, opts: PreprocOptions) -> Run {
    let mut sm = SourceMap::new();
    let mut diags = DiagSink::new();
    let mut pp = Preprocessor::new(opts, &mut sm, &mut diags);
    let out = pp.process_file(path).expect("read");
    let state = pp.finish();
    Run {
        sm,
        diags: diags.diagnostics().to_vec(),
        outs: vec![out],
        state,
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// §22.4 / R-9: `"file"` の探索順は (1) カレント (2) include している側のディレクトリ (3) `+incdir+` の順。
/// (2) の順位は暫定 [V-36]。`<file>` は `+incdir+` だけ。
#[test]
fn search_order_22_4() {
    let d = tmpdir("search_order");
    let cwd = d.join("cwd");
    let src = d.join("src");
    let inc1 = d.join("inc1");
    let inc2 = d.join("inc2");
    write(&cwd.join("h.vh"), "`define H 1\n");
    write(&src.join("h.vh"), "`define H 2\n");
    write(&inc1.join("h.vh"), "`define H 3\n");
    write(&inc2.join("h.vh"), "`define H 4\n");
    write(&src.join("top.v"), "`include \"h.vh\"\n`H\n");
    write(&src.join("top_angle.v"), "`include <h.vh>\n`H\n");
    let opts = || PreprocOptions {
        cwd: cwd.clone(),
        incdirs: vec![inc1.clone(), inc2.clone()],
        trace_includes: true,
        ..PreprocOptions::default()
    };
    let top = src.join("top.v");
    let r = run_disk(&top, opts());
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "1");
    r.assert_lossless();
    // 角括弧は incdir だけ
    let r = run_disk(&src.join("top_angle.v"), opts());
    assert_eq!(r.out(), "3");
    r.assert_lossless();
    fs::remove_file(cwd.join("h.vh")).unwrap();
    assert_eq!(run_disk(&top, opts()).out(), "2");
    fs::remove_file(src.join("h.vh")).unwrap();
    assert_eq!(run_disk(&top, opts()).out(), "3");
    fs::remove_file(inc1.join("h.vh")).unwrap();
    let r = run_disk(&top, opts());
    assert_eq!(r.out(), "4");
    // --trace-includes: 候補と選んだファイル
    let tr = &r.outs[0].includes[0];
    assert_eq!(tr.name, "h.vh");
    assert_eq!(
        tr.candidates,
        vec![
            cwd.join("h.vh"),
            src.join("h.vh"),
            inc1.join("h.vh"),
            inc2.join("h.vh")
        ]
    );
    assert_eq!(tr.chosen, Some(inc2.join("h.vh")));
    let text = render_include_trace(&r.sm, &r.outs[0]);
    assert!(text.contains("include \"h.vh\" at "), "{text}");
    assert!(
        text.contains(&format!("  chosen {}", inc2.join("h.vh").display())),
        "{text}"
    );
    fs::remove_file(inc2.join("h.vh")).unwrap();
    let r = run_disk(&top, opts());
    assert_eq!(r.errors(), ["PP0016", "PP0001"]);
    r.assert_lossless();
}

/// §22.4: include したファイルの中身はその位置に入り、`FileOrigin::Include` で登録する。
/// 各ファイルはロスレスに再構成できる。
#[test]
fn include_contents_and_origin_22_4() {
    let d = tmpdir("contents");
    write(&d.join("inc.vh"), "  wire w; // in include\n");
    write(
        &d.join("top.v"),
        "module m;\n`include \"inc.vh\" // comment after include\n  wire v;\nendmodule\n",
    );
    let r = run_disk(&d.join("top.v"), PreprocOptions::default());
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "module m ; wire w ; wire v ; endmodule");
    r.assert_lossless();
    let ts = &r.outs[0].tokens;
    let w = ts
        .tokens()
        .iter()
        .find(|t| r.sm.snippet(t.span) == b"w")
        .unwrap();
    assert!(w.flags.contains(TokenFlags::FROM_INCLUDE));
    match r.sm.file(w.span.file).origin() {
        FileOrigin::Include { path, from } => {
            assert_eq!(path, &d.join("inc.vh"));
            assert_eq!(r.sm.snippet(*from), b"`include \"inc.vh\"");
        }
        o => panic!("unexpected origin {o:?}"),
    }
    // 同じファイルを 2 回 include すると別の FileId
    write(
        &d.join("twice.v"),
        "`include \"inc.vh\"\n`include \"inc.vh\"\n",
    );
    let r = run_disk(&d.join("twice.v"), PreprocOptions::default());
    assert_eq!(r.out(), "wire w ; wire w ;");
    let files: std::collections::BTreeSet<_> = r.outs[0]
        .tokens
        .tokens()
        .iter()
        .filter(|t| r.sm.snippet(t.span) == b"w")
        .map(|t| t.span.file)
        .collect();
    assert_eq!(files.len(), 2);
    r.assert_lossless();
}

/// §22.4: マクロで作ったファイル名 (sv-tests 22.4--include_via_define、22.5.1--include-define-expansion)、
/// 絶対パス。
#[test]
fn include_via_macro_and_absolute_22_4() {
    let d = tmpdir("via_macro");
    write(&d.join("h.vh"), "x\n");
    write(
        &d.join("top.v"),
        "`define DO_INCLUDE(FN) `include FN\n`DO_INCLUDE(\"h.vh\") `DO_INCLUDE(\"h.vh\")\n\
         `ifdef NEVER\n `DO_INCLUDE(\"SHOULD_NOT_BE_INCLUDED\")\n`endif\n\
         `define HF \"h.vh\"\n`include `HF\n\
         `define foo(the_file) `\"the_file`\"\n`include `foo(h.vh)\n",
    );
    let r = run_disk(&d.join("top.v"), PreprocOptions::default());
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "x x x x");
    r.assert_lossless();
    let abs = d.join("h.vh");
    write(
        &d.join("abs.v"),
        &format!("`include \"{}\"\n", abs.display()),
    );
    let r = run_disk(&d.join("abs.v"), PreprocOptions::default());
    assert_eq!(r.out(), "x");
}

/// §22.4: ファイル名の形の誤り (文字列でない、名前なし)。
#[test]
fn include_syntax_errors_22_4() {
    let r = pp("`include h.vh\nx\n");
    assert_eq!(r.errors(), ["PP0015"]);
    assert_eq!(r.out(), "x");
    r.assert_lossless();
    assert_eq!(pp("`include\n").errors(), ["PP0015"]);
    assert_eq!(pp("`include <h.vh\n").errors(), ["PP0015"]);
}

/// 自分自身の include は `max_include_depth` で止まる (PP0017 が 1 件。panic しない)。
#[test]
fn recursive_include_stops() {
    let d = tmpdir("recursive");
    write(&d.join("self.vh"), "a\n`include \"self.vh\"\n");
    let opts = PreprocOptions {
        max_include_depth: 20,
        ..PreprocOptions::default()
    };
    let r = run_disk(&d.join("self.vh"), opts);
    assert_eq!(r.errors(), ["PP0017"]);
    assert_eq!(r.out().split(' ').count(), 21);
    r.assert_lossless();
    // 既定の上限 (200) でも止まる
    let r = run_disk(&d.join("self.vh"), PreprocOptions::default());
    assert_eq!(r.errors(), ["PP0017"]);
}

/// include したファイルの中で閉じない `` `ifdef`` は、include したファイルの位置で PP0012。
/// 主ラベルは include 先、注記に include の位置 (`FileOrigin::Include` の連鎖)。
#[test]
fn unterminated_ifdef_in_include_22_4() {
    let d = tmpdir("ifdef_in_include");
    write(&d.join("bad.vh"), "`ifdef A\nx\n");
    write(&d.join("top.v"), "`include \"bad.vh\"\ny\n");
    let r = run_disk(&d.join("top.v"), PreprocOptions::default());
    assert_eq!(r.errors(), ["PP0012"]);
    let sp = r.diags[0].primary_span().unwrap();
    assert!(r.sm.file(sp.file).display_name().ends_with("bad.vh"));
    // 注記に include の位置
    assert_eq!(r.diags[0].notes.len(), 1, "{:?}", r.diags[0].notes);
    assert!(
        r.diags[0].notes[0].starts_with("in the file included at ")
            && r.diags[0].notes[0].ends_with("top.v:1:1"),
        "{}",
        r.diags[0].notes[0]
    );
    // include の後の includer の内容は有効
    assert_eq!(r.out(), "y");
    r.assert_lossless();
    // `endif が include の外にあっても、include の中の `ifdef は閉じない
    write(&d.join("top2.v"), "`include \"bad.vh\"\n`endif\n");
    let r = run_disk(&d.join("top2.v"), PreprocOptions::default());
    assert_eq!(r.errors(), ["PP0012", "PP0011"]);
}

/// include したファイルの既定のキーワード表は、コマンドラインのファイルのものを引き継ぐ。
#[test]
fn include_keeps_default_keywords() {
    let d = tmpdir("kw");
    write(&d.join("h.vh"), "logic\n");
    write(&d.join("top.sv"), "`include \"h.vh\"\n");
    let r = run_disk(&d.join("top.sv"), PreprocOptions::default());
    assert!(matches!(
        r.kinds(0)[0],
        svsim_syntax::token::TokenKind::Kw(_)
    ));
    let _ = render_spellings(&r.sm, &r.outs[0].tokens);
}

/// 読めないファイルは Err。
#[test]
fn missing_top_file_is_error() {
    let mut sm = SourceMap::new();
    let mut diags = DiagSink::new();
    let mut pp = Preprocessor::new(PreprocOptions::default(), &mut sm, &mut diags);
    let e = pp
        .process_file(Path::new("/nonexistent/dir/x.v"))
        .unwrap_err();
    assert!(e.to_string().contains("/nonexistent/dir/x.v"));
}

/// 特殊ファイル (`/dev/null`) も include できる (sv-tests 5.6.4--compiler-directives-include)。
/// ディレクトリは候補にしない。
#[cfg(unix)]
#[test]
fn include_dev_null_and_not_directory() {
    let r = pp("`include \"/dev/null\"\nmodule empty(); endmodule\n");
    assert!(r.codes().is_empty(), "{}", r.rendered());
    assert_eq!(r.out(), "module empty ( ) ; endmodule");
    r.assert_lossless();
    let d = tmpdir("dir_candidate");
    fs::create_dir_all(d.join("sub.vh")).unwrap();
    write(&d.join("top.v"), "`include \"sub.vh\"\n");
    let r = run_disk(&d.join("top.v"), PreprocOptions::default());
    assert_eq!(r.errors(), ["PP0016"]);
}
