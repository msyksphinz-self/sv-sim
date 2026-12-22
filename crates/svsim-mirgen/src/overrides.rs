//! 上書き (`force`/`release` と手続きの `assign`/`deassign`。IEEE 1800-2023 §10.6、M2 plan.md §5.1、M2-T14b)。
//!
//! # 文 (`start`・`end`)
//! 文ごとに上書きの位置 (`OverrideSite`) を `SpecInfo.overrides` に 1 つ足す。対象は局所番号と定数の選択だけ
//! (sema の `SM0126`)。右辺はその場で評価して `Inst::Force`/`Inst::ProcAssign` に渡す。右辺が信号を読むなら、右辺が
//! 変わるたびに書き直す追従の本体 (`ProcKind::Override`) を作る (本体は `crate::body::Job` の列で後から
//! `follow_body`)。信号を読まなければ作らない (m-18)。関数の中で読む信号は、連続代入と同じく感度に入らない。
//!
//! # 対象の信号 (`crate::nets::judge`・`mark`・`check`)
//! - 対象のネットは単位で管理し (§4.2 の 6)、対象と単位を共有する全部の信号を `StoreKind::Overridable` にする (V-90)。
//! - `force`/`release` の対象の変数に連続のドライバがあれば (SystemVerilog の形)、そのドライバも枠と単位にする。
//!   解放したときにドライバの値に戻すため (m-21)。
//! - 動かせない形は `UN0409` で止める (`check`)。

use std::collections::BTreeSet;

use svsim_common::diag::DiagSink;
use svsim_common::source::Span;
use svsim_common::{IndexVec, Interner};
use svsim_elab::{ElabDesign, NetDecl};
use svsim_mir::{
    ArgRange, BlockId, Inst, Operand, OverrideKind, OverrideSite, OverrideSiteId, Place, SensItem,
    SensList, SignalId, SignalInfo, SignalKind, StoreKind, Terminator, UnitId, VType,
};
use svsim_sema::hir::{DeclKind, ExprId, ProcContKind};

use crate::body::{Lw, reserve_follower};
use crate::codes;
use crate::design::err;
use crate::expr::{coerce, expr, lvalue, pin, ty_of};
use crate::nets::{Built, Judged, continuous};

fn mir_kind(k: ProcContKind) -> OverrideKind {
    match k {
        ProcContKind::Force => OverrideKind::Force,
        ProcContKind::Assign => OverrideKind::Assign,
    }
}

/// 対象 `lhs` の位置を作る。戻り値は番号と値の型 (対象の幅の和の符号なしの 4 値か、実数)。書けない形 (診断済み)
/// なら `None`。
fn site(lw: &mut Lw<'_, '_>, kind: ProcContKind, lhs: ExprId) -> Option<(OverrideSiteId, VType)> {
    let src = lw.src;
    let lv = lvalue(lw, src, src.typed.root(lhs)?);
    let mut targets = Vec::with_capacity(lv.parts.len());
    let mut args: Vec<Operand> = Vec::new();
    for (p, _) in &lv.parts {
        let Place::Sig(mut p) = *p else { return None };
        if let Some(r) = p.sel.elem {
            let start = args.len() as u32;
            args.extend_from_slice(r.get(&lw.b.args)?);
            p.sel.elem = Some(ArgRange::new(start, r.len));
        }
        targets.push(p);
    }
    let ty = match lv.ty {
        VType::Real => VType::Real,
        t => VType::int(t.width()?, false, true),
    };
    let id = lw.d.specs[lw.spec].overrides.push(OverrideSite {
        kind: mir_kind(kind),
        targets,
        args,
        body: None,
        sens: None,
        span: lw.b.span,
    });
    Some((id, ty))
}

/// 右辺の値 (型 `ty`)。
fn rhs_value(lw: &mut Lw<'_, '_>, rhs: ExprId, ty: VType) -> Option<Operand> {
    let src = lw.src;
    let r = src.typed.root(rhs)?;
    let v = expr(lw, src, r);
    let v = coerce(lw, v, ty_of(src, r), ty);
    Some(pin(lw, v, ty))
}

/// `force lhs = rhs;`・`assign lhs = rhs;`。
pub(crate) fn start(lw: &mut Lw<'_, '_>, kind: ProcContKind, lhs: ExprId, rhs: ExprId) {
    let Some((id, ty)) = site(lw, kind, lhs) else {
        return;
    };
    let Some(v) = rhs_value(lw, rhs, ty) else {
        return;
    };
    let mut items: Vec<SensItem> = Vec::new();
    if let Some(r) = lw.src.typed.root(rhs) {
        crate::event::reads_of(lw.src, r, &mut items);
    }
    items.sort_by_key(|i| i.slot);
    items.dedup();
    if !items.is_empty() {
        let sens = lw.d.sens.push(SensList { items });
        let body = reserve_follower(lw, id, rhs, ty);
        let s = &mut lw.d.specs[lw.spec].overrides[id];
        (s.body, s.sens) = (Some(body), Some(sens));
    }
    lw.b.push(match kind {
        ProcContKind::Force => Inst::Force { site: id, src: v },
        ProcContKind::Assign => Inst::ProcAssign { site: id, src: v },
    });
}

