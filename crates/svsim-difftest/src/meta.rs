//! 設計ごとの `meta.toml` (plan.md §9.2)。
//!
//! ```toml
//! top = "top"                       # 必須。最上位モジュール名
//! description = "同期 FIFO"         # 任意。設計の説明
//! files = ["top.v", "fifo.v"]       # 任意。省略時はディレクトリ直下の *.v を名前のバイト順で全部
//! defines = ["DEPTH=8"]             # 任意。iverilog の -D / sv-sim の +define+
//! plusargs = ["+seed=3"]            # 任意。実行時の引数 (各要素は '+' で始まる)
//! vcd = "dump.vcd"                  # 任意。設計が $dumpfile で書く VCD (比べる設計だけ)
//! known_diff = ["V-8"]              # 任意。Icarus と sv-sim の既知の差 (§12 の ID だけ)
//! known_diff_reason = "..."         # known_diff があるとき必須。差の理由
//! covers = ["fifo", "readmemh"]     # 任意。§9.2 のカバー一覧のどれを含むか (TC38 の表用)
//! b1 = 1                            # 任意。§9.2 の B-1 の必須設計の番号 (1〜5)
//! timeout_sec = 60                  # 任意。1 回の実行の制限時間 (既定 60 秒)
//! [verilator]                       # 予約 (M1 では使わない。Q-4)
//! ```
//!
//! 知らないキーは誤り (`deny_unknown_fields`) にして、綴りの誤りを早く見つける。

use std::fmt;

use serde::Deserialize;

/// `known_diff` に書いてよい VCS 確認リストの ID (plan.md §12 のうち、Icarus が規格と違う挙動の項目)。
///
/// 現時点では V-8 (条件が X の `?:` で両側が z、§11.4.11) だけ。増やすときは plan.md §12 と合わせる。
pub const KNOWN_DIFF_IDS: &[&str] = &["V-8"];

/// 既定の実行の制限時間 (秒)。
pub const DEFAULT_TIMEOUT_SEC: u64 = 60;

/// `meta.toml` の中身。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    /// 最上位モジュール名。
    pub top: String,
    /// 設計の説明。
    #[serde(default)]
    pub description: Option<String>,
    /// 渡すソースファイル (設計のディレクトリからの相対パス)。`None` なら直下の `*.v` 全部。
    #[serde(default)]
    pub files: Option<Vec<String>>,
    /// マクロ定義 (`NAME` か `NAME=VALUE`)。
    #[serde(default)]
    pub defines: Vec<String>,
    /// 実行時の引数 (`+name` か `+name=value`)。
    #[serde(default)]
    pub plusargs: Vec<String>,
    /// 設計が書く VCD のファイル名 (設計のディレクトリからの相対パス)。
    #[serde(default)]
    pub vcd: Option<String>,
    /// 既知の差 (VCS 確認リストの ID)。空でなければ `expected.svsim.txt` と比べる。
    #[serde(default)]
    pub known_diff: Vec<String>,
    /// 既知の差の理由。
    #[serde(default)]
    pub known_diff_reason: Option<String>,
    /// §9.2 のカバー一覧のうち、この設計が含むもの (自由記述のタグ)。
    #[serde(default)]
    pub covers: Vec<String>,
    /// §9.2 の B-1 の必須設計の番号 (1〜5)。
    #[serde(default)]
    pub b1: Option<u8>,
    /// 1 回の実行の制限時間 (秒)。
    #[serde(default)]
    pub timeout_sec: Option<u64>,
    /// Verilator 用の予約欄 (M1 では読まない。plan.md §9.1 D)。
    #[serde(default)]
    pub verilator: Option<toml::Table>,
}

/// `meta.toml` の誤り。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaError {
    /// TOML として読めない、または型・キーが違う。
    Parse(String),
    /// 内容の検査で見つかった誤り。
    Invalid(String),
}

impl fmt::Display for MetaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MetaError::Parse(m) => write!(f, "meta.toml: parse error: {m}"),
            MetaError::Invalid(m) => write!(f, "meta.toml: {m}"),
        }
    }
}

impl std::error::Error for MetaError {}

impl Meta {
    /// TOML の文字列から読み、[`Meta::validate`] で検査する。
    pub fn parse(text: &str) -> Result<Meta, MetaError> {
        let meta: Meta = toml::from_str(text).map_err(|e| MetaError::Parse(e.to_string()))?;
        meta.validate()?;
        Ok(meta)
    }

