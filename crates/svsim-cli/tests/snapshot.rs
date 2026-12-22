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
//!
//! M2 のネットの状態 (M2-TC52、DET-2) は、遅延の予約・有効な `force`・trireg の減衰の予約が残る時刻で取る
//! 3 設計で同じことを確かめる (`net_state_snapshots`)。復元先は、別の途中の状態まで進めたものも使う。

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

/// 遅延の予約 (M2-TC48 の入力。§28.16、§10.3.3)。`yo` は 130 の変化を 135 に予約する。
const DELAYS: &str = r#"module top;
  reg a, b, p, q, d, en, x1, x2; reg [3:0] s;
  wire y, y2, y3, yo; wire [3:0] v; wire #3 nd;
  and    #(2,3)   g1(y,  a, b);
  buf    #4       g2(y2, p);
  bufif1 #(1,2,3) g3(y3, d, en);
  assign #5 yo = x1 | x2;
  assign #(2,3,4) v = s;
  assign #2 nd = q;
  always @(y)  $display("%0t y=%b",  $time, y);
  always @(y2) $display("%0t y2=%b", $time, y2);
  always @(y3) $display("%0t y3=%b", $time, y3);
  always @(yo) $display("%0t yo=%b", $time, yo);
  always @(v)  $display("%0t v=%b",  $time, v);
  always @(nd) $display("%0t nd=%b", $time, nd);
  initial begin
    a = 0; b = 0; p = 0; q = 0; d = 1; en = 0; x1 = 0; x2 = 0; s = 4'b0000;
    #10 a = 1; b = 1; #10 b = 0; #10 b = 1'bx; #10 b = 0;   // 10, 20, 30, 40
    #10 p = 1; #2 p = 0; #8 p = 1; #5 p = 0;                // 50, 52, 60, 65
    #15 q = 1; #10 q = 0;                                   // 80, 90
    #10 en = 1; #10 en = 0; #10 en = 1'bx;                  // 100, 110, 120
    #10 x1 = 1; #2 x2 = 1; #8 x1 = 0; x2 = 0; #2 x1 = 1;    // 130, 132, 140, 142
    #18 s = 4'b0001; #10 s = 4'b0000; #10 s = 4'bzzzz; #10 s = 4'b0x01;
    #20 $finish;
  end
endmodule
"#;

/// 有効な `force`・`assign` (§10.6)。2〜9 の間、右辺の `b` を追いかける。
const FORCE: &str = r#"module top;
  reg a, b; wire w; assign w = a; reg [3:0] r;
  initial begin
    a = 0; b = 0; r = 0;
    #2 force w = b; assign r = {4{b}};
    #4 b = 1; #1 $display("%0t %b %h", $time, w, r);        // 6, 7
    #2 b = 0; #1 $display("%0t %b %h", $time, w, r);        // 9, 10
    #1 release w; deassign r; a = 1;                        // 11
    #1 $display("%0t %b %h", $time, w, r);
    #1 $finish;
  end
endmodule
"#;

/// trireg の保持と減衰の予約 (§6.6.4、§28.16.2)。100 に保持に入り、150 に減衰する。
const TRIREG: &str = r#"module top;
  reg en, d; trireg #(0,0,50) t; assign t = en ? d : 1'bz;
  trireg u; assign u = en ? d : 1'bz;
  wire f; assign f = 1'b0; reg b;
  always @(t) $display("%0t t=%b %v", $time, t, t);
  initial begin
    en = 1; d = 1; b = 0;
    #100 en = 0;
    #10 force f = b; #20 b = 1;                             // 110, 130
    #10 $display("%0t %b %v %b", $time, u, u, f);
    #30 $display("%0t %b %b", $time, t, u); release f;      // 170
    #1 $display("%b", f);
    #5 $finish;
  end
endmodule
"#;

// M2-TC52 (DET-2)
#[test]
fn net_state_snapshots() {
    // (名前, ソース, T, 出力に必ずある行 (T より後に決まる状態))
    let cases: [(&str, &str, &[u64], &[&str]); 3] = [
        (
            "delays",
            DELAYS,
            &[11, 51, 63, 101, 131, 141, 161],
            &["135 yo=1"],
        ),
        (
            "force",
            FORCE,
            &[1, 2, 4, 6, 8],
            &["7 1 f", "10 0 0", "12 1 0"],
        ),
        (
            "trireg",
            TRIREG,
            &[50, 105, 120, 149, 150],
            &["150 t=x MeX", "140 1 Me1 1", "170 x 1"],
        ),
    ];
    for (name, src, times, want) in cases {
        let work = tempfile::tempdir().unwrap();
        std::fs::write(work.path().join("t.v"), src).unwrap();
        let _cwd = CwdGuard::enter(work.path());
        let c = compile_args(&["t.v".to_string()]);
        let (mut full, full_sink) = new_sim(&c);
        let end = full.run();
        let full_out = full_sink.stdout();
        let text = String::from_utf8_lossy(&full_out).into_owned();
        for w in want {
            assert!(text.lines().any(|l| l == *w), "{name}: no {w:?} in\n{text}");
        }
        for &t in times {
            let (mut s1, sink1) = new_sim(&c);
            assert!(s1.run_until(t).is_paused(), "{name} T={t}");
            let before = sink1.stdout().len();
            let snap = s1.snapshot();
            assert!(snap.sched() == s1.sched(), "{name} T={t}: snapshot");
            // (a) そのまま最後まで。
            assert_eq!(s1.run(), end, "{name} T={t}");
            assert_eq!(sink1.stdout(), full_out, "{name} T={t}");
            // (b) 復元して最後まで。復元先は作った直後のものと、別の時刻まで進めたもの。
            for from in [None, Some(t / 2), Some(t + 3)] {
                let (mut s2, sink2) = new_sim(&c);
                if let Some(f) = from {
                    assert!(s2.run_until(f).is_paused());
                }
                let skip = sink2.stdout().len();
                s2.restore(&snap);
                let at = format!("{name} T={t} restored into {from:?}");
                assert!(s2.sched() == snap.sched(), "{at}: SchedState");
                assert_eq!(s2.content_hashes(), snap.content_hashes(), "{at}");
                assert_eq!(s2.run(), end, "{at}");
                assert_eq!(
                    String::from_utf8_lossy(&sink2.stdout()[skip..]),
                    String::from_utf8_lossy(&full_out[before..]),
                    "{at}"
                );
                assert_eq!(s2.content_hashes(), full.content_hashes(), "{at}");
                assert!(s2.sched() == full.sched(), "{at}: SchedState at the end");
            }
        }
    }
}
