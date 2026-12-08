//! 段階評価の枠組み (M0 plan.md §7.4、タスク M0-T13。判定規則は M1 plan.md §8.2、M1-T7)。
//!
//! - テストケースごとに、[`Stage::Preprocess`] から [`Expectation::target`] まで順に
//!   [`StageRunner`] を実行し、[`StageOutcome::Pass`] 以外が出たらそこで止める。
//! - runner が登録されていない段階は [`StageOutcome::NotImplemented`] として記録して止める。
//! - 生の結果と、期待どおりかの判定の両方を記録する。判定は 2 種類ある (M1 plan.md §8.2、R-1):
//!   - **最終判定** ([`judge`]): ケース全体の判定。
//!   - **段階判定** ([`stage_verdict`]): 段階ごとの判定。M1a の時点では Elaborate の runner が無いので、
//!     最終判定ではほとんどのケースが `Undetermined` になる。Preprocess/Parse の品質は段階判定で測る。
//!
//! # 最終判定の規則 ([`judge`]、M1 plan.md §8.2)
//! - `should_fail` のケース: `target` 以前の段階で `Fail` が出たら [`Verdict::AsExpected`]。
//!   `Unsupported` で止まったら [`Verdict::Undetermined`] (未対応の機能のせいで「正しく失敗した」と数えない)。
//!   `target` まで全部 `Pass` なら [`Verdict::Unexpected`]。
//! - `should_fail` でないケース: `target` まで全部 `Pass` なら `AsExpected`、`Fail` なら `Unexpected`。
//! - それ以外 (`Unsupported` / `NotImplemented` / `Skipped` / `Timeout` で止まった) → `Undetermined`。
//!
//! M0 の規則との違いは `Unsupported` の扱いだけ (M0 には `Unsupported` が無かった)。
//!
//! # 段階判定の規則 ([`stage_verdict`]、M1 plan.md §8.2 の表。上から順に、最初に一致した行。N-8)
//! | ケース | 段階 s の結果 | 判定 |
//! |---|---|---|
//! | `s > target` | — | 対象外 (`None`) |
//! | UVM (`Skipped`) | — | 対象外 |
//! | どれでも | `Unsupported`/`NotImplemented`/`Skipped`/`Timeout`、または s を実行していない | `Undetermined` |
//! | `should_fail` でない | `Pass` | `AsExpected` |
//! | `should_fail` でない | `Fail` | `Unexpected` |
//! | `should_fail`、`s == target` | `Fail` | `AsExpected` |
//! | `should_fail`、`s == target` | `Pass` | `Unexpected` |
//! | `should_fail`、`s < target` | `Pass` | `AsExpected` |
//! | `should_fail`、`s < target` | `Fail` | `EarlyFail` |

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::discover::{Expectation, TestCase};

/// 評価の段階。順序は `Preprocess < Parse < Elaborate < Simulate < Compare`。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
pub enum Stage {
    /// プリプロセス (IEEE 1800-2023 §22)。
    Preprocess,
    /// 構文解析。
    Parse,
    /// エラボレーション (§3.12、§23)。
    Elaborate,
    /// シミュレーション (§4)。
    Simulate,
    /// 期待値との比較 (参照シミュレータの出力などと)。
    Compare,
}

impl Stage {
    /// 全段階 (順序どおり)。
    pub const ALL: [Stage; 5] = [
        Stage::Preprocess,
        Stage::Parse,
        Stage::Elaborate,
        Stage::Simulate,
        Stage::Compare,
    ];

    /// 表示用の名前 (`Preprocess` 等。JSON の表記と同じ)。
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Preprocess => "Preprocess",
            Stage::Parse => "Parse",
            Stage::Elaborate => "Elaborate",
            Stage::Simulate => "Simulate",
            Stage::Compare => "Compare",
        }
    }
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 1 段階の結果。JSON では `{"outcome": "<種類>", ...}` の形にする。
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "outcome")]
pub enum StageOutcome {
    /// 成功。
    Pass,
    /// 失敗。
    Fail {
        /// 失敗の分類 (診断のコードなど。集計に使う)。
        category: String,
        /// 内容。
        message: String,
    },
    /// その段階の runner がまだ無い。
    NotImplemented,
    /// 実行しなかった。
    Skipped {
        /// 理由。
        reason: String,
    },
    /// 時間切れ。
    Timeout,
    /// 未対応の機能のために止まった (最初のエラー診断が `UN` のコード。M1 plan.md §8.1)。
    /// M0 の `NotImplemented` (runner が無い) とは区別する。
    Unsupported {
        /// 機能 (集計に使う。`summary.json` の `unsupported`)。
        feature: String,
    },
}

