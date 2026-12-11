//! 設計集の差分テスト (B-1、B-5 の順序の部分。test-plan M1-TC41、TC42、TC56 (3)。plan.md §9.3。M1-T19)。
//!
//! 設計集 (`tests/designs/<name>/`) の全設計を、cargo が作る `svsim` の実行ファイルで
//! `svsim run -top <top> [+define+..] <files> [plusargs] --sched-order=<order>` として実行し、
//! `svsim-difftest` の正規化 (§9.3) をした標準出力を比べる。
//!
//! 1. **期待出力との比較** (B-1): `--sched-order=fifo` の出力を `expected.icarus.txt` と比べる。
//!    `meta.toml` に `known_diff` がある設計は `expected.svsim.txt` と比べる ([`Design::expected`])。
//!    VCD を比べる設計 (`meta.vcd`) は、設計が書いた VCD を `expected.vcd.icarus` と比べる
//!    (信号ごとの (時刻、最終値) の列。§9.3)。
//! 2. **実行順の比較** (§6.5 規則 7、Q-11、B-5): fifo・reverse・shuffle:<seed> (seed は
//!    [`SHUFFLE_SEEDS`] = 1, 2, 3, 0xdeadbeef) の正規化した出力 (と VCD) が全部同じこと。違えば
//!    「競合の疑い」として失敗にする (設計側の競合か sv-sim の誤りかは人が切り分ける)。
//! 3. **未登録の既知の差** ([`PENDING_KNOWN_DIFF`]): Icarus と出力が違うことが分かっていて、
//!    まだ `meta.toml` の `known_diff` に書けないもの (理由は表の doc)。不一致を許し、理由を表示する。
//!    一致するようになったら表から消すよう、失敗にする。
//!
//! 実行は設計ごと・順序ごとに新しい一時ディレクトリに設計を写して行う (`$readmemh` の相対パス、
//! `$dumpfile` の出力先がそこになる)。`tests/designs` の中にはファイルを作らない。
//!
//! 結果の表は標準出力に出す (`cargo test -p svsim-cli --test diff_designs -- --nocapture` で見る)。
//! 環境変数 `SVSIM_DIFF_FILTER` (設計名の部分文字列、`,` か空白区切り) で設計を絞れる。

mod common;

use std::fmt::Write as _;
use std::fs;
use std::time::Duration;

use svsim_difftest::designs::{Design, Expected, matches_filter};
use svsim_difftest::normalize::{NormalizedOutput, compare_lines, normalize_output};
use svsim_difftest::order::{OrderRun, SHUFFLE_SEEDS, SchedOrder, compare_orders};
use svsim_difftest::vcd::{VcdTrace, compare_vcd, parse_vcd};

use common::{RunOutput, all_designs, par_map, run_design};

/// Icarus と違うことが分かっていて、まだ `meta.toml` の `known_diff` に書けない設計。
///
/// `meta.toml` の `known_diff` は `svsim-difftest` の検査 (`KNOWN_DIFF_IDS`、plan.md §12) で
/// V-8 しか受け付けず、他の ID を書くと `meta.toml` の誤りになって CI の `icarus-golden` も落ちる。また
/// `known_diff` の設計は `expected.svsim.txt` と比べる規則 (§9.3) だが、その期待出力はまだ無い。
/// そのため ID の登録 (plan.md §12 と `KNOWN_DIFF_IDS`) と `expected.svsim.txt` の作成をマネージャが
/// 決めるまで、ここで不一致を許す (M1-T19 の報告を参照)。
///
/// 理由は STATUS の決定事項ログ (2026-12-06 M1-T16 既知の差、2026-12-11 T14c/T14c レビュー) による。
struct PendingDiff {
    /// 設計名。
    design: &'static str,
    /// 提案する ID (plan.md §12 に登録する候補)。
    id: &'static str,
    /// 差の理由。
    reason: &'static str,
    /// 実行順で出力が変わることも許すか (設計側の競合と切り分け済みのもの)。その理由。
    order_race: Option<&'static str>,
}

