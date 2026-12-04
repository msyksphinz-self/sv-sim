//! VCD の解析と比較 (plan.md §9.3、IEEE 1800-2023 §21.7)。
//!
//! 両方の VCD を「信号の階層名 → (時刻、その時刻の最終値) の列」にして比べる。次の違いは無視する:
//! - 識別子コードの付け方、`$date`・`$version`・`$comment` などのヘッダ、`$var` の型の書き方
//!   (`reg`/`wire`/`integer` …)、`$dumpvars`・`$dumpall` の書き方。
//! - 同じ時刻の中の途中の値 (グリッチ)。時刻ごとの最終値だけを見る。
//! - 値が変わらない「変化」(前の時刻と同じ値の再出力)。
//! - ベクタの値の先頭の省略 (§21.7.2.3: 先頭が 0/1 なら 0、x なら x、z なら z で左に伸ばす)。
//! - 時刻の単位 (`$timescale`)。時刻は fs に直して比べる。
//! - `$var` の参照名の後ろの範囲 (`[7:0]`)。範囲は名前に含めない (コロンの無い `[3]` は残す)。
//!
//! 実数 (`r1.5`) は値として比べる (`r1.5` と `r1.500000` は同じ)。実数の信号の幅は比べない。

use std::collections::BTreeMap;
use std::fmt;

/// 1 つの値。
#[derive(Debug, Clone)]
pub enum Value {
    /// 4 値のビット列 (小文字の `0 1 x z`、宣言の幅まで左に伸ばしたもの)。
    Bits(String),
    /// 実数。
    Real(f64),
    /// 文字列 (`s...`。SV の拡張)。
    Str(String),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Bits(a), Value::Bits(b)) | (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Real(a), Value::Real(b)) => a == b || (a.is_nan() && b.is_nan()),
            _ => false,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bits(b) => write!(f, "b{b}"),
            Value::Real(r) => write!(f, "r{r}"),
            Value::Str(s) => write!(f, "s{s}"),
        }
    }
}

/// 1 つの信号の値の列。
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    /// `$var` の幅。
    pub width: u32,
    /// 実数の信号か (`$var real`/`realtime` か、値が `r` で来た)。
    pub is_real: bool,
    /// (時刻 (fs)、その時刻の最終値) の列。時刻の昇順で、隣どうしの値は違う。
    pub changes: Vec<(u128, Value)>,
}

/// 解析した VCD。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VcdTrace {
    /// 階層名 (`top.sub.sig`) → 信号。
    pub signals: BTreeMap<String, Signal>,
}

/// VCD の解析の誤り。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VcdError {
    /// 説明。
    pub message: String,
}

impl fmt::Display for VcdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VCD: {}", self.message)
    }
}

impl std::error::Error for VcdError {}

fn err<T>(m: impl Into<String>) -> Result<T, VcdError> {
    Err(VcdError { message: m.into() })
}

/// `$timescale` の中身 (`1ns`、`10 us` など) を fs に直した倍率。
fn parse_timescale(tokens: &[&str]) -> Result<u128, VcdError> {
    let s: String = tokens.concat();
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let num: u128 = match num.parse() {
        Ok(n @ (1 | 10 | 100)) => n,
        _ => return err(format!("bad $timescale `{s}`")),
    };
    let unit: u128 = match unit {
        "s" => 1_000_000_000_000_000,
        "ms" => 1_000_000_000_000,
        "us" => 1_000_000_000,
        "ns" => 1_000_000,
        "ps" => 1_000,
        "fs" => 1,
        _ => return err(format!("bad $timescale unit `{s}`")),
    };
    Ok(num * unit)
}

