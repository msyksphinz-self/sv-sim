//! driver のフロントエンドの結合テスト (M1-T7)。
//!
//! - TC28-21: マクロ展開の中の構文エラーに展開の注記が付く (plan.md §3.3。syntax は preproc に依存
//!   できないので driver で確かめる。STATUS 2026-12-07 の申し送り)
//! - TC29: 診断の総数の上限 `--max-errors` (R-31)
//! - 並列パースの決定性 (`--jobs`)、R-24 (大きさの検査)、ファイルが無いときの終了コード (§7.2)
//! - filelist (R-18) と CLI の終了コード

use std::path::{Path, PathBuf};

use svsim_common::diag::{Severity, render_human};
use svsim_driver::codes;
use svsim_driver::frontend::{FrontStage, FrontendConfig, run_frontend};
use svsim_driver::options::parse_args;
use svsim_driver::{parse_command, preprocess_command};

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    p
}

fn cfg(files: Vec<PathBuf>) -> FrontendConfig {
    FrontendConfig {
        files,
        ..FrontendConfig::default()
    }
}

fn code_of(d: &svsim_common::diag::Diagnostic) -> &'static str {
    d.code.map_or("-", |c| c.0)
}

// TC28-21 (S-4)、TC15 の 3 段の入れ子: 主ラベルは綴りの位置 (マクロ本体)、注記は内側から展開ごとに 1 件
#[test]
fn syntax_error_inside_macro_expansion_has_expansion_notes() {
    let d = tempfile::tempdir().unwrap();
    let f = write(
        d.path(),
        "m.v",
        "`define C(x) (x + )\n\
         `define B(x) `C(x)\n\
         `define A(x) `B(x)\n\
         module m(input i, output o, output p);\n\
         \x20 assign o = `A(i);\n\
         \x20 assign p = `A(i);\n\
         endmodule\n",
    );
    let out = run_frontend(&cfg(vec![f]), FrontStage::Parse);
    let errs: Vec<_> = out
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert_eq!(errs.len(), 2, "{:?}", out.diags);
    for (k, e) in errs.iter().enumerate() {
        assert_eq!(code_of(e), "SY0001");
        // 主ラベルは綴りの位置 (C の本体の `)`、1 行目)
        let span = e.primary_span().unwrap();
        assert_eq!(out.sm.line_col(span.file, span.lo).line, 1);
        assert_eq!(e.notes.len(), 3, "{:?}", e.notes);
        assert!(e.notes[0].contains("`C`") && e.notes[0].contains("used at"));
        assert!(e.notes[1].contains("`B`"));
        assert!(e.notes[2].contains("`A`"));
        // 最も外側の使用位置は、それぞれの assign の行 (5 行目と 6 行目)
        assert!(
            e.notes[2].contains(&format!("m.v:{}:", 5 + k)),
            "{}",
            e.notes[2]
        );
        let text = render_human(&out.sm, e);
        assert!(text.contains("= note: in expansion of macro `C`"), "{text}");
    }
    assert_eq!(out.exit_code(), 1);
}

// 展開の外の構文エラーには展開の注記を付けない
#[test]
fn no_notes_outside_expansions() {
    let d = tempfile::tempdir().unwrap();
    let f = write(
        d.path(),
        "m.v",
        "`define W 8\nmodule m; wire [`W-1:0] a\nendmodule\n",
    );
    let out = run_frontend(&cfg(vec![f]), FrontStage::Parse);
    assert_eq!(out.error_count(), 1);
    assert!(out.diags[0].notes.is_empty(), "{:?}", out.diags[0]);
}

fn many_errors_file(dir: &Path, name: &str, n: usize) -> PathBuf {
    let mut s = String::from("module m;\n");
    for _ in 0..n {
        // 1 行に 1 件の構文エラー (回復の後、`;` で同期する)
        s.push_str("  wire 1;\n");
    }
    s.push_str("endmodule\n");
    write(dir, name, &s)
}

