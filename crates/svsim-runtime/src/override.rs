//! 上書き (`force`/`release`、手続きの `assign`/`deassign`。IEEE 1800-2023 §10.6 (記憶)、
//! `docs/milestones/M2/plan.md` §5.1、M2-T12)。
//!
//! # 呼ばれる場所
//! | 入口 | 呼ぶ側 |
//! |---|---|
//! | `force`/`release`/`proc_assign`/`deassign`/`override_write` | `RtCtx` の同名のメソッド (interp の命令) |
//! | `store` | `StoreKind::Overridable` の信号への全部の書き込み: `RtCtx::store` (手続きの代入・NBA の反映・直接の連続代入) と、ネットの解決の結果の書き込み (`net::resolve` の `write_members`) |
//! | `strength_at` | `RtCtx::strength_of` (`Overridable` の信号だけ) |
//! | `forced_unit_bits` | スイッチ網と、`trireg`・網の単位の反映 (`net::switch`、`net::resolve`) |
//!
//! # 状態
//! 信号ごとに 2 つの層を持つ ([`OverrideState`])。優先は `force` > `assign` > 普通の書き込み。
//! - `force` の層: ビットの範囲ごとの持ち主 `(InstId, OverrideSiteId)` (R-8)。値は信号の格納そのもの。
//! - `assign` の層: 変数全体の持ち主と値。`force` の間は格納に見えないので、値を別に持つ
//!   (`release` で `assign` の値に戻る。[要VCS確認 V-91])。
//!
//! # 追従 (`ProcKind::Override`)
//! 持ち主 1 つに追従のスレッドは高々 1 つ ([`OverrideTable::follower`])。連結の左辺の一部だけが別の
//! `force` に置き換わることがあるので、スレッドは持ち主が最後のビットを失ったときに終える。同じ位置を
//! もう一度実行したら作り直す。
//!
//! 追従のスレッドは Active に入れず、**その場で右辺の待ち合わせに登録する**: 同じプロセスが
//! `force w = b; b = 1;` と中断せずに続けたときの `b` の変化を落とさないため (Active から取り出されて
//! 初めて待つのでは遅い。`--sched-order` にもよらない)。
//!
//! 登録は**値を書く前**に行う (最初の値も、追従の書き込みも)。右辺が自分の対象を読んでいて書き込みで変われば、
//! 連続代入と同じくもう一度評価するため ([要VCS確認 V-124]): `force {a, b} = {b, c};` は変わらなくなるまで
//! 評価し直し、`force a = ~a;` は再実行の上限 (`RT0002`、`SchedState::note_run`) で止まる。
//!
//! # 別名 (V-90)
//! 解決単位のメンバが複数ある (`inout` でつながった別の信号など) ビットの `force`/`release`/追従は、`targets` が
//! 単位の全メンバに広げる。別名の相手はインスタンスごとに違うので、特殊化ごとの表 (`OverrideSite`) には書けない。
//! 全メンバが同じ持ち主の同じ右辺のビットになるので、メンバの値は `force` の間も等しい。手続きの `assign` は
//! 変数だけに効くので広げない。
//!
//! # `release` の後の値 (§10.6.2、[要VCS確認 V-91])
//! `assign` が有効ならその値、単位で管理するビット (ネットと、連続のドライバを持つ変数。m-21) は
//! ドライバの解決の値、ほかの変数は今の値のまま。上書きされていなかったビットには何もしない。
//!
//! 駆動の無い `trireg` は、上書きの最後の値を電荷として保つ (z なら x。スイッチ網の中でも外でも同じ。plan §4.9.6、
//! [要VCS確認 V-125])。

use std::collections::BTreeMap;

use svsim_common::WordOffset;
use svsim_logic::ops::select::{Index, index_value, index_value2};
use svsim_logic::strength::{DriveStrength, SVal};
use svsim_logic::{BitRef, LogicRef, words_for};
use svsim_mir::{
    BitSel, ConstRef, InstId, MirDesign, Operand, OverrideKind, OverrideSite, OverrideSiteId,
    SignalId, VType,
};

use crate::ctx::{CtxMode, ResolvedPlace, RtCtx, RuntimeError, ValueRef, get_bits};
use crate::net::resolve::{
    override_unit_bits, patch_planar, refresh_signal_range, release_unit_bits, wake_strength_gates,
};
use crate::net::{delay, read_bits, segs_overlapping, value_offset};
use crate::thread::{ThreadId, kill_thread, spawn_waiting};

/// 上書きの持ち主: `force`/`assign` の文の位置と、それを実行したインスタンス (R-8)。
pub type OverrideOwner = (InstId, OverrideSiteId);

/// `force` されているビットの範囲 1 つ。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ForcedRange {
    /// 値 (配列のネットなら要素) の先頭のワードオフセット。
    pub off: WordOffset,
    /// 先頭のビット。
    pub lo: u32,
    /// 末尾の次のビット (整数でない値は `[0, 1)` で全体を表す)。
    pub hi: u32,
    /// 持ち主。
    pub owner: OverrideOwner,
}

