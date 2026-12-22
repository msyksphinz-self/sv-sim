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

use std::collections::{BTreeMap, BTreeSet};

use svsim_common::diag::{DiagCode, DiagSink, Diagnostic, Label};
use svsim_common::source::Span;
use svsim_common::{ArenaLayoutBuilder, Idx, IndexVec, Interner, Symbol};
use svsim_elab::{ElabDesign, HierTarget, NetDecl, SiteKey, SiteKind, Specialization, TypedModule};
use svsim_logic::{Logic, LogicVec};
use svsim_mir::{
    AutoId, AutoInfo, Block, Body, ConstPool, DebugInfo, DrivePosId, DriveTable, DriverId,
    DriverInfo, DriverKind, EdgeFilter, FrameBuilder, FrameClasses, Func, FuncId, FuncKind,
    InitAction, InstId, InstInfo, InstTarget, Lifetime, LocalSigId, MirDesign, MirScopeId,
    MirSpecId, ParamDir, ParamInfo, ParamPlace, Proc, ProcId, ProcInst, ProcInstId, ProcKind,
    ScopeInfo, ScopeKind, ScopeRef, SensId, SensItem, SensList, SigRef, SignalAlias, SignalId,
    SignalInfo, SignalKind, SlotEntry, SpecInfo, StaticSensTable, Storage, StoreKind, Terminator,
    VType,
};
use svsim_sema::hir::{self, DeclId, ModuleDef, PortDir, StmtKind, SubrId, SubrKind};
use svsim_sema::typeck::TExprId;

use crate::codes;
use crate::gates::{self, PinSrc};
use crate::init::{InitEval, fill_of, fold_init, intern_const};
use crate::layout::{LayoutFail, alloc_storage, signal_kind_of, var_decl_of};
use crate::nets::{self, DriveIndex, DriveSrc};
use crate::overrides;
use crate::ports::{PortAction, PortConnSource, decide, out_conversions, port_child_decls};
use crate::slots::{
    DriveLeaf, DrivePart, ReadLeaf, SiteRes, SlotOrigin, SpecMap, has_dynamic_select,
    lvalue_leaves, number_decls, walk_reads,
};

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
    /// ゲートの入力の端子の式を、隠れたネット (規則 (6)) に写す連続代入 (§28.3、M2 plan.md §4.10)。
    GateInput {
        /// `ModuleDef::gates` の添字。
        gate: u32,
        /// 端子の番号。
        term: u32,
    },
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
    /// 連続代入・ポート接続の書き込み側の葉の書き方 (`ProcId` の添字。局所番号の規則 (5)。それ以外の
    /// プロセスは空)。
    pub drives: IndexVec<ProcId, Vec<DriveLeaf>>,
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

