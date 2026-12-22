//! 遅延の選択、予約と慣性、trireg の減衰 (IEEE 1800-2023 §10.3.3、§28.16、Table 28-9 (記憶)、
//! `docs/milestones/M2/plan.md` §4.7、§4.11、§5.4。M2-T10)。
//!
//! # 予約の表
//! ドライバ (遅延付きの連続代入の葉、ゲートの出力、単位のネットの遅延、単位の減衰) ごとに鍵
//! (`PendingKey`) を 1 つ持ち、予約中の更新は鍵ごとに高々 1 つ (`Pending`)。予約は未来のスロットに
//! `ActiveItem::Pending { id, generation }` を入れ、取り消しは世代を進めるだけ (古い要素は取り出したときに
//! 世代の不一致で捨てる)。取り消した要素だけが残ったスロットは実行しない (`SchedState::next_slot_time`)。
//! 未来のスロットに残る取り消した要素は、スロットごとに半分を超えたら詰める
//! (`SchedState::note_stale_pending`)。
//!
//! # 慣性遅延 (R-1)
//! 新しい値を評価したら (`schedule`):
//! 1. 予約中の値と同じなら何もしない (予約の時刻を動かさない) [要VCS確認 V-115]。
//! 2. 違えば予約を取り消し、今の出力の値と違うときだけ `now + 遅延` に予約し直す [要VCS確認 V-99]。
//!
//! 選ばれた遅延が 0 なら、予約せずその場で反映する (m-9 (a))。全部 0 の遅延は「遅延なし」と同じ。
//!
//! **期限が今の時刻の予約は、同じ時刻の再評価の前に必ず反映する** (`flush_due`。マネージャ決定 2026-12-22)。
//! 予約の要素と再評価のどちらが先に Active から取り出されても結果が同じになり、幅が遅延とちょうど同じ
//! パルスは通る (消えるのは「遅延より短いパルス」だけ。[要VCS確認 V-99])。
//!
//! # ネットの遅延
//! 単位の予約は単位の全ビットの値を持つ。書いたビットの範囲だけを解き、残りのビットは「最後に評価した値」
//! (予約中ならその値、無ければ今の値) を使う。
//!
//! 遅延の選択 (rise/fall/turnoff) と予約は**単位ごと**。スカラの規則 (Table 28-9) かベクタの規則 (§10.3.3) か
//! は、単位の幅ではなくメンバの信号の宣言の幅 (1 ならスカラ) で決める。`inout` の部分接続や `tran` のために
//! ベクタのネットが複数の単位に分かれると、単位ごとに選んだ遅延が、ベクタ全体の値で 1 つ選んだ遅延と違いうる
//! (例: `wire #(2, 5) [7:0] w` が 4 ビットずつの単位に分かれ、下半分だけ全部 0 になると、下半分は fall、
//! 全体で選べば rise) [要VCS確認 V-99]。

use std::collections::BTreeMap;

use svsim_common::{IndexVec, define_index};
use svsim_logic::strength::SVal;
use svsim_logic::{L64, Logic, words_for};
use svsim_mir::{DelaySpec, GateId, NetUnit, ResKind, ResMode, SignalId, UnitId, VType};

use super::resolve::{self, charge_of, patch_planar};
use super::{gate, planar_of, plane_get, plane_set, plane_words, read_bits, switch};
use crate::ctx::{CtxMode, ResolvedPlace, RtCtx, RuntimeError, ValueRef, get_bits};
use crate::sched::{ActiveItem, SimTime, wake_time};

define_index! {
    /// 予約の枠 (`PendingTable` の添字)。鍵ごとに 1 つで、使い回さない。
    pub struct PendingId;
}

// ---------------------------------------------------------------------------------------------
// 遅延の選択
// ---------------------------------------------------------------------------------------------

/// z への遷移の遅延 (§28.16 (記憶)): 3 番目の値、無ければ rise と fall の小さい方。
fn turnoff(d: &DelaySpec) -> u64 {
    d.turnoff.unwrap_or(d.rise.min(d.fall))
}