/// 有効な手続きの `assign` (変数全体)。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AssignState {
    /// 持ち主。
    pub owner: OverrideOwner,
    /// 値 (信号の型のワード列)。
    pub words: Vec<u64>,
}

/// 信号 1 個の上書きの状態。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct OverrideState {
    /// `(off, lo)` の昇順で重ならない。
    forces: Vec<ForcedRange>,
    assign: Option<AssignState>,
}

impl OverrideState {
    /// `force` されている範囲 (`(off, lo)` の昇順)。
    pub fn forces(&self) -> &[ForcedRange] {
        &self.forces
    }

    /// 有効な手続きの `assign`。
    pub fn assign(&self) -> Option<&AssignState> {
        self.assign.as_ref()
    }

    /// 値 `off` の `[lo, hi)` に掛かる `force` の範囲 (`[lo, hi)` に切り詰めたもの。昇順)。
    fn forced_in(
        &self,
        off: WordOffset,
        lo: u32,
        hi: u32,
    ) -> impl Iterator<Item = (u32, u32, OverrideOwner)> + '_ {
        self.forces[self.hit_range(off, lo, hi)]
            .iter()
            .map(move |r| (r.lo.max(lo), r.hi.min(hi), r.owner))
    }

    /// 値 `off` の `[lo, hi)` に掛かる範囲の、`forces` の中の位置 (二分探索。`force` が多いベクタを部分ごとに
    /// 解くときに、毎回全部を見ないため。M2-T11c)。
    fn hit_range(&self, off: WordOffset, lo: u32, hi: u32) -> std::ops::Range<usize> {
        if lo >= hi {
            return 0..0;
        }
        // 重ならない昇順の列なので、末尾も昇順。
        let a = self
            .forces
            .partition_point(|r| (r.off.0, r.hi) <= (off.0, lo));
        let n = self.forces[a..].partition_point(|r| (r.off.0, r.lo) < (off.0, hi));
        a..a + n
    }

    /// 値 `off` の `[lo, hi)` のうち `force` されていない範囲 (昇順)。
    fn unforced_in(&self, off: WordOffset, lo: u32, hi: u32) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        let mut at = lo;
        for (a, b, _) in self.forced_in(off, lo, hi) {
            if at < a {
                out.push((at, a));
            }
            at = b;
        }
        if at < hi {
            out.push((at, hi));
        }
        out
    }
}

/// 持ち主 1 つの状態。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct OwnerState {
    /// 持っている量 (`force` のビット数か、`assign` の変数の数)。0 になったら終わり。
    held: u64,
    /// 追従のスレッド (右辺が信号を読まなければ `None`。m-18)。
    follower: Option<ThreadId>,
}

/// 上書きの表 (`SchedState` の一部。plan M2 §5.1)。`BTreeMap` なので反復順は決定的。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct OverrideTable {
    /// 上書き中の信号だけを持つ。
    states: BTreeMap<SignalId, OverrideState>,
    /// 有効な持ち主だけを持つ。
    owners: BTreeMap<OverrideOwner, OwnerState>,
}

impl OverrideTable {
    /// 上書き中の信号が無いか。
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// 信号の状態 (上書き中でなければ `None`)。
    pub fn get(&self, sig: SignalId) -> Option<&OverrideState> {
        self.states.get(&sig)
    }

    /// 持ち主の追従のスレッド。
    pub fn follower(&self, owner: OverrideOwner) -> Option<ThreadId> {
        self.owners.get(&owner).and_then(|o| o.follower)
    }

    /// 内容ハッシュ (`SchedState::content_hash`、m-17) に入れるワード列を `out` に足す。
    pub(crate) fn digest(&self, out: &mut Vec<u64>) {
        let owner = |o: OverrideOwner| [u64::from(o.0.as_u32()), u64::from(o.1.as_u32())];
        for (s, st) in &self.states {
            out.extend([u64::from(s.as_u32()), st.forces.len() as u64]);
            for r in &st.forces {
                out.extend([r.off.0, r.lo, r.hi].map(u64::from));
                out.extend(owner(r.owner));
            }
            out.push(st.assign.as_ref().map_or(0, |a| a.words.len() as u64));
            if let Some(a) = &st.assign {
                out.extend(owner(a.owner));
                out.extend(&a.words);
            }
        }
        out.push(u64::MAX);
        for (&o, st) in &self.owners {
            out.extend(owner(o));
            out.extend([
                st.held,
                st.follower.map_or(u64::MAX, |t| u64::from(t.as_u32())),
            ]);
        }
    }

    /// 持ち主の量を `n` 減らし、0 になったら `gone` に足す。
    fn give_up(&mut self, owner: OverrideOwner, n: u64, gone: &mut Vec<OverrideOwner>) {
        let st = self.owners.entry(owner).or_default();
        debug_assert!(st.held >= n);
        st.held -= n;
        if st.held == 0 {
            gone.push(owner);
        }
    }

    /// 上書きの無くなった信号を表から外す。
    fn drop_if_empty(&mut self, sig: SignalId) {
        if self
            .states
            .get(&sig)
            .is_some_and(|s| s.forces.is_empty() && s.assign.is_none())
        {
            self.states.remove(&sig);
        }
    }

