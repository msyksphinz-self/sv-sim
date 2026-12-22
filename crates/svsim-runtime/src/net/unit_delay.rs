//! 単位のネットの遅延の予約 (IEEE 1800-2023 §10.3.3、§28.16、`docs/milestones/M2/plan.md` §4.11。M2-T10、M2-T11e)。
//!
//! 予約は単位ごとに 1 つで、遅延は単位の値の全体で選ぶ ([`super::delay`] のモジュールの doc)。ただし 1 ビットの変化に
//! 単位の幅に比例する費用を掛けないように、[`UnitWait`] は次のものだけを持つ:
//! - 今の値と違う予約中のビット (印と値)。印の無いビットの「最後に評価した値」は今の値。
//! - 単位の今の値と、最後に評価した値の、0 でないビットの数と z でないビットの数。§10.3.3 の選択に要るのは「全ビット 0 か」
//!   「全ビット z か」だけなので、旧値と新値の全体を見るのと同じ結果になる。
//!
//! 強度の単位の今の値を書く所は、全部 [`UnitWait::note_written`] で知らせる (`resolve::commit_strength`、
//! `resolve::override_unit_bits`)。`Res4` の単位の今の値を書くのは、ここの [`commit`] だけ (遅延のある `Res4` の単位の
//! メンバは上書きできない。plan §3.4、v1.6)。

use svsim_common::WordArena;
use svsim_logic::strength::SVal;
use svsim_logic::{L64, Logic, words_for};
use svsim_mir::{MirDesign, ResMode, UnitId};

use super::delay::{self, PendingId, PendingKey, select_delay_scalar, vector_delay};
use super::resolve::{keeps_override, notify_strength, patch_planar, write_members};
use super::{plane_get, plane_set, plane_words, read_bits};
use crate::ctx::{RtCtx, RuntimeError, get_bits};
use crate::r#override::forced_unit_bits;

/// 値の全体の要約 ([`vector_delay`] に要るもの)。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Summary {
    /// 0 でない (1・x・z の) ビットの数。
    nonzero: u32,
    /// z でないビットの数。
    driven: u32,
}

impl Summary {
    /// `v` のうち `mask` のビットを数える。
    fn of(v: L64, mask: u64) -> Self {
        Summary {
            nonzero: ((v.a | v.b) & mask).count_ones(),
            driven: ((v.a | !v.b) & mask).count_ones(),
        }
    }

    fn of_bit(v: SVal) -> Self {
        let v = v.to_logic();
        Summary {
            nonzero: u32::from(v != Logic::L0),
            driven: u32::from(v != Logic::Z),
        }
    }

    /// 一部のビットが `old` から `new` に変わった。
    fn change(&mut self, old: Summary, new: Summary) {
        self.nonzero = self.nonzero + new.nonzero - old.nonzero;
        self.driven = self.driven + new.driven - old.driven;
    }
}

/// 単位 1 つの、最後に評価した値 (モジュールの doc)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct UnitWait {
    /// ビットごとに、予約中の値が今の値と違うなら 1。
    mask: Vec<u64>,
    /// `mask` のビットの値 (ほかのビットは 0)。`Res4` はプレーン分離の 4 値、`Strength` は強度の面。
    val: Vec<u64>,
    /// `mask` の 1 の数。
    count: u32,
    /// `mask` の 0 でないワードは、この範囲の中にある。
    words: (u32, u32),
    /// 今の値。
    cur: Summary,
    /// 最後に評価した値。
    new: Summary,
}

/// `Res4` の単位の今の値 (最初のメンバの 4 値) の、`k` 番目の 64 ビット。
fn current4(cx: &RtCtx<'_>, u: UnitId, k: u32) -> L64 {
    let design = cx.design;
    let m = &design.nets.unit_members(u)[0];
    let n = (design.nets.units[u].width - 64 * k).min(64);
    read_bits(design, cx.arena, m.sig, m.elem, m.bit_lo + 64 * k, n)
}

/// ビット `[lo, hi)` と、64 ビットのワード `k` の重なり: (先頭のビット, 幅, ワードの中の印)。
fn in_word(lo: u32, hi: u32, k: u32) -> (u32, u32, u64) {
    let (s, e) = (lo.max(64 * k), hi.min(64 * k + 64));
    (s, e - s, u64::MAX >> (64 - (e - s)) << (s % 64))
}

