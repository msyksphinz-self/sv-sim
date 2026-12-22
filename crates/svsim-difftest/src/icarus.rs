//! Icarus Verilog で設計集を実行し、期待出力を作る (plan.md §9.1、§9.4、§13.3 T9a)。
//!
//! CI の `icarus-golden` と `icarus-designs` ジョブが `scripts/difftest/gen-icarus.sh` 経由で使う。
//! この開発環境には Icarus を入れない (U-2) ので、単体テストは偽の `iverilog`/`vvp` で行う。
//!
//! # 1 つの設計の実行
//! 1. `<out>/<name>/work/` に設計のディレクトリを丸ごと写す (`$readmemh` のデータや VCD の出力先を
//!    設計集の外にするため。表示されるファイル名は設計のディレクトリでの相対名のまま)。
//! 2. `iverilog -g2005 -s <top> -o sim.vvp [-D<def>...] <files...>` (work で実行)。
//! 3. `vvp -n sim.vvp [plusargs...]` (`-n`: `$stop` を `$finish` と同じに扱う。標準入力は空)。
//! 4. 標準出力をそのまま `expected.icarus.txt` に、`meta.vcd` があれば VCD の `$date` を消して
//!    `expected.vcd.icarus` にする ([`crate::vcd::strip_vcd_date`])。VCD は解析できることも確かめる。
//!
//! # モード
//! - [`Mode::Golden`] (`icarus-golden`): 設計集にコミットされた `expected.icarus.txt`
//!   (と `expected.vcd.icarus`) を新しい出力で**上書き**する。差は後の `git diff --exit-code` で検出する。
//!   期待出力の無い設計は「未作成」(uncreated) として成果物だけ作り、失敗にしない (初回モード)。
//!   期待出力がある設計で、`meta.toml` の誤り・コンパイルエラー・実行の失敗 (制限時間超過など)・
//!   VCD が無い/読めない場合は失敗 (終了コード 1)。
//! - [`Mode::Designs`] (`icarus-designs`): 設計集には書かない。成果物だけ作り、常に成功
//!   (設計集を作る途中の往復用。R-10)。

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::designs::{
    self, Design, EXPECTED_ICARUS, EXPECTED_SVSIM, EXPECTED_VCD_ICARUS, matches_filter,
};
use crate::tool::{RunStatus, run_tool};
use crate::vcd::{parse_vcd, strip_vcd_date};

/// コンパイルの制限時間。
const COMPILE_TIMEOUT: Duration = Duration::from_secs(120);

/// Icarus のコマンドと言語の版。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcarusConfig {
    /// `iverilog` のコマンド。
    pub iverilog: String,
    /// `vvp` のコマンド。
    pub vvp: String,
    /// 言語の版の指定 (既定 `-g2005`。設計集は Verilog-2005 の範囲、plan.md §9.2)。
    pub generation: String,
}

impl Default for IcarusConfig {
    fn default() -> Self {
        IcarusConfig {
            iverilog: "iverilog".into(),
            vvp: "vvp".into(),
            generation: "-g2005".into(),
        }
    }
}

impl IcarusConfig {
    /// `iverilog` の引数。
    pub fn compile_args(&self, d: &Design) -> Vec<String> {
        let mut a = vec![
            self.generation.clone(),
            "-s".into(),
            d.meta.top.clone(),
            "-o".into(),
            "sim.vvp".into(),
        ];
        a.extend(d.meta.defines.iter().map(|x| format!("-D{x}")));
        a.extend(d.files.iter().cloned());
        a
    }

    /// `vvp` の引数。
    pub fn run_args(&self, d: &Design) -> Vec<String> {
        let mut a = vec!["-n".to_owned(), "sim.vvp".to_owned()];
        a.extend(d.meta.plusargs.iter().cloned());
        a
    }
}

/// [`generate`] のモード。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// `icarus-golden`: コミット済みの期待出力を上書きする。
    Golden,
    /// `icarus-designs`: 成果物だけ作る。
    Designs,
}

