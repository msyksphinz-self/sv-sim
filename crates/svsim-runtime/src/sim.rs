//! `Simulation` と実行のループ (IEEE 1800-2023 §4.5 の参照アルゴリズム、plan.md §5.5, §6.2、M1-T13)。
//!
//! ```text
//! 初期化 (§5.5): 信号の初期値と初期化子 (変化事象を起こさない) → proc_insts の順にスレッドを作る
//! while 時刻スロットがある:
//!   now = 最も早いスロットの時刻。そのスロットの Active・NBA を移す (デルタ = 0)
//!   loop:
//!     Active が空でない   → 1 つ取り出して、スレッドなら backend.run_proc、Suspend を処理
//!                           (ゲート・スイッチ網・遅延の事象は net::run_item。M2)
//!     Inactive が空でない → デルタ += 1、全部 Active へ
//!     NBA が空でない      → デルタ += 1、予約順に全部反映 (起きたスレッドは Active の末尾へ)
//!     どれも空           → break
//!   Postponed: $strobe (予約順) → $monitor → VCD のフック
//! $finish/$stop は、その時点で (現在のスロットの残りと Postponed を実行せずに) 終える [V-22]
//! ```
//!
//! デルタ 1 回 = 同じ時刻のスロットで Inactive を Active に移した、または NBA を反映した 1 回
//! (N-14)。上限 (`max_delta`) ちょうどまで許し、超えたら `RT` エラー (Q-7)。
//!
//! デルタが増えない Active 領域の中のループ (2 つの `always @*` が共有する変数を書き合って互いに
//! 起こし合う等) は、スレッドごとの「再実行」の回数で止める (M1-T28)。区切り (スロットの開始か直前の
//! デルタから次のデルタまでの Active 領域) の中で同じスレッドを 2 回目以降に実行するたびに 1 数え、
//! `max_delta` ちょうどまで許し、超えたら `RT0002` ([`RuntimeError::ActiveLimit`])。

use std::sync::Arc;

use svsim_common::diag::Severity;
use svsim_common::source::SourceMap;
use svsim_common::{Interner, WordArena};
use svsim_mir::{CodeRef, InitAction, InitFill, MirDesign, ProcKind, VType};

use crate::ctx::{
    Backend, CtxLimits, CtxMode, FuncOutcome, RtCtx, RuntimeError, Suspend, ValueRef,
};
use crate::frame::{FrameArena, FrameRef, fill_x, fill_z};
use crate::net;
use crate::output::{OutputSink, RtDiag};
use crate::sched::{ActiveItem, SchedOrder, SchedState, SimTime};
use crate::snapshot::SimSnapshot;
use crate::systask;
use crate::thread::{Activation, Thread, ThreadId};
use crate::vcd::VcdState;

/// シミュレーションの設定 (plan.md §6.2, §7.1)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SimOptions {
    /// Active からの取り出し方 (`--sched-order`。§6.5 規則 7)。
    pub sched_order: SchedOrder,
    /// 燃料 (`--fuel`。backend が [`RtCtx::consume_fuel`] で使う)。`u64::MAX` は実質無制限。
    pub fuel: u64,
    /// 同じ時刻のデルタの回数の上限 (`--max-delta`。既定 10^6)。同じ値を、1 つのスレッドが同じ
    /// Active 領域の区切りの中で再実行される回数の上限にも使う (M1-T28。plan.md §6.3)。
    pub max_delta: u64,
    /// サブルーチンの呼び出しの深さの上限 (`--max-call-depth`。既定 10000)。
    pub max_call_depth: u32,
    /// 生きているフレームの合計の上限 (`--max-frame-words`。既定 2^26 ワード)。
    pub max_frame_words: u64,
    /// この時刻より後のスロットを実行しない (`None` は無制限)。
    pub max_time: Option<SimTime>,
    /// plusargs (`+` で始まる引数から `+` を除いたもの。`$test$plusargs`/`$value$plusargs` が使う。T16)。
    pub plusargs: Vec<String>,
}

