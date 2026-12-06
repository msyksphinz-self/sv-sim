//! システムタスク・関数の実行 (IEEE 1800-2023 §20, §21。plan.md §6.4、M1-T16)。
//!
//! **委譲先のシグネチャは M1-T13 が確定させたもの** (N-9)。[`crate::RtCtx::sys_task`]・
//! [`crate::RtCtx::sys_func`]・[`crate::RtCtx::strobe`]・[`crate::RtCtx::monitor`] と Postponed の手順
//! ([`run_postponed`]) はこのモジュールの関数を呼ぶ。
//!
//! | 分類 | 対象 | 条 | 場所 |
//! |---|---|---|---|
//! | 表示 | `$display`/`$write` (と b/o/h 版) | §21.2.1 | [`sys_task`]、[`format`] |
//! | Postponed の表示 | `$strobe`/`$monitor` (と b/o/h 版)、`$monitoron`/`$monitoroff` | §21.2.2, §21.2.3 | [`run_postponed`] |
//! | 文字列への書式化 | `$swrite` (と b/o/h 版)、`$sformat` | §21.3.3 | [`sys_task_with_output`] (提案中) |
//! | 制御 | `$finish`/`$stop` | §20.2 | [`sys_task`] |
//! | 時間 | `$time`/`$stime`/`$realtime`、`$timeformat`/`$printtimescale` | §20.3, §20.4 | [`sys_func`]、[`time`] |
//! | 変換・数学 | `$signed`/`$unsigned`/`$rtoi`/`$itor`/`$realtobits`/`$bitstoreal`/`$clog2` | §11.7, §20.5, §20.8.1 | [`sys_func`] |
//! | 乱数 | `$random` | §20.15.1, Annex N | [`sys_func`] (seed なし)、[`sys_func_with_output`] (seed あり。提案中)、[`random`] |
//! | メモリ | `$readmemh`/`$readmemb` | §21.4 | [`readmem::readmem`] (提案中) |
//! | 引数 | `$test$plusargs`/`$value$plusargs` | §21.6 | [`sys_func`]、[`sys_func_with_output`] (提案中)、[`plusargs`] |
//! | VCD | `$dumpfile` 等 | §21.7 | 今は何もしない (中身は M1-T17 が `vcd.rs` に書く) |
//! | VCS/Verdi 固有 | `$fsdbDumpvars` 等 | — | no-op + 初回だけ注記 (PLAN §10.4) |
//!
//! # 出力先の引数を持つもの (提案中の API)
//! `RtCtx::sys_task`/`sys_func` は引数を読むだけで、出力先 (`$swrite` の第 1 引数、`$random(seed)` の seed、
//! `$value$plusargs` の第 2 引数、`$readmem` のメモリ) に書けない。これらは T13 のシグネチャを変えずに、
//! **追加の入口** [`sys_task_with_output`]・[`sys_func_with_output`]・[`readmem::readmem`] で実行する
//! (backend が出力先の値を作業領域に用意して呼び、書き戻す)。採否はマネージャの判断待ち
//! (M1-T16 の報告)。`sys_task`/`sys_func` にこれらが来たら `UN5001` を返す。

pub mod format;
pub mod plusargs;
pub mod random;
pub mod readmem;
pub mod real;
pub mod time;
mod value;

use svsim_common::diag::Severity;
use svsim_common::source::SourceMap;
use svsim_logic::real::{from_f64_trunc, from_f64_trunc2};
use svsim_logic::{BitMut, LogicMut, ops::math::clog2, ops::math::clog2_2};
use svsim_mir::fmt::{FmtArg, FormatSpec};
use svsim_mir::{
    FmtId, FuncId, FuncKind, InstId, InstLoc, MirDesign, MirScopeId, Support, SysFuncId, SysTaskId,
    TaskExec, VType,
};

use crate::ctx::{
    Backend, CtxMode, FuncOutcome, RtCtx, RuntimeError, SysArgValue, SysOutcome, ValueMut, ValueRef,
};
use crate::frame::FrameRef;
use crate::output::RtDiag;
use crate::sched::MonitorState;
use format::{FmtEnv, format_plain, format_spec, module_unit, scope_path};
use time::TimeFormat;
use value::{
    IntRef, arg_f64, arg_i128, arg_string, copy_int, with_int, write_f64, write_i128, write_string,
    write_x,
};

