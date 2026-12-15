//! VCD の出力のテスト (IEEE 1800-2023 §21.7、plan.md §6.7、test-plan M1-TC73、M1-T17)。
//!
//! 手で組んだ MIR (検証器を通す) を、スクリプトで動くモックの Backend で `Simulation` に実行させ、
//! VCD を [`MemoryVcd`] に書かせてゴールドと比べる。最後のテストは設計集の `shift_register` を同じ動作の
//! MIR + モックで再現し、差分テストの正規化 (svsim-difftest の VCD の解析・比較) で Icarus の期待 VCD と
//! 一致することを確かめる (plan.md §9.3)。

#![allow(missing_docs)]

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use svsim_common::diag::Severity;
use svsim_common::source::{FileOrigin, SourceMap, Span};
use svsim_common::{ArenaLayoutBuilder, Idx, IndexVec, Interner};
use svsim_mir::*;
use svsim_runtime::vcd::{FileVcdOpener, MemoryVcd, id_code};
use svsim_runtime::*;

/// 差分テストの VCD の解析と比較 (plan.md §9.3)。
use svsim_difftest::vcd as difftest_vcd;

const L1: VType = VType::LOGIC1;
const L4: VType = VType::int(4, false, true);
const L5: VType = VType::int(5, false, true);
const L8: VType = VType::int(8, false, true);
const L16: VType = VType::int(16, false, true);

// ---------------------------------------------------------------------------------------------
// モックの Backend: プロセスごとの操作の列。再開ブロックの番号をプログラムカウンタに使う。
// ---------------------------------------------------------------------------------------------

