//! `LocalSigId` の番号付けと `inst_slots`/`inst_refs` の元になる表 (plan.md §5.1、M1-T14b)。
//!
//! # 局所番号の規則 (決定的)
//! 特殊化 (モジュール × パラメータ値) ごとに、次の順に `LocalSigId` を 0 から振る。
//! 1. **モジュールの信号**: static な変数・ネット・名前付きイベント (ポートを含む) を HIR の宣言順
//!    (`DeclId` の順)。サブルーチンの外の名前付きブロック (`initial begin : b reg x; …`) の static な
//!    変数もここに入る (プロセスの中の名前付きブロックの変数は static。§6.21、N-15)。
//! 2. **static なサブルーチンの変数**: static な関数・タスクの引数・戻り値・局所変数 (その中の名前付き
//!    ブロックの変数を含む) を `SubrId` 順 × 宣言順。信号の種類は `SubrStatic` (plan.md §5.3)。
//! 3. **下向きの階層参照** (値・書き込み先・メモリの引数): elab の階層参照の位置
//!    ([`svsim_elab::Specialization::hier_sites`]) の順 (キーの順。式の位置ごとに 1 つ)。インスタンスごとに参照先の
//!    実体 (`inst_slots` の要素) をそのまま写す。
//! 4. **ポート接続の相手側** (plan.md §5.1 の規則 (4)。M1-T14b): コラプスしないポート接続
//!    (`ProcKind::PortConn`) の本体は親の特殊化のコードで、子のポートの信号を読み書きする。そのため、
//!    子のポートの式に現れる子の宣言を、親の特殊化の局所番号として子のインスタンスの定義順
//!    (`ModuleDef::instances` の順) × ポートの順 × 式の中の出現順に 1 つずつ振る
//!    ([`SlotOrigin::Port`])。インスタンスごとに子のインスタンスのその宣言の実体を写す。
//! 5. **駆動の位置** (M2 plan.md §4.3 の規則 (5)、M2-T14a): 連続代入の左辺の葉、ネット宣言の代入、コラプス
//!    しないポート接続の書き込み側の葉ごとに 1 つ ([`SlotOrigin::Drive`])。連続代入・ポート接続のプロセスの順
//!    (ソースの順) × 葉の順。インスタンスごとに、そのドライバの枠の信号か、駆動するネット・変数そのもの (配列なら
//!    `off` がその**要素**の先頭) を指す。読む側は規則 (1)〜(4) の番号のまま (解決した後の値を読む)。
//!    何も書かない葉 (範囲外の選択) には振らない ([`DriveLeaf`])。定数でない添字は `EL0407`。
//!    枠は駆動するビットの範囲の幅しか持たない (M2-T14a-slot) ので、部分選択の葉がどれかのインスタンスで枠に
//!    書くなら、書き込みは `Inst::DrivePart` にして、先頭のビットをインスタンスごとの表 (`NetTable.drives`) に置く。
//!    全インスタンスで同じビットに直接書くなら、普通の `Store` の定数の選択のまま (M1 と同じ)。
//! 6. **ゲートの入力の隠れたネット** (M2 plan.md §4.10、M2-T14b): 信号のビットでも定数でもない入力の端子の式ごとに
//!    1 つ ([`SlotOrigin::GateInput`])。規則 (5) と同じ列 (プロセスの順) の中で振る。
//!
//! automatic な変数 (automatic のサブルーチンの引数・局所変数) は局所番号を持たない (フレームに置く。
//! T14c)。パラメータと genvar は信号にしない。
//!
//! # インスタンスの参照 (`InstRefId`)
//! 下向き階層のサブルーチン呼び出しと、システムタスクのスコープ・信号の引数 (M1-T24) は、
//! 解決先のインスタンスが自分自身 (`$dumpvars(1, top)` を `top` の中で書いた等) なら
//! [`InstTarget::Same`]、それ以外は階層参照の位置ごとに `InstRefId` を 1 つ振る (位置の順)。
//! 信号の引数 (`$dumpvars(1, top.u1.q)`) は規則 (3) のスロットを使わず、「相手のインスタンスへの
//! `InstTarget` + 相手の特殊化での局所番号」の [`SigRef`] にする (M1-T24 申し送り 2)。

