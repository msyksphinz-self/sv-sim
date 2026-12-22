//! イベント制御 `@(...)`・`@*` と `wait` の下ろし方 (IEEE 1800-2023 §9.4.2、§9.4.3、plan.md §5.2 の B-2、
//! R-27、N-2、M1-T14c)。
//!
//! # `@(...)` (§9.4.2)
//! 1. **すべての項目が信号全体の直接参照** (`@(posedge clk or negedge rst_n)`、`@(a or b)`、`@ev`、
//!    下向きの階層名を含む): `WaitEvent` 1 つ。edge の判定は runtime が書き込みのときに行う。
//! 2. **それ以外** (`@(a + b)`、`@(posedge a[i])`、一部の項目だけが式の場合も含む): MIR のループ。
//!    ```text
//!    B0: o_k = e_k                                   ; Jump L
//!    L:  WaitEvent(sens = e_k に現れる全信号, Any)    -> W
//!    W:  n_k = e_k ; hit = OR_k match(edge_k, o_k, n_k) ; o_k = n_k ; Branch hit -> 次, else L
//!    ```
//!    `match` は [`MirOp::EdgeMatch`] (edge なしは `!==`、posedge/negedge は LSB の遷移)。実数の項目は
//!    `!=`。名前付きイベントを形 2 の項目と混ぜたもの (`@(e or v[1])`) は値を比べられないので M1 では
//!    `UN0407` (M3)。名前付きイベントと単純な信号だけの `@(e or a)` は形 1 で正しく扱う。
//!    同じ時刻の中ですぐ戻る変化は見逃しうる (V-42、M1-TP Q-10)。
//!
//! # `@*` (§9.4.2.2)
//! 文の中で読まれる信号 (関数の引数を含み関数の本体は含まない) と、左辺の添字・部分選択の式で読む信号
//! (R-27) の `SensList` (形 1)。[`crate::sens`] が集める。
//!
//! # `wait (c)` (§9.4.3)
//! `L: t = c; Branch t -> 次, else W (X/Z は偽); W: WaitEvent(sens(c)) -> L`。
//!
//! 感度が空になる `WaitEvent` (`wait (0)`、`@(1)` 等) は警告 `EL0404` (N-2。検証器のエラーではない)。

use svsim_mir::{
    BlockId, EdgeFilter, MirOp, Operand, SensId, SensItem, SensList, Terminator, VType,
};
use svsim_sema::hir::{Edge, EventItem, ExprId, StmtId};
use svsim_sema::typeck::{TExprId, TExprKind};

use crate::body::{DeclPlace, Lw, Src, emit_op};
use crate::codes;
use crate::expr::{BIT2, expr, int_const, set, to_temp, truth, ty_of};
use crate::slots::{ReadLeaf, walk_reads};

/// 式が信号全体の直接参照 (選択なし) ならその局所番号 (automatic 変数は `None`)。
pub(crate) fn whole_slot(src: Src<'_>, r: TExprId) -> Option<svsim_mir::LocalSigId> {
    match &src.typed.texprs[r].kind {
        TExprKind::Signal(d) => match src.decl(*d)? {
            DeclPlace::Sig(s) => Some(s),
            DeclPlace::Auto(_) => None,
        },
        TExprKind::Hier(e) => src.hier_slot(*e),
        _ => None,
    }
}

/// 読み出しの葉の局所番号 (automatic 変数は待てないので `None`。N-2)。
pub(crate) fn leaf_slot(src: Src<'_>, leaf: ReadLeaf) -> Option<svsim_mir::LocalSigId> {
    match leaf {
        ReadLeaf::Decl(d) => match src.decl(d)? {
            DeclPlace::Sig(s) => Some(s),
            DeclPlace::Auto(_) => None,
        },
        ReadLeaf::Hier(e) => src.hier_slot(e),
    }
}

/// 感度リストを表に足す (空なら警告)。
pub(crate) fn add_sens(lw: &mut Lw<'_, '_>, mut items: Vec<SensItem>) -> SensId {
    items.sort_by_key(|i| (i.slot, i.edge as u8));
    items.dedup();
    if items.is_empty() {
        let span = lw.b.span;
        lw.warn(
            codes::EL0404,
            span,
            "this event control or `wait` has no signal to wait for; the process waits forever \
             (§9.4.2)",
        );
    }
    lw.d.sens.push(SensList { items })
}

fn edge_of(e: Edge) -> EdgeFilter {
    match e {
        Edge::Any => EdgeFilter::Any,
        Edge::Pos => EdgeFilter::Pos,
        Edge::Neg => EdgeFilter::Neg,
    }
}

/// `WaitEvent` を出して再開のブロックに移る。
fn wait_on(lw: &mut Lw<'_, '_>, sens: SensId) -> BlockId {
    let r = lw.b.new_block();
    lw.b.term(Terminator::WaitEvent { sens, resume: r });
    lw.b.switch(r);
    r
}

