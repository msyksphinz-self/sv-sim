//! 本体 (`Body`) の CFG の組み立てと、本体の生成の入口 (plan.md §5.2、§5.4、M1-T14c)。
//!
//! [`generate`] が MIR 生成の全体 (インスタンス側の [`generate_instances`] + 本体側の
//! [`generate_bodies`]) を行う。本体側は T14b が残した本体の元 ([`ProcSource`]・[`FuncSource`]) から、
//! プロセス・関数・タスクの本体を作って枠の本体と置き換える (design.rs の「T14c が守る約束」)。
//!
//! # 作り方
//! - [`BodyBuilder`]: 基本ブロック・一時値・automatic 変数・フレームの配置・引数の列を持つ組み立て器。
//!   一時値は使い回さず、本体ごとのフレームに順に置く (中断をまたいで生きる値もフレームにある。B-1)。
//! - [`Lw`]: 本体 1 個を下ろす間の文脈 (組み立て器、式の出どころ [`Src`]、fork の段数、今のスコープ)。
//! - 式は `expr.rs`、文は `stmt.rs`、イベント制御と `wait` は `event.rs`、`@*` の感度は `sens.rs`、
//!   呼び出しとシステムタスクは `subr.rs`。
//! - fork の子 (§9.3.2) の本体は、親の本体を下ろす途中で `ProcId` だけを確保して作業の列 ([`Job`]) に
//!   積み、親の後で作る (Rust の再帰を使わない)。
//!
//! # 深さ (R-7、N-5)
//! 式・文の深さに比例して Rust のスタックを使う処理は無い: 文は作業用の列 (`stmt.rs`)、式も作業用の列
//! (`expr.rs`) でたどる。再帰が残るのは「呼び出しの出力の引数の添字の中の、呼び出しの出力の引数」
//! のように左辺値の中の添字の式を下ろす経路だけで、その入れ子の段数に比例する (式の深さではない)。
//!
//! # automatic 変数の置き場所 (§13.4.2、§6.21、N-15)
//! automatic のサブルーチンの引数・戻り値・局所変数 (中の名前付きブロック、fork の子のブロックの変数を
//! 含む) は、すべてサブルーチンの本体のフレームに置く。fork の子は `AutoPlace { up: 段数 }` で親の
//! フレームを指す。M1 の fork は `join` だけなので、子の局所変数を親のフレームに置いても、同じ活性化の
//! 中で同時に 2 つの子の実体が同じ変数を使うことは無い (plan.md §5.4 の「子のフレームに置く」と結果は
//! 同じ。`join_none` (M7) で見直す)。

use svsim_common::diag::{DiagCode, DiagSink, Diagnostic, Label};
use svsim_common::source::Span;
use svsim_common::{Idx, IndexVec, Interner};
use svsim_elab::{ElabDesign, SiteKey, Specialization, TypedModule};
use svsim_mir::{
    ArgRange, AutoId, AutoInfo, Block, BlockId, Body, CodeRef, FRAME_HEADER_WORDS, FrameBuilder,
    FrameClasses, FuncId, FuncKind, InstLoc, Lifetime, LocalSigId, MirDesign, MirScopeId,
    MirSpecId, Operand, OverrideSiteId, ProcId, ProcKind, SmallArgs, StaticSensTable, TempId,
    TempInfo, Terminator, VType,
};
use svsim_sema::hir::{DeclId, DeclKind, ExprId, ModuleDef, StmtId, StmtKind, SubrId};

use crate::design::{FuncSource, Generated, ProcSource, generate_instances};
use crate::layout::array_layout_of;
use crate::slots::{SiteRes, SpecMap};

// ---------------------------------------------------------------------------------------------
// 組み立て器
// ---------------------------------------------------------------------------------------------

/// 本体の組み立て器。
#[derive(Debug)]
pub struct BodyBuilder {
    /// 基本ブロック (終端命令が決まっていないものは仮の `Halt`)。
    pub blocks: IndexVec<BlockId, Block>,
    /// ブロックの終端命令が決まったか。
    done: Vec<bool>,
    /// 今のブロック。
    pub cur: BlockId,
    /// 一時値。
    pub temps: IndexVec<TempId, TempInfo>,
    /// automatic 変数。
    pub autos: IndexVec<AutoId, AutoInfo>,
    frame: FrameBuilder,
    /// `Body::args`。
    pub args: Vec<svsim_mir::Operand>,
    /// `Body::sys_args`。
    pub sys_args: Vec<svsim_mir::SysArg>,
    /// `Body::strs`。
    pub strs: Vec<u8>,
    /// デバッグ情報 (ブロック、命令の番号 (`u32::MAX` は終端命令)、位置)。
    spans: Vec<(BlockId, u32, Span)>,
    /// 今の文の位置。
    pub span: Span,
    /// フレームが `u32` ワードを溢れた。
    pub overflow: bool,
}