pub(crate) fn err(diags: &mut DiagSink, code: DiagCode, span: Span, msg: impl Into<String>) {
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
    // 解決単位の判定 (ポートコラプスの前。M2 plan.md §4.5 の判定の順序)。
    let judged = nets::judge(elab);
    if !m2a_not_wired_guard(elab, &judged, diags) {
        return None;
    }
    let drive_ix = DriveIndex::new(elab);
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
            parts: Vec::new(),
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
        let mut collapse_map = Vec::with_capacity(sp.children.len());
        let mut srcs = Vec::new();
        for (def, ch) in sp.children.iter().enumerate() {
            let csp = &elab.specs[ch.spec];
            let cm = &hir.modules[csp.module];
            // この接続の、最初のインスタンスでのつなぎ方の候補 (特殊化で共通)。
            let links = sp.insts.first().map_or(&[][..], |&i| {
                nets::links_between(&elab.drivers, i, elab.child(i, def as u32))
            });
            let mut cmap: Vec<(DeclId, DeclId)> = Vec::new();
            for (i, conn) in ch.port_conns.iter().enumerate() {
                debug_assert_eq!(conn.port as usize, i, "port_conns is in port order");
                let Some(port) = csp.ports.get(conn.port as usize) else {
                    continue;
                };
                // `links` はポートの順。
                let link = links
                    .binary_search_by_key(&conn.port, |l| l.port)
                    .ok()
                    .map(|k| &links[k]);
                let var_conn = judged.var_conns.contains(&(sid, def as u32, conn.port));
                match decide(conn, link, var_conn) {
                    PortAction::Collapse {
                        child_decl,
                        parent_decl,
                    } => {
                        cmap.push((child_decl, parent_decl));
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
                    PortAction::Alias | PortAction::Unconnected | PortAction::Skip => {}
                }
            }
            cmap.sort_unstable_by_key(|x| x.0);
            collapse_map.push(cmap);
        }
        work.push(SpecWork {
            pc_proc: sp
                .children
                .iter()
                .map(|c| vec![None; c.port_conns.len()])
                .collect(),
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
    let mut drives: IndexVec<ProcId, Vec<DriveLeaf>> = IndexVec::new();
    // ゲートの入力のつなぎ方 (特殊化ごと)。
    let pin_tables: Vec<gates::PinTable> = elab
        .specs
        .iter()
        .map(|sp| gates::pin_table(elab, sp))
        .collect();
    for (sid, sp) in elab.specs.iter_enumerated() {
        let m = &hir.modules[sp.module];
        let msid = mir_spec(sid);
        let map = &mut maps[msid];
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
        for (g, pins) in pin_tables[sid.index()].iter().enumerate() {
            for (t, p) in pins.iter().enumerate() {
                if *p == Some(PinSrc::Expr) {
                    let (gate, term) = (g as u32, t as u32);
                    let span = m.exprs[m.gates[g].terminals[t]].span;
                    cont.push((span, ProcSource::GateInput { gate, term }));
                }
            }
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
                ProcSource::GateInput { gate, term } => {
                    let e = m.gates[*gate as usize].terminals[*term as usize];
                    if let Some(r) = typed.root(e) {
                        walk_reads(typed, r, false, &mut add);
                    }
                }
                ProcSource::Behavioral { .. } => {}
            }
            reads.sort_unstable();
            reads.dedup();
            match number_drives(elab, &drive_ix, &judged, sp, map, &src) {
                Some(d) => drives.push(d),
                None => {
                    err(diags, codes::EL0408, span, INCONSISTENT_DRIVE);
                    return None;
                }
            };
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
                ProcSource::GateInput { .. } | ProcSource::Behavioral { .. } => {}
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
            drives.push(Vec::new());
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
                // 単位のメンバは [`nets::build`] が、上書きの対象は [`overrides::mark`] が設定する。
                store: StoreKind::Plain,
                net: None,
            });
            inst_slots.push(SlotEntry { sig, off });
        }
        // 規則 (3)〜(5) は全インスタンスの宣言の後で埋める。規則 (6) の隠れたネットはここで作る。
        for o in &map.slots[map.n_decl_slots as usize..] {
            let SlotOrigin::GateInput { gate, term } = *o else {
                inst_slots.push(placeholder);
                continue;
            };
            let e = m.gates[gate as usize].terminals[term as usize];
            let name = interner.intern(&format!("$gate{gate}$in{term}"));
            let (scope, span) = (map.root_scope(), m.exprs[e].span);
            match hidden_net(&mut signals, &mut builder, name, iid, scope, span) {
                Some(e) => inst_slots.push(e),
                None => {
                    err(diags, codes::EL0402, span, HIDDEN_OVERFLOW);
                    return None;
                }
            }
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
    // ---- 6b. 解決単位とドライバの枠 (M2 plan.md §4.1、§4.2) ----
    let entry_of = |inst_slots: &[SlotEntry], (i, d): NetDecl| -> SlotEntry {
        let slot = maps[mir_spec(elab.insts[i].spec)]
            .decl_slot(d)
            .expect("a driven declaration has a slot");
        inst_slots[(insts[i].slots.start + slot.as_u32()) as usize]
    };
    if !check_constant_selects(elab, &procs, &proc_src, &maps, diags) {
        return None;
    }
    let net_inits = nets::net_init(elab, &judged, &signals, &mut consts, |n| {
        entry_of(&inst_slots, n).sig
    });
    let mut built = nets::build(
        elab,
        &judged,
        |n| entry_of(&inst_slots, n).sig,
        &mut nets::Sink {
            signals: &mut signals,
            layout: &mut builder,
            consts: &mut consts,
            interner,
            diags,
        },
    )?;
    let sig_of = |n: NetDecl| entry_of(&inst_slots, n).sig;
    if !overrides::check(elab, &judged, &signals, sig_of, interner, diags) {
        return None;
    }
    overrides::mark(elab, &built, &mut signals, sig_of);
    // 規則 (3)〜(5) と inst_refs。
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
                // 規則 (5): 枠に書くドライバなら枠、そうでなければ対象そのもの (配列なら要素の先頭)。
                SlotOrigin::Drive(src, leaf) => drive_ix.get(iid, src, leaf).map(|k| {
                    if let Some(&s) = built.slot_of.get(&k) {
                        let sig = built.table.slots[s].sig;
                        let off = signals[sig].storage.off;
                        return SlotEntry { sig, off };
                    }
                    let d = &elab.drivers.drivers[k as usize];
                    let e = entry_of(&inst_slots, (d.inst, d.decl));
                    let off = d.elem.and_then(|x| {
                        let a = signals[e.sig].storage.array.as_ref()?;
                        a.elem_offset_linear(e.off, x)
                    });
                    SlotEntry {
                        off: off.unwrap_or(e.off),
                        ..e
                    }
                }),
                SlotOrigin::GateInput { .. } => continue, // 作ってある
                SlotOrigin::Decl(_) => unreachable!(),
            };
            // 解決できない位置は elab が診断済み (エラボが成功した設計には無い)。
            inst_slots[(start + k) as usize] = e.unwrap_or(placeholder);
        }
        // 部分選択の駆動の位置のビット: 枠なら 0、直接なら対象のビット。
        built
            .table
            .drives
            .push_inst(map.parts.iter().map(|&(src, leaf)| {
                let k = drive_ix
                    .get(iid, src, leaf)
                    .expect("a drive position has a driver in every instance");
                let d = &elab.drivers.drivers[k as usize];
                match built.slot_of.contains_key(&k) {
                    true => 0,
                    false => d.bits.map_or(0, |b| b.0),
                }
            }));
        let rstart = insts[iid].refs.start;
        for (r, &site) in map.ref_sites.iter().enumerate() {
            if let Some(t) = target_inst(inst.hier_refs[site as usize]) {
                inst_refs[rstart as usize + r] = t;
            }
        }
    }

    if built.table.drives.is_empty() {
        built.table.drives = DriveTable::default();
    }

    // 規則 (6) の局所番号: 特殊化ごとに (ゲート, 端子) → 番号。
    let gate_slots: Vec<BTreeMap<(u32, u32), LocalSigId>> = elab
        .specs
        .indices()
        .map(|sid| {
            let map = &maps[mir_spec(sid)];
            let v = map.slots.iter().enumerate();
            v.filter_map(|(k, o)| match *o {
                SlotOrigin::GateInput { gate, term } => Some(((gate, term), LocalSigId::new(k))),
                _ => None,
            })
            .collect()
        })
        .collect();
    // ---- 6c. ゲートの表 (M2 plan.md §4.10) ----
    // 定数の入力は、値ごとに設計で 1 つの隠れたネット (初期値がその値で、ドライバは無い)。
    let mut const_nets: BTreeMap<u8, (SignalId, Logic)> = BTreeMap::new();
    for (iid, inst) in elab.insts.iter_enumerated() {
        let gs = &hir.modules[elab.specs[inst.spec].module].gates;
        for (g, pins) in pin_tables[inst.spec.index()].iter().enumerate() {
            for p in pins {
                let Some(PinSrc::Const(v)) = *p else { continue };
                let std::collections::btree_map::Entry::Vacant(slot) = const_nets.entry(v as u8)
                else {
                    continue;
                };
                let name = interner.intern(&format!("$const{}", v.to_char()));
                let scope = maps[mir_spec(inst.spec)].root_scope();
                let Some(e) = hidden_net(&mut signals, &mut builder, name, iid, scope, gs[g].span)
                else {
                    err(diags, codes::EL0402, gs[g].span, HIDDEN_OVERFLOW);
                    return None;
                };
                slot.insert((e.sig, v));
            }
        }
    }
    gates::build(
        elab,
        &mut built,
        |n| entry_of(&inst_slots, n).sig,
        |iid, g, t| {
            let sid = elab.insts[iid].spec;
            let map = &maps[mir_spec(sid)];
            let start = insts[iid].slots.start;
            let sig = |s: LocalSigId| inst_slots[(start + s.as_u32()) as usize].sig;
            match pin_tables[sid.index()][g as usize][t as usize] {
                Some(PinSrc::Bit { leaf, elem, bit }) => {
                    let s = leaf_slot(map, &elab.specs[sid], leaf)
                        .expect("a signal read by a gate has a slot");
                    (sig(s), elem, bit)
                }
                Some(PinSrc::Const(v)) => (const_nets[&(v as u8)].0, None, 0),
                Some(PinSrc::Expr) => (sig(gate_slots[sid.index()][&(g, t)]), None, 0),
                None => unreachable!("only input terminals are looked up"),
            }
        },
    );
    crate::switches::build(elab, &mut built);
    gates::build_sens(&mut built, signals.len());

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
    let mut seen: BTreeMap<(SignalId, u8, Option<ProcInstId>), DriverId> = BTreeMap::new();
    let mut driver_ids: Vec<Option<DriverId>> = vec![None; elab.drivers.drivers.len()];
    for (k, d) in elab.drivers.drivers.iter().enumerate() {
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
            // 定数のドライバ (pull、`unconnected_drive`) は MIR の `DriverKind` に種類が無いので、枠だけに
            // 現れる (由来は `None`)。ゲートも同じで、表 ([`gates`]) から引ける。スイッチはまだ来ない (UN0499)。
            svsim_elab::DriverKind::Gate { .. }
            | svsim_elab::DriverKind::Pull { .. }
            | svsim_elab::DriverKind::Switch { .. }
            | svsim_elab::DriverKind::Unconnected { .. } => continue,
        };
        let pi = proc.and_then(|p| proc_inst_of(d.writer, p));
        let key = (target, kind as u8, pi);
        if let Some(&id) = seen.get(&key) {
            driver_ids[k] = Some(id);
            continue;
        }
        let id = drivers.push(DriverInfo {
            target,
            kind,
            proc: pi,
            span: d.span,
        });
        signals[target].drivers.push(id);
        seen.insert(key, id);
        driver_ids[k] = Some(id);
    }
    nets::set_origins(&mut built, &driver_ids);

    // ---- 9. 初期化 (§5.5) ----
    let mut init: Vec<InitAction> = Vec::new();
    for (sid, s) in signals.iter_enumerated() {
        match (s.kind, net_inits.get(&sid)) {
            // 変数とまとめたネット (kind は Var) は変数の初期値。
            (SignalKind::Net, Some(acts)) => init.extend(acts.iter().cloned()),
            (SignalKind::DriverSlot, _) => {}
            _ => {
                if let Some(value) = fill_of(s.kind, s.ty) {
                    init.push(InitAction::Fill { sig: sid, value });
                }
            }
        }
    }
    init.extend(const_nets.values().map(|&(sig, v)| InitAction::Const {
        sig,
        elem: None,
        value: consts.push_logic(false, LogicVec::filled(1, v).as_ref()),
    }));
    init.append(&mut built.init);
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
            // 本体を下ろすときに足す (`overrides.rs`)。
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
        nets: built.table,
    };
    Some(Generated {
        design,
        maps,
        proc_src,
        drives,
        func_src,
        frame_classes: classes,
    })
}

