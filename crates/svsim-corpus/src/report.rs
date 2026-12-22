//! 段階評価の結果の出力 (plan.md §7.4、タスク M0-T13)。
//!
//! - `<out>/results.jsonl`: 1 行に 1 ケース ([`ResultLine`])。`id` のバイト順。
//!   所要時間 (`duration_us`) は各行の最後のフィールドに置く。
//! - `<out>/summary.json`: 段階 × 結果の件数と判定の件数 ([`Summary`])。M1 (M1-T7) で、段階別の段階判定の
//!   集計 (`stage_verdicts`)、`Unsupported` の機能別の件数 (`unsupported`)、`EarlyFail` の一覧
//!   (`early_fail`)、部分集合ごとの段階判定の集計 (`subsets`) を足した (M1 plan.md §8.2)。
//!
//! 所要時間以外は決定的にする (同じ入力なら、所要時間を除いてバイト単位で同じ)。
//! 既定の `<out>` は `target/corpus-results/<entry>/` ([`default_out_dir`])。

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::Error;
use crate::stage::{CaseResult, OutcomeKind, Stage, StageOutcome, StageRecord, Verdict};

/// `results.jsonl` のファイル名。
pub const RESULTS_FILE: &str = "results.jsonl";

/// `summary.json` のファイル名。
pub const SUMMARY_FILE: &str = "summary.json";

/// `results.jsonl` の 1 行。
#[derive(Debug, Serialize)]
pub struct ResultLine<'a> {
    /// ケースの id。
    pub id: &'a str,
    /// 失敗するのが正しいケースか。
    pub should_fail: bool,
    /// 評価する最後の段階。
    pub target: Stage,
    /// 段階ごとの結果。
    pub stages: &'a [StageRecord],
    /// 最終判定。
    pub verdict: Verdict,
    /// 段階判定 (M1 plan.md §8.2)。
    pub stage_verdicts: StageVerdictLine,
    /// 所要時間 (マイクロ秒)。決定的でない唯一のフィールド。
    pub duration_us: u64,
}

/// 段階判定 1 つの表記: 判定の名前 (`AsExpected` 等) か、対象外なら `Excluded`。
pub fn stage_verdict_name(v: Option<Verdict>) -> &'static str {
    match v {
        None => "Excluded",
        Some(Verdict::AsExpected) => "AsExpected",
        Some(Verdict::Unexpected) => "Unexpected",
        Some(Verdict::Undetermined) => "Undetermined",
        Some(Verdict::EarlyFail) => "EarlyFail",
    }
}

/// 段階ごとの値 (JSON のキーは小文字の段階名。M1 plan.md §8.2 の `stage_verdicts`)。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PerStage<T> {
    /// Preprocess。
    pub preprocess: T,
    /// Parse。
    pub parse: T,
    /// Elaborate。
    pub elaborate: T,
    /// Simulate。
    pub simulate: T,
    /// Compare。
    pub compare: T,
}

impl<T> PerStage<T> {
    /// 段階 `s` の値。
    pub fn get(&self, s: Stage) -> &T {
        match s {
            Stage::Preprocess => &self.preprocess,
            Stage::Parse => &self.parse,
            Stage::Elaborate => &self.elaborate,
            Stage::Simulate => &self.simulate,
            Stage::Compare => &self.compare,
        }
    }

    /// 段階 `s` の値 (書き換え用)。
    pub fn get_mut(&mut self, s: Stage) -> &mut T {
        match s {
            Stage::Preprocess => &mut self.preprocess,
            Stage::Parse => &mut self.parse,
            Stage::Elaborate => &mut self.elaborate,
            Stage::Simulate => &mut self.simulate,
            Stage::Compare => &mut self.compare,
        }
    }
}

/// `results.jsonl` の 1 行の段階判定。
pub type StageVerdictLine = PerStage<&'static str>;