/// 式 `r` で読む信号 (edge なし)。
pub(crate) fn reads_of(src: Src<'_>, r: TExprId, out: &mut Vec<SensItem>) {
    walk_reads(src.typed, r, false, &mut |leaf| {
        if let Some(slot) = leaf_slot(src, leaf) {
            out.push(SensItem {
                slot,
                edge: EdgeFilter::Any,
            });
        }
    });
}

/// `@(...)` (§9.4.2)。終わると再開 (一致) の後のブロックが今のブロック。
pub fn event_control(lw: &mut Lw<'_, '_>, items: &[EventItem]) {
    let src = lw.src;
    let roots: Vec<Option<TExprId>> = items.iter().map(|it| src.typed.root(it.expr)).collect();
    // 形 1。
    let direct: Option<Vec<SensItem>> = items
        .iter()
        .zip(&roots)
        .map(|(it, r)| {
            r.and_then(|r| whole_slot(src, r)).map(|slot| SensItem {
                slot,
                edge: edge_of(it.edge),
            })
        })
        .collect();
    if let Some(sitems) = direct {
        let s = add_sens(lw, sitems);
        wait_on(lw, s);
        return;
    }
    // 形 2。名前付きイベントは値を比べられないので、形 2 の項目と混ぜたものは M1 では未対応。
    if roots
        .iter()
        .flatten()
        .any(|r| ty_of(src, *r) == VType::Event)
    {
        let span = lw.b.span;
        lw.error(
            codes::UN0407,
            span,
            "unsupported: a named event together with an expression that is not a whole signal \
             in one event control (planned for M3)",
        );
        return;
    }
    // 項目ごとの前回値 (`roots` と同じ並び。型付きの木が無い項目は `None`)。
    let mut olds: Vec<Option<svsim_mir::TempId>> = Vec::with_capacity(items.len());
    let mut sitems = Vec::new();
    for r in &roots {
        let Some(r) = *r else {
            olds.push(None);
            continue;
        };
        let ty = ty_of(src, r);
        let v = expr(lw, src, r);
        olds.push(Some(to_temp_fresh(lw, v, ty)));
        reads_of(src, r, &mut sitems);
    }
    let l = lw.b.new_block();
    lw.b.goto(l);
    let s = add_sens(lw, sitems);
    wait_on(lw, s);
    let mut hit: Option<Operand> = None;
    for ((it, r), o) in items.iter().zip(&roots).zip(&olds) {
        let (Some(r), Some(o)) = (r, o) else { continue };
        let h = {
            {
                let ty = ty_of(src, *r);
                let v = expr(lw, src, *r);
                let n = to_temp_fresh(lw, v, ty);
                let h = if ty == VType::Real {
                    emit_op(lw, MirOp::Ne, &[Operand::Temp(*o), Operand::Temp(n)], BIT2)
                } else {
                    emit_op(
                        lw,
                        MirOp::EdgeMatch(edge_of(it.edge)),
                        &[Operand::Temp(*o), Operand::Temp(n)],
                        BIT2,
                    )
                };
                set(lw, svsim_mir::Place::Temp(*o), Operand::Temp(n), ty);
                h
            }
        };
        hit = Some(match hit {
            None => h,
            Some(p) => emit_op(lw, MirOp::Or, &[p, h], BIT2),
        });
    }
    let hit = hit.unwrap_or_else(|| int_const(lw, BIT2, 1));
    let next = lw.b.new_block();
    lw.b.term(Terminator::Branch {
        cond: hit,
        then_: next,
        else_: l,
        unknown: None,
    });
    lw.b.switch(next);
}

/// 新しい一時値に写す (前回値の置き場所は読み出しの一時値と共有しない)。
fn to_temp_fresh(lw: &mut Lw<'_, '_>, v: Operand, ty: VType) -> svsim_mir::TempId {
    match v {
        Operand::Temp(_) => {
            let t = lw.temp(ty);
            set(lw, svsim_mir::Place::Temp(t), v, ty);
            t
        }
        _ => to_temp(lw, v, ty),
    }
}

/// `@*` (§9.4.2.2)。`body` は制御する文。
pub fn implicit(lw: &mut Lw<'_, '_>, body: Option<StmtId>) {
    let items = match body {
        Some(b) => crate::sens::implicit_sens(lw.src, b),
        None => Vec::new(),
    };
    let s = add_sens(lw, items);
    wait_on(lw, s);
}

/// `wait (c)` (§9.4.3)。終わると条件が真になった後のブロックが今のブロック。
pub fn wait(lw: &mut Lw<'_, '_>, cond: ExprId) {
    let src = lw.src;
    let Some(r) = src.typed.root(cond) else {
        return;
    };
    let l = lw.b.new_block();
    lw.b.goto(l);
    let v = expr(lw, src, r);
    let t = truth(lw, v, ty_of(src, r));
    let (next, w) = (lw.b.new_block(), lw.b.new_block());
    lw.b.term(Terminator::Branch {
        cond: t,
        then_: next,
        else_: w,
        unknown: None,
    });
    lw.b.switch(w);
    let mut items = Vec::new();
    reads_of(src, r, &mut items);
    let s = add_sens(lw, items);
    lw.b.term(Terminator::WaitEvent { sens: s, resume: l });
    lw.b.switch(next);
}