use svsim_common::Idx;
use svsim_elab::{SpecId, TypedModule};
use svsim_mir::{DrivePosId, FuncId, InstTarget, LocalSigId, MirScopeId, ScopeRef, SigRef};
use svsim_sema::hir::{DeclId, DeclKind, ExprId, Lifetime, ModuleDef, ModuleId, ScopeKind, SubrId};
use svsim_sema::typeck::{SelectKind, TCallee, TExprId, TExprKind};

use crate::nets::DriveSrc;

/// 局所番号の出どころ。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SlotOrigin {
    /// 規則 (1)・(2): この特殊化の宣言。
    Decl(DeclId),
    /// 規則 (3): 下向きの階層参照 (`hier_sites` の添字)。
    Hier(u32),
    /// 規則 (4): 子のインスタンス (`ModuleDef::instances[def]`) のポート `port` の式に現れる子の宣言
    /// `decl` (子の特殊化の宣言)。
    Port {
        /// 子のインスタンスの定義の番号。
        def: u32,
        /// 子のポートの番号。
        port: u32,
        /// 子の宣言。
        decl: DeclId,
    },
    /// 規則 (5): 駆動の位置 (構文と、左辺値の葉の番号)。
    Drive(DriveSrc, u32),
    /// 規則 (6): ゲート `gate` の入力の端子 `term` の隠れたネット (インスタンスごとの信号)。
    GateInput {
        /// `ModuleDef::gates` の添字。
        gate: u32,
        /// 端子の番号。
        term: u32,
    },
}

/// 連続代入・ポート接続の左辺値の葉 1 個の書き方。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DriveLeaf {
    /// 規則 (5) の局所番号に書く (配列の要素の選択は付けない。要素は `SlotEntry.off` が指す)。
    Slot(LocalSigId),
    /// 規則 (5) の局所番号の一部のビットに `DrivePart` で書く。
    Part(DrivePart),
    /// 何も書かない (範囲外か X の定数の添字。§7.4.6、§11.5.1)。
    Discard,
    /// 規則 (1)・(3)・(4) の局所番号のまま (書けない形。診断済みの設計だけ)。
    Keep,
}

/// 部分選択の駆動の位置の書き込み先 (`Inst::DrivePart` の `slot`・`pos`・`width`)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DrivePart {
    /// 規則 (5) の局所番号。
    pub slot: LocalSigId,
    /// 先頭のビットの番号。
    pub pos: DrivePosId,
    /// 駆動するビット数 (宣言の範囲で切ってある)。
    pub width: u32,
}

/// 左辺値の葉 (連結をほどいた順。elab の [`svsim_elab::Driver::leaf`] と同じ番号)。
pub fn lvalue_leaves(typed: &TypedModule, root: TExprId) -> Vec<TExprId> {
    let mut out = Vec::new();
    let mut work = vec![root];
    while let Some(e) = work.pop() {
        match &typed.texprs[e].kind {
            TExprKind::Concat(items) => work.extend(items.iter().rev().copied()),
            _ => out.push(e),
        }
    }
    out
}

/// 左辺値の葉 `e` の選択に、定数でない (elab が畳み込めなかった) ものがあるか。
pub fn has_dynamic_select(typed: &TypedModule, mut e: TExprId) -> bool {
    while let TExprKind::Select { base, sel } = &typed.texprs[e].kind {
        match sel {
            SelectKind::Elem { index }
                if !matches!(typed.texprs[*index].kind, TExprKind::Const(_)) =>
            {
                return true;
            }
            SelectKind::BitsDyn { .. } => return true,
            _ => {}
        }
        e = *base;
    }
    false
}

/// 階層参照の位置 1 個の MIR での表し方 (T14c が本体を作るときに使う)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SiteRes {
    /// 値・書き込み先・メモリの引数: 規則 (3) の局所番号 (`SigPlace::slot`、`SysArg::Mem`)。
    Slot(LocalSigId),
    /// 関数・タスクの呼び出し: 呼び出し先のインスタンスと、その特殊化の関数 (`Terminator::Call`)。
    Call {
        /// 呼び出し先のインスタンス。
        target: InstTarget,
        /// 呼び出し先の特殊化の `FuncId`。
        func: FuncId,
    },
    /// システムタスクのスコープの引数 (`SysArg::Scope`、`SysArgSlot::Scope`)。
    Scope(ScopeRef),
    /// システムタスクの信号の引数 (`SysArg::Sig`)。
    Sig(SigRef),
    /// 解決できなかった (elab が診断済み。エラボが成功した設計には現れない)。
    Unresolved,
}

