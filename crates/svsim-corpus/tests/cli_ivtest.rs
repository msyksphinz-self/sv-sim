//! ivtest アダプタの CLI のテスト (M1 plan.md §8.5、M1-T20、test-plan M1-TC59)。
//! ネットワークには出ない (一時ディレクトリに ivtest 風の小さなリポジトリを作り、`file://` で取得する)。

mod git_fixture;

use std::path::Path;
use std::process::{Command, Output};

use git_fixture::{commit_all, file_url, git, write};

fn corpus(cwd: &Path, cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_svsim-corpus"))
        .current_dir(cwd)
        .env("SVSIM_CORPUS_CACHE", cache)
        .args(args)
        .output()
        .expect("run svsim-corpus")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// 合成の一覧。種類ごとに 1 件、SV の世代、受け付けない引数、plan に無い種類、include、注釈・空行。
const LIST: &str = "\
# synthetic regress-vlg.list (format of ivtest v13_0)
#
# testname  testtype  directory

ok        normal          ivltests            # simulates
ce        CE              ivltests gold=ce.gold
co        CO,-gspecify    ivltests
re        RE              ivltests
sv        CE,-g2005-sv    ivltests
lib       CO,-yivltests   ivltests
ni        NI              ivltests
inc       normal          ivltests main
syn       normal          ivltests
";

fn build() -> (tempfile::TempDir, String) {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q"]);
    write(&work, "ivtest/regress-vlg.list", LIST);
    // regress-fsv.list (M1-T30 K-b): 先に読み、同名の vlg の定義より優先。fsv だけの名前はケースにしない
    write(
        &work,
        "ivtest/regress-fsv.list",
        "# synthetic regress-fsv.list\nce CE ivltests gold=ce-fsv.gold\nfsvonly normal ivltests\n",
    );
    write(&work, "README", "outside the sparse checkout\n");
    let m = "module m; initial $display(\"PASSED\"); endmodule\n";
    for f in ["ok", "co", "re", "sv", "lib", "ni"] {
        write(&work, &format!("ivtest/ivltests/{f}.v"), m);
    }
    // CE: 構文エラー (Parse で落ちる。target は Elaborate なので段階判定は EarlyFail)
    write(&work, "ivtest/ivltests/ce.v", "module m; wire; endmodule\n");
    // include は <root> (= ivtest のスクリプトの作業ディレクトリ) からの相対
    write(
        &work,
        "ivtest/ivltests/inc.v",
        "`include \"ivltests/inc.vh\"\nmodule main; endmodule\n",
    );
    write(&work, "ivtest/ivltests/inc.vh", "`define X 1\n");
    // 構文エラー (should_fail でないので Unexpected)
    write(&work, "ivtest/ivltests/syn.v", "module m endmodule\n");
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

fn record<'a>(rs: &'a [serde_json::Value], id: &str) -> &'a serde_json::Value {
    rs.iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no result for {id}"))
}

