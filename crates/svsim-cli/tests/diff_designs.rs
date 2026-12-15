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
//! 3. **既知の差** (`meta.toml` の `known_diff`、M1-T26): fifo の出力を `expected.svsim.txt` と比べ、
//!    `svsim_exit_code` があれば fifo の終了コードも比べる。fifo の出力が `expected.icarus.txt` と
//!    一致するようになったら、`known_diff` を消すよう失敗にする。
//! 4. **実行順の依存を許す設計** (`meta.toml` の `order_dependent = true`、設計側の競合で切り分け済み):
//!    実行順の間の違いを許すが、各実行順の出力は `expected.svsim.txt` か `expected.icarus.txt` の
//!    どちらかと一致しなければならない。全実行順で同じになったら、印を消すよう失敗にする。
//!
//! 終了コードは、`svsim_exit_code` を書いた設計の fifo の実行だけで比べる (Icarus の終了コードとは
//! 比べない。plan.md §9.3)。panic と制限時間切れは、どの設計・どの実行順でも失敗にする。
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
    /// 実行順の依存を許した (order_dependent) 場合の、実行順ごとの一致先の説明。
    order_notes: Vec<String>,
    /// `known_diff` の設計か。
    known_diff: bool,
    /// `svsim_pending` (sv-sim がまだ実行できない設計) のマイルストーン名。
    pending: Option<String>,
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

    // 3. 既知の差 (known_diff): 終了コードと、Icarus と一致するようになったか
    let known_diff = !d.meta.known_diff.is_empty();
    let icarus = match d.icarus_expected() {
        Ok(x) => x,
        Err(e) => {
            expected_problems.push(format!("cannot read expected.icarus.txt: {e}"));
            None
        }
    };
    if let Some(code) = d.meta.svsim_exit_code
        && base.out.code != Some(i32::from(code))
    {
        expected_problems.push(format!(
            "exit code {:?} differs from svsim_exit_code = {code} (stderr: {})",
            base.out.code,
            base.out.stderr_head(5)
        ));
    }
    if known_diff
        && let Some(ic) = &icarus
        && compare_lines(ic, &base.output).is_none()
    {
        expected_problems.push(format!(
            "now matches expected.icarus.txt; remove known_diff {} from meta.toml",
            d.meta.known_diff.join(",")
        ));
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
    let mut order_problems: Vec<String> = compare_orders(&order_runs)
        .into_iter()
        .map(|s| s.to_string())
        .collect();
    let mut order_notes = Vec::new();
    if d.meta.order_dependent {
        // 4. 順序の依存を許す設計: 違いは許すが、各実行順は期待出力のどれかと一致すること
        let svsim_exp = match d.expected() {
            Ok(Some(e @ Expected::KnownDiff { .. })) => Some(e.output().clone()),
            _ => None,
        };
        let mut unexplained = Vec::new();
        for r in &runs {
            let which = if svsim_exp
                .as_ref()
                .is_some_and(|e| compare_lines(e, &r.output).is_none())
            {
                "expected.svsim.txt"
            } else if icarus
                .as_ref()
                .is_some_and(|e| compare_lines(e, &r.output).is_none())
            {
                "expected.icarus.txt"
            } else {
                unexplained.push(r.order.to_string());
                "NONE"
            };
            order_notes.push(format!("{}={which}", r.order));
        }
        if order_problems.is_empty() {
            order_problems.push(
                "order_dependent = true but every --sched-order gives the same output; remove \
                 order_dependent from meta.toml"
                    .into(),
            );
        } else if unexplained.is_empty() {
            order_problems.clear();
        } else {
            order_problems.push(format!(
                "order_dependent: the output of {} matches neither expected.svsim.txt nor \
                 expected.icarus.txt",
                unexplained.join(", ")
            ));
        }
    }

    DesignResult {
        name: d.name.clone(),
        runs,
        expected_problems,
        order_problems,
        fatal,
        order_notes,
        known_diff,
        pending: d.meta.svsim_pending.clone(),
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
    let (mut n_match, mut n_known, mut n_vcd, mut n_pending) = (0, 0, 0, 0);
    for r in &results {
        let exp_ok = r.expected_problems.is_empty();
        let ord_ok = r.order_problems.is_empty();
        // sv-sim がまだ実行できない設計 (`svsim_pending`): 不一致を失敗にしない。一致したら消させる。
        if let Some(m) = &r.pending {
            if exp_ok && ord_ok && r.fatal.is_empty() {
                failures.push(format!(
                    "{}: now matches in every order; remove svsim_pending = \"{m}\" from meta.toml",
                    r.name
                ));
            } else {
                n_pending += 1;
                let _ = writeln!(table, "  {:<26} PENDING({m})", r.name);
                if !r.fatal.is_empty() {
                    failures.push(format!("{}: {}", r.name, r.fatal.join("; ")));
                }
                continue;
            }
        }
        let status = match (exp_ok, r.known_diff) {
            (true, false) => {
                n_match += 1;
                "MATCH"
            }
            (true, true) => {
                n_known += 1;
                "KNOWN-DIFF"
            }
            (false, _) => "DIFF",
        };
        if r.vcd_compared && exp_ok {
            n_vcd += 1;
        }
        let times: Vec<String> = r
            .runs
            .iter()
            .map(|x| format!("{:.2}", x.out.elapsed.as_secs_f64()))
            .collect();
        let order_state = match (ord_ok, r.order_notes.is_empty()) {
            (true, true) => "same",
            (true, false) => "allowed",
            (false, _) => "DIFFER",
        };
        let _ = writeln!(
            table,
            "  {:<26} {:<10} orders={} vcd={} exit={:?} time[s]={}",
            r.name,
            status,
            order_state,
            if r.vcd_compared { "yes" } else { "-" },
            r.runs[0].out.code,
            times.join("/")
        );
        let d = designs
            .iter()
            .find(|d| d.name == r.name)
            .expect("result of a selected design");
        if r.known_diff {
            let _ = writeln!(
                table,
                "      known diff {}: {}",
                d.meta.known_diff.join(","),
                d.meta.known_diff_reason.as_deref().unwrap_or_default()
            );
        }
        if d.meta.order_dependent {
            let _ = writeln!(
                table,
                "      order-dependent (allowed; {}): {}",
                r.order_notes.join(" "),
                d.meta.order_dependent_reason.as_deref().unwrap_or_default()
            );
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
        if !exp_ok {
            failures.push(format!("{}: {}", r.name, r.expected_problems.join("; ")));
        }
        if !ord_ok {
            failures.push(format!(
                "{}: output depends on --sched-order: {}",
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
        "summary: {n_match} match, {n_known} known diff, {n_pending} pending, {} other; VCD matched in \
         {n_vcd} designs; total run time {:.1} s (debug/release as built)",
        results.len() - n_match - n_known - n_pending,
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

/// M1-T26: 既知の差 (`known_diff`) の設計が `expected.svsim.txt` を持ち (読み込み時にも検査する)、
/// T19 で見つけた 5 本が決定どおりの ID で登録されていること。
#[test]
fn known_diff_designs_are_registered() {
    let ds = all_designs();
    for d in &ds {
        if !d.meta.known_diff.is_empty() {
            assert!(
                matches!(d.expected(), Ok(Some(Expected::KnownDiff { .. }))),
                "{}: expected.svsim.txt",
                d.name
            );
        }
    }
    for (name, id) in [
        ("b1_static_task_repeat", "PLAN:5.4"),
        ("display_formats", "V-7"),
        ("sformat_swrite", "V-7"),
        ("monitor_strobe", "ICARUS:SORRY"),
    ] {
        let d = ds.iter().find(|d| d.name == name).expect(name);
        assert_eq!(d.meta.known_diff, [id], "{name}");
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
