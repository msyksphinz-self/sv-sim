//! ivtest の M2 の部分集合 `ivtest-m2` の規則 (M2 plan.md §9.2、test-plan §9.1、M2-T4)。
//!
//! 基準の計測 (B0。`svsim-corpus run ivtest` の `results.jsonl`) から、**最初のエラーが M2 の `UN` コード**
//! のケースを選び、区分 (M2a/M2b) を付ける。`svsim-corpus subset ivtest --rule m2 --results <results.jsonl>`
//! が使い、結果を `corpus/subsets/ivtest-m2.txt` に固定する (以後、計測のたびに作り直さない)。
//!
//! # 最初のエラー ([`first_error`])
//!
//! ケースの段階の結果 (`stages`) で最初に `Pass` でない段階の結果が
//! - `Unsupported { feature }` なら、`feature` の先頭のコード (`UN0207: gate instantiation` の `UN0207`)。
//! - `Fail { category }` なら `category` (診断のコード。`panic` 等のこともある)。
//! - それ以外 (`Skipped`・`Timeout`・`NotImplemented`) はエラーのコードが無い (部分集合に入らない)。
//!
//! # M2 の `UN` コードと区分 ([`classify`])
//!
//! test-plan §9.1 の集合 (plan §1.4 の棚卸し)。マネージャ回答 Q-1 で `%v` (`UN0218`) は M2a。
//!
//! | 区分 | コード |
//! |---|---|
//! | M2a | `UN0201` `UN0202` `UN0203` `UN0207` `UN0208` `UN0211` `UN0302` `UN0401`、`UN0218` のうち `%v` |
//! | M2b | `UN0204` `UN0205` `UN0206` `UN0209` `UN0210` `UN0301` `UN0303`、`UN0213` のうち [`M2_SYSTEM_NAMES`] の名前、`UN0215` のうち階層名の途中の選択、パーサの `UN0001` のうち階層名の途中の選択 (下の注) |
//!
//! - `UN0213`: 表 (`svsim-mir` の `systask.rs`) で `support: M2` の名前だけ。基準の計測の HEAD
//!   (9f9a28e) の表から写した固定の一覧 [`M2_SYSTEM_NAMES`] で判定する (後で表が `EXEC` に変わっても、
//!   規則の結果が変わらないように)。表に無い名前 (`unknown system function`) と `M3` の名前は入れない。
//! - `UN0215`: sema の「a select inside a hierarchical name」(`planned for M2`) だけ。他の `UN0215`
//!   (SV の型・演算子・リテラル) は M3。
//! - **パーサの `UN0001`「hierarchical name with a select or member access」** (`planned for M2`): plan §1.4
//!   の `UN0215` の行が「sema / パーサ (`parser/expr.rs` の "hierarchical name with a select")」として
//!   挙げているもの (パーサはコード `UN0001` で出す)。基準の計測の 18 件はすべて generate のブロックや
//!   インスタンスの配列の要素を通る階層名 (`g[0].x`、`U[1].n`) なので M2b に入れる。他の `UN0001`
//!   (UDP、SV の構文) は入れない。
//! - それ以外 (`UN0212` 等の M3/M7、`UN0220` の specparam、SV の `UN0001`、UDP) は入れない。

use std::fmt;
use std::io::{self, Write};

/// M2 の区分。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum M2Part {
    /// M2a (ネット・強度・inout)。
    M2a,
    /// M2b (階層と手続きの残り)。
    M2b,
}

impl M2Part {
    /// 表記 (`M2a` / `M2b`)。
    pub fn as_str(self) -> &'static str {
        match self {
            M2Part::M2a => "M2a",
            M2Part::M2b => "M2b",
        }
    }
}

impl fmt::Display for M2Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// M2a のコード (`UN0218` の `%v` を除く)。
pub const M2A_CODES: &[&str] = &[
    "UN0201", "UN0202", "UN0203", "UN0207", "UN0208", "UN0211", "UN0302", "UN0401",
];

/// M2b のコード (`UN0213`・`UN0215`・パーサの `UN0001` の条件付きのものを除く)。
pub const M2B_CODES: &[&str] = &[
    "UN0204", "UN0205", "UN0206", "UN0209", "UN0210", "UN0301", "UN0303",
];