#[test]
fn ivtest_discover_and_run() {
    let (tmp, m) = build();
    let t = tmp.path();
    let o = run(t, &m, &["fetch", "iv"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));

    // discover --json: 種類 → target / should_fail、Skipped の印
    let o = run(t, &m, &["discover", "iv", "--json", "--strict"]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["stats"]["total"], 9);
    assert_eq!(v["stats"]["should_fail"], 3);
    assert_eq!(v["stats"]["by_type"]["normal"], 3);
    assert_eq!(v["stats"]["by_type"]["CE"], 2);
    assert_eq!(v["stats"]["by_type"]["CO"], 2);
    assert_eq!(v["stats"]["by_type"]["RE"], 1);
    assert_eq!(v["stats"]["by_type"]["NI"], 1);
    assert_eq!(v["stats"]["keys"]["skip"], 3);
    let cases = v["cases"].as_array().unwrap();
    let case = |id: &str| cases.iter().find(|c| c["id"] == id).unwrap();
    let ok = case("iv/ok");
    assert_eq!(ok["files"][0], "ivtest/ivltests/ok.v");
    assert_eq!(ok["incdirs"][0], "ivtest");
    // M2-T4: normal は Compare まで (ゴールドが無いので PASSED の行を見る)
    assert_eq!(ok["expect"]["target"], "Compare");
    assert_eq!(ok["meta"]["compare"], "passed");
    assert_eq!(ok["expect"]["should_fail"], false);
    assert_eq!(case("iv/ce")["expect"]["target"], "Elaborate");
    assert_eq!(case("iv/ce")["expect"]["should_fail"], true);
    assert_eq!(case("iv/ce")["meta"]["gold"], "gold/ce-fsv.gold");
    assert_eq!(case("iv/ce")["meta"]["list"], "regress-fsv.list");
    assert_eq!(case("iv/ce")["meta"]["vlg_type"], "CE");
    assert!(cases.iter().all(|c| c["id"] != "iv/fsvonly"));
    assert_eq!(case("iv/co")["expect"]["target"], "Elaborate");
    assert_eq!(case("iv/co")["expect"]["should_fail"], false);
    assert_eq!(case("iv/re")["expect"]["target"], "Simulate");
    assert_eq!(case("iv/re")["expect"]["should_fail"], true);
    assert_eq!(case("iv/inc")["top"], "main");
    assert_eq!(
        case("iv/sv")["meta"]["skip"],
        "SystemVerilog test (-g2005-sv)"
    );

    // run: Skipped の印のケースは Preprocess で Skipped、それ以外は target まで実行する
    // (M1-T18 で Elaborate/Simulate、M2-T4 で Compare の runner を足した)
    let out = t.join("out");
    let o = run(t, &m, &["run", "iv", "--out", out.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let s = stdout(&o);
    assert!(s.contains("iv: 9 cases (3 should_fail)"), "{s}");
    assert!(s.contains("Preprocess: Pass 6, Skipped 3"), "{s}");
    let rs: Vec<serde_json::Value> = std::fs::read_to_string(out.join("results.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let stages = |id: &str| -> Vec<(String, String)> {
        record(&rs, id)["stages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| {
                (
                    s["stage"].as_str().unwrap().to_string(),
                    s["outcome"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    let p = |a: &str, b: &str| (a.to_string(), b.to_string());
    // ok は PASSED を表示する (Compare が Pass)。inc は何も表示しない (Compare が Fail)
    for (id, cmp) in [("iv/ok", "Pass"), ("iv/inc", "Fail")] {
        assert_eq!(
            stages(id),
            [
                p("Preprocess", "Pass"),
                p("Parse", "Pass"),
                p("Elaborate", "Pass"),
                p("Simulate", "Pass"),
                p("Compare", cmp)
            ],
            "{id}"
        );
    }
    assert_eq!(record(&rs, "iv/ok")["verdict"], "AsExpected");
    let inc = record(&rs, "iv/inc");
    assert_eq!(inc["stages"][4]["category"], "compare-no-passed");
    assert_eq!(inc["verdict"], "Unexpected");
    // Compare の前の段階の判定は別に残る (Simulate は AsExpected)
    assert_eq!(inc["stage_verdicts"]["simulate"], "AsExpected");
    assert_eq!(inc["stage_verdicts"]["compare"], "Unexpected");
    // RE は Simulate まで (ゴールドは比べない)
    assert_eq!(
        stages("iv/re"),
        [
            p("Preprocess", "Pass"),
            p("Parse", "Pass"),
            p("Elaborate", "Pass"),
            p("Simulate", "Pass")
        ]
    );
    assert_eq!(
        stages("iv/co"),
        [
            p("Preprocess", "Pass"),
            p("Parse", "Pass"),
            p("Elaborate", "Pass")
        ]
    );
    for (id, reason) in [
        ("iv/sv", "SystemVerilog test (-g2005-sv)"),
        ("iv/lib", "unsupported iverilog option `-yivltests`"),
        ("iv/ni", "ivtest test type `NI` is not measured in M1"),
    ] {
        let r = record(&rs, id);
        assert_eq!(stages(id), [p("Preprocess", "Skipped")], "{id}");
        assert_eq!(r["stages"][0]["reason"], reason, "{id}");
        assert_eq!(r["verdict"], "Undetermined", "{id}");
        // UVM でない Skipped は Undetermined として分母に入る (M1 plan.md §8.2)
        assert_eq!(r["stage_verdicts"]["preprocess"], "Undetermined", "{id}");
    }
    // NI は target が Preprocess なので、Parse 以降の段階判定の対象外
    assert_eq!(record(&rs, "iv/ni")["stage_verdicts"]["parse"], "Excluded");
    // CE の構文エラー: target (Elaborate) より前の失敗は EarlyFail、最終判定は AsExpected
    let ce = record(&rs, "iv/ce");
    assert_eq!(ce["stages"][1]["outcome"], "Fail");
    assert_eq!(ce["stage_verdicts"]["parse"], "EarlyFail");
    assert_eq!(ce["verdict"], "AsExpected");
    // normal の構文エラーは Unexpected
    let syn = record(&rs, "iv/syn");
    assert_eq!(syn["stage_verdicts"]["parse"], "Unexpected");
    assert_eq!(syn["verdict"], "Unexpected");
    // CE・CO・RE は Compare を実行しない (CE のゴールドは Icarus のエラーメッセージ)
    for id in ["iv/ce", "iv/co", "iv/re"] {
        assert!(
            record(&rs, id)["stages"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["stage"] != "Compare"),
            "{id}"
        );
        assert_eq!(
            record(&rs, id)["stage_verdicts"]["compare"],
            "Excluded",
            "{id}"
        );
    }
}