impl Default for SimOptions {
    fn default() -> Self {
        SimOptions {
            sched_order: SchedOrder::Fifo,
            fuel: u64::MAX,
            max_delta: 1_000_000,
            max_call_depth: 10_000,
            max_frame_words: 1 << 26,
            max_time: None,
            plusargs: Vec::new(),
        }
    }
}

/// 終了の理由。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ExitReason {
    /// `$finish(n)` (§20.2)。
    Finish {
        /// n。
        verbosity: u8,
    },
    /// `$stop` (バッチでは終了。plan.md §6.4、U-4)。
    Stop,
    /// 事象が無くなった。
    NoEvents,
    /// `max_time` に達した。
    MaxTime,
    /// [`Simulation::run_until`] の時刻に達した (続きを実行できる)。
    Paused,
    /// 実行時エラー。
    Error(RuntimeError),
}

/// 実行の結果 (plan.md §6.2: 終了理由、終了時刻、終了コード)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SimResult {
    /// 理由。
    pub reason: ExitReason,
    /// 終了 (中断) した時刻。
    pub time: SimTime,
    /// プロセスの終了コード (plan.md §7.2: 正常 0、実行時エラー 3)。
    pub exit_code: i32,
}

impl SimResult {
    fn new(reason: ExitReason, time: SimTime) -> Self {
        let exit_code = match reason {
            ExitReason::Error(_) => 3,
            _ => 0,
        };
        SimResult {
            reason,
            time,
            exit_code,
        }
    }

    /// 続きを実行できるか ([`ExitReason::Paused`])。
    pub fn is_paused(&self) -> bool {
        self.reason == ExitReason::Paused
    }
}

/// アリーナとフレームの内容ハッシュ (決定性テスト用。B-5)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ContentHashes {
    /// [`WordArena::content_hash`]。
    pub arena: u64,
    /// [`FrameArena::content_hash`]。
    pub frames: u64,
    /// [`SchedState::content_hash`] (遅延の予約・上書き・切り離したスレッドの要約。M2 の m-17)。
    pub sched: u64,
}

/// シミュレーション (plan.md §6.2)。状態は `WordArena` + `FrameArena` + `SchedState` で全部。
pub struct Simulation<B: Backend> {
    design: Arc<MirDesign>,
    arena: WordArena,
    frames: FrameArena,
    sched: SchedState,
    backend: B,
    out: Box<dyn OutputSink>,
    opts: SimOptions,
    vcd: VcdState,
    finished: Option<SimResult>,
    /// 名前の表 (`%m` 等の表示用。不変で、スナップショットに入らない。M1-T23)。
    names: Option<Arc<Interner>>,
    /// ソースの表 (`$finish` の位置の表示用。不変で、スナップショットに入らない。M1-T23)。
    sources: Option<Arc<SourceMap>>,
}

impl<B: Backend> Simulation<B> {
    /// 作る。初期化 (§5.5) は最初の [`run`](Self::run)/[`run_until`](Self::run_until) で行う
    /// (その前に VCD 等を設定できる)。
    pub fn new(
        design: Arc<MirDesign>,
        backend: B,
        opts: SimOptions,
        out: Box<dyn OutputSink>,
    ) -> Self {
        let arena = WordArena::new(&design.layout);
        let frames = FrameArena::new(opts.max_frame_words);
        let sched = SchedState::new(&design, opts.sched_order, opts.fuel);
        let vcd = VcdState::new(&design);
        Simulation {
            design,
            arena,
            frames,
            sched,
            backend,
            out,
            opts,
            vcd,
            finished: None,
            names: None,
            sources: None,
        }
    }

    /// 名前の表を与える (`%m` の階層名 (§21.2.1.6)、`$printtimescale` のモジュール名)。与えなければ
    /// 名前を `sym#<番号>` で表示する。表示にだけ使い、状態 (スナップショット・内容ハッシュ) に影響しない。
    pub fn set_interner(&mut self, names: Arc<Interner>) {
        self.names = Some(names);
    }