    /// 対象の範囲の `force` を外し、実際に外した範囲を返す。
    fn unforce(&mut self, t: &Target, gone: &mut Vec<OverrideOwner>) -> Vec<(u32, u32)> {
        let Some(st) = self.states.get_mut(&t.sig) else {
            return Vec::new();
        };
        let hit: Vec<_> = st.forced_in(t.off, t.lo, t.hi).collect();
        if hit.is_empty() {
            return Vec::new();
        }
        let at = st.hit_range(t.off, t.lo, t.hi);
        // 両端の範囲の、対象の外に残る部分。
        let (first, last) = (st.forces[at.start], st.forces[at.end - 1]);
        let left = (first.lo < t.lo).then_some(ForcedRange { hi: t.lo, ..first });
        let right = (t.hi < last.hi).then_some(ForcedRange { lo: t.hi, ..last });
        st.forces.splice(at, left.into_iter().chain(right));
        self.drop_if_empty(t.sig);
        hit.into_iter()
            .map(|(a, b, owner)| {
                self.give_up(owner, u64::from(b - a), gone);
                (a, b)
            })
            .collect()
    }

    /// 対象の範囲を `owner` の `force` にする (前の `force` は外してあること)。
    fn add_force(&mut self, t: &Target, owner: OverrideOwner) {
        let v = &mut self.states.entry(t.sig).or_default().forces;
        let i = v.partition_point(|r| (r.off.0, r.lo) < (t.off.0, t.lo));
        v.insert(
            i,
            ForcedRange {
                off: t.off,
                lo: t.lo,
                hi: t.hi,
                owner,
            },
        );
        self.owners.entry(owner).or_default().held += u64::from(t.hi - t.lo);
    }
}

// ---------------------------------------------------------------------------------------------
// 対象
// ---------------------------------------------------------------------------------------------

/// インスタンスで解決した上書きの対象 1 つ (信号の範囲の外は切り詰めてある)。
#[derive(Clone, Copy, Debug)]
struct Target {
    sig: SignalId,
    /// 配列のネットなら要素の通し番号。
    elem: Option<u64>,
    off: WordOffset,
    /// ビットの範囲 `[lo, hi)`。整数でない値は `[0, 1)`。
    lo: u32,
    hi: u32,
    /// `lo` に当たる右辺のビット。
    src_lo: u32,
}

/// 定数の添字の値 (X/Z を含むなら `None`)。
fn const_index(design: &MirDesign, c: ConstRef) -> Option<i64> {
    let words = design.consts.words(c);
    let VType::Int {
        width,
        signed,
        four_state,
    } = design.consts.ty(c)
    else {
        return None;
    };
    let i = if four_state {
        index_value(LogicRef::from_planar(width, words), signed)
    } else {
        index_value2(BitRef::new(width, words), signed)
    };
    match i {
        Index::Value(v) => Some(v),
        Index::Unknown => None,
    }
}

/// 位置 `site` の情報。
fn site_info(design: &MirDesign, inst: InstId, site: OverrideSiteId) -> &OverrideSite {
    &design.specs[design.insts[inst].spec].overrides[site]
}

/// 位置の対象をインスタンス `inst` で解決する。範囲外の要素・ビットは対象にしない (§11.5.1)。
///
/// 戻り値の範囲は互いに重ならない。`force`/`release` では、対象のビットの単位のメンバを全部含む (V-90)。
/// 左辺の複数のビットが同じ格納か同じ単位のビットを指すとき (`force {a, a} = …`、`inout` で互いにつながった
/// 2 ビット) は、右辺の最も下位のビットを使う (規格に規定は無い。順に書くと、追従のたびに値が往復する)。
///
/// 順は、別名も重なりも無ければ宣言の順、あれば (信号, 位置) の昇順。
fn targets(design: &MirDesign, inst: InstId, site: &OverrideSite) -> Vec<Target> {
    let direct = direct_targets(design, inst, site);
    let force = site.kind == OverrideKind::Force;
    if (force && direct.iter().any(|t| has_alias(design, t))) || overlapping(&direct) {
        expand(design, &direct, force)
    } else {
        direct
    }
}

/// 対象 `t` のビットに、メンバが複数の単位のビットがあるか。
fn has_alias(design: &MirDesign, t: &Target) -> bool {
    segs_overlapping(design, t.sig, t.elem, t.lo, t.hi - t.lo)
        .iter()
        .any(|g| design.nets.units[g.unit].members.len() > 1)
}

/// 範囲が重なる対象があるか。
fn overlapping(ts: &[Target]) -> bool {
    if ts.len() < 2 {
        return false;
    }
    let mut v: Vec<_> = ts.iter().map(|t| (t.sig, t.off.0, t.lo, t.hi)).collect();
    v.sort_unstable();
    v.windows(2)
        .any(|w| (w[0].0, w[0].1) == (w[1].0, w[1].1) && w[1].2 < w[0].3)
}

/// 使用済みのビットの範囲 (鍵ごとに `先頭 → 末尾の次`。重ならず、くっついた範囲は 1 つにする)。
type Claimed<K> = BTreeMap<K, BTreeMap<u32, u32>>;