// TC29 (R-31): (a) 1 ファイル 150 件 → SY 100 件 + 打ち切り 1 件、(b) 50 件 × 30 ファイルで全体の上限 1000、
// (c) --max-errors 10
#[test]
fn max_errors() {
    let d = tempfile::tempdir().unwrap();
    // (a)
    let f = many_errors_file(d.path(), "a.v", 150);
    let out = run_frontend(&cfg(vec![f]), FrontStage::Parse);
    let codes: Vec<&str> = out.diags.iter().map(code_of).collect();
    assert_eq!(
        codes.iter().filter(|c| **c == "SY0001").count(),
        100,
        "{codes:?}"
    );
    assert_eq!(codes.iter().filter(|c| **c == "SY0005").count(), 1);
    assert!(!out.hit_max_errors);

    // (b)
    let files: Vec<PathBuf> = (0..30)
        .map(|i| many_errors_file(d.path(), &format!("b{i:02}.v"), 50))
        .collect();
    let out = run_frontend(&cfg(files.clone()), FrontStage::Parse);
    assert_eq!(out.error_count(), 1500);
    assert!(out.hit_max_errors);
    let notes: Vec<_> = out
        .diags
        .iter()
        .filter(|d| d.code == Some(codes::DR0006))
        .collect();
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].message.contains("1500 errors"),
        "{}",
        notes[0].message
    );
    // 表示は 1000 件のエラーと、報告の 1 行
    let args: Vec<String> = std::iter::once("--diag-format".to_string())
        .chain(std::iter::once("json".to_string()))
        .chain(files.iter().map(|p| p.display().to_string()))
        .collect();
    let o = parse_command(&parse_args(&args, &|_| None).unwrap());
    assert_eq!(o.exit_code, 1);
    let lines: Vec<&str> = o.stderr.lines().collect();
    assert_eq!(lines.len(), 1001);
    assert!(lines[1000].contains("DR0006"), "{}", lines[1000]);

    // (c) --max-errors 10: プリプロセスの段階のエラーが 10 件以上ならパースに進まない
    let mut c = cfg(vec![write(
        d.path(),
        "c.v",
        "`undefined_a `undefined_b `undefined_c `undefined_d `undefined_e\n\
          `undefined_f `undefined_g `undefined_h `undefined_i `undefined_j\n\
          module m; wire 1; endmodule\n",
    )]);
    c.max_errors = 10;
    let out = run_frontend(&c, FrontStage::Parse);
    assert!(out.hit_max_errors);
    assert_eq!(out.completed, Some(FrontStage::Preprocess));
    assert!(out.trees.is_empty());
    assert!(out.diags.iter().all(|d| code_of(d) != "SY0001"));
    assert_eq!(out.exit_code(), 1);
}

// 並列パースの結果と診断はワーカーの数に依らない (決定性)
#[test]
fn parallel_parse_is_deterministic() {
    let d = tempfile::tempdir().unwrap();
    let files: Vec<PathBuf> = (0..12)
        .map(|i| {
            write(
                d.path(),
                &format!("f{i:02}.v"),
                &format!(
                    "module m{i}(input a, output b);\n  assign b = a{};\n  wire w{i}\nendmodule\n",
                    " + a".repeat(i * 10)
                ),
            )
        })
        .collect();
    let run = |jobs: usize| {
        let mut c = cfg(files.clone());
        c.jobs = jobs;
        let out = run_frontend(&c, FrontStage::Parse);
        let trees: Vec<String> = out.trees.iter().map(|t| t.to_sexpr(t.root_id())).collect();
        let diags: Vec<String> = out.diags.iter().map(|d| render_human(&out.sm, d)).collect();
        (trees, diags)
    };
    let base = run(1);
    assert_eq!(base.0.len(), 12);
    assert_eq!(base.1.len(), 12);
    for jobs in [0, 2, 3, 8, 64] {
        assert_eq!(run(jobs), base, "jobs={jobs}");
    }
}