impl StageOutcome {
    /// 結果の種類。
    pub fn kind(&self) -> OutcomeKind {
        match self {
            StageOutcome::Pass => OutcomeKind::Pass,
            StageOutcome::Fail { .. } => OutcomeKind::Fail,
            StageOutcome::NotImplemented => OutcomeKind::NotImplemented,
            StageOutcome::Skipped { .. } => OutcomeKind::Skipped,
            StageOutcome::Timeout => OutcomeKind::Timeout,
            StageOutcome::Unsupported { .. } => OutcomeKind::Unsupported,
        }
    }
}

/// [`StageOutcome`] の種類 (集計用)。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
pub enum OutcomeKind {
    /// [`StageOutcome::Pass`]。
    Pass,
    /// [`StageOutcome::Fail`]。
    Fail,
    /// [`StageOutcome::NotImplemented`]。
    NotImplemented,
    /// [`StageOutcome::Skipped`]。
    Skipped,
    /// [`StageOutcome::Timeout`]。
    Timeout,
    /// [`StageOutcome::Unsupported`]。
    Unsupported,
}

impl OutcomeKind {
    /// 全種類 (順序どおり)。
    pub const ALL: [OutcomeKind; 6] = [
        OutcomeKind::Pass,
        OutcomeKind::Fail,
        OutcomeKind::NotImplemented,
        OutcomeKind::Skipped,
        OutcomeKind::Timeout,
        OutcomeKind::Unsupported,
    ];
}

/// 期待どおりかの判定 (M0 plan.md §12 Q-21、M1 plan.md §8.2)。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize)]
pub enum Verdict {
    /// 期待どおり。
    AsExpected,
    /// 期待と違う。
    Unexpected,
    /// 判定できない (runner が無い、飛ばした、時間切れ、未対応)。
    Undetermined,
    /// 早すぎる失敗: `should_fail` のケースが `target` より前の段階で失敗した。段階判定
    /// ([`stage_verdict`]) だけで使う (`AsExpected` に数えない。M1 plan.md §8.2)。
    EarlyFail,
}

impl Verdict {
    /// 全種類 (順序どおり)。
    pub const ALL: [Verdict; 4] = [
        Verdict::AsExpected,
        Verdict::Unexpected,
        Verdict::Undetermined,
        Verdict::EarlyFail,
    ];

    /// 最終判定 ([`judge`]) が返す種類 (`EarlyFail` を除く)。
    pub const FINAL: [Verdict; 3] = [
        Verdict::AsExpected,
        Verdict::Unexpected,
        Verdict::Undetermined,
    ];
}

/// UVM のケースの `Skipped` の理由 (M1 plan.md §8.2: UVM のライブラリを取得していない)。
pub const UVM_SKIP_REASON: &str = "uvm library not available";

/// UVM のケースか (sv-tests の `:tags:` の語に `uvm` がある。M1 plan.md §8.2)。
pub fn is_uvm(case: &TestCase) -> bool {
    case.meta
        .get("tags")
        .is_some_and(|t| t.split_whitespace().any(|w| w == "uvm"))
}

/// runner に渡す実行環境。
#[derive(Clone, Debug)]
pub struct RunEnv {
    /// 取得したリポジトリのチェックアウトの場所。[`TestCase`] のパスはここからの相対。
    pub checkout_dir: PathBuf,
}

/// 1 段階を実行するもの。M1 で Preprocess と Parse の runner を登録する。
pub trait StageRunner: Send + Sync {
    /// 担当する段階。
    fn stage(&self) -> Stage;
    /// ケースを実行する。
    fn run(&self, case: &TestCase, env: &RunEnv) -> StageOutcome;
}

/// 段階と結果の組 (JSON では `{"stage": "...", "outcome": "...", ...}`)。
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct StageRecord {
    /// 段階。
    pub stage: Stage,
    /// 結果。
    #[serde(flatten)]
    pub outcome: StageOutcome,
}

/// 1 ケースの評価結果。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CaseResult {
    /// ケースの id ([`TestCase::id`])。
    pub id: String,
    /// 期待。
    pub expect: Expectation,
    /// 実行した段階の結果 (順序どおり。最後の 1 つ以外は `Pass`)。
    pub stages: Vec<StageRecord>,
    /// 最終判定 ([`judge`])。
    pub verdict: Verdict,
    /// UVM のケースか ([`is_uvm`])。段階判定に使う。
    pub uvm: bool,
    /// 所要時間 (決定的でない唯一の値)。
    pub duration: Duration,
}

impl CaseResult {
    /// 段階 `s` の段階判定 ([`stage_verdict`])。`None` は対象外。
    pub fn stage_verdict(&self, s: Stage) -> Option<Verdict> {
        stage_verdict(&self.expect, self.uvm, &self.stages, s)
    }
}