/// 宣言の幅まで左に伸ばし、小文字にする (§21.7.2.3)。
fn extend_bits(raw: &str, width: u32) -> String {
    let v: String = raw.to_ascii_lowercase();
    let w = width as usize;
    if v.len() >= w {
        return v;
    }
    let pad = match v.chars().next() {
        Some('x') => 'x',
        Some('z') => 'z',
        _ => '0',
    };
    let mut s: String = std::iter::repeat_n(pad, w - v.len()).collect();
    s.push_str(&v);
    s
}

struct VarDecl {
    name: String,
    width: u32,
    is_real: bool,
}

/// VCD のテキストを解析する。
pub fn parse_vcd(text: &str) -> Result<VcdTrace, VcdError> {
    let mut toks = text.split_ascii_whitespace().peekable();
    let mut scale: u128 = 1;
    let mut scopes: Vec<String> = Vec::new();
    let mut vars: Vec<VarDecl> = Vec::new();
    let mut by_code: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut raw: Vec<Vec<(u128, Value)>> = Vec::new(); // vars と同じ添字
    let mut in_header = true;
    let mut time: u128 = 0;

    // `$end` までの語を集める
    fn until_end<'a>(
        it: &mut impl Iterator<Item = &'a str>,
        kw: &str,
    ) -> Result<Vec<&'a str>, VcdError> {
        let mut v = Vec::new();
        for t in it.by_ref() {
            if t == "$end" {
                return Ok(v);
            }
            v.push(t);
        }
        err(format!("`{kw}` without `$end`"))
    }

    while let Some(tok) = toks.next() {
        if in_header {
            match tok {
                "$timescale" => scale = parse_timescale(&until_end(&mut toks, tok)?)?,
                "$scope" => {
                    let body = until_end(&mut toks, tok)?;
                    match body.as_slice() {
                        [_, name, ..] => scopes.push((*name).to_owned()),
                        _ => return err("`$scope` without a name"),
                    }
                }
                "$upscope" => {
                    until_end(&mut toks, tok)?;
                    if scopes.pop().is_none() {
                        return err("`$upscope` without `$scope`");
                    }
                }
                "$var" => {
                    let body = until_end(&mut toks, tok)?;
                    let [ty, size, code, reference, rest @ ..] = body.as_slice() else {
                        return err(format!("bad `$var` `{}`", body.join(" ")));
                    };
                    let Ok(width) = size.parse::<u32>() else {
                        return err(format!("bad `$var` size `{size}`"));
                    };
                    let mut name = scopes.join(".");
                    if !name.is_empty() {
                        name.push('.');
                    }
                    let (base, inline_range) = if reference.starts_with('\\') {
                        (*reference, "")
                    } else {
                        match reference.find('[') {
                            Some(p) => reference.split_at(p),
                            None => (*reference, ""),
                        }
                    };
                    name.push_str(base);
                    let range = format!("{inline_range}{}", rest.concat());
                    if !range.is_empty() && !range.contains(':') {
                        name.push_str(&range);
                    }
                    let is_real = matches!(*ty, "real" | "realtime");
                    if vars.iter().any(|v| v.name == name) {
                        return err(format!("signal `{name}` is declared twice"));
                    }
                    by_code
                        .entry((*code).to_owned())
                        .or_default()
                        .push(vars.len());
                    vars.push(VarDecl {
                        name,
                        width,
                        is_real,
                    });
                    raw.push(Vec::new());
                }
                "$enddefinitions" => {
                    until_end(&mut toks, tok)?;
                    if !scopes.is_empty() {
                        return err("`$enddefinitions` inside a `$scope`");
                    }
                    in_header = false;
                }
                t if t.starts_with('$') => {
                    until_end(&mut toks, t)?;
                }
                t => return err(format!("unexpected `{t}` in the header")),
            }
            continue;
        }
        // 本体
        let first = tok.as_bytes()[0];
        let (value, code): (Value, String) = match first {
            b'#' => {
                let Ok(t) = tok[1..].parse::<u128>() else {
                    return err(format!("bad time `{tok}`"));
                };
                let t = t * scale;
                if t < time {
                    return err(format!("time goes backwards at `{tok}`"));
                }
                time = t;
                continue;
            }
            b'$' => {
                match tok {
                    "$dumpvars" | "$dumpall" | "$dumpon" | "$dumpoff" | "$end" => {}
                    _ => {
                        until_end(&mut toks, tok)?;
                    }
                }
                continue;
            }
            b'0' | b'1' | b'x' | b'X' | b'z' | b'Z' => {
                (Value::Bits(tok[..1].to_owned()), tok[1..].to_owned())
            }
            b'b' | b'B' | b'r' | b'R' | b's' | b'S' => {
                let Some(code) = toks.next() else {
                    return err(format!("value `{tok}` without an identifier code"));
                };
                let body = &tok[1..];
                let v = match first {
                    b'b' | b'B' => {
                        if body.is_empty() || !body.bytes().all(|c| b"01xXzZ".contains(&c)) {
                            return err(format!("bad vector value `{tok}`"));
                        }
                        Value::Bits(body.to_owned())
                    }
                    b'r' | b'R' => match body.parse::<f64>() {
                        Ok(r) => Value::Real(r),
                        Err(_) => return err(format!("bad real value `{tok}`")),
                    },
                    _ => Value::Str(body.to_owned()),
                };
                (v, code.to_owned())
            }
            _ => return err(format!("unexpected `{tok}`")),
        };
        let Some(idx) = by_code.get(&code) else {
            return err(format!("unknown identifier code `{code}`"));
        };
        for &i in idx {
            raw[i].push((time, value.clone()));
        }
    }
    if in_header {
        return err("no `$enddefinitions`");
    }

    let mut signals = BTreeMap::new();
    for (decl, changes) in vars.into_iter().zip(raw) {
        let is_real = decl.is_real || changes.iter().any(|(_, v)| matches!(v, Value::Real(_)));
        let mut out: Vec<(u128, Value)> = Vec::new();
        for (t, v) in changes {
            let v = match v {
                Value::Bits(b) => Value::Bits(extend_bits(&b, decl.width)),
                other => other,
            };
            // 同じ時刻なら最終値だけ残す
            if let Some(last) = out.last_mut()
                && last.0 == t
            {
                last.1 = v;
            } else {
                out.push((t, v));
            }
        }
        // 前の時刻と同じ値を除く (グリッチと再出力)
        let mut collapsed: Vec<(u128, Value)> = Vec::with_capacity(out.len());
        for (t, v) in out {
            if collapsed.last().is_some_and(|(_, pv)| *pv == v) {
                continue;
            }
            collapsed.push((t, v));
        }
        signals.insert(
            decl.name,
            Signal {
                width: decl.width,
                is_real,
                changes: collapsed,
            },
        );
    }
    Ok(VcdTrace { signals })
}