/// 1 つの設計の実行結果の分類。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// 期待出力 (と VCD) ができた。
    Ok,
    /// 設計を読めなかった (`meta.toml` の誤りなど)。
    LoadError(String),
    /// `iverilog` が失敗した。
    CompileError(RunStatus),
    /// `vvp` が自分で終わらなかった (制限時間超過など)。終了コードの値は問わない (§9.3)。
    RunError(RunStatus),
    /// `meta.vcd` の VCD ができなかった、または解析できなかった。
    VcdError(String),
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::Ok => write!(f, "ok"),
            Outcome::LoadError(m) => write!(f, "load-error: {m}"),
            Outcome::CompileError(s) => write!(f, "compile-error ({s})"),
            Outcome::RunError(s) => write!(f, "run-error ({s})"),
            Outcome::VcdError(m) => write!(f, "vcd-error: {m}"),
        }
    }
}

/// コミット済みの期待出力との関係。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpectedState {
    /// 期待出力がコミットされていない (未作成。初回モード)。
    Uncreated,
    /// コミット済みと同じ。
    Same,
    /// コミット済みと違う (Golden では上書きした)。
    Changed,
    /// 実行に失敗したので比べていない。
    NotCompared,
}

impl fmt::Display for ExpectedState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ExpectedState::Uncreated => "uncreated",
            ExpectedState::Same => "same",
            ExpectedState::Changed => "changed",
            ExpectedState::NotCompared => "not-compared",
        })
    }
}

/// 1 つの設計の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignReport {
    /// 設計名。
    pub name: String,
    /// 実行結果。
    pub outcome: Outcome,
    /// 期待出力との関係。
    pub expected: ExpectedState,
    /// この設計の結果がジョブの失敗になるか (Golden で期待出力がコミット済みのものの失敗)。
    pub fails_job: bool,
}

/// [`generate`] の設定。
#[derive(Debug, Clone)]
pub struct GenOptions {
    /// 設計集のディレクトリ (`tests/designs`)。
    pub designs_dir: PathBuf,
    /// 成果物の出力先。
    pub out_dir: PathBuf,
    /// 設計名の絞り込み ([`matches_filter`])。
    pub filter: String,
    /// モード。
    pub mode: Mode,
    /// Icarus のコマンド。
    pub config: IcarusConfig,
}

/// 全体の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenSummary {
    /// 設計ごとの結果 (名前のバイト順)。
    pub reports: Vec<DesignReport>,
}

impl GenSummary {
    /// ジョブを失敗にすべきか。
    pub fn failed(&self) -> bool {
        self.reports.iter().any(|r| r.fails_job)
    }

    /// `summary.txt` の中身。1 行に 1 設計 (`<name>\t<outcome>\texpected=<state>`) と、最後に合計。
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        let mut uncreated = 0;
        let mut errors = 0;
        let mut changed = 0;
        for r in &self.reports {
            s.push_str(&format!(
                "{}\t{}\texpected={}{}\n",
                r.name,
                r.outcome,
                r.expected,
                if r.fails_job { "\tFAIL" } else { "" }
            ));
            uncreated += usize::from(r.expected == ExpectedState::Uncreated);
            changed += usize::from(r.expected == ExpectedState::Changed);
            errors += usize::from(r.outcome != Outcome::Ok);
        }
        s.push_str(&format!(
            "TOTAL designs={} errors={} uncreated={} changed={} result={}\n",
            self.reports.len(),
            errors,
            uncreated,
            changed,
            if self.failed() { "FAIL" } else { "PASS" }
        ));
        s
    }
}