/// 1 段階の段階判定の件数 (M1 plan.md §8.2)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct StageVerdictCounts {
    /// `AsExpected`。
    pub as_expected: usize,
    /// `Unexpected`。
    pub unexpected: usize,
    /// `EarlyFail`。
    pub early_fail: usize,
    /// `Undetermined`。
    pub undetermined: usize,
    /// 対象外 (`s > target`、または UVM の `Skipped`)。
    pub excluded: usize,
}

impl StageVerdictCounts {
    /// 1 件数える。
    pub fn add(&mut self, v: Option<Verdict>) {
        match v {
            None => self.excluded += 1,
            Some(Verdict::AsExpected) => self.as_expected += 1,
            Some(Verdict::Unexpected) => self.unexpected += 1,
            Some(Verdict::EarlyFail) => self.early_fail += 1,
            Some(Verdict::Undetermined) => self.undetermined += 1,
        }
    }

    /// 合格率の分母 (対象の件数 = 対象外以外)。
    pub fn denominator(&self) -> usize {
        self.as_expected + self.unexpected + self.early_fail + self.undetermined
    }
}

/// 段階判定を段階ごとに数える。
pub fn count_stage_verdicts<'a>(
    results: impl IntoIterator<Item = &'a CaseResult>,
) -> PerStage<StageVerdictCounts> {
    let mut t = PerStage::<StageVerdictCounts>::default();
    for r in results {
        for s in Stage::ALL {
            t.get_mut(s).add(r.stage_verdict(s));
        }
    }
    t
}

/// `EarlyFail` の 1 件 (ケース ID と最初の診断)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EarlyFailEntry {
    /// ケースの id。
    pub id: String,
    /// 失敗した段階。
    pub stage: Stage,
    /// 失敗の分類 (最初のエラー診断のコード)。
    pub category: String,
    /// 内容 (最初のエラー診断)。
    pub message: String,
}

/// 部分集合 (`corpus/subsets/<entry>-<rule>.txt`) ごとの集計。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubsetSummary {
    /// 部分集合のケースのうち、今回の結果にあったものの数。
    pub cases: usize,
    /// 部分集合の ID のうち、今回の結果に無かったものの数 (`--filter` で絞った場合など)。
    pub missing: usize,
    /// 部分集合の固定の一覧 (`corpus/subsets/`) の件数 (= `cases + missing`)。**合格率の分母はこれ**
    /// (今回の結果に無いケースも分母に入れる。M2-T4-fix)。
    pub total: usize,
    /// 最終判定 (Compare 込み) ごとの件数。全種類 ([`Verdict::FINAL`]) を 0 も含めて出す。`missing` は
    /// どれにも数えない (合計は `cases`)。M2 の目標 (M2 plan.md §9.2) の分子は `AsExpected`。
    pub verdicts: BTreeMap<Verdict, usize>,
    /// 段階判定の集計。
    pub stage_verdicts: PerStage<StageVerdictCounts>,
}

impl<'a> ResultLine<'a> {
    /// [`CaseResult`] から作る。
    pub fn new(r: &'a CaseResult) -> ResultLine<'a> {
        ResultLine {
            id: &r.id,
            should_fail: r.expect.should_fail,
            target: r.expect.target,
            stages: &r.stages,
            verdict: r.verdict,
            stage_verdicts: PerStage {
                preprocess: stage_verdict_name(r.stage_verdict(Stage::Preprocess)),
                parse: stage_verdict_name(r.stage_verdict(Stage::Parse)),
                elaborate: stage_verdict_name(r.stage_verdict(Stage::Elaborate)),
                simulate: stage_verdict_name(r.stage_verdict(Stage::Simulate)),
                compare: stage_verdict_name(r.stage_verdict(Stage::Compare)),
            },
            duration_us: u64::try_from(r.duration.as_micros()).unwrap_or(u64::MAX),
        }
    }
}

/// `summary.json` の中身。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Summary {
    /// エントリ名。
    pub entry: String,
    /// 取得したコミット。
    pub rev: String,
    /// ケース数。
    pub total: usize,
    /// `should_fail` のケース数。
    pub should_fail: usize,
    /// 段階 × 結果の種類の件数 (その段階で、その結果になったケースの数)。全組を 0 も含めて出す。
    pub stages: BTreeMap<Stage, BTreeMap<OutcomeKind, usize>>,
    /// 最終判定ごとの件数。全種類 ([`Verdict::FINAL`]) を 0 も含めて出す。
    pub verdicts: BTreeMap<Verdict, usize>,
    /// 段階別の段階判定の件数 (M1 plan.md §8.2)。
    pub stage_verdicts: PerStage<StageVerdictCounts>,
    /// `Unsupported` の機能ごとの件数 (機能の名前の順。PLAN §10.1)。
    pub unsupported: BTreeMap<String, usize>,
    /// 段階判定が `EarlyFail` のケースの一覧 (ID の順、同じケースは段階の順)。
    pub early_fail: Vec<EarlyFailEntry>,
    /// 部分集合ごとの集計 (規則の名前の順)。[`Summary::add_subset`] で足す。
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub subsets: BTreeMap<String, SubsetSummary>,
}

