//! VCS 確認用テスト集の Verilog 版を sv-sim で実行する (B-10。test-plan M1-TC65。plan.md §11.1。M1-T19)。
//!
//! `tests/vcs-check` を一時ディレクトリに写し、`run_vcs.sh` の各実行 (Verilog の範囲のもの) を
//! `svsim run` で同じ引数で流して、`provisional.txt` (sv-sim の暫定の結果) と照合する。
//!
//! - `CHK`: その実行の出力に `VCSCHK <id> ... | MATCH` がある (`k37c` の `(compile error)` は
//!   コンパイルエラーで終わること)。
//! - `RAW`: `VCSRAW <id>` の行が `svsim=` の ` / ` 区切りと同じ (`v28a`、`v22a`)。`t24a` は `$stop` の
//!   表示・`after-stop` の行が無いこと・終了コード 0。
//! - `WARN`: `vcs_check_warn.v` の `// W18-A` 等のタグの行に警告が出る / 出ない。
//! - `COMPILE`: `ok` は終了コード 0 (`warning about` があれば警告も)、`error` は終了コード 1、
//!   `diagnostic on the W10-A line` はその行に診断。
//! - `NOEXP`: 値を表示するだけ。
//! - 各実行の `VCSCHK-END` が `diff=0`。
//!
//! 流さない実行: `sv`・`kw_sv`・`kw_sv_ext`・`kw_sv_sv`・`kw37_2` (SV のデータ型 `int`/`bit`/`logic`/
//! `string` を使う。M3 で対応、現状は `UN0001`)、`stop_simv`・`stop_ucli` (VCS の simv の再実行で、
//! sv-sim には相当するものが無い)。
//!
//! [`PENDING`] は暫定と違うことが分かっている項目 (マネージャに報告済み。直すのは各担当)。

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use common::{RunOutput, copy_tree, repo_root, run_svsim_env};

/// 暫定と違うことが分かっている項目 (項目 ID、理由)。一致するようになったら失敗にして消させる。
const PENDING: &[(&str, &str)] = &[
    (
        "v28a",
        "V-28 $monitoron: sv-sim prints `mon1 t=405 m=4` right after $monitoron at 405 although the \
         value did not change since the last printed line; the provisional value (README §5, \
         provisional.txt) says $monitoron does not print by itself (runtime systask, M1-T16)",
    ),
    (
        "c10a",
        "V-10 `localparam W10_P = $clog2(8'bx);` gives no diagnostic (provisional: a diagnostic on \
         the W10-A line; sema constant evaluation, M1-T11/T12)",
    ),
];

/// `provisional.txt` の 1 項目。
struct Item {
    id: String,
    kind: String,
    runs: Vec<String>,
    svsim: String,
}

fn read_provisional(dir: &Path) -> Vec<Item> {
    let text = std::fs::read_to_string(dir.join("provisional.txt")).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.splitn(5, '|').map(str::trim).collect();
            assert_eq!(f.len(), 5, "bad provisional line: {l}");
            Item {
                id: f[0].into(),
                kind: f[2].into(),
                runs: f[3].split(',').map(|r| r.trim().to_string()).collect(),
                svsim: f[4].into(),
            }
        })
        .collect()
}

/// sv-sim で流す実行 (実行名、引数)。`run_vcs.sh` の vcs の引数から `-R` を除いたもの
/// (`+lint=all` は sv-sim が警告して無視する VCS のオプション)。
const RUNS: &[(&str, &[&str])] = &[
    ("v", &["vcs_check_v.v"]),
    ("v_sv", &["-sverilog", "vcs_check_v.v"]),
    ("warn", &["+lint=all", "vcs_check_warn.v"]),
    (
        "warn_w10",
        &["+lint=all", "+define+VCSCHK_W10", "vcs_check_warn.v"],
    ),
    ("stop_null", &["vcs_check_stop.v"]),
    ("nots_alone", &["vcs_check_nots_a.v"]),
    (
        "nots_mix",
        &[
            "+define+VCSCHK_NOTS_SUB",
            "vcs_check_nots_a.v",
            "vcs_check_nots_b.v",
        ],
    ),
    ("kw_v", &["vcs_check_kw.v"]),
    ("kw_v_sv", &["-sverilog", "vcs_check_kw.v"]),
    (
        "kw37_1",
        &["-sverilog", "+define+VCSCHK_K37_1", "vcs_check_kw37.v"],
    ),
    (
        "kw37_3",
        &["-sverilog", "+define+VCSCHK_K37_3", "vcs_check_kw37.v"],
    ),
    (
        "inc",
        &["+incdir+vcs_check_inc/inc", "vcs_check_inc/sub/top_inc.v"],
    ),
    (
        "fl_f",
        &["+define+F39_MODE_F", "-f", "vcs_check_filelist/list.f"],
    ),
    (
        "fl_F",
        &["+define+F39_MODE_BIGF", "-F", "vcs_check_filelist/list.f"],
    ),
    (
        "fl_hash",
        &[
            "+define+F39_MODE_HASH",
            "-f",
            "vcs_check_filelist/list_hash.f",
        ],
    ),
    (
        "fl_env1",
        &[
            "+define+F39_MODE_ENV1",
            "-f",
            "vcs_check_filelist/list_env1.f",
        ],
    ),
    (
        "fl_env2",
        &[
            "+define+F39_MODE_ENV2",
            "-f",
            "vcs_check_filelist/list_env2.f",
        ],
    ),
];

