//! `svsim` コマンドのオプションと終了コード (B-8、test-plan M1-TC62/TC63、plan.md §7.1、§7.2。M1-T18)。
//!
//! 実際の実行ファイルを起動して確かめる (実行の結果に依るものも含む。本体側の MIR 生成 M1-T14c は統合済み)。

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
    write(p, "un.v", "module top; string s; endmodule\n");
    let o = svsim(p, &["run", "un.v"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(err(&o).contains("UN"), "{}", err(&o));
}

// M2-TC57 (§11.11、§28.16.1 推定、M2 plan.md §4.11、V-107): min:typ:max の選択。手続き・ゲート・ネット・連続代入の
// 遅延に効く。両方書いたら最後のもの (M2-T16a の決定)。
#[test]
fn delay_selection() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "t.v",
        "module top; reg a, b; wire y, c; wire #(1:2:3) nd; assign nd = a; assign #(2:4:6) c = a;\n\
           and #(1:2:3, 4:5:6) g(y, a, b);\n\
           initial #(1:2:3) $display(\"proc %0t\", $time);\n\
           initial begin a = 0; b = 1; #10 $monitor(\"%0t %b%b%b\", $time, y, nd, c); a = 1;\n\
             #10 a = 0; #10 $finish; end endmodule\n",
    );
    let run = |opts: &[&str]| {
        let mut args = vec!["run", "t.v"];
        args.extend(opts);
        let o = svsim(p, &args);
        assert_eq!(o.status.code(), Some(0), "{opts:?}: {}", err(&o));
        let s = out(&o);
        let l: Vec<&str> = s.lines().filter(|l| !l.starts_with("$finish")).collect();
        l.join(",")
    };
    let min = "proc 1,10 000,11 110,12 111,21 101,22 100,24 000";
    let typ = "proc 2,10 000,12 110,14 111,22 101,24 100,25 000";
    let max = "proc 3,10 000,13 110,16 111,23 101,26 000";
    assert_eq!(run(&[]), typ);
    for (opts, want) in [
        (&["--delays=min"][..], min),
        (&["--delays", "typ"], typ),
        (&["--delays=max"], max),
        (&["+mindelays"], min),
        (&["+typdelays"], typ),
        (&["+maxdelays"], max),
        (&["+mindelays", "--delays=max"], max),
        (&["--delays=max", "+mindelays"], min),
    ] {
        assert_eq!(run(opts), want, "{opts:?}");
    }
    let o = svsim(p, &["run", "t.v", "--delays=bad"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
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

// ---- 実行の結果に依るテスト ----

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
fn runtime_exit_codes() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "osc.v",
        "module top; reg a; initial #1 a = 0; always @(a) a <= ~a; endmodule\n",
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

// TC62: -timescale= は `timescale の無いモジュールに効く (§3.14.2.3)。精度 1ns では #1.5 は 2ns に丸まる
#[test]
fn timescale_option_effect() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "ts.v",
        "module top; initial begin #1.5 $display(\"%0.1f\", $realtime); $finish(0); end endmodule\n",
    );
    let first = |args: &[&str]| {
        let o = svsim(p, args);
        assert_eq!(o.status.code(), Some(0), "{args:?}: {}", err(&o));
        out(&o).lines().next().unwrap_or_default().to_string()
    };
    assert_eq!(first(&["run", "ts.v", "-timescale=1ns/1ns"]), "2.0");
    assert_eq!(first(&["run", "ts.v", "-timescale=1ns/100ps"]), "1.5");
    // 既定 (1s/1s、V-19 の暫定) も精度 1 なので丸まる
    assert_eq!(first(&["run", "ts.v"]), "2.0");
    // `timescale のあるモジュールには効かない
    write(
        p,
        "ts2.v",
        "`timescale 1ns/100ps\nmodule top; initial begin #1.5 $display(\"%0.1f\", $realtime); $finish(0); end endmodule\n",
    );
    assert_eq!(first(&["run", "ts2.v", "-timescale=1ns/1ns"]), "1.5");
}