impl UnitWait {
    /// 単位 `u` の、予約の無い状態。
    fn new(cx: &RtCtx<'_>, u: UnitId) -> Self {
        let unit = &cx.design.nets.units[u];
        let nw = words_for(unit.width);
        let mut cur = Summary::default();
        let val = match unit.strength_off {
            Some(off) => {
                let plane = cx.arena.slice(off, plane_words(unit.width));
                for i in 0..unit.width {
                    cur.change(Summary::default(), Summary::of_bit(plane_get(plane, i)));
                }
                plane.len()
            }
            None => {
                for k in 0..nw as u32 {
                    let mask = in_word(0, unit.width, k).2;
                    cur.change(Summary::default(), Summary::of(current4(cx, u, k), mask));
                }
                2 * nw
            }
        };
        UnitWait {
            mask: vec![0; nw],
            val: vec![0; val],
            count: 0,
            words: (0, 0),
            cur,
            new: cur,
        }
    }

    /// ワード `k` の印を `mask` にする。
    fn set_mask(&mut self, k: u32, mask: u64) {
        let m = &mut self.mask[k as usize];
        self.count = self.count + mask.count_ones() - m.count_ones();
        *m = mask;
        self.words = match self.words {
            _ if self.count == 0 => (0, 0),
            (0, 0) => (k, k + 1),
            (a, b) => (a.min(k), b.max(k + 1)),
        };
    }

    fn masked(&self, i: u32) -> bool {
        self.mask[(i / 64) as usize] >> (i % 64) & 1 == 1
    }

    /// 印の付いたビット (昇順)。
    fn bits(&self) -> impl Iterator<Item = u32> + '_ {
        (self.words.0..self.words.1).flat_map(|k| {
            let mut m = self.mask[k as usize];
            std::iter::from_fn(move || {
                let b = (m != 0).then(|| m.trailing_zeros())?;
                m &= m - 1;
                Some(64 * k + b)
            })
        })
    }

    /// 強度の単位のビット `i` (今の値は `cur`) の、最後に評価した値を `v` にする。前と違えば真。
    fn set_bit(&mut self, i: u32, cur: SVal, v: SVal) -> bool {
        let masked = self.masked(i);
        let old = if masked { plane_get(&self.val, i) } else { cur };
        let changed = old != v;
        if changed {
            self.new.change(Summary::of_bit(old), Summary::of_bit(v));
        }
        let (k, b) = (i / 64, 1u64 << (i % 64));
        let m = self.mask[k as usize];
        if v != cur {
            self.set_mask(k, m | b);
            plane_set(&mut self.val, i, v);
        } else if masked {
            self.set_mask(k, m & !b);
            self.val[(i / 8) as usize] &= !(0xff << (i % 8 * 8));
        }
        changed
    }

    /// `Res4` の単位のワード `k` (今の値は `cur`) の、印 `m` のビットの、最後に評価した値を `v` にする。前と違えば真。
    fn set_word(&mut self, k: u32, cur: L64, m: u64, v: L64) -> bool {
        let nw = self.mask.len();
        let i = k as usize;
        let old_mask = self.mask[i];
        let (pa, pb) = (self.val[i], self.val[nw + i]);
        let old = L64::new(cur.a & !old_mask | pa, cur.b & !old_mask | pb);
        let changed = ((old.a ^ v.a) | (old.b ^ v.b)) & m;
        if changed == 0 {
            return false;
        }
        self.new
            .change(Summary::of(old, changed), Summary::of(v, changed));
        let differs = ((cur.a ^ v.a) | (cur.b ^ v.b)) & m;
        self.set_mask(k, old_mask & !m | differs);
        self.val[i] = pa & !m | v.a & differs;
        self.val[nw + i] = pb & !m | v.b & differs;
        true
    }

    /// 強度の単位のビット `i` の今の値を `old` から `new` に書いた。予約中のビットなら、予約中の値はそのまま残る。
    pub(crate) fn note_written(&mut self, i: u32, old: SVal, new: SVal) {
        let (a, b) = (Summary::of_bit(old), Summary::of_bit(new));
        self.cur.change(a, b);
        if !self.masked(i) {
            self.new.change(a, b);
        } else if plane_get(&self.val, i) == new {
            self.forget(i, new);
        }
    }

    /// 強度の単位のビット `i` の今の値を、上書き (`force`) で `old` から `new` にした。`live` (予約中) なら、最後に評価した値は
    /// `old` のまま残す。
    pub(crate) fn note_forced(&mut self, i: u32, old: SVal, new: SVal, live: bool) {
        if live && !self.masked(i) {
            self.cur.change(Summary::of_bit(old), Summary::of_bit(new));
            self.new.change(Summary::of_bit(old), Summary::of_bit(new));
            self.set_bit(i, new, old);
        } else {
            self.note_written(i, old, new);
        }
    }

    /// 強度の単位のビット `i` の、最後に評価した値を今の値 `cur` にする。
    pub(crate) fn forget(&mut self, i: u32, cur: SVal) {
        self.set_bit(i, cur, cur);
    }

    /// 予約中のビットが無いか (最後に評価した値 = 今の値)。
    pub(crate) fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// 内容ハッシュ (m-17) に入れるワード列を足す。
    pub(crate) fn digest(&self, out: &mut Vec<u64>) {
        out.push(u64::from(self.count));
        out.extend(self.bits().map(u64::from));
        // 印の無いビットは 0。
        out.extend(&self.val);
    }
}