/// 特殊化 1 個の番号の表 (T14b が作り、T14c が本体を作るときに引く)。
#[derive(Clone, Debug)]
pub struct SpecMap {
    /// elab の特殊化。
    pub elab_spec: SpecId,
    /// モジュール。
    pub module: ModuleId,
    /// 宣言 → 局所番号 (`DeclId` の添字。automatic、パラメータ、genvar は `None`)。
    pub decl_slots: Vec<Option<LocalSigId>>,
    /// 局所番号 → 出どころ (`LocalSigId` の添字。長さ = `n_slots`)。
    pub slots: Vec<SlotOrigin>,
    /// 規則 (1)・(2) の局所番号の数 (`slots[..n_decl_slots]` が宣言)。
    pub n_decl_slots: u32,
    /// 宣言の外側のサブルーチン (`DeclId` の添字。サブルーチンの外なら `None`)。
    pub decl_subr: Vec<Option<SubrId>>,
    /// 階層参照の位置 (`hier_sites` の添字) → 表し方。
    pub sites: Vec<SiteRes>,
    /// [`DrivePosId`] → 規則 (5) の葉 (構文、葉の番号)。
    pub parts: Vec<(DriveSrc, u32)>,
    /// `InstRefId` → 階層参照の位置 (`hier_sites` の添字)。長さ = `n_refs`。
    pub ref_sites: Vec<u32>,
    /// HIR のスコープ (`ScopeId` の添字) → MIR のスコープ。`scopes[0]` がモジュール (= `root_scope`)。
    pub scopes: Vec<MirScopeId>,
    /// 関数・タスク (`SubrId` の添字) → `FuncId`。
    pub subr_funcs: Vec<FuncId>,
}

impl SpecMap {
    /// 宣言 `d` の局所番号 (automatic・パラメータは `None`)。
    pub fn decl_slot(&self, d: DeclId) -> Option<LocalSigId> {
        self.decl_slots.get(d.index()).copied().flatten()
    }

    /// 局所番号の数。
    pub fn n_slots(&self) -> u32 {
        self.slots.len() as u32
    }

    /// `InstRefId` の数。
    pub fn n_refs(&self) -> u32 {
        self.ref_sites.len() as u32
    }

    /// 最上位のスコープ (モジュール)。
    pub fn root_scope(&self) -> MirScopeId {
        self.scopes[0]
    }

    /// 関数・タスクの `FuncId`。
    pub fn subr_func(&self, s: SubrId) -> FuncId {
        self.subr_funcs[s.index()]
    }

    /// 局所番号を 1 つ足す。
    pub(crate) fn push_slot(&mut self, o: SlotOrigin) -> LocalSigId {
        let id = LocalSigId::new(self.slots.len());
        self.slots.push(o);
        id
    }
}

/// スコープ `scope` の外側 (自分を含む) の最も内側のサブルーチン。
pub fn enclosing_subr(m: &ModuleDef, scope: svsim_sema::hir::ScopeId) -> Option<SubrId> {
    let mut cur = Some(scope);
    while let Some(s) = cur {
        let sc = &m.scopes[s];
        if let ScopeKind::Subr(x) = sc.kind {
            return Some(x);
        }
        cur = sc.parent;
    }
    None
}

/// 宣言が信号 (局所番号を持つもの) か: static な変数・ネット・名前付きイベント。
pub fn is_signal_decl(m: &ModuleDef, d: DeclId) -> bool {
    let x = &m.decls[d];
    matches!(x.kind, DeclKind::Var | DeclKind::Net(_) | DeclKind::Event)
        && x.lifetime == Lifetime::Static
}

