//! スケジューラのテストの共通部品 (B-4): 手で組んだ小さな MIR と、モックの Backend。
//!
//! - 設計はインスタンス 1 個 (`inst0`)。局所番号 `i` の信号は `SignalId(i)` (`inst_slots` は恒等)。
//! - モックの Backend はスレッドごとに「操作の列」([`Op`]) を持ち、**再開ブロックの番号をプログラム
//!   カウンタに使う** (状態は全部 `SchedState` の活性化にあるので、スナップショットで一緒に戻る)。
//! - 実行した操作は `"<時刻> <名前>"` の形でトレースに書く。期待値はトレースで書く (test-plan §5.10)。

#![allow(dead_code, missing_docs)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use svsim_common::source::{FileOrigin, SourceMap, Span};
use svsim_common::{ArenaLayoutBuilder, Idx, IndexVec, Interner};
use svsim_mir::*;
use svsim_runtime::*;

pub const L8: VType = VType::int(8, false, true);
pub const L1: VType = VType::LOGIC1;
pub const L4: VType = VType::int(4, false, true);

/// 関数の種類 (テスト用)。
#[derive(Clone, Debug)]
pub enum FSpec {
    /// `$strobe`/`$monitor` の合成関数。引数は (型, compare)。
    SysArgs {
        sys: SysTaskId,
        args: Vec<(VType, bool)>,
    },
    /// 普通の関数 (automatic 変数 1 個)。
    Function,
}

/// 設計の記述。
#[derive(Clone, Debug, Default)]
pub struct Spec {
    pub sigs: Vec<(SignalKind, VType)>,
    pub procs: Vec<ProcKind>,
    /// `proc_insts` の順 (ProcId の番号)。
    pub proc_insts: Vec<u32>,
    pub funcs: Vec<FSpec>,
    pub sens: Vec<Vec<(u32, EdgeFilter)>>,
    /// (信号, ProcInstId)。
    pub static_sens: Vec<(u32, u32)>,
    /// 全信号の Fill X の後に足す初期化。
    pub extra_init: Vec<InitAction>,
}

impl Spec {
    pub fn sig(mut self, kind: SignalKind, ty: VType) -> Self {
        self.sigs.push((kind, ty));
        self
    }
    pub fn var(self, ty: VType) -> Self {
        self.sig(SignalKind::Var, ty)
    }
    /// プロセスの本体を足し、その実体も `proc_insts` の末尾に足す。
    pub fn proc(mut self, kind: ProcKind) -> Self {
        let id = self.procs.len() as u32;
        self.procs.push(kind);
        if !matches!(kind, ProcKind::ForkChild { .. }) {
            self.proc_insts.push(id);
        }
        self
    }
    pub fn initial(self) -> Self {
        self.proc(ProcKind::Initial)
    }
    pub fn child(self) -> Self {
        self.proc(ProcKind::ForkChild {
            parent: CodeRef::Proc(ProcId::new(0)),
        })
    }
    pub fn func(mut self, f: FSpec) -> Self {
        self.funcs.push(f);
        self
    }
    pub fn sens(mut self, items: &[(u32, EdgeFilter)]) -> Self {
        self.sens.push(items.to_vec());
        self
    }
}

/// 本体: automatic 変数 `autos`、一時値 `temps` (この順にヘッダの後に詰める)。
fn body(term: Terminator, autos: &[VType], temps: &[VType], classes: &mut FrameClasses) -> Body {
    let mut fb = FrameBuilder::new();
    let autos: IndexVec<AutoId, AutoInfo> = autos
        .iter()
        .map(|&ty| AutoInfo {
            name: None,
            ty,
            off: fb.alloc(ty.storage_words()).unwrap(),
            array: None,
        })
        .collect();
    let temps: IndexVec<TempId, TempInfo> = temps
        .iter()
        .map(|&ty| TempInfo {
            ty,
            off: fb.alloc(ty.storage_words()).unwrap(),
        })
        .collect();
    Body {
        blocks: IndexVec::from_raw(vec![Block {
            insts: vec![],
            term,
        }]),
        entry: BlockId::new(0),
        temps,
        autos,
        frame: fb.finish(classes),
        args: vec![],
        sys_args: vec![],
        strs: vec![],
    }
}

