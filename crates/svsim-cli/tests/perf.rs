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
//! - `chains_on_one_vector_are_linear`、`one_bit_changes_do_not_scale_with_the_vector`: M2-TC79 の 3・4 (M2-T11c)。
//!   起動とコンパイルの時間は、変化 0 回の実行との差で除く。比だけを調べる。
//! - `assign_chain_on_one_vector_is_linear`、`one_bit_changes_wake_only_the_assigns_that_read_it`: 上の 2 つと同じ形を
//!   連続代入で (M2-T11d)。
//! - `delayed_nets_cost_only_the_changed_bits`: 遅延・減衰のあるベクタを 1 ビットずつのドライバで駆動する形 (M2-T11e)。
//! - `perf2_*`: M2-TC53 (PERF-2。ネットの解決)、`perf3_1_*`: M2-TC11 (PERF-3 (1)。解く範囲が書いたビットに
//!   限られること)。どちらも 100 万回の変化で、上限は 5 秒か 10 秒 (3 回の中央値)。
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

/// `body` (`{k}` を変化の回数に置き換える) を `k` 回と 0 回の変化で流し、変化 1 回の時間を返す。1 行目の出力は
/// `want(回数)` と同じこと。値は 3 回の中央値の差。
fn time_per_change(body: &str, k: u32, want: impl Fn(u32) -> String) -> f64 {
    let d = tempfile::tempdir().unwrap();
    let args = vec!["run".to_string(), "t.v".into()];
    let run = |k: u32| {
        std::fs::write(d.path().join("t.v"), body.replace("{k}", &k.to_string())).unwrap();
        let mut times = Vec::new();
        for _ in 0..3 {
            let o = run_svsim(d.path(), &args, Duration::from_secs(600));
            assert_eq!(o.code, Some(0), "{}", o.stderr);
            assert_eq!(
                o.stdout_str().lines().next().map(str::to_owned),
                Some(want(k))
            );
            times.push(o.elapsed);
        }
        median(times).as_secs_f64()
    };
    ((run(k) - run(0)) / f64::from(k)).max(1e-9)
}

/// `form(n)` の変化 1 回の時間を N = 3,072 と 12,288 で測り、比が `limit` 以内か (release だけ) を調べる。
fn check_ratio(
    name: &str,
    k: u32,
    limit: f64,
    want: impl Fn(u32) -> String,
    form: impl Fn(u32) -> String,
) {
    let [a, b] = [3072, 12_288].map(|n| time_per_change(&form(n), k, &want));
    println!(
        "{name:<16} {:9.2} us -> {:9.2} us per change (x{:.2}, limit {limit})",
        a * 1e6,
        b * 1e6,
        b / a
    );
    if !cfg!(debug_assertions) {
        assert!(b / a <= limit, "{name}: ratio {:.2} > {limit}", b / a);
    }
}

fn lines(n: u32, f: impl Fn(u32) -> String) -> String {
    (0..n).map(f).collect()
}

// M2-TC79 の 3 (M2-T11c): ベクタ 1 本の上の鎖は、段数を 4 倍にして時間が 8 倍以内 (比例なら 4、二次なら 16)。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn chains_on_one_vector_are_linear() {
    let top = |n: u32, decl: &str, items: String| {
        format!(
            "module top; reg a; integer i; {decl} wire [{n}:0] v; assign v[0] = a;\n{items}\
             initial begin a = 0; #1; for (i = 0; i < {{k}}; i = i + 1) begin a = ~a; #1; end\n\
             $display(\"%b\", v[{n}]); $finish; end\nendmodule\n"
        )
    };
    // 段数は偶数なので、最後のビットは入力と同じ。
    let want = |k: u32| (k % 2).to_string();
    check_ratio("not chain", 25, 8.0, want, |n| {
        top(
            n,
            "",
            lines(n, |i| format!("not (v[{}], v[{i}]);\n", i + 1)),
        )
    });
    check_ratio("inverter chain", 25, 8.0, want, |n| {
        let stage = |i| {
            format!(
                "tranif0 (vdd, v[{0}], v[{i}]); tranif1 (gnd, v[{0}], v[{i}]);\n",
                i + 1
            )
        };
        top(n, "supply1 vdd; supply0 gnd;", lines(n, stage))
    });
}