/// `UN0213` のうち M2 の名前 (基準の計測の HEAD の `svsim-mir` の表で `support: M2` のもの。モジュールの doc)。
pub const M2_SYSTEM_NAMES: &[&str] = &[
    "$writememh",
    "$writememb",
    "$fclose",
    "$fdisplay",
    "$fdisplayb",
    "$fdisplayo",
    "$fdisplayh",
    "$fwrite",
    "$fwriteb",
    "$fwriteo",
    "$fwriteh",
    "$fstrobe",
    "$fmonitor",
    "$fflush",
    "$ln",
    "$log10",
    "$exp",
    "$sqrt",
    "$pow",
    "$fopen",
    "$fgetc",
    "$feof",
];

/// sema の `UN0215` のうち M2 のもの (階層名の途中の選択) の機能の名前。
pub const UN0215_M2_FEATURE: &str = "a select inside a hierarchical name";

/// パーサの `UN0001` のうち M2 のもの (階層名の途中の選択) の機能の名前。
pub const UN0001_M2_FEATURE: &str = "hierarchical name with a select or member access";

/// 最初のエラー ([`first_error`])。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FirstError {
    /// 段階の名前 (`Parse` 等)。
    pub stage: String,
    /// コード (`UN0207`、`SM0003`、`panic` 等)。
    pub code: String,
    /// 内容 (`Unsupported` はコードの後の機能の名前、`Fail` はメッセージ)。
    pub detail: String,
}

/// `results.jsonl` の 1 行 (JSON) から最初のエラーを取る (モジュールの doc)。
pub fn first_error(record: &serde_json::Value) -> Option<FirstError> {
    let stages = record.get("stages")?.as_array()?;
    let s = stages
        .iter()
        .find(|s| s.get("outcome").and_then(|o| o.as_str()) != Some("Pass"))?;
    let stage = s.get("stage")?.as_str()?.to_string();
    match s.get("outcome")?.as_str()? {
        "Unsupported" => {
            let f = s.get("feature")?.as_str()?;
            let (code, detail) = f.split_once(": ").unwrap_or((f, ""));
            Some(FirstError {
                stage,
                code: code.to_string(),
                detail: detail.to_string(),
            })
        }
        "Fail" => Some(FirstError {
            stage,
            code: s.get("category")?.as_str()?.to_string(),
            detail: s
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("")
                .to_string(),
        }),
        _ => None,
    }
}

/// `UN0213` の機能の名前 (`system function `$fopen``、`unknown system task `$x``) から名前と、
/// 表に無い名前か (`unknown`) を取る。
pub fn un0213_name(detail: &str) -> Option<(&str, bool)> {
    let start = detail.find('`')?;
    let rest = &detail[start + 1..];
    let end = rest.find('`')?;
    Some((&rest[..end], detail.starts_with("unknown ")))
}

/// コードと内容から区分を決める (モジュールの doc の表)。M2 のコードでなければ `None`。
pub fn classify(code: &str, detail: &str) -> Option<M2Part> {
    if M2A_CODES.contains(&code) {
        return Some(M2Part::M2a);
    }
    if M2B_CODES.contains(&code) {
        return Some(M2Part::M2b);
    }
    match code {
        "UN0218" if detail.contains("'%v'") || detail.contains("'%V'") => Some(M2Part::M2a),
        "UN0213" => match un0213_name(detail) {
            Some((name, false)) if M2_SYSTEM_NAMES.contains(&name) => Some(M2Part::M2b),
            _ => None,
        },
        "UN0215" if detail.starts_with(UN0215_M2_FEATURE) => Some(M2Part::M2b),
        "UN0001" if detail.starts_with(UN0001_M2_FEATURE) => Some(M2Part::M2b),
        _ => None,
    }
}

/// 部分集合の 1 件。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct M2Entry {
    /// ケースの id。
    pub id: String,
    /// 区分。
    pub part: M2Part,
    /// 最初のエラー。
    pub first: FirstError,
}

