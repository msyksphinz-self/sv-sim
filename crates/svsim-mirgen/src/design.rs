//! `MirDesign` の組み立て (インスタンス側。plan.md §5.1、§5.3、§5.5、§5.6、M1-T14b)。
//!
//! [`generate_instances`] が、エラボの結果 ([`ElabDesign`]) から次を作る:
//! - 特殊化 ([`SpecInfo`]) とその番号の表 ([`SpecMap`]: 局所番号、階層参照、スコープ、関数)。
//! - 実体の信号 ([`SignalInfo`]。アリーナの配置、VCD の宣言の情報、ポートコラプスの別名) と
//!   インスタンスごとの信号表 `inst_slots`/`inst_refs`。
//! - プロセスの本体の枠 ([`Proc`]) と実体 `proc_insts` (§6.5 規則 1 の順)、連続代入・ポート接続の
//!   感度リストと `static_sens`。
//! - 関数・タスクの枠 ([`Func`]。引数・戻り値の置き場所)。
//! - スコープ、ドライバ、時刻 0 の初期化。
//!
//! **本体 (式・文の CFG) は T14c が作る**。ここでは本体を検証器が通る最小の形 (ブロック 1 個で、
//! 終端は `Halt`/`WaitStatic`/`Return`) にしておき、何から作るかを [`Generated::proc_src`]・
//! [`Generated::func_src`] に残す。
//!
//! # T14c が守る約束
//! - **本体の置き換え**: `design.procs[p].body` と `design.funcs[f].body` を作った本体で置き換える。
//!   プロセスの種類・感度 (`ProcKind::ContAssign { sens }` 等)・スコープ・`proc_insts`・`static_sens` は
//!   変えない (連続代入・ポート接続の感度はここで読み出しの信号から決めてある)。
//! - **automatic のサブルーチンの引数・戻り値**: `Func.params[i].place` は `ParamPlace::Auto(AutoId(i))`、
//!   戻り値は `AutoId(n_args)`。本体の `autos` の先頭にこの順で置くこと (枠の本体に置いてある型と
//!   オフセットはそのまま使ってよい)。局所変数はその後ろに足す。
//! - **static のサブルーチン**: 引数・戻り値・局所変数は `SubrStatic` の信号 (規則 (2) の局所番号)。
//! - **信号の参照**: この特殊化の宣言は [`SpecMap::decl_slot`]、下向きの階層参照は [`SpecMap::sites`]
//!   ([`SiteRes::Slot`] の局所番号、呼び出しは [`SiteRes::Call`]、スコープ・信号の引数は
//!   [`SiteRes::Scope`]/[`SiteRes::Sig`])。位置の番号は `Specialization::site_index` で引く。
//! - **ポート接続の本体** ([`ProcSource::PortConn`]): 親の特殊化のコード。子のポートの信号は
//!   [`PortConnSource::child_slots`] の局所番号で指す。出力ポートは [`PortConnSource::out_conv`] の
//!   変換を順に施してから親の左辺値へ書く。
//! - **初期化子の関数** ([`FuncSource::InitExpr`]): 引数なしの `Function`。初期化子を評価して宣言の
//!   局所番号へ `Store` し `Return` する (runtime は初期化モードで実行し、変化事象を起こさない。R-26)。
//! - **`Store.driver`** は `None` にする (本体は特殊化ごとで、[`DriverInfo`] はインスタンスごとのため。
//!   ドライバの表は M2 の多重ドライバの解決で使い直す)。
//! - 新しいプロセス (fork の子) と関数 (`SysArgs`) は表の末尾に足し、`SpecInfo.procs`/`funcs` にも足す。
//!   fork の子は `proc_insts` に入れない。フレームの区分は [`Generated::frame_classes`] を使い続ける。
//! - **デバッグ情報と書式**: `design.debug` (命令 → ソースの位置) と `design.formats` (事前に解析した
//!   書式) は T14c が埋める (ここでは空のまま)。

use std::collections::{BTreeSet, HashSet};

use svsim_common::diag::{DiagCode, DiagSink, Diagnostic, Label};
use svsim_common::source::Span;
use svsim_common::{ArenaLayoutBuilder, Idx, IndexVec, Interner};
use svsim_elab::{ElabDesign, HierTarget, SiteKey, SiteKind, Specialization};
use svsim_mir::NetTable;
use svsim_mir::{
    AutoId, AutoInfo, Block, Body, ConstPool, DebugInfo, DriverId, DriverInfo, DriverKind,
    EdgeFilter, FrameBuilder, FrameClasses, Func, FuncId, FuncKind, InitAction, InstId, InstInfo,
    InstTarget, Lifetime, LocalSigId, MirDesign, MirScopeId, MirSpecId, ParamDir, ParamInfo,
    ParamPlace, Proc, ProcId, ProcInst, ProcInstId, ProcKind, ScopeInfo, ScopeKind, ScopeRef,
    SensId, SensItem, SensList, SigRef, SignalAlias, SignalId, SignalInfo, SignalKind, SlotEntry,
    SpecInfo, StaticSensTable, StoreKind, Terminator,
};
use svsim_sema::hir::{self, DeclId, ModuleDef, PortDir, StmtKind, SubrId, SubrKind};

use crate::codes;
use crate::init::{InitEval, fill_of, fold_init, intern_const};
use crate::layout::{LayoutFail, alloc_storage, signal_kind_of, var_decl_of};
use crate::ports::{PortAction, PortConnSource, decide, out_conversions, port_child_decls};
use crate::slots::{ReadLeaf, SiteRes, SlotOrigin, SpecMap, number_decls, walk_reads};

/// プロセスの本体の元 (T14c が本体を作るときに使う)。
#[derive(Clone, Debug, PartialEq)]
pub enum ProcSource {
    /// `initial`/`always` (`ModuleDef::procs[index]`)。
    Behavioral {
        /// `procs` の添字。
        index: u32,
    },
    /// 連続代入 (`ModuleDef::cont_assigns[index]`。§10.3)。
    ContAssign {
        /// `cont_assigns` の添字。
        index: u32,
    },
    /// ネット宣言の代入 `wire w = e;` (§10.3.1、R-26)。左辺は宣言全体、右辺は `Decl::init`。
    NetDeclAssign {
        /// 宣言。
        decl: DeclId,
    },
    /// コラプスしないポート接続 (§23.3.3、plan.md §5.6)。
    PortConn(Box<PortConnSource>),
}

/// 関数の本体の元。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FuncSource {
    /// 利用者の関数・タスク。
    Subr(SubrId),
    /// 定数に畳めない変数宣言の初期化子 (`InitAction::Run` で実行する引数なしの関数。§6.8、§5.5)。
    InitExpr {
        /// 初期化子を持つ宣言。
        decl: DeclId,
    },
}

