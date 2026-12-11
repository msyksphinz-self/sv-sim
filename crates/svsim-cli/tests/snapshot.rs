//! スナップショット (B-9。test-plan M1-TC64。plan.md §2.3、§6.2。M1-T19)。
//!
//! 設計集のうち 6 本 (fork/join と automatic タスクを含むもの 3 本: `b1_auto_task_concurrent`、
//! `b1_auto_task_fork`、`fork_join`。他に `$monitor`/`$strobe` の状態を持つ `monitor_strobe`、seed なしの
//! `$random` の状態を持つ `random_seed`、メモリと NBA の `fifo_sync`) について、途中の時刻 T で
//!
//! 1. `run_until(T)` → `snapshot` → `run` で最後まで (出力 O1。T 以降の部分を O1' とする)、
//! 2. 別の `Simulation` を作って `restore` → `run` (出力 O2)、
//! 3. 同じスナップショットからもう 1 度 `restore` → `run` (出力 O3)
//!
//! を行い、O1' = O2 = O3、`restore` 直後の `content_hash` がスナップショットのものと同じこと、終了時の
//! `content_hash` も同じことを確かめる。T は最後の時刻の 1/8〜7/8 の 7 点 (fork の子・automatic の
//! フレームが生きている時刻を含むことも確かめる)。VCD は比べない (R-25)。

mod common;

use svsim_difftest::designs::Design;

use common::{CwdGuard, compile_args, copy_tree, design, design_args_inproc, new_sim};

/// B-9 の対象 (設計名、automatic のフレームが生きている T があるはずか)。
const DESIGNS: &[(&str, bool)] = &[
    ("b1_auto_task_concurrent", true),
    ("b1_auto_task_fork", true),
    ("fork_join", false),
    ("monitor_strobe", false),
    ("random_seed", false),
    ("fifo_sync", false),
];

fn check(d: &Design, needs_live_frames: bool) -> String {
    let work = tempfile::tempdir().unwrap();
    copy_tree(&d.dir, work.path()).unwrap();
    let _cwd = CwdGuard::enter(work.path());
    let c = compile_args(&design_args_inproc(d, &[]));

    // 参照: 最後まで通しで実行
    let (mut full, full_sink) = new_sim(&c);
    let end = full.run();
    let full_out = full_sink.stdout();
    let end_hash = full.content_hashes();
    assert!(end.time > 0, "{}: ends at time 0", d.name);

    let mut live_seen = false;
    let mut max_threads = 0;
    for k in 1..8u64 {
        let t = end.time * k / 8;
        let (mut s1, sink1) = new_sim(&c);
        let r = s1.run_until(t);
        assert!(r.is_paused(), "{} T={t}: {r:?}", d.name);
        let before = sink1.stdout().len();
        let snap = s1.snapshot();
        assert_eq!(snap.time(), s1.now());
        assert_eq!(snap.content_hashes(), s1.content_hashes());
        live_seen |= s1.frames().live_words() > 0;
        max_threads = max_threads.max(s1.sched().live_threads());

        let r1 = s1.run();
        let o1 = sink1.stdout();
        assert_eq!(o1, full_out, "{} T={t}: pausing changed the output", d.name);
        assert_eq!(r1, end, "{} T={t}", d.name);
        assert_eq!(s1.content_hashes(), end_hash, "{} T={t}", d.name);
        let tail = &o1[before..];

        for round in 0..2 {
            let (mut s2, sink2) = new_sim(&c);
            s2.restore(&snap);
            assert_eq!(
                s2.content_hashes(),
                snap.content_hashes(),
                "{} T={t} round {round}: hash right after restore",
                d.name
            );
            let r2 = s2.run();
            assert_eq!(
                String::from_utf8_lossy(&sink2.stdout()),
                String::from_utf8_lossy(tail),
                "{} T={t} round {round}: output after restore",
                d.name
            );
            assert_eq!(r2, end, "{} T={t} round {round}", d.name);
            assert_eq!(
                s2.content_hashes(),
                end_hash,
                "{} T={t} round {round}",
                d.name
            );
        }
    }
    if needs_live_frames {
        assert!(
            live_seen,
            "{}: no snapshot was taken while an automatic frame was alive",
            d.name
        );
    }
    format!(
        "{}: end time {}, 7 snapshots, live frames seen = {live_seen}, max live threads = {max_threads}",
        d.name, end.time
    )
}

// TC64 (B-9)
#[test]
fn snapshot_restore_rerun_matches() {
    let mut lines = Vec::new();
    for (name, live) in DESIGNS {
        lines.push(check(&design(name), *live));
    }
    println!("{}", lines.join("\n"));
}