/// `EL0402` の文言 (隠れたネット)。
const HIDDEN_OVERFLOW: &str = "the hidden nets of the gate terminals do not fit in the 2^32-word \
                               arena (plan §5.3)";

/// ゲートの入力の隠れたネット (1 ビットの 4 値) を作る。アリーナが溢れたら `None`。
fn hidden_net(
    signals: &mut IndexVec<SignalId, SignalInfo>,
    layout: &mut ArenaLayoutBuilder,
    name: Symbol,
    inst: InstId,
    scope: MirScopeId,
    span: Span,
) -> Option<SlotEntry> {
    let ty = VType::LOGIC1;
    let off = layout.alloc(ty.storage_words(), 1).ok()?;
    let sig = signals.push(SignalInfo {
        name,
        inst,
        scope,
        kind: SignalKind::Hidden,
        ty,
        storage: Storage { off, array: None },
        span,
        aliases: Vec::new(),
        drivers: Vec::new(),
        decl: None,
        store: StoreKind::Plain,
        net: None,
    });
    Some(SlotEntry { sig, off })
}

/// `EL0408` の文言。
const INCONSISTENT_DRIVE: &str = "internal error: the instances of one specialization disagree on \
                                  what this continuous driver drives (M2 plan §4.3)";

/// 連続代入・ポート接続 `src` の書き込み側の葉に、規則 (5) の局所番号を振る (M2 plan.md §4.3)。
///
/// 本体は特殊化の全インスタンスで共有するので、葉ごとの書き方 ([`DriveLeaf`]) と対象の形 (型) は全インスタンスで
/// 同じでなければならない。定数の添字だけで決まるので今の設計では必ず同じだが、generate の節点 (M2-T17) などで
/// 崩れれば誤った場所に書くので検査する。食い違えば `None`。
///
/// 対象の一部のビットを駆動する葉は、幅も全インスタンスで同じでなければならない。どれかのインスタンスで枠に書くか、
/// ビットの位置がインスタンスごとに違えば [`DriveLeaf::Part`] にする (M2-T14a-slot)。
fn number_drives(
    elab: &ElabDesign,
    ix: &DriveIndex,
    j: &nets::Judged,
    sp: &Specialization,
    map: &mut SpecMap,
    src: &ProcSource,
) -> Option<Vec<DriveLeaf>> {
    let (key, n) = match src {
        ProcSource::NetDeclAssign { decl } => (DriveSrc::NetDecl(*decl), 1),
        ProcSource::ContAssign { .. } | ProcSource::PortConn(_) => {
            let (key, leaves) = drive_leaves(elab, sp, src);
            (key, leaves.map_or(1, |(t, r)| lvalue_leaves(t, r).len()))
        }
        ProcSource::GateInput { gate, term } => {
            let (gate, term) = (*gate, *term);
            let slot = map.push_slot(SlotOrigin::GateInput { gate, term });
            return Some(vec![DriveLeaf::Slot(slot)]);
        }
        ProcSource::Behavioral { .. } => return Some(Vec::new()),
    };
    // インスタンス 1 個での (書き方、対象の型と配列か)。書き方は [`DriveLeaf`] の `Slot` を `true`、`Discard` を
    // `false` で表す。`Keep` なら `None`。一部のビットだけなら幅も。
    let driver = |i: InstId, leaf: u32| ix.get(i, key, leaf).map(|k| k as usize);
    let shape = |i: InstId, leaf: u32| {
        let d = &elab.drivers.drivers[driver(i, leaf)?];
        let ty = elab.spec_of(d.inst).typed.decl_type(d.decl);
        let slot = match d.bits {
            Some((_, 0)) => false,
            _ if ty.is_array() && d.elem.is_none() => return None,
            _ => true,
        };
        let part = nets::part_bits(elab, d).map(|b| b.1);
        Some((slot, part, ty.vtype, ty.is_array()))
    };
    (0..n as u32)
        .map(|leaf| {
            let mut it = sp.insts.iter().map(|&i| shape(i, leaf));
            let first = it.next().flatten();
            if !it.all(|s| s == first) {
                return None;
            }
            Some(match first {
                None => DriveLeaf::Keep,
                Some((false, ..)) => DriveLeaf::Discard,
                Some((true, part, ..)) => {
                    let slot = map.push_slot(SlotOrigin::Drive(key, leaf));
                    // 普通の書き込みの選択のままでよいのは、全インスタンスで同じビットに直接書くとき。
                    let lo = |i: InstId| {
                        let k = driver(i, leaf)?;
                        let b = elab.drivers.drivers[k].bits?;
                        (!j.slotted[k]).then_some(b.0)
                    };
                    let first = lo(sp.insts[0]);
                    match part {
                        Some(width)
                            if first.is_none() || sp.insts.iter().any(|&i| lo(i) != first) =>
                        {
                            let pos = DrivePosId::new(map.parts.len());
                            map.parts.push((key, leaf));
                            DriveLeaf::Part(DrivePart { slot, pos, width })
                        }
                        _ => DriveLeaf::Slot(slot),
                    }
                }
            })
        })
        .collect()
}