/// スカラ (ゲートの出力、1 ビットの連続代入、スカラのネットの遅延) の遅延 (Table 28-9、記憶)。
///
/// 新しい値が 0 → fall、1 → rise、z → turnoff (無ければ `min(rise, fall)`)、
/// x → `min(rise, fall, turnoff)`。[要VCS確認 V-101]
pub fn select_delay_scalar(d: &DelaySpec, new: Logic) -> u64 {
    match new {
        Logic::L0 => d.fall,
        Logic::L1 => d.rise,
        Logic::Z => turnoff(d),
        Logic::X => d.rise.min(d.fall).min(turnoff(d)),
    }
}

/// ベクタの連続代入・ベクタのネットの遅延 (§10.3.3、記憶。R-1): 非 0 → 0 (全ビット 0) なら fall、
/// 全ビット z へなら turnoff、それ以外 (x を含む) は rise。[要VCS確認 V-99]
///
/// 「非 0」は全ビット 0 でないこと (x・z を含む値も非 0。Q-9 の暫定)。4 値の整数以外 (実数・2 値) は
/// ワード列が全部 0 かどうかで同じ規則を当てはめる。
pub fn select_delay_vector(d: &DelaySpec, old: ValueRef<'_>, new: ValueRef<'_>) -> u64 {
    let zero = |v: ValueRef<'_>| v.words.iter().all(|&w| w == 0);
    let all_z = new.logic().is_some_and(|v| {
        let w = v.width();
        let (a, b) = new.words.split_at(words_for(w));
        (0..w).step_by(64).all(|i| {
            let n = (w - i).min(64);
            get_bits(a, i, n) == 0 && get_bits(b, i, n) == L64::filled(Logic::Z, n).b
        })
    });
    if zero(new) && !zero(old) {
        d.fall
    } else if all_z {
        turnoff(d)
    } else {
        d.rise
    }
}

// ---------------------------------------------------------------------------------------------
// 予約の表
// ---------------------------------------------------------------------------------------------

/// 予約の鍵 (plan §4.11)。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum PendingKey {
    /// 遅延付きの連続代入の葉 (`Inst::DriveDelayed`) の書き込み先。同じネットの別々の部分代入を区別する。
    Place {
        /// 信号。
        sig: SignalId,
        /// 値の先頭のワードオフセット。
        off: u32,
        /// ビット範囲の先頭。
        bit_lo: u32,
        /// ビット範囲の幅。
        width: u32,
    },
    /// ゲートの出力。
    Gate(GateId),
    /// 単位のネットの遅延。
    Unit(UnitId),
    /// trireg の単位の減衰。
    Decay(UnitId),
}

/// 予約 1 つ。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pending {
    /// 鍵。
    pub key: PendingKey,
    /// 世代 (取り消し・反映のたびに 1 進む)。
    pub generation: u64,
    /// 予約の時刻 (`None` は予約なし)。時刻が溢れて起きない予約 (N-14) は `Some(SimTime::MAX)`。
    pub time: Option<SimTime>,
    /// 値の型 (`Place` の書き込みに使う)。
    pub ty: VType,
    /// 値のワード列 (予約が無ければ空)。形は鍵による: `Place` は `ty` の値、`Gate` は `SVal` の 1 バイト、
    /// `Unit` は `Res4` ならプレーン分離の 4 値・`Strength` なら強度の面、`Decay` はビットごとの期限
    /// (`u64::MAX` = 駆動されている、0 = 減衰済み、ほかは時刻。予約が無くても持つ)。
    pub words: Vec<u64>,
}

/// 減衰の期限: 駆動されている (保持の状態でない)。
const DRIVEN: u64 = u64::MAX;
/// 減衰の期限: 保持の状態で、もう減衰した (か、時刻 0 の前から保持していて減衰しない)。
/// 期限の時刻は必ず 1 以上なので 0 と重ならない。
const SETTLED: u64 = 0;