// ---------------------------------------------------------------------------------------------
// 予約
// ---------------------------------------------------------------------------------------------

/// 単位 `u` の予約の枠 (無ければ作る)。
fn wait_for(cx: &mut RtCtx<'_>, u: UnitId) -> PendingId {
    let id = cx.sched.pending.slot_for(PendingKey::Unit(u));
    if cx.sched.pending.unit_wait(u).is_none() {
        let wait = UnitWait::new(cx, u);
        cx.sched.pending.set_unit_wait(id, Some(Box::new(wait)));
    }
    id
}

/// `Res4` の単位のビット `[lo, lo + w)` の新しい解決の値をネットの遅延で予約する (§4.11)。
pub(crate) fn schedule4(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    w: u32,
    words: &[u64],
) -> Result<(), RuntimeError> {
    let id = wait_for(cx, u);
    let (a, b) = words.split_at(words_for(w));
    let mut changed = false;
    for k in lo / 64..(lo + w).div_ceil(64) {
        let (s, n, m) = in_word(lo, lo + w, k);
        let v = L64::new(
            get_bits(a, s - lo, n) << (s % 64),
            get_bits(b, s - lo, n) << (s % 64),
        );
        let cur = current4(cx, u, k);
        if let Some(wait) = cx.sched.pending.unit_wait(u) {
            changed |= wait.set_word(k, cur, m, v);
        }
    }
    reschedule(cx, u, id, changed)
}

/// 強度の単位のビット `[lo, lo + vals.len())` の新しい解決の値をネットの遅延で予約する (§4.11)。
/// 強度だけの変化も遅延する。
pub(crate) fn schedule_strength(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    lo: u32,
    vals: &[SVal],
) -> Result<(), RuntimeError> {
    let id = wait_for(cx, u);
    let mut changed = false;
    if let (Some(plane), Some(wait)) = (
        plane_of(cx.design, cx.arena, u),
        cx.sched.pending.unit_wait(u),
    ) {
        for (i, &v) in (lo..).zip(vals) {
            changed |= wait.set_bit(i, plane_get(plane, i), v);
        }
    }
    reschedule(cx, u, id, changed)
}

/// 強度の単位の面。
fn plane_of<'a>(design: &MirDesign, arena: &'a WordArena, u: UnitId) -> Option<&'a [u64]> {
    let unit = &design.nets.units[u];
    Some(arena.slice(unit.strength_off?, plane_words(unit.width)))
}