/// 流さない実行 (理由はモジュールの doc)。
const NOT_RUN: &[&str] = &[
    "sv",
    "kw_sv",
    "kw_sv_ext",
    "kw_sv_sv",
    "kw37_2",
    "stop_simv",
    "stop_ucli",
];

/// `vcs_check_warn.v` で `// <tag>` の付いた行の番号 (1 始まり)。
fn tag_line(dir: &Path, file: &str, tag: &str) -> usize {
    let text = std::fs::read_to_string(dir.join(file)).unwrap();
    let pat = format!("// {tag}");
    text.lines()
        .position(|l| {
            l.split_once("//").is_some_and(|(code, c)| {
                !code.trim().is_empty() && format!("//{c}").starts_with(&pat)
            })
        })
        .unwrap_or_else(|| panic!("no line tagged {tag} in {file}"))
        + 1
}

/// 診断が `file:line:` を指しているか (`--> file:line:col` の行)。
fn has_diag_at(stderr: &str, file: &str, line: usize, severity: &str) -> bool {
    let at = format!("--> {file}:{line}:");
    let lines: Vec<&str> = stderr.lines().collect();
    lines.iter().enumerate().any(|(i, l)| {
        l.trim_start().starts_with(&at)
            && lines[..i]
                .iter()
                .rev()
                .find(|h| h.starts_with("error") || h.starts_with("warning"))
                .is_some_and(|h| severity.is_empty() || h.starts_with(severity))
    })
}

/// 1 項目の判定。`Ok(説明)` は合格、`Err(説明)` は不一致。
fn judge(item: &Item, run: &str, o: &RunOutput, dir: &Path) -> Result<String, String> {
    let out = o.stdout_str();
    let compiled = o.code == Some(0) || o.code == Some(3);
    match item.kind.as_str() {
        "CHK" => {
            if item.svsim == "(compile error)" {
                return if o.code == Some(1) {
                    Ok("compile error as expected".into())
                } else {
                    Err(format!("expected a compile error, exit {:?}", o.code))
                };
            }
            let prefix = format!("VCSCHK {} ", item.id);
            match out.lines().find(|l| l.starts_with(&prefix)) {
                Some(l) if l.contains("| MATCH |") => Ok("MATCH".into()),
                Some(l) => Err(l.to_string()),
                None => Err(format!(
                    "no `{prefix}` line (exit {:?}; {})",
                    o.code,
                    o.stderr_head(3)
                )),
            }
        }
        "NOEXP" => Ok(out
            .lines()
            .find(|l| l.starts_with(&format!("VCSCHK {} ", item.id)))
            .unwrap_or("(no line)")
            .to_string()),
        "RAW" if item.id == "t24a" => {
            let ok = out.contains("VCSRAW t24a before-stop")
                && out.contains("$stop called at")
                && !out.contains("VCSRAW t24a after-stop")
                && o.code == Some(0);
            if ok {
                Ok("before-stop / stop message / no after-stop / exit=0".into())
            } else {
                Err(format!("exit {:?}, output:\n{out}", o.code))
            }
        }
        "RAW" => {
            let prefix = format!("VCSRAW {} ", item.id);
            let got: Vec<&str> = out
                .lines()
                .filter_map(|l| l.strip_prefix(&prefix))
                .collect();
            let want: Vec<&str> = if item.svsim.starts_with("(no VCSRAW") {
                Vec::new()
            } else {
                item.svsim.split(" / ").collect()
            };
            if got == want {
                Ok(format!("{} lines", got.len()))
            } else {
                Err(format!("got {got:?}, provisional {want:?}"))
            }
        }
        "WARN" => {
            let tag = item.id.to_uppercase();
            let tag = format!("{}-{}", &tag[..3], &tag[3..]);
            let line = tag_line(dir, "vcs_check_warn.v", &tag);
            let warned = has_diag_at(&o.stderr, "vcs_check_warn.v", line, "warning");
            match (item.svsim.as_str(), warned) {
                ("warning", true) | ("no-warning", false) => Ok(item.svsim.clone()),
                _ => Err(format!("line {line} ({tag}): warning = {warned}")),
            }
        }
        "COMPILE" => {
            let s = item.svsim.as_str();
            if s.starts_with("diagnostic on the W10-A line") {
                let line = tag_line(dir, "vcs_check_warn.v", "W10-A");
                return if has_diag_at(&o.stderr, "vcs_check_warn.v", line, "") {
                    Ok("diagnostic".into())
                } else {
                    Err(format!("no diagnostic on line {line}"))
                };
            }
            if s.starts_with("ok") {
                if !compiled {
                    return Err(format!("exit {:?}: {}", o.code, o.stderr_head(5)));
                }
                if s.contains("warning about") && !o.stderr.contains("warning[") {
                    return Err("no warning".into());
                }
                return Ok(s.into());
            }
            if s == "error" {
                return if o.code == Some(1) {
                    Ok("error".into())
                } else {
                    Err(format!("expected a compile error, exit {:?}", o.code))
                };
            }
            panic!("unknown COMPILE expectation `{s}` for {} ({run})", item.id)
        }
        k => panic!("unknown kind {k}"),
    }
}

