//! `Backend`/`Suspend`/`RtCtx` (plan.md §6.2、M1-T13)。
//!
//! runtime は MIR の命令の意味を知らない。命令を実行するのは [`Backend`] (interp、M5 の JIT) で、
//! backend は [`RtCtx`] を通してだけ runtime の状態 (信号、フレーム、スレッド、キュー、出力) に触る。
//!
//! # 責任の分担 (plan.md §6.2、R-4)
//! | 持ち物 | runtime | backend |
//! |---|---|---|
//! | スレッドの生成・終了、ID | `spawn`、`Done` の処理 | `Fork` で `spawn` を呼ぶ |
//! | 活性化の列 | データを持つ | `Call`/`Return` で `push_call`/`pop_call` |
//! | フレームの確保・解放・参照数 | ○ | 呼び出し・戻りで `alloc_frame`/`release_frame` |
//! | join のカウンタ | `spawn` で増やし子の `Done` で減らす | — |
//! | 待ち合わせ | `Suspend::Wait` で登録、`store` で起動 | `WaitEvent` で `Suspend::Wait` |
//! | 命令の意味、`ResolvedPlace` | — | ○ |
//!
//! # 借用の規則
//! [`RtCtx::sys_task`]・[`RtCtx::sys_func`] の引数 (`args`、`outs`、`dst`) と [`RtCtx::store`] の `src` は、
//! `RtCtx` の外 (backend の作業領域) のスライスであること。アリーナ・フレームの上の値は backend が
//! 作業領域にコピーしてから渡す (`RtCtx` を `&mut` で借りている間はアリーナを同時に借りられない)。
//! 文字列リテラル ([`SysArgValue::Str`]) は MIR (`Body::strs`) を直接指してよい ([`RtCtx::design`] は
//! `RtCtx` の借用より長く生きる参照を返す)。
//!
//! # 書き戻しの引数とメモリの引数 (M1-T23)
//! - 書き戻しの引数 (MIR の `SysArg::Out`。`$swrite`/`$sformat` の出力先、`$random(seed)` の seed、
//!   `$value$plusargs` の変数): backend は書き込み先の**今の値**を作業領域に読み、[`SysOut`] にして
//!   `outs` で渡す (引数の列のその位置は [`SysArgValue::Out`] で `outs` の番号を指す)。runtime は値を
//!   書いたら [`SysOut::written`] を真にする。backend は呼び出しの後、真のものだけを書き込み先に書き戻す
//!   (信号なら [`RtCtx::store`] と同じ意味)。
//! - メモリの引数 (MIR の `SysArg::Mem`。`$readmemh` のメモリ): backend は信号の実体
//!   ([`SysArgValue::Mem`]) を渡し、runtime が要素を [`RtCtx::store`] で書く。

use std::fmt;

use svsim_common::diag::{DiagCode, Severity};
use svsim_common::source::SourceMap;
use svsim_common::{Interner, WordArena, WordOffset};
use svsim_logic::ops::edge::{Edge, edge_l64};
use svsim_logic::strength::SVal;
use svsim_logic::{BitRef, L64, LogicRef, words_for};
use svsim_mir::{
    FmtId, FrameLayout, FuncId, InstId, InstLoc, InstRefId, LocalSigId, MirDesign, MirScopeId,
    OverrideSiteId, ProcId, SignalId, SignalKind, SlotEntry, StoreKind, SysFuncId, SysTaskId,
    VType,
};

use crate::codes;
use crate::frame::{FrameArena, FrameError, FrameRef};
use crate::net;
use crate::output::{OutputSink, RtDiag};
use crate::r#override as over;
use crate::sched::{NetWatch, SchedState, SimTime};
use crate::systask;
use crate::thread::{Activation, Thread, ThreadId};
use crate::vcd::VcdState;

// ---------------------------------------------------------------------------------------------
// Backend
// ---------------------------------------------------------------------------------------------

/// 実行の手段 (plan.md §6.2)。interp (M1) と JIT (M5) が実装する。
pub trait Backend {
    /// スレッド `th` を、最上位の活性化 (plan.md §6.3) の `resume` から次の中断点まで実行する。
    ///
    /// 呼び出し・戻り (`Call`/`Return`) は [`RtCtx::push_call`]/[`RtCtx::pop_call`] で活性化の列を
    /// 操作しながら backend の中で続ける。中断するときは [`RtCtx::set_resume`] で再開ブロックを
    /// 書いてから [`Suspend`] を返す (`WaitStatic` と `Done` は書かなくてよい)。
    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend;

    /// 中断しない関数 (M1 では `FuncKind::SysArgs` と、初期化子の `InitAction::Run` の関数) を、
    /// 確保済みのフレーム `frame` の上で最後まで実行する (B-2)。
    ///
    /// runtime は Postponed からこれを呼び、結果の一時値 (`FuncKind::SysArgs` の `args`) を書式化する。
    /// 呼び出し先の利用者関数の活性化は backend 内部のスタックで扱う (中断しないのでスナップショットに
    /// 入らない)。利用者関数の中の `$finish`/`$stop` は [`FuncOutcome`] で返す (N-7)。
    fn run_func(
        &mut self,
        f: FuncId,
        inst: InstId,
        frame: FrameRef,
        cx: &mut RtCtx<'_>,
    ) -> Result<FuncOutcome, RuntimeError>;
}

/// [`Backend::run_func`] の結果 (N-7)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FuncOutcome {
    /// 最後まで実行した。
    Done,
    /// `$finish(n)` が呼ばれた (§20.2)。
    Finish {
        /// n (表示の詳しさ)。
        verbosity: u8,
    },
    /// `$stop` が呼ばれた (§20.2)。
    Stop,
}

