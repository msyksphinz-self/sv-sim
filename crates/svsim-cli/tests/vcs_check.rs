//! VCS 確認用テスト集の Verilog 版を sv-sim で実行する (B-10。test-plan M1-TC65。plan.md §11.1。M1-T19)。
//!
//! `tests/vcs-check` を一時ディレクトリに写し、`run_vcs.sh` の各実行 (Verilog の範囲のもの) を
//! `svsim run` で同じ引数で流して、`provisional.txt` (sv-sim の暫定の結果) と照合する。
//!
//! - `CHK`: その実行の出力に `VCSCHK <id> ... | MATCH` があり、その行の `svsim=` が provisional.txt と
//!   同じ (M1-T32 で追加) (`k37c` の `(compile error)` はコンパイルエラーで終わること)。
//! - `RAW`: `VCSRAW <id>` の行を ` / ` でつないだものが `svsim=` と同じ (`v28a`、`v22a`、`v75a` 等。
//!   `v75a` は行の中にも ` / ` があるので、分けずにつないで比べる)。`t24a` は `$stop` の
//!   表示・`after-stop` の行が無いこと・終了コード 0。
//! - `VCD` (M1-T32): 実行が書いた VCD (`vcs_check_vcd.vcd`) のヘッダの `$scope`/`$var`/`$upscope` を
//!   `scope <種類> <名前>`・`var <種類> <幅> <名前>[ <範囲>]`・`upscope` にして ` / ` でつないだものが
//!   `svsim=` と同じ (識別コードは比べない。V-49、V-76)。
//! - `WARN`: `vcs_check_warn.v` の `// W18-A` 等のタグの行に警告が出る / 出ない。
//! - `COMPILE`: `ok` は終了コード 0 (`warning about` があれば警告も)、`error` は終了コード 1、
//!   `diagnostic on the W10-A line` はその行に診断。
//! - `NOEXP`: 値を表示するだけ。
//! - 各実行の `VCSCHK-END` が `diff=0`。
//!
//! 流さない実行: `sv`・`kw_sv`・`kw_sv_ext`・`kw_sv_sv`・`kw37_2` (SV のデータ型 `int`/`bit`/`logic`/
//! `string` を使う。M3 で対応、現状は `UN0001`)、`stop_simv`・`stop_ucli` (VCS の simv の再実行で、
//! sv-sim には相当するものが無い)、`ce64` (generate 領域。M2 で対応、現状は `UN0206`)、`vcd_sv`
//! (SV の名前の無いブロックの中の宣言。M3 で対応、現状は `UN0001`)。
//!
//! M1-T32 で足した実行: `ce*` (`vcs_check_ce.v` の 1 実行 1 項目。V-43〜V-78)、`vcd` (V-49)、
//! `lib58`・`lib59a`・`lib59b` (`-v`/`-y`。V-58、V-59)。`ce74` は plusarg (`+v74=0xff`) を渡す。
//!
//! M2-T20・M2-T20b で足したネット・強度・スイッチの実行は、M2-T19a で全部流すようにした。
//!
//! [`PENDING`] は暫定と違うことが分かっている項目 (マネージャに報告済み。直すのは各担当)。

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use common::{RunOutput, copy_tree, repo_root, run_svsim_env};

