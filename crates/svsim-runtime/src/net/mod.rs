//! ネットの核: ドライバの枠・解決単位・遅延・強度の読み出し (IEEE 1800-2023 §6.6、§28.11〜§28.16、
//! `docs/milestones/M2/plan.md` §4、M2-T10)。
//!
//! 静的な表は MIR の [`svsim_mir::NetTable`]、状態はすべて `WordArena` (枠・メンバの 4 値、強度の面) と
//! `SchedState` (`ActiveItem`、[`delay::PendingTable`]、[`crate::override::OverrideTable`]) にある。
//!
//! # 流れ (plan §4.4)
//! ```text
//! RtCtx::store(枠) ─ store_slot ─ 書いたビットの範囲だけ slot_changed
//!    ├ 網の単位       → ActiveItem::Comp (switch::solve)
//!    ├ 遅延の無い単位 → resolve::resolve_unit_range → commit (メンバの 4 値 + 強度の面) → 読み手を起こす
//!    └ 遅延のある単位 → delay::schedule (慣性) → ActiveItem::Pending → delay::fire → commit
//! ```
//! 起こす順 (§4.4 の 5): 静的な感度のプロセス → ゲート → スイッチ網 → 動的な待ち合わせ
//! (`SchedState::notify_change`)。強度の面だけの変化 (R-2) は強度を読むゲートだけを起こす。
//!
//! - [`resolve`] — 単位の解決 (`Res4`/`Strength`)、trireg の電荷、メンバへの書き込みと通知
//! - [`delay`] — 遅延の選択 (Table 28-9、§10.3.3)、予約と慣性、trireg の減衰
//! - [`gate`]、[`switch`] — ゲートとスイッチ網 (M2-T11)

pub mod delay;
pub mod gate;
pub mod resolve;
pub mod switch;

use svsim_common::WordOffset;
use svsim_logic::strength::{DriveStrength, SVal, Strength};
use svsim_logic::{L64, Logic, words_for};
use svsim_mir::{
    DrvSlotId, MirDesign, ResKind, ResMode, SigSeg, SignalId, SignalKind, SlotFormat, StoreKind,
    VType,
};

use crate::codes;
use crate::ctx::{CtxMode, ResolvedPlace, RtCtx, RuntimeError, ValueRef, get_bits, write_value};
use crate::sched::ActiveItem;
use resolve::How;

/// ネットの処理の作業領域 (中身は呼び出しの間で空。容量だけを使い回す)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct NetScratch {
    /// ワード列。
    pub(crate) words: Vec<u64>,
    /// 強度付きの値。
    pub(crate) sv: Vec<SVal>,
}

/// まだ実装していない機能のエラー (`RT0010`。M2-T11/T12 が中身を書くまでのスタブ用)。
pub(crate) fn not_implemented(what: &str) -> RuntimeError {
    RuntimeError::Other {
        code: codes::RT0010,
        message: format!("not implemented in the runtime yet: {what}"),
    }
}

// ---------------------------------------------------------------------------------------------
// 強度の面 (1 ビット 1 バイト、1 ワードに 8 個。plan §3.1)
// ---------------------------------------------------------------------------------------------

/// 強度の面のワード列のビット `i` の値。
#[inline]
pub(crate) fn plane_get(plane: &[u64], i: u32) -> SVal {
    let raw = (plane[(i / 8) as usize] >> (i % 8 * 8)) as u8;
    // 面に書くのは `plane_set` だけなので、不正なバイトは無い。
    SVal::from_raw(raw).unwrap_or(SVal::HIZ)
}

/// 強度の面のワード列のビット `i` に書く。
#[inline]
pub(crate) fn plane_set(plane: &mut [u64], i: u32, v: SVal) {
    let sh = i % 8 * 8;
    let w = &mut plane[(i / 8) as usize];
    *w = (*w & !(0xffu64 << sh)) | (u64::from(v.to_raw()) << sh);
}

/// 強度の面のワード数。
#[inline]
pub(crate) fn plane_words(width: u32) -> u32 {
    width.div_ceil(8)
}

/// 強度付きの値の列 (幅 `vals.len()`) の 4 値 (`to_logic`) を、プレーン分離のワード列にする。
pub(crate) fn planar_of(vals: &[SVal], out: &mut Vec<u64>) {
    let nw = words_for(vals.len() as u32);
    out.clear();
    out.resize(2 * nw, 0);
    for (i, v) in vals.iter().enumerate() {
        let (a, b) = match v.to_logic() {
            Logic::L0 => (0u64, 0u64),
            Logic::L1 => (1, 0),
            Logic::Z => (0, 1),
            Logic::X => (1, 1),
        };
        out[i / 64] |= a << (i % 64);
        out[nw + i / 64] |= b << (i % 64);
    }
}