/// スレッドが中断した理由 (plan.md §6.2)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Suspend {
    /// 遅延 (§9.4.1)。0 なら Inactive、> 0 なら `now + ticks` のスロットの Active (R-14)。
    /// `now + ticks` が [`SimTime`] を溢れたら予約せず (起きない) `RT` 警告を 1 回出す (N-14)。
    Delay {
        /// 全体の精度の刻みの数。
        ticks: u64,
    },
    /// 動的な待ち合わせ (§9.4.2)。`SensList` はスレッドの最上位の活性化の `inst` で実体に変える。
    Wait {
        /// 感度リスト。
        sens: svsim_mir::SensId,
    },
    /// 連続代入・ポート接続: 静的な感度で起こされるまで眠る (再開は `entry`。runtime が書く)。
    WaitStatic,
    /// `Fork`: 子は [`RtCtx::spawn`] で起動済み。`join_pending` が 0 になったら Active へ。
    /// 返した時点で 0 (子が 0 個の fork) なら runtime は即座に Active の末尾へ入れる (N-6)。
    Join,
    /// `Halt`。fork の子なら親の `join_pending` を 1 減らす。runtime がスレッドとフレームを返す。
    Done,
    /// `$finish(n)` (§20.2)。
    Finish {
        /// n。
        verbosity: u8,
    },
    /// `$stop` (バッチ。plan.md §6.4)。
    Stop,
    /// 実行時エラー (終了コード 3)。
    Error(RuntimeError),
}

// ---------------------------------------------------------------------------------------------
// 値
// ---------------------------------------------------------------------------------------------

/// 値の読み出し用のビュー (N-19)。M0 のプレーン分離の配置のまま: 4 値の整数は aval/bval の 2 プレーン
/// (`2·nw` ワード)、2 値は 1 プレーン (`nw` ワード)、実数は 1 ワード (`f64` のビット列)、イベントは 1 ワード。
/// アリーナ上かフレーム上かは区別しない (呼ぶ側がスライスを渡す)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ValueRef<'a> {
    /// 型。
    pub ty: VType,
    /// ワード列 (長さ = `ty.storage_words()`)。
    pub words: &'a [u64],
}

impl<'a> ValueRef<'a> {
    /// ビューを作る。
    ///
    /// # Panics
    /// `words` の長さが `ty.storage_words()` と違うとき (debug ビルド)。
    pub fn new(ty: VType, words: &'a [u64]) -> Self {
        debug_assert_eq!(words.len(), ty.storage_words() as usize, "ValueRef::new");
        ValueRef { ty, words }
    }

    /// 4 値の整数ならビュー。
    pub fn logic(&self) -> Option<LogicRef<'a>> {
        match self.ty {
            VType::Int {
                width,
                four_state: true,
                ..
            } => Some(LogicRef::from_planar(width, self.words)),
            _ => None,
        }
    }

    /// 2 値の整数ならビュー。
    pub fn bits(&self) -> Option<BitRef<'a>> {
        match self.ty {
            VType::Int {
                width,
                four_state: false,
                ..
            } => Some(BitRef::new(width, self.words)),
            _ => None,
        }
    }

    /// 実数なら値。
    pub fn real(&self) -> Option<f64> {
        match self.ty {
            VType::Real => Some(f64::from_bits(self.words[0])),
            _ => None,
        }
    }
}

/// 値の書き込み用のビュー (配置は [`ValueRef`] と同じ)。
#[derive(PartialEq, Eq, Debug)]
pub struct ValueMut<'a> {
    /// 型。
    pub ty: VType,
    /// ワード列 (長さ = `ty.storage_words()`)。
    pub words: &'a mut [u64],
}

impl<'a> ValueMut<'a> {
    /// ビューを作る。
    ///
    /// # Panics
    /// `words` の長さが `ty.storage_words()` と違うとき (debug ビルド)。
    pub fn new(ty: VType, words: &'a mut [u64]) -> Self {
        debug_assert_eq!(words.len(), ty.storage_words() as usize, "ValueMut::new");
        ValueMut { ty, words }
    }

    /// 読み出し用に借り直す。
    pub fn as_ref(&self) -> ValueRef<'_> {
        ValueRef {
            ty: self.ty,
            words: self.words,
        }
    }
}

/// システムタスク・関数の引数 1 個 (N-19)。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SysArgValue<'a> {
    /// 式の値。
    Value(ValueRef<'a>),
    /// 文字列リテラル (エスケープ処理済みのバイト列)。
    Str(&'a [u8]),
    /// スコープ (`$display(top.u)`、`$printtimescale`、`$dumpvars` の対象)。backend が MIR の
    /// [`svsim_mir::ScopeRef`] のインスタンスの参照を解決して渡す (M1-T24)。
    Scope {
        /// インスタンス。
        inst: InstId,
        /// `inst` の特殊化の中のスコープ。
        scope: MirScopeId,
    },
    /// 信号そのもの (`$dumpvars(1, top.clk)`。値を読まない)。backend が MIR の [`svsim_mir::SigRef`] を
    /// 解決して渡す (M1-T24)。`inst` は名前を引くインスタンス (ポートコラプスの別名なら子のインスタンス)。
    Sig {
        /// 参照したインスタンス。
        inst: InstId,
        /// 実体の信号 (`inst_slots` を `inst` で引いたもの)。
        sig: SignalId,
    },
    /// 強度付きで読むビット列 (`%v` の引数。§21.2.1.5 推定、M2 plan §3.7、§7)。backend は MIR の
    /// `StrengthOf` を [`crate::systask::strength_arg`] で解決して渡し、書式化のときに
    /// [`RtCtx::strength_of`] で読む。
    Strength {
        /// 実体の信号。
        sig: SignalId,
        /// 配列の要素の通し番号。範囲外の添字は `Some(u64::MAX)` (無効な読み)。
        elem: Option<u64>,
        /// 先頭のビット位置 (負や幅以上もありうる。範囲外のビットは無効な読み。§11.5.1)。
        bit_lo: i64,
        /// 幅。
        width: u32,
    },
    /// 空の引数 (`$display(a,,b)`)。
    Empty,
    /// 書き戻しの引数 (`outs` の番号。値は `outs[k].value` にある。M1-T23)。
    Out(usize),
    /// メモリ (unpacked 配列の信号) 全体 (`$readmemh` の第 2 引数。M1-T23)。
    Mem(SignalId),
}

/// 書き戻しの引数 1 個の作業領域 (M1-T23)。
///
/// backend が書き込み先の今の値を入れて渡し、runtime が書いたら `written` を真にする。backend は
/// `written` が真のときだけ書き込み先に書き戻す (`$value$plusargs` で一致しなかったときは変えない。§21.6)。
#[derive(PartialEq, Eq, Debug)]
pub struct SysOut<'a> {
    /// 値 (型は書き込み先の型。選択があれば選択の型)。
    pub value: ValueMut<'a>,
    /// runtime が書いたか。
    pub written: bool,
}