/// システムタスクの診断コード (`RT01xx`。M1-T16)。
///
/// `crate::codes::ALL` への追加はマネージャの判断待ち (codes.rs は M1-T16 の変更範囲の外)。
pub mod codes {
    use svsim_common::diag::DiagCode;

    /// (警告) `$readmemh`/`$readmemb` のファイルを開けない。メモリは変えない (§21.4、Q-8 決定)。
    pub const RT0101: DiagCode = DiagCode("RT0101");
    /// (警告) `$readmemh`/`$readmemb` のファイルの書式の誤り・対象がメモリでない等。メモリは変えない (§21.4)。
    pub const RT0102: DiagCode = DiagCode("RT0102");
    /// (警告) `$readmemh`/`$readmemb` のアドレスが範囲外 (§21.4、[要VCS確認 V-35])。
    pub const RT0103: DiagCode = DiagCode("RT0103");
    /// (警告) `$readmemh`/`$readmemb` のデータが指定の範囲より少ない (§21.4、[要VCS確認 V-35])。
    pub const RT0104: DiagCode = DiagCode("RT0104");
    /// (注記) VCS/Verdi 固有のタスクを無視した (初回だけ。PLAN §10.4)。
    pub const RT0105: DiagCode = DiagCode("RT0105");
    /// (警告) システムタスクの引数の誤り (`$timeformat` の範囲外の単位、実行時の書式の誤り等)。
    pub const RT0106: DiagCode = DiagCode("RT0106");

    /// このモジュールの全診断コード。
    pub const ALL: &[DiagCode] = &[RT0101, RT0102, RT0103, RT0104, RT0105, RT0106];
}

/// システムタスクの状態 (`$timeformat` の設定、seed なしの `$random` の seed、注記を出したタスク)。
/// [`crate::sched::SchedState`] の中に置き、スナップショットに含まれる。添字と小さな値だけで書く。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct SysState {
    /// `$timeformat` の設定 (`None` は既定。§20.4.2)。
    timeformat: Option<TimeFormat>,
    /// seed 引数の無い `$random` の内部の seed (§20.15.1。初期値 0 [要VCS確認 V-21])。
    random_seed: i32,
    /// no-op のタスクで注記を出したもの ([`SysTaskId`] の番号のビット)。
    noop_noted: u128,
}

impl SysState {
    /// 今の `$timeformat` の設定 (呼ばれていなければ既定。§20.4.2)。
    pub fn timeformat(&self, design: &MirDesign) -> TimeFormat {
        self.timeformat
            .clone()
            .unwrap_or_else(|| TimeFormat::default_for(design.time_precision))
    }

    /// seed 引数の無い `$random` の内部の seed。
    pub fn random_seed(&self) -> i32 {
        self.random_seed
    }
}

// ---------------------------------------------------------------------------------------------
// 補助
// ---------------------------------------------------------------------------------------------

fn unimplemented_err(name: &str) -> RuntimeError {
    RuntimeError::Other {
        code: crate::codes::UN5001,
        message: format!("system task/function {name} is not implemented in the runtime yet"),
    }
}

fn needs_output_err(name: &str) -> RuntimeError {
    RuntimeError::Other {
        code: crate::codes::UN5001,
        message: format!(
            "{name} writes to an argument; the backend must call \
             svsim_runtime::systask::{{sys_task_with_output, sys_func_with_output, readmem::readmem}}"
        ),
    }
}

fn diag(cx: &mut RtCtx<'_>, code: svsim_common::diag::DiagCode, severity: Severity, msg: String) {
    let time = cx.now();
    cx.out().diag(&RtDiag {
        code,
        severity,
        time,
        message: msg,
    });
}

/// 命令の位置の表示 (`<file>:<line>`)。ソースの表が無ければ `file#<番号>@<バイト位置>`、位置が無ければ `?`。
pub fn loc_string(design: &MirDesign, loc: InstLoc, sources: Option<&SourceMap>) -> String {
    match design.debug.span(loc) {
        None => "?".to_string(),
        Some(sp) => match sources {
            Some(sm) if sp.file.index() < sm.len() => {
                let p = sm.presented_location(sp.file, sp.lo);
                format!("{}:{}", p.file_name, p.pos.line)
            }
            _ => format!("file#{}@{}", sp.file.index(), sp.lo),
        },
    }
}

