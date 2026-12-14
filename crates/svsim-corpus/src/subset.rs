//! ケースの部分集合の選択 (`svsim-corpus subset NAME --rule <規則>`)。
//!
//! docs/milestones/M1/plan.md §8.3。M1-T21 は枠 (規則の trait、選択、出力、CLI) だけを作る。
//! M1 の規則 (`--rule m1`: 1364-2005 に無いキーワード・SV の演算子・`'0` 等を含まないケース。
//! `uvm` タグのケースは除く) は字句解析器 (`svsim-syntax`) を使うので、M1-T7 が実装して
//! `main.rs` の規則の対応表に登録する。M1-T31 で、sv-sim のパーサが SystemVerilog の構文として
//! `UN0001` を出すケースも外すよう広げた (外した理由は `subset --explain` で出す)。
//!
//! 出力はケース ID を 1 行に 1 つ、ID のバイト順に並べたもの (ソースの内容は含まない)。
//! `corpus/subsets/<entry>-<rule>.txt` としてコミットする想定。

use std::io::{self, Write};

use crate::Error;
use crate::discover::TestCase;
use crate::stage::RunEnv;

/// 部分集合の規則。
pub trait SubsetRule: Sync {
    /// 規則の名前 (`--rule` の値)。
    fn name(&self) -> &str;

    /// ケースを部分集合に含めるか。`env` はケースのファイルを読むためのもの。
    ///
    /// エラーを返すと選択全体を中止する (部分集合が黙って欠けないように)。
    fn includes(&self, case: &TestCase, env: &RunEnv) -> Result<bool, Error>;

    /// ケースを部分集合から外す理由 (含めるなら `None`)。`subset --explain` が使う
    /// (外れたケースを独立に検算できるように。M1 plan.md §8.3)。
    ///
    /// 既定の実装は [`SubsetRule::includes`] から作り、理由を `excluded` とだけ書く。規則は
    /// `includes` と矛盾しない理由を返すよう上書きしてよい。
    fn exclusion_reason(&self, case: &TestCase, env: &RunEnv) -> Result<Option<String>, Error> {
        Ok((!self.includes(case, env)?).then(|| "excluded".to_string()))
    }
}

/// 規則に合うケースを選ぶ。結果は ID のバイト順 (決定性のため。入力の順序に依らない)。
pub fn select<'c>(
    rule: &dyn SubsetRule,
    cases: &'c [TestCase],
    env: &RunEnv,
) -> Result<Vec<&'c TestCase>, Error> {
    let mut out = Vec::new();
    for c in cases {
        if rule.includes(c, env)? {
            out.push(c);
        }
    }
    out.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));
    Ok(out)
}

/// 規則が外すケースと、その理由 ([`SubsetRule::exclusion_reason`])。ID のバイト順。
pub fn explain<'c>(
    rule: &dyn SubsetRule,
    cases: &'c [TestCase],
    env: &RunEnv,
) -> Result<Vec<(&'c TestCase, String)>, Error> {
    let mut out = Vec::new();
    for c in cases {
        if let Some(r) = rule.exclusion_reason(c, env)? {
            out.push((c, r));
        }
    }
    out.sort_by(|a, b| a.0.id.as_bytes().cmp(b.0.id.as_bytes()));
    Ok(out)
}

/// 外したケースを `<ID>\t<理由>` の形で 1 行に 1 つ書く (理由の中のタブと改行は空白にする)。
pub fn write_reasons<W: Write>(mut w: W, excluded: &[(&TestCase, String)]) -> io::Result<()> {
    for (c, r) in excluded {
        let r: String = r
            .chars()
            .map(|ch| {
                if matches!(ch, '\t' | '\n' | '\r') {
                    ' '
                } else {
                    ch
                }
            })
            .collect();
        writeln!(w, "{}\t{}", c.id, r)?;
    }
    w.flush()
}

/// 選んだケースの ID を 1 行に 1 つ書く。
pub fn write_ids<W: Write>(mut w: W, selected: &[&TestCase]) -> io::Result<()> {
    for c in selected {
        writeln!(w, "{}", c.id)?;
    }
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::sv_tests_case;
    use std::path::{Path, PathBuf};

    fn case(id: &str, text: &str) -> TestCase {
        sv_tests_case(id.into(), Path::new("tests"), Path::new("a.sv"), text)
            .0
            .unwrap()
    }

    fn env() -> RunEnv {
        RunEnv {
            checkout_dir: PathBuf::from("/nonexistent"),
        }
    }

    /// タグに `keep` を含むケースを選ぶ、テスト用の規則。
    struct TagRule;

    impl SubsetRule for TagRule {
        fn name(&self) -> &str {
            "tag"
        }
        fn includes(&self, case: &TestCase, _: &RunEnv) -> Result<bool, Error> {
            Ok(case
                .meta
                .get("tags")
                .is_some_and(|t| t.split_whitespace().any(|w| w == "keep")))
        }
    }

    struct FailRule;

    impl SubsetRule for FailRule {
        fn name(&self) -> &str {
            "fail"
        }
        fn includes(&self, case: &TestCase, _: &RunEnv) -> Result<bool, Error> {
            if case.id.ends_with("bad.sv") {
                Err(Error::Other("boom".into()))
            } else {
                Ok(true)
            }
        }
    }

    #[test]
    fn select_sorts_by_id_and_writes_lines() {
        // 入力の順序に依らず ID のバイト順
        let cases = vec![
            case("e/b.sv", ":tags: keep\n"),
            case("e/a.sv", ":tags: x keep\n"),
            case("e/B.sv", ":tags: keep\n"),
            case("e/c.sv", ":tags: other\n"),
        ];
        let sel = select(&TagRule, &cases, &env()).unwrap();
        let ids: Vec<&str> = sel.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["e/B.sv", "e/a.sv", "e/b.sv"]);
        let mut buf = Vec::new();
        write_ids(&mut buf, &sel).unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "e/B.sv\ne/a.sv\ne/b.sv\n");
        assert_eq!(TagRule.name(), "tag");
    }

    // 既定の exclusion_reason は includes から作る。explain は外したケースだけを ID の順に
    #[test]
    fn explain_lists_excluded_cases() {
        let cases = vec![
            case("e/b.sv", ":tags: other\n"),
            case("e/a.sv", ":tags: keep\n"),
            case("e/A.sv", ":tags: other\n"),
        ];
        let ex = explain(&TagRule, &cases, &env()).unwrap();
        let ids: Vec<&str> = ex.iter().map(|(c, _)| c.id.as_str()).collect();
        assert_eq!(ids, ["e/A.sv", "e/b.sv"]);
        assert!(ex.iter().all(|(_, r)| r == "excluded"));
        let mut buf = Vec::new();
        let tricky = vec![(&cases[0], "a\tb\nc".to_string())];
        write_reasons(&mut buf, &tricky).unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "e/b.sv\ta b c\n");
        assert!(explain(&FailRule, &[case("e/bad.sv", "")], &env()).is_err());
    }

    #[test]
    fn rule_error_aborts() {
        let cases = vec![case("e/a.sv", ""), case("e/bad.sv", "")];
        assert!(select(&FailRule, &cases, &env()).is_err());
        assert_eq!(FailRule.name(), "fail");
    }
}