impl<'a> SysOut<'a> {
    /// 作る (`written` は偽)。
    pub fn new(value: ValueMut<'a>) -> Self {
        SysOut {
            value,
            written: false,
        }
    }
}

/// [`RtCtx::sys_task`] の結果 (N-19)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SysOutcome {
    /// 続ける。
    Continue,
    /// `$finish(n)`。
    Finish {
        /// n。
        verbosity: u8,
    },
    /// `$stop`。
    Stop,
    /// 実行時エラー。
    Error(RuntimeError),
}

/// 信号の書き込み先を実体で表したもの。interp が `SigPlace` (スロット + 選択) を評価して作る。
///
/// - `off` は書き込む値 (スカラならその信号、unpacked 配列なら要素) の先頭のワードオフセット。
///   値の型は `design.signals[sig].ty`。
/// - `[bit_lo, bit_lo + width)` はその値の中のビット範囲 (LSB = 0)。値の幅を超える部分は書かない
///   (§11.5.1。範囲外の書き込みは無視)。全体を書くときは `bit_lo = 0`、`width` = 値の幅。
/// - 実数・イベントは `bit_lo = 0`、`width` = 0 以外の任意の値で全体を書く。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ResolvedPlace {
    /// 実体の信号。
    pub sig: SignalId,
    /// 値の先頭のワードオフセット (アリーナ)。
    pub off: WordOffset,
    /// ビット範囲の先頭。
    pub bit_lo: u32,
    /// ビット範囲の幅。
    pub width: u32,
}

impl ResolvedPlace {
    /// 信号全体 (スカラの信号。配列は要素の `off` を渡すこと)。
    pub fn whole(design: &MirDesign, sig: SignalId) -> Self {
        let info = &design.signals[sig];
        ResolvedPlace {
            sig,
            off: info.storage.off,
            bit_lo: 0,
            width: info.ty.width().unwrap_or(0),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// エラー
// ---------------------------------------------------------------------------------------------

/// 実行時エラー (終了コード 3。plan.md §7.2)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RuntimeError {
    /// 燃料 (`--fuel`) が尽きた。
    Fuel,
    /// 同じ時刻のデルタの回数が上限を超えた (N-14)。
    DeltaLimit {
        /// 時刻。
        time: SimTime,
        /// 上限。
        limit: u64,
    },
    /// 同じスレッドを、同じ Active 領域の区切りの中で上限 (`--max-delta`) を超えて再実行した
    /// (プロセスが Active 領域の中で互いに起こし合う 0 遅延のループ。コードは RT0002。M1-T28)。
    /// 数え方は [`SchedState`] の `note_run` の説明 (plan.md §6.3)。
    ActiveLimit {
        /// 時刻。
        time: SimTime,
        /// 上限。
        limit: u64,
    },
    /// 呼び出しの深さが上限を超えた (R-7)。
    CallDepth {
        /// 上限。
        limit: u32,
    },
    /// フレームの合計が上限を超えた (R-7)。
    Frame(FrameError),
    /// Postponed 領域で信号に書き込もうとした (N-7)。
    PostponedStore {
        /// 信号。
        sig: SignalId,
    },
    /// Postponed 領域で NBA を予約しようとした (N-7)。
    PostponedNba {
        /// 信号。
        sig: SignalId,
    },
    /// Postponed 領域でイベントを起動しようとした (N-7)。
    PostponedTrigger {
        /// イベントの信号。
        sig: SignalId,
    },
    /// その他 (backend・システムタスクが返すもの)。
    Other {
        /// 診断コード (`RT1xxx` 等)。
        code: DiagCode,
        /// 文言。
        message: String,
    },
}

impl RuntimeError {
    /// 診断コード。
    pub fn code(&self) -> DiagCode {
        match self {
            RuntimeError::Fuel => codes::RT0001,
            RuntimeError::DeltaLimit { .. } | RuntimeError::ActiveLimit { .. } => codes::RT0002,
            RuntimeError::CallDepth { .. } => codes::RT0003,
            RuntimeError::Frame(_) => codes::RT0004,
            RuntimeError::PostponedStore { .. } => codes::RT0005,
            RuntimeError::PostponedNba { .. } => codes::RT0006,
            RuntimeError::PostponedTrigger { .. } => codes::RT0007,
            RuntimeError::Other { code, .. } => *code,
        }
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuntimeError::Fuel => f.write_str("fuel exhausted (--fuel)"),
            RuntimeError::DeltaLimit { time, limit } => write!(
                f,
                "too many delta cycles at time {time} (--max-delta {limit}); zero-delay loop?"
            ),
            RuntimeError::ActiveLimit { time, limit } => write!(
                f,
                "a process (or gate/switch network) was re-activated more than {limit} times in one \
                 Active region at time {time} (--max-delta {limit}); zero-delay loop between processes?"
            ),
            RuntimeError::CallDepth { limit } => {
                write!(f, "subroutine call depth exceeds --max-call-depth {limit}")
            }
            RuntimeError::Frame(e) => e.fmt(f),
            RuntimeError::PostponedStore { sig } => write!(
                f,
                "write to signal #{} in the Postponed region is not allowed (IEEE 1800-2023 4.4.2.9)",
                sig.as_u32()
            ),
            RuntimeError::PostponedNba { sig } => write!(
                f,
                "nonblocking assignment to signal #{} in the Postponed region is not allowed (4.4.2.9)",
                sig.as_u32()
            ),
            RuntimeError::PostponedTrigger { sig } => write!(
                f,
                "event trigger of #{} in the Postponed region is not allowed (4.4.2.9)",
                sig.as_u32()
            ),
            RuntimeError::Other { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for RuntimeError {}

impl From<FrameError> for RuntimeError {
    fn from(e: FrameError) -> Self {
        RuntimeError::Frame(e)
    }
}

// ---------------------------------------------------------------------------------------------
// RtCtx
// ---------------------------------------------------------------------------------------------

/// [`RtCtx`] の動作の種類。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CtxMode {
    /// 時刻 0 の前の初期化 (§5.5、`InitAction::Run`)。書き込みは変化事象を起こさない (R-26)。
    /// NBA は時刻 0 のスロットに予約する。
    Init,
    /// 通常 (Active 領域のスレッドの実行と NBA の反映)。
    Normal,
    /// Postponed 領域 (§4.4.2.9)。`SubrStatic` 以外への書き込み、NBA、イベントの起動は `RT` エラー (N-7)。
    Postponed,
}

/// [`RtCtx`] が使う上限。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct CtxLimits {
    pub(crate) max_call_depth: u32,
}

/// backend から runtime の状態に触る口 (plan.md §6.2)。
pub struct RtCtx<'a> {
    pub(crate) design: &'a MirDesign,
    pub(crate) arena: &'a mut WordArena,
    pub(crate) frames: &'a mut FrameArena,
    pub(crate) sched: &'a mut SchedState,
    pub(crate) out: &'a mut dyn OutputSink,
    pub(crate) vcd: &'a mut VcdState,
    pub(crate) limits: CtxLimits,
    pub(crate) mode: CtxMode,
    /// plusargs (`SimOptions::plusargs`。`$test$plusargs`/`$value$plusargs` 用)。
    pub(crate) plusargs: &'a [String],
    /// 名前の表 (`%m`、`$printtimescale`。無ければ `sym#<番号>`。M1-T23)。
    pub(crate) names: Option<&'a Interner>,
    /// ソースの表 (`$finish`/`$stop` の位置。無ければ `file#<番号>@<バイト位置>`。M1-T23)。
    pub(crate) sources: Option<&'a SourceMap>,
}

impl<'a> RtCtx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        design: &'a MirDesign,
        arena: &'a mut WordArena,
        frames: &'a mut FrameArena,
        sched: &'a mut SchedState,
        out: &'a mut dyn OutputSink,
        vcd: &'a mut VcdState,
        limits: CtxLimits,
        mode: CtxMode,
        plusargs: &'a [String],
        names: Option<&'a Interner>,
        sources: Option<&'a SourceMap>,
    ) -> Self {
        RtCtx {
            design,
            arena,
            frames,
            sched,
            out,
            vcd,
            limits,
            mode,
            plusargs,
            names,
            sources,
        }
    }

