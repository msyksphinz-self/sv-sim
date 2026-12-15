//! 頑健性 (B-12。test-plan M1-TC67。plan.md §5.3、§5.4、§7.1、R-7、R-24。M1-T19)。
//!
//! - automatic の再帰: 深さ 9000 は正常 (`f(9000) = 40504500`。cargo test の既定のスレッドの中で
//!   `Simulation::run` を呼んでも落ちない)、上限 (`--max-call-depth`、既定 10000) を超えると `RT0003`・
//!   終了コード 3。数え方は M1-T15b の doc (`svsim-interp` の `func.rs`): 深さ = プロセスの本体を除いた
//!   活性化の数。`f(n)` は `f(n)`〜`f(0)` の n + 1 段なので、上限 L で `f(L-1)` は通り `f(L)` は止まる。
//! - static 関数の再帰 (深さ 100) で落ちない (値は共有の意味論なので見ない)。
//! - `--max-frame-words` を超える確保が `RT0004`・終了コード 3。
//! - `WordOffset` を溢れる巨大な配列の宣言が `EL0401` (panic しない)。
//! - 読み込み前の大きさの検査 (`check_size`): 4 GiB 以上が `DR0002` (4 GiB − 1 まで通る)。
//! - 壊れた入力・巨大な入力 (手で書いたもの、設計集の変異) で `svsim run` が panic しない
//!   (終了コードは 0〜3 のどれか。101 (panic) やシグナルで落ちない)。

mod common;

use std::path::Path;
use std::time::Duration;

use svsim_driver::frontend::{MAX_FILE_SIZE, check_size};

use common::{CwdGuard, compile_args, new_sim, run_svsim, runnable_designs};

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn recursive(n: u64) -> String {
    format!(
        "module top;\n\
         function automatic integer f(input integer n);\n\
           if (n <= 0) f = 0; else f = n + f(n - 1);\n\
         endfunction\n\
         integer r;\n\
         initial begin r = f({n}); $display(\"%0d\", r); end\n\
         endmodule\n"
    )
}

fn run_src(src: &str, extra: &[&str]) -> common::RunOutput {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("t.v"), src).unwrap();
    let mut a = s(&["run", "t.v"]);
    a.extend(s(extra));
    run_svsim(d.path(), &a, Duration::from_secs(120))
}

// TC67: 深さ 9000 は正常 (CLI)、10^4 以上は RT0003・終了コード 3。
#[test]
fn recursion_depth_cli() {
    let o = run_src(&recursive(9000), &[]);
    assert_eq!(o.code, Some(0), "{}", o.stderr);
    assert_eq!(o.stdout_str(), "40504500\n");
    for n in [10_000u64, 20_000, 1_000_000] {
        let o = run_src(&recursive(n), &[]);
        assert_eq!(o.code, Some(3), "f({n}): {}", o.stderr);
        assert!(o.stderr.contains("RT0003"), "f({n}): {}", o.stderr);
    }
}

// TC67 (Q-7): 上限ちょうどまで通り、+1 で止まる。既定 (10000) と小さな上限 (50) で同じ境界。
#[test]
fn recursion_depth_boundary() {
    for (limit, extra) in [(10_000u64, vec![]), (50, vec!["--max-call-depth", "50"])] {
        let o = run_src(&recursive(limit - 1), &extra);
        assert_eq!(
            o.code,
            Some(0),
            "f({}) limit {limit}: {}",
            limit - 1,
            o.stderr
        );
        assert_eq!(o.stdout_str(), format!("{}\n", (limit - 1) * limit / 2));
        let o = run_src(&recursive(limit), &extra);
        assert_eq!(o.code, Some(3), "f({limit}) limit {limit}: {}", o.stderr);
        assert!(o.stderr.contains("RT0003"), "{}", o.stderr);
    }
}

// TC67 / R-7: cargo test の既定のスレッド (2 MiB) で Simulation::run を呼んで深さ 9000 が通る
// (コンパイルは driver が大きなスタックのスレッドで行う)。
#[test]
fn recursion_depth_9000_on_default_test_thread() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("t.v"), recursive(9000)).unwrap();
    let _cwd = CwdGuard::enter(d.path());
    let c = compile_args(&s(&["t.v"]));
    let (mut sim, sink) = new_sim(&c);
    let r = sim.run();
    assert_eq!(r.exit_code, 0, "{r:?}");
    assert_eq!(sink.stdout_string(), "40504500\n");
}

