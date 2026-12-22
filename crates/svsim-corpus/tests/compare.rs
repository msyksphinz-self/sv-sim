//! ivtest の Compare 段階の CLI のテスト (M2 plan.md §9.2、M2-T4、test-plan M2-TC54)。
//! ネットワークには出ない (一時ディレクトリに ivtest 風の小さなリポジトリを作り、`file://` で取得する)。
//! ivtest の実ファイルは使わない (合成のケース)。

mod git_fixture;

use std::path::Path;
use std::process::{Command, Output};

use git_fixture::{commit_all, file_url, git, write};
use svsim_driver::compile::{CompileConfig, CompileStage, compile};
use svsim_driver::frontend::FrontendConfig;
use svsim_driver::simulate::{VcdSettings, simulate_owned};
use svsim_runtime::vcd::FileVcdOpener;
use svsim_runtime::{MemorySink, SimOptions};

fn corpus(cwd: &Path, cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_svsim-corpus"))
        .current_dir(cwd)
        .env("SVSIM_CORPUS_CACHE", cache)
        .args(args)
        .output()
        .expect("run svsim-corpus")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// `src` を sv-sim で実行し、`$dumpfile` の VCD (`name`) の中身を返す (runner と同じ VCD の設定:
/// `$date` は固定の文字列)。`diff=` の一致を確かめるゴールドを作るために使う。
fn svsim_vcd(src: &str, name: &str) -> String {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("t.v");
    std::fs::write(&f, src).unwrap();
    let cfg = CompileConfig {
        front: FrontendConfig {
            files: vec![f],
            jobs: 1,
            ..FrontendConfig::default()
        },
        ..CompileConfig::default()
    };
    let out = compile(&cfg, CompileStage::Mir);
    if let Some(parent) = Path::new(name).parent() {
        std::fs::create_dir_all(d.path().join(parent)).unwrap();
    }
    let vcd = VcdSettings {
        opener: Some(Box::new(FileVcdOpener::new(Some(d.path().to_path_buf())))),
        ..VcdSettings::default()
    };
    simulate_owned(out, SimOptions::default(), vcd, Box::new(MemorySink::new())).expect("simulate");
    std::fs::read_to_string(d.path().join(name)).unwrap()
}

/// 2 つのケースが同じ名前の出力ファイル `work/same.vcd` に違う中身を書く (作業ディレクトリの分離)。
fn vcd_src(v: u32) -> String {
    format!(
        "module top; reg [3:0] a; initial begin $dumpfile(\"work/same.vcd\"); $dumpvars(0, top); a = {v}; #1 a = {v} + 1; #1 $display(\"PASSED\"); end endmodule\n"
    )
}

const LIST: &str = "\
# synthetic regress-vlg.list (format of ivtest v13_0)
g_ok      normal          ivltests gold=g_ok.gold
g_bad     normal          ivltests gold=g_bad.gold
g_norm    normal          ivltests gold=g_norm.gold
g_time    normal          ivltests gold=g_time.gold
g_nofin   normal          ivltests gold=g_ok.gold
un_ok     normal          ivltests unordered=un.gold
un_bad    normal          ivltests gold=un.gold
p_ok      normal          ivltests
p_bad     normal          ivltests
d_one     normal          ivltests diff=work/same.vcd:gold/d_one.vcd:2
d_two     normal          ivltests diff=work/same.vcd:gold/d_two.vcd
d_bad     normal          ivltests diff=work/same.vcd:gold/d_one.vcd
d_none    normal          ivltests diff=work/never.out:gold/d_one.vcd
tmin      normal,-Tmin    ivltests
tmax      normal,-Ttyp,-Tmax ivltests
early     normal          ivltests gold=g_ok.gold
fsv       CE              ivltests gold=fsv.gold
";

fn build() -> (tempfile::TempDir, String) {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q"]);
    write(&work, "ivtest/regress-vlg.list", LIST);
    // m-22: fsv の行 (normal、fsv のゴールド) が vlg の行 (CE、Icarus のエラーメッセージのゴールド) に勝つ
    write(
        &work,
        "ivtest/regress-fsv.list",
        "fsv normal ivltests gold=fsv-fsv.gold\n",
    );
    let disp = |lines: &[&str]| -> String {
        let body: String = lines
            .iter()
            .map(|l| format!("$display(\"{l}\"); "))
            .collect();
        format!("module top; initial begin {body}end endmodule\n")
    };
    let iv = |name: &str| format!("ivtest/ivltests/{name}.v");
    for n in ["g_ok", "g_bad", "early"] {
        write(&work, &iv(n), &disp(&["a = 1", "PASSED"]));
    }
    // $finish の行 (§20.2。M2-T4-fix)
    for n in ["g_norm", "g_time", "g_nofin"] {
        write(
            &work,
            &iv(n),
            "module top; initial begin $display(\"a = 1\"); $display(\"PASSED\"); $finish; end endmodule\n",
        );
    }
    write(
        &work,
        "ivtest/gold/g_time.gold",
        "a = 1\nPASSED\n./ivltests/g_time.v:1: $finish called at 5 (1s)\n",
    );
    write(&work, "ivtest/gold/g_ok.gold", "a = 1\nPASSED\n");
    write(&work, "ivtest/gold/g_bad.gold", "a = 2\nPASSED\n");
    // 正規化: Icarus の VCD info と $finish の行、CRLF、最後の改行なし
    write(
        &work,
        "ivtest/gold/g_norm.gold",
        "VCD info: dumpfile x.vcd opened for output.\r\na = 1\r\nPASSED\r\n./ivltests/g_norm.v:1: $finish called at 0 (1s)",
    );
    for n in ["un_ok", "un_bad"] {
        write(&work, &iv(n), &disp(&["b", "a", "c"]));
    }
    write(&work, "ivtest/gold/un.gold", "a\nb\nc\n");
    write(&work, &iv("p_ok"), &disp(&["x", "  passed ", "FAILED"]));
    write(&work, &iv("p_bad"), &disp(&["Test PASSED"]));
    write(&work, &iv("d_one"), &vcd_src(1));
    write(&work, &iv("d_two"), &vcd_src(7));
    write(&work, &iv("d_bad"), &vcd_src(2));
    write(&work, &iv("d_none"), &vcd_src(3));
    // 期待の VCD は sv-sim の出力そのもの (d_one は先頭 2 行を変えても一致する)
    let one = svsim_vcd(&vcd_src(1), "work/same.vcd");
    let one_skipped: String = {
        let mut ls: Vec<&str> = one.lines().collect();
        ls[0] = "$date changed";
        ls[1] = "changed";
        ls.join("\n") + "\n"
    };
    write(&work, "ivtest/gold/d_one.vcd", &one_skipped);
    write(
        &work,
        "ivtest/gold/d_two.vcd",
        &svsim_vcd(&vcd_src(7), "work/same.vcd"),
    );
    // §11.11: `-T` で選んだ遅延の時刻にだけ PASSED を出す (既定の typ なら不合格)
    for (n, t) in [("tmin", 1), ("tmax", 3)] {
        write(
            &work,
            &iv(n),
            &format!(
                "module top; initial #(1:2:3) if ($time == {t}) $display(\"PASSED\"); endmodule\n"
            ),
        );
    }
    // Compare の前の段階で失敗する (構文エラー)
    write(&work, &iv("early"), "module top endmodule\n");
    write(&work, &iv("fsv"), &disp(&["0 1"]));
    write(
        &work,
        "ivtest/gold/fsv.gold",
        "./ivltests/fsv.v:1: error: Missing task/function port direction.\n",
    );
    write(&work, "ivtest/gold/fsv-fsv.gold", "0 1\n");
    let rev = commit_all(&work, "one");
    git(
        tmp.path(),
        &["clone", "-q", "--bare", work.to_str().unwrap(), "src.git"],
    );
    let manifest = tmp.path().join("extra.toml");
    std::fs::write(
        &manifest,
        format!(
            "version = 1\n[[entry]]\nname = \"iv\"\nlicense = \"GPL-2.0-or-later\"\n[entry.source]\ngit = \"{}\"\nrev = \"{rev}\"\nsparse = [\"ivtest/\"]\n[entry.discover]\nkind = \"ivtest\"\nroot = \"ivtest\"\n",
            file_url(&tmp.path().join("src.git"))
        ),
    )
    .unwrap();
    let m = manifest.to_str().unwrap().to_string();
    (tmp, m)
}

fn run(tmp: &Path, manifest: &str, args: &[&str]) -> Output {
    let mut a: Vec<&str> = args.to_vec();
    a.extend(["--manifest", manifest, "--allow-file-protocol"]);
    corpus(tmp, &tmp.join("cache"), &a)
}

fn results(dir: &Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(dir.join("results.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn record<'a>(rs: &'a [serde_json::Value], id: &str) -> &'a serde_json::Value {
    rs.iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no result for {id}"))
}

/// Compare の段階の結果 (`(outcome, category)`)。Compare を実行していなければ `None`。
fn compare_of(rs: &[serde_json::Value], id: &str) -> Option<(String, String)> {
    record(rs, id)["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == "Compare")
        .map(|s| {
            (
                s["outcome"].as_str().unwrap().to_string(),
                s["category"].as_str().unwrap_or("").to_string(),
            )
        })
}

/// 結果から所要時間を除いた行 (ジョブ数に依らない部分)。
fn without_duration(rs: &[serde_json::Value]) -> Vec<serde_json::Value> {
    rs.iter()
        .map(|r| {
            let mut r = r.clone();
            r.as_object_mut().unwrap().remove("duration_us");
            r
        })
        .collect()
}

#[test]
fn ivtest_compare_stage() {
    let (tmp, m) = build();
    let t = tmp.path();
    let o = run(t, &m, &["fetch", "iv"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));

    // TC54 #7、#8: meta (delays、照合の指定、fsv のゴールド)
    let o = run(t, &m, &["discover", "iv", "--json", "--strict"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let cases = v["cases"].as_array().unwrap();
    let case = |id: &str| cases.iter().find(|c| c["id"] == id).unwrap();
    assert_eq!(case("iv/tmin")["meta"]["delays"], "min");
    assert_eq!(case("iv/tmax")["meta"]["delays"], "max");
    assert!(case("iv/g_ok")["meta"].get("delays").is_none());
    assert_eq!(case("iv/g_ok")["meta"]["compare"], "gold");
    assert_eq!(
        case("iv/g_ok")["meta"]["compare_gold"],
        "ivtest/gold/g_ok.gold"
    );
    assert_eq!(case("iv/un_ok")["meta"]["compare"], "unordered");
    assert_eq!(case("iv/p_ok")["meta"]["compare"], "passed");
    let d = &case("iv/d_one")["meta"];
    assert_eq!(d["compare"], "diff");
    assert_eq!(d["compare_output"], "work/same.vcd");
    assert_eq!(d["compare_gold"], "ivtest/gold/d_one.vcd");
    assert_eq!(d["compare_skip"], "2");
    let f = case("iv/fsv");
    assert_eq!(f["expect"]["target"], "Compare");
    assert_eq!(f["meta"]["compare_gold"], "ivtest/gold/fsv-fsv.gold");
    assert_eq!(f["meta"]["vlg_type"], "CE");

    // TC54 #9: 並列 (--jobs 4) と逐次で結果が同じ
    let out1 = t.join("out1");
    let out4 = t.join("out4");
    for (out, jobs) in [(&out1, "1"), (&out4, "4")] {
        let o = run(
            t,
            &m,
            &["run", "iv", "--out", out.to_str().unwrap(), "--jobs", jobs],
        );
        assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    }
    let rs = results(&out1);
    assert_eq!(without_duration(&rs), without_duration(&results(&out4)));
    let p = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    let pass = || p("Pass", "");
    // #1 一致、#2 1 行違う、#3 正規化
    assert_eq!(compare_of(&rs, "iv/g_ok"), pass());
    assert_eq!(record(&rs, "iv/g_ok")["verdict"], "AsExpected");
    assert_eq!(compare_of(&rs, "iv/g_bad"), p("Fail", "compare-mismatch"));
    let bad = record(&rs, "iv/g_bad");
    assert_eq!(bad["verdict"], "Unexpected");
    assert_eq!(bad["stage_verdicts"]["simulate"], "AsExpected");
    assert_eq!(bad["stage_verdicts"]["compare"], "Unexpected");
    let msg = bad["stages"][4]["message"].as_str().unwrap();
    assert!(
        msg.starts_with("line 1: expected \"a = 2\", got \"a = 1\""),
        "{msg}"
    );
    assert_eq!(compare_of(&rs, "iv/g_norm"), pass());
    // M2-T4-fix: $finish の時刻が違う、sv-sim だけが $finish の行を出す (直す前はどちらも Pass)
    for id in ["iv/g_time", "iv/g_nofin"] {
        assert_eq!(
            compare_of(&rs, id),
            p("Fail", "compare-finish-mismatch"),
            "{id}"
        );
        assert_eq!(record(&rs, id)["verdict"], "Unexpected");
    }
    // #4 unordered
    assert_eq!(compare_of(&rs, "iv/un_ok"), pass());
    assert_eq!(compare_of(&rs, "iv/un_bad"), p("Fail", "compare-mismatch"));
    // #6 ゴールドの無いケース (PASSED だけの行)
    assert_eq!(compare_of(&rs, "iv/p_ok"), pass());
    assert_eq!(compare_of(&rs, "iv/p_bad"), p("Fail", "compare-no-passed"));
    // #5 diff= (出力ファイル)。#9 同じ名前のファイルをケースごとの作業ディレクトリに書く
    assert_eq!(compare_of(&rs, "iv/d_one"), pass());
    assert_eq!(compare_of(&rs, "iv/d_two"), pass());
    assert_eq!(compare_of(&rs, "iv/d_bad"), p("Fail", "compare-mismatch"));
    assert_eq!(
        compare_of(&rs, "iv/d_none"),
        p("Fail", "compare-output-missing")
    );
    // #7 -Tmin/-Tmax は min:typ:max の選択になる (M2-T16a)
    assert_eq!(compare_of(&rs, "iv/tmin"), pass());
    assert_eq!(compare_of(&rs, "iv/tmax"), pass());
    // #8 fsv のゴールド
    assert_eq!(compare_of(&rs, "iv/fsv"), pass());
    // #10 Compare の前の段階で失敗: Compare は実行しない。段階判定は M1 の規則のまま
    // (target 以前で実行しなかった段階は Undetermined)。最終判定は Unexpected
    let early = record(&rs, "iv/early");
    assert_eq!(compare_of(&rs, "iv/early"), None);
    assert_eq!(early["verdict"], "Unexpected");
    assert_eq!(early["stage_verdicts"]["compare"], "Undetermined");
    // 出力ファイルはチェックアウト (キャッシュ) にも実行のディレクトリにも書かない
    let written = walkdir::WalkDir::new(t)
        .into_iter()
        .flatten()
        .any(|e| e.file_name() == "same.vcd");
    assert!(!written);
}