/// 鍵 `key` の `[lo, hi)` のうち、まだ使っていない範囲 (昇順) を使用済みにして返す。
fn claim<K: Ord>(used: &mut Claimed<K>, key: K, lo: u32, hi: u32) -> Vec<(u32, u32)> {
    let m = used.entry(key).or_default();
    // `[lo, hi)` に掛かるか接する範囲 (前から始まるものは高々 1 つ)。
    let from = match m.range(..lo).next_back() {
        Some((&s, &e)) if e >= lo => s,
        _ => lo,
    };
    let hit: Vec<(u32, u32)> = m.range(from..=hi).map(|(&s, &e)| (s, e)).collect();
    let (mut free, mut at) = (Vec::new(), lo);
    let (mut s0, mut e0) = (lo, hi);
    for (s, e) in hit {
        if at < s.min(hi) {
            free.push((at, s.min(hi)));
        }
        at = at.max(e);
        (s0, e0) = (s0.min(s), e0.max(e));
        m.remove(&s);
    }
    if at < hi {
        free.push((at, hi));
    }
    m.insert(s0, e0);
    free
}

/// 対象を重なりの無い範囲に分け、`alias` なら単位の全メンバに広げる ([`targets`])。
///
/// 使用済みのビットは、単位で管理するビットなら単位のビットごとに数える (別名どうしが同じ右辺のビットになる)。
fn expand(design: &MirDesign, direct: &[Target], alias: bool) -> Vec<Target> {
    let mut by_src: Vec<Target> = direct.to_vec();
    by_src.sort_unstable_by_key(|t| t.src_lo);
    let mut out: Vec<Target> = Vec::new();
    let mut used_bits = Claimed::new();
    let mut used_units = Claimed::new();
    for t in &by_src {
        // 単位で管理しない範囲 `[lo, hi)`。
        let mut plain = |lo: u32, hi: u32| {
            for (a, b) in claim(&mut used_bits, (t.sig, t.off.0), lo, hi) {
                out.push(Target {
                    lo: a,
                    hi: b,
                    src_lo: t.src_lo + (a - t.lo),
                    ..*t
                });
            }
        };
        if !alias {
            plain(t.lo, t.hi);
            continue;
        }
        let mut at = t.lo;
        let mut managed = Vec::new();
        for g in segs_overlapping(design, t.sig, t.elem, t.lo, t.hi - t.lo) {
            let (a, b) = (t.lo.max(g.sig_bit_lo), t.hi.min(g.sig_bit_lo + g.width));
            if at < a {
                plain(at, a);
            }
            at = b;
            let ulo = g.unit_bit_lo + (a - g.sig_bit_lo);
            managed.push((g.unit, ulo, ulo + (b - a), t.src_lo + (a - t.lo)));
        }
        if at < t.hi {
            plain(at, t.hi);
        }
        for (u, ulo, uhi, src) in managed {
            for (a, b) in claim(&mut used_units, u, ulo, uhi) {
                for m in design.nets.unit_members(u) {
                    let Some(off) = value_offset(design, m.sig, m.elem) else {
                        continue;
                    };
                    out.push(Target {
                        sig: m.sig,
                        elem: m.elem,
                        off,
                        lo: m.bit_lo + a,
                        hi: m.bit_lo + b,
                        src_lo: src + (a - ulo),
                    });
                }
            }
        }
    }
    // 単位の境目で切れた範囲をつなぎ直す (1 つの信号への書き込みを 1 回にまとめる)。
    out.sort_unstable_by_key(|t| (t.sig, t.off.0, t.lo));
    out.dedup_by(|t, p| {
        let next = t.sig == p.sig
            && t.off == p.off
            && t.lo == p.hi
            && t.src_lo == p.src_lo + (p.hi - p.lo);
        if next {
            p.hi = t.hi;
        }
        next
    });
    debug_assert!(!overlapping(&out));
    out
}

/// 位置の左辺そのものの対象 (宣言の順。別名に広げる前)。
fn direct_targets(design: &MirDesign, inst: InstId, site: &OverrideSite) -> Vec<Target> {
    let mut out = Vec::with_capacity(site.targets.len());
    // 連結の左辺は先頭が最上位なので、後ろから右辺のビットを数える (§11.4.12)。
    let mut src_at = 0u32;
    for t in site.targets.iter().rev() {
        let slot = design.slot(inst, t.slot);
        let info = &design.signals[slot.sig];
        let fw = info.ty.width().unwrap_or(1);
        let (lo, w) = match t.sel.bits {
            BitSel::Const { lo, width } => (lo, width),
            // 動的な選択は検証器が拒否する。
            BitSel::All | BitSel::Dyn { .. } => (0, fw),
        };
        let base = src_at;
        src_at += w;
        let (elem, off) = match (&info.storage.array, t.sel.elem) {
            (Some(a), Some(r)) => {
                let idx: Option<Vec<i64>> = r
                    .get(&site.args)
                    .unwrap_or(&[])
                    .iter()
                    .map(|o| match o {
                        Operand::Const(c) => const_index(design, *c),
                        _ => None,
                    })
                    .collect();
                let Some(lin) = idx.and_then(|i| a.linear_index(&i)) else {
                    continue;
                };
                let Some(off) = a.elem_offset_linear(slot.off, lin) else {
                    continue;
                };
                (Some(lin), off)
            }
            _ => (None, slot.off),
        };
        let (s, e) = (lo.max(0), lo.saturating_add(i64::from(w)).min(fw.into()));
        if s >= e {
            continue;
        }
        out.push(Target {
            sig: slot.sig,
            elem,
            off,
            lo: s as u32,
            hi: e as u32,
            src_lo: base + (s - lo) as u32,
        });
    }
    out.reverse();
    out
}