    /// ソースの表を与える (`$finish`/`$stop` の位置を `<file>:<line>` で表示する。§20.2)。与えなければ
    /// `file#<番号>@<バイト位置>`。表示にだけ使い、状態に影響しない。
    pub fn set_source_map(&mut self, sources: Arc<SourceMap>) {
        self.sources = Some(sources);
    }

    /// 最後まで (`$finish`、`$stop`、事象が無くなる、`max_time`、エラーまで) 実行する。
    pub fn run(&mut self) -> SimResult {
        self.run_inner(None)
    }

    /// 時刻 `t` 以下のスロットを全部実行して止まる (`t` より後のスロットは始めない)。
    /// 止まった時点はスロットの境目なので、[`snapshot`](Self::snapshot) を取れる。
    pub fn run_until(&mut self, t: SimTime) -> SimResult {
        self.run_inner(Some(t))
    }

    /// 状態 (`WordArena` + `FrameArena` + `SchedState`) の複製。VCD の状態は含まない (R-25)。
    pub fn snapshot(&self) -> SimSnapshot {
        SimSnapshot {
            arena: self.arena.snapshot(),
            frames: self.frames.clone(),
            sched: self.sched.clone(),
        }
    }

    /// スナップショットの状態に戻す (同じ設計から作った `Simulation` のものに限る)。
    /// 終了の記録は消える (続きを実行できる)。
    ///
    /// # Panics
    /// アリーナの長さが違うとき (別の設計のスナップショット)。
    pub fn restore(&mut self, s: &SimSnapshot) {
        self.arena.restore(&s.arena);
        self.frames = s.frames.clone();
        self.sched = s.sched.clone();
        self.vcd.changes.clear();
        self.finished = None;
    }

    // ---- 参照 ----

    /// 設計。
    pub fn design(&self) -> &Arc<MirDesign> {
        &self.design
    }

    /// 今の時刻。
    pub fn now(&self) -> SimTime {
        self.sched.now
    }

    /// 信号のアリーナ。
    pub fn arena(&self) -> &WordArena {
        &self.arena
    }

    /// フレーム。
    pub fn frames(&self) -> &FrameArena {
        &self.frames
    }

    /// スケジューラの状態 (検査用)。
    pub fn sched(&self) -> &SchedState {
        &self.sched
    }

    /// backend。
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// backend (可変)。
    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// 設定。
    pub fn options(&self) -> &SimOptions {
        &self.opts
    }

    /// VCD の状態 (T17/T18 が有効にする)。
    pub fn vcd_mut(&mut self) -> &mut VcdState {
        &mut self.vcd
    }

    /// 内容ハッシュ (B-5)。
    pub fn content_hashes(&self) -> ContentHashes {
        ContentHashes {
            arena: self.arena.content_hash(),
            frames: self.frames.content_hash(),
            sched: self.sched.content_hash(),
        }
    }

    // ---- 実行 ----

    fn limits(&self) -> CtxLimits {
        CtxLimits {
            max_call_depth: self.opts.max_call_depth,
        }
    }

    /// `RtCtx` と backend を同時に借りる。
    fn parts(&mut self, mode: CtxMode) -> (RtCtx<'_>, &mut B) {
        let limits = self.limits();
        let Simulation {
            design,
            arena,
            frames,
            sched,
            backend,
            out,
            vcd,
            opts,
            names,
            sources,
            ..
        } = self;
        (
            RtCtx::new(
                design,
                arena,
                frames,
                sched,
                out.as_mut(),
                vcd,
                limits,
                mode,
                &opts.plusargs,
                names.as_deref(),
                sources.as_deref(),
            ),
            backend,
        )
    }

    fn run_inner(&mut self, until: Option<SimTime>) -> SimResult {
        if let Some(r) = &self.finished {
            return r.clone();
        }
        if !self.sched.started {
            match self.initialize() {
                Ok(None) => {}
                Ok(Some(reason)) => return self.finish(reason),
                Err(e) => return self.fail(e),
            }
        }
        loop {
            let Some(t) = self.sched.next_slot_time() else {
                return self.finish(ExitReason::NoEvents);
            };
            if self.opts.max_time.is_some_and(|m| t > m) {
                return self.finish(ExitReason::MaxTime);
            }
            if until.is_some_and(|u| t > u) {
                return SimResult::new(ExitReason::Paused, self.sched.now);
            }
            self.sched.begin_slot(t);
            match self.run_slot() {
                Ok(None) => {}
                Ok(Some(reason)) => return self.finish(reason),
                Err(e) => return self.fail(e),
            }
        }
    }