const PENDING_KNOWN_DIFF: &[PendingDiff] = &[
    PendingDiff {
        design: "b1_recursive_func",
        id: "V-57",
        reason: "time-0 race in the design: `assign wfact = fact(k);` with `reg [3:0] k;` (no \
                 initializer) is evaluated before the initial block sets k (plan §6.5 rule 1: \
                 continuous assignments start first), so fact(X) recurses until the call-depth limit \
                 (RT0003, exit 3). Icarus runs the initial block first. V-57: does VCS evaluate \
                 continuous assignments at time 0 before initial blocks?",
        order_race: Some(
            "design race at time 0 (§4.7: the order of the continuous assignment and the initial \
             block is not defined); reverse, shuffle:1 and shuffle:2 run the initial block first and \
             match Icarus. Fix in the design: `reg [3:0] k = 4'd0;` (needs regenerating the Icarus \
             output)",
        ),
    },
    PendingDiff {
        design: "b1_static_task_repeat",
        id: "plan §5.4",
        reason: "plan §5.4 decision: the right-hand value of an intra-assignment delay \
                 (`sres = #(d) tag*100 + n;`) and the repeat count in a static task are kept per call; \
                 Icarus keeps one copy per task, so the second overlapping call overwrites the first \
                 call's pending value (Icarus 8: sres=202, sv-sim 8: sres=101, §9.4.5)",
        order_race: None,
    },
    PendingDiff {
        design: "display_formats",
        id: "V-7",
        reason: "%Nh/%Nb with N smaller than the automatic width (`%2h` of a 32-bit value, `%3b`): \
                 sv-sim pads the minimal digits to N (M0 §3.9 rule 5, M0 Q-8), Icarus prints the \
                 automatic width (00000011). V-7 (VCS check) decides",
        order_race: None,
    },
    PendingDiff {
        design: "sformat_swrite",
        id: "V-7",
        reason: "%No with N larger than the automatic width (`%5o` of 12'o7654): sv-sim pads with \
                 zeros (M0 §3.9 rule 5, M0 Q-7: `%5h` -> 000xx), Icarus pads with spaces. V-7 decides",
        order_race: None,
    },
    PendingDiff {
        design: "monitor_strobe",
        id: "Icarus SORRY",
        reason: "the expected output contains Icarus 'SORRY' lines ($monitor with expression \
                 arguments is not supported by Icarus), so the Icarus output is not a valid reference",
        order_race: None,
    },
];

/// 設計の 1 つの実行順での結果。
struct OrderResult {
    order: SchedOrder,
    out: RunOutput,
    output: NormalizedOutput,
    vcd: Option<Result<VcdTrace, String>>,
}

/// 設計 1 つの結果。
struct DesignResult {
    name: String,
    runs: Vec<OrderResult>,
    /// 期待出力との比較の問題 (空なら一致)。
    expected_problems: Vec<String>,
    /// 実行順の間の違い。
    order_problems: Vec<String>,
    /// 致命的な問題 (panic、制限時間)。既知の差でも許さない。
    fatal: Vec<String>,
    /// 未登録の既知の差の項目。
    pending: Option<&'static PendingDiff>,
    /// 期待の VCD を比べたか。
    vcd_compared: bool,
}

fn run_orders(d: &Design) -> Vec<OrderResult> {
    SchedOrder::difftest_orders()
        .into_iter()
        .map(|order| {
            let (work, out) = run_design(d, &[format!("--sched-order={}", order.cli_value())]);
            let output = normalize_output(&out.stdout_str());
            let vcd = d.meta.vcd.as_ref().map(|f| {
                let p = work.path().join(f);
                let text = fs::read_to_string(&p)
                    .map_err(|e| format!("cannot read VCD {}: {e}", p.display()))?;
                parse_vcd(&text).map_err(|e| format!("VCD {f}: {e}"))
            });
            OrderResult {
                order,
                out,
                output,
                vcd,
            }
        })
        .collect()
}