/// [`generate_instances`] の結果。T14c が本体を埋めてから [`Generated::design`] を使う。
#[derive(Clone, Debug)]
pub struct Generated {
    /// MIR の設計 (本体は枠だけ)。
    pub design: MirDesign,
    /// 特殊化ごとの番号の表 (`MirSpecId` の添字。elab の `SpecId` と同じ番号)。
    pub maps: IndexVec<MirSpecId, SpecMap>,
    /// プロセスの本体の元 (`ProcId` の添字)。
    pub proc_src: IndexVec<ProcId, ProcSource>,
    /// 関数の本体の元 (`FuncId` の添字)。
    pub func_src: IndexVec<FuncId, FuncSource>,
    /// フレームの区分の表 (T14c も続けて使う。N-12)。
    pub frame_classes: FrameClasses,
}

/// elab の特殊化の番号 → MIR の特殊化の番号 (同じ番号)。
pub fn mir_spec(s: svsim_elab::SpecId) -> MirSpecId {
    MirSpecId::new(s.index())
}

/// 枠の本体 (ブロック 1 個、命令なし、終端 `term`)。T14c が置き換える。
pub fn stub_body(
    term: Terminator,
    autos: IndexVec<AutoId, AutoInfo>,
    frame: FrameBuilder,
    classes: &mut FrameClasses,
) -> Body {
    let mut blocks = IndexVec::new();
    let entry = blocks.push(Block {
        insts: Vec::new(),
        term,
    });
    Body {
        blocks,
        entry,
        temps: IndexVec::new(),
        autos,
        frame: frame.finish(classes),
        args: Vec::new(),
        sys_args: Vec::new(),
        strs: Vec::new(),
    }
}

/// 特殊化ごとの作業用の情報。
struct SpecWork {
    /// (子の定義, ポート) ごとの扱い。
    actions: Vec<Vec<PortAction>>,
    /// 連続代入・ポート接続のプロセス (ソースの順)。
    cont_procs: Vec<ProcId>,
    /// `initial`/`always` のプロセス (ソースの順)。
    behav_procs: Vec<ProcId>,
    /// 初期化子 (宣言順): (宣言, 定数 or 関数)。
    inits: Vec<(DeclId, InitKind)>,
    /// `cont_assigns[i]` のプロセス。
    ca_proc: Vec<ProcId>,
    /// `procs[i]` のプロセス。
    behav_proc: Vec<ProcId>,
    /// ネット宣言の代入のプロセス (`DeclId` の添字)。
    nda_proc: Vec<Option<ProcId>>,
    /// ポート接続のプロセス (`[def][port]`)。
    pc_proc: Vec<Vec<Option<ProcId>>>,
    /// この特殊化の最初の `ProcId` (`cont_procs` の後に `behav_procs` が続く連続した番号)。
    proc_base: u32,
    /// コラプスした子のポート (`[def]` ごとに (子の宣言, 親の宣言) を子の宣言の順に並べたもの)。
    collapse_map: Vec<Vec<(DeclId, DeclId)>>,
}

impl SpecWork {
    /// 子のインスタンスの定義 `def` のポート `port` の扱い (`port_conns` は子のポートの順に 1 個ずつ)。
    fn action(&self, def: u32, port: u32) -> Option<PortAction> {
        self.actions.get(def as usize)?.get(port as usize).copied()
    }

    /// 子の定義 `def` で子の宣言 `child` をコラプスした親の宣言。
    fn collapsed_parent(&self, def: u32, child: DeclId) -> Option<DeclId> {
        let v = self.collapse_map.get(def as usize)?;
        v.binary_search_by_key(&child, |x| x.0).ok().map(|i| v[i].1)
    }
}

#[derive(Clone, Copy, Debug)]
enum InitKind {
    Const(svsim_mir::ConstRef),
    Run(FuncId),
}

fn err(diags: &mut DiagSink, code: DiagCode, span: Span, msg: impl Into<String>) {
    diags.emit(
        Diagnostic::error(msg)
            .with_code(code)
            .with_label(Label::primary(span, "")),
    );
}

/// MIR のスコープの種類。
fn scope_kind(m: &ModuleDef, k: hir::ScopeKind) -> ScopeKind {
    match k {
        hir::ScopeKind::Module => ScopeKind::Module,
        hir::ScopeKind::Block { .. } => ScopeKind::Block,
        hir::ScopeKind::Subr(s) => match m.subrs[s].kind {
            SubrKind::Function => ScopeKind::Function,
            SubrKind::Task => ScopeKind::Task,
        },
    }
}

fn param_dir(d: PortDir) -> ParamDir {
    match d {
        PortDir::Input => ParamDir::Input,
        PortDir::Output => ParamDir::Output,
        PortDir::Inout => ParamDir::Inout,
    }
}

/// 読み出しの葉 → この特殊化の局所番号。
fn leaf_slot(map: &SpecMap, sp: &Specialization, leaf: ReadLeaf) -> Option<LocalSigId> {
    match leaf {
        ReadLeaf::Decl(d) => map.decl_slot(d),
        ReadLeaf::Hier(e) => {
            let k = *sp.site_index.get(&SiteKey::Expr(e))?;
            match map.sites.get(k as usize)? {
                SiteRes::Slot(s) => Some(*s),
                _ => None,
            }
        }
    }
}

