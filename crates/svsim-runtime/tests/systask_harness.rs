//! システムタスクのテストの共通部品 (M1-T16)。`systask_format.rs`・`systask_tasks.rs` が
//! `#[path]` で取り込む (単独のテストとしてはテストを持たない)。
//!
//! - 設計はインスタンス 1 個 (`top`)、`initial` 1 個。信号・書式・合成関数 (`$strobe`/`$monitor`)・
//!   スコープ・時間の単位を [`Tb`] で指定する。名前は [`Tb::names`] (Interner) に登録する。
//! - Backend は手続きを「クロージャの列」で持つ ([`Steps`])。再開ブロックの番号をプログラムカウンタに使う。

#![allow(dead_code, missing_docs)]

use std::sync::Arc;

use svsim_common::source::{FileOrigin, SourceMap, Span};
use svsim_common::{ArenaLayoutBuilder, Idx, IndexVec, Interner};
use svsim_mir::fmt::{FmtArg, FormatSpec};
use svsim_mir::*;
use svsim_runtime::*;

/// 信号の宣言。
#[derive(Clone, Debug)]
pub struct SigDecl {
    pub ty: VType,
    /// unpacked 配列なら次元 (`[l:r]`)。
    pub dims: Option<(i64, i64)>,
}

/// 合成関数の記述: (タスク, 書式の番号, 引数 (型, compare))。
pub type FuncDecl = (SysTaskId, Option<u32>, Vec<(VType, bool)>);

/// 設計の記述。
pub struct Tb {
    pub names: Interner,
    pub sigs: Vec<SigDecl>,
    pub formats: Vec<FormatSpec>,
    /// 合成関数: (タスク, 書式, 引数 (型, compare))。
    pub funcs: Vec<FuncDecl>,
    /// モジュールの中のスコープ (名前, 親の番号)。番号 0 はモジュール。
    pub scopes: Vec<(String, u32, ScopeKind)>,
    pub precision: TimeExp,
    pub unit: TimeExp,
    pub inst_name: String,
}

impl Default for Tb {
    fn default() -> Self {
        Tb {
            names: Interner::new(),
            sigs: Vec::new(),
            formats: Vec::new(),
            funcs: Vec::new(),
            scopes: Vec::new(),
            precision: TimeExp::NS,
            unit: TimeExp::NS,
            inst_name: "top".into(),
        }
    }
}

impl Tb {
    pub fn sig(mut self, ty: VType) -> Self {
        self.sigs.push(SigDecl { ty, dims: None });
        self
    }
    pub fn mem(mut self, ty: VType, l: i64, r: i64) -> Self {
        self.sigs.push(SigDecl {
            ty,
            dims: Some((l, r)),
        });
        self
    }
    /// 書式を足して番号を返す。
    pub fn format(&mut self, spec: FormatSpec) -> u32 {
        self.formats.push(spec);
        (self.formats.len() - 1) as u32
    }
    pub fn timescale(mut self, unit: TimeExp, precision: TimeExp) -> Self {
        self.unit = unit;
        self.precision = precision;
        self
    }