// TC67 / Q-7: --max-call-depth は上限ちょうどまで許し、+1 で RT0003・終了コード 3。
// f(k) の活性化は f(k)〜f(0) の k+1 段 (プロセス本体の活性化は数えない。T15b の数え方)
#[test]
fn max_call_depth_boundary() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let rec = |k: usize| {
        format!(
            "module top; function automatic integer f(input integer n); \
             if (n <= 0) f = 0; else f = f(n - 1) + 1; endfunction\n\
             initial $display(\"%0d\", f({k})); endmodule\n"
        )
    };
    write(p, "ok.v", &rec(49));
    write(p, "over.v", &rec(50));
    let o = svsim(p, &["run", "ok.v", "--max-call-depth", "50"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert_eq!(out(&o).lines().next(), Some("49"));
    let o = svsim(p, &["run", "over.v", "--max-call-depth", "50"]);
    assert_eq!(o.status.code(), Some(3), "{}", err(&o));
    assert!(err(&o).contains("RT0003"), "{}", err(&o));
}

// R-7: --max-frame-words の境界。通る最小の値 M を探し、M - 1 で RT0004・終了コード 3 になることを確かめる
#[test]
fn max_frame_words_boundary() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "fr.v",
        "module top; function automatic integer f(input integer n); reg [6399:0] big; \
         begin big = 0; if (n <= 0) f = 0; else f = f(n - 1) + 1; end endfunction\n\
         initial $display(\"%0d\", f(3)); endmodule\n",
    );
    let code = |w: u64| {
        svsim(p, &["run", "fr.v", "--max-frame-words", &w.to_string()])
            .status
            .code()
    };
    // 4 段の活性化 × 6400 ビットの局所変数 (1 段あたり 200 ワード以上) は 800 ワードでは足りない
    assert_eq!(code(800), Some(3));
    assert_eq!(code(1 << 20), Some(0));
    let (mut lo, mut hi) = (800u64, 1u64 << 20);
    while hi - lo > 1 {
        let m = (lo + hi) / 2;
        if code(m) == Some(0) {
            hi = m;
        } else {
            lo = m;
        }
    }
    // 上限ちょうど (hi) は通り、hi - 1 は RT0004
    assert_eq!(code(hi), Some(0));
    let o = svsim(
        p,
        &["run", "fr.v", "--max-frame-words", &(hi - 1).to_string()],
    );
    assert_eq!(o.status.code(), Some(3));
    assert!(err(&o).contains("RT0004"), "{}", err(&o));
}