// M2-TC79 の 4 (M2-T11c): ベクタの全ビットに独立な読み手があっても、1 ビットの変化の時間は大きさに依らない
// (4 倍にして 2 倍以内)。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn one_bit_changes_do_not_scale_with_the_vector() {
    // ビット 100 だけを `k` (偶数) 回変え、最後に 1 にして、出力の 100 ビット目と 101 ビット目を見る。
    let top = |n: u32, decl: String, items: String, y: &str| {
        format!(
            "module top; reg [{0}:0] c; reg d; integer i; {decl}\n{items}\
             initial begin c = 0; d = 1; #1;\n\
             for (i = 0; i < {{k}}; i = i + 1) begin c[100] = ~c[100]; #1; end\n\
             c[100] = 1; #1; $display(\"%b%b\", {y}); $finish; end\nendmodule\n",
            n - 1
        )
    };
    let k = 200_000;
    let z = |_: u32| "1z".to_owned();
    let y = |n: u32| format!("wire [{}:0] y;", n - 1);
    let bits = "y[100], y[101]";
    check_ratio(
        "not",
        k,
        2.0,
        |_| "01".to_owned(),
        |n| {
            top(
                n,
                y(n),
                lines(n, |i| format!("not (y[{i}], c[{i}]);\n")),
                bits,
            )
        },
    );
    check_ratio("nmos", k, 2.0, z, |n| {
        top(
            n,
            y(n),
            lines(n, |i| format!("nmos (y[{i}], d, c[{i}]);\n")),
            bits,
        )
    });
    check_ratio("tranif1 vector", k, 2.0, z, |n| {
        let decl = format!(
            "{} wire [{1}:0] a; assign a = {{{n}{{1'b1}}}};",
            y(n),
            n - 1
        );
        top(
            n,
            decl,
            lines(n, |i| format!("tranif1 (a[{i}], y[{i}], c[{i}]);\n")),
            bits,
        )
    });
    check_ratio("tranif1 scalars", k, 2.0, z, |n| {
        let one =
            |i| format!("wire a{i}, b{i}; assign a{i} = 1'b1; tranif1 (a{i}, b{i}, c[{i}]);\n");
        top(n, String::new(), lines(n, one), "b100, b101")
    });
    // 1 ビットおきに `force` (100 ビット目は偶数なので上書き中 = 0)。
    check_ratio(
        "nmos + force",
        k,
        2.0,
        |_| "0z".to_owned(),
        |n| {
            let gates = lines(n, |i| format!("nmos (y[{i}], d, c[{i}]);\n"));
            let force = lines(n / 2, |i| format!("force y[{}] = 1'b0;\n", 2 * i));
            let decl = format!("trireg [{}:0] y;", n - 1);
            // trireg の駆動されないビットは x。`force` しないビットは z でなく x になる。
            let items = format!("{gates}initial begin\n{force}end\n");
            top(n, decl, items, "y[100], y[101] === 1'bx ? 1'bz : 1'b0")
        },
    );
}