/// 規則 (1)・(2) の番号を振る (局所番号の表の先頭部分)。戻り値は (`decl_slots`, `slots`, `decl_subr`)。
/// static でないサブルーチン (automatic) の中の宣言には番号を振らない。
pub fn number_decls(
    m: &ModuleDef,
) -> (
    Vec<Option<LocalSigId>>,
    Vec<SlotOrigin>,
    Vec<Option<SubrId>>,
) {
    let n = m.decls.len();
    let mut decl_slots = vec![None; n];
    let mut slots = Vec::new();
    let mut decl_subr = Vec::with_capacity(n);
    // サブルーチンごとの宣言 (宣言順)。
    let mut by_subr: Vec<Vec<DeclId>> = vec![Vec::new(); m.subrs.len()];
    for (d, x) in m.decls.iter_enumerated() {
        let s = enclosing_subr(m, x.scope);
        decl_subr.push(s);
        if !is_signal_decl(m, d) {
            continue;
        }
        match s {
            None => {
                decl_slots[d.index()] = Some(LocalSigId::new(slots.len()));
                slots.push(SlotOrigin::Decl(d));
            }
            Some(s) => by_subr[s.index()].push(d),
        }
    }
    for (s, sd) in m.subrs.iter_enumerated() {
        if sd.lifetime != Lifetime::Static {
            continue;
        }
        for &d in &by_subr[s.index()] {
            decl_slots[d.index()] = Some(LocalSigId::new(slots.len()));
            slots.push(SlotOrigin::Decl(d));
        }
    }
    (decl_slots, slots, decl_subr)
}

/// 式の葉のうち、信号を読むもの。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ReadLeaf {
    /// この特殊化の宣言 (`TExprKind::Signal`)。
    Decl(DeclId),
    /// 下向きの階層名 (`TExprKind::Hier` の HIR の式)。
    Hier(ExprId),
}

/// 型付きの式 `root` の中で値として読む信号の葉を、前順 (左から) に `f` に渡す。
///
/// `lvalue` なら `root` は書き込み先で、その中の名前そのものは読まず、添字・動的な部分選択の式だけを
/// 読む (`a[i] = …` の `i`。§10.3 の連続代入の感度、plan.md §5.2 の R-27)。関数呼び出しは引数だけを読む
/// (本体の中は含まない)。作業用の列でたどる (再帰しない)。
pub fn walk_reads(typed: &TypedModule, root: TExprId, lvalue: bool, f: &mut impl FnMut(ReadLeaf)) {
    let mut work: Vec<(TExprId, bool)> = vec![(root, lvalue)];
    while let Some((e, lv)) = work.pop() {
        let x = &typed.texprs[e];
        match &x.kind {
            TExprKind::Const(_) | TExprKind::Error => {}
            TExprKind::Signal(d) => {
                if !lv {
                    f(ReadLeaf::Decl(*d));
                }
            }
            TExprKind::Hier(h) => {
                if !lv {
                    f(ReadLeaf::Hier(*h));
                }
            }
            TExprKind::Unary { arg, .. }
            | TExprKind::LogNot { arg }
            | TExprKind::Reduce { arg, .. }
            | TExprKind::Conv { arg, .. } => work.push((*arg, lv)),
            TExprKind::MinTypMax { chosen } => work.push((*chosen, lv)),
            TExprKind::Binary { lhs, rhs, .. }
            | TExprKind::Compare { lhs, rhs, .. }
            | TExprKind::Logical { lhs, rhs, .. } => {
                work.push((*rhs, lv));
                work.push((*lhs, lv));
            }
            TExprKind::Shift { value, amount, .. } => {
                work.push((*amount, lv));
                work.push((*value, lv));
            }
            TExprKind::Pow { base, exp } => {
                work.push((*exp, lv));
                work.push((*base, lv));
            }
            TExprKind::Cond { c, t, e } => {
                work.push((*e, lv));
                work.push((*t, lv));
                work.push((*c, lv));
            }
            TExprKind::Concat(items) | TExprKind::Repl { items, .. } => {
                work.extend(items.iter().rev().map(|i| (*i, lv)));
            }
            TExprKind::Select { base, sel } => {
                match sel {
                    SelectKind::Elem { index } => work.push((*index, false)),
                    SelectKind::BitsDyn { lo, .. } => work.push((*lo, false)),
                    SelectKind::BitsConst { .. } => {}
                }
                work.push((*base, lv));
            }
            TExprKind::Call { callee, args } => {
                // 呼び出し先 (TCallee::Hier を含む) は読み出しではない。引数だけを読む。
                let _: &TCallee = callee;
                work.extend(args.iter().rev().map(|a| (*a, false)));
            }
            TExprKind::SysCall { args, .. } => {
                work.extend(args.iter().rev().flatten().map(|a| (*a, false)));
            }
        }
    }
}

// 番号付けの規則のテストは tests/design_slots.rs (実際のソースからエラボして確かめる)。