    fn finish(&mut self, reason: ExitReason) -> SimResult {
        let r = SimResult::new(reason, self.sched.now);
        self.vcd
            .on_finish(&self.design, &self.arena, self.sched.now);
        self.report_vcd_error();
        self.out.flush();
        self.finished = Some(r.clone());
        r
    }

    fn fail(&mut self, e: RuntimeError) -> SimResult {
        self.out.diag(&RtDiag {
            code: e.code(),
            severity: Severity::Error,
            time: self.sched.now,
            message: e.to_string(),
        });
        self.finish(ExitReason::Error(e))
    }

    /// 時刻 0 の前の初期化 (plan.md §5.5)。
    fn initialize(&mut self) -> Result<Option<ExitReason>, RuntimeError> {
        self.sched.started = true;
        let design = Arc::clone(&self.design);
        // 手順 1・2: 初期値と初期化子。変化事象を起こさない (R-26)。
        for act in &design.init {
            match *act {
                InitAction::Fill { sig, value } => {
                    let info = &design.signals[sig];
                    let ew = info.ty.storage_words();
                    let n = match &info.storage.array {
                        Some(a) => a.elem_count().unwrap_or(0),
                        None => 1,
                    };
                    for lin in 0..n {
                        let off = match &info.storage.array {
                            Some(a) => match a.elem_offset_linear(info.storage.off, lin) {
                                Some(o) => o,
                                None => continue,
                            },
                            None => info.storage.off,
                        };
                        let w = self.arena.slice_mut(off, ew);
                        match (value, info.ty) {
                            (
                                InitFill::X,
                                VType::Int {
                                    width,
                                    four_state: true,
                                    ..
                                },
                            ) => fill_x(w, width),
                            (
                                InitFill::Z,
                                VType::Int {
                                    width,
                                    four_state: true,
                                    ..
                                },
                            ) => fill_z(w, width),
                            _ => w.fill(0),
                        }
                    }
                }
                InitAction::Const { sig, elem, value } => {
                    let info = &design.signals[sig];
                    let off = match (elem, &info.storage.array) {
                        (Some(lin), Some(a)) => match a.elem_offset_linear(info.storage.off, lin) {
                            Some(o) => o,
                            None => continue,
                        },
                        _ => info.storage.off,
                    };
                    let src = design.consts.words(value);
                    let ew = info.ty.storage_words() as usize;
                    let w = self.arena.slice_mut(off, ew as u32);
                    let k = ew.min(src.len());
                    w[..k].copy_from_slice(&src[..k]);
                }
                InitAction::Run { func, inst } => {
                    let body = &design.funcs[func].body;
                    let (mut cx, backend) = self.parts(CtxMode::Init);
                    let frame = cx.alloc_frame(&body.frame, FrameRef::NONE)?;
                    cx.frames_mut().init_autos(frame, &body.autos);
                    let r = backend.run_func(func, inst, frame, &mut cx);
                    cx.release_frame(frame);
                    match r? {
                        FuncOutcome::Done => {}
                        FuncOutcome::Finish { verbosity } => {
                            return Ok(Some(ExitReason::Finish { verbosity }));
                        }
                        FuncOutcome::Stop => return Ok(Some(ExitReason::Stop)),
                    }
                }
            }
        }
        // ドライバの枠と全単位の初期値 (M2 plan §4.12 の 3)。単位の無い設計では何もしない。
        if !design.nets.is_empty() {
            let (mut cx, _) = self.parts(CtxMode::Init);
            net::initialize(&mut cx)?;
        }
        // 手順 3: proc_insts の順にフレームとスレッドを作り、時刻 0 の Active に入れる (§6.5 規則 1)。
        // 連続代入・ポート接続の後、`initial`/`always` の前に、全ゲートと全スイッチ網を 1 回評価する
        // (M2 plan §4.4 の 6、[要VCS確認 V-102])。
        let is_cont = |k| matches!(k, ProcKind::ContAssign { .. } | ProcKind::PortConn { .. });
        let mut nets_done = false;
        for (pi, p) in design.proc_insts.iter_enumerated() {
            let proc = &design.procs[p.proc];
            if !nets_done && !is_cont(proc.kind) {
                self.schedule_nets_at_zero();
                nets_done = true;
            }
            let f = self.frames.alloc(&proc.body.frame, FrameRef::NONE)?;
            self.frames.init_autos(f, &proc.body.autos);
            let th = self.sched.alloc_thread(Thread {
                stack: vec![Activation {
                    code: CodeRef::Proc(p.proc),
                    inst: p.inst,
                    frame: f,
                    resume: proc.body.entry,
                    call_block: None,
                }],
                parent: None,
                join_pending: 0,
                registered: Vec::new(),
                permanent: !matches!(proc.kind, ProcKind::Initial | ProcKind::ForkChild { .. }),
                proc_inst: Some(pi),
                detached: false,
            });
            self.sched.proc_threads[pi] = Some(th);
            self.sched.schedule_thread_at(th, 0);
        }
        if !nets_done {
            self.schedule_nets_at_zero();
        }
        Ok(None)
    }

