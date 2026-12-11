//! 式の木の深さと大きなスタックのスレッド (S-7、N-5、test-plan TC33 の M1a の部分、TC32 の driver 版)。
//!
//! - `max_expr_depth` (2048) ちょうどの式 (左結合の連鎖、括弧と連鎖の組み合わせ) が driver の API
//!   ([`run_frontend`]、大きなスタックのスレッド) でパースを診断なしで通り、+1 で `SY0004` が 1 件。
//! - 10 万項の連鎖・10 万段の括弧で `SY` 診断が出て正常に終わる。
//! - driver がフロントエンドを大きなスタックのスレッドで実行していること: 2 MiB では溢れる深さ
//!   (`max_nesting` を上げた 5000 段の括弧。debug で約 10 MiB) が、cargo test の既定のスレッドから呼んでも通る。
//! - **全段** (M1-T18、TC33 の M1b の部分、STATUS M1-TP Q-3): 上限ちょうどの式 ([`full_case`] の各形) が
//!   driver の API ([`compile`]、大きなスタックのスレッド) で preprocess → parse → sema → elab → mirgen
//!   まで診断なしで通る。cargo test の既定のスレッドから呼ぶ。
//!
//! スタックの測定は [`stack_probe`] (フロントエンドだけ) と [`compile_stack_probe`] (全段)。どちらも手で
//! 実行する (`#[ignore]`)。測定の結果は `svsim_driver::frontend` の doc (`DEFAULT_STACK_SIZE` の根拠)。

use std::path::PathBuf;

use svsim_driver::compile::{CompileConfig, CompileStage, compile, compile_here};
use svsim_driver::frontend::{
    FrontStage, FrontendConfig, FrontendOutput, run_frontend, run_frontend_here,
};
use svsim_syntax::parser::ParseOptions;

const MAX: usize = ParseOptions::DEFAULT_MAX_EXPR_DEPTH as usize;

fn module(expr: &str) -> String {
    format!("module m(input a, output w);\n  assign w = {expr};\nendmodule\n")
}

/// 左結合の連鎖 `a+a+…+a` (n 項。木の深さ n)。
fn chain(n: usize) -> String {
    let mut s = String::with_capacity(n * 2);
    s.push('a');
    for _ in 1..n {
        s.push_str("+a");
    }
    s
}

/// 括弧 `levels` 段。各段は `(内側)+a+…` (段ごとに `per` 項足す)。最後に外側に `tail` 項。
fn paren_chain(levels: usize, per: usize, tail: usize) -> String {
    let mut s = String::from("a");
    for _ in 0..levels {
        s = format!("({s}){}", "+a".repeat(per));
    }
    s.push_str(&"+a".repeat(tail));
    s
}

fn run_src(dir: &std::path::Path, src: &str, parse: ParseOptions) -> FrontendOutput {
    let f: PathBuf = dir.join("d.v");
    std::fs::write(&f, src).unwrap();
    let cfg = FrontendConfig {
        files: vec![f],
        parse,
        ..FrontendConfig::default()
    };
    run_frontend(&cfg, FrontStage::Parse)
}

fn codes(out: &FrontendOutput) -> Vec<&'static str> {
    out.diags
        .iter()
        .map(|d| d.code.map_or("-", |c| c.0))
        .collect()
}

// TC33: 左結合の連鎖。上限ちょうどは通り、+1 は SY0004 が 1 件、10 万項も SY0004 で終わる
#[test]
fn chain_at_and_over_limit() {
    let d = tempfile::tempdir().unwrap();
    let p = ParseOptions::default();
    assert!(codes(&run_src(d.path(), &module(&chain(MAX)), p)).is_empty());
    assert_eq!(
        codes(&run_src(d.path(), &module(&chain(MAX + 1)), p)),
        ["SY0004"]
    );
    assert_eq!(
        codes(&run_src(d.path(), &module(&chain(100_000)), p)),
        ["SY0004"]
    );
}

