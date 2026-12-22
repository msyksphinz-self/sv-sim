//! インタプリタのテストの共通部品: 手で組んだ MIR の設計 ([`DesignB`]) と本体 ([`BodyB`]) の組み立て、
//! `Simulation<Interp>` での実行、信号の値の読み出し。
//!
//! - 設計は既定でインスタンス 1 個 (`inst0`、特殊化 1 個)。局所番号 `i` の信号は `SignalId(i)` (`inst_slots` は恒等)。
//! - [`DesignB::new_spec`] で特殊化を足すと、特殊化 `k` のインスタンス `k` (親は `inst0`) が 1 個できる
//!   (下向きの階層参照 `CallTarget::Hier` のテスト用。M1-T15b)。特殊化 0 の信号を先に全部宣言すれば、
//!   特殊化 0 の局所番号と `SignalId` は一致したまま。他の特殊化の信号は [`DesignB::global_sig`] で引く。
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

/// 検証の前に設計を直す処理。
pub type PostHook = Box<dyn FnOnce(&mut MirDesign)>;

/// 設計の組み立て。
pub struct DesignB {
    pub consts: ConstPool,
    sigs: Vec<SigDecl>,
    procs: Vec<(ProcKind, Body, MirScopeId)>,
    funcs: Vec<FuncDecl>,
    /// 信号・プロセス・関数の特殊化 (宣言の順。M1-T15b)。
    sig_spec: Vec<u32>,
    proc_spec: Vec<u32>,
    func_spec: Vec<u32>,
    /// 今の特殊化 (`sig`/`proc`/`subr` が足す先)。
    cur_spec: u32,
    n_specs: u32,
    /// 下向きの参照 (元の特殊化, 先の特殊化)。
    inst_refs: Vec<(u32, u32)>,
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
    /// (インスタンス k, 特殊化 s): インスタンス k を特殊化 s のインスタンスにする (同じモジュールの
    /// 2 つ目のインスタンス。特殊化 k の信号の形と参照の数は s と同じにし、特殊化 k にはプロセスを置かない。
    /// 特殊化 s のプロセスはインスタンス k でも起動する。M1-T24)。
    pub shared_specs: Vec<(u32, u32)>,
    /// 検証の前に設計を直す処理 (`NetTable`・上書きの位置を手で組む。M2-T12)。
    pub post: Option<PostHook>,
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
            sig_spec: vec![],
            proc_spec: vec![],
            func_spec: vec![],
            cur_spec: 0,
            n_specs: 1,
            inst_refs: vec![],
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
            shared_specs: vec![],
            post: None,
        }
    }

    /// 書式を足す (M1-T23)。
    pub fn format(&mut self, args: &[FmtArg<'_>], radix: svsim_logic::fmt::FmtRadix) -> FmtId {
        self.formats
            .push(FormatSpec::from_args(args, radix).unwrap())
    }

    pub fn sig(&mut self, ty: VType) -> LocalSigId {
        self.push_sig((SignalKind::Var, ty, None))
    }

    /// 種類を指定して信号を足す (ネット、ドライバの枠。M2-T12)。
    pub fn sig_kind(&mut self, kind: SignalKind, ty: VType) -> LocalSigId {
        self.push_sig((kind, ty, None))
    }

    /// 特殊化 `cur_spec` に信号を足し、その特殊化の中の局所番号を返す。
    fn push_sig(&mut self, decl: SigDecl) -> LocalSigId {
        let local = self
            .sig_spec
            .iter()
            .filter(|&&k| k == self.cur_spec)
            .count();
        self.sigs.push(decl);
        self.sig_spec.push(self.cur_spec);
        LocalSigId::new(local)
    }

    /// 特殊化を足す (インスタンスは 1 個、親は `inst0`)。以後の宣言はこの特殊化に入る (M1-T15b)。
    pub fn new_spec(&mut self) -> u32 {
        self.n_specs += 1;
        self.cur_spec = self.n_specs - 1;
        self.cur_spec
    }

    /// 以後の宣言を特殊化 `k` に入れる。
    pub fn in_spec(&mut self, k: u32) {
        assert!(k < self.n_specs);
        self.cur_spec = k;
    }

    /// 今の特殊化から特殊化 `to` (のインスタンス) への下向きの参照を足す (§23.6)。
    pub fn inst_ref(&mut self, to: u32) -> InstRefId {
        let n = self
            .inst_refs
            .iter()
            .filter(|&&(f, _)| f == self.cur_spec)
            .count();
        self.inst_refs.push((self.cur_spec, to));
        InstRefId::new(n)
    }

    /// 特殊化 `spec` の局所番号 `local` の信号の実体 (build の後の `SignalId`)。
    pub fn global_sig(&self, spec: u32, local: LocalSigId) -> SignalId {
        let i = self
            .sig_spec
            .iter()
            .enumerate()
            .filter(|&(_, &k)| k == spec)
            .nth(local.index())
            .expect("signal")
            .0;
        SignalId::new(i)
    }

    pub fn event(&mut self) -> LocalSigId {
        self.push_sig((SignalKind::Event, VType::Event, None))
    }

    pub fn array(&mut self, ty: VType, dims: Vec<(i64, i64)>) -> LocalSigId {
        self.push_sig((SignalKind::Var, ty, Some(dims)))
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

    /// プロセス (と実体) を足す。`ForkChild`・`Override` 以外は `proc_insts` にも入る。
    pub fn proc(&mut self, kind: ProcKind, b: BodyB) -> ProcId {
        self.proc_in(kind, b, 0)
    }

    /// スコープ `scope` (`scopes` の番号 + 1。0 はモジュール) のプロセスを足す。
    pub fn proc_in(&mut self, kind: ProcKind, b: BodyB, scope: u32) -> ProcId {
        let body = b.finish(&mut self.classes);
        self.procs
            .push((kind, body, MirScopeId::new(scope as usize)));
        self.proc_spec.push(self.cur_spec);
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
        self.func_spec.push(self.cur_spec);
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
        self.push_sig((SignalKind::SubrStatic, ty, None))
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
        let n_specs = self.n_specs as usize;
        // 特殊化 k (≥ 1) の最上位のスコープの番号 (特殊化 0 のスコープの後ろに並べる)。
        let root_of = |k: u32| -> MirScopeId {
            if k == 0 {
                MirScopeId::new(0)
            } else {
                MirScopeId::new(self.scopes.len() + k as usize)
            }
        };
        let mut lb = ArenaLayoutBuilder::new();
        let mut signals: IndexVec<SignalId, SignalInfo> = IndexVec::new();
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
                inst: InstId::new(self.sig_spec[i] as usize),
                scope: root_of(self.sig_spec[i]),
                kind: *kind,
                ty: *ty,
                storage: Storage { off, array },
                span,
                aliases: vec![],
                drivers: vec![],
                decl: None,
                store: StoreKind::Plain,
                net: None,
            });
        }
        // インスタンス k (= 特殊化 k) の信号表。
        let mut inst_slots: Vec<SlotEntry> = vec![];
        let mut slot_ranges = vec![];
        for k in 0..n_specs as u32 {
            let start = inst_slots.len() as u32;
            for (sid, si) in signals.iter_enumerated() {
                let si: &SignalInfo = si;
                if self.sig_spec[sid.index()] == k {
                    inst_slots.push(SlotEntry {
                        sig: sid,
                        off: si.storage.off,
                    });
                }
            }
            slot_ranges.push(start..inst_slots.len() as u32);
        }
        let mut procs = IndexVec::new();
        let mut proc_insts = IndexVec::new();
        for (i, (kind, body, scope)) in self.procs.into_iter().enumerate() {
            let k = self.proc_spec[i];
            let p = procs.push(Proc {
                kind,
                spec: MirSpecId::new(k as usize),
                scope: if k == 0 { scope } else { root_of(k) },
                body,
                span,
            });
            if !matches!(kind, ProcKind::ForkChild { .. } | ProcKind::Override { .. }) {
                proc_insts.push(ProcInst {
                    proc: p,
                    inst: InstId::new(k as usize),
                });
            }
        }
        let func_spec = self.func_spec.clone();
        let funcs: IndexVec<FuncId, Func> = self
            .funcs
            .into_iter()
            .enumerate()
            .map(|(i, fd)| Func {
                kind: fd.kind,
                spec: MirSpecId::new(func_spec[i] as usize),
                scope: root_of(func_spec[i]),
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
        let mut inst_refs = vec![];
        let mut ref_ranges = vec![];
        for k in 0..n_specs as u32 {
            let start = inst_refs.len() as u32;
            for &(from, to) in &self.inst_refs {
                if from == k {
                    inst_refs.push(InstId::new(to as usize));
                }
            }
            ref_ranges.push(start..inst_refs.len() as u32);
            specs.push(SpecInfo {
                name: names.intern(if k == 0 { "top" } else { "sub" }),
                n_slots: slot_ranges[k as usize].len() as u32,
                n_refs: ref_ranges[k as usize].len() as u32,
                procs: procs
                    .iter_enumerated()
                    .filter(|(_, p): &(ProcId, &Proc)| p.spec.index() == k as usize)
                    .map(|(id, _)| id)
                    .collect(),
                funcs: funcs
                    .iter_enumerated()
                    .filter(|(_, f): &(FuncId, &Func)| f.spec.index() == k as usize)
                    .map(|(id, _)| id)
                    .collect(),
                timescale: Timescale {
                    unit: self.unit,
                    precision: self.precision,
                },
                root_scope: root_of(k),
                overrides: IndexVec::new(),
            });
        }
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
        for k in 1..n_specs {
            scopes.push(ScopeInfo {
                spec: MirSpecId::new(k),
                parent: None,
                name: None,
                kind: ScopeKind::Module,
            });
        }
        let mut debug = DebugInfo::default();
        for &(loc, lo, hi) in &self.spans {
            debug.spans.insert(loc, Span::new(file, lo, hi));
        }
        let mut insts = IndexVec::new();
        for k in 0..n_specs {
            let name = if k == 0 {
                self.inst_name.to_string()
            } else {
                format!("{}.u{k}", self.inst_name)
            };
            insts.push(InstInfo {
                spec: MirSpecId::new(k),
                parent: if k == 0 { None } else { Some(InstId::new(0)) },
                hier_name: names.intern(&name),
                slots: slot_ranges[k].clone(),
                refs: ref_ranges[k].clone(),
            });
        }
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
        for &(k, sp) in &self.shared_specs {
            let i = InstId::new(k as usize);
            insts[i].spec = MirSpecId::new(sp as usize);
            for s in signals.iter_mut() {
                if s.inst == i {
                    s.scope = root_of(sp);
                }
            }
            // 特殊化 sp のプロセスをインスタンス k でも起動する (同じ本体を 2 つのインスタンスで実行)。
            for (p, pr) in procs.iter_enumerated() {
                let pr: &Proc = pr;
                if pr.spec.index() == sp as usize
                    && !matches!(
                        pr.kind,
                        ProcKind::ForkChild { .. } | ProcKind::Override { .. }
                    )
                {
                    proc_insts.push(ProcInst { proc: p, inst: i });
                }
            }
        }
        let mut d = MirDesign {
            layout: lb.finish(),
            static_sens: StaticSensTable::from_lists(&lists),
            signals,
            specs,
            insts,
            inst_slots,
            inst_refs,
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
            nets: NetTable::default(),
        };
        if let Some(f) = self.post {
            f(&mut d);
        }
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

    /// 実体の信号 (スカラ) の値のワード列 (他の特殊化の信号。[`DesignB::global_sig`])。
    pub fn sig_words(&self, sig: SignalId) -> Vec<u64> {
        let si = &self.sim.design().signals[sig];
        self.sim
            .arena()
            .slice(si.storage.off, si.ty.storage_words())
            .to_vec()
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