    /// 全ゲート (`GateId` 順) と全スイッチ網 (`CompId` 順) を時刻 0 の Active に入れる。
    fn schedule_nets_at_zero(&mut self) {
        for g in self.design.nets.gates.indices() {
            self.sched.schedule_item_at(ActiveItem::Gate(g), 0);
        }
        for c in self.design.nets.comps.indices() {
            self.sched.schedule_item_at(ActiveItem::Comp(c), 0);
        }
    }

    /// 単体テスト用: 初期化だけを済ませる (時刻 0 のスロットは予約されたまま)。
    #[cfg(test)]
    pub(crate) fn test_init(&mut self) {
        assert_eq!(self.initialize(), Ok(None));
    }

    /// 単体テスト用: 通常モードの `RtCtx`。
    #[cfg(test)]
    pub(crate) fn test_cx(&mut self) -> RtCtx<'_> {
        self.parts(CtxMode::Normal).0
    }

    /// 今のスロットを最後まで実行する。`$finish`/`$stop` なら `Some`。
    fn run_slot(&mut self) -> Result<Option<ExitReason>, RuntimeError> {
        loop {
            while let Some(item) = self.sched.pop_active() {
                // Active 領域の中で互いに起こし合うループの上限 (M1-T28)。
                self.sched.note_run(item, self.opts.max_delta)?;
                let ActiveItem::Thread { th, .. } = item else {
                    let (mut cx, _) = self.parts(CtxMode::Normal);
                    net::run_item(&mut cx, item)?;
                    continue;
                };
                self.sched.current = th;
                let s = {
                    let (mut cx, backend) = self.parts(CtxMode::Normal);
                    backend.run_proc(th, &mut cx)
                };
                self.sched.current = ThreadId::NONE;
                if let Some(reason) = self.handle_suspend(th, s)? {
                    return Ok(Some(reason));
                }
            }
            if !self.sched.inactive.is_empty() {
                self.sched.bump_delta(self.opts.max_delta)?;
                self.sched.move_inactive();
                continue;
            }
            if !self.sched.nba.is_empty() {
                self.sched.bump_delta(self.opts.max_delta)?;
                self.apply_nba()?;
                continue;
            }
            break;
        }
        debug_assert!(self.sched.slot_idle());
        // Postponed (§4.4.2.9)。
        let outcome = {
            let (mut cx, backend) = self.parts(CtxMode::Postponed);
            systask::run_postponed(backend, &mut cx)?
        };
        match outcome {
            FuncOutcome::Done => {}
            FuncOutcome::Finish { verbosity } => return Ok(Some(ExitReason::Finish { verbosity })),
            FuncOutcome::Stop => return Ok(Some(ExitReason::Stop)),
        }
        self.vcd
            .end_of_slot(&self.design, &self.arena, self.sched.now);
        self.report_vcd_error();
        Ok(None)
    }

    /// VCD の入出力の誤り (開けない・書けない) を、まだ報告していなければ `RT0107` の警告にする
    /// (§21.7、M1-T17)。シミュレーションは続ける。
    fn report_vcd_error(&mut self) {
        if let Some(message) = self.vcd.take_unreported_error() {
            self.out.diag(&RtDiag {
                code: crate::codes::RT0107,
                severity: Severity::Warning,
                time: self.sched.now,
                message,
            });
        }
    }

    /// NBA の更新を予約順に全部反映する (§4.6、規則 4。起きたスレッドは Active の末尾へ)。
    fn apply_nba(&mut self) -> Result<(), RuntimeError> {
        let mut updates = std::mem::take(&mut self.sched.nba);
        let mut values = std::mem::take(&mut self.sched.nba_values);
        let r = {
            let (mut cx, _) = self.parts(CtxMode::Normal);
            let mut r = Ok(());
            for u in &updates {
                let src = ValueRef {
                    ty: u.ty,
                    words: &values[u.off as usize..(u.off + u.len) as usize],
                };
                if let Err(e) = cx.store(u.dst, src) {
                    r = Err(e);
                    break;
                }
            }
            r
        };
        updates.clear();
        values.clear();
        // 反映の間に新しい NBA は予約されない (store は予約しない) ので、容量を使い回せる。
        debug_assert!(self.sched.nba.is_empty());
        self.sched.nba = updates;
        self.sched.nba_values = values;
        r
    }

    /// `Suspend` を処理する (plan.md §6.2)。`$finish`/`$stop` なら `Some`。
    ///
    /// 実行中に強制終了されたスレッド ([`RtCtx::current_killed`]) は、backend が中断の種類を何と返しても
    /// ここで終わる (終了とエラーはそのまま伝える)。
    fn handle_suspend(
        &mut self,
        th: ThreadId,
        s: Suspend,
    ) -> Result<Option<ExitReason>, RuntimeError> {
        if self.sched.doomed == th
            && !matches!(
                s,
                Suspend::Finish { .. } | Suspend::Stop | Suspend::Error(_)
            )
        {
            // 印が付いた後に fork の子を起動していれば、それも一緒に終わる。
            let (mut cx, _) = self.parts(CtxMode::Normal);
            crate::thread::kill_thread(&mut cx, th)?;
            return Ok(None);
        }
        match s {
            Suspend::Delay { ticks } => {
                if ticks == 0 {
                    // R-14: 実行時に 0 になった遅延も Inactive。
                    let item = self.sched.thread_item(th);
                    self.sched.inactive.push(item);
                } else if let Some(t) = crate::sched::wake_time(self.sched.now, ticks) {
                    self.sched.schedule_thread_at(th, t);
                } else {
                    let (mut cx, _) = self.parts(CtxMode::Normal);
                    cx.warn_time_overflow(ticks);
                }
            }
            Suspend::Wait { sens } => {
                let inst = self.sched.th(th).top().inst;
                self.sched.wait_on(&self.design, th, inst, sens);
            }
            Suspend::WaitStatic => {
                let code = self.sched.th(th).top().code;
                let entry = self.design.body(code).entry;
                self.sched.th_mut(th).top_mut().resume = entry;
            }
            Suspend::Join => {
                if self.sched.th(th).join_pending == 0 {
                    // N-6: 子が 0 個の fork は止まらない。
                    self.sched.enqueue(th);
                }
            }
            Suspend::Done => self.sched.finish_thread(th, &mut self.frames),
            Suspend::Finish { verbosity } => return Ok(Some(ExitReason::Finish { verbosity })),
            Suspend::Stop => return Ok(Some(ExitReason::Stop)),
            Suspend::Error(e) => return Err(e),
        }
        Ok(None)
    }
}
