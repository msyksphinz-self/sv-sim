//! システムタスク・関数の実行 (IEEE 1800-2023 §20, §21。plan.md §6.4、M1-T16)。
//!
//! **委譲先のシグネチャは M1-T13 が確定させたもの** (N-9)。[`crate::RtCtx::sys_task`]・
//! [`crate::RtCtx::sys_func`]・[`crate::RtCtx::strobe`]・[`crate::RtCtx::monitor`] と Postponed の手順
//! ([`run_postponed`]) はこのモジュールの関数を呼ぶ。
//!
//! | 分類 | 対象 | 条 | 場所 |
//! |---|---|---|---|
//! | 表示 | `$display`/`$write` (と b/o/h 版) | §21.2.1 | [`sys_task`]、[`format`](mod@format) |
//! | Postponed の表示 | `$strobe`/`$monitor` (と b/o/h 版)、`$monitoron`/`$monitoroff` | §21.2.2, §21.2.3 | [`run_postponed`] |
//! | 文字列への書式化 | `$swrite` (と b/o/h 版)、`$sformat` | §21.3.3 | [`sys_task`] (出力先は書き戻しの引数) |
//! | 制御 | `$finish`/`$stop` | §20.2 | [`sys_task`] |
//! | 時間 | `$time`/`$stime`/`$realtime`、`$timeformat`/`$printtimescale` | §20.3, §20.4 | [`sys_func`]、[`time`] |
//! | 変換・数学 | `$signed`/`$unsigned`/`$rtoi`/`$itor`/`$realtobits`/`$bitstoreal`/`$clog2` | §11.7, §20.5, §20.8.1 | [`sys_func`] |
//! | 乱数 | `$random` | §20.15.1, Annex N | [`sys_func`] (seed は書き戻しの引数)、[`random`] |
//! | メモリ | `$readmemh`/`$readmemb` | §21.4 | [`readmem::readmem`] (メモリの引数) |
//! | 引数 | `$test$plusargs`/`$value$plusargs` | §21.6 | [`sys_func`]、[`plusargs`] |
//! | VCD | `$dumpfile` 等 | §21.7 | `vcd_task` → [`crate::vcd::VcdState`] (M1-T17) |
//! | VCS/Verdi 固有 | `$fsdbDumpvars` 等 | — | no-op + 初回だけ注記 (PLAN §10.4) |
//!
//! # 書き戻しの引数とメモリの引数 (M1-T23)
//! 出力先 (`$swrite` の第 1 引数、`$random(seed)` の seed、`$value$plusargs` の第 2 引数) は
//! [`SysArgValue::Out`] で `outs` ([`SysOut`]) を指す。ここでは `outs[k].value` に書いて `written` を真にし、
//! backend が書き戻す。`$readmem` のメモリは [`SysArgValue::Mem`] で、ここで [`RtCtx::store`] で書く。
//!
//! # 名前とソースの位置 (M1-T23)
//! `%m` (§21.2.1.6) と `$printtimescale` の名前は [`RtCtx::names`]、`$finish`/`$stop` の位置は
//! [`RtCtx::sources`] を使う (`Simulation::set_interner`/`set_source_map`)。無ければ仮の表示
//! (`sym#<番号>`、`file#<番号>@<バイト位置>`)。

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
use svsim_logic::strength::{DriveStrength, SVal};
use svsim_logic::{BitMut, Logic, LogicMut, ops::math::clog2, ops::math::clog2_2};
use svsim_mir::fmt::{FmtArg, FormatSpec};
use svsim_mir::{
    BitSel, Body, FmtId, FuncId, FuncKind, InstId, InstLoc, MirDesign, MirScopeId, Operand,
    SYS_TASKS, SigPlace, SignalId, Support, SysArgSlot, SysFuncId, SysTaskId, TaskExec, VType,
};

use crate::ctx::{
    Backend, CtxMode, FuncOutcome, RtCtx, RuntimeError, SysArgValue, SysOut, SysOutcome, ValueMut,
    ValueRef,
};
use crate::frame::FrameRef;
use crate::output::RtDiag;
use crate::sched::MonitorState;
use crate::vcd::DumpTarget;
use format::{FmtEnv, format_spec, module_unit, scope_path};
use time::TimeFormat;
use value::{
    IntRef, arg_f64, arg_i128, arg_string, copy_int, with_int, write_f64, write_i128, write_string,
    write_x,
};