// TC67: static 関数の再帰 (深さ 100) で落ちない。
#[test]
fn static_function_recursion_does_not_crash() {
    let o = run_src(
        "module top;\n\
         function integer s(input integer n);\n\
           if (n <= 0) s = 0; else s = n + s(n - 1);\n\
         endfunction\n\
         initial $display(\"%0d\", s(100));\n\
         endmodule\n",
        &[],
    );
    assert!(matches!(o.code, Some(0 | 3)), "{:?} {}", o.code, o.stderr);
    assert!(!o.panicked());
}

// TC67: --max-frame-words を超える確保は RT0004・終了コード 3。既定の上限なら通る。
#[test]
fn frame_words_limit() {
    let src = "module top;\n\
               function automatic integer g(input integer n);\n\
                 reg [1023:0] pad;\n\
                 begin pad = n; if (n <= 0) g = 0; else g = pad[31:0] + g(n - 1); end\n\
               endfunction\n\
               initial $display(\"%0d\", g(100));\n\
               endmodule\n";
    let o = run_src(src, &["--max-frame-words", "1000"]);
    assert_eq!(o.code, Some(3), "{}", o.stderr);
    assert!(o.stderr.contains("RT0004"), "{}", o.stderr);
    let o = run_src(src, &[]);
    assert_eq!(o.code, Some(0), "{}", o.stderr);
    assert_eq!(o.stdout_str(), "5050\n");
}

// TC67: 配置が WordOffset (2^32 ワード) を溢れる配列は EL0401 (panic しない)。
#[test]
fn huge_array_is_elab_error() {
    let o = run_src(
        "module top;\n  reg [7:0] m [0:2**31];\n  initial $display(\"x\");\nendmodule\n",
        &[],
    );
    assert_eq!(o.code, Some(1), "{}", o.stderr);
    assert!(o.stderr.contains("EL0401"), "{}", o.stderr);
}

// TC67: `reg m [0:2**26]` (1 ビット要素 2^26 + 1 個) は溢れないので実行できる (記録用。debug で
// 約 9 秒・1 GiB を使うので既定では流さない)。
#[test]
#[ignore = "uses about 1 GiB of memory; run with --ignored"]
fn large_bit_array_runs() {
    let o = run_src(
        "module top;\n  reg m [0:2**26];\n  initial begin m[5] = 1; $display(\"%b\", m[5]); end\nendmodule\n",
        &[],
    );
    assert_eq!(o.code, Some(0), "{}", o.stderr);
    assert_eq!(o.stdout_str(), "1\n");
    println!("reg m [0:2**26]: {:.2} s", o.elapsed.as_secs_f64());
}

// TC67 / R-24: 読み込み前の大きさの検査。4 GiB 以上は DR0002、4 GiB − 1 までは通る。
#[test]
fn input_size_check() {
    let p = Path::new("big.v");
    assert_eq!(MAX_FILE_SIZE, 1 << 32);
    assert!(check_size(p, 0).is_ok());
    assert!(check_size(p, MAX_FILE_SIZE - 1).is_ok());
    for n in [MAX_FILE_SIZE, MAX_FILE_SIZE + 1, u64::MAX] {
        let e = check_size(p, n).expect_err("too large");
        assert_eq!(e.code.map(|c| c.0), Some("DR0002"), "{n}");
    }
}