    /// 設計。`RtCtx` の借用より長く生きる参照を返す (MIR の上のデータを指したまま `RtCtx` を可変で
    /// 使える)。
    pub fn design(&self) -> &'a MirDesign {
        self.design
    }

    /// 名前の表 ([`crate::Simulation::set_interner`] で与えたもの)。
    pub fn names(&self) -> Option<&'a Interner> {
        self.names
    }

    /// ソースの表 ([`crate::Simulation::set_source_map`] で与えたもの)。
    pub fn sources(&self) -> Option<&'a SourceMap> {
        self.sources
    }
}

impl RtCtx<'_> {
    // ---- 参照 ----

    /// 今の時刻 (全体の精度の刻み)。
    pub fn now(&self) -> SimTime {
        self.sched.now
    }

    /// 動作の種類 (初期化・通常・Postponed)。
    pub fn mode(&self) -> CtxMode {
        self.mode
    }

    /// インスタンス `inst` の局所番号 `s` の実体 (§5.1)。
    pub fn slot(&self, inst: InstId, s: LocalSigId) -> SlotEntry {
        self.design.slot(inst, s)
    }

    /// インスタンス `inst` の下向き参照 `r` の相手。
    pub fn inst_ref(&self, inst: InstId, r: InstRefId) -> InstId {
        self.design.inst_ref(inst, r)
    }

    /// 信号の値の読み出し (書き込みは [`store`](Self::store)/[`trigger`](Self::trigger) 経由だけ)。
    pub fn arena(&self) -> &WordArena {
        self.arena
    }

    /// フレーム。
    pub fn frames(&self) -> &FrameArena {
        self.frames
    }

    /// フレーム (可変)。一時値・automatic 変数は直接読み書きしてよい (変化事象が無い)。
    pub fn frames_mut(&mut self) -> &mut FrameArena {
        self.frames
    }

    // ---- 信号 ----

    /// 信号に書く (§10.4.1 のブロッキング代入、連続代入の更新)。
    ///
    /// 値が変われば、静的な感度 (`ProcInstId` 順) → 動的な待ち合わせ (登録順) の順にスレッドを起こす
    /// (§6.5 規則 2)。`posedge`/`negedge` の待ちは値の LSB の遷移で判定する (§9.4.2)。
    /// Postponed モードでは `SubrStatic` 以外の信号への書き込みを `RT` エラーにする (書かない)。
    /// Postponed モードの `SubrStatic` への書き込みは値を書くだけで、待ち合わせも静的な感度も起こさない
    /// (N-7)。初期化モードの書き込みも変化事象を起こさない (R-26)。
    ///
    /// ドライバの枠への書き込みは、変化があれば書いたビットの範囲の単位をその場で解き、結果をネットに書いて
    /// ネットの読み手を起こす (M2 plan §4.4 の 1)。`force`/`assign` の対象の信号は上書き中のビットを
    /// 書かない (§10.6)。
    pub fn store(&mut self, dst: ResolvedPlace, src: ValueRef<'_>) -> Result<(), RuntimeError> {
        let info = &self.design.signals[dst.sig];
        // PERF-1: 普通の信号の経路に足すのはこの分岐 1 つだけ (M2 plan §13.3 T10)。
        if info.store != StoreKind::Plain {
            return self.store_special(info.store, dst, src);
        }
        let wake = match self.mode {
            CtxMode::Normal => true,
            CtxMode::Init => false,
            CtxMode::Postponed => {
                if info.kind != SignalKind::SubrStatic {
                    return Err(RuntimeError::PostponedStore { sig: dst.sig });
                }
                false
            }
        };
        self.write_tracked(dst, info.ty, src, wake);
        Ok(())
    }

    /// `StoreKind::Plain` でない信号への [`store`](Self::store)。
    #[inline(never)] // 普通の信号の経路 (`store`) を小さく保つ
    fn store_special(
        &mut self,
        kind: StoreKind,
        dst: ResolvedPlace,
        src: ValueRef<'_>,
    ) -> Result<(), RuntimeError> {
        if self.mode == CtxMode::Postponed {
            return Err(RuntimeError::PostponedStore { sig: dst.sig });
        }
        match kind {
            // 単位で管理しない (直接の) ビットへの書き込み。
            StoreKind::Plain | StoreKind::Unit => {
                self.write_signal(dst, src);
                Ok(())
            }
            StoreKind::DriverSlot(k) => net::store_slot(self, k, dst, src),
            StoreKind::Overridable => over::store(self, dst, src),
        }
    }

    /// 信号の格納に `StoreKind` を見ずに書き、変われば読み手を起こす (初期化モードでは起こさない)。
    /// ネットの解決の結果と上書きの値の書き込み用。Postponed では使わない。
    #[inline(never)] // 普通の信号の経路 (`store`) を小さく保つ
    pub(crate) fn write_signal(&mut self, dst: ResolvedPlace, src: ValueRef<'_>) {
        let ty = self.design.signals[dst.sig].ty;
        self.write_tracked(dst, ty, src, self.mode == CtxMode::Normal);
    }

    /// 値を書き、変われば VCD に記録し、`wake` なら読み手を起こす。
    #[inline(always)]
    fn write_tracked(&mut self, dst: ResolvedPlace, ty: VType, src: ValueRef<'_>, wake: bool) {
        if wake && self.sched.net_watch(dst.sig).contains(NetWatch::BITS) {
            return self.write_sensed(dst, src);
        }
        // 見ているもの (待ち合わせ・静的な感度・VCD) が無ければ旧値と比べない (plan.md §2.6)。
        let record = self.mode != CtxMode::Init && self.vcd.changes.wants(dst.sig);
        let track = record || (wake && self.sched.has_watchers(dst.sig));
        let (changed, edge) = write_value(self.arena, dst, ty, src, track);
        if changed {
            if record {
                self.vcd.changes.record(dst.sig);
            }
            if wake {
                self.sched.notify_change(self.design, dst.sig, edge, None);
            }
        }
    }

    /// 連続代入・ゲート・スイッチ網がビット単位で読む信号 ([`NetWatch::BITS`]) への [`write_tracked`](Self::write_tracked)
    /// (`wake` = 真)。変わったビットを求めて、その読み手だけを起こす (M2-T11c、T11d)。
    #[inline(never)] // 普通の信号の経路 (`store`) を小さく保つ
    fn write_sensed(&mut self, dst: ResolvedPlace, src: ValueRef<'_>) {
        let info = &self.design.signals[dst.sig];
        let mut bits = std::mem::take(&mut self.sched.scratch.changed);
        bits.before(self.arena, info, &dst);
        let (changed, edge) = write_value(self.arena, dst, info.ty, src, true);
        if changed {
            if self.vcd.changes.wants(dst.sig) {
                self.vcd.changes.record(dst.sig);
            }
            bits.after(self.arena, info, &dst);
            self.sched
                .notify_change(self.design, dst.sig, edge, Some(&bits));
        }
        bits.clear();
        self.sched.scratch.changed = bits;
    }

    /// 遅延付きの駆動 (`assign #d w = e;`。`Inst::DriveDelayed`。§10.3.3、M2 plan §4.11、§5.4)。
    ///
    /// `delays` は全体の精度の刻みに換算済みの `[d]`、`[rise, fall]`、`[rise, fall, turnoff]`。慣性遅延:
    /// 予約中の値と同じなら何もせず、違えば予約を取り消し、今の値と違うときだけ予約し直す (R-1)。全部 0 なら
    /// [`store`](Self::store) と同じ (m-9)。`dst` の幅が 1 なら Table 28-9、2 以上なら §10.3.3 の規則で
    /// 遅延を選ぶ。`src` は `dst` と同じ幅。
    pub fn drive_delayed(
        &mut self,
        dst: ResolvedPlace,
        src: ValueRef<'_>,
        delays: &[u64],
    ) -> Result<(), RuntimeError> {
        net::delay::drive_delayed(self, dst, src, delays)
    }

    /// 信号 `sig` (配列なら要素の通し番号 `elem`) のビット `bit` の強度付きの値 (`%v`、MOS の入力。
    /// §21.2.1.5、M2 plan §3.4、§7)。
    ///
    /// 強度の単位 (`trireg`・`supply*` を含む) は強度の面、`Res4 { s }` の単位は「4 値 + s」(`tri0`/`tri1` で
    /// 全ドライバが z のビットは pull)、単位でないネットと変数は「4 値 + strong」(z は HiZ)。
    pub fn strength_of(&self, sig: SignalId, elem: Option<u64>, bit: u32) -> SVal {
        net::strength_of(self, sig, elem, bit)
    }

    // ---- 上書き (§10.6。crate::override) ----

    /// `force` (§10.6.2): インスタンス `inst` の上書きの位置 `site` の対象を `src` で上書きする
    /// (すぐに効く)。右辺の追従の本体があれば切り離して起動する。
    pub fn force(
        &mut self,
        inst: InstId,
        site: OverrideSiteId,
        src: ValueRef<'_>,
    ) -> Result<(), RuntimeError> {
        over::force(self, inst, site, src)
    }

    /// `release` (§10.6.2)。
    pub fn release(&mut self, inst: InstId, site: OverrideSiteId) -> Result<(), RuntimeError> {
        over::release(self, inst, site)
    }

    /// 手続きの `assign` (§10.6.1)。
    pub fn proc_assign(
        &mut self,
        inst: InstId,
        site: OverrideSiteId,
        src: ValueRef<'_>,
    ) -> Result<(), RuntimeError> {
        over::proc_assign(self, inst, site, src)
    }

    /// `deassign` (§10.6.1)。
    pub fn deassign(&mut self, inst: InstId, site: OverrideSiteId) -> Result<(), RuntimeError> {
        over::deassign(self, inst, site)
    }

    /// 追従の本体 (`ProcKind::Override`) の `Inst::OverrideWrite`。
    pub fn override_write(
        &mut self,
        inst: InstId,
        site: OverrideSiteId,
        src: ValueRef<'_>,
    ) -> Result<(), RuntimeError> {
        over::override_write(self, inst, site, src)
    }

    /// ノンブロッキング代入を予約する (§10.4.2)。`delay = 0` なら今のスロットの NBA、> 0 なら
    /// `now + delay` のスロットの NBA (§9.4.5 の代入内遅延)。値はこの時点でコピーする。
    ///
    /// Postponed モードでは `RT` エラー (予約しない)。`now + delay` が [`SimTime`] を溢れたら予約せず
    /// `RT` 警告を 1 回出して `Ok` を返す (N-7, N-14)。初期化モードでは時刻 0 のスロットに予約する。
    pub fn schedule_nba(
        &mut self,
        dst: ResolvedPlace,
        src: ValueRef<'_>,
        delay: u64,
    ) -> Result<(), RuntimeError> {
        if self.mode == CtxMode::Postponed {
            return Err(RuntimeError::PostponedNba { sig: dst.sig });
        }
        let now = self.sched.now;
        let Some(t) = crate::sched::wake_time(now, delay) else {
            self.warn_time_overflow(delay);
            return Ok(());
        };
        let at = if self.mode == CtxMode::Init || delay > 0 {
            Some(t)
        } else {
            None
        };
        self.sched.push_nba(at, dst, src);
        Ok(())
    }

    /// 名前付きイベントを起動する (§15.5.1)。イベントの世代 (1 ワード) を 1 増やし、待っているスレッドを
    /// 起こす。Postponed モードでは `RT` エラー (起こさない。N-7)。初期化モードでは起こさない。
    pub fn trigger(&mut self, ev: SignalId) -> Result<(), RuntimeError> {
        if self.mode == CtxMode::Postponed {
            return Err(RuntimeError::PostponedTrigger { sig: ev });
        }
        let off = self.design.signals[ev].storage.off;
        let w = &mut self.arena.slice_mut(off, 1)[0];
        *w = w.wrapping_add(1);
        if self.mode == CtxMode::Normal {
            self.vcd.changes.record(ev);
            self.sched.notify_change(self.design, ev, Edge::None, None);
        }
        Ok(())
    }

    // ---- スレッドと活性化 (B-1) ----

    /// 実行中のスレッド。初期化・Postponed の最中は [`ThreadId::NONE`]。
    pub fn current(&self) -> ThreadId {
        self.sched.current
    }

    /// スレッド `th` の最上位の活性化。
    ///
    /// # Panics
    /// `th` が生きていないとき。
    pub fn top(&self, th: ThreadId) -> &Activation {
        self.sched.th(th).top()
    }

    /// スレッド `th` の最上位の活性化の再開ブロックを書く。
    pub fn set_resume(&mut self, th: ThreadId, b: svsim_mir::BlockId) {
        self.sched.th_mut(th).top_mut().resume = b;
    }

    /// 呼び出しの深さの上限 (`--max-call-depth`、`SimOptions::max_call_depth`。R-7)。
    ///
    /// 深さは最下段 (プロセス本体・fork の子・`run_func` の関数) を除いた活性化の数で、上限ちょうどまで
    /// 許す (Q-7)。backend は `run_func` の中の呼び出し (自前のスタック) の判定と、`push_call` の前の
    /// 判定にこれを使う。
    pub fn max_call_depth(&self) -> u32 {
        self.limits.max_call_depth
    }

    /// スレッド `th` の今の呼び出しの深さ ([`Thread::call_depth`]。最下段を除いた活性化の数)。
    ///
    /// # Panics
    /// `th` が生きていないとき。
    pub fn call_depth(&self, th: ThreadId) -> u32 {
        self.sched.th(th).call_depth() as u32
    }

    /// 呼び出し: 活性化を積む。呼び出しの深さ (最下段を除いた活性化の数。[`Thread::call_depth`]) が
    /// `--max-call-depth` を超えるなら `Err` (上限ちょうどまで許す。Q-7)。
    pub fn push_call(&mut self, th: ThreadId, act: Activation) -> Result<(), RuntimeError> {
        let limit = self.limits.max_call_depth;
        let t = self.sched.th_mut(th);
        if t.call_depth() + 1 > limit as usize {
            return Err(RuntimeError::CallDepth { limit });
        }
        t.stack.push(act);
        Ok(())
    }

    /// 戻り: 活性化を降ろして返す (呼び出し側の `Call` を持つブロックは `act.call_block`)。
    /// フレームは返さない (backend が [`release_frame`](Self::release_frame) を呼ぶ)。
    ///
    /// # Panics
    /// 最下段の活性化を降ろそうとしたとき (backend の誤り)。
    pub fn pop_call(&mut self, th: ThreadId) -> Activation {
        let t = self.sched.th_mut(th);
        assert!(
            t.stack.len() > 1,
            "RtCtx::pop_call: cannot pop the base activation of {th:?}"
        );
        t.stack.pop().expect("non-empty")
    }

    /// フレームを確保する (plan.md §5.4)。一時値と automatic 変数は 0。4 値の automatic 変数を X に
    /// するには続けて `frames_mut().init_autos(f, &body.autos)` を呼ぶこと。`env` は retain する。
    /// 上限 (`--max-frame-words`) を超えたら `Err`。
    pub fn alloc_frame(
        &mut self,
        layout: &FrameLayout,
        env: FrameRef,
    ) -> Result<FrameRef, RuntimeError> {
        Ok(self.frames.alloc(layout, env)?)
    }

    /// フレームを返す (参照数を 1 減らす。0 になったら空きリストへ)。
    pub fn release_frame(&mut self, f: FrameRef) {
        self.frames.release(f);
    }

    /// fork の子を起動する (§9.3.2): env = 親のフレーム (retain) でフレームを確保し (automatic 変数は
    /// 初期値)、スレッドを作って Active の末尾に入れ、`parent.join_pending += 1`。子の順は呼んだ順。
    pub fn spawn(
        &mut self,
        parent: ThreadId,
        child: ProcId,
        inst: InstId,
        env: FrameRef,
    ) -> Result<ThreadId, RuntimeError> {
        let body = &self.design.procs[child].body;
        let f = self.frames.alloc(&body.frame, env)?;
        self.frames.init_autos(f, &body.autos);
        let th = self.sched.alloc_thread(Thread {
            stack: vec![Activation {
                code: svsim_mir::CodeRef::Proc(child),
                inst,
                frame: f,
                resume: body.entry,
                call_block: None,
            }],
            parent: Some(parent),
            join_pending: 0,
            registered: Vec::new(),
            permanent: false,
            proc_inst: None,
            detached: false,
        });
        self.sched.th_mut(parent).join_pending += 1;
        self.sched.enqueue(th);
        Ok(th)
    }

    /// 切り離したスレッドを起動する (§9.4.5 の代入内イベントの子。M2 plan §5.3)。`init` の値を子の
    /// automatic 変数の先頭から順にコピーし、Active の末尾に入れる (初期化の最中は時刻 0 に予約する)。
    /// 親を持たず、`disable` では終わらない。
    pub fn spawn_detached(
        &mut self,
        inst: InstId,
        proc: ProcId,
        init: &[ValueRef<'_>],
    ) -> Result<ThreadId, RuntimeError> {
        crate::thread::spawn_detached(self, inst, proc, init)
    }

    /// スレッド `th` と、その fork の子孫を強制終了する (M2 plan §5.2)。予約済みの NBA は残る。生きていない
    /// `th` には何もしない。
    ///
    /// 実行中のスレッドが含まれていれば、そのスレッドだけは backend が戻るまで生きている。backend は
    /// この呼び出し (と `force`/`release`/`proc_assign`/`deassign`。追従のスレッドを終える) の後で
    /// [`current_killed`](Self::current_killed) を確かめ、真ならすぐに [`Suspend::Done`] を返すこと。
    pub fn kill_thread(&mut self, th: ThreadId) -> Result<(), RuntimeError> {
        crate::thread::kill_thread(self, th)
    }

    /// スレッド `th` が生きているか (ID は再利用されるので、同じスレッドかどうかは分からない)。
    pub fn is_alive(&self, th: ThreadId) -> bool {
        self.sched.thread(th).is_some()
    }

    /// 実行中のスレッドが強制終了されたか ([`kill_thread`](Self::kill_thread))。
    pub fn current_killed(&self) -> bool {
        self.sched.doomed != ThreadId::NONE && self.sched.doomed == self.sched.current
    }

    // ---- システムタスク (svsim-runtime::systask に委譲。N-9) ----

    /// その場で完結するシステムタスク (`$display` 等。§20, §21)。
    ///
    /// - `loc` は呼び出し箇所の命令の位置 (`MirDesign.debug` で `Span` に引ける。`$finish called at
    ///   <time> (<file>:<line>)` の表示に使う)。
    /// - `args` は呼び出しの引数の順。書き戻しの引数の位置は [`SysArgValue::Out`] で `outs` を指す
    ///   (モジュールの doc「書き戻しの引数とメモリの引数」)。書き戻しの無いタスクは `outs` に `&mut []`。
    #[allow(clippy::too_many_arguments)]
    pub fn sys_task(
        &mut self,
        id: SysTaskId,
        inst: InstId,
        scope: MirScopeId,
        loc: InstLoc,
        fmt: Option<FmtId>,
        args: &[SysArgValue<'_>],
        outs: &mut [SysOut<'_>],
    ) -> SysOutcome {
        systask::sys_task(self, id, inst, scope, loc, fmt, args, outs)
    }

    /// システム関数 (`$time`、`$random` 等)。結果を `dst` に書く。`args`・`outs` は [`sys_task`](Self::sys_task)
    /// と同じ (`$random(seed)` の seed、`$value$plusargs` の変数が書き戻しの引数)。
    pub fn sys_func(
        &mut self,
        id: SysFuncId,
        inst: InstId,
        args: &[SysArgValue<'_>],
        outs: &mut [SysOut<'_>],
        dst: ValueMut<'_>,
    ) -> Result<(), RuntimeError> {
        systask::sys_func(self, id, inst, args, outs, dst)
    }

    /// `$strobe`: 合成関数 `f` を今のスロットの Postponed に予約する (§21.2.2)。
    pub fn strobe(&mut self, f: FuncId, inst: InstId) {
        systask::strobe(self, f, inst)
    }

    /// `$monitor`: 有効な `$monitor` を置き換える (§21.2.3)。
    pub fn monitor(&mut self, f: FuncId, inst: InstId) {
        systask::monitor(self, f, inst)
    }

    // ---- 資源 ----

    /// 燃料を `n` 使う。尽きたら `Err` (`RuntimeError::Fuel`)。
    pub fn consume_fuel(&mut self, n: u64) -> Result<(), RuntimeError> {
        self.sched.consume_fuel(n)
    }

    // ---- crate 内 ----

    /// 時刻の溢れの警告 (1 回だけ。N-14)。
    pub(crate) fn warn_time_overflow(&mut self, delay: u64) {
        if self.sched.warned_time_overflow {
            return;
        }
        self.sched.warned_time_overflow = true;
        self.out.diag(&RtDiag {
            code: codes::RT0008,
            severity: Severity::Warning,
            time: self.sched.now,
            message: format!(
                "delay of {delay} ticks overflows the simulation time; the event never happens \
                 (further warnings suppressed)"
            ),
        });
    }

    /// 出力先。
    pub(crate) fn out(&mut self) -> &mut dyn OutputSink {
        self.out
    }

    /// スケジューラの状態。
    pub(crate) fn sched_mut(&mut self) -> &mut SchedState {
        self.sched
    }
}

// ---------------------------------------------------------------------------------------------
// 値の書き込み
// ---------------------------------------------------------------------------------------------

/// `plane` のビット `[lo, lo + n)` (n ≤ 64) を読む。スライスの外は 0。
#[inline]
pub(crate) fn get_bits(plane: &[u64], lo: u32, n: u32) -> u64 {
    debug_assert!((1..=64).contains(&n));
    let wi = (lo / 64) as usize;
    let sh = lo % 64;
    let w0 = plane.get(wi).copied().unwrap_or(0);
    let mut v = w0 >> sh;
    if sh != 0 && sh + n > 64 {
        let w1 = plane.get(wi + 1).copied().unwrap_or(0);
        v |= w1 << (64 - sh);
    }
    if n < 64 { v & ((1u64 << n) - 1) } else { v }
}

/// `plane` のビット `[lo, lo + n)` (n ≤ 64) に `v` を書く。
#[inline]
pub(crate) fn set_bits(plane: &mut [u64], lo: u32, n: u32, v: u64) {
    debug_assert!((1..=64).contains(&n));
    let mask = if n < 64 { (1u64 << n) - 1 } else { u64::MAX };
    let v = v & mask;
    let wi = (lo / 64) as usize;
    let sh = lo % 64;
    plane[wi] = (plane[wi] & !(mask << sh)) | (v << sh);
    if sh != 0 && sh + n > 64 {
        let hi_n = sh + n - 64;
        let m1 = (1u64 << hi_n) - 1;
        plane[wi + 1] = (plane[wi + 1] & !m1) | (v >> (64 - sh));
    }
}

/// アリーナの `dst` に `src` を書く。戻り値は (変化したか、値の LSB の遷移)。
/// `track` が偽なら旧値と比べずに書き、`(false, Edge::None)` を返す。
#[inline(always)] // 呼び出し元が増えても `store` の中で展開する (PERF-1)
pub(crate) fn write_value(
    arena: &mut WordArena,
    dst: ResolvedPlace,
    ty: VType,
    src: ValueRef<'_>,
    track: bool,
) -> (bool, Edge) {
    let n = ty.storage_words();
    let words = arena.slice_mut(dst.off, n);
    match ty {
        VType::Int {
            width: fw,
            four_state: d4,
            ..
        } => {
            if dst.bit_lo >= fw {
                return (false, Edge::None);
            }
            let w = dst.width.min(fw - dst.bit_lo);
            if w == 0 {
                return (false, Edge::None);
            }
            let nw = words_for(fw);
            let (s_a, s_b): (&[u64], Option<&[u64]>) = match src.ty {
                VType::Int {
                    width: sw,
                    four_state: s4,
                    ..
                } => {
                    let nws = words_for(sw);
                    let a = &src.words[..nws.min(src.words.len())];
                    let b = if s4 {
                        Some(&src.words[nws.min(src.words.len())..(2 * nws).min(src.words.len())])
                    } else {
                        None
                    };
                    (a, b)
                }
                // 整数でない値 (検証器を通った MIR では起きない) はワード列をそのまま aval とみなす。
                _ => (src.words, None),
            };
            let (pa, pb) = words.split_at_mut(nw);
            let old0 = if track && dst.bit_lo == 0 {
                Some(L64 {
                    a: pa[0] & 1,
                    b: if d4 { pb[0] & 1 } else { 0 },
                })
            } else {
                None
            };
            let mut changed = false;
            let mut i = 0u32;
            while i < w {
                let k = (w - i).min(64);
                let mut va = get_bits(s_a, i, k);
                let mut vb = s_b.map_or(0, |b| get_bits(b, i, k));
                if !d4 {
                    // 4 値 → 2 値: X/Z は 0 (§6.11.2)。
                    va &= !vb;
                    vb = 0;
                }
                let at = dst.bit_lo + i;
                if !track {
                    set_bits(pa, at, k, va);
                    if d4 {
                        set_bits(pb, at, k, vb);
                    }
                } else {
                    if get_bits(pa, at, k) != va {
                        set_bits(pa, at, k, va);
                        changed = true;
                    }
                    if d4 && get_bits(pb, at, k) != vb {
                        set_bits(pb, at, k, vb);
                        changed = true;
                    }
                }
                i += k;
            }
            let edge = match old0 {
                Some(o) if changed => {
                    let nv = L64 {
                        a: pa[0] & 1,
                        b: if d4 { pb[0] & 1 } else { 0 },
                    };
                    edge_l64(o, nv)
                }
                _ => Edge::None,
            };
            (changed, edge)
        }
        // 実数・イベント: 全体をビット列として比べて写す (実数の 0.0 と -0.0 は別の値として扱う)。
        _ => {
            let k = (n as usize).min(src.words.len());
            let changed = words[..k] != src.words[..k];
            if changed {
                words[..k].copy_from_slice(&src.words[..k]);
            }
            (changed && track, Edge::None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_roundtrip() {
        let mut p = [0u64; 3];
        set_bits(&mut p, 60, 10, 0x3ff);
        assert_eq!(p[0], 0xf << 60);
        assert_eq!(p[1], 0x3f);
        assert_eq!(get_bits(&p, 60, 10), 0x3ff);
        assert_eq!(get_bits(&p, 59, 1), 0);
        set_bits(&mut p, 64, 64, u64::MAX);
        assert_eq!(p[1], u64::MAX);
        assert_eq!(get_bits(&p, 64, 64), u64::MAX);
        assert_eq!(get_bits(&p, 190, 10), 0);
    }
}
