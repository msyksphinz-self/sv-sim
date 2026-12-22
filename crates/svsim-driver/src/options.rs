//! コマンドラインのオプションと filelist の解釈 (plan.md §7.1)。
//!
//! VCS と同じ綴りのオプション (`-f`/`-F`、`+incdir+`、`+define+`、`-v`/`-y`/`+libext+`、`-top`、
//! `-timescale=`、`-sverilog`、`-l`、`+systemverilogext+`、`+verilog2001ext+`) と、独自のオプション
//! (`--jobs` 等) を読む。値を取るオプションは `--opt v` と `--opt=v` の両方を受ける (`-j 4`/`-j=4` も)。
//! VCS の綴りのものは VCS の形だけ。`--help`/`-h` は [`Options::help`] を立てる。
//! - `+systemverilogext+<ext>` はその拡張子のファイルを 1800-2023 のキーワード表、`+verilog2001ext+<ext>` は
//!   1364-2001 の表で読む ([`Options::ext_keywords`]。`-sverilog` や拡張子の既定より優先)。
//!
//! - 意味の無い VCS のオプション ([`IGNORED_VCS_FLAGS`]) は警告 (`DR0005`) して無視する (PLAN §10.4)。
//! - それ以外の `-` で始まる未知のオプションは使い方の誤り ([`UsageError`]、終了コード 2)。
//! - min:typ:max の選択 (§11.11): `--delays=min|typ|max` と VCS の `+mindelays`・`+typdelays`・`+maxdelays`。
//!   混ぜて何度書いてもよく、**最後のものが有効** (M2-T16a の決定。[要VCS確認 V-107])。`+mindelays` 等は
//!   plusarg としては渡さない。
//! - `+` で始まり上のどれでもない引数は plusarg ([`Options::plusargs`])。
//! - 残りは入力ファイル。
//!
//! # filelist (R-18、[要VCS確認 V-39] の暫定)
//! - 中身は [`crate::filelist`] の規則で語に分け、コマンドラインと同じ規則で解釈する (入れ子可)。
//! - 相対パス (ファイル名、`+incdir+`、`-v`、`-y`、入れ子の `-f`/`-F`) の基準: `-f` の中は
//!   カレントディレクトリ (コマンドラインと同じ)、`-F` の中は filelist のあるディレクトリ。
//! - filelist が無いのは使い方の誤り (終了コード 2)。未定義の環境変数はエラー診断 `DR0003`
//!   (終了コード 1、STATUS M1-TP Q-8)。入れ子は [`MAX_FILELIST_DEPTH`] 段までで、循環は `DR0004`。

use std::fmt;
use std::path::{Path, PathBuf};

use svsim_common::diag::Diagnostic;
use svsim_syntax::keywords::KeywordVersion;

use crate::codes;
use crate::filelist::{self, FilelistError};

/// filelist の入れ子の上限。
pub const MAX_FILELIST_DEPTH: usize = 64;

/// `--max-errors` の既定値 (plan.md §7.1)。
pub const DEFAULT_MAX_ERRORS: usize = 1000;

/// 意味の無い VCS のオプション (値を取らないもの)。警告して無視する (plan.md §7.1、PLAN §10.4)。
/// `*` で終わるものは前方一致。
pub const IGNORED_VCS_FLAGS: &[&str] = &[
    "-full64",
    "-kdb",
    "-lca",
    "-R",
    "-Mupdate",
    "-notice",
    "-line",
    "-q",
    "-debug",
    "-debug_all",
    "-debug_pp",
    "-debug_acc*",
    "-debug_region*",
    "-timescale_override*",
    "+v2k",
    "+vcs+lic+wait",
    "+lint=*",
    "+warn=*",
    "+nospecify",
    "+notimingcheck",
    "-Mdir=*",
    // ライブラリの探索の細かい指定 (-v/-y/+libext+ 以外。M1 では意味を持たない)
    "+librescan",
    "+nolibcell",
    "+liborder",
    "+libverbose",
];

/// 意味の無い VCS のオプションのうち、値を 1 つ取るもの。
pub const IGNORED_VCS_OPTIONS_WITH_VALUE: &[&str] =
    &["-o", "-ntb_opts", "-assert", "-cm", "-cm_dir", "-cm_name"];

/// 診断の表示形式 (`--diag-format`)。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DiagFormat {
    /// 人間向け ([`svsim_common::diag::render_human`])。
    #[default]
    Human,
    /// 1 行 1 件の JSON ([`svsim_common::diag::render_json`])。
    Json,
}

pub use svsim_mir::{TimeExp, Timescale};
/// スケジューラの実行順 (`--sched-order`、plan.md §6.5 規則 7)。runtime の型をそのまま使う
/// (`fifo`、`reverse`、`shuffle:<seed>`。STATUS M1-TP Q-11)。
pub use svsim_runtime::SchedOrder;
/// min:typ:max の選択 (`--delays`。§11.11、M2 plan.md §4.11)。sema の型をそのまま使う。
pub use svsim_sema::typeck::DelaySelect;