/// エラボの結果から MIR の設計 (インスタンス側) を作る (plan.md §5.1、M1-T14b)。
///
/// 配置の溢れ (`EL0401`/`EL0402`) があれば診断して `None`。インスタンスの木の深さに比例して Rust の
/// スタックを使う処理は無い (インスタンスは前順の番号の順に 1 回ずつたどる)。
pub fn generate_instances(
    elab: &ElabDesign,
    interner: &mut Interner,
    diags: &mut DiagSink,
) -> Option<Generated> {
    let hir = &*elab.hir;
    if !m2a_not_wired_guard(elab, diags) {
        return None;
    }
    let n_specs = elab.specs.len();
    let mut scopes: IndexVec<MirScopeId, ScopeInfo> = IndexVec::new();
    let mut maps: IndexVec<MirSpecId, SpecMap> = IndexVec::with_capacity(n_specs);
    // 非値の位置の解決先のインスタンスの相対 (位置ごと)。
    let mut site_targets: Vec<Vec<InstTarget>> = Vec::with_capacity(n_specs);

    // ---- 1. 特殊化ごと: スコープ、規則 (1)〜(3)、インスタンスの参照 ----
    for (sid, sp) in elab.specs.iter_enumerated() {
        let m = &hir.modules[sp.module];
        let msid = mir_spec(sid);
        let base = scopes.len();
        let mut smap = Vec::with_capacity(m.scopes.len());
        for (_, sc) in m.scopes.iter_enumerated() {
            let id = scopes.push(ScopeInfo {
                spec: msid,
                parent: sc.parent.map(|p| MirScopeId::new(base + p.index())),
                name: sc.name.filter(|_| sc.parent.is_some()),
                kind: scope_kind(m, sc.kind),
            });
            smap.push(id);
        }
        let (decl_slots, slots, decl_subr) = number_decls(m);
        let n_decl_slots = slots.len() as u32;
        let mut map = SpecMap {
            elab_spec: sid,
            module: sp.module,
            decl_slots,
            slots,
            n_decl_slots,
            decl_subr,
            sites: vec![SiteRes::Unresolved; sp.hier_sites.len()],
            ref_sites: Vec::new(),
            scopes: smap,
            subr_funcs: Vec::new(),
        };
        let first = sp.insts.first().copied();
        let mut targets = vec![InstTarget::Same; sp.hier_sites.len()];
        for (k, site) in sp.hier_sites.iter().enumerate() {
            match site.kind {
                SiteKind::Value | SiteKind::Memory => {
                    map.sites[k] = SiteRes::Slot(map.push_slot(SlotOrigin::Hier(k as u32)));
                }
                SiteKind::Call | SiteKind::TaskCall | SiteKind::ScopeArg { .. } => {
                    let self_ref = first.is_some_and(|i| {
                        let t = target_inst(elab.insts[i].hier_refs[k]);
                        t == Some(i)
                    });
                    if !self_ref {
                        let r = svsim_mir::InstRefId::new(map.ref_sites.len());
                        map.ref_sites.push(k as u32);
                        targets[k] = InstTarget::Hier(r);
                    }
                }
            }
        }
        maps.push(map);
        site_targets.push(targets);
    }

    // ---- 2. ポートの接続: コラプスの判定と規則 (4) ----
    let mut work: Vec<SpecWork> = Vec::with_capacity(n_specs);
    let mut unsupported = false;
    let mut port_srcs: Vec<Vec<PortConnSource>> = Vec::with_capacity(n_specs);
    for (sid, sp) in elab.specs.iter_enumerated() {
        let m = &hir.modules[sp.module];
        let mut actions = Vec::with_capacity(sp.children.len());
        let mut collapse_map = Vec::with_capacity(sp.children.len());
        let mut srcs = Vec::new();
        for (def, ch) in sp.children.iter().enumerate() {
            let csp = &elab.specs[ch.spec];
            let cm = &hir.modules[csp.module];
            let mut taken: HashSet<DeclId> = HashSet::new();
            let mut cmap: Vec<(DeclId, DeclId)> = Vec::new();
            let mut acts = Vec::with_capacity(ch.port_conns.len());
            for (i, conn) in ch.port_conns.iter().enumerate() {
                debug_assert_eq!(conn.port as usize, i, "port_conns is in port order");
                let Some(port) = csp.ports.get(conn.port as usize) else {
                    acts.push(PortAction::Skip);
                    continue;
                };
                let a = decide(m, &sp.typed, conn, cm, csp, port, &taken);
                match a {
                    PortAction::Collapse {
                        child_decl,
                        parent_decl,
                    } => {
                        taken.insert(child_decl);
                        cmap.push((child_decl, parent_decl));
                    }
                    PortAction::Unconnected
                        if port.dir == PortDir::Input && cm.unconnected_drive.is_some() =>
                    {
                        // §22.9: `unconnected_drive pull0/pull1` の下の未接続の入力は引き上げ・引き下げ
                        // (強さ pull のドライバ) になる。強さは M2。
                        err(
                            diags,
                            codes::UN0401,
                            conn.span,
                            format!(
                                "an unconnected input port of `{}` under `unconnected_drive` is \
                                 not supported yet (planned for M2, §22.9)",
                                interner.resolve(cm.name)
                            ),
                        );
                        unsupported = true;
                    }
                    PortAction::Conn => {
                        let Some(pe) = conn.expr else { unreachable!() };
                        let decls = port_child_decls(cm, port);
                        let map = &mut maps[mir_spec(sid)];
                        let child_slots = decls
                            .iter()
                            .map(|&d| {
                                (
                                    d,
                                    map.push_slot(SlotOrigin::Port {
                                        def: def as u32,
                                        port: conn.port,
                                        decl: d,
                                    }),
                                )
                            })
                            .collect();
                        let out_conv = if conn.dir == PortDir::Output {
                            sp.typed
                                .root(pe)
                                .map(|r| out_conversions(port.ty, sp.typed.texpr(r).ty))
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        srcs.push(PortConnSource {
                            def: def as u32,
                            port: conn.port,
                            dir: conn.dir,
                            parent_expr: pe,
                            child_spec: ch.spec,
                            child_expr: port.expr,
                            child_slots,
                            port_ty: port.ty,
                            out_conv,
                        });
                    }
                    _ => {}
                }
                acts.push(a);
            }
            actions.push(acts);
            cmap.sort_unstable_by_key(|x| x.0);
            collapse_map.push(cmap);
        }
        work.push(SpecWork {
            pc_proc: actions.iter().map(|a| vec![None; a.len()]).collect(),
            actions,
            cont_procs: Vec::new(),
            behav_procs: Vec::new(),
            inits: Vec::new(),
            ca_proc: Vec::new(),
            behav_proc: Vec::new(),
            nda_proc: vec![None; m.decls.len()],
            proc_base: 0,
            collapse_map,
        });
        port_srcs.push(srcs);
    }

    // ---- 3. 関数・タスクの枠と初期化子 ----
    let mut consts = ConstPool::new();
    let mut classes = FrameClasses::new();
    let mut funcs: IndexVec<FuncId, Func> = IndexVec::new();
    let mut func_src: IndexVec<FuncId, FuncSource> = IndexVec::new();
    let mut spec_funcs: Vec<Vec<FuncId>> = vec![Vec::new(); n_specs];
    for (sid, sp) in elab.specs.iter_enumerated() {
        let m = &hir.modules[sp.module];
        let msid = mir_spec(sid);
        let map = &mut maps[msid];
        for (s, sd) in m.subrs.iter_enumerated() {
            let sig = &sp.typed.subr_sigs[s];
            let automatic = sd.lifetime == hir::Lifetime::Automatic;
            let mut fb = FrameBuilder::new();
            let mut autos: IndexVec<AutoId, AutoInfo> = IndexVec::new();
            let mut frame_overflow = false;
            let mut place = |decl: Option<DeclId>, ty: svsim_mir::VType| -> ParamPlace {
                if automatic {
                    // 引数の合計が u32 ワードを溢れうる (幅の大きな引数が多数)。診断は下で出す。
                    let off = fb.alloc(ty.storage_words()).unwrap_or_else(|_| {
                        frame_overflow = true;
                        0
                    });
                    ParamPlace::Auto(autos.push(AutoInfo {
                        name: decl.map(|d| m.decls[d].name),
                        ty,
                        off,
                        array: None,
                    }))
                } else {
                    // static のサブルーチンの引数・戻り値は static な変数で、規則 (2) の番号を持つ。
                    ParamPlace::Static(
                        decl.and_then(|d| map.decl_slot(d))
                            .expect("an argument of a static subroutine has a local slot"),
                    )
                }
            };
            let params: Vec<ParamInfo> = sig
                .args
                .iter()
                .enumerate()
                .map(|(i, (dir, ty))| {
                    let d = sd.args.get(i).copied();
                    ParamInfo {
                        name: d.map_or(sd.name, |d| m.decls[d].name),
                        dir: param_dir(*dir),
                        ty: *ty,
                        place: place(d, *ty),
                    }
                })
                .collect();
            let ret = sig.ret.map(|t| (t, place(sd.ret, t)));
            if frame_overflow {
                err(
                    diags,
                    codes::EL0403,
                    sd.span,
                    format!(
                        "the arguments of `{}` do not fit in a frame of 2^32 words (plan §5.4)",
                        interner.resolve(sd.name)
                    ),
                );
                unsupported = true;
            }
            let body = stub_body(Terminator::Return, autos, fb, &mut classes);
            let fid = funcs.push(Func {
                kind: match sd.kind {
                    SubrKind::Function => FuncKind::Function,
                    SubrKind::Task => FuncKind::Task,
                },
                spec: msid,
                scope: map.scopes[sd.scope.index()],
                body,
                lifetime: if automatic {
                    Lifetime::Automatic
                } else {
                    Lifetime::Static
                },
                params,
                ret,
                span: sd.span,
            });
            func_src.push(FuncSource::Subr(s));
            map.subr_funcs.push(fid);
            spec_funcs[sid.index()].push(fid);
        }
        // 初期化子 (変数だけ。ネット宣言の代入は連続代入)。単純な形は直接、それ以外は定数評価で畳む。
        let interner_ro: &Interner = interner;
        let mut evcx: Option<InitEval<'_>> = None;
        for (d, x) in m.decls.iter_enumerated() {
            let Some(init) = x.init else { continue };
            if !matches!(x.kind, hir::DeclKind::Var) {
                continue;
            }
            let Some(_slot) = map.decl_slot(d) else {
                continue; // automatic: 呼び出しごとに T14c が初期化する
            };
            let Some(root) = sp.typed.root(init) else {
                continue;
            };
            let ty = sp.typed.decl_type(d).vtype;
            let v = fold_init(&sp.typed, root).or_else(|| {
                evcx.get_or_insert_with(|| InitEval::new(m, interner_ro, &sp.typed))
                    .eval(root)
            });
            let k = match v.and_then(|v| intern_const(&mut consts, ty, &v)) {
                Some(c) => InitKind::Const(c),
                None => {
                    let body = stub_body(
                        Terminator::Return,
                        IndexVec::new(),
                        FrameBuilder::new(),
                        &mut classes,
                    );
                    let fid = funcs.push(Func {
                        kind: FuncKind::Function,
                        spec: msid,
                        scope: map.scopes[x.scope.index()],
                        body,
                        lifetime: Lifetime::Static,
                        params: Vec::new(),
                        ret: None,
                        span: x.span,
                    });
                    func_src.push(FuncSource::InitExpr { decl: d });
                    spec_funcs[sid.index()].push(fid);
                    InitKind::Run(fid)
                }
            };
            work[sid.index()].inits.push((d, k));
        }
    }

    // ---- 4. 非値の階層参照の解決 (全特殊化の関数・スコープ・局所番号がそろってから) ----
    for (sid, sp) in elab.specs.iter_enumerated() {
        let Some(&first) = sp.insts.first() else {
            continue;
        };
        let msid = mir_spec(sid);
        for (k, site) in sp.hier_sites.iter().enumerate() {
            if matches!(site.kind, SiteKind::Value | SiteKind::Memory) {
                continue;
            }
            let it = site_targets[sid.index()][k];
            let res = match elab.insts[first].hier_refs[k] {
                HierTarget::Subr { inst, subr } => {
                    let ts = mir_spec(elab.insts[inst].spec);
                    SiteRes::Call {
                        target: it,
                        func: maps[ts].subr_func(subr),
                    }
                }
                HierTarget::Scope { inst, scope } => {
                    let ts = mir_spec(elab.insts[inst].spec);
                    let sc = maps[ts].scopes[scope.map_or(0, |s| s.index())];
                    SiteRes::Scope(ScopeRef {
                        inst: it,
                        scope: sc,
                    })
                }
                HierTarget::Signal { inst, decl } => {
                    let ts = mir_spec(elab.insts[inst].spec);
                    match maps[ts].decl_slot(decl) {
                        Some(slot) => SiteRes::Sig(SigRef { inst: it, slot }),
                        None => SiteRes::Unresolved,
                    }
                }
                HierTarget::Error => SiteRes::Unresolved,
            };
            maps[msid].sites[k] = res;
        }
    }

    // ---- 5. プロセスの枠と感度 ----
    let mut procs: IndexVec<ProcId, Proc> = IndexVec::new();
    let mut proc_src: IndexVec<ProcId, ProcSource> = IndexVec::new();
    let mut sens: IndexVec<SensId, SensList> = IndexVec::new();
    for (sid, sp) in elab.specs.iter_enumerated() {
        let m = &hir.modules[sp.module];
        let msid = mir_spec(sid);
        let map = &maps[msid];
        let root_scope = map.root_scope();
        // 連続代入・ネット宣言の代入・ポート接続 (ソースの位置の順。§6.5 規則 1 (a))。
        let mut cont: Vec<(Span, ProcSource)> = Vec::new();
        for (d, x) in m.decls.iter_enumerated() {
            if x.init.is_some() && matches!(x.kind, hir::DeclKind::Net(_)) {
                cont.push((x.span, ProcSource::NetDeclAssign { decl: d }));
            }
        }
        for (i, ca) in m.cont_assigns.iter().enumerate() {
            cont.push((ca.span, ProcSource::ContAssign { index: i as u32 }));
        }
        for pcs in std::mem::take(&mut port_srcs[sid.index()]) {
            let span = sp.children[pcs.def as usize]
                .port_conns
                .get(pcs.port as usize)
                .map_or(m.span, |c| c.span);
            cont.push((span, ProcSource::PortConn(Box::new(pcs))));
        }
        cont.sort_by_key(|(s, _)| *s);
        let w = &mut work[sid.index()];
        w.ca_proc = vec![ProcId::new(0); m.cont_assigns.len()];
        w.proc_base = procs.len() as u32;
        for (span, src) in cont {
            let mut reads: Vec<LocalSigId> = Vec::new();
            let mut add = |leaf: ReadLeaf| {
                if let Some(s) = leaf_slot(map, sp, leaf) {
                    reads.push(s);
                }
            };
            let typed = &sp.typed;
            let is_port = matches!(src, ProcSource::PortConn(_));
            match &src {
                ProcSource::NetDeclAssign { decl } => {
                    if let Some(r) = m.decls[*decl].init.and_then(|e| typed.root(e)) {
                        walk_reads(typed, r, false, &mut add);
                    }
                }
                ProcSource::ContAssign { index } => {
                    let ca = &m.cont_assigns[*index as usize];
                    if let Some(r) = typed.root(ca.lhs) {
                        walk_reads(typed, r, true, &mut add);
                    }
                    if let Some(r) = typed.root(ca.rhs) {
                        walk_reads(typed, r, false, &mut add);
                    }
                }
                ProcSource::PortConn(pc) => {
                    let lv = pc.dir == PortDir::Output;
                    if let Some(r) = typed.root(pc.parent_expr) {
                        walk_reads(typed, r, lv, &mut add);
                    }
                    if lv {
                        reads.extend(pc.child_slots.iter().map(|(_, s)| *s));
                    }
                }
                ProcSource::Behavioral { .. } => {}
            }
            reads.sort_unstable();
            reads.dedup();
            let sid_l = sens.push(SensList {
                items: reads
                    .into_iter()
                    .map(|slot| SensItem {
                        slot,
                        edge: EdgeFilter::Any,
                    })
                    .collect(),
            });
            let kind = if is_port {
                ProcKind::PortConn { sens: sid_l }
            } else {
                ProcKind::ContAssign { sens: sid_l }
            };
            let body = stub_body(
                Terminator::WaitStatic,
                IndexVec::new(),
                FrameBuilder::new(),
                &mut classes,
            );
            let p = procs.push(Proc {
                kind,
                spec: msid,
                scope: root_scope,
                body,
                span,
            });
            match &src {
                ProcSource::NetDeclAssign { decl } => w.nda_proc[decl.index()] = Some(p),
                ProcSource::ContAssign { index } => w.ca_proc[*index as usize] = p,
                ProcSource::PortConn(pc) => {
                    w.pc_proc[pc.def as usize][pc.port as usize] = Some(p);
                }
                ProcSource::Behavioral { .. } => {}
            }
            proc_src.push(src);
            w.cont_procs.push(p);
        }
        // initial / always (ソースの順。§6.5 規則 1 (b))。
        for (i, pd) in m.procs.iter().enumerate() {
            // 本体がそのまま名前付きブロックなら、`%m` はそのブロック。
            let scope = match &m.stmts[pd.body].kind {
                StmtKind::Block { scope: Some(s), .. } => map.scopes[s.index()],
                _ => root_scope,
            };
            let body = stub_body(
                Terminator::Halt,
                IndexVec::new(),
                FrameBuilder::new(),
                &mut classes,
            );
            let p = procs.push(Proc {
                kind: match pd.kind {
                    hir::ProcKind::Initial => ProcKind::Initial,
                    hir::ProcKind::Always => ProcKind::Always,
                },
                spec: msid,
                scope,
                body,
                span: pd.span,
            });
            proc_src.push(ProcSource::Behavioral { index: i as u32 });
            w.behav_proc.push(p);
            w.behav_procs.push(p);
        }
    }

    if unsupported {
        return None;
    }

    // ---- 6. 信号と inst_slots/inst_refs (前順) ----
    let n_insts = elab.insts.len();
    let total_slots: u64 = elab
        .insts
        .iter()
        .map(|i| u64::from(maps[mir_spec(i.spec)].n_slots()))
        .sum();
    let total_refs: u64 = elab
        .insts
        .iter()
        .map(|i| u64::from(maps[mir_spec(i.spec)].n_refs()))
        .sum();
    if total_slots > u64::from(u32::MAX) || total_refs > u64::from(u32::MAX) {
        let span = elab
            .tops
            .first()
            .map_or_else(|| elab.insts[InstId::new(0)].span, |t| elab.insts[*t].span);
        err(
            diags,
            codes::EL0402,
            span,
            format!(
                "the design needs {total_slots} signal table entries and {total_refs} instance \
                 references, more than 2^32 (plan §5.1)"
            ),
        );
        return None;
    }
    let mut builder = ArenaLayoutBuilder::new();
    let mut signals: IndexVec<SignalId, SignalInfo> = IndexVec::new();
    let mut has_driver: Vec<bool> = Vec::new();
    let mut inst_slots: Vec<SlotEntry> = Vec::with_capacity(total_slots as usize);
    let mut inst_refs: Vec<InstId> = Vec::with_capacity(total_refs as usize);
    let mut insts: IndexVec<InstId, InstInfo> = IndexVec::with_capacity(n_insts);
    let mut failed = false;
    let placeholder = SlotEntry {
        sig: SignalId::new(0),
        off: svsim_common::WordOffset(0),
    };
    for (iid, inst) in elab.insts.iter_enumerated() {
        let msid = mir_spec(inst.spec);
        let map = &maps[msid];
        let sp = &elab.specs[inst.spec];
        let m = &hir.modules[sp.module];
        let start = inst_slots.len() as u32;
        // 親の側でコラプスした子のポート: 子の宣言 → 親の宣言 (親の特殊化の表を二分探索)。
        let parent_work = inst
            .parent
            .zip(inst.def)
            .map(|(p, def)| (&work[elab.insts[p].spec.index()], def));
        for k in 0..map.n_decl_slots {
            let SlotOrigin::Decl(d) = map.slots[k as usize] else {
                unreachable!()
            };
            let decl = &m.decls[d];
            // コラプスした接続そのもの (elab は PortIn/PortOut として記録する) はドライバに数えない
            // (統合した信号の初期値の判定。M1-T14b-fix M-1)。
            let drv = elab
                .drivers
                .of(iid, d)
                .iter()
                .any(|x| !is_collapsed_conn(elab, &work, x));
            let col = parent_work.and_then(|(w, def)| w.collapsed_parent(def, d));
            if let (Some(pd), Some(parent)) = (col, inst.parent) {
                let pmap = &maps[mir_spec(elab.insts[parent].spec)];
                let pslot = pmap
                    .decl_slot(pd)
                    .expect("collapsed parent decl has a slot");
                let e = inst_slots[(insts[parent].slots.start + pslot.as_u32()) as usize];
                let dt = sp.typed.decl_type(d);
                signals[e.sig].aliases.push(SignalAlias {
                    inst: iid,
                    name: decl.name,
                    decl: var_decl_of(decl, dt),
                });
                has_driver[e.sig.index()] |= drv;
                // 構成員に変数 (`output reg`) があれば変数 (初期値 X。M1-T14b-fix 6)。
                if signal_kind_of(decl, false) == Some(SignalKind::Var) {
                    signals[e.sig].kind = SignalKind::Var;
                }
                inst_slots.push(e);
                continue;
            }
            let dt = sp.typed.decl_type(d);
            let in_subr = map.decl_subr[d.index()].is_some();
            let kind = signal_kind_of(decl, in_subr).unwrap_or(SignalKind::Var);
            let storage = match alloc_storage(&mut builder, dt) {
                Ok(s) => s,
                Err(LayoutFail::Signal(e)) => {
                    err(
                        diags,
                        codes::EL0401,
                        decl.span,
                        format!(
                            "`{}` in `{}` is too large: {e} (plan §5.3)",
                            interner.resolve(decl.name),
                            inst.hier_name
                        ),
                    );
                    failed = true;
                    inst_slots.push(placeholder);
                    continue;
                }
                Err(LayoutFail::Arena) => {
                    err(
                        diags,
                        codes::EL0402,
                        decl.span,
                        format!(
                            "the signals of the design do not fit in the 2^32-word arena \
                             (at `{}.{}`, plan §5.3)",
                            inst.hier_name,
                            interner.resolve(decl.name)
                        ),
                    );
                    return None;
                }
            };
            let off = storage.off;
            let sig = signals.push(SignalInfo {
                name: decl.name,
                inst: iid,
                scope: map.scopes[decl.scope.index()],
                kind,
                ty: dt.vtype,
                storage,
                span: decl.span,
                aliases: Vec::new(),
                drivers: Vec::new(),
                decl: var_decl_of(decl, dt),
                // M2-T3a: 単位・上書きの対象は M2-T14a/T14b が設定する。
                store: StoreKind::Plain,
                net: None,
            });
            has_driver.push(drv);
            inst_slots.push(SlotEntry { sig, off });
        }
        // 規則 (3)・(4) は全インスタンスの宣言の後で埋める。
        for _ in map.n_decl_slots..map.n_slots() {
            inst_slots.push(placeholder);
        }
        let rstart = inst_refs.len() as u32;
        inst_refs.extend(std::iter::repeat_n(iid, map.n_refs() as usize));
        insts.push(InstInfo {
            spec: msid,
            parent: inst.parent,
            hier_name: interner.intern(&inst.hier_name),
            slots: start..inst_slots.len() as u32,
            refs: rstart..inst_refs.len() as u32,
        });
    }
    if failed {
        return None;
    }
    // 規則 (3)・(4) と inst_refs。
    for (iid, inst) in elab.insts.iter_enumerated() {
        let map = &maps[mir_spec(inst.spec)];
        let start = insts[iid].slots.start;
        for k in map.n_decl_slots..map.n_slots() {
            let e = match map.slots[k as usize] {
                SlotOrigin::Hier(site) => match inst.hier_refs[site as usize] {
                    HierTarget::Signal { inst: t, decl } => {
                        let tmap = &maps[mir_spec(elab.insts[t].spec)];
                        tmap.decl_slot(decl)
                            .map(|s| inst_slots[(insts[t].slots.start + s.as_u32()) as usize])
                    }
                    _ => None,
                },
                SlotOrigin::Port { def, decl, .. } => {
                    let c = inst.children[def as usize];
                    let cmap = &maps[mir_spec(elab.insts[c].spec)];
                    cmap.decl_slot(decl)
                        .map(|s| inst_slots[(insts[c].slots.start + s.as_u32()) as usize])
                }
                SlotOrigin::Decl(_) => unreachable!(),
            };
            // 解決できない位置は elab が診断済み (エラボが成功した設計には無い)。
            inst_slots[(start + k) as usize] = e.unwrap_or(placeholder);
        }
        let rstart = insts[iid].refs.start;
        for (r, &site) in map.ref_sites.iter().enumerate() {
            if let Some(t) = target_inst(inst.hier_refs[site as usize]) {
                inst_refs[rstart as usize + r] = t;
            }
        }
    }

    // ---- 7. proc_insts (§6.5 規則 1) と static_sens ----
    let mut proc_insts: IndexVec<ProcInstId, ProcInst> = IndexVec::new();
    let mut base_cont = vec![0u32; n_insts];
    let mut base_behav = vec![0u32; n_insts];
    for (iid, inst) in elab.insts.iter_enumerated() {
        base_cont[iid.index()] = proc_insts.len() as u32;
        for &p in &work[inst.spec.index()].cont_procs {
            proc_insts.push(ProcInst { proc: p, inst: iid });
        }
    }
    for (iid, inst) in elab.insts.iter_enumerated() {
        base_behav[iid.index()] = proc_insts.len() as u32;
        for &p in &work[inst.spec.index()].behav_procs {
            proc_insts.push(ProcInst { proc: p, inst: iid });
        }
    }
    // 特殊化のプロセスは `proc_base` から連続 (連続代入・ポート接続の後に initial/always) なので、
    // (インスタンス, 本体) → 実体は表引きで求まる。
    let proc_inst_of = |iid: InstId, p: ProcId| -> Option<ProcInstId> {
        let w = &work[elab.insts[iid].spec.index()];
        let k = p.as_u32().checked_sub(w.proc_base)? as usize;
        let nc = w.cont_procs.len();
        if k < nc {
            Some(ProcInstId::new(base_cont[iid.index()] as usize + k))
        } else if k - nc < w.behav_procs.len() {
            Some(ProcInstId::new(base_behav[iid.index()] as usize + k - nc))
        } else {
            None
        }
    };
    // 静的な感度: (信号, 実体) の組を 1 本の列に集めて並べ替え、CSR にする。
    let mut pairs: Vec<(SignalId, ProcInstId)> = Vec::new();
    for (pi, x) in proc_insts.iter_enumerated() {
        let (ProcKind::ContAssign { sens: s } | ProcKind::PortConn { sens: s }) =
            procs[x.proc].kind
        else {
            continue;
        };
        let start = insts[x.inst].slots.start;
        for it in &sens[s].items {
            let e = inst_slots[(start + it.slot.as_u32()) as usize];
            pairs.push((e.sig, pi));
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    let mut ss_starts = Vec::with_capacity(signals.len() + 1);
    let mut ss_procs = Vec::with_capacity(pairs.len());
    let mut it = pairs.into_iter().peekable();
    ss_starts.push(0u32);
    for (sg, _) in signals.iter_enumerated() {
        while let Some(&(s2, pi)) = it.peek() {
            if s2 != sg {
                break;
            }
            ss_procs.push(pi);
            it.next();
        }
        ss_starts.push(ss_procs.len() as u32);
    }
    let static_sens = StaticSensTable {
        starts: ss_starts,
        procs: ss_procs,
    };

    // ---- 8. ドライバ (plan.md §5.6) ----
    let mut drivers: IndexVec<DriverId, DriverInfo> = IndexVec::new();
    let mut seen: BTreeSet<(SignalId, u8, Option<ProcInstId>)> = BTreeSet::new();
    for d in &elab.drivers.drivers {
        let map = &maps[mir_spec(elab.insts[d.inst].spec)];
        let Some(slot) = map.decl_slot(d.decl) else {
            continue;
        };
        let target = inst_slots[(insts[d.inst].slots.start + slot.as_u32()) as usize].sig;
        let ww = &work[elab.insts[d.writer].spec.index()];
        let (kind, proc) = match d.kind {
            svsim_elab::DriverKind::ContAssign(i) => {
                (DriverKind::ContAssign, ww.ca_proc.get(i as usize).copied())
            }
            svsim_elab::DriverKind::NetDeclAssign => (
                DriverKind::ContAssign,
                ww.nda_proc.get(d.decl.index()).copied().flatten(),
            ),
            svsim_elab::DriverKind::PortIn { child, port }
            | svsim_elab::DriverKind::PortOut { child, port } => {
                let Some(def) = elab.insts[child].def else {
                    continue;
                };
                match ww
                    .pc_proc
                    .get(def as usize)
                    .and_then(|v| v.get(port as usize))
                    .copied()
                    .flatten()
                {
                    Some(p) => (DriverKind::PortConn, Some(p)),
                    None => continue, // コラプスした (ドライバは相手側のもの) か未接続
                }
            }
            svsim_elab::DriverKind::Proc(i) => {
                (DriverKind::Proc, ww.behav_proc.get(i as usize).copied())
            }
            svsim_elab::DriverKind::Subr(_) => (DriverKind::Proc, None),
            // M2-T8: ガード (UN0499) と UN0401 が先に止めるので、ここには来ない。M2-T14a/T14b で配線する。
            svsim_elab::DriverKind::Gate { .. }
            | svsim_elab::DriverKind::Pull { .. }
            | svsim_elab::DriverKind::Switch { .. }
            | svsim_elab::DriverKind::Unconnected { .. } => continue,
        };
        let pi = proc.and_then(|p| proc_inst_of(d.writer, p));
        let key = (target, kind as u8, pi);
        if !seen.insert(key) {
            continue;
        }
        let id = drivers.push(DriverInfo {
            target,
            kind,
            proc: pi,
            span: d.span,
        });
        signals[target].drivers.push(id);
    }

    // ---- 9. 初期化 (§5.5) ----
    let mut init: Vec<InitAction> = Vec::new();
    for (sid, s) in signals.iter_enumerated() {
        if let Some(value) = fill_of(s.kind, s.ty, has_driver[sid.index()]) {
            init.push(InitAction::Fill { sig: sid, value });
        }
    }
    for (iid, inst) in elab.insts.iter_enumerated() {
        let map = &maps[mir_spec(inst.spec)];
        for &(d, k) in &work[inst.spec.index()].inits {
            match k {
                InitKind::Const(c) => {
                    let Some(slot) = map.decl_slot(d) else {
                        continue;
                    };
                    let sig = inst_slots[(insts[iid].slots.start + slot.as_u32()) as usize].sig;
                    init.push(InitAction::Const {
                        sig,
                        elem: None,
                        value: c,
                    });
                }
                InitKind::Run(func) => init.push(InitAction::Run { func, inst: iid }),
            }
        }
    }

    // ---- 10. 特殊化の情報 ----
    let mut specs: IndexVec<MirSpecId, SpecInfo> = IndexVec::with_capacity(n_specs);
    for (sid, sp) in elab.specs.iter_enumerated() {
        let map = &maps[mir_spec(sid)];
        let w = &work[sid.index()];
        let mut ps = w.cont_procs.clone();
        ps.extend_from_slice(&w.behav_procs);
        specs.push(SpecInfo {
            name: hir.modules[sp.module].name,
            n_slots: map.n_slots(),
            n_refs: map.n_refs(),
            procs: ps,
            funcs: spec_funcs[sid.index()].clone(),
            timescale: sp.timescale,
            root_scope: map.root_scope(),
            // M2-T3a: 上書きの位置は M2-T14b が作る。
            overrides: IndexVec::new(),
        });
    }

    let design = MirDesign {
        layout: builder.finish(),
        signals,
        specs,
        insts,
        inst_slots,
        inst_refs,
        procs,
        proc_insts,
        funcs,
        sens,
        static_sens,
        consts,
        formats: IndexVec::new(),
        scopes,
        drivers,
        init,
        time_precision: elab.time_precision,
        debug: DebugInfo::default(),
        // M2-T3a: ネットの表は M2-T14a/T14b が作る。
        nets: NetTable::default(),
    };
    Some(Generated {
        design,
        maps,
        proc_src,
        func_src,
        frame_classes: classes,
    })
}

/// ドライバ `x` がコラプスした接続そのもの (`whole_port` の PortIn/PortOut で、その (子, ポート) を
/// 親の特殊化でコラプスした) か。
fn is_collapsed_conn(elab: &ElabDesign, work: &[SpecWork], x: &svsim_elab::Driver) -> bool {
    let (svsim_elab::DriverKind::PortIn { child, port }
    | svsim_elab::DriverKind::PortOut { child, port }) = x.kind
    else {
        return false;
    };
    if !x.whole_port {
        return false;
    }
    let c = &elab.insts[child];
    let (Some(parent), Some(def)) = (c.parent, c.def) else {
        return false;
    };
    matches!(
        work[elab.insts[parent].spec.index()].action(def, port),
        Some(PortAction::Collapse { .. })
    )
}

/// 階層参照の解決先のインスタンス。
fn target_inst(t: HierTarget) -> Option<InstId> {
    match t {
        HierTarget::Signal { inst, .. }
        | HierTarget::Subr { inst, .. }
        | HierTarget::Scope { inst, .. } => Some(inst),
        HierTarget::Error => None,
    }
}

/// **一時的なガード** ([`codes::UN0499`]): M2a の構文で、まだ実行しないものがあれば `UN0499` を出して `false`。
/// 対象は設計で使われる (特殊化のある) モジュールだけ。M2-T8〜T14 で配線したら該当する検査を外す。
/// 書式の `%v` (文字列リテラルの書式だけ。変数の書式の `$display(s)` は実行時まで分からない) も対象
/// (M2-T5-fix。T3a/T14b/T16a で `%v` を実装したら外す)。
fn m2a_not_wired_guard(elab: &ElabDesign, diags: &mut DiagSink) -> bool {
    use svsim_sema::hir::{DeclKind, NetKind};
    let hir = &*elab.hir;
    let mut ok = true;
    for span in unresolved_nets(elab) {
        err(
            diags,
            codes::UN0499,
            span,
            "a net with more than one driver is not executed yet (M2a work in progress)",
        );
        ok = false;
    }
    let mut seen = std::collections::BTreeSet::new();
    for sp in elab.specs.iter() {
        if !seen.insert(sp.module.index()) {
            continue;
        }
        let m: &ModuleDef = &hir.modules[sp.module];
        let mut bad = |span, what: &str| {
            err(
                diags,
                codes::UN0499,
                span,
                format!("{what} is not executed yet (M2a work in progress)"),
            );
        };
        for g in &m.gates {
            bad(g.span, "a gate, switch or pull primitive");
            ok = false;
        }
        for (_, d) in m.decls.iter_enumerated() {
            if let DeclKind::Net(k) = d.kind
                && !matches!(k, NetKind::Wire | NetKind::Tri)
            {
                bad(d.span, "a net type other than wire/tri");
                ok = false;
            }
        }
        for p in &m.ports {
            if p.dir == PortDir::Inout {
                bad(p.span, "an inout port");
                ok = false;
            }
        }
        for a in &m.net_attrs {
            if a.strength.is_some() || a.delay.is_some() || a.charge.is_some() {
                bad(
                    m.decls[a.decl].span,
                    "a net drive strength, charge strength or delay",
                );
                ok = false;
            }
        }
        for c in &m.cont_assigns {
            if c.strength.is_some() || c.delay.is_some() {
                bad(
                    c.span,
                    "a continuous assignment with drive strength or delay",
                );
                ok = false;
            }
        }
        for (_, st) in m.stmts.iter_enumerated() {
            if matches!(
                st.kind,
                StmtKind::ProcCont { .. } | StmtKind::ProcContEnd { .. }
            ) {
                bad(
                    st.span,
                    "a procedural continuous assignment (assign/deassign/force/release)",
                );
                ok = false;
            }
            // `%v` (強度の表示、§21.2.1.5): sema は通すが、書式化と `StrengthOf` の引数は
            // M2-T3a/T14b/T16a で実装する。実装したらこの検査を外す。
            if let StmtKind::SysTask { task, args } = &st.kind
                && has_strength_conv(m, *task, args)
            {
                bad(st.span, "the `%v` (strength) format specification");
                ok = false;
            }
        }
    }
    ok
}

/// 解決しないと正しく実行できないネットのドライバの位置 (ガード用)。組 (`NetClass`) の多重ドライバと、
/// 別名の候補をまだ `PortConn` で実行するために重なるもの。後者は、コラプスでまとめた宣言の全部
/// (`DriverTable::net_rep` の代表ごと) のドライバを合わせて調べる (親と子に分かれた重なりも見つける)。
///
/// **M2-T14a が別名を含む複数メンバの単位を作り、`PortLinkKind::Alias` の `PortConn` を作らなくなったら
/// 外す** (両方がそろうまで外さない。M2 plan.md §4.5 の v1.4)。
fn unresolved_nets(elab: &ElabDesign) -> Vec<svsim_common::source::Span> {
    use svsim_elab::PortLinkKind as L;
    let t = &elab.drivers;
    let mut out = Vec::new();
    for c in &t.classes {
        if let [_, second, ..] = t.drivers_of_class(c) {
            out.push(t.drivers[second.driver as usize].span);
        }
    }
    let collapsed = |l: u32| {
        matches!(
            t.links[l as usize].kind,
            L::Collapse {
                with_var: false,
                ..
            }
        )
    };
    // (代表, 要素, 先頭のビット, 最後の次のビット, 位置)。
    let mut v: Vec<_> = t
        .drivers
        .iter()
        .filter(|d| {
            let m = &elab.hir.modules[elab.spec_of(d.inst).module];
            matches!(m.decls[d.decl].kind, hir::DeclKind::Net(_)) && !d.link.is_some_and(collapsed)
        })
        .map(|d| {
            let (lo, w) = d.bits.unwrap_or((0, u32::MAX));
            let rep = t.net_rep(d.inst, d.decl);
            (rep, d.elem, lo, lo.saturating_add(w), d.span)
        })
        .filter(|d| d.2 < d.3)
        .collect();
    v.sort_by_key(|d| (d.0, d.1, d.2));
    for v in v.chunk_by(|a, b| a.0 == b.0) {
        // 要素の無いドライバは全要素に掛かる。
        let whole = v[0].1.is_none() && v.iter().any(|d| d.1.is_some());
        let mut reach = 0;
        for w in 0..v.len() {
            if w > 0 && v[w].1 != v[w - 1].1 {
                reach = 0;
            }
            if whole || v[w].2 < reach {
                out.push(v[w].4);
                break;
            }
            reach = reach.max(v[w].3);
        }
    }
    // 同じ位置は 1 回だけ (組の多重ドライバは 2 つ目の検査にも掛かる)。
    out.sort_unstable();
    out.dedup();
    out
}

/// システムタスクの書式 (文字列リテラルの書式だけ。§21.2.1) に `%v` があるか (ガード用)。
fn has_strength_conv(
    m: &ModuleDef,
    task: svsim_mir::SysTaskId,
    args: &[Option<svsim_sema::hir::ExprId>],
) -> bool {
    use svsim_mir::{FmtArg, FmtConv, FmtItem, FormatSpec};
    let info = task.info();
    let (Some(start), Some(radix)) = (info.args.format_start(), info.default_radix) else {
        return false;
    };
    if start > args.len() {
        return false;
    }
    let fa: Vec<FmtArg<'_>> = args[start..]
        .iter()
        .map(|a| match a {
            None => FmtArg::Empty,
            Some(e) => match &m.exprs[*e].kind {
                hir::ExprKind::StrLit(raw) => FmtArg::Literal(raw),
                _ => FmtArg::Value,
            },
        })
        .collect();
    match FormatSpec::from_args(&fa, radix) {
        Ok(spec) => spec
            .items
            .iter()
            .any(|it| matches!(it, FmtItem::Conv { spec, .. } if spec.conv == FmtConv::Strength)),
        Err(_) => false,
    }
}