impl Summary {
    /// 結果を集計する。
    pub fn new(entry: &str, rev: &str, results: &[CaseResult]) -> Summary {
        let mut stages: BTreeMap<Stage, BTreeMap<OutcomeKind, usize>> = Stage::ALL
            .into_iter()
            .map(|s| (s, OutcomeKind::ALL.into_iter().map(|k| (k, 0)).collect()))
            .collect();
        let mut verdicts: BTreeMap<Verdict, usize> =
            Verdict::FINAL.into_iter().map(|v| (v, 0)).collect();
        let mut unsupported: BTreeMap<String, usize> = BTreeMap::new();
        let mut early_fail = Vec::new();
        for r in results {
            for s in &r.stages {
                if let StageOutcome::Unsupported { feature } = &s.outcome {
                    *unsupported.entry(feature.clone()).or_default() += 1;
                }
                if r.stage_verdict(s.stage) == Some(Verdict::EarlyFail)
                    && let StageOutcome::Fail { category, message } = &s.outcome
                {
                    early_fail.push(EarlyFailEntry {
                        id: r.id.clone(),
                        stage: s.stage,
                        category: category.clone(),
                        message: message.clone(),
                    });
                }
            }
            for s in &r.stages {
                *stages
                    .entry(s.stage)
                    .or_default()
                    .entry(s.outcome.kind())
                    .or_default() += 1;
            }
            *verdicts.entry(r.verdict).or_default() += 1;
        }
        Summary {
            entry: entry.to_string(),
            rev: rev.to_string(),
            total: results.len(),
            should_fail: results.iter().filter(|r| r.expect.should_fail).count(),
            stages,
            verdicts,
            stage_verdicts: count_stage_verdicts(results),
            unsupported,
            early_fail: {
                early_fail.sort_by(|a, b| {
                    a.id.as_bytes()
                        .cmp(b.id.as_bytes())
                        .then(a.stage.cmp(&b.stage))
                });
                early_fail
            },
            subsets: BTreeMap::new(),
        }
    }

    /// 部分集合 `name` (ケース ID の集合 `ids`) の集計を足す。
    pub fn add_subset(
        &mut self,
        name: &str,
        ids: &std::collections::BTreeSet<String>,
        results: &[CaseResult],
    ) {
        let picked: Vec<&CaseResult> = results.iter().filter(|r| ids.contains(&r.id)).collect();
        let mut verdicts: BTreeMap<Verdict, usize> =
            Verdict::FINAL.into_iter().map(|v| (v, 0)).collect();
        for r in &picked {
            *verdicts.entry(r.verdict).or_default() += 1;
        }
        self.subsets.insert(
            name.to_string(),
            SubsetSummary {
                cases: picked.len(),
                missing: ids.len() - picked.len(),
                total: ids.len(),
                verdicts,
                stage_verdicts: count_stage_verdicts(picked),
            },
        );
    }