/// 解釈したオプション (plan.md §7.1)。フロントエンドが使うのはファイル・`+incdir+`・`+define+`・
/// `-sverilog`・`--diag-format`・`--jobs`・`--max-errors`・`--frontend-fuel`・`--trace-includes`・`--dump-cst`。
/// エラボ以降 (M1-T18) は `-v`/`-y`/`+libext+`・`-top`・`-timescale=`・`--delays`・`--lint`、実行は plusargs・
/// `--sched-order`・`--max-delta`・`--max-call-depth`・`--max-frame-words`・`--fuel`・`--vcd`・`--vcd-date`。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Options {
    /// 入力ファイル (指定順)。
    pub files: Vec<PathBuf>,
    /// `+incdir+` (指定順)。
    pub incdirs: Vec<PathBuf>,
    /// `+define+NAME[=VAL]` (指定順)。
    pub defines: Vec<(String, Option<String>)>,
    /// `-v <file>` (ライブラリファイル)。
    pub lib_files: Vec<PathBuf>,
    /// `-y <dir>` (ライブラリディレクトリ)。
    pub lib_dirs: Vec<PathBuf>,
    /// `+libext+<ext>` (指定順)。
    pub libext: Vec<String>,
    /// `-top <name>` / `--top <name>`。
    pub top: Vec<String>,
    /// `-timescale=<u>/<p>` (`` `timescale`` の無いモジュールに使う。§3.14.2.3、§22.7)。
    pub timescale: Option<Timescale>,
    /// `--delays` / `+mindelays`・`+typdelays`・`+maxdelays`: min:typ:max の選択 (§11.11、既定 typ)。
    pub delays: DelaySelect,
    /// `-sverilog`: `.v` も 1800 のキーワード表で読む (plan.md §3.1)。
    pub sverilog: bool,
    /// `-l <logfile>`。
    pub log_file: Option<PathBuf>,
    /// plusargs (`+` 付きのまま、指定順)。
    pub plusargs: Vec<String>,
    /// `--diag-format`。
    pub diag_format: DiagFormat,
    /// `--jobs` (0 = 使える CPU の数)。
    pub jobs: usize,
    /// `--max-errors` (既定 [`DEFAULT_MAX_ERRORS`])。
    pub max_errors: usize,
    /// `--fuel`: `run`/`elab`/`mir` では実行の燃料 (命令数) だけ。`preprocess`/`parse` では
    /// (`--frontend-fuel` が無ければ) フロントエンドの燃料 (M1 の互換。M1-T18-fix M-3)。
    pub fuel: Option<u64>,
    /// `--frontend-fuel`: プリプロセッサ (トークン数) とパーサの燃料。無指定ならそれぞれの既定値。
    pub frontend_fuel: Option<u64>,
    /// `--vcd <file>`: 設計に `$dumpvars` が無くても全信号の VCD を出す (plan.md §6.7)。
    pub vcd: Option<PathBuf>,
    /// `--vcd-date`: VCD の `$date` に現在時刻を書く (無指定は決定性のため固定の文字列。plan.md §6.7)。
    pub vcd_date: bool,
    /// `--lint`: lint 相当の警告 (代入の切り詰め `SM0122` 等) を出す (STATUS 2026-12-10 の診断の既定)。
    pub lint: bool,
    /// `--max-delta <n>` (同じ時刻のデルタの上限。無指定は runtime の既定 10^6。ちょうどまで許す、Q-7)。
    pub max_delta: Option<u64>,
    /// `--max-call-depth <n>` (M1b。既定 10000)。
    pub max_call_depth: u32,
    /// `--max-frame-words <n>` (M1b。既定 2^26)。
    pub max_frame_words: u64,
    /// `--sched-order` (M1b)。
    pub sched_order: SchedOrder,
    /// `--trace-includes` (`svsim preprocess`)。
    pub trace_includes: bool,
    /// `--dump-cst` (`svsim parse`)。
    pub dump_cst: bool,
    /// `--dump-hier` (`svsim elab`、M1b)。
    pub dump_hier: bool,
    /// `--dump` (`svsim mir`、M1b)。
    pub dump: bool,
    /// 拡張子ごとのキーワード表 (`+systemverilogext+<ext>` は 1800-2023、`+verilog2001ext+<ext>` は
    /// 1364-2001。指定順。後の指定が優先)。拡張子は先頭の `.` を除いて持つ。
    pub ext_keywords: Vec<(String, KeywordVersion)>,
    /// `--help` / `-h` が指定された (使い方を出して終了コード 0)。
    pub help: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            files: Vec::new(),
            incdirs: Vec::new(),
            defines: Vec::new(),
            lib_files: Vec::new(),
            lib_dirs: Vec::new(),
            libext: Vec::new(),
            top: Vec::new(),
            timescale: None,
            delays: DelaySelect::Typ,
            sverilog: false,
            log_file: None,
            plusargs: Vec::new(),
            diag_format: DiagFormat::Human,
            jobs: 0,
            max_errors: DEFAULT_MAX_ERRORS,
            fuel: None,
            frontend_fuel: None,
            vcd: None,
            vcd_date: false,
            lint: false,
            max_delta: None,
            max_call_depth: 10_000,
            max_frame_words: 1 << 26,
            sched_order: SchedOrder::Fifo,
            trace_includes: false,
            dump_cst: false,
            dump_hier: false,
            dump: false,
            ext_keywords: Vec::new(),
            help: false,
        }
    }
}