impl BodyBuilder {
    /// 入口のブロックだけを持つ組み立て器。`autos`/`frame` は枠の本体から引き継いだもの。
    pub fn new(autos: IndexVec<AutoId, AutoInfo>, frame: FrameBuilder, span: Span) -> Self {
        let mut blocks = IndexVec::new();
        let cur = blocks.push(Block {
            insts: Vec::new(),
            term: Terminator::Halt,
        });
        BodyBuilder {
            blocks,
            done: vec![false],
            cur,
            temps: IndexVec::new(),
            autos,
            frame,
            args: Vec::new(),
            sys_args: Vec::new(),
            strs: Vec::new(),
            spans: Vec::new(),
            span,
            overflow: false,
        }
    }

    /// 入口 (常にブロック 0)。
    pub fn entry(&self) -> BlockId {
        BlockId::new(0)
    }

    /// 新しいブロック (まだ今のブロックにはしない)。
    pub fn new_block(&mut self) -> BlockId {
        self.done.push(false);
        self.blocks.push(Block {
            insts: Vec::new(),
            term: Terminator::Halt,
        })
    }

    /// 今のブロックを `b` にする。
    pub fn switch(&mut self, b: BlockId) {
        self.cur = b;
    }

    /// 今のブロックが終わっていたら (到達しないコードの前)、新しいブロックに移る。
    fn ensure_open(&mut self) {
        if self.done[self.cur.index()] {
            let b = self.new_block();
            self.cur = b;
        }
    }

    /// 命令を足す。
    pub fn push(&mut self, inst: svsim_mir::Inst) {
        self.ensure_open();
        let blk = &mut self.blocks[self.cur];
        if matches!(
            inst,
            svsim_mir::Inst::SysTask { .. }
                | svsim_mir::Inst::SysFunc { .. }
                | svsim_mir::Inst::Strobe { .. }
                | svsim_mir::Inst::Monitor { .. }
                | svsim_mir::Inst::Store { .. }
                | svsim_mir::Inst::ScheduleNba { .. }
                | svsim_mir::Inst::Trigger { .. }
        ) {
            self.spans
                .push((self.cur, blk.insts.len() as u32, self.span));
        }
        blk.insts.push(inst);
    }

    /// 今のブロックを終端命令 `t` で終える。
    pub fn term(&mut self, t: Terminator) {
        self.ensure_open();
        if !matches!(t, Terminator::Jump(_)) {
            self.spans.push((self.cur, u32::MAX, self.span));
        }
        self.blocks[self.cur].term = t;
        self.done[self.cur.index()] = true;
    }

    /// 今のブロックを `Jump(b)` で終えて `b` に移る。
    pub fn goto(&mut self, b: BlockId) {
        self.term(Terminator::Jump(b));
        self.cur = b;
    }

    /// フレームに `words` ワードを確保する。
    pub fn alloc(&mut self, words: u32) -> u32 {
        match self.frame.alloc(words) {
            Ok(o) => o,
            Err(_) => {
                self.overflow = true;
                FRAME_HEADER_WORDS
            }
        }
    }

    /// 型 `ty` の一時値。
    pub fn temp(&mut self, ty: VType) -> TempId {
        let off = self.alloc(ty.storage_words());
        self.temps.push(TempInfo { ty, off })
    }

    /// `Body::args` の範囲。
    pub fn arg_range(&mut self, ops: &[Operand]) -> ArgRange {
        let start = self.args.len() as u32;
        self.args.extend_from_slice(ops);
        ArgRange::new(start, ops.len() as u32)
    }

    /// 演算の引数。
    pub fn small_args(&mut self, ops: &[Operand]) -> SmallArgs {
        match ops {
            [] => SmallArgs::Zero,
            [a] => SmallArgs::One([*a]),
            [a, b] => SmallArgs::Two([*a, *b]),
            [a, b, c] => SmallArgs::Three([*a, *b, *c]),
            _ => SmallArgs::Range(self.arg_range(ops)),
        }
    }