    /// 0 でない件数を、人間向けに 1 行ずつ返す (標準出力用)。
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "{}: {} cases ({} should_fail)",
            self.entry, self.total, self.should_fail
        )];
        for (stage, kinds) in &self.stages {
            let parts: Vec<String> = kinds
                .iter()
                .filter(|(_, n)| **n > 0)
                .map(|(k, n)| format!("{k:?} {n}"))
                .collect();
            if !parts.is_empty() {
                out.push(format!("  {stage}: {}", parts.join(", ")));
            }
        }
        let v: Vec<String> = self
            .verdicts
            .iter()
            .map(|(k, n)| format!("{k:?} {n}"))
            .collect();
        out.push(format!("  verdict: {}", v.join(", ")));
        let sv_line = |label: &str, t: &PerStage<StageVerdictCounts>, out: &mut Vec<String>| {
            for s in Stage::ALL {
                let c = t.get(s);
                if c.denominator() == 0 {
                    continue;
                }
                out.push(format!(
                    "  {label}{s}: AsExpected {}/{} ({:.1}%), Unexpected {}, EarlyFail {}, Undetermined {}, excluded {}",
                    c.as_expected,
                    c.denominator(),
                    100.0 * c.as_expected as f64 / c.denominator() as f64,
                    c.unexpected,
                    c.early_fail,
                    c.undetermined,
                    c.excluded
                ));
            }
        };
        sv_line("stage verdict ", &self.stage_verdicts, &mut out);
        for (name, sub) in &self.subsets {
            out.push(format!(
                "  subset {name}: {} cases ({} missing)",
                sub.cases, sub.missing
            ));
            let n = |v: Verdict| sub.verdicts.get(&v).copied().unwrap_or(0);
            let ok = n(Verdict::AsExpected);
            // 分母は固定の一覧の件数 (cases + missing)
            out.push(format!(
                "    verdict: AsExpected {ok}/{} ({:.1}%), Unexpected {}, Undetermined {}, missing {}",
                sub.total,
                100.0 * ok as f64 / sub.total.max(1) as f64,
                n(Verdict::Unexpected),
                n(Verdict::Undetermined),
                sub.missing
            ));
            sv_line("  ", &sub.stage_verdicts, &mut out);
        }
        out
    }
}

/// 既定の出力先 `<target>/corpus-results/<entry>/`。
///
/// `<target>` は、既定のマニフェスト (`<repo>/corpus/manifest.toml`) が見つかれば `<repo>/target`、
/// 見つからなければカレントディレクトリの `target`。
pub fn default_out_dir(default_manifest: Option<&Path>, entry: &str) -> PathBuf {
    let base = default_manifest
        .and_then(|m| m.parent())
        .and_then(|corpus| corpus.parent())
        .map_or_else(|| PathBuf::from("target"), |repo| repo.join("target"));
    base.join("corpus-results").join(entry)
}

