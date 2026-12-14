//! `svsim-corpus` コマンド (`cargo corpus <subcmd>`)。plan.md §7.5。
//!
//! - `list`: マニフェストのエントリの一覧
//! - `fetch [NAME...] [--offline] [--force-unlock]`: 取得 (名前を省略すると全部)
//! - `discover NAME [--json] [--strict] [--expect-count N]`: ケースを列挙し、件数とメタデータの統計を
//!   表示する (M0-T13)。`--strict` は解析エラーか警告が 1 件でもあれば、`--expect-count N` はケース数が
//!   N でなければ、表示のあとで終了コード 1 にする (M1 plan.md §8.6、M1-T21。CI で使う)
//! - `run NAME [--out DIR] [--jobs N] [--filter S]...`: 段階評価を実行し、`results.jsonl` と
//!   `summary.json` を書く (M0-T13)。`--jobs` で並列に評価し (結果はジョブ数に依らない)、`--filter` で
//!   ID が S を含むケースだけを評価する (M1-T21)
//!   M1-T7 で Preprocess/Parse、M1-T18 で Elaborate/Simulate の runner ([`runners`]) を登録した。`summary.json` には段階判定の集計と、
//!   既定のマニフェストの隣の `corpus/subsets/<NAME>-<規則>.txt` があれば部分集合ごとの集計も入れる
//! - `subset NAME --rule RULE [--explain]`: 規則に合うケースの ID を 1 行に 1 つ出す (M1 plan.md §8.3。
//!   規則 `m1` は M1-T7 の [`runners::M1Rule`]。M1-T31 で構文の判定を足した)。`--explain` は代わりに、
//!   外したケースを `<ID>\t<理由>` の形で出す (M1-T31)
//!
//! `discover` と `run` はネットワークに出ない。取得していなければエラー (終了コード 1) にする。
//! `run` はケースが失敗しても 0 以外にしない (計測用のため。plan.md §7.5)。
//!
//! 終了コード (plan.md §12 Q-18): 0 = 成功、1 = 実行時のエラー (取得の失敗、マニフェストが
//! 見つからない・読めない・誤っている等)、2 = 使い方の誤り (clap の引数エラー、存在しないエントリ名)。

#![forbid(unsafe_code)]

mod runners;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use svsim_corpus::discover::{self, Discovery};
use svsim_corpus::fetch::{self, FetchOptions, FetchStatus};
use svsim_corpus::manifest::ManifestOptions;
use svsim_corpus::report::{self, Summary};
use svsim_corpus::stage::RunEnv;
use svsim_corpus::subset::{self, SubsetRule};
use svsim_corpus::{Error, Manifest, cache, manifest};

/// sv-sim test corpus manager.
#[derive(Debug, Parser)]
#[command(name = "svsim-corpus", version)]
struct Cli {
    /// Additional manifest file(s), read after the default `corpus/manifest.toml`.
    #[arg(long = "manifest", value_name = "PATH", global = true)]
    manifests: Vec<PathBuf>,

    /// Allow `file://` sources in manifests and fetches (for tests only).
    #[arg(long, hide = true, global = true)]
    allow_file_protocol: bool,

    #[command(subcommand)]
    command: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// List manifest entries.
    List,
    /// Fetch corpora into the cache ($SVSIM_CORPUS_CACHE or ~/.cache/svsim/corpus).
    Fetch {
        /// Entry names (all entries if omitted).
        names: Vec<String>,
        /// Do not access the network; fail if an entry is not cached.
        #[arg(long)]
        offline: bool,
        /// Remove an existing lock even if its owner seems to be alive.
        #[arg(long)]
        force_unlock: bool,
    },
    /// Enumerate the test cases of a fetched corpus and show statistics.
    Discover {
        /// Entry name.
        name: String,
        /// Print the statistics and all cases as JSON.
        #[arg(long)]
        json: bool,
        /// Exit with status 1 if any file could not be analyzed or produced a warning.
        #[arg(long)]
        strict: bool,
        /// Exit with status 1 unless exactly N cases are found.
        #[arg(long, value_name = "N")]
        expect_count: Option<usize>,
    },
    /// Run the staged evaluation and write results.jsonl and summary.json.
    Run {
        /// Entry name.
        name: String,
        /// Output directory (default: target/corpus-results/<NAME>/).
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// Number of worker threads (0 = number of available CPUs). Results do not depend on it.
        #[arg(long, short = 'j', value_name = "N", default_value_t = 0)]
        jobs: usize,
        /// Only run cases whose ID contains this string (repeatable; a case matching any is run).
        #[arg(long, value_name = "SUBSTRING")]
        filter: Vec<String>,
    },
    /// Print the IDs of the cases selected by a subset rule, one per line.
    Subset {
        /// Entry name.
        name: String,
        /// Subset rule.
        #[arg(long, value_enum)]
        rule: RuleArg,
        /// Print the excluded cases with the reason (`<ID>\t<reason>`) instead of the selected IDs.
        #[arg(long)]
        explain: bool,
    },
}