/// 呼び出しの環境で書式化して 1 行分のバイト列を作る。
#[allow(clippy::too_many_arguments)]
fn render(
    cx: &RtCtx<'_>,
    sys: SysTaskId,
    inst: InstId,
    scope: MirScopeId,
    fmt: Option<FmtId>,
    args: &[SysArgValue<'_>],
    out: &mut Vec<u8>,
) -> Result<(), RuntimeError> {
    let design = cx.design;
    let tf = cx.sched.sys.timeformat(design);
    let env = FmtEnv {
        design,
        inst,
        scope,
        timeformat: &tf,
        names: None,
    };
    let info = sys.info();
    let radix = info
        .default_radix
        .unwrap_or(svsim_logic::fmt::FmtRadix::Dec);
    let start = info.args.format_start().unwrap_or(0);
    let fa = args.get(start..).unwrap_or(&[]);
    match fmt {
        Some(f) => match design.formats.get(f) {
            Some(spec) => format_spec(&env, spec, fa, out),
            None => Err(RuntimeError::Other {
                code: crate::codes::RT0009,
                message: format!("format #{} is out of range", f.as_u32()),
            }),
        },
        None => {
            format_plain(&env, radix, fa, out);
            Ok(())
        }
    }
}

/// `$display` 系の 1 回分を書式化して標準出力に書く (§21.2.1)。
fn display(
    cx: &mut RtCtx<'_>,
    sys: SysTaskId,
    inst: InstId,
    scope: MirScopeId,
    fmt: Option<FmtId>,
    args: &[SysArgValue<'_>],
) -> Result<(), RuntimeError> {
    let mut line = Vec::new();
    render(cx, sys, inst, scope, fmt, args, &mut line)?;
    if sys.info().newline {
        line.push(b'\n');
    }
    cx.out().write_stdout(&line);
    Ok(())
}

/// `$finish(n)`/`$stop(n)` の n (§20.2。既定 1)。
fn verbosity(args: &[SysArgValue<'_>]) -> u8 {
    args.first()
        .and_then(arg_i128)
        .map_or(1, |v| v.clamp(0, 255) as u8)
}

/// VCD のタスク (§21.7)。中身は M1-T17 が `vcd.rs` に書く (変更範囲の外)。今は何もしない。
fn vcd_task(cx: &mut RtCtx<'_>, id: SysTaskId, args: &[SysArgValue<'_>]) -> SysOutcome {
    let _ = (cx, id, args);
    SysOutcome::Continue
}

/// `$timeformat(units, precision, suffix, min_width)` (§20.4.2)。引数を省いた部分は既定の値。
fn set_timeformat(cx: &mut RtCtx<'_>, args: &[SysArgValue<'_>]) -> SysOutcome {
    let design = cx.design;
    let mut tf = TimeFormat::default_for(design.time_precision);
    if let Some(u) = args.first().and_then(arg_i128) {
        if !(-15..=2).contains(&u) {
            diag(
                cx,
                codes::RT0106,
                Severity::Warning,
                format!("$timeformat: units {u} is out of range (-15 to 2); ignored"),
            );
            return SysOutcome::Continue;
        }
        tf.units = u as i8;
    }
    if let Some(p) = args.get(1).and_then(arg_i128) {
        tf.precision = p.clamp(0, i128::from(svsim_mir::fmt::MAX_FIELD_WIDTH)) as u32;
    }
    if let Some(s) = args.get(2).and_then(arg_string) {
        tf.suffix = s;
    }
    if let Some(w) = args.get(3).and_then(arg_i128) {
        tf.min_width = w.clamp(0, i128::from(svsim_mir::fmt::MAX_FIELD_WIDTH)) as u32;
    }
    cx.sched_mut().sys.timeformat = Some(tf);
    SysOutcome::Continue
}

/// `$printtimescale[(path)]` (§20.4.1)。引数が無ければ呼んだモジュール。
///
/// 名前: 引数が無ければ `%m` と同じ階層名、引数 (スコープ) があればそのモジュールの名前
/// (`SysArgValue::Scope` はインスタンスを持たないため)。[要VCS確認]
fn printtimescale(
    cx: &mut RtCtx<'_>,
    inst: InstId,
    scope: MirScopeId,
    args: &[SysArgValue<'_>],
) -> SysOutcome {
    let design = cx.design;
    let (name, spec) = match args.first() {
        Some(SysArgValue::Scope(s)) => {
            let spec = design.scopes.get(*s).map(|si| si.spec);
            let name = spec
                .and_then(|sp| design.specs.get(sp))
                .map_or_else(|| "?".to_string(), |si| format::sym_name(None, si.name));
            (name, spec)
        }
        _ => (
            scope_path(design, inst, scope, None),
            design.insts.get(inst).map(|i| i.spec),
        ),
    };
    let Some(ts) = spec
        .and_then(|sp| design.specs.get(sp))
        .map(|s| s.timescale)
    else {
        return SysOutcome::Error(RuntimeError::Other {
            code: crate::codes::RT0009,
            message: "$printtimescale: unknown scope".into(),
        });
    };
    let line = time::printtimescale_line(&name, ts.unit, ts.precision);
    cx.out().write_stdout(line.as_bytes());
    SysOutcome::Continue
}

// ---------------------------------------------------------------------------------------------
// 入口 (T13 が確定したシグネチャ)
// ---------------------------------------------------------------------------------------------

/// その場で完結するシステムタスク (`Inst::SysTask`) を実行する。
///
/// `scope` は呼び出し箇所のスコープ (`%m`)、`loc` は呼び出し箇所の命令の位置 (`$finish` の表示用)、`fmt` は事前に解析した書式 (`MirDesign.formats`)、
/// `args` は呼び出しの引数の順 (書式文字列の引数を含む)。
pub fn sys_task(
    cx: &mut RtCtx<'_>,
    id: SysTaskId,
    inst: InstId,
    scope: MirScopeId,
    loc: InstLoc,
    fmt: Option<FmtId>,
    args: &[SysArgValue<'_>],
) -> SysOutcome {
    let info = id.info();
    match info.support {
        Support::Exec => {}
        Support::NoOp => {
            // VCS/Verdi 固有のタスク: 無害な no-op。初回だけ注記を出す (PLAN §10.4)。
            let bit = 1u128 << (id as u16 as u32 % 128);
            if cx.sched.sys.noop_noted & bit == 0 {
                cx.sched_mut().sys.noop_noted |= bit;
                diag(
                    cx,
                    codes::RT0105,
                    Severity::Note,
                    format!("{} is ignored (VCS/Verdi specific task)", id.name()),
                );
            }
            return SysOutcome::Continue;
        }
        Support::Unsupported { .. } => return SysOutcome::Error(unimplemented_err(id.name())),
    }
    match id {
        // §20.2: n = 0 は何も表示しない、1 (既定) は時刻と位置、2 はさらに統計 (M1 は 1 と同じ)。
        // 表示は sv-sim 独自の形式 (plan.md §6.4。差分テストでは除外する)。
        SysTaskId::Finish | SysTaskId::Stop => {
            let v = verbosity(args);
            if v > 0 {
                let design = cx.design;
                let line = format!(
                    "{} called at {} ({})\n",
                    id.name(),
                    cx.now(),
                    loc_string(design, loc, None)
                );
                cx.out().write_stdout(line.as_bytes());
            }
            if id == SysTaskId::Finish {
                SysOutcome::Finish { verbosity: v }
            } else {
                // バッチ実行では停止の旨を表示して終了する (終了コード 0 [要VCS確認 V-24])。
                SysOutcome::Stop
            }
        }
        // §21.2.3: $monitoron の直後は値が変わっていなくても 1 回表示する [V-28]。
        SysTaskId::MonitorOn => {
            if let Some(m) = cx.sched_mut().monitor.as_mut() {
                if !m.enabled {
                    m.force = true;
                }
                m.enabled = true;
            }
            SysOutcome::Continue
        }
        SysTaskId::MonitorOff => {
            if let Some(m) = cx.sched_mut().monitor.as_mut() {
                m.enabled = false;
            }
            SysOutcome::Continue
        }
        SysTaskId::TimeFormat => set_timeformat(cx, args),
        SysTaskId::PrintTimescale => printtimescale(cx, inst, scope, args),
        SysTaskId::DumpFile
        | SysTaskId::DumpVars
        | SysTaskId::DumpOff
        | SysTaskId::DumpOn
        | SysTaskId::DumpAll
        | SysTaskId::DumpLimit
        | SysTaskId::DumpFlush => vcd_task(cx, id, args),
        SysTaskId::SWrite
        | SysTaskId::SWriteB
        | SysTaskId::SWriteO
        | SysTaskId::SWriteH
        | SysTaskId::SFormat
        | SysTaskId::ReadMemH
        | SysTaskId::ReadMemB => SysOutcome::Error(needs_output_err(id.name())),
        _ if info.default_radix.is_some() && info.exec == TaskExec::Immediate => {
            match display(cx, id, inst, scope, fmt, args) {
                Ok(()) => SysOutcome::Continue,
                Err(e) => SysOutcome::Error(e),
            }
        }
        _ => SysOutcome::Error(unimplemented_err(id.name())),
    }
}

/// システム関数 (`Inst::SysFunc`) を実行し、結果を `dst` に書く。
///
/// `$random(seed)` (seed あり) と `$value$plusargs` は引数に書くので [`sys_func_with_output`] を使う
/// (ここに来たら `UN5001`)。
pub fn sys_func(
    cx: &mut RtCtx<'_>,
    id: SysFuncId,
    inst: InstId,
    args: &[SysArgValue<'_>],
    dst: ValueMut<'_>,
) -> Result<(), RuntimeError> {
    let mut dst = dst;
    let design = cx.design;
    let a0 = args.first();
    match id {
        // §20.3.1: 呼んだモジュールの単位に丸めた 64 ビットの整数 (四捨五入 [V-32])。
        SysFuncId::Time => {
            let t = time::time_in_unit(cx.now(), design.time_precision, module_unit(design, inst));
            write_i128(&mut dst, i128::from(t));
        }
        // §20.3.2: 下位 32 ビット。
        SysFuncId::STime => {
            let t = time::time_in_unit(cx.now(), design.time_precision, module_unit(design, inst));
            write_i128(&mut dst, i128::from(t & 0xffff_ffff));
        }
        // §20.3.3: 呼んだモジュールの単位の実数。
        SysFuncId::RealTime => {
            let t =
                time::realtime_in_unit(cx.now(), design.time_precision, module_unit(design, inst));
            write_f64(&mut dst, t);
        }
        // §11.7: ビットはそのまま、符号の解釈だけが変わる。
        SysFuncId::Signed | SysFuncId::Unsigned => {
            if let Some(a) = a0
                && with_int(a, |x| copy_int(&mut dst, &x)).is_none()
            {
                // 実数の引数 (sema が整数に変換するので来ないはず): 丸めて書く。
                write_f64(&mut dst, arg_f64(a).unwrap_or(0.0));
            }
        }
        // §20.5: 0 方向へ切り捨て。
        SysFuncId::RToI => {
            let v = a0.and_then(arg_f64).unwrap_or(0.0);
            match dst.ty {
                VType::Int {
                    width,
                    four_state: true,
                    ..
                } => {
                    let _ = from_f64_trunc(LogicMut::from_planar(width, dst.words), v);
                }
                VType::Int { width, .. } => {
                    let _ = from_f64_trunc2(BitMut::new(width, dst.words), v);
                }
                _ => write_f64(&mut dst, v.trunc()),
            }
        }
        SysFuncId::IToR => write_f64(&mut dst, a0.and_then(arg_f64).unwrap_or(0.0)),
        SysFuncId::RealToBits => {
            let v = a0.and_then(arg_f64).unwrap_or(0.0);
            write_i128(&mut dst, i128::from(v.to_bits()));
        }
        // X/Z のビットは 0 として扱う (暫定)。
        SysFuncId::BitsToReal => {
            let bits = a0.and_then(|a| with_int(a, low_u64)).unwrap_or(0);
            write_f64(&mut dst, f64::from_bits(bits));
        }
        // §20.8.1。X/Z を含めば結果は X [V-10]。
        SysFuncId::Clog2 => {
            let r = a0.and_then(|a| {
                with_int(a, |x| match x.b {
                    Some(b) => clog2(svsim_logic::LogicRef::new(x.width, x.a, b)),
                    None => Some(clog2_2(svsim_logic::BitRef::new(x.width, x.a))),
                })
            });
            match r.flatten() {
                Some(v) => write_i128(&mut dst, i128::from(v)),
                None => write_x(&mut dst),
            }
        }
        // §20.15.1: seed なしは内部の seed。
        SysFuncId::Random => {
            if !args.is_empty() {
                return Err(needs_output_err(id.name()));
            }
            let mut s = cx.sched.sys.random_seed;
            let r = random::random(&mut s);
            cx.sched_mut().sys.random_seed = s;
            write_i128(&mut dst, i128::from(r));
        }
        // §21.6。
        SysFuncId::TestPlusargs => {
            let name = a0.and_then(arg_string).unwrap_or_default();
            let hit = plusargs::test_plusargs(cx.plusargs, &name);
            write_i128(&mut dst, i128::from(hit));
        }
        SysFuncId::ValuePlusargs => return Err(needs_output_err(id.name())),
        _ => return Err(unimplemented_err(id.name())),
    }
    Ok(())
}

/// 下位 64 ビット (X/Z のビットは 0)。
fn low_u64(x: IntRef<'_>) -> u64 {
    let mut v = x.a.first().copied().unwrap_or(0);
    if let Some(b) = x.b {
        v &= !b.first().copied().unwrap_or(0);
    }
    v
}

// ---------------------------------------------------------------------------------------------
// 出力先を持つもの (提案中の追加の入口。M1-T16)
// ---------------------------------------------------------------------------------------------

/// 出力先の変数を持つシステムタスク (`$swrite`/`$swriteb`/`$swriteo`/`$swriteh`/`$sformat`、§21.3.3)。
///
/// **提案中の API** (マネージャの判断待ち)。`args` は呼び出しの引数の順 (`args[0]` は出力先。値は使わない)。
/// 書式化した文字列を `out` (出力先の型の作業領域) に §21.3.3 の規則で書く (最後の文字を LSB にして
/// 右詰め、広ければ左を 0、狭ければ先頭を切り詰める)。backend はその後で `out` を出力先に書き戻す。
///
/// - `fmt` が `Some` なら事前に解析した書式。`None` なら実行時に解析する: `$sformat` は第 2 引数
///   (文字列リテラルか、文字列を入れた変数) だけを書式とし (§21.3.3)、残りの文字列リテラルは値として扱う。
///   `$swrite` は文字列リテラルの引数を書式とする。
/// - 実行時の書式の誤りは警告 (`RT0106`) を出し、`out` を変えずに続ける。
///
/// それ以外の `id` は [`sys_task`] と同じ (`out` は使わない)。
#[allow(clippy::too_many_arguments)]
pub fn sys_task_with_output(
    cx: &mut RtCtx<'_>,
    id: SysTaskId,
    inst: InstId,
    scope: MirScopeId,
    loc: InstLoc,
    fmt: Option<FmtId>,
    args: &[SysArgValue<'_>],
    out: ValueMut<'_>,
) -> SysOutcome {
    let mut out = out;
    let is_sformat = id == SysTaskId::SFormat;
    if !matches!(
        id,
        SysTaskId::SWrite
            | SysTaskId::SWriteB
            | SysTaskId::SWriteO
            | SysTaskId::SWriteH
            | SysTaskId::SFormat
    ) {
        return sys_task(cx, id, inst, scope, loc, fmt, args);
    }
    let design = cx.design;
    let mut text = Vec::new();
    let r = match fmt {
        Some(_) => render(cx, id, inst, scope, fmt, args, &mut text),
        None => {
            // 実行時に書式を解析する (§21.3.3)。
            let fa = args.get(1..).unwrap_or(&[]);
            let owned: Vec<Option<Vec<u8>>> = fa
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    let as_format = if is_sformat {
                        i == 0
                    } else {
                        matches!(a, SysArgValue::Str(_))
                    };
                    if as_format { arg_string(a) } else { None }
                })
                .collect();
            let fargs: Vec<FmtArg<'_>> = fa
                .iter()
                .zip(&owned)
                .map(|(a, o)| match (o, a) {
                    (Some(b), _) => FmtArg::RuntimeFormat(b),
                    (None, SysArgValue::Empty) => FmtArg::Empty,
                    _ => FmtArg::Value,
                })
                .collect();
            let radix = id
                .info()
                .default_radix
                .unwrap_or(svsim_logic::fmt::FmtRadix::Dec);
            match FormatSpec::from_args(&fargs, radix) {
                Ok(spec) => {
                    let tf = cx.sched.sys.timeformat(design);
                    let env = FmtEnv {
                        design,
                        inst,
                        scope,
                        timeformat: &tf,
                        names: None,
                    };
                    format_spec(&env, &spec, fa, &mut text)
                }
                Err(e) => {
                    diag(
                        cx,
                        codes::RT0106,
                        Severity::Warning,
                        format!("{}: format error: {e}; output not written", id.name()),
                    );
                    return SysOutcome::Continue;
                }
            }
        }
    };
    if let Err(e) = r {
        return SysOutcome::Error(e);
    }
    write_string(&mut out, &text);
    SysOutcome::Continue
}

/// 出力先の引数を持つシステム関数 (`$random(seed)`、`$value$plusargs`)。
///
/// **提案中の API** (マネージャの判断待ち)。`args` は呼び出しの引数の順で、出力先の引数には今の値を
/// 入れる (`$random` の seed は inout なので値を使う)。`out` は出力先の引数 (`$random` は第 1 引数、
/// `$value$plusargs` は第 2 引数) の型の作業領域。戻り値が `true` なら backend は `out` を出力先に
/// 書き戻す (`false` なら出力先を変えない: `$value$plusargs` で見つからなかった場合等。§21.6)。
///
/// それ以外 (seed の無い `$random` を含む) は [`sys_func`] と同じで `false` を返す。
pub fn sys_func_with_output(
    cx: &mut RtCtx<'_>,
    id: SysFuncId,
    inst: InstId,
    args: &[SysArgValue<'_>],
    dst: ValueMut<'_>,
    out: ValueMut<'_>,
) -> Result<bool, RuntimeError> {
    let (mut dst, mut out) = (dst, out);
    match id {
        // §20.15.1: seed は inout。下位 32 ビットを seed として使い、更新した seed を書き戻す。
        SysFuncId::Random if !args.is_empty() => {
            let mut s = with_int(&args[0], low_u64).unwrap_or(0) as u32 as i32;
            let r = random::random(&mut s);
            write_i128(&mut dst, i128::from(r));
            write_i128(&mut out, i128::from(s));
            Ok(true)
        }
        // §21.6: 見つからなければ 0 を返し、変数を変えない。
        SysFuncId::ValuePlusargs => {
            let f = args.first().and_then(arg_string).unwrap_or_default();
            let (prefix, conv) = match plusargs::parse_plus_format(&f) {
                Some((p, c)) => (p.to_vec(), Some(c)),
                None => (f.clone(), None),
            };
            match plusargs::find_plusarg(cx.plusargs, &prefix) {
                None => {
                    write_i128(&mut dst, 0);
                    Ok(false)
                }
                Some(rest) => {
                    write_i128(&mut dst, 1);
                    match conv {
                        Some(c) => {
                            plusargs::convert_plus_value(&mut out, rest, c);
                            Ok(true)
                        }
                        None => Ok(false),
                    }
                }
            }
        }
        _ => sys_func(cx, id, inst, args, dst).map(|()| false),
    }
}

// ---------------------------------------------------------------------------------------------
// $strobe / $monitor (§21.2.2, §21.2.3)
// ---------------------------------------------------------------------------------------------

/// `$strobe`: 合成関数 `f` を今のスロットの Postponed に予約する (§21.2.2。予約順に実行する)。
pub fn strobe(cx: &mut RtCtx<'_>, f: FuncId, inst: InstId) {
    cx.sched_mut().postponed.push((f, inst));
}

/// `$monitor`: 有効な `$monitor` を置き換える (§21.2.3)。最初の表示は呼んだ時刻のスロットの Postponed。
pub fn monitor(cx: &mut RtCtx<'_>, f: FuncId, inst: InstId) {
    cx.sched_mut().monitor = Some(MonitorState::new(f, inst));
}

/// Postponed 領域の手順 (§4.4.2.9、plan.md §6.2)。`cx` は Postponed モード。
///
/// 1. このスロットで予約された `$strobe` を予約順に: フレームを確保し `run_func` で引数を評価し、
///    書式化して出力し、フレームを返す (§21.2.2)。
/// 2. `$monitor` が有効なら同様に評価し、`SysArgSlot.compare` が真の引数の値が前回の表示から
///    変わっていれば (または最初・`$monitoron` の直後なら) 表示する (§21.2.3、N-20)。
///    比較は表示の前に行う ([要VCS確認 V-28]、M1-T13 の決定)。
///
/// `run_func` が `$finish`/`$stop` を返したら、残りの手順を行わずにそれを返す (N-7、V-22)。
pub fn run_postponed<B: Backend + ?Sized>(
    backend: &mut B,
    cx: &mut RtCtx<'_>,
) -> Result<FuncOutcome, RuntimeError> {
    debug_assert_eq!(cx.mode(), CtxMode::Postponed);
    let mut list = std::mem::take(&mut cx.sched_mut().postponed);
    let mut result = Ok(FuncOutcome::Done);
    for &(f, inst) in &list {
        match eval_and_emit(backend, cx, f, inst, None) {
            Ok(FuncOutcome::Done) => {}
            other => {
                result = other;
                break;
            }
        }
    }
    list.clear();
    cx.sched_mut().postponed = list;
    if result != Ok(FuncOutcome::Done) {
        return result;
    }
    let Some(m) = cx.sched_mut().monitor.take() else {
        return Ok(FuncOutcome::Done);
    };
    if !m.enabled {
        cx.sched_mut().monitor = Some(m);
        return Ok(FuncOutcome::Done);
    }
    let (f, inst) = (m.func, m.inst);
    let mut m = m;
    let r = eval_and_emit(backend, cx, f, inst, Some(&mut m));
    // run_func の中で $monitor が置き換えられることは無い (合成関数から `Inst::Monitor` は呼べない)。
    if cx.sched_mut().monitor.is_none() {
        cx.sched_mut().monitor = Some(m);
    }
    r
}

/// 合成関数 `f` を評価して表示する。`monitor` が `Some` なら比較して、変わっていれば表示する。
fn eval_and_emit<B: Backend + ?Sized>(
    backend: &mut B,
    cx: &mut RtCtx<'_>,
    f: FuncId,
    inst: InstId,
    monitor: Option<&mut MonitorState>,
) -> Result<FuncOutcome, RuntimeError> {
    let design = cx.design;
    let func = &design.funcs[f];
    let FuncKind::SysArgs { sys, fmt, args } = &func.kind else {
        return Err(RuntimeError::Other {
            code: crate::codes::RT0009,
            message: format!(
                "function #{} is not a $strobe/$monitor argument function",
                f.as_u32()
            ),
        });
    };
    let frame = cx.alloc_frame(&func.body.frame, FrameRef::NONE)?;
    cx.frames_mut().init_autos(frame, &func.body.autos);
    let outcome = match backend.run_func(f, inst, frame, cx) {
        Ok(o) => o,
        Err(e) => {
            cx.release_frame(frame);
            return Err(e);
        }
    };
    if outcome != FuncOutcome::Done {
        cx.release_frame(frame);
        return Ok(outcome);
    }
    // 引数の値をフレームからコピーする (RtCtx を借りたまま表示するため)。
    let mut vals: Vec<u64> = Vec::new();
    let mut cmp: Vec<u64> = Vec::new();
    let mut spans: Vec<(VType, usize, usize)> = Vec::with_capacity(args.len());
    for a in args {
        let n = a.ty.storage_words();
        let off = func.body.temps[a.temp].off;
        let w = cx.frames().words(frame, off, n);
        spans.push((a.ty, vals.len(), w.len()));
        vals.extend_from_slice(w);
        if a.compare {
            cmp.extend_from_slice(w);
        }
    }
    cx.release_frame(frame);
    if let Some(m) = monitor {
        let show = !m.has_prev || m.force || m.prev != cmp;
        m.has_prev = true;
        m.force = false;
        m.prev = cmp;
        if !show {
            return Ok(FuncOutcome::Done);
        }
    }
    let argv: Vec<SysArgValue<'_>> = spans
        .iter()
        .map(|&(ty, s, n)| {
            SysArgValue::Value(ValueRef {
                ty,
                words: &vals[s..s + n],
            })
        })
        .collect();
    display(cx, *sys, inst, func.scope, *fmt, &argv)?;
    Ok(FuncOutcome::Done)
}