/// 使い方の誤り (終了コード 2。plan.md §7.2)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UsageError(pub String);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

/// [`parse_args`] の結果。
#[derive(Clone, Debug)]
pub struct ParsedArgs {
    /// オプション。
    pub options: Options,
    /// オプション・filelist の診断 (無視したオプションの警告、未定義の環境変数のエラー等)。
    /// エラーがあれば、呼び出し側はコンパイルせずに終了コード 1 で終わる。
    pub diags: Vec<Diagnostic>,
}

/// 引数の解釈の文脈 (コマンドライン、または filelist)。
struct Ctx<'e> {
    /// 相対パスの基準 (空 = カレントディレクトリのまま)。
    base: PathBuf,
    /// 今いる filelist の表示名 (コマンドラインなら `None`)。
    origin: Option<String>,
    /// filelist の入れ子 (循環の検出用。正規化したパス)。
    stack: Vec<PathBuf>,
    env: &'e dyn Fn(&str) -> Option<String>,
}

/// コマンドラインの引数 (サブコマンドの後ろ) を解釈する。`env` で環境変数を引く (filelist の展開用)。
///
/// # Errors
/// 未知のオプション、値の無いオプション、不正な値、filelist が無い・読めないとき。
pub fn parse_args(
    args: &[String],
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<ParsedArgs, UsageError> {
    let mut out = ParsedArgs {
        options: Options::default(),
        diags: Vec::new(),
    };
    let mut ctx = Ctx {
        base: PathBuf::new(),
        origin: None,
        stack: Vec::new(),
        env,
    };
    parse_words(args, &mut ctx, &mut out)?;
    Ok(out)
}

/// プロセスの環境変数を引く ([`parse_args`] の `env` に渡す)。
pub fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn resolve(ctx: &Ctx<'_>, p: &str) -> PathBuf {
    let p = Path::new(p);
    if p.is_absolute() || ctx.base.as_os_str().is_empty() {
        p.to_path_buf()
    } else {
        ctx.base.join(p)
    }
}

fn where_(ctx: &Ctx<'_>) -> String {
    match &ctx.origin {
        Some(o) => format!(" (in {o})"),
        None => String::new(),
    }
}

/// `+name+a+b+...` の値の並び (空の要素は捨てる)。
fn plus_list(rest: &str) -> impl Iterator<Item = &str> {
    rest.split('+').filter(|s| !s.is_empty())
}

fn is_ignored_flag(a: &str) -> bool {
    IGNORED_VCS_FLAGS.iter().any(|f| match f.strip_suffix('*') {
        Some(prefix) => a.starts_with(prefix),
        None => a == *f,
    })
}

fn parse_num<T: std::str::FromStr>(opt: &str, v: &str, ctx: &Ctx<'_>) -> Result<T, UsageError> {
    v.parse::<T>().map_err(|_| {
        UsageError(format!(
            "invalid value `{v}` for {opt}{}: expected a non-negative integer",
            where_(ctx)
        ))
    })
}

fn parse_words(
    words: &[String],
    ctx: &mut Ctx<'_>,
    out: &mut ParsedArgs,
) -> Result<(), UsageError> {
    let mut i = 0;
    // 値を 1 つ取るオプションの値を取り出す
    let take = |i: &mut usize, opt: &str, ctx: &Ctx<'_>| -> Result<String, UsageError> {
        *i += 1;
        words
            .get(*i)
            .cloned()
            .ok_or_else(|| UsageError(format!("option {opt} requires a value{}", where_(ctx))))
    };
    while i < words.len() {
        let a = words[i].as_str();
        // `--opt=value` の形を分ける (独自のオプションだけ)
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") || n == "-j" => (n, Some(v.to_string())),
            _ => (a, None),
        };
        let value = |i: &mut usize, ctx: &Ctx<'_>| -> Result<String, UsageError> {
            match &inline {
                Some(v) => Ok(v.clone()),
                None => take(i, name, ctx),
            }
        };
        let o = &mut out.options;
        match name {
            "-f" | "-F" => {
                let v = take(&mut i, name, ctx)?;
                let path = resolve(ctx, &v);
                read_filelist(&path, name == "-F", ctx, out)?;
            }
            "-v" => {
                let v = take(&mut i, name, ctx)?;
                o.lib_files.push(resolve(ctx, &v));
            }
            "-y" => {
                let v = take(&mut i, name, ctx)?;
                o.lib_dirs.push(resolve(ctx, &v));
            }
            "-top" | "--top" => {
                let v = value(&mut i, ctx)?;
                o.top.push(v);
            }
            "-l" => {
                let v = take(&mut i, name, ctx)?;
                o.log_file = Some(resolve(ctx, &v));
            }
            "-sverilog" => o.sverilog = true,
            "--vcd" => {
                let v = value(&mut i, ctx)?;
                o.vcd = Some(resolve(ctx, &v));
            }
            "--max-delta" => {
                let v = value(&mut i, ctx)?;
                o.max_delta = Some(parse_num(name, &v, ctx)?);
            }
            "--fuel" => {
                let v = value(&mut i, ctx)?;
                o.fuel = Some(parse_num(name, &v, ctx)?);
            }
            "--frontend-fuel" => {
                let v = value(&mut i, ctx)?;
                o.frontend_fuel = Some(parse_num(name, &v, ctx)?);
            }
            "--jobs" | "-j" => {
                let v = value(&mut i, ctx)?;
                o.jobs = parse_num(name, &v, ctx)?;
            }
            "--max-errors" => {
                let v = value(&mut i, ctx)?;
                o.max_errors = parse_num(name, &v, ctx)?;
            }
            "--max-call-depth" => {
                let v = value(&mut i, ctx)?;
                o.max_call_depth = parse_num(name, &v, ctx)?;
            }
            "--max-frame-words" => {
                let v = value(&mut i, ctx)?;
                o.max_frame_words = parse_num(name, &v, ctx)?;
            }
            "--diag-format" => {
                let v = value(&mut i, ctx)?;
                o.diag_format = match v.as_str() {
                    "human" => DiagFormat::Human,
                    "json" => DiagFormat::Json,
                    _ => {
                        return Err(UsageError(format!(
                            "invalid value `{v}` for --diag-format: expected human or json"
                        )));
                    }
                };
            }
            "--delays" => {
                let v = value(&mut i, ctx)?;
                o.delays = parse_delays(&v).ok_or_else(|| {
                    UsageError(format!(
                        "invalid value `{v}` for --delays{}: expected min, typ or max",
                        where_(ctx)
                    ))
                })?;
            }
            "+mindelays" => o.delays = DelaySelect::Min,
            "+typdelays" => o.delays = DelaySelect::Typ,
            "+maxdelays" => o.delays = DelaySelect::Max,
            "--sched-order" => {
                let v = value(&mut i, ctx)?;
                o.sched_order = v.parse::<SchedOrder>().map_err(|_| {
                    UsageError(format!(
                        "invalid value `{v}` for --sched-order: expected fifo, reverse or shuffle:<seed>"
                    ))
                })?;
            }
            "--trace-includes" if inline.is_none() => o.trace_includes = true,
            "--dump-cst" if inline.is_none() => o.dump_cst = true,
            "--dump-hier" if inline.is_none() => o.dump_hier = true,
            "--dump" if inline.is_none() => o.dump = true,
            "--lint" if inline.is_none() => o.lint = true,
            "--vcd-date" if inline.is_none() => o.vcd_date = true,
            "--help" | "-h" if inline.is_none() => o.help = true,
            _ => {
                if let Some(rest) = a.strip_prefix("+incdir+") {
                    for d in plus_list(rest) {
                        o.incdirs.push(resolve(ctx, d));
                    }
                } else if let Some(rest) = a.strip_prefix("+define+") {
                    for d in plus_list(rest) {
                        let (n, v) = match d.split_once('=') {
                            Some((n, v)) => (n.to_string(), Some(v.to_string())),
                            None => (d.to_string(), None),
                        };
                        o.defines.push((n, v));
                    }
                } else if let Some(rest) = a.strip_prefix("+systemverilogext+") {
                    for e in plus_list(rest) {
                        o.ext_keywords.push((
                            e.trim_start_matches('.').to_string(),
                            KeywordVersion::V1800_2023,
                        ));
                    }
                } else if let Some(rest) = a.strip_prefix("+verilog2001ext+") {
                    for e in plus_list(rest) {
                        o.ext_keywords.push((
                            e.trim_start_matches('.').to_string(),
                            KeywordVersion::V1364_2001,
                        ));
                    }
                } else if let Some(rest) = a.strip_prefix("+libext+") {
                    o.libext.extend(plus_list(rest).map(str::to_string));
                } else if let Some(v) = a.strip_prefix("-timescale=") {
                    o.timescale = Some(parse_timescale(v).ok_or_else(|| {
                        UsageError(format!(
                            "invalid value `{v}` for -timescale{}: expected <unit>/<precision> such as 1ns/1ps \
                             (1, 10 or 100 followed by s, ms, us, ns, ps or fs; the precision must not be \
                             coarser than the unit)",
                            where_(ctx)
                        ))
                    })?);
                } else if is_ignored_flag(a) {
                    out.diags.push(ignored(a, ctx));
                } else if IGNORED_VCS_OPTIONS_WITH_VALUE.contains(&a) {
                    let v = take(&mut i, a, ctx)?;
                    out.diags.push(ignored(&format!("{a} {v}"), ctx));
                } else if a.starts_with('+') {
                    o.plusargs.push(a.to_string());
                } else if a.starts_with('-') && a.len() > 1 {
                    return Err(UsageError(format!("unknown option `{a}`{}", where_(ctx))));
                } else {
                    o.files.push(resolve(ctx, a));
                }
            }
        }
        i += 1;
    }
    Ok(())
}