/// 2 つの VCD の最初の違い。
#[derive(Debug, Clone, PartialEq)]
pub enum VcdDiff {
    /// 片方にだけある信号。
    MissingSignal {
        /// 階層名。
        name: String,
        /// 期待側にだけある (`true`) か、実際の側にだけある (`false`) か。
        only_in_expected: bool,
    },
    /// 幅が違う (実数の信号は比べない)。
    Width {
        /// 階層名。
        name: String,
        /// 期待側の幅。
        expected: u32,
        /// 実際の幅。
        actual: u32,
    },
    /// 値か変化の時刻が違う。
    Value {
        /// 階層名。
        name: String,
        /// 違いが出た時刻 (fs)。
        time_fs: u128,
        /// 期待側のその時刻の変化 (`None` はその時刻に変化が無い / 列が終わった)。
        expected: Option<Value>,
        /// 実際の側のその時刻の変化。
        actual: Option<Value>,
    },
}

impl fmt::Display for VcdDiff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |v: &Option<Value>| match v {
            Some(v) => v.to_string(),
            None => "<no change>".to_owned(),
        };
        match self {
            VcdDiff::MissingSignal {
                name,
                only_in_expected,
            } => {
                let side = if *only_in_expected {
                    "expected"
                } else {
                    "actual"
                };
                write!(f, "signal `{name}` exists only in the {side} VCD")
            }
            VcdDiff::Width {
                name,
                expected,
                actual,
            } => write!(
                f,
                "signal `{name}`: width differs (expected {expected}, actual {actual})"
            ),
            VcdDiff::Value {
                name,
                time_fs,
                expected,
                actual,
            } => write!(
                f,
                "signal `{name}` at {time_fs} fs: expected {}, actual {}",
                show(expected),
                show(actual)
            ),
        }
    }
}

