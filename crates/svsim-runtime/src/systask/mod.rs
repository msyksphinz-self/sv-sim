//! システムタスク・関数の実行 (IEEE 1800-2023 §20, §21。plan.md §6.4)。
//!
//! **委譲先のシグネチャは M1-T13 が確定させたもの** (N-9)。[`crate::RtCtx::sys_task`]・
//! [`crate::RtCtx::sys_func`]・[`crate::RtCtx::strobe`]・[`crate::RtCtx::monitor`] と Postponed の手順
//! ([`run_postponed`]) はこのモジュールの関数を呼ぶ。中身は M1-T16 が書く。
//!
//! 現在の中身は M1-T13 の仮実装:
//! - [`run_postponed`]: §21.2.2 / §21.2.3 の手順の骨組み (フレームの確保、`run_func`、`$monitor` の比較
//!   (`SysArgSlot.compare`、N-20)、[`FuncOutcome`] の伝達、フレームの解放) は実装済み。書式化は仮。
//! - [`sys_task`]: `$finish`/`$stop`/`$monitoron`/`$monitoroff` と、表示系の**仮の**書式化
//!   ([`placeholder_format`]。T16 が `FormatSpec` に従う書式化に置き換える)。
//! - [`sys_func`]: すべて `UN5001` (T16 が実装する)。

use svsim_mir::{
    FmtId, FuncId, FuncKind, InstId, InstLoc, MirScopeId, SysFuncId, SysTaskId, TaskExec, VType,
};

use crate::codes;
use crate::ctx::{
    Backend, CtxMode, FuncOutcome, RtCtx, RuntimeError, SysArgValue, SysOutcome, ValueMut, ValueRef,
};
use crate::frame::FrameRef;
use crate::sched::MonitorState;

/// システムタスクの状態 (`$timeformat` の設定等)。[`crate::sched::SchedState`] の中に置き、
/// スナップショットに含まれる。添字とワード列・小さな値だけで書くこと (中身は M1-T16)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct SysState {}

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
    let _ = (inst, scope, loc, fmt);
    match id {
        SysTaskId::Finish => SysOutcome::Finish {
            verbosity: first_small_int(args).map_or(1, |v| v.min(255) as u8),
        },
        SysTaskId::Stop => SysOutcome::Stop,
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
        _ => {
            let info = id.info();
            if info.default_radix.is_some() && info.exec == TaskExec::Immediate {
                let mut line = Vec::new();
                placeholder_format(args, &mut line);
                if info.newline {
                    line.push(b'\n');
                }
                cx.out().write_stdout(&line);
                SysOutcome::Continue
            } else {
                SysOutcome::Error(unimplemented_err(id.name()))
            }
        }
    }
}

/// システム関数 (`Inst::SysFunc`) を実行し、結果を `dst` に書く。
pub fn sys_func(
    cx: &mut RtCtx<'_>,
    id: SysFuncId,
    inst: InstId,
    args: &[SysArgValue<'_>],
    dst: ValueMut<'_>,
) -> Result<(), RuntimeError> {
    let _ = (cx, inst, args, dst);
    Err(unimplemented_err(id.name()))
}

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
            code: codes::RT0009,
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
    emit_postponed(cx, *sys, inst, func.scope, *fmt, &argv)
}

/// `$strobe`/`$monitor` の 1 回分の表示 (T16 が書式化を実装する。今は仮の書式)。
fn emit_postponed(
    cx: &mut RtCtx<'_>,
    sys: SysTaskId,
    inst: InstId,
    scope: MirScopeId,
    fmt: Option<FmtId>,
    args: &[SysArgValue<'_>],
) -> Result<FuncOutcome, RuntimeError> {
    let _ = (inst, scope, fmt);
    let mut line = Vec::new();
    placeholder_format(args, &mut line);
    if sys.info().newline {
        line.push(b'\n');
    }
    cx.out().write_stdout(&line);
    Ok(FuncOutcome::Done)
}

/// 仮の書式化 (M1-T13)。幅 ≤ 64 で X/Z の無い整数は 10 進、それ以外の整数は `x`、実数は Rust の
/// 表示、文字列はそのまま、空の引数は何も出さない。引数の間は空白 1 個。**T16 が置き換える。**
pub fn placeholder_format(args: &[SysArgValue<'_>], out: &mut Vec<u8>) {
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            out.push(b' ');
        }
        match a {
            SysArgValue::Value(v) => match small_int(v) {
                Some(x) => out.extend_from_slice(x.to_string().as_bytes()),
                None => match v.real() {
                    Some(r) => out.extend_from_slice(r.to_string().as_bytes()),
                    None => out.push(b'x'),
                },
            },
            SysArgValue::Str(s) => out.extend_from_slice(s),
            SysArgValue::Scope(s) => {
                out.extend_from_slice(format!("<scope{}>", s.as_u32()).as_bytes())
            }
            SysArgValue::Empty => {}
        }
    }
}

/// 幅 ≤ 64 で X/Z の無い整数の値。
fn small_int(v: &ValueRef<'_>) -> Option<u64> {
    match v.ty {
        VType::Int {
            width, four_state, ..
        } if width <= 64 => {
            if width == 0 {
                return Some(0);
            }
            if four_state && v.words[1] != 0 {
                return None;
            }
            Some(v.words[0])
        }
        _ => None,
    }
}

fn first_small_int(args: &[SysArgValue<'_>]) -> Option<u64> {
    match args.first() {
        Some(SysArgValue::Value(v)) => small_int(v),
        _ => None,
    }
}

fn unimplemented_err(name: &str) -> RuntimeError {
    RuntimeError::Other {
        code: codes::UN5001,
        message: format!("system task/function {name} is not implemented in the runtime yet"),
    }
}