// ---------------------------------------------------------------------------------------------
// 信号のビットの場所と読み出し
// ---------------------------------------------------------------------------------------------

/// 信号 `sig` (配列なら要素 `elem`) の値の先頭のワードオフセット。範囲外の要素は `None`
/// (検証器を通った MIR では起きない)。
#[inline]
pub(crate) fn value_offset(
    design: &MirDesign,
    sig: SignalId,
    elem: Option<u64>,
) -> Option<WordOffset> {
    let st = &design.signals[sig].storage;
    match (&st.array, elem) {
        (Some(a), Some(e)) => a.elem_offset_linear(st.off, e),
        (Some(_), None) => None,
        (None, _) => Some(st.off),
    }
}

/// 信号 `sig` (の要素 `elem`) のビット `[bit_lo, bit_lo + width)` の書き込み先。
pub(crate) fn bit_place(
    design: &MirDesign,
    sig: SignalId,
    elem: Option<u64>,
    bit_lo: u32,
    width: u32,
) -> Option<ResolvedPlace> {
    Some(ResolvedPlace {
        sig,
        off: value_offset(design, sig, elem)?,
        bit_lo,
        width,
    })
}

/// 信号 `sig` (の要素 `elem`) のビット `[lo, lo + n)` (n ≤ 64) の 4 値。2 値の信号は b = 0。
pub(crate) fn read_bits(
    design: &MirDesign,
    arena: &svsim_common::WordArena,
    sig: SignalId,
    elem: Option<u64>,
    lo: u32,
    n: u32,
) -> L64 {
    let ty = design.signals[sig].ty;
    let VType::Int {
        width, four_state, ..
    } = ty
    else {
        return L64::all_x(n);
    };
    let Some(off) = value_offset(design, sig, elem) else {
        return L64::all_x(n);
    };
    let w = arena.slice(off, ty.storage_words());
    let (a, b) = w.split_at(words_for(width));
    L64::new(
        get_bits(a, lo, n),
        if four_state { get_bits(b, lo, n) } else { 0 },
    )
}

/// 信号 `sig` (の要素 `elem`) のビット `bit` の 4 値 (ゲートの入力・スイッチの制御。M2-T11 が使う)。
#[allow(dead_code)] // M2-T11 (gate.rs / switch.rs) が使う
pub(crate) fn read_logic(cx: &RtCtx<'_>, sig: SignalId, elem: Option<u64>, bit: u32) -> Logic {
    read_bits(cx.design, cx.arena, sig, elem, bit, 1).bit(0)
}

/// 信号 `sig` (の要素 `elem`) のビット `[lo, lo + w)` に掛かる、単位で管理する範囲 (昇順)。
/// `NetSigInfo::segs` は `(elem, sig_bit_lo)` の昇順で重ならないので二分探索で引く。
pub(crate) fn segs_overlapping(
    design: &MirDesign,
    sig: SignalId,
    elem: Option<u64>,
    lo: u32,
    w: u32,
) -> &[SigSeg] {
    let Some(net) = &design.signals[sig].net else {
        return &[];
    };
    let segs = design.nets.segs_of(&net.segs);
    let i = segs.partition_point(|g| (g.elem, g.sig_bit_lo + g.width) <= (elem, lo));
    let rest = &segs[i..];
    let n = rest.partition_point(|g| g.elem == elem && g.sig_bit_lo < lo + w);
    &rest[..n]
}

// ---------------------------------------------------------------------------------------------
// ドライバの枠
// ---------------------------------------------------------------------------------------------

/// ドライバの枠 `k` への 4 値の書き込み (`RtCtx::store` から。連続代入・ポート接続・4 値のゲート出力)。
///
/// 変化したら、書いたビットの範囲が属する単位の、その範囲だけを解く (§4.4 の 1、R-7)。
pub(crate) fn store_slot(
    cx: &mut RtCtx<'_>,
    k: DrvSlotId,
    dst: ResolvedPlace,
    src: ValueRef<'_>,
) -> Result<(), RuntimeError> {
    let design = cx.design;
    let slot = &design.nets.slots[k];
    let ty = design.signals[dst.sig].ty;
    let fw = ty.width().unwrap_or(0);
    if dst.bit_lo >= fw {
        return Ok(());
    }
    let w = dst.width.min(fw - dst.bit_lo);
    if w == 0 {
        return Ok(());
    }
    let (changed, _) = write_value(cx.arena, dst, ty, src, true);
    let changed = match slot.strength_off {
        // 強度の面を持つ枠に 4 値で書かれた場合は、面も静的な強度で合わせる。
        Some(off) => sync_slot_plane(cx, k, off, dst.bit_lo, w) || changed,
        None => changed,
    };
    if !changed || cx.mode == CtxMode::Init {
        return Ok(());
    }
    cx.vcd.changes.record(dst.sig);
    slot_changed(cx, k, dst.bit_lo, w)
}

