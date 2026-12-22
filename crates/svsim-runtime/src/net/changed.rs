//! 変化したビットの集合と、それを読む連続代入・ゲート・スイッチ網の検索 (M2 plan §4.4 の 4・5、M2-T11c、M2-T11d)。
//!
//! ゲートの端子とスイッチの制御は 1 ビットなので、ベクタ (と配列) の信号では、実際に変わったビットを読むものだけを
//! 起こす。信号単位で起こすと、ベクタ 1 本に読み手が N 個ある設計で、1 ビットの変化に N に比例する費用が掛かる。
//! 連続代入・ポート接続の本体が定数の選択だけを読むときも、読む範囲に変わったビットがあるものだけを起こす
//! ([`svsim_mir::sens`])。起こす順は信号単位のときと同じく、1 回の書き込みにつき `ProcInstId` 順・`GateId` 順・
//! `CompId` 順。

use std::ops::Range;

use svsim_common::WordArena;
use svsim_logic::words_for;
use svsim_mir::net::sens_pos;
use svsim_mir::{BitSens, PartReaders, ProcInstId, SignalInfo, VType};

use crate::ctx::ResolvedPlace;

/// 1 回の書き込みで変わったビット (作業領域。中身は呼び出しの間で空)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct ChangedBits {
    /// 書いた範囲を含むワード (1 ビットだけを書いたなら、そのビット) の先頭のビットの位置 ([`sens_pos`])。
    pos: u64,
    /// `pos` からのビットごとに、変わったなら 1。[`after`](Self::after) の前は、古い aval と bval を並べたもの。
    words: Vec<u64>,
    /// 1 プレーンが 1 ワードに収まる値の、古い aval と bval ([`after`](Self::after) まで)。
    old: [u64; 2],
}

/// `dst` の書く範囲の、信号の中に収まる幅 (整数でなければ 0)。
fn window(ty: VType, dst: &ResolvedPlace) -> u32 {
    ty.width()
        .map_or(0, |fw| dst.width.min(fw.saturating_sub(dst.bit_lo)))
}

/// 読み手がこの数以下なら、変わったビットから検索せずに、読み手の全部を調べる。
const FEW_READERS: usize = 8;

/// 値の 1 プレーンが 1 ワードに収まる整数なら、格納のワード数。
#[inline]
fn one_word(ty: VType) -> Option<u32> {
    let w = ty.width()?;
    (1..=64).contains(&w).then(|| ty.storage_words())
}

/// `dst` の書く範囲 (幅 `w`、1 以上) に掛かるワードの、格納の中の位置 (aval の面の中)。ワードの中の書かないビットは変わら
/// ないので、ワードごとに写して比べてよい。
fn span(dst: &ResolvedPlace, w: u32) -> Range<usize> {
    (dst.bit_lo / 64) as usize..words_for(dst.bit_lo + w)
}

impl ChangedBits {
    /// 信号 `info` の `dst` に書く前に呼ぶ: 古い値を覚える。
    #[inline]
    pub(crate) fn before(&mut self, arena: &WordArena, info: &SignalInfo, dst: &ResolvedPlace) {
        let elem = info
            .storage
            .array
            .as_ref()
            .map(|a| u64::from((dst.off.0 - info.storage.off.0) / a.elem_words.max(1)));
        self.words.clear();
        if let Some(w) = one_word(info.ty) {
            // 書く範囲だけでなく値の全体を比べる。
            self.pos = sens_pos(elem, 0);
            let old = arena.slice(dst.off, w);
            self.old = [old[0], if w > 1 { old[1] } else { 0 }];
            return;
        }
        let w = window(info.ty, dst);
        // 1 ビットなら、変化したかどうかだけで決まる。
        if w <= 1 {
            self.pos = sens_pos(elem, dst.bit_lo);
            return;
        }
        self.pos = sens_pos(elem, dst.bit_lo / 64 * 64);
        let r = span(dst, w);
        let value = arena.slice(dst.off, info.ty.storage_words());
        for plane in value.chunks_exact(words_for(info.ty.width().unwrap_or(0))) {
            self.words.extend_from_slice(&plane[r.clone()]);
        }
    }