/// 予約の表 (`SchedState` の一部)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct PendingTable {
    slots: IndexVec<PendingId, Pending>,
    by_key: BTreeMap<PendingKey, PendingId>,
}

impl PendingTable {
    /// 予約中の更新の数。
    pub fn live(&self) -> usize {
        self.slots.iter().filter(|p| p.time.is_some()).count()
    }

    /// 鍵の予約の枠 (一度も使っていなければ `None`)。
    pub fn get(&self, key: PendingKey) -> Option<&Pending> {
        self.by_key.get(&key).map(|&id| &self.slots[id])
    }

    /// `ActiveItem::Pending { id, generation }` がまだ有効か。
    pub(crate) fn is_live(&self, id: PendingId, generation: u64) -> bool {
        self.slots
            .get(id)
            .is_some_and(|p| p.time.is_some() && p.generation == generation)
    }

    /// 鍵の枠 (無ければ作る)。
    fn slot_for(&mut self, key: PendingKey) -> PendingId {
        *self.by_key.entry(key).or_insert_with(|| {
            self.slots.push(Pending {
                key,
                generation: 0,
                time: None,
                ty: VType::LOGIC1,
                words: Vec::new(),
            })
        })
    }

    /// 予約中の値。
    fn active_words(&self, key: PendingKey) -> Option<&[u64]> {
        self.get(key)
            .filter(|p| p.time.is_some())
            .map(|p| &p.words[..])
    }

    /// 予約を取り消し、予約していた時刻を返す (未来のスロットに残る要素は [`cancel`] が数える)。
    fn cancel(&mut self, key: PendingKey) -> Option<SimTime> {
        let p = &mut self.slots[*self.by_key.get(&key)?];
        let t = p.time.take()?;
        p.generation += 1;
        p.words.clear();
        Some(t)
    }