fn check_design(d: &Design) -> DesignResult {
    let runs = run_orders(d);
    let mut fatal = Vec::new();
    for r in &runs {
        if r.out.timed_out {
            fatal.push(format!(
                "{}: timed out after {} s",
                r.order,
                d.meta.timeout_sec()
            ));
        }
        if r.out.panicked() {
            fatal.push(format!("{}: panic:\n{}", r.order, r.out.stderr_head(20)));
        }
    }

    // 1. fifo の出力と期待出力 (B-1)
    let base = &runs[0];
    debug_assert_eq!(base.order, SchedOrder::Fifo);
    let mut expected_problems = Vec::new();
    match d.expected() {
        Ok(Some(exp)) => {
            if let Some(diff) = compare_lines(exp.output(), &base.output) {
                let what = match &exp {
                    Expected::Icarus(_) => "expected.icarus.txt".to_string(),
                    Expected::KnownDiff { ids, .. } => {
                        format!("expected.svsim.txt (known_diff {})", ids.join(","))
                    }
                };
                expected_problems.push(format!(
                    "stdout differs from {what}: {diff} (exit code {:?}; stderr: {})",
                    base.out.code,
                    base.out.stderr_head(5)
                ));
            }
        }
        Ok(None) => expected_problems.push("no expected output (not created yet)".into()),
        Err(e) => expected_problems.push(format!("cannot read the expected output: {e}")),
    }
    let mut vcd_compared = false;
    if let Some(p) = d.expected_vcd_path() {
        vcd_compared = true;
        let exp = fs::read_to_string(&p)
            .map_err(|e| e.to_string())
            .and_then(|t| parse_vcd(&t).map_err(|e| e.to_string()));
        match (exp, &base.vcd) {
            (Err(e), _) => expected_problems.push(format!("expected VCD unreadable: {e}")),
            (_, None) => unreachable!("meta.vcd is set when an expected VCD exists"),
            (_, Some(Err(e))) => expected_problems.push(format!("sv-sim VCD: {e}")),
            (Ok(exp), Some(Ok(got))) => {
                if let Some(diff) = compare_vcd(&exp, got) {
                    expected_problems.push(format!("VCD differs from expected.vcd.icarus: {diff}"));
                }
            }
        }
    }

    // 2. 実行順の比較 (§6.5 規則 7、Q-11)
    let order_runs: Vec<OrderRun> = runs
        .iter()
        .map(|r| OrderRun {
            order: r.order,
            output: r.output.clone(),
            vcd: r.vcd.as_ref().and_then(|v| v.as_ref().ok().cloned()),
        })
        .collect();
    let order_problems = compare_orders(&order_runs)
        .into_iter()
        .map(|s| s.to_string())
        .collect();

    let pending = PENDING_KNOWN_DIFF.iter().find(|p| p.design == d.name);
    DesignResult {
        name: d.name.clone(),
        runs,
        expected_problems,
        order_problems,
        fatal,
        pending,
        vcd_compared,
    }
}

fn selected_designs() -> Vec<Design> {
    let filter = std::env::var("SVSIM_DIFF_FILTER").unwrap_or_default();
    all_designs()
        .into_iter()
        .filter(|d| matches_filter(&d.name, &filter))
        .collect()
}