/// 設計を組む。プロセスの本体は automatic 変数 L8 1 個 (off 2) と一時値 L8 1 個 (off 4) を持つ。
pub fn build(spec: &Spec) -> MirDesign {
    let mut names = Interner::new();
    let mut sm = SourceMap::new();
    let file = sm.add_file(
        FileOrigin::Virtual { name: "t.v".into() },
        b"module top; endmodule\n".to_vec(),
    );
    let span = Span::new(file, 0, 6);
    let mut lb = ArenaLayoutBuilder::new();
    let mut signals = IndexVec::new();
    for (i, &(kind, ty)) in spec.sigs.iter().enumerate() {
        let off = lb.alloc(ty.storage_words(), 1).unwrap();
        signals.push(SignalInfo {
            name: names.intern(&format!("s{i}")),
            inst: InstId::new(0),
            scope: MirScopeId::new(0),
            kind,
            ty,
            storage: Storage { off, array: None },
            span,
            aliases: vec![],
            drivers: vec![],
            decl: None,
            store: StoreKind::Plain,
            net: None,
        });
    }
    let inst_slots: Vec<SlotEntry> = signals
        .iter_enumerated()
        .map(|(sid, si): (SignalId, &SignalInfo)| SlotEntry {
            sig: sid,
            off: si.storage.off,
        })
        .collect();
    let n_slots = inst_slots.len() as u32;
    let mut classes = FrameClasses::new();
    let mut procs = IndexVec::new();
    for &kind in &spec.procs {
        let term = match kind {
            ProcKind::ContAssign { .. } | ProcKind::PortConn { .. } => Terminator::WaitStatic,
            _ => Terminator::Halt,
        };
        procs.push(Proc {
            kind,
            spec: MirSpecId::new(0),
            scope: MirScopeId::new(0),
            body: body(term, &[L8], &[L8], &mut classes),
            span,
        });
    }
    let mut funcs = IndexVec::new();
    let mut formats: IndexVec<FmtId, FormatSpec> = IndexVec::new();
    for f in &spec.funcs {
        let (kind, b) =
            match f {
                FSpec::SysArgs { sys, args } => {
                    let temps: Vec<VType> = args.iter().map(|a| a.0).collect();
                    let mut b = body(Terminator::Return, &[], &temps, &mut classes);
                    // 書式 "%0d %0d …" (文字列リテラルの引数) + 値の引数 (M1-T23: 合成関数は必ず書式を持つ)。
                    let text = vec!["%0d"; args.len()].join(" ");
                    b.strs = text.clone().into_bytes();
                    let mut slots = vec![SysArgSlot::Str(StrRange::new(0, text.len() as u32))];
                    slots.extend(args.iter().enumerate().map(|(i, &(ty, compare))| {
                        SysArgSlot::Val {
                            temp: TempId::new(i),
                            ty,
                            compare,
                        }
                    }));
                    let mut fa = vec![svsim_mir::FmtArg::Literal(text.as_bytes())];
                    fa.extend(args.iter().map(|_| svsim_mir::FmtArg::Value));
                    let fmt = formats
                        .push(FormatSpec::from_args(&fa, svsim_logic::fmt::FmtRadix::Dec).unwrap());
                    (
                        FuncKind::SysArgs {
                            sys: *sys,
                            fmt: Some(fmt),
                            args: slots,
                        },
                        b,
                    )
                }
                FSpec::Function => (
                    FuncKind::Function,
                    body(Terminator::Return, &[L8], &[], &mut classes),
                ),
            };
        funcs.push(Func {
            kind,
            spec: MirSpecId::new(0),
            scope: MirScopeId::new(0),
            body: b,
            lifetime: Lifetime::Automatic,
            params: vec![],
            ret: None,
            span,
        });
    }
    let sens: IndexVec<SensId, SensList> = spec
        .sens
        .iter()
        .map(|items| SensList {
            items: items
                .iter()
                .map(|&(s, edge)| SensItem {
                    slot: LocalSigId::new(s as usize),
                    edge,
                })
                .collect(),
        })
        .collect();
    let mut lists: IndexVec<SignalId, Vec<ProcInstId>> = signals.iter().map(|_| vec![]).collect();
    for &(s, pi) in &spec.static_sens {
        lists[SignalId::new(s as usize)].push(ProcInstId::new(pi as usize));
    }
    let mut specs = IndexVec::new();
    specs.push(SpecInfo {
        name: names.intern("top"),
        n_slots,
        n_refs: 0,
        procs: procs.indices().collect(),
        funcs: funcs.indices().collect(),
        timescale: Timescale {
            unit: TimeExp::NS,
            precision: TimeExp::NS,
        },
        root_scope: MirScopeId::new(0),
        overrides: IndexVec::new(),
    });
    let mut scopes = IndexVec::new();
    scopes.push(ScopeInfo {
        spec: MirSpecId::new(0),
        parent: None,
        name: None,
        kind: ScopeKind::Module,
    });
    let mut insts = IndexVec::new();
    insts.push(InstInfo {
        spec: MirSpecId::new(0),
        parent: None,
        hier_name: names.intern("top"),
        slots: 0..n_slots,
        refs: 0..0,
    });
    let proc_insts = spec
        .proc_insts
        .iter()
        .map(|&p| ProcInst {
            proc: ProcId::new(p as usize),
            inst: InstId::new(0),
        })
        .collect();
    let mut init: Vec<InitAction> = signals
        .indices()
        .map(|sg| InitAction::Fill {
            sig: sg,
            value: InitFill::X,
        })
        .collect();
    init.extend(spec.extra_init.iter().cloned());
    MirDesign {
        layout: lb.finish(),
        static_sens: StaticSensTable::from_lists(&lists),
        signals,
        specs,
        insts,
        inst_slots,
        inst_refs: vec![],
        procs,
        proc_insts,
        funcs,
        sens,
        consts: ConstPool::new(),
        formats,
        scopes,
        drivers: IndexVec::new(),
        init,
        time_precision: TimeExp::NS,
        debug: DebugInfo::default(),
        nets: NetTable::default(),
    }
}