/// `out` に `results.jsonl` と `summary.json` を書く (ディレクトリは作る)。
pub fn write_results(out: &Path, summary: &Summary, results: &[CaseResult]) -> Result<(), Error> {
    fs::create_dir_all(out).map_err(|e| Error::io(out, e))?;

    let p = out.join(RESULTS_FILE);
    let f = fs::File::create(&p).map_err(|e| Error::io(&p, e))?;
    let mut w = BufWriter::new(f);
    for r in results {
        serde_json::to_writer(&mut w, &ResultLine::new(r))
            .map_err(|e| Error::Other(format!("{}: {e}", p.display())))?;
        w.write_all(b"\n").map_err(|e| Error::io(&p, e))?;
    }
    w.flush().map_err(|e| Error::io(&p, e))?;

    let p = out.join(SUMMARY_FILE);
    let mut text = serde_json::to_string_pretty(summary)
        .map_err(|e| Error::Other(format!("{}: {e}", p.display())))?;
    text.push('\n');
    fs::write(&p, text).map_err(|e| Error::io(&p, e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Expectation;
    use crate::stage::StageOutcome;
    use std::time::Duration;

    fn result(id: &str, should_fail: bool, us: u64) -> CaseResult {
        CaseResult {
            id: id.into(),
            expect: Expectation {
                should_fail,
                reason: None,
                target: Stage::Elaborate,
            },
            stages: vec![StageRecord {
                stage: Stage::Preprocess,
                outcome: StageOutcome::NotImplemented,
            }],
            verdict: Verdict::Undetermined,
            uvm: false,
            duration: Duration::from_micros(us),
        }
    }

    #[test]
    fn summary_counts_all_pairs() {
        let rs = vec![result("e/a", false, 1), result("e/b", true, 2)];
        let s = Summary::new("e", "r", &rs);
        assert_eq!(s.total, 2);
        assert_eq!(s.should_fail, 1);
        assert_eq!(s.stages.len(), 5);
        for (stage, kinds) in &s.stages {
            assert_eq!(kinds.len(), 6); // M1: Unsupported を足した
            for (k, n) in kinds {
                let want =
                    usize::from(*stage == Stage::Preprocess && *k == OutcomeKind::NotImplemented)
                        * 2;
                assert_eq!(*n, want, "{stage:?} {k:?}");
            }
        }
        assert_eq!(s.verdicts[&Verdict::Undetermined], 2);
        assert_eq!(s.verdicts[&Verdict::AsExpected], 0);
        let lines = s.lines();
        assert_eq!(lines[0], "e: 2 cases (1 should_fail)");
        assert_eq!(lines[1], "  Preprocess: NotImplemented 2");
        assert_eq!(
            lines[2],
            "  verdict: AsExpected 0, Unexpected 0, Undetermined 2"
        );
        assert_eq!(
            lines[3],
            "  stage verdict Preprocess: AsExpected 0/2 (0.0%), Unexpected 0, EarlyFail 0, Undetermined 2, excluded 0"
        );
        // M1: 最終判定に EarlyFail は無い
        assert!(!s.verdicts.contains_key(&Verdict::EarlyFail));
    }

    #[test]
    fn result_line_shape() {
        let r = result("e/a", true, 7);
        assert_eq!(
            serde_json::to_string(&ResultLine::new(&r)).unwrap(),
            r#"{"id":"e/a","should_fail":true,"target":"Elaborate","stages":[{"stage":"Preprocess","outcome":"NotImplemented"}],"verdict":"Undetermined","stage_verdicts":{"preprocess":"Undetermined","parse":"Undetermined","elaborate":"Undetermined","simulate":"Excluded","compare":"Excluded"},"duration_us":7}"#
        );
    }

    // TC80 (5): 所要時間以外は決定的
    #[test]
    fn output_is_deterministic_except_duration() {
        let d = tempfile::tempdir().unwrap();
        let run = |dir: &Path, us: u64| {
            let rs = vec![result("e/a", false, us), result("e/b", true, us + 1)];
            write_results(dir, &Summary::new("e", "r", &rs), &rs).unwrap();
        };
        let a = d.path().join("a");
        let b = d.path().join("b/c");
        run(&a, 1);
        run(&b, 1000);
        let strip = |p: &Path| {
            fs::read_to_string(p.join(RESULTS_FILE))
                .unwrap()
                .lines()
                .map(|l| l.split(",\"duration_us\":").next().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(&a), strip(&b));
        assert_eq!(strip(&a).len(), 2);
        assert_eq!(
            fs::read(a.join(SUMMARY_FILE)).unwrap(),
            fs::read(b.join(SUMMARY_FILE)).unwrap()
        );
        let v: serde_json::Value =
            serde_json::from_slice(&fs::read(a.join(SUMMARY_FILE)).unwrap()).unwrap();
        assert_eq!(v["stages"]["Preprocess"]["NotImplemented"], 2);
        assert_eq!(v["verdicts"]["Undetermined"], 2);
    }

    #[test]
    fn default_out_dir_uses_repo_target() {
        assert_eq!(
            default_out_dir(Some(Path::new("/r/corpus/manifest.toml")), "sv-tests"),
            PathBuf::from("/r/target/corpus-results/sv-tests")
        );
        assert_eq!(
            default_out_dir(None, "x"),
            PathBuf::from("target/corpus-results/x")
        );
    }

    /// test-plan §6.2 の合成ケース 1 件。`p`/`pa` は Preprocess/Parse の結果 (`None` = 未実行)。
    /// Parse の後に Elaborate があれば (target ≥ Elaborate で Parse が Pass)、M1a のとおり NotImplemented。
    fn synth(
        id: &str,
        uvm: bool,
        sf: bool,
        target: Stage,
        p: StageOutcome,
        pa: Option<StageOutcome>,
    ) -> CaseResult {
        let mut stages = vec![StageRecord {
            stage: Stage::Preprocess,
            outcome: p.clone(),
        }];
        if p == StageOutcome::Pass
            && target >= Stage::Parse
            && let Some(o) = pa
        {
            let pass = o == StageOutcome::Pass;
            stages.push(StageRecord {
                stage: Stage::Parse,
                outcome: o,
            });
            if pass && target >= Stage::Elaborate {
                stages.push(StageRecord {
                    stage: Stage::Elaborate,
                    outcome: StageOutcome::NotImplemented,
                });
            }
        }
        let expect = Expectation {
            should_fail: sf,
            reason: None,
            target,
        };
        let verdict = crate::stage::judge(&expect, &stages);
        CaseResult {
            id: id.into(),
            expect,
            stages,
            verdict,
            uvm,
            duration: Duration::ZERO,
        }
    }

    // TC18 (test-plan §6.2): 12 件の合成ケースの段階判定・最終判定の集計
    #[test]
    fn tc18_synthetic_aggregate() {
        use Stage::{Elaborate as E, Parse as Pa, Preprocess as P, Simulate as S};
        use StageOutcome as O;
        let fail = |c: &str| O::Fail {
            category: c.into(),
            message: format!("{c} message"),
        };
        let unsup = O::Unsupported {
            feature: "SystemVerilog data type `logic`".into(),
        };
        let uvm_skip = O::Skipped {
            reason: crate::stage::UVM_SKIP_REASON.into(),
        };
        let rs = vec![
            synth("c01", false, false, Pa, O::Pass, Some(O::Pass)),
            synth("c02", false, false, E, O::Pass, Some(fail("SY0001"))),
            synth("c03", false, true, P, fail("PP0001"), None),
            synth("c04", false, true, P, O::Pass, Some(O::Pass)),
            synth("c05", false, true, S, O::Pass, Some(O::Pass)),
            synth("c06", false, true, S, fail("PP0030"), None),
            synth("c07", false, true, E, O::Pass, Some(fail("SY0001"))),
            synth("c08", false, true, Pa, O::Pass, Some(fail("SY0002"))),
            synth("c09", false, false, E, O::Pass, Some(unsup.clone())),
            synth("c10", true, false, E, uvm_skip, None),
            synth("c11", false, false, Pa, O::Timeout, None),
            synth("c12", false, true, Pa, O::Pass, Some(O::Pass)),
        ];
        let want_final = [
            Verdict::AsExpected,
            Verdict::Unexpected,
            Verdict::AsExpected,
            Verdict::Unexpected,
            Verdict::Undetermined,
            Verdict::AsExpected,
            Verdict::AsExpected,
            Verdict::AsExpected,
            Verdict::Undetermined,
            Verdict::Undetermined,
            Verdict::Undetermined,
            Verdict::Unexpected,
        ];
        for (r, w) in rs.iter().zip(want_final) {
            assert_eq!(r.verdict, w, "{}", r.id);
        }
        // ケースごとの段階判定 (test-plan §6.2 の表の P と Pa の列。None は対象外)
        use Verdict::{AsExpected as A, EarlyFail as EF, Undetermined as U, Unexpected as X};
        let want_stage: [(Option<Verdict>, Option<Verdict>); 12] = [
            (Some(A), Some(A)),
            (Some(A), Some(X)),
            (Some(A), None),
            (Some(X), None),
            (Some(A), Some(A)),
            (Some(EF), Some(U)),
            (Some(A), Some(EF)),
            (Some(A), Some(A)),
            (Some(A), Some(U)),
            (None, None),
            (Some(U), Some(U)),
            (Some(A), Some(X)),
        ];
        for (r, (p, pa)) in rs.iter().zip(want_stage) {
            assert_eq!(r.stage_verdict(P), p, "{} Preprocess", r.id);
            assert_eq!(r.stage_verdict(Pa), pa, "{} Parse", r.id);
        }
        let s = Summary::new("e", "r", &rs);
        assert_eq!(
            s.stage_verdicts.preprocess,
            StageVerdictCounts {
                as_expected: 8,
                unexpected: 1,
                early_fail: 1,
                undetermined: 1,
                excluded: 1
            }
        );
        assert_eq!(s.stage_verdicts.preprocess.denominator(), 11);
        assert_eq!(
            s.stage_verdicts.parse,
            StageVerdictCounts {
                as_expected: 3,
                unexpected: 2,
                early_fail: 1,
                undetermined: 3,
                excluded: 3
            }
        );
        assert_eq!(s.stage_verdicts.parse.denominator(), 9);
        assert_eq!(s.verdicts[&Verdict::AsExpected], 5);
        assert_eq!(s.verdicts[&Verdict::Unexpected], 3);
        assert_eq!(s.verdicts[&Verdict::Undetermined], 4);
        assert_eq!(s.unsupported.len(), 1);
        assert_eq!(s.unsupported["SystemVerilog data type `logic`"], 1);
        assert_eq!(
            s.early_fail
                .iter()
                .map(|e| (e.id.as_str(), e.stage, e.category.as_str()))
                .collect::<Vec<_>>(),
            [("c06", P, "PP0030"), ("c07", Pa, "SY0001")]
        );
        // 部分集合の集計
        let mut s = s;
        let ids: std::collections::BTreeSet<String> =
            ["c01", "c02", "zz"].iter().map(|x| x.to_string()).collect();
        s.add_subset("m1", &ids, &rs);
        let sub = &s.subsets["m1"];
        assert_eq!((sub.cases, sub.missing), (2, 1));
        // M2-T4-fix の 4: 最終判定の件数。分母は固定の一覧の件数 (今回の結果に無い zz も数える)
        assert_eq!(sub.total, 3);
        assert_eq!(sub.verdicts[&Verdict::AsExpected], 1);
        assert_eq!(sub.verdicts[&Verdict::Unexpected], 1);
        assert_eq!(sub.verdicts[&Verdict::Undetermined], 0);
        assert!(
            s.lines().contains(
                &"    verdict: AsExpected 1/3 (33.3%), Unexpected 1, Undetermined 0, missing 1"
                    .to_string()
            ),
            "{:?}",
            s.lines()
        );
        assert_eq!(sub.stage_verdicts.parse.as_expected, 1);
        assert_eq!(sub.stage_verdicts.parse.unexpected, 1);
        // JSON の形 (M1 plan.md §8.2)
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["stage_verdicts"]["preprocess"]["as_expected"], 8);
        assert_eq!(v["stage_verdicts"]["parse"]["early_fail"], 1);
        assert_eq!(v["stage_verdicts"]["parse"]["excluded"], 3);
        assert_eq!(
            v["subsets"]["m1"]["stage_verdicts"]["parse"]["unexpected"],
            1
        );
        assert_eq!(v["subsets"]["m1"]["verdicts"]["AsExpected"], 1);
        assert_eq!(v["subsets"]["m1"]["total"], 3);
        assert_eq!(v["early_fail"][0]["id"], "c06");
        let line = serde_json::to_value(ResultLine::new(&rs[6])).unwrap();
        assert_eq!(line["stage_verdicts"]["preprocess"], "AsExpected");
        assert_eq!(line["stage_verdicts"]["parse"], "EarlyFail");
        assert_eq!(line["stage_verdicts"]["simulate"], "Excluded");
    }
}
