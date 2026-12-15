//! 実行の性能 (B-11。test-plan M1-TC66。plan.md §2.6、R-12。M1-T19)。
//!
//! ## 測り方
//! ```sh
//! cargo test -p svsim-cli --release --test perf -- --ignored --nocapture
//! ```
//! - `--release` で、cargo が作る release の `svsim` を使う (debug のときは上限を検査せず、値を表示だけする)。
//! - 1 回の値は `svsim run` のプロセスの起動から終了までの壁時計の時間 (コンパイル + 実行。
//!   出力は一時ファイルに受ける)。3 回流して中央値を取る。
//! - `counter_1m`: 32 ビットのカウンタ、`always #5 clk = ~clk;`、`always @(posedge clk) cnt <= cnt + 1;`、
//!   100 万サイクルで `$display` して `$finish` (TC66)。上限は 10 秒 (B-11)。
//! - `design_set`: 設計集の全設計を fifo で 1 回ずつ流した時間 (記録用。上限なし)。
//!
//! 他の重い処理と同時に流すと値が揺れるので、測るときは単独で流す。

mod common;

use std::time::Duration;

use common::{run_design, run_svsim, runnable_designs};

const COUNTER: &str = "`timescale 1ns/1ns\n\
module top;\n\
  reg clk = 0;\n\
  reg [31:0] cnt = 0;\n\
  always #5 clk = ~clk;\n\
  always @(posedge clk) cnt <= cnt + 1;\n\
  initial begin\n\
    #10_000_000;\n\
    $display(\"%0d\", cnt);\n\
    $finish;\n\
  end\n\
endmodule\n";

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

// TC66 (B-11): 100 万サイクルのカウンタが release で 10 秒以内 (3 回の中央値)。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn counter_1m_cycles() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("counter.v"), COUNTER).unwrap();
    let args = vec!["run".to_string(), "counter.v".into()];
    let mut times = Vec::new();
    for _ in 0..3 {
        let o = run_svsim(d.path(), &args, Duration::from_secs(600));
        assert_eq!(o.code, Some(0), "{}", o.stderr);
        // 時刻 10_000_000 の NBA より前に表示するので、posedge は 5, 15, ..., 9_999_995 の 100 万回
        assert_eq!(o.stdout_str().lines().next(), Some("1000000"));
        times.push(o.elapsed);
    }
    let m = median(times.clone());
    println!(
        "counter_1m: runs {:?}, median {:.3} s ({} build)",
        times
            .iter()
            .map(|t| format!("{:.3}", t.as_secs_f64()))
            .collect::<Vec<_>>(),
        m.as_secs_f64(),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    if !cfg!(debug_assertions) {
        assert!(
            m < Duration::from_secs(10),
            "median {m:?} exceeds 10 s (B-11)"
        );
    }
}

// 記録用: 設計集の全設計の実行時間 (fifo、1 回ずつ)。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn design_set_times() {
    let mut total = Duration::ZERO;
    let mut lines = Vec::new();
    for d in runnable_designs() {
        let (_w, o) = run_design(&d, &[]);
        total += o.elapsed;
        lines.push(format!("{:<26} {:.3} s", d.name, o.elapsed.as_secs_f64()));
    }
    println!(
        "{}\ndesign_set total {:.3} s",
        lines.join("\n"),
        total.as_secs_f64()
    );
}