// Q-7 / N-14: --max-delta の境界。時刻 1 に NBA の反映がちょうど 10 回起きる設計
#[test]
fn max_delta_boundary() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "dl.v",
        "module top; reg [31:0] a; always @(a) if (a < 10) a <= a + 1; initial #1 a = 0; endmodule\n",
    );
    let o = svsim(p, &["run", "dl.v", "--max-delta", "10"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let o = svsim(p, &["run", "dl.v", "--max-delta", "9"]);
    assert_eq!(o.status.code(), Some(3), "{}", err(&o));
    assert!(err(&o).contains("RT0002"), "{}", err(&o));
}

// plan.md §6.7: --vcd-date は $date に現在時刻、無ければ固定の文字列。--vcd に入力ファイルと同じパスは DR0013
#[test]
fn vcd_date_and_conflict() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "a.v", "module top; reg r; endmodule\n");
    let o = svsim(p, &["run", "a.v", "--vcd", "w.vcd", "--vcd-date"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let v = std::fs::read_to_string(p.join("w.vcd")).unwrap();
    assert!(
        v.starts_with("$date\n\t20") && v.contains(" UTC\n$end"),
        "{v}"
    );
    let o = svsim(p, &["run", "a.v", "--vcd", "w.vcd"]);
    assert_eq!(o.status.code(), Some(0));
    let v = std::fs::read_to_string(p.join("w.vcd")).unwrap();
    assert!(!v.contains(" UTC"), "{v}");
    let o = svsim(p, &["run", "a.v", "--vcd", "a.v"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(err(&o).contains("DR0013"), "{}", err(&o));
    assert_eq!(
        std::fs::read_to_string(p.join("a.v")).unwrap(),
        "module top; reg r; endmodule\n"
    );
}

// §21.6: $value$plusargs の %b / %o
#[test]
fn plusargs_binary_and_octal() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "pb.v",
        "module top; reg [7:0] h; initial begin h = 0;\n\
         $display(\"%0d %b\", $value$plusargs(\"bb=%b\", h), h);\n\
         $display(\"%0d %b\", $value$plusargs(\"oo=%o\", h), h); end endmodule\n",
    );
    let o = svsim(p, &["run", "pb.v", "+bb=1010", "+oo=17"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert_eq!(out(&o), "1 00001010\n1 00001111\n");
}

// §21.6 (マネージャ決定 2026-12-22、M2-T11e): x・z の桁、符号、`_`、使えない文字 (`'bx`)、空の文字列。どれも 1 を返す。
#[test]
fn plusargs_unknown_digits_and_illegal_characters() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "pu.v",
        r#"module top; reg [15:0] v; real r;
         initial begin
           $display("%0d %h", $value$plusargs("hex=%h", v), v);
           $display("%0d %b", $value$plusargs("bin=%b", v), v);
           $display("%0d %h", $value$plusargs("neg=%d", v), v);
           $display("%0d %b", $value$plusargs("dz=%d", v), v);
           $display("%0d %b", $value$plusargs("bad=%d", v), v);
           $display("%0d %b", $value$plusargs("bad=%h", v), v);
           $display("%0d %h", $value$plusargs("none=%d", v), v);
           $display("%0d %0.3f", $value$plusargs("units=%f", r), r);
         end endmodule
"#,
    );
    let o = svsim(
        p,
        &[
            "run",
            "pu.v",
            "+hex=1_xZ",
            "+bin=1x0z",
            "+neg=-1_0",
            "+dz=z",
            "+bad=12g",
            "+none=",
            "+units=9.825V",
        ],
    );
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert_eq!(
        out(&o).lines().collect::<Vec<_>>(),
        [
            "1 01xz",
            "1 0000000000001x0z",
            "1 fff6",
            "1 zzzzzzzzzzzzzzzz",
            "1 xxxxxxxxxxxxxxxx",
            "1 xxxxxxxxxxxxxxxx",
            "1 0000",
            "1 9.825",
        ]
    );
}

// m-2: 実行時の診断も --diag-format json に従う。m-3: ログの誤りは DR0011・終了コード 2 (どのコマンドでも)
#[test]
fn json_runtime_diags_and_log_errors() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "a.v",
        "module top; reg c; initial forever #1 c = ~c; endmodule\n",
    );
    let o = svsim(p, &["run", "a.v", "--fuel", "100", "--diag-format", "json"]);
    assert_eq!(o.status.code(), Some(3));
    let e = err(&o);
    assert!(
        e.lines()
            .any(|l| l.starts_with('{') && l.contains("\"RT0001\"")),
        "{e}"
    );
    for c in ["run", "elab", "mir", "parse", "preprocess"] {
        let o = svsim(
            p,
            &[c, "a.v", "--fuel", "100", "-l", "/nonexistent/dir/x.log"],
        );
        assert_eq!(o.status.code(), Some(2), "{c}: {}", err(&o));
        assert!(err(&o).contains("DR0011"), "{c}: {}", err(&o));
    }
    // 実行時エラー (3) とログの誤りが重なったら 3 のまま
    #[cfg(target_os = "linux")]
    {
        let o = svsim(p, &["run", "a.v", "--fuel", "100", "-l", "/dev/full"]);
        assert_eq!(o.status.code(), Some(3), "{}", err(&o));
        assert!(err(&o).contains("DR0011"), "{}", err(&o));
        let o = svsim(p, &["elab", "a.v", "--dump-hier", "-l", "/dev/full"]);
        assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    }
}

// M-3: run の --fuel は実行の燃料だけ (フロントエンドは既定の燃料のまま)。--frontend-fuel はフロントエンド
#[test]
fn fuel_options() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "a.v",
        "module top; reg [7:0] a, b, c, d, e; initial begin a = 1; b = 2; c = 3; $display(\"%0d\", a + b + c); end endmodule\n",
    );
    // 小さな --fuel でもパースは通る (実行の燃料が尽きるので 3)
    let o = svsim(p, &["run", "a.v", "--fuel", "2"]);
    assert_eq!(o.status.code(), Some(3), "{}", err(&o));
    assert!(
        err(&o).contains("RT0001") && !err(&o).contains("SY0006"),
        "{}",
        err(&o)
    );
    let o = svsim(p, &["run", "a.v", "--fuel", "100000"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert_eq!(out(&o), "6\n");
    // --frontend-fuel はフロントエンドの燃料 (尽きれば PP0007/SY0006 でコンパイルエラー)
    let o = svsim(p, &["run", "a.v", "--frontend-fuel", "5"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(
        err(&o).contains("PP0007") || err(&o).contains("SY0006"),
        "{}",
        err(&o)
    );
    // parse では従来どおり --fuel もフロントエンドの燃料
    let o = svsim(p, &["parse", "a.v", "--fuel", "5"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
}