    pub fn build(mut self) -> (MirDesign, Interner) {
        let mut sm = SourceMap::new();
        let file = sm.add_file(
            FileOrigin::Virtual { name: "t.v".into() },
            b"module top; endmodule\n".to_vec(),
        );
        let span = Span::new(file, 0, 6);
        let mut lb = ArenaLayoutBuilder::new();
        let mut signals = IndexVec::new();
        for (i, d) in self.sigs.iter().enumerate() {
            let array = d
                .dims
                .map(|(l, r)| ArrayLayout::new(vec![(l, r)], d.ty.storage_words()).unwrap());
            let words = match &array {
                Some(a) => a.total_words().unwrap(),
                None => d.ty.storage_words(),
            };
            let off = lb.alloc(words, 1).unwrap();
            signals.push(SignalInfo {
                name: self.names.intern(&format!("s{i}")),
                inst: InstId::new(0),
                scope: MirScopeId::new(0),
                kind: SignalKind::Var,
                ty: d.ty,
                storage: Storage { off, array },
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
        procs.push(Proc {
            kind: ProcKind::Initial,
            spec: MirSpecId::new(0),
            scope: MirScopeId::new(0),
            body: body(Terminator::Halt, &[], &mut classes),
            span,
        });
        let mut funcs = IndexVec::new();
        for (sys, fmt, args) in &self.funcs {
            let temps: Vec<VType> = args.iter().map(|a| a.0).collect();
            let b = body(Terminator::Return, &temps, &mut classes);
            let slots = args
                .iter()
                .enumerate()
                .map(|(i, &(ty, compare))| SysArgSlot::Val {
                    temp: TempId::new(i),
                    ty,
                    compare,
                })
                .collect();
            funcs.push(Func {
                kind: FuncKind::SysArgs {
                    sys: *sys,
                    fmt: fmt.map(|f| FmtId::new(f as usize)),
                    args: slots,
                },
                spec: MirSpecId::new(0),
                scope: MirScopeId::new(0),
                body: b,
                lifetime: Lifetime::Automatic,
                params: vec![],
                ret: None,
                span,
            });
        }
        let lists: IndexVec<SignalId, Vec<ProcInstId>> = signals.iter().map(|_| vec![]).collect();
        let mut specs = IndexVec::new();
        specs.push(SpecInfo {
            name: self.names.intern("top_mod"),
            n_slots,
            n_refs: 0,
            procs: procs.indices().collect(),
            funcs: funcs.indices().collect(),
            timescale: Timescale {
                unit: self.unit,
                precision: self.precision,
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
        for (name, parent, kind) in &self.scopes {
            scopes.push(ScopeInfo {
                spec: MirSpecId::new(0),
                parent: Some(MirScopeId::new(*parent as usize)),
                name: Some(self.names.intern(name)),
                kind: *kind,
            });
        }
        let mut insts = IndexVec::new();
        insts.push(InstInfo {
            spec: MirSpecId::new(0),
            parent: None,
            hier_name: self.names.intern(&self.inst_name),
            slots: 0..n_slots,
            refs: 0..0,
        });
        let proc_insts = IndexVec::from_raw(vec![ProcInst {
            proc: ProcId::new(0),
            inst: InstId::new(0),
        }]);
        let init: Vec<InitAction> = signals
            .indices()
            .map(|sg| InitAction::Fill {
                sig: sg,
                value: InitFill::X,
            })
            .collect();
        let d = MirDesign {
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
            sens: IndexVec::new(),
            consts: ConstPool::new(),
            formats: IndexVec::from_raw(std::mem::take(&mut self.formats)),
            scopes,
            drivers: IndexVec::new(),
            init,
            time_precision: self.precision,
            debug: DebugInfo::default(),
            nets: NetTable::default(),
        };
        (d, self.names)
    }
}

fn body(term: Terminator, temps: &[VType], classes: &mut FrameClasses) -> Body {
    let mut fb = FrameBuilder::new();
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
        autos: IndexVec::new(),
        frame: fb.finish(classes),
        args: vec![],
        sys_args: vec![],
        strs: vec![],
    }
}

// ---------------------------------------------------------------------------------------------
// Backend
// ---------------------------------------------------------------------------------------------

/// 手続きの 1 歩。`Some` を返したらそこで中断する。
pub type Step = Box<dyn FnMut(&mut RtCtx<'_>) -> Option<Suspend>>;
/// 合成関数の 1 歩 (フレームの一時値を書く)。
pub type FStep = Box<dyn FnMut(&mut RtCtx<'_>, FuncId, FrameRef) -> Option<FuncOutcome>>;

pub struct Steps {
    pub proc: Vec<Step>,
    pub funcs: Vec<Vec<FStep>>,
}

impl Backend for Steps {
    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend {
        loop {
            let pc = cx.top(th).resume.index();
            let Some(step) = self.proc.get_mut(pc) else {
                return Suspend::Done;
            };
            cx.set_resume(th, BlockId::new(pc + 1));
            if let Some(s) = step(cx) {
                return s;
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
        for step in self.funcs[f.index()].iter_mut() {
            if let Some(o) = step(cx, f, frame) {
                return Ok(o);
            }
        }
        Ok(FuncOutcome::Done)
    }
}

pub struct Run {
    pub sim: Simulation<Steps>,
    pub out: MemorySink,
    pub result: SimResult,
}

impl Run {
    pub fn stdout(&self) -> String {
        self.out.stdout_string()
    }
    /// 信号 `sig` の値のワード列 (配列なら全体)。
    pub fn words(&self, sig: usize) -> Vec<u64> {
        let d = self.sim.design();
        let si = &d.signals[SignalId::new(sig)];
        let n = match &si.storage.array {
            Some(a) => a.total_words().unwrap(),
            None => si.ty.storage_words(),
        };
        self.sim.arena().slice(si.storage.off, n).to_vec()
    }
    /// 配列 `sig` の要素 `idx` のワード列。
    pub fn elem(&self, sig: usize, idx: i64) -> Vec<u64> {
        let d = self.sim.design();
        let si = &d.signals[SignalId::new(sig)];
        let a = si.storage.array.as_ref().unwrap();
        let off = a.elem_offset(si.storage.off, &[idx]).unwrap();
        self.sim.arena().slice(off, a.elem_words).to_vec()
    }
}

/// [`run`] と同じだが、名前の表を与える (`%m`、`$printtimescale` が名前で表示する。M1-T23)。
pub fn run_named(
    design: MirDesign,
    proc: Vec<Step>,
    funcs: Vec<Vec<FStep>>,
    plusargs: &[&str],
    names: Interner,
) -> Run {
    run_full(design, proc, funcs, plusargs, Some(names), None)
}

pub fn run(design: MirDesign, proc: Vec<Step>, funcs: Vec<Vec<FStep>>, plusargs: &[&str]) -> Run {
    run_full(design, proc, funcs, plusargs, None, None)
}

/// 名前の表とソースの表を与えて実行する (M1-T23)。
pub fn run_full(
    design: MirDesign,
    proc: Vec<Step>,
    funcs: Vec<Vec<FStep>>,
    plusargs: &[&str],
    names: Option<Interner>,
    sources: Option<SourceMap>,
) -> Run {
    let out = MemorySink::new();
    let opts = SimOptions {
        plusargs: plusargs.iter().map(|s| s.to_string()).collect(),
        ..SimOptions::default()
    };
    let mut sim = Simulation::new(
        Arc::new(design),
        Steps { proc, funcs },
        opts,
        Box::new(out.clone()),
    );
    if let Some(n) = names {
        sim.set_interner(Arc::new(n));
    }
    if let Some(sm) = sources {
        sim.set_source_map(Arc::new(sm));
    }
    let result = sim.run();
    Run { sim, out, result }
}

// ---------------------------------------------------------------------------------------------
// 値と呼び出し
// ---------------------------------------------------------------------------------------------

/// テスト用の値。
#[derive(Clone, Debug)]
pub enum V {
    /// 整数 (幅、符号、aval、bval)。4 値。
    I(u32, bool, u64, u64),
    /// 2 値の整数。
    B(u32, bool, u64),
    /// 実数。
    R(f64),
    /// 文字列リテラル (エスケープ処理済みのバイト列。書式としては生の文字列として解析する)。
    S(&'static str),
    /// 空の引数。
    E,
}

impl V {
    pub fn ty(&self) -> VType {
        match *self {
            V::I(w, s, ..) => VType::int(w, s, true),
            V::B(w, s, _) => VType::int(w, s, false),
            V::R(_) => VType::Real,
            V::S(_) | V::E => VType::Void,
        }
    }
    pub fn words(&self) -> Vec<u64> {
        match *self {
            V::I(w, _, a, b) => {
                let nw = w.div_ceil(64) as usize;
                let mut v = vec![0; 2 * nw];
                v[0] = a;
                v[nw] = b;
                v
            }
            V::B(w, _, a) => {
                let mut v = vec![0; w.div_ceil(64) as usize];
                v[0] = a;
                v
            }
            V::R(r) => vec![r.to_bits()],
            _ => vec![],
        }
    }
    pub fn fmt_arg(&self) -> FmtArg<'static> {
        match self {
            V::S(s) => FmtArg::Literal(s.as_bytes()),
            V::E => FmtArg::Empty,
            _ => FmtArg::Value,
        }
    }
}

/// `vals` の各値のワード列を保持して `SysArgValue` の列を作り、`f` に渡す。
pub fn with_args<R>(vals: &[V], f: impl FnOnce(&[SysArgValue<'_>]) -> R) -> R {
    let words: Vec<Vec<u64>> = vals.iter().map(V::words).collect();
    let args: Vec<SysArgValue<'_>> = vals
        .iter()
        .zip(&words)
        .map(|(v, w)| match v {
            V::S(s) => SysArgValue::Str(s.as_bytes()),
            V::E => SysArgValue::Empty,
            _ => SysArgValue::Value(ValueRef::new(v.ty(), w)),
        })
        .collect();
    f(&args)
}

/// 書式を引数の列から作る (§21.2.1)。
pub fn spec_of(vals: &[V], radix: svsim_logic::fmt::FmtRadix) -> FormatSpec {
    let fa: Vec<FmtArg<'_>> = vals.iter().map(V::fmt_arg).collect();
    FormatSpec::from_args(&fa, radix).unwrap()
}

pub fn loc() -> InstLoc {
    InstLoc {
        code: CodeRef::Proc(ProcId::new(0)),
        block: BlockId::new(0),
        index: 0,
    }
}

/// インスタンス 0・スコープ `scope` で `sys_task` を呼ぶ。
pub fn task_in(
    cx: &mut RtCtx<'_>,
    id: SysTaskId,
    scope: u32,
    fmt: Option<u32>,
    vals: &[V],
) -> SysOutcome {
    with_args(vals, |a| {
        cx.sys_task(
            id,
            InstId::new(0),
            MirScopeId::new(scope as usize),
            loc(),
            fmt.map(|f| FmtId::new(f as usize)),
            a,
            &mut [],
        )
    })
}

/// 書き戻しの引数 (第 `out_pos` 引数。型 `out_ty`、今の値 `cur`) を持つ `sys_task` を呼ぶ (M1-T23)。
/// 戻り値は (結果, 書かれたか, 書き戻しの値)。
pub fn task_out(
    cx: &mut RtCtx<'_>,
    id: SysTaskId,
    fmt: Option<u32>,
    vals: &[V],
    out_pos: usize,
    out_ty: VType,
    cur: &[u64],
) -> (SysOutcome, bool, Vec<u64>) {
    let mut w = cur.to_vec();
    let (r, written) = with_args_out(vals, out_pos, |a| {
        let mut outs = [SysOut::new(ValueMut::new(out_ty, &mut w))];
        let r = cx.sys_task(
            id,
            InstId::new(0),
            MirScopeId::new(0),
            loc(),
            fmt.map(|f| FmtId::new(f as usize)),
            a,
            &mut outs,
        );
        (r, outs[0].written)
    });
    (r, written, w)
}

/// `sys_func` を書き戻しの引数付きで呼ぶ (M1-T23)。戻り値は (結果, 書かれたか, 書き戻しの値)。
pub fn func_out(
    cx: &mut RtCtx<'_>,
    id: SysFuncId,
    ty: VType,
    vals: &[V],
    out_pos: usize,
    out_ty: VType,
    cur: &[u64],
) -> (Vec<u64>, bool, Vec<u64>) {
    let mut w = cur.to_vec();
    let mut d = vec![0u64; ty.storage_words() as usize];
    let written = with_args_out(vals, out_pos, |a| {
        let mut outs = [SysOut::new(ValueMut::new(out_ty, &mut w))];
        cx.sys_func(id, InstId::new(0), a, &mut outs, ValueMut::new(ty, &mut d))
            .unwrap();
        outs[0].written
    });
    (d, written, w)
}

/// [`with_args`] と同じだが、位置 `out_pos` の引数 (`vals` の中の仮の値) を `SysArgValue::Out(0)` に置き換える。
pub fn with_args_out<R>(vals: &[V], out_pos: usize, f: impl FnOnce(&[SysArgValue<'_>]) -> R) -> R {
    with_args(vals, |a| {
        let mut v = a.to_vec();
        v[out_pos] = SysArgValue::Out(0);
        f(&v)
    })
}

pub fn task(cx: &mut RtCtx<'_>, id: SysTaskId, fmt: Option<u32>, vals: &[V]) -> SysOutcome {
    task_in(cx, id, 0, fmt, vals)
}

/// 手続きの 1 歩: `sys_task` を呼び、`Continue` 以外なら中断する。
pub fn step_task(id: SysTaskId, fmt: Option<u32>, vals: Vec<V>) -> Step {
    Box::new(move |cx| match task(cx, id, fmt, &vals) {
        SysOutcome::Continue => None,
        SysOutcome::Finish { verbosity } => Some(Suspend::Finish { verbosity }),
        SysOutcome::Stop => Some(Suspend::Stop),
        SysOutcome::Error(e) => Some(Suspend::Error(e)),
    })
}

pub fn step_delay(ticks: u64) -> Step {
    Box::new(move |_| Some(Suspend::Delay { ticks }))
}

/// 信号全体に書く。
pub fn step_store(sig: usize, v: V) -> Step {
    Box::new(move |cx| {
        let s = SignalId::new(sig);
        let w = v.words();
        let p = ResolvedPlace::whole(cx.design(), s);
        cx.store(p, ValueRef::new(v.ty(), &w))
            .err()
            .map(Suspend::Error)
    })
}

/// 合成関数の 1 歩: 一時値 `temp` に信号 `sig` の値を写す。
pub fn fstep_copy(temp: usize, sig: usize) -> FStep {
    Box::new(move |cx, f, frame| {
        let s = SignalId::new(sig);
        let info = &cx.design().signals[s];
        let n = info.ty.storage_words();
        let v = cx.arena().slice(info.storage.off, n).to_vec();
        let off = cx.design().funcs[f].body.temps[TempId::new(temp)].off;
        cx.frames_mut().words_mut(frame, off, n).copy_from_slice(&v);
        None
    })
}

/// 合成関数の 1 歩: 一時値 `temp` に値を書く。
pub fn fstep_set(temp: usize, v: V) -> FStep {
    Box::new(move |cx, f, frame| {
        let w = v.words();
        let off = cx.design().funcs[f].body.temps[TempId::new(temp)].off;
        cx.frames_mut()
            .words_mut(frame, off, w.len() as u32)
            .copy_from_slice(&w);
        None
    })
}

/// 合成関数の 1 歩: 一時値 `temp` (64 ビット 4 値) に `$time` を書く (`sys_func` 経由)。
pub fn fstep_time(temp: usize) -> FStep {
    Box::new(move |cx, f, frame| {
        let mut w = [0u64; 2];
        cx.sys_func(
            SysFuncId::Time,
            InstId::new(0),
            &[],
            &mut [],
            ValueMut::new(VType::TIME, &mut w),
        )
        .unwrap();
        let off = cx.design().funcs[f].body.temps[TempId::new(temp)].off;
        cx.frames_mut().words_mut(frame, off, 2).copy_from_slice(&w);
        None
    })
}