/// 連続代入・ポート接続の構文の鍵と、書き込み側の左辺値の型付きの木 (子のポートが宣言そのものなら `None`)。
#[allow(clippy::type_complexity)]
fn drive_leaves<'a>(
    elab: &'a ElabDesign,
    sp: &'a Specialization,
    src: &ProcSource,
) -> (DriveSrc, Option<(&'a TypedModule, TExprId)>) {
    let m = &elab.hir.modules[sp.module];
    match src {
        ProcSource::ContAssign { index } => {
            let r = sp.typed.root(m.cont_assigns[*index as usize].lhs);
            (DriveSrc::Cont(*index), r.map(|r| (&sp.typed, r)))
        }
        ProcSource::PortConn(pc) => {
            let (t, e) = match pc.dir {
                PortDir::Output => (&sp.typed, Some(pc.parent_expr)),
                _ => (&elab.specs[pc.child_spec].typed, pc.child_expr),
            };
            let r = e.and_then(|e| t.root(e));
            (DriveSrc::Port(pc.def, pc.port), r.map(|r| (t, r)))
        }
        ProcSource::NetDeclAssign { decl } => (DriveSrc::NetDecl(*decl), None),
        ProcSource::GateInput { .. } | ProcSource::Behavioral { .. } => {
            unreachable!("not a continuous driver of a declared net")
        }
    }
}

/// 連続の書き込み先の選択が定数か (§10.3.2、表 10-1)。連続代入の左辺、ポート接続の書き込み側、`inout` の接続の両側
/// (§23.3.3)、ゲートの出力・`inout` の端子 (§28.3、A.3.3) を見て、定数でなければ `EL0407` にして `false` (どのビットの
/// ドライバか決まらない)。定数関数を含む定数の添字は elab が畳み込んである。同じ位置は 1 回だけ診断する (特殊化が 2 つ
/// ある場合など)。
///
/// 選択が定数なのに elab がつなげなかった `inout` の接続は `UN0408` にする (黙って未接続にしない)。
fn check_constant_selects(
    elab: &ElabDesign,
    procs: &IndexVec<ProcId, Proc>,
    proc_src: &IndexVec<ProcId, ProcSource>,
    maps: &IndexVec<MirSpecId, SpecMap>,
    diags: &mut DiagSink,
) -> bool {
    let mut bad: BTreeSet<Span> = BTreeSet::new();
    let mut unlinked: BTreeSet<Span> = BTreeSet::new();
    let mut check = |t: &TypedModule, root: TExprId| {
        let leaves = lvalue_leaves(t, root).into_iter();
        let dynamic: Vec<Span> = leaves
            .filter(|&e| has_dynamic_select(t, e))
            .map(|e| t.texprs[e].span)
            .collect();
        bad.extend(&dynamic);
        dynamic.is_empty()
    };
    for (p, src) in proc_src.iter_enumerated() {
        if matches!(
            src,
            ProcSource::GateInput { .. } | ProcSource::Behavioral { .. }
        ) {
            continue;
        }
        let sp = &elab.specs[maps[procs[p].spec].elab_spec];
        if let (_, Some((t, root))) = drive_leaves(elab, sp, src) {
            check(t, root);
        }
    }
    for sp in elab.specs.iter().filter(|s| !s.insts.is_empty()) {
        for g in &elab.hir.modules[sp.module].gates {
            for (i, t) in g.terminals.iter().enumerate() {
                if matches!(
                    g.terminal_role(i),
                    hir::TerminalRole::Output | hir::TerminalRole::Inout
                ) && let Some(r) = sp.typed.root(*t)
                {
                    check(&sp.typed, r);
                }
            }
        }
        for (def, ch) in sp.children.iter().enumerate() {
            let csp = &elab.specs[ch.spec];
            let links = nets::links_between(
                &elab.drivers,
                sp.insts[0],
                elab.child(sp.insts[0], def as u32),
            );
            for c in ch.port_conns.iter().filter(|c| c.dir == PortDir::Inout) {
                let Some(r) = c.expr.and_then(|e| sp.typed.root(e)) else {
                    continue; // 未接続
                };
                let mut ok = check(&sp.typed, r);
                let ce = csp.ports.get(c.port as usize).and_then(|p| p.expr);
                if let Some(cr) = ce.and_then(|e| csp.typed.root(e)) {
                    ok &= check(&csp.typed, cr);
                }
                if ok && !links.iter().any(|l| l.port == c.port) {
                    unlinked.insert(c.span);
                }
            }
        }
    }
    for &span in &unlinked {
        err(
            diags,
            codes::UN0408,
            span,
            "unsupported: this inout port connection cannot be joined to a net (§23.3.3)",
        );
    }
    for &span in &bad {
        err(
            diags,
            codes::EL0407,
            span,
            "a continuous assignment, output or inout port connection, or gate terminal must drive \
             its target through constant selects (§10.3.2, §23.3.3, §28.3)",
        );
    }
    bad.is_empty() && unlinked.is_empty()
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
/// 対象は設計で使われる (特殊化のある) モジュールだけ。残りは双方向のスイッチと、幅の違うネット
/// どうしの接続で両方向に値が伝わるもの。`%v` は本体を下ろすときに止める (`subr.rs`)。
fn m2a_not_wired_guard(elab: &ElabDesign, judged: &nets::Judged, diags: &mut DiagSink) -> bool {
    let hir = &*elab.hir;
    let mut ok = true;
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
        for span in crate::switches::guard(m) {
            bad(span, "a bidirectional switch (`tran` and its variants)");
            ok = false;
        }
    }
    for span in one_way_conflicts(elab, judged) {
        err(
            diags,
            codes::UN0499,
            span,
            "a second driver (or an implicit one: `tri0`/`tri1`/`supply`/`trireg`, or a `force`) of a net that is connected to a net \
             of a different width through a port (§23.3.3) is not executed yet (M2a work in \
             progress)",
        );
        ok = false;
    }
    for span in one_way_wired(elab) {
        err(
            diags,
            codes::UN0499,
            span,
            "a port connection from a net to a `wand`/`wor`/`triand`/`trior` net of a different width (§23.3.3) \
             is not executed yet when the net types differ (M2a work in progress)",
        );
        ok = false;
    }
    ok
}

/// 幅などが違うため一方向の連続代入になっているネットどうしの接続で、書き込み先の側に、逆向きに伝わるはずの値が
/// あるもの。ポートの強制 (§23.3.3) では両側が 1 つのネットなので、連続代入のままでは黙って誤った値になる。
///
/// 規則 (M2-T14a のレビューの決定 (2)): つながるビット (下位の、両側にあるビット) の書き込み先に、その接続のほかの
/// ドライバか、種別の暗黙のドライバ (`tri0`/`tri1`/`supply0`/`supply1`) か、`force` があれば止める。もとの側でその値を読むかは
/// 調べない (部分選択・階層名・孫のポートを通した読みを数え落とすため)。拡張されたビットだけの重なりは通す。
///
/// 戻り値はほかのドライバの位置 (暗黙のドライバだけなら接続の位置。重なりなし)。同じ形の接続は静的な別名になるので
/// 対象にならない。相手の側が変数や式なら、逆向きの値が見える先は無いので止めない。幅の違う双方向の接続 (M2-T14b)
/// で外す。
fn one_way_conflicts(elab: &ElabDesign, judged: &nets::Judged) -> BTreeSet<Span> {
    use hir::NetKind as N;
    let tab = &elab.drivers;
    let mut out = BTreeSet::new();
    for c in &tab.classes {
        let ds = tab.drivers_of_class(c);
        // trireg は電荷 (保持した値) が暗黙のドライバと同じく相手から見える。
        let implicit = matches!(
            c.kind,
            N::Tri0 | N::Tri1 | N::Supply0 | N::Supply1 | N::Trireg
        ) || judged.is_forced(tab.members(c));
        if ds.is_empty() || (ds.len() < 2 && !implicit) {
            continue;
        }
        let blocked = |x: &svsim_elab::ClassDriver| one_way_source(elab, x).is_some();
        if let Some(k) = ds.iter().position(blocked) {
            let span = |x: &svsim_elab::ClassDriver| tab.drivers[x.driver as usize].span;
            let others = ds.iter().enumerate().filter(|(i, _)| *i != k);
            out.extend(others.map(|(_, x)| span(x)));
            if ds.len() == 1 {
                out.insert(span(&ds[k]));
            }
        }
    }
    out
}

/// 一方向の連続代入になっているネットどうしの接続のもとの側。
struct OneWaySource<'a> {
    /// もとの側の宣言を持つインスタンス。
    inst: InstId,
    /// もとの側の左辺値。`None` なら `decls` の全体。
    lvalue: Option<(&'a TypedModule, TExprId)>,
    /// もとの側が式の無いポートなら、その宣言。
    decls: Vec<DeclId>,
    /// 組の最下位のビットに当たる、接続の値のビット。
    bit: u32,
    /// つながるビット数 (両側の幅の小さい方)。
    joined: u32,
}

/// ドライバ `x` が、つながるビットを書く一方向の接続 ([`svsim_elab::PortLinkKind::Conn`]) で、もとの側がネットなら、
/// そのもとの側。拡張されたビットだけなら `None`。
fn one_way_source<'a>(
    elab: &'a ElabDesign,
    x: &svsim_elab::ClassDriver,
) -> Option<OneWaySource<'a>> {
    use svsim_elab::{DriverKind as K, PortLinkKind};
    let tab = &elab.drivers;
    let d = &tab.drivers[x.driver as usize];
    let (K::PortIn { child, port } | K::PortOut { child, port }) = d.kind else {
        return None;
    };
    let link = &tab.links[d.link? as usize];
    let bit = d.src_lo + (x.bit_lo - d.bits.map_or(0, |b| b.0));
    let joined = link.widths.0.min(link.widths.1);
    if link.kind != PortLinkKind::Conn || bit >= joined {
        return None;
    }
    if matches!(d.kind, K::PortOut { .. }) {
        let cs = elab.spec_of(child);
        let cm = &elab.hir.modules[cs.module];
        let p = &cs.ports[port as usize];
        let decls = port_child_decls(cm, p);
        let is_net = |d: &DeclId| matches!(cm.decls[*d].kind, hir::DeclKind::Net(_));
        return decls.iter().any(is_net).then(|| OneWaySource {
            inst: child,
            lvalue: p
                .expr
                .and_then(|e| cs.typed.root(e))
                .map(|r| (&cs.typed, r)),
            decls,
            bit,
            joined,
        });
    }
    let sp = elab.spec_of(d.writer);
    let def = elab.insts[child].def?;
    let conn = sp.children[def as usize].port_conns.get(port as usize)?;
    let r = sp.typed.root(conn.expr?)?;
    is_net_lvalue(elab, d.writer, r).then(|| OneWaySource {
        inst: d.writer,
        lvalue: Some((&sp.typed, r)),
        decls: Vec::new(),
        bit,
        joined,
    })
}

