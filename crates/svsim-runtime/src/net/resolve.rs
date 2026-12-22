//! 解決単位の解決 (IEEE 1800-2023 §6.6 Table 6-2〜6-6、§28.12、§28.15、`docs/milestones/M2/plan.md`
//! §3.3、§3.4、§4.4、§4.7。M2-T10)。
//!
//! どの関数も単位のビットの範囲 `[lo, lo + w)` だけを読み書きする (R-7 (1))。
//!
//! 書き込み (commit) は 4 値の面 (メンバ) と強度の面の変化を別々に検出する (R-2):
//! - 4 値が変わった → `RtCtx::write_signal` が普通の変化として読み手を起こす。
//! - 強度の面だけが変わった → そのメンバを強度付きで読むゲート (`gate_strength_sens`) だけを起こす。
//!   `@`・静的な感度・`$monitor` は起こさない (Q-2、暫定 [要VCS確認 V-116])。

use svsim_common::WordArena;
use svsim_logic::ops::resolve::{pull_z_l64, wired_l64};
use svsim_logic::strength::{DriveStrength, SVal, Strength, comb_table};
use svsim_logic::{L64, Logic, words_for};
use svsim_mir::net::sens_pos;
use svsim_mir::{
    MirDesign, NetUnit, ResKind, ResMode, SignalId, SlotFormat, StoreKind, UnitId, VType,
};

use super::delay::PendingKey;
use super::taps::TapIndex;
use super::{
    bit_place, delay, planar_of, plane_get, plane_set, plane_words, read_bits, switch, unit_delay,
};
use crate::ctx::{CtxMode, RtCtx, RuntimeError, ValueRef, get_bits};
use crate::r#override::forced_unit_bits;
use crate::sched::NetWatch;

/// 解決の結果の反映の仕方。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum How {
    /// 普通の更新: 単位にネットの遅延があれば予約し、無ければすぐに書く。
    Event,
    /// 時刻 0 の前の初期化 (§4.12): 遅延があってもすぐに書く。
    Init,
    /// 今 `release` したビット ([`keeps_override`] の単位): 遅延があってもすぐに書き、予約中の値も直す
    /// (plan §4.9.6)。
    Release,
}

// ---------------------------------------------------------------------------------------------
// ドライバの組み合わせ
// ---------------------------------------------------------------------------------------------

/// 単位 `u` のビット `[lo, lo + n)` (n ≤ 64) の、枠だけの 4 値の解決 (Table 6-2〜6-4)。暗黙の pull は
/// 入れない (全ドライバが z のビットは z)。`ResMode::Res4` の単位用。
pub(crate) fn drivers4(
    design: &MirDesign,
    arena: &WordArena,
    taps: &TapIndex,
    u: UnitId,
    lo: u32,
    n: u32,
) -> L64 {
    let k = design.nets.units[u].kind.wired();
    // z はどの配線の種類でも単位元。
    let mut acc = L64::filled(Logic::Z, n);
    // 遅延のある単位では、範囲に寄与しない枠もある (そのビットは z)。
    taps.overlapping(design, u, lo, n, |t, at, slo, m| {
        let slot = &design.nets.slots[t.slot];
        let mut d = read_bits(design, arena, slot.sig, None, slo, m);
        if m < n {
            let z = L64::filled(Logic::Z, n).b & !(L64::filled(Logic::Z, m).b << at);
            d = L64::new(d.a << at, d.b << at | z);
        }
        acc = wired_l64(k, acc, d);
    });
    acc
}

/// 単位の種別の暗黙のドライバ (§28.15、plan §3.3)。
const fn implicit_driver(kind: ResKind) -> SVal {
    match kind {
        ResKind::Tri0 => SVal::PU0,
        ResKind::Tri1 => SVal::PU1,
        ResKind::Supply0 => SVal::SU0,
        ResKind::Supply1 => SVal::SU1,
        ResKind::Wire | ResKind::Wand | ResKind::Wor | ResKind::Trireg { .. } => SVal::HIZ,
    }
}