/// 壊れた入力・極端な入力の一覧 (名前、ソース)。
fn broken_inputs() -> Vec<(&'static str, Vec<u8>)> {
    let mut v: Vec<(&'static str, Vec<u8>)> = vec![
        ("empty", b"".to_vec()),
        ("only-module", b"module".to_vec()),
        ("no-endmodule", b"module top; initial $display(1);".to_vec()),
        ("open-begin", b"module top; initial begin $display(1); endmodule\n".to_vec()),
        ("open-comment", b"module top; /* initial $display(1);\n".to_vec()),
        ("open-string", b"module top; initial $display(\"abc);\nendmodule\n".to_vec()),
        ("nul-bytes", b"module top;\0\0 initial $display(1);\0 endmodule\n".to_vec()),
        ("invalid-utf8", b"module top; \xff\xfe initial $display(\"\xc3\x28\"); endmodule\n".to_vec()),
        (
            "huge-literal",
            b"module top; initial $display(\"%0d\", 'd999999999999999999999999999999999999999999999); endmodule\n"
                .to_vec(),
        ),
        ("width-over-max", b"module top; reg [16777216:0] r; initial r = 1; endmodule\n".to_vec()),
        ("negative-repeat", b"module top; initial repeat (-5) $display(1); endmodule\n".to_vec()),
        ("self-macro", b"`define A `A\nmodule top; initial $display(`A); endmodule\n".to_vec()),
        ("self-include", b"`include \"t.v\"\nmodule top; endmodule\n".to_vec()),
        ("zero-delay-loop", b"module top; reg a = 0; always #0 a = ~a; endmodule\n".to_vec()),
        ("comb-loop", b"module top; reg a = 0; always @(a) a = ~a; initial #1 a = 1; endmodule\n".to_vec()),
        ("no-delay-forever", b"module top; integer i = 0; initial forever i = i + 1; endmodule\n".to_vec()),
        ("instance-loop", b"module top; top t(); endmodule\n".to_vec()),
        ("mutual-instance", b"module top; a u(); endmodule\nmodule a; top t(); endmodule\n".to_vec()),
        ("missing-module", b"module top; nosuch u(); endmodule\n".to_vec()),
        ("div-zero-const", b"module top; parameter P = 1 / 0; reg [P:0] r; endmodule\n".to_vec()),
        ("x-range", b"module top; reg [1'bx:0] r; endmodule\n".to_vec()),
        ("x-delay", b"module top; initial begin #(1'bx) $display(\"x\"); end endmodule\n".to_vec()),
        ("huge-delay", b"module top; initial begin #(64'hffff_ffff_ffff_ffff) $display(\"x\"); end endmodule\n".to_vec()),
        ("bad-format", b"module top; initial $display(\"%q %d %\", 1); endmodule\n".to_vec()),
        ("readmem-missing", b"module top; reg [7:0] m[0:3]; initial $readmemh(\"nosuch.hex\", m); endmodule\n".to_vec()),
    ];
    // 極端に長い行 (1 MiB の識別子)
    let mut long = b"module top; reg ".to_vec();
    long.extend(std::iter::repeat_n(b'a', 1 << 20));
    long.extend(b"; endmodule\n");
    v.push(("long-identifier", long));
    // 引数 2000 個の $display
    let mut args = String::from("module top; reg a = 1; initial $display(\"\"");
    for _ in 0..2000 {
        args.push_str(", a");
    }
    args.push_str("); endmodule\n");
    v.push(("many-args", args.into_bytes()));
    // always が 20000 個 (巨大な入力)
    let mut many = String::from("module top; reg clk = 0; reg [7:0] r [0:19999];\n");
    for i in 0..20_000 {
        many.push_str(&format!("always @(posedge clk) r[{i}] <= r[{i}] + 1;\n"));
    }
    many.push_str(
        "initial begin #1 clk = 1; #1 $display(\"%0d\", r[19999]); $finish; end\nendmodule\n",
    );
    v.push(("many-always", many.into_bytes()));
    v
}

// B-12 (壊れた入力・巨大な入力): どれも panic せず、終了コード 0〜3 で終わる。
#[test]
fn broken_and_extreme_inputs_do_not_panic() {
    let mut bad = Vec::new();
    let mut table = Vec::new();
    for (name, src) in broken_inputs() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("t.v"), &src).unwrap();
        let o = run_svsim(
            d.path(),
            &s(&["run", "t.v", "--fuel", "5000000", "--max-delta", "100000"]),
            Duration::from_secs(120),
        );
        table.push(format!(
            "{name}: exit={:?} {:.2}s {}",
            o.code,
            o.elapsed.as_secs_f64(),
            o.stderr.lines().next().unwrap_or("")
        ));
        if o.panicked() || o.timed_out || !matches!(o.code, Some(0..=3)) {
            bad.push(format!(
                "{name}: exit={:?} timed_out={} {}",
                o.code,
                o.timed_out,
                o.stderr_head(10)
            ));
        }
    }
    println!("{}", table.join("\n"));
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// 決定的な乱数 (xorshift64*)。
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

