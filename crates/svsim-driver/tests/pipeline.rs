//! driver のコンパイル (sema → エラボ → MIR 生成) と `elab`/`mir`/`run` のコマンドの結合テスト (M1-T18)。
//!
//! - プリプロセッサの指令の状態が sema に届く (`` `default_nettype none`` → SM0005、`` `timescale``。
//!   §22.7、§22.8。STATUS「T18 への申し送り」(T10))
//! - `-v`/`-y`/`+libext+` (plan.md §7.1、§4.5、test-plan TC62)、`-top` (§23.3.1)、`-timescale=`
//!   (§3.14.2.3)、`--lint` (SM0122)、`--max-errors` (R-31) のエラボの段階
//! - 終了コード (plan.md §7.2、TC63) のうちコンパイルで決まるもの
//!
//! 実行の結果 (`$display` の出力等) は M1-T14c (本体側の MIR 生成) の統合後に確かめる。

use std::path::{Path, PathBuf};

use svsim_common::diag::Severity;
use svsim_driver::compile::{CompileConfig, CompileOutput, CompileStage, compile};
use svsim_driver::options::{ParsedArgs, TimeExp, parse_args};
use svsim_driver::{elab_command, mir_command, run_command};

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    p
}

fn args(v: &[&str]) -> ParsedArgs {
    let v: Vec<String> = v.iter().map(|s| s.to_string()).collect();
    parse_args(&v, &|_| None).unwrap()
}

fn compile_args(v: &[&str], upto: CompileStage) -> CompileOutput {
    compile(&CompileConfig::from_options(&args(v).options), upto)
}

fn codes(out: &CompileOutput) -> Vec<&'static str> {
    out.diags
        .iter()
        .map(|d| d.code.map_or("-", |c| c.0))
        .collect()
}

fn errors(out: &CompileOutput) -> Vec<&'static str> {
    out.diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.code.map_or("-", |c| c.0))
        .collect()
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

fn hier(out: &CompileOutput) -> Vec<String> {
    out.elab
        .as_ref()
        .expect("elab")
        .insts
        .iter()
        .map(|i| i.hier_name.clone())
        .collect()
}

// §22.8: `default_nettype none は暗黙のネットを作らない (指令の状態の表が sema に届く)
#[test]
fn directives_reach_sema() {
    let d = tempfile::tempdir().unwrap();
    let a = write(
        d.path(),
        "a.v",
        "`default_nettype none\nmodule m; assign w = 1'b0; endmodule\n",
    );
    let out = compile_args(&[&s(&a)], CompileStage::Elaborate);
    assert!(errors(&out).contains(&"SM0005"), "{:?}", codes(&out));
    // 指令の後に戻せば通る (トークン位置で引く)
    let b = write(
        d.path(),
        "b.v",
        "`default_nettype none\n`default_nettype wire\nmodule m; assign w = 1'b0; endmodule\n",
    );
    let out = compile_args(&[&s(&b)], CompileStage::Mir);
    assert!(errors(&out).is_empty(), "{:?}", codes(&out));
    assert!(out.mir.is_some());
}

// §22.7 / §3.14.2.3: `timescale と -timescale= の精度が設計全体の精度に効く
#[test]
fn timescale_directive_and_option() {
    let d = tempfile::tempdir().unwrap();
    let a = write(
        d.path(),
        "a.v",
        "`timescale 1ns/10ps\nmodule m; endmodule\n",
    );
    let out = compile_args(&[&s(&a)], CompileStage::Elaborate);
    assert_eq!(out.elab.as_ref().unwrap().time_precision, TimeExp(-11));
    let b = write(d.path(), "b.v", "module m; endmodule\n");
    let out = compile_args(&[&s(&b), "-timescale=1us/1ns"], CompileStage::Elaborate);
    assert_eq!(out.elab.as_ref().unwrap().time_precision, TimeExp::NS);
    let out = compile_args(&[&s(&b)], CompileStage::Elaborate);
    assert_eq!(out.elab.as_ref().unwrap().time_precision, TimeExp::S);
}