/// 枠 `k` の強度の面の `[lo, lo + w)` を、枠の 4 値と静的な強度から作り直す。変化したら真。
fn sync_slot_plane(cx: &mut RtCtx<'_>, k: DrvSlotId, off: WordOffset, lo: u32, w: u32) -> bool {
    let design = cx.design;
    let slot = &design.nets.slots[k];
    let fw = design.signals[slot.sig].ty.width().unwrap_or(0);
    let mut changed = false;
    for i in lo..lo + w {
        let v = read_bits(design, cx.arena, slot.sig, None, i, 1).bit(0);
        let v = SVal::from_logic(v, slot.strength);
        let plane = cx.arena.slice_mut(off, plane_words(fw));
        if plane_get(plane, i) != v {
            plane_set(plane, i, v);
            changed = true;
        }
    }
    changed
}

/// 強度の枠 (`SlotFormat::Strength`) `k` のビット `bit` に強度付きの値を書く (bufif/notif/MOS/cmos の出力。
/// M2-T11 が使う)。強度だけの変化でも単位を解き直す (網なら `ActiveItem::Comp`。R-2)。
///
/// `SlotFormat::Value4` の枠なら `to_logic` の値を 4 値で書く。
#[allow(dead_code)] // M2-T11 (gate.rs) が使う
pub(crate) fn drive_slot_strength(
    cx: &mut RtCtx<'_>,
    k: DrvSlotId,
    bit: u32,
    v: SVal,
) -> Result<(), RuntimeError> {
    let design = cx.design;
    let slot = &design.nets.slots[k];
    let info = &design.signals[slot.sig];
    let dst = ResolvedPlace {
        sig: slot.sig,
        off: info.storage.off,
        bit_lo: bit,
        width: 1,
    };
    let (a, b) = match v.to_logic() {
        Logic::L0 => (0, 0),
        Logic::L1 => (1, 0),
        Logic::Z => (0, 1),
        Logic::X => (1, 1),
    };
    let words = [a, b];
    let src = ValueRef::new(VType::LOGIC1, &words);
    let (SlotFormat::Strength, Some(off)) = (slot.format, slot.strength_off) else {
        return store_slot(cx, k, dst, src);
    };
    let plane = cx
        .arena
        .slice_mut(off, plane_words(info.ty.width().unwrap_or(0)));
    if plane_get(plane, bit) == v {
        return Ok(());
    }
    plane_set(plane, bit, v);
    write_value(cx.arena, dst, info.ty, src, false);
    if cx.mode == CtxMode::Init {
        return Ok(());
    }
    cx.vcd.changes.record(dst.sig);
    slot_changed(cx, k, bit, 1)
}