/// 単位 `u` の値を評価した。`changed` は、最後に評価した値が前と違うか (慣性遅延。[`delay::schedule`] と同じ規則)。
fn reschedule(
    cx: &mut RtCtx<'_>,
    u: UnitId,
    id: PendingId,
    changed: bool,
) -> Result<(), RuntimeError> {
    if !changed {
        return Ok(()); // 予約中の値か、予約が無ければ今の値と同じ
    }
    delay::cancel(cx, PendingKey::Unit(u));
    let Some(wait) = cx.sched.pending.unit_wait(u) else {
        return Ok(());
    };
    if wait.is_empty() {
        return Ok(());
    }
    let (cur, new) = (wait.cur, wait.new);
    match select(cx, u, cur, new) {
        0 => commit(cx, u),
        d => {
            delay::arm(cx, id, d);
            Ok(())
        }
    }
}

/// 単位のネットの遅延を選ぶ (単位ごと。[`super::delay`] のモジュールの doc)。メンバの信号の宣言の幅が 1 なら
/// Table 28-9、2 以上なら §10.3.3 の規則を単位の値の全体に当てはめる。
fn select(cx: &RtCtx<'_>, u: UnitId, cur: Summary, new: Summary) -> u64 {
    let design = cx.design;
    let unit = &design.nets.units[u];
    let Some(d) = unit.delay else { return 0 };
    let net = design.nets.unit_members(u)[0].sig;
    if design.signals[net].ty.width() == Some(1) {
        let v = match (new.nonzero, new.driven) {
            (0, _) => Logic::L0,
            (_, 0) => Logic::Z,
            _ => new_bit(cx, u),
        };
        return select_delay_scalar(&d, v);
    }
    vector_delay(&d, cur.nonzero == 0, new.nonzero == 0, new.driven == 0)
}

/// 1 ビットの単位の、予約中の値。
fn new_bit(cx: &RtCtx<'_>, u: UnitId) -> Logic {
    let Some(wait) = cx.sched.pending.unit_wait_ref(u) else {
        return Logic::X;
    };
    match cx.design.nets.units[u].mode {
        ResMode::Strength => plane_get(&wait.val, 0).to_logic(),
        ResMode::Res4 { .. } => L64::new(wait.val[0], wait.val[1]).bit(0),
    }
}

/// 強度の単位 `u` のビット `[lo, lo + n)` に、遅延を使わずに書いた (`release`。plan M2 §4.9.6)。予約中の値も同じ値に
/// 直す (古い値に戻らないように)。書くことが無くなった予約は取り消す。
pub(crate) fn amend(cx: &mut RtCtx<'_>, u: UnitId, lo: u32, n: u32) {
    follow_current(cx, u, lo..lo + n);
    if cx.sched.pending.unit_wait(u).is_some_and(|w| w.is_empty()) {
        delay::cancel(cx, PendingKey::Unit(u));
    }
}