    /// 文字列リテラルを `strs` に置く。
    pub fn str_range(&mut self, bytes: &[u8]) -> svsim_mir::StrRange {
        let start = self.strs.len() as u32;
        self.strs.extend_from_slice(bytes);
        svsim_mir::StrRange::new(start, bytes.len() as u32)
    }

    /// 本体にする。終端命令の決まっていないブロックは `default` で終える。
    pub fn finish(
        mut self,
        default: Terminator,
        classes: &mut FrameClasses,
    ) -> (Body, Vec<(BlockId, u32, Span)>) {
        for (i, d) in self.done.iter().enumerate() {
            if !d {
                self.blocks[BlockId::new(i)].term = default.clone();
            }
        }
        let body = Body {
            blocks: self.blocks,
            entry: BlockId::new(0),
            temps: self.temps,
            autos: self.autos,
            frame: self.frame.finish(classes),
            args: self.args,
            sys_args: self.sys_args,
            strs: self.strs,
        };
        (body, self.spans)
    }
}

// ---------------------------------------------------------------------------------------------
// 式の出どころ
// ---------------------------------------------------------------------------------------------

/// 宣言の置き場所。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeclPlace {
    /// 信号 (局所番号)。
    Sig(LocalSigId),
    /// automatic 変数 (env の段数は [`Lw::up`])。
    Auto(AutoId),
}

/// 式を下ろすときの出どころ (どのモジュールの型付きの木で、宣言をどこに写すか)。
#[derive(Clone, Copy)]
pub struct Src<'a> {
    /// モジュール。
    pub m: &'a ModuleDef,
    /// 型付きの木。
    pub typed: &'a TypedModule,
    /// 特殊化 (階層参照の位置の引き当て)。
    pub sp: &'a Specialization,
    /// 本体の特殊化の番号の表。
    pub map: &'a SpecMap,
    /// automatic 変数 (`DeclId` の添字。サブルーチンの外は空)。
    pub autos: &'a [Option<AutoId>],
    /// ポート接続の子の側の式なら、子の宣言 → 親の局所番号 (規則 (4))。
    pub port: Option<&'a [(DeclId, LocalSigId)]>,
}

impl<'a> Src<'a> {
    /// 宣言の置き場所 (パラメータ等の信号でないものは `None`)。
    pub fn decl(&self, d: DeclId) -> Option<DeclPlace> {
        if let Some(p) = self.port {
            return p
                .iter()
                .find(|(x, _)| *x == d)
                .map(|(_, s)| DeclPlace::Sig(*s));
        }
        if let Some(s) = self.map.decl_slot(d) {
            return Some(DeclPlace::Sig(s));
        }
        self.autos
            .get(d.index())
            .copied()
            .flatten()
            .map(DeclPlace::Auto)
    }

    /// 階層参照の位置 `key` の表し方。
    pub fn site(&self, key: SiteKey) -> SiteRes {
        if self.port.is_some() {
            return SiteRes::Unresolved;
        }
        match self.sp.site_index.get(&key) {
            Some(&k) => self
                .map
                .sites
                .get(k as usize)
                .copied()
                .unwrap_or(SiteRes::Unresolved),
            None => SiteRes::Unresolved,
        }
    }