/// 選ばなかったケースの理由 (`subset --explain` 用)。
pub fn exclusion_reason(first: Option<&FirstError>) -> String {
    match first {
        None => "no error code (passed, or stopped by Skipped/Timeout/NotImplemented)".to_string(),
        Some(f) => format!(
            "first error {} at {} is not an M2 UN code: {}",
            f.code, f.stage, f.detail
        ),
    }
}

/// `results.jsonl` の中身から選ぶ。`(選んだもの, 選ばなかったもの (id, 理由))`。どちらも id のバイト順。
///
/// JSON として読めない行があれば `Err` (行番号付き)。
#[allow(clippy::type_complexity)]
pub fn select_from_results(text: &str) -> Result<(Vec<M2Entry>, Vec<(String, String)>), String> {
    let mut picked = Vec::new();
    let mut rest = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let v: serde_json::Value =
            serde_json::from_str(line).map_err(|e| format!("line {}: {e}", i + 1))?;
        let id = v
            .get("id")
            .and_then(|x| x.as_str())
            .ok_or_else(|| format!("line {}: no `id`", i + 1))?
            .to_string();
        let first = first_error(&v);
        match first
            .as_ref()
            .and_then(|f| classify(&f.code, &f.detail).map(|p| (p, f.clone())))
        {
            Some((part, first)) => picked.push(M2Entry { id, part, first }),
            None => rest.push((id, exclusion_reason(first.as_ref()))),
        }
    }
    picked.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));
    rest.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    Ok((picked, rest))
}