/// 暫定と違うことが分かっている項目 (項目 ID、理由)。一致するようになったら失敗にして消させる。
const PENDING: &[(&str, &str)] = &[];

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
    // ---- M1-T32: vcs_check_ce.v (1 実行 1 項目) ----
    ("ce43", &["+define+VCSCHK_CE43", "vcs_check_ce.v"]),
    (
        "ce43_sv",
        &["-sverilog", "+define+VCSCHK_CE43", "vcs_check_ce.v"],
    ),
    (
        "ce43r",
        &["-sverilog", "+define+VCSCHK_CE43R", "vcs_check_ce.v"],
    ),
    ("ce45", &["+define+VCSCHK_CE45", "vcs_check_ce.v"]),
    ("ce47a", &["+define+VCSCHK_CE47A", "vcs_check_ce.v"]),
    ("ce47b", &["+define+VCSCHK_CE47B", "vcs_check_ce.v"]),
    ("ce48", &["+define+VCSCHK_CE48", "vcs_check_ce.v"]),
    ("ce50", &["+define+VCSCHK_CE50", "vcs_check_ce.v"]),
    ("ce51", &["+define+VCSCHK_CE51", "vcs_check_ce.v"]),
    ("ce52", &["+define+VCSCHK_CE52", "vcs_check_ce.v"]),
    ("ce53a", &["+define+VCSCHK_CE53A", "vcs_check_ce.v"]),
    ("ce53b", &["+define+VCSCHK_CE53B", "vcs_check_ce.v"]),
    ("ce54", &["+define+VCSCHK_CE54", "vcs_check_ce.v"]),
    ("ce55", &["+define+VCSCHK_CE55", "vcs_check_ce.v"]),
    ("ce60", &["+define+VCSCHK_CE60", "vcs_check_ce.v"]),
    ("ce61", &["+define+VCSCHK_CE61", "vcs_check_ce.v"]),
    ("ce62", &["+define+VCSCHK_CE62", "vcs_check_ce.v"]),
    (
        "ce65a",
        &["-sverilog", "+define+VCSCHK_CE65A", "vcs_check_ce.v"],
    ),
    (
        "ce65b",
        &["-sverilog", "+define+VCSCHK_CE65B", "vcs_check_ce.v"],
    ),
    ("ce66", &["+define+VCSCHK_CE66", "vcs_check_ce.v"]),
    (
        "ce67",
        &["-sverilog", "+define+VCSCHK_CE67", "vcs_check_ce.v"],
    ),
    ("ce68", &["+define+VCSCHK_CE68", "vcs_check_ce.v"]),
    ("ce69", &["+define+VCSCHK_CE69", "vcs_check_ce.v"]),
    ("ce70a", &["+define+VCSCHK_CE70A", "vcs_check_ce.v"]),
    ("ce70b", &["+define+VCSCHK_CE70B", "vcs_check_ce.v"]),
    ("ce70c", &["+define+VCSCHK_CE70C", "vcs_check_ce.v"]),
    ("ce71", &["+define+VCSCHK_CE71", "vcs_check_ce.v"]),
    ("ce72", &["+define+VCSCHK_CE72", "vcs_check_ce.v"]),
    ("ce73", &["+define+VCSCHK_CE73", "vcs_check_ce.v"]),
    (
        "ce74",
        &["+define+VCSCHK_CE74", "vcs_check_ce.v", "+v74=0xff"],
    ),
    ("ce77a", &["+define+VCSCHK_CE77A", "vcs_check_ce.v"]),
    ("ce77b", &["+define+VCSCHK_CE77B", "vcs_check_ce.v"]),
    ("ce77c", &["+define+VCSCHK_CE77C", "vcs_check_ce.v"]),
    ("ce77d", &["+define+VCSCHK_CE77D", "vcs_check_ce.v"]),
    ("ce78", &["+define+VCSCHK_CE78", "vcs_check_ce.v"]),
    // ---- M2-T20b (V-84、V-90、V-122〜V-125 のうちスイッチを使わない形) ----
    ("ce84k", &["+define+VCSCHK_CE84K", "vcs_check_ce.v"]),
    ("ce84m", &["+define+VCSCHK_CE84M", "vcs_check_ce.v"]),
    ("ce90d", &["+define+VCSCHK_CE90D", "vcs_check_ce.v"]),
    ("ce122a", &["+define+VCSCHK_CE122A", "vcs_check_ce.v"]),
    ("ce122c", &["+define+VCSCHK_CE122C", "vcs_check_ce.v"]),
    ("ce123a", &["+define+VCSCHK_CE123A", "vcs_check_ce.v"]),
    ("ce123b", &["+define+VCSCHK_CE123B", "vcs_check_ce.v"]),
    ("ce123c", &["+define+VCSCHK_CE123C", "vcs_check_ce.v"]),
    ("ce124a", &["+define+VCSCHK_CE124A", "vcs_check_ce.v"]),
    ("ce124c", &["+define+VCSCHK_CE124C", "vcs_check_ce.v"]),
    ("ce125j", &["+define+VCSCHK_CE125J", "vcs_check_ce.v"]),
    ("ce125o", &["+define+VCSCHK_CE125O", "vcs_check_ce.v"]),
    // V-124: `force a = ~a;` は再実行の上限 (RT0002) で止まる。`$fflush` は M2b (M2-T13) までは使えないので外す。
    (
        "ce124d",
        &[
            "+define+VCSCHK_CE124D",
            "+define+VCSCHK_NOFFLUSH",
            "vcs_check_ce.v",
        ],
    ),
    // ---- M2-T20・M2-T20b: ネット・強度・スイッチ (V-79〜V-132) ----
    ("ce100", &["+define+VCSCHK_CE100", "vcs_check_ce.v"]),
    (
        "ce107max",
        &["+define+VCSCHK_CE107MAX", "+maxdelays", "vcs_check_ce.v"],
    ),
    (
        "ce107min",
        &["+define+VCSCHK_CE107MIN", "+mindelays", "vcs_check_ce.v"],
    ),
    (
        "ce107nmax",
        &["+define+VCSCHK_CE107NMAX", "+maxdelays", "vcs_check_ce.v"],
    ),
    (
        "ce107nmin",
        &["+define+VCSCHK_CE107NMIN", "+mindelays", "vcs_check_ce.v"],
    ),
    (
        "ce107ntyp",
        &["+define+VCSCHK_CE107NTYP", "+typdelays", "vcs_check_ce.v"],
    ),
    (
        "ce107typ",
        &["+define+VCSCHK_CE107TYP", "+typdelays", "vcs_check_ce.v"],
    ),
    ("ce109", &["+define+VCSCHK_CE109", "vcs_check_ce.v"]),
    ("ce111", &["+define+VCSCHK_CE111", "vcs_check_ce.v"]),
    ("ce112a", &["+define+VCSCHK_CE112A", "vcs_check_ce.v"]),
    ("ce112b", &["+define+VCSCHK_CE112B", "vcs_check_ce.v"]),
    ("ce116", &["+define+VCSCHK_CE116", "vcs_check_ce.v"]),
    ("ce117d", &["+define+VCSCHK_CE117D", "vcs_check_ce.v"]),
    ("ce119a", &["+define+VCSCHK_CE119A", "vcs_check_ce.v"]),
    ("ce119c", &["+define+VCSCHK_CE119C", "vcs_check_ce.v"]),
    ("ce120a", &["+define+VCSCHK_CE120A", "vcs_check_ce.v"]),
    ("ce120b", &["+define+VCSCHK_CE120B", "vcs_check_ce.v"]),
    ("ce121a", &["+define+VCSCHK_CE121A", "vcs_check_ce.v"]),
    ("ce121b", &["+define+VCSCHK_CE121B", "vcs_check_ce.v"]),
    ("ce121c", &["+define+VCSCHK_CE121C", "vcs_check_ce.v"]),
    ("ce121d", &["+define+VCSCHK_CE121D", "vcs_check_ce.v"]),
    ("ce125a", &["+define+VCSCHK_CE125A", "vcs_check_ce.v"]),
    ("ce125g", &["+define+VCSCHK_CE125G", "vcs_check_ce.v"]),
    ("ce125m", &["+define+VCSCHK_CE125M", "vcs_check_ce.v"]),
    ("ce125p", &["+define+VCSCHK_CE125P", "vcs_check_ce.v"]),
    ("ce129", &["+define+VCSCHK_CE129", "vcs_check_ce.v"]),
    ("ce130", &["+define+VCSCHK_CE130", "vcs_check_ce.v"]),
    ("ce80a", &["+define+VCSCHK_CE80A", "vcs_check_ce.v"]),
    ("ce80b", &["+define+VCSCHK_CE80B", "vcs_check_ce.v"]),
    ("ce84a", &["+define+VCSCHK_CE84A", "vcs_check_ce.v"]),
    ("ce84c", &["+define+VCSCHK_CE84C", "vcs_check_ce.v"]),
    ("ce84d", &["+define+VCSCHK_CE84D", "vcs_check_ce.v"]),
    ("ce84f", &["+define+VCSCHK_CE84F", "vcs_check_ce.v"]),
    ("ce84h", &["+define+VCSCHK_CE84H", "vcs_check_ce.v"]),
    ("ce84j", &["+define+VCSCHK_CE84J", "vcs_check_ce.v"]),
    ("ce84n", &["+define+VCSCHK_CE84N", "vcs_check_ce.v"]),
    ("ce85", &["+define+VCSCHK_CE85", "vcs_check_ce.v"]),
    ("ce86", &["+define+VCSCHK_CE86", "vcs_check_ce.v"]),
    ("ce88a1", &["+define+VCSCHK_CE88A1", "vcs_check_ce.v"]),
    ("ce88a2", &["+define+VCSCHK_CE88A2", "vcs_check_ce.v"]),
    ("ce88b1", &["+define+VCSCHK_CE88B1", "vcs_check_ce.v"]),
    ("ce88b2", &["+define+VCSCHK_CE88B2", "vcs_check_ce.v"]),
    ("ce88c1", &["+define+VCSCHK_CE88C1", "vcs_check_ce.v"]),
    ("ce88c2", &["+define+VCSCHK_CE88C2", "vcs_check_ce.v"]),
    ("ce88d1", &["+define+VCSCHK_CE88D1", "vcs_check_ce.v"]),
    ("ce88d2", &["+define+VCSCHK_CE88D2", "vcs_check_ce.v"]),
    ("ce88e1", &["+define+VCSCHK_CE88E1", "vcs_check_ce.v"]),
    ("ce88e2", &["+define+VCSCHK_CE88E2", "vcs_check_ce.v"]),
    ("ce88f1", &["+define+VCSCHK_CE88F1", "vcs_check_ce.v"]),
    ("ce88f2", &["+define+VCSCHK_CE88F2", "vcs_check_ce.v"]),
    ("ce88w1", &["+define+VCSCHK_CE88W1", "vcs_check_ce.v"]),
    ("ce88w2", &["+define+VCSCHK_CE88W2", "vcs_check_ce.v"]),
    ("ce89", &["+define+VCSCHK_CE89", "vcs_check_ce.v"]),
    ("ce91", &["+define+VCSCHK_CE91", "vcs_check_ce.v"]),
    ("ce92", &["+define+VCSCHK_CE92", "vcs_check_ce.v"]),
    ("net", &["vcs_check_net.v"]),
    ("net_sv", &["-sverilog", "vcs_check_net.v"]),
    ("sw", &["vcs_check_sw.v"]),
    // ---- M1-T32: VCD (V-49)。VCD は作業ディレクトリの vcs_check_vcd.vcd ----
    ("vcd", &["vcs_check_vcd.v"]),
    // ---- M1-T32: -v / -y (V-58, V-59) ----
    (
        "lib58",
        &[
            "+define+VCSCHK_L58",
            "-v",
            "vcs_check_lib/l58lib.v",
            "vcs_check_lib/lib_top.v",
        ],
    ),
    (
        "lib59a",
        &[
            "-v",
            "vcs_check_lib/l59v.v",
            "-y",
            "vcs_check_lib/l59y",
            "+libext+.v",
            "vcs_check_lib/lib_top.v",
        ],
    ),
    (
        "lib59b",
        &[
            "+define+VCSCHK_L59B",
            "-y",
            "vcs_check_lib/l59y",
            "+libext+.v",
            "-v",
            "vcs_check_lib/l59v.v",
            "vcs_check_lib/lib_top.v",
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
    "ce64",
    "vcd_sv",
    "ce119b", // SV の logic 型 (M3)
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

/// VCD のヘッダ (`$enddefinitions` まで) の `$scope`/`$var`/`$upscope` を、識別コードを除いた
/// 1 行ずつの形 (`scope module u`、`var reg 8 v8 [7:0]`、`upscope`) にする (§21.7.2、V-49)。
/// それ以外の宣言 (`$date`、`$timescale` 等) は読み飛ばす。
fn vcd_header(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut toks = text.split_whitespace();
    while let Some(t) = toks.next() {
        if t == "$enddefinitions" {
            break;
        }
        if !t.starts_with('$') || t == "$end" {
            continue;
        }
        // 宣言の中身 (`$end` の手前まで)。
        let body: Vec<&str> = toks.by_ref().take_while(|x| *x != "$end").collect();
        match t {
            "$scope" => out.push(format!("scope {}", body.join(" "))),
            "$upscope" => out.push("upscope".into()),
            // $var <種類> <幅> <識別コード> <名前> [<範囲>]
            "$var" if body.len() >= 4 => {
                let mut v = vec![body[0], body[1]];
                v.extend(&body[3..]);
                out.push(format!("var {}", v.join(" ")));
            }
            _ => {}
        }
    }
    out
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
                // `svsim=` の値が provisional.txt と同じであることも見る (README §6: 2 か所が同じ前提)。
                Some(l) if !l.contains(&format!("| svsim={} |", item.svsim)) => Err(format!(
                    "svsim= of the line differs from provisional.txt: {l}"
                )),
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
            let ok = if item.svsim.starts_with("(no VCSRAW") {
                got.is_empty()
            } else {
                // 行の中にも ` / ` がありうる (v75a) ので、分けずにつないで比べる。
                !got.is_empty() && got.join(" / ") == item.svsim
            };
            if ok {
                Ok(format!("{} lines", got.len()))
            } else {
                Err(format!("got {got:?}, provisional {:?}", item.svsim))
            }
        }
        "VCD" => {
            let path = dir.join("vcs_check_vcd.vcd");
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("cannot read {} ({e}); exit {:?}", path.display(), o.code))?;
            let got = vcd_header(&text).join(" / ");
            if got == item.svsim {
                Ok("VCD header".into())
            } else {
                Err(format!("got `{got}`"))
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
    let _ = writeln!(
        report,
        "not run (SV data types / generate / VCS-only): {NOT_RUN:?}"
    );
    println!("{report}");
    for (id, _) in PENDING {
        assert!(
            pending_seen.iter().any(|x| x == id),
            "PENDING {id} was not seen as a difference"
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