/// 幅が違うため一方向の連続代入になっているネットどうしの接続で、書き込み先が配線論理 (`wand`/`triand` か
/// `wor`/`trior`) なのに、もとの側の種別がそれと違うもの (§23.3.3、表 6-3・6-4)。1 つのネットなら全ドライバを配線論理で
/// 解くが、もとの側だけを別の種別で解くと、0/1 に決まる値が x になって渡る。もとの側のドライバの数は調べない (一方向の
/// 接続が連なる形を見落とすため)。戻り値は接続の位置。
fn one_way_wired(elab: &ElabDesign) -> BTreeSet<Span> {
    use hir::NetKind as N;
    let wired = |k: N| match k {
        N::Wand | N::Triand => 1u8,
        N::Wor | N::Trior => 2,
        _ => 0,
    };
    let tab = &elab.drivers;
    let mut out = BTreeSet::new();
    // 宣言 (コラプスの代表) → 組の配線論理の種類。要るときに 1 回だけ作る。
    let mut kinds: Option<Vec<(NetDecl, u8)>> = None;
    for c in tab.classes.iter().filter(|c| wired(c.kind) != 0) {
        for x in tab.drivers_of_class(c) {
            let Some(src) = one_way_source(elab, x) else {
                continue;
            };
            let kinds = kinds.get_or_insert_with(|| {
                let of = |c| tab.members(c).iter().map(|m| (m.inst, m.decl));
                let all = tab.classes.iter();
                let mut v: Vec<_> = all
                    .flat_map(|c| of(c).map(|m| (m, wired(c.kind))))
                    .collect();
                v.sort_unstable();
                v.dedup();
                v
            });
            // 一部のビットだけ種別が違う宣言は、止める側に倒す。
            let differs = |(i, d): NetDecl| {
                let rep = tab.net_rep(i, d);
                let at = kinds.partition_point(|k| k.0 < rep);
                let mut ks = kinds[at..].iter().take_while(|k| k.0 == rep);
                ks.any(|k| k.1 != wired(c.kind))
            };
            let hi = src.joined.min(src.bit.saturating_add(c.width));
            let nets = source_nets(elab, &src, src.bit, hi);
            if nets.into_iter().any(differs) {
                out.insert(tab.drivers[x.driver as usize].span);
            }
        }
    }
    out
}