/// 2 つの VCD を比べる。一致すれば `None`。違いは信号名のバイト順で最初のもの。
pub fn compare_vcd(expected: &VcdTrace, actual: &VcdTrace) -> Option<VcdDiff> {
    let mut names: Vec<&String> = expected
        .signals
        .keys()
        .chain(actual.signals.keys())
        .collect();
    names.sort();
    names.dedup();
    for name in names {
        let (e, a) = match (expected.signals.get(name), actual.signals.get(name)) {
            (Some(e), Some(a)) => (e, a),
            (e, _) => {
                return Some(VcdDiff::MissingSignal {
                    name: name.clone(),
                    only_in_expected: e.is_some(),
                });
            }
        };
        if !(e.is_real && a.is_real) && e.width != a.width {
            return Some(VcdDiff::Width {
                name: name.clone(),
                expected: e.width,
                actual: a.width,
            });
        }
        let n = e.changes.len().max(a.changes.len());
        for i in 0..n {
            let ec = e.changes.get(i);
            let ac = a.changes.get(i);
            if ec == ac {
                continue;
            }
            let time_fs = match (ec, ac) {
                (Some((te, _)), Some((ta, _))) => (*te).min(*ta),
                (Some((t, _)), None) | (None, Some((t, _))) => *t,
                (None, None) => unreachable!(),
            };
            let at = |c: Option<&(u128, Value)>| {
                c.filter(|(t, _)| *t == time_fs).map(|(_, v)| v.clone())
            };
            return Some(VcdDiff::Value {
                name: name.clone(),
                time_fs,
                expected: at(ec),
                actual: at(ac),
            });
        }
    }
    None
}

