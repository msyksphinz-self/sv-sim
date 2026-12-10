//! `svsim` コマンドのオプションと終了コード (B-8、test-plan M1-TC62/TC63、plan.md §7.1、§7.2。M1-T18)。
//!
//! 実際の実行ファイルを起動して確かめる。実行の結果 (`$display` の出力、plusargs の値、実行時エラー)
//! に依るものは、本体側の MIR 生成 (M1-T14c) が入るまで `#[ignore]` にしてある (統合後に外す)。

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn svsim(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_svsim"))
        .current_dir(cwd)
        .env_remove("SVSIM_T18_UNDEFINED")
        .args(args)
        .output()
        .expect("run svsim")
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    p
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

const TWO: &str = "module top; sub u1(); endmodule\n";

// TC62: -f (中で -f の入れ子)、-y +libext+、-top で elab が通る
#[test]
fn filelist_library_and_top() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "src/top.v", TWO);
    write(p, "lib/sub.sv", "module sub; endmodule\n");
    write(p, "lists/a.f", "// comment\n-f lists/b.f\n");
    write(
        p,
        "lists/b.f",
        "src/top.v /* block\n comment */ -y lib +libext+.v+.sv\n",
    );
    let o = svsim(p, &["elab", "-f", "lists/a.f", "--dump-hier"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert_eq!(out(&o), "top (top)\n  top.u1 (sub)\n");
    // -F: filelist のディレクトリが基準
    write(p, "lists/c.F", "../src/top.v -y ../lib +libext+.sv\n");
    let o = svsim(p, &["elab", "-F", "lists/c.F", "--dump-hier"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    // -top で選ぶ / 無い名前は EL0004 (終了コード 1)
    write(p, "two.v", "module a; endmodule\nmodule t; endmodule\n");
    let o = svsim(p, &["elab", "two.v", "-top", "t", "--dump-hier"]);
    assert_eq!(out(&o), "t (t)\n");
    let o = svsim(p, &["elab", "two.v", "--top", "nosuch"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("EL0004"), "{}", err(&o));
}

// TC62 / TC63: 終了コード 2 (未知のオプション、ファイルが無い、不正な値) と 1 (未定義の環境変数)
#[test]
fn usage_errors_and_exit_codes() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "a.v", "module top; endmodule\n");
    for args in [
        &["run", "a.v", "--bogus"][..],
        &["run", "missing.v"],
        &["elab", "missing.v"],
        &["mir"],
        &["run", "a.v", "--sched-order", "bogus"],
        &["run", "a.v", "--sched-order=shuffle:"],
        &["run", "a.v", "--sched-order=shuffle:abc"],
        &["run", "a.v", "-timescale=3ns/1ps"],
        &["run", "a.v", "-timescale=1ps/1ns"],
        &["run", "a.v", "--max-delta", "-1"],
        &["run", "a.v", "-v", "nolib.v"],
    ] {
        let o = svsim(p, args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", err(&o));
    }
    for args in [
        &["run", "a.v", "--sched-order", "reverse"][..],
        &["run", "a.v", "--sched-order=reverse"],
        &["run", "a.v", "--sched-order=shuffle:42"],
        &["run", "a.v", "-timescale=1ns/1ps"],
        &[
            "run",
            "a.v",
            "--max-delta",
            "5",
            "--max-call-depth",
            "3",
            "--fuel",
            "1000",
        ],
        &["run", "a.v", "--lint", "+foo", "+bar=5"],
        &["run", "a.v", "-full64", "-debug_access+all", "-kdb", "-lca"],
        &["run", "a.v", "-y", "nodir"],
    ] {
        let o = svsim(p, args);
        assert_eq!(o.status.code(), Some(0), "{args:?}: {}", err(&o));
    }
    // 意味の無い VCS のオプションは警告 (DR0005) して続ける
    let o = svsim(p, &["run", "a.v", "-full64"]);
    assert!(err(&o).contains("DR0005"), "{}", err(&o));
    // filelist の未定義の環境変数は DR0003、終了コード 1 (Q-8)
    write(p, "env.f", "a.v ${SVSIM_T18_UNDEFINED}/x.v\n");
    let o = svsim(p, &["run", "-f", "env.f"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(err(&o).contains("DR0003"), "{}", err(&o));
    // コンパイルエラーは 1
    write(p, "bad.v", "module top; nosuch u(); endmodule\n");
    for c in ["run", "elab", "mir"] {
        let o = svsim(p, &[c, "bad.v"]);
        assert_eq!(o.status.code(), Some(1), "{c}: {}", err(&o));
    }
    write(p, "sy.v", "module top; wire endmodule\n");
    assert_eq!(svsim(p, &["run", "sy.v"]).status.code(), Some(1));
    // UN (未対応の機能) も 1
    write(p, "un.v", "module top; wand w; endmodule\n");
    let o = svsim(p, &["run", "un.v"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(err(&o).contains("UN"), "{}", err(&o));
}

// TC62: -l はコンパイルの診断 (とシミュレーションの出力) をログファイルにも書く
#[test]
fn log_file() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "a.v", "module top; endmodule\n");
    let o = svsim(p, &["run", "a.v", "-full64", "-l", "run.log"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let log = std::fs::read_to_string(p.join("run.log")).unwrap();
    assert!(log.contains("DR0005"), "{log}");
    let o = svsim(p, &["elab", "a.v", "--dump-hier", "-l", "elab.log"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        std::fs::read_to_string(p.join("elab.log")).unwrap(),
        "top (top)\n"
    );
    // 書けないログファイルは 2
    let o = svsim(p, &["run", "a.v", "-l", "/nonexistent/dir/x.log"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
}

// TC62: --vcd は $dumpvars の無い設計でも全信号の VCD
#[test]
fn vcd_without_dumpvars() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "a.v",
        "module top; reg [7:0] r; sub u(); endmodule\nmodule sub; wire w; endmodule\n",
    );
    let o = svsim(p, &["run", "a.v", "--vcd", "w.vcd"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let v = std::fs::read_to_string(p.join("w.vcd")).unwrap();
    assert!(v.contains("$scope module top $end"), "{v}");
    assert!(v.contains("$scope module u $end"), "{v}");
    assert!(v.contains("r [7:0]"), "{v}");
    assert!(v.contains("$enddefinitions"), "{v}");
}

// TC62: -sverilog で .v も 1800 のキーワード (`logic` は M1 では UN なので、キーワードとして読まれたことを
// UN で確かめる。`-sverilog` 無しなら `logic` は識別子で、未定義のモジュール名として EL0001)
#[test]
fn sverilog_option() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "a.v", "module top; logic x(); endmodule\n");
    let o = svsim(p, &["elab", "a.v"]);
    assert!(err(&o).contains("EL0001"), "{}", err(&o));
    let o = svsim(p, &["elab", "a.v", "-sverilog"]);
    assert!(err(&o).contains("UN"), "{}", err(&o));
}

// ---- M1-T14c (本体側の MIR 生成) の統合後に外すテスト ----

const PLUSARGS: &str = r#"
module top;
  integer v; reg [31:0] h; reg [8*8:1] s;
  initial begin
    v = 7; h = 0; s = 0;
    $display("foo=%0d baz=%0d", $test$plusargs("foo"), $test$plusargs("baz"));
    $display("bar=%0d v=%0d", $value$plusargs("bar=%d", v), v);
    $display("nope=%0d v=%0d", $value$plusargs("nope=%d", v), v);
    $display("hx=%0d h=%h", $value$plusargs("hx=%h", h), h);
    $display("str=%0d s=%0s", $value$plusargs("str=%s", s), s);
    $finish(2);
  end
endmodule
"#;

// TC62: plusargs (§21.6)。$finish(2) でも終了コード 0 (TC63)
#[test]
#[ignore = "needs M1-T14c (process bodies)"]
fn plusargs_values() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "a.v", PLUSARGS);
    let o = svsim(p, &["run", "a.v", "+foo", "+bar=5", "+hx=ff", "+str=hello"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert_eq!(
        out(&o).lines().take(5).collect::<Vec<_>>(),
        [
            "foo=1 baz=0",
            "bar=1 v=5",
            "nope=0 v=5",
            "hx=1 h=000000ff",
            "str=1 s=hello"
        ]
    );
}

// TC63: 実行時エラーは 3 (デルタの上限、燃料)、$stop は 0
#[test]
#[ignore = "needs M1-T14c (process bodies)"]
fn runtime_exit_codes() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "osc.v",
        "module top; reg a; initial a = 0; always @(a) a <= ~a; endmodule\n",
    );
    let o = svsim(p, &["run", "osc.v", "--max-delta", "100"]);
    assert_eq!(o.status.code(), Some(3), "{}", err(&o));
    assert!(err(&o).contains("RT0002"), "{}", err(&o));
    write(
        p,
        "loop.v",
        "module top; reg c; initial forever #1 c = ~c; endmodule\n",
    );
    let o = svsim(p, &["run", "loop.v", "--fuel", "10000"]);
    assert_eq!(o.status.code(), Some(3), "{}", err(&o));
    write(p, "stop.v", "module top; initial $stop; endmodule\n");
    assert_eq!(svsim(p, &["run", "stop.v"]).status.code(), Some(0));
    write(
        p,
        "fin.v",
        "module top; initial begin $display(\"hi\"); $finish; end endmodule\n",
    );
    let o = svsim(p, &["run", "fin.v", "-l", "fin.log"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).starts_with("hi\n"), "{}", out(&o));
    assert!(
        std::fs::read_to_string(p.join("fin.log"))
            .unwrap()
            .contains("hi\n")
    );
}