/// `--delays` の値 (`min`、`typ`、`max`) を読む。
pub fn parse_delays(v: &str) -> Option<DelaySelect> {
    match v {
        "min" => Some(DelaySelect::Min),
        "typ" => Some(DelaySelect::Typ),
        "max" => Some(DelaySelect::Max),
        _ => None,
    }
}

/// `-timescale=` の値 `<単位>/<精度>` を読む (§22.7: 数は 1、10、100、単位は s ms us ns ps fs。
/// 精度は単位より粗くない)。`1ns/1ps`、`10 ns / 1 ps` (空白は無視)。
pub fn parse_timescale(v: &str) -> Option<Timescale> {
    let compact: String = v.chars().filter(|c| !c.is_whitespace()).collect();
    let (u, p) = compact.split_once('/')?;
    let unit = parse_time_value(u)?;
    let precision = parse_time_value(p)?;
    (precision <= unit).then_some(Timescale { unit, precision })
}

/// `1ns`、`10us`、`100s` を 10 のべき (秒) にする。
fn parse_time_value(s: &str) -> Option<TimeExp> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let (num, unit) = s.split_at(digits);
    let m = match num {
        "1" => 0,
        "10" => 1,
        "100" => 2,
        _ => return None,
    };
    let e = match unit {
        "s" => 0,
        "ms" => -3,
        "us" => -6,
        "ns" => -9,
        "ps" => -12,
        "fs" => -15,
        _ => return None,
    };
    Some(TimeExp(e + m))
}