// M2-T11e: 遅延・減衰のあるネット (ビットごとの単位に分けない) を N 個の 1 ビットのドライバで駆動し、全ビットを 1 度に
// 変える。N を 4 倍にして 8 倍以内 (比例なら 4、二次なら 16)。最後の 2 つは鎖で、変化は 1 刻みに 1 ビット。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn delayed_nets_cost_only_the_changed_bits() {
    let top = |n: u32, net: &str, drivers: String| {
        format!(
            "module top; reg [{0}:0] a; integer i; {net} y;\n{drivers}\
             initial begin a = 0; #{n}; for (i = 0; i < {{k}}; i = i + 1) begin a = ~a; #{n}; end\n\
             a = 0; #{n} $display(\"%b\", y[{0}]); $finish; end\nendmodule\n",
            n - 1
        )
    };
    let is = |v: &'static str| move |_: u32| v.to_owned();
    let vector = |n: u32, kind: &str, d: &str| format!("{kind} [{}:0] {d}", n - 1);
    check_ratio("strength gates", 20, 8.0, is("1"), |n| {
        let g = |i| format!("not (weak0, pull1) (y[{i}], a[{i}]);\n");
        top(n, &vector(n, "wire", "#1"), lines(n, g))
    });
    check_ratio("4-value gates", 20, 8.0, is("1"), |n| {
        let g = |i| format!("not (y[{i}], a[{i}]);\n");
        top(n, &vector(n, "wire", "#1"), lines(n, g))
    });
    check_ratio("trireg decay", 20, 8.0, is("x"), |n| {
        let g = |i| format!("bufif1 (y[{i}], 1'b1, a[{i}]);\n");
        top(n, &vector(n, "trireg", "#(1, 1, 50)"), lines(n, g))
    });
    for (name, strength) in [("strength chain", "(weak0, pull1) "), ("4-value chain", "")] {
        // 段数は奇数なので、最後のビットは入力の反転。
        check_ratio(name, 20, 8.0, is("1"), |n| {
            let g = |i| match i {
                0 => format!("not {strength}(y[0], a[0]);\n"),
                i if i < n - 1 => format!("not {strength}(y[{i}], y[{}]);\n", i - 1),
                i => format!("buf {strength}(y[{i}], y[{}]);\n", i - 1),
            };
            top(n, &vector(n, "wire", "#1"), lines(n, g))
        });
    }
}

// M2-T11d (M2-TC79 の形を連続代入で): ベクタ 1 本の上の `assign` の鎖は、段数を 4 倍にして時間が 8 倍以内
// (比例なら 4、二次なら 16)。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn assign_chain_on_one_vector_is_linear() {
    check_ratio(
        "assign chain",
        25,
        8.0,
        |k| (k % 2).to_string(),
        |n| {
            let stages = lines(n, |i| format!("assign v[{}] = ~v[{i}];\n", i + 1));
            format!(
                "module top; reg a; integer i; wire [{n}:0] v; assign v[0] = a;\n{stages}\
                 initial begin a = 0; #1; for (i = 0; i < {{k}}; i = i + 1) begin a = ~a; #1; end\n\
                 $display(\"%b\", v[{n}]); $finish; end\nendmodule\n"
            )
        },
    );
}

// M2-T11d: 独立な連続代入が N 個あるとき、1 ビット (1 要素) の変化の時間は大きさに依らない (4 倍にして 2 倍以内)。
// `mixed` は 64 個に 1 個が 2,001 ビットを読む形 (広い範囲と狭い範囲が混ざる。広い範囲の読み手は約 31 個で一定)。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn one_bit_changes_wake_only_the_assigns_that_read_it() {
    let top = |n: u32, items: String| {
        format!(
            "module top; reg [{0}:0] c; reg [7:0] m [0:{0}]; integer i; wire [{0}:0] y;\n{items}\
             initial begin c = 0; #1;\n\
             for (i = 0; i < {{k}}; i = i + 1) begin c[2500] = ~c[2500]; m[2500] = i; #1; end\n\
             c[2500] = 1; m[2500] = 1; #1; $display(\"%b\", y[2500]); $finish; end\nendmodule\n",
            n - 1
        )
    };
    let bit = |i| format!("assign y[{i}] = ~c[{i}];\n");
    let zero = |_: u32| "0".to_owned();
    check_ratio("assign bits", 200_000, 2.0, zero, |n| top(n, lines(n, bit)));
    check_ratio("assign elements", 200_000, 2.0, zero, |n| {
        top(n, lines(n, |i| format!("assign y[{i}] = m[{i}][1];\n")))
    });
    check_ratio("assign mixed", 20_000, 2.0, zero, |n| {
        let wide = |i: u32| format!("assign y[{i}] = ^c[{}:{i}];\n", (i + 2000).min(n - 1));
        top(n, lines(n, |i| if i % 64 == 0 { wide(i) } else { bit(i) }))
    });
}