/// VCD のヘッダのうち実行ごとに変わる `$date ... $end` の中身を消す (期待出力をコミットするため)。
///
/// `$date` の行から `$end` までを `$date\n$end` の 2 行にする。他の行はそのまま。
pub fn strip_vcd_date(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_date = false;
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if in_date {
            if t.ends_with("$end") {
                out.push_str("$end\n");
                in_date = false;
            }
            continue;
        }
        if t.starts_with("$date") {
            out.push_str("$date\n");
            if t.ends_with("$end") {
                out.push_str("$end\n");
            } else {
                in_date = true;
            }
            continue;
        }
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICARUS: &str = "$date\n\tThu Dec  4 10:00:00 2026\n$end\n\
$version\n\tIcarus Verilog\n$end\n\
$timescale\n\t1ns\n$end\n\
$scope module top $end\n\
$var reg 1 ! clk $end\n\
$var reg 4 \" cnt [3:0] $end\n\
$var real 1 # r $end\n\
$scope module u $end\n\
$var wire 4 $ q [3:0] $end\n\
$upscope $end\n\
$upscope $end\n\
$enddefinitions $end\n\
#0\n$dumpvars\n0!\nbx \"\nr0 #\nbx $\n$end\n\
#5\n1!\nb0 \"\nb0 $\n\
#10\n0!\nr1.5 #\n\
#15\n1!\nb1 \"\nb1 $\n";

    // 同じ内容: 識別子コード、ヘッダ、$dumpvars の書き方、範囲の書き方、先頭の 0 だけが違う
    const OTHER: &str = "$timescale 1 ns $end\n\
$comment generated by another tool $end\n\
$scope module top $end\n\
$var wire 1 a clk $end $var integer 4 b cnt[3:0] $end $var realtime 64 c r $end\n\
$scope module u $end $var reg 4 d q $end $upscope $end $upscope $end\n\
$enddefinitions $end\n\
#0\n0a\nbxxxx b\nr0.0 c\nbxxxx d\n\
#5\n1a\nb0000 b\nb0000 d\n\
#10\n0a\nr1.500000 c\n\
#15\n1a\nb0001 b\nb0001 d\n#20\n";

    #[test]
    fn parses_hierarchy_and_values() {
        let t = parse_vcd(ICARUS).unwrap();
        let names: Vec<_> = t.signals.keys().cloned().collect();
        assert_eq!(names, ["top.clk", "top.cnt", "top.r", "top.u.q"]);
        let cnt = &t.signals["top.cnt"];
        assert_eq!(cnt.width, 4);
        assert_eq!(cnt.changes[0], (0, Value::Bits("xxxx".into())));
        assert_eq!(cnt.changes[1], (5_000_000, Value::Bits("0000".into())));
        assert!(t.signals["top.r"].is_real);
    }

    /// TC39: 識別子コード・ヘッダ・$dumpvars の書き方だけが違い、値の変化が同じ 2 つの VCD は一致。
    /// `b0011` と `b11` (先頭の 0 の省略) は同じ値、実数は値として比べる (§21.7.2.3)。
    #[test]
    fn equal_modulo_presentation() {
        let a = parse_vcd(ICARUS).unwrap();
        let b = parse_vcd(OTHER).unwrap();
        assert_eq!(compare_vcd(&a, &b), None);
    }

    #[test]
    fn extension_rules() {
        assert_eq!(extend_bits("11", 4), "0011");
        assert_eq!(extend_bits("X1", 4), "xxx1");
        assert_eq!(extend_bits("z", 3), "zzz");
        assert_eq!(extend_bits("10", 4), "0010");
        assert_eq!(extend_bits("0101", 4), "0101");
    }

    fn one(body: &str) -> VcdTrace {
        let text = format!(
            "$timescale 1ps $end $scope module t $end $var reg 1 ! a $end \
             $var reg 4 # v $end $upscope $end $enddefinitions $end\n{body}"
        );
        parse_vcd(&text).unwrap()
    }

    /// TC39: 同じ時刻に 0→1→0 のグリッチが片方にだけある (最終値は同じ) → 一致。
    #[test]
    fn glitch_in_same_time_is_ignored() {
        let a = one("#0 0! b0 #\n#5 1! b11 #\n");
        let b = one("#0 0! b0 #\n#3 0! 1! 0!\n#5 1! 0! 1! b11 #\n#7 b0011 #\n");
        assert_eq!(compare_vcd(&a, &b), None);
    }

    /// TC39: 最終値が違う / 変化の時刻が違う / 信号が片方にない → 不一致 (名前と時刻を報告)。
    #[test]
    fn detects_differences() {
        let base = one("#0 0! b0 #\n#5 1!\n");
        // 最終値が違う
        let d = compare_vcd(&base, &one("#0 0! b0 #\n#5 x!\n")).unwrap();
        assert_eq!(
            d,
            VcdDiff::Value {
                name: "t.a".into(),
                time_fs: 5_000,
                expected: Some(Value::Bits("1".into())),
                actual: Some(Value::Bits("x".into())),
            }
        );
        // 変化の時刻が違う
        let d = compare_vcd(&base, &one("#0 0! b0 #\n#6 1!\n")).unwrap();
        assert_eq!(
            d,
            VcdDiff::Value {
                name: "t.a".into(),
                time_fs: 5_000,
                expected: Some(Value::Bits("1".into())),
                actual: None,
            }
        );
        assert!(d.to_string().contains("t.a") && d.to_string().contains("5000 fs"));
        // 変化が足りない
        let d = compare_vcd(&base, &one("#0 0! b0 #\n")).unwrap();
        assert!(matches!(
            d,
            VcdDiff::Value {
                time_fs: 5_000,
                actual: None,
                ..
            }
        ));
        // 信号が片方にない
        let other = parse_vcd(
            "$timescale 1ps $end $scope module t $end $var reg 1 ! a $end $upscope $end $enddefinitions $end #0 0! #5 1!",
        )
        .unwrap();
        let d = compare_vcd(&base, &other).unwrap();
        assert_eq!(
            d,
            VcdDiff::MissingSignal {
                name: "t.v".into(),
                only_in_expected: true
            }
        );
    }

    #[test]
    fn width_and_timescale() {
        let a = one("#0 0! b0 #\n");
        let b = parse_vcd(
            "$timescale 1ps $end $scope module t $end $var reg 1 ! a $end \
             $var reg 8 # v $end $upscope $end $enddefinitions $end #0 0! b0 #",
        )
        .unwrap();
        assert!(matches!(compare_vcd(&a, &b), Some(VcdDiff::Width { .. })));
        // 1ns の #1 と 1ps の #1000 は同じ時刻
        let ns = parse_vcd(
            "$timescale 1ns $end $scope module t $end $var reg 1 ! a $end $upscope $end \
             $enddefinitions $end #0 0! #1 1!",
        )
        .unwrap();
        let ps = parse_vcd(
            "$timescale 1ps $end $scope module t $end $var reg 1 ! a $end $upscope $end \
             $enddefinitions $end #0 0! #1000 1!",
        )
        .unwrap();
        assert_eq!(compare_vcd(&ns, &ps), None);
    }

    #[test]
    fn real_values_compare_numerically() {
        let r = |v: &str| {
            parse_vcd(&format!(
                "$scope module t $end $var real 64 ! r $end $upscope $end \
                 $enddefinitions $end #0 r{v} !"
            ))
            .unwrap()
        };
        assert_eq!(compare_vcd(&r("1.5"), &r("1.500000")), None);
        assert_eq!(compare_vcd(&r("1.5e3"), &r("1500")), None);
        assert!(compare_vcd(&r("1.5"), &r("1.25")).is_some());
    }

    #[test]
    fn shared_identifier_code() {
        let t = parse_vcd(
            "$scope module t $end $var wire 1 ! a $end $scope module u $end \
             $var wire 1 ! p $end $upscope $end $upscope $end $enddefinitions $end #0 1!",
        )
        .unwrap();
        assert_eq!(t.signals["t.u.p"].changes, t.signals["t.a"].changes);
    }

    #[test]
    fn errors() {
        for bad in [
            "",
            "$scope module t $end",
            "$enddefinitions $end #0 0!",
            "$scope module t $end $var reg 1 ! a $end $upscope $end $enddefinitions $end #5 0! #4",
            "$scope module t $end $var reg 1 ! a $end $upscope $end $enddefinitions $end b2 !",
            "$scope module t $end $var reg q ! a $end $upscope $end $enddefinitions $end",
            "$timescale 3ns $end $enddefinitions $end",
            "$scope module t $end $var reg 1 ! a $end $var reg 1 # a $end $upscope $end $enddefinitions $end",
        ] {
            assert!(parse_vcd(bad).is_err(), "accepted: {bad}");
        }
    }

    #[test]
    fn strip_date() {
        let s = strip_vcd_date(ICARUS);
        assert!(s.starts_with("$date\n$end\n$version\n"), "{s}");
        assert!(!s.contains("2026"));
        assert_eq!(
            strip_vcd_date("$date today $end\n#0\n"),
            "$date\n$end\n#0\n"
        );
        assert_eq!(parse_vcd(&s).unwrap(), parse_vcd(ICARUS).unwrap());
    }
}