/// 部分集合を `<id>\t<区分>\t<コード>` の形で 1 行に 1 つ書く (`corpus/subsets/ivtest-m2.txt` の形)。
pub fn write_entries<W: Write>(mut w: W, entries: &[M2Entry]) -> io::Result<()> {
    for e in entries {
        writeln!(w, "{}\t{}\t{}", e.id, e.part, e.first.code)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(stages: &str) -> serde_json::Value {
        serde_json::from_str(&format!("{{\"id\":\"iv/a\",\"stages\":{stages}}}")).unwrap()
    }

    #[test]
    fn first_error_of_records() {
        let r = rec(
            r#"[{"stage":"Preprocess","outcome":"Pass"},{"stage":"Parse","outcome":"Unsupported","feature":"UN0207: gate instantiation"}]"#,
        );
        assert_eq!(
            first_error(&r),
            Some(FirstError {
                stage: "Parse".into(),
                code: "UN0207".into(),
                detail: "gate instantiation".into()
            })
        );
        let r = rec(
            r#"[{"stage":"Preprocess","outcome":"Pass"},{"stage":"Elaborate","outcome":"Fail","category":"SM0003","message":"m"}]"#,
        );
        assert_eq!(first_error(&r).unwrap().code, "SM0003");
        for s in [
            r#"[{"stage":"Preprocess","outcome":"Skipped","reason":"r"}]"#,
            r#"[{"stage":"Preprocess","outcome":"Pass"},{"stage":"Simulate","outcome":"Timeout"}]"#,
            r#"[{"stage":"Preprocess","outcome":"Pass"}]"#,
        ] {
            assert_eq!(first_error(&rec(s)), None, "{s}");
        }
    }

    // test-plan §9.1 の集合と区分
    #[test]
    fn classification() {
        for c in M2A_CODES {
            assert_eq!(classify(c, "x"), Some(M2Part::M2a), "{c}");
        }
        for c in M2B_CODES {
            assert_eq!(classify(c, "x"), Some(M2Part::M2b), "{c}");
        }
        // Q-1: %v は M2a、他の書式は M3
        assert_eq!(
            classify(
                "UN0218",
                "unsupported: format specification '%v' in `$monitor` (planned for M3)"
            ),
            Some(M2Part::M2a)
        );
        assert_eq!(
            classify(
                "UN0218",
                "unsupported: format specification '%u' in `$display` (planned for M3)"
            ),
            None
        );
        // UN0213: 表の M2 の名前だけ
        assert_eq!(
            classify("UN0213", "system function `$fopen`"),
            Some(M2Part::M2b)
        );
        assert_eq!(
            classify("UN0213", "system task `$writememh`"),
            Some(M2Part::M2b)
        );
        assert_eq!(classify("UN0213", "system function `$bits`"), None);
        assert_eq!(
            classify("UN0213", "unknown system function `$sscanf`"),
            None
        );
        assert_eq!(classify("UN0213", "unknown system task `$fopen`"), None);
        // UN0215 / パーサの UN0001 は階層名の途中の選択だけ
        assert_eq!(classify("UN0215", UN0215_M2_FEATURE), Some(M2Part::M2b));
        assert_eq!(
            classify("UN0215", "SystemVerilog multiple packed dimensions"),
            None
        );
        assert_eq!(classify("UN0001", UN0001_M2_FEATURE), Some(M2Part::M2b));
        assert_eq!(classify("UN0001", "user-defined primitive (UDP)"), None);
        assert_eq!(
            classify("UN0001", "SystemVerilog assignment operator"),
            None
        );
        // M2 でない UN と UN 以外
        for c in [
            "UN0212", "UN0214", "UN0216", "UN0219", "UN0220", "SM0003", "panic",
        ] {
            assert_eq!(classify(c, "x"), None, "{c}");
        }
    }

    #[test]
    fn un0213_names() {
        assert_eq!(
            un0213_name("system function `$fopen`"),
            Some(("$fopen", false))
        );
        assert_eq!(
            un0213_name("unknown system task `$q_initialize`"),
            Some(("$q_initialize", true))
        );
        assert_eq!(un0213_name("no name"), None);
    }

    // M2_SYSTEM_NAMES は表の名前で、重複が無い
    #[test]
    fn m2_system_names_are_unique() {
        let mut v = M2_SYSTEM_NAMES.to_vec();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), M2_SYSTEM_NAMES.len());
        assert!(M2_SYSTEM_NAMES.iter().all(|n| n.starts_with('$')));
    }

    // 表で support: M2 の名前はすべて一覧にあり、一覧の名前はすべて表にある (表が EXEC に変わった後も
    // 一覧は固定のまま。前半はそのとき空になる)
    #[test]
    fn m2_system_names_match_the_table() {
        use svsim_mir::{SYS_FUNCS, SYS_TASKS, Support, SysFuncId, SysTaskId};
        let m2 = Support::Unsupported { until: "M2" };
        for n in SYS_TASKS
            .iter()
            .filter(|i| i.support == m2)
            .map(|i| i.name)
            .chain(SYS_FUNCS.iter().filter(|i| i.support == m2).map(|i| i.name))
        {
            assert!(M2_SYSTEM_NAMES.contains(&n), "{n}");
        }
        for n in M2_SYSTEM_NAMES {
            assert!(
                SysTaskId::from_name(n).is_some() || SysFuncId::from_name(n).is_some(),
                "{n}"
            );
        }
    }

    #[test]
    fn select_and_write() {
        let text = concat!(
            r#"{"id":"iv/z","stages":[{"stage":"Preprocess","outcome":"Pass"},{"stage":"Parse","outcome":"Unsupported","feature":"UN0206: generate"}]}"#,
            "\n",
            r#"{"id":"iv/b","stages":[{"stage":"Preprocess","outcome":"Pass"},{"stage":"Elaborate","outcome":"Unsupported","feature":"UN0207: gate instantiation"}]}"#,
            "\n\n",
            r#"{"id":"iv/c","stages":[{"stage":"Preprocess","outcome":"Pass"}]}"#,
            "\n",
            r#"{"id":"iv/d","stages":[{"stage":"Parse","outcome":"Unsupported","feature":"UN0001: user-defined primitive (UDP)"}]}"#,
            "\n",
        );
        let (picked, rest) = select_from_results(text).unwrap();
        let ids: Vec<&str> = picked.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["iv/b", "iv/z"]);
        let mut out = Vec::new();
        write_entries(&mut out, &picked).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "iv/b\tM2a\tUN0207\niv/z\tM2b\tUN0206\n"
        );
        let rest_ids: Vec<&str> = rest.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(rest_ids, ["iv/c", "iv/d"]);
        assert!(rest[1].1.contains("UN0001"));
        assert!(select_from_results("{not json}\n").is_err());
        assert!(select_from_results("{\"stages\":[]}\n").is_err());
    }
}