/// `subset --rule` の値。
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum RuleArg {
    /// M1 subset: no SystemVerilog-only keywords, operators or `'0`-style literals, no
    /// SystemVerilog syntax that the parser reports as UN0001; no UVM
    /// (docs/milestones/M1/plan.md §8.3).
    M1,
}

/// 規則の名前から規則を作る。
fn make_rule(rule: RuleArg) -> Result<Box<dyn SubsetRule>, Failure> {
    match rule {
        RuleArg::M1 => Ok(Box::new(runners::M1Rule)),
    }
}

/// 部分集合の一覧のディレクトリ (`<repo>/corpus/subsets`。既定のマニフェストの隣)。
fn subsets_dir(default_manifest: Option<&Path>) -> Option<PathBuf> {
    default_manifest
        .and_then(|m| m.parent())
        .map(|corpus| corpus.join("subsets"))
}

/// `<dir>/<entry>-<規則>.txt` を読む (規則の名前の順)。規則の名前は英数字と `_` だけ。1 行に 1 つのケース ID (空行と `#` の行は無視)。
fn load_subsets(dir: &Path, entry: &str) -> Result<Vec<(String, BTreeSet<String>)>, Error> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    let prefix = format!("{entry}-");
    let mut names: Vec<(String, PathBuf)> = rd
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let rule = name.strip_prefix(&prefix)?.strip_suffix(".txt")?;
            // 規則の名前は英数字と `_` だけ (`-` を含まない)。エントリ `sv` に `sv-tests-m1.txt` が
            // 当たらないように (`sv-` の後が `tests-m1` になり `-` を含むので除かれる)
            let valid =
                !rule.is_empty() && rule.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            valid.then(|| (rule.to_string(), e.path()))
        })
        .collect();
    names.sort();
    for (rule, path) in names {
        let text = std::fs::read_to_string(&path).map_err(|e| Error::io(&path, e))?;
        let ids = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_string)
            .collect();
        out.push((rule, ids));
    }
    Ok(out)
}

/// `--jobs` の値を実際のスレッド数にする (0 は使える CPU の数)。
fn effective_jobs(jobs: usize) -> usize {
    if jobs == 0 {
        std::thread::available_parallelism().map_or(1, usize::from)
    } else {
        jobs
    }
}

/// 実行時のエラー (終了コード 1) と使い方の誤り (終了コード 2) を分ける。
enum Failure {
    Runtime(Error),
    Usage(String),
}

impl From<Error> for Failure {
    fn from(e: Error) -> Failure {
        match e {
            Error::UnknownEntry(_) => Failure::Usage(e.to_string()),
            e => Failure::Runtime(e),
        }
    }
}

fn main() -> ExitCode {
    // clap は使い方の誤りで終了コード 2 を返す
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(Failure::Runtime(e)) => {
            eprintln!("svsim-corpus: error: {e}");
            ExitCode::from(1)
        }
        Err(Failure::Usage(msg)) => {
            eprintln!("svsim-corpus: error: {msg}");
            ExitCode::from(2)
        }
    }
}

fn load_manifest(extra: &[PathBuf], opts: ManifestOptions) -> Result<Manifest, Failure> {
    load_manifest_from(manifest::default_manifest_path(), extra, opts)
}

/// 既定のマニフェスト (見つかった場合) と `--manifest` の指定を読み込む。
///
/// どちらも無ければ実行時のエラー (終了コード 1。Q-18: 環境やファイルの問題)。
fn load_manifest_from(
    default: Option<PathBuf>,
    extra: &[PathBuf],
    opts: ManifestOptions,
) -> Result<Manifest, Failure> {
    let mut paths = Vec::new();
    paths.extend(default);
    paths.extend(extra.iter().cloned());
    if paths.is_empty() {
        return Err(Failure::Runtime(Error::Other(format!(
            "no manifest found ({} was not found; use --manifest)",
            manifest::DEFAULT_MANIFEST_REL
        ))));
    }
    Ok(Manifest::load_files_with(&paths, opts)?)
}

