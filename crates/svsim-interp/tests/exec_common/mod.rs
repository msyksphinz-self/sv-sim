//! インタプリタのテストの共通部品: 手で組んだ MIR の設計 ([`DesignB`]) と本体 ([`BodyB`]) の組み立て、
//! `Simulation<Interp>` での実行、信号の値の読み出し。
//!
//! - 設計はインスタンス 1 個 (`inst0`、特殊化 1 個)。局所番号 `i` の信号は `SignalId(i)` (`inst_slots` は恒等)。
//! - 組み立てた設計は必ず svsim-mir の検証器 (`verify`) に通す (検証器を通った MIR を前提にするため)。

#![allow(dead_code, missing_docs)]

use std::sync::Arc;

use svsim_common::source::{FileOrigin, SourceMap, Span};
use svsim_common::{ArenaLayoutBuilder, Idx, IndexVec, Interner};
use svsim_interp::exec::Interp;
use svsim_logic::{BitVec, LogicVec};
use svsim_mir::*;
use svsim_runtime::*;

/// 本体の組み立て。
pub struct BodyB {
    pub blocks: Vec<Block>,
    pub temps: IndexVec<TempId, TempInfo>,
    pub autos: IndexVec<AutoId, AutoInfo>,
    pub args: Vec<Operand>,
    /// システムタスク・関数の引数 (M1-T23)。
    pub sys_args: Vec<SysArg>,
    /// 文字列リテラル (M1-T23)。
    pub strs: Vec<u8>,
    fb: FrameBuilder,
}

impl Default for BodyB {
    fn default() -> Self {
        Self::new()
    }
}

impl BodyB {
    /// 入口のブロック (bb0、終端は `Halt`) を持つ本体。
    pub fn new() -> Self {
        BodyB {
            blocks: vec![Block {
                insts: vec![],
                term: Terminator::Halt,
            }],
            temps: IndexVec::new(),
            autos: IndexVec::new(),
            args: vec![],
            sys_args: vec![],
            strs: vec![],
            fb: FrameBuilder::new(),
        }
    }

    /// `Body.sys_args` に足して範囲を返す (M1-T23)。
    pub fn sys(&mut self, a: &[SysArg]) -> SysArgRange {
        let start = self.sys_args.len() as u32;
        self.sys_args.extend_from_slice(a);
        SysArgRange::new(start, a.len() as u32)
    }

    /// 文字列リテラルを `Body.strs` に足して引数にする (M1-T23)。
    pub fn str_arg(&mut self, s: &[u8]) -> SysArg {
        let start = self.strs.len() as u32;
        self.strs.extend_from_slice(s);
        SysArg::Str(StrRange::new(start, s.len() as u32))
    }

    /// システムタスクを bb `b` に足す (M1-T23)。
    pub fn sys_task(&mut self, b: BlockId, id: SysTaskId, fmt: Option<FmtId>, a: &[SysArg]) {
        let args = self.sys(a);
        self.push(b, Inst::SysTask { id, fmt, args });
    }

    /// システム関数を bb `b` に足す (M1-T23)。
    pub fn sys_func(&mut self, b: BlockId, id: SysFuncId, dst: Place, a: &[SysArg]) {
        let args = self.sys(a);
        self.push(b, Inst::SysFunc { id, dst, args });
    }

    pub fn temp(&mut self, ty: VType) -> TempId {
        let off = self.fb.alloc(ty.storage_words()).unwrap();
        self.temps.push(TempInfo { ty, off })
    }

    pub fn auto(&mut self, ty: VType) -> AutoId {
        let off = self.fb.alloc(ty.storage_words()).unwrap();
        self.autos.push(AutoInfo {
            name: None,
            ty,
            off,
            array: None,
        })
    }

    pub fn auto_array(&mut self, ty: VType, dims: Vec<(i64, i64)>) -> AutoId {
        let arr = ArrayLayout::new(dims, ty.storage_words()).unwrap();
        let off = self.fb.alloc(arr.total_words().unwrap()).unwrap();
        self.autos.push(AutoInfo {
            name: None,
            ty,
            off,
            array: Some(arr),
        })
    }

    /// 新しいブロック (終端は `Halt`)。
    pub fn block(&mut self) -> BlockId {
        self.blocks.push(Block {
            insts: vec![],
            term: Terminator::Halt,
        });
        BlockId::new(self.blocks.len() - 1)
    }

    pub fn push(&mut self, b: BlockId, i: Inst) {
        self.blocks[b.index()].insts.push(i);
    }

    pub fn term(&mut self, b: BlockId, t: Terminator) {
        self.blocks[b.index()].term = t;
    }