// plan.md §7.1 / TC62: -y + +libext+ で未定義のモジュールを探す。拡張子は指定順
#[test]
fn library_directory() {
    let d = tempfile::tempdir().unwrap();
    let top = write(
        d.path(),
        "top.v",
        "module top; foo f(); bar b(); endmodule\n",
    );
    write(d.path(), "lib/foo.v", "module foo; leaf l(); endmodule\n");
    write(d.path(), "lib/leaf.sv", "module leaf; endmodule\n");
    write(d.path(), "lib/bar.sv", "module bar; endmodule\n");
    write(d.path(), "lib/bar.v", "module bar; this is not verilog\n");
    let lib = s(&d.path().join("lib"));
    let out = compile_args(&[&s(&top), "-y", &lib, "+libext+.sv+.v"], CompileStage::Mir);
    assert!(errors(&out).is_empty(), "{:?}", codes(&out));
    assert_eq!(hier(&out), ["top", "top.f", "top.f.l", "top.b"]);
    assert!(out.mir.is_some());
    // +libext+ が無ければ拡張子なしの名前だけを探すので見つからない
    let out = compile_args(&[&s(&top), "-y", &lib], CompileStage::Elaborate);
    assert!(errors(&out).contains(&"EL0001"), "{:?}", codes(&out));
    // ライブラリが無ければ EL0001
    let out = compile_args(&[&s(&top)], CompileStage::Elaborate);
    assert!(errors(&out).contains(&"EL0001"), "{:?}", codes(&out));
}

// TC62: -v のファイルは必要なモジュールだけ使う (使わないモジュールはトップにならない)
#[test]
fn library_file() {
    let d = tempfile::tempdir().unwrap();
    let top = write(d.path(), "top.v", "module top; mycell c(); endmodule\n");
    let lib = write(
        d.path(),
        "cells.v",
        "module mycell; endmodule\nmodule unused; endmodule\n",
    );
    let other = write(d.path(), "other.v", "module other; endmodule\n");
    let out = compile_args(
        &[&s(&top), "-v", &s(&other), "-v", &s(&lib)],
        CompileStage::Mir,
    );
    assert!(errors(&out).is_empty(), "{:?}", codes(&out));
    assert_eq!(hier(&out), ["top", "top.c"]);
    // -v に指定しただけで、使わないファイルは読まない
    let bad = write(d.path(), "bad.v", "module bad; syntax error here\n");
    let out = compile_args(
        &[&s(&top), "-v", &s(&lib), "-v", &s(&bad)],
        CompileStage::Mir,
    );
    assert!(errors(&out).is_empty(), "{:?}", codes(&out));
    // 無い -v のファイルは使い方の誤り (終了コード 2)、無い -y のディレクトリは警告
    let out = compile_args(
        &[&s(&top), "-v", "/nonexistent/x.v", "-v", &s(&lib)],
        CompileStage::Elaborate,
    );
    assert!(errors(&out).contains(&"DR0001"));
    assert_eq!(out.exit_code(), 2);
    let out = compile_args(
        &[&s(&top), "-y", "/nonexistent/dir", "-v", &s(&lib)],
        CompileStage::Elaborate,
    );
    assert!(errors(&out).is_empty(), "{:?}", codes(&out));
    assert!(codes(&out).contains(&"DR0009"));
    assert_eq!(out.exit_code(), 0);
}

// §23.3.1: -top (--top) でトップを選ぶ。無い名前は EL0004
#[test]
fn top_option() {
    let d = tempfile::tempdir().unwrap();
    let a = write(
        d.path(),
        "a.v",
        "module a; endmodule\nmodule t; endmodule\n",
    );
    let out = compile_args(&[&s(&a)], CompileStage::Elaborate);
    assert_eq!(hier(&out), ["a", "t"]);
    let out = compile_args(&[&s(&a), "-top", "t"], CompileStage::Elaborate);
    assert_eq!(hier(&out), ["t"]);
    let out = compile_args(&[&s(&a), "--top=t"], CompileStage::Elaborate);
    assert_eq!(hier(&out), ["t"]);
    let out = compile_args(&[&s(&a), "-top", "nosuch"], CompileStage::Elaborate);
    assert!(errors(&out).contains(&"EL0004"), "{:?}", codes(&out));
    assert_eq!(out.exit_code(), 1);
}