/// 名前で選ぶ。省略時は全部。知らない名前は使い方の誤り。
fn select<'m>(m: &'m Manifest, names: &[String]) -> Result<Vec<&'m manifest::Entry>, Failure> {
    if names.is_empty() {
        return Ok(m.entries.iter().collect());
    }
    names
        .iter()
        .map(|n| {
            m.get(n)
                .ok_or_else(|| Error::UnknownEntry(n.clone()).into())
        })
        .collect()
}

fn run(cli: Cli) -> Result<ExitCode, Failure> {
    let mopts = ManifestOptions {
        allow_file_urls: cli.allow_file_protocol,
    };
    let m = load_manifest(&cli.manifests, mopts)?;
    match cli.command {
        Cmd::List => {
            let root = cache::cache_root_from_env().ok();
            for e in &m.entries {
                let status = match &root {
                    Some(r) if fetch::cached_checkout(e, r).is_some() => "cached",
                    Some(_) => "not-cached",
                    None => "unknown",
                };
                println!(
                    "{}\t{}\t{}\t{}",
                    e.name, e.source.rev, status, e.description
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Discover {
            name,
            json,
            strict,
            expect_count,
        } => {
            let (entry, checkout, disc) = discover_named(&m, &name)?;
            print_diagnostics(&disc);
            let stats = disc.stats();
            if json {
                // チェックアウトの絶対パスは標準出力の JSON に入れない (キャッシュの場所に依らない
                // 出力にするため)。場所は標準エラー出力に出す。
                eprintln!("svsim-corpus: checkout: {}", checkout.display());
                let text = discover_json(entry, &disc)?;
                println!("{text}");
            } else {
                println!(
                    "{}: {} cases ({} should_fail, {} warnings, {} errors)",
                    entry.name, stats.total, stats.should_fail, stats.warnings, stats.errors
                );
                println!("  by target:");
                for (s, n) in &stats.by_target {
                    println!("    {s}: {n}");
                }
                println!("  by :type:");
                for (t, n) in &stats.by_type {
                    println!("    {t}: {n}");
                }
                println!("  metadata keys:");
                for (k, n) in &stats.keys {
                    println!("    {k}: {n}");
                }
            }
            let problems = check_discovery(&stats, strict, expect_count);
            for p in &problems {
                eprintln!("svsim-corpus: error: {}: {p}", entry.name);
            }
            Ok(if problems.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Cmd::Run {
            name,
            out,
            jobs,
            filter,
        } => {
            let (entry, checkout, disc) = discover_named(&m, &name)?;
            print_diagnostics(&disc);
            let all = disc.cases.len();
            let cases = discover::filter_cases(disc.cases, &filter);
            if !filter.is_empty() {
                println!("filter: {} of {all} cases selected", cases.len());
            }
            // Preprocess〜Simulate の runner (Compare は NotImplemented)。UVM とアダプタの Skipped の印は
            // pipeline() の中で扱う (M1-T18)
            let pipeline = runners::pipeline();
            let env = RunEnv {
                checkout_dir: checkout,
            };
            let results = pipeline.run_all_jobs(&cases, &env, effective_jobs(jobs));
            let mut summary = Summary::new(&entry.name, &entry.source.rev, &results);
            if let Some(dir) = subsets_dir(manifest::default_manifest_path().as_deref()) {
                for (rule, ids) in load_subsets(&dir, &entry.name)? {
                    summary.add_subset(&rule, &ids, &results);
                }
            }
            let out = out.unwrap_or_else(|| {
                report::default_out_dir(manifest::default_manifest_path().as_deref(), &entry.name)
            });
            report::write_results(&out, &summary, &results)?;
            for line in summary.lines() {
                println!("{line}");
            }
            println!("results: {}", out.display());
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Subset {
            name,
            rule,
            explain,
        } => {
            // 知らないエントリ名 (使い方の誤り、2) を、未実装の規則 (1) より先に検査する
            if m.get(&name).is_none() {
                return Err(Error::UnknownEntry(name).into());
            }
            let rule = make_rule(rule)?;
            let (_, checkout, disc) = discover_named(&m, &name)?;
            print_diagnostics(&disc);
            let env = RunEnv {
                checkout_dir: checkout,
            };
            let stdout = std::io::stdout().lock();
            if explain {
                // 外したケースと理由 (M1 plan.md §8.3。外したケースの検算用。M1-T31)
                let excluded = subset::explain(rule.as_ref(), &disc.cases, &env)?;
                subset::write_reasons(stdout, &excluded)
                    .map_err(|e| Failure::Runtime(Error::Other(format!("stdout: {e}"))))?;
                eprintln!(
                    "svsim-corpus: {}: {} of {} cases excluded by rule `{}`",
                    name,
                    excluded.len(),
                    disc.cases.len(),
                    rule.name()
                );
                return Ok(ExitCode::SUCCESS);
            }
            let selected = subset::select(rule.as_ref(), &disc.cases, &env)?;
            subset::write_ids(stdout, &selected)
                .map_err(|e| Failure::Runtime(Error::Other(format!("stdout: {e}"))))?;
            eprintln!(
                "svsim-corpus: {}: {} of {} cases selected by rule `{}`",
                name,
                selected.len(),
                disc.cases.len(),
                rule.name()
            );
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Fetch {
            names,
            offline,
            force_unlock,
        } => {
            let entries = select(&m, &names)?;
            let mut opts = FetchOptions::new(cache::cache_root_from_env()?);
            opts.offline = offline;
            opts.force_unlock = force_unlock;
            opts.allow_file_protocol = cli.allow_file_protocol;
            let mut failed = 0usize;
            for e in entries {
                match fetch::fetch_entry(e, &opts) {
                    Ok(o) => {
                        let what = match o.status {
                            FetchStatus::Cached => "cached",
                            FetchStatus::Fetched => "fetched",
                        };
                        println!(
                            "{}: {what} {} -> {}",
                            e.name,
                            e.source.rev,
                            o.checkout_dir.display()
                        );
                    }
                    Err(err) => {
                        failed += 1;
                        eprintln!("svsim-corpus: error: {}: {err}", e.name);
                    }
                }
            }
            Ok(if failed == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
    }
}

/// 名前のエントリを、取得済みのチェックアウトから列挙する (ネットワークに出ない)。
fn discover_named<'m>(
    m: &'m Manifest,
    name: &str,
) -> Result<(&'m manifest::Entry, PathBuf, Discovery), Failure> {
    let entry = m
        .get(name)
        .ok_or_else(|| Failure::from(Error::UnknownEntry(name.to_string())))?;
    let root = cache::cache_root_from_env()?;
    let checkout = fetch::cached_checkout(entry, &root).ok_or_else(|| {
        Failure::Runtime(Error::NotFetched {
            name: entry.name.clone(),
            path: cache::CacheLayout::new(&root, &entry.name, &entry.source.rev).checkout_dir,
        })
    })?;
    let disc = discover::discover_entry(entry, &checkout)?;
    Ok((entry, checkout, disc))
}

/// `discover --json` の出力。チェックアウトの場所 (絶対パス) は含めない。
/// ケースのパスはチェックアウトからの相対パスなので、出力はキャッシュの場所に依らない。
fn discover_json(entry: &manifest::Entry, disc: &Discovery) -> Result<String, Failure> {
    let v = serde_json::json!({
        "entry": entry.name,
        "rev": entry.source.rev,
        "stats": disc.stats(),
        "warnings": disc.warnings,
        "errors": disc.errors,
        "cases": disc.cases,
    });
    serde_json::to_string_pretty(&v).map_err(|e| Failure::Runtime(Error::Other(e.to_string())))
}

/// `discover --strict` / `--expect-count` の検査。問題の説明を返す (空なら合格)。
fn check_discovery(
    stats: &discover::DiscoverStats,
    strict: bool,
    expect_count: Option<usize>,
) -> Vec<String> {
    let mut out = Vec::new();
    if strict && stats.errors > 0 {
        out.push(format!(
            "--strict: {} file(s) could not be analyzed",
            stats.errors
        ));
    }
    if strict && stats.warnings > 0 {
        out.push(format!("--strict: {} warning(s)", stats.warnings));
    }
    if let Some(n) = expect_count
        && stats.total != n
    {
        out.push(format!(
            "--expect-count: expected {n} cases, found {}",
            stats.total
        ));
    }
    out
}

/// 列挙の警告とエラーを標準エラー出力に出す。
fn print_diagnostics(d: &Discovery) {
    for w in &d.warnings {
        eprintln!("svsim-corpus: warning: {}: {}", w.path.display(), w.message);
    }
    for e in &d.errors {
        eprintln!("svsim-corpus: error: {}: {}", e.path.display(), e.message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Q-18: マニフェストが見つからないのは実行時のエラー (終了コード 1)
    #[test]
    fn missing_manifest_is_runtime_error() {
        match load_manifest_from(None, &[], ManifestOptions::default()) {
            Err(Failure::Runtime(e)) => assert!(e.to_string().contains("no manifest found")),
            Err(Failure::Usage(m)) => panic!("expected runtime error, got usage error: {m}"),
            Ok(_) => panic!("expected an error"),
        }
    }

    // Q-18: 読めないマニフェストも実行時のエラー
    #[test]
    fn unreadable_manifest_is_runtime_error() {
        let r = load_manifest_from(
            None,
            &[PathBuf::from("/nonexistent/manifest.toml")],
            ManifestOptions::default(),
        );
        assert!(matches!(r, Err(Failure::Runtime(Error::Io { .. }))));
    }

    // M1 plan.md §8.6: discover --strict / --expect-count
    #[test]
    fn strict_and_expect_count() {
        let stats = |total, warnings, errors| discover::DiscoverStats {
            total,
            warnings,
            errors,
            ..Default::default()
        };
        assert!(check_discovery(&stats(3, 0, 0), true, Some(3)).is_empty());
        // --strict が無ければ警告・エラーは問題にしない
        assert!(check_discovery(&stats(3, 2, 1), false, None).is_empty());
        let p = check_discovery(&stats(3, 2, 0), true, None);
        assert_eq!(p.len(), 1);
        assert!(p[0].contains("2 warning"), "{p:?}");
        let p = check_discovery(&stats(3, 0, 1), true, None);
        assert_eq!(p.len(), 1);
        assert!(p[0].contains("1 file(s)"), "{p:?}");
        let p = check_discovery(&stats(1027, 0, 0), false, Some(1028));
        assert_eq!(p, ["--expect-count: expected 1028 cases, found 1027"]);
        assert_eq!(check_discovery(&stats(2, 1, 1), true, Some(3)).len(), 3);
    }

    #[test]
    fn jobs_zero_means_available_cpus() {
        assert!(effective_jobs(0) >= 1);
        assert_eq!(effective_jobs(3), 3);
    }

    // M1-T7: 規則 m1 は実装済み
    #[test]
    fn m1_rule_is_available() {
        let r = make_rule(RuleArg::M1).ok().unwrap();
        assert_eq!(r.name(), "m1");
    }

    #[test]
    fn subsets_are_loaded_by_entry_prefix() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("sv-tests-m1.txt"), "a/x.sv\n\n# c\na/y.sv\n").unwrap();
        std::fs::write(d.path().join("other-m1.txt"), "z\n").unwrap();
        std::fs::write(d.path().join("sv-tests-m1.md"), "z\n").unwrap();
        let v = load_subsets(d.path(), "sv-tests").unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, "m1");
        assert_eq!(v[0].1.len(), 2);
        assert!(
            load_subsets(&d.path().join("nope"), "x")
                .unwrap()
                .is_empty()
        );
        // 接頭辞が別のエントリに当たらない (エントリ `sv` に sv-tests-m1.txt は当たらない)
        assert!(load_subsets(d.path(), "sv").unwrap().is_empty());
        std::fs::write(d.path().join("sv-m1.txt"), "q\n").unwrap();
        let v = load_subsets(d.path(), "sv").unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, "m1");
        assert_eq!(
            subsets_dir(Some(Path::new("/r/corpus/manifest.toml"))),
            Some(PathBuf::from("/r/corpus/subsets"))
        );
    }

    // Q-18: 存在しないエントリ名は使い方の誤り (終了コード 2)
    #[test]
    fn unknown_entry_is_usage_error() {
        let m = Manifest::default();
        assert!(matches!(
            select(&m, &["nope".to_string()]),
            Err(Failure::Usage(_))
        ));
    }
}