/// 設計集の (絞り込んだ) 全設計を Icarus で実行し、成果物を `out_dir` に作る。
///
/// `out_dir/<name>/` に `iverilog.cmd`、`iverilog.stdout`、`iverilog.stderr`、`vvp.cmd`、
/// `expected.icarus.txt` (`vvp` の標準出力)、`vvp.stderr`、`expected.vcd.icarus`、`status.txt` と、
/// 作業ディレクトリ `work/` を置く。`out_dir/summary.txt` に全体の結果を書く。
pub fn generate(opts: &GenOptions) -> io::Result<GenSummary> {
    let list = designs::discover(&opts.designs_dir).map_err(io::Error::other)?;
    fs::create_dir_all(&opts.out_dir)?;
    let mut reports = Vec::new();
    for (name, loaded) in list {
        if !matches_filter(&name, &opts.filter) {
            continue;
        }
        let out = opts.out_dir.join(&name);
        if out.exists() {
            fs::remove_dir_all(&out)?;
        }
        fs::create_dir_all(&out)?;
        let committed = opts.designs_dir.join(&name);
        // Icarus の基準が無いと宣言した設計 (`known_diff` に `ICARUS:` があり `expected.svsim.txt` だけを
        // 持つ) は、Icarus がコンパイル・実行できなくても失敗にしない (M2-T7-fix)。
        let no_icarus_reference = loaded
            .as_ref()
            .is_ok_and(|d| d.meta.known_diff.iter().any(|id| id.starts_with("ICARUS:")));
        let has_expected = committed.join(EXPECTED_ICARUS).is_file()
            || (committed.join(EXPECTED_SVSIM).is_file() && !no_icarus_reference);
        let report = match loaded {
            Err(e) => DesignReport {
                name: name.clone(),
                outcome: Outcome::LoadError(e.to_string()),
                expected: ExpectedState::NotCompared,
                fails_job: false,
            },
            Ok(d) => run_one(&d, &out, opts)?,
        };
        let report = DesignReport {
            fails_job: opts.mode == Mode::Golden && has_expected && report.outcome != Outcome::Ok,
            ..report
        };
        fs::write(
            out.join("status.txt"),
            format!("{}\nexpected={}\n", report.outcome, report.expected),
        )?;
        reports.push(report);
    }
    let summary = GenSummary { reports };
    fs::write(opts.out_dir.join("summary.txt"), summary.to_text())?;
    Ok(summary)
}