/// 段階ごとの runner の並び。
#[derive(Default)]
pub struct Pipeline {
    runners: Vec<Box<dyn StageRunner>>,
}

impl fmt::Debug for Pipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pipeline")
            .field(
                "stages",
                &self.runners.iter().map(|r| r.stage()).collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl Pipeline {
    /// runner の無い (M0 の) パイプライン。
    pub fn new() -> Pipeline {
        Pipeline::default()
    }

    /// runner を登録する。同じ段階の runner が既にあれば置き換える。
    pub fn register(&mut self, runner: Box<dyn StageRunner>) {
        let s = runner.stage();
        self.runners.retain(|r| r.stage() != s);
        self.runners.push(runner);
    }

    fn runner(&self, stage: Stage) -> Option<&dyn StageRunner> {
        self.runners
            .iter()
            .find(|r| r.stage() == stage)
            .map(|r| r.as_ref())
    }

    /// 1 ケースを評価する。
    pub fn run_case(&self, case: &TestCase, env: &RunEnv) -> CaseResult {
        let start = Instant::now();
        let mut stages = Vec::new();
        for stage in Stage::ALL
            .into_iter()
            .take_while(|s| *s <= case.expect.target)
        {
            let outcome = match self.runner(stage) {
                Some(r) => r.run(case, env),
                None => StageOutcome::NotImplemented,
            };
            let pass = outcome == StageOutcome::Pass;
            stages.push(StageRecord { stage, outcome });
            if !pass {
                break;
            }
        }
        let verdict = judge(&case.expect, &stages);
        CaseResult {
            id: case.id.clone(),
            expect: case.expect.clone(),
            stages,
            verdict,
            uvm: is_uvm(case),
            duration: start.elapsed(),
        }
    }

    /// 全ケースを順に評価する (逐次)。
    pub fn run_all(&self, cases: &[TestCase], env: &RunEnv) -> Vec<CaseResult> {
        cases.iter().map(|c| self.run_case(c, env)).collect()
    }

    /// 全ケースを `jobs` 個のスレッドで評価する (`run --jobs N`。M1 plan.md §8.6)。
    ///
    /// 結果は `cases` と同じ順序で返す。各ケースの評価は互いに独立なので、結果の内容
    /// (所要時間を除く) はスレッド数にも実行の順序にも依らない。`jobs` が 0 か 1、またはケースが
    /// 1 件以下なら [`Pipeline::run_all`] と同じく逐次に評価する。
    ///
    /// ケースは共有のカウンタで 1 件ずつ取る (長いケースがあっても偏らないように)。
    /// runner が panic した場合は、呼び出し元に伝わる (panic を結果にするのは runner の仕事。§8.1)。
    pub fn run_all_jobs(&self, cases: &[TestCase], env: &RunEnv, jobs: usize) -> Vec<CaseResult> {
        let jobs = jobs.min(cases.len());
        if jobs <= 1 {
            return self.run_all(cases, env);
        }
        let next = AtomicUsize::new(0);
        let mut indexed: Vec<(usize, CaseResult)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..jobs)
                .map(|_| {
                    scope.spawn(|| {
                        let mut done = Vec::new();
                        loop {
                            let i = next.fetch_add(1, AtomicOrdering::Relaxed);
                            let Some(c) = cases.get(i) else { break };
                            done.push((i, self.run_case(c, env)));
                        }
                        done
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|w| match w.join() {
                    Ok(v) => v,
                    Err(p) => std::panic::resume_unwind(p),
                })
                .collect()
        });
        indexed.sort_unstable_by_key(|(i, _)| *i);
        debug_assert!(indexed.iter().enumerate().all(|(k, (i, _))| k == *i));
        indexed.into_iter().map(|(_, r)| r).collect()
    }
}

/// 最終判定 (モジュールの doc の「最終判定の規則」。M1 plan.md §8.2)。
///
/// `stages` は [`Pipeline::run_case`] が作る並び (最後の 1 つ以外は `Pass`)。`should_fail` のケースでは、
/// `target` より前の段階の `Fail` も [`Verdict::AsExpected`] にする (段階判定では `EarlyFail`)。
pub fn judge(expect: &Expectation, stages: &[StageRecord]) -> Verdict {
    let upto = |r: &&StageRecord| r.stage <= expect.target;
    let failed = stages
        .iter()
        .filter(upto)
        .any(|r| r.outcome.kind() == OutcomeKind::Fail);
    let reached = stages
        .last()
        .is_some_and(|r| r.stage == expect.target && r.outcome == StageOutcome::Pass)
        && stages.iter().all(|r| r.outcome == StageOutcome::Pass);
    match (failed, reached, expect.should_fail) {
        (true, _, true) | (false, true, false) => Verdict::AsExpected,
        (true, _, false) | (false, true, true) => Verdict::Unexpected,
        (false, false, _) => Verdict::Undetermined,
    }
}

/// 段階判定 (モジュールの doc の表。M1 plan.md §8.2、R-1)。`None` は対象外 (その段階の分母に入れない)。
///
/// - `uvm`: UVM のケースか ([`is_uvm`])。表の 2 行目は「UVM のケースで、結果に `Skipped` がある」。
/// - `stages`: 実行した段階の結果 ([`CaseResult::stages`])。`s` の記録が無ければ「s を実行していない」。
///
/// 純関数 (表だけで決まる。test-planner が独立に検算する。test-plan TC17)。
pub fn stage_verdict(
    expect: &Expectation,
    uvm: bool,
    stages: &[StageRecord],
    s: Stage,
) -> Option<Verdict> {
    // 1: s > target
    if s > expect.target {
        return None;
    }
    // 2: UVM (Skipped)
    if uvm
        && stages
            .iter()
            .any(|r| r.outcome.kind() == OutcomeKind::Skipped)
    {
        return None;
    }
    // 3: 判定できない結果、または s を実行していない
    let Some(rec) = stages.iter().find(|r| r.stage == s) else {
        return Some(Verdict::Undetermined);
    };
    let pass = match rec.outcome.kind() {
        OutcomeKind::Pass => true,
        OutcomeKind::Fail => false,
        OutcomeKind::NotImplemented
        | OutcomeKind::Skipped
        | OutcomeKind::Timeout
        | OutcomeKind::Unsupported => return Some(Verdict::Undetermined),
    };
    Some(match (expect.should_fail, pass) {
        // 4, 5
        (false, true) => Verdict::AsExpected,
        (false, false) => Verdict::Unexpected,
        // 6, 7
        (true, false) if s == expect.target => Verdict::AsExpected,
        (true, true) if s == expect.target => Verdict::Unexpected,
        // 8, 9 (s < target)
        (true, true) => Verdict::AsExpected,
        (true, false) => Verdict::EarlyFail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    fn case(target: Stage, should_fail: bool) -> TestCase {
        TestCase {
            id: "t/a.sv".into(),
            files: vec![PathBuf::from("tests/a.sv")],
            incdirs: vec![PathBuf::from("tests")],
            defines: vec![],
            top: None,
            expect: Expectation {
                should_fail,
                reason: None,
                target,
            },
            meta: BTreeMap::new(),
        }
    }

    fn env() -> RunEnv {
        RunEnv {
            checkout_dir: PathBuf::from("/nonexistent"),
        }
    }

    /// 決まった結果を返し、呼ばれた段階を記録する runner。
    struct Fixed {
        stage: Stage,
        outcome: StageOutcome,
        calls: &'static Mutex<Vec<Stage>>,
    }

    impl StageRunner for Fixed {
        fn stage(&self) -> Stage {
            self.stage
        }
        fn run(&self, _: &TestCase, _: &RunEnv) -> StageOutcome {
            self.calls.lock().unwrap().push(self.stage);
            self.outcome.clone()
        }
    }

    fn fail() -> StageOutcome {
        StageOutcome::Fail {
            category: "c".into(),
            message: "m".into(),
        }
    }

    fn pipeline(calls: &'static Mutex<Vec<Stage>>, outcomes: &[(Stage, StageOutcome)]) -> Pipeline {
        let mut p = Pipeline::new();
        for (stage, outcome) in outcomes {
            p.register(Box::new(Fixed {
                stage: *stage,
                outcome: outcome.clone(),
                calls,
            }));
        }
        p
    }

    fn leak() -> &'static Mutex<Vec<Stage>> {
        Box::leak(Box::new(Mutex::new(Vec::new())))
    }

    fn stages_of(r: &CaseResult) -> Vec<(Stage, OutcomeKind)> {
        r.stages
            .iter()
            .map(|s| (s.stage, s.outcome.kind()))
            .collect()
    }

    // TC77: Stage の順序
    #[test]
    fn stage_order() {
        assert!(Stage::Preprocess < Stage::Parse);
        assert!(Stage::Parse < Stage::Elaborate);
        assert!(Stage::Elaborate < Stage::Simulate);
        assert!(Stage::Simulate < Stage::Compare);
        let mut v = Stage::ALL.to_vec();
        v.sort();
        assert_eq!(v, Stage::ALL);
    }

    // TC77: runner が 0 個なら Preprocess: NotImplemented、Undetermined
    #[test]
    fn empty_pipeline_is_not_implemented() {
        let p = Pipeline::new();
        for target in Stage::ALL {
            for sf in [false, true] {
                let r = p.run_case(&case(target, sf), &env());
                assert_eq!(
                    stages_of(&r),
                    vec![(Stage::Preprocess, OutcomeKind::NotImplemented)]
                );
                assert_eq!(r.verdict, Verdict::Undetermined);
            }
        }
    }

    // TC77: Parse で Fail なら Elaborate 以降を実行しない
    #[test]
    fn stops_at_first_non_pass() {
        let calls = leak();
        let p = pipeline(
            calls,
            &[
                (Stage::Preprocess, StageOutcome::Pass),
                (Stage::Parse, fail()),
                (Stage::Elaborate, StageOutcome::Pass),
                (Stage::Simulate, StageOutcome::Pass),
            ],
        );
        let r = p.run_case(&case(Stage::Simulate, false), &env());
        assert_eq!(
            stages_of(&r),
            vec![
                (Stage::Preprocess, OutcomeKind::Pass),
                (Stage::Parse, OutcomeKind::Fail)
            ]
        );
        assert_eq!(
            *calls.lock().unwrap(),
            vec![Stage::Preprocess, Stage::Parse]
        );
        assert_eq!(r.verdict, Verdict::Unexpected);
    }

    // TC77: target = Parse なら Elaborate を実行しない
    #[test]
    fn stops_at_target() {
        let calls = leak();
        let p = pipeline(
            calls,
            &[
                (Stage::Preprocess, StageOutcome::Pass),
                (Stage::Parse, StageOutcome::Pass),
                (Stage::Elaborate, StageOutcome::Pass),
            ],
        );
        let r = p.run_case(&case(Stage::Parse, false), &env());
        assert_eq!(r.stages.len(), 2);
        assert_eq!(
            *calls.lock().unwrap(),
            vec![Stage::Preprocess, Stage::Parse]
        );
        assert_eq!(r.verdict, Verdict::AsExpected);
    }

    // TC77: runner の無い段階は NotImplemented で止まる
    #[test]
    fn missing_runner_stops_with_not_implemented() {
        let calls = leak();
        let p = pipeline(calls, &[(Stage::Preprocess, StageOutcome::Pass)]);
        let r = p.run_case(&case(Stage::Elaborate, false), &env());
        assert_eq!(
            stages_of(&r),
            vec![
                (Stage::Preprocess, OutcomeKind::Pass),
                (Stage::Parse, OutcomeKind::NotImplemented)
            ]
        );
        assert_eq!(r.verdict, Verdict::Undetermined);
    }

    // TC77 / Q-21: 判定の表 (target = Parse)
    #[test]
    fn verdict_table() {
        use StageOutcome as O;
        let skipped = O::Skipped { reason: "r".into() };
        type Row = (bool, Vec<(Stage, StageOutcome)>, Verdict);
        let rows: Vec<Row> = vec![
            (
                true,
                vec![(Stage::Preprocess, O::Pass), (Stage::Parse, fail())],
                Verdict::AsExpected,
            ),
            (true, vec![(Stage::Preprocess, fail())], Verdict::AsExpected),
            (
                true,
                vec![(Stage::Preprocess, O::Pass), (Stage::Parse, O::Pass)],
                Verdict::Unexpected,
            ),
            (
                false,
                vec![(Stage::Preprocess, O::Pass), (Stage::Parse, O::Pass)],
                Verdict::AsExpected,
            ),
            (
                false,
                vec![(Stage::Preprocess, O::Pass), (Stage::Parse, fail())],
                Verdict::Unexpected,
            ),
        ];
        let mut rows = rows;
        for sf in [true, false] {
            rows.push((sf, vec![], Verdict::Undetermined)); // Preprocess に runner なし
            for o in [skipped.clone(), O::Timeout] {
                rows.push((
                    sf,
                    vec![(Stage::Preprocess, O::Pass), (Stage::Parse, o)],
                    Verdict::Undetermined,
                ));
            }
            // Parse に runner なし (NotImplemented)
            rows.push((
                sf,
                vec![(Stage::Preprocess, O::Pass)],
                Verdict::Undetermined,
            ));
        }
        for (sf, outcomes, want) in rows {
            let p = pipeline(leak(), &outcomes);
            let r = p.run_case(&case(Stage::Parse, sf), &env());
            assert_eq!(r.verdict, want, "should_fail={sf} {:?}", r.stages);
        }
    }

    #[test]
    fn judge_empty_stages_is_undetermined() {
        let e = case(Stage::Parse, false).expect;
        assert_eq!(judge(&e, &[]), Verdict::Undetermined);
    }

    #[test]
    fn register_replaces_same_stage() {
        let calls = leak();
        let mut p = pipeline(calls, &[(Stage::Preprocess, fail())]);
        p.register(Box::new(Fixed {
            stage: Stage::Preprocess,
            outcome: StageOutcome::Pass,
            calls,
        }));
        let r = p.run_case(&case(Stage::Preprocess, false), &env());
        assert_eq!(r.verdict, Verdict::AsExpected);
        assert!(format!("{p:?}").contains("Preprocess"));
    }

    /// ケースの id と段階だけで結果が決まる runner。完了の順序が入れ替わるように、
    /// ケースごとに違う時間だけ待つ。
    struct ById(Stage);

    impl StageRunner for ById {
        fn stage(&self) -> Stage {
            self.0
        }
        fn run(&self, case: &TestCase, _: &RunEnv) -> StageOutcome {
            let h = case.id.bytes().fold(self.0 as u64 + 1, |h, b| {
                h.wrapping_mul(31).wrapping_add(u64::from(b))
            });
            std::thread::sleep(Duration::from_micros((h % 7) * 50));
            match h % 5 {
                0 => fail(),
                1 => StageOutcome::Timeout,
                _ => StageOutcome::Pass,
            }
        }
    }

    // `run --jobs N`: 結果の順序と内容 (所要時間を除く) はジョブ数に依らない (M1 plan.md §8.6)
    #[test]
    fn parallel_results_do_not_depend_on_jobs() {
        let mut p = Pipeline::new();
        for s in [Stage::Preprocess, Stage::Parse, Stage::Elaborate] {
            p.register(Box::new(ById(s)));
        }
        let cases: Vec<TestCase> = (0..120)
            .map(|i| {
                let mut c = case(Stage::ALL[i % 4], i % 3 == 0);
                c.id = format!("t/{i:03}.sv");
                c
            })
            .collect();
        let strip = |rs: Vec<CaseResult>| -> Vec<(String, Vec<StageRecord>, Verdict)> {
            rs.into_iter()
                .map(|r| (r.id, r.stages, r.verdict))
                .collect()
        };
        let base = strip(p.run_all(&cases, &env()));
        // 入力と同じ順序
        let ids: Vec<&str> = base.iter().map(|r| r.0.as_str()).collect();
        let want: Vec<&str> = cases.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, want);
        // 結果がいろいろな種類を含む (テストとして意味があること)
        assert!(base.iter().any(|r| r.2 == Verdict::AsExpected));
        assert!(base.iter().any(|r| r.2 == Verdict::Unexpected));
        assert!(base.iter().any(|r| r.2 == Verdict::Undetermined));
        for jobs in [0, 1, 2, 3, 4, 7, 16, 500] {
            assert_eq!(
                strip(p.run_all_jobs(&cases, &env(), jobs)),
                base,
                "jobs={jobs}"
            );
        }
        // 0 件・1 件
        assert!(p.run_all_jobs(&[], &env(), 8).is_empty());
        assert_eq!(
            strip(p.run_all_jobs(&cases[..1], &env(), 8)),
            base[..1].to_vec()
        );
    }

    struct Panics;

    impl StageRunner for Panics {
        fn stage(&self) -> Stage {
            Stage::Preprocess
        }
        fn run(&self, case: &TestCase, _: &RunEnv) -> StageOutcome {
            if case.id.ends_with("7.sv") {
                panic!("runner panic");
            }
            StageOutcome::Pass
        }
    }

    // runner の panic は呼び出し元に伝わる (黙って結果が欠けない)
    #[test]
    fn parallel_propagates_panics() {
        let mut p = Pipeline::new();
        p.register(Box::new(Panics));
        let cases: Vec<TestCase> = (0..20)
            .map(|i| {
                let mut c = case(Stage::Preprocess, false);
                c.id = format!("t/{i}.sv");
                c
            })
            .collect();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            p.run_all_jobs(&cases, &env(), 4)
        }));
        assert!(r.is_err());
    }

    #[test]
    fn stage_record_json_shape() {
        let r = StageRecord {
            stage: Stage::Preprocess,
            outcome: StageOutcome::NotImplemented,
        };
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"stage":"Preprocess","outcome":"NotImplemented"}"#
        );
        let r = StageRecord {
            stage: Stage::Parse,
            outcome: fail(),
        };
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"stage":"Parse","outcome":"Fail","category":"c","message":"m"}"#
        );
    }

    fn unsupported() -> StageOutcome {
        StageOutcome::Unsupported {
            feature: "f".into(),
        }
    }

    fn expect(target: Stage, should_fail: bool) -> Expectation {
        Expectation {
            should_fail,
            reason: None,
            target,
        }
    }

    fn rec(stage: Stage, outcome: StageOutcome) -> StageRecord {
        StageRecord { stage, outcome }
    }

    /// 「s の結果」から、`run_case` が作る記録の並びを作る (s より前は Pass)。
    /// `None` は「s を実行していない (前の段階 `stop` で止まった)」。
    fn records_for(
        s: Stage,
        outcome: Option<StageOutcome>,
        stop: Option<StageOutcome>,
    ) -> Vec<StageRecord> {
        let mut v = Vec::new();
        match outcome {
            Some(o) => {
                for st in Stage::ALL.into_iter().take_while(|st| *st < s) {
                    v.push(rec(st, StageOutcome::Pass));
                }
                v.push(rec(s, o));
            }
            None => v.push(rec(Stage::Preprocess, stop.unwrap())),
        }
        v
    }

    // TC17 (test-plan §6.1 の V1〜V23): M1 plan.md §8.2 の段階判定の表の全行と、行の優先順位 (N-8)
    #[test]
    fn stage_verdict_table() {
        use Stage::{Elaborate as E, Parse as Pa, Preprocess as P, Simulate as S};
        use StageOutcome as O;
        let uvm_skip = || O::Skipped {
            reason: UVM_SKIP_REASON.into(),
        };
        let other_skip = || O::Skipped {
            reason: "other".into(),
        };
        // (名前, uvm, sf, target, s, 記録, 期待)
        type Row = (
            &'static str,
            bool,
            bool,
            Stage,
            Stage,
            Vec<StageRecord>,
            Option<Verdict>,
        );
        let rows: Vec<Row> = vec![
            (
                "V1",
                false,
                false,
                Pa,
                E,
                records_for(E, Some(O::Pass), None),
                None,
            ),
            (
                "V2",
                false,
                true,
                P,
                Pa,
                records_for(Pa, Some(fail()), None),
                None,
            ),
            (
                "V3",
                true,
                false,
                E,
                P,
                records_for(P, Some(uvm_skip()), None),
                None,
            ),
            (
                "V4",
                true,
                false,
                Pa,
                E,
                records_for(P, Some(uvm_skip()), None),
                None,
            ),
            (
                "V5",
                false,
                false,
                E,
                Pa,
                records_for(Pa, Some(unsupported()), None),
                Some(Verdict::Undetermined),
            ),
            (
                "V6",
                false,
                false,
                E,
                E,
                records_for(E, Some(O::NotImplemented), None),
                Some(Verdict::Undetermined),
            ),
            (
                "V7",
                false,
                false,
                E,
                P,
                records_for(P, Some(other_skip()), None),
                Some(Verdict::Undetermined),
            ),
            (
                "V8",
                false,
                false,
                S,
                Pa,
                records_for(Pa, Some(O::Timeout), None),
                Some(Verdict::Undetermined),
            ),
            (
                "V9",
                false,
                false,
                E,
                Pa,
                records_for(Pa, None, Some(fail())),
                Some(Verdict::Undetermined),
            ),
            (
                "V10",
                false,
                true,
                Pa,
                Pa,
                records_for(Pa, Some(unsupported()), None),
                Some(Verdict::Undetermined),
            ),
            (
                "V11",
                false,
                true,
                S,
                Pa,
                records_for(Pa, None, Some(fail())),
                Some(Verdict::Undetermined),
            ),
            (
                "V12",
                false,
                false,
                Pa,
                Pa,
                records_for(Pa, Some(O::Pass), None),
                Some(Verdict::AsExpected),
            ),
            (
                "V13",
                false,
                false,
                S,
                P,
                records_for(P, Some(O::Pass), None),
                Some(Verdict::AsExpected),
            ),
            (
                "V14",
                false,
                false,
                E,
                Pa,
                records_for(Pa, Some(fail()), None),
                Some(Verdict::Unexpected),
            ),
            (
                "V15",
                false,
                false,
                P,
                P,
                records_for(P, Some(fail()), None),
                Some(Verdict::Unexpected),
            ),
            (
                "V16",
                false,
                true,
                P,
                P,
                records_for(P, Some(fail()), None),
                Some(Verdict::AsExpected),
            ),
            (
                "V17",
                false,
                true,
                Pa,
                Pa,
                records_for(Pa, Some(fail()), None),
                Some(Verdict::AsExpected),
            ),
            (
                "V18",
                false,
                true,
                P,
                P,
                records_for(P, Some(O::Pass), None),
                Some(Verdict::Unexpected),
            ),
            (
                "V19",
                false,
                true,
                Pa,
                Pa,
                records_for(Pa, Some(O::Pass), None),
                Some(Verdict::Unexpected),
            ),
            (
                "V20",
                false,
                true,
                S,
                P,
                records_for(P, Some(O::Pass), None),
                Some(Verdict::AsExpected),
            ),
            (
                "V21",
                false,
                true,
                E,
                Pa,
                records_for(Pa, Some(O::Pass), None),
                Some(Verdict::AsExpected),
            ),
            (
                "V22",
                false,
                true,
                S,
                P,
                records_for(P, Some(fail()), None),
                Some(Verdict::EarlyFail),
            ),
            (
                "V23",
                false,
                true,
                E,
                Pa,
                records_for(Pa, Some(fail()), None),
                Some(Verdict::EarlyFail),
            ),
        ];
        for (name, uvm, sf, target, s, stages, want) in rows {
            assert_eq!(
                stage_verdict(&expect(target, sf), uvm, &stages, s),
                want,
                "{name}: {stages:?}"
            );
        }
    }

    // TC17: Unsupported は Fail と取り違えない (最初のエラーが UN なら Unsupported → Undetermined)
    #[test]
    fn unsupported_is_not_fail() {
        assert_eq!(unsupported().kind(), OutcomeKind::Unsupported);
        let st = records_for(Stage::Parse, Some(unsupported()), None);
        for sf in [false, true] {
            assert_eq!(
                stage_verdict(&expect(Stage::Elaborate, sf), false, &st, Stage::Parse),
                Some(Verdict::Undetermined)
            );
            // 前の段階は Pass なので判定される
            assert_eq!(
                stage_verdict(&expect(Stage::Elaborate, sf), false, &st, Stage::Preprocess),
                Some(Verdict::AsExpected)
            );
            // 最終判定も Undetermined (should_fail でも「正しく失敗した」と数えない)
            assert_eq!(
                judge(&expect(Stage::Elaborate, sf), &st),
                Verdict::Undetermined
            );
        }
    }

    // 最終判定 (M1 plan.md §8.2): M0 の judge の表 (verdict_table) に Unsupported の行を足したもの。
    // target より前の Fail は should_fail なら AsExpected (段階判定の EarlyFail と食い違ってよい)
    #[test]
    fn final_verdict_rules() {
        use StageOutcome as O;
        type Row = (bool, Stage, Vec<StageRecord>, Verdict);
        let rows: Vec<Row> = vec![
            (
                true,
                Stage::Simulate,
                records_for(Stage::Preprocess, Some(fail()), None),
                Verdict::AsExpected,
            ),
            (
                true,
                Stage::Elaborate,
                records_for(Stage::Parse, Some(fail()), None),
                Verdict::AsExpected,
            ),
            (
                true,
                Stage::Parse,
                records_for(Stage::Parse, Some(O::Pass), None),
                Verdict::Unexpected,
            ),
            (
                true,
                Stage::Simulate,
                records_for(Stage::Elaborate, Some(O::NotImplemented), None),
                Verdict::Undetermined,
            ),
            (
                true,
                Stage::Parse,
                records_for(Stage::Parse, Some(unsupported()), None),
                Verdict::Undetermined,
            ),
            (
                false,
                Stage::Parse,
                records_for(Stage::Parse, Some(O::Pass), None),
                Verdict::AsExpected,
            ),
            (
                false,
                Stage::Elaborate,
                records_for(Stage::Parse, Some(fail()), None),
                Verdict::Unexpected,
            ),
            (
                false,
                Stage::Elaborate,
                records_for(Stage::Parse, Some(unsupported()), None),
                Verdict::Undetermined,
            ),
            (
                false,
                Stage::Elaborate,
                records_for(
                    Stage::Preprocess,
                    Some(O::Skipped {
                        reason: UVM_SKIP_REASON.into(),
                    }),
                    None,
                ),
                Verdict::Undetermined,
            ),
            (
                false,
                Stage::Parse,
                records_for(Stage::Preprocess, Some(O::Timeout), None),
                Verdict::Undetermined,
            ),
        ];
        for (sf, target, st, want) in rows {
            assert_eq!(
                judge(&expect(target, sf), &st),
                want,
                "sf={sf} {target:?} {st:?}"
            );
        }
    }

    #[test]
    fn uvm_tag() {
        let mut c = case(Stage::Parse, false);
        assert!(!is_uvm(&c));
        c.meta.insert("tags".into(), "uvm uvm-classes".into());
        assert!(is_uvm(&c));
        c.meta.insert("tags".into(), "uvm-classes".into());
        assert!(!is_uvm(&c));
    }

    #[test]
    fn unsupported_json_shape() {
        assert_eq!(
            serde_json::to_string(&rec(Stage::Parse, unsupported())).unwrap(),
            r#"{"stage":"Parse","outcome":"Unsupported","feature":"f"}"#
        );
    }
}