/// もとの側の値のビット `[lo, hi)` を持つ宣言。
fn source_nets(elab: &ElabDesign, src: &OneWaySource<'_>, lo: u32, hi: u32) -> Vec<NetDecl> {
    use svsim_sema::typeck::TExprKind;
    let Some((t, mut r)) = src.lvalue else {
        return src.decls.iter().map(|d| (src.inst, *d)).collect();
    };
    while let TExprKind::Conv { arg, .. } = &t.texprs[r].kind {
        r = *arg;
    }
    let sp = elab.spec_of(src.inst);
    let mut out = Vec::new();
    let mut at = 0u32;
    // 葉は最上位から並ぶ。
    for mut e in lvalue_leaves(t, r).into_iter().rev() {
        let w = t.texprs[e].ty.width().unwrap_or(1);
        let (a, b) = (at, at.saturating_add(w));
        at = b;
        if a >= hi || b <= lo {
            continue;
        }
        while let TExprKind::Conv { arg: base, .. } | TExprKind::Select { base, .. } =
            &t.texprs[e].kind
        {
            e = *base;
        }
        match &t.texprs[e].kind {
            TExprKind::Signal(d) => out.push((src.inst, *d)),
            TExprKind::Hier(h) => {
                if let Some(&k) = sp.site_index.get(&SiteKey::Expr(*h))
                    && let HierTarget::Signal { inst, decl } =
                        elab.insts[src.inst].hier_refs[k as usize]
                {
                    out.push((inst, decl));
                }
            }
            _ => {}
        }
    }
    out
}

/// 式 `root` (幅の変換を除いた部分) がネットだけの左辺値か (§23.3.3: 双方向につなげる形)。
fn is_net_lvalue(elab: &ElabDesign, inst: InstId, root: TExprId) -> bool {
    use svsim_sema::typeck::TExprKind;
    let sp = elab.spec_of(inst);
    let m = &elab.hir.modules[sp.module];
    let mut r = root;
    while let TExprKind::Conv { arg, .. } = &sp.typed.texprs[r].kind {
        r = *arg;
    }
    lvalue_leaves(&sp.typed, r).into_iter().all(|mut e| {
        loop {
            match &sp.typed.texprs[e].kind {
                TExprKind::Conv { arg, .. } => e = *arg,
                TExprKind::Select { base, .. } => e = *base,
                TExprKind::Signal(d) => {
                    return matches!(m.decls[*d].kind, hir::DeclKind::Net(_));
                }
                // 階層名はネットかもしれないので、止める側に倒す。
                TExprKind::Hier(_) => return true,
                _ => return false,
            }
        }
    })
}
