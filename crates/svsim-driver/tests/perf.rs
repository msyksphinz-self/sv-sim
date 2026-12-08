//! フロントエンドの性能 (受け入れ基準 S-6、test-plan TC31。plan.md §2.6)。
//!
//! 測定方法:
//! ```text
//! cargo test --release -p svsim-driver --test perf -- --ignored --nocapture
//! ```
//! 決定的な生成器 ([`generate`]) で 10 万行・モジュール 1000 個の Verilog を 1 ファイルに作り、driver の
//! API ([`run_frontend`]、プリプロセス + パース、`--jobs` は既定の 0 = CPU 数。ファイルは 1 つなのでパースは
//! 1 スレッド) で 3 回処理して中央値を取る。release では中央値が 3 秒以内であることを確かめ、3 回の値を
//! 表示する (test-report に記録する。R-30)。debug ビルドでは時間の検査はせず、診断 0 件だけを見る。
//! CLI で測る場合は `--keep` 相当として環境変数 `SVSIM_PERF_OUT=<path>` に生成したファイルを書き出し、
//! `/usr/bin/time -f %e target/release/svsim parse <path>` を 3 回実行する。

use std::time::{Duration, Instant};

use svsim_driver::frontend::{FrontStage, FrontendConfig, run_frontend};

/// 1 モジュールの行数。
const LINES_PER_MODULE: usize = 100;
/// モジュールの数。
const MODULES: usize = 1000;

/// 10 万行の Verilog を作る。各モジュールに宣言、`always` と `case`、連続代入、インスタンス、
/// マクロの使用を含める (TC31)。モジュール `m<i>` は `m<i-1>` を 1 個インスタンス化する。
fn generate() -> String {
    let mut s = String::new();
    s.push_str("`define W 8\n`define ADD(a, b) ((a) + (b))\n");
    for i in 0..MODULES {
        let mut m = String::new();
        m.push_str(&format!(
            "module m{i}(input clk, input [`W-1:0] a, input [`W-1:0] b, output reg [`W-1:0] q);\n"
        ));
        m.push_str("  wire [`W-1:0] s;\n  reg [1:0] st;\n");
        m.push_str("  assign s = `ADD(a, b);\n");
        if i > 0 {
            m.push_str(&format!(
                "  wire [`W-1:0] q2;\n  m{} u(.clk(clk), .a(a), .b(s), .q(q2));\n",
                i - 1
            ));
        } else {
            m.push_str("  wire [`W-1:0] q2;\n  assign q2 = a;\n");
        }
        m.push_str("  always @(posedge clk) begin\n    case (st)\n");
        let used = m.lines().count();
        // 残りの行を case の項目で埋める (各 1 行)
        let items = LINES_PER_MODULE - used - 4;
        for k in 0..items {
            m.push_str(&format!(
                "      2'd{}: q <= `ADD(q2, {k}) ^ (s & 8'h{:02x});\n",
                k % 4,
                k % 256
            ));
        }
        m.push_str("      default: q <= 0;\n    endcase\n  end\nendmodule\n");
        s.push_str(&m);
    }
    s
}

#[test]
#[ignore]
fn frontend_100k_lines() {
    let src = generate();
    let lines = src.lines().count();
    assert!((100_000..=100_002).contains(&lines), "{lines} lines");
    let dir = tempfile::tempdir().unwrap();
    let f = match std::env::var_os("SVSIM_PERF_OUT") {
        Some(p) => std::path::PathBuf::from(p),
        None => dir.path().join("gen.v"),
    };
    std::fs::write(&f, &src).unwrap();
    let cfg = FrontendConfig {
        files: vec![f],
        ..FrontendConfig::default()
    };
    let mut times: Vec<Duration> = (0..3)
        .map(|_| {
            let t = Instant::now();
            let out = run_frontend(&cfg, FrontStage::Parse);
            let e = t.elapsed();
            assert_eq!(out.diags.len(), 0, "{:?}", out.diags.first());
            e
        })
        .collect();
    eprintln!("S-6: {lines} lines, {MODULES} modules: {times:?}");
    times.sort();
    let median = times[1];
    eprintln!("S-6: median {median:?}");
    if !cfg!(debug_assertions) {
        assert!(median <= Duration::from_secs(3), "median {median:?} > 3 s");
    }
}

#[test]
fn generator_is_deterministic_and_valid() {
    let a = generate();
    assert_eq!(a, generate());
    // 先頭の数モジュールだけパースして診断 0 件 (生成器の誤りを通常のテストで見つける)
    let head: String = a.split_inclusive("endmodule\n").take(3).collect();
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("h.v");
    std::fs::write(&f, head).unwrap();
    let out = run_frontend(
        &FrontendConfig {
            files: vec![f],
            ..FrontendConfig::default()
        },
        FrontStage::Parse,
    );
    assert!(out.diags.is_empty(), "{:?}", out.diags);
}