fn ignored(a: &str, ctx: &Ctx<'_>) -> Diagnostic {
    Diagnostic::warning(format!("ignoring VCS option `{a}`{}", where_(ctx)))
        .with_code(codes::DR0005)
}

/// filelist を読んで解釈する (`relative_to_list`: `-F`)。
fn read_filelist(
    path: &Path,
    relative_to_list: bool,
    ctx: &mut Ctx<'_>,
    out: &mut ParsedArgs,
) -> Result<(), UsageError> {
    let shown = path.display().to_string();
    let text = std::fs::read(path)
        .map_err(|e| UsageError(format!("cannot read filelist {shown}{}: {e}", where_(ctx))))?;
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if ctx.stack.contains(&canon) || ctx.stack.len() >= MAX_FILELIST_DEPTH {
        out.diags.push(
            Diagnostic::error(format!(
                "filelist {shown} is nested too deeply or includes itself{}",
                where_(ctx)
            ))
            .with_code(codes::DR0004),
        );
        return Ok(());
    }
    let (words, errors) = filelist::split_words(&text, ctx.env);
    for e in errors {
        let d = match e {
            FilelistError::UndefinedVar { line, name } => Diagnostic::error(format!(
                "{shown}:{line}: undefined environment variable `{name}`"
            ))
            .with_code(codes::DR0003),
            FilelistError::UnclosedBrace { line } => {
                Diagnostic::error(format!("{shown}:{line}: unclosed `${{`"))
                    .with_code(codes::DR0004)
            }
            FilelistError::UnclosedComment { line } => {
                Diagnostic::error(format!("{shown}:{line}: unclosed block comment `/*`"))
                    .with_code(codes::DR0004)
            }
        };
        out.diags.push(d);
    }
    let words: Vec<String> = words.into_iter().map(|w| w.text).collect();
    // -F の中は filelist のディレクトリ、-f の中は (入れ子の深さに依らず) カレントディレクトリ (m-4)
    let new_base = if relative_to_list {
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    } else {
        PathBuf::new()
    };
    let saved_base = std::mem::replace(&mut ctx.base, new_base);
    let saved_origin = ctx.origin.replace(shown);
    ctx.stack.push(canon);
    let r = parse_words(&words, ctx, out);
    ctx.stack.pop();
    ctx.origin = saved_origin;
    ctx.base = saved_base;
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::diag::Severity;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn vcs_style_options() {
        let p = parse_args(
            &args(&[
                "a.v",
                "+incdir+inc1+inc2",
                "+define+A+B=1+C=x=y",
                "-v",
                "lib.v",
                "-y",
                "libdir",
                "+libext+.v+.sv",
                "-top",
                "tb",
                "--top=t2",
                "-timescale=1ns/1ps",
                "-sverilog",
                "-l",
                "run.log",
                "+my_plusarg=3",
                "b.sv",
            ]),
            &no_env,
        )
        .unwrap();
        let o = &p.options;
        assert!(p.diags.is_empty());
        assert_eq!(o.files, [PathBuf::from("a.v"), PathBuf::from("b.sv")]);
        assert_eq!(o.incdirs, [PathBuf::from("inc1"), PathBuf::from("inc2")]);
        assert_eq!(
            o.defines,
            [
                ("A".to_string(), None),
                ("B".to_string(), Some("1".to_string())),
                ("C".to_string(), Some("x=y".to_string()))
            ]
        );
        assert_eq!(o.lib_files, [PathBuf::from("lib.v")]);
        assert_eq!(o.lib_dirs, [PathBuf::from("libdir")]);
        assert_eq!(o.libext, [".v", ".sv"]);
        assert_eq!(o.top, ["tb", "t2"]);
        assert_eq!(
            o.timescale,
            Some(Timescale {
                unit: TimeExp::NS,
                precision: TimeExp::PS
            })
        );
        assert!(o.sverilog);
        assert_eq!(o.log_file, Some(PathBuf::from("run.log")));
        assert_eq!(o.plusargs, ["+my_plusarg=3"]);
    }

    #[test]
    fn own_options() {
        let p = parse_args(
            &args(&[
                "--jobs",
                "3",
                "--max-errors=10",
                "--fuel",
                "99",
                "--diag-format",
                "json",
                "--sched-order=shuffle:7",
                "--max-call-depth",
                "5",
                "--max-frame-words",
                "64",
                "--max-delta",
                "100",
                "--vcd",
                "w.vcd",
                "--trace-includes",
                "--dump-cst",
                "--dump-hier",
                "--dump",
                "--lint",
                "--vcd-date",
            ]),
            &no_env,
        )
        .unwrap();
        let o = &p.options;
        assert_eq!(o.jobs, 3);
        assert_eq!(o.max_errors, 10);
        assert_eq!(o.fuel, Some(99));
        assert_eq!(o.diag_format, DiagFormat::Json);
        assert_eq!(o.sched_order, SchedOrder::Shuffle { seed: 7 });
        assert_eq!(o.max_call_depth, 5);
        assert_eq!(o.max_frame_words, 64);
        assert_eq!(o.max_delta, Some(100));
        assert_eq!(o.vcd, Some(PathBuf::from("w.vcd")));
        assert!(o.trace_includes && o.dump_cst && o.dump_hier && o.dump);
        assert!(o.lint && o.vcd_date);
        let d = Options::default();
        assert_eq!(d.max_errors, 1000);
        assert_eq!(d.max_call_depth, 10_000);
        assert_eq!(d.max_frame_words, 1 << 26);
        assert_eq!(d.sched_order, SchedOrder::Fifo);
    }

    // §11.11、M2 plan.md §4.11: 最後のものが有効 (V-107)。plusarg には入れない
    #[test]
    fn delay_selection() {
        let sel = |v: &[&str]| {
            let p = parse_args(&args(v), &no_env).unwrap();
            assert!(p.diags.is_empty() && p.options.plusargs.is_empty());
            p.options.delays
        };
        assert_eq!(sel(&["a.v"]), DelaySelect::Typ);
        assert_eq!(sel(&["--delays=min"]), DelaySelect::Min);
        assert_eq!(sel(&["--delays", "max"]), DelaySelect::Max);
        assert_eq!(sel(&["+mindelays"]), DelaySelect::Min);
        assert_eq!(sel(&["+maxdelays", "+typdelays"]), DelaySelect::Typ);
        assert_eq!(sel(&["+mindelays", "--delays=max"]), DelaySelect::Max);
        assert_eq!(sel(&["--delays=max", "+mindelays"]), DelaySelect::Min);
    }

    // plan.md §7.1: 意味の無い VCS のオプションは警告して無視、未知のオプションはエラー (終了コード 2)
    #[test]
    fn ignored_and_unknown_options() {
        let p = parse_args(
            &args(&[
                "-full64",
                "-debug_access+all",
                "-kdb",
                "-lca",
                "+lint=all",
                "-o",
                "simv",
                "x.v",
            ]),
            &no_env,
        )
        .unwrap();
        assert_eq!(p.options.files, [PathBuf::from("x.v")]);
        assert_eq!(p.diags.len(), 6);
        assert!(
            p.diags
                .iter()
                .all(|d| d.severity == Severity::Warning && d.code == Some(codes::DR0005))
        );
        for bad in [
            &["-nope"][..],
            &["--nope"],
            &["--jobs"],
            &["--jobs", "x"],
            &["--diag-format", "xml"],
            &["--sched-order", "random"],
            &["--delays=bad"],
            &["--delays"],
            &["-f"],
            &["--dump-cst=1"],
        ] {
            assert!(parse_args(&args(bad), &no_env).is_err(), "{bad:?}");
        }
        // 単独の `-` はファイル名として扱う
        assert_eq!(
            parse_args(&args(&["-"]), &no_env).unwrap().options.files,
            [PathBuf::from("-")]
        );
    }

    // R-18 / V-39 の暫定: -f はカレントディレクトリ、-F は filelist のディレクトリが基準。入れ子、注釈、環境変数
    #[test]
    fn filelists() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        std::fs::create_dir_all(root.join("sub/deeper")).unwrap();
        std::fs::write(
            root.join("sub/list.f"),
            "// comment\n# hash comment\n+incdir+inc\na.v /* b.v */\n$X/c.v\n-F deeper/n.f\n",
        )
        .unwrap();
        std::fs::write(root.join("sub/deeper/n.f"), "d.v +define+D\n").unwrap();
        let env = |n: &str| (n == "X").then(|| "/abs".to_string());
        let list = root.join("sub/list.f");
        let list_s = list.display().to_string();

        // -f: 中の相対パスはカレントディレクトリ (そのまま)。入れ子の -F はこの list の基準 (cwd) で探す
        // ので見つからない
        let e = parse_args(&args(&["-f", &list_s]), &env).unwrap_err();
        assert!(e.0.contains("deeper/n.f"), "{e}");

        // -F: list のディレクトリが基準。入れ子の -F はさらにそのディレクトリ
        let p = parse_args(&args(&["-F", &list_s]), &env).unwrap();
        assert!(p.diags.is_empty(), "{:?}", p.diags);
        let sub = root.join("sub");
        assert_eq!(
            p.options.files,
            [
                sub.join("a.v"),
                PathBuf::from("/abs/c.v"),
                sub.join("deeper").join("d.v")
            ]
        );
        assert_eq!(p.options.incdirs, [sub.join("inc")]);
        assert_eq!(p.options.defines, [("D".to_string(), None)]);

        // -f で入れ子の無い list: 相対パスはそのまま
        std::fs::write(root.join("plain.f"), "+incdir+inc\nx.v\n").unwrap();
        let p = parse_args(
            &args(&["-f", &root.join("plain.f").display().to_string()]),
            &env,
        )
        .unwrap();
        assert_eq!(p.options.files, [PathBuf::from("x.v")]);
        assert_eq!(p.options.incdirs, [PathBuf::from("inc")]);
    }

    // Q-8: 未定義の環境変数は DR0003 のエラー (終了コード 1。使い方の誤りではない)
    #[test]
    fn filelist_undefined_env_var() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("l.f");
        std::fs::write(&f, "a.v\n${NOT_DEFINED_X}/b.v\n").unwrap();
        let p = parse_args(&args(&["-f", &f.display().to_string()]), &no_env).unwrap();
        assert_eq!(p.options.files, [PathBuf::from("a.v")]);
        assert_eq!(p.diags.len(), 1);
        assert_eq!(p.diags[0].code, Some(codes::DR0003));
        assert_eq!(p.diags[0].severity, Severity::Error);
        assert!(p.diags[0].message.contains(":2:"), "{}", p.diags[0].message);
        assert!(!codes::is_usage_error(codes::DR0003));
    }

    #[test]
    fn filelist_cycle_and_missing() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a.f");
        std::fs::write(&a, "-F a.f\nx.v\n").unwrap();
        let p = parse_args(&args(&["-F", &a.display().to_string()]), &no_env).unwrap();
        assert_eq!(p.options.files, [d.path().join("x.v")]);
        assert_eq!(p.diags.len(), 1);
        assert_eq!(p.diags[0].code, Some(codes::DR0004));
        // 無い filelist は使い方の誤り
        assert!(parse_args(&args(&["-f", "/nonexistent/x.f"]), &no_env).is_err());
    }

    // m-6: 拡張子ごとのキーワード表、ライブラリ・カバレッジ等の VCS オプションの無視、-j=4、--help
    #[test]
    fn vcs_ext_and_more_ignored_options() {
        let p = parse_args(
            &args(&[
                "+systemverilogext+.vs+svi",
                "+verilog2001ext+.v01",
                "+librescan",
                "+nolibcell",
                "-debug_acc+all",
                "-debug",
                "-debug_all",
                "-assert",
                "svaext",
                "-cm",
                "line+cond",
                "-cm_dir",
                "cov.vdb",
                "-cm_name",
                "t1",
                "-j=4",
                "a.vs",
            ]),
            &no_env,
        )
        .unwrap();
        let o = &p.options;
        assert_eq!(o.files, [PathBuf::from("a.vs")]);
        assert_eq!(
            o.ext_keywords,
            [
                ("vs".to_string(), KeywordVersion::V1800_2023),
                ("svi".to_string(), KeywordVersion::V1800_2023),
                ("v01".to_string(), KeywordVersion::V1364_2001)
            ]
        );
        assert_eq!(o.jobs, 4);
        assert_eq!(p.diags.len(), 9, "{:?}", p.diags);
        assert!(p.diags.iter().all(|d| d.code == Some(codes::DR0005)));
        assert!(!o.help);
        assert!(
            parse_args(&args(&["--help"]), &no_env)
                .unwrap()
                .options
                .help
        );
        assert!(
            parse_args(&args(&["-h", "a.v"]), &no_env)
                .unwrap()
                .options
                .help
        );
        // 値の無い -assert は使い方の誤り
        assert!(parse_args(&args(&["-assert"]), &no_env).is_err());
    }

    // m-4: -F の中の -f の中身はカレントディレクトリが基準 (-f の filelist 自体は -F の基準で探す)
    #[test]
    fn f_inside_capital_f_is_cwd_relative() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/outer.f"), "o.v\n-f inner.f\n").unwrap();
        std::fs::write(root.join("sub/inner.f"), "i.v\n+incdir+inc\n").unwrap();
        let outer = root.join("sub/outer.f").display().to_string();
        let p = parse_args(&args(&["-F", &outer]), &no_env).unwrap();
        assert!(p.diags.is_empty(), "{:?}", p.diags);
        assert_eq!(
            p.options.files,
            [root.join("sub").join("o.v"), PathBuf::from("i.v")]
        );
        assert_eq!(p.options.incdirs, [PathBuf::from("inc")]);
    }

    // §22.7: -timescale= の値。数は 1/10/100、単位は s〜fs、精度は単位より粗くない
    #[test]
    fn timescale_values() {
        let ts = |u, p| {
            Some(Timescale {
                unit: TimeExp(u),
                precision: TimeExp(p),
            })
        };
        assert_eq!(parse_timescale("1ns/1ps"), ts(-9, -12));
        assert_eq!(parse_timescale("10 us / 100 ns"), ts(-5, -7));
        assert_eq!(parse_timescale("100s/1fs"), ts(2, -15));
        assert_eq!(parse_timescale("1ns/1ns"), ts(-9, -9));
        for bad in [
            "",
            "1ns",
            "1ps/1ns",
            "2ns/1ps",
            "1xs/1ps",
            "ns/ps",
            "1ns/1ps/1fs",
            "01ns/1ps",
        ] {
            assert_eq!(parse_timescale(bad), None, "{bad}");
            assert!(
                parse_args(&args(&[&format!("-timescale={bad}")]), &no_env).is_err(),
                "{bad}"
            );
        }
    }

    // TC62: --sched-order の値 (runtime の SchedOrder の綴り)
    #[test]
    fn sched_order_values() {
        let p = |v: &str| parse_args(&args(&["--sched-order", v]), &no_env);
        assert_eq!(p("fifo").unwrap().options.sched_order, SchedOrder::Fifo);
        assert_eq!(
            p("reverse").unwrap().options.sched_order,
            SchedOrder::Reverse
        );
        assert_eq!(
            p("shuffle:42").unwrap().options.sched_order,
            SchedOrder::Shuffle { seed: 42 }
        );
        for bad in ["bogus", "shuffle:", "shuffle:abc", "shuffle:-1"] {
            assert!(p(bad).is_err(), "{bad}");
        }
    }

    // M1-T18-fix M-3: --fuel は実行、--frontend-fuel はフロントエンド。preprocess/parse は --fuel も
    #[test]
    fn fuel_split() {
        use crate::frontend::FrontendConfig;
        let p = parse_args(&args(&["--fuel", "7"]), &no_env).unwrap();
        assert_eq!(p.options.fuel, Some(7));
        assert_eq!(p.options.frontend_fuel, None);
        let def = FrontendConfig::default();
        let c = FrontendConfig::from_options(&p.options);
        assert_eq!(
            (c.preproc.fuel, c.parse.fuel),
            (def.preproc.fuel, def.parse.fuel)
        );
        let c = FrontendConfig::from_options_front(&p.options);
        assert_eq!((c.preproc.fuel, c.parse.fuel), (7, 7));
        let p = parse_args(&args(&["--fuel", "7", "--frontend-fuel=9"]), &no_env).unwrap();
        assert_eq!(p.options.frontend_fuel, Some(9));
        for c in [
            FrontendConfig::from_options(&p.options),
            FrontendConfig::from_options_front(&p.options),
        ] {
            assert_eq!((c.preproc.fuel, c.parse.fuel), (9, 9));
        }
        assert!(parse_args(&args(&["--frontend-fuel", "x"]), &no_env).is_err());
    }
}