    /// `dst` に書いて、値が変わった後に呼ぶ: 変わったビットを求める。
    #[inline]
    pub(crate) fn after(&mut self, arena: &WordArena, info: &SignalInfo, dst: &ResolvedPlace) {
        if let Some(w) = one_word(info.ty) {
            let new = arena.slice(dst.off, w);
            let b = if w > 1 { new[1] ^ self.old[1] } else { 0 };
            self.words.push(new[0] ^ self.old[0] | b);
            return;
        }
        let w = window(info.ty, dst);
        if w <= 1 {
            self.words.push(1);
            return;
        }
        let r = span(dst, w);
        let n = r.len();
        let value = arena.slice(dst.off, info.ty.storage_words());
        let mut planes = value.chunks_exact(words_for(info.ty.width().unwrap_or(0)));
        let (d, old_b) = self.words.split_at_mut(n);
        for (d, v) in d
            .iter_mut()
            .zip(planes.next().map_or(&[][..], |p| &p[r.clone()]))
        {
            *d ^= v;
        }
        if let Some(b) = planes.next() {
            for ((d, old), v) in d.iter_mut().zip(old_b).zip(&b[r]) {
                *d |= *old ^ v;
            }
        }
        self.words.truncate(n);
    }

    /// 空にする (容量は残す)。
    pub(crate) fn clear(&mut self) {
        self.pos = 0;
        self.words.clear();
        self.old = [0; 2];
    }

    /// 変わったビットを読む連続代入・ポート接続 (ビットの範囲を読むもの) を、昇順で `out` に足す (同じ実体が重なることが
    /// ある)。
    pub(crate) fn part_readers(&self, sens: PartReaders<'_>, out: &mut Vec<ProcInstId>) {
        if sens.procs.is_empty() {
            return;
        }
        for (base, &word) in (self.pos..).step_by(64).zip(&self.words) {
            if word == 0 {
                continue;
            }
            let mut hit = |r: Range<u64>, p| {
                // このワードの中で読むビット `[a, b)`。
                let (a, b) = (r.start.max(base) - base, r.end.min(base + 64) - base);
                if word & (u64::MAX >> (64 - (b - a)) << a) != 0 {
                    out.push(p);
                }
            };
            if sens.procs.len() <= FEW_READERS {
                for (r, p) in sens.iter() {
                    if r.start < base + 64 && r.end > base {
                        hit(r, p);
                    }
                }
                continue;
            }
            let lo = base + u64::from(word.trailing_zeros());
            let hi = base + 64 - u64::from(word.leading_zeros());
            sens.overlapping(lo, hi, &mut hit);
        }
        if !out.is_sorted() {
            out.sort_unstable();
        }
    }