/// 単位 `u` のビット `[lo, lo + out.len())` の自分のドライバの値: 枠と暗黙のドライバの `comb` (§28.12)。
/// **trireg の電荷は入れない** ([`trireg_value`] で別に合わせる)。スイッチ網の `own[n]` (plan §4.9 の 1)
/// にも使う (M2-T11)。
pub(crate) fn own_strength(
    design: &MirDesign,
    arena: &WordArena,
    taps: &TapIndex,
    u: UnitId,
    lo: u32,
    out: &mut [SVal],
) {
    let unit = &design.nets.units[u];
    let table = comb_table(unit.kind.wired());
    let add = |o: &mut SVal, v: SVal| {
        // HiZ は単位元なので表を引かない (トライステートのバスではほとんどのドライバが HiZ)。
        if *o == SVal::HIZ {
            *o = v;
        } else if v != SVal::HIZ {
            *o = table.comb(*o, v);
        }
    };
    out.fill(implicit_driver(unit.kind));
    let n = out.len() as u32;
    taps.overlapping(design, u, lo, n, |t, at, base, m| {
        let slot = &design.nets.slots[t.slot];
        let out = &mut out[at as usize..(at + m) as usize];
        match (slot.format, slot.strength_off) {
            (SlotFormat::Strength, Some(off)) => {
                let fw = design.signals[slot.sig].ty.width().unwrap_or(0);
                let plane = arena.slice(off, plane_words(fw));
                for (o, i) in out.iter_mut().zip(base..) {
                    add(o, plane_get(plane, i));
                }
            }
            _ => {
                // aval | bval << 1 → 値 (0, 1, z, x)。
                let lut = [Logic::L0, Logic::L1, Logic::Z, Logic::X]
                    .map(|v| SVal::from_logic(v, slot.strength));
                for (c, chunk) in out.chunks_mut(64).enumerate() {
                    let at = base + 64 * c as u32;
                    let d = read_bits(design, arena, slot.sig, None, at, chunk.len() as u32);
                    for (i, o) in chunk.iter_mut().enumerate() {
                        add(o, lut[(d.a >> i & 1 | (d.b >> i & 1) << 1) as usize]);
                    }
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// trireg の電荷 (§6.6.4、§28.15.2 (記憶)、plan §4.7)
// ---------------------------------------------------------------------------------------------

/// 直前の値 `v` を電荷強度で表した値 (電荷の値 `c`)。x は `[charge の 0, charge の 1]`。
pub(crate) const fn charge_of(v: Logic, charge: Strength) -> SVal {
    SVal::from_logic(v, DriveStrength::uniform(charge))
}

/// 駆動の解決 `d` と電荷の値 `c` から trireg の値を求める (m-3、[要VCS確認 V-84])。
///
/// - `d` が HiZ を含まない → `d` (駆動の状態)。
/// - `d` = HiZ → `c` (電荷保持の状態)。
/// - `d` が HiZ を含む範囲 (曖昧な駆動) → `d` の両端 (HiZ を除く) と `c` を含む最小の範囲。曖昧な駆動が実際に取りうる
///   のは「端の強さで駆動」か「切断 (電荷が見える)」で、駆動されていれば電荷の強さによらず駆動の値になる
///   (§6.6.4)。途中の弱い点は取らないので、電荷 Me1 を StH で駆動すると `[Me1, St1]` になる。
///   `comb(Wire, d, c)` は使わない: 電荷より弱い駆動が電荷に負け、`trireg (large)` の電荷 1 を WeX で
///   駆動したときの値が x でなく 1 になってしまう (plan §4.7、v1.5)。
///
/// trireg の節点では、曖昧な駆動の結果をさらに [`settle_ambiguous`] に通す。
pub(crate) fn trireg_value(d: SVal, c: SVal) -> SVal {
    let z = SVal::HIZ.lo();
    if d == SVal::HIZ {
        return c;
    }
    if d.lo() > z || d.hi() < z {
        return d;
    }
    let mut r = c;
    for end in [d.lo(), d.hi()] {
        if end != z {
            r = r.hull(SVal::new(end, end));
        }
    }
    r
}

/// 駆動の解決 `d` が曖昧 (HiZ を含む範囲で、HiZ そのものではない) か。
pub(crate) fn is_ambiguous(d: SVal) -> bool {
    let z = SVal::HIZ.lo();
    d != SVal::HIZ && d.lo() <= z && z <= d.hi()
}

/// 曖昧に駆動された trireg (自分の容量 `charge`) の値 `r` に、`r` の 4 値を電荷強度で表した値を合わせる
/// (plan §4.7、v1.6)。電荷はこの結果の 4 値で更新されるので、同じ駆動のまま解き直しても値が変わらない。
/// 4 値は変わらない。
///
/// 保持の状態 (`d` = HiZ) には使わない: 大きい容量の電荷が見えている小さい trireg の値 (W-11 の La1) に、自分の
/// 容量の点を混ぜてしまう。
pub(crate) fn settle_ambiguous(r: SVal, charge: Strength) -> SVal {
    r.hull(charge_of(r.to_logic(), charge))
}

// ---------------------------------------------------------------------------------------------
// 上書き (`force`。plan §4.9.6)
// ---------------------------------------------------------------------------------------------

/// 上書き中のビットの強度の面に、上書きの値を持つ単位か: 網の単位 (隣に伝える値) と `trireg` (`release` の後の電荷)。
/// 上書き中のビットの面は [`override_unit_bits`] だけが書き、[`commit_strength`] は書かない。ほかの単位の面は、
/// 上書き中もドライバの解決の値のまま。
pub(crate) fn keeps_override(unit: &NetUnit) -> bool {
    unit.comp.is_some() || matches!(unit.kind, ResKind::Trireg { .. })
}

/// 信号 `sig` (の要素 `elem`) のビット `[lo, lo + w)` を上書きした (値は格納に書いてあること): [`keeps_override`] の
/// 単位の強度の面に、上書きの値 (強度 strong、z は HiZ) を書く。上書き中は駆動の状態なので減衰を取り消す。
/// 網は、4 値が同じでも強度が変わりうるので必ず起こす。
pub(crate) fn override_unit_bits(
    cx: &mut RtCtx<'_>,
    sig: SignalId,
    elem: Option<u64>,
    lo: u32,
    w: u32,
) {
    let design = cx.design;
    for g in super::segs_overlapping(design, sig, elem, lo, w) {
        let unit = &design.nets.units[g.unit];
        let (Some(off), true) = (unit.strength_off, keeps_override(unit)) else {
            continue;
        };
        let s = lo.max(g.sig_bit_lo);
        let e = (lo + w).min(g.sig_bit_lo + g.width);
        let ulo = g.unit_bit_lo + (s - g.sig_bit_lo);
        for i in 0..e - s {
            let v = read_bits(design, cx.arena, sig, elem, s + i, 1).bit(0);
            let v = SVal::from_logic(v, DriveStrength::STRONG);
            let plane = cx.arena.slice_mut(off, plane_words(unit.width));
            let old = plane_get(plane, ulo + i);
            plane_set(plane, ulo + i, v);
            if unit.delay.is_some() {
                let live = cx.sched.pending.is_waiting(PendingKey::Unit(g.unit));
                if let Some(wait) = cx.sched.pending.unit_wait(g.unit) {
                    wait.note_forced(ulo + i, old, v, live);
                }
            }
        }
        if unit.decay.is_some() {
            delay::note_hold(cx, g.unit, ulo, &vec![false; (e - s) as usize]);
        }
        if let Some(c) = unit.comp {
            cx.sched.enqueue_comp(c);
        }
    }
}

/// [`override_unit_bits`] で面を書いた単位のビット `[lo, hi)` を `release` した: その場で解き直す (次の文で解決後の値が
/// 読める。§10.6.2 推定)。駆動の無い `trireg` は上書きの最後の値を電荷として保つ (z なら x)。
///
/// `freed` は同じビットを 2 回含んでもよい (別名のメンバごと)。
pub(crate) fn release_unit_bits(
    cx: &mut RtCtx<'_>,
    mut freed: Vec<(UnitId, u32, u32)>,
) -> Result<(), RuntimeError> {
    freed.sort_unstable();
    freed.dedup();
    let design = cx.design;
    let comp = |u: UnitId| design.nets.units[u].comp;
    for &(u, lo, hi) in freed.iter().filter(|f| comp(f.0).is_none()) {
        resolve_unit_range(cx, u, lo, hi - lo, How::Release)?;
    }
    let mut comps: Vec<_> = freed.iter().filter_map(|f| comp(f.0)).collect();
    comps.sort_unstable();
    comps.dedup();
    for c in comps {
        let of: Vec<_> = freed
            .iter()
            .copied()
            .filter(|f| comp(f.0) == Some(c))
            .collect();
        switch::solve_released(cx, c, &of)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// 解決
// ---------------------------------------------------------------------------------------------

/// 単位 `u` のビット `[lo, lo + w)` を解いて反映する (§4.4 の 1)。スイッチ網に入った単位は解かずに
/// `ActiveItem::Comp` を入れる (§4.9)。
pub(crate) fn resolve_unit_range(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    w: u32,
    how: How,
) -> Result<(), RuntimeError> {
    let design = cx.design;
    let unit = &design.nets.units[u];
    debug_assert!(lo + w <= unit.width);
    if let Some(c) = unit.comp {
        cx.sched.enqueue_comp(c);
        return Ok(());
    }
    if how == How::Event {
        // (`release` では、上書きを外す前に反映してある。)
        delay::flush_unit(cx, u)?;
    }
    // 減衰のある trireg だけ、保持に入った・出たビットを数える (§4.7)。
    let mut held: Vec<bool> = Vec::new();
    let r = match unit.mode {
        ResMode::Res4 { .. } => {
            let mut buf = std::mem::take(&mut cx.sched.scratch.words);
            solve4(cx, u, lo, w, &mut buf);
            let r = publish4(cx, u, lo, w, &buf, how);
            buf.clear();
            cx.sched.scratch.words = buf;
            r
        }
        ResMode::Strength => {
            let mut sv = std::mem::take(&mut cx.sched.scratch.sv);
            sv.resize(w as usize, SVal::HIZ);
            own_strength(design, cx.arena, &cx.sched.tap_index, u, lo, &mut sv);
            if let (ResKind::Trireg { charge }, Some(off)) = (unit.kind, unit.strength_off) {
                let forced = forced_unit_bits(cx, u, lo, lo + w);
                if unit.decay.is_some() {
                    held.extend(sv.iter().map(|&d| d == SVal::HIZ));
                    for &(a, b) in &forced {
                        held[(a - lo) as usize..(b - lo) as usize].fill(false);
                    }
                }
                let plane = cx.arena.slice(off, plane_words(unit.width));
                for (d, i) in sv.iter_mut().zip(lo..) {
                    let prev = match plane_get(plane, i).to_logic() {
                        _ if unit.decay == Some(0) => Logic::X,
                        Logic::Z => Logic::X, // 上書きの最後の値が z だった
                        v => v,
                    };
                    let r = trireg_value(*d, charge_of(prev, charge));
                    *d = if is_ambiguous(*d) {
                        settle_ambiguous(r, charge)
                    } else {
                        r
                    };
                }
                // 上書き中のビットは上書きの値のまま。
                for i in forced.into_iter().flat_map(|(a, b)| a..b) {
                    sv[(i - lo) as usize] = plane_get(plane, i);
                }
            }
            let r = publish_strength(cx, u, lo, &sv, how);
            sv.clear();
            cx.sched.scratch.sv = sv;
            r
        }
    };
    r?;
    if !held.is_empty() {
        delay::note_hold(cx, u, lo, &held);
    }
    Ok(())
}

/// `Res4` の単位の値 (`buf` にプレーン分離で書く)。
fn solve4(cx: &RtCtx<'_>, u: UnitId, lo: u32, w: u32, buf: &mut Vec<u64>) {
    let kind = cx.design.nets.units[u].kind;
    // trireg と supply の単位は常に `Strength` (plan §3.4、マネージャ決定 M2-T10)。
    debug_assert!(
        !matches!(
            kind,
            ResKind::Trireg { .. } | ResKind::Supply0 | ResKind::Supply1
        ),
        "{kind:?} unit must be ResMode::Strength"
    );
    let nw = words_for(w);
    buf.clear();
    buf.resize(2 * nw, 0);
    for i in 0..nw {
        let at = lo + 64 * i as u32;
        let n = (lo + w - at).min(64);
        let d = drivers4(cx.design, cx.arena, &cx.sched.tap_index, u, at, n);
        let v = match kind {
            ResKind::Tri0 => pull_z_l64(d, false),
            ResKind::Tri1 => pull_z_l64(d, true),
            _ => d,
        };
        buf[i] = v.a;
        buf[nw + i] = v.b;
    }
}

// ---------------------------------------------------------------------------------------------
// 反映 (遅延の予約か、すぐに書く)
// ---------------------------------------------------------------------------------------------

/// `Res4` の単位の値 `words` (幅 `w`、プレーン分離) を反映する。
fn publish4(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    w: u32,
    words: &[u64],
    how: How,
) -> Result<(), RuntimeError> {
    let unit = &cx.design.nets.units[u];
    if how == How::Event && unit.delay.is_some_and(|d| !d.is_zero()) {
        return unit_delay::schedule4(cx, u, lo, w, words);
    }
    commit4(cx, u, lo, w, words)
}

/// 強度の単位の値 `vals` (電荷を合わせた後の値) を反映する: ネットの遅延があれば予約 (§4.11)、無ければ
/// すぐに強度の面とメンバに書いて通知する。スイッチ網の結果もこれで書く (M2-T11)。
pub(crate) fn publish_strength(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    vals: &[SVal],
    how: How,
) -> Result<(), RuntimeError> {
    let unit = &cx.design.nets.units[u];
    if how == How::Event && unit.delay.is_some_and(|d| !d.is_zero()) {
        return unit_delay::schedule_strength(cx, u, lo, vals);
    }
    commit_strength(cx, u, lo, vals)?;
    if how == How::Release && unit.delay.is_some() {
        unit_delay::amend(cx, u, lo, vals.len() as u32);
    }
    Ok(())
}

/// `Res4` の単位のビット `[lo, lo + w)` に書く。
pub(crate) fn commit4(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    w: u32,
    words: &[u64],
) -> Result<(), RuntimeError> {
    write_members(cx, u, lo, w, words)?;
    if matches!(cx.design.nets.units[u].kind, ResKind::Tri0 | ResKind::Tri1) {
        // 4 値が同じでも、駆動 ⇔ pull で強度が変わりうる (Pu0 → St0)。前の強度は持って
        // いないので、変わったとみなして起こす (同じ入力での再評価は結果を変えない)。
        notify_strength(cx, u, lo, w);
    }
    Ok(())
}

/// 強度の単位のビット `[lo, lo + vals.len())` に書く (強度の面とメンバ。変化の検出つき、R-2)。上書き中のビットには
/// 書かない ([`keeps_override`] の単位の面と、メンバ)。
pub(crate) fn commit_strength(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    vals: &[SVal],
) -> Result<(), RuntimeError> {
    let unit = &cx.design.nets.units[u];
    let off = unit
        .strength_off
        .expect("a Strength unit has a strength plane (verified MIR)");
    let forced = if keeps_override(unit) {
        forced_unit_bits(cx, u, lo, lo + vals.len() as u32)
    } else {
        Vec::new()
    };
    // `forced` は昇順なので、ビットの順に進めて調べる。
    let mut next = 0;
    let mut is_forced = |at| {
        while forced.get(next).is_some_and(|r| r.1 <= at) {
            next += 1;
        }
        forced.get(next).is_some_and(|r| r.0 <= at)
    };
    let plane = cx.arena.slice_mut(off, plane_words(unit.width));
    let mut wait = match unit.delay {
        Some(_) => cx.sched.pending.unit_wait(u),
        None => None,
    };
    let mut range: Option<(usize, usize)> = None;
    for (i, &v) in vals.iter().enumerate() {
        let at = lo + i as u32;
        let old = plane_get(plane, at);
        if old != v && !is_forced(at) {
            plane_set(plane, at, v);
            if let Some(wait) = &mut wait {
                wait.note_written(at, old, v);
            }
            range = Some((range.map_or(i, |r| r.0), i + 1));
        }
    }
    // 初期化ではメンバにまだ何も書いていないので、面が同じでも書く。
    let (s, e) = match (cx.mode, range) {
        (CtxMode::Init, _) => (0, vals.len()),
        (_, Some(r)) => r,
        (_, None) => return Ok(()),
    };
    let mut words = std::mem::take(&mut cx.sched.scratch.words);
    planar_of(&vals[s..e], &mut words);
    let r = write_members(cx, u, lo + s as u32, (e - s) as u32, &words);
    words.clear();
    cx.sched.scratch.words = words;
    r?;
    if let Some((s, e)) = range {
        notify_strength(cx, u, lo + s as u32, (e - s) as u32);
    }
    Ok(())
}

/// 単位の全メンバのビット `[lo, lo + w)` に 4 値を書き、変わったら読み手を起こす。
pub(crate) fn write_members(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    w: u32,
    words: &[u64],
) -> Result<(), RuntimeError> {
    let design = cx.design;
    let src = ValueRef::new(VType::int(w, false, true), words);
    for m in design.nets.unit_members(u) {
        let Some(dst) = bit_place(design, m.sig, m.elem, m.bit_lo + lo, w) else {
            continue;
        };
        if design.signals[m.sig].store == StoreKind::Overridable {
            crate::r#override::store(cx, dst, src)?;
        } else {
            cx.write_signal(dst, src);
        }
    }
    Ok(())
}

/// 単位のビット `[lo, lo + w)` の強度の面の変化を、メンバを強度付きで読むゲートに知らせる (R-2)。網の単位の書き込みは
/// 網を解いた結果なので、その網は起こさない。
pub(crate) fn notify_strength(cx: &mut RtCtx<'_>, u: UnitId, lo: u32, w: u32) {
    for m in cx.design.nets.unit_members(u) {
        wake_strength_gates(cx, m.sig, m.elem, m.bit_lo + lo, w);
    }
}

/// 信号 `sig` (の要素 `elem`) のビット `[lo, lo + w)` を強度付きで読むゲート (`gate_strength_sens`) を、`GateId` 順に
/// 起こす (R-2)。強度だけの変化の通知はここだけ (単位の解決と、上書きの開始・終了)。変化事象を起こさないモードでは
/// 何もしない。
pub(crate) fn wake_strength_gates(
    cx: &mut RtCtx<'_>,
    sig: SignalId,
    elem: Option<u64>,
    lo: u32,
    w: u32,
) {
    if cx.mode != CtxMode::Normal || !cx.sched.net_watch(sig).contains(NetWatch::STRENGTH) {
        return;
    }
    let pos = sens_pos(elem, lo);
    let sens = cx.design.nets.gate_strength_sens.get(sig);
    let hit = sens.overlapping(pos, pos + u64::from(w));
    if w == 1 {
        for &g in hit.items {
            cx.sched.enqueue_gate(g);
        }
        return;
    }
    let mut gates = std::mem::take(&mut cx.sched.scratch.gates);
    gates.extend_from_slice(hit.items);
    gates.sort_unstable();
    for g in gates.drain(..) {
        cx.sched.enqueue_gate(g);
    }
    cx.sched.scratch.gates = gates;
}

/// 信号 `sig` (の要素 `elem`) のビット `[lo, lo + w)` の単位の値を、メンバに書き直す (ネットの `release`。
/// §10.6.2、plan §5.1。M2-T12 が使う)。遅延の予約と強度の面は変えない。
///
/// - 強度の単位: 強度の面 (上書きの間も解決の値のまま) から書く。
/// - `Res4` の単位: ドライバの枠から解いて書く。
/// - [`keeps_override`] の単位 (網の単位と trireg): 書かずに、単位のビットの範囲を `freed` に足す (全部の対象を
///   外した後で [`release_unit_bits`] が解き直す)。
///
/// 4 値が同じでも強度は変わりうる (We1 のネットを 1 に `force` していた等) ので、強度を読むゲートは
/// 必ず起こす (同じ入力での再評価は結果を変えない)。
pub(crate) fn refresh_signal_range(
    cx: &mut RtCtx<'_>,
    sig: SignalId,
    elem: Option<u64>,
    lo: u32,
    w: u32,
    freed: &mut Vec<(UnitId, u32, u32)>,
) -> Result<(), RuntimeError> {
    let design = cx.design;
    for g in super::segs_overlapping(design, sig, elem, lo, w) {
        let s = lo.max(g.sig_bit_lo);
        let e = (lo + w).min(g.sig_bit_lo + g.width);
        let (ulo, n) = (g.unit_bit_lo + (s - g.sig_bit_lo), e - s);
        let unit = &design.nets.units[g.unit];
        if keeps_override(unit) {
            freed.push((g.unit, ulo, ulo + n));
            continue;
        }
        let mut words = Vec::new();
        if let Some(off) = unit.strength_off {
            let plane = cx.arena.slice(off, plane_words(unit.width));
            let sv: Vec<SVal> = (ulo..ulo + n).map(|i| plane_get(plane, i)).collect();
            planar_of(&sv, &mut words);
        } else {
            solve4(cx, g.unit, ulo, n, &mut words);
        }
        write_members(cx, g.unit, ulo, n, &words)?;
    }
    wake_strength_gates(cx, sig, elem, lo, w);
    Ok(())
}

/// `words` (幅 `w`、プレーン分離) の `[0, w)` を、`full` (幅 `fw`、プレーン分離) の `[lo, lo + w)` に写す。
pub(crate) fn patch_planar(full: &mut [u64], fw: u32, lo: u32, w: u32, words: &[u64]) {
    let (fa, fb) = full.split_at_mut(words_for(fw));
    let (a, b) = words.split_at(words_for(w));
    let mut i = 0;
    while i < w {
        let n = (w - i).min(64);
        crate::ctx::set_bits(fa, lo + i, n, get_bits(a, i, n));
        crate::ctx::set_bits(fb, lo + i, n, get_bits(b, i, n));
        i += n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_logic::strength::format_strength;

    /// §4.7 の 3 つの場合 (m-3、plan v1.5: 駆動の両端と電荷の hull)。
    #[test]
    fn trireg_value_cases() {
        let me = |v| charge_of(v, Strength::Medium);
        let (c0, c1, cx) = (me(Logic::L0), me(Logic::L1), me(Logic::X));
        let fmt = |v| {
            let mut s = String::new();
            format_strength(v, &mut s);
            s
        };
        assert_eq!(trireg_value(SVal::HIZ, c1), c1);
        assert_eq!(trireg_value(SVal::ST0, c1), SVal::ST0);
        let stl = SVal::ST0.hull(SVal::HIZ);
        let sth = SVal::HIZ.hull(SVal::ST1);
        // TC26-4: 電荷 1 を StL で駆動 → [St0, Me1]。
        assert_eq!(trireg_value(stl, c1), SVal::ST0.hull(c1));
        assert_eq!(fmt(trireg_value(stl, c1)), "62X");
        // 同じ側の電荷: 弱い点 (Sm) は電荷に負ける。
        assert_eq!(trireg_value(stl, c0), SVal::ST0.hull(c0));
        // 電荷 1 の medium を StH で駆動 → [Me1, St1]。
        assert_eq!(trireg_value(sth, c1), c1.hull(SVal::ST1));
        assert_eq!(trireg_value(sth, c1).to_logic(), Logic::L1);
        // 電荷 x の medium を StH で駆動 → [Me0, St1] (`26X`)。
        assert_eq!(trireg_value(sth, cx), c0.hull(SVal::ST1));
        assert_eq!(fmt(trireg_value(sth, cx)), "26X");
        assert_eq!(trireg_value(SVal::STX, c1), SVal::STX);
        // 電荷 (large) より弱い曖昧な駆動でも、駆動の値は消えない: WeX → x、WeH (電荷 0) → x。
        let we = DriveStrength::uniform(Strength::Weak);
        let (we0, we1) = (
            SVal::from_logic(Logic::L0, we),
            SVal::from_logic(Logic::L1, we),
        );
        let (la0, la1) = (
            charge_of(Logic::L0, Strength::Large),
            charge_of(Logic::L1, Strength::Large),
        );
        assert_eq!(trireg_value(we0.hull(we1), la1), we0.hull(la1));
        assert_eq!(trireg_value(we0.hull(we1), la1).to_logic(), Logic::X);
        assert_eq!(trireg_value(SVal::HIZ.hull(we1), la0).to_logic(), Logic::X);
        assert_eq!(trireg_value(SVal::HIZ.hull(we1), la1), we1.hull(la1));
    }

    /// 曖昧な駆動の trireg はべき等 (plan §4.7、v1.6): 駆動 120 通り × 容量 3 × 電荷 3 の全件で、結果の 4 値を
    /// 電荷にして解き直しても値が同じ。追加の hull は 4 値を変えない。
    #[test]
    fn trireg_is_idempotent() {
        let mut widened = 0;
        for charge in [Strength::Small, Strength::Medium, Strength::Large] {
            for q in [Logic::L0, Logic::L1, Logic::X] {
                for d in SVal::ALL {
                    let step = |q| {
                        let r = trireg_value(d, charge_of(q, charge));
                        if is_ambiguous(d) {
                            settle_ambiguous(r, charge)
                        } else {
                            r
                        }
                    };
                    let plain = trireg_value(d, charge_of(q, charge));
                    let r = step(q);
                    assert_eq!(r.to_logic(), plain.to_logic(), "{d:?} {charge:?} {q:?}");
                    assert_eq!(r.hull(plain), r);
                    if d == SVal::HIZ {
                        assert_eq!(r, charge_of(q, charge));
                    }
                    if r.to_logic() != Logic::Z {
                        assert_eq!(step(r.to_logic()), r, "{d:?} {charge:?} {q:?}");
                    }
                    widened += u32::from(r != plain);
                }
            }
        }
        assert!(widened > 0);
        // レビューの例: trireg (large) の電荷 1 を WeX で駆動 → 直後も解き直した後も [La0, La1]。
        let we = |v| SVal::from_logic(v, DriveStrength::uniform(Strength::Weak));
        let la = |v| charge_of(v, Strength::Large);
        let r = settle_ambiguous(trireg_value(we(Logic::X), la(Logic::L1)), Strength::Large);
        assert_eq!(r, la(Logic::X));
    }
}