// R-24 / §7.2: 無いファイルは DR0001 で終了コード 2、読み込みに失敗したらプリプロセスに進まない
#[test]
fn missing_file_and_no_files() {
    let d = tempfile::tempdir().unwrap();
    let ok = write(d.path(), "ok.v", "module m; endmodule\n");
    let out = run_frontend(
        &cfg(vec![ok.clone(), d.path().join("missing.v")]),
        FrontStage::Parse,
    );
    assert_eq!(out.completed, None);
    assert!(out.files.is_empty());
    assert_eq!(code_of(&out.diags[0]), "DR0001");
    assert_eq!(out.exit_code(), 2);
    // ディレクトリも読めない
    let out = run_frontend(&cfg(vec![d.path().to_path_buf()]), FrontStage::Parse);
    assert_eq!(out.exit_code(), 2);
    let out = run_frontend(&cfg(vec![]), FrontStage::Parse);
    assert_eq!(code_of(&out.diags[0]), "DR0008");
    assert_eq!(out.exit_code(), 2);
    let out = run_frontend(&cfg(vec![ok]), FrontStage::Parse);
    assert_eq!(out.exit_code(), 0);
    assert_eq!(out.completed, Some(FrontStage::Parse));
}

// 読み込みのフック (コーパスのチェックアウトの検査) のエラーは DR0007
#[test]
fn read_hook_error() {
    let d = tempfile::tempdir().unwrap();
    let ok = write(d.path(), "ok.v", "module m; endmodule\n");
    let mut c = cfg(vec![ok]);
    c.read_hook = Some(std::sync::Arc::new(|p: &Path| {
        Err(format!("{} is outside", p.display()))
    }));
    let out = run_frontend(&c, FrontStage::Preprocess);
    assert_eq!(code_of(&out.diags[0]), "DR0007");
    assert_eq!(out.exit_code(), 1);
}

// マクロはファイルをまたいで有効 (§22.5.1、§3.12.1)。-sverilog は .v も 1800 のキーワード表
#[test]
fn macros_across_files_and_sverilog() {
    let d = tempfile::tempdir().unwrap();
    let a = write(d.path(), "a.v", "`define W 4\n");
    let b = write(
        d.path(),
        "b.v",
        "module m; wire [`W-1:0] logic; endmodule\n",
    );
    let s = |v: &[&Path], extra: &[&str]| {
        let mut args: Vec<String> = extra.iter().map(|x| x.to_string()).collect();
        args.extend(v.iter().map(|p| p.display().to_string()));
        parse_command(&parse_args(&args, &|_| None).unwrap())
    };
    let o = s(&[&a, &b], &[]);
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    // `logic` は 1800 のキーワードなので -sverilog では UN/SY のエラー
    let o = s(&[&a, &b], &["-sverilog"]);
    assert_eq!(o.exit_code, 1, "{}", o.stderr);
    // define はコマンドラインからも
    let o = s(&[&b], &["+define+W=2"]);
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
}

// svsim preprocess の出力、--trace-includes、--dump-cst
#[test]
fn preprocess_and_dump_commands() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "inc/h.vh", "`define W 8\n");
    let f = write(
        d.path(),
        "a.v",
        "`include \"h.vh\"\nmodule m; wire [`W-1:0] a; endmodule\n",
    );
    let inc = format!("+incdir+{}", d.path().join("inc").display());
    let args = vec![
        inc.clone(),
        "--trace-includes".into(),
        f.display().to_string(),
    ];
    let o = preprocess_command(&parse_args(&args, &|_| None).unwrap());
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    assert_eq!(o.stdout, "module m; wire [8-1:0] a; endmodule\n");
    assert!(o.stderr.contains("include \"h.vh\""), "{}", o.stderr);
    assert!(o.stderr.contains("chosen"), "{}", o.stderr);
    // 同じ入力なら同じ出力
    assert_eq!(
        preprocess_command(&parse_args(&args, &|_| None).unwrap()),
        o
    );
    let args = vec![inc, "--dump-cst".into(), f.display().to_string()];
    let o = parse_command(&parse_args(&args, &|_| None).unwrap());
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    assert!(o.stdout.starts_with(";; file: "), "{}", o.stdout);
    assert!(o.stdout.contains("(SourceText"), "{}", o.stdout);
    assert!(o.stdout.contains("ModuleDecl"), "{}", o.stdout);
}

