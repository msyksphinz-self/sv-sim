//! 変化したビットの集合と、それを読むゲート・スイッチ網の検索 (M2 plan §4.4 の 4・5、M2-T11c)。
//!
//! ゲートの端子とスイッチの制御は 1 ビットなので、ベクタ (と配列) の信号では、実際に変わったビットを読むものだけを
//! 起こす。信号単位で起こすと、ベクタ 1 本に読み手が N 個ある設計で、1 ビットの変化に N に比例する費用が掛かる。
//! 起こす順は信号単位のときと同じく、1 回の書き込みにつき `GateId` 順・`CompId` 順。

use svsim_common::WordArena;
use svsim_logic::words_for;
use svsim_mir::net::sens_pos;
use svsim_mir::{BitSens, SignalInfo, VType};

use crate::ctx::{ResolvedPlace, get_bits};

/// 1 回の書き込みで変わったビット (作業領域。中身は呼び出しの間で空)。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct ChangedBits {
    /// 書いた範囲の先頭のビットの位置 ([`sens_pos`])。
    pos: u64,
    /// 書いた範囲のビットごとに、変わったなら 1。[`diff`](Self::diff) の前は、古い aval と bval を並べたもの。
    words: Vec<u64>,
}

/// `dst` の書く範囲の、信号の中に収まる幅 (整数でなければ 0)。
fn window(ty: VType, dst: &ResolvedPlace) -> u32 {
    ty.width()
        .map_or(0, |fw| dst.width.min(fw.saturating_sub(dst.bit_lo)))
}

/// `dst` の書く範囲の今の値を 64 ビットずつ (プレーンごと、範囲の先頭のビットから)。
fn chunks(arena: &WordArena, ty: VType, dst: &ResolvedPlace, w: u32) -> impl Iterator<Item = u64> {
    let fw = ty.width().unwrap_or(0);
    let nw = words_for(fw);
    let lo = dst.bit_lo;
    arena
        .slice(dst.off, ty.storage_words())
        .chunks(nw.max(1))
        .flat_map(move |plane| {
            (0..w)
                .step_by(64)
                .map(move |i| get_bits(plane, lo + i, (w - i).min(64)))
        })
}

impl ChangedBits {
    /// 信号 `info` の `dst` に書く前に呼ぶ: 古い値を覚える。
    pub(crate) fn before(&mut self, arena: &WordArena, info: &SignalInfo, dst: &ResolvedPlace) {
        let elem = info
            .storage
            .array
            .as_ref()
            .map(|a| u64::from((dst.off.0 - info.storage.off.0) / a.elem_words.max(1)));
        self.pos = sens_pos(elem, dst.bit_lo);
        self.words.clear();
        let w = window(info.ty, dst);
        // 1 ビットなら、変化したかどうかだけで決まる。
        if w > 1 {
            self.words.extend(chunks(arena, info.ty, dst, w));
        }
    }

    /// `dst` に書いて、値が変わった後に呼ぶ: 変わったビットを求める。
    pub(crate) fn after(&mut self, arena: &WordArena, info: &SignalInfo, dst: &ResolvedPlace) {
        let w = window(info.ty, dst);
        if w <= 1 {
            self.words.push(1);
            return;
        }
        let n = words_for(w);
        for (i, v) in chunks(arena, info.ty, dst, w).enumerate() {
            let d = self.words[i] ^ v;
            if i < n {
                self.words[i] = d;
            } else {
                self.words[i - n] |= d;
            }
        }
        self.words.truncate(n);
    }

    /// 空にする (容量は残す)。
    pub(crate) fn clear(&mut self) {
        self.pos = 0;
        self.words.clear();
    }

    /// 変わったビットの読み手を、昇順で `out` に足す (同じ読み手が重なることがある)。
    pub(crate) fn readers<V: Copy + Ord>(&self, sens: BitSens<'_, V>, out: &mut Vec<V>) {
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
    use svsim_mir::{BitSensTable, GateId, SignalId};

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
}