/// 値 (aval, bval)。幅 ≤ 64。実数は (ビット列, 0)。
type V = (u64, u64);
/// 式: 信号の値を読んで値を作る。
type E = Rc<dyn Fn(&RtCtx<'_>) -> V>;

#[derive(Clone)]
enum Arg {
    Int(i64),
    Str(&'static str),
    /// (インスタンス, スコープ): backend が解決した後のスコープの引数 (M1-T24)。
    Scope(u32, u32),
    /// (インスタンス, 信号): backend が解決した後の信号の引数 (M1-T24)。
    Sig(u32, u32),
}

#[derive(Clone)]
enum Op {
    /// ブロッキング代入 (`store`)。
    Set(u32, E),
    /// ノンブロッキング代入 (遅延 0)。
    Nba(u32, E),
    Delay(u64),
    /// 感度リスト (SensId) を待つ。
    Wait(u32),
    WaitStatic,
    /// 式が既知の非 0 でなければ pc へ跳ぶ。
    JmpIfNot(E, usize),
    Goto(usize),
    Sys(SysTaskId, Vec<Arg>),
    Trig(u32),
    /// 信号全体にワード列をそのまま書く (幅 > 64 用)。
    SetWords(u32, Vec<u64>),
    Finish,
    Stop,
    Done,
}

struct Mock {
    progs: Vec<Vec<Op>>,
}

fn rd(cx: &RtCtx<'_>, sig: u32) -> V {
    let info = &cx.design().signals[SignalId::new(sig as usize)];
    let w = cx.arena().slice(info.storage.off, info.ty.storage_words());
    match info.ty {
        VType::Int {
            four_state: true, ..
        } => (w[0], w[1]),
        _ => (w[0], 0),
    }
}

fn mask(ty: VType) -> u64 {
    match ty.width() {
        Some(64) | None => u64::MAX,
        Some(w) => (1u64 << w) - 1,
    }
}

fn store(cx: &mut RtCtx<'_>, sig: u32, v: V, nba: bool) -> Result<(), RuntimeError> {
    let s = SignalId::new(sig as usize);
    let ty = cx.design().signals[s].ty;
    let m = mask(ty);
    let w: Vec<u64> = match ty {
        VType::Int {
            four_state: true, ..
        } => vec![v.0 & m, v.1 & m],
        VType::Int { .. } => vec![v.0 & m],
        _ => vec![v.0],
    };
    let p = ResolvedPlace::whole(cx.design(), s);
    if nba {
        cx.schedule_nba(p, ValueRef::new(ty, &w), 0)
    } else {
        cx.store(p, ValueRef::new(ty, &w))
    }
}

impl Backend for Mock {
    fn run_proc(&mut self, th: ThreadId, cx: &mut RtCtx<'_>) -> Suspend {
        loop {
            let top = cx.top(th).clone();
            let pc = top.resume.index();
            let CodeRef::Proc(p) = top.code else {
                return Suspend::Done;
            };
            let op = self.progs[p.index()].get(pc).cloned().unwrap_or(Op::Done);
            cx.set_resume(th, BlockId::new(pc + 1));
            match op {
                Op::Set(sig, e) => {
                    let v = e(cx);
                    if let Err(e) = store(cx, sig, v, false) {
                        return Suspend::Error(e);
                    }
                }
                Op::Nba(sig, e) => {
                    let v = e(cx);
                    if let Err(e) = store(cx, sig, v, true) {
                        return Suspend::Error(e);
                    }
                }
                Op::Delay(ticks) => return Suspend::Delay { ticks },
                Op::Wait(s) => {
                    return Suspend::Wait {
                        sens: SensId::new(s as usize),
                    };
                }
                Op::WaitStatic => return Suspend::WaitStatic,
                Op::JmpIfNot(e, to) => {
                    let (a, b) = e(cx);
                    if !(a != 0 && b == 0) {
                        cx.set_resume(th, BlockId::new(to));
                    }
                }
                Op::Goto(to) => cx.set_resume(th, BlockId::new(to)),
                Op::Sys(id, args) => {
                    let ints: Vec<[u64; 2]> = args
                        .iter()
                        .map(|a| match a {
                            Arg::Int(v) => [*v as u64 & 0xffff_ffff, 0],
                            _ => [0, 0],
                        })
                        .collect();
                    let vals: Vec<SysArgValue<'_>> = args
                        .iter()
                        .zip(&ints)
                        .map(|(a, w)| match a {
                            Arg::Int(_) => SysArgValue::Value(ValueRef::new(VType::INTEGER, w)),
                            Arg::Str(s) => SysArgValue::Str(s.as_bytes()),
                            Arg::Scope(i, s) => SysArgValue::Scope {
                                inst: InstId::new(*i as usize),
                                scope: MirScopeId::new(*s as usize),
                            },
                            Arg::Sig(i, g) => SysArgValue::Sig {
                                inst: InstId::new(*i as usize),
                                sig: SignalId::new(*g as usize),
                            },
                        })
                        .collect();
                    let loc = InstLoc {
                        code: top.code,
                        block: BlockId::new(0),
                        index: 0,
                    };
                    match cx.sys_task(id, top.inst, MirScopeId::new(0), loc, None, &vals, &mut []) {
                        SysOutcome::Continue => {}
                        SysOutcome::Finish { verbosity } => return Suspend::Finish { verbosity },
                        SysOutcome::Stop => return Suspend::Stop,
                        SysOutcome::Error(e) => return Suspend::Error(e),
                    }
                }
                Op::Trig(sig) => {
                    if let Err(e) = cx.trigger(SignalId::new(sig as usize)) {
                        return Suspend::Error(e);
                    }
                }
                Op::SetWords(sig, w) => {
                    let s = SignalId::new(sig as usize);
                    let ty = cx.design().signals[s].ty;
                    let p = ResolvedPlace::whole(cx.design(), s);
                    if let Err(e) = cx.store(p, ValueRef::new(ty, &w)) {
                        return Suspend::Error(e);
                    }
                }
                Op::Finish => return Suspend::Finish { verbosity: 0 },
                Op::Stop => return Suspend::Stop,
                Op::Done => return Suspend::Done,
            }
        }
    }

    fn run_func(
        &mut self,
        _f: FuncId,
        _inst: InstId,
        _frame: FrameRef,
        _cx: &mut RtCtx<'_>,
    ) -> Result<FuncOutcome, RuntimeError> {
        Ok(FuncOutcome::Done)
    }
}

// ---------------------------------------------------------------------------------------------
// 設計の組み立て
// ---------------------------------------------------------------------------------------------

struct SigDef {
    name: &'static str,
    inst: u32,
    /// `None` はモジュールのスコープ。
    scope: Option<u32>,
    kind: SignalKind,
    ty: VType,
    aliases: Vec<(u32, &'static str, Option<VarDecl>)>,
    array: bool,
    /// 宣言の情報 (M1-T24)。
    decl: Option<VarDecl>,
}

struct ProcDef {
    inst: u32,
    kind: ProcKind,
    prog: Vec<Op>,
}

/// 設計の記述。インスタンスごとに特殊化を 1 つ作る (`same_spec_as` で共有もできる)。
/// どのインスタンスでも局所番号 `i` は `SignalId(i)` (全信号が見える)。
#[derive(Default)]
struct Tb {
    /// (完全な階層名, 親, 特殊化を共有するインスタンス)。
    insts: Vec<(&'static str, Option<u32>, Option<u32>)>,
    /// (インスタンス, 外側のスコープ (None はモジュール), 名前, 種類)。
    scopes: Vec<(u32, Option<u32>, &'static str, ScopeKind)>,
    sigs: Vec<SigDef>,
    procs: Vec<ProcDef>,
    sens: Vec<Vec<(u32, EdgeFilter)>>,
    /// (信号, ProcInstId)。
    static_sens: Vec<(u32, u32)>,
    /// (信号, 値) の定数の初期化子。
    consts: Vec<(u32, u64)>,
    /// 名前の無いスコープ (`scopes` の番号)。
    unnamed: Vec<u32>,
}

impl Tb {
    fn inst(&mut self, hier: &'static str, parent: Option<u32>) -> u32 {
        self.insts.push((hier, parent, None));
        (self.insts.len() - 1) as u32
    }
    fn inst_shared(&mut self, hier: &'static str, parent: Option<u32>, spec_of: u32) -> u32 {
        self.insts.push((hier, parent, Some(spec_of)));
        (self.insts.len() - 1) as u32
    }
    /// 名前付きのスコープ (番号は `scopes` の中の位置)。
    fn scope(&mut self, inst: u32, parent: Option<u32>, name: &'static str, k: ScopeKind) -> u32 {
        self.scopes.push((inst, parent, name, k));
        (self.scopes.len() - 1) as u32
    }
    fn sig(&mut self, name: &'static str, inst: u32, kind: SignalKind, ty: VType) -> u32 {
        self.sigs.push(SigDef {
            name,
            inst,
            scope: None,
            kind,
            ty,
            aliases: vec![],
            array: false,
            decl: None,
        });
        (self.sigs.len() - 1) as u32
    }
    fn var(&mut self, name: &'static str, inst: u32, ty: VType) -> u32 {
        self.sig(name, inst, SignalKind::Var, ty)
    }
    fn alias(&mut self, sig: u32, inst: u32, name: &'static str) {
        self.sigs[sig as usize].aliases.push((inst, name, None));
    }
    /// 宣言の情報付きの別名 (子の宣言。M1-T24)。
    fn alias_decl(&mut self, sig: u32, inst: u32, name: &'static str, d: VarDecl) {
        self.sigs[sig as usize].aliases.push((inst, name, Some(d)));
    }
    /// 宣言の情報を付ける (M1-T24)。
    fn decl(&mut self, sig: u32, d: VarDecl) {
        self.sigs[sig as usize].decl = Some(d);
    }
    fn proc(&mut self, inst: u32, kind: ProcKind, prog: Vec<Op>) -> u32 {
        self.procs.push(ProcDef { inst, kind, prog });
        (self.procs.len() - 1) as u32
    }
    fn sens(&mut self, items: &[(u32, EdgeFilter)]) -> u32 {
        self.sens.push(items.to_vec());
        (self.sens.len() - 1) as u32
    }

    /// (設計, 名前の表, モック, 特殊化のモジュールのスコープ (インスタンスごと), 名前付きスコープの番号)。
    fn build(self) -> Built {
        let mut names = Interner::new();
        let mut sm = SourceMap::new();
        let file = sm.add_file(
            FileOrigin::Virtual { name: "t.v".into() },
            b"module top; endmodule\n".to_vec(),
        );
        let span = Span::new(file, 0, 6);
        let n = self.sigs.len() as u32;

        // 特殊化とモジュールのスコープ。
        let mut specs: IndexVec<MirSpecId, SpecInfo> = IndexVec::new();
        let mut scopes: IndexVec<MirScopeId, ScopeInfo> = IndexVec::new();
        let mut inst_spec: Vec<MirSpecId> = Vec::new();
        for (i, &(hier, _, share)) in self.insts.iter().enumerate() {
            if let Some(o) = share {
                inst_spec.push(inst_spec[o as usize]);
                continue;
            }
            let sp = MirSpecId::new(specs.len());
            let root = scopes.push(ScopeInfo {
                spec: sp,
                parent: None,
                name: None,
                kind: ScopeKind::Module,
            });
            let mname = hier.rsplit('.').next().unwrap_or(hier);
            specs.push(SpecInfo {
                name: names.intern(&format!("m_{mname}_{i}")),
                n_slots: n,
                n_refs: 0,
                procs: vec![],
                funcs: vec![],
                timescale: Timescale {
                    unit: TimeExp::NS,
                    precision: TimeExp::NS,
                },
                root_scope: root,
                overrides: IndexVec::new(),
            });
            inst_spec.push(sp);
        }
        let root_of = |specs: &IndexVec<MirSpecId, SpecInfo>, inst: u32| {
            specs[inst_spec[inst as usize]].root_scope
        };
        // 名前付きスコープ。
        let mut named: Vec<MirScopeId> = Vec::new();
        for (si, &(inst, parent, name, kind)) in self.scopes.iter().enumerate() {
            let sp = inst_spec[inst as usize];
            let par = match parent {
                Some(p) => named[p as usize],
                None => root_of(&specs, inst),
            };
            named.push(scopes.push(ScopeInfo {
                spec: sp,
                parent: Some(par),
                name: if self.unnamed.contains(&(si as u32)) {
                    None
                } else {
                    Some(names.intern(name))
                },
                kind,
            }));
        }
        // 信号。
        let mut lb = ArenaLayoutBuilder::new();
        let mut signals: IndexVec<SignalId, SignalInfo> = IndexVec::new();
        for s in &self.sigs {
            let words = s.ty.storage_words();
            let (off, array) = if s.array {
                let lay = ArrayLayout::new(vec![(0, 3)], words).unwrap();
                let off = lb.alloc(words * 4, 1).unwrap();
                (off, Some(lay))
            } else {
                (lb.alloc(words, 1).unwrap(), None)
            };
            signals.push(SignalInfo {
                name: names.intern(s.name),
                inst: InstId::new(s.inst as usize),
                scope: match s.scope {
                    Some(k) => named[k as usize],
                    None => root_of(&specs, s.inst),
                },
                kind: s.kind,
                ty: s.ty,
                storage: Storage { off, array },
                span,
                aliases: s
                    .aliases
                    .iter()
                    .map(|&(i, a, decl)| SignalAlias {
                        inst: InstId::new(i as usize),
                        name: names.intern(a),
                        decl,
                    })
                    .collect(),
                drivers: vec![],
                decl: s.decl,
                store: StoreKind::Plain,
                net: None,
            });
        }
        // インスタンス (局所番号は全信号の恒等)。
        let mut inst_slots = Vec::new();
        let mut insts: IndexVec<InstId, InstInfo> = IndexVec::new();
        for (i, &(hier, parent, _)) in self.insts.iter().enumerate() {
            let start = inst_slots.len() as u32;
            for (sid, si) in signals.iter_enumerated() {
                inst_slots.push(SlotEntry {
                    sig: sid,
                    off: si.storage.off,
                });
            }
            insts.push(InstInfo {
                spec: inst_spec[i],
                parent: parent.map(|p| InstId::new(p as usize)),
                hier_name: names.intern(hier),
                slots: start..start + n,
                refs: 0..0,
            });
        }
        // プロセス (ProcId = ProcInstId = 並べた順)。
        let mut classes = FrameClasses::new();
        let mut procs: IndexVec<ProcId, Proc> = IndexVec::new();
        let mut progs = Vec::new();
        for p in self.procs {
            let term = match p.kind {
                ProcKind::ContAssign { .. } | ProcKind::PortConn { .. } => Terminator::WaitStatic,
                _ => Terminator::Halt,
            };
            let sp = inst_spec[p.inst as usize];
            let fb = FrameBuilder::new();
            let id = procs.push(Proc {
                kind: p.kind,
                spec: sp,
                scope: specs[sp].root_scope,
                body: Body {
                    blocks: IndexVec::from_raw(vec![Block {
                        insts: vec![],
                        term,
                    }]),
                    entry: BlockId::new(0),
                    temps: IndexVec::new(),
                    autos: IndexVec::new(),
                    frame: fb.finish(&mut classes),
                    args: vec![],
                    sys_args: vec![],
                    strs: vec![],
                },
                span,
            });
            specs[sp].procs.push(id);
            progs.push((p.inst, p.prog));
        }
        let proc_insts: IndexVec<ProcInstId, ProcInst> = progs
            .iter()
            .enumerate()
            .map(|(i, &(inst, _))| ProcInst {
                proc: ProcId::new(i),
                inst: InstId::new(inst as usize),
            })
            .collect();
        let sens: IndexVec<SensId, SensList> = self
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
        let mut lists: IndexVec<SignalId, Vec<ProcInstId>> =
            signals.iter().map(|_| vec![]).collect();
        for &(s, pi) in &self.static_sens {
            lists[SignalId::new(s as usize)].push(ProcInstId::new(pi as usize));
        }
        let mut consts = ConstPool::new();
        let mut init: Vec<InitAction> = signals
            .iter_enumerated()
            .filter(|(_, si)| si.ty.is_four_state())
            .map(|(sg, _)| InitAction::Fill {
                sig: sg,
                value: InitFill::X,
            })
            .collect();
        for &(s, v) in &self.consts {
            let ty = signals[SignalId::new(s as usize)].ty;
            let words: Vec<u64> = match ty {
                VType::Int {
                    four_state: true, ..
                } => vec![v, 0],
                _ => vec![v],
            };
            init.push(InitAction::Const {
                sig: SignalId::new(s as usize),
                elem: None,
                value: consts.push_words(ty, &words),
            });
        }
        let design = MirDesign {
            layout: lb.finish(),
            static_sens: StaticSensTable::from_lists(&lists),
            signals,
            specs,
            insts,
            inst_slots,
            inst_refs: vec![],
            procs,
            proc_insts,
            funcs: IndexVec::new(),
            sens,
            consts,
            formats: IndexVec::new(),
            scopes,
            drivers: IndexVec::new(),
            init,
            time_precision: TimeExp::NS,
            debug: DebugInfo::default(),
            nets: NetTable::default(),
        };
        if let Err(e) = verify::verify(&design) {
            panic!("MIR verification failed: {e:?}");
        }
        Built {
            design: Arc::new(design),
            names: Arc::new(names),
            mock: Mock {
                progs: progs.into_iter().map(|(_, p)| p).collect(),
            },
        }
    }
}

struct Built {
    design: Arc<MirDesign>,
    names: Arc<Interner>,
    mock: Mock,
}

struct Run {
    result: SimResult,
    out: MemorySink,
    vcd: MemoryVcd,
}

impl Run {
    fn file(&self, name: &str) -> String {
        self.vcd
            .get_string(name)
            .unwrap_or_else(|| panic!("no VCD file {name}: {:?}", self.vcd.names()))
    }
    /// ヘッダ (`$enddefinitions` まで) の後の本体。
    fn body(&self, name: &str) -> String {
        let f = self.file(name);
        let i = f
            .find("$enddefinitions $end\n")
            .expect("no $enddefinitions");
        f[i + "$enddefinitions $end\n".len()..].to_string()
    }
}

fn run_with(b: Built, setup: impl FnOnce(&mut Simulation<Mock>, &MirDesign, &Interner)) -> Run {
    let out = MemorySink::new();
    let vcd = MemoryVcd::new();
    let mut sim = Simulation::new(
        Arc::clone(&b.design),
        b.mock,
        SimOptions::default(),
        Box::new(out.clone()),
    );
    sim.set_interner(Arc::clone(&b.names));
    sim.vcd_mut().set_opener(Box::new(vcd.clone()));
    setup(&mut sim, &b.design, &b.names);
    let result = sim.run();
    Run { result, out, vcd }
}

fn run(b: Built) -> Run {
    run_with(b, |_, _, _| {})
}

fn k(v: u64) -> E {
    Rc::new(move |_| (v, 0))
}
fn sig(s: u32) -> E {
    Rc::new(move |cx| rd(cx, s))
}
fn real(v: f64) -> E {
    Rc::new(move |_| (v.to_bits(), 0))
}
fn dumpvars(args: Vec<Arg>) -> Op {
    Op::Sys(SysTaskId::DumpVars, args)
}
fn sys(id: SysTaskId) -> Op {
    Op::Sys(id, vec![])
}

// ---------------------------------------------------------------------------------------------
// テスト
// ---------------------------------------------------------------------------------------------

/// 共通の小さな設計: top (clk, cnt[3:0], r (real), ev (event), i (integer), w (wire、子 u の q と
/// コラプス), 名前付きブロック blk の t)、子 u (own)。
fn small(prog: Vec<Op>) -> Built {
    let mut tb = Tb::default();
    let top = tb.inst("top", None);
    let u = tb.inst("top.u", Some(top));
    let blk = tb.scope(top, None, "blk", ScopeKind::Block);
    tb.var("clk", top, L1); // 0
    tb.var("cnt", top, L4); // 1
    tb.var("r", top, VType::Real); // 2
    tb.sig("ev", top, SignalKind::Event, VType::Event); // 3
    tb.var("i", top, VType::INTEGER); // 4
    let w = tb.sig("w", top, SignalKind::Net, L4); // 5
    tb.alias(w, u, "q");
    let t = tb.var("t", top, L1); // 6
    tb.sigs[t as usize].scope = Some(blk);
    tb.var("own", u, L8); // 7
    let mem = tb.var("mem", top, L8); // 8 (配列は出さない)
    tb.sigs[mem as usize].array = true;
    tb.proc(top, ProcKind::Initial, prog);
    tb.build()
}

/// §21.7.2: ヘッダ、スコープの階層、変数の宣言 (別名を含む)、時刻 0 の初期値、値の変化 (4 値、ベクタ、
/// 実数、イベント) の全体をゴールドで固定する。
#[test]
fn golden_full_dump() {
    let b = small(vec![
        Op::Sys(SysTaskId::DumpFile, vec![Arg::Str("a.vcd")]),
        dumpvars(vec![]),
        Op::Set(0, k(0)),
        Op::Set(2, real(0.0)),
        Op::Delay(5),
        Op::Set(0, k(1)),
        Op::Set(1, k(0b1010)),
        Op::Set(2, real(1.5)),
        Op::Trig(3),
        Op::Set(4, k(0xffff_ffff)),
        Op::Set(5, Rc::new(|_| (0b0000, 0b0011))), // 00zz (左の 0 は 1 個残す。§21.7.2.3)
        Op::Delay(5),
        Op::Set(6, k(1)),
        Op::Set(7, k(3)),
        Op::Set(1, Rc::new(|_| (0b0011, 0b0011))), // 00xx
        Op::Done,
    ]);
    let r = run(b);
    assert_eq!(r.result.reason, ExitReason::NoEvents);
    assert!(r.out.diags().is_empty(), "{:?}", r.out.diags());
    assert_eq!(r.vcd.names(), ["a.vcd"]);
    let expected = format!(
        "$date\n\t(not recorded)\n$end\n\
$version\n\tsv-sim {}\n$end\n\
$timescale\n\t1ns\n$end\n\
$scope module top $end\n\
$var reg 1 ! clk $end\n\
$var reg 4 \" cnt $end\n\
$var real 64 # r $end\n\
$var event 1 $ ev $end\n\
$var integer 32 % i $end\n\
$var wire 4 & w $end\n\
$scope module u $end\n\
$var wire 4 & q $end\n\
$var reg 8 ( own $end\n\
$upscope $end\n\
$scope begin blk $end\n\
$var reg 1 ' t $end\n\
$upscope $end\n\
$upscope $end\n\
$enddefinitions $end\n\
#0\n\
$dumpvars\n\
0!\n\
bx \"\n\
r0.0 #\n\
bx %\n\
bx &\n\
x'\n\
bx (\n\
$end\n\
#5\n\
1!\n\
b1010 \"\n\
r1.5 #\n\
1$\n\
b11111111111111111111111111111111 %\n\
b0zz &\n\
#10\n\
b0xx \"\n\
1'\n\
b11 (\n",
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(r.file("a.vcd"), expected);
}

/// 同じ入力なら VCD はバイト単位で同じ ($date は固定。test-plan TC73、§10 の決定性)。
#[test]
fn deterministic_across_runs() {
    let prog = || {
        vec![
            dumpvars(vec![]),
            Op::Set(0, k(1)),
            Op::Delay(3),
            Op::Set(1, k(7)),
            Op::Done,
        ]
    };
    let a = run(small(prog())).file("dump.vcd");
    let b = run(small(prog())).file("dump.vcd");
    assert_eq!(a, b);
    assert!(a.starts_with("$date\n\t(not recorded)\n$end\n"));
    // 識別子コードは信号の番号から (§21.7.2.1)。
    assert_eq!(id_code(SignalId::new(5)), "&");
}

/// `$date` の中身はホストが変えられる (`--vcd-date`)。
#[test]
fn date_can_be_set() {
    let r = run_with(small(vec![dumpvars(vec![]), Op::Done]), |sim, _, _| {
        sim.vcd_mut()
            .set_date(Some("Mon Dec  7 00:00:00 2026".into()));
    });
    assert!(
        r.file("dump.vcd")
            .starts_with("$date\n\tMon Dec  7 00:00:00 2026\n$end\n")
    );
}

/// 同じスロットの中で 0→1→0 と戻った信号は、その時刻に何も出さない (plan.md §6.7、TC73)。
/// 同じスロットで何度変わっても最終値だけを 1 回出す。
#[test]
fn glitches_within_a_slot_are_not_dumped() {
    let r = run(small(vec![
        dumpvars(vec![]),
        Op::Set(0, k(0)),
        Op::Delay(1),
        Op::Set(0, k(1)),
        Op::Set(0, k(0)),
        Op::Delay(1),
        Op::Set(1, k(1)),
        Op::Set(1, k(2)),
        Op::Set(1, k(3)),
        Op::Done,
    ]));
    let body = r.body("dump.vcd");
    assert!(!body.contains("#1\n"), "{body}");
    assert!(body.ends_with("#2\nb11 \"\n"), "{body}");
}

/// NBA の反映で変わった値も、そのスロットの最終値として出る (§10.4.2、N-10 のフック)。
#[test]
fn nba_updates_are_dumped() {
    let r = run(small(vec![
        dumpvars(vec![]),
        Op::Delay(2),
        Op::Nba(1, k(5)),
        Op::Set(1, k(1)),
        Op::Done,
    ]));
    assert!(r.body("dump.vcd").ends_with("#2\nb101 \"\n"));
}

/// `$dumpvars(1, top.u)` (§21.7.1.2): そのスコープの直下の変数だけ。別名 (コラプスした信号) も出る。
#[test]
fn dumpvars_scope_and_levels() {
    let mut tb = Tb::default();
    let top = tb.inst("top", None);
    let u = tb.inst("top.u", Some(top));
    let v = tb.inst("top.u.v", Some(u));
    let blk = tb.scope(u, None, "b", ScopeKind::Block);
    tb.var("a", top, L1); // 0
    let w = tb.sig("w", top, SignalKind::Net, L1); // 1
    tb.alias(w, u, "p");
    tb.var("x", u, L1); // 2
    let y = tb.var("y", u, L1); // 3 (名前付きブロックの中: 2 段目)
    tb.sigs[y as usize].scope = Some(blk);
    tb.var("z", v, L1); // 4 (子のインスタンス: 2 段目)
    // u の特殊化のモジュールのスコープは MirScopeId(1) (top が 0、u が 1、v が 2、blk が 3)。
    tb.proc(
        top,
        ProcKind::Initial,
        vec![dumpvars(vec![Arg::Int(1), Arg::Scope(1, 1)]), Op::Done],
    );
    let r = run(tb.build());
    let f = r.file("dump.vcd");
    let header: String = f
        .lines()
        .filter(|l| l.starts_with("$scope") || l.starts_with("$var") || l.starts_with("$upscope"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        header,
        "$scope module top $end\n\
$scope module u $end\n\
$var wire 1 \" p $end\n\
$var reg 1 # x $end\n\
$upscope $end\n\
$upscope $end"
    );
    // 2 段なら名前付きブロックと子のインスタンスも。
    let mut tb = Tb::default();
    let top = tb.inst("top", None);
    let u = tb.inst("top.u", Some(top));
    let v = tb.inst("top.u.v", Some(u));
    let blk = tb.scope(u, None, "b", ScopeKind::Block);
    tb.var("a", top, L1);
    tb.var("x", u, L1);
    let y = tb.var("y", u, L1);
    tb.sigs[y as usize].scope = Some(blk);
    tb.var("z", v, L1);
    tb.proc(
        top,
        ProcKind::Initial,
        vec![dumpvars(vec![Arg::Int(2), Arg::Scope(1, 1)]), Op::Done],
    );
    let f = run(tb.build()).file("dump.vcd");
    let vars: Vec<&str> = f.lines().filter(|l| l.starts_with("$var")).collect();
    assert_eq!(
        vars,
        [
            "$var reg 1 \" x $end",
            "$var reg 1 $ z $end",
            "$var reg 1 # y $end"
        ]
    );
}

/// 同じモジュール (特殊化) の 2 つのインスタンス: スコープの引数はインスタンス付きで来るので
/// (`SysArgValue::Scope { inst, scope }`。M1-T24)、指したインスタンスだけを出す (警告なし)。
#[test]
fn dumpvars_scope_of_shared_module_selects_the_given_instance() {
    let mk = |target: u32| {
        let mut tb = Tb::default();
        let top = tb.inst("top", None);
        let u1 = tb.inst("top.u1", Some(top));
        let u2 = tb.inst_shared("top.u2", Some(top), u1);
        tb.var("a", top, L1); // 0
        tb.var("x1", u1, L1); // 1
        tb.var("x2", u2, L1); // 2
        // 特殊化のモジュールのスコープは u1 と u2 で同じ MirScopeId 1。
        tb.proc(
            top,
            ProcKind::Initial,
            vec![dumpvars(vec![Arg::Int(0), Arg::Scope(target, 1)]), Op::Done],
        );
        run(tb.build())
    };
    let r = mk(2);
    let f = r.file("dump.vcd");
    assert!(
        f.contains("$scope module top $end\n$scope module u2 $end\n$var reg 1 # x2 $end\n$upscope $end\n$upscope $end\n"),
        "{f}"
    );
    assert!(!f.contains("u1") && !f.contains(" a "), "{f}");
    assert!(r.out.diags().is_empty(), "{:?}", r.out.diags());
    let r = mk(1);
    let f = r.file("dump.vcd");
    assert!(
        f.contains("$scope module u1 $end\n$var reg 1 \" x1 $end"),
        "{f}"
    );
    assert!(!f.contains("u2"), "{f}");
    assert!(r.out.diags().is_empty());
}

/// `$dumpvars(1, top.clk)` (§21.7.1.2): 信号の引数はその変数だけを出す (M1-T24)。別名の信号は
/// 指したインスタンスの名前で、名前付きブロックの変数はそのスコープの中に出す。
#[test]
fn dumpvars_signal_arguments() {
    let header = |f: &str| -> String {
        f.lines()
            .filter(|l| {
                l.starts_with("$scope") || l.starts_with("$var") || l.starts_with("$upscope")
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    // top.clk と top.cnt (levels は信号には効かない)。
    let r = run(small(vec![
        dumpvars(vec![Arg::Int(1), Arg::Sig(0, 0), Arg::Sig(0, 1)]),
        Op::Set(0, k(1)),
        Op::Set(4, k(3)),
        Op::Delay(1),
        Op::Set(0, k(0)),
        Op::Set(4, k(4)),
        Op::Done,
    ]));
    assert!(r.out.diags().is_empty(), "{:?}", r.out.diags());
    let f = r.file("dump.vcd");
    assert_eq!(
        header(&f),
        "$scope module top $end\n$var reg 1 ! clk $end\n$var reg 4 \" cnt $end\n$upscope $end"
    );
    // 選んでいない信号 (i) の変化は出ない。
    assert!(r.body("dump.vcd").ends_with("#1\n0!\n"), "{f}");
    // top.u.q (ポートコラプスの別名) は u の中に q として。top.w としては出ない。
    let f = run(small(vec![
        dumpvars(vec![Arg::Int(0), Arg::Sig(1, 5)]),
        Op::Done,
    ]))
    .file("dump.vcd");
    assert_eq!(
        header(&f),
        "$scope module top $end\n$scope module u $end\n$var wire 4 & q $end\n$upscope $end\n$upscope $end"
    );
    // top.w は top の中に w として。
    let f = run(small(vec![
        dumpvars(vec![Arg::Int(0), Arg::Sig(0, 5)]),
        Op::Done,
    ]))
    .file("dump.vcd");
    assert_eq!(
        header(&f),
        "$scope module top $end\n$var wire 4 & w $end\n$upscope $end"
    );
    // 名前付きブロックの変数 top.blk.t。
    let f = run(small(vec![
        dumpvars(vec![Arg::Int(0), Arg::Sig(0, 6)]),
        Op::Done,
    ]))
    .file("dump.vcd");
    assert_eq!(
        header(&f),
        "$scope module top $end\n$scope begin blk $end\n$var reg 1 ' t $end\n$upscope $end\n$upscope $end"
    );
    // スコープと信号の混在: top.u の全部 + top.clk。
    let f = run(small(vec![
        dumpvars(vec![Arg::Int(1), Arg::Scope(1, 1), Arg::Sig(0, 0)]),
        Op::Done,
    ]))
    .file("dump.vcd");
    assert_eq!(
        header(&f),
        "$scope module top $end\n$var reg 1 ! clk $end\n$scope module u $end\n$var wire 4 & q $end\n\
$var reg 8 ( own $end\n$upscope $end\n$upscope $end"
    );
    // メモリ (top.mem) と、そのインスタンスに見えない信号 (u から top.clk) は警告して無視する。
    let r = run(small(vec![
        dumpvars(vec![
            Arg::Int(1),
            Arg::Sig(0, 8),
            Arg::Sig(1, 0),
            Arg::Sig(0, 1),
        ]),
        Op::Done,
    ]));
    let d = r.out.diags();
    assert_eq!(d.len(), 2, "{d:?}");
    // 引数の誤りは RT0106 (M1-T24 レビュー n-2)。
    assert!(d.iter().all(|x| x.code.0 == "RT0106"), "{d:?}");
    assert_eq!(
        header(&r.file("dump.vcd")),
        "$scope module top $end\n$var reg 4 \" cnt $end\n$upscope $end"
    );
}

fn decl(t: VcdVarType, range: Option<(i64, i64)>) -> VarDecl {
    VarDecl { var_type: t, range }
}

/// `reg [w-1:0]` (w = 1 はスカラで範囲なし)。
fn reg(w: i64) -> VarDecl {
    decl(VcdVarType::Reg, (w > 1).then_some((w - 1, 0)))
}

/// `wire [w-1:0]` (w = 1 はスカラで範囲なし)。
fn wire(w: i64) -> VarDecl {
    decl(VcdVarType::Wire, (w > 1).then_some((w - 1, 0)))
}

/// §21.7.2.1: `$var` の種類と範囲は宣言の情報から (`$var reg 8 ! q [7:0] $end`。M1-T24)。
/// ポートコラプスの別名は子の宣言の種類と範囲で出す (Icarus と同じ)。
#[test]
fn var_declarations_with_types_and_ranges() {
    let mut tb = Tb::default();
    let top = tb.inst("top", None);
    let u = tb.inst("top.u", Some(top));
    let q = tb.var("q", top, L8); // 0: reg [7:0] q
    tb.decl(q, reg(8));
    let b = tb.var("b", top, L4); // 1: reg [0:3] b
    tb.decl(b, decl(VcdVarType::Reg, Some((0, 3))));
    let i = tb.var("i", top, VType::INTEGER); // 2: integer i
    tb.decl(i, decl(VcdVarType::Integer, Some((31, 0))));
    let t = tb.var("t", top, VType::TIME); // 3: time t
    tb.decl(t, decl(VcdVarType::Time, Some((63, 0))));
    let r = tb.var("r", top, VType::Real); // 4: real r
    tb.decl(r, decl(VcdVarType::Real, None));
    let rt = tb.var("rt", top, VType::Real); // 5: realtime rt
    tb.decl(rt, decl(VcdVarType::Realtime, None));
    let ev = tb.sig("ev", top, SignalKind::Event, VType::Event); // 6: event ev
    tb.decl(ev, decl(VcdVarType::Event, None));
    // 7: wire [3:0] w。子 u の `output reg [3:0] o` とコラプス (子の宣言は reg)。
    let w = tb.sig("w", top, SignalKind::Net, L4);
    tb.decl(w, wire(4));
    tb.alias_decl(w, u, "o", reg(4));
    // 8: wire c。子 u の `input c` (wire) とコラプス。宣言の情報の無い別名は推測 (wire)。
    let c = tb.sig("c", top, SignalKind::Net, L1);
    tb.decl(c, wire(1));
    tb.alias(c, u, "c");
    // 9: reg [1:1] s1 (1 ビットでも左端が 0 でなければ範囲を出す。Icarus の観察、V-49)。
    let s1 = tb.var("s1", top, L1);
    tb.decl(s1, decl(VcdVarType::Reg, Some((1, 1))));
    // 10: 宣言の情報の無い 4 値 32 ビット符号付きの変数 (推測で integer、範囲なし)。
    tb.var("g", top, VType::INTEGER);
    // 11: reg [0:0] z0 (範囲は持つが [0:0] は出さない。V-49)。
    let z0 = tb.var("z0", top, L1);
    tb.decl(z0, decl(VcdVarType::Reg, Some((0, 0))));
    tb.proc(top, ProcKind::Initial, vec![dumpvars(vec![]), Op::Done]);
    let r = run(tb.build());
    assert!(r.out.diags().is_empty(), "{:?}", r.out.diags());
    let f = r.file("dump.vcd");
    let header: Vec<&str> = f
        .lines()
        .filter(|l| l.starts_with("$scope") || l.starts_with("$var") || l.starts_with("$upscope"))
        .collect();
    assert_eq!(
        header,
        [
            "$scope module top $end",
            "$var reg 8 ! q [7:0] $end",
            "$var reg 4 \" b [0:3] $end",
            "$var integer 32 # i [31:0] $end",
            "$var time 64 $ t [63:0] $end",
            "$var real 64 % r $end",
            "$var realtime 64 & rt $end",
            "$var event 1 ' ev $end",
            "$var wire 4 ( w [3:0] $end",
            "$var wire 1 ) c $end",
            "$var reg 1 * s1 [1:1] $end",
            "$var integer 32 + g $end",
            "$var reg 1 , z0 $end",
            "$scope module u $end",
            "$var reg 4 ( o [3:0] $end",
            "$var wire 1 ) c $end",
            "$upscope $end",
            "$upscope $end",
        ]
    );
}

/// `$var` の行を (種類, 幅, 名前, 範囲) にする (識別子コードを除く。比較用)。
fn var_key(line: &str) -> String {
    let t: Vec<&str> = line.split_whitespace().collect();
    assert_eq!(t[0], "$var");
    assert_eq!(*t.last().unwrap(), "$end");
    let mut k = vec![t[1], t[2]];
    k.extend_from_slice(&t[4..t.len() - 1]);
    k.join(" ")
}

/// VCD のヘッダを「スコープの道筋 (`module top/module u`) → そのスコープの `$var` (識別子コードを除く)
/// の並べ替えた列」にする (m-3: 変数がどのスコープにあるかまで比べる)。Icarus の `$var` の順 (ネットが先、
/// 変数は名前の順) は sv-sim (`SignalId` 順) と違うので、スコープの中だけ並べ替える。変数の無いスコープも
/// 道筋として残す。
fn header_shape(text: &str) -> BTreeMap<String, Vec<String>> {
    let end = text.find("$enddefinitions").expect("no $enddefinitions");
    let mut path: Vec<String> = Vec::new();
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for l in text[..end].lines() {
        let l = l.trim();
        if l.starts_with("$scope") {
            let t: Vec<&str> = l.split_whitespace().collect();
            path.push(format!("{} {}", t[1], t[2]));
            out.entry(path.join("/")).or_default();
        } else if l.starts_with("$upscope") {
            path.pop();
        } else if l.starts_with("$var") {
            out.entry(path.join("/")).or_default().push(var_key(l));
        }
    }
    for v in out.values_mut() {
        v.sort();
    }
    out
}

/// 設計集の VCD の設計 (`$dumpvars(1, top)`) の最上位の宣言を、mirgen が作るはずの宣言の情報付きで並べ、
/// ヘッダ (スコープと `$var` の種類・幅・名前・範囲) が Icarus の期待 VCD と同じになる (§21.7.2.1、
/// M1-T24)。子のインスタンスとその別名は `$dumpvars(1, top)` では出ない。
///
/// これは `$var` の**書式**の確認であって、型から `VarDecl` への**写し方**の確認ではない (宣言の情報は
/// top.v を見て手で書いた)。写し方の本当の確認は mirgen ができた後の差分テスト (T14b/T18 の受け入れ。
/// plan.md §6.7 の写し方の表) で行う。
#[test]
fn design_headers_match_icarus() {
    type D = (&'static str, bool, i64);
    // (名前, ネットか, 幅)
    let designs: [(&str, &str, Vec<D>); 4] = [
        (
            "counter_async_updown",
            include_str!("../../../tests/designs/counter_async_updown/expected.vcd.icarus"),
            vec![
                ("clk", false, 1),
                ("rst_n", false, 1),
                ("en", false, 1),
                ("up", false, 1),
                ("load", false, 1),
                ("d", false, 8),
                ("q", true, 8),
                ("zero", true, 1),
                ("n", false, 4),
            ],
        ),
        (
            "fsm_seq_detect",
            include_str!("../../../tests/designs/fsm_seq_detect/expected.vcd.icarus"),
            vec![
                ("clk", false, 1),
                ("rst", false, 1),
                ("din", false, 1),
                ("hit_moore", true, 1),
                ("hit_mealy", true, 1),
                ("stream", false, 24),
                ("k", false, 5),
                ("count", false, 8),
            ],
        ),
        (
            "lfsr",
            include_str!("../../../tests/designs/lfsr/expected.vcd.icarus"),
            vec![
                ("clk", false, 1),
                ("load", false, 1),
                ("seed16", false, 16),
                ("seed8", false, 8),
                ("r16", true, 16),
                ("r8", true, 8),
                ("par16", true, 1),
                ("k", false, 6),
            ],
        ),
        (
            "fifo_sync",
            include_str!("../../../tests/designs/fifo_sync/expected.vcd.icarus"),
            vec![
                ("clk", false, 1),
                ("rst", false, 1),
                ("wr", false, 1),
                ("rd", false, 1),
                ("din", false, 8),
                ("dout", true, 8),
                ("full", true, 1),
                ("empty", true, 1),
            ],
        ),
    ];
    for (name, expected, sigs) in designs {
        let mut tb = Tb::default();
        let top = tb.inst("top", None);
        let child = tb.inst("top.u_child", Some(top));
        for &(n, net, w) in &sigs {
            let ty = VType::int(w as u32, false, true);
            let s = if net {
                let s = tb.sig(n, top, SignalKind::Net, ty);
                tb.decl(s, wire(w));
                s
            } else {
                let s = tb.var(n, top, ty);
                tb.decl(s, reg(w));
                s
            };
            // 子のポートとコラプスした別名 (level 1 では出ない)。
            tb.alias_decl(s, child, n, wire(w));
        }
        tb.var("own", child, L8);
        tb.proc(
            top,
            ProcKind::Initial,
            vec![
                Op::Sys(SysTaskId::DumpFile, vec![Arg::Str("dump.vcd")]),
                dumpvars(vec![Arg::Int(1), Arg::Scope(0, 0)]),
                Op::Done,
            ],
        );
        let r = run(tb.build());
        assert!(r.out.diags().is_empty(), "{name}: {:?}", r.out.diags());
        let ours = r.file("dump.vcd");
        assert_eq!(
            header_shape(&ours),
            header_shape(expected),
            "{name}\n--- sv-sim ---\n{ours}"
        );
    }
}

/// `$dumpoff`/`$dumpon` (§21.7.1.3): オフの時刻に全変数 x (実数・イベントは出さない)、オフの間の変化は
/// 出さない、オンの時刻に全変数の今の値。`$dumpall` (§21.7.1.4): その時刻に全変数の今の値。
#[test]
fn dumpoff_dumpon_dumpall() {
    let r = run(small(vec![
        dumpvars(vec![]),
        Op::Set(0, k(0)),
        Op::Set(1, k(1)),
        Op::Set(2, real(2.0)),
        Op::Set(4, k(0)),
        Op::Set(5, k(0)),
        Op::Set(6, k(0)),
        Op::Set(7, k(0)),
        Op::Delay(10),
        sys(SysTaskId::DumpOff),
        Op::Delay(5),
        Op::Set(1, k(2)),
        Op::Delay(5),
        sys(SysTaskId::DumpOn),
        Op::Delay(5),
        Op::Set(0, k(1)),
        sys(SysTaskId::DumpAll),
        Op::Done,
    ]));
    assert!(r.out.diags().is_empty(), "{:?}", r.out.diags());
    let body = r.body("dump.vcd");
    let after0 = &body[body.find("#10").expect("no #10")..];
    assert_eq!(
        after0,
        "#10\n$dumpoff\nx!\nbx \"\nbx %\nbx &\nx'\nbx (\n$end\n\
#20\n$dumpon\n0!\nb10 \"\nr2.0 #\nb0 %\nb0 &\n0'\nb0 (\n$end\n\
#25\n1!\n$dumpall\n1!\nb10 \"\nr2.0 #\nb0 %\nb0 &\n0'\nb0 (\n$end\n"
    );
}

/// `$dumplimit` (§21.7.1.5): 値の部分の大きさを超える書き出しをせず、注記を書いて止める。
/// ヘッダ (`$enddefinitions` まで) は数えない。
#[test]
fn dumplimit_stops_output() {
    let mut prog = vec![
        Op::Sys(SysTaskId::DumpLimit, vec![Arg::Int(300)]),
        dumpvars(vec![]),
    ];
    for i in 0..200u64 {
        prog.push(Op::Delay(1));
        prog.push(Op::Set(1, k(i & 0xf)));
        prog.push(Op::Set(0, k(i & 1)));
    }
    prog.push(Op::Done);
    let r = run(small(prog));
    let f = r.file("dump.vcd");
    let comment = "$comment\n\tdump limit reached\n$end\n";
    assert!(f.ends_with(comment), "{f}");
    // 値の部分 (ヘッダの後、注記の前) は完全な行で、制限以下。
    let body = r.body("dump.vcd");
    let values = &body[..body.len() - comment.len()];
    assert!(values.ends_with('\n'));
    assert!(values.len() <= 300, "{}", values.len());
    assert!(values.len() > 200, "{}", values.len());
}

/// ヘッダより小さい制限でも、ヘッダは完全に書き、その後に注記が来る (初期値のダンプも数える)。
#[test]
fn dumplimit_does_not_cut_the_header() {
    let r = run(small(vec![
        Op::Sys(SysTaskId::DumpLimit, vec![Arg::Int(10)]),
        dumpvars(vec![]),
        Op::Delay(1),
        Op::Set(0, k(1)),
        Op::Done,
    ]));
    let f = r.file("dump.vcd");
    assert!(
        f.ends_with("$enddefinitions $end\n$comment\n\tdump limit reached\n$end\n"),
        "{f}"
    );
    assert!(f.contains("$scope module top $end"));
}

/// `$finish` のスロットは Postponed を実行しないが、そのスロットのそれまでの変化は出す (Icarus と同じ)。
#[test]
fn changes_in_the_finish_slot_are_dumped() {
    let r = run(small(vec![
        dumpvars(vec![]),
        Op::Delay(7),
        Op::Set(1, k(9)),
        Op::Finish,
    ]));
    assert_eq!(r.result.reason, ExitReason::Finish { verbosity: 0 });
    assert!(r.body("dump.vcd").ends_with("#7\nb1001 \"\n"));
}

/// 書き出し先を与えなければ何も書かず、診断も出さない。`$dumpfile` は `$dumpvars` と同じ時刻なら
/// 後から呼んでもよい (ファイルはスロットの終わりに開く)。
#[test]
fn no_opener_means_no_output() {
    let b = small(vec![
        dumpvars(vec![]),
        Op::Sys(SysTaskId::DumpFile, vec![Arg::Str("late.vcd")]),
        Op::Delay(1),
        Op::Set(0, k(1)),
        Op::Done,
    ]);
    let out = MemorySink::new();
    let mut sim = Simulation::new(
        b.design,
        b.mock,
        SimOptions::default(),
        Box::new(out.clone()),
    );
    let r = sim.run();
    assert_eq!(r.exit_code, 0);
    assert!(out.diags().is_empty());
    assert_eq!(sim.vcd_mut().file_name(), "late.vcd");
    assert!(!sim.vcd_mut().is_writing());
}

/// ヘッダを書いた後の `$dumpfile`・`$dumpvars` は警告して無視する (§21.7.1.1、§21.7.1.2)。
#[test]
fn late_dumpfile_and_dumpvars_warn() {
    let r = run(small(vec![
        dumpvars(vec![Arg::Int(1), Arg::Scope(0, 0)]),
        Op::Delay(1),
        Op::Sys(SysTaskId::DumpFile, vec![Arg::Str("x.vcd")]),
        dumpvars(vec![]),
        Op::Done,
    ]));
    let d = r.out.diags();
    assert_eq!(d.len(), 2, "{d:?}");
    assert!(
        d.iter()
            .all(|x| x.code.0 == "RT0108" && x.severity == Severity::Warning)
    );
    assert_eq!(r.vcd.names(), ["dump.vcd"]);
    // level 1 の top: 子 u と名前付きブロックは出ない。
    let f = r.file("dump.vcd");
    assert!(!f.contains("$scope module u"));
    assert!(!f.contains("blk"));
}

/// CLI の `--vcd` (plan.md §6.7): `$dumpvars` が無くても全信号を出す。設計の `$dumpfile` は無視する。
#[test]
fn cli_dump_all() {
    let b = small(vec![
        Op::Sys(SysTaskId::DumpFile, vec![Arg::Str("design.vcd")]),
        Op::Set(0, k(1)),
        Op::Delay(1),
        Op::Set(0, k(0)),
        Op::Done,
    ]);
    let r = run_with(b, |sim, d, n| sim.vcd_mut().dump_all(d, Some(n), "cli.vcd"));
    assert_eq!(r.vcd.names(), ["cli.vcd"]);
    let f = r.file("cli.vcd");
    assert!(f.contains("$scope module u $end"));
    assert!(f.contains("$scope begin blk $end"));
    assert!(f.ends_with("#1\n0!\n"));
    assert!(r.out.diags().is_empty());
}

struct FailOpen;
impl svsim_runtime::vcd::VcdOpener for FailOpen {
    fn open(&mut self, _: &str) -> std::io::Result<Box<dyn std::io::Write>> {
        Err(std::io::Error::other("denied"))
    }
}

/// 開けないファイルは書き出しを止め、他の VCD のタスクが無くても、そのスロットの終わりに `RT0107` の
/// 警告を時刻つきで 1 回出す (`$dumpvars; #1; $finish`)。
#[test]
fn open_failure_is_reported_without_further_vcd_tasks() {
    let b = small(vec![dumpvars(vec![]), Op::Delay(1), Op::Finish]);
    let out = MemorySink::new();
    let mut sim = Simulation::new(
        b.design,
        b.mock,
        SimOptions::default(),
        Box::new(out.clone()),
    );
    sim.vcd_mut().set_opener(Box::new(FailOpen));
    let r = sim.run();
    assert_eq!(r.reason, ExitReason::Finish { verbosity: 0 });
    let d = out.diags();
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].code.0, "RT0107");
    assert_eq!(d[0].severity, Severity::Warning);
    assert_eq!(d[0].time, 0);
    assert!(d[0].message.contains("denied"));
    assert!(sim.vcd_mut().io_error().is_some());
}

/// 後の VCD のタスクでは同じ誤りを再び報告しない。
#[test]
fn open_failure_is_reported_once() {
    let b = small(vec![
        dumpvars(vec![]),
        Op::Delay(1),
        sys(SysTaskId::DumpFlush),
        sys(SysTaskId::DumpFlush),
        Op::Done,
    ]);
    let out = MemorySink::new();
    let mut sim = Simulation::new(
        b.design,
        b.mock,
        SimOptions::default(),
        Box::new(out.clone()),
    );
    sim.vcd_mut().set_opener(Box::new(FailOpen));
    sim.run();
    let d = out.diags();
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].code.0, "RT0107");
}

/// [`FileVcdOpener`] は実際のファイルに書く (相対パスは与えたディレクトリから)。
#[test]
fn file_opener_writes_a_real_file() {
    let dir = tempfile::tempdir().unwrap();
    let b = small(vec![
        Op::Sys(SysTaskId::DumpFile, vec![Arg::Str("w.vcd")]),
        dumpvars(vec![]),
        Op::Delay(2),
        Op::Set(0, k(1)),
        Op::Done,
    ]);
    let out = MemorySink::new();
    let mut sim = Simulation::new(
        b.design,
        b.mock,
        SimOptions::default(),
        Box::new(out.clone()),
    );
    sim.set_interner(b.names);
    sim.vcd_mut()
        .set_opener(Box::new(FileVcdOpener::new(Some(dir.path().to_path_buf()))));
    sim.run();
    assert!(out.diags().is_empty(), "{:?}", out.diags());
    let text = std::fs::read_to_string(dir.path().join("w.vcd")).unwrap();
    assert!(text.starts_with("$date\n"));
    assert!(text.contains("$var reg 1 ! clk $end"));
    assert!(text.ends_with("#2\n1!\n"), "{text}");
}

/// 同じスロットの値の行は SignalId の順 (実行順に依らない)。fifo と reverse でバイト単位で同じ。
#[test]
fn same_bytes_for_fifo_and_reverse() {
    let mk = || {
        let mut tb = Tb::default();
        let top = tb.inst("top", None);
        for name in ["a", "b", "c", "d"] {
            tb.var(name, top, L4);
        }
        tb.proc(top, ProcKind::Initial, vec![dumpvars(vec![]), Op::Done]);
        // 4 つのプロセスが同じ時刻に別の信号を書く (書く順はスケジューラの順で変わる)。
        for (sig, v) in [(3u32, 1u64), (1, 2), (2, 3), (0, 4)] {
            tb.proc(
                top,
                ProcKind::Initial,
                vec![
                    Op::Delay(1),
                    Op::Set(sig, k(v)),
                    Op::Delay(1),
                    Op::Set(sig, k(v + 5)),
                    Op::Done,
                ],
            );
        }
        tb.build()
    };
    let run_order = |order: SchedOrder| {
        let b = mk();
        let vcd = MemoryVcd::new();
        let mut sim = Simulation::new(
            b.design,
            b.mock,
            SimOptions {
                sched_order: order,
                ..SimOptions::default()
            },
            Box::new(MemorySink::new()),
        );
        sim.set_interner(b.names);
        sim.vcd_mut().set_opener(Box::new(vcd.clone()));
        sim.run();
        vcd.get_string("dump.vcd").unwrap()
    };
    let fifo = run_order(SchedOrder::Fifo);
    let rev = run_order(SchedOrder::Reverse);
    assert_eq!(fifo, rev);
    let body = &fifo[fifo.find("#1\n").unwrap()..];
    assert_eq!(
        body,
        "#1\nb100 !\nb10 \"\nb11 #\nb1 $\n#2\nb1001 !\nb111 \"\nb1000 #\nb110 $\n"
    );
}

/// 同じスロットで `$dumpvars` を複数回呼ぶと、選んだものの和集合 (§21.7.1.2)。
#[test]
fn multiple_dumpvars_in_one_slot_are_unioned() {
    let mut tb = Tb::default();
    let top = tb.inst("top", None);
    let u = tb.inst("top.u", Some(top));
    let v = tb.inst("top.v", Some(top));
    tb.var("a", top, L1);
    tb.var("x", u, L1);
    tb.var("y", v, L1);
    // top: MirScopeId 0、u: 1、v: 2。
    tb.proc(
        top,
        ProcKind::Initial,
        vec![
            dumpvars(vec![Arg::Int(1), Arg::Scope(1, 1)]),
            dumpvars(vec![Arg::Int(1), Arg::Scope(0, 0)]),
            Op::Done,
        ],
    );
    let r = run(tb.build());
    let f = r.file("dump.vcd");
    let vars: Vec<&str> = f.lines().filter(|l| l.starts_with("$var")).collect();
    assert_eq!(vars, ["$var reg 1 ! a $end", "$var reg 1 \" x $end"]);
    assert!(!f.contains(" y "));
}

/// ヘッダより前 (同じスロット) の `$dumpoff`: 初期値を書いた後、同じ時刻に x にして止める。
#[test]
fn dumpoff_in_the_dumpvars_slot() {
    let r = run(small(vec![
        dumpvars(vec![]),
        Op::Set(0, k(1)),
        sys(SysTaskId::DumpOff),
        Op::Delay(1),
        Op::Set(0, k(0)),
        Op::Done,
    ]));
    let body = r.body("dump.vcd");
    assert!(body.starts_with("#0\n$dumpvars\n1!\n"), "{body}");
    assert!(
        body.ends_with("$end\n$dumpoff\nx!\nbx \"\nbx %\nbx &\nx'\nbx (\n$end\n"),
        "{body}"
    );
    assert!(!body.contains("#1"));
}

/// 2 値の型 (`bit [7:0]`、`int`) と 65 ビット以上の型 (§21.7.2.3)。
#[test]
fn two_state_and_wide_types() {
    let mut tb = Tb::default();
    let top = tb.inst("top", None);
    tb.var("b8", top, VType::int(8, false, false)); // 0
    tb.var("i", top, VType::INT); // 1
    tb.var("w", top, VType::int(70, false, true)); // 2 (4 ワード)
    tb.proc(
        top,
        ProcKind::Initial,
        vec![
            dumpvars(vec![]),
            Op::Delay(1),
            Op::Set(0, k(0)), // 同じ時刻に一度 0 にしてから 0x81 (最終値だけが出る)
            Op::Set(0, k(0x81)),
            Op::Set(1, k(5)),
            Op::Done,
        ],
    );
    let b = tb.build();
    let r = run_with(b, |_, _, _| {});
    let f = r.file("dump.vcd");
    assert!(f.contains("$var reg 8 ! b8 $end"));
    assert!(f.contains("$var reg 32 \" i $end"));
    assert!(f.contains("$var reg 70 # w $end"));
    let body = r.body("dump.vcd");
    // 2 値の初期値は 0、4 値は x。
    assert_eq!(
        body,
        "#0\n$dumpvars\nb0 !\nb0 \"\nbx #\n$end\n#1\nb10000001 !\nb101 \"\n"
    );
}

/// 65 ビット以上の値の行 (上位のワードのビットを含む)。
#[test]
fn wide_value_line() {
    let mut tb = Tb::default();
    let top = tb.inst("top", None);
    let w = tb.var("w", top, VType::int(70, false, true));
    tb.proc(
        top,
        ProcKind::Initial,
        vec![dumpvars(vec![]), Op::Delay(1), Op::Done],
    );
    let mut b = tb.build();
    // aval = 2^69 + 1、bval = 2^64 (ビット 64 が z)。
    b.mock.progs[0].insert(2, Op::SetWords(w, vec![1u64, 1 << 5, 0, 1]));
    let r = run(b);
    let body = r.body("dump.vcd");
    let expect = format!("#1\nb10000z{}1 !\n", "0".repeat(63));
    assert!(body.ends_with(&expect), "{body}");
}

/// `$stop` で終わっても、そのスロットの変化を書いて flush する。
#[test]
fn stop_flushes_the_dump() {
    let r = run(small(vec![
        dumpvars(vec![]),
        Op::Delay(4),
        Op::Set(0, k(1)),
        Op::Stop,
    ]));
    assert_eq!(r.result.reason, ExitReason::Stop);
    assert!(r.body("dump.vcd").ends_with("#4\n1!\n"));
}

/// `$dumpvars` を時刻 0 以外で初めて呼ぶと、その時刻にヘッダと初期値を書く。
#[test]
fn first_dumpvars_at_nonzero_time() {
    let r = run(small(vec![
        Op::Set(0, k(0)),
        Op::Delay(7),
        Op::Set(0, k(1)),
        dumpvars(vec![]),
        Op::Set(1, k(3)),
        Op::Delay(1),
        Op::Set(0, k(0)),
        Op::Done,
    ]));
    let body = r.body("dump.vcd");
    assert!(body.starts_with("#7\n$dumpvars\n1!\nb11 \""), "{body}");
    assert!(body.ends_with("$end\n#8\n0!\n"), "{body}");
}

/// `$dumpvars(1, top)` は関数・タスクのスコープ (の static 変数) を出さない (Icarus と同じ。2 段目)。
/// `$dumpvars(0, top)` では出る。名前の無いスコープの変数は外側のスコープに出る。
#[test]
fn function_scopes_are_a_level() {
    let mk = |levels: i64| {
        let mut tb = Tb::default();
        let top = tb.inst("top", None);
        let f = tb.scope(top, None, "f", ScopeKind::Function);
        let anon = tb.scope(top, None, "", ScopeKind::Block);
        tb.var("a", top, L1); // 0
        let fv = tb.sig("i", top, SignalKind::SubrStatic, VType::INTEGER); // 1
        tb.sigs[fv as usize].scope = Some(f);
        let av = tb.var("n", top, L1); // 2
        tb.sigs[av as usize].scope = Some(anon);
        tb.unnamed.push(anon);
        tb.proc(
            top,
            ProcKind::Initial,
            vec![dumpvars(vec![Arg::Int(levels), Arg::Scope(0, 0)]), Op::Done],
        );
        tb.build()
    };
    let f1 = run(mk(1)).file("dump.vcd");
    assert!(!f1.contains("$scope function"), "{f1}");
    assert!(f1.contains("$var reg 1 ! a $end"));
    // 名前の無いスコープの変数はモジュールのスコープに (level 1 でも出る)。
    assert!(f1.contains("$var reg 1 # n $end"));
    assert!(!f1.contains("scope#"));
    let f0 = run(mk(0)).file("dump.vcd");
    assert!(
        f0.contains("$scope function f $end\n$var integer 32 \" i $end\n$upscope $end"),
        "{f0}"
    );
}

// ---------------------------------------------------------------------------------------------
// 設計集の shift_register を再現し、Icarus の期待 VCD と比べる (plan.md §9.3)
// ---------------------------------------------------------------------------------------------

/// `tests/designs/shift_register/top.v` と同じ動作の MIR (+ モック)。`$display` は VCD に関係しないので省く。
fn shift_register() -> Built {
    let mut tb = Tb::default();
    let top = tb.inst("top", None);
    let sipo = tb.inst("top.u_sipo", Some(top));
    let piso = tb.inst("top.u_piso", Some(top));
    // top の信号 (ポートコラプスした子のポートは別名)。
    let clk = tb.var("clk", top, L1); // 0
    tb.alias(clk, sipo, "clk");
    tb.alias(clk, piso, "clk");
    let sin = tb.var("sin", top, L1); // 1
    tb.alias(sin, sipo, "sin");
    let load = tb.var("load", top, L1); // 2
    tb.alias(load, piso, "load");
    let d = tb.var("d", top, L8); // 3
    tb.alias(d, piso, "d");
    let q = tb.sig("q", top, SignalKind::Net, L8); // 4
    tb.alias(q, sipo, "q");
    let sout = tb.sig("sout", top, SignalKind::Net, L1); // 5
    tb.alias(sout, piso, "sout");
    let s1 = tb.var("s1", top, L1); // 6
    let s2 = tb.var("s2", top, L1); // 7
    let s3 = tb.var("s3", top, L1); // 8
    let pattern = tb.var("pattern", top, L16); // 9
    let kk = tb.var("k", top, L5); // 10
    let sr = tb.var("sr", piso, L8); // 11
    // 宣言の情報 (top.v の宣言どおり。M1-T24)。
    for (sg, dc) in [
        (clk, reg(1)),
        (sin, reg(1)),
        (load, reg(1)),
        (d, reg(8)),
        (q, wire(8)),
        (sout, wire(1)),
        (s1, reg(1)),
        (s2, reg(1)),
        (s3, reg(1)),
        (pattern, reg(16)),
        (kk, reg(5)),
        (sr, reg(8)),
    ] {
        tb.decl(sg, dc);
    }

    let s_sr = tb.sens(&[(sr, EdgeFilter::Any)]);
    let s_pos = tb.sens(&[(clk, EdgeFilter::Pos)]);
    let s_neg = tb.sens(&[(clk, EdgeFilter::Neg)]);

    // proc_insts の順 (§6.5 規則 1): 連続代入、top の initial/always (ソース順)、子の always。
    // assign sout = sr[7];
    let ca = tb.proc(
        piso,
        ProcKind::ContAssign {
            sens: SensId::new(s_sr as usize),
        },
        vec![
            Op::Set(
                sout,
                Rc::new(move |cx| {
                    let (a, b) = rd(cx, sr);
                    ((a >> 7) & 1, (b >> 7) & 1)
                }),
            ),
            Op::WaitStatic,
        ],
    );
    tb.static_sens.push((sr, ca));
    // always @(posedge clk) begin s3 <= s2; s1 <= sin; s2 <= s1; end
    tb.proc(
        top,
        ProcKind::Always,
        vec![
            Op::Wait(s_pos),
            Op::Nba(s3, sig(s2)),
            Op::Nba(s1, sig(sin)),
            Op::Nba(s2, sig(s1)),
            Op::Goto(0),
        ],
    );
    // initial clk = 1'b0;
    tb.proc(top, ProcKind::Initial, vec![Op::Set(clk, k(0)), Op::Done]);
    // always #5 clk = ~clk;
    tb.proc(
        top,
        ProcKind::Always,
        vec![
            Op::Delay(5),
            Op::Set(
                clk,
                Rc::new(move |cx| {
                    let (a, b) = rd(cx, clk);
                    ((!a | b) & 1, b)
                }),
            ),
            Op::Goto(0),
        ],
    );
    // initial begin $dumpfile("dump.vcd"); $dumpvars(1, top); end
    tb.proc(
        top,
        ProcKind::Initial,
        vec![
            Op::Sys(SysTaskId::DumpFile, vec![Arg::Str("dump.vcd")]),
            dumpvars(vec![Arg::Int(1), Arg::Scope(0, 0)]),
            Op::Done,
        ],
    );
    // 刺激
    tb.proc(
        top,
        ProcKind::Initial,
        vec![
            Op::Set(pattern, k(0b1011_0010_1110_0101)), // 0
            Op::Set(sin, k(0)),                         // 1
            Op::Set(load, k(1)),                        // 2
            Op::Set(d, k(0xc5)),                        // 3
            Op::Delay(1),                               // 4
            Op::Wait(s_neg),                            // 5
            Op::Set(load, k(0)),                        // 6
            Op::Set(kk, k(0)),                          // 7: for (k = 0; k < 16; k = k + 1)
            Op::JmpIfNot(
                Rc::new(move |cx| {
                    let (a, b) = rd(cx, kk);
                    if b != 0 {
                        (1, 1)
                    } else {
                        (u64::from(a < 16), 0)
                    }
                }),
                13,
            ), // 8
            Op::Set(
                sin,
                Rc::new(move |cx| {
                    let (a, b) = rd(cx, pattern);
                    let (ka, _) = rd(cx, kk);
                    let i = 15 - ka;
                    ((a >> i) & 1, (b >> i) & 1)
                }),
            ), // 9: sin = pattern[15 - k]
            Op::Wait(s_neg),                            // 10
            Op::Set(
                kk,
                Rc::new(move |cx| {
                    let (a, _) = rd(cx, kk);
                    ((a + 1) & 0x1f, 0)
                }),
            ), // 11
            Op::Goto(8),                                // 12
            Op::Finish,                                 // 13
        ],
    );
    // sipo: always @(posedge clk) q <= {q[W-2:0], sin};
    tb.proc(
        sipo,
        ProcKind::Always,
        vec![
            Op::Wait(s_pos),
            Op::Nba(
                q,
                Rc::new(move |cx| {
                    let (qa, qb) = rd(cx, q);
                    let (sa, sb) = rd(cx, sin);
                    (((qa << 1) | sa) & 0xff, ((qb << 1) | sb) & 0xff)
                }),
            ),
            Op::Goto(0),
        ],
    );
    // piso: always @(posedge clk) if (load) sr <= d; else sr <= {sr[6:0], 1'b0};
    tb.proc(
        piso,
        ProcKind::Always,
        vec![
            Op::Wait(s_pos),
            Op::Nba(
                sr,
                Rc::new(move |cx| {
                    let (la, lb) = rd(cx, load);
                    if la == 1 && lb == 0 {
                        rd(cx, d)
                    } else {
                        let (a, b) = rd(cx, sr);
                        ((a << 1) & 0xff, (b << 1) & 0xff)
                    }
                }),
            ),
            Op::Goto(0),
        ],
    );
    tb.build()
}

/// `tests/designs/shift_register` の Icarus の期待 VCD と、差分テストの正規化 (信号の階層名 →
/// (時刻、最終値) の列) で一致する (plan.md §9.3、B-1 の VCD の比較)。
#[test]
fn shift_register_matches_icarus_vcd() {
    let r = run(shift_register());
    assert_eq!(r.result.reason, ExitReason::Finish { verbosity: 0 });
    assert_eq!(r.result.time, 170);
    assert!(r.out.diags().is_empty(), "{:?}", r.out.diags());
    let ours = r.file("dump.vcd");
    let expected = include_str!("../../../tests/designs/shift_register/expected.vcd.icarus");
    let e = difftest_vcd::parse_vcd(expected).expect("parse Icarus VCD");
    let a = difftest_vcd::parse_vcd(&ours).expect("parse sv-sim VCD");
    assert_eq!(
        a.signals.keys().collect::<Vec<_>>(),
        e.signals.keys().collect::<Vec<_>>()
    );
    if let Some(diff) = difftest_vcd::compare_vcd(&e, &a) {
        panic!("VCD differs from Icarus: {diff}\n--- sv-sim ---\n{ours}");
    }
    // ヘッダの `$var` の種類・幅・範囲も Icarus と同じ (差分テストの正規化は無視する部分。M1-T24)。
    assert_eq!(header_shape(&ours), header_shape(expected), "{ours}");
    // 逆順モード (§6.5 規則 7) でも同じ。
    let b = shift_register();
    let out = MemorySink::new();
    let vcd = MemoryVcd::new();
    let mut sim = Simulation::new(
        b.design,
        b.mock,
        SimOptions {
            sched_order: SchedOrder::Reverse,
            ..SimOptions::default()
        },
        Box::new(out),
    );
    sim.set_interner(b.names);
    sim.vcd_mut().set_opener(Box::new(vcd.clone()));
    sim.run();
    let rev = difftest_vcd::parse_vcd(&vcd.get_string("dump.vcd").unwrap()).unwrap();
    assert_eq!(difftest_vcd::compare_vcd(&e, &rev), None);
}