    /// 内容を検査する (ファイルの有無は見ない。それは [`crate::designs`] が見る)。
    pub fn validate(&self) -> Result<(), MetaError> {
        let bad = |m: String| Err(MetaError::Invalid(m));
        if !is_identifier(&self.top) {
            return bad(format!("top `{}` is not a simple identifier", self.top));
        }
        if let Some(files) = &self.files {
            if files.is_empty() {
                return bad("files is empty".into());
            }
            for f in files {
                check_relative(f, "files")?;
            }
        }
        for d in &self.defines {
            let name = d.split_once('=').map_or(d.as_str(), |(n, _)| n);
            if !is_identifier(name) {
                return bad(format!("define `{d}` is not NAME or NAME=VALUE"));
            }
        }
        for p in &self.plusargs {
            if !p.starts_with('+') || p.len() < 2 || p.chars().any(char::is_whitespace) {
                return bad(format!(
                    "plusarg `{p}` must start with '+' and contain no whitespace"
                ));
            }
        }
        if let Some(v) = &self.vcd {
            check_relative(v, "vcd")?;
        }
        for id in &self.known_diff {
            if !KNOWN_DIFF_IDS.contains(&id.as_str()) {
                return bad(format!(
                    "known_diff `{id}` is not an ID of plan.md §12 (allowed: {})",
                    KNOWN_DIFF_IDS.join(", ")
                ));
            }
        }
        let has_reason = self
            .known_diff_reason
            .as_deref()
            .is_some_and(|r| !r.trim().is_empty());
        if !self.known_diff.is_empty() && !has_reason {
            return bad("known_diff needs a non-empty known_diff_reason".into());
        }
        if self.known_diff.is_empty() && self.known_diff_reason.is_some() {
            return bad("known_diff_reason without known_diff".into());
        }
        if let Some(n) = self.b1
            && !(1..=5).contains(&n)
        {
            return bad(format!("b1 = {n} is out of range 1..=5"));
        }
        if self.timeout_sec == Some(0) {
            return bad("timeout_sec must be positive".into());
        }
        Ok(())
    }

    /// 実行の制限時間 (秒)。
    pub fn timeout_sec(&self) -> u64 {
        self.timeout_sec.unwrap_or(DEFAULT_TIMEOUT_SEC)
    }
}

/// `[A-Za-z_][A-Za-z0-9_$]*` か。
fn is_identifier(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    it.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// 設計のディレクトリの中を指す相対パスか (絶対パス・`..`・空を拒む)。
fn check_relative(path: &str, key: &str) -> Result<(), MetaError> {
    let p = std::path::Path::new(path);
    let ok = !path.is_empty()
        && !path.contains('\\')
        && p.is_relative()
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
    if ok {
        Ok(())
    } else {
        Err(MetaError::Invalid(format!(
            "{key}: `{path}` must be a relative path inside the design directory"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal() {
        let m = Meta::parse("top = \"tb\"\n").unwrap();
        assert_eq!(m.top, "tb");
        assert!(m.files.is_none());
        assert!(m.known_diff.is_empty());
        assert_eq!(m.timeout_sec(), DEFAULT_TIMEOUT_SEC);
    }

    #[test]
    fn full() {
        let m = Meta::parse(
            r#"
top = "tb"
description = "x"
files = ["top.v", "sub/a.v"]
defines = ["W=8", "FAST"]
plusargs = ["+seed=3", "+verbose"]
vcd = "dump.vcd"
known_diff = ["V-8"]
known_diff_reason = "Icarus gives z for x ? z : z (§11.4.11)"
covers = ["fifo"]
b1 = 5
timeout_sec = 10
[verilator]
anything = 1
"#,
        )
        .unwrap();
        assert_eq!(m.files.as_ref().unwrap().len(), 2);
        assert_eq!(m.b1, Some(5));
        assert_eq!(m.timeout_sec(), 10);
    }

    #[test]
    fn unknown_key_is_error() {
        assert!(matches!(
            Meta::parse("top = \"tb\"\nknwon_diff = []\n"),
            Err(MetaError::Parse(_))
        ));
    }

    #[test]
    fn missing_top_is_error() {
        assert!(matches!(Meta::parse(""), Err(MetaError::Parse(_))));
    }

    /// TC39: §12 に無い ID は設定の誤り。
    #[test]
    fn known_diff_must_be_listed_in_plan_section_12() {
        let e = Meta::parse("top = \"t\"\nknown_diff = [\"V-7\"]\nknown_diff_reason = \"r\"\n")
            .unwrap_err();
        assert!(e.to_string().contains("V-7"), "{e}");
    }

    #[test]
    fn known_diff_needs_reason() {
        assert!(Meta::parse("top = \"t\"\nknown_diff = [\"V-8\"]\n").is_err());
        assert!(Meta::parse("top = \"t\"\nknown_diff_reason = \"r\"\n").is_err());
    }

    #[test]
    fn rejects_bad_values() {
        for text in [
            "top = \"1x\"",
            "top = \"t\"\nfiles = []",
            "top = \"t\"\nfiles = [\"../x.v\"]",
            "top = \"t\"\nfiles = [\"/abs.v\"]",
            "top = \"t\"\nvcd = \"../d.vcd\"",
            "top = \"t\"\nplusargs = [\"seed=3\"]",
            "top = \"t\"\nplusargs = [\"+a b\"]",
            "top = \"t\"\ndefines = [\"=1\"]",
            "top = \"t\"\nb1 = 6",
            "top = \"t\"\nb1 = 0",
            "top = \"t\"\ntimeout_sec = 0",
        ] {
            assert!(Meta::parse(text).is_err(), "accepted: {text}");
        }
    }
}