// TC33: 括弧と連鎖の組み合わせで深さを上限ちょうどにする (括弧は max_nesting を超えない 256 段)
#[test]
fn paren_chain_at_and_over_limit() {
    let d = tempfile::tempdir().unwrap();
    let p = ParseOptions::default();
    let levels = 256;
    let per = 6;
    let ok = |tail: usize| {
        codes(&run_src(
            d.path(),
            &module(&paren_chain(levels, per, tail)),
            p,
        ))
        .is_empty()
    };
    // 上限ちょうどになる tail を探す (深さは tail について単調)
    assert!(ok(0), "the base expression must be within the limit");
    let mut lo = 0;
    let mut hi = MAX;
    assert!(!ok(hi));
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if ok(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    // lo 項で上限ちょうど (通る)、lo + 1 項で SY0004 が 1 件
    assert!(ok(lo));
    assert!(lo > 0, "the limit must be reached by the tail");
    assert_eq!(
        codes(&run_src(
            d.path(),
            &module(&paren_chain(levels, per, lo + 1)),
            p
        )),
        ["SY0004"]
    );
}

// TC32 の driver 版: 括弧 10 万段は SY0003 (入れ子の上限) で正常に終わる
#[test]
fn deep_parens_are_diagnosed() {
    let d = tempfile::tempdir().unwrap();
    let n = 100_000;
    let src = module(&format!("{}a{}", "(".repeat(n), ")".repeat(n)));
    let c = codes(&run_src(d.path(), &src, ParseOptions::default()));
    assert!(c.contains(&"SY0003"), "{c:?}");
    let begins = format!(
        "module m; initial {}x = 1;{} endmodule\n",
        "begin ".repeat(n),
        " end".repeat(n)
    );
    let c = codes(&run_src(d.path(), &begins, ParseOptions::default()));
    assert!(c.contains(&"SY0003"), "{c:?}");
}

// N-5 / plan.md §7.1: driver はフロントエンドを大きなスタックのスレッドで実行する。
// cargo test の既定 (2 MiB) のスレッドからでも、2 MiB では溢れる深さ (5000 段の括弧。debug で 1 段 2 KiB 強、
// 約 10 MiB。DEFAULT_STACK_SIZE = 32 MiB に収まる。M1-T18 で 2 万段から下げた) が通る
#[test]
fn frontend_runs_on_a_big_stack() {
    let d = tempfile::tempdir().unwrap();
    let n = 5_000;
    let src = module(&format!("{}a{}", "(".repeat(n), ")".repeat(n)));
    let p = ParseOptions {
        max_nesting: 30_000,
        max_expr_depth: 30_000,
        ..ParseOptions::default()
    };
    let out = run_src(d.path(), &src, p);
    assert!(codes(&out).is_empty(), "{:?}", codes(&out));
    assert_eq!(out.trees.len(), 1);
    // 並列パースのワーカーも同じ大きさ
    let f1 = d.path().join("p1.v");
    let f2 = d.path().join("p2.v");
    std::fs::write(&f1, &src).unwrap();
    std::fs::write(&f2, &src).unwrap();
    let cfg = FrontendConfig {
        files: vec![f1, f2],
        parse: p,
        jobs: 2,
        ..FrontendConfig::default()
    };
    let out = run_frontend(&cfg, FrontStage::Parse);
    assert!(codes(&out).is_empty());
    assert_eq!(out.trees.len(), 2);
}

/// スタックの測定用 (記録用、手で実行する):
/// `STACK_KB=<KiB> KIND=chain|paren_chain|nest512 cargo test -p svsim-driver --test depth stack_probe -- --ignored`。
/// 上限ちょうどの入力を、指定の大きさのスタックのスレッドで [`run_frontend_here`] に通す
/// (溢れるとプロセスが abort するので、大きさを変えて外から二分探索する)。
#[test]
#[ignore]
fn stack_probe() {
    let kb: usize = std::env::var("STACK_KB").map_or(2048, |s| s.parse().unwrap());
    let kind = std::env::var("KIND").unwrap_or_else(|_| "chain".into());
    let expr = match kind.as_str() {
        "chain" => chain(MAX),
        "paren_chain" => paren_chain(256, 6, 0),
        // max_nesting ちょうどの呼び出しの入れ子 (パーサの最悪の形、M1-T6c)
        "nest512" => format!("{}0{}", "f(".repeat(512), ")".repeat(512)),
        k => panic!("unknown KIND {k}"),
    };
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("d.v");
    std::fs::write(&f, module(&expr)).unwrap();
    let cfg = FrontendConfig {
        files: vec![f],
        ..FrontendConfig::default()
    };
    let n = std::thread::Builder::new()
        .stack_size(kb << 10)
        .spawn(move || run_frontend_here(&cfg, FrontStage::Parse).error_count())
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(n, 0);
}

/// 全段の測定・テストの形 (上限ちょうどの深さ)。0〜7 は svsim-sema の `typeck_stack.rs` の形と同じ
/// (型検査・定数評価の最悪の形)、8 は括弧と連鎖の組み合わせ、9 は `max_nesting` ちょうどの呼び出しの
/// 入れ子 (パーサの最悪の形)、10 は定数関数の再帰 256 段 (定数評価の呼び出しの深さの上限ちょうど)。
/// 11〜14 は文の入れ子 (M1-T18-fix m-4): `begin` 500 段、`case` 500 段、`if` 500 段 (else の無い入れ子)、
/// `fork` 255 段 (mirgen の上限 `MAX_FORK_NESTING` ちょうど)。
pub const FULL_CASES: usize = 15;

/// 形 `k` のソース (モジュールの doc の [`FULL_CASES`])。
fn full_case(k: usize) -> String {
    let n = MAX - 1;
    let chain_of = |op: &str, leaf: &str| {
        let mut e = String::from(leaf);
        for _ in 0..n {
            e.push_str(op);
            e.push_str(leaf);
        }
        e
    };
    match k {
        0 => format!(
            "module m; reg a; wire [31:0] w; assign w = {};\nendmodule\n",
            chain_of(" + ", "a")
        ),
        1 => format!(
            "module m; reg a; reg [31:0] r; always @* r = {}a;\nendmodule\n",
            "a ? a : ".repeat(n)
        ),
        2 => format!(
            "module m; localparam P = {};\nendmodule\n",
            chain_of(" + ", "1")
        ),
        3 => format!(
            "module m; localparam real P = {};\nendmodule\n",
            chain_of(" * ", "1.5")
        ),
        4 => format!(
            "module m; reg a; wire w; assign w = {};\nendmodule\n",
            chain_of(" == ", "a")
        ),
        5 => format!(
            "module m; reg a; wire w; assign w = {};\nendmodule\n",
            chain_of(" && ", "a")
        ),
        6 => format!(
            "module m; reg [31:0] a; wire w; assign w = {}a{};\nendmodule\n",
            "a[".repeat(510),
            "]".repeat(510)
        ),
        7 => format!(
            "module m; localparam P = {};\nendmodule\n",
            chain_of(" == ", "1")
        ),
        8 => format!(
            "module m; reg a; wire [31:0] w; assign w = {};\nendmodule\n",
            paren_chain(256, 6, 0)
        ),
        9 => format!(
            "module m; function integer f(input integer x); f = x; endfunction\n\
             wire [31:0] w; assign w = {}0{};\nendmodule\n",
            "f(".repeat(510),
            ")".repeat(510)
        ),
        11 => format!(
            "module m; reg a; initial {}a = 1;{}\nendmodule\n",
            "begin ".repeat(500),
            " end".repeat(500)
        ),
        12 => format!(
            "module m; reg a; initial {}a = 1;{}\nendmodule\n",
            "case (a) 1'b0: ".repeat(500),
            " endcase".repeat(500)
        ),
        13 => format!(
            "module m; reg a; initial {}a = 1;\nendmodule\n",
            "if (a) ".repeat(500)
        ),
        14 => format!(
            "module m; reg a; initial {}#1 a = 1;{}\nendmodule\n",
            "fork ".repeat(255),
            " join".repeat(255)
        ),
        _ => "module m; function automatic integer f(input integer n); \
              if (n <= 0) f = 0; else f = f(n - 1) + 1; endfunction\n\
              localparam P = f(255);\nendmodule\n"
            .to_string(),
    }
}

fn full_cfg(dir: &std::path::Path, k: usize) -> CompileConfig {
    let f = dir.join(format!("full{k}.v"));
    std::fs::write(&f, full_case(k)).unwrap();
    CompileConfig {
        front: FrontendConfig {
            files: vec![f],
            ..FrontendConfig::default()
        },
        ..CompileConfig::default()
    }
}

// TC33 (M1b、S-7 全段、N-5): 上限ちょうどの式が driver の API で preprocess → parse → sema → elab →
// mirgen まで診断なしで通る (debug ビルドでも。cargo test の既定のスレッドから呼ぶ)
#[test]
fn full_pipeline_at_limit() {
    let d = tempfile::tempdir().unwrap();
    for k in 0..FULL_CASES {
        let out = compile(&full_cfg(d.path(), k), CompileStage::Mir);
        let errs: Vec<_> = out
            .diags
            .iter()
            .filter(|d| d.severity == svsim_common::diag::Severity::Error)
            .map(|d| format!("{:?}: {}", d.code.map(|c| c.0), d.message))
            .collect();
        assert!(errs.is_empty(), "case {k}: {errs:?}");
        assert_eq!(out.completed, Some(CompileStage::Mir), "case {k}");
        assert!(out.mir.is_some(), "case {k}");
    }
    // 上限 + 1 は SY0004 で止まり、エラボに進まない
    let f = d.path().join("over.v");
    std::fs::write(&f, module(&chain(MAX + 1))).unwrap();
    let out = compile(
        &CompileConfig {
            front: FrontendConfig {
                files: vec![f],
                ..FrontendConfig::default()
            },
            ..CompileConfig::default()
        },
        CompileStage::Mir,
    );
    assert_eq!(codes_of(&out.diags), ["SY0004"]);
    assert_eq!(out.completed, Some(CompileStage::Parse));
    assert!(out.elab.is_none() && out.mir.is_none());
}

fn codes_of(ds: &[svsim_common::diag::Diagnostic]) -> Vec<&'static str> {
    ds.iter().map(|d| d.code.map_or("-", |c| c.0)).collect()
}