/// 枠 `k` のビット `[lo, lo + w)` が変わった: そのビットの単位の、その範囲だけを解く (R-7)。
fn slot_changed(cx: &mut RtCtx<'_>, k: DrvSlotId, lo: u32, w: u32) -> Result<(), RuntimeError> {
    let design = cx.design;
    let slot = &design.nets.slots[k];
    for g in segs_overlapping(design, slot.target, slot.elem, lo, w) {
        // この枠が寄与しない単位 (枠のビットが常に Z の範囲) は解かない。
        let taps = design.nets.unit_taps(g.unit);
        let i = taps.partition_point(|t| t.slot < k);
        if taps.get(i).is_none_or(|t| t.slot != k) {
            continue;
        }
        let s = lo.max(g.sig_bit_lo);
        let e = (lo + w).min(g.sig_bit_lo + g.width);
        resolve::resolve_unit_range(
            cx,
            g.unit,
            g.unit_bit_lo + (s - g.sig_bit_lo),
            e - s,
            How::Event,
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// 初期化 (plan §4.12)
// ---------------------------------------------------------------------------------------------

/// 時刻 0 の前に、枠と全単位の初期値を作る (§4.12 の 1 と 3)。変化事象を起こさない (`cx` は
/// [`CtxMode::Init`])。`tri0`/`supply*`/`pullup` の値がプロセスの開始前に入る (V-118)。
///
/// 枠の 4 値は `MirDesign::init` が入れてある (プロセス・ゲートのドライバは X、ドライバが書かないビットは
/// Z)。定数の枠 (`DriverSlot::constant`) と強度の面は runtime が作る。
pub(crate) fn initialize(cx: &mut RtCtx<'_>) -> Result<(), RuntimeError> {
    let design = cx.design;
    let nets = &design.nets;
    debug_assert_eq!(cx.mode, CtxMode::Init);
    for (k, slot) in nets.slots.iter_enumerated() {
        let info = &design.signals[slot.sig];
        if let Some(c) = slot.constant {
            let src = design.consts.words(c);
            let w = cx
                .arena
                .slice_mut(info.storage.off, info.ty.storage_words());
            let n = w.len().min(src.len());
            w[..n].copy_from_slice(&src[..n]);
        }
        if let Some(off) = slot.strength_off {
            sync_slot_plane(cx, k, off, 0, info.ty.width().unwrap_or(0));
        }
    }
    // 直前の値 (trireg の電荷は X。§4.7)。強度の面は 0 埋めのままだと Su0 と読めるので必ず埋める。
    for (u, unit) in nets.units.iter_enumerated() {
        let start = match unit.kind {
            ResKind::Trireg { charge } => resolve::charge_of(Logic::X, charge),
            _ => SVal::HIZ,
        };
        if let Some(off) = unit.strength_off {
            let plane = cx.arena.slice_mut(off, plane_words(unit.width));
            for i in 0..unit.width {
                plane_set(plane, i, start);
            }
        }
        if matches!(unit.kind, ResKind::Trireg { .. }) {
            let nw = words_for(unit.width);
            let mut x = vec![0u64; 2 * nw];
            crate::frame::fill_x(&mut x, unit.width);
            resolve::write_members(cx, u, 0, unit.width, &x)?;
        }
    }
    for (u, unit) in nets.units.iter_enumerated() {
        if unit.comp.is_none() {
            resolve::resolve_unit_range(cx, u, 0, unit.width, How::Init)?;
        }
    }
    for c in nets.comps.indices() {
        switch::solve(cx, c)?;
    }
    Ok(())
}

/// Active から取り出したスレッド以外の要素を実行する (§4.4 の 3)。
pub(crate) fn run_item(cx: &mut RtCtx<'_>, item: ActiveItem) -> Result<(), RuntimeError> {
    match item {
        ActiveItem::Gate(g) => gate::eval(cx, g),
        ActiveItem::Comp(c) => switch::solve(cx, c),
        ActiveItem::Pending { id, generation } => delay::fire(cx, id, generation),
        ActiveItem::Thread { .. } => {
            debug_assert!(false, "threads are run by the backend");
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 強度の読み出し (plan §3.4、§7)
// ---------------------------------------------------------------------------------------------

/// [`RtCtx::strength_of`] の中身。
pub(crate) fn strength_of(cx: &RtCtx<'_>, sig: SignalId, elem: Option<u64>, bit: u32) -> SVal {
    let design = cx.design;
    let info = &design.signals[sig];
    if info.store == StoreKind::Overridable
        && let Some(v) = crate::r#override::strength_at(cx, sig, elem, bit)
    {
        return v;
    }
    let v = read_bits(design, cx.arena, sig, elem, bit, 1).bit(0);
    if info.kind == SignalKind::DriverSlot {
        let StoreKind::DriverSlot(k) = info.store else {
            return SVal::from_logic(v, DriveStrength::STRONG);
        };
        let slot = &design.nets.slots[k];
        return match slot.strength_off {
            Some(off) => plane_get(
                cx.arena
                    .slice(off, plane_words(info.ty.width().unwrap_or(0))),
                bit,
            ),
            None => SVal::from_logic(v, slot.strength),
        };
    }
    let Some(g) = segs_overlapping(design, sig, elem, bit, 1).first() else {
        // 単位でないネットと変数: 「4 値 + strong」(z は HiZ)。
        return SVal::from_logic(v, DriveStrength::STRONG);
    };
    let ub = g.unit_bit_lo + (bit - g.sig_bit_lo);
    let unit = &design.nets.units[g.unit];
    match (unit.mode, unit.strength_off) {
        (_, Some(off)) => plane_get(cx.arena.slice(off, plane_words(unit.width)), ub),
        (ResMode::Res4 { s }, None) => {
            // 「4 値 + s」。ただしtri0/tri1 で全ドライバが z のビットは暗黙の pull。
            // (trireg の単位は常に `Strength` なので、上の強度の面から読む。)
            let z = || resolve::drivers4(design, cx.arena, g.unit, ub, 1).bit(0) == Logic::Z;
            let s = match unit.kind {
                ResKind::Tri0 | ResKind::Tri1 if z() => Strength::Pull,
                _ => s,
            };
            SVal::from_logic(v, DriveStrength::uniform(s))
        }
        (ResMode::Strength, None) => SVal::from_logic(v, DriveStrength::STRONG),
    }
}

#[cfg(test)]
#[path = "../../tests/net_common/mod.rs"]
mod net_common;

#[cfg(test)]
mod tests;

/// 単体テスト用: 信号 1 個だけの設計。
#[cfg(test)]
pub(crate) fn empty_design() -> MirDesign {
    use net_common::{L1, Spec, common::build};
    build(&Spec::default().var(L1))
}