// ---------------------------------------------------------------------------------------------
// モックの Backend
// ---------------------------------------------------------------------------------------------

/// スレッドの操作。
#[derive(Clone, Debug)]
pub enum Op {
    /// トレース `"<now> <name>"`。
    T(&'static str),
    /// トレース `"<now> <name>#<ThreadId>"`。
    TTh(&'static str),
    /// 信号全体に既知の値を書く (`store`)。
    St(u32, u64),
    /// 4 値の信号全体に (aval, bval) を書く。
    StRaw(u32, u64, u64),
    /// ノンブロッキング代入 (値、遅延)。
    Nba(u32, u64, u64),
    /// 信号の値をトレース `"<now> r<sig>=<値>"` (X/Z を含めば `x`)。
    Rd(u32),
    Delay(u64),
    Wait(u32),
    WaitStatic,
    Done,
    Finish,
    Stop,
    /// 子 (ProcId) を順に spawn して Join。
    Fork(Vec<u32>),
    Trig(u32),
    Strobe(u32),
    Monitor(u32),
    Goto(u32),
    Fuel(u64),
    Sys(SysTaskId),
    /// push_call を n 回 (各回の結果をトレース) してから全部 pop する。
    PushCalls(u32),
    /// 自分のフレーム、env(1)、env(2)、env(1) の参照数をトレースする。
    FrameInfo,
    /// 自分のフレームのヘッダの後のワードを 0xdead で汚す。
    Scribble,
    /// 自分のフレームのヘッダの後のワードをトレースする。
    DumpFrame,
}

/// 関数 (run_func) の操作。
#[derive(Clone, Debug)]
pub enum FOp {
    T(&'static str),
    /// 信号の値を一時値に写す。
    Copy {
        temp: u32,
        sig: u32,
    },
    /// 今の時刻を一時値 (L8) に書く。
    Now {
        temp: u32,
    },
    /// 信号に書き、結果をトレースする (`"<now> store:ok"` / `"<now> store:RT0005"`)。
    St(u32, u64),
    Nba(u32, u64),
    Trig(u32),
    Rd(u32),
    Mode,
    Finish,
    Stop,
}

pub type Trace = Rc<RefCell<Vec<String>>>;

pub struct Mock {
    pub progs: Vec<Vec<Op>>,
    pub fprogs: Vec<Vec<FOp>>,
    pub trace: Trace,
}

impl Mock {
    pub fn new(progs: Vec<Vec<Op>>, fprogs: Vec<Vec<FOp>>) -> Self {
        Mock {
            progs,
            fprogs,
            trace: Rc::new(RefCell::new(Vec::new())),
        }
    }

    fn log(&self, cx: &RtCtx<'_>, s: String) {
        self.trace.borrow_mut().push(format!("{} {}", cx.now(), s));
    }
}

/// 信号の値の文字列 (幅 ≤ 64。X/Z を含めば `x`)。
pub fn val_str(design: &MirDesign, arena: &svsim_common::WordArena, sig: u32) -> String {
    let info = &design.signals[SignalId::new(sig as usize)];
    let w = arena.slice(info.storage.off, info.ty.storage_words());
    match info.ty {
        VType::Int {
            four_state: true, ..
        } if w[1] != 0 => "x".to_string(),
        _ => w[0].to_string(),
    }
}

/// 信号全体の値のワード列 (既知の値 `v`)。
pub fn value_words(ty: VType, a: u64, b: u64) -> Vec<u64> {
    match ty {
        VType::Int {
            four_state: true, ..
        } => vec![a, b],
        _ => vec![a],
    }
}

fn place(cx: &RtCtx<'_>, sig: u32) -> (ResolvedPlace, VType) {
    let s = SignalId::new(sig as usize);
    (
        ResolvedPlace::whole(cx.design(), s),
        cx.design().signals[s].ty,
    )
}

fn code_str(e: &RuntimeError) -> &'static str {
    e.code().0
}

impl Backend for Mock {
    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend {
        loop {
            let top = cx.top(th).clone();
            let pc = top.resume.index();
            let op = match top.code {
                CodeRef::Proc(p) => self.progs[p.index()].get(pc).cloned(),
                CodeRef::Func(_) => None,
            }
            .unwrap_or(Op::Done);
            cx.set_resume(th, BlockId::new(pc + 1));
            match op {
                Op::T(s) => self.log(cx, s.to_string()),
                Op::TTh(s) => self.log(cx, format!("{s}#{}", th.index())),
                Op::St(sig, v) => {
                    let (p, ty) = place(cx, sig);
                    let w = value_words(ty, v, 0);
                    if let Err(e) = cx.store(p, ValueRef::new(ty, &w)) {
                        return Suspend::Error(e);
                    }
                }
                Op::StRaw(sig, a, b) => {
                    let (p, ty) = place(cx, sig);
                    let w = value_words(ty, a, b);
                    if let Err(e) = cx.store(p, ValueRef::new(ty, &w)) {
                        return Suspend::Error(e);
                    }
                }
                Op::Nba(sig, v, d) => {
                    let (p, ty) = place(cx, sig);
                    let w = value_words(ty, v, 0);
                    if let Err(e) = cx.schedule_nba(p, ValueRef::new(ty, &w), d) {
                        return Suspend::Error(e);
                    }
                }
                Op::Rd(sig) => {
                    let v = val_str(cx.design(), cx.arena(), sig);
                    self.log(cx, format!("r{sig}={v}"));
                }
                Op::Delay(ticks) => return Suspend::Delay { ticks },
                Op::Wait(s) => {
                    return Suspend::Wait {
                        sens: SensId::new(s as usize),
                    };
                }
                Op::WaitStatic => return Suspend::WaitStatic,
                Op::Done => return Suspend::Done,
                Op::Finish => return Suspend::Finish { verbosity: 1 },
                Op::Stop => return Suspend::Stop,
                Op::Fork(children) => {
                    for c in children {
                        if let Err(e) = cx.spawn(th, ProcId::new(c as usize), top.inst, top.frame) {
                            return Suspend::Error(e);
                        }
                    }
                    return Suspend::Join;
                }
                Op::Trig(sig) => {
                    if let Err(e) = cx.trigger(SignalId::new(sig as usize)) {
                        return Suspend::Error(e);
                    }
                }
                Op::Strobe(f) => cx.strobe(FuncId::new(f as usize), top.inst),
                Op::Monitor(f) => cx.monitor(FuncId::new(f as usize), top.inst),
                Op::Goto(pc) => cx.set_resume(th, BlockId::new(pc as usize)),
                Op::Fuel(n) => {
                    if let Err(e) = cx.consume_fuel(n) {
                        return Suspend::Error(e);
                    }
                }
                Op::Sys(id) => match cx.sys_task(
                    id,
                    top.inst,
                    MirScopeId::new(0),
                    InstLoc {
                        code: top.code,
                        block: BlockId::new(0),
                        index: 0,
                    },
                    None,
                    &[],
                    &mut [],
                ) {
                    SysOutcome::Continue => {}
                    SysOutcome::Finish { verbosity } => return Suspend::Finish { verbosity },
                    SysOutcome::Stop => return Suspend::Stop,
                    SysOutcome::Error(e) => return Suspend::Error(e),
                },
                Op::PushCalls(n) => {
                    let mut pushed = 0;
                    for k in 1..=n {
                        let act = Activation {
                            code: CodeRef::Func(FuncId::new(0)),
                            inst: top.inst,
                            frame: FrameRef::NONE,
                            resume: BlockId::new(0),
                            call_block: Some(BlockId::new(pc)),
                        };
                        match cx.push_call(th, act) {
                            Ok(()) => {
                                pushed += 1;
                                self.log(cx, format!("call{k}:ok"));
                            }
                            Err(e) => self.log(cx, format!("call{k}:{}", code_str(&e))),
                        }
                    }
                    for _ in 0..pushed {
                        cx.pop_call(th);
                    }
                }
                Op::FrameInfo => {
                    let f = top.frame;
                    let e1 = cx.frames().env(f, 1);
                    let e2 = cx.frames().env(f, 2);
                    let r1 = if e1.is_none() {
                        0
                    } else {
                        cx.frames().refs(e1)
                    };
                    self.log(
                        cx,
                        format!(
                            "frame={} env1={} env2={} refs1={}",
                            f.as_u32() as i64,
                            fr(e1),
                            fr(e2),
                            r1
                        ),
                    );
                }
                Op::Scribble => {
                    let f = top.frame;
                    let n = cx.frames().size_of(f) - FRAME_HEADER_WORDS;
                    cx.frames_mut()
                        .words_mut(f, FRAME_HEADER_WORDS, n)
                        .fill(0xdead);
                }
                Op::DumpFrame => {
                    let f = top.frame;
                    let n = cx.frames().size_of(f) - FRAME_HEADER_WORDS;
                    let w = cx.frames().words(f, FRAME_HEADER_WORDS, n).to_vec();
                    self.log(cx, format!("words={w:x?}"));
                }
            }
        }
    }

    fn run_func(
        &mut self,
        f: FuncId,
        _inst: InstId,
        frame: FrameRef,
        cx: &mut RtCtx<'_>,
    ) -> Result<FuncOutcome, RuntimeError> {
        let prog = self.fprogs[f.index()].clone();
        for op in prog {
            match op {
                FOp::T(s) => self.log(cx, s.to_string()),
                FOp::Copy { temp, sig } => {
                    let s = SignalId::new(sig as usize);
                    let info = &cx.design().signals[s];
                    let n = info.ty.storage_words();
                    let v = cx.arena().slice(info.storage.off, n).to_vec();
                    let off = cx.design().funcs[f].body.temps[TempId::new(temp as usize)].off;
                    cx.frames_mut().words_mut(frame, off, n).copy_from_slice(&v);
                }
                FOp::Now { temp } => {
                    let now = cx.now();
                    let off = cx.design().funcs[f].body.temps[TempId::new(temp as usize)].off;
                    cx.frames_mut()
                        .words_mut(frame, off, 2)
                        .copy_from_slice(&[now & 0xff, 0]);
                }
                FOp::St(sig, v) => {
                    let (p, ty) = place(cx, sig);
                    let w = value_words(ty, v, 0);
                    let r = cx.store(p, ValueRef::new(ty, &w));
                    let s = r.err().map_or("ok", |e| code_str(&e));
                    self.log(cx, format!("store:{s}"));
                }
                FOp::Nba(sig, v) => {
                    let (p, ty) = place(cx, sig);
                    let w = value_words(ty, v, 0);
                    let r = cx.schedule_nba(p, ValueRef::new(ty, &w), 0);
                    let s = r.err().map_or("ok", |e| code_str(&e));
                    self.log(cx, format!("nba:{s}"));
                }
                FOp::Trig(sig) => {
                    let r = cx.trigger(SignalId::new(sig as usize));
                    let s = r.err().map_or("ok", |e| code_str(&e));
                    self.log(cx, format!("trigger:{s}"));
                }
                FOp::Rd(sig) => {
                    let v = val_str(cx.design(), cx.arena(), sig);
                    self.log(cx, format!("r{sig}={v}"));
                }
                FOp::Mode => {
                    let m = cx.mode();
                    self.log(cx, format!("mode={m:?}"));
                }
                FOp::Finish => return Ok(FuncOutcome::Finish { verbosity: 1 }),
                FOp::Stop => return Ok(FuncOutcome::Stop),
            }
        }
        Ok(FuncOutcome::Done)
    }
}

fn fr(f: FrameRef) -> String {
    if f.is_none() {
        "none".into()
    } else {
        f.as_u32().to_string()
    }
}

/// テストの道具一式。
pub struct Harness {
    pub sim: Simulation<Mock>,
    pub out: MemorySink,
    pub trace: Trace,
}

impl Harness {
    pub fn new(spec: &Spec, progs: Vec<Vec<Op>>, fprogs: Vec<Vec<FOp>>, opts: SimOptions) -> Self {
        let d = Arc::new(build(spec));
        let mock = Mock::new(progs, fprogs);
        let trace = mock.trace.clone();
        let out = MemorySink::new();
        let sim = Simulation::new(d, mock, opts, Box::new(out.clone()));
        Harness { sim, out, trace }
    }

    pub fn with_order(
        spec: &Spec,
        progs: Vec<Vec<Op>>,
        fprogs: Vec<Vec<FOp>>,
        order: SchedOrder,
    ) -> Self {
        Self::new(
            spec,
            progs,
            fprogs,
            SimOptions {
                sched_order: order,
                ..SimOptions::default()
            },
        )
    }

    pub fn trace(&self) -> Vec<String> {
        self.trace.borrow().clone()
    }

    pub fn val(&self, sig: u32) -> String {
        val_str(self.sim.design(), self.sim.arena(), sig)
    }

    /// トレースのうち `prefix` で始まるもの。
    pub fn trace_at(&self, prefix: &str) -> Vec<String> {
        self.trace()
            .into_iter()
            .filter(|s| s.starts_with(prefix))
            .collect()
    }
}

/// `"<t> <s>"` の列を作る。
pub fn tr(items: &[(u64, &str)]) -> Vec<String> {
    items.iter().map(|(t, s)| format!("{t} {s}")).collect()
}

pub fn tid(i: usize) -> ThreadId {
    ThreadId::new(i)
}

pub fn sid(i: usize) -> SignalId {
    SignalId::new(i)
}