/// `src` を 3 回流し、1 行目が `want` であることと、中央値が `limit` 秒以内 (release だけ) であることを調べる。
fn check_limit(name: &str, src: &str, want: &str, limit: f64) {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("t.v"), src).unwrap();
    let args = vec!["run".to_string(), "t.v".into()];
    let mut times = Vec::new();
    for _ in 0..3 {
        let o = run_svsim(d.path(), &args, Duration::from_secs(600));
        assert_eq!(o.code, Some(0), "{}", o.stderr);
        assert_eq!(o.stdout_str().lines().next(), Some(want), "{name}");
        times.push(o.elapsed);
    }
    let m = median(times.clone()).as_secs_f64();
    println!("{name}: runs {times:.3?}, median {m:.3} s (limit {limit} s)");
    if !cfg!(debug_assertions) {
        assert!(m <= limit, "{name}: median {m:.3} s > {limit} s");
    }
}

// M2-TC53 の (1) (PERF-2): 32 ビットのバスに 8 個のトライステート。値の変わる書き込みは 100 万回以上。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn perf2_tristate_bus() {
    let drivers = lines(8, |k| format!("assign bus = oe[{k}] ? d[{k}] : 32'bz;\n"));
    let src = format!(
        "module top; wire [31:0] bus; reg [7:0] oe; reg [31:0] d [0:7]; integer i;\n{drivers}\
         initial begin\n\
         for (i = 0; i < 8; i = i + 1) d[i] = i * 32'h01010101;\n\
         for (i = 0; i < 1000000; i = i + 1) begin oe = 8'b1 << (i % 8); #1; end\n\
         $display(\"%h\", bus); $finish; end\nendmodule\n"
    );
    // i = 999999 → oe = 1 << 7。
    check_limit("perf2 tristate bus", &src, "07070707", 5.0);
}

// M2-TC53 の (2) (PERF-2): pullup とオープンドレイン 4 個 (強度の解決)。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn perf2_open_drain() {
    let drivers = lines(4, |k| format!("assign (strong0, highz1) sda = q[{k}];\n"));
    let src = format!(
        "module top; wire sda; reg [3:0] q; integer i, lo; pullup (sda);\n{drivers}\
         initial begin q = 4'hf; lo = 0; #1;\n\
         for (i = 0; i < 1000000; i = i + 1) begin\n\
           q[i % 4] = ~q[i % 4]; #1; if (sda === 1'b0) lo = lo + 1; end\n\
         $display(\"%b %v %h %0d\", sda, sda, q, lo); $finish; end\nendmodule\n"
    );
    // q は f, e, c, 8, 0, 1, 3, 7 を 125,000 周する。全部 1 (f) は 8 回に 1 回だけ。
    check_limit("perf2 open drain", &src, "1 Pu1 f 875000", 10.0);
}

// M2-TC11 (PERF-3 (1)): 2 ドライバのビットは n[1023] だけ。他のビットの書き込みでベクタ全体を解かない。
#[test]
#[ignore = "performance measurement; run with --release -- --ignored"]
fn perf3_1_only_written_bits_are_resolved() {
    for (name, drivers) in [
        (
            "perf3_1 part driver",
            "assign n[1022:0] = src[1022:0]; assign n[1023] = a; assign n[1023] = b;",
        ),
        (
            "perf3_1 whole driver",
            "assign n = src; assign n[1023] = a;",
        ),
    ] {
        let src = format!(
            "module top; reg [1023:0] src; reg a, b; wire [1023:0] n; integer i;\n{drivers}\n\
             initial begin a = 0; b = 0; src = 0;\n\
             for (i = 0; i < 1000000; i = i + 1) begin src[i % 1023] = ~src[i % 1023]; #1; end\n\
             $display(\"%b\", n[1023]); $finish; end\nendmodule\n"
        );
        check_limit(name, &src, "0", 5.0);
    }
}