/// 全段のスタックの測定用 (記録用、手で実行する):
/// `STACK_KB=<KiB> CASE=<0..14> cargo test -p svsim-driver --test depth compile_stack_probe -- --ignored`。
/// 形 `CASE` を、指定の大きさのスタックのスレッドで [`compile_here`] に通す (溢れるとプロセスが abort する
/// ので、大きさを変えて外から二分探索する)。
#[test]
#[ignore]
fn compile_stack_probe() {
    let kb: usize = std::env::var("STACK_KB").map_or(2048, |s| s.parse().unwrap());
    let k: usize = std::env::var("CASE").map_or(0, |s| s.parse().unwrap());
    let d = tempfile::tempdir().unwrap();
    let cfg = full_cfg(d.path(), k);
    let n = std::thread::Builder::new()
        .stack_size(kb << 10)
        .spawn(move || compile_here(&cfg, CompileStage::Mir).error_count())
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(n, 0);
}

// plan.md §7.1 (N-5): 全段の各形が DEFAULT_STACK_SIZE の 1/8 のスタックで通る (8 倍の余裕)。
// 段階 (mirgen の本体側等) の変更で必要量が増え、余裕が崩れたらここで落ちる (プロセスごと abort する)
#[test]
fn full_pipeline_fits_in_an_eighth() {
    let d = tempfile::tempdir().unwrap();
    for k in 0..FULL_CASES {
        let cfg = full_cfg(d.path(), k);
        let n = std::thread::Builder::new()
            .stack_size(svsim_driver::DEFAULT_STACK_SIZE / 8)
            .spawn(move || compile_here(&cfg, CompileStage::Mir).error_count())
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(n, 0, "case {k}");
    }
}