fn run_one(d: &Design, out: &Path, opts: &GenOptions) -> io::Result<DesignReport> {
    let cfg = &opts.config;
    let work = out.join("work");
    copy_dir(&d.dir, &work)?;
    let report = |outcome, expected| DesignReport {
        name: d.name.clone(),
        outcome,
        expected,
        fails_job: false,
    };

    let cargs = cfg.compile_args(d);
    fs::write(out.join("iverilog.cmd"), shell_line(&cfg.iverilog, &cargs))?;
    let st = run_tool(
        &cfg.iverilog,
        &cargs,
        &work,
        COMPILE_TIMEOUT,
        &out.join("iverilog.stdout"),
        &out.join("iverilog.stderr"),
    );
    if !st.success() {
        return Ok(report(
            Outcome::CompileError(st),
            ExpectedState::NotCompared,
        ));
    }

    let rargs = cfg.run_args(d);
    fs::write(out.join("vvp.cmd"), shell_line(&cfg.vvp, &rargs))?;
    let stdout_path = out.join(EXPECTED_ICARUS);
    let st = run_tool(
        &cfg.vvp,
        &rargs,
        &work,
        Duration::from_secs(d.meta.timeout_sec()),
        &stdout_path,
        &out.join("vvp.stderr"),
    );
    fs::write(out.join("vvp.exit"), format!("{st}\n"))?;
    if !st.finished() {
        return Ok(report(Outcome::RunError(st), ExpectedState::NotCompared));
    }
    let stdout = fs::read(&stdout_path)?;

    // VCD
    let mut vcd_text: Option<Vec<u8>> = None;
    if let Some(v) = &d.meta.vcd {
        let p = work.join(v);
        let text = match fs::read(&p) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => {
                return Ok(report(
                    Outcome::VcdError(format!("`{v}` was not written: {e}")),
                    ExpectedState::NotCompared,
                ));
            }
        };
        let text = strip_vcd_date(&text);
        if let Err(e) = parse_vcd(&text) {
            return Ok(report(
                Outcome::VcdError(e.to_string()),
                ExpectedState::NotCompared,
            ));
        }
        fs::write(out.join(EXPECTED_VCD_ICARUS), &text)?;
        vcd_text = Some(text.into_bytes());
    }

    // コミット済みの期待出力との比較 (と Golden での上書き)
    let mut state = ExpectedState::Same;
    let mut any_committed = false;
    let mut targets: Vec<(&str, &[u8])> = vec![(EXPECTED_ICARUS, &stdout)];
    if let Some(v) = &vcd_text {
        targets.push((EXPECTED_VCD_ICARUS, v));
    }
    for (file, new) in targets {
        let p = d.dir.join(file);
        match fs::read(&p) {
            Ok(old) => {
                any_committed = true;
                if old != new {
                    state = ExpectedState::Changed;
                    if opts.mode == Mode::Golden {
                        fs::write(&p, new)?;
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    if !d.dir.join(EXPECTED_ICARUS).is_file() || !any_committed {
        state = ExpectedState::Uncreated;
    }
    Ok(report(Outcome::Ok, state))
}

/// 表示用のコマンド行 (空白などを含む引数は `'...'` で囲む)。
fn shell_line(program: &str, args: &[String]) -> String {
    let mut s = String::from(program);
    for a in args {
        s.push(' ');
        if !a.is_empty()
            && a.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+-_=./:,".contains(&b))
        {
            s.push_str(a);
        } else {
            s.push('\'');
            s.push_str(&a.replace('\'', r"'\''"));
            s.push('\'');
        }
    }
    s.push('\n');
    s
}

/// ディレクトリを再帰的に写す (シンボリックリンクは辿らずに飛ばす)。
fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    let mut ents: Vec<_> = fs::read_dir(from)?.collect::<Result<_, _>>()?;
    ents.sort_by_key(|e| e.file_name());
    for e in ents {
        let ty = e.file_type()?;
        let dst = to.join(e.file_name());
        if ty.is_dir() {
            copy_dir(&e.path(), &dst)?;
        } else if ty.is_file() {
            fs::copy(e.path(), dst)?;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use std::os::unix::fs::PermissionsExt;

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    /// 偽の iverilog: 引数を sim.vvp に書く。ソースに `SYNTAX_ERROR` があれば失敗する。
    const FAKE_IVERILOG: &str = r#"#!/bin/sh
for a in "$@"; do
  case $a in *.v) if grep -q SYNTAX_ERROR "$a"; then echo "$a:1: syntax error" >&2; exit 1; fi ;; esac
done
echo "$@" > sim.vvp
"#;
    /// 偽の vvp: 設計の `out.txt` を表示し、`dump.src` があれば `dump.vcd` に写す。`HANG` なら止まらない。
    const FAKE_VVP: &str = r#"#!/bin/sh
[ -f HANG ] && sleep 30
cat out.txt
echo "args: $*"
[ -f dump.src ] && cp dump.src dump.vcd
echo "top.v:9: \$finish called at 10 (1s)"
exit 0
"#;

    const VCD: &str = "$date\n  today\n$end\n$scope module t $end $var reg 1 ! a $end \
                       $upscope $end $enddefinitions $end\n#0\n0!\n";

    fn tool(dir: &Path, name: &str, body: &str) -> String {
        let p = dir.join(name);
        fs::write(&p, body).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p.to_str().unwrap().to_owned()
    }

    fn setup(t: &TempDir) -> GenOptions {
        let bin = t.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let designs = t.path().join("designs");
        // ok_new: 期待出力なし (未作成)
        write(
            &designs.join("ok_new/meta.toml"),
            "top = \"t\"\nplusargs = [\"+x=1\"]\n",
        );
        write(&designs.join("ok_new/top.v"), "module t; endmodule\n");
        write(&designs.join("ok_new/out.txt"), "hello\n");
        // ok_same: 期待出力が同じ
        write(
            &designs.join("ok_same/meta.toml"),
            "top = \"t\"\nvcd = \"dump.vcd\"\n",
        );
        write(&designs.join("ok_same/top.v"), "");
        write(&designs.join("ok_same/out.txt"), "same\n");
        write(&designs.join("ok_same/dump.src"), VCD);
        write(
            &designs.join("ok_same/expected.icarus.txt"),
            "same\nargs: -n sim.vvp\ntop.v:9: $finish called at 10 (1s)\n",
        );
        write(
            &designs.join("ok_same/expected.vcd.icarus"),
            &strip_vcd_date(VCD),
        );
        // changed: 期待出力が違う
        write(&designs.join("changed/meta.toml"), "top = \"t\"\n");
        write(&designs.join("changed/top.v"), "");
        write(&designs.join("changed/out.txt"), "new\n");
        write(&designs.join("changed/expected.icarus.txt"), "old\n");
        // syntax: 構文エラー (期待出力なし → 失敗にしない)
        write(&designs.join("syntax/meta.toml"), "top = \"t\"\n");
        write(&designs.join("syntax/top.v"), "SYNTAX_ERROR\n");
        // syntax_committed: 構文エラー (期待出力あり → Golden で失敗)
        write(&designs.join("syntax_committed/meta.toml"), "top = \"t\"\n");
        write(&designs.join("syntax_committed/top.v"), "SYNTAX_ERROR\n");
        write(&designs.join("syntax_committed/expected.icarus.txt"), "x\n");
        // syntax_no_ref: Icarus が未対応と宣言した設計 (expected.svsim.txt だけ → 失敗にしない)
        write(
            &designs.join("syntax_no_ref/meta.toml"),
            "top = \"t\"\nknown_diff = [\"ICARUS:TRIREG\"]\nknown_diff_reason = \"r\"\n",
        );
        write(&designs.join("syntax_no_ref/top.v"), "SYNTAX_ERROR\n");
        write(&designs.join("syntax_no_ref/expected.svsim.txt"), "x\n");
        // syntax_svsim: ICARUS: 以外の known_diff は、これまでどおり失敗
        write(
            &designs.join("syntax_svsim/meta.toml"),
            "top = \"t\"\nknown_diff = [\"V-7\"]\nknown_diff_reason = \"r\"\n",
        );
        write(&designs.join("syntax_svsim/top.v"), "SYNTAX_ERROR\n");
        write(&designs.join("syntax_svsim/expected.svsim.txt"), "x\n");
        // badmeta: meta.toml の誤り
        write(&designs.join("badmeta/meta.toml"), "top = 1\n");
        GenOptions {
            designs_dir: designs,
            out_dir: t.path().join("out"),
            filter: String::new(),
            mode: Mode::Golden,
            config: IcarusConfig {
                iverilog: tool(&bin, "iverilog", FAKE_IVERILOG),
                vvp: tool(&bin, "vvp", FAKE_VVP),
                generation: "-g2005".into(),
            },
        }
    }

    fn by_name<'a>(s: &'a GenSummary, n: &str) -> &'a DesignReport {
        s.reports.iter().find(|r| r.name == n).unwrap()
    }

    /// TC40 (の手元で確かめられる部分): Golden の初回モードと上書き、失敗の判定。
    #[test]
    fn golden_mode() {
        let t = TempDir::new("golden");
        let opts = setup(&t);
        let s = generate(&opts).unwrap();
        let names: Vec<_> = s.reports.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "badmeta",
                "changed",
                "ok_new",
                "ok_same",
                "syntax",
                "syntax_committed",
                "syntax_no_ref",
                "syntax_svsim"
            ]
        );
        let r = by_name(&s, "ok_new");
        assert_eq!(
            (&r.outcome, r.expected),
            (&Outcome::Ok, ExpectedState::Uncreated)
        );
        assert!(!opts.designs_dir.join("ok_new/expected.icarus.txt").exists());
        let art = fs::read_to_string(opts.out_dir.join("ok_new/expected.icarus.txt")).unwrap();
        assert_eq!(
            art,
            "hello\nargs: -n sim.vvp +x=1\ntop.v:9: $finish called at 10 (1s)\n"
        );
        let cmd = fs::read_to_string(opts.out_dir.join("ok_new/iverilog.cmd")).unwrap();
        assert!(cmd.ends_with(" -g2005 -s t -o sim.vvp top.v\n"), "{cmd}");

        let r = by_name(&s, "ok_same");
        assert_eq!(
            (&r.outcome, r.expected),
            (&Outcome::Ok, ExpectedState::Same)
        );
        let v = fs::read_to_string(opts.out_dir.join("ok_same/expected.vcd.icarus")).unwrap();
        assert!(v.starts_with("$date\n$end\n"), "{v}");

        let r = by_name(&s, "changed");
        assert_eq!(r.expected, ExpectedState::Changed);
        assert!(!r.fails_job, "差は git diff で検出する");
        let e = fs::read_to_string(opts.designs_dir.join("changed/expected.icarus.txt")).unwrap();
        assert!(e.starts_with("new\n"), "Golden は上書きする: {e}");

        let r = by_name(&s, "syntax");
        assert!(matches!(
            r.outcome,
            Outcome::CompileError(RunStatus::Exited(1))
        ));
        assert!(!r.fails_job);
        let err = fs::read_to_string(opts.out_dir.join("syntax/iverilog.stderr")).unwrap();
        assert!(err.contains("syntax error"));
        assert!(by_name(&s, "syntax_committed").fails_job);
        assert!(!by_name(&s, "syntax_no_ref").fails_job);
        assert!(by_name(&s, "syntax_svsim").fails_job);
        assert!(matches!(
            by_name(&s, "badmeta").outcome,
            Outcome::LoadError(_)
        ));

        assert!(s.failed());
        let text = fs::read_to_string(opts.out_dir.join("summary.txt")).unwrap();
        assert!(
            text.ends_with("TOTAL designs=8 errors=5 uncreated=1 changed=1 result=FAIL\n"),
            "{text}"
        );
        // 作業は設計集の外
        assert!(!opts.designs_dir.join("ok_same/dump.vcd").exists());
        assert!(!opts.designs_dir.join("ok_same/sim.vvp").exists());
    }

    /// TC40-3: Designs モードは設計集に書かず、構文エラーがあっても成功し、エラーが成果物に入る。
    #[test]
    fn designs_mode_and_filter() {
        let t = TempDir::new("designs");
        let mut opts = setup(&t);
        opts.mode = Mode::Designs;
        opts.filter = "changed, syntax_c".into();
        let s = generate(&opts).unwrap();
        let names: Vec<_> = s.reports.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["changed", "syntax_committed"]);
        assert!(!s.failed());
        let e = fs::read_to_string(opts.designs_dir.join("changed/expected.icarus.txt")).unwrap();
        assert_eq!(e, "old\n", "Designs は設計集に書かない");
        assert!(
            fs::read_to_string(opts.out_dir.join("syntax_committed/iverilog.stderr"))
                .unwrap()
                .contains("syntax error")
        );
    }

    #[test]
    fn timeout_and_missing_vcd() {
        let t = TempDir::new("hang");
        let mut opts = setup(&t);
        let d = opts.designs_dir.join("hang");
        write(&d.join("meta.toml"), "top = \"t\"\ntimeout_sec = 1\n");
        write(&d.join("top.v"), "");
        write(&d.join("out.txt"), "");
        write(&d.join("HANG"), "");
        write(&d.join("expected.icarus.txt"), "");
        let d = opts.designs_dir.join("novcd");
        write(&d.join("meta.toml"), "top = \"t\"\nvcd = \"dump.vcd\"\n");
        write(&d.join("top.v"), "");
        write(&d.join("out.txt"), "");
        opts.filter = "hang novcd".into();
        let s = generate(&opts).unwrap();
        assert_eq!(
            by_name(&s, "hang").outcome,
            Outcome::RunError(RunStatus::TimedOut)
        );
        assert!(by_name(&s, "hang").fails_job);
        assert!(matches!(by_name(&s, "novcd").outcome, Outcome::VcdError(_)));
        assert!(!by_name(&s, "novcd").fails_job);
    }

    #[test]
    fn shell_line_quotes() {
        assert_eq!(
            shell_line(
                "vvp",
                &["-n".into(), "a b".into(), "it's".into(), "+x=1".into()]
            ),
            "vvp -n 'a b' 'it'\\''s' +x=1\n"
        );
    }
}