    /// 変わったビットの読み手を、昇順で `out` に足す (同じ読み手が重なることがある)。
    pub(crate) fn readers<V: Copy + Ord>(&self, sens: BitSens<'_, V>, out: &mut Vec<V>) {
        if sens.at.len() <= FEW_READERS {
            for (&p, &v) in sens.at.iter().zip(sens.items) {
                let word = p
                    .checked_sub(self.pos)
                    .and_then(|d| self.words.get((d / 64) as usize).map(|w| w >> (d % 64)));
                if word.is_some_and(|w| w & 1 == 1) {
                    out.push(v);
                }
            }
            if !out.is_sorted() {
                out.sort_unstable();
            }
            return;
        }
        let mut rest = sens;
        let mut lists = 0;
        for (base, &word) in (self.pos..).step_by(64).zip(&self.words) {
            if word == 0 {
                continue;
            }
            let (first, last) = (word.trailing_zeros(), 63 - word.leading_zeros());
            let lo = base + u64::from(first);
            let a = rest.at.partition_point(|&p| p < lo);
            rest = BitSens {
                at: &rest.at[a..],
                items: &rest.items[a..],
            };
            if first == last {
                let n = rest.at.partition_point(|&p| p == lo);
                out.extend_from_slice(&rest.items[..n]);
            } else {
                let hi = base + u64::from(last);
                let l = rest.at.iter().zip(rest.items);
                let l = l.take_while(|(p, _)| **p <= hi);
                out.extend(
                    l.filter(|(p, _)| word >> (**p - base) & 1 == 1)
                        .map(|(_, &v)| v),
                );
                lists += 1; // 2 ビット以上
            }
            lists += 1;
        }
        // 1 ビットの列は初めから昇順。
        if lists > 1 {
            out.sort_unstable();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svsim_common::Idx;
    use svsim_mir::{BitSensTable, GateId, SignalId, StaticSensTable};

    /// 変わったビットの読み手だけが、昇順で得られる (愚直な検索と比べる)。
    #[test]
    fn readers_match_a_linear_search() {
        let mut x = 0x9e37_79b9_7f4a_7c15_u64;
        let mut rnd = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) % n
        };
        for round in 0..2000 {
            let span = [1, 3, 70, 200][round % 4];
            let v: Vec<(SignalId, u64, GateId)> = (0..rnd(40))
                .map(|_| {
                    let g = GateId::new(rnd(30) as usize);
                    (
                        SignalId::new(0),
                        sens_pos(Some(rnd(2)), rnd(span) as u32),
                        g,
                    )
                })
                .collect();
            let t = BitSensTable::from_entries(1, v.clone());
            let lo = rnd(span) as u32;
            let words: Vec<u64> = (0..1 + rnd(3))
                .map(|_| match rnd(4) {
                    0 => 0,
                    1 => 1 << rnd(64),
                    2 => rnd(1 << 53) & rnd(1 << 53) << 11,
                    _ => u64::MAX,
                })
                .collect();
            let c = ChangedBits {
                pos: sens_pos(Some(1), lo),
                words,
                old: [0; 2],
            };
            let mut got = Vec::new();
            c.readers(t.get(SignalId::new(0)), &mut got);
            assert!(got.is_sorted());
            got.dedup();
            let hit = |p: u64| {
                p.checked_sub(c.pos)
                    .and_then(|d| c.words.get((d / 64) as usize).map(|w| w >> (d % 64) & 1))
                    == Some(1)
            };
            let mut want: Vec<GateId> = v.iter().filter(|e| hit(e.1)).map(|e| e.2).collect();
            want.sort_unstable();
            want.dedup();
            assert_eq!(got, want);
        }
    }

    /// 変わったビットを読む範囲の実体だけが、昇順で得られる (愚直な検索と比べる。M2-T11d)。1 ワードの範囲、ワードを
    /// またぐ範囲、広い範囲を混ぜ、少ないとき (全部を調べる) と多いとき (区間の木) の両方を通す。
    #[test]
    fn part_readers_match_a_linear_search() {
        let mut x = 0x2545_f491_4f6c_dd1d_u64;
        let mut rnd = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) % n
        };
        let mut hits = 0;
        for round in 0..3000 {
            let span = [3, 70, 300][round % 3];
            let n = [4, 60][round % 2];
            let v: Vec<_> = (0..rnd(n))
                .map(|_| {
                    let w = [1, 1, 9, 64, 200][rnd(5) as usize];
                    let lo = sens_pos(Some(rnd(3)), rnd(span) as u32);
                    let p = ProcInstId::new(rnd(30) as usize);
                    (SignalId::new(0), p, lo..lo + 1 + rnd(w))
                })
                .collect();
            let t = StaticSensTable::from_entries(1, vec![], v.clone());
            let words: Vec<u64> = (0..1 + rnd(4))
                .map(|_| match rnd(4) {
                    0 => 0,
                    1 => 1 << rnd(64),
                    2 => 1 | 1 << 63,
                    _ => u64::MAX,
                })
                .collect();
            let c = ChangedBits {
                pos: sens_pos(Some(1), rnd(span) as u32),
                words,
                old: [0; 2],
            };
            let mut got = Vec::new();
            c.part_readers(t.parts(SignalId::new(0)), &mut got);
            assert!(got.is_sorted());
            got.dedup();
            hits += got.len();
            let hit = |p: u64| {
                p.checked_sub(c.pos)
                    .and_then(|d| c.words.get((d / 64) as usize).map(|w| w >> (d % 64) & 1))
                    == Some(1)
            };
            let mut want: Vec<_> = (v.iter().filter(|e| e.2.clone().any(hit)))
                .map(|e| e.1)
                .collect();
            want.sort_unstable();
            want.dedup();
            assert_eq!(got, want);
        }
        assert!(hits > 1000, "{hits}");
    }
}