/// TC41/TC42/TC56 (3): 全設計 × 全実行順。
#[test]
fn designs_match_expected_in_every_order() {
    let designs = selected_designs();
    assert!(!designs.is_empty(), "no design selected");
    let results = par_map(&designs, check_design);

    let orders = SchedOrder::difftest_orders();
    let mut table = String::new();
    let _ = writeln!(
        table,
        "design-set difftest: {} designs x {} orders ({})",
        results.len(),
        orders.len(),
        orders
            .iter()
            .map(SchedOrder::cli_value)
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut failures = Vec::new();
    let (mut n_match, mut n_known, mut n_vcd) = (0, 0, 0);
    for r in &results {
        let exp_ok = r.expected_problems.is_empty();
        let ord_ok = r.order_problems.is_empty();
        let status = match (exp_ok, r.pending) {
            (true, None) => {
                n_match += 1;
                "MATCH"
            }
            (false, Some(_)) => {
                n_known += 1;
                "KNOWN-DIFF"
            }
            (true, Some(_)) => "XPASS",
            (false, None) => "DIFF",
        };
        if r.vcd_compared && exp_ok {
            n_vcd += 1;
        }
        let times: Vec<String> = r
            .runs
            .iter()
            .map(|x| format!("{:.2}", x.out.elapsed.as_secs_f64()))
            .collect();
        let _ = writeln!(
            table,
            "  {:<26} {:<10} orders={} vcd={} exit={:?} time[s]={}",
            r.name,
            status,
            if ord_ok { "same" } else { "DIFFER" },
            if r.vcd_compared { "yes" } else { "-" },
            r.runs[0].out.code,
            times.join("/")
        );
        if let Some(p) = r.pending {
            let _ = writeln!(table, "      known diff (pending {}): {}", p.id, p.reason);
            if let Some(why) = p.order_race
                && !ord_ok
            {
                let _ = writeln!(table, "      order-dependent (allowed): {why}");
            }
        }
        for p in &r.expected_problems {
            let _ = writeln!(table, "      {p}");
        }
        for p in &r.order_problems {
            let _ = writeln!(table, "      {p}");
        }
        if !r.fatal.is_empty() {
            failures.push(format!("{}: {}", r.name, r.fatal.join("; ")));
        }
        match (exp_ok, r.pending) {
            (false, None) => {
                failures.push(format!("{}: {}", r.name, r.expected_problems.join("; ")))
            }
            (true, Some(p)) => failures.push(format!(
                "{}: now matches the expected output; remove it from PENDING_KNOWN_DIFF ({})",
                r.name, p.id
            )),
            _ => {}
        }
        let race_allowed = r.pending.is_some_and(|p| p.order_race.is_some());
        if !ord_ok && !race_allowed {
            failures.push(format!(
                "{}: output depends on --sched-order (race suspected): {}",
                r.name,
                r.order_problems.join("; ")
            ));
        }
    }
    let total_time: Duration = results
        .iter()
        .flat_map(|r| r.runs.iter().map(|x| x.out.elapsed))
        .sum();
    let _ = writeln!(
        table,
        "summary: {n_match} match, {n_known} known diff, {} other; VCD matched in {n_vcd} designs; \
         total run time {:.1} s (debug/release as built)",
        results.len() - n_match - n_known,
        total_time.as_secs_f64()
    );
    println!("{table}");
    assert!(
        failures.is_empty(),
        "{} problem(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// 未登録の既知の差の表が設計集の実在の設計だけを指すこと、提案 ID と理由が空でないこと。
#[test]
fn pending_known_diff_table_is_consistent() {
    let names: Vec<String> = all_designs().into_iter().map(|d| d.name).collect();
    for p in PENDING_KNOWN_DIFF {
        assert!(
            names.iter().any(|x| x == p.design),
            "{} is not a design",
            p.design
        );
        assert!(
            !p.id.is_empty() && !p.reason.trim().is_empty(),
            "{}",
            p.design
        );
    }
}

/// TC56 (3): seed の一覧が test-plan の 4 個以上 (1, 2, 3, 0xdeadbeef) であること。
#[test]
fn shuffle_seeds_cover_the_test_plan() {
    for s in [1, 2, 3, 0xdead_beef] {
        assert!(SHUFFLE_SEEDS.contains(&s), "seed {s:#x}");
    }
}

/// B-1: 設計集は 30 本以上で、§9.2 の必須の 5 本 (b1 = 1..=5) と、VCD を比べる設計 5 本以上を含む。
#[test]
fn design_set_shape() {
    let ds = all_designs();
    assert!(ds.len() >= 30, "only {} designs", ds.len());
    for k in 1..=5u8 {
        assert!(
            ds.iter().any(|d| d.meta.b1 == Some(k)),
            "B-1 design ({k}) is missing"
        );
    }
    let n_vcd = ds
        .iter()
        .filter(|d| d.expected_vcd_path().is_some())
        .count();
    assert!(n_vcd >= 5, "only {n_vcd} designs compare VCD");
}