    /// 内容ハッシュ (m-17) に入れるワード列を足す (鍵の順)。
    pub(crate) fn digest(&self, out: &mut Vec<u64>) {
        for (key, &id) in &self.by_key {
            let p = &self.slots[id];
            if p.time.is_none() && p.words.is_empty() {
                continue;
            }
            match *key {
                PendingKey::Place {
                    sig,
                    off,
                    bit_lo,
                    width,
                } => out.extend([1, sig.as_u32(), off, bit_lo, width].map(u64::from)),
                PendingKey::Gate(g) => out.extend([2, u64::from(g.as_u32())]),
                PendingKey::Unit(u) => out.extend([3, u64::from(u.as_u32())]),
                PendingKey::Decay(u) => out.extend([4, u64::from(u.as_u32())]),
            }
            out.push(u64::from(p.time.is_some()));
            out.push(p.time.unwrap_or(0));
            out.push(p.words.len() as u64);
            out.extend(&p.words);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 予約
// ---------------------------------------------------------------------------------------------

/// 鍵 `key` の予約を取り消す。
fn cancel(cx: &mut RtCtx<'_>, key: PendingKey) {
    if let Some(t) = cx.sched.pending.cancel(key) {
        cx.sched.note_stale_pending(t);
    }
}

/// 鍵 `key` の予約の期限が今の時刻なら、ここで反映する (残った `ActiveItem::Pending` は世代の不一致で
/// 捨てられる)。ドライバを評価し直すときは、**今の値を読む前に**呼ぶ (モジュールの doc)。
///
/// 網の単位の減衰には使わない ([`flush_unit`]、[`flush_net_unit`])。
pub(crate) fn flush_due(cx: &mut RtCtx<'_>, key: PendingKey) -> Result<(), RuntimeError> {
    match due(cx, key) {
        Some(id) => fire_slot(cx, id),
        None => Ok(()),
    }
}

/// 鍵 `key` の予約の期限が今の時刻なら、その枠。
fn due(cx: &RtCtx<'_>, key: PendingKey) -> Option<PendingId> {
    let table = &cx.sched.pending;
    let id = *table.by_key.get(&key)?;
    table.slots[id]
        .time
        .is_some_and(|t| t <= cx.sched.now)
        .then_some(id)
}

/// 単位 `u` の減衰とネットの遅延の、期限が今の時刻の予約を反映する ([`flush_due`])。網の単位の減衰なら網を解く。
pub(crate) fn flush_unit(cx: &mut RtCtx<'_>, u: UnitId) -> Result<(), RuntimeError> {
    let unit = &cx.design.nets.units[u];
    if unit.decay.is_some() {
        match unit.comp {
            Some(c) if due(cx, PendingKey::Decay(u)).is_some() => {
                switch::solve(cx, c)?;
            }
            Some(_) => {}
            None => flush_due(cx, PendingKey::Decay(u))?,
        }
    }
    if unit.delay.is_some() {
        flush_due(cx, PendingKey::Unit(u))?;
    }
    Ok(())
}

/// 網の単位 `u` の、期限が今の時刻の予約を反映する (`switch::solve` の最初)。減衰は x を**書かずに**、減衰した
/// ビットを返す: 網を解く側が電荷を x とみなして解き、最後の値だけを書く。
pub(crate) fn flush_net_unit(cx: &mut RtCtx<'_>, u: UnitId) -> Result<Vec<u32>, RuntimeError> {
    let unit = &cx.design.nets.units[u];
    let mut fired = Vec::new();
    if unit.decay.is_some()
        && let Some(id) = due(cx, PendingKey::Decay(u))
    {
        fired = settle_decay(cx, id);
        // 同じ時刻のネットの遅延の予約は、減衰したビットを書かない (今の値のままにする)。
        let table = &mut cx.sched.pending;
        if let Some(&pid) = table.by_key.get(&PendingKey::Unit(u))
            && let Some(off) = unit.strength_off
            && table.slots[pid].time.is_some()
        {
            let plane = cx.arena.slice(off, plane_words(unit.width));
            for &b in &fired {
                plane_set(&mut table.slots[pid].words, b, plane_get(plane, b));
            }
        }
    }
    if unit.delay.is_some() {
        flush_due(cx, PendingKey::Unit(u))?;
    }
    Ok(fired)
}

/// 鍵 `key` のドライバの新しい値 `new` を評価した (慣性遅延。モジュールの doc)。
///
/// 呼ぶ側は、`new` と今の出力を求める前に [`flush_due`] を呼んでおくこと。
///
/// `same_as_output` は「新しい値が今の出力の値と同じか」。真を返したら、選ばれた遅延が 0 なので
/// **呼ぶ側がその場で反映する** (予約はしていない)。
pub(crate) fn schedule(
    cx: &mut RtCtx<'_>,
    key: PendingKey,
    ty: VType,
    new: &[u64],
    same_as_output: bool,
    delay: u64,
) -> bool {
    if cx.sched.pending.active_words(key) == Some(new) {
        return false;
    }
    cancel(cx, key);
    if same_as_output {
        return false;
    }
    if delay == 0 {
        return true;
    }
    let at = wake_time(cx.sched.now, delay);
    let id = cx.sched.pending.slot_for(key);
    let p = &mut cx.sched.pending.slots[id];
    p.ty = ty;
    p.words.clear();
    p.words.extend_from_slice(new);
    p.time = Some(at.unwrap_or(SimTime::MAX));
    let generation = p.generation;
    match at {
        Some(t) => cx
            .sched
            .schedule_item_at(ActiveItem::Pending { id, generation }, t),
        // 時刻が溢れたら起きない (N-14)。「最後に評価した値」としては残す。
        None => cx.warn_time_overflow(delay),
    }
    false
}

/// ゲート `g` の出力の新しい値 `new` (今の出力は `current`) を、遅延 `spec` で予約する (§28.16。M2-T11 が
/// 使う)。真を返したら呼ぶ側がその場で [`gate::commit`] する (遅延 0)。
pub(crate) fn schedule_gate(
    cx: &mut RtCtx<'_>,
    g: GateId,
    spec: &DelaySpec,
    new: SVal,
    current: SVal,
) -> bool {
    let delay = select_delay_scalar(spec, new.to_logic());
    schedule(
        cx,
        PendingKey::Gate(g),
        VType::LOGIC1,
        &[u64::from(new.to_raw())],
        new == current,
        delay,
    )
}

/// [`RtCtx::drive_delayed`] の中身 (§10.3.3、plan §5.4)。
pub(crate) fn drive_delayed(
    cx: &mut RtCtx<'_>,
    dst: ResolvedPlace,
    src: ValueRef<'_>,
    delays: &[u64],
) -> Result<(), RuntimeError> {
    if cx.mode == CtxMode::Postponed {
        return Err(RuntimeError::PostponedStore { sig: dst.sig });
    }
    let (rise, fall, off) = match *delays {
        [] => (0, 0, None),
        [d] => (d, d, None),
        [r, f] => (r, f, None),
        [r, f, t, ..] => (r, f, Some(t)),
    };
    let spec = DelaySpec {
        rise,
        fall,
        turnoff: off,
    };
    let key = PendingKey::Place {
        sig: dst.sig,
        off: dst.off.0,
        bit_lo: dst.bit_lo,
        width: dst.width,
    };
    flush_due(cx, key)?;
    if cx.mode == CtxMode::Init || spec.is_zero() {
        // 遅延 0 は遅延なしと同じ (m-9 (a))。遅延の式の値は変わりうるので、前の予約は取り消す。
        cancel(cx, key);
        return cx.store(dst, src);
    }
    let ty = cx.design.signals[dst.sig].ty;
    let cur = cx.arena.slice(dst.off, ty.storage_words());
    let (vty, new, old) = match ty {
        VType::Int {
            width: fw,
            four_state,
            ..
        } => {
            if dst.bit_lo >= fw {
                return Ok(());
            }
            let w = dst.width.min(fw - dst.bit_lo);
            if w == 0 {
                return Ok(());
            }
            let (ca, cb) = cur.split_at(words_for(fw));
            let old = take_bits(ca, cb, dst.bit_lo, w);
            let snw = words_for(src.ty.width().unwrap_or(64)).min(src.words.len());
            let (sa, sb) = src.words.split_at(snw);
            let mut new = take_bits(sa, sb, 0, w);
            if !four_state {
                // 2 値の変数には X/Z が 0 で入る (§6.11.2)。
                let (a, b) = new.split_at_mut(words_for(w));
                for (a, b) in a.iter_mut().zip(b) {
                    *a &= !*b;
                    *b = 0;
                }
            }
            (VType::int(w, false, true), new, old)
        }
        _ => (ty, src.words.to_vec(), cur.to_vec()),
    };
    // 1 ビットの葉はスカラの規則 (Table 28-9)、ほかはベクタの規則 (§10.3.3)。
    let delay = match vty.width() {
        Some(1) => select_delay_scalar(&spec, L64::new(new[0], new[1]).bit(0)),
        _ => select_delay_vector(&spec, ValueRef::new(vty, &old), ValueRef::new(vty, &new)),
    };
    if schedule(cx, key, vty, &new, new == old, delay) {
        return cx.store(dst, ValueRef::new(vty, &new));
    }
    Ok(())
}

/// プレーン `a`・`b` のビット `[lo, lo + w)` をプレーン分離のワード列にする (スライスの外は 0)。
fn take_bits(a: &[u64], b: &[u64], lo: u32, w: u32) -> Vec<u64> {
    let nw = words_for(w);
    let mut out = vec![0u64; 2 * nw];
    for i in 0..nw {
        let at = 64 * i as u32;
        let n = (w - at).min(64);
        out[i] = get_bits(a, lo + at, n);
        out[nw + i] = get_bits(b, lo + at, n);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// ネットの遅延
// ---------------------------------------------------------------------------------------------

/// 単位のネットの遅延を選ぶ (単位ごと。モジュールの doc)。メンバの信号の宣言の幅が 1 なら Table 28-9、
/// 2 以上なら §10.3.3 の規則を単位の値 (プレーン分離の 4 値) に当てはめる。
fn select_unit_delay(cx: &RtCtx<'_>, u: UnitId, old: &[u64], new: &[u64]) -> u64 {
    let design = cx.design;
    let unit = &design.nets.units[u];
    let Some(d) = unit.delay else { return 0 };
    let net = design.nets.unit_members(u)[0].sig;
    if design.signals[net].ty.width() == Some(1) {
        return select_delay_scalar(&d, L64::new(new[0], new[1]).bit(0));
    }
    let ty = VType::int(unit.width, false, true);
    select_delay_vector(&d, ValueRef::new(ty, old), ValueRef::new(ty, new))
}

/// `Res4` の単位の今の値 (最初のメンバの 4 値)。
fn current4(cx: &RtCtx<'_>, u: UnitId) -> Vec<u64> {
    let design = cx.design;
    let w = design.nets.units[u].width;
    let m = &design.nets.unit_members(u)[0];
    let nw = words_for(w);
    let mut out = vec![0u64; 2 * nw];
    for i in 0..nw {
        let at = 64 * i as u32;
        let n = (w - at).min(64);
        let v = read_bits(design, cx.arena, m.sig, m.elem, m.bit_lo + at, n);
        out[i] = v.a;
        out[nw + i] = v.b;
    }
    out
}

/// 強度の面 (幅 `w`) を値の列にする。
fn unpack(plane: &[u64], w: u32) -> Vec<SVal> {
    (0..w).map(|i| plane_get(plane, i)).collect()
}

/// 強度の面 (幅 `w`) の 4 値。
fn plane_planar(plane: &[u64], w: u32) -> Vec<u64> {
    let mut out = Vec::new();
    planar_of(&unpack(plane, w), &mut out);
    out
}

/// `Res4` の単位のビット `[lo, lo + w)` の新しい解決の値をネットの遅延で予約する (§4.11)。
pub(crate) fn schedule_unit4(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    w: u32,
    words: &[u64],
) -> Result<(), RuntimeError> {
    let width = cx.design.nets.units[u].width;
    let key = PendingKey::Unit(u);
    let cur = current4(cx, u);
    let mut full = match cx.sched.pending.active_words(key) {
        Some(p) => p.to_vec(),
        None => cur.clone(),
    };
    patch_planar(&mut full, width, lo, w, words);
    let delay = select_unit_delay(cx, u, &cur, &full);
    if schedule(cx, key, VType::LOGIC1, &full, full == cur, delay) {
        return resolve::commit4(cx, u, 0, width, &full);
    }
    Ok(())
}

/// 強度の単位のビット `[lo, lo + vals.len())` の新しい解決の値をネットの遅延で予約する (§4.11)。
/// 強度だけの変化も遅延する。
pub(crate) fn schedule_unit_strength(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    vals: &[SVal],
) -> Result<(), RuntimeError> {
    let unit = &cx.design.nets.units[u];
    let width = unit.width;
    let off = unit
        .strength_off
        .expect("a Strength unit has a strength plane (verified MIR)");
    let key = PendingKey::Unit(u);
    let cur = cx.arena.slice(off, plane_words(width)).to_vec();
    let mut full = match cx.sched.pending.active_words(key) {
        Some(p) => p.to_vec(),
        None => cur.clone(),
    };
    for (i, &v) in (lo..).zip(vals) {
        plane_set(&mut full, i, v);
    }
    let old4 = plane_planar(&cur, width);
    let new4 = plane_planar(&full, width);
    let delay = select_unit_delay(cx, u, &old4, &new4);
    if schedule(cx, key, VType::LOGIC1, &full, full == cur, delay) {
        return resolve::commit_strength(cx, u, 0, &unpack(&full, width));
    }
    Ok(())
}

/// 強度の単位 `u` のビット `[lo, lo + vals.len())` に、遅延を使わずに `vals` を書いた (`release`。plan M2 §4.9.6)。
/// 予約中の値があれば、そのビットを同じ値に直す (古い値に戻らないように)。書くことが無くなった予約は取り消す。
pub(crate) fn amend_unit(cx: &mut RtCtx<'_>, u: UnitId, lo: u32, vals: &[SVal]) {
    let unit = &cx.design.nets.units[u];
    let key = PendingKey::Unit(u);
    let table = &mut cx.sched.pending;
    let Some(&id) = table.by_key.get(&key) else {
        return;
    };
    let p = &mut table.slots[id];
    let (Some(_), Some(off)) = (p.time, unit.strength_off) else {
        return;
    };
    for (i, &v) in (lo..).zip(vals) {
        plane_set(&mut p.words, i, v);
    }
    if p.words == cx.arena.slice(off, plane_words(unit.width)) {
        cancel(cx, key);
    }
}

// ---------------------------------------------------------------------------------------------
// trireg の減衰 (§28.16.2 (記憶)、plan §4.7。[要VCS確認 V-84])
// ---------------------------------------------------------------------------------------------

/// 単位 `u` のビット `[lo, lo + held.len())` の保持の状態 (真 = 駆動が HiZ) を伝える。保持に入ったビットは
/// `now + decay` に x になり、その前に駆動されたら取り消す。期限はビットごとで、予約は単位ごとに一番早い
/// 期限の 1 つだけ。
///
/// 減衰の無い単位では何もしない。減衰 0 は保持に入ると同時に x (解決の側が電荷を x にする)。
/// 時刻 0 の前から保持しているビットは減衰しない (初期値が x なので値は同じ)。
pub(crate) fn note_hold(cx: &mut RtCtx<'_>, u: UnitId, lo: u32, held: &[bool]) {
    let unit = &cx.design.nets.units[u];
    let Some(decay) = unit.decay.filter(|&d| d > 0) else {
        return;
    };
    let start = if cx.mode == CtxMode::Init {
        SETTLED
    } else {
        match wake_time(cx.sched.now, decay) {
            Some(t) => t,
            None => {
                if held.contains(&true) {
                    cx.warn_time_overflow(decay);
                }
                SETTLED
            }
        }
    };
    let id = cx.sched.pending.slot_for(PendingKey::Decay(u));
    let words = &mut cx.sched.pending.slots[id].words;
    words.resize(unit.width as usize, DRIVEN);
    let mut changed = false;
    for (w, &h) in words[lo as usize..].iter_mut().zip(held) {
        let new = match (h, *w) {
            (true, DRIVEN) => start,
            (true, t) => t,
            (false, _) => DRIVEN,
        };
        changed |= *w != new;
        *w = new;
    }
    if changed {
        rearm_decay(cx, id);
    }
}

/// 減衰の予約を一番早い期限に合わせる。
fn rearm_decay(cx: &mut RtCtx<'_>, id: PendingId) {
    let p = &mut cx.sched.pending.slots[id];
    let next = p
        .words
        .iter()
        .copied()
        .filter(|&t| t != DRIVEN && t != SETTLED)
        .min();
    if p.time == next {
        return;
    }
    p.generation += 1;
    let old = std::mem::replace(&mut p.time, next);
    let generation = p.generation;
    if let Some(t) = old {
        cx.sched.note_stale_pending(t);
    }
    if let Some(t) = next {
        cx.sched
            .schedule_item_at(ActiveItem::Pending { id, generation }, t);
    }
}

/// 減衰の枠 `id` の期限の来たビット (昇順) を「減衰済み」にして返し、残りのビットの予約を合わせる。
fn settle_decay(cx: &mut RtCtx<'_>, id: PendingId) -> Vec<u32> {
    let now = cx.sched.now;
    let mut fired: Vec<u32> = Vec::new();
    for (i, w) in cx.sched.pending.slots[id].words.iter_mut().enumerate() {
        if *w != SETTLED && *w <= now {
            *w = SETTLED;
            fired.push(i as u32);
        }
    }
    rearm_decay(cx, id);
    fired
}

/// 網に入っていない単位 `u` の、期限の来たビットを x (電荷強度) にする。
fn fire_decay(cx: &mut RtCtx<'_>, id: PendingId, u: UnitId) -> Result<(), RuntimeError> {
    let fired = settle_decay(cx, id);
    let unit: &NetUnit = &cx.design.nets.units[u];
    debug_assert!(unit.comp.is_none(), "the network solver handles this decay");
    let ResKind::Trireg { charge } = unit.kind else {
        return Ok(());
    };
    // trireg の単位は常に `Strength` (強度の面を持つ)。
    let x = charge_of(Logic::X, charge);
    // ネットの遅延の予約が残っていれば、その値の電荷も x にする (減衰の後で前の電荷に戻らないように)。
    let table = &mut cx.sched.pending;
    if let Some(&pid) = table.by_key.get(&PendingKey::Unit(u)) {
        let q = &mut table.slots[pid];
        if q.time.is_some() {
            for &b in &fired {
                plane_set(&mut q.words, b, x);
            }
        }
    }
    // 連続するビットをまとめて書く。
    for run in fired.chunk_by(|a, b| a + 1 == *b) {
        resolve::commit_strength(cx, u, run[0], &vec![x; run.len()])?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// 反映
// ---------------------------------------------------------------------------------------------

/// 予約の時刻が来た (`ActiveItem::Pending`)。取り消された予約 (世代の不一致) なら何もしない。
pub(crate) fn fire(cx: &mut RtCtx<'_>, id: PendingId, generation: u64) -> Result<(), RuntimeError> {
    if !cx.sched.pending.is_live(id, generation) {
        return Ok(());
    }
    let key = cx.sched.pending.slots[id].key;
    if let PendingKey::Decay(u) = key
        && let Some(c) = cx.design.nets.units[u].comp
    {
        // 網の単位: 電荷を x にして、その場で網を解く (電荷の共有。plan §4.9.5)。
        let work = switch::solve(cx, c)?;
        cx.sched.note_comp_work(c, work);
        return Ok(());
    }
    if let PendingKey::Unit(u) = key
        && let Some(d) = due(cx, PendingKey::Decay(u))
    {
        // 減衰も同じ時刻なら先に (予約の値の電荷も x になる。`flush_unit` と同じ順)。
        let g = cx.sched.pending.slots[d].generation;
        fire(cx, d, g)?;
        if !cx.sched.pending.is_live(id, generation) {
            return Ok(()); // 網を解いたときに、この予約も反映した
        }
    }
    fire_slot(cx, id)
}

/// 予約の枠 `id` の予約中の値を反映する。
fn fire_slot(cx: &mut RtCtx<'_>, id: PendingId) -> Result<(), RuntimeError> {
    let p = &mut cx.sched.pending.slots[id];
    p.time = None;
    p.generation += 1;
    if let PendingKey::Decay(u) = p.key {
        return fire_decay(cx, id, u);
    }
    let ty = p.ty;
    let mut words = std::mem::take(&mut p.words);
    let r = match p.key {
        PendingKey::Place {
            sig,
            off,
            bit_lo,
            width,
        } => {
            let dst = ResolvedPlace {
                sig,
                off: svsim_common::WordOffset(off),
                bit_lo,
                width,
            };
            cx.store(dst, ValueRef::new(ty, &words))
        }
        PendingKey::Gate(g) => {
            gate::commit(cx, g, SVal::from_raw(words[0] as u8).unwrap_or(SVal::HIZ))
        }
        PendingKey::Unit(u) => {
            let unit = &cx.design.nets.units[u];
            match unit.mode {
                ResMode::Res4 { .. } => resolve::commit4(cx, u, 0, unit.width, &words),
                ResMode::Strength => {
                    resolve::commit_strength(cx, u, 0, &unpack(&words, unit.width))
                }
            }
        }
        PendingKey::Decay(_) => Ok(()),
    };
    // 容量を使い回す (反映の間に同じ鍵が予約し直されていなければ)。
    let p = &mut cx.sched.pending.slots[id];
    if p.words.is_empty() {
        words.clear();
        p.words = words;
    }
    r
}