// ---------------------------------------------------------------------------------------------
// 値の書き込み
// ---------------------------------------------------------------------------------------------

/// 整数の値 `src` のビット `[lo, lo + w)` をプレーン分離の 4 値にする (2 値の bval は 0)。
fn take(src: ValueRef<'_>, lo: u32, w: u32) -> Vec<u64> {
    let snw = words_for(src.ty.width().unwrap_or(64)).min(src.words.len());
    let (a, b) = src.words.split_at(snw);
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

/// 信号の値 `(sig, off)` の `ranges` (昇順) に `src` を書く。`src` のビット `src_lo` が信号のビット `lo` に
/// 当たる。変化の通知は 1 回にまとめる (間の書かないビットは今の値のまま)。
fn write_ranges(
    cx: &mut RtCtx<'_>,
    (sig, off): (SignalId, WordOffset),
    lo: u32,
    src: ValueRef<'_>,
    src_lo: u32,
    ranges: &[(u32, u32)],
) {
    let (Some(&(s, _)), Some(&(_, e))) = (ranges.first(), ranges.last()) else {
        return;
    };
    let ty = cx.design.signals[sig].ty;
    let place = ResolvedPlace {
        sig,
        off,
        bit_lo: s,
        width: e - s,
    };
    if !ty.is_int() {
        return cx.write_signal(place, src);
    }
    let w = e - s;
    let buf = if let [_] = ranges {
        take(src, src_lo + (s - lo), w)
    } else {
        let cur = ValueRef::new(ty, cx.arena.slice(off, ty.storage_words()));
        let mut buf = take(cur, s, w);
        for &(a, b) in ranges {
            patch_planar(
                &mut buf,
                w,
                a - s,
                b - a,
                &take(src, src_lo + (a - lo), b - a),
            );
        }
        buf
    };
    cx.write_signal(place, ValueRef::new(VType::int(w, false, true), &buf));
}

/// 右辺のうち対象 `t` (変数全体) に当たる値を、信号の型のワード列にする (§6.11.2: 2 値には X/Z が 0 で入る)。
fn assign_words(ty: VType, src: ValueRef<'_>, t: &Target) -> Vec<u64> {
    let VType::Int {
        width, four_state, ..
    } = ty
    else {
        return src.words.to_vec();
    };
    let mut v = take(src, t.src_lo, width);
    if !four_state {
        let (a, b) = v.split_at_mut(words_for(width));
        for (a, b) in a.iter_mut().zip(b) {
            *a &= !*b;
        }
        v.truncate(words_for(width));
    }
    v
}

// ---------------------------------------------------------------------------------------------
// 文
// ---------------------------------------------------------------------------------------------

/// Postponed 領域では上書きを変えられない (§4.4.2.9、N-7)。
fn check_mode(
    cx: &RtCtx<'_>,
    inst: InstId,
    site: OverrideSiteId,
) -> Result<Vec<Target>, RuntimeError> {
    let info = site_info(cx.design, inst, site);
    if cx.mode == CtxMode::Postponed {
        let sig = cx.design.slot(inst, info.targets[0].slot).sig;
        return Err(RuntimeError::PostponedStore { sig });
    }
    Ok(targets(cx.design, inst, info))
}

/// 何も持たなくなった持ち主を表から外し、追従のスレッドを終える。
fn retire(cx: &mut RtCtx<'_>, gone: Vec<OverrideOwner>) -> Result<(), RuntimeError> {
    for o in gone {
        let table = &mut cx.sched.overrides.owners;
        // 同じ文がすぐに取り直していれば残す。
        if table.get(&o).is_some_and(|s| s.held == 0)
            && let Some(OwnerState {
                follower: Some(th), ..
            }) = table.remove(&o)
        {
            kill_thread(cx, th)?;
        }
    }
    Ok(())
}

/// 前の実行の追従のスレッドを終える (同じ位置の再実行)。
fn stop_follower(cx: &mut RtCtx<'_>, owner: OverrideOwner) -> Result<(), RuntimeError> {
    let st = cx.sched.overrides.owners.get_mut(&owner);
    match st.and_then(|s| s.follower.take()) {
        Some(th) => kill_thread(cx, th),
        None => Ok(()),
    }
}

/// 右辺の追従を始める。値を書く前に呼ぶ (モジュールの doc の「追従」)。
fn start_follower(cx: &mut RtCtx<'_>, owner: OverrideOwner) -> Result<(), RuntimeError> {
    let Some(body) = site_info(cx.design, owner.0, owner.1).body else {
        return Ok(()); // 右辺が信号を読まない (m-18)
    };
    if cx.sched.overrides.owners.contains_key(&owner) {
        let th = spawn_waiting(cx, owner.0, body)?;
        cx.sched.overrides.owners.entry(owner).or_default().follower = Some(th);
    }
    Ok(())
}

/// `force` (§10.6.2): `inst` の位置 `site` の対象を `src` で上書きする。
pub(crate) fn force(
    cx: &mut RtCtx<'_>,
    inst: InstId,
    site: OverrideSiteId,
    src: ValueRef<'_>,
) -> Result<(), RuntimeError> {
    let ts = check_mode(cx, inst, site)?;
    let owner = (inst, site);
    stop_follower(cx, owner)?;
    let mut gone = Vec::new();
    for t in &ts {
        cx.sched.overrides.unforce(t, &mut gone);
        cx.sched.overrides.add_force(t, owner);
    }
    retire(cx, gone)?;
    start_follower(cx, owner)?;
    for t in &ts {
        write_ranges(cx, (t.sig, t.off), t.lo, src, t.src_lo, &[(t.lo, t.hi)]);
        override_unit_bits(cx, t.sig, t.elem, t.lo, t.hi - t.lo);
        // 4 値が同じでも強度は strong に変わりうる (R-2)。
        wake_strength_gates(cx, t.sig, t.elem, t.lo, t.hi - t.lo);
    }
    Ok(())
}

/// `release` (§10.6.2)。戻る値はモジュールの doc。
pub(crate) fn release(
    cx: &mut RtCtx<'_>,
    inst: InstId,
    site: OverrideSiteId,
) -> Result<(), RuntimeError> {
    let ts = check_mode(cx, inst, site)?;
    // 期限が今の時刻の予約は、上書き中のビットに書かれないように先に反映する (`net::delay`)。
    for t in &ts {
        for g in segs_overlapping(cx.design, t.sig, t.elem, t.lo, t.hi - t.lo) {
            delay::flush_unit(cx, g.unit)?;
        }
    }
    let mut gone = Vec::new();
    let freed: Vec<_> = ts
        .iter()
        .map(|t| cx.sched.overrides.unforce(t, &mut gone))
        .collect();
    retire(cx, gone)?;
    let mut units = Vec::new();
    for (t, ranges) in ts.iter().zip(freed) {
        if ranges.is_empty() {
            continue;
        }
        let assigned = cx.sched.overrides.get(t.sig).and_then(|s| s.assign.clone());
        if let Some(a) = assigned {
            let v = ValueRef::new(cx.design.signals[t.sig].ty, &a.words);
            write_ranges(cx, (t.sig, t.off), 0, v, 0, &ranges);
            let (lo, hi) = (ranges[0].0, ranges[ranges.len() - 1].1);
            wake_strength_gates(cx, t.sig, t.elem, lo, hi - lo);
        } else {
            // 強度を読むゲートとスイッチ網もここから起きる。
            // 単位で管理しないビット (手続きだけが書く変数) には書かない = 値を保つ。
            for (a, b) in ranges {
                refresh_signal_range(cx, t.sig, t.elem, a, b - a, &mut units)?;
            }
        }
    }
    release_unit_bits(cx, units)
}

/// `assign` の層の値 `words` を格納に書く (`force` されているビットを除く)。
fn write_assigned(cx: &mut RtCtx<'_>, t: &Target, words: &[u64]) {
    let Some(st) = cx.sched.overrides.get(t.sig) else {
        return;
    };
    let ranges = st.unforced_in(t.off, t.lo, t.hi);
    let v = ValueRef::new(cx.design.signals[t.sig].ty, words);
    write_ranges(cx, (t.sig, t.off), 0, v, 0, &ranges);
}

/// 手続きの `assign` (§10.6.1)。`force` 中の変数では値だけを覚え、`release` で見えるようになる。
pub(crate) fn proc_assign(
    cx: &mut RtCtx<'_>,
    inst: InstId,
    site: OverrideSiteId,
    src: ValueRef<'_>,
) -> Result<(), RuntimeError> {
    let ts = check_mode(cx, inst, site)?;
    let owner = (inst, site);
    stop_follower(cx, owner)?;
    let mut gone = Vec::new();
    let mut values = Vec::with_capacity(ts.len());
    for t in &ts {
        let words = assign_words(cx.design.signals[t.sig].ty, src, t);
        let table = &mut cx.sched.overrides;
        let st = table.states.entry(t.sig).or_default();
        let old = st.assign.replace(AssignState {
            owner,
            words: words.clone(),
        });
        if let Some(old) = old {
            table.give_up(old.owner, 1, &mut gone);
        }
        table.owners.entry(owner).or_default().held += 1;
        values.push(words);
    }
    retire(cx, gone)?;
    start_follower(cx, owner)?;
    for (t, words) in ts.iter().zip(&values) {
        write_assigned(cx, t, words);
    }
    Ok(())
}

/// `deassign` (§10.6.1)。変数は値を保つ。
pub(crate) fn deassign(
    cx: &mut RtCtx<'_>,
    inst: InstId,
    site: OverrideSiteId,
) -> Result<(), RuntimeError> {
    let mut gone = Vec::new();
    for t in check_mode(cx, inst, site)? {
        let table = &mut cx.sched.overrides;
        let old = table.states.get_mut(&t.sig).and_then(|s| s.assign.take());
        if let Some(old) = old {
            table.give_up(old.owner, 1, &mut gone);
            table.drop_if_empty(t.sig);
        }
    }
    retire(cx, gone)
}

/// 追従の本体 (`ProcKind::Override`) が、右辺の新しい値 `src` を位置 `site` の対象に書く。
/// 今もこの位置が持っているビットだけを書く (一部を別の `force` が置き換えていることがある)。
pub(crate) fn override_write(
    cx: &mut RtCtx<'_>,
    inst: InstId,
    site: OverrideSiteId,
    src: ValueRef<'_>,
) -> Result<(), RuntimeError> {
    let owner = (inst, site);
    let info = site_info(cx.design, inst, site);
    let kind = info.kind;
    let ts = check_mode(cx, inst, site)?;
    // 自分の書き込みで右辺が変わったらもう一度実行するように、書く前に待ち合わせに登録する。この後の
    // `Suspend::Wait` は登録し直さない (`SchedState::wait_on`)。強制終了の印が付いた後のスレッドは、持ち主の
    // 追従ではなくなっている。
    let me = cx.sched.current;
    if let Some(sens) = info.sens
        && cx.sched.overrides.follower(owner) == Some(me)
    {
        cx.sched.wait_on(cx.design, me, inst, sens);
    }
    for t in ts {
        let Some(st) = cx.sched.overrides.states.get_mut(&t.sig) else {
            continue;
        };
        match kind {
            OverrideKind::Force => {
                let mine: Vec<(u32, u32)> = st
                    .forced_in(t.off, t.lo, t.hi)
                    .filter(|r| r.2 == owner)
                    .map(|(a, b, _)| (a, b))
                    .collect();
                write_ranges(cx, (t.sig, t.off), t.lo, src, t.src_lo, &mine);
                for (a, b) in mine {
                    override_unit_bits(cx, t.sig, t.elem, a, b - a);
                }
            }
            OverrideKind::Assign => {
                if let Some(a) = st.assign.as_mut().filter(|a| a.owner == owner) {
                    let words = assign_words(cx.design.signals[t.sig].ty, src, &t);
                    a.words.clone_from(&words);
                    write_assigned(cx, &t, &words);
                }
            }
        }
    }
    Ok(())
}

/// `StoreKind::Overridable` の信号への書き込み: 上書き中のビットを除いて書く。
pub(crate) fn store(
    cx: &mut RtCtx<'_>,
    dst: ResolvedPlace,
    src: ValueRef<'_>,
) -> Result<(), RuntimeError> {
    let Some(st) = cx.sched.overrides.get(dst.sig) else {
        cx.write_signal(dst, src);
        return Ok(());
    };
    if st.assign.is_some() {
        return Ok(()); // 変数全体
    }
    let (lo, hi) = match cx.design.signals[dst.sig].ty.width() {
        Some(fw) => (dst.bit_lo, dst.bit_lo.saturating_add(dst.width).min(fw)),
        None => (0, 1),
    };
    if lo < hi {
        let ranges = st.unforced_in(dst.off, lo, hi);
        write_ranges(cx, (dst.sig, dst.off), lo, src, 0, &ranges);
    }
    Ok(())
}

/// 上書き中のビットの強度付きの値 (上書き中でなければ `None` = ドライバの解決の値を使う)。
/// `force` の値は強度 strong (z は HiZ)。
pub(crate) fn strength_at(
    cx: &RtCtx<'_>,
    sig: SignalId,
    elem: Option<u64>,
    bit: u32,
) -> Option<SVal> {
    let st = cx.sched.overrides.get(sig)?;
    let off = value_offset(cx.design, sig, elem)?;
    st.forced_in(off, bit, bit + 1).next()?;
    let v = read_bits(cx.design, cx.arena, sig, elem, bit, 1).bit(0);
    Some(SVal::from_logic(v, DriveStrength::STRONG))
}

/// 単位 `u` のビット `[lo, hi)` のうち `force` されている範囲 (昇順)。`force` は単位の全メンバに広げてある
/// ([`targets`]) ので、先頭のメンバだけを見る。
pub(crate) fn forced_unit_bits(
    cx: &RtCtx<'_>,
    u: svsim_mir::UnitId,
    lo: u32,
    hi: u32,
) -> Vec<(u32, u32)> {
    if cx.sched.overrides.is_empty() {
        return Vec::new();
    }
    let m = &cx.design.nets.unit_members(u)[0];
    let st = cx.sched.overrides.get(m.sig);
    let off = value_offset(cx.design, m.sig, m.elem);
    let (Some(st), Some(off)) = (st, off) else {
        return Vec::new();
    };
    st.forced_in(off, m.bit_lo + lo, m.bit_lo + hi)
        .map(|(a, b, _)| (a - m.bit_lo, b - m.bit_lo))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use svsim_common::Idx;
    use svsim_mir::{
        BitSensTable, FuncId, GateId, GateInfo, GateKind, LocalSigId, SigPlace, StoreKind,
    };

    use super::*;
    use crate::ctx::{Backend, FuncOutcome, Suspend};
    use crate::frame::FrameRef;
    use crate::sched::ActiveItem;
    use crate::sim::{SimOptions, Simulation};

    struct NoBackend;
    impl Backend for NoBackend {
        fn run_proc(&mut self, _: ThreadId, _: &mut RtCtx<'_>) -> Suspend {
            Suspend::Done
        }
        fn run_func(
            &mut self,
            _: FuncId,
            _: InstId,
            _: FrameRef,
            _: &mut RtCtx<'_>,
        ) -> Result<FuncOutcome, RuntimeError> {
            Ok(FuncOutcome::Done)
        }
    }

    /// `force` の範囲の検索と取り外し (二分探索) を、1 ビットずつの愚直な模型と比べる (§10.6.2)。
    #[test]
    fn forced_ranges_match_a_bit_model() {
        let mut x = 0x2545_f491_4f6c_dd1d_u64;
        let mut rnd = move |n: u32| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ((x >> 11) % u64::from(n)) as u32
        };
        let sig = SignalId::new(0);
        const W: u32 = 24;
        let mut table = OverrideTable::default();
        // 要素 2 つ (`off` = 10, 14) × ビット。
        let mut model = [[None::<OverrideOwner>; W as usize]; 2];
        for _ in 0..20_000 {
            let e = rnd(2) as usize;
            let off = WordOffset([10, 14][e]);
            let lo = rnd(W);
            let hi = lo + 1 + rnd(W - lo);
            let bits = lo as usize..hi as usize;
            let t = Target {
                sig,
                elem: Some(e as u64),
                off,
                lo,
                hi,
                src_lo: 0,
            };
            if let Some(st) = table.get(sig) {
                let got: Vec<_> = st
                    .forced_in(off, lo, hi)
                    .flat_map(|(a, b, o)| (a..b).map(move |i| (i as usize, o)))
                    .collect();
                let want: Vec<_> = bits
                    .clone()
                    .filter_map(|i| model[e][i].map(|o| (i, o)))
                    .collect();
                assert_eq!(got, want);
            }
            let freed = table.unforce(&t, &mut Vec::new());
            let freed: Vec<_> = freed
                .into_iter()
                .flat_map(|(a, b)| a as usize..b as usize)
                .collect();
            let want: Vec<_> = bits.clone().filter(|&i| model[e][i].is_some()).collect();
            assert_eq!(freed, want);
            model[e][bits.clone()].fill(None);
            if rnd(3) > 0 {
                let owner = (InstId::new(0), OverrideSiteId::new(rnd(5) as usize));
                table.add_force(&t, owner);
                model[e][bits].fill(Some(owner));
            }
            for owner in 0..5 {
                let owner = (InstId::new(0), OverrideSiteId::new(owner));
                let held = model.iter().flatten().filter(|&&o| o == Some(owner));
                let got = table.owners.get(&owner).map_or(0, |o| o.held);
                assert_eq!(got, held.count() as u64);
            }
        }
    }

    /// R-2: 4 値の変わらない `force`/`release` でも、強度を読むゲートを起こす (強度は変わりうる)。
    /// 列に入ることだけを見るので、ゲートの端子の無い (検証器を通らない) 設計を使う。
    #[test]
    fn strength_readers_are_woken() {
        let mut d = crate::net::empty_design();
        let s0 = SignalId::new(0);
        d.signals[s0].store = StoreKind::Overridable;
        let span = d.signals[s0].span;
        d.nets.gates.push(GateInfo {
            kind: GateKind::Mos {
                ctl_high: true,
                resistive: false,
            },
            pins: 0..0,
            strength: DriveStrength::STRONG,
            delay: None,
            inst: InstId::new(0),
            span,
        });
        d.nets.gate_strength_sens =
            BitSensTable::from_entries(d.signals.len(), vec![(s0, 0, GateId::new(0))]);
        for spec in d.specs.iter_mut() {
            spec.overrides.push(OverrideSite {
                kind: OverrideKind::Force,
                targets: vec![SigPlace::whole(LocalSigId::new(0))],
                args: vec![],
                body: None,
                sens: None,
                span,
            });
        }
        let out = Box::new(crate::output::MemorySink::new());
        let gate = [ActiveItem::Gate(GateId::new(0))];
        for released in [false, true] {
            let mut s = Simulation::new(
                Arc::new(d.clone()),
                NoBackend,
                SimOptions::default(),
                out.clone(),
            );
            s.test_init();
            let (inst, site) = (InstId::new(0), OverrideSiteId::new(0));
            let x = ValueRef::new(VType::LOGIC1, &[1, 1]); // 今の値と同じ
            let mut cx = s.test_cx();
            force(&mut cx, inst, site, x).unwrap();
            if released {
                assert_eq!(cx.sched.pop_active(), Some(gate[0]));
                release(&mut cx, inst, site).unwrap();
            }
            assert_eq!(s.sched().active().collect::<Vec<_>>(), gate);
        }
    }
}