/// `release target;`・`deassign target;`。
pub(crate) fn end(lw: &mut Lw<'_, '_>, kind: ProcContKind, target: ExprId) {
    let Some((id, _)) = site(lw, kind, target) else {
        return;
    };
    lw.b.push(match kind {
        ProcContKind::Force => Inst::Release { site: id },
        ProcContKind::Assign => Inst::Deassign { site: id },
    });
}

/// 追従の本体: 入口は `WaitEvent` だけ → 右辺を評価 → `OverrideWrite` → 入口へ (MIR の `ProcKind::Override`)。
/// 終端は呼び出し側が [`Terminator::Jump`] で入口に戻す。
pub(crate) fn follow_body(lw: &mut Lw<'_, '_>, id: OverrideSiteId, rhs: ExprId, ty: VType) {
    let sens = lw.d.specs[lw.spec].overrides[id].sens;
    let Some(sens) = sens else { return };
    let resume: BlockId = lw.b.new_block();
    lw.b.term(Terminator::WaitEvent { sens, resume });
    lw.b.switch(resume);
    if let Some(v) = rhs_value(lw, rhs, ty) {
        lw.b.push(Inst::OverrideWrite { site: id, src: v });
    }
}

/// 上書きの対象の信号と、`force`/`release` の対象と単位を共有する信号を `Overridable` にする。
pub(crate) fn mark(
    elab: &ElabDesign,
    b: &Built,
    signals: &mut IndexVec<SignalId, SignalInfo>,
    sig_of: impl Fn(NetDecl) -> SignalId,
) {
    let mut set: BTreeSet<SignalId> = BTreeSet::new();
    // `set` にはほかの対象と単位を共有する信号も入るので、単位をたどったかは別に覚える。
    let mut followed: BTreeSet<SignalId> = BTreeSet::new();
    // 展開した単位。1 ビットに N 個の別名がつながり、それぞれが対象でも、メンバの表をたどるのは単位ごとに 1 回。
    let mut expanded: BTreeSet<UnitId> = BTreeSet::new();
    for o in &elab.drivers.overrides {
        let sig = sig_of((o.inst, o.decl));
        set.insert(sig);
        if o.kind == ProcContKind::Force && followed.insert(sig) {
            shared(b, signals, sig, &mut expanded, &mut set);
        }
    }
    for s in set {
        signals[s].store = StoreKind::Overridable;
    }
}

/// 信号 `sig` と単位を共有する信号を `set` に足す。`expanded` にある単位は展開済みなので飛ばす。
fn shared(
    b: &Built,
    signals: &IndexVec<SignalId, SignalInfo>,
    sig: SignalId,
    expanded: &mut BTreeSet<UnitId>,
    set: &mut BTreeSet<SignalId>,
) {
    let Some(net) = &signals[sig].net else {
        return;
    };
    for g in &b.table.sig_segs[net.segs.start as usize..net.segs.end as usize] {
        if !expanded.insert(g.unit) {
            continue;
        }
        let m = &b.table.units[g.unit].members;
        let ms = &b.table.members[m.start as usize..m.end as usize];
        set.extend(ms.iter().map(|m| m.sig));
    }
}

/// 動かせない対象を `UN0409` にして `false`。
///
/// - 静的なタスクの変数 (上書きできる信号の種類に入っていない)。
/// - 連続のドライバを持つ実数・2 値の変数の `force` (解決の単位は 4 値のビットだけ)。
///
/// 連続のドライバを持つ変数への手続きの `assign` は、elab が誤り (`EL0016`、§6.5) にしている。
pub(crate) fn check(
    elab: &ElabDesign,
    j: &Judged,
    signals: &IndexVec<SignalId, SignalInfo>,
    sig_of: impl Fn(NetDecl) -> SignalId,
    interner: &Interner,
    diags: &mut DiagSink,
) -> bool {
    let tab = &elab.drivers;
    let mut bad: BTreeSet<(Span, String)> = BTreeSet::new();
    for o in &tab.overrides {
        let decl = &elab.hir.modules[elab.spec_of(o.inst).module].decls[o.decl];
        if !matches!(decl.kind, DeclKind::Var) {
            continue;
        }
        let name = interner.resolve(decl.name);
        let s = &signals[sig_of((o.inst, o.decl))];
        let driven = tab.of(o.inst, o.decl).iter().any(continuous);
        let what = if s.kind == SignalKind::SubrStatic {
            "a variable of a static task or function"
        } else if driven && !j.is_var_unit((o.inst, o.decl)) {
            "a real or 2-state variable that has a continuous driver"
        } else {
            continue;
        };
        bad.insert((
            o.span,
            format!(
                "unsupported: a procedural continuous assignment to `{name}`, {what} (§10.6; \
                 planned for a later milestone)"
            ),
        ));
    }
    for (span, msg) in &bad {
        err(diags, codes::UN0409, *span, msg.clone());
    }
    bad.is_empty()
}