// STATUS 2026-12-10 (T11-fix): --lint で代入の切り詰めの警告 SM0122 を出す (既定は出さない)
#[test]
fn lint_option() {
    let d = tempfile::tempdir().unwrap();
    let a = write(
        d.path(),
        "a.v",
        "module m; reg [3:0] r; reg [7:0] b; initial r = b; endmodule\n",
    );
    let out = compile_args(&[&s(&a)], CompileStage::Elaborate);
    assert!(!codes(&out).contains(&"SM0122"), "{:?}", codes(&out));
    let out = compile_args(&[&s(&a), "--lint"], CompileStage::Elaborate);
    assert!(codes(&out).contains(&"SM0122"), "{:?}", codes(&out));
    assert_eq!(out.exit_code(), 0);
}

// R-31: エラボの段階でも --max-errors で打ち切り、DR0006 を出す。MIR 生成に進まない
#[test]
fn max_errors_in_elaboration() {
    let d = tempfile::tempdir().unwrap();
    let a = write(
        d.path(),
        "a.v",
        "module m; n1 a(); n2 b(); n3 c(); n4 d(); endmodule\n",
    );
    let out = compile_args(&[&s(&a), "--max-errors", "2"], CompileStage::Mir);
    assert!(codes(&out).contains(&"DR0006"), "{:?}", codes(&out));
    assert!(out.hit_max_errors);
    assert!(out.mir.is_none());
}

// 構文エラーがあれば sema に進まない (誤りの連鎖を避ける)
#[test]
fn syntax_errors_stop_before_sema() {
    let d = tempfile::tempdir().unwrap();
    let a = write(d.path(), "a.v", "module m; wire endmodule\n");
    let out = compile_args(&[&s(&a)], CompileStage::Mir);
    assert_eq!(out.completed, Some(CompileStage::Parse));
    assert!(out.elab.is_none());
    assert_eq!(out.exit_code(), 1);
    assert!(out.first_emitted_error.is_some());
}

// svsim elab --dump-hier / svsim mir --dump / svsim run (終了コード、TC63 のコンパイル側)
#[test]
fn commands() {
    let d = tempfile::tempdir().unwrap();
    let a = write(
        d.path(),
        "a.v",
        "module top; reg r; sub u1(.a(r)); initial $finish; endmodule\n\
         module sub(input a); endmodule\n",
    );
    let o = elab_command(&args(&[&s(&a), "--dump-hier"]));
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    assert_eq!(o.stdout, "top (top)\n  top.u1 (sub)\n");
    let o = elab_command(&args(&[&s(&a)]));
    assert_eq!((o.exit_code, o.stdout.as_str()), (0, ""));
    let o = mir_command(&args(&[&s(&a), "--dump"]));
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    assert!(o.stdout.contains("inst1 top.u1"), "{}", o.stdout);
    let o = run_command(&args(&[&s(&a)]));
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    // コンパイルエラーは 1 (実行しない)、入力ファイルが無いのは 2
    let bad = write(d.path(), "bad.v", "module top; nosuch u(); endmodule\n");
    for o in [
        elab_command(&args(&[&s(&bad)])),
        mir_command(&args(&[&s(&bad)])),
        run_command(&args(&[&s(&bad)])),
    ] {
        assert_eq!(o.exit_code, 1, "{}", o.stderr);
        assert!(o.stderr.contains("EL0001"), "{}", o.stderr);
    }
    for o in [
        elab_command(&args(&["/nonexistent/a.v"])),
        mir_command(&args(&["/nonexistent/a.v"])),
        run_command(&args(&["/nonexistent/a.v"])),
    ] {
        assert_eq!(o.exit_code, 2, "{}", o.stderr);
    }
    // 警告だけなら 0 (TC63)
    let w = write(d.path(), "w.v", "module top; endmodule\n");
    let o = run_command(&args(&[&s(&w), "-full64"]));
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    assert!(o.stderr.contains("DR0005"), "{}", o.stderr);
    // 診断は --diag-format json でも出る
    let o = elab_command(&args(&[&s(&bad), "--diag-format", "json"]));
    assert!(o.stderr.lines().all(|l| l.starts_with('{')), "{}", o.stderr);
}

