//! 設計ごとの `meta.toml` (plan.md §9.2)。
//!
//! ```toml
//! top = "top"                       # 必須。最上位モジュール名
//! description = "同期 FIFO"         # 任意。設計の説明
//! files = ["top.v", "fifo.v"]       # 任意。省略時はディレクトリ直下の *.v を名前のバイト順で全部
//! defines = ["DEPTH=8"]             # 任意。iverilog の -D / sv-sim の +define+
//! plusargs = ["+seed=3"]            # 任意。実行時の引数 (各要素は '+' で始まる)
//! vcd = "dump.vcd"                  # 任意。設計が $dumpfile で書く VCD (比べる設計だけ)
//! known_diff = ["V-8"]              # 任意。Icarus と sv-sim の既知の差 (ID の形は [`check_known_diff_id`])
//! known_diff_reason = "..."         # known_diff があるとき必須。差の理由
//! svsim_exit_code = 3               # 任意 (known_diff があるときだけ)。fifo で実行した sv-sim の終了コード
//! order_dependent = true            # 任意。--sched-order で出力が変わることを許す (設計側の競合)
//! order_dependent_reason = "..."    # order_dependent = true のとき必須。理由
//! svsim_pending = "M2a"            # 任意。sv-sim がまだ実行できない設計 (対応するマイルストーン名)。差分テストは
//!                                   #   実行して結果を表示するが不一致を失敗にしない。全順序で一致したら消すよう失敗させる
//! covers = ["fifo", "readmemh"]     # 任意。§9.2 のカバー一覧のどれを含むか (TC38 の表用)
//! b1 = 1                            # 任意。§9.2 の B-1 の必須設計の番号 (1〜5)
//! timeout_sec = 60                  # 任意。1 回の実行の制限時間 (既定 60 秒)
//! [verilator]                       # 予約 (M1 では使わない。Q-4)
//! ```
//!
//! 知らないキーは誤り (`deny_unknown_fields`) にして、綴りの誤りを早く見つける。

use std::fmt;

use serde::Deserialize;

/// `known_diff` の ID の形 (plan.md §9.3、M1-T26 のマネージャ決定)。どれか 1 つに当てはまること。
///
/// - `V-<番号>`: VCS 確認リスト (plan.md §12) の項目 (例 `V-8`、`V-57`)。番号は 1 以上の 10 進数
///   (先頭の 0 は不可)。表を固定せず、形だけを見る。
/// - `PLAN:<節>`: 計画の決定による差 (例 `PLAN:5.4`)。節は数字を `.` で区切ったもの。
/// - `ICARUS:<種類>`: Icarus 側の未対応・誤り (例 `ICARUS:SORRY`)。種類は英大文字・数字・`_`・`-`
///   (先頭は英大文字)。
pub fn check_known_diff_id(id: &str) -> Result<(), String> {
    let ok = if let Some(n) = id.strip_prefix("V-") {
        is_positive_decimal(n)
    } else if let Some(sec) = id.strip_prefix("PLAN:") {
        !sec.is_empty() && sec.split('.').all(is_positive_decimal_or_zero)
    } else if let Some(kind) = id.strip_prefix("ICARUS:") {
        let mut it = kind.chars();
        it.next().is_some_and(|c| c.is_ascii_uppercase())
            && it.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_' || c == '-')
    } else {
        false
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "known_diff `{id}` must be `V-<number>` (plan.md §12), `PLAN:<section>` (e.g. PLAN:5.4) \
             or `ICARUS:<KIND>` (e.g. ICARUS:SORRY)"
        ))
    }
}

/// `[1-9][0-9]*`。
fn is_positive_decimal(s: &str) -> bool {
    !s.starts_with('0') && is_positive_decimal_or_zero(s)
}