const TOKENS: &[&str] = &[
    "begin",
    "end",
    "fork",
    "join",
    "(",
    ")",
    "[",
    "]",
    "#",
    "@",
    ";",
    "=",
    "<=",
    "'bx",
    "1'bz",
    "always",
    "initial",
    "forever",
    "wait",
    "->",
    "?",
    ":",
    "{",
    "}",
    "module",
    "endmodule",
    "function",
    "task",
    "`define",
    "`ifdef",
    "$display(",
    "\"",
    "/*",
    "*/",
];

/// 1 つの変異 (行の削除・複製・入れ替え、バイト範囲の削除、トークンの挿入、途中での切断)。
fn mutate(src: &str, rng: &mut Rng) -> String {
    let mut lines: Vec<String> = src.lines().map(str::to_owned).collect();
    if lines.is_empty() {
        return String::new();
    }
    match rng.below(6) {
        0 => {
            let i = rng.below(lines.len());
            lines.remove(i);
        }
        1 => {
            let i = rng.below(lines.len());
            let l = lines[i].clone();
            lines.insert(i, l);
        }
        2 => {
            let (i, j) = (rng.below(lines.len()), rng.below(lines.len()));
            lines.swap(i, j);
        }
        3 => {
            let i = rng.below(lines.len());
            let l = &mut lines[i];
            if !l.is_empty() {
                let a = rng.below(l.len());
                let b = (a + 1 + rng.below(8)).min(l.len());
                if l.is_char_boundary(a) && l.is_char_boundary(b) {
                    l.replace_range(a..b, "");
                }
            }
        }
        4 => {
            let i = rng.below(lines.len());
            let t = TOKENS[rng.below(TOKENS.len())];
            let l = &mut lines[i];
            let at = rng.below(l.len() + 1);
            if l.is_char_boundary(at) {
                l.insert_str(at, &format!(" {t} "));
            }
        }
        _ => {
            let keep = rng.below(lines.len());
            lines.truncate(keep);
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

// B-12 / S-5 の実行版: 設計集のソースを変異させた入力 (決定的な乱数、設計ごとに 6 個) を `svsim run` で
// 実行して panic しない。燃料とデルタの上限で必ず止まる。
#[test]
fn mutated_designs_do_not_panic() {
    let designs = runnable_designs();
    let mut cases = Vec::new();
    for (k, d) in designs.iter().enumerate() {
        for m in 0..6u64 {
            cases.push((d.clone(), 0x9e37_79b9_7f4a_7c15 ^ ((k as u64) << 8 | m)));
        }
    }
    let results = common::par_map(&cases, |(d, seed)| {
        let work = tempfile::tempdir().unwrap();
        common::copy_tree(&d.dir, work.path()).unwrap();
        let mut rng = Rng(*seed | 1);
        // 変異は設計のファイルのうち 1 つに 1〜3 回
        let f = &d.files[rng.below(d.files.len())];
        let p = work.path().join(f);
        let mut src = std::fs::read_to_string(&p).unwrap();
        for _ in 0..1 + rng.below(3) {
            src = mutate(&src, &mut rng);
        }
        std::fs::write(&p, &src).unwrap();
        let mut args = common::design_args(d, &[]);
        args.extend(s(&["--fuel", "5000000", "--max-delta", "100000"]));
        let o = run_svsim(work.path(), &args, Duration::from_secs(120));
        let ok = !o.panicked() && !o.timed_out && matches!(o.code, Some(0..=3));
        (d.name.clone(), *seed, o.code, ok, o.stderr_head(10))
    });
    let mut by_code = std::collections::BTreeMap::new();
    let mut bad = Vec::new();
    for (name, seed, code, ok, err) in &results {
        *by_code.entry(*code).or_insert(0) += 1;
        if !ok {
            bad.push(format!("{name} seed={seed:#x}: exit={code:?}\n{err}"));
        }
    }
    println!(
        "mutated inputs: {} runs, exit codes {by_code:?}",
        results.len()
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