/// システムタスクの診断コード (`RT01xx`。M1-T16)。定義は [`crate::codes`] (全コードの表 `ALL` に並ぶ)。
pub mod codes {
    use svsim_common::diag::DiagCode;

    pub use crate::codes::{RT0101, RT0102, RT0103, RT0104, RT0105, RT0106};

    /// このモジュールの全診断コード (`crate::codes::ALL` の部分集合)。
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

// `noop_noted` のビットはタスクの番号で引く (タスクの数は 128 以下)。
const _: () = assert!(SYS_TASKS.len() <= 128);

impl SysState {
    /// 今の `$timeformat` の設定 (呼ばれていなければ既定。§20.4.2)。
    pub fn timeformat(&self, design: &MirDesign) -> TimeFormat {
        self.timeformat
            .clone()
            .unwrap_or_else(|| TimeFormat::default_for(design.time_precision))
    }

    /// `$timeformat` で設定した値 (呼ばれていなければ `None`。複製しない)。
    pub fn timeformat_set(&self) -> Option<&TimeFormat> {
        self.timeformat.as_ref()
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

fn bad_arg_err(name: &str, what: &str) -> RuntimeError {
    RuntimeError::Other {
        code: crate::codes::RT0009,
        message: format!("{name}: {what}"),
    }
}

/// 位置 `i` の書き戻しの引数の `outs` の番号。
fn out_index(args: &[SysArgValue<'_>], i: usize, n_outs: usize) -> Option<usize> {
    match args.get(i) {
        Some(SysArgValue::Out(k)) if *k < n_outs => Some(*k),
        _ => None,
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

/// 呼び出しの環境で書式化して `out` に足す (§21.2.1)。`fmt` が `None` なら `$sformat` の実行時の書式
/// (第 2 引数) を解析する (§21.3.3)。それ以外の `None` は MIR の誤り (検証器が拒否する)。
///
/// 書式の誤り (実行時の書式) は `Ok(false)` (`RT0106` の警告を出す。`out` は途中まで書かれうる)。
#[allow(clippy::too_many_arguments)]
fn render(
    cx: &mut RtCtx<'_>,
    sys: SysTaskId,
    inst: InstId,
    scope: MirScopeId,
    fmt: Option<FmtId>,
    args: &[SysArgValue<'_>],
    out: &mut Vec<u8>,
) -> Result<bool, RuntimeError> {
    let design = cx.design;
    let names = cx.names;
    let info = sys.info();
    let start = info.args.format_start().unwrap_or(0);
    let fa = args.get(start..).unwrap_or(&[]);
    let parsed;
    let spec: &FormatSpec = match fmt {
        Some(f) => match design.formats.get(f) {
            Some(spec) => spec,
            None => {
                return Err(RuntimeError::Other {
                    code: crate::codes::RT0009,
                    message: format!("format #{} is out of range", f.as_u32()),
                });
            }
        },
        None if sys == SysTaskId::SFormat => {
            // §21.3.3: 第 2 引数 (文字列を入れた変数) だけを書式とし、残りは値として扱う。
            let fbytes = fa.first().and_then(arg_string);
            let fargs: Vec<FmtArg<'_>> = fa
                .iter()
                .enumerate()
                .map(|(i, a)| match (i, &fbytes, a) {
                    (0, Some(b), _) => FmtArg::RuntimeFormat(b),
                    (_, _, SysArgValue::Empty) => FmtArg::Empty,
                    _ => FmtArg::Value,
                })
                .collect();
            let radix = info
                .default_radix
                .unwrap_or(svsim_logic::fmt::FmtRadix::Dec);
            match FormatSpec::from_args(&fargs, radix) {
                // §21.2.1.5: 引数の強度は書式が分かっているときだけ渡される (`StrengthOf`)。ネットの強度を
                // 黙って strong と表示しないように、実行時の書式の `%v` は未対応のままにする。
                Ok(sp) if has_strength(&sp) => {
                    return Err(RuntimeError::Other {
                        code: crate::codes::UN5001,
                        message: format!(
                            "{}: format specification '%v' in a format that is not a string \
                             literal is not supported yet",
                            sys.name()
                        ),
                    });
                }
                Ok(sp) => {
                    parsed = sp;
                    &parsed
                }
                Err(e) => {
                    diag(
                        cx,
                        codes::RT0106,
                        Severity::Warning,
                        format!("{}: format error: {e}; output not written", sys.name()),
                    );
                    return Ok(false);
                }
            }
        }
        None => {
            return Err(bad_arg_err(
                sys.name(),
                "no FormatSpec (MIR must attach one to formatted tasks)",
            ));
        }
    };
    let default_tf;
    let tf = match cx.sched.sys.timeformat_set() {
        Some(t) => t,
        None => {
            default_tf = TimeFormat::default_for(design.time_precision);
            &default_tf
        }
    };
    let env = FmtEnv {
        design,
        inst,
        scope,
        timeformat: tf,
        names,
    };
    let cx = &*cx;
    let strength = |sig, elem, bit| read_strength(cx, sig, elem, bit);
    format_spec(&env, &strength, spec, fa, out)?;
    Ok(true)
}

/// 書式に `%v` があるか。
fn has_strength(spec: &FormatSpec) -> bool {
    spec.items.iter().any(|it| {
        matches!(it, svsim_mir::fmt::FmtItem::Conv { spec, .. }
            if spec.conv == svsim_mir::fmt::FmtConv::Strength)
    })
}

/// `%v` の 1 ビット。範囲外の要素・ビットは無効な読み (4 値は x、2 値は 0。§7.4.6、§11.5.1)。
fn read_strength(cx: &RtCtx<'_>, sig: SignalId, elem: Option<u64>, bit: i64) -> SVal {
    let info = &cx.design.signals[sig];
    let n = info.storage.array.as_ref().and_then(|a| a.elem_count());
    let elem_ok = elem.is_none_or(|e| n.is_some_and(|n| e < n));
    match u32::try_from(bit) {
        Ok(b) if elem_ok && b < info.ty.width().unwrap_or(0) => cx.strength_of(sig, elem, b),
        _ if info.ty.is_four_state() => SVal::STX,
        _ => SVal::from_logic(Logic::L0, DriveStrength::STRONG),
    }
}

/// `%v` の引数の場所 `place` (本体 `body` の `StrengthOf`。選択は定数だけ) を、インスタンス `inst` で
/// 解決する (M2 plan §3.7、§7)。強度は書式化のときに読む。
///
/// ポートが配列の要素につながっているとき、要素は `SlotEntry.off` の位置から求める。
pub fn strength_arg(
    design: &MirDesign,
    inst: InstId,
    body: &Body,
    place: &SigPlace,
) -> SysArgValue<'static> {
    let slot = design.slot(inst, place.slot);
    let info = &design.signals[slot.sig];
    let elem = info.storage.array.as_ref().map(|arr| {
        let base = u64::from(slot.off.0 - info.storage.off.0) / u64::from(arr.elem_words.max(1));
        let Some(ops) = place.sel.elem.map(|r| r.get(&body.args).unwrap_or(&[])) else {
            return base;
        };
        let index = |op: &Operand| match op {
            Operand::Const(c) => {
                let (ty, words) = (design.consts.ty(*c), design.consts.words(*c));
                let v = arg_i128(&SysArgValue::Value(ValueRef { ty, words }))?;
                i64::try_from(v).ok()
            }
            _ => None, // 検証器は定数だけを許す
        };
        let idx: Option<Vec<i64>> = ops.iter().map(index).collect();
        idx.and_then(|i| arr.linear_index(&i))
            .and_then(|i| base.checked_add(i))
            .unwrap_or(u64::MAX)
    });
    let (bit_lo, width) = match place.sel.bits {
        BitSel::Const { lo, width } => (lo, width),
        // 検証器は `Dyn` を許さない。
        BitSel::All | BitSel::Dyn { .. } => (0, info.ty.width().unwrap_or(0)),
    };
    SysArgValue::Strength {
        sig: slot.sig,
        elem,
        bit_lo,
        width,
    }
}

/// `%v` の引数の 4 値の値を `out` に足す (1 ビット 2 ビットで詰める。`$monitor` の比較用)。
fn strength_logic(cx: &RtCtx<'_>, arg: &SysArgValue<'_>, out: &mut Vec<u64>) {
    let SysArgValue::Strength {
        sig,
        elem,
        bit_lo,
        width,
    } = *arg
    else {
        return;
    };
    for i in 0..width {
        if i % 32 == 0 {
            out.push(0);
        }
        let v = read_strength(cx, sig, elem, bit_lo.saturating_add(i64::from(i))).to_logic();
        if let Some(w) = out.last_mut() {
            *w |= (v as u64) << (2 * (i % 32));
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
    if !render(cx, sys, inst, scope, fmt, args, &mut line)? {
        return Ok(());
    }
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

/// VCD のタスク (§21.7)。中身は `vcd.rs` (M1-T17)。ここでは引数を解釈して呼び、警告を出す:
/// 引数の誤りは `RT0106`、使い方の誤り (ヘッダの後の `$dumpfile` 等) は `RT0108`、まだ報告していない
/// VCD の入出力の誤りは `RT0107`。
fn vcd_task(cx: &mut RtCtx<'_>, id: SysTaskId, args: &[SysArgValue<'_>]) -> SysOutcome {
    use crate::codes::{RT0106, RT0107, RT0108};
    let mut warns: Vec<(svsim_common::diag::DiagCode, String)> = Vec::new();
    match id {
        // §21.7.1.1
        SysTaskId::DumpFile => match args.first().and_then(arg_string) {
            Some(name) => {
                let name = String::from_utf8_lossy(&name).into_owned();
                warns.extend(cx.vcd.dumpfile(&name).map(|w| (RT0108, w)));
            }
            None => warns.push((
                RT0106,
                "$dumpfile: the file name is not a string; ignored".into(),
            )),
        },
        // §21.7.1.2
        SysTaskId::DumpVars => {
            let mut levels = 0u32;
            if let Some(a) = args.first() {
                match arg_i128(a) {
                    Some(v) if v >= 0 => levels = v.min(i128::from(u32::MAX)) as u32,
                    _ => warns.push((
                        RT0106,
                        "$dumpvars: levels must be a non-negative integer; 0 is used".into(),
                    )),
                }
            }
            // スコープ・信号の引数は backend がインスタンスを解決して渡す (M1-T24)。
            let mut targets = Vec::new();
            for a in args.iter().skip(1) {
                match *a {
                    SysArgValue::Scope { inst, scope } => {
                        targets.push(DumpTarget::Scope { inst, scope })
                    }
                    SysArgValue::Sig { inst, sig } => {
                        targets.push(DumpTarget::Signal { inst, sig })
                    }
                    _ => warns.push((
                        RT0106,
                        "$dumpvars: an argument is neither a scope nor a signal; ignored".into(),
                    )),
                }
            }
            let design = cx.design;
            let names = cx.names;
            if args.len() > 1 && targets.is_empty() {
                // 引数が全部無視されたら何も選ばない。
            } else {
                let w = cx.vcd.dumpvars(design, names, levels, &targets);
                warns.extend(w);
            }
        }
        // §21.7.1.3
        SysTaskId::DumpOff => cx.vcd.dumpoff(),
        SysTaskId::DumpOn => cx.vcd.dumpon(),
        // §21.7.1.4
        SysTaskId::DumpAll => cx.vcd.dumpall(),
        // §21.7.1.5
        SysTaskId::DumpLimit => match args.first().and_then(arg_i128) {
            Some(n) if n >= 0 => cx.vcd.dumplimit(n.min(i128::from(u64::MAX)) as u64),
            _ => warns.push((
                RT0106,
                "$dumplimit: the size must be a non-negative integer; ignored".into(),
            )),
        },
        // §21.7.1.6
        SysTaskId::DumpFlush => cx.vcd.dumpflush(),
        _ => {}
    }
    if let Some(e) = cx.vcd.take_unreported_error() {
        warns.push((RT0107, e));
    }
    for (code, w) in warns {
        diag(cx, code, Severity::Warning, w);
    }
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
/// 名前: 引数が無ければ `%m` と同じ階層名 (呼んだスコープ)、引数 (スコープ) があればそのスコープの
/// 階層名 (`top.u1`。M1-T24 でスコープの引数がインスタンスを持つようになった)。[要VCS確認]
/// 時間の単位はそのインスタンスのモジュールのもの。
fn printtimescale(
    cx: &mut RtCtx<'_>,
    inst: InstId,
    scope: MirScopeId,
    args: &[SysArgValue<'_>],
) -> SysOutcome {
    let design = cx.design;
    let (inst, scope) = match args.first() {
        Some(&SysArgValue::Scope { inst, scope }) => (inst, scope),
        _ => (inst, scope),
    };
    let name = scope_path(design, inst, scope, cx.names);
    let spec = design.insts.get(inst).map(|i| i.spec);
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
/// `scope` は呼び出し箇所のスコープ (`%m`)、`loc` は呼び出し箇所の命令の位置 (`$finish` の表示用)、
/// `fmt` は事前に解析した書式 (`MirDesign.formats`)、`args` は呼び出しの引数の順 (書式文字列の引数を含む)、
/// `outs` は書き戻しの引数 (`$swrite`/`$sformat` の出力先)。
#[allow(clippy::too_many_arguments)]
pub fn sys_task(
    cx: &mut RtCtx<'_>,
    id: SysTaskId,
    inst: InstId,
    scope: MirScopeId,
    loc: InstLoc,
    fmt: Option<FmtId>,
    args: &[SysArgValue<'_>],
    outs: &mut [SysOut<'_>],
) -> SysOutcome {
    let info = id.info();
    match info.support {
        Support::Exec => {}
        Support::NoOp => {
            // VCS/Verdi 固有のタスク: 無害な no-op。初回だけ注記を出す (PLAN §10.4)。
            let bit = 1u128 << (id as u16 as u32);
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
                    loc_string(design, loc, cx.sources)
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
        | SysTaskId::SFormat => match swrite(cx, id, inst, scope, fmt, args, outs) {
            Ok(()) => SysOutcome::Continue,
            Err(e) => SysOutcome::Error(e),
        },
        SysTaskId::ReadMemH | SysTaskId::ReadMemB => readmem::readmem(cx, id, args),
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
/// `$random(seed)` の seed と `$value$plusargs` の変数は書き戻しの引数 (`outs`)。
pub fn sys_func(
    cx: &mut RtCtx<'_>,
    id: SysFuncId,
    inst: InstId,
    args: &[SysArgValue<'_>],
    outs: &mut [SysOut<'_>],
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
        SysFuncId::Random if args.is_empty() => {
            let mut s = cx.sched.sys.random_seed;
            let r = random::random(&mut s);
            cx.sched_mut().sys.random_seed = s;
            write_i128(&mut dst, i128::from(r));
        }
        // §20.15.1: seed は inout。今の値の下位 32 ビットを seed として使い、更新した seed を書き戻す。
        SysFuncId::Random => {
            let Some(k) = out_index(args, 0, outs.len()) else {
                return Err(bad_arg_err(id.name(), "seed must be a writable argument"));
            };
            let o = &mut outs[k];
            let cur = SysArgValue::Value(o.value.as_ref());
            let mut s = with_int(&cur, low_u64).unwrap_or(0) as u32 as i32;
            let r = random::random(&mut s);
            write_i128(&mut dst, i128::from(r));
            write_i128(&mut o.value, i128::from(s));
            o.written = true;
        }
        // §21.6。
        SysFuncId::TestPlusargs => {
            let name = a0.and_then(arg_string).unwrap_or_default();
            let hit = plusargs::test_plusargs(cx.plusargs, &name);
            write_i128(&mut dst, i128::from(hit));
        }
        // §21.6: 見つからなければ 0 を返し、変数を変えない。
        SysFuncId::ValuePlusargs => {
            let Some(k) = out_index(args, 1, outs.len()) else {
                return Err(bad_arg_err(
                    id.name(),
                    "argument 2 must be a writable variable",
                ));
            };
            let f = a0.and_then(arg_string).unwrap_or_default();
            let (prefix, conv) = match plusargs::parse_plus_format(&f) {
                Some((p, c)) => (p.to_vec(), Some(c)),
                None => (f.clone(), None),
            };
            match plusargs::find_plusarg(cx.plusargs, &prefix) {
                None => write_i128(&mut dst, 0),
                Some(rest) => {
                    write_i128(&mut dst, 1);
                    if let Some(c) = conv {
                        let o = &mut outs[k];
                        plusargs::convert_plus_value(&mut o.value, rest, c);
                        o.written = true;
                    }
                }
            }
        }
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
// $swrite / $sformat (§21.3.3)
// ---------------------------------------------------------------------------------------------

/// `$swrite`/`$swriteb`/`$swriteo`/`$swriteh`/`$sformat` (§21.3.3): 書式化した文字列を出力先 (第 1 引数。
/// 書き戻しの引数) に §21.3.3 の規則で書く (最後の文字を LSB にして右詰め、広ければ左を 0、狭ければ先頭を
/// 切り詰める)。
///
/// `fmt` が `None` なのは書式が変数の `$sformat` だけ (実行時に解析する。検証器の規則)。実行時の書式の誤りは
/// 警告 (`RT0106`) を出し、出力先を変えずに続ける。
#[allow(clippy::too_many_arguments)]
fn swrite(
    cx: &mut RtCtx<'_>,
    id: SysTaskId,
    inst: InstId,
    scope: MirScopeId,
    fmt: Option<FmtId>,
    args: &[SysArgValue<'_>],
    outs: &mut [SysOut<'_>],
) -> Result<(), RuntimeError> {
    let Some(k) = out_index(args, 0, outs.len()) else {
        return Err(bad_arg_err(
            id.name(),
            "the output argument must be a writable variable",
        ));
    };
    let mut text = Vec::new();
    if !render(cx, id, inst, scope, fmt, args, &mut text)? {
        return Ok(());
    }
    let o = &mut outs[k];
    write_string(&mut o.value, &text);
    o.written = true;
    Ok(())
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
        // §21.2.3: `%v` の引数は 4 値の値だけを比べる (強度だけの変化では表示しない。M2 Q-2、V-116)。
        if let SysArgSlot::StrengthOf { place } = a
            && monitor.is_some()
        {
            strength_logic(cx, &strength_arg(design, inst, &func.body, place), &mut cmp);
        }
        let Some((temp, ty, compare)) = a.as_val() else {
            continue;
        };
        let n = ty.storage_words();
        let off = func.body.temps[temp].off;
        let w = cx.frames().words(frame, off, n);
        spans.push((ty, vals.len(), w.len()));
        vals.extend_from_slice(w);
        if compare {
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
    // 文字列・スコープ・空の引数は合成関数の情報から (M1-T23)。
    let mut vi = spans.iter();
    let argv: Vec<SysArgValue<'_>> = args
        .iter()
        .map(|a| match *a {
            SysArgSlot::Val { .. } => {
                let &(ty, s, n) = vi.next().expect("one span per value slot");
                SysArgValue::Value(ValueRef {
                    ty,
                    words: &vals[s..s + n],
                })
            }
            SysArgSlot::Str(r) => SysArgValue::Str(r.get(&func.body.strs).unwrap_or(&[])),
            // インスタンスの参照は合成関数を実行するインスタンスから解決する (M1-T24)。
            SysArgSlot::Scope(sc) => SysArgValue::Scope {
                inst: cx.design.resolve_inst(inst, sc.inst),
                scope: sc.scope,
            },
            SysArgSlot::Empty => SysArgValue::Empty,
            SysArgSlot::StrengthOf { place } => strength_arg(design, inst, &func.body, &place),
        })
        .collect();
    display(cx, *sys, inst, func.scope, *fmt, &argv)?;
    Ok(FuncOutcome::Done)
}