    /// HIR の式 `e` の階層参照の局所番号 (値・メモリの位置)。
    pub fn hier_slot(&self, e: ExprId) -> Option<LocalSigId> {
        match self.site(SiteKey::Expr(e)) {
            SiteRes::Slot(s) => Some(s),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 本体 1 個の文脈
// ---------------------------------------------------------------------------------------------

/// 後で作る本体の元。
#[derive(Clone, Copy, Debug)]
pub enum JobKind {
    /// fork の子の文 (§9.3.2)。
    Fork(StmtId),
    /// `force`/`assign` の右辺の追従 (§10.6)。
    Follow {
        /// 上書きの位置。
        site: OverrideSiteId,
        /// 右辺。
        rhs: ExprId,
        /// 書く値の型。
        ty: VType,
    },
}

/// 後で作る fork の子と、上書きの追従の本体。
#[derive(Clone, Debug)]
pub struct Job {
    /// 子のプロセス (枠は確保済み)。
    pub proc: ProcId,
    /// 本体の元。
    pub kind: JobKind,
    /// 特殊化。
    pub spec: MirSpecId,
    /// 子から見た親の automatic 変数の段数 (親が automatic のサブルーチンなら 1 以上)。
    pub up: u8,
    /// automatic の変数を持つサブルーチン (無ければ `None`)。
    pub subr: Option<SubrId>,
}

/// 本体 1 個を下ろす間の文脈。
pub struct Lw<'a, 'g> {
    /// 作っている MIR (定数・書式・感度・プロセス・関数の表に足す)。
    pub d: &'g mut MirDesign,
    /// フレームの区分。
    pub classes: &'g mut FrameClasses,
    /// 診断。
    pub diags: &'g mut DiagSink,
    /// 後で作る本体 (fork の子、上書きの追従)。
    pub jobs: &'g mut Vec<Job>,
    /// 既定の出どころ。
    pub src: Src<'a>,
    /// 組み立て器。
    pub b: BodyBuilder,
    /// 作っている本体。
    pub code: CodeRef,
    /// automatic 変数の env の段数 (fork の子の中で 1 以上)。
    pub up: u8,
    /// 今の文のスコープ (`%m`)。
    pub scope: MirScopeId,
    /// 本体のスコープ (`Proc.scope`/`Func.scope`)。
    pub body_scope: MirScopeId,
    /// automatic 変数を持つサブルーチン。
    pub subr: Option<SubrId>,
    /// `$strobe`/`$monitor` の合成関数の本体の中 (automatic 変数を参照できない)。
    pub in_sysargs: bool,
    /// 特殊化。
    pub spec: MirSpecId,
}

impl Lw<'_, '_> {
    /// 診断を出す。
    pub fn diag(&mut self, d: Diagnostic) {
        self.diags.emit(d);
    }

    /// エラーを出す。
    pub fn error(&mut self, code: DiagCode, span: Span, msg: impl Into<String>) {
        self.diag(
            Diagnostic::error(msg)
                .with_code(code)
                .with_label(Label::primary(span, "")),
        );
    }

    /// 警告を出す。
    pub fn warn(&mut self, code: DiagCode, span: Span, msg: impl Into<String>) {
        self.diag(
            Diagnostic::warning(msg)
                .with_code(code)
                .with_label(Label::primary(span, "")),
        );
    }

    /// 型 `ty` の一時値。
    pub fn temp(&mut self, ty: VType) -> TempId {
        self.b.temp(ty)
    }
}

// ---------------------------------------------------------------------------------------------
// automatic のサブルーチンの配置
// ---------------------------------------------------------------------------------------------

/// automatic のサブルーチン `s` の `DeclId` → `AutoId` の表 (引数・戻り値は T14b の約束どおり
/// `AutoId(i)`/`AutoId(n_args)`、局所変数はその後ろを宣言順)。static なら空。
fn auto_table(m: &ModuleDef, map: &SpecMap, s: SubrId) -> Vec<Option<AutoId>> {
    let sd = &m.subrs[s];
    if sd.lifetime != svsim_sema::hir::Lifetime::Automatic {
        return Vec::new();
    }
    let mut t: Vec<Option<AutoId>> = vec![None; m.decls.len()];
    let mut n = 0usize;
    for &d in &sd.args {
        t[d.index()] = Some(AutoId::new(n));
        n += 1;
    }
    if let Some(r) = sd.ret {
        t[r.index()] = Some(AutoId::new(n));
        n += 1;
    }
    for (d, x) in m.decls.iter_enumerated() {
        if t[d.index()].is_some() || map.decl_subr[d.index()] != Some(s) {
            continue;
        }
        if matches!(x.kind, DeclKind::Var | DeclKind::Event) {
            t[d.index()] = Some(AutoId::new(n));
            n += 1;
        }
    }
    t
}

/// automatic のサブルーチンの局所変数の `AutoInfo` を枠の本体の autos の後ろに足す。
fn add_auto_locals(
    m: &ModuleDef,
    typed: &TypedModule,
    table: &[Option<AutoId>],
    b: &mut BodyBuilder,
) {
    let mut locals: Vec<(AutoId, DeclId)> = table
        .iter()
        .enumerate()
        .filter_map(|(d, a)| a.map(|a| (a, DeclId::new(d))))
        .filter(|(a, _)| a.index() >= b.autos.len())
        .collect();
    locals.sort();
    for (a, d) in locals {
        debug_assert_eq!(a.index(), b.autos.len());
        let dt = typed.decl_type(d);
        // 配置が `u32` ワードに収まらない配列はフレームの溢れとして扱う (`EL0403`、panic しない)。
        let (array, words) = match array_layout_of(dt) {
            Ok(Some(arr)) => match arr.total_words() {
                Ok(w) => (Some(arr), w),
                Err(_) => {
                    b.overflow = true;
                    (None, dt.vtype.storage_words())
                }
            },
            Ok(None) => (None, dt.vtype.storage_words()),
            Err(_) => {
                b.overflow = true;
                (None, dt.vtype.storage_words())
            }
        };
        let off = b.alloc(words);
        b.autos.push(AutoInfo {
            name: Some(m.decls[d].name),
            ty: dt.vtype,
            off,
            array,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------------------------

/// MIR の生成の全体 (インスタンス側 + 本体側)。エラーがあれば `None`。
pub fn generate(
    elab: &ElabDesign,
    interner: &mut Interner,
    diags: &mut DiagSink,
) -> Option<MirDesign> {
    let mut g = generate_instances(elab, interner, diags)?;
    generate_bodies(&mut g, elab, diags);
    if diags.has_errors() {
        return None;
    }
    Some(g.design)
}

/// 枠の本体を作った本体で置き換える (design.rs の「T14c が守る約束」)。fork の子のプロセスと
/// `$strobe`/`$monitor` の合成関数を表の末尾に足す。
pub fn generate_bodies(g: &mut Generated, elab: &ElabDesign, diags: &mut DiagSink) {
    let Generated {
        design,
        maps,
        proc_src,
        drives,
        func_src,
        frame_classes,
    } = g;
    let hir = &*elab.hir;
    let mut jobs: Vec<Job> = Vec::new();
    let empty: Vec<Option<AutoId>> = Vec::new();

    // ---- プロセス (initial/always/連続代入/ポート接続) ----
    for p in 0..proc_src.len() {
        let pid = ProcId::new(p);
        let spec = design.procs[pid].spec;
        let map = &maps[spec];
        let sp = &elab.specs[map.elab_spec];
        let m = &hir.modules[sp.module];
        let src = Src {
            m,
            typed: &sp.typed,
            sp,
            map,
            autos: &empty,
            port: None,
        };
        let scope = design.procs[pid].scope;
        let span0 = design.procs[pid].span;
        let kind = design.procs[pid].kind;
        let mut lw = Lw {
            d: design,
            classes: frame_classes,
            diags,
            jobs: &mut jobs,
            src,
            b: BodyBuilder::new(IndexVec::new(), FrameBuilder::new(), span0),
            code: CodeRef::Proc(pid),
            up: 0,
            scope,
            body_scope: scope,
            subr: None,
            in_sysargs: false,
            spec,
        };
        let default = match &proc_src[pid] {
            ProcSource::Behavioral { index } => {
                let body = m.procs[*index as usize].body;
                crate::stmt::lower_stmt(&mut lw, body);
                match kind {
                    ProcKind::Always => Terminator::Jump(lw.b.entry()),
                    _ => Terminator::Halt,
                }
            }
            ProcSource::ContAssign { index } => {
                let ca = &m.cont_assigns[*index as usize];
                crate::stmt::cont_assign(&mut lw, ca, &drives[pid]);
                Terminator::WaitStatic
            }
            ProcSource::NetDeclAssign { decl } => {
                crate::stmt::net_decl_assign(&mut lw, *decl, &drives[pid]);
                Terminator::WaitStatic
            }
            ProcSource::PortConn(pc) => {
                let csp = &elab.specs[pc.child_spec];
                let cm = &hir.modules[csp.module];
                crate::stmt::port_conn(&mut lw, pc, cm, csp, &drives[pid]);
                Terminator::WaitStatic
            }
            ProcSource::GateInput { gate, term } => {
                let e = m.gates[*gate as usize].terminals[*term as usize];
                crate::stmt::gate_input(&mut lw, e, &drives[pid]);
                Terminator::WaitStatic
            }
        };
        install_proc(lw, pid, default);
    }

    // ---- 関数・タスク・初期化子の関数 ----
    for f in 0..func_src.len() {
        let fid = FuncId::new(f);
        let spec = design.funcs[fid].spec;
        let map = &maps[spec];
        let sp = &elab.specs[map.elab_spec];
        let m = &hir.modules[sp.module];
        let scope = design.funcs[fid].scope;
        // 枠の本体の autos (引数・戻り値) とその配置を引き継ぐ。
        let stub = &design.funcs[fid].body;
        let mut fb = FrameBuilder::new();
        let _ = fb.alloc(stub.frame.words.saturating_sub(FRAME_HEADER_WORDS));
        let mut b = BodyBuilder::new(stub.autos.clone(), fb, design.funcs[fid].span);
        let (table, subr) = match func_src[fid] {
            FuncSource::Subr(s) => (auto_table(m, map, s), Some(s)),
            FuncSource::InitExpr { .. } => (Vec::new(), None),
        };
        add_auto_locals(m, &sp.typed, &table, &mut b);
        let src = Src {
            m,
            typed: &sp.typed,
            sp,
            map,
            autos: &table,
            port: None,
        };
        let mut lw = Lw {
            d: design,
            classes: frame_classes,
            diags,
            jobs: &mut jobs,
            src,
            b,
            code: CodeRef::Func(fid),
            up: 0,
            scope,
            body_scope: scope,
            subr,
            in_sysargs: false,
            spec,
        };
        match func_src[fid] {
            FuncSource::Subr(s) => {
                // automatic の局所変数の初期化子 (呼び出しのたびに。§6.21)。
                crate::stmt::auto_inits(&mut lw, s);
                crate::stmt::lower_stmt(&mut lw, m.subrs[s].body);
            }
            FuncSource::InitExpr { decl } => crate::stmt::init_expr(&mut lw, decl),
        }
        install_func(lw, fid, Terminator::Return);
    }

    // ---- fork の子と上書きの追従 (作業の列。子の中の fork なども同じ列に積まれる) ----
    let mut k = 0;
    while k < jobs.len() {
        let job = jobs[k].clone();
        k += 1;
        let map = &maps[job.spec];
        let sp = &elab.specs[map.elab_spec];
        let m = &hir.modules[sp.module];
        let table = match job.subr {
            Some(s) => auto_table(m, map, s),
            None => Vec::new(),
        };
        let src = Src {
            m,
            typed: &sp.typed,
            sp,
            map,
            autos: &table,
            port: None,
        };
        let scope = design.procs[job.proc].scope;
        let span0 = design.procs[job.proc].span;
        let mut lw = Lw {
            d: design,
            classes: frame_classes,
            diags,
            jobs: &mut jobs,
            src,
            b: BodyBuilder::new(IndexVec::new(), FrameBuilder::new(), span0),
            code: CodeRef::Proc(job.proc),
            up: job.up,
            scope,
            body_scope: scope,
            subr: job.subr,
            in_sysargs: false,
            spec: job.spec,
        };
        let default = match job.kind {
            JobKind::Fork(stmt) => {
                crate::stmt::lower_stmt(&mut lw, stmt);
                Terminator::Halt
            }
            JobKind::Follow { site, rhs, ty } => {
                crate::overrides::follow_body(&mut lw, site, rhs, ty);
                Terminator::Jump(lw.b.entry())
            }
        };
        install_proc(lw, job.proc, default);
    }

    // 感度の信号のうち、本体が読むビットの範囲 (M2-T11d)。
    design.static_sens = StaticSensTable::build(design);
}

/// デバッグ情報を写す。
pub(crate) fn install_spans(
    d: &mut MirDesign,
    code: CodeRef,
    spans: Vec<(BlockId, u32, Span)>,
    body: &Body,
) {
    for (block, i, span) in spans {
        let index = if i == u32::MAX {
            body.blocks[block].insts.len() as u32
        } else {
            i
        };
        d.debug.spans.insert(InstLoc { code, block, index }, span);
    }
}

/// フレームが `u32` ワードを溢れたら `EL0403` (R-24。panic しない)。
pub(crate) fn check_frame(diags: &mut DiagSink, b: &BodyBuilder, span: Span) {
    if b.overflow {
        diags.emit(
            Diagnostic::error(
                "the automatic variables and temporaries of this body do not fit in a frame of \
                 2^32 words (plan §5.4)",
            )
            .with_code(crate::codes::EL0403)
            .with_label(Label::primary(span, "")),
        );
    }
}

fn install_proc(lw: Lw<'_, '_>, pid: ProcId, default: Terminator) {
    let Lw {
        d,
        classes,
        b,
        diags,
        ..
    } = lw;
    check_frame(diags, &b, d.procs[pid].span);
    let (body, spans) = b.finish(default, classes);
    install_spans(d, CodeRef::Proc(pid), spans, &body);
    d.procs[pid].body = body;
}

/// 関数の本体を置き換える。
fn install_func(lw: Lw<'_, '_>, fid: FuncId, default: Terminator) {
    let Lw {
        d,
        classes,
        b,
        diags,
        ..
    } = lw;
    check_frame(diags, &b, d.funcs[fid].span);
    let (body, spans) = b.finish(default, classes);
    install_spans(d, CodeRef::Func(fid), spans, &body);
    d.funcs[fid].body = body;
}

/// 後で作るプロセスの枠を確保する。
fn reserve_proc(lw: &mut Lw<'_, '_>, kind: ProcKind, scope: MirScopeId, span: Span) -> ProcId {
    let mut classes_tmp = FrameClasses::new();
    let body = BodyBuilder::new(IndexVec::new(), FrameBuilder::new(), lw.b.span)
        .finish(Terminator::Halt, &mut classes_tmp)
        .0;
    let pid = lw.d.procs.push(svsim_mir::Proc {
        kind,
        spec: lw.spec,
        scope,
        body,
        span,
    });
    lw.d.specs[lw.spec].procs.push(pid);
    pid
}

/// fork の子のプロセスの枠を確保する (本体は後で [`Job`] から作る)。
pub(crate) fn reserve_fork_child(lw: &mut Lw<'_, '_>, stmt: StmtId, scope: MirScopeId) -> ProcId {
    let span = lw.src.m.stmts[stmt].span;
    let pid = reserve_proc(lw, ProcKind::ForkChild { parent: lw.code }, scope, span);
    lw.jobs.push(Job {
        proc: pid,
        kind: JobKind::Fork(stmt),
        spec: lw.spec,
        up: lw.up.saturating_add(u8::from(lw.subr.is_some())),
        subr: lw.subr,
    });
    pid
}

/// 上書きの右辺の追従の本体の枠を確保する (本体は後で [`Job`] から作る)。右辺は automatic 変数を読まない
/// (sema の `SM0031`) ので、親のフレームは要らない。
pub(crate) fn reserve_follower(
    lw: &mut Lw<'_, '_>,
    site: OverrideSiteId,
    rhs: ExprId,
    ty: VType,
) -> ProcId {
    let (scope, span) = (lw.scope, lw.b.span);
    let pid = reserve_proc(lw, ProcKind::Override { site }, scope, span);
    lw.jobs.push(Job {
        proc: pid,
        kind: JobKind::Follow { site, rhs, ty },
        spec: lw.spec,
        up: 0,
        subr: None,
    });
    pid
}

/// `$strobe`/`$monitor` の合成関数の枠を確保する (本体は呼び出し側がすぐに作って [`install_func`])。
pub(crate) fn reserve_sysargs(lw: &mut Lw<'_, '_>, kind: FuncKind, span: Span) -> FuncId {
    let mut classes_tmp = FrameClasses::new();
    let stub = BodyBuilder::new(IndexVec::new(), FrameBuilder::new(), lw.b.span)
        .finish(Terminator::Return, &mut classes_tmp)
        .0;
    let fid = lw.d.funcs.push(svsim_mir::Func {
        kind,
        spec: lw.spec,
        scope: lw.scope,
        body: stub,
        lifetime: Lifetime::Static,
        params: Vec::new(),
        ret: None,
        span,
    });
    lw.d.specs[lw.spec].funcs.push(fid);
    fid
}

/// 文がそのまま名前付きブロックなら、そのスコープ。
pub(crate) fn stmt_scope(lw: &Lw<'_, '_>, s: StmtId, default: MirScopeId) -> MirScopeId {
    match &lw.src.m.stmts[s].kind {
        StmtKind::Block {
            scope: Some(sc), ..
        } => lw.src.map.scopes[sc.index()],
        _ => default,
    }
}

/// `Op` の結果の一時値を作る補助 (検証器の規則どおりの型で)。
pub(crate) fn emit_op(
    lw: &mut Lw<'_, '_>,
    op: svsim_mir::MirOp,
    args: &[Operand],
    ty: VType,
) -> Operand {
    let t = lw.b.temp(ty);
    let a = lw.b.small_args(args);
    lw.b.push(svsim_mir::Inst::Op {
        dst: svsim_mir::Place::Temp(t),
        op,
        args: a,
        ty,
    });
    Operand::Temp(t)
}
