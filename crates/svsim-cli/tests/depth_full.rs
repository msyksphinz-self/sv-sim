//! S-7 の全段 (test-plan M1-TC33 の M1b の部分、plan.md §13.3 T18、N-5): `max_expr_depth` (2048)
//! ちょうどの式が `svsim elab`/`svsim mir` の CLI で診断なしで通る (debug ビルドでも)。+1 は `SY0004` で
//! 終了コード 1。10 万項でもプロセスが落ちない。
//! (driver の API での全段の確認は svsim-driver の `tests/depth.rs` の `full_pipeline_at_limit`。)

use std::path::Path;
use std::process::{Command, Output};

const MAX: usize = 2048;

fn svsim(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_svsim"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("run svsim")
}

fn chain(n: usize) -> String {
    let mut s = String::from("a");
    for _ in 1..n {
        s.push_str(" + a");
    }
    s
}

fn module(expr: &str) -> String {
    format!(
        "module m; reg [31:0] a; wire [31:0] w; assign w = {expr};\n\
         initial begin a = 1; #1 $display(\"%0d\", w); $finish; end\nendmodule\n"
    )
}

#[test]
fn limit_expression_through_elab_and_mir() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    std::fs::write(p.join("ok.v"), module(&chain(MAX))).unwrap();
    std::fs::write(p.join("over.v"), module(&chain(MAX + 1))).unwrap();
    std::fs::write(p.join("huge.v"), module(&chain(100_000))).unwrap();
    for c in ["elab", "mir", "run"] {
        let o = svsim(p, &[c, "ok.v"]);
        let e = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(0), "{c}: {e}");
        assert!(e.is_empty(), "{c}: {e}");
        for bad in ["over.v", "huge.v"] {
            let o = svsim(p, &[c, bad]);
            let e = String::from_utf8_lossy(&o.stderr);
            assert_eq!(o.status.code(), Some(1), "{c} {bad}: {e}");
            assert!(e.contains("SY0004"), "{c} {bad}: {e}");
        }
    }
}

// TC33 の表の 5 行目: 上限ちょうどの式を実行すると 2048 (a = 1 の 2048 項)
#[test]
#[ignore = "needs M1-T14c (process bodies)"]
fn limit_expression_runs() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("ok.v"), module(&chain(MAX))).unwrap();
    let o = svsim(d.path(), &["run", "ok.v"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).lines().next(),
        Some("2048")
    );
}