// R-18 / Q-8: filelist の未定義の環境変数は DR0003 で終了コード 1 (コンパイルしない)
#[test]
fn filelist_undefined_env_exit_1() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "a.v", "module m; endmodule\n");
    let l = write(d.path(), "l.f", "a.v\n$SVSIM_T7_SURELY_UNDEFINED/b.v\n");
    let args = vec!["-F".to_string(), l.display().to_string()];
    let p = parse_args(&args, &|_| None).unwrap();
    let o = parse_command(&p);
    assert_eq!(o.exit_code, 1);
    assert!(o.stderr.contains("DR0003"), "{}", o.stderr);
    // 定義されていれば通る
    let dir = d.path().display().to_string();
    let p = parse_args(&args, &|n| {
        (n == "SVSIM_T7_SURELY_UNDEFINED").then(|| dir.clone())
    });
    // b.v は無いので終了コード 2
    assert_eq!(parse_command(&p.unwrap()).exit_code, 2);
}

// M1-T6d: 空の項目 `;` は、.v (1364 のキーワード表) では SY0007 の警告、.sv (1800) では診断なし。
// どちらも受理する (エラーは 0 件)。ファイルごとのキーワード表の版がパーサに渡ることの確認。
#[test]
fn empty_item_warning_follows_file_keyword_version() {
    let d = tempfile::tempdir().unwrap();
    let src = "module m;\n  initial begin end;\nendmodule;\n";
    let v = write(d.path(), "a.v", src);
    let sv = write(d.path(), "b.sv", &src.replace("module m", "module n"));
    let sy0007 = |files: Vec<PathBuf>| {
        let out = run_frontend(&cfg(files), FrontStage::Parse);
        assert!(
            out.diags.iter().all(|d| d.severity != Severity::Error),
            "{:?}",
            out.diags
        );
        out.diags
            .iter()
            .filter(|d| code_of(d) == "SY0007")
            .inspect(|d| assert_eq!(d.severity, Severity::Warning))
            .count()
    };
    assert_eq!(sy0007(vec![v.clone()]), 2);
    assert_eq!(sy0007(vec![sv.clone()]), 0);
    assert_eq!(sy0007(vec![v, sv]), 2);
}

// M1-T7-fix m-6: +systemverilogext+ / +verilog2001ext+ でファイルの拡張子ごとのキーワード表を選ぶ
#[test]
fn keyword_version_by_extension_option() {
    let d = tempfile::tempdir().unwrap();
    // `logic` は 1364 では識別子、1800 ではキーワード
    let vs = write(d.path(), "a.vs", "module m; wire logic; endmodule\n");
    let sv = write(d.path(), "b.sv", "module n; wire logic; endmodule\n");
    let run = |extra: &[&str], f: &Path| {
        let mut args: Vec<String> = extra.iter().map(|x| x.to_string()).collect();
        args.push(f.display().to_string());
        parse_command(&parse_args(&args, &|_| None).unwrap())
    };
    assert_eq!(run(&[], &vs).exit_code, 0);
    let o = run(&["+systemverilogext+.vs"], &vs);
    assert_eq!(o.exit_code, 1, "{}", o.stderr);
    assert_eq!(run(&[], &sv).exit_code, 1);
    let o = run(&["+verilog2001ext+sv"], &sv);
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    // -sverilog より拡張子の指定が優先
    let o = run(&["-sverilog", "+verilog2001ext+.vs"], &vs);
    assert_eq!(o.exit_code, 0, "{}", o.stderr);
    // ファイルの外に効かない (スレッドの状態が残らない): 次の実行は既定の表
    assert_eq!(run(&[], &sv).exit_code, 1);
}
