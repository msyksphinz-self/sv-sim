//! 決定性 (B-5。test-plan M1-TC56 の 1、2、4、5。plan.md §2.3、§6.5、CLAUDE.md §2。M1-T19)。
//!
//! 1. 全設計を `svsim run` で 2 回 (別プロセスで) 実行し、標準出力・標準エラー・VCD がバイト単位で同じ
//!    (別プロセスなので `HashMap` の反復順の違いも拾う: TC56 の 5)。VCD の `$date` は固定 (TC56 の 4)。
//! 2. `--jobs 1` と `--jobs 4` (並列パース) で、標準出力・標準エラー・VCD が同じ。
//! 3. プロセス内で 2 回実行し、終了時の `WordArena`・`FrameArena` の `content_hash` と出力が同じ。
//!    `--jobs 1` と `--jobs 4` でコンパイルしたものでも同じ。
//!
//! 実行順 (fifo / reverse / shuffle) で出力が同じことは `diff_designs` が見る (TC56 の 3)。

mod common;

use std::fs;

use svsim_difftest::designs::Design;

use common::{
    CwdGuard, compile_args, copy_tree, design_args_inproc, new_sim, par_map, run_design,
    runnable_designs,
};

/// 1 回の CLI 実行の、比べる中身 (標準出力、標準エラー、終了コード、VCD のバイト列)。
fn cli_fingerprint(
    d: &Design,
    extra: &[String],
) -> (Vec<u8>, String, Option<i32>, Option<Vec<u8>>) {
    let (work, out) = run_design(d, extra);
    assert!(
        !out.panicked() && !out.timed_out,
        "{}: {}",
        d.name,
        out.stderr
    );
    let vcd = d
        .meta
        .vcd
        .as_ref()
        .map(|f| fs::read(work.path().join(f)).unwrap_or_default());
    (out.stdout, out.stderr, out.code, vcd)
}

// TC56 の 1、4、5: 別プロセスで 2 回実行して、出力・診断・VCD がバイト単位で同じ。
#[test]
fn two_runs_give_identical_output() {
    let ds = runnable_designs();
    let bad: Vec<String> = par_map(&ds, |d| {
        let a = cli_fingerprint(d, &[]);
        let b = cli_fingerprint(d, &[]);
        (a != b).then(|| d.name.clone())
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(bad.is_empty(), "nondeterministic designs: {bad:?}");
}

// TC56 の 2: --jobs 1 と --jobs 4 で同じ。
#[test]
fn jobs_do_not_change_output() {
    let ds = runnable_designs();
    let bad: Vec<String> = par_map(&ds, |d| {
        let a = cli_fingerprint(d, &["--jobs".into(), "1".into()]);
        let b = cli_fingerprint(d, &["--jobs".into(), "4".into()]);
        (a != b).then(|| d.name.clone())
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(bad.is_empty(), "output depends on --jobs: {bad:?}");
}

// TC56 の 1、2: 終了時の content_hash (WordArena・FrameArena) が 2 回の実行で同じ、--jobs 1/4 でも同じ。
#[test]
fn content_hashes_are_deterministic() {
    let mut report = Vec::new();
    for d in runnable_designs() {
        let work = tempfile::tempdir().unwrap();
        copy_tree(&d.dir, work.path()).unwrap();
        let _cwd = CwdGuard::enter(work.path());
        let mut seen = Vec::new();
        for jobs in ["1", "4", "4"] {
            let c = compile_args(&design_args_inproc(&d, &["--jobs".into(), jobs.into()]));
            let (mut sim, sink) = new_sim(&c);
            let r = sim.run();
            seen.push((sim.content_hashes(), sink.stdout(), r.reason, r.time));
        }
        assert!(
            seen.windows(2).all(|w| w[0] == w[1]),
            "{}: content hash / output differ between runs: {:?}",
            d.name,
            seen.iter().map(|s| s.0).collect::<Vec<_>>()
        );
        report.push(format!("{} {:x?}", d.name, seen[0].0));
    }
    println!("content hashes:\n{}", report.join("\n"));
}