    /// `Body.args` に足して範囲を返す。
    pub fn args(&mut self, ops: &[Operand]) -> ArgRange {
        let start = self.args.len() as u32;
        self.args.extend_from_slice(ops);
        ArgRange::new(start, ops.len() as u32)
    }

    /// 演算の引数 (3 個までは命令の中、それより多ければ `Body.args`)。
    pub fn small_args(&mut self, ops: &[Operand]) -> SmallArgs {
        match ops.len() {
            0 => SmallArgs::Zero,
            1 => SmallArgs::One([ops[0]]),
            2 => SmallArgs::Two([ops[0], ops[1]]),
            3 => SmallArgs::Three([ops[0], ops[1], ops[2]]),
            _ => SmallArgs::Range(self.args(ops)),
        }
    }

    /// `dst = op(args)` を bb `b` に足す。
    pub fn op(&mut self, b: BlockId, dst: Place, op: MirOp, args: &[Operand], ty: VType) {
        let args = self.small_args(args);
        self.push(b, Inst::Op { dst, op, args, ty });
    }

    /// `Store` を bb `b` に足す。
    pub fn store(&mut self, b: BlockId, dst: SigPlace, src: Operand) {
        self.push(
            b,
            Inst::Store {
                dst,
                src,
                driver: None,
            },
        );
    }

    /// 要素の選択 (`Sel.elem`) を作る。
    pub fn elem_sel(&mut self, idx: &[Operand], bits: BitSel) -> Sel {
        Sel {
            elem: Some(self.args(idx)),
            bits,
        }
    }

    pub fn finish(self, classes: &mut FrameClasses) -> Body {
        Body {
            blocks: IndexVec::from_raw(self.blocks),
            entry: BlockId::new(0),
            temps: self.temps,
            autos: self.autos,
            frame: self.fb.finish(classes),
            args: self.args,
            sys_args: self.sys_args,
            strs: self.strs,
        }
    }
}

/// 信号の宣言 (種類、要素の型、unpacked 配列の範囲)。
type SigDecl = (SignalKind, VType, Option<Vec<(i64, i64)>>);

/// 関数・タスクの宣言 (M1-T15b)。引数の名前は `build` が `p<番号>` で付ける。
struct FuncDecl {
    kind: FuncKind,
    body: Body,
    lifetime: Lifetime,
    params: Vec<(ParamDir, VType, ParamPlace)>,
    ret: Option<(VType, ParamPlace)>,
}

/// 設計の組み立て。
pub struct DesignB {
    pub consts: ConstPool,
    sigs: Vec<SigDecl>,
    procs: Vec<(ProcKind, Body, MirScopeId)>,
    funcs: Vec<FuncDecl>,
    /// `Fill` の後に足す初期化 (`InitAction::Run` 等。M1-T15b)。
    pub extra_init: Vec<InitAction>,
    sens: Vec<Vec<(u32, EdgeFilter)>>,
    static_sens: Vec<(u32, u32)>,
    classes: FrameClasses,
    pub unit: TimeExp,
    pub precision: TimeExp,
    pub global: TimeExp,
    pub formats: IndexVec<FmtId, FormatSpec>,
    /// モジュールの中のスコープ (名前, 親の番号。番号 0 はモジュール)。名前付きブロック (M1-T23)。
    pub scopes: Vec<(&'static str, u32)>,
    /// インスタンスの階層名。
    pub inst_name: &'static str,
    /// ソースのファイル `t.v` の中身 (位置の表示用)。
    pub source: Vec<u8>,
    /// 命令 → ソースの位置 (ファイルは `t.v`。バイト位置の範囲)。
    pub spans: Vec<(InstLoc, u32, u32)>,
}

impl Default for DesignB {
    fn default() -> Self {
        Self::new()
    }
}

impl DesignB {
    pub fn new() -> Self {
        DesignB {
            consts: ConstPool::new(),
            sigs: vec![],
            procs: vec![],
            funcs: vec![],
            extra_init: vec![],
            sens: vec![],
            static_sens: vec![],
            classes: FrameClasses::new(),
            unit: TimeExp::NS,
            precision: TimeExp::NS,
            global: TimeExp::NS,
            formats: IndexVec::new(),
            scopes: vec![],
            inst_name: "top",
            source: b"module top; endmodule\n".to_vec(),
            spans: vec![],
        }
    }