/// 強度の単位 `u` のビット `bits` の予約中の値を捨てる (反映のときに今の値のままにする)。
pub(crate) fn follow_current(cx: &mut RtCtx<'_>, u: UnitId, bits: impl IntoIterator<Item = u32>) {
    if let (Some(plane), Some(wait)) = (
        plane_of(cx.design, cx.arena, u),
        cx.sched.pending.unit_wait(u),
    ) {
        for i in bits {
            wait.forget(i, plane_get(plane, i));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 反映
// ---------------------------------------------------------------------------------------------

/// 単位 `u` の予約中の値を書く。変わる最初のビットから最後のビットまでを 1 回で書く (通知の順を、全ビットを書くときと
/// 同じにするため。間のビットは今の値)。
pub(crate) fn commit(cx: &mut RtCtx<'_>, u: UnitId) -> Result<(), RuntimeError> {
    let id = cx.sched.pending.slot_for(PendingKey::Unit(u));
    let Some(mut wait) = cx.sched.pending.set_unit_wait(id, None) else {
        return Ok(());
    };
    let r = match cx.design.nets.units[u].mode {
        ResMode::Res4 { .. } => commit4(cx, u, &mut wait),
        ResMode::Strength => commit_strength(cx, u, &mut wait),
    };
    debug_assert!(wait.is_empty() && wait.cur == wait.new);
    #[cfg(test)]
    assert_eq!(*wait, UnitWait::new(cx, u), "the summary is out of date");
    cx.sched.pending.set_unit_wait(id, Some(wait));
    r
}

/// 単位の今の 4 値 (最初のメンバ) のビット `[lo, hi)` (プレーン分離)。
fn member_words(cx: &RtCtx<'_>, u: UnitId, lo: u32, hi: u32) -> Vec<u64> {
    let m = &cx.design.nets.unit_members(u)[0];
    let nw = words_for(hi - lo);
    let mut out = vec![0u64; 2 * nw];
    for (i, at) in (lo..hi).step_by(64).enumerate() {
        let n = (hi - at).min(64);
        let v = read_bits(cx.design, cx.arena, m.sig, m.elem, m.bit_lo + at, n);
        (out[i], out[nw + i]) = (v.a, v.b);
    }
    out
}

/// `words` (プレーン分離) のビット `i` を `v` にする。
fn put(words: &mut [u64], i: u32, v: Logic) {
    let nw = words.len() / 2;
    let (k, sh) = ((i / 64) as usize, i % 64);
    let v = L64::filled(v, 1);
    words[k] = words[k] & !(1 << sh) | v.a << sh;
    words[nw + k] = words[nw + k] & !(1 << sh) | v.b << sh;
}

fn commit4(cx: &mut RtCtx<'_>, u: UnitId, wait: &mut UnitWait) -> Result<(), RuntimeError> {
    let (Some(lo), nw) = (wait.bits().next(), wait.mask.len()) else {
        return Ok(());
    };
    let (first, end) = wait.words;
    let last = (first..end).rev().find(|&k| wait.mask[k as usize] != 0);
    let last = last.unwrap_or(first);
    let hi = 64 * last + 64 - wait.mask[last as usize].leading_zeros();
    let mut words = member_words(cx, u, lo, hi);
    for k in first..=last {
        let i = k as usize;
        if wait.mask[i] == 0 {
            continue;
        }
        let (s, n, m) = in_word(lo, hi, k);
        let keep = !wait.mask[i];
        let cur = current4(cx, u, k);
        let a = (cur.a & keep | wait.val[i]) & m;
        let b = (cur.b & keep | wait.val[nw + i]) & m;
        patch_planar(
            &mut words,
            hi - lo,
            s - lo,
            n,
            &[a >> (s % 64), b >> (s % 64)],
        );
        (wait.val[i], wait.val[nw + i]) = (0, 0);
        wait.set_mask(k, 0);
    }
    wait.cur = wait.new;
    write_members(cx, u, lo, hi - lo, &words)
}

fn commit_strength(cx: &mut RtCtx<'_>, u: UnitId, wait: &mut UnitWait) -> Result<(), RuntimeError> {
    let unit = &cx.design.nets.units[u];
    let mut bits: Vec<(u32, SVal)> = wait.bits().map(|i| (i, plane_get(&wait.val, i))).collect();
    let (Some(&(lo, _)), Some(&(last, _)), Some(off)) =
        (bits.first(), bits.last(), unit.strength_off)
    else {
        return Ok(());
    };
    // 上書き中のビットの面は書かない (`resolve::commit_strength` と同じ)。
    let forced = match keeps_override(unit) {
        true => forced_unit_bits(cx, u, lo, last + 1),
        false => Vec::new(),
    };
    let mut next = 0;
    let plane = cx.arena.slice_mut(off, plane_words(unit.width));
    bits.retain(|&(i, v)| {
        let cur = plane_get(plane, i);
        while forced.get(next).is_some_and(|r| r.1 <= i) {
            next += 1;
        }
        let keep = forced.get(next).is_none_or(|r| r.0 > i);
        if keep {
            plane_set(plane, i, v);
            wait.note_written(i, cur, v);
        } else {
            wait.forget(i, cur);
        }
        keep
    });
    let (Some(&(lo, _)), Some(&(last, _))) = (bits.first(), bits.last()) else {
        return Ok(());
    };
    let w = last + 1 - lo;
    let mut words = member_words(cx, u, lo, last + 1);
    for &(i, v) in &bits {
        put(&mut words, i - lo, v.to_logic());
    }
    write_members(cx, u, lo, w, &words)?;
    notify_strength(cx, u, lo, w);
    Ok(())
}