// plan.md §6.7 / STATUS「T18 への申し送り」: --vcd は $dumpvars が無くても全信号を出す、--vcd-date は $date
#[test]
fn vcd_options() {
    let d = tempfile::tempdir().unwrap();
    let a = write(
        d.path(),
        "a.v",
        "module top; reg [3:0] r; wire w; endmodule\n",
    );
    let vcd = d.path().join("out.vcd");
    let o = run_command(&args(&[&s(&a), "--vcd", &s(&vcd)]));
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    let text = std::fs::read_to_string(&vcd).unwrap();
    assert!(text.contains("$var reg 4 ! r [3:0] $end"), "{text}");
    assert!(text.contains("$var wire 1 \" w $end"), "{text}");
    assert!(text.contains("(not recorded)"), "{text}");
    let o = run_command(&args(&[&s(&a), "--vcd", &s(&vcd), "--vcd-date"]));
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    let text = std::fs::read_to_string(&vcd).unwrap();
    assert!(
        !text.contains("(not recorded)") && text.contains(" UTC"),
        "{text}"
    );
    // 書けない場所: runtime が RT0107 の警告を出し、終了コードは 0
    let o = run_command(&args(&[&s(&a), "--vcd", "/nonexistent/dir/x.vcd"]));
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    assert!(o.stderr.contains("RT0107"), "{}", o.stderr);
}

// TC62: --sched-order の値 (受理と拒否)
#[test]
fn sched_order_values() {
    let v = |a: &[&str]| {
        let v: Vec<String> = a.iter().map(|s| s.to_string()).collect();
        parse_args(&v, &|_| None)
    };
    for ok in [
        &["--sched-order", "reverse"][..],
        &["--sched-order=reverse"],
        &["--sched-order=shuffle:42"],
        &["--sched-order", "fifo"],
    ] {
        assert!(v(ok).is_ok(), "{ok:?}");
    }
    for bad in [
        &["--sched-order", "bogus"][..],
        &["--sched-order=shuffle:"],
        &["--sched-order=shuffle:abc"],
        &["--sched-order"],
    ] {
        assert!(v(bad).is_err(), "{bad:?}");
    }
}

// M-2: -v/-y のファイルから HIR に足すのは要求された名前のモジュールだけ。入力で定義済みの名前は入力が優先
#[test]
fn library_takes_only_requested_modules() {
    let d = tempfile::tempdir().unwrap();
    let top = write(
        d.path(),
        "top.v",
        "module top; a ua(); shared us(); endmodule\nmodule shared; endmodule\n",
    );
    // a は b を要求する。shared は入力にもある (入力が優先)。unused は誰も要求しない (lowering の誤りを含むが
    // 足さないので診断も出ない)
    let lib = write(
        d.path(),
        "lib.v",
        "module a; b ub(); endmodule\n\
         module b; endmodule\n\
         module shared; wire x; wire x; endmodule\n\
         module unused; wire y; wire y; endmodule\n",
    );
    let out = compile_args(&[&s(&top), "-v", &s(&lib)], CompileStage::Mir);
    assert!(out.diags.is_empty(), "{:?}", codes(&out));
    assert_eq!(hier(&out), ["top", "top.ua", "top.ua.ub", "top.us"]);
    let e = out.elab.as_ref().unwrap();
    let names: Vec<&str> = e
        .hir
        .modules
        .iter()
        .map(|m| out.interner.resolve(m.name))
        .collect();
    assert_eq!(names, ["top", "shared", "a", "b"]);
    // 入力の shared が使われている (ライブラリの shared は 2 重宣言で SM0003 になるはずが、出ていない)
    let shared = e
        .hir
        .modules
        .iter()
        .find(|m| out.interner.resolve(m.name) == "shared");
    assert_eq!(
        shared.unwrap().file,
        e.hir.modules.iter().next().unwrap().file
    );
    // 要求されたモジュールの中の lowering の誤りは出る
    let bad = write(
        d.path(),
        "bad.v",
        "module a; wire z; wire z; endmodule\nmodule b; endmodule\n",
    );
    let out = compile_args(&[&s(&top), "-v", &s(&bad)], CompileStage::Elaborate);
    assert!(errors(&out).contains(&"SM0003"), "{:?}", codes(&out));
}