/// `0` か `[1-9][0-9]*`。
fn is_positive_decimal_or_zero(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
}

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
    /// 既知の差の ID ([`check_known_diff_id`] の形)。空でなければ `expected.svsim.txt` と比べる。
    #[serde(default)]
    pub known_diff: Vec<String>,
    /// 既知の差の理由。
    #[serde(default)]
    pub known_diff_reason: Option<String>,
    /// `--sched-order=fifo` で実行した sv-sim の終了コード (`known_diff` があるときだけ書ける)。
    /// 書けば差分テストが比べる (`expected.svsim.txt` が空のときなど、出力だけでは弱い場合に使う)。
    #[serde(default)]
    pub svsim_exit_code: Option<u8>,
    /// 実行順 (`--sched-order`) で出力が変わることを許すか (設計側の競合で、切り分け済みのもの)。
    /// 許す場合も、各実行順の出力は期待出力 (`expected.svsim.txt` か `expected.icarus.txt`) の
    /// どれかと一致しなければならない。
    #[serde(default)]
    pub order_dependent: bool,
    /// `order_dependent` の理由。
    #[serde(default)]
    pub order_dependent_reason: Option<String>,
    /// sv-sim がまだ実行できない設計の、対応するマイルストーン名 (例 `"M2a"`)。差分テストは不一致を
    /// 失敗にしない (panic・制限時間は失敗のまま)。全実行順で一致したら、消すよう失敗させる。
    #[serde(default)]
    pub svsim_pending: Option<String>,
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
            check_known_diff_id(id).map_err(MetaError::Invalid)?;
        }
        for (i, id) in self.known_diff.iter().enumerate() {
            if self.known_diff[..i].contains(id) {
                return bad(format!("known_diff `{id}` is listed twice"));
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
        if self.svsim_exit_code.is_some() && self.known_diff.is_empty() {
            return bad(
                "svsim_exit_code needs known_diff (it checks expected.svsim.txt runs)".into(),
            );
        }
        let has_order_reason = self
            .order_dependent_reason
            .as_deref()
            .is_some_and(|r| !r.trim().is_empty());
        if self.order_dependent && !has_order_reason {
            return bad("order_dependent = true needs a non-empty order_dependent_reason".into());
        }
        if self.order_dependent && self.known_diff.is_empty() {
            // fifo の出力が Icarus と一致する設計なら、他の順序の出力の照合先が無い
            return bad(
                "order_dependent needs known_diff (expected.svsim.txt is the fifo output)".into(),
            );
        }
        if self
            .svsim_pending
            .as_deref()
            .is_some_and(|m| m.trim().is_empty())
        {
            return bad("svsim_pending must name a milestone (e.g. \"M2a\")".into());
        }
        if !self.order_dependent && self.order_dependent_reason.is_some() {
            return bad("order_dependent_reason without order_dependent = true".into());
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

    /// TC39 (M1-T26 の決定で拡張): known_diff の ID は `V-<番号>`・`PLAN:<節>`・`ICARUS:<種類>` の形。
    #[test]
    fn known_diff_id_forms() {
        for id in [
            "V-1",
            "V-7",
            "V-8",
            "V-57",
            "V-100",
            "PLAN:5",
            "PLAN:5.4",
            "PLAN:10.2.3",
            "ICARUS:SORRY",
            "ICARUS:BUG_12",
            "ICARUS:X-PROP",
        ] {
            assert_eq!(check_known_diff_id(id), Ok(()), "{id}");
            let m = Meta::parse(&format!(
                "top = \"t\"\nknown_diff = [\"{id}\"]\nknown_diff_reason = \"r\"\n"
            ))
            .unwrap();
            assert_eq!(m.known_diff, [id]);
        }
        for id in [
            "",
            "V-",
            "V-0",
            "V-08",
            "V-8a",
            "v-8",
            "V8",
            "V-+8",
            "PLAN:",
            "PLAN:5.",
            "PLAN:.4",
            "PLAN:5..4",
            "PLAN:05",
            "PLAN:a",
            "plan:5.4",
            "ICARUS:",
            "ICARUS:sorry",
            "ICARUS:1X",
            "ICARUS:SO RRY",
            "Icarus SORRY",
            "plan §5.4",
            "R-10",
        ] {
            assert!(check_known_diff_id(id).is_err(), "accepted: {id:?}");
            let e = Meta::parse(&format!(
                "top = \"t\"\nknown_diff = [\"{id}\"]\nknown_diff_reason = \"r\"\n"
            ))
            .unwrap_err();
            assert!(matches!(e, MetaError::Invalid(_)), "{id:?}: {e}");
        }
    }

    #[test]
    fn known_diff_duplicate_is_error() {
        assert!(
            Meta::parse(
                "top = \"t\"\nknown_diff = [\"V-7\", \"V-7\"]\nknown_diff_reason = \"r\"\n"
            )
            .is_err()
        );
        let m = Meta::parse(
            "top = \"t\"\nknown_diff = [\"V-7\", \"PLAN:5.4\"]\nknown_diff_reason = \"r\"\n",
        )
        .unwrap();
        assert_eq!(m.known_diff.len(), 2);
    }

    /// 終了コードと順序依存の印 (M1-T26)。
    #[test]
    fn exit_code_and_order_dependent() {
        let m = Meta::parse(
            "top = \"t\"\nknown_diff = [\"V-57\"]\nknown_diff_reason = \"r\"\nsvsim_exit_code = 3\n\
             order_dependent = true\norder_dependent_reason = \"race at time 0\"\n",
        )
        .unwrap();
        assert_eq!(m.svsim_exit_code, Some(3));
        assert!(m.order_dependent);
        let m = Meta::parse("top = \"t\"\n").unwrap();
        assert_eq!(m.svsim_exit_code, None);
        assert!(!m.order_dependent);
        for text in [
            // svsim_exit_code は known_diff の設計だけ
            "top = \"t\"\nsvsim_exit_code = 0",
            // 範囲外
            "top = \"t\"\nknown_diff = [\"V-7\"]\nknown_diff_reason = \"r\"\nsvsim_exit_code = 256",
            "top = \"t\"\nknown_diff = [\"V-7\"]\nknown_diff_reason = \"r\"\nsvsim_exit_code = -1",
            // 理由が要る
            "top = \"t\"\norder_dependent = true",
            "top = \"t\"\norder_dependent = true\norder_dependent_reason = \"r\"",
            "top = \"t\"\nknown_diff = [\"V-57\"]\nknown_diff_reason = \"r\"\norder_dependent = true\norder_dependent_reason = \" \"",
            "top = \"t\"\norder_dependent_reason = \"r\"",
            "top = \"t\"\norder_dependent = false\norder_dependent_reason = \"r\"",
        ] {
            assert!(Meta::parse(text).is_err(), "accepted: {text}");
        }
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