    /// 書式を足す (M1-T23)。
    pub fn format(&mut self, args: &[FmtArg<'_>], radix: svsim_logic::fmt::FmtRadix) -> FmtId {
        self.formats
            .push(FormatSpec::from_args(args, radix).unwrap())
    }

    pub fn sig(&mut self, ty: VType) -> LocalSigId {
        self.sigs.push((SignalKind::Var, ty, None));
        LocalSigId::new(self.sigs.len() - 1)
    }

    pub fn event(&mut self) -> LocalSigId {
        self.sigs.push((SignalKind::Event, VType::Event, None));
        LocalSigId::new(self.sigs.len() - 1)
    }

    pub fn array(&mut self, ty: VType, dims: Vec<(i64, i64)>) -> LocalSigId {
        self.sigs.push((SignalKind::Var, ty, Some(dims)));
        LocalSigId::new(self.sigs.len() - 1)
    }

    /// 幅 ≤ 64 の整数の定数。
    pub fn c(&mut self, ty: VType, v: u64) -> Operand {
        Operand::Const(self.consts.push_u64(ty, v))
    }

    /// 4 値の定数 (符号は `signed`)。
    pub fn cl(&mut self, v: &LogicVec, signed: bool) -> Operand {
        Operand::Const(self.consts.push_logic(signed, v.as_ref()))
    }

    /// 2 値の定数。
    pub fn cb(&mut self, v: &BitVec, signed: bool) -> Operand {
        Operand::Const(self.consts.push_bits(signed, v.as_ref()))
    }

    /// 実数の定数。
    pub fn cr(&mut self, v: f64) -> Operand {
        Operand::Const(self.consts.push_real(v))
    }

    pub fn sens(&mut self, items: &[(u32, EdgeFilter)]) -> SensId {
        self.sens.push(items.to_vec());
        SensId::new(self.sens.len() - 1)
    }

    /// (信号, ProcInstId) の静的な感度。
    pub fn static_sens(&mut self, sig: LocalSigId, pi: u32) {
        self.static_sens.push((sig.as_u32(), pi));
    }

    /// プロセス (と実体) を足す。`ForkChild` 以外は `proc_insts` にも入る。
    pub fn proc(&mut self, kind: ProcKind, b: BodyB) -> ProcId {
        self.proc_in(kind, b, 0)
    }

    /// スコープ `scope` (`scopes` の番号 + 1。0 はモジュール) のプロセスを足す。
    pub fn proc_in(&mut self, kind: ProcKind, b: BodyB, scope: u32) -> ProcId {
        let body = b.finish(&mut self.classes);
        self.procs
            .push((kind, body, MirScopeId::new(scope as usize)));
        ProcId::new(self.procs.len() - 1)
    }

    pub fn initial(&mut self, b: BodyB) -> ProcId {
        self.proc(ProcKind::Initial, b)
    }

    /// 合成関数 (`$strobe`/`$monitor` 用) などの関数を足す (automatic、引数・戻り値なし)。
    pub fn func(&mut self, kind: FuncKind, b: BodyB) -> FuncId {
        self.subr(kind, Lifetime::Automatic, vec![], None, b)
    }

    /// 引数・戻り値を持つ関数・タスクを足す (M1-T15b)。
    pub fn subr(
        &mut self,
        kind: FuncKind,
        lifetime: Lifetime,
        params: Vec<(ParamDir, VType, ParamPlace)>,
        ret: Option<(VType, ParamPlace)>,
        b: BodyB,
    ) -> FuncId {
        let body = b.finish(&mut self.classes);
        self.funcs.push(FuncDecl {
            kind,
            body,
            lifetime,
            params,
            ret,
        });
        FuncId::new(self.funcs.len() - 1)
    }

    /// 次に足すプロセスの番号 (`Fork` の子を親より先に参照するため。M1-T15b)。
    pub fn next_proc(&self) -> ProcId {
        ProcId::new(self.procs.len())
    }

    /// 次に足す関数の番号 (再帰・fork の子の `parent` を本体より先に参照するため。M1-T15b)。
    pub fn next_func(&self) -> FuncId {
        FuncId::new(self.funcs.len())
    }

    /// サブルーチンの static 変数 (`SignalKind::SubrStatic`。M1-T15b)。
    pub fn subr_static(&mut self, ty: VType) -> LocalSigId {
        self.sigs.push((SignalKind::SubrStatic, ty, None));
        LocalSigId::new(self.sigs.len() - 1)
    }

    /// fork の子 (§9.3.2) を足す。
    pub fn fork_child(&mut self, parent: CodeRef, b: BodyB) -> ProcId {
        self.proc(ProcKind::ForkChild { parent }, b)
    }

    pub fn always(&mut self, b: BodyB) -> ProcId {
        self.proc(ProcKind::Always, b)
    }

    pub fn build(self) -> MirDesign {
        self.build_full().0
    }

    /// 設計と名前の表・ソースの表 (M1-T23)。
    pub fn build_full(self) -> (MirDesign, Interner, SourceMap) {
        let mut names = Interner::new();
        let mut sm = SourceMap::new();
        let file = sm.add_file(
            FileOrigin::Virtual { name: "t.v".into() },
            self.source.clone(),
        );
        let span = Span::new(file, 0, 6);
        let mut lb = ArenaLayoutBuilder::new();
        let mut signals = IndexVec::new();
        for (i, (kind, ty, dims)) in self.sigs.iter().enumerate() {
            let array = dims
                .as_ref()
                .map(|d| ArrayLayout::new(d.clone(), ty.storage_words()).unwrap());
            let words = match &array {
                Some(a) => a.total_words().unwrap(),
                None => ty.storage_words(),
            };
            let off = lb.alloc(words, 1).unwrap();
            signals.push(SignalInfo {
                name: names.intern(&format!("s{i}")),
                inst: InstId::new(0),
                scope: MirScopeId::new(0),
                kind: *kind,
                ty: *ty,
                storage: Storage { off, array },
                span,
                aliases: vec![],
                drivers: vec![],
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
        let mut procs = IndexVec::new();
        let mut proc_insts = IndexVec::new();
        for (kind, body, scope) in self.procs {
            let p = procs.push(Proc {
                kind,
                spec: MirSpecId::new(0),
                scope,
                body,
                span,
            });
            if !matches!(kind, ProcKind::ForkChild { .. }) {
                proc_insts.push(ProcInst {
                    proc: p,
                    inst: InstId::new(0),
                });
            }
        }
        let funcs: IndexVec<FuncId, Func> = self
            .funcs
            .into_iter()
            .map(|fd| Func {
                kind: fd.kind,
                spec: MirSpecId::new(0),
                scope: MirScopeId::new(0),
                body: fd.body,
                lifetime: fd.lifetime,
                params: fd
                    .params
                    .iter()
                    .enumerate()
                    .map(|(k, &(dir, ty, place))| ParamInfo {
                        name: names.intern(&format!("p{k}")),
                        dir,
                        ty,
                        place,
                    })
                    .collect(),
                ret: fd.ret,
                span,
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
        let mut specs = IndexVec::new();
        specs.push(SpecInfo {
            name: names.intern("top"),
            n_slots,
            n_refs: 0,
            procs: procs.indices().collect(),
            funcs: funcs.indices().collect(),
            timescale: Timescale {
                unit: self.unit,
                precision: self.precision,
            },
            root_scope: MirScopeId::new(0),
        });
        let mut scopes = IndexVec::new();
        scopes.push(ScopeInfo {
            spec: MirSpecId::new(0),
            parent: None,
            name: None,
            kind: ScopeKind::Module,
        });
        for (name, parent) in &self.scopes {
            scopes.push(ScopeInfo {
                spec: MirSpecId::new(0),
                parent: Some(MirScopeId::new(*parent as usize)),
                name: Some(names.intern(name)),
                kind: ScopeKind::Block,
            });
        }
        let mut debug = DebugInfo::default();
        for &(loc, lo, hi) in &self.spans {
            debug.spans.insert(loc, Span::new(file, lo, hi));
        }
        let mut insts = IndexVec::new();
        insts.push(InstInfo {
            spec: MirSpecId::new(0),
            parent: None,
            hier_name: names.intern(self.inst_name),
            slots: 0..n_slots,
            refs: 0..0,
        });
        // §5.3: 4 値の変数は X、それ以外は 0 (アリーナは 0 で始まる)。
        let mut init: Vec<InitAction> = signals
            .iter_enumerated()
            .filter(|(_, s): &(SignalId, &SignalInfo)| s.ty.is_four_state())
            .map(|(sg, _)| InitAction::Fill {
                sig: sg,
                value: InitFill::X,
            })
            .collect();
        init.extend(self.extra_init);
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
            sens,
            consts: self.consts,
            formats: self.formats,
            scopes,
            drivers: IndexVec::new(),
            init,
            time_precision: self.global,
            debug,
        };
        if let Err(errs) = verify(&d) {
            for e in &errs {
                eprintln!("verify: {e}");
            }
            panic!("hand-built MIR does not verify ({} errors)", errs.len());
        }
        (d, names, sm)
    }
}

/// 実行の結果。
pub struct Run {
    pub sim: Simulation<Interp>,
    pub result: SimResult,
    pub out: MemorySink,
}

impl Run {
    /// 信号 (スカラ) の値のワード列。
    pub fn words(&self, s: LocalSigId) -> Vec<u64> {
        let d = self.sim.design();
        let si = &d.signals[SignalId::new(s.index())];
        self.sim
            .arena()
            .slice(si.storage.off, si.ty.storage_words())
            .to_vec()
    }

    /// 配列の要素 (宣言の範囲の添字) の値のワード列。
    pub fn elem_words(&self, s: LocalSigId, idx: &[i64]) -> Vec<u64> {
        let d = self.sim.design();
        let si = &d.signals[SignalId::new(s.index())];
        let arr = si.storage.array.as_ref().unwrap();
        let off = arr.elem_offset(si.storage.off, idx).unwrap();
        self.sim.arena().slice(off, si.ty.storage_words()).to_vec()
    }

    /// 4 値の信号の値。
    pub fn logic(&self, s: LocalSigId) -> LogicVec {
        let w = self.width(s);
        LogicVec::from_ref(svsim_logic::LogicRef::from_planar(w, &self.words(s)))
    }

    /// 2 値の信号の値。
    pub fn bits(&self, s: LocalSigId) -> BitVec {
        let w = self.width(s);
        BitVec::from_ref(svsim_logic::BitRef::new(w, &self.words(s)))
    }

    /// 実数の信号の値。
    pub fn real(&self, s: LocalSigId) -> f64 {
        f64::from_bits(self.words(s)[0])
    }

    /// 信号の値の 0/1/x/z の文字列 (MSB が先)。2 値も同じ形。
    pub fn bstr(&self, s: LocalSigId) -> String {
        let d = self.sim.design();
        let ty = d.signals[SignalId::new(s.index())].ty;
        if ty.is_four_state() {
            self.logic(s).to_bits_string()
        } else {
            self.bits(s).to_bits_string()
        }
    }

    pub fn width(&self, s: LocalSigId) -> u32 {
        self.sim.design().signals[SignalId::new(s.index())]
            .ty
            .width()
            .unwrap()
    }
}

/// 設計を `Interp` で最後まで実行する。
pub fn run(d: MirDesign) -> Run {
    run_with(d, SimOptions::default())
}

pub fn run_with(d: MirDesign, opts: SimOptions) -> Run {
    run_with_interp(d, opts, Interp::new())
}

/// 設定済みの `Interp` で実行する (`run_func` の深さの上限等。M1-T15b)。
pub fn run_with_interp(d: MirDesign, opts: SimOptions, interp: Interp) -> Run {
    let out = MemorySink::new();
    let mut sim = Simulation::new(Arc::new(d), interp, opts, Box::new(out.clone()));
    let result = sim.run();
    Run { sim, result, out }
}

/// 名前の表・ソースの表を与えて実行する (`%m`、`$finish` の位置。M1-T23)。
pub fn run_full(b: DesignB, opts: SimOptions) -> Run {
    let (d, names, sm) = b.build_full();
    let out = MemorySink::new();
    let mut sim = Simulation::new(Arc::new(d), Interp::new(), opts, Box::new(out.clone()));
    sim.set_interner(Arc::new(names));
    sim.set_source_map(Arc::new(sm));
    let result = sim.run();
    Run { sim, result, out }
}

/// 4 値の文字列から値を作る (`'_'` は無視しない。`0 1 x z` だけ)。
pub fn lv(s: &str) -> LogicVec {
    LogicVec::from_bits_str(s).unwrap()
}

/// 2 値の文字列から値を作る。
pub fn bv(s: &str) -> BitVec {
    BitVec::from_bits_str(s).unwrap()
}

/// 決定的な乱数 (xorshift64*)。proptest を足さずに性質テストをする (svsim-common と同じ方針)。
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// 幅 `w` のランダムな 4 値の値。`unknown_rate` は 0〜100 (X/Z のビットの割合の目安)。
    pub fn logic(&mut self, w: u32, unknown_rate: u64) -> LogicVec {
        let mut v = LogicVec::zero(w);
        for i in 0..w {
            let b = if self.below(100) < unknown_rate {
                if self.next() & 1 == 0 {
                    svsim_logic::Logic::X
                } else {
                    svsim_logic::Logic::Z
                }
            } else if self.next() & 1 == 0 {
                svsim_logic::Logic::L0
            } else {
                svsim_logic::Logic::L1
            };
            v.set_bit(i, b);
        }
        v
    }

    /// 幅 `w` のランダムな 2 値の値。
    pub fn bits(&mut self, w: u32) -> BitVec {
        let mut v = BitVec::zero(w);
        for i in 0..w {
            v.set_bit(i, self.next() & 1 == 1);
        }
        v
    }
}