// m-1: ライブラリのモジュールの EL0011 に、`timescale を引き継がないことと -timescale= の注記
#[test]
fn library_timescale_note() {
    let d = tempfile::tempdir().unwrap();
    let top = write(
        d.path(),
        "top.v",
        "`timescale 1ns/1ps\nmodule top; sub u(); endmodule\n",
    );
    write(d.path(), "lib/sub.v", "module sub; endmodule\n");
    let lib = s(&d.path().join("lib"));
    let out = compile_args(
        &[&s(&top), "-y", &lib, "+libext+.v"],
        CompileStage::Elaborate,
    );
    let el = out
        .diags
        .iter()
        .find(|d| d.code.map(|c| c.0) == Some("EL0011"))
        .expect("EL0011");
    assert!(
        el.notes.iter().any(|n| n.contains("-timescale=")),
        "{:?}",
        el.notes
    );
    // 入力ファイルどうしの EL0011 には付けない (`timescale は後のファイルに引き継がれるので、無い方を先に)
    let two = write(d.path(), "two.v", "module sub2; endmodule\n");
    let top2 = write(
        d.path(),
        "top2.v",
        "`timescale 1ns/1ps\nmodule top2; sub2 u(); endmodule\n",
    );
    let out = compile_args(&[&s(&two), &s(&top2)], CompileStage::Elaborate);
    let el = out
        .diags
        .iter()
        .find(|d| d.code.map(|c| c.0) == Some("EL0011"))
        .expect("EL0011");
    assert!(
        !el.notes.iter().any(|n| n.contains("-timescale=")),
        "{:?}",
        el.notes
    );
}

// nit: -v にディレクトリ (2、-y を案内)、-y で見つけたファイルが読めない (DR0012、1)
#[test]
fn library_file_errors() {
    let d = tempfile::tempdir().unwrap();
    let top = write(d.path(), "top.v", "module top; sub u(); endmodule\n");
    let out = compile_args(&[&s(&top), "-v", &s(d.path())], CompileStage::Elaborate);
    let e = out
        .diags
        .iter()
        .find(|d| d.code.map(|c| c.0) == Some("DR0001"))
        .unwrap();
    assert!(e.message.contains("use -y"), "{}", e.message);
    assert_eq!(out.exit_code(), 2);
    // 読めないファイル (ディレクトリを `sub.v` の名前で置く: is_file でないので候補にならない)。
    // 読み込みの誤りは大きすぎるファイルで作る代わりに、名前がファイルでも読めない権限で作る (root では読めて
    // しまうので、そのときは確かめない)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let f = write(d.path(), "lib/sub.v", "module sub; endmodule\n");
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&f).is_err() {
            let lib = s(&d.path().join("lib"));
            let out = compile_args(
                &[&s(&top), "-y", &lib, "+libext+.v"],
                CompileStage::Elaborate,
            );
            assert!(errors(&out).contains(&"DR0012"), "{:?}", codes(&out));
            assert_eq!(out.exit_code(), 1);
        }
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
}

// m-8: fork の入れ子は 255 段まで (mirgen の MAX_FORK_NESTING)。256 段は EL0405 で MIR を作らない
// (内部エラー DR0010 にならない)
#[test]
fn fork_nesting_limit() {
    let d = tempfile::tempdir().unwrap();
    let src = |n: usize| {
        format!(
            "module m; reg a; initial {}#1 a = 1;{}\nendmodule\n",
            "fork ".repeat(n),
            " join".repeat(n)
        )
    };
    let ok = write(d.path(), "ok.v", &src(255));
    let out = compile_args(&[&s(&ok)], CompileStage::Mir);
    assert!(errors(&out).is_empty(), "{:?}", codes(&out));
    assert!(out.mir.is_some());
    let over = write(d.path(), "over.v", &src(256));
    let out = compile_args(&[&s(&over)], CompileStage::Mir);
    assert_eq!(errors(&out), ["EL0405"], "{:?}", codes(&out));
    assert!(out.mir.is_none());
    assert_eq!(out.exit_code(), 1);
}