// TC65 (B-10)
#[test]
fn vcs_check_verilog_runs_match_provisional() {
    let src = repo_root().join("tests/vcs-check");
    let work = tempfile::tempdir().unwrap();
    copy_tree(&src, work.path()).unwrap();
    let dir = work.path();
    let env_dir = dir.join("vcs_check_filelist/env");
    let env_dir = env_dir.to_str().unwrap();
    let items = read_provisional(dir);

    // provisional.txt の全実行名が、流すか流さないかのどちらかにある
    for it in &items {
        for r in &it.runs {
            assert!(
                RUNS.iter().any(|(n, _)| n == r) || NOT_RUN.contains(&r.as_str()),
                "{}: unknown run {r}",
                it.id
            );
        }
    }

    let mut report = String::new();
    let mut failures = Vec::new();
    let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut pending_seen = Vec::new();
    for (run, args) in RUNS {
        let mut a = vec!["run".to_string()];
        a.extend(args.iter().map(|s| s.to_string()));
        let o = run_svsim_env(
            dir,
            &a,
            Duration::from_secs(300),
            &[("VCSCHK_F39ENV", env_dir)],
        );
        assert!(!o.panicked(), "{run}: {}", o.stderr);
        let out = o.stdout_str();
        let end = out.lines().find(|l| l.starts_with("VCSCHK-END"));
        let _ = writeln!(
            report,
            "## {run} exit={:?} {}",
            o.code,
            end.unwrap_or("(no VCSCHK-END)")
        );
        if let Some(e) = end
            && !e.contains(" diff=0 ")
        {
            failures.push(format!("{run}: {e}"));
        }
        for it in items.iter().filter(|it| it.runs.iter().any(|r| r == run)) {
            let r = judge(it, run, &o, dir);
            let pending = PENDING.iter().find(|(id, _)| *id == it.id);
            let c = counts.entry(run).or_default();
            match (&r, pending) {
                (Ok(m), None) => {
                    c.0 += 1;
                    if it.kind == "NOEXP" {
                        let _ = writeln!(report, "   {} NOEXP {m}", it.id);
                    }
                }
                (Err(m), Some((_, why))) => {
                    c.1 += 1;
                    pending_seen.push(it.id.clone());
                    let _ = writeln!(
                        report,
                        "   {} {} PENDING: {m}\n      ({why})",
                        it.id, it.kind
                    );
                }
                (Ok(_), Some(_)) => failures.push(format!(
                    "{run}: {} now matches the provisional value; remove it from PENDING",
                    it.id
                )),
                (Err(m), None) => {
                    c.1 += 1;
                    let _ = writeln!(report, "   {} {} DIFF: {m}", it.id, it.kind);
                    failures.push(format!("{run}: {} {}: {m}", it.id, it.kind));
                }
            }
        }
    }
    let _ = writeln!(report, "items per run (ok, not ok): {counts:?}");
    let _ = writeln!(report, "not run (SV data types / VCS-only): {NOT_RUN:?}");
    println!("{report}");
    for (id, _) in PENDING {
        assert!(
            pending_seen.iter().any(|x| x == id),
            "PENDING {id} was not seen as a difference"
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
